//! Stage 27 of a run: the run's ledger: every defect, bound, override and option the run applied, assembled once the solve and the analyses after it are done.
use super::*;

/// What the ledger and the certificate take from the earlier stages, borrowed once and passed as one value.
#[derive(Clone, Copy)]
pub(super) struct ResultInputs<'a> {
    pub(super) spec: &'a Spec,
    pub(super) physical: &'a PhysicalInputs,
    pub(super) lib: &'a ActivationLibrary,
    pub(super) ch: &'a chain::Chain,
    pub(super) nuclides: &'a HashMap<(i32, i32), decay::Nuclide>,
    pub(super) bulk_inv: &'a composition::IsotopeInventory,
    pub(super) cdiag: &'a composition::CompositionDiag,
    pub(super) steps: &'a [StepOut],
    pub(super) fission_yield_selection: &'a [serde_json::Value],
    pub(super) fission_yield_weights: &'a [serde_json::Value],
    pub(super) effective_fission_yields: &'a HashMap<(i32, i32), fission::EffectiveYields>,
    pub(super) bulk: &'a HashMap<usize, f64>,
    pub(super) has_power: bool,
    pub(super) sched: &'a [PhysicalStep],
    pub(super) achieved_multiplier: &'a [f64],
    pub(super) step_spectrum_id: &'a [Option<usize>],
    pub(super) extra_spectra: &'a [&'a [f64]],
    pub(super) mode: &'a str,
    pub(super) composition_total: f64,
    pub(super) absent: &'a [(i32, i32)],
    pub(super) d_src: &'a [(usize, usize, f64)],
    pub(super) r_src: &'a [(usize, usize, f64)],
    pub(super) phi: &'a [f64],
    pub(super) photon_diagnostics: &'a [PhotonDiagnostics],
    pub(super) bulk_heat: f64,
    pub(super) c: &'a Cram,
    pub(super) photon_model: &'a photon::SourceModel,
    pub(super) step_library_ledgers: &'a [Option<RateLedger>],
    pub(super) has_step_library: bool,
    pub(super) pathways_suppressed: bool,
    pub(super) bulk_decays: bool,
    pub(super) bulk_decay_fraction_max: f64,
    pub(super) bulk_decay_nuclide: Option<(i32, i32)>,
    pub(super) product_optical_depth_max: f64,
    pub(super) product_optical_depth_nuclide: Option<(i32, i32)>,
    pub(super) override_ledger: &'a [serde_json::Value],
    pub(super) want_depletion: bool,
    pub(super) depletion_columns: &'a [(usize, (i32, i32), f64)],
    pub(super) depletion_with_covariance: bool,
    pub(super) has_partition: bool,
    pub(super) partition_records: &'a [serde_json::Value],
    pub(super) partition_forced_coupled: bool,
    pub(super) removal_reservoir_exempt: &'a [String],
    pub(super) has_feed: bool,
    pub(super) has_removal: bool,
    pub(super) damage_plan: &'a Option<crate::damage::DamagePlan>,
    pub(super) kerma_loaded: &'a Option<LoadedKerma>,
    pub(super) kerma_uncovered: &'a [String],
    pub(super) kerma_damage_uncovered: &'a Option<Vec<String>>,
    pub(super) shield_plan: &'a Option<crate::shielding::ShieldPlan>,
    pub(super) heavy_metal: &'a fission_count::HeavyMetal,
    pub(super) uncertainty_runtime: &'a Option<UncertaintyRuntime>,
    pub(super) decay_only: bool,
    pub(super) flux_weighted_time_s: f64,
    pub(super) prune_bounds: &'a super::prune_bounds::PruneBounds,
}

impl PreparedRun {
    /// Stage 27 of a run: the run's ledger: every defect, bound, override and option the run applied, assembled once the solve and the analyses after it are done.
    pub(super) fn build_ledger(
        &self,
        inputs: &ResultInputs<'_>,
        led: &mut RateLedger,
    ) -> Result<serde_json::Value, String> {
        let ResultInputs {
            spec,
            physical,
            lib,
            ch,
            nuclides,
            bulk_inv,
            cdiag,
            steps,
            fission_yield_selection,
            fission_yield_weights,
            effective_fission_yields,
            bulk,
            has_power,
            sched,
            achieved_multiplier,
            step_spectrum_id,
            extra_spectra,
            mode,
            composition_total,
            absent,
            d_src,
            r_src,
            phi,
            photon_diagnostics,
            bulk_heat,
            c,
            photon_model,
            step_library_ledgers,
            has_step_library,
            pathways_suppressed,
            bulk_decays,
            bulk_decay_fraction_max,
            bulk_decay_nuclide,
            product_optical_depth_max,
            product_optical_depth_nuclide,
            override_ledger,
            want_depletion,
            depletion_columns,
            depletion_with_covariance,
            has_partition,
            partition_records,
            partition_forced_coupled,
            removal_reservoir_exempt,
            has_feed,
            has_removal,
            damage_plan,
            kerma_loaded,
            kerma_uncovered,
            kerma_damage_uncovered,
            shield_plan,
            heavy_metal,
            uncertainty_runtime,
            decay_only,
            flux_weighted_time_s,
            prune_bounds,
        } = *inputs;
        let super::prune_bounds::PruneBounds {
            rate_pruning,
            dropped_activity_bound,
            dropped_heat_bound,
            kept_activity_bound,
            kept_heat_bound,
            activity_bound_Bq_per_g,
            heat_bound_W_per_g,
            unbounded_states,
            ..
        } = prune_bounds;
        let idxj = &self.index;
        let idx_path = &self.index_path;
        let n_fallback = self.decay_nuclides_from_fallback;
        let decay_overrides_applied = &self.decay_overrides_applied;
        let base_flux_total = physical.flux.total();
        let mut library_convergence_flags = Vec::new();
        let mut library_target_limitations = Vec::new();
        if let Some(targets) = idxj["targets"].as_array() {
            for (position, target) in targets.iter().enumerate() {
                let key = library_index_target_key(target, idx_path, position)?;
                if !bulk_inv.contains_key(&key) {
                    continue;
                }
                if let Some(flag) = target["convergence_flag"].as_str() {
                    library_convergence_flags.push(serde_json::json!({
                        "nuclide": name_of(key.0, key.1), "flag": flag,
                    }));
                }
                if let Some(entries) = target["ledger"].as_array() {
                    for entry in entries.iter().filter_map(|value| value.as_str()) {
                        library_target_limitations.push(serde_json::json!({
                            "nuclide": name_of(key.0, key.1), "limitation": entry,
                        }));
                    }
                }
            }
        }
        let explicit_isotope_masses: Vec<_> = cdiag
            .explicit_nuclides
            .iter()
            .map(|(name, (za, liso, molar_mass, atoms_per_g))| {
                let nuclide = nuclides.get(&(*za, *liso));
                let source = if nuclide.is_none() {
                    None
                } else if self.decay_fallback_keys.contains(&(*za, *liso)) {
                    self.decay_fallback.as_deref()
                } else {
                    Some(self.decay_primary.as_str())
                };
                serde_json::json!({
                    "nuclide": name,
                    "ZA": za,
                    "LISO": liso,
                    "awr": nuclide.map(|value| value.awr),
                    "neutron_mass_u": composition::NEUTRON_MASS_AMU,
                    "molar_mass_g_mol": molar_mass,
                    "atoms_per_g": atoms_per_g,
                    "source": source,
                })
            })
            .collect();
        // Reaction rows exist for the whole library. Fission diagnostics describe parents that were actually present
        // in this solve, not every zero-population actinide whose cross section happened to collapse nonzero.
        let mut active_fission_parents: std::collections::HashSet<String> = bulk
            .keys()
            .map(|index| {
                let key = ch.keys[*index];
                format!("{}_{}", key.0, key.1)
            })
            .collect();
        for step in steps {
            for nuclide in &step.inventory {
                active_fission_parents.insert(format!(
                    "{}_{}",
                    nuclide.Z * 1000 + nuclide.A,
                    nuclide.LISO
                ));
            }
        }
        led.fission_no_yields
            .retain(|parent, _| active_fission_parents.contains(parent));
        led.fission_unselected
            .retain(|parent, _| active_fission_parents.contains(parent));
        led.fission_product_leakage
            .retain(|entry| active_fission_parents.contains(&entry.parent));
        led.fission_balance
            .retain(|parent, _| active_fission_parents.contains(parent));
        // a power-driven step's multiplier is solved, not scheduled: report what it ran at
        let flux_weighted_time_s: f64 = if has_power {
            sched
                .iter()
                .enumerate()
                .map(|(si, step)| step.duration().get() * achieved_multiplier[si])
                .sum()
        } else {
            flux_weighted_time_s
        };
        let fluence_total: f64 = sched
            .iter()
            .enumerate()
            .map(|(si, step)| {
                let total_i: f64 = match step_spectrum_id[si] {
                    Some(id) => extra_spectra[id].iter().sum(),
                    None => base_flux_total.get(),
                };
                step.duration().get() * achieved_multiplier[si] * total_i
            })
            .sum();
        let n_step_spectra = step_spectrum_id.iter().filter(|s| s.is_some()).count();
        let schedule_ledger = if spec.projectile.is_neutron() {
            serde_json::json!({
                "segments": sched.len(),
                "flux_weighted_time_s": flux_weighted_time_s,
                "fluence_n_cm2": fluence_total,
                "step_spectra": n_step_spectra,
            })
        } else {
            serde_json::json!({
                "segments": sched.len(),
                "flux_weighted_time_s": flux_weighted_time_s,
                "fluence_particles_cm2": fluence_total,
                "step_spectra": n_step_spectra,
            })
        };
        let decay_overrides_json = serde_json::to_value(decay_overrides_applied).unwrap();
        let mut ledger = serde_json::json!({
            "mode": mode,
            "max_burnup_fraction": led.burnup_fraction_max,
            "max_burnup_optical_depth": led.burnup_optical_depth_max,
            "max_burnup_nuclide": led.burnup_nuclide.map(|key| name_of(key.0, key.1)),
            "composition_basis": spec.material.basis,
            "composition_input_total": composition_total,
            "composition_weight_percent_total": if spec.material.basis == "wt_percent" { Some(composition_total) } else { None },
            "composition_not_summing_to_100": spec.material.basis == "wt_percent" && (composition_total - 100.0).abs() > 1e-9,
            "composition_isotopes_absent_from_decay_library": absent.iter().map(|(z, l)| format!("{z}_{l}")).collect::<Vec<_>>(),
            "composition_elements_unknown": cdiag.unknown,
            "explicit_isotope_masses": explicit_isotope_masses,
            "products_no_evaluated_decay_data": led.products_no_decay_data,
            "fission_no_yields_to_leakage": led.fission_no_yields,
            "fission_yield_products_to_leakage": led.fission_product_leakage,
            "fission_yield_balance": led.fission_balance,
            "fission_yield_selection": fission_yield_selection,
            "products_unmapped_to_leakage": led.products_unmapped,
            "isomer_state_absent_from_decay_library_used_ground": led.isomer_fell_back_to_ground,
            "targets_absent_from_decay_library": led.targets_absent_from_decay_lib.iter().map(|(z, l)| format!("{z}_{l}")).collect::<Vec<_>>(),
            "bulk_production_dropped": led.bulk_production_dropped.len(),
            "decay_daughters_missing": ch.ledger.daughters_missing.len(),
            "spontaneous_fission_branches_to_leakage": ch.ledger.sf_branches,
            "decay_nuclides_from_fallback": n_fallback,
            "negative_atoms_zeroed_per_step": steps.iter().map(|s| s.negative_atoms_zeroed).collect::<Vec<_>>(),
            "rate_pruning": {
                "threshold_atoms_per_g": spec.options.screen.as_ref()
                    .map_or(spec.options.bmin_atoms_per_g, |screen| screen.bmin_atoms_per_g),
                "dropped": rate_pruning,
                "dropped_activity_Bq_per_g_bound": dropped_activity_bound,
                "dropped_heat_W_per_g_bound": dropped_heat_bound,
                "kept_activity_Bq_per_g_bound": kept_activity_bound,
                "kept_heat_W_per_g_bound": kept_heat_bound,
                "activity_Bq_per_g_bound": activity_bound_Bq_per_g,
                "heat_W_per_g_bound": heat_bound_W_per_g,
                "unbounded_components": unbounded_states,
            },
            "library_convergence_flags": library_convergence_flags,
            "library_target_limitations": library_target_limitations,
            "numerical_floor": {
                "alpha0": c.alpha0,
                "note": "Legacy alpha0 * max(N) CRAM asymptotic scale, not a bound on total numerical error or floating-point solve error; below-scale populations and their heat subtotal are reported, not removed",
                "is_total_numerical_error_bound": false,
                "worst_heat_bound_fraction": steps.iter().map(|s| if s.heat_W_per_g.total > 0.0 { s.heat_bound_from_below_floor_W_per_g / s.heat_W_per_g.total } else { 0.0 }).fold(0.0f64, f64::max),
                "max_states_below_floor": steps.iter().map(|s| s.n_states_below_floor).max().unwrap_or(0),
            },
            "bulk_background_heat_W_per_g": bulk_heat,
            "photon_spectra": photon_diagnostics,
            "schedule": schedule_ledger,
            "assembly": {"n_bulk_isotopes": bulk.len(), "n_decay_triplets": d_src.len(), "n_reaction_triplets": r_src.len(),
                         "n_library_rows": lib.rows().len(), "n_chain_nuclides": ch.keys.len(), "flux_total": phi.iter().sum::<f64>(),
                         "rate_scale": spec.options.rate_scale.as_ref().map(|m| m.len()).unwrap_or(0),
                         "decay_scale": spec.options.decay_scale.as_ref().map(|m| m.len()).unwrap_or(0),
                         "yield_scale": spec.options.yield_scale.as_ref().map(|m| m.len()).unwrap_or(0)},
        });
        // Inserted here, not in the literal above, which is at the json! recursion limit; keys serialise sorted.
        // Present only when nonzero (P140 Amendment E), like decay_branching_sums_off_unity.
        if ch.ledger.unknown_modes > 0 {
            ledger.as_object_mut().expect("ledger is an object").insert(
                "unmodelled_decay_branches_to_leakage".into(),
                serde_json::json!(ch.ledger.unknown_modes),
            );
        }
        // P153: present only when the options are used, so default ledgers keep their bytes
        if spec.fission_yields.parents.is_some() {
            ledger.as_object_mut().expect("ledger is an object").insert(
                "fission_unselected_to_leakage".into(),
                serde_json::json!(led.fission_unselected),
            );
        }
        if spec.fission_yields.energy == "rate_weighted" {
            ledger.as_object_mut().expect("ledger is an object").insert(
                "fission_yield_weights".into(),
                serde_json::json!(fission_yield_weights),
            );
        }
        if spec.fission_yields.yields == "cumulative" {
            let precursors = fission_mix::decay_precursors(ch);
            let overlap: BTreeMap<String, serde_json::Value> = effective_fission_yields
                .iter()
                .filter_map(|(parent, effective)| {
                    let name = format!("{}_{}", parent.0, parent.1);
                    active_fission_parents.contains(&name).then(|| {
                        let overlap = fission_mix::cumulative_overlap(
                            &effective.products,
                            effective.sum,
                            ch,
                            &precursors,
                        );
                        (
                            name,
                            serde_json::json!({
                                "summed_cumulative_yield": overlap.summed_yield,
                                "overlap_yield": overlap.overlap_yield,
                                "overlap_share": overlap.share(),
                                "overlap_products": overlap.overlap_products,
                                "products_with_yield": overlap.products_with_yield,
                            }),
                        )
                    })
                })
                .collect();
            ledger.as_object_mut().expect("ledger is an object").insert(
                "fission_cumulative_overlap".into(),
                serde_json::json!(overlap),
            );
        }
        // Present only when requested, so default ledgers keep their bytes (P152).
        if photon_model.estimate_missing || photon_model.exclude_xrays {
            let mut request = serde_json::Map::new();
            if photon_model.estimate_missing {
                request.insert("missing_spectra".into(), "estimate".into());
                request.insert("exponent_a".into(), photon::ESTIMATE_EXPONENT.into());
                request.insert(
                    "e_max_beta_plus_ec_other_eV".into(),
                    photon::ESTIMATE_DEFAULT_E_MAX_EV.into(),
                );
            }
            if photon_model.exclude_xrays {
                request.insert("exclude_xrays".into(), true.into());
            }
            ledger
                .as_object_mut()
                .expect("ledger is an object")
                .insert("photon_options".into(), serde_json::Value::Object(request));
        }
        if !spec.projectile.is_neutron() {
            ledger.as_object_mut().expect("ledger is an object").insert(
                "projectile".into(),
                serde_json::Value::String(spec.projectile.name().into()),
            );
        }
        self.ledger_step_libraries(
            &mut ledger,
            sched,
            step_spectrum_id,
            extra_spectra,
            step_library_ledgers,
            bulk_inv,
            base_flux_total,
            has_step_library,
            pathways_suppressed,
        );
        // Attached post-construction — the json! literal is at its
        // recursion cap. Product-chain optical depth bounds the nonlinear
        // correction to linear flux scaling (P70 flux_scale certificate).
        if bulk_decays {
            let fields = ledger.as_object_mut().expect("ledger is an object");
            fields.insert(
                "bulk_decay_fraction_max".into(),
                serde_json::json!(bulk_decay_fraction_max),
            );
            fields.insert(
                "bulk_decay_nuclide".into(),
                serde_json::json!(bulk_decay_nuclide.map(|key| name_of(key.0, key.1))),
            );
        }
        ledger.as_object_mut().expect("ledger is an object").insert(
            "max_product_optical_depth".into(),
            serde_json::json!(product_optical_depth_max),
        );
        ledger.as_object_mut().expect("ledger is an object").insert(
            "max_product_optical_depth_nuclide".into(),
            serde_json::json!(product_optical_depth_nuclide.map(|key| name_of(key.0, key.1))),
        );
        ledger
            .as_object_mut()
            .expect("ledger is an object")
            .insert("decay_overrides_applied".into(), decay_overrides_json);
        // P124 input-parity records; each key is present only when its feature was used, so
        // every other result is unchanged.
        {
            let object = ledger.as_object_mut().expect("ledger is an object");
            if decay_only {
                object.insert("decay_only".into(), serde_json::json!(true));
            }
            if !physical.spectrum_conversions.is_empty() {
                object.insert(
                    "spectrum_conversion".into(),
                    serde_json::json!(physical.spectrum_conversions),
                );
            }
            if !physical.wall_conversions.is_empty() {
                object.insert(
                    "wall_loading".into(),
                    serde_json::json!(physical.wall_conversions),
                );
            }
            if !override_ledger.is_empty() {
                object.insert("overrides".into(), serde_json::json!(override_ledger));
            }
            if want_depletion {
                object.insert(
                    "depletion".into(),
                    serde_json::json!({
                        "requested": true,
                        "model": if mode == "trace" { "trace_analytic" } else { "coupled" },
                        "nuclides": depletion_columns.len(),
                        "initial_nuclides_absent_from_decay_library":
                            absent.iter().map(|(z, l)| format!("{z}_{l}")).collect::<Vec<_>>(),
                        "rate_source": "the solver's collapsed loss rows times the flux multiplier",
                        "uncertainty": if depletion_with_covariance { "mf33" } else { "none" },
                    }),
                );
            }
            if has_partition {
                object.insert(
                    "partition".into(),
                    serde_json::json!({
                        "applied": partition_records,
                        "mode": mode,
                        "mode_forced_coupled": partition_forced_coupled,
                        "numerical_floor_atoms_per_g_max": steps
                            .iter()
                            .map(|step| step.numerical_floor_atoms_per_g)
                            .fold(0.0f64, f64::max),
                        "numerical_floor_note": "the coupled formulation carries the bulk material as a state, so its CRAM scale alpha0 * max(N) (see numerical_floor) can exceed trace-level activation products; populations below it are reported, not removed",
                        "removed_atoms_per_g_final": steps
                            .last()
                            .and_then(|step| step.removed_atoms_per_g),
                    }),
                );
            }
        }
        // Present only for a decay library with inconsistent branching, so runs on consistent data are unchanged.
        if !ch.ledger.branching_sums.is_empty() {
            let sums: BTreeMap<String, f64> = ch
                .ledger
                .branching_sums
                .iter()
                .map(|((za, liso), sum)| (name_of(*za, *liso), *sum))
                .collect();
            ledger.as_object_mut().expect("ledger is an object").insert(
                "decay_branching_sums_off_unity".into(),
                serde_json::json!(sums),
            );
        }
        self.ledger_feed_removal(
            &mut ledger,
            ch,
            sched,
            steps,
            has_feed,
            has_removal,
            pathways_suppressed,
            removal_reservoir_exempt,
        );
        // ---- P61 completeness audit: consolidate the chain/defect ledgers into
        // one ranked verdict. Rates are per-parent coefficients (s^-1 per parent
        // atom); each channel's denominator is its own summed triplet rates.
        // Opt-in only — emitted solely when outputs explicitly lists "audit".
        if spec
            .options
            .outputs
            .as_ref()
            .is_some_and(|o| o.iter().any(|x| x == "audit"))
        {
            super::completeness_audit::completeness_audit(
                &mut ledger,
                ch,
                led,
                r_src,
                d_src,
                absent,
                n_fallback,
                steps,
            );
        }
        self.ledger_radiological(&mut ledger, steps);
        if let (Some(prepared), Some(plan)) = (&self.damage, damage_plan) {
            let mut damage_ledger = serde_json::json!({
                "table_sha256": &prepared.sha256,
                "require_complete": prepared.options.require_complete,
                "displacement_energy_eV": plan
                    .effective_energies(&prepared.options.displacement_energy_eV),
                "covered_elements": plan
                    .covered_elements
                    .keys()
                    .map(|z| composition::symbol_of(*z).to_owned())
                    .collect::<Vec<_>>(),
                "uncovered_targets": &plan.uncovered_targets,
                "model": "NRT: dpa_rate_per_s = 0.8 * damage_energy_eV_per_s_per_atom / (2 * E_d); damage targets are the material's composition-resolved nuclides; transmutation products are not damage targets",
                "units": {
                    "damage_energy_eV_per_g_s": "eV per gram per second",
                    "dpa_rate_per_s": "displacements per atom per second",
                    "dpa": "dimensionless NRT displacements per atom",
                },
            });
            // only a table-2 file adds keys: a table-1 run's ledger is unchanged
            if let Some(recoil) = prepared.table.recoil_ledger() {
                damage_ledger["recoil"] = recoil;
                // where each covered element's energy came from; table 1 always takes the spec's
                damage_ledger["displacement_energy_source"] =
                    serde_json::json!(plan.energy_sources());
            }
            ledger
                .as_object_mut()
                .expect("ledger is an object")
                .insert("damage".into(), damage_ledger);
        }
        self.ledger_power(
            &mut ledger,
            steps,
            has_power,
            kerma_loaded,
            kerma_uncovered,
            kerma_damage_uncovered,
        );
        self.ledger_shielding(&mut ledger, spec, shield_plan);
        if spec.options.gas {
            ledger.as_object_mut().expect("ledger is an object").insert(
                "gas".into(),
                serde_json::json!({
                    "table_version": gas::TABLE_VERSION,
                    "uncovered": &led.gas_uncovered,
                    "missing_light_states": self
                        .gas_missing_light_states
                        .iter()
                        .map(|(z, l)| name_of(*z, *l))
                        .collect::<Vec<_>>(),
                }),
            );
        }
        if let Some(options) = &spec.options.fission {
            ledger.as_object_mut().expect("ledger is an object").insert(
                "fission".into(),
                serde_json::json!({
                    "energy_per_fission_MeV": options.energy_per_fission_MeV,
                    "heavy_metal_min_Z": fission_count::HEAVY_METAL_MIN_Z,
                    "initial_heavy_metal_atoms_per_g": heavy_metal.atoms_per_g,
                    "heavy_metal_isotopes_without_mass": heavy_metal
                        .without_mass
                        .iter()
                        .map(|(za, liso)| name_of(*za, *liso))
                        .collect::<Vec<_>>(),
                    "model": "fissions = integral over the schedule of (MT=18 reaction rate per atom x population), flux-scaled per step, plus one per spontaneous-fission decay (lambda x SF branching x population), whether or not the state has yield data; every MT=18 row counts, including those with no fission yields; burnup_percent = 100 x fissions / initial atoms with Z >= 90; burnup_MWd_per_kg_hm = fissions x energy_per_fission / initial heavy-metal mass, with heavy-metal mass from the decay evaluation's AWR; the count is the rate integral, not FISPACT-II's change in the number of fissionable nuclides",
                }),
            );
        }
        self.ledger_spontaneous(&mut ledger, ch, &active_fission_parents);
        self.ledger_uncertainty(&mut ledger, spec, uncertainty_runtime);
        Ok(ledger)
    }
}
