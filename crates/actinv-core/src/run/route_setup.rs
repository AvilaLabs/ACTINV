//! Stage 21 of a run: the P127 routes analysis's reservoirs (trace mode bulk nuclides, then the schedule's feed) and, under `pathways.fission_parents` (P153), the fission edges of other parents that leave the route graph.
use super::*;

impl PreparedRun {
    /// Stage 21 of a run: the P127 routes analysis's reservoirs (trace mode bulk nuclides, then the schedule's feed) and, under `pathways.fission_parents` (P153), the fission edges of other parents that leave the route graph.
    pub(super) fn route_setup(
        &self,
        inputs: &super::solve::SolveInputs<'_>,
    ) -> Result<RouteSetup, String> {
        let super::solve::SolveInputs {
            spec,
            lib,
            lib_targets,
            ch,
            nuclides,
            mode,
            bulk,
            pos,
            has_feed,
            want_routes,
            ..
        } = *inputs;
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
        Ok(RouteSetup {
            route_reservoir_states,
            route_index_of,
            route_feed_index,
            route_fission_drop,
            route_fission_drop_positions,
        })
    }
}

/// What `route_setup` hands to the schedule solve.
pub(super) struct RouteSetup {
    pub(super) route_reservoir_states: Vec<Option<usize>>,
    pub(super) route_index_of: HashMap<usize, usize>,
    pub(super) route_feed_index: Option<usize>,
    pub(super) route_fission_drop: HashSet<(usize, usize)>,
    pub(super) route_fission_drop_positions: HashSet<(usize, usize)>,
}
