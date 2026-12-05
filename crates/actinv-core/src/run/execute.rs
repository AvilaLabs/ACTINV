//! Executing a run against a `PreparedRun`: the step loop, solves, outputs and result assembly.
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
        let library_sha = &self.library_sha;
        let idx_path = &self.index_path;
        let index_sha = &self.index_sha;
        let decay_primary_sha = &self.decay_primary_sha;
        let decay_fallback_sha = &self.decay_fallback_sha;
        let decay_overrides_sha = &self.decay_overrides_sha;
        let decay_overrides_applied = &self.decay_overrides_applied;
        let response = &self.response;
        let response_sha = &self.response_sha;
        let lib = &self.library;
        let idxj = &self.index;
        let lib_targets = &self.library_targets;
        let n_fallback = self.decay_nuclides_from_fallback;
        let ch = &self.chain;
        let decay_only = lib.is_absent();
        // ---- P43 option perturbations (nonlinear sampling). These are
        // ordinary spec options, so perturbed samples share one prepared
        // run: the maps are applied to a scaled view of the decay data
        // and to the effective yields, never to the prepared inputs.
        let mut decay_factors: BTreeMap<(i32, i32), f64> = spec
            .options
            .decay_scale
            .iter()
            .flatten()
            .map(|(name, factor)| {
                let key = match actinv_data::composition::material_key(name) {
                    Ok(actinv_data::composition::MaterialKey::Nuclide { za, liso, .. }) => {
                        (za, liso)
                    }
                    _ => {
                        return Err(format!(
                            "decay_scale key '{name}' must be an explicit nuclide"
                        ))
                    }
                };
                if !factor.is_finite() || *factor <= 0.0 {
                    return Err(format!("decay_scale['{name}'] must be finite and positive"));
                }
                Ok((key, *factor))
            })
            .collect::<Result<_, String>>()?;
        // ---- named half-life overrides (P124, OVER ALAM/ADLAM). A new half-life replaces the
        // datum exactly as a decay_scale factor of (datum / new) would, so it rides the same
        // scaled decay view; `half_life_uncertainty` replaces the decay channel's relative sigma.
        let mut override_ledger: Vec<serde_json::Value> = Vec::new();
        let mut decay_relative_overrides: BTreeMap<(i32, i32), f64> = BTreeMap::new();
        for item in &spec.overrides {
            let key = match item.kind.as_str() {
                "half_life" | "half_life_uncertainty" => {
                    crate::overrides::nuclide_key(&item.nuclide)?
                }
                _ => continue,
            };
            let datum = self.nuclides.get(&key).ok_or_else(|| {
                format!(
                    "override {} '{}' names a nuclide absent from the decay data",
                    item.kind, item.nuclide
                )
            })?;
            if datum.lambda() <= 0.0 {
                return Err(format!(
                    "override {} '{}' names a stable nuclide",
                    item.kind, item.nuclide
                ));
            }
            if item.kind == "half_life" {
                let seconds = item.half_life_seconds()?;
                *decay_factors.entry(key).or_insert(1.0) *= datum.half_life / seconds;
                override_ledger.push(serde_json::json!({
                    "nuclide": item.nuclide,
                    "kind": item.kind,
                    "value": item.value,
                    "units": item.units,
                    "half_life_s": seconds,
                    "library_half_life_s": datum.half_life,
                }));
            } else {
                decay_relative_overrides.insert(key, item.value);
                override_ledger.push(serde_json::json!({
                    "nuclide": item.nuclide,
                    "kind": item.kind,
                    "relative_standard_uncertainty": item.value,
                }));
            }
        }
        let yield_factors: BTreeMap<(i32, i32, i32, i32), f64> = spec
            .options
            .yield_scale
            .iter()
            .flatten()
            .map(|(name, factor)| {
                let (parent_raw, product_raw) = name.split_once(':').ok_or_else(|| {
                    format!("yield_scale key '{name}' must be '<parent>:<product>' nuclide names")
                })?;
                let parse = |raw: &str| match actinv_data::composition::material_key(raw) {
                    Ok(actinv_data::composition::MaterialKey::Nuclide { za, liso, .. }) => {
                        Ok((za, liso))
                    }
                    _ => Err(format!(
                        "yield_scale key '{raw}' must be an explicit nuclide"
                    )),
                };
                if !factor.is_finite() || *factor <= 0.0 {
                    return Err(format!("yield_scale['{name}'] must be finite and positive"));
                }
                let (pza, pliso) = parse(parent_raw)?;
                let (dza, dliso) = parse(product_raw)?;
                Ok(((pza, pliso, dza, dliso), *factor))
            })
            .collect::<Result<_, String>>()?;
        // Without decay_scale the prepared table is used as is; cloning it cost ~10 ms per mesh
        // cell (P81).
        let mut nuclides_scaled = (!decay_factors.is_empty()).then(|| self.nuclides.clone());
        for (key, factor) in &decay_factors {
            match ch.index.get(key) {
                None => {
                    return Err(format!(
                        "decay_scale nuclide '{}' is not in the decay chain",
                        name_of(key.0, key.1)
                    ))
                }
                Some(&i) if ch.lambda[i] <= 0.0 => {
                    return Err(format!(
                        "decay_scale nuclide '{}' is stable",
                        name_of(key.0, key.1)
                    ))
                }
                _ => {}
            }
            if let Some(nu) = nuclides_scaled
                .as_mut()
                .and_then(|table| table.get_mut(key))
            {
                nu.half_life /= *factor;
            }
        }
        let nuclides = nuclides_scaled.as_ref().unwrap_or(&self.nuclides);
        let decay_edges: Vec<(usize, usize, f64)> = if decay_factors.is_empty() {
            ch.decay.clone()
        } else {
            let col_factors: HashMap<usize, f64> = decay_factors
                .iter()
                .filter_map(|(key, factor)| ch.index.get(key).map(|&i| (i, *factor)))
                .collect();
            ch.decay
                .iter()
                .map(|&(r, c, v)| (r, c, v * col_factors.get(&c).copied().unwrap_or(1.0)))
                .collect()
        };
        // Effective per-state decay constants. Derivative directions are
        // stored as edge_value / lambda_parent: with scaled edges
        // (v_eff = f * v_nom) the scaled lambda keeps the entries exact
        // branching weights (v_eff / lambda_eff = v_nom / lambda_nom).
        let lambda_eff: Vec<f64> = if decay_factors.is_empty() {
            ch.lambda.clone()
        } else {
            let mut l = ch.lambda.clone();
            for (key, factor) in &decay_factors {
                if let Some(&i) = ch.index.get(key) {
                    l[i] *= *factor;
                }
            }
            l
        };
        // A decay-only run (P124) has no library groups to agree with.
        if !decay_only {
            // the solver's flux: the supplied groups, or `spectrum.rebin`'s conversion onto the
            // library's structure
            let spectrum_groups = physical.flux.values().len();
            if lib.group_count() != spectrum_groups {
                if spec.spectrum.is_placeholder() {
                    return Err(format!(
                        "spectrum is required when a library is given: the spec declares no \
                         spectrum, and activation library '{}' has {} groups",
                        self.library_path,
                        lib.group_count()
                    ));
                }
                return Err(format!(
                    "spectrum has {} groups but activation library has {}",
                    spectrum_groups,
                    lib.group_count()
                ));
            }
            let declared_boundaries = match &spec.spectrum.rebin {
                // the conversion's destination is the named structure
                Some(_) => GroupStructure::resolve_named(&spec.spectrum.structure)?
                    .map(|destination| destination.boundaries_ev),
                None => spec.spectrum.boundaries_eV.clone(),
            };
            if let Some(boundaries) = &declared_boundaries {
                if boundaries.len() != lib.boundaries_ev().len()
                    || boundaries
                        .iter()
                        .zip(lib.boundaries_ev())
                        .any(|(declared, stored)| {
                            (declared - stored).abs()
                                > 1e-12 * declared.abs().max(stored.abs()).max(1.0)
                        })
                {
                    return Err(
                        "custom spectrum boundaries do not match the activation library boundaries"
                            .into(),
                    );
                }
            }
        }
        // ---- material
        let composition_total: f64 = spec.material.composition.values().sum();
        let (bulk_inv, cdiag) = composition::material_atoms_per_gram(
            &spec.material.composition,
            &spec.material.basis,
            nuclides,
        )?;
        let material_mass_fractions = if response.is_some() {
            composition::material_mass_fractions(
                &spec.material.composition,
                &spec.material.basis,
                nuclides,
            )?
        } else {
            BTreeMap::new()
        };
        let phi = physical.flux.values();
        lib.validate_flux(phi)?;
        // ---- self-shielding (P19): the plan is fixed once per run — effective
        // dilution comes from the declared material composition, not evolved
        // inventories, and the spec temperature selects the table row.
        let shield_plan = match &self.shielding {
            Some(prepared) => {
                if let Some(table) = &prepared.table {
                    if table.boundaries_eV() != lib.boundaries_ev() {
                        return Err(
                            "self-shielding table boundaries_eV do not match the activation library boundaries"
                                .into(),
                        );
                    }
                }
                Some(crate::shielding::ShieldPlan::build(
                    prepared.table.as_ref(),
                    prepared.geometry.as_ref(),
                    prepared.mixture.as_ref(),
                    &prepared.options,
                    &bulk_inv,
                    lib.boundaries_ev(),
                    spec.material.density_g_cm3,
                    self.temperature_K.get(),
                    spec.options.require_shielding_complete,
                )?)
            }
            None => None,
        };
        let fixed_fission_energy_ev = physical.fixed_fission_energy.map(|energy| energy.get());
        let selected_yields = self.select_fission_yields(
            spec,
            fixed_fission_energy_ev,
            lib,
            lib_targets,
            phi,
            &yield_factors,
        )?;
        let effective_fission_yields = selected_yields.effective;
        let fission_yield_selection = selected_yields.selection;
        let mut fission_yield_weights = selected_yields.weights;
        for &(pza, pliso, ..) in yield_factors.keys() {
            if !effective_fission_yields.contains_key(&(pza, pliso)) {
                return Err(format!(
                    "yield_scale parent '{}' has no effective fission yields",
                    name_of(pza, pliso)
                ));
            }
        }
        let mut led = RateLedger::default();
        // P153: parents with a yield file that `fission_yields.parents` deselects send their fission to leakage
        if spec.fission_yields.parents.is_some() {
            led.fission_unselected_parents = self
                .fission_yields
                .keys()
                .copied()
                .filter(|&parent| !spec.fission_yields.selects(parent))
                .collect();
        }
        // FISPACT-II DEPLETION: the initial nuclides the table follows, and the loss rows the
        // rate assembly records for them (the solver's own collapsed rates; nothing is
        // recomputed). Present only when `summary.depletion` is true.
        let want_depletion = spec
            .summary
            .as_ref()
            .is_some_and(|options| options.depletion);
        let depletion_columns: Vec<(usize, (i32, i32), f64)> = if want_depletion {
            bulk_inv
                .iter()
                .filter(|(_, atoms)| **atoms > 0.0)
                .filter_map(|(&key, &atoms)| ch.index.get(&key).map(|&column| (column, key, atoms)))
                .collect()
        } else {
            Vec::new()
        };
        if want_depletion {
            led.record_loss_columns = Some(depletion_columns.iter().map(|c| c.0).collect());
        }
        let rate_scales: Option<std::collections::HashMap<usize, f64>> = spec
            .options
            .rate_scale
            .as_ref()
            .map(|m| {
                m.iter()
                    .map(|(k, v)| {
                        let row = k
                            .parse::<usize>()
                            .map_err(|_| format!("rate_scale key '{k}' is not a row index"))?;
                        if !v.is_finite() || *v <= 0.0 {
                            return Err(format!("rate_scale['{k}'] must be finite and positive"));
                        }
                        if row >= lib.rows().len() {
                            return Err(format!("rate_scale row {row} out of range"));
                        }
                        Ok((row, *v))
                    })
                    .collect()
            })
            .transpose()?;
        // ---- named cross-section overrides (P124, OVER ACROSS): a view over the library that
        // substitutes the named rows' collapsed values, so rates, optical depth and mode
        // selection all see the same number.
        let cross_overrides =
            crate::overrides::resolve_cross_sections(&spec.overrides, lib.rows(), lib_targets)?;
        if !cross_overrides.is_empty() {
            if spec.uncertainty.is_some() {
                return Err("cross-section overrides cannot be combined with uncertainty".into());
            }
            if shield_plan.is_some() && cross_overrides.has_absolute() {
                return Err(
                    "override cross_section cannot be combined with self_shielding; \
                     use cross_section_scale"
                        .into(),
                );
            }
        }
        let override_view = (!cross_overrides.is_empty())
            .then(|| crate::overrides::OverriddenLibrary::new(lib, &cross_overrides));
        if let Some(view) = &override_view {
            // the base spectrum is checked below, once it is known that a step irradiates with it
            for entry in &cross_overrides.entries {
                let (before, after) = view.before_after(entry, phi);
                override_ledger.push(serde_json::json!({
                    "nuclide": entry.nuclide,
                    "kind": entry.kind,
                    "mt": entry.mt,
                    "value": entry.value,
                    "library_rows": entry.rows,
                    "base_spectrum_collapsed_barns_before": before,
                    "base_spectrum_collapsed_barns_after": after,
                }));
            }
        }
        let reaction_assembly = if spec.uncertainty.is_some() {
            chain::reaction_rates_with_derivatives(
                lib,
                lib_targets,
                phi,
                ch,
                &effective_fission_yields,
                &mut led,
                shield_plan.as_ref(),
                rate_scales.as_ref(),
                spec.options.gas,
            )
        } else {
            let batched = cell_collapse
                .filter(|cell| {
                    cell.phi.len() == phi.len()
                        && cell
                            .phi
                            .iter()
                            .zip(phi)
                            .all(|(a, b)| a.to_bits() == b.to_bits())
                })
                .map(|cell| BatchedView {
                    base: lib,
                    phi,
                    cell,
                });
            let triplets = match (&override_view, &batched) {
                (Some(view), _) => chain::reaction_rates(
                    view,
                    lib_targets,
                    phi,
                    ch,
                    &effective_fission_yields,
                    &mut led,
                    shield_plan.as_ref(),
                    rate_scales.as_ref(),
                    spec.options.gas,
                ),
                (None, Some(view)) => chain::reaction_rates(
                    view,
                    lib_targets,
                    phi,
                    ch,
                    &effective_fission_yields,
                    &mut led,
                    shield_plan.as_ref(),
                    rate_scales.as_ref(),
                    spec.options.gas,
                ),
                (None, None) => chain::reaction_rates(
                    lib,
                    lib_targets,
                    phi,
                    ch,
                    &effective_fission_yields,
                    &mut led,
                    shield_plan.as_ref(),
                    rate_scales.as_ref(),
                    spec.options.gas,
                ),
            };
            chain::ReactionAssembly {
                yield_derivatives: Vec::new(),
                triplets,
                derivatives: Vec::new(),
            }
        };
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
        // ---- per-step spectra (P42): each step may override the base
        // spectrum; distinct override spectra collapse once each on the
        // groupwise rows (multi-spectrum specs never take the pre-collapsed
        // library path) and map back to their declaring steps.
        //
        // Schedule library overrides (`Step.library`) ride the same mechanism: a step on another library always
        // owns an extra spectrum entry, tagged with that library's slot, because its rates are collapsed from
        // that library's rows. Every library shares the decay chain, so the rate triplets are over the same
        // state indices and the state vector crosses a switch unchanged.
        let has_step_library = !self.step_libraries.is_empty();
        if let Some(feature) = spec.step_library_conflict() {
            return Err(format!(
                "schedule step library overrides cannot be combined with {feature}"
            ));
        }
        let (_, step_contexts) = spec.resolve_step_libraries()?;
        let mut step_spectrum_id: Vec<Option<usize>> = Vec::with_capacity(sched.len());
        let mut extra_spectra: Vec<&[f64]> = Vec::new();
        // The library slot each extra spectrum collapses against (None = base library); parallel to extra_spectra.
        let mut extra_libraries: Vec<Option<usize>> = Vec::new();
        for (si, step) in sched.iter().enumerate() {
            if let Some(sf) = &step.spectrum_flux {
                let vals: &[f64] = sf.values();
                if let Some(slot) = step.library {
                    // ensure_compatible matched the prepared libraries to this spec's, so the slot exists.
                    let step_library = &self.step_libraries[slot];
                    let declared = step_contexts[si].spectrum.ok_or_else(|| {
                        format!(
                            "schedule step {} on a library override has no spectrum",
                            si + 1
                        )
                    })?;
                    if step_library.library.group_count() != vals.len() {
                        return Err(format!(
                            "schedule step {} spectrum has {} groups but activation library '{}' has {}",
                            si + 1,
                            vals.len(),
                            step_library.reference.path,
                            step_library.library.group_count()
                        ));
                    }
                    if group_structure_mismatch(
                        Some(&declared.structure),
                        step_library.group_structure.as_deref(),
                    ) {
                        return Err(format!(
                            "schedule step {} spectrum group structure '{}' does not match activation-library group structure '{}'",
                            si + 1,
                            declared.structure,
                            step_library.group_structure.as_deref().unwrap_or_default()
                        ));
                    }
                    if let Some(boundaries) = &declared.boundaries_eV {
                        let stored = step_library.library.boundaries_ev();
                        if boundaries.len() != stored.len()
                            || boundaries.iter().zip(stored).any(|(declared, stored)| {
                                (declared - stored).abs()
                                    > 1e-12 * declared.abs().max(stored.abs()).max(1.0)
                            })
                        {
                            return Err(format!(
                                "schedule step {} spectrum boundaries do not match activation library '{}'",
                                si + 1,
                                step_library.reference.path
                            ));
                        }
                    }
                    step_library.library.validate_flux(vals)?;
                }
                let id = if step.library.is_none() && vals == phi {
                    None
                } else {
                    let pos = (0..extra_spectra.len())
                        .find(|&i| extra_libraries[i] == step.library && extra_spectra[i] == vals);
                    let pos = match pos {
                        Some(p) => p,
                        None => {
                            if step.library.is_none() {
                                lib.validate_flux(vals)?;
                            }
                            extra_spectra.push(vals);
                            extra_libraries.push(step.library);
                            extra_spectra.len() - 1
                        }
                    };
                    Some(pos)
                };
                step_spectrum_id.push(id);
            } else if step.library.is_some() {
                return Err(format!(
                    "schedule step {} on a library override has no spectrum",
                    si + 1
                ));
            } else {
                step_spectrum_id.push(None);
            }
        }
        // An absolute cross-section override needs the reaction to collapse to a positive value
        // under every spectrum an irradiating step uses; a cooling step never reads the cross
        // section, so its spectrum is not checked.
        let step_irradiates =
            |step: &PhysicalStep| step.multiplier().get() > 0.0 || step.power_w_per_g.is_some();
        let mut extra_irradiated = vec![false; extra_spectra.len()];
        let mut base_irradiated = false;
        for (step, id) in sched.iter().zip(&step_spectrum_id) {
            if step_irradiates(step) {
                match id {
                    Some(id) => extra_irradiated[*id] = true,
                    None => base_irradiated = true,
                }
            }
        }
        if let (Some(view), true) = (&override_view, base_irradiated) {
            view.check_spectrum(phi)?;
        }
        // ---- kerma and power (P126): the heating table, the heating of one atom under each
        // spectrum, and for power-driven steps the start-of-run flux amplitude that pruning and
        // the burnup-mode decision need before the schedule is solved. The step loop
        // renormalizes the flux from the evolving composition; the estimate only sizes the
        // reaction graph.
        let kerma_loaded = match &spec.kerma {
            Some(options) => Some(LoadedKerma::load(
                options,
                spec.projectile.name(),
                lib.boundaries_ev(),
            )?),
            None => None,
        };
        // Heating is summed over chain states, so coverage is judged there: a composition isotope
        // with no decay record is not a chain state and heats nothing, whatever row matches it.
        let kerma_uncovered: Vec<String> = match &kerma_loaded {
            Some(loaded) => bulk_inv
                .keys()
                .filter(|&&(za, liso)| {
                    !ch.index.contains_key(&(za, liso)) || !loaded.table.covers(za, liso)
                })
                .map(|(za, liso)| name_of(*za, *liso))
                .collect(),
            None => Vec::new(),
        };
        // Chain-state composition nuclides with a heating row but no damage-energy row add nothing
        // to the damage-energy figure; listed only when the table carries damage rows at all.
        let kerma_damage_uncovered: Option<Vec<String>> = kerma_loaded
            .as_ref()
            .filter(|loaded| loaded.table.has_damage_energy())
            .map(|loaded| {
                bulk_inv
                    .keys()
                    .filter(|&&(za, liso)| {
                        ch.index.contains_key(&(za, liso))
                            && loaded.table.covers(za, liso)
                            && !loaded.table.covers_damage_energy(za, liso)
                    })
                    .map(|(za, liso)| name_of(*za, *liso))
                    .collect()
            });
        if let Some(loaded) = &kerma_loaded {
            if loaded.options.require_complete && !kerma_uncovered.is_empty() {
                let absent_note = if bulk_inv.keys().any(|key| !ch.index.contains_key(key)) {
                    " (a nuclide with no decay record is not a chain state and contributes no heating)"
                } else {
                    ""
                };
                return Err(format!(
                    "kerma: material nuclides lack table coverage: {}{absent_note}",
                    kerma_uncovered.join(", ")
                ));
            }
        }
        let kerma_terms: Vec<Vec<KermaTerm>> = match &kerma_loaded {
            Some(loaded) => std::iter::once(phi)
                .chain(extra_spectra.iter().copied())
                .map(|spectrum| kerma_terms_for(&loaded.table, &ch.keys, spectrum))
                .collect(),
            None => Vec::new(),
        };
        let has_power = sched.iter().any(|step| step.power_w_per_g.is_some());
        if has_power {
            if kerma_loaded.is_none() {
                return Err("power-driven schedule steps require a kerma section".into());
            }
            if spec.uncertainty.is_some() {
                return Err(
                    "power-driven schedule steps cannot be combined with uncertainty".into(),
                );
            }
            // The fission count and the routes analysis each run one matrix per step; a power step
            // is solved as several sub-intervals at different multipliers.
            if spec.options.fission.is_some() {
                return Err(
                    "power-driven schedule steps cannot be combined with options.fission".into(),
                );
            }
            if spec.pathways.is_some() {
                return Err("power-driven schedule steps cannot be combined with pathways".into());
            }
        }
        if spec.pathways.is_some() && sched.iter().any(|step| !step.partition.is_empty()) {
            return Err("schedule partition cannot be combined with pathways".into());
        }
        let mut estimated_multiplier: Vec<Option<f64>> = vec![None; sched.len()];
        let sched_estimated: Vec<PhysicalStep>;
        let sched: &[PhysicalStep] = if has_power {
            let mut resolved = Vec::with_capacity(sched.len());
            for (si, step) in sched.iter().enumerate() {
                match step.power_w_per_g {
                    Some(target) => {
                        let terms = &kerma_terms[step_spectrum_id[si].map_or(0, |id| id + 1)];
                        let heating_per_unit: f64 = terms
                            .iter()
                            .map(|term| {
                                term.watts_per_atom * bulk.get(&term.state).copied().unwrap_or(0.0)
                            })
                            .sum();
                        if !heating_per_unit.is_finite() || heating_per_unit <= 0.0 {
                            return Err(format!(
                                "schedule step {}: the starting material has no kerma heating under \
                                 this step's spectrum, so a power target cannot set a flux",
                                si + 1
                            ));
                        }
                        let estimate = target / heating_per_unit;
                        estimated_multiplier[si] = Some(estimate);
                        resolved.push(
                            step.with_multiplier(
                                FluxMultiplier::new(estimate).map_err(|error| {
                                    format!("schedule step {}: {error}", si + 1)
                                })?,
                            ),
                        );
                    }
                    None => resolved.push(step.clone()),
                }
            }
            sched_estimated = resolved;
            &sched_estimated
        } else {
            sched
        };
        let mut react_extra: Vec<Vec<(usize, usize, f64)>> = Vec::new();
        // Extra spectra carry their own derivative sets under uncertainty: a
        // row's tangent direction is the collapse of its derivative edges under
        // that step's spectrum.
        let mut react_extra_assembly: Vec<chain::ReactionAssembly> = Vec::new();
        // The first collapse's ledger of each overriding library, emitted under `ledger.step_libraries`.
        let mut step_library_ledgers: Vec<Option<RateLedger>> =
            self.step_libraries.iter().map(|_| None).collect();
        // Per-atom fission rates under each override spectrum, for the opt-in fission count.
        let mut fission_rates_extra: Vec<BTreeMap<usize, f64>> = Vec::new();
        // Loss rates of the depletion table's nuclides under each override spectrum.
        let mut loss_rates_extra: Vec<Vec<chain::LossRate>> = Vec::new();
        // 1-based steps that use a spectrum (None = the base spectrum, Some(i) = extra spectrum i)
        let spectrum_steps = |id: Option<usize>| -> Vec<usize> {
            (0..sched.len())
                .filter(|&si| step_spectrum_id[si] == id)
                .map(|si| si + 1)
                .collect()
        };
        for entry in fission_yield_weights.iter_mut() {
            entry["spectrum"] = 0.into();
            entry["steps"] = serde_json::json!(spectrum_steps(None));
            entry["library_slot"] = serde_json::Value::Null;
        }
        for (extra_index, (extra_phi, extra_slot)) in
            extra_spectra.iter().zip(&extra_libraries).enumerate()
        {
            let (extra_lib, extra_targets): (&ActivationLibrary, &[(i32, i32)]) = match extra_slot {
                Some(slot) => (
                    &self.step_libraries[*slot].library,
                    self.step_libraries[*slot].library_targets.as_slice(),
                ),
                None => (lib, lib_targets.as_slice()),
            };
            // P153 rate_weighted: the mix depends on the spectrum, so each extra spectrum selects its own yields
            let extra_selected = if spec.fission_yields.energy == "rate_weighted" {
                let selected = self.select_fission_yields(
                    spec,
                    fixed_fission_energy_ev,
                    extra_lib,
                    extra_targets,
                    extra_phi,
                    &yield_factors,
                )?;
                for entry in &selected.weights {
                    let mut entry = entry.clone();
                    entry["spectrum"] = (extra_index + 1).into();
                    entry["steps"] = serde_json::json!(spectrum_steps(Some(extra_index)));
                    entry["library_slot"] = serde_json::json!(extra_slot);
                    fission_yield_weights.push(entry);
                }
                Some(selected)
            } else {
                None
            };
            let extra_fission_yields = extra_selected
                .as_ref()
                .map_or(&effective_fission_yields, |selected| &selected.effective);
            // a throwaway ledger per extra collapse: the base ledger already
            // recorded the channel universe; these calls only differ in phi
            let mut scratch = RateLedger {
                record_loss_columns: led.record_loss_columns.clone(),
                ..RateLedger::default()
            };
            if spec.uncertainty.is_some() {
                let assembly = chain::reaction_rates_with_derivatives(
                    extra_lib,
                    extra_targets,
                    extra_phi,
                    ch,
                    extra_fission_yields,
                    &mut scratch,
                    shield_plan.as_ref(),
                    rate_scales.as_ref(),
                    spec.options.gas,
                );
                react_extra.push(assembly.triplets.clone());
                react_extra_assembly.push(assembly);
            } else if let Some(view) = &override_view {
                if extra_irradiated[extra_index] {
                    view.check_spectrum(extra_phi)?;
                }
                react_extra.push(chain::reaction_rates(
                    view,
                    lib_targets,
                    extra_phi,
                    ch,
                    extra_fission_yields,
                    &mut scratch,
                    shield_plan.as_ref(),
                    rate_scales.as_ref(),
                    spec.options.gas,
                ));
            } else {
                react_extra.push(chain::reaction_rates(
                    extra_lib,
                    extra_targets,
                    extra_phi,
                    ch,
                    extra_fission_yields,
                    &mut scratch,
                    shield_plan.as_ref(),
                    rate_scales.as_ref(),
                    spec.options.gas,
                ));
            }
            fission_rates_extra.push(std::mem::take(&mut scratch.fission_rate_per_atom));
            loss_rates_extra.push(std::mem::take(&mut scratch.loss_rates));
            if let Some(slot) = extra_slot {
                if step_library_ledgers[*slot].is_none() {
                    step_library_ledgers[*slot] = Some(scratch);
                }
            }
        }
        let flux_weighted_time_s: f64 = sched
            .iter()
            .map(|step| (step.duration() * step.multiplier()).get())
            .sum();
        let mut burnup_optical_depth: BTreeMap<usize, f64> = BTreeMap::new();
        if has_step_library {
            // Each step depletes under its own library's rates, so the depth is summed step by step instead of
            // scaling the base rates by the whole schedule's flux-weighted time.
            for (si, step) in sched.iter().enumerate() {
                let step_time_s = (step.duration() * step.multiplier()).get();
                let step_react = match step_spectrum_id[si] {
                    Some(id) => &react_extra[id],
                    None => &react,
                };
                for (r, c, v) in step_react {
                    if *r == *c && *v < 0.0 {
                        *burnup_optical_depth.entry(*c).or_insert(0.0) += -v * step_time_s;
                    }
                }
            }
        } else {
            for (r, c, v) in &react {
                if *r == *c && *v < 0.0 {
                    *burnup_optical_depth.entry(*c).or_insert(0.0) += -v * flux_weighted_time_s;
                }
            }
        }
        // Product-column optical depth: the scale on which a flux
        // re-normalisation stops being linear — second-hop capture along
        // a product chain contributes at order (product depth)^2, so the
        // linear-scaling certificate bounds the correction by this depth.
        let mut product_optical_depth_max = 0.0f64;
        let mut product_optical_depth_nuclide = None;
        for (index, optical_depth) in burnup_optical_depth {
            let fraction = -(-optical_depth).exp_m1();
            if bulk.contains_key(&index) {
                if optical_depth > led.burnup_optical_depth_max {
                    led.burnup_optical_depth_max = optical_depth;
                    led.burnup_fraction_max = fraction;
                    led.burnup_nuclide = Some(ch.keys[index]);
                }
            } else if optical_depth > product_optical_depth_max {
                product_optical_depth_max = optical_depth;
                product_optical_depth_nuclide = Some(ch.keys[index]);
            }
        }
        // A partition (P124) removes bulk atoms mid-run; the trace formulation holds the bulk
        // undepleted, so a partition schedule always solves the full coupled system.
        let has_partition = sched.iter().any(|step| !step.partition.is_empty());
        // P133: the trace reservoir is constant, so a bulk nuclide that decays appreciably over the
        // schedule (an activated restart inventory) needs the coupled system just as burn-up does.
        // Decay depth uses the effective lambda (decay_scale and half-life overrides included).
        let schedule_time_s: f64 = sched.iter().map(|step| step.duration().get()).sum();
        let mut bulk_decay_fraction_max = 0.0f64;
        let mut bulk_decay_nuclide = None;
        for &(r, c, v) in &decay_edges {
            if r == c && v < 0.0 && bulk.contains_key(&c) {
                let fraction = -(v * schedule_time_s).exp_m1();
                if fraction > bulk_decay_fraction_max {
                    bulk_decay_fraction_max = fraction;
                    bulk_decay_nuclide = Some(ch.keys[c]);
                }
            }
        }
        let bulk_decays = bulk_decay_fraction_max >= 1e-6;
        let mode = match spec.options.mode.as_str() {
            "auto" if has_partition || bulk_decays => "coupled",
            "auto" => {
                if led.burnup_fraction_max < 1e-6 {
                    "trace"
                } else {
                    "coupled"
                }
            }
            m => m,
        }
        .to_string();
        // the partition changed the formulation only when `auto` would otherwise have run trace
        let partition_forced_coupled = has_partition
            && spec.options.mode == "auto"
            && !bulk_decays
            && led.burnup_fraction_max < 1e-6;
        if bulk_decays && mode == "trace" {
            let (za, liso) = bulk_decay_nuclide.expect("set with the fraction");
            return Err(format!(
                "options.mode 'trace' holds the initial material constant, but {} decays by a fraction of \
                 {bulk_decay_fraction_max:.3e} over the schedule; use 'coupled' or 'auto'",
                name_of(za, liso)
            ));
        }
        if has_partition && mode == "trace" {
            return Err(
                "schedule partition is not supported with options.mode 'trace': the trace \
                 formulation holds the bulk material undepleted; use 'coupled' or 'auto'"
                    .into(),
            );
        }
        // ---- feed/removal (P23): per-step boundary sources and first-order sinks.
        // Feed becomes a unit-state source edge, exactly like a constant bulk production term.
        // Removal becomes a first-order edge into the dedicated `removed` sink plus a diagonal
        // loss. Reservoir nuclides in trace mode are exempt from removal: the trace formulation
        // defines them as undepleted constants, and the ledger names every exemption.
        let has_feed = sched.iter().any(|step| !step.feed.is_empty());
        let has_removal = sched.iter().any(|step| !step.removal.is_empty());
        // a partition's removed atoms go to the same sink as first-order removal
        let has_sink = has_removal || has_partition;
        let removed = has_sink.then_some(ch.n);
        let n_total = ch.n + usize::from(has_sink);
        let mut step_feed: Vec<Vec<(usize, usize, f64)>> = Vec::with_capacity(sched.len());
        let mut feed_states: std::collections::HashSet<usize> = Default::default();
        for (si, step) in sched.iter().enumerate() {
            let mut edges = Vec::with_capacity(step.feed.len());
            for &(key, rate) in step.feed.iter() {
                let state = ch.index.get(&key).copied().ok_or_else(|| {
                    format!(
                        "schedule step {} feeds {}_{} which is absent from the decay chain",
                        si + 1,
                        key.0,
                        key.1
                    )
                })?;
                feed_states.insert(state);
                edges.push((state, ch.unit, rate));
            }
            step_feed.push(edges);
        }
        // Reservoir nuclides that are explicitly fed carry their fed population in a real tracked
        // state while the constant reservoir keeps producing through the unit source. A reservoir
        // nuclide that is also produced from a tracked (non-bulk) precursor gets the same hybrid
        // treatment: its constant bulk amount still sources through the unit state, and the atoms
        // arriving from the precursor accumulate in the tracked state and react further. Without
        // this that production had no destination and was dropped unledgered, which broke
        // composition superposition in trace mode (P75b: Co-59 from Fe-59, V-51 from Ti-51).
        // Production from one reservoir nuclide into another (Ca-40(n,p)K-40 in concrete) is
        // likewise tracked rather than dropped: trace mode approximates only the constancy of the
        // bulk, not the absence of production into nuclides that happen to be bulk.
        let mut tracked_reservoir: std::collections::HashSet<usize> = feed_states
            .iter()
            .copied()
            .filter(|state| bulk.contains_key(state))
            .collect();
        if mode == "trace" {
            for &(r, c, _) in decay_edges
                .iter()
                .chain(react.iter())
                .chain(react_extra.iter().flat_map(|edges| edges.iter()))
            {
                if r != c && bulk.contains_key(&r) {
                    tracked_reservoir.insert(r);
                }
            }
        }
        let mut step_removal: Vec<Vec<(usize, usize, f64)>> = Vec::with_capacity(sched.len());
        let mut removal_reservoir_exempt: Vec<String> = Vec::new();
        for (si, step) in sched.iter().enumerate() {
            let mut edges = Vec::new();
            for (selector, rate) in &step.removal {
                let targets: Vec<usize> = match selector {
                    crate::spec::RemovalSelector::Nuclide(za, liso) => {
                        vec![ch.index.get(&(*za, *liso)).copied().ok_or_else(|| {
                            format!(
                                "schedule step {} removes {}_{} which is absent from the decay chain",
                                si + 1,
                                za,
                                liso
                            )
                        })?]
                    }
                    crate::spec::RemovalSelector::Element(z) => ch
                        .keys
                        .iter()
                        .enumerate()
                        .filter(|(_, key)| key.0 / 1000 == *z)
                        .map(|(index, _)| index)
                        .collect(),
                };
                if targets.is_empty() {
                    return Err(format!(
                        "schedule step {} removal selects no chain nuclides",
                        si + 1
                    ));
                }
                for target in targets {
                    if mode == "trace"
                        && bulk.contains_key(&target)
                        && !feed_states.contains(&target)
                    {
                        let name = name_of(ch.keys[target].0, ch.keys[target].1);
                        if !removal_reservoir_exempt.contains(&name) {
                            removal_reservoir_exempt.push(name);
                        }
                        continue;
                    }
                    let sink = removed.expect("removal implies the sink state exists");
                    edges.push((sink, target, *rate));
                    edges.push((target, target, -*rate));
                }
            }
            step_removal.push(edges);
        }
        // ---- damage (P23): coverage is fixed once the material and table are both known;
        // the per-step fold uses each step's target inventories (reservoir or evolved).
        let damage_plan = match &self.damage {
            Some(prepared) => {
                if prepared.table.boundaries_eV() != lib.boundaries_ev() {
                    return Err(
                        "damage table boundaries_eV do not match the activation library boundaries"
                            .into(),
                    );
                }
                Some(prepared.table.plan(
                    &bulk_inv,
                    &prepared.options.displacement_energy_eV,
                    prepared.options.require_complete,
                )?)
            }
            None => None,
        };
        // P127: the bulk state behind every unit-state production edge, as (row, bulk state, rate); the routes
        // analysis splits the aggregated unit column back into its reservoirs with these. Filled only on request.
        let want_routes = spec.pathways.is_some();
        let mut unit_origin_decay: Vec<(usize, usize, f64)> = Vec::new();
        let mut unit_origin_react: Vec<Vec<(usize, usize, f64)>> = Vec::new();
        // (product row fed, rate at unit multiplier, bulk nuclide it came from), one list per spectrum
        // in rsubs order (0 = base, 1.. = step overrides)
        let mut sources: Vec<Vec<PathwaySource>> = Vec::new();
        let mut d_src: Vec<(usize, usize, f64)> = Vec::new();
        // (product row fed, decaying bulk state, rate) for the first-product table: the decay of a
        // radioactive bulk nuclide feeds its daughters through the unit state in every interval
        let mut decay_fed: Vec<(usize, (i32, i32), f64)> = Vec::new();
        // r_srcs[0] is the base spectrum; one entry per distinct step override follows
        let mut r_srcs: Vec<Vec<(usize, usize, f64)>> = Vec::new();
        let r_src: Vec<(usize, usize, f64)>;
        let mut reaction_derivatives = Vec::new();
        // Derivative sets for each distinct step-spectrum override, parallel to
        // react_extra_assembly (empty when the schedule or run carries neither).
        let mut reaction_derivatives_extra: Vec<Vec<chain::ReactionDerivative>> =
            vec![Vec::new(); react_extra_assembly.len()];
        let mut yield_derivatives_extra: Vec<Vec<chain::YieldDerivative>> =
            vec![Vec::new(); react_extra_assembly.len()];
        // (decaying parent state, matrix row, matrix column, d(value)/d lambda_parent)
        let mut decay_derivatives: Vec<(usize, usize, usize, f64)> = Vec::new();
        let mut yield_derivatives = Vec::new();
        let mut bulk_heat = 0.0;
        let mut bulk_heat_split = (0.0, 0.0, 0.0);
        let mut bulk_photon_active: Vec<(String, (i32, i32), f64)> = Vec::new();
        if mode == "trace" {
            for (r, c, v) in &decay_edges {
                let lambda_c = lambda_eff[*c];
                if bulk.contains_key(c) {
                    if r != c && (!bulk.contains_key(r) || tracked_reservoir.contains(r)) {
                        d_src.push((*r, ch.unit, v * bulk[c]));
                        decay_fed.push((*r, ch.keys[*c], v * bulk[c]));
                        if want_routes {
                            unit_origin_decay.push((*r, *c, v * bulk[c]));
                        }
                        if lambda_c > 0.0 {
                            decay_derivatives.push((*c, *r, ch.unit, v * bulk[c] / lambda_c));
                        }
                    }
                    // a fed reservoir nuclide's tracked population decays and produces normally;
                    // production into other reservoir rows stays absorbed by the reservoir
                    if tracked_reservoir.contains(c)
                        && (r == c || !bulk.contains_key(r) || tracked_reservoir.contains(r))
                    {
                        d_src.push((*r, *c, *v));
                        if lambda_c > 0.0 {
                            decay_derivatives.push((*c, *r, *c, v / lambda_c));
                        }
                    }
                } else if !bulk.contains_key(r) || tracked_reservoir.contains(r) {
                    d_src.push((*r, *c, *v));
                    if lambda_c > 0.0 {
                        decay_derivatives.push((*c, *r, *c, v / lambda_c));
                    }
                }
            }
            // The trace remap runs per spectrum: bulk feeds differ across
            // spectra, so each override needs its own r_src and pathway sources.
            // The dropped-production ledger stays base-spectrum only.
            let reacts: Vec<&Vec<(usize, usize, f64)>> =
                std::iter::once(&react).chain(react_extra.iter()).collect();
            for (si_react, react_i) in reacts.iter().enumerate() {
                let mut r_i: Vec<(usize, usize, f64)> = Vec::new();
                let mut sources_i: Vec<PathwaySource> = Vec::new();
                let mut origin_i: Vec<(usize, usize, f64)> = Vec::new();
                for (r, c, v) in react_i.iter() {
                    if bulk.contains_key(c) {
                        if r == c {
                            if tracked_reservoir.contains(c) {
                                r_i.push((*r, *c, *v));
                            }
                            continue;
                        }
                        if bulk.contains_key(r) && !tracked_reservoir.contains(r) {
                            if si_react == 0 {
                                led.bulk_production_dropped.push((
                                    name_of(ch.keys[*c].0, ch.keys[*c].1),
                                    name_of(ch.keys[*r].0, ch.keys[*r].1),
                                    *v,
                                ));
                            }
                            continue;
                        }
                        if tracked_reservoir.contains(c) {
                            r_i.push((*r, *c, *v));
                        }
                        r_i.push((*r, ch.unit, v * bulk[c]));
                        if want_routes {
                            origin_i.push((*r, *c, v * bulk[c]));
                        }
                        sources_i.push((*r, v * bulk[c], ch.keys[*c]));
                    } else if !bulk.contains_key(r) || tracked_reservoir.contains(r) {
                        r_i.push((*r, *c, *v));
                    }
                }
                r_srcs.push(r_i);
                sources.push(sources_i);
                unit_origin_react.push(origin_i);
            }
            r_src = r_srcs[0].clone();
            let derivative_remap =
                |derivative: &chain::ReactionDerivative,
                 reaction_derivatives: &mut Vec<chain::ReactionDerivative>| {
                    if bulk.contains_key(&derivative.column) {
                        if tracked_reservoir.contains(&derivative.column)
                            && (derivative.row == derivative.column
                                || !bulk.contains_key(&derivative.row)
                                || tracked_reservoir.contains(&derivative.row))
                        {
                            reaction_derivatives.push(*derivative);
                        }
                        if derivative.row == derivative.column
                            || (bulk.contains_key(&derivative.row)
                                && !tracked_reservoir.contains(&derivative.row))
                        {
                            return;
                        }
                        reaction_derivatives.push(chain::ReactionDerivative {
                            row: derivative.row,
                            column: ch.unit,
                            per_barn_s: derivative.per_barn_s * bulk[&derivative.column],
                            ..*derivative
                        });
                    } else if !bulk.contains_key(&derivative.row)
                        || tracked_reservoir.contains(&derivative.row)
                    {
                        reaction_derivatives.push(*derivative);
                    }
                };
            for derivative in &reaction_assembly.derivatives {
                derivative_remap(derivative, &mut reaction_derivatives);
            }
            for (extra, reaction_derivatives_extra) in react_extra_assembly
                .iter()
                .zip(reaction_derivatives_extra.iter_mut())
            {
                for derivative in &extra.derivatives {
                    derivative_remap(derivative, reaction_derivatives_extra);
                }
            }
            // Fission-yield directions ride the same trace-form remap as the
            // reaction directions their product edges belong to.
            let yield_remap =
                |derivative: &chain::YieldDerivative,
                 yield_derivatives: &mut Vec<chain::YieldDerivative>| {
                    if bulk.contains_key(&derivative.column) {
                        if tracked_reservoir.contains(&derivative.column)
                            && (derivative.row == derivative.column
                                || !bulk.contains_key(&derivative.row)
                                || tracked_reservoir.contains(&derivative.row))
                        {
                            yield_derivatives.push(*derivative);
                        }
                        if derivative.row == derivative.column
                            || (bulk.contains_key(&derivative.row)
                                && !tracked_reservoir.contains(&derivative.row))
                        {
                            return;
                        }
                        yield_derivatives.push(chain::YieldDerivative {
                            row: derivative.row,
                            column: ch.unit,
                            per_yield_s: derivative.per_yield_s * bulk[&derivative.column],
                            ..*derivative
                        });
                    } else if !bulk.contains_key(&derivative.row)
                        || tracked_reservoir.contains(&derivative.row)
                    {
                        yield_derivatives.push(*derivative);
                    }
                };
            for derivative in &reaction_assembly.yield_derivatives {
                yield_remap(derivative, &mut yield_derivatives);
            }
            for (extra, yield_derivatives_extra) in react_extra_assembly
                .iter()
                .zip(yield_derivatives_extra.iter_mut())
            {
                for derivative in &extra.yield_derivatives {
                    yield_remap(derivative, yield_derivatives_extra);
                }
            }
            // Chain-index order: summing in HashMap order made heat/photon bits vary
            // from process to process whenever two or more bulk nuclides decay.
            let mut bulk_ordered: Vec<(&usize, &f64)> = bulk.iter().collect();
            bulk_ordered.sort_unstable_by_key(|(c, _)| **c);
            for (c, nb) in bulk_ordered {
                let key = ch.keys[*c];
                if let Some(nu) = nuclides.get(&key) {
                    if nu.lambda() > 0.0 {
                        let activity = nu.lambda() * nb;
                        bulk_heat_split.0 += activity * nu.e_heavy() * EV;
                        bulk_heat_split.1 += activity * nu.e_light() * EV;
                        bulk_heat_split.2 += activity * nu.e_em() * EV;
                        bulk_photon_active.push((name_of(key.0, key.1), key, activity));
                    }
                }
            }
            bulk_heat = bulk_heat_split.0 + bulk_heat_split.1 + bulk_heat_split.2;
        } else {
            for (r, c, v) in &decay_edges {
                let lambda_c = lambda_eff[*c];
                if lambda_c > 0.0 {
                    decay_derivatives.push((*c, *r, *c, v / lambda_c));
                }
            }
            d_src = decay_edges;
            r_src = react.clone();
            r_srcs.push(react.clone());
            for extra in &react_extra {
                r_srcs.push(extra.clone());
            }
            reaction_derivatives = reaction_assembly.derivatives;
            yield_derivatives = reaction_assembly.yield_derivatives;
            for (i, extra) in react_extra_assembly.into_iter().enumerate() {
                reaction_derivatives_extra[i] = extra.derivatives;
                yield_derivatives_extra[i] = extra.yield_derivatives;
            }
        }
        // ---- initial vector
        let mut n0 = vec![0.0f64; n_total];
        if mode == "trace" {
            n0[ch.unit] = 1.0;
        } else {
            for (c, v) in &bulk {
                n0[*c] = *v;
            }
            if has_feed {
                n0[ch.unit] = 1.0;
            }
        }
        // ---- prune
        // Feed and removal edges join the bound graph so fed nuclides and the removed sink are
        // kept. Every spectrum's reaction graph enters (a nuclide reachable under any spectrum
        // must be kept), each with its own loss diagonal for the P148 edge shares.
        // P65: a screening spec prunes at its own raised bound; the certificate maps the drop
        // onto the banded responses.
        let prune_threshold = match spec.options.screen.as_ref() {
            Some(screen) => AtomsPerGram::new(screen.bmin_atoms_per_g)
                .map_err(|e| format!("options.screen.bmin_atoms_per_g: {e}"))?,
            None => physical.bmin,
        };
        let pruned = match spec.options.prune.as_str() {
            "none" => crate::prune::PruneOutcome {
                keep: (0..n_total).collect(),
                ..Default::default()
            },
            p => crate::prune::reachable_physical(
                &crate::prune::PruneProblem {
                    n: n_total,
                    decay: &d_src,
                    feed: &step_feed,
                    removal: &step_removal,
                    spectra: &r_srcs,
                    n0: &n0,
                },
                sched,
                p == "rate",
                prune_threshold,
            ),
        };
        if crate::prune::capture::active() {
            let energy_ev = (0..n_total)
                .map(|index| {
                    ch.keys
                        .get(index)
                        .and_then(|key| nuclides.get(key))
                        .map_or(0.0, |nu| nu.e_light() + nu.e_em() + nu.e_heavy())
                })
                .collect();
            let names = (0..n_total)
                .map(|index| match ch.keys.get(index) {
                    Some(key) => name_of(key.0, key.1),
                    None if index == ch.leak => "leakage".to_string(),
                    None if index == ch.unit => "unit".to_string(),
                    None => "removed".to_string(),
                })
                .collect();
            crate::prune::capture::record_states(energy_ev, names);
        }
        let mut keep = pruned.keep.clone();
        // No edge reaches the sink of a partition-only schedule, so reachability would drop it;
        // it is the highest index, so appending keeps `keep` ascending.
        if let Some(sink) = removed.filter(|_| has_partition) {
            if !keep.contains(&sink) {
                keep.push(sink);
            }
        }
        let mut pos = vec![usize::MAX; n_total];
        for (k, g) in keep.iter().enumerate() {
            pos[*g] = k;
        }
        let m = keep.len();
        let sub = |t: &Vec<(usize, usize, f64)>| -> Vec<(usize, usize, C64)> {
            t.iter()
                .filter(|(i, j, _)| pos[*i] != usize::MAX && pos[*j] != usize::MAX)
                .map(|(i, j, v)| (pos[*i], pos[*j], C64::new(*v, 0.0)))
                .collect()
        };
        let dsub = sub(&d_src);
        let rsubs: Vec<Vec<(usize, usize, C64)>> = r_srcs.iter().map(sub).collect();
        // derivative_subs[0] is the base spectrum; one entry per distinct
        // step-spectrum override follows. A row's tangent direction differs
        // per spectrum because the collapse weights differ.
        let to_sub = |derivatives: Vec<chain::ReactionDerivative>,
                      pos: &Vec<usize>|
         -> BTreeMap<usize, Vec<(usize, usize, C64)>> {
            let mut derivative_sub: BTreeMap<usize, Vec<(usize, usize, C64)>> = BTreeMap::new();
            for derivative in derivatives {
                if derivative.per_barn_s != 0.0
                    && pos[derivative.row] != usize::MAX
                    && pos[derivative.column] != usize::MAX
                {
                    derivative_sub
                        .entry(derivative.library_row)
                        .or_default()
                        .push((
                            pos[derivative.row],
                            pos[derivative.column],
                            C64::new(derivative.per_barn_s, 0.0),
                        ));
                }
            }
            derivative_sub
        };
        type DirectionMap = BTreeMap<usize, Vec<(usize, usize, C64)>>;
        let mut derivative_subs: Vec<DirectionMap> = Vec::with_capacity(1 + react_extra.len());
        derivative_subs.push(to_sub(reaction_derivatives, &pos));
        for extra in reaction_derivatives_extra {
            derivative_subs.push(to_sub(extra, &pos));
        }
        // Decay-constant directions, grouped by the decaying parent's global
        // chain state; only edges inside the kept subspace survive.
        let mut decay_sub: BTreeMap<usize, Vec<(usize, usize, C64)>> = BTreeMap::new();
        for (parent, row, column, per_lambda_s) in decay_derivatives {
            if per_lambda_s != 0.0 && pos[row] != usize::MAX && pos[column] != usize::MAX {
                decay_sub.entry(parent).or_default().push((
                    pos[row],
                    pos[column],
                    C64::new(per_lambda_s, 0.0),
                ));
            }
        }
        // Independent-yield directions, keyed by (parent ZA, parent LISO,
        // product ZA, product state). Per-spectrum like derivative_subs: a
        // yield direction scales with the parent's collapsed fission rate.
        type YieldTangents = BTreeMap<(i32, i32, i32, i32), Vec<(usize, usize, C64)>>;
        let to_yield_sub =
            |derivatives: Vec<chain::YieldDerivative>, pos: &Vec<usize>| -> YieldTangents {
                let mut yield_sub: YieldTangents = BTreeMap::new();
                for derivative in derivatives {
                    if derivative.per_yield_s != 0.0
                        && pos[derivative.row] != usize::MAX
                        && pos[derivative.column] != usize::MAX
                    {
                        yield_sub
                            .entry((
                                derivative.parent.0,
                                derivative.parent.1,
                                derivative.product.0,
                                derivative.product.1,
                            ))
                            .or_default()
                            .push((
                                pos[derivative.row],
                                pos[derivative.column],
                                C64::new(derivative.per_yield_s, 0.0),
                            ));
                    }
                }
                yield_sub
            };
        let mut yield_subs: Vec<YieldTangents> = Vec::with_capacity(1 + react_extra.len());
        yield_subs.push(to_yield_sub(yield_derivatives, &pos));
        for extra in yield_derivatives_extra {
            yield_subs.push(to_yield_sub(extra, &pos));
        }
        let mut y = vec![0.0f64; m];
        for (g, v) in n0.iter().enumerate() {
            if *v != 0.0 && pos[g] != usize::MAX {
                y[pos[g]] = *v;
            }
        }
        // P93: the flux channel's input-group basis, resolved once whatever
        // else `uncertainty.channels` requests. A mesh cell's pre-rebin
        // source groups (`flux_origin`) take priority when present; a plain
        // spec's declared spectrum is the basis otherwise.
        let flux_channel_requested = spec
            .uncertainty
            .as_ref()
            .is_some_and(|options| options.channels.iter().any(|name| name == "flux"));
        let flux_group_weights: Option<Vec<Vec<(usize, f64)>>> =
            match (flux_channel_requested, &flux_origin) {
                (true, Some(origin)) => Some(crate::flux::group_rebin_weights(
                    origin.source_boundaries_eV,
                    lib.boundaries_ev(),
                )?),
                _ => None,
            };
        let flux_relative_error: Option<Vec<f64>> = if !flux_channel_requested {
            None
        } else {
            Some(resolve_flux_relative_error(
                &spec.spectrum,
                flux_origin.as_ref(),
            )?)
        };
        let build_flux_channel =
            |dense_library: &library::Library,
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
                        boundaries_ev: dense_library.boundaries_ev(),
                        flux_per_group: phi,
                        relative_error,
                        descending: spec.spectrum.descending,
                    },
                };
                build_flux_parameters(
                    derivative_sub_base,
                    dense_library,
                    lib_targets,
                    shield_plan.as_ref(),
                    m,
                    phi,
                    &input,
                )
            };
        // The collapsed MF=33 covariance of the depletion table's loss rows.
        let mut depletion_covariance: Option<LossCovariance> = None;
        let mut uncertainty_runtime = match (&self.covariance, &spec.uncertainty) {
            (Some(prepared), Some(options)) => {
                // Union of rows active under any step spectrum: a row's tangent
                // direction is spectrum-dependent, so parameters are (spectrum,
                // row) pairs and the covariance collapses jointly over all
                // spectra — the same physical per-group perturbation weighted
                // by each step's own flux shape.
                let active_rows: Vec<usize> = derivative_subs
                    .iter()
                    .flat_map(|subs| subs.keys().copied())
                    .collect::<BTreeSet<usize>>()
                    .into_iter()
                    .collect();
                let dense_library = lib.dense().ok_or(
                    "uncertainty propagation requires the verified dense activation library",
                )?;
                // When self-shielding is active the depletion folds per-group
                // scale factors into each row's collapsed cross section; the
                // covariance must collapse under the same per-row weights so
                // the sampled parameters mean the same thing the matrix uses.
                let row_scale = |row: usize, group: usize| -> f64 {
                    let Some(plan) = shield_plan.as_ref() else {
                        return 1.0;
                    };
                    let descriptor = dense_library.rows[row];
                    let Some(&(za, liso)) = lib_targets.get(descriptor.target) else {
                        return 1.0;
                    };
                    plan.row_scales(za, liso, descriptor.mt)
                        .and_then(|scales| scales.get(&group).copied())
                        .unwrap_or(1.0)
                };
                let phis: Vec<&[f64]> = std::iter::once(phi)
                    .chain(extra_spectra.iter().copied())
                    .collect();
                let mut collapsed = prepared.library.collapse_weighted_multi(
                    dense_library,
                    &phis,
                    &active_rows,
                    &row_scale,
                )?;
                let n_covered_rows = collapsed
                    .row_indices
                    .iter()
                    .copied()
                    .collect::<BTreeSet<usize>>()
                    .len();
                for (param, (&row, &cross_section)) in collapsed
                    .row_indices
                    .iter()
                    .zip(&collapsed.one_group_barns)
                    .enumerate()
                {
                    let phi_s = phis[collapsed.param_spectrum[param]];
                    let flux_denominator: f64 = phi_s.iter().sum();
                    let nominal = if flux_denominator == 0.0 {
                        0.0
                    } else if shield_plan.is_some() {
                        let first_flux_group = phi_s
                            .iter()
                            .position(|flux| *flux != 0.0)
                            .unwrap_or(phi_s.len());
                        let last_flux_group = phi_s
                            .iter()
                            .rposition(|flux| *flux != 0.0)
                            .map(|group| group + 1)
                            .unwrap_or(first_flux_group);
                        lib.collapse_row_scaled(
                            row,
                            phi_s,
                            flux_denominator,
                            first_flux_group,
                            last_flux_group,
                            &|group| row_scale(row, group),
                        )
                    } else {
                        lib.one_group(row, phi_s)
                    };
                    if cross_section.to_bits() != nominal.to_bits() {
                        return Err(format!(
                            "covariance collapse nominal cross section differs at library row {row}"
                        ));
                    }
                }
                // ADCROSS (P124): the named reaction's covered parameters take the declared
                // relative standard uncertainty; scaling a parameter's row and column leaves
                // every correlation unchanged.
                if spec
                    .overrides
                    .iter()
                    .any(|item| item.kind == "cross_section_uncertainty")
                {
                    let (scale, records) = crate::overrides::uncertainty_scales(
                        &spec.overrides,
                        lib.rows(),
                        lib_targets,
                        &collapsed.row_indices,
                        &collapsed.one_group_barns,
                        &collapsed.covariance_barn2,
                    )?;
                    crate::overrides::rescale_covariance(&mut collapsed.covariance_barn2, &scale);
                    override_ledger.extend(records);
                }
                if options.require_complete && !collapsed.uncovered_rows.is_empty() {
                    return Err(format!(
                        "require_complete rejected {} active activation rows without MF=33 self-covariance",
                        collapsed.uncovered_rows.len()
                    ));
                }
                let uncovered_share: HashMap<(usize, usize), f64> = collapsed
                    .row_indices
                    .iter()
                    .zip(&collapsed.param_spectrum)
                    .zip(&collapsed.uncovered_rate_fraction)
                    .map(|((&row, &spectrum), &share)| ((spectrum, row), share))
                    .collect();
                let covered_rows: BTreeMap<usize, usize> = collapsed
                    .row_indices
                    .iter()
                    .enumerate()
                    .map(|(position, row)| (*row, position))
                    .collect();
                let excluded_self: std::collections::BTreeSet<(usize, i32)> = collapsed
                    .excluded_blocks
                    .iter()
                    .filter(|block| block.mt == block.mt1)
                    .map(|block| (block.target, block.mt))
                    .collect();
                // One cross-section parameter per (spectrum, row): the
                // direction is the row's derivative set collapsed under that
                // spectrum, the nominal is its one-group value under that
                // spectrum, and the joint covariance rows keep the
                // cross-spectrum correlations.
                let n_spectra = phis.len();
                let restrict = options.restrict_tangents_to_covered;
                // Per-parameter reports index the emitted sensitivity vector
                // positionally — incompatible with a compact tangent set.
                // The flag is internal (study comparison); keep the guard
                // so any future caller gets an error, not wrong data.
                if restrict
                    && (options.voi.is_some()
                        || options.isomer.is_some()
                        || options.design.is_some())
                {
                    return Err("restrict_tangents_to_covered cannot combine with \
                         uncertainty.voi/isomer/design reporting"
                        .into());
                }
                // A covered parameter with zero collapsed variance has an
                // identically zero covariance row (Σ is PSD, so Σ_ii = 0
                // forces Σ_i* = 0): it contributes exactly zero to every
                // contraction and its tangent may be skipped without
                // approximation. Restricted runs drop it.
                let n_cov = n_covered_rows.min(collapsed.row_indices.len());
                let n_cov_total = n_spectra * n_cov;
                let mut zero_variance_pairs: HashSet<(usize, usize)> = HashSet::new();
                for spectrum in 0..n_spectra {
                    for (pi, &row_index) in collapsed.row_indices[..n_cov].iter().enumerate() {
                        let diag = spectrum * n_cov + pi;
                        if collapsed.covariance_barn2[diag * n_cov_total + diag] == 0.0 {
                            zero_variance_pairs.insert((spectrum, row_index));
                        }
                    }
                }
                if std::env::var_os("ACTINV_TRACE").is_some() {
                    eprintln!(
                        "ACTINV_TRACE cov covered_rows={n_covered_rows} \
                         covered_params={n_cov_total} zero_diag={} \
                         spectra={n_spectra}",
                        zero_variance_pairs.len()
                    );
                }
                let mut parameters = Vec::with_capacity(active_rows.len() * n_spectra);
                let mut directions = Vec::with_capacity(parameters.capacity());
                let mut parameter_spectrum = Vec::with_capacity(parameters.capacity());
                let mut position_of: HashMap<(usize, usize), usize> =
                    HashMap::with_capacity(parameters.capacity());
                let mut propagated_parameter_positions = Vec::new();
                for spectrum in 0..n_spectra {
                    let phi_s = phis[spectrum];
                    for &row_index in &active_rows {
                        let row = lib.rows()[row_index];
                        let &(za, liso) = lib_targets.get(row.target).ok_or_else(|| {
                            format!("activation row {row_index} has an invalid target index")
                        })?;
                        let covered = covered_rows.contains_key(&row_index);
                        let excluded = covered && excluded_self.contains(&(row.target, row.mt));
                        position_of.insert((spectrum, row_index), parameters.len());
                        parameters.push(SensitivityParameter {
                            library_row: row_index,
                            target: row.target,
                            target_nuclide: name_of(za, liso),
                            target_za: za,
                            target_liso: liso,
                            mt: row.mt,
                            zap: row.zap,
                            lfs: row.lfs,
                            lmf: row.lmf,
                            spectrum,
                            collapsed_cross_section_b: lib.one_group(row_index, phi_s),
                            covariance_covered: covered,
                            covariance_excluded: excluded,
                            uncovered_rate_fraction: uncovered_share
                                .get(&(spectrum, row_index))
                                .copied()
                                .unwrap_or(0.0),
                        });
                        // Restricted mode integrates a tangent only for
                        // covariance-covered rows: an uncovered parameter's
                        // tangent never enters the covered contraction, so
                        // integrating it is pure cost — its sensitivity
                        // record emits zero instead. A covered row whose
                        // collapsed variance is zero likewise contributes an
                        // exactly-zero row to every contraction — skipped.
                        if !restrict
                            || (covered && !zero_variance_pairs.contains(&(spectrum, row_index)))
                        {
                            propagated_parameter_positions.push(parameters.len() - 1);
                            let triplets = derivative_subs[spectrum]
                                .get(&row_index)
                                .map_or(&[][..], |triplets| triplets.as_slice());
                            directions.push(Csc::from_triplets(m, triplets));
                            parameter_spectrum.push(Some(spectrum));
                        }
                    }
                }
                // covered_parameter_positions aligns `parameters` positions to
                // the collapsed matrix's (spectrum-major) covered order.
                let mut covered_parameter_positions =
                    Vec::with_capacity(n_covered_rows * n_spectra);
                for spectrum in 0..n_spectra {
                    for &row_index in collapsed.row_indices[..n_cov].iter() {
                        if let Some(&position) = position_of.get(&(spectrum, row_index)) {
                            covered_parameter_positions.push(position);
                        }
                    }
                }
                let mut decay_parameters = Vec::new();
                let mut yield_parameters = Vec::new();
                let decay_channel_requested = options
                    .channels
                    .iter()
                    .any(|name| name == "decay_constants");
                let yield_channel_requested =
                    options.channels.iter().any(|name| name == "fission_yields");
                if decay_channel_requested {
                    for (&parent, triplets) in &decay_sub {
                        let &(za, liso) = ch.keys.get(parent).ok_or_else(|| {
                            format!("decay parameter {parent} is outside the chain index")
                        })?;
                        // Effective lambda: honours a decay_scale factor
                        // the way every other response in this run does.
                        // The declared relative uncertainty attaches to the
                        // datum (unscaled half-life), so the propagated
                        // sigma scales with the effective lambda — the same
                        // convention as scaled yields.
                        let lambda = nuclides
                            .get(&(za, liso))
                            .map_or(0.0, |nuclide| nuclide.lambda());
                        let relative = self
                            .nuclides
                            .get(&(za, liso))
                            .filter(|nuclide| nuclide.half_life > 0.0)
                            .map_or(0.0, |nuclide| nuclide.d_half_life / nuclide.half_life);
                        // ADLAM (P124): a declared relative sigma replaces the datum's own.
                        let relative = decay_relative_overrides
                            .get(&(za, liso))
                            .copied()
                            .unwrap_or(relative);
                        decay_parameters.push(DecayParameter {
                            nuclide: name_of(za, liso),
                            za,
                            liso,
                            lambda_s: lambda,
                            standard_uncertainty_s: lambda * relative,
                            covered: relative > 0.0,
                        });
                        directions.push(Csc::from_triplets(m, triplets));
                        parameter_spectrum.push(None);
                    }
                }
                for &(za, liso) in decay_relative_overrides.keys() {
                    if !decay_parameters
                        .iter()
                        .any(|parameter| (parameter.za, parameter.liso) == (za, liso))
                    {
                        return Err(format!(
                            "override half_life_uncertainty '{}' names a nuclide with no decay-constant parameter in this run",
                            name_of(za, liso)
                        ));
                    }
                }
                if yield_channel_requested {
                    // A yield parameter exists per spectrum in which its parent
                    // fission rate is nonzero: the tangent direction rides the
                    // parent's collapsed rate, which is spectrum-dependent.
                    let yield_keys: BTreeSet<(i32, i32, i32, i32)> = yield_subs
                        .iter()
                        .flat_map(|subs| subs.keys().copied())
                        .collect();
                    for (spectrum, yield_sub) in yield_subs.iter().enumerate() {
                        for &(parent_za, parent_liso, product_za, product_liso) in &yield_keys {
                            let effective = effective_fission_yields.get(&(parent_za, parent_liso));
                            let yield_value = effective
                                .and_then(|yields| yields.products.get(&(product_za, product_liso)))
                                .copied()
                                .unwrap_or(0.0);
                            let standard_uncertainty = effective
                                .and_then(|yields| {
                                    yields.uncertainties.get(&(product_za, product_liso))
                                })
                                .copied()
                                .unwrap_or(0.0);
                            yield_parameters.push(YieldParameter {
                                parent_nuclide: name_of(parent_za, parent_liso),
                                parent_za,
                                parent_liso,
                                product_nuclide: name_of(product_za, product_liso),
                                product_za,
                                product_liso,
                                spectrum,
                                yield_value,
                                standard_uncertainty,
                                covered: standard_uncertainty > 0.0,
                            });
                            let triplets = yield_sub
                                .get(&(parent_za, parent_liso, product_za, product_liso))
                                .map_or(&[][..], |triplets| triplets.as_slice());
                            directions.push(Csc::from_triplets(m, triplets));
                            parameter_spectrum.push(Some(spectrum));
                        }
                    }
                }
                let (flux_parameters, flux_directions) =
                    build_flux_channel(dense_library, &derivative_subs[0])?;
                for direction in flux_directions {
                    directions.push(direction);
                    parameter_spectrum.push(Some(0));
                }
                // decay/yield parameters always propagate (declared-uncertainty
                // channels, few in number); their dense positions follow the
                // cross-section block.
                let xs_count = parameters.len();
                for i in 0..decay_parameters.len() {
                    propagated_parameter_positions.push(xs_count + i);
                }
                for i in 0..yield_parameters.len() {
                    propagated_parameter_positions.push(xs_count + decay_parameters.len() + i);
                }
                // P93 flux-channel parameters likewise always propagate; their
                // directions were pushed after the yield block.
                for i in 0..flux_parameters.len() {
                    propagated_parameter_positions
                        .push(xs_count + decay_parameters.len() + yield_parameters.len() + i);
                }
                // The depletion table's loss rows take their covariance from the same collapse
                // (flux weights, shielding scales and ADCROSS rescaling included).
                if want_depletion {
                    let tracked_columns: BTreeSet<usize> =
                        depletion_columns.iter().map(|c| c.0).collect();
                    depletion_covariance = Some(LossCovariance::from_collapsed(
                        &collapsed,
                        |row| {
                            let descriptor = lib.rows()[row];
                            descriptor.zap == -1
                                && lib_targets
                                    .get(descriptor.target)
                                    .and_then(|key| ch.index.get(key))
                                    .is_some_and(|column| tracked_columns.contains(column))
                        },
                        |row| {
                            let descriptor = lib.rows()[row];
                            (descriptor.target, descriptor.mt)
                        },
                    ));
                }
                // Restricted runs contract the quadratic form over nonzero
                // covariance entries only — MF=33 blocks are block-sparse, so
                // on wide-coverage chains this replaces a covered^2 scan per
                // response with one per stored pair. Row-major traversal is
                // bitwise-identical to the dense loop's nonzero terms.
                let (covariance_barn2, covariance_pairs) = if restrict {
                    let mut pairs = Vec::with_capacity(collapsed.covariance_barn2.len() / 16);
                    for row in 0..n_cov_total {
                        let base = row * n_cov_total;
                        for (column, &value) in collapsed.covariance_barn2[base..base + n_cov_total]
                            .iter()
                            .enumerate()
                        {
                            if value != 0.0 {
                                pairs.push((row as u32, column as u32, value));
                            }
                        }
                    }
                    (Vec::new(), Some(pairs))
                } else {
                    (collapsed.covariance_barn2, None)
                };
                Some(UncertaintyRuntime {
                    tangents: vec![vec![0.0; m]; propagated_parameter_positions.len()],
                    propagated_parameter_positions,
                    contract_pairs: covariance_pairs.is_some(),
                    covariance_pairs: covariance_pairs.unwrap_or_default(),
                    directions,
                    parameter_spectrum,
                    decay_channel_requested,
                    yield_channel_requested,
                    flux_channel_requested,
                    method: "local first-order propagation of spectrum-collapsed ENDF-6 MF=33 covariance",
                    band_name: "MF=33 nuclear-data band",
                    parameters,
                    decay_parameters,
                    yield_parameters,
                    flux_parameters,
                    covered_parameter_positions,
                    covariance_barn2,
                    uncovered_library_rows: collapsed.uncovered_rows,
                    absent_cross_parameter_pairs: collapsed.absent_cross_parameter_pairs,
                    maximum_covariance_asymmetry_barn2: collapsed.maximum_asymmetry_barn2,
                    excluded_blocks: collapsed.excluded_blocks,
                    normal_multiplier: uncertainty_report::normal_multiplier(
                        options.confidence_level,
                    ),
                    alternate_y: y.clone(),
                })
            }
            (None, Some(options)) => {
                // P93 flux-only mode: `spec.validate()` guarantees
                // `channels == ["flux"]` whenever covariance is absent.
                let dense_library = lib.dense().ok_or(
                    "uncertainty propagation requires the verified dense activation library",
                )?;
                let (flux_parameters, flux_directions) =
                    build_flux_channel(dense_library, &derivative_subs[0])?;
                let mut directions = Vec::with_capacity(flux_parameters.len());
                let mut parameter_spectrum = Vec::with_capacity(flux_parameters.len());
                for direction in flux_directions {
                    directions.push(direction);
                    parameter_spectrum.push(Some(0));
                }
                Some(UncertaintyRuntime {
                    tangents: vec![vec![0.0; m]; flux_parameters.len()],
                    propagated_parameter_positions: (0..flux_parameters.len()).collect(),
                    directions,
                    parameter_spectrum,
                    decay_channel_requested: false,
                    yield_channel_requested: false,
                    flux_channel_requested,
                    method: "first-order propagation of transport-tally statistical error (flux channel only)",
                    band_name: "transport-tally statistical-error band (flux channel only)",
                    parameters: Vec::new(),
                    decay_parameters: Vec::new(),
                    yield_parameters: Vec::new(),
                    flux_parameters,
                    covered_parameter_positions: Vec::new(),
                    covariance_barn2: Vec::new(),
                    covariance_pairs: Vec::new(),
                    contract_pairs: false,
                    uncovered_library_rows: Vec::new(),
                    absent_cross_parameter_pairs: 0,
                    maximum_covariance_asymmetry_barn2: 0.0,
                    excluded_blocks: Vec::new(),
                    normal_multiplier: uncertainty_report::normal_multiplier(
                        options.confidence_level,
                    ),
                    alternate_y: y.clone(),
                })
            }
            (None, None) => None,
            _ => return Err("prepared covariance state does not match the run spec".into()),
        };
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
                    .map_or(0, |r| r.covariance_barn2.len()),
                uncertainty_runtime
                    .as_ref()
                    .map_or(0, |r| r.covered_parameter_positions.len()),
            );
        }

        let solve_started = profiler.start();
        // ---- depletion table (opt-in): trace mode holds the reservoir constant, so it is depleted
        // analytically from the same rates; coupled mode reads the evolved populations.
        let depletion_with_covariance = depletion_covariance.is_some();
        let mut depletion = want_depletion.then(|| {
            let tracked: Vec<Tracked> = depletion_columns
                .iter()
                .map(|&(column, key, atoms)| {
                    let relative = decay_relative_overrides.get(&key).copied().or_else(|| {
                        self.nuclides
                            .get(&key)
                            .filter(|nuclide| nuclide.half_life > 0.0)
                            .map(|nuclide| nuclide.d_half_life / nuclide.half_life)
                    });
                    Tracked {
                        key,
                        column,
                        initial_atoms: atoms,
                        lambda: lambda_eff[column],
                        lambda_relative: relative.filter(|relative| *relative > 0.0),
                    }
                })
                .collect();
            let mut slot_rates = vec![std::mem::take(&mut led.loss_rates)];
            slot_rates.append(&mut loss_rates_extra);
            DepletionTracker::new(
                mode == "trace",
                spec.projectile.is_neutron(),
                tracked,
                slot_rates,
                depletion_covariance,
            )
        });
        // ---- solve
        let c = cram(spec.options.cram_order);
        let alternate_c = spec.uncertainty.as_ref().map(|_| {
            cram(if spec.options.cram_order == 16 {
                48
            } else {
                16
            })
        });
        let want_photons = spec
            .options
            .outputs
            .as_ref()
            .is_none_or(|o| o.iter().any(|x| x == "photons" || x == "dose"));
        let photon_boundaries = physical.photon_boundaries.values();
        let material_response_complete = cdiag.unknown.is_empty()
            && response.as_ref().is_some_and(|r| {
                material_mass_fractions
                    .keys()
                    .all(|e| r.element_mass_attenuation.contains_key(e))
            });
        // Bremsstrahlung Z_eff (manual Eq. 68) from the declared material's atom fractions.
        let brems_z_eff = spec
            .photon
            .bremsstrahlung
            .as_ref()
            .map(|_| photon::material_z_eff(&bulk_inv, &cdiag.unknown));
        let photon_model = photon::SourceModel {
            estimate_missing: spec.photon.missing_spectra == MissingSpectra::Estimate,
            exclude_xrays: spec.photon.exclude_xrays,
        };
        let mut photon_diagnostics: Vec<PhotonDiagnostics> = Vec::new();
        let mut steps = Vec::new();
        let mut damage_cumulative: f64 = 0.0;
        let mut damage_cumulative_elements: BTreeMap<String, f64> = BTreeMap::new();
        let mut recoil_cumulative = RecoilCumulative::default();
        let mut t_cum = Seconds::new(0.0).expect("zero seconds is valid");
        let mut flux_weighted_time_cum = Seconds::new(0.0).expect("zero seconds is valid");
        let mut fluence_cum = 0.0f64;
        let base_flux_total = physical.flux.total();
        let bulk_activity: BTreeMap<String, f64> = bulk_photon_active
            .iter()
            .map(|(name, _, activity)| (name.clone(), *activity))
            .collect();
        // P127: reservoirs the routes analysis starts from (trace mode bulk nuclides, then the schedule's feed) and
        // the per-step graphs recorded from the matrices the solve assembles
        let mut route_reservoir_states: Vec<Option<usize>> = Vec::new();
        if want_routes {
            if mode == "trace" {
                let mut states: Vec<usize> = bulk.keys().copied().collect();
                states.sort_unstable();
                route_reservoir_states.extend(states.into_iter().map(Some));
            }
            if has_feed {
                route_reservoir_states.push(None);
            }
        }
        let route_index_of: HashMap<usize, usize> = route_reservoir_states
            .iter()
            .enumerate()
            .filter_map(|(p, state)| state.map(|c| (c, p)))
            .collect();
        let route_feed_index = route_reservoir_states
            .iter()
            .position(|state| state.is_none());
        let mut route_steps: Vec<crate::pathways::StepGraph> = Vec::new();
        // P153 `pathways.fission_parents`: fission edges of other parents leave the route graph (the diagonal and
        // the inventory are untouched), as global (row, column) pairs and as matrix positions
        let route_fission_drop: HashSet<(usize, usize)> = match spec
            .pathways
            .as_ref()
            .map(|options| options.allowed_fission_parents())
            .transpose()?
            .flatten()
        {
            Some(allowed) => {
                let mut other = crate::pathways::GlobalLabels::new();
                crate::pathways::decay_edge_labels(nuclides, ch, &mut other);
                crate::pathways::reaction_edge_labels(
                    &mut other,
                    lib.rows(),
                    lib_targets,
                    ch,
                    &HashMap::new(),
                    spec.projectile.is_neutron(),
                );
                crate::pathways::excluded_fission_edges(
                    lib.rows(),
                    lib_targets,
                    ch,
                    &self.fission_yields,
                    spec.fission_yields.yield_kind(),
                    &allowed,
                    &other,
                )
            }
            None => HashSet::new(),
        };
        let route_fission_drop_positions: HashSet<(usize, usize)> = route_fission_drop
            .iter()
            .filter(|&&(row, column)| pos[row] != usize::MAX && pos[column] != usize::MAX)
            .map(|&(row, column)| (pos[row], pos[column]))
            .collect();
        // ---- P125 fission count (opt-in). The neutron-induced and spontaneous counts are two
        // extra states of a throwaway copy of each step's matrix, so each step's integral is exact
        // in the same CRAM sense as the inventory and the nominal solve is untouched.
        let fission_count_options = spec.options.fission.as_ref();
        let sf_nubar = self
            .spontaneous
            .as_ref()
            .filter(|prepared| !prepared.nubar.is_empty());
        let sf_decay_eff: Vec<(usize, f64)> = ch
            .ledger
            .sf_decay
            .iter()
            .map(|&(column, rate)| {
                let factor = decay_factors.get(&ch.keys[column]).copied().unwrap_or(1.0);
                (column, rate * factor)
            })
            .collect();
        // Counter edges take the same trace form as the reaction and decay edges: a reservoir
        // nuclide feeds the counter through the unit state, and its tracked population directly.
        let counter_edges = |rates: &[(usize, f64)]| -> Vec<(usize, f64)> {
            let mut edges = Vec::new();
            for &(column, rate) in rates {
                if mode == "trace" && bulk.contains_key(&column) {
                    if pos[ch.unit] != usize::MAX {
                        edges.push((pos[ch.unit], rate * bulk[&column]));
                    }
                    if tracked_reservoir.contains(&column) && pos[column] != usize::MAX {
                        edges.push((pos[column], rate));
                    }
                } else if pos[column] != usize::MAX {
                    edges.push((pos[column], rate));
                }
            }
            edges
        };
        // Index 0 is the base spectrum, then one entry per distinct step-spectrum override.
        let induced_edges: Vec<Vec<(usize, f64)>> = if fission_count_options.is_some() {
            std::iter::once(&led.fission_rate_per_atom)
                .chain(fission_rates_extra.iter())
                .map(|rates| {
                    let rates: Vec<(usize, f64)> = rates
                        .iter()
                        .map(|(&column, &rate)| (column, rate))
                        .collect();
                    counter_edges(&rates)
                })
                .collect()
        } else {
            Vec::new()
        };
        let spontaneous_edges = if fission_count_options.is_some() {
            counter_edges(&sf_decay_eff)
        } else {
            Vec::new()
        };
        let heavy_metal = fission_count::heavy_metal(&bulk_inv, |key| {
            nuclides
                .get(&key)
                .map(|nuclide| nuclide.awr)
                .filter(|awr| *awr > 0.0)
        });
        let mut induced_cum = 0.0f64;
        let mut spontaneous_cum = 0.0f64;
        // One step's matrix triplets: decay, the step spectrum's reactions scaled by the flux
        // multiplier, and the declaring step's feed/removal terms (not flux-scaled).
        let assemble_triplets =
            |si: usize, rs: &[(usize, usize, C64)], multiplier: f64| -> Vec<(usize, usize, C64)> {
                let mut trip = dsub.clone();
                if multiplier > 0.0 {
                    for (i, j, v) in rs.iter() {
                        trip.push((*i, *j, v * C64::new(multiplier, 0.0)));
                    }
                }
                for edges in [&step_feed[si], &step_removal[si]] {
                    for &(i, j, v) in edges {
                        if pos[i] != usize::MAX && pos[j] != usize::MAX {
                            trip.push((pos[i], pos[j], C64::new(v, 0.0)));
                        }
                    }
                }
                trip
            };
        let assemble = |si: usize, rs: &[(usize, usize, C64)], multiplier: f64| -> Csc {
            Csc::from_triplets(m, &assemble_triplets(si, rs, multiplier))
        };
        // Multiplier each step actually ran at: the schedule's for flux-driven steps, the
        // time-weighted mean of the solved sub-intervals for power-driven ones.
        let mut achieved_multiplier: Vec<f64> =
            sched.iter().map(|step| step.multiplier().get()).collect();
        let mut partition_records: Vec<serde_json::Value> = Vec::new();
        // Composition isotopes with no decay record are not chain states: they sit unchanged in
        // the bulk inventory, but a partition still takes its fraction of them.
        let mut absent_atoms: BTreeMap<(i32, i32), f64> = bulk_inv
            .iter()
            .filter(|(key, _)| !ch.index.contains_key(*key))
            .map(|(&key, &atoms)| (key, atoms))
            .collect();
        for (si, schedule_step) in sched.iter().enumerate() {
            let dt = schedule_step.duration();
            let scheduled_fl = schedule_step.multiplier();
            // ---- PARTITION (P124, FISPACT-II section 4.54): an instantaneous split before the
            // step evolves. Each named element keeps the stated fraction of its atoms in every
            // tracked state; the rest goes to the removal sink. The operator is linear and
            // parameter-independent, so tangents and the comparison solution take it unchanged.
            if let Some(sink) = removed.filter(|_| !schedule_step.partition.is_empty()) {
                let sink_position = pos[sink];
                for &(z, kept) in &schedule_step.partition {
                    let members: Vec<usize> = keep
                        .iter()
                        .enumerate()
                        .filter(|&(_, &g)| g < ch.keys.len() && ch.keys[g].0 / 1000 == z)
                        .map(|(k, _)| k)
                        .collect();
                    let mut removed_atoms = partition_move(&mut y, &members, sink_position, kept);
                    for (&(za, _), atoms) in absent_atoms.iter_mut() {
                        if za / 1000 == z {
                            let moved = *atoms * (1.0 - kept);
                            *atoms -= moved;
                            y[sink_position] += moved;
                            removed_atoms += moved;
                        }
                    }
                    if let Some(runtime) = uncertainty_runtime.as_mut() {
                        for tangent in runtime.tangents.iter_mut() {
                            partition_move(tangent, &members, sink_position, kept);
                        }
                        partition_move(&mut runtime.alternate_y, &members, sink_position, kept);
                    }
                    partition_records.push(serde_json::json!({
                        "step": si + 1,
                        "element": composition::symbol_of(z),
                        "fraction_kept": kept,
                        "removed_atoms_per_g": removed_atoms,
                    }));
                }
            }
            // the step's spectrum (index into rsubs: 0 = base, 1.. = overrides)
            let rs = match step_spectrum_id[si] {
                Some(id) => &rsubs[id + 1],
                None => &rsubs[0],
            };
            // atoms per gram of chain state g in `state`: tracked states directly, a trace-mode
            // reservoir nuclide as its constant bulk plus any tracked delta (the gas and damage
            // folds read inventories the same way)
            let atoms_of = |g: usize, state: &[f64]| -> f64 {
                let tracked = if pos[g] != usize::MAX {
                    state[pos[g]]
                } else {
                    0.0
                };
                if mode == "coupled" {
                    tracked
                } else {
                    match bulk.get(&g) {
                        Some(reservoir) => {
                            reservoir
                                + if tracked_reservoir.contains(&g) {
                                    tracked
                                } else {
                                    0.0
                                }
                        }
                        None => tracked,
                    }
                }
            };
            let mut power_out: Option<PowerStepOut> = None;
            let mut power_zeroed = 0.0f64;
            let mut power_last_multiplier: Option<f64> = None;
            let fl = match (schedule_step.power_w_per_g, kerma_loaded.as_ref()) {
                (Some(target), Some(loaded)) => {
                    // P126: split the step into equal sub-intervals and renormalize the flux at
                    // the start of each from the composition then reached.
                    let terms = &kerma_terms[step_spectrum_id[si].map_or(0, |id| id + 1)];
                    let heating = |state: &[f64]| -> f64 {
                        terms
                            .iter()
                            .map(|term| term.watts_per_atom * atoms_of(term.state, state))
                            .sum()
                    };
                    let propagate = |state: &[f64],
                                     multiplier: f64,
                                     h: f64|
                     -> Result<(Vec<f64>, f64), String> {
                        let a = assemble(si, rs, multiplier);
                        let mut next = cram_step(&a, state, h, &c)?.0;
                        let mut clipped = 0.0f64;
                        for (k, v) in next.iter_mut().enumerate() {
                            if *v < 0.0
                                && keep[k] != ch.leak
                                && keep[k] != ch.unit
                                && Some(keep[k]) != removed
                            {
                                clipped += -*v;
                                *v = 0.0;
                            }
                        }
                        Ok((next, clipped))
                    };
                    let solved = power::solve_power_step(
                        &y,
                        dt.get(),
                        target,
                        loaded.options.power_tolerance,
                        loaded.options.max_substeps,
                        heating,
                        propagate,
                    )
                    .map_err(|error| format!("schedule step {}: {error}", si + 1))?;
                    let unit_spectrum_total: f64 = match step_spectrum_id[si] {
                        Some(id) => extra_spectra[id].iter().sum(),
                        None => base_flux_total.get(),
                    };
                    let mean_multiplier = solved.mean_multiplier();
                    power_out = Some(PowerStepOut::new(
                        &solved,
                        target,
                        spec.schedule[si].power_W_cm3,
                        loaded.options.power_tolerance,
                        loaded.options.max_substeps,
                        estimated_multiplier[si].unwrap_or(0.0),
                        unit_spectrum_total,
                    ));
                    power_zeroed = solved.zeroed_atoms;
                    power_last_multiplier = solved.multipliers.last().copied();
                    y = solved.state;
                    achieved_multiplier[si] = mean_multiplier;
                    FluxMultiplier::new(mean_multiplier)
                        .map_err(|error| format!("schedule step {}: {error}", si + 1))?
                }
                _ => scheduled_fl,
            };
            let trip = assemble_triplets(si, rs, fl.get());
            let a = Csc::from_triplets(m, &trip);
            if want_routes {
                // reservoir supply split by origin: (row position, reservoir, atoms g^-1 s^-1)
                let mut supply: Vec<(usize, usize, f64)> = Vec::new();
                for &(row, state, rate) in &unit_origin_decay {
                    if let (true, Some(&p)) = (pos[row] != usize::MAX, route_index_of.get(&state)) {
                        supply.push((pos[row], p, rate));
                    }
                }
                if fl.get() > 0.0 {
                    let slot = step_spectrum_id[si].map_or(0, |id| id + 1);
                    let origins = unit_origin_react
                        .get(slot)
                        .map_or(&[][..], |origins| origins.as_slice());
                    for &(row, state, rate) in origins {
                        if route_fission_drop.contains(&(row, state)) {
                            continue;
                        }
                        if let (true, Some(&p)) =
                            (pos[row] != usize::MAX, route_index_of.get(&state))
                        {
                            supply.push((pos[row], p, rate * fl.get()));
                        }
                    }
                }
                if let Some(p) = route_feed_index {
                    for &(state, _, rate) in &step_feed[si] {
                        if pos[state] != usize::MAX {
                            supply.push((pos[state], p, rate));
                        }
                    }
                }
                route_steps.push(
                    crate::pathways::StepGraph::from_matrix(dt.get(), &trip, pos[ch.unit], supply)
                        .without_edges(&route_fission_drop_positions),
                );
            }
            if fission_count_options.is_some() {
                // Fissions in this step: the two counters accumulate edge-rate times population
                // over the step from the pre-step state, in a solve that only they read.
                let mut augmented = trip.clone();
                if fl.get() > 0.0 {
                    let spectrum_index = step_spectrum_id[si].map_or(0, |id| id + 1);
                    for &(column, rate) in &induced_edges[spectrum_index] {
                        augmented.push((m, column, C64::new(rate * fl.get(), 0.0)));
                    }
                }
                for &(column, rate) in &spontaneous_edges {
                    augmented.push((m + 1, column, C64::new(rate, 0.0)));
                }
                let augmented_matrix = Csc::from_triplets(m + 2, &augmented);
                let mut counted = y.clone();
                counted.extend([0.0, 0.0]);
                let counted = cram_step(&augmented_matrix, &counted, dt.get(), &c)?.0;
                induced_cum += counted[m].max(0.0);
                spontaneous_cum += counted[m + 1].max(0.0);
            }
            if let Some(runtime) = uncertainty_runtime.as_mut() {
                // Each (spectrum, parameter) direction acts only on steps that
                // use its own spectrum — index 0 is the base spectrum — and
                // carries the flux multiplier there; spectrum-independent
                // directions (decay constants) act unscaled on every step.
                let step_spectrum = step_spectrum_id[si].map_or(0, |id| id + 1);
                let direction_scales: Vec<f64> = runtime
                    .parameter_spectrum
                    .iter()
                    .map(|tag| match tag {
                        None => 1.0,
                        Some(s) if *s == step_spectrum => fl.get(),
                        Some(_) => 0.0,
                    })
                    .collect();
                if std::env::var_os("ACTINV_TRACE").is_some() {
                    eprintln!("ACTINV_TRACE step={si} tangent_step_start");
                }
                let tangent_step = step_with_tangents(
                    &a,
                    &y,
                    &runtime.tangents,
                    &runtime.directions,
                    &direction_scales,
                    dt.get(),
                    &c,
                )?;
                if std::env::var_os("ACTINV_TRACE").is_some() {
                    eprintln!("ACTINV_TRACE step={si} tangent_step_done");
                }
                y = tangent_step.state;
                runtime.tangents = tangent_step.tangents;
                runtime.alternate_y = cram_step(
                    &a,
                    &runtime.alternate_y,
                    dt.get(),
                    alternate_c.as_ref().expect("alternate CRAM is prepared"),
                )?
                .0;
            } else if power_out.is_none() {
                y = cram_step(&a, &y, dt.get(), &c)?.0;
            }
            t_cum += dt;
            flux_weighted_time_cum += dt * fl;
            // physical fluence uses the step's own spectrum total
            let step_flux_total: f64 = match step_spectrum_id[si] {
                Some(id) => extra_spectra[id].iter().sum(),
                None => base_flux_total.get(),
            };
            fluence_cum += dt.get() * fl.get() * step_flux_total;
            let mut zeroed = power_zeroed;
            for (k, v) in y.iter_mut().enumerate() {
                if *v < 0.0 && keep[k] != ch.leak && keep[k] != ch.unit && Some(keep[k]) != removed
                {
                    zeroed += -*v;
                    *v = 0.0;
                    if let Some(runtime) = uncertainty_runtime.as_mut() {
                        for tangent in &mut runtime.tangents {
                            tangent[k] = 0.0;
                        }
                    }
                }
            }
            if let Some(runtime) = uncertainty_runtime.as_mut() {
                for (k, value) in runtime.alternate_y.iter_mut().enumerate() {
                    if *value < 0.0
                        && keep[k] != ch.leak
                        && keep[k] != ch.unit
                        && Some(keep[k]) != removed
                    {
                        *value = 0.0;
                    }
                }
            }
            // Legacy CRAM asymptotic scale only, not a bound on matrix/solve roundoff.
            // Below-scale populations and their heat subtotal are reported, not removed.
            let nmax = y.iter().cloned().fold(0.0f64, f64::max);
            let floor = c.alpha0 * nmax;
            let (mut n_below, mut atoms_below, mut heat_below) = (0usize, 0.0, 0.0);
            for (k, v) in y.iter().enumerate() {
                let g = keep[k];
                if g == ch.leak || g == ch.unit || Some(g) == removed || *v <= 0.0 || *v >= floor {
                    continue;
                }
                n_below += 1;
                atoms_below += *v;
                if let Some(nu) = nuclides.get(&ch.keys[g]) {
                    heat_below += nu.lambda() * *v * (nu.e_light() + nu.e_em() + nu.e_heavy()) * EV;
                }
            }
            // ---- outputs
            let mut inv = Vec::new();
            let mut act = bulk_activity.clone();
            let mut photon_active = bulk_photon_active.clone();
            let (mut ha, mut hb, mut hg) = bulk_heat_split;
            for (k, v) in y.iter().enumerate() {
                let g = keep[k];
                if g == ch.leak || g == ch.unit || Some(g) == removed || *v <= 0.0 {
                    continue;
                }
                let key = ch.keys[g];
                let nu = match nuclides.get(&key) {
                    Some(n) => n,
                    None => continue,
                };
                let nm = name_of(key.0, key.1);
                inv.push(NuclideOut {
                    nuclide: nm.clone(),
                    Z: key.0 / 1000,
                    A: key.0 % 1000,
                    LISO: key.1,
                    atoms_per_g: *v,
                });
                let l = nu.lambda();
                if l > 0.0 {
                    // a hybrid reservoir nuclide (trace mode) already carries its constant bulk
                    // activity here; its tracked population adds to it rather than replacing it
                    *act.entry(nm.clone()).or_insert(0.0) += l * v;
                    match photon_active.iter_mut().find(|entry| entry.1 == key) {
                        Some(entry) => entry.2 += l * v,
                        None => photon_active.push((nm, key, l * v)),
                    }
                    ha += l * v * nu.e_heavy() * EV;
                    hb += l * v * nu.e_light() * EV;
                    hg += l * v * nu.e_em() * EV;
                }
            }
            let heat = Heat {
                total: ha + hb + hg,
                alpha: ha,
                beta: hb,
                gamma: hg,
            };
            // ---- P92 gas: per-species inventory, production and appm. Mirrors the damage
            // section's composition-resolved-atoms idiom below: coupled mode reads the tracked
            // state directly, trace mode adds any tracked delta onto a bulk reservoir's constant
            // baseline (or, for the common case of a non-bulk gas product fed through the unit
            // source, reads the tracked state directly too).
            let gas_out = if spec.options.gas {
                let initial_atoms_per_g: f64 = bulk_inv.values().sum();
                let gas_atoms = |za: (i32, i32)| -> f64 {
                    let mut atoms = bulk_inv.get(&za).copied().unwrap_or(0.0);
                    if let Some(&g) = ch.index.get(&za) {
                        if pos[g] != usize::MAX {
                            if mode == "coupled" {
                                atoms = y[pos[g]];
                            } else if tracked_reservoir.contains(&g) {
                                atoms += y[pos[g]];
                            } else if !bulk.contains_key(&g) {
                                atoms = y[pos[g]];
                            }
                        }
                    }
                    atoms
                };
                let species = |za: (i32, i32)| -> GasSpecies {
                    let atoms_per_g = gas_atoms(za);
                    let initial = bulk_inv.get(&za).copied().unwrap_or(0.0);
                    let produced_atoms_per_g = atoms_per_g - initial;
                    let (appm, inventory_appm) = if initial_atoms_per_g > 0.0 {
                        (
                            produced_atoms_per_g / initial_atoms_per_g * 1e6,
                            atoms_per_g / initial_atoms_per_g * 1e6,
                        )
                    } else {
                        (0.0, 0.0)
                    };
                    GasSpecies {
                        atoms_per_g,
                        produced_atoms_per_g,
                        appm,
                        inventory_appm,
                    }
                };
                let h1 = species(gas::H1);
                let h2 = species(gas::H2);
                let h3 = species(gas::H3);
                let he3 = species(gas::HE3);
                let he4 = species(gas::HE4);
                let h_appm = h1.appm + h2.appm + h3.appm;
                let he_appm = he3.appm + he4.appm;
                let h_inventory_appm = h1.inventory_appm + h2.inventory_appm + h3.inventory_appm;
                let he_inventory_appm = he3.inventory_appm + he4.inventory_appm;
                Some(GasOut {
                    H1: h1,
                    H2: h2,
                    H3: h3,
                    He3: he3,
                    He4: he4,
                    H_appm: h_appm,
                    He_appm: he_appm,
                    H_inventory_appm: h_inventory_appm,
                    He_inventory_appm: he_inventory_appm,
                    initial_atoms_per_g,
                })
            } else {
                None
            };
            // ---- P122 step summary: per-state atoms follow the gas rule above (coupled reads the
            // tracked state; trace adds a tracked reservoir's population onto its constant bulk
            // atoms, reads non-bulk states directly and leaves other bulk states at their constant
            // atoms). The leakage, unit and removal sinks are not nuclide states, so `ch.keys`
            // excludes them by construction; bulk nuclides absent from the chain keep their bulk atoms.
            let mut step_summary = match &spec.summary {
                Some(options) => {
                    let state_atoms = |g: usize, key: (i32, i32)| -> f64 {
                        let mut atoms = bulk_inv.get(&key).copied().unwrap_or(0.0);
                        if pos[g] != usize::MAX {
                            if mode == "coupled" {
                                atoms = y[pos[g]];
                            } else if tracked_reservoir.contains(&g) {
                                atoms += y[pos[g]];
                            } else if !bulk.contains_key(&g) {
                                atoms = y[pos[g]];
                            }
                        }
                        atoms
                    };
                    let initial =
                        |key: &(i32, i32)| bulk_inv.get(key).is_some_and(|atoms| *atoms > 0.0);
                    let mut states: Vec<StateAtoms> = ch
                        .keys
                        .iter()
                        .enumerate()
                        .map(|(g, &key)| StateAtoms {
                            key,
                            atoms: state_atoms(g, key),
                            initial: initial(&key),
                        })
                        .collect();
                    states.extend(absent_atoms.iter().map(|(&key, &atoms)| StateAtoms {
                        key,
                        atoms,
                        initial: initial(&key),
                    }));
                    let leakage_atoms = if pos[ch.leak] != usize::MAX {
                        y.get(pos[ch.leak]).copied().unwrap_or(0.0)
                    } else {
                        0.0
                    };
                    Some(summary::build(
                        options,
                        nuclides,
                        &states,
                        leakage_atoms,
                        spec.material.mass_g,
                        spec.material.density_g_cm3,
                    ))
                }
                None => None,
            };
            if let (Some(tracker), Some(summary)) = (depletion.as_mut(), step_summary.as_mut()) {
                let slot = step_spectrum_id[si].map_or(0, |id| id + 1);
                // the step's declared removal: the diagonal terms `-rate` of its removal edges
                let mut declared: HashMap<usize, f64> = HashMap::new();
                for &(row, column, rate) in &step_removal[si] {
                    if row == column {
                        *declared.entry(column).or_insert(0.0) -= rate;
                    }
                }
                tracker.set_removal(declared);
                summary.depletion =
                    Some(tracker.step(slot, fl.get(), dt.get(), &|column| atoms_of(column, &y)));
            }
            let uncertainty = match (&uncertainty_runtime, &spec.uncertainty) {
                (Some(runtime), Some(options)) => {
                    // P72/P77: a declared unmodeled source resolves to the
                    // prepared unmodeled term — the band emit sees it as
                    // `unmodeled_relative` exactly as if the spec declared
                    // it, with provenance on `certificate.inputs`.
                    let options_resolved;
                    let resolved_u = self
                        .unmodeled_table
                        .as_ref()
                        .and_then(|t| t["resolved_unmodeled_relative"].as_f64())
                        .or_else(|| {
                            self.unmodeled_evalspread
                                .as_ref()
                                .and_then(|t| t["resolved_unmodeled_relative"].as_f64())
                        });
                    let options = match resolved_u {
                        Some(u) => {
                            options_resolved = UncertaintyOptions {
                                unmodeled_relative: Some(u),
                                ..options.clone()
                            };
                            &options_resolved
                        }
                        None => options,
                    };
                    let nominal = ResponseSnapshot {
                        heat: [heat.total, heat.alpha, heat.beta, heat.gamma],
                        activity: act.clone(),
                    };
                    let alternate = response_snapshot(
                        &runtime.alternate_y,
                        &keep,
                        ch,
                        nuclides,
                        bulk_heat_split,
                        &bulk_activity,
                    );
                    if std::env::var_os("ACTINV_TRACE").is_some() {
                        eprintln!("ACTINV_TRACE step={si} unc_emit_start");
                    }
                    let built = Some(build_step_uncertainty(
                        runtime,
                        options,
                        &nominal,
                        &alternate,
                        &ResponseContext {
                            keep: &keep,
                            positions: &pos,
                            chain: ch,
                            nuclides,
                        },
                    )?);
                    if std::env::var_os("ACTINV_TRACE").is_some() {
                        eprintln!("ACTINV_TRACE step={si} unc_emit_done");
                    }
                    built
                }
                (None, None) => None,
                _ => return Err("uncertainty runtime state is inconsistent".into()),
            };
            let radiological = self
                .radiological
                .as_ref()
                .map(|prepared| {
                    prepared
                        .table
                        .evaluate(&act, prepared.options.require_complete)
                        .map_err(|error| format!("radiological step {}: {error}", si + 1))
                })
                .transpose()?;
            let damage = match (&self.damage, &damage_plan) {
                (Some(prepared), Some(plan)) => {
                    // composition-resolved target atoms: the constant reservoir in trace mode
                    // (plus any explicitly fed tracked population), evolved states in coupled mode
                    let mut atoms = bulk_inv.clone();
                    for (&key, target_atoms) in atoms.iter_mut() {
                        match ch.index.get(&key) {
                            Some(&g) if pos[g] != usize::MAX => {
                                if mode == "coupled" {
                                    *target_atoms = y[pos[g]];
                                } else if tracked_reservoir.contains(&g) {
                                    *target_atoms += y[pos[g]];
                                }
                            }
                            _ => {}
                        }
                    }
                    let mut out = prepared.table.fold(plan, &atoms, phi, fl.get());
                    damage_cumulative += out.dpa_rate_per_s * dt.get();
                    out.dpa = damage_cumulative;
                    for (name, element) in out.elements.iter_mut() {
                        let cumulative =
                            damage_cumulative_elements.entry(name.clone()).or_default();
                        *cumulative += element.dpa_rate_per_s * dt.get();
                        element.dpa = *cumulative;
                    }
                    // table 2: exact-NRT and arc-dpa dpa and the uncovered bound accumulate beside the
                    // linear dpa; helium per dpa needs the gas output of the same step
                    recoil_cumulative.accumulate(&mut out, dt.get());
                    let linear_dpa = out.dpa;
                    if let (Some(recoil), Some(gas)) = (out.recoil.as_mut(), gas_out.as_ref()) {
                        if linear_dpa > 0.0 {
                            recoil.he_appm_per_dpa = Some(gas.He_appm / linear_dpa);
                        }
                    }
                    Some(out)
                }
                _ => None,
            };
            let kerma_out = kerma_loaded.as_ref().map(|loaded| {
                let terms = &kerma_terms[step_spectrum_id[si].map_or(0, |id| id + 1)];
                let multiplier = power_last_multiplier.unwrap_or(fl.get());
                let mut contributions = Vec::new();
                let mut covered_atoms = 0.0f64;
                for term in terms {
                    let atoms = atoms_of(term.state, &y);
                    if atoms > 0.0 {
                        covered_atoms += atoms;
                        contributions.push((
                            term.key,
                            atoms,
                            multiplier * term.watts_per_atom * atoms,
                        ));
                    }
                }
                let total_atoms: f64 = (0..ch.keys.len())
                    .map(|g| atoms_of(g, &y))
                    .filter(|atoms| *atoms > 0.0)
                    .sum();
                let damage_energy = loaded.table.has_damage_energy().then(|| {
                    multiplier
                        * terms
                            .iter()
                            .filter_map(|term| {
                                term.damage_eV_per_s_per_atom
                                    .map(|damage| damage * atoms_of(term.state, &y))
                            })
                            .sum::<f64>()
                });
                summarize_kerma(
                    &contributions,
                    covered_atoms,
                    total_atoms,
                    loaded.options.top,
                    multiplier,
                    spec.material.density_g_cm3,
                    damage_energy,
                )
            });
            let photon_source = if want_photons {
                let active_refs: Vec<_> = photon_active
                    .iter()
                    .filter_map(|(name, key, activity)| {
                        nuclides.get(key).map(|nu| (name.as_str(), nu, *activity))
                    })
                    .collect();
                let (mut source, diagnostics) = photon::source_for_step_with(
                    &active_refs,
                    photon_boundaries,
                    &spec.photon.group_structure,
                    physical.mass.get(),
                    response.as_ref(),
                    &material_mass_fractions,
                    material_response_complete,
                    spec.photon.build_up_factor,
                    physical.gamma_cutoff.get(),
                    &photon_model,
                )?;
                // Opt-in components, added after the decay-photon source and never merged into it.
                // Bremsstrahlung first, so the point-source dose can also cover it.
                if let (Some(brems), Some(z_eff)) = (&spec.photon.bremsstrahlung, &brems_z_eff) {
                    photon::add_bremsstrahlung(
                        &mut source,
                        &active_refs,
                        brems,
                        z_eff,
                        physical.mass.get(),
                        response.as_ref(),
                        &material_mass_fractions,
                        material_response_complete,
                        spec.photon.build_up_factor,
                    );
                }
                if let Some(point) = &spec.photon.point_source {
                    photon::add_point_source_dose(
                        &mut source,
                        response.as_ref(),
                        point,
                        physical.mass.get(),
                    );
                }
                photon_diagnostics.push(diagnostics);
                Some(source)
            } else {
                None
            };
            // ---- P125 fission count, burn-up and spontaneous-fission neutron source.
            let fission_out = if fission_count_options.is_some() || sf_nubar.is_some() {
                let count = fission_count_options.map(|options| {
                    fission_count::fission_count(
                        induced_cum,
                        spontaneous_cum,
                        &heavy_metal,
                        options.energy_per_fission_MeV,
                    )
                });
                let spontaneous_neutron_source = sf_nubar.map(|prepared| {
                    // Populated atoms of each SF state: the constant reservoir in trace mode plus
                    // any tracked population, the evolved state alone in coupled mode.
                    let decays: Vec<((i32, i32), f64)> = sf_decay_eff
                        .iter()
                        .map(|&(column, rate)| {
                            let mut atoms = 0.0;
                            if mode == "trace" {
                                atoms += bulk.get(&column).copied().unwrap_or(0.0);
                            }
                            if pos[column] != usize::MAX {
                                atoms += y[pos[column]].max(0.0);
                            }
                            (ch.keys[column], rate * atoms)
                        })
                        .collect();
                    fission_count::sf_neutron_source(&decays, &prepared.nubar)
                });
                Some(FissionStepOut {
                    count,
                    spontaneous_neutron_source,
                })
            } else {
                None
            };
            steps.push(StepOut {
                step: si + 1,
                t_s: t_cum.get(),
                flux: fl.get(),
                flux_weighted_time_s: flux_weighted_time_cum.get(),
                fluence_n_cm2: spec.projectile.is_neutron().then_some(fluence_cum),
                fluence_particles_cm2: (!spec.projectile.is_neutron()).then_some(fluence_cum),
                inventory: inv,
                activity_Bq_per_g: act,
                heat_W_per_g: heat,
                leakage_atoms_per_g: if pos[ch.leak] != usize::MAX {
                    y.get(pos[ch.leak]).copied().unwrap_or(0.0)
                } else {
                    0.0
                },
                removed_atoms_per_g: removed.map(|sink| {
                    if pos[sink] != usize::MAX {
                        y.get(pos[sink]).copied().unwrap_or(0.0)
                    } else {
                        0.0
                    }
                }),
                negative_atoms_zeroed: zeroed,
                total_atoms_per_g: y.iter().sum(),
                n_states_populated: y.iter().filter(|v| **v > 0.0).count(),
                numerical_floor_atoms_per_g: floor,
                n_states_below_floor: n_below,
                atoms_below_floor: atoms_below,
                heat_bound_from_below_floor_W_per_g: heat_below,
                photon_source,
                uncertainty,
                radiological,
                damage,
                gas: gas_out,
                summary: step_summary,
                fission: fission_out,
                kerma: kerma_out,
                power: power_out,
            });
        }
        profiler.finish("schedule_solve_diagnostics", solve_started);
        if std::env::var_os("ACTINV_TRACE").is_some() {
            eprintln!("ACTINV_TRACE solve_done");
        }

        let pathways_started = profiler.start();
        // ---- pathways (trace mode only): give every source its own unit state so one factorisation serves all of them,
        // then each source's contribution is the solve started from that unit state alone. Exact by linearity.
        let want_paths = spec
            .options
            .outputs
            .as_ref()
            .is_none_or(|o| o.iter().any(|x| x == "pathways"));
        let mut pathways: Vec<BTreeMap<String, Vec<Pathway>>> = Vec::new();
        let mut closure = 0.0f64;
        // Feed/removal boundary sources and sinks are not production chains: when a schedule
        // declares them, pathway attribution is suppressed rather than silently mis-attributed.
        // A schedule that switches library is suppressed the same way: the pathway solve below
        // carries the base library's rates only.
        let pathways_suppressed =
            want_paths && mode == "trace" && (has_feed || has_removal || has_step_library);
        if mode == "trace"
            && want_paths
            && (sources.iter().any(|list| !list.is_empty()) || !decay_fed.is_empty())
            && !pathways_suppressed
        {
            // one unit state per (row fed, bulk nuclide), carrying its rate under every spectrum
            let mut agg: BTreeMap<(usize, (i32, i32)), Vec<f64>> = BTreeMap::new();
            for (spectrum, list) in sources.iter().enumerate() {
                for (row, rate, from) in list {
                    if pos[*row] != usize::MAX {
                        agg.entry((*row, *from))
                            .or_insert_with(|| vec![0.0; sources.len()])[spectrum] += rate;
                    }
                }
            }
            let labels: Vec<_> = agg.into_iter().collect();
            let n_react = labels.len();
            // decay of a radioactive bulk nuclide feeds its daughters in every interval, flux or not,
            // so those unit states carry their rate unscaled
            let mut decay_agg: BTreeMap<(usize, (i32, i32)), f64> = BTreeMap::new();
            for (row, from, rate) in &decay_fed {
                if pos[*row] != usize::MAX {
                    *decay_agg.entry((*row, *from)).or_insert(0.0) += rate;
                }
            }
            let decay_labels: Vec<_> = decay_agg.into_iter().collect();
            let origins: Vec<(usize, (i32, i32))> = labels
                .iter()
                .map(|(origin, _)| *origin)
                .chain(decay_labels.iter().map(|(origin, _)| *origin))
                .collect();
            let ns = origins.len();
            let mp = m + ns; // one extra unit state per source
            let ptrip: Vec<(usize, usize, C64)> = dsub
                .iter()
                .filter(|(i, j, _)| *i != pos[ch.unit] && *j != pos[ch.unit])
                .cloned()
                .collect();
            let mut cols: Vec<Vec<f64>> = (0..ns)
                .map(|k| {
                    let mut v = vec![0.0f64; mp];
                    v[m + k] = 1.0;
                    v
                })
                .collect();
            for (si, schedule_step) in sched.iter().enumerate() {
                // the same matrices the solve used: the step's spectrum, at each multiplier it
                // applied (one per sub-interval for a power-driven step)
                let spectrum = step_spectrum_id[si].map_or(0, |id| id + 1);
                let intervals: Vec<(f64, f64)> = match steps[si].power.as_ref() {
                    Some(power) => power
                        .flux_multiplier_per_substep
                        .iter()
                        .map(|&multiplier| (power.substep_duration_s, multiplier))
                        .collect(),
                    None => vec![(
                        schedule_step.duration().get(),
                        schedule_step.multiplier().get(),
                    )],
                };
                for (h, fl) in intervals {
                    let mut trip = ptrip.clone();
                    if fl > 0.0 {
                        // feeds scale with the multiplier like the solve's unit column
                        for (k, ((row, _), rates)) in labels.iter().enumerate() {
                            trip.push((pos[*row], m + k, C64::new(rates[spectrum] * fl, 0.0)));
                        }
                        for (i, j, v) in rsubs[spectrum].iter() {
                            if *i != pos[ch.unit] && *j != pos[ch.unit] {
                                trip.push((*i, *j, v * C64::new(fl, 0.0)));
                            }
                        }
                    }
                    for (d, ((row, _), rate)) in decay_labels.iter().enumerate() {
                        trip.push((pos[*row], m + n_react + d, C64::new(*rate, 0.0)));
                    }
                    // during cooling the reaction feeds are absent; each unit state stays exactly 1 so a
                    // later irradiation sources again
                    let a = Csc::from_triplets(mp, &trip);
                    cols = crate::cram::step_multi(&a, &cols, h, &c)?;
                    for (k, col) in cols.iter_mut().enumerate() {
                        for (other, value) in col[m..].iter_mut().enumerate() {
                            *value = if other == k { 1.0 } else { 0.0 };
                        }
                    }
                }
                // report at every step, ranked, keeping chains above 1e-6 of the nuclide
                let mut per: BTreeMap<String, Vec<Pathway>> = BTreeMap::new();
                for (col, origin) in cols.iter().zip(&origins) {
                    attribute_pathway_column(&mut per, col, &keep[..m], ch, removed, origin);
                }
                // a bulk nuclide that is also a reaction parent can feed one product by decay and by
                // reaction: one chain per (from, first product)
                if !decay_labels.is_empty() {
                    for chains in per.values_mut() {
                        let mut merged: Vec<Pathway> = Vec::with_capacity(chains.len());
                        for p in chains.drain(..) {
                            match merged
                                .iter_mut()
                                .find(|q| q.from == p.from && q.first_product == p.first_product)
                            {
                                Some(q) => q.atoms_per_g += p.atoms_per_g,
                                None => merged.push(p),
                            }
                        }
                        *chains = merged;
                    }
                }
                // closure is measured on the complete decomposition, before any chain is dropped for reporting
                closure = closure.max(closure_gap(&steps[pathways.len()].inventory, &per));
                for (nuclide, v) in per.iter_mut() {
                    if let Some(bad) = v.iter().find(|p| !p.atoms_per_g.is_finite()) {
                        return Err(format!(
                            "pathway decomposition of {nuclide} has a non-finite chain amount ({}) via {}",
                            bad.atoms_per_g, bad.first_product
                        ));
                    }
                    let tot: f64 = v.iter().map(|p| p.atoms_per_g).sum();
                    for p in v.iter_mut() {
                        p.fraction = if tot > 0.0 { p.atoms_per_g / tot } else { 0.0 };
                    }
                    v.sort_by(|a, b| b.atoms_per_g.total_cmp(&a.atoms_per_g));
                    v.retain(|p| p.fraction >= 1e-6); // reporting threshold only; the closure above used every chain
                }
                pathways.push(per);
            }
        }
        profiler.finish("pathway_decomposition", pathways_started);

        // ---- P127 routes: every source-to-target route, integrated exactly over the matrices the solve used
        let pathway_routes = match spec.pathways.as_ref() {
            Some(options) => {
                let routes_started = profiler.start();
                let node_names: Vec<String> = keep
                    .iter()
                    .map(|&g| {
                        if g == ch.leak {
                            "leak".to_owned()
                        } else if g == ch.unit {
                            "unit".to_owned()
                        } else if Some(g) == removed {
                            "removed".to_owned()
                        } else {
                            name_of(ch.keys[g].0, ch.keys[g].1)
                        }
                    })
                    .collect();
                let reservoirs: Vec<String> = route_reservoir_states
                    .iter()
                    .map(|state| match state {
                        Some(c) => name_of(ch.keys[*c].0, ch.keys[*c].1),
                        None => "feed".to_owned(),
                    })
                    .collect();
                // coupled mode starts from the initial nuclides; trace mode starts from its reservoirs
                let initial: Vec<(usize, f64)> = if mode == "coupled" {
                    keep.iter()
                        .enumerate()
                        .filter(|(_, g)| **g != ch.unit && **g != ch.leak && Some(**g) != removed)
                        .filter_map(|(k, g)| (n0[*g] > 0.0).then_some((k, n0[*g])))
                        .collect()
                } else {
                    Vec::new()
                };
                let mut global_labels = crate::pathways::GlobalLabels::new();
                crate::pathways::decay_edge_labels(nuclides, ch, &mut global_labels);
                crate::pathways::reaction_edge_labels(
                    &mut global_labels,
                    lib.rows(),
                    lib_targets,
                    ch,
                    &effective_fission_yields,
                    spec.projectile.is_neutron(),
                );
                let labels = crate::pathways::position_labels(
                    &global_labels,
                    &pos,
                    &route_reservoir_states,
                    m,
                );
                let mut final_atoms: HashMap<String, f64> = HashMap::new();
                let mut activity: HashMap<String, f64> = HashMap::new();
                let mut heat: HashMap<String, f64> = HashMap::new();
                if let Some(last) = steps.last() {
                    for entry in &last.inventory {
                        final_atoms.insert(entry.nuclide.clone(), entry.atoms_per_g);
                        if let Some(nu) = nuclides.get(&(entry.Z * 1000 + entry.A, entry.LISO)) {
                            let decays = nu.lambda() * entry.atoms_per_g;
                            activity.insert(entry.nuclide.clone(), decays);
                            heat.insert(
                                entry.nuclide.clone(),
                                decays * (nu.e_light() + nu.e_em() + nu.e_heavy()),
                            );
                        }
                    }
                }
                let report = crate::pathways::analyse(
                    &crate::pathways::PathwayInput {
                        node_names,
                        reservoirs,
                        steps: route_steps,
                        initial,
                        labels,
                        final_atoms,
                        activity,
                        heat,
                    },
                    options,
                )?;
                profiler.finish("pathway_routes", routes_started);
                Some(
                    serde_json::to_value(&report)
                        .map_err(|error| format!("pathway routes: {error}"))?,
                )
            }
            None => None,
        };

        // P58: per-step pathway aggregation by isomer product, emitted only
        // when the spec requested uncertainty.isomer.
        let isomer_requested = spec
            .uncertainty
            .as_ref()
            .is_some_and(|u| u.isomer.is_some());
        let isomer_pathway_shares = isomer_requested.then(|| {
            let reason = if mode != "trace" {
                "pathway attribution requires trace mode"
            } else if pathways_suppressed && has_step_library {
                "pathway attribution suppressed for schedules that switch activation library"
            } else if pathways_suppressed {
                "pathway attribution suppressed for feed/removal schedules"
            } else {
                "no pathway attribution emitted for this step"
            };
            steps
                .iter()
                .enumerate()
                .map(|(si, _)| match pathways.get(si) {
                    Some(per) if !per.is_empty() => {
                        let mut iso_total = 0.0;
                        let mut all_total = 0.0;
                        let mut by_product: BTreeMap<String, f64> = BTreeMap::new();
                        for chains in per.values() {
                            for p in chains {
                                all_total += p.atoms_per_g;
                                if is_isomer_name(&p.first_product) {
                                    iso_total += p.atoms_per_g;
                                    *by_product.entry(p.first_product.clone()).or_default() +=
                                        p.atoms_per_g;
                                }
                            }
                        }
                        let mut top: Vec<(String, f64)> = by_product.into_iter().collect();
                        top.sort_by(|a, b| b.1.total_cmp(&a.1));
                        top.truncate(10);
                        IsomerPathwayShare {
                            status: "emitted",
                            reason: None,
                            atoms_through_isomer_products_per_g: Some(iso_total),
                            share: (all_total > 0.0).then_some(iso_total / all_total),
                            top_isomer_products: top
                                .into_iter()
                                .map(|(first_product, atoms_per_g)| IsomerPathwayProduct {
                                    first_product,
                                    atoms_per_g,
                                    share_of_isomer_flow: if iso_total > 0.0 {
                                        atoms_per_g / iso_total
                                    } else {
                                        0.0
                                    },
                                })
                                .collect(),
                        }
                    }
                    _ => IsomerPathwayShare {
                        status: "unavailable",
                        reason: Some(reason),
                        atoms_through_isomer_products_per_g: None,
                        share: None,
                        top_isomer_products: Vec::new(),
                    },
                })
                .collect::<Vec<_>>()
        });

        let reporting_started = profiler.start();
        // ---- ledger
        let rate_pruning: Vec<_> = pruned
            .dropped
            .iter()
            .filter_map(|dropped| {
                ch.keys.get(dropped.index).map(|key| {
                    serde_json::json!({
                        "nuclide": name_of(key.0, key.1),
                        "atoms_per_g_bound": dropped.atoms_bound,
                        "feed_atoms_per_g_s_bound": dropped.feed_bound,
                    })
                })
            })
            .collect();
        // P148: activity and heat each state can carry under its population bound, for dropped
        // states (their whole contribution) and kept states (the shortfall from cut inflow).
        let mut activity_bound_by_nuclide: BTreeMap<String, f64> = BTreeMap::new();
        let mut response_bounds = |states: &mut dyn Iterator<Item = (usize, f64)>| -> (f64, f64) {
            let (mut activity, mut heat) = (0.0f64, 0.0f64);
            for (index, atoms_bound) in states {
                let Some(key) = ch.keys.get(index) else {
                    continue;
                };
                let Some(nuclide) = nuclides.get(key) else {
                    continue;
                };
                let a = nuclide.lambda() * atoms_bound;
                activity += a;
                heat += a * (nuclide.e_light() + nuclide.e_em() + nuclide.e_heavy()) * EV;
                *activity_bound_by_nuclide
                    .entry(name_of(key.0, key.1))
                    .or_default() += a;
            }
            (activity, heat)
        };
        let (dropped_activity_bound, dropped_heat_bound) =
            response_bounds(&mut pruned.dropped.iter().map(|d| (d.index, d.atoms_bound)));
        let (kept_activity_bound, kept_heat_bound) =
            response_bounds(&mut pruned.kept_shortfall.iter().copied());
        let activity_bound_Bq_per_g = dropped_activity_bound + kept_activity_bound;
        let heat_bound_W_per_g = dropped_heat_bound + kept_heat_bound;
        let unbounded_states: Vec<String> = pruned
            .unbounded
            .iter()
            .filter_map(|index| ch.keys.get(*index).map(|key| name_of(key.0, key.1)))
            .collect();

        // ---- P65 certified screening
        // The prune bounds are time-independent (they bound the whole schedule), so one
        // widening applies at every step.
        let screen_block = if let Some(screen) = spec.options.screen.as_ref() {
            let bound_for = |response: &str| -> Option<(f64, f64)> {
                // (lower-bound widening, upper-bound widening); heat's upper
                // also absorbs the below-floor bound at emit time.
                if response.starts_with("heat.") {
                    Some((heat_bound_W_per_g, heat_bound_W_per_g))
                } else if response == "activity.total" {
                    Some((activity_bound_Bq_per_g, activity_bound_Bq_per_g))
                } else if let Some(name) = response.strip_prefix("activity:") {
                    let b = activity_bound_by_nuclide.get(name).copied().unwrap_or(0.0);
                    Some((b, b))
                } else {
                    None
                }
            };
            let mut names: Vec<String> = spec
                .uncertainty
                .as_ref()
                .map(|u| u.responses.clone())
                .unwrap_or_default();
            for base in ["heat.total", "activity.total"] {
                if !names.iter().any(|n| n == base) {
                    names.push(base.into());
                }
            }
            let mut certified: serde_json::Map<String, serde_json::Value> = serde_json::Map::new();
            for (si, step) in steps.iter().enumerate() {
                let mut per_resp = serde_json::Map::new();
                for response in &names {
                    let Some((blo, mut bhi)) = bound_for(response) else {
                        continue;
                    };
                    if response.starts_with("heat.") {
                        bhi += step.heat_bound_from_below_floor_W_per_g;
                    }
                    // Prefer the band's conservative edge; an unbanded run
                    // certifies the nominal — labelled honestly.
                    let (lo, hi, edge) = step
                        .uncertainty
                        .as_ref()
                        .and_then(|u| u.responses.get(response))
                        .map(|r| {
                            (
                                r.conservative_interval[0],
                                r.conservative_interval[1],
                                "conservative",
                            )
                        })
                        .unwrap_or_else(|| {
                            let n = nominal_response(step, response);
                            (n, n, "nominal")
                        });
                    per_resp.insert(
                        response.clone(),
                        serde_json::json!({
                            "edge": edge,
                            "lower": lo - blo,
                            "upper": hi + bhi,
                            "bound_lower": blo,
                            "bound_upper": bhi,
                        }),
                    );
                }
                certified.insert(si.to_string(), serde_json::Value::Object(per_resp));
            }
            Some(serde_json::json!({
                "bmin_atoms_per_g": screen.bmin_atoms_per_g,
                "kept_states": keep.len(),
                "dropped_states": pruned.dropped.len(),
                "heat_W_per_g_bound": heat_bound_W_per_g,
                "activity_Bq_per_g_bound": activity_bound_Bq_per_g,
                "certified": serde_json::Value::Object(certified),
            }))
        } else {
            None
        };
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
        for step in &steps {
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
        let fission_yield_inputs: Vec<_> = self
            .fission_yield_inputs
            .iter()
            .map(|(reference, computed_sha, parent)| {
                let data = &self.fission_yields[parent];
                serde_json::json!({
                    "path": reference.path,
                    "sha256_declared": reference.sha256,
                    "sha256": computed_sha,
                    "parent": name_of(parent.0, parent.1),
                    "parent_ZA": parent.0,
                    "parent_LISO": parent.1,
                    "awr": data.awr,
                    "independent": data.independent.iter().map(|table| serde_json::json!({
                        "energy_eV": table.energy_ev,
                        "products": table.products.len(),
                        "sum": table.sum,
                    })).collect::<Vec<_>>(),
                    "cumulative_tables": data.cumulative.len(),
                })
            })
            .collect();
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
        if has_step_library {
            let libraries: Vec<serde_json::Value> = self
                .step_libraries
                .iter()
                .enumerate()
                .map(|(slot, step_library)| {
                    let steps_on: Vec<usize> = sched
                        .iter()
                        .enumerate()
                        .filter(|(_, step)| step.library == Some(slot))
                        .map(|(si, _)| si + 1)
                        .collect();
                    let fluence: f64 = sched
                        .iter()
                        .enumerate()
                        .filter(|(_, step)| step.library == Some(slot))
                        .map(|(si, step)| {
                            let total: f64 = step_spectrum_id[si].map_or_else(
                                || base_flux_total.get(),
                                |id| extra_spectra[id].iter().sum(),
                            );
                            (step.duration() * step.multiplier()).get() * total
                        })
                        .sum();
                    let rates = step_library_ledgers[slot].as_ref();
                    // Initial-material nuclides this library has no row for: they do not react on its steps.
                    let targets_with_rows: BTreeSet<(i32, i32)> = step_library
                        .library
                        .rows()
                        .iter()
                        .filter_map(|row| step_library.library_targets.get(row.target).copied())
                        .collect();
                    let material_nuclides_without_rows: Vec<String> = bulk_inv
                        .keys()
                        .filter(|key| !targets_with_rows.contains(key))
                        .map(|&(za, liso)| name_of(za, liso))
                        .collect();
                    serde_json::json!({
                        "library": step_library.reference.path,
                        "library_sha256": step_library.library_sha,
                        "projectile": step_library.projectile.name(),
                        "group_structure": step_library.group_structure,
                        "steps": steps_on,
                        "fluence_particles_cm2": fluence,
                        "material_nuclides_without_rows": material_nuclides_without_rows,
                        "products_no_evaluated_decay_data": rates.map(|ledger| &ledger.products_no_decay_data),
                        "products_unmapped_to_leakage": rates.map(|ledger| &ledger.products_unmapped),
                        "isomer_state_absent_from_decay_library_used_ground": rates.map(|ledger| &ledger.isomer_fell_back_to_ground),
                        "targets_absent_from_decay_library": rates.map(|ledger| {
                            ledger
                                .targets_absent_from_decay_lib
                                .iter()
                                .map(|(z, l)| format!("{z}_{l}"))
                                .collect::<Vec<_>>()
                        }),
                    })
                })
                .collect();
            ledger.as_object_mut().expect("ledger is an object").insert(
                "step_libraries".into(),
                serde_json::json!({
                    "libraries": libraries,
                    "fluence_note": "schedule.fluence_* and steps[].fluence_* accumulate every step's own spectrum total whatever its projectile; the per-library fluence is listed above",
                    "pathways_suppressed": pathways_suppressed.then_some(
                        "schedule library overrides declared; pathway attribution covers the base library only"
                    ),
                }),
            );
        }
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
        if has_feed || has_removal {
            let mut fed_atoms_per_g: BTreeMap<String, f64> = BTreeMap::new();
            for step in sched.iter() {
                for ((za, liso), rate) in &step.feed {
                    *fed_atoms_per_g.entry(name_of(*za, *liso)).or_insert(0.0) +=
                        rate * step.duration().get();
                }
            }
            let removal_declared: Vec<_> = sched
                .iter()
                .enumerate()
                .flat_map(|(si, step)| {
                    step.removal.iter().map(move |(selector, rate)| {
                        let selected = match selector {
                            crate::spec::RemovalSelector::Nuclide(za, liso) => {
                                vec![name_of(*za, *liso)]
                            }
                            crate::spec::RemovalSelector::Element(z) => ch
                                .keys
                                .iter()
                                .filter(|key| key.0 / 1000 == *z)
                                .map(|key| name_of(key.0, key.1))
                                .collect(),
                        };
                        serde_json::json!({
                            "step": si + 1,
                            "rate_per_s": rate,
                            "selected_states": selected,
                        })
                    })
                })
                .collect();
            ledger.as_object_mut().expect("ledger is an object").insert(
                "feed_removal".into(),
                serde_json::json!({
                    "feed_atoms_per_g_total": fed_atoms_per_g,
                    "removal_declared": removal_declared,
                    "removal_reservoir_exempt": removal_reservoir_exempt,
                    "removed_atoms_per_g_final": steps
                        .last()
                        .and_then(|step| step.removed_atoms_per_g),
                    "pathways_suppressed": pathways_suppressed.then_some(
                        "feed/removal declared; pathway attribution covers production chains only"
                    ),
                }),
            );
        }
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
            // Channel denominators count only positive-rate triplets — the
            // inflow through the channel. Diagonal outflow terms (−λ) sit in
            // the same vectors and would cancel the production measure.
            let total_react: f64 = r_src.iter().map(|(_, _, r)| *r).filter(|r| *r > 0.0).sum();
            let total_decay: f64 = d_src.iter().map(|(_, _, r)| *r).filter(|r| *r > 0.0).sum();
            let fraction = |rate: f64, denom: f64| -> Option<f64> {
                if denom.is_finite() && denom > 0.0 && rate.is_finite() {
                    Some(rate / denom)
                } else {
                    None
                }
            };
            let largest = |map: &BTreeMap<String, f64>| -> Vec<serde_json::Value> {
                let mut v: Vec<(&String, &f64)> = map.iter().collect();
                v.sort_by(|a, b| b.1.total_cmp(a.1));
                v.truncate(3);
                v.iter()
                    .map(|(k, r)| serde_json::json!({"name": k, "rate_coefficient_per_s": r}))
                    .collect()
            };
            let mut reaction_defects = Vec::new();
            for (class, map) in [
                (
                    "products_no_evaluated_decay_data",
                    &led.products_no_decay_data,
                ),
                ("products_unmapped_to_leakage", &led.products_unmapped),
                (
                    "isomer_fell_back_to_ground",
                    &led.isomer_fell_back_to_ground,
                ),
                ("fission_no_yields_to_leakage", &led.fission_no_yields),
            ] {
                if map.is_empty() {
                    continue;
                }
                let rate: f64 = map.values().sum();
                reaction_defects.push(serde_json::json!({
                    "class": class,
                    "instances": map.len(),
                    "rate_coefficient_per_s": rate,
                    "fraction_of_channel_flow": fraction(rate, total_react),
                    "largest": largest(map),
                }));
            }
            if !led.fission_product_leakage.is_empty() {
                let rate: f64 = led
                    .fission_product_leakage
                    .iter()
                    .map(|f| f.production_rate_per_parent_s)
                    .sum();
                let mut by_product: BTreeMap<String, f64> = BTreeMap::new();
                for f in &led.fission_product_leakage {
                    *by_product.entry(f.product.clone()).or_insert(0.0) +=
                        f.production_rate_per_parent_s;
                }
                reaction_defects.push(serde_json::json!({
                    "class": "fission_yield_products_to_leakage",
                    "instances": led.fission_product_leakage.len(),
                    "rate_coefficient_per_s": rate,
                    "fraction_of_channel_flow": fraction(rate, total_react),
                    "largest": largest(&by_product),
                }));
            }
            let mut decay_defects = Vec::new();
            if !ch.ledger.daughters_missing.is_empty() {
                let rate: f64 = ch.ledger.daughters_missing.iter().map(|d| d.2).sum();
                let mut by_name: BTreeMap<String, f64> = BTreeMap::new();
                for (za, liso, r) in &ch.ledger.daughters_missing {
                    *by_name.entry(name_of(*za, *liso)).or_insert(0.0) += *r;
                }
                decay_defects.push(serde_json::json!({
                    "class": "decay_daughters_missing",
                    "instances": ch.ledger.daughters_missing.len(),
                    "rate_coefficient_per_s": rate,
                    "fraction_of_channel_flow": fraction(rate, total_decay),
                    "largest": largest(&by_name),
                }));
            }
            if !ch.ledger.branching_sums.is_empty() {
                let worst = ch
                    .ledger
                    .branching_sums
                    .iter()
                    .map(|((za, liso), s)| {
                        serde_json::json!({
                            "nuclide": name_of(*za, *liso),
                            "branching_sum": s,
                        })
                    })
                    .collect::<Vec<_>>();
                decay_defects.push(serde_json::json!({
                    "class": "decay_branching_sums_off_unity",
                    "instances": worst.len(),
                    "entries": worst,
                }));
            }
            if ch.ledger.sf_branches > 0 {
                decay_defects.push(serde_json::json!({
                    "class": "spontaneous_fission_branches_to_leakage",
                    "instances": ch.ledger.sf_branches,
                }));
            }
            if ch.ledger.unknown_modes > 0 {
                decay_defects.push(serde_json::json!({
                    "class": "unmodelled_decay_branches_to_leakage",
                    "instances": ch.ledger.unknown_modes,
                }));
            }
            let mut unquantified: Vec<serde_json::Value> = Vec::new();
            if !led.targets_absent_from_decay_lib.is_empty() {
                unquantified.push(serde_json::json!({
                    "class": "targets_absent_from_decay_library",
                    "names": led.targets_absent_from_decay_lib.iter()
                        .map(|(z, l)| format!("{z}_{l}")).collect::<Vec<_>>(),
                }));
            }
            if !led.bulk_production_dropped.is_empty() {
                unquantified.push(serde_json::json!({
                    "class": "bulk_production_dropped",
                    "instances": led.bulk_production_dropped.len(),
                }));
            }
            let zeroed: f64 = steps.iter().map(|s| s.negative_atoms_zeroed).sum();
            if zeroed > 0.0 {
                unquantified.push(serde_json::json!({
                    "class": "negative_atoms_zeroed",
                    "atoms_zeroed": zeroed,
                }));
            }
            if !absent.is_empty() {
                unquantified.push(serde_json::json!({
                    "class": "composition_isotopes_absent_from_decay_library",
                    "names": absent.iter().map(|(z, l)| format!("{z}_{l}"))
                        .collect::<Vec<_>>(),
                }));
            }
            if n_fallback > 0 {
                unquantified.push(serde_json::json!({
                    "class": "decay_nuclides_from_fallback",
                    "instances": n_fallback,
                }));
            }
            reaction_defects.sort_by(|a: &serde_json::Value, b| {
                b["rate_coefficient_per_s"]
                    .as_f64()
                    .unwrap_or(0.0)
                    .total_cmp(&a["rate_coefficient_per_s"].as_f64().unwrap_or(0.0))
            });
            decay_defects.sort_by(|a: &serde_json::Value, b| {
                b["rate_coefficient_per_s"]
                    .as_f64()
                    .unwrap_or(0.0)
                    .total_cmp(&a["rate_coefficient_per_s"].as_f64().unwrap_or(0.0))
            });
            let status = if reaction_defects.is_empty()
                && decay_defects.is_empty()
                && unquantified.is_empty()
            {
                "complete"
            } else {
                "incomplete"
            };
            ledger.as_object_mut().expect("ledger is an object").insert(
                "completeness".into(),
                serde_json::json!({
                    "status": status,
                    "reaction_channel": {
                        "total_production_rate_coefficient_per_s": total_react,
                        "defects": reaction_defects,
                    },
                    "decay_channel": {
                        "total_decay_rate_coefficient_per_s": total_decay,
                        "defects": decay_defects,
                    },
                    "unquantified": unquantified,
                }),
            );
        }
        if let Some(prepared) = &self.radiological {
            let coverage_per_step = steps
                .iter()
                .filter_map(|step| {
                    step.radiological.as_ref().map(|radiological| {
                        serde_json::json!({
                            "step": step.step,
                            "responses": radiological.responses.iter().map(|response| {
                                let mut entry = serde_json::json!({
                                    "id": &response.id,
                                    "covered_activity_Bq_per_g": response.covered_activity_Bq_per_g,
                                    "missing_activity_Bq_per_g": response.missing_activity_Bq_per_g,
                                    "activity_coverage_fraction": response.activity_coverage_fraction,
                                    "contributing_nuclide_count": response.contributing_nuclide_count,
                                    "missing_active_nuclides": &response.missing_active_nuclides,
                                });
                                // Present only when a table lists unlimited nuclides or covered
                                // progeny and one is active, so other ledgers keep their bytes.
                                let object = entry.as_object_mut().expect("entry is an object");
                                if !response.unlimited_active_nuclides.is_empty() {
                                    object.insert(
                                        "unlimited_active_nuclides".into(),
                                        serde_json::json!(&response.unlimited_active_nuclides),
                                    );
                                }
                                if !response.covered_by_parent.is_empty() {
                                    object.insert(
                                        "covered_by_parent".into(),
                                        serde_json::json!(&response.covered_by_parent),
                                    );
                                }
                                entry
                            }).collect::<Vec<_>>(),
                        })
                    })
                })
                .collect::<Vec<_>>();
            ledger.as_object_mut().expect("ledger is an object").insert(
                "radiological".into(),
                serde_json::json!({
                    "table_sha256": &prepared.sha256,
                    "require_complete": prepared.options.require_complete,
                    "formula": {
                        "clearance_index_and_waste_index": "sum(1000 * activity_Bq_per_g / limit_Bq_per_kg)",
                        "ingestion_dose_and_inhalation_dose": "sum(activity_Bq_per_g * dose_coefficient_Sv_per_Bq)",
                    },
                    "scenario_semantics": "the caller selects and hash-pins the regulatory or dose-coefficient table; ACTINV applies no intake mass, occupancy, frequency, retention factor or safety factor",
                    "missing_coefficient_semantics": "positive activity without a coefficient is excluded from the value, reported exactly, and never treated as a zero coefficient",
                    "coverage_per_step": coverage_per_step,
                }),
            );
            if prepared.table.has_exemptions() {
                ledger["radiological"]["exemption_semantics"] = "a nuclide the table lists as unlimited, or a progeny whose listed parent has positive activity, is counted as covered activity with zero contribution and is reported separately; it is never in missing_active_nuclides".into();
            }
            if prepared.table.has_a2() {
                ledger["radiological"]["formula"]["a2"] = "sum(activity_Bq_per_g / A2_Bq)".into();
            }
            if prepared.table.has_activity_limit() {
                ledger["radiological"]["formula"]["activity_limit"] =
                    "sum(activity_Bq_per_g / limit_Bq)".into();
            }
        }
        if let (Some(prepared), Some(plan)) = (&self.damage, &damage_plan) {
            let mut damage_ledger = serde_json::json!({
                "table_sha256": &prepared.sha256,
                "require_complete": prepared.options.require_complete,
                "displacement_energy_eV": plan
                    .effective_energies(&prepared.options.displacement_energy_eV),
                "covered_elements": plan
                    .covered_elements
                    .keys()
                    .map(|z| composition::symbol_of(*z).to_string())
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
        if let Some(loaded) = &kerma_loaded {
            let powered: Vec<(usize, &PowerStepOut)> = steps
                .iter()
                .filter_map(|step| step.power.as_ref().map(|power| (step.step, power)))
                .collect();
            ledger.as_object_mut().expect("ledger is an object").insert(
                "kerma".into(),
                serde_json::json!({
                    "table_sha256": &loaded.sha256,
                    "require_complete": loaded.options.require_complete,
                    "uncovered_composition_targets": &kerma_uncovered,
                    "model": "heating = flux_multiplier * sum_i N_i * sum_g K_ig * phi_g * 10^-24 cm^2/b * 1.602176634e-19 W; N_i are the tracked or reservoir inventories at the step end, so transmutation products with a table row contribute and products without one contribute nothing",
                    "units": {
                        "heating_W_per_g": "watts per gram of material",
                        "heating_W_cm3": "watts per cubic centimetre; present only with material.density_g_cm3",
                        "damage_energy_eV_per_g_s": "eV per gram per second from MT=444 rows",
                    },
                    "power": if has_power {
                        Some(serde_json::json!({
                            "steps": powered.len(),
                            "power_tolerance": loaded.options.power_tolerance,
                            "max_substeps": loaded.options.max_substeps,
                            "substeps_total": powered.iter().map(|(_, power)| power.substeps).sum::<usize>(),
                            "max_power_drift": powered
                                .iter()
                                .map(|(_, power)| power.max_power_drift)
                                .fold(0.0f64, f64::max),
                            "steps_not_converged": powered
                                .iter()
                                .filter(|(_, power)| !power.converged)
                                .map(|(step, _)| *step)
                                .collect::<Vec<_>>(),
                            "model": "power = flux_multiplier * sum_i N_i * k_i; each step is split into equal sub-intervals, the multiplier is set at the start of each from the composition then reached, and the split doubles up to max_substeps until every sub-interval's end power is within power_tolerance of the request (relative); the reported drift is that end-of-interval departure",
                            "estimate": "the start-of-run composition sizes the flux used for rate pruning and the burnup-mode decision before the schedule is solved; achieved multipliers are reported per step",
                        }))
                    } else {
                        None
                    },
                }),
            );
            if let Some(uncovered) = &kerma_damage_uncovered {
                ledger["kerma"]["damage_energy_uncovered_composition_targets"] =
                    serde_json::json!(uncovered);
            }
        }
        if let (Some(prepared), Some(plan)) = (&self.shielding, &shield_plan) {
            let (model, channel_map) = if plan.mixture.is_some() {
                (
                    "narrow-resonance flux weighting with the actual mixture: in every group that overlaps a supplied nuclide's resolved range, phi(E) = 1/Sigma_t(E) per unit lethargy with Sigma_t the sum of N_i * sigma_t,i from the Doppler-broadened pointwise cross sections (analytic potential scattering for nuclides without a file), and the applied factor is the phi-weighted mean of the cross section over the whole group divided by its infinite-dilution mean",
                    "mt 2 -> elastic; mt 18/19 -> fission; mt 102 -> capture; all other reactions take the total factor",
                )
            } else if plan.geometry.is_some() {
                (
                    "universal sigmoid curve (Martinho, Goncalves and Salgado): per resolved resonance z = N * sigma_peak * y * sqrt(Gamma_gamma / Gamma), G(z) = (A1 - A2) / (1 + (z/z0)^p) + A2; the per-group applied factor is the Gamma_gamma/E^2 * g*Gamma_n/Gamma weighted mean of G over resonances peaking in the group",
                    "reactions = all: every reaction of a shielded nuclide takes the group factor; reactions = capture: only mt 102 does",
                )
            } else {
                (
                    "Bondarenko: sigma_eff_g = sigma_g * ((1 - c_g) + c_g * f(sigma0_eff, T)); factors interpolate in ln(sigma0) and sqrt(T); outside unresolved ranges f = 1",
                    "mt 2 -> elastic; mt 18/19 -> fission; mt 102 -> capture; all other reactions take the total factor",
                )
            };
            let mut shielding_ledger = serde_json::json!({
                "table_sha256": &prepared.sha256,
                "dilution": plan.dilution,
                "sigma0_fixed_b": plan.sigma0_fixed_b,
                "require_complete": spec.options.require_shielding_complete,
                "sigma0_eff_b": plan.sigma0_eff_b,
                "applied_factors": plan.applied,
                "shielding_uncovered": &plan.uncovered_targets,
                "sigma_p_estimated": &plan.sigma_p_estimated,
                "channels": crate::shielding::CHANNELS,
                "model": model,
                "channel_map": channel_map,
            });
            let shielding_object = shielding_ledger
                .as_object_mut()
                .expect("shielding ledger is an object");
            if !plan.dilution_overrides.is_empty() {
                shielding_object.insert(
                    "dilution_overrides".into(),
                    serde_json::json!(&plan.dilution_overrides),
                );
            }
            if let Some(geometry) = &plan.geometry {
                shielding_object.insert("geometry".into(), serde_json::json!(geometry));
                shielding_object.insert(
                    "resonance_files_sha256".into(),
                    serde_json::json!(&prepared.resonance_sha256),
                );
            }
            if let (Some(report), Some(mixture)) = (&plan.mixture, &prepared.options.mixture) {
                let files: Vec<serde_json::Value> = mixture
                    .data_files()
                    .iter()
                    .zip(&prepared.evaluation_sha256)
                    .map(|(reference, sha256)| {
                        serde_json::json!({"path": &reference.path, "sha256": sha256})
                    })
                    .collect();
                let mut block = serde_json::json!(report);
                block["files"] = serde_json::Value::Array(files);
                shielding_object.insert("mixture".into(), block);
            }
            ledger
                .as_object_mut()
                .expect("ledger is an object")
                .insert("shielding".into(), shielding_ledger);
        }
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
        if let Some(prepared) = &self.spontaneous {
            // Coverage is reported for states that are present in this solve, not for every state
            // in the decay library with an SF branch.
            let active =
                |key: &(i32, i32)| active_fission_parents.contains(&format!("{}_{}", key.0, key.1));
            let active_names = |keys: &[(i32, i32)]| -> Vec<String> {
                let mut keys: Vec<(i32, i32)> =
                    keys.iter().copied().filter(|key| active(key)).collect();
                keys.sort_unstable();
                keys.dedup();
                keys.into_iter().map(|key| name_of(key.0, key.1)).collect()
            };
            let sf_states: Vec<(i32, i32)> = ch
                .ledger
                .sf_decay
                .iter()
                .map(|&(column, _)| ch.keys[column])
                .collect();
            let (with_nubar, without_nubar): (Vec<_>, Vec<_>) = sf_states
                .iter()
                .copied()
                .partition(|key| prepared.nubar.contains_key(key));
            ledger.as_object_mut().expect("ledger is an object").insert(
                "spontaneous_fission".into(),
                serde_json::json!({
                    "yield_files": prepared.yield_inputs.iter().map(|(reference, sha, parents)| serde_json::json!({
                        "path": reference.path,
                        "sha256": sha,
                        "parents": parents.iter().map(|parent| name_of(parent.0, parent.1)).collect::<Vec<_>>(),
                    })).collect::<Vec<_>>(),
                    "yield_selection": "independent yields at the lowest tabulated incident energy (E = 0 for spontaneous fission)",
                    "yield_sum_per_parent": prepared
                        .yields
                        .iter()
                        .filter(|(parent, _)| active(parent))
                        .map(|(parent, products)| (name_of(parent.0, parent.1), products.values().sum::<f64>()))
                        .collect::<BTreeMap<_, _>>(),
                    "routed_to_products": active_names(&ch.ledger.sf_routed),
                    "uncovered_to_leakage": active_names(&ch.ledger.sf_uncovered),
                    "products_to_leakage": ch
                        .ledger
                        .sf_product_leakage
                        .iter()
                        .filter(|entry| active_fission_parents.contains(&entry.parent))
                        .collect::<Vec<_>>(),
                    "nubar_covered": active_names(&with_nubar),
                    "nubar_uncovered": active_names(&without_nubar),
                    "nubar_inputs": prepared.nubar_inputs,
                    "scope": "coverage lists name states present in this solve; states with an SF branch and no yield data keep the branch on leakage, and states with no nu-bar add to uncovered_sf_decays_per_s_per_g, never an estimate",
                }),
            );
        }
        if let (Some(options), Some(runtime)) = (&spec.uncertainty, &uncertainty_runtime) {
            let flux_running = runtime.flux_channel_requested;
            let flux_excluded_entry = if flux_running {
                "systematic flux uncertainty (transport model, geometry, transport nuclear data); statistical tally error is propagated as the flux channel"
            } else {
                "incident-flux uncertainty"
            };
            let mut record = serde_json::json!({
                "method": runtime.method,
                "band_name": runtime.band_name,
                "confidence_level": options.confidence_level,
                "normal_multiplier": runtime.normal_multiplier,
                "collapse_convention": "group-integrated flux is uniform in energy within each activation group; activation cross sections are groupwise constant; the union of activation and covariance boundaries is integrated",
                "active_parameters": runtime.parameters.len(),
                "covered_parameters": runtime.covered_parameter_positions.len(),
                "uncovered_library_rows": runtime.uncovered_library_rows,
                "absent_cross_parameter_pairs": runtime.absent_cross_parameter_pairs,
                "maximum_covariance_asymmetry_barn2": runtime.maximum_covariance_asymmetry_barn2,
                "excluded_blocks": runtime.excluded_blocks,
                "selected_cram_order": spec.options.cram_order,
                "comparison_cram_order": if spec.options.cram_order == 16 { 48 } else { 16 },
                "excluded_sources": [
                    "decay data and MF=32 resonance-parameter covariance",
                    "MF=40 radionuclide-production and yield covariance",
                    "fission/product-yield covariance",
                    flux_excluded_entry,
                    "material-composition uncertainty",
                    "response-coefficient uncertainty",
                    "model discrepancy"
                ],
            });
            if flux_running {
                let object = record.as_object_mut().expect("record is an object");
                object.insert("flux_channel_requested".into(), serde_json::json!(true));
                object.insert(
                    "flux_parameters".into(),
                    serde_json::json!(runtime.flux_parameters.len()),
                );
                object.insert(
                    "flux_held_at_nominal".into(),
                    serde_json::json!("energy-dependent fission-yield selection, pruning and mode selection are held at the nominal run's choices while the flux channel is propagated"),
                );
            }
            if let Some(prepared) = &self.covariance {
                let object = record.as_object_mut().expect("record is an object");
                object.insert(
                    "covariance_builder_fingerprint".into(),
                    prepared
                        .index
                        .get("builder_fingerprint")
                        .cloned()
                        .unwrap_or(serde_json::Value::Null),
                );
                object.insert(
                    "covariance_source_manifest_sha256".into(),
                    prepared
                        .index
                        .get("source_manifest_sha256")
                        .cloned()
                        .unwrap_or(serde_json::Value::Null),
                );
            }
            ledger
                .as_object_mut()
                .expect("ledger is an object")
                .insert("uncertainty".into(), record);
            if options.restrict_tangents_to_covered {
                // Only emitted under restriction — byte-identical ledger for
                // the dense path (sealed result hashes must not move).
                ledger["uncertainty"]["tangents_integrated"] = runtime.tangents.len().into();
                ledger["uncertainty"]["per_parameter_sensitivities"] = "covered_rows_only".into();
            }
        }
        let mut certificate = serde_json::json!({
            "solver": concat!("actinv-core ", env!("CARGO_PKG_VERSION")),
            "entry_point": entry_point,
            "library": spec.library.path, "library_sha256_declared": spec.library.sha256,
            "decay_primary": spec.decay.primary, "decay_fallback": spec.decay.fallback,
            "inputs": {
                "library": {"path": spec.library.path, "sha256": library_sha},
                "library_index": {"path": idx_path, "sha256": index_sha},
                "decay_primary": {"path": spec.decay.primary, "sha256": decay_primary_sha},
                "decay_fallback": spec.decay.fallback.as_ref().filter(|p| !p.is_empty()).zip(decay_fallback_sha.as_ref())
                    .map(|(path, sha)| serde_json::json!({"path": path, "sha256": sha})),
                "decay_overrides": spec.decay.overrides.as_ref().filter(|p| !p.is_empty()).zip(decay_overrides_sha.as_ref())
                    .map(|(path, sha)| serde_json::json!({"path": path, "sha256": sha})),
                "photon_response": spec.photon.response.as_ref().zip(response_sha.as_ref())
                    .map(|(r, sha)| serde_json::json!({"path": r.path, "sha256": sha})),
                "fission_yields": fission_yield_inputs,
            },
            "tables_provenance": composition::provenance(),
            "cram": format!("CRAM-{}, incomplete partial fractions (Pusa, NSE 182:297, 2016)", spec.options.cram_order),
            "mode": mode, "prune": spec.options.prune, "bmin_atoms_per_g": spec.options.bmin_atoms_per_g,
            "material_basis": spec.material.basis,
            "photon": {"group_structure": spec.photon.group_structure, "build_up_factor": spec.photon.build_up_factor,
                       "gamma_constant_cutoff_eV": spec.photon.gamma_constant_cutoff_eV},
            "fission_yields": {
                "energy": spec.fission_yields.energy,
                "fixed_energy_eV": spec.fission_yields.fixed_energy_eV,
                "selection": fission_yield_selection,
            },
        });
        // Opt-in components are recorded only when requested, so default certificates keep their bytes.
        if spec.fission_yields.yields != "independent" {
            certificate["fission_yields"]["yields"] = spec.fission_yields.yields.clone().into();
        }
        if let Some(selection) = &spec.fission_yields.parents {
            certificate["fission_yields"]["parents"] = serde_json::json!(selection);
        }
        if spec.fission_yields.energy == "rate_weighted" {
            certificate["fission_yields"]["weights"] = serde_json::json!(fission_yield_weights);
        }
        if want_depletion {
            certificate["depletion"] = serde_json::json!({
                "formula": "removal per atom = lambda + sum of loss rows (sigma phi multiplier)",
                "uncertainty": if depletion_with_covariance {
                    "sqrt(w^T C w) of the MF=33 covariance, w = sigma_g phi_g / sum(sigma phi)"
                } else {
                    "none (no MF=33 covariance in this run)"
                },
            });
        }
        if let Some(point) = &spec.photon.point_source {
            certificate["photon"]["point_source"] = serde_json::json!({
                "formula": "FISPACT-II manual Eq. 63: D = C sum_i mu_a(E_i) exp(-mu(E_i) r) m_s S(E_i) / (4 pi r^2), group centroids, no build-up",
                "distance_m": point.distance_m,
                "air_attenuation": point.air_attenuation,
                "air_density_g_cm3": point.air_attenuation.then_some(point.air_density_g_cm3),
            });
        }
        if let Some(brems) = &spec.photon.bremsstrahlung {
            certificate["photon"]["bremsstrahlung"] = serde_json::json!({
                "model": "FISPACT-II manual appendix C.7.4, Eqs. 65-68: beta-minus electrons per decay f (summed branching ratio of the beta-minus modes) at the mean energy ER/f of one electron (ER: the STYP=1 average energy per decay of the parent), atom-fraction Z_eff; the Eq. 67 bin-midpoint energy rule, with energy_closure and zero_lower_edge_energy_fraction reported",
                "nuclides": &brems.nuclides,
                "mean_beta_energy": "STYP=1 spectrum average energy per decay of the decay record divided by the beta-minus electrons per decay from its decay modes; never inferred",
            });
        }
        if photon_model.estimate_missing {
            certificate["photon"]["missing_spectra"] = serde_json::json!({
                "request": "estimate",
                "model": photon::ESTIMATE_MODEL_DESCRIPTION,
                "exponent_a": photon::ESTIMATE_EXPONENT,
                "e_max_beta_plus_ec_other_eV": photon::ESTIMATE_DEFAULT_E_MAX_EV,
                "e_max_beta_minus": "2 x mean light-particle energy per decay (MT=457 index 0)",
                "e_max_isomeric_transition": "mean electromagnetic energy per decay (MT=457 index 2)",
                "q_value_cap": "largest Q-value of the decay modes with positive branching, when positive",
                "dose_bounds": "power times the exact smallest and largest dose per unit power over the energy intervals of the groups whose lower edge is below the energy cap (clipped to the cap), valid for any energy-conserving spectrum because the dose model's group centroid lies in its group's interval; energies below the response's lowest give no dose",
            });
        }
        if photon_model.exclude_xrays {
            certificate["photon"]["exclude_xrays"] = serde_json::json!({
                "request": true,
                "rule": "STYP 9 spectra count toward the evaluated total used to scale each nuclide to its mean electromagnetic energy and are then removed from the photon source; the removed power is reported as excluded_xray_power_W_g",
            });
        }
        if let (Some(options), Some(runtime)) = (&spec.uncertainty, &uncertainty_runtime) {
            let flux_running = runtime.flux_channel_requested;
            let flux_excluded_entry = if flux_running {
                "systematic flux (statistical tally error covered by the flux channel)"
            } else {
                "flux"
            };
            let certificate_object = certificate
                .as_object_mut()
                .expect("certificate is an object");
            certificate_object.insert(
                "uncertainty".into(),
                serde_json::json!({
                    "method": runtime.method,
                    "band_name": runtime.band_name,
                    "confidence_level": options.confidence_level,
                    "selected_cram_order": spec.options.cram_order,
                    "comparison_cram_order": if spec.options.cram_order == 16 { 48 } else { 16 },
                    "collapse_convention": "uniform flux per unit energy inside activation groups, integrated on the union boundary grid",
                    "excluded_sources": ["decay/MF=32", "production/MF=40 and yields", flux_excluded_entry, "composition", "response coefficients", "model discrepancy"],
                }),
            );
            if let Some(prepared) = &self.covariance {
                certificate_object
                    .get_mut("inputs")
                    .and_then(serde_json::Value::as_object_mut)
                    .expect("certificate inputs is an object")
                    .insert(
                        "covariance".into(),
                        serde_json::json!({
                            "path": options.covariance.as_ref().map(|c| c.path.as_str()),
                            "sha256_declared": options.covariance.as_ref().map(|c| c.sha256.as_str()),
                            "sha256": prepared.sha256,
                            "index": {"path": prepared.index_path, "sha256": prepared.index_sha256},
                            "source_manifest_sha256": prepared.index.get("source_manifest_sha256"),
                            "builder_fingerprint": prepared.index.get("builder_fingerprint"),
                        }),
                    );
            }
        }
        if decay_only {
            // P124: no activation library was read, so none is certified.
            let certificate_object = certificate
                .as_object_mut()
                .expect("certificate is an object");
            certificate_object.insert("decay_only".into(), serde_json::json!(true));
            let inputs = certificate_object
                .get_mut("inputs")
                .and_then(serde_json::Value::as_object_mut)
                .expect("certificate inputs is an object");
            inputs.insert("library".into(), serde_json::Value::Null);
            inputs.insert("library_index".into(), serde_json::Value::Null);
        }
        if let Some(provenance) = &self.unmodeled_table {
            certificate
                .as_object_mut()
                .expect("certificate is an object")
                .get_mut("inputs")
                .and_then(serde_json::Value::as_object_mut)
                .expect("certificate inputs is an object")
                .insert("unmodeled_table".into(), provenance.clone());
        }
        if let Some(provenance) = &self.unmodeled_evalspread {
            certificate
                .as_object_mut()
                .expect("certificate is an object")
                .get_mut("inputs")
                .and_then(serde_json::Value::as_object_mut)
                .expect("certificate inputs is an object")
                .insert("unmodeled_evalspread".into(), provenance.clone());
        }
        if has_step_library {
            let entries: Vec<serde_json::Value> = self
                .step_libraries
                .iter()
                .map(|step_library| {
                    serde_json::json!({
                        "projectile": step_library.projectile.name(),
                        "library": {"path": step_library.reference.path, "sha256": step_library.library_sha},
                        "library_index": {"path": step_library.index_path, "sha256": step_library.index_sha},
                    })
                })
                .collect();
            certificate
                .as_object_mut()
                .expect("certificate is an object")
                .get_mut("inputs")
                .and_then(serde_json::Value::as_object_mut)
                .expect("certificate inputs is an object")
                .insert("step_libraries".into(), serde_json::Value::Array(entries));
        }
        if let Some(prepared) = &self.radiological {
            let mut metadata = prepared.table.certificate_metadata();
            let metadata_object = metadata
                .as_object_mut()
                .expect("radiological metadata is an object");
            metadata_object.insert(
                "require_complete".into(),
                serde_json::Value::Bool(prepared.options.require_complete),
            );
            metadata_object.insert(
                "scenario_semantics".into(),
                serde_json::Value::String(
                    "the caller selects and hash-pins the regulatory or dose-coefficient table; ACTINV applies no intake mass, occupancy, frequency, retention factor or safety factor".into(),
                ),
            );
            metadata_object.insert(
                "missing_coefficient_semantics".into(),
                serde_json::Value::String(
                    "positive activity without a coefficient is excluded from the value, reported exactly, and never treated as a zero coefficient".into(),
                ),
            );
            let certificate_object = certificate
                .as_object_mut()
                .expect("certificate is an object");
            certificate_object.insert("radiological".into(), metadata);
            certificate_object
                .get_mut("inputs")
                .and_then(serde_json::Value::as_object_mut)
                .expect("certificate inputs is an object")
                .insert(
                    "radiological_table".into(),
                    serde_json::json!({
                        "path": &prepared.options.table.path,
                        "sha256_declared": &prepared.options.table.sha256,
                        "sha256": &prepared.sha256,
                    }),
                );
        }
        if let Some(prepared) = &self.damage {
            let mut metadata = prepared.table.certificate_metadata();
            let metadata_object = metadata
                .as_object_mut()
                .expect("damage metadata is an object");
            metadata_object.insert(
                "require_complete".into(),
                serde_json::Value::Bool(prepared.options.require_complete),
            );
            let spec_energies = &prepared.options.displacement_energy_eV;
            metadata_object.insert(
                "displacement_energy_eV".into(),
                match &damage_plan {
                    Some(plan) => serde_json::to_value(plan.effective_energies(spec_energies)),
                    None => serde_json::to_value(spec_energies),
                }
                .expect("displacement energies serialize"),
            );
            let certificate_object = certificate
                .as_object_mut()
                .expect("certificate is an object");
            certificate_object.insert("damage".into(), metadata);
            certificate_object
                .get_mut("inputs")
                .and_then(serde_json::Value::as_object_mut)
                .expect("certificate inputs is an object")
                .insert(
                    "damage_table".into(),
                    serde_json::json!({
                        "path": &prepared.options.table.path,
                        "sha256_declared": &prepared.options.table.sha256,
                        "sha256": &prepared.sha256,
                    }),
                );
        }
        if let Some(loaded) = &kerma_loaded {
            let mut metadata = loaded.table.certificate_metadata();
            let metadata_object = metadata
                .as_object_mut()
                .expect("kerma metadata is an object");
            metadata_object.insert(
                "require_complete".into(),
                serde_json::Value::Bool(loaded.options.require_complete),
            );
            let certificate_object = certificate
                .as_object_mut()
                .expect("certificate is an object");
            certificate_object.insert("kerma".into(), metadata);
            certificate_object
                .get_mut("inputs")
                .and_then(serde_json::Value::as_object_mut)
                .expect("certificate inputs is an object")
                .insert(
                    "kerma_table".into(),
                    serde_json::json!({
                        "path": &loaded.options.table.path,
                        "sha256_declared": &loaded.options.table.sha256,
                        "sha256": &loaded.sha256,
                    }),
                );
        }
        if let (Some(prepared), Some(plan)) = (&self.shielding, &shield_plan) {
            let certificate_object = certificate
                .as_object_mut()
                .expect("certificate is an object");
            let (format_name, channel_map, method_limits) = if plan.mixture.is_some() {
                (
                    "pointwise-mixture",
                    "mt 2 -> elastic; mt 18/19 -> fission; mt 102 -> capture; all other reactions take the total factor",
                    serde_json::json!([
                        "factors cover the groups that overlap the resolved resonance ranges of the supplied evaluations, each integrated over the whole group; other groups, including the unresolved range, are unshielded (scale 1)",
                        "the weighting spectrum is 1/Sigma_t(E) with the declared mixture's own total: narrow-resonance flux weighting with no resonance-interference or spatial (geometry) effect and no energy-dependent slowing-down source",
                        "pointwise cross sections are the build-library reconstruction (resonance + MF=3 background) Doppler broadened to the run temperature; the total adds each channel's resonance contribution to the MF=3 MT 1 background",
                        "composition nuclides without an evaluation file contribute only the analytic potential-scattering estimate to the mixture total",
                        "damage-energy observables are not shielded",
                        "composition uses the declared material, not evolved inventories",
                    ]),
                )
            } else if plan.geometry.is_some() {
                (
                    "sigmoid-curve-geometry",
                    "reactions = all: every reaction of a shielded nuclide takes the group factor; reactions = capture: only mt 102 does",
                    serde_json::json!([
                        "sigmoid parameters A1, A2, z0, p are the Martinho et al. fit quoted in the FISPACT-II manual (Eqs. 45-48); the peak cross section is the single-level Breit-Wigner value 4*pi/k^2 * g*Gamma_n/Gamma",
                        "Sigma_tot at each resonance counts only the shielded nuclide's own peak; the other mixture components are neglected (resonances are assumed not to overlap)",
                        "Breit-Wigner, Reich-Moore and R-matrix-limited (LRF=7) resolved resonances are used, each as a single level (LRF=7: neutron, capture and all-channel width sums; closed channels contribute nothing; IFG=1 amplitudes become widths 2*P*gamma^2); only levels inside the [EL, EH] of the range that lists them count, and the unresolved range is not shielded",
                        "damage-energy observables are not shielded",
                        "number densities use the declared material and density, not evolved inventories",
                    ]),
                )
            } else {
                (
                    "actinv-shield-table-1",
                    "mt 2 -> elastic; mt 18/19 -> fission; mt 102 -> capture; all other reactions take the total factor",
                    serde_json::json!([
                        "resolved-resonance segments fold a SIGMA1-broadened pointwise quadrature per temperature column; unresolved segments carry PURR-style probability tables",
                        "factors apply to collapsed group rates via the full-group Bondarenko fold: covered segments carry the probability-table weight, the uncovered part is suppressed by sigma0/(sigma0+background total)",
                        "damage-energy observables are not shielded",
                        "composition dilution uses the declared material, not evolved inventories",
                        "sigma_p for composition members absent from the table is the analytic channel-radius estimate",
                    ]),
                )
            };
            let mut shielding_certificate = serde_json::json!({
                "format": format_name,
                "table_sha256": prepared.sha256,
                "dilution": plan.dilution,
                "sigma0_fixed_b": plan.sigma0_fixed_b,
                "temperature_K": self.temperature_K.get(),
                "sigma0_eff_b": plan.sigma0_eff_b,
                "applied_factors": plan.applied,
                "shielding_uncovered": plan.uncovered_targets,
                "sigma_p_estimated": plan.sigma_p_estimated,
                "channel_map": channel_map,
                "method_limits": method_limits,
            });
            let shielding_object = shielding_certificate
                .as_object_mut()
                .expect("shielding certificate is an object");
            if !plan.dilution_overrides.is_empty() {
                shielding_object.insert(
                    "dilution_overrides".into(),
                    serde_json::json!(&plan.dilution_overrides),
                );
            }
            if let Some(geometry) = &plan.geometry {
                shielding_object.insert("geometry".into(), serde_json::json!(geometry));
            }
            if let Some(report) = &plan.mixture {
                shielding_object.insert("mixture".into(), serde_json::json!(report));
            }
            certificate_object.insert("shielding".into(), shielding_certificate);
            let inputs = certificate_object
                .get_mut("inputs")
                .and_then(serde_json::Value::as_object_mut)
                .expect("certificate inputs is an object");
            if let Some(table) = &prepared.options.table {
                inputs.insert(
                    "shielding_table".into(),
                    serde_json::json!({
                        "path": &table.path,
                        "sha256_declared": &table.sha256,
                        "sha256": &prepared.sha256,
                    }),
                );
            }
            if let Some(geometry) = &prepared.options.geometry {
                let files: Vec<serde_json::Value> = geometry
                    .resonance_files
                    .iter()
                    .zip(&prepared.resonance_sha256)
                    .map(|(reference, sha256)| {
                        serde_json::json!({
                            "path": &reference.path,
                            "sha256_declared": &reference.sha256,
                            "sha256": sha256,
                        })
                    })
                    .collect();
                inputs.insert(
                    "shielding_resonance_files".into(),
                    serde_json::Value::Array(files),
                );
            }
            if let Some(mixture) = &prepared.options.mixture {
                let files: Vec<serde_json::Value> = mixture
                    .data_files()
                    .iter()
                    .zip(&prepared.evaluation_sha256)
                    .map(|(reference, sha256)| {
                        serde_json::json!({
                            "path": &reference.path,
                            "sha256_declared": &reference.sha256,
                            "sha256": sha256,
                        })
                    })
                    .collect();
                inputs.insert(
                    format!("shielding_{}_files", mixture.data_kind()),
                    serde_json::Value::Array(files),
                );
            }
        }
        if let Some(prepared) = &self.spontaneous {
            certificate
                .as_object_mut()
                .expect("certificate is an object")
                .get_mut("inputs")
                .and_then(serde_json::Value::as_object_mut)
                .expect("certificate inputs is an object")
                .insert(
                    "spontaneous_fission".into(),
                    serde_json::json!({
                        "yield_files": prepared.yield_inputs.iter().map(|(reference, sha, parents)| serde_json::json!({
                            "path": reference.path,
                            "sha256_declared": reference.sha256,
                            "sha256": sha,
                            "parents": parents.iter().map(|parent| name_of(parent.0, parent.1)).collect::<Vec<_>>(),
                        })).collect::<Vec<_>>(),
                        "nubar": prepared.nubar_inputs,
                    }),
                );
        }
        if !spec.projectile.is_neutron() {
            certificate
                .as_object_mut()
                .expect("certificate is an object")
                .insert(
                    "projectile".into(),
                    serde_json::Value::String(spec.projectile.name().into()),
                );
        }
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
