//! One schedule step's self-contained sections: the partition before the step, the route graph,
//! the fission count, the below-floor statistics, and the inventory, gas, summary, damage, kerma,
//! photon and fission outputs read from the solved state.
use super::*;

/// How a chain state's atoms are read from a solution vector: tracked states directly, a
/// trace-mode reservoir nuclide as its constant bulk plus any tracked delta.
#[derive(Clone, Copy)]
pub(super) struct StateLayout<'a> {
    pub(super) pos: &'a [usize],
    pub(super) mode: &'a str,
    pub(super) bulk: &'a HashMap<usize, f64>,
    pub(super) tracked_reservoir: &'a HashSet<usize>,
}

impl StateLayout<'_> {
    /// Atoms per gram of chain state g in `state`: tracked states directly, a trace-mode
    /// reservoir nuclide as its constant bulk plus any tracked delta (the gas and damage
    /// folds read inventories the same way).
    pub(super) fn atoms_of(&self, g: usize, state: &[f64]) -> f64 {
        let tracked = if self.pos[g] == usize::MAX {
            0.0
        } else {
            state[self.pos[g]]
        };
        if self.mode == "coupled" {
            tracked
        } else {
            match self.bulk.get(&g) {
                Some(reservoir) => {
                    reservoir
                        + if self.tracked_reservoir.contains(&g) {
                            tracked
                        } else {
                            0.0
                        }
                }
                None => tracked,
            }
        }
    }
}

/// The chain, its state positions and the initial inventory, borrowed once for every step.
#[derive(Clone, Copy)]
pub(super) struct ChainView<'a> {
    pub(super) ch: &'a chain::Chain,
    pub(super) keep: &'a [usize],
    pub(super) pos: &'a [usize],
    pub(super) removed: Option<usize>,
    pub(super) nuclides: &'a HashMap<(i32, i32), decay::Nuclide>,
    pub(super) bulk_inv: &'a composition::IsotopeInventory,
    pub(super) layout: StateLayout<'a>,
}

/// What a partition changes besides the state vector.
pub(super) struct PartitionTargets<'a> {
    pub(super) absent_atoms: &'a mut BTreeMap<(i32, i32), f64>,
    pub(super) step_partitions: &'a mut Vec<(Vec<usize>, usize, f64)>,
    pub(super) partition_records: &'a mut Vec<serde_json::Value>,
}

/// PARTITION (P124, FISPACT-II section 4.54): an instantaneous split before the step evolves.
/// Each named element keeps the stated fraction of its atoms in every tracked state; the rest
/// goes to the removal sink. The operator is linear and parameter-independent, so tangents and
/// the comparison solution take it unchanged.
pub(super) fn apply_partition(
    view: &ChainView<'_>,
    partition: &[(i32, f64)],
    si: usize,
    adjoint_mode: bool,
    y: &mut [f64],
    uncertainty_runtime: &mut Option<UncertaintyRuntime>,
    targets: PartitionTargets<'_>,
) {
    let ChainView {
        ch,
        keep,
        pos,
        removed,
        ..
    } = *view;
    let PartitionTargets {
        absent_atoms,
        step_partitions,
        partition_records,
    } = targets;
    if let Some(sink) = removed.filter(|_| !partition.is_empty()) {
        let sink_position = pos[sink];
        for &(z, kept) in partition {
            let members: Vec<usize> = keep
                .iter()
                .enumerate()
                .filter(|&(_, &g)| g < ch.keys.len() && ch.keys[g].0 / 1000 == z)
                .map(|(k, _)| k)
                .collect();
            let mut removed_atoms = partition_move(y, &members, sink_position, kept);
            for (&(za, _), atoms) in &mut *absent_atoms {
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
}

/// The route-graph inputs that do not change from step to step.
pub(super) struct RouteContext<'a> {
    pub(super) unit_origin_decay: &'a [(usize, usize, f64)],
    pub(super) unit_origin_react: &'a [Vec<(usize, usize, f64)>],
    pub(super) index_of: &'a HashMap<usize, usize>,
    pub(super) feed_index: Option<usize>,
    pub(super) fission_drop: &'a HashSet<(usize, usize)>,
    pub(super) fission_drop_positions: &'a HashSet<(usize, usize)>,
    pub(super) step_feed: &'a [Vec<(usize, usize, f64)>],
}

/// One step's route graph: the assembled matrix with the reservoir supply split by origin.
pub(super) fn route_graph(
    routes: &RouteContext<'_>,
    view: &ChainView<'_>,
    si: usize,
    spectrum_id: Option<usize>,
    flux: f64,
    dt: f64,
    trip: &[(usize, usize, C64)],
) -> crate::pathways::StepGraph {
    let pos = view.pos;
    // reservoir supply split by origin: (row position, reservoir, atoms g^-1 s^-1)
    let mut supply: Vec<(usize, usize, f64)> = Vec::new();
    for &(row, state, rate) in routes.unit_origin_decay {
        if let (true, Some(&p)) = (pos[row] != usize::MAX, routes.index_of.get(&state)) {
            supply.push((pos[row], p, rate));
        }
    }
    if flux > 0.0 {
        let slot = spectrum_id.map_or(0, |id| id + 1);
        let origins = routes
            .unit_origin_react
            .get(slot)
            .map_or(&[][..], |origins| origins.as_slice());
        for &(row, state, rate) in origins {
            if routes.fission_drop.contains(&(row, state)) {
                continue;
            }
            if let (true, Some(&p)) = (pos[row] != usize::MAX, routes.index_of.get(&state)) {
                supply.push((pos[row], p, rate * flux));
            }
        }
    }
    if let Some(p) = routes.feed_index {
        for &(state, _, rate) in &routes.step_feed[si] {
            if pos[state] != usize::MAX {
                supply.push((pos[state], p, rate));
            }
        }
    }
    crate::pathways::StepGraph::from_matrix(dt, trip, pos[view.ch.unit], supply)
        .without_edges(routes.fission_drop_positions)
}

/// The fission counters' edges: the induced edges of each spectrum and the spontaneous ones.
pub(super) struct FissionCountEdges<'a> {
    pub(super) induced: &'a [Vec<(usize, f64)>],
    pub(super) spontaneous: &'a [(usize, f64)],
    pub(super) m: usize,
}

/// Fissions in one step, (induced, spontaneous): the two counters accumulate edge-rate times
/// population over the step from the pre-step state, in a solve that only they read.
pub(super) fn fission_count_increments(
    edges: &FissionCountEdges<'_>,
    trip: Vec<(usize, usize, C64)>,
    flux: f64,
    spectrum_id: Option<usize>,
    y: &[f64],
    dt: f64,
    c: &Cram,
) -> Result<(f64, f64), String> {
    let m = edges.m;
    let mut augmented = trip;
    if flux > 0.0 {
        let spectrum_index = spectrum_id.map_or(0, |id| id + 1);
        for &(column, rate) in &edges.induced[spectrum_index] {
            augmented.push((m, column, C64::new(rate * flux, 0.0)));
        }
    }
    for &(column, rate) in edges.spontaneous {
        augmented.push((m + 1, column, C64::new(rate, 0.0)));
    }
    let augmented_matrix = Csc::from_triplets(m + 2, &augmented);
    let mut counted = y.to_vec();
    counted.extend([0.0, 0.0]);
    let counted = cram_step(&augmented_matrix, &counted, dt, c)?.0;
    Ok((counted[m].max(0.0), counted[m + 1].max(0.0)))
}

/// The populations below the legacy CRAM asymptotic scale: (floor, states below it, their
/// atoms, their heat subtotal). Not a bound on matrix/solve roundoff; below-scale populations
/// are reported, not removed.
pub(super) fn below_floor_statistics(
    view: &ChainView<'_>,
    y: &[f64],
    c: &Cram,
) -> (f64, usize, f64, f64) {
    let ChainView {
        ch,
        keep,
        removed,
        nuclides,
        ..
    } = *view;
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
    (floor, n_below, atoms_below, heat_below)
}

/// One step's inventory with the activities and heat it implies.
pub(super) struct StepInventory {
    pub(super) inventory: Vec<NuclideOut>,
    pub(super) activity: BTreeMap<String, f64>,
    pub(super) photon_active: Vec<(String, (i32, i32), f64)>,
    pub(super) heat: Heat,
}

/// The step's inventory, activity per nuclide, photon-active list and heat split from the
/// solved state, on top of the constant bulk activity.
pub(super) fn step_inventory(
    view: &ChainView<'_>,
    y: &[f64],
    bulk_activity: &BTreeMap<String, f64>,
    bulk_photon_active: &[(String, (i32, i32), f64)],
    bulk_heat_split: (f64, f64, f64),
) -> StepInventory {
    let ChainView {
        ch,
        keep,
        removed,
        nuclides,
        ..
    } = *view;
    let mut inv = Vec::new();
    let mut act = bulk_activity.clone();
    let mut photon_active = bulk_photon_active.to_vec();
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
    StepInventory {
        inventory: inv,
        activity: act,
        photon_active,
        heat,
    }
}

/// P92 gas: per-species inventory, production and appm. Mirrors the damage section's
/// composition-resolved-atoms idiom: coupled mode reads the tracked state directly, trace mode
/// adds any tracked delta onto a bulk reservoir's constant baseline (or, for the common case of
/// a non-bulk gas product fed through the unit source, reads the tracked state directly too).
pub(super) fn gas_output(view: &ChainView<'_>, y: &[f64]) -> GasOut {
    let ChainView {
        ch,
        pos,
        bulk_inv,
        layout,
        ..
    } = *view;
    let StateLayout {
        mode,
        bulk,
        tracked_reservoir,
        ..
    } = layout;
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
    GasOut {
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
    }
}

/// P122 step summary: per-state atoms follow the gas rule (coupled reads the tracked state;
/// trace adds a tracked reservoir's population onto its constant bulk atoms, reads non-bulk
/// states directly and leaves other bulk states at their constant atoms). The leakage, unit and
/// removal sinks are not nuclide states, so `ch.keys` excludes them by construction; bulk
/// nuclides absent from the chain keep their bulk atoms.
pub(super) fn summary_output(
    spec: &Spec,
    view: &ChainView<'_>,
    y: &[f64],
    absent_atoms: &BTreeMap<(i32, i32), f64>,
) -> Option<StepSummary> {
    let ChainView {
        ch,
        pos,
        nuclides,
        bulk_inv,
        layout,
        ..
    } = *view;
    let StateLayout {
        mode,
        bulk,
        tracked_reservoir,
        ..
    } = layout;
    match &spec.summary {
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
            let initial = |key: &(i32, i32)| bulk_inv.get(key).is_some_and(|atoms| *atoms > 0.0);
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
    }
}

/// The damage table and plan of a run, with the group fluxes it folds.
pub(super) struct DamageInputs<'a> {
    pub(super) prepared: &'a PreparedDamage,
    pub(super) plan: &'a crate::damage::DamagePlan,
    pub(super) phi: &'a [f64],
}

/// Damage accumulated over the steps so far.
#[derive(Default)]
pub(super) struct DamageCumulative {
    pub(super) dpa: f64,
    pub(super) elements: BTreeMap<String, f64>,
    pub(super) recoil: RecoilCumulative,
}

/// One step's damage: the fold of the composition-resolved target atoms, with the running dpa
/// and the helium per dpa from the same step's gas output.
pub(super) fn damage_output(
    inputs: &DamageInputs<'_>,
    view: &ChainView<'_>,
    y: &[f64],
    flux: f64,
    dt: f64,
    gas_out: Option<&GasOut>,
    cumulative: &mut DamageCumulative,
) -> DamageStepOut {
    let ChainView {
        ch,
        pos,
        bulk_inv,
        layout,
        ..
    } = *view;
    let StateLayout {
        mode,
        tracked_reservoir,
        ..
    } = layout;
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
    let mut out = inputs
        .prepared
        .table
        .fold(inputs.plan, &atoms, inputs.phi, flux);
    cumulative.dpa += out.dpa_rate_per_s * dt;
    out.dpa = cumulative.dpa;
    for (name, element) in &mut out.elements {
        let element_cumulative = cumulative.elements.entry(name.clone()).or_default();
        *element_cumulative += element.dpa_rate_per_s * dt;
        element.dpa = *element_cumulative;
    }
    // table 2: exact-NRT and arc-dpa dpa and the uncovered bound accumulate beside the
    // linear dpa; helium per dpa needs the gas output of the same step
    cumulative.recoil.accumulate(&mut out, dt);
    let linear_dpa = out.dpa;
    if let (Some(recoil), Some(gas)) = (out.recoil.as_mut(), gas_out) {
        if linear_dpa > 0.0 {
            recoil.he_appm_per_dpa = Some(gas.He_appm / linear_dpa);
        }
    }
    out
}

/// One step's kerma heating by nuclide, from the step spectrum's terms and the solved state.
pub(super) fn kerma_output(
    loaded: &LoadedKerma,
    terms: &[KermaTerm],
    view: &ChainView<'_>,
    y: &[f64],
    multiplier: f64,
    density_g_cm3: Option<f64>,
) -> KermaStepOut {
    let layout = view.layout;
    let mut contributions = Vec::new();
    let mut covered_atoms = 0.0f64;
    for term in terms {
        let atoms = layout.atoms_of(term.state, y);
        if atoms > 0.0 {
            covered_atoms += atoms;
            contributions.push((term.key, atoms, multiplier * term.watts_per_atom * atoms));
        }
    }
    let total_atoms: f64 = (0..view.ch.keys.len())
        .map(|g| layout.atoms_of(g, y))
        .filter(|atoms| *atoms > 0.0)
        .sum();
    let damage_energy = loaded.table.has_damage_energy().then(|| {
        multiplier
            * terms
                .iter()
                .filter_map(|term| {
                    term.damage_eV_per_s_per_atom
                        .map(|damage| damage * layout.atoms_of(term.state, y))
                })
                .sum::<f64>()
    });
    summarize_kerma(
        &contributions,
        covered_atoms,
        total_atoms,
        loaded.options.top,
        multiplier,
        density_g_cm3,
        damage_energy,
    )
}

/// What the photon source of a step reads besides the step's active nuclides.
pub(super) struct PhotonContext<'a> {
    pub(super) spec: &'a Spec,
    pub(super) physical: &'a PhysicalInputs,
    pub(super) nuclides: &'a HashMap<(i32, i32), decay::Nuclide>,
    pub(super) boundaries: &'a [f64],
    pub(super) response: Option<&'a PhotonResponse>,
    pub(super) material_mass_fractions: &'a BTreeMap<String, f64>,
    pub(super) material_response_complete: bool,
    pub(super) brems_z_eff: Option<&'a Result<f64, String>>,
    pub(super) model: &'a photon::SourceModel,
}

/// One step's photon source: the decay photons of the active nuclides, then the opt-in
/// components. Its diagnostics are pushed onto `photon_diagnostics`.
pub(super) fn step_photon_source(
    context: &PhotonContext<'_>,
    photon_active: &[(String, (i32, i32), f64)],
    photon_diagnostics: &mut Vec<PhotonDiagnostics>,
) -> Result<PhotonSourceOut, String> {
    let PhotonContext {
        spec,
        physical,
        nuclides,
        boundaries,
        response,
        material_mass_fractions,
        material_response_complete,
        brems_z_eff,
        model,
    } = *context;
    let active_refs: Vec<_> = photon_active
        .iter()
        .filter_map(|(name, key, activity)| {
            nuclides.get(key).map(|nu| (name.as_str(), nu, *activity))
        })
        .collect();
    let (mut source, diagnostics) = photon::source_for_step_with(
        &active_refs,
        boundaries,
        &spec.photon.group_structure,
        physical.mass.get(),
        response,
        material_mass_fractions,
        material_response_complete,
        spec.photon.build_up_factor,
        physical.gamma_cutoff.get(),
        model,
    )?;
    // Opt-in components, added after the decay-photon source and never merged into it.
    // Bremsstrahlung first, so the point-source dose can also cover it.
    if let (Some(brems), Some(z_eff)) = (&spec.photon.bremsstrahlung, brems_z_eff) {
        photon::add_bremsstrahlung(
            &mut source,
            &active_refs,
            brems,
            z_eff,
            physical.mass.get(),
            response,
            material_mass_fractions,
            material_response_complete,
            spec.photon.build_up_factor,
        );
    }
    if let Some(point) = &spec.photon.point_source {
        photon::add_point_source_dose(&mut source, response, point, physical.mass.get());
    }
    photon_diagnostics.push(diagnostics);
    Ok(source)
}

/// The fission-count and spontaneous-fission inputs that do not change from step to step.
pub(super) struct FissionContext<'a> {
    pub(super) options: Option<&'a crate::spec::FissionCountOptions>,
    pub(super) sf_nubar: Option<&'a PreparedSpontaneous>,
    pub(super) sf_decay_eff: &'a [(usize, f64)],
    pub(super) heavy_metal: &'a fission_count::HeavyMetal,
}

/// P125 fission count, burn-up and spontaneous-fission neutron source of one step; `None` when
/// neither is requested.
pub(super) fn fission_output(
    context: &FissionContext<'_>,
    view: &ChainView<'_>,
    y: &[f64],
    induced_cum: f64,
    spontaneous_cum: f64,
) -> Option<FissionStepOut> {
    let FissionContext {
        options: fission_count_options,
        sf_nubar,
        sf_decay_eff,
        heavy_metal,
    } = *context;
    let ChainView {
        ch, pos, layout, ..
    } = *view;
    let StateLayout { mode, bulk, .. } = layout;
    if fission_count_options.is_some() || sf_nubar.is_some() {
        let count = fission_count_options.map(|options| {
            fission_count::fission_count(
                induced_cum,
                spontaneous_cum,
                heavy_metal,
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
    }
}
