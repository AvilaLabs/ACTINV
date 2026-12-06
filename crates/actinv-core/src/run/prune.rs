//! Stage 9 of a run: the reaction graph pruned to the states that matter (at the P65 screening bound when screening is requested), and each kept state's position.
use super::*;

impl PreparedRun {
    /// Stage 9 of a run: the reaction graph pruned to the states that matter (at the P65 screening bound when screening is requested), and each kept state's position.
    #[allow(
        clippy::too_many_arguments,
        reason = "pruning reads the schedule, the chain and the partition sink besides the graph"
    )]
    pub(super) fn prune(
        &self,
        spec: &Spec,
        physical: &PhysicalInputs,
        sched: &[PhysicalStep],
        problem: &crate::prune::PruneProblem<'_>,
        ch: &chain::Chain,
        nuclides: &HashMap<(i32, i32), decay::Nuclide>,
        removed: Option<usize>,
        has_partition: bool,
    ) -> Result<Prune, String> {
        let n_total = problem.n;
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
            p => crate::prune::reachable_physical(problem, sched, p == "rate", prune_threshold),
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
                    None if index == ch.leak => "leakage".to_owned(),
                    None if index == ch.unit => "unit".to_owned(),
                    None => "removed".to_owned(),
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
        Ok(Prune {
            pruned,
            keep,
            pos,
            m,
        })
    }
}

/// What `prune` hands to the rest of the run.
pub(super) struct Prune {
    pub(super) pruned: crate::prune::PruneOutcome,
    pub(super) keep: Vec<usize>,
    pub(super) pos: Vec<usize>,
    pub(super) m: usize,
}
