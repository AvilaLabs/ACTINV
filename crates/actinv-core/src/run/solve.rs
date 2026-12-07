//! Stage 23 of a run: the schedule solved step by step: partition (P124) and power-driven sub-stepping (P126), the CRAM step (with the uncertainty tangents), and each step's inventory, heat, gas, summary, uncertainty, damage, kerma, photon and fission outputs.
use super::*;

/// What the schedule solve, and the analyses that read its inputs after it, take from the earlier stages,
/// borrowed once and passed as one value.
#[derive(Clone, Copy)]
pub(super) struct SolveInputs<'a> {
    pub(super) spec: &'a Spec,
    pub(super) physical: &'a PhysicalInputs,
    pub(super) lib: &'a ActivationLibrary,
    pub(super) lib_targets: &'a [(i32, i32)],
    pub(super) ch: &'a chain::Chain,
    pub(super) nuclides: &'a HashMap<(i32, i32), decay::Nuclide>,
    pub(super) bulk_inv: &'a composition::IsotopeInventory,
    pub(super) cdiag: &'a composition::CompositionDiag,
    pub(super) material_mass_fractions: &'a BTreeMap<String, f64>,
    pub(super) kerma_loaded: &'a Option<LoadedKerma>,
    pub(super) kerma_terms: &'a [Vec<KermaTerm>],
    pub(super) sched: &'a [PhysicalStep],
    pub(super) step_spectrum_id: &'a [Option<usize>],
    pub(super) extra_spectra: &'a [&'a [f64]],
    pub(super) estimated_multiplier: &'a [Option<f64>],
    pub(super) mode: &'a str,
    pub(super) bulk: &'a HashMap<usize, f64>,
    pub(super) tracked_reservoir: &'a HashSet<usize>,
    pub(super) bulk_photon_active: &'a Vec<(String, (i32, i32), f64)>,
    pub(super) bulk_heat_split: (f64, f64, f64),
    pub(super) want_routes: bool,
    pub(super) unit_origin_decay: &'a [(usize, usize, f64)],
    pub(super) unit_origin_react: &'a [Vec<(usize, usize, f64)>],
    pub(super) has_feed: bool,
    pub(super) has_removal: bool,
    pub(super) has_step_library: bool,
    pub(super) removed: Option<usize>,
    pub(super) keep: &'a [usize],
    pub(super) pos: &'a [usize],
    pub(super) m: usize,
    pub(super) dsub: &'a Vec<(usize, usize, C64)>,
    pub(super) rsubs: &'a [Vec<(usize, usize, C64)>],
    pub(super) step_feed: &'a [Vec<(usize, usize, f64)>],
    pub(super) step_removal: &'a [Vec<(usize, usize, f64)>],
    pub(super) damage_plan: &'a Option<crate::damage::DamagePlan>,
    pub(super) led: &'a RateLedger,
    pub(super) fission_rates_extra: &'a [BTreeMap<usize, f64>],
    pub(super) decay_factors: &'a BTreeMap<(i32, i32), f64>,
    pub(super) phi: &'a [f64],
    pub(super) c: &'a Cram,
    pub(super) photon_model: &'a photon::SourceModel,
    pub(super) sources: &'a [Vec<PathwaySource>],
    pub(super) decay_fed: &'a [(usize, (i32, i32), f64)],
    pub(super) n0: &'a [f64],
    pub(super) effective_fission_yields: &'a HashMap<(i32, i32), fission::EffectiveYields>,
}

impl PreparedRun {
    /// Stage 23 of a run: the schedule solved step by step: partition (P124) and power-driven sub-stepping (P126), the CRAM step (with the uncertainty tangents), and each step's inventory, heat, gas, summary, uncertainty, damage, kerma, photon and fission outputs.
    pub(super) fn solve_schedule(
        &self,
        inputs: &SolveInputs<'_>,
        mut y: Vec<f64>,
        uncertainty_runtime: &mut Option<UncertaintyRuntime>,
        depletion: &mut Option<DepletionTracker>,
        profiler: &mut RunProfiler,
    ) -> Result<Solved, String> {
        let SolveInputs {
            spec,
            physical,
            ch,
            nuclides,
            bulk_inv,
            cdiag,
            material_mass_fractions,
            kerma_loaded,
            kerma_terms,
            sched,
            step_spectrum_id,
            extra_spectra,
            estimated_multiplier,
            mode,
            bulk,
            tracked_reservoir,
            bulk_photon_active,
            bulk_heat_split,
            want_routes,
            unit_origin_decay,
            unit_origin_react,
            removed,
            keep,
            pos,
            m,
            dsub,
            rsubs,
            step_feed,
            step_removal,
            damage_plan,
            phi,
            c,
            photon_model,
            ..
        } = *inputs;
        let response = &self.response;
        let alternate_c = spec.uncertainty.as_ref().map(|_| {
            cram(if spec.options.cram_order == 16 {
                48
            } else {
                16
            })
        });
        // Reverse-mode propagation: the forward pass records a tape and defers each step's band;
        // the sweep after the loop produces the sensitivities. Power-driven steps cannot combine
        // with uncertainty (spec validation), so no step here is power-driven.
        let adjoint_mode = match (uncertainty_runtime.as_mut(), &spec.uncertainty) {
            (Some(runtime), Some(options)) => {
                let chosen = use_adjoint(options, runtime, sched.len(), m);
                runtime.adjoint = chosen;
                if chosen {
                    for tangent in &mut runtime.tangents {
                        *tangent = Vec::new();
                    }
                }
                chosen
            }
            _ => false,
        };
        let mut tapes: Vec<StepTape> = Vec::new();
        let mut deferred: Vec<DeferredBand> = Vec::new();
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
            .map(|_| photon::material_z_eff(bulk_inv, &cdiag.unknown));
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
        let super::route_setup::RouteSetup {
            route_reservoir_states,
            route_index_of,
            route_feed_index,
            route_fission_drop,
            route_fission_drop_positions,
        } = self.route_setup(inputs)?;
        let mut route_steps: Vec<crate::pathways::StepGraph> = Vec::new();
        // ---- P125 fission count (opt-in).
        let fission_count_options = spec.options.fission.as_ref();
        let sf_nubar = self
            .spontaneous
            .as_ref()
            .filter(|prepared| !prepared.nubar.is_empty());
        let super::fission_count_setup::FissionCountSetup {
            sf_decay_eff,
            induced_edges,
            spontaneous_edges,
            heavy_metal,
        } = self.fission_count_setup(inputs);
        let mut induced_cum = 0.0f64;
        let mut spontaneous_cum = 0.0f64;
        // One step's matrix triplets: decay, the step spectrum's reactions scaled by the flux
        // multiplier, and the declaring step's feed/removal terms (not flux-scaled).
        let assemble_triplets =
            |si: usize, rs: &[(usize, usize, C64)], multiplier: f64| -> Vec<(usize, usize, C64)> {
                let mut trip = dsub.clone();
                if multiplier > 0.0 {
                    for (i, j, v) in rs {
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
            let mut step_partitions: Vec<(Vec<usize>, usize, f64)> = Vec::new();
            let mut clipped_indices: Vec<usize> = Vec::new();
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
                    for (&(za, _), atoms) in &mut absent_atoms {
                        if za / 1000 == z {
                            let moved = *atoms * (1.0 - kept);
                            *atoms -= moved;
                            y[sink_position] += moved;
                            removed_atoms += moved;
                        }
                    }
                    if let Some(runtime) = uncertainty_runtime.as_mut() {
                        if adjoint_mode {
                            step_partitions.push((members.clone(), sink_position, kept));
                        } else {
                            for tangent in &mut runtime.tangents {
                                partition_move(tangent, &members, sink_position, kept);
                            }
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
                let tracked = if pos[g] == usize::MAX {
                    0.0
                } else {
                    state[pos[g]]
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
                        let mut next = cram_step(&a, state, h, c)?.0;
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
                for &(row, state, rate) in unit_origin_decay {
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
                let mut augmented = trip;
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
                let counted = cram_step(&augmented_matrix, &counted, dt.get(), c)?.0;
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
                if adjoint_mode {
                    if std::env::var_os("ACTINV_TRACE").is_some() {
                        eprintln!("ACTINV_TRACE step={si} adjoint_tape_step_start");
                    }
                    tapes.push(StepTape {
                        matrix: a.clone(),
                        start: y.clone(),
                        dt: dt.get(),
                        direction_scales,
                        partitions: std::mem::take(&mut step_partitions),
                        clipped: Vec::new(),
                    });
                    y = cram_step(&a, &y, dt.get(), c)?.0;
                    if std::env::var_os("ACTINV_TRACE").is_some() {
                        eprintln!("ACTINV_TRACE step={si} adjoint_tape_step_done");
                    }
                } else {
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
                        c,
                    )?;
                    if std::env::var_os("ACTINV_TRACE").is_some() {
                        eprintln!("ACTINV_TRACE step={si} tangent_step_done");
                    }
                    y = tangent_step.state;
                    runtime.tangents = tangent_step.tangents;
                }
                runtime.alternate_y = cram_step(
                    &a,
                    &runtime.alternate_y,
                    dt.get(),
                    alternate_c.as_ref().expect("alternate CRAM is prepared"),
                )?
                .0;
            } else if power_out.is_none() {
                y = cram_step(&a, &y, dt.get(), c)?.0;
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
                        if adjoint_mode {
                            clipped_indices.push(k);
                        } else {
                            for tangent in &mut runtime.tangents {
                                tangent[k] = 0.0;
                            }
                        }
                    }
                }
            }
            if let Some(tape) = tapes.get_mut(si).filter(|_| adjoint_mode) {
                tape.clipped = std::mem::take(&mut clipped_indices);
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
                let Some(nu) = nuclides.get(&key) else {
                    continue;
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
                    let leakage_atoms = if pos[ch.leak] == usize::MAX {
                        0.0
                    } else {
                        y.get(pos[ch.leak]).copied().unwrap_or(0.0)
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
                        keep,
                        ch,
                        nuclides,
                        bulk_heat_split,
                        &bulk_activity,
                    );
                    if adjoint_mode {
                        // the band is built after the backward sweep
                        deferred.push(DeferredBand {
                            options: options.clone(),
                            nominal,
                            alternate,
                        });
                        None
                    } else {
                        if std::env::var_os("ACTINV_TRACE").is_some() {
                            eprintln!("ACTINV_TRACE step={si} unc_emit_start");
                        }
                        let context = ResponseContext {
                            keep,
                            positions: pos,
                            chain: ch,
                            nuclides,
                        };
                        let built = Some(
                            build_step_uncertainty(
                                runtime,
                                options,
                                &nominal,
                                &alternate,
                                &context,
                                &|response| forward_compact(runtime, &context, response),
                            )
                            .map_err(|error| profiler.refuse(error))?,
                        );
                        if std::env::var_os("ACTINV_TRACE").is_some() {
                            eprintln!("ACTINV_TRACE step={si} unc_emit_done");
                        }
                        built
                    }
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
            let damage = match (&self.damage, damage_plan) {
                (Some(prepared), Some(plan)) => {
                    // composition-resolved target atoms: the constant reservoir in trace mode
                    // (plus any explicitly fed tracked population), evolved states in coupled mode
                    let mut atoms = bulk_inv.clone();
                    for (&key, target_atoms) in &mut atoms {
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
                    for (name, element) in &mut out.elements {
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
                    material_mass_fractions,
                    material_response_complete,
                    spec.photon.build_up_factor,
                    physical.gamma_cutoff.get(),
                    photon_model,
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
                        material_mass_fractions,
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
                leakage_atoms_per_g: if pos[ch.leak] == usize::MAX {
                    0.0
                } else {
                    y.get(pos[ch.leak]).copied().unwrap_or(0.0)
                },
                removed_atoms_per_g: removed.map(|sink| {
                    if pos[sink] == usize::MAX {
                        0.0
                    } else {
                        y.get(pos[sink]).copied().unwrap_or(0.0)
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
        if adjoint_mode {
            let runtime = uncertainty_runtime
                .as_ref()
                .ok_or("uncertainty runtime state is inconsistent")?;
            let context = ResponseContext {
                keep,
                positions: pos,
                chain: ch,
                nuclides,
            };
            if std::env::var_os("ACTINV_TRACE").is_some() {
                eprintln!("ACTINV_TRACE adjoint_sweep_start");
            }
            let mut compact = adjoint_sweep(runtime, &tapes, &deferred, &context, c)?;
            if std::env::var_os("ACTINV_TRACE").is_some() {
                eprintln!("ACTINV_TRACE adjoint_sweep_done");
            }
            for (si, (band, step)) in deferred.iter().zip(steps.iter_mut()).enumerate() {
                let vectors = std::mem::take(&mut compact[si]);
                if std::env::var_os("ACTINV_TRACE").is_some() {
                    eprintln!("ACTINV_TRACE step={si} unc_emit_start");
                }
                step.uncertainty = Some(
                    build_step_uncertainty(
                        runtime,
                        &band.options,
                        &band.nominal,
                        &band.alternate,
                        &context,
                        &|response| vectors[response].clone(),
                    )
                    .map_err(|error| profiler.refuse(error))?,
                );
                if std::env::var_os("ACTINV_TRACE").is_some() {
                    eprintln!("ACTINV_TRACE step={si} unc_emit_done");
                }
            }
        }
        Ok(Solved {
            steps,
            photon_diagnostics,
            partition_records,
            achieved_multiplier,
            route_steps,
            route_reservoir_states,
            heavy_metal,
        })
    }
}

/// What `solve_schedule` hands to the rest of the run.
pub(super) struct Solved {
    pub(super) steps: Vec<StepOut>,
    pub(super) photon_diagnostics: Vec<PhotonDiagnostics>,
    pub(super) partition_records: Vec<serde_json::Value>,
    pub(super) achieved_multiplier: Vec<f64>,
    pub(super) route_steps: Vec<crate::pathways::StepGraph>,
    pub(super) route_reservoir_states: Vec<Option<usize>>,
    pub(super) heavy_metal: fission_count::HeavyMetal,
}
