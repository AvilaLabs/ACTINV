//! Stage 26 of a run: the activity and heat each pruned state can still carry under its population bound (P148), for dropped states (their whole contribution) and kept states (the shortfall from cut inflow).
use super::*;

impl PreparedRun {
    /// Stage 26 of a run: the activity and heat each pruned state can still carry under its population bound (P148), for dropped states (their whole contribution) and kept states (the shortfall from cut inflow).
    pub(super) fn prune_bounds(
        &self,
        pruned: &crate::prune::PruneOutcome,
        ch: &chain::Chain,
        nuclides: &HashMap<(i32, i32), decay::Nuclide>,
    ) -> PruneBounds {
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

        PruneBounds {
            rate_pruning,
            activity_bound_by_nuclide,
            dropped_activity_bound,
            dropped_heat_bound,
            kept_activity_bound,
            kept_heat_bound,
            activity_bound_Bq_per_g,
            heat_bound_W_per_g,
            unbounded_states,
        }
    }
}

/// What `prune_bounds` hands to the screening block and the ledger.
pub(super) struct PruneBounds {
    pub(super) rate_pruning: Vec<serde_json::Value>,
    pub(super) activity_bound_by_nuclide: BTreeMap<String, f64>,
    pub(super) dropped_activity_bound: f64,
    pub(super) dropped_heat_bound: f64,
    pub(super) kept_activity_bound: f64,
    pub(super) kept_heat_bound: f64,
    pub(super) activity_bound_Bq_per_g: f64,
    pub(super) heat_bound_W_per_g: f64,
    pub(super) unbounded_states: Vec<String>,
}
