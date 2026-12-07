//! Executing a run against a `PreparedRun`: the stages in order, from the material to the assembled result.
use super::*;

impl PreparedRun {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn run_started_profiled(
        &self,
        spec: &Spec,
        physical: &PhysicalInputs,
        entry_point: &str,
        t0: crate::clock::Instant,
        profiler: &mut RunProfiler,
        cell_collapse: Option<CellCollapse<'_>>,
        flux_origin: Option<MeshFluxOrigin<'_>>,
    ) -> Result<RunResult, String> {
        let network_started = profiler.start();
        self.ensure_compatible(spec, physical)?;
        let lib = &self.library;
        let lib_targets = &self.library_targets;
        let ch = &self.chain;
        let decay_only = lib.is_absent();
        let super::decay_setup::DecaySetup {
            decay_factors,
            decay_relative_overrides,
            mut override_ledger,
            yield_factors,
            nuclides_scaled,
            decay_edges,
            lambda_eff,
        } = self.decay_setup(spec, physical, lib, ch, decay_only)?;
        // The decay data the solve uses: the scaled copy when a perturbation made one.
        let nuclides = nuclides_scaled.as_ref().unwrap_or(&self.nuclides);
        let super::material_setup::MaterialSetup {
            composition_total,
            bulk_inv,
            cdiag,
            material_mass_fractions,
        } = self.material_setup(spec, nuclides)?;
        let phi = physical.flux.values();
        lib.validate_flux(phi)?;
        let super::collapse_inputs::CollapseInputs {
            shield_plan,
            fixed_fission_energy_ev,
            effective_fission_yields,
            fission_yield_selection,
            mut fission_yield_weights,
            mut led,
            want_depletion,
            depletion_columns,
            rate_scales,
        } = self.collapse_inputs(
            spec,
            physical,
            lib,
            lib_targets,
            ch,
            phi,
            &bulk_inv,
            &yield_factors,
            profiler,
        )?;
        let cross_overrides = self.cross_section_overrides(spec, lib, lib_targets, &shield_plan)?;
        let override_view = (!cross_overrides.is_empty())
            .then(|| crate::overrides::OverriddenLibrary::new(lib, &cross_overrides));
        self.record_cross_section_overrides(
            &override_view,
            &cross_overrides,
            phi,
            &mut override_ledger,
        );
        let collapse = super::collapse_context::CollapseContext {
            spec,
            lib,
            lib_targets,
            ch,
            override_view: &override_view,
            shield_plan: &shield_plan,
            effective_fission_yields: &effective_fission_yields,
            rate_scales: &rate_scales,
            fixed_fission_energy_ev,
            yield_factors: &yield_factors,
        };
        let reaction_assembly = self.reaction_assembly(&collapse, phi, cell_collapse, &mut led);
        let react = reaction_assembly.triplets;
        // ---- trace formulation: bulk isotopes become constant sources through the unit state
        let mut bulk: HashMap<usize, f64> = HashMap::new();
        let mut absent: Vec<(i32, i32)> = Vec::new();
        for ((za, liso), atoms) in &bulk_inv {
            match ch.index.get(&(*za, *liso)) {
                Some(&c) => {
                    *bulk.entry(c).or_insert(0.0) += atoms;
                }
                None => absent.push((*za, *liso)),
            }
        }
        let sched = &physical.schedule;
        let super::step_spectra::StepSpectra {
            has_step_library,
            step_spectrum_id,
            extra_spectra,
            extra_libraries,
            extra_irradiated,
        } = self.step_spectra(spec, lib, sched, phi, &override_view)?;
        // ---- kerma and power (P126): the heating table, the heating of one atom under each
        // spectrum, and for power-driven steps the start-of-run flux amplitude that pruning and
        // the burnup-mode decision need before the schedule is solved. The step loop
        // renormalizes the flux from the evolving composition; the estimate only sizes the
        // reaction graph.
        let super::kerma_setup::KermaSetup {
            kerma_loaded,
            kerma_uncovered,
            kerma_damage_uncovered,
            kerma_terms,
        } = self
            .kerma_setup(spec, lib, ch, phi, &extra_spectra, &bulk_inv)
            .map_err(|error| profiler.refuse(error))?;
        let super::power_schedule::PowerSchedule {
            has_power,
            estimated_multiplier,
            resolved: sched_estimated,
        } = self.power_schedule(
            spec,
            sched,
            &kerma_loaded,
            &kerma_terms,
            &step_spectrum_id,
            &bulk,
        )?;
        let sched: &[PhysicalStep] = sched_estimated.as_deref().unwrap_or(sched);
        let super::extra_spectra_collapse::ExtraSpectraCollapse {
            react_extra,
            react_extra_assembly,
            step_library_ledgers,
            fission_rates_extra,
            mut loss_rates_extra,
        } = self.extra_spectra_collapse(
            &collapse,
            sched,
            &step_spectrum_id,
            &extra_spectra,
            &extra_libraries,
            &extra_irradiated,
            &mut fission_yield_weights,
            &mut led,
        )?;
        let super::optical_depth::OpticalDepth {
            flux_weighted_time_s,
            product_optical_depth_max,
            product_optical_depth_nuclide,
        } = self.optical_depth(
            sched,
            has_step_library,
            &step_spectrum_id,
            &react,
            &react_extra,
            &bulk,
            ch,
            &mut led,
        );
        let super::mode_decision::ModeDecision {
            has_partition,
            bulk_decays,
            bulk_decay_fraction_max,
            bulk_decay_nuclide,
            mode,
            partition_forced_coupled,
        } = self.mode_decision(spec, sched, &decay_edges, &bulk, ch, &led)?;
        let super::feed_removal::FeedRemoval {
            has_feed,
            has_removal,
            removed,
            n_total,
            step_feed,
            tracked_reservoir,
            step_removal,
            removal_reservoir_exempt,
        } = self.feed_removal(
            sched,
            ch,
            &mode,
            &bulk,
            &decay_edges,
            &react,
            &react_extra,
            has_partition,
        )?;
        let damage_plan = self.damage_plan(lib, &bulk_inv, profiler)?;
        // P127: the bulk state behind every unit-state production edge, as (row, bulk state, rate); the routes
        // analysis splits the aggregated unit column back into its reservoirs with these. Filled only on request.
        let super::formulation::Formulation {
            derivatives,
            want_routes,
            unit_origin_decay,
            unit_origin_react,
            sources,
            d_src,
            decay_fed,
            r_srcs,
            r_src,
            bulk_heat,
            bulk_heat_split,
            bulk_photon_active,
        } = self.formulation(
            spec,
            ch,
            &mode,
            nuclides,
            decay_edges,
            &lambda_eff,
            react,
            &react_extra,
            react_extra_assembly,
            reaction_assembly.derivatives,
            reaction_assembly.yield_derivatives,
            &bulk,
            &tracked_reservoir,
            &mut led,
        );
        let n0 = self.initial_vector(n_total, ch, &mode, &bulk, has_feed);
        // ---- prune
        // Feed and removal edges join the bound graph so fed nuclides and the removed sink are
        // kept. Every spectrum's reaction graph enters (a nuclide reachable under any spectrum
        // must be kept), each with its own loss diagonal for the P148 edge shares.
        // P65: a screening spec prunes at its own raised bound; the certificate maps the drop
        // onto the banded responses.
        let prune_problem = crate::prune::PruneProblem {
            n: n_total,
            decay: &d_src,
            feed: &step_feed,
            removal: &step_removal,
            spectra: &r_srcs,
            n0: &n0,
        };
        let super::prune::Prune {
            pruned,
            keep,
            pos,
            m,
        } = self.prune(
            spec,
            physical,
            sched,
            &prune_problem,
            ch,
            nuclides,
            removed,
            has_partition,
        )?;
        let super::restrict::Restricted {
            dsub,
            rsubs,
            derivative_subs,
            decay_sub,
            yield_subs,
            y,
        } = super::restrict::restrict(derivatives, &d_src, &r_srcs, &react_extra, &n0, &pos, m);
        let super::flux_basis::FluxBasis {
            flux_channel_requested,
            flux_group_weights,
            flux_relative_error,
        } = self.flux_basis(spec, lib, &flux_origin)?;
        let build_flux_channel =
            |row_subset: &super::row_subset::RowSubset,
             derivative_sub_base: &BTreeMap<usize, Vec<(usize, usize, C64)>>|
             -> Result<(Vec<FluxParameter>, Vec<Csc>), String> {
                if !flux_channel_requested {
                    return Ok((Vec::new(), Vec::new()));
                }
                let relative_error = flux_relative_error.as_deref().expect("checked above");
                let input = match (&flux_origin, &flux_group_weights) {
                    (Some(origin), Some(weights)) => FluxInputGroups::Rebinned {
                        boundaries_ev: origin.source_boundaries_eV,
                        flux_per_group: origin.source_flux_per_group,
                        relative_error,
                        weights: weights.clone(),
                    },
                    _ => FluxInputGroups::Identity {
                        boundaries_ev: row_subset.library.boundaries_ev(),
                        flux_per_group: phi,
                        relative_error,
                        descending: spec.spectrum.descending,
                    },
                };
                // The directions are keyed by full-library row; the rows read for the flux
                // channel are numbered from zero, in the same order.
                let derivative_sub_base = derivative_sub_base
                    .iter()
                    .map(|(&row, entries)| Ok((row_subset.to_subset(row)?, entries.clone())))
                    .collect::<Result<BTreeMap<usize, Vec<(usize, usize, C64)>>, String>>()?;
                build_flux_parameters(
                    &derivative_sub_base,
                    &row_subset.library,
                    lib_targets,
                    shield_plan.as_ref(),
                    m,
                    phi,
                    &input,
                )
            };
        // The collapsed MF=33 covariance of the depletion table's loss rows.
        let lin = super::uncertainty_setup::Linearisation {
            phi,
            extra_spectra: &extra_spectra,
            m,
            y: &y,
            derivative_subs: &derivative_subs,
            decay_sub: &decay_sub,
            yield_subs: &yield_subs,
        };
        let super::uncertainty_setup::UncertaintySetup {
            mut uncertainty_runtime,
            depletion_covariance,
        } = self.uncertainty_setup(
            &collapse,
            &lin,
            nuclides,
            &build_flux_channel,
            flux_channel_requested,
            want_depletion,
            &depletion_columns,
            &decay_relative_overrides,
            &mut override_ledger,
        )?;
        if uncertainty_runtime.is_none()
            && spec.overrides.iter().any(|item| {
                item.kind == "half_life_uncertainty" || item.kind == "cross_section_uncertainty"
            })
        {
            return Err("uncertainty overrides need an uncertainty section".into());
        }
        profiler.finish("material_network_preparation", network_started);
        if std::env::var_os("ACTINV_TRACE").is_some() {
            eprintln!(
                "ACTINV_TRACE net_done tangents={} params={} cov_entries={} covered_params={}",
                uncertainty_runtime.as_ref().map_or(0, |r| r.tangents.len()),
                uncertainty_runtime
                    .as_ref()
                    .map_or(0, |r| r.parameters.len()),
                uncertainty_runtime
                    .as_ref()
                    .map_or(0, |r| r.covariance.stored()),
                uncertainty_runtime
                    .as_ref()
                    .map_or(0, |r| r.covered_parameter_positions.len()),
            );
        }

        let solve_started = profiler.start();
        let depletion_with_covariance = depletion_covariance.is_some();
        let mut depletion = self.depletion_table(
            spec,
            want_depletion,
            &depletion_columns,
            &decay_relative_overrides,
            &lambda_eff,
            &mode,
            &mut led,
            &mut loss_rates_extra,
            depletion_covariance,
        );
        let c = cram(spec.options.cram_order);
        let photon_model = photon::SourceModel {
            estimate_missing: spec.photon.missing_spectra == MissingSpectra::Estimate,
            exclude_xrays: spec.photon.exclude_xrays,
        };
        let solve_inputs = super::solve::SolveInputs {
            spec,
            physical,
            lib,
            lib_targets,
            ch,
            nuclides,
            bulk_inv: &bulk_inv,
            cdiag: &cdiag,
            material_mass_fractions: &material_mass_fractions,
            kerma_loaded: &kerma_loaded,
            kerma_terms: &kerma_terms,
            sched,
            step_spectrum_id: &step_spectrum_id,
            extra_spectra: &extra_spectra,
            estimated_multiplier: &estimated_multiplier,
            mode: &mode,
            bulk: &bulk,
            tracked_reservoir: &tracked_reservoir,
            bulk_photon_active: &bulk_photon_active,
            bulk_heat_split,
            want_routes,
            unit_origin_decay: &unit_origin_decay,
            unit_origin_react: &unit_origin_react,
            has_feed,
            has_removal,
            has_step_library,
            removed,
            keep: &keep,
            pos: &pos,
            m,
            dsub: &dsub,
            rsubs: &rsubs,
            step_feed: &step_feed,
            step_removal: &step_removal,
            damage_plan: &damage_plan,
            led: &led,
            fission_rates_extra: &fission_rates_extra,
            decay_factors: &decay_factors,
            phi,
            c: &c,
            photon_model: &photon_model,
            sources: &sources,
            decay_fed: &decay_fed,
            n0: &n0,
            effective_fission_yields: &effective_fission_yields,
        };
        let super::solve::Solved {
            steps,
            photon_diagnostics,
            partition_records,
            achieved_multiplier,
            route_steps,
            route_reservoir_states,
            heavy_metal,
        } = self.solve_schedule(
            &solve_inputs,
            y,
            &mut uncertainty_runtime,
            &mut depletion,
            profiler,
        )?;
        profiler.finish("schedule_solve_diagnostics", solve_started);
        if std::env::var_os("ACTINV_TRACE").is_some() {
            eprintln!("ACTINV_TRACE solve_done");
        }

        let pathways_started = profiler.start();
        let super::pathway_decomposition::PathwayDecomposition {
            pathways,
            closure,
            pathways_suppressed,
        } = self.pathway_decomposition(&solve_inputs, &steps)?;
        profiler.finish("pathway_decomposition", pathways_started);
        let pathway_routes = self.pathway_routes(
            &solve_inputs,
            &route_reservoir_states,
            &steps,
            route_steps,
            profiler,
        )?;

        // P58: per-step pathway aggregation by isomer product, emitted only
        // when the spec requested uncertainty.isomer.
        let isomer_requested = spec
            .uncertainty
            .as_ref()
            .is_some_and(|u| u.isomer.is_some());
        let isomer_pathway_shares = self.isomer_pathway_shares(
            &steps,
            &pathways,
            &mode,
            has_step_library,
            pathways_suppressed,
            isomer_requested,
        );

        let reporting_started = profiler.start();
        let prune_bounds = self.prune_bounds(&pruned, ch, nuclides);
        // ---- P65 certified screening
        // The prune bounds are time-independent (they bound the whole schedule), so one
        // widening applies at every step.
        let screen_block = self.screening_block(
            spec,
            &steps,
            &pruned,
            &keep,
            prune_bounds.activity_bound_Bq_per_g,
            prune_bounds.heat_bound_W_per_g,
            &prune_bounds.activity_bound_by_nuclide,
        );
        let result_inputs = super::result_ledger::ResultInputs {
            spec,
            physical,
            lib,
            ch,
            nuclides,
            bulk_inv: &bulk_inv,
            cdiag: &cdiag,
            steps: &steps,
            fission_yield_selection: &fission_yield_selection,
            fission_yield_weights: &fission_yield_weights,
            effective_fission_yields: &effective_fission_yields,
            bulk: &bulk,
            has_power,
            sched,
            achieved_multiplier: &achieved_multiplier,
            step_spectrum_id: &step_spectrum_id,
            extra_spectra: &extra_spectra,
            mode: &mode,
            composition_total,
            absent: &absent,
            d_src: &d_src,
            r_src: &r_src,
            phi,
            photon_diagnostics: &photon_diagnostics,
            bulk_heat,
            c: &c,
            photon_model: &photon_model,
            step_library_ledgers: &step_library_ledgers,
            has_step_library,
            pathways_suppressed,
            bulk_decays,
            bulk_decay_fraction_max,
            bulk_decay_nuclide,
            product_optical_depth_max,
            product_optical_depth_nuclide,
            override_ledger: &override_ledger,
            want_depletion,
            depletion_columns: &depletion_columns,
            depletion_with_covariance,
            has_partition,
            partition_records: &partition_records,
            partition_forced_coupled,
            removal_reservoir_exempt: &removal_reservoir_exempt,
            has_feed,
            has_removal,
            damage_plan: &damage_plan,
            kerma_loaded: &kerma_loaded,
            kerma_uncovered: &kerma_uncovered,
            kerma_damage_uncovered: &kerma_damage_uncovered,
            shield_plan: &shield_plan,
            heavy_metal: &heavy_metal,
            uncertainty_runtime: &uncertainty_runtime,
            decay_only,
            flux_weighted_time_s,
            prune_bounds: &prune_bounds,
        };
        let ledger = self.build_ledger(&result_inputs, &mut led)?;
        let certificate = self.build_certificate(&result_inputs, entry_point);
        profiler.finish("ledger_certificate_assembly", reporting_started);
        let result = RunResult {
            spec_title: spec.title.clone(),
            entry_point: entry_point.into(),
            projectile: (!spec.projectile.is_neutron()).then(|| spec.projectile.name().to_owned()),
            mode,
            pruned_states: m,
            total_states: ch.n,
            steps,
            pathways,
            screen: screen_block,
            pathway_closure: closure,
            isomer_pathway_shares,
            pathway_routes,
            ledger,
            certificate,
            ms: t0.elapsed().as_secs_f64() * 1e3,
        };
        // JSON writers record NaN and ±inf as null, indistinguishable from an absent value.
        crate::finite::check(&result)
            .map_err(|found| format!("the result holds a non-finite number: {found}"))?;
        Ok(result)
    }
}
