//! Stage 25 of a run: the P127 routes: every source-to-target route, integrated exactly over the matrices the solve used; None unless the spec asks for `pathways`.
use super::*;

impl PreparedRun {
    /// Stage 25 of a run: the P127 routes: every source-to-target route, integrated exactly over the matrices the solve used; None unless the spec asks for `pathways`.
    pub(super) fn pathway_routes(
        &self,
        inputs: &super::solve::SolveInputs<'_>,
        route_reservoir_states: &[Option<usize>],
        steps: &[StepOut],
        route_steps: Vec<crate::pathways::StepGraph>,
        profiler: &mut RunProfiler,
    ) -> Result<Option<serde_json::Value>, String> {
        let super::solve::SolveInputs {
            spec,
            lib,
            lib_targets,
            ch,
            nuclides,
            mode,
            removed,
            keep,
            pos,
            m,
            n0,
            effective_fission_yields,
            ..
        } = *inputs;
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
                    effective_fission_yields,
                    spec.projectile.is_neutron(),
                );
                let labels = crate::pathways::position_labels(
                    &global_labels,
                    pos,
                    route_reservoir_states,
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
        Ok(pathway_routes)
    }
}
