//! Stage 16 of a run: the per-step boundary sources and first-order sinks (P23): feed as unit-state source edges, removal as edges into the dedicated sink plus a diagonal loss, and the reservoir nuclides that carry a tracked population in trace mode.
use super::*;

impl PreparedRun {
    /// Stage 16 of a run: the per-step boundary sources and first-order sinks (P23): feed as unit-state source edges, removal as edges into the dedicated sink plus a diagonal loss, and the reservoir nuclides that carry a tracked population in trace mode.
    #[allow(
        clippy::too_many_arguments,
        reason = "a stage of the run reads that many of the earlier stages' values"
    )]
    pub(super) fn feed_removal(
        &self,
        sched: &[PhysicalStep],
        ch: &chain::Chain,
        mode: &str,
        bulk: &HashMap<usize, f64>,
        decay_edges: &[(usize, usize, f64)],
        react: &[(usize, usize, f64)],
        react_extra: &[Vec<(usize, usize, f64)>],
        has_partition: bool,
    ) -> Result<FeedRemoval, String> {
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
            for &(key, rate) in &step.feed {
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
        Ok(FeedRemoval {
            has_feed,
            has_removal,
            removed,
            n_total,
            step_feed,
            tracked_reservoir,
            step_removal,
            removal_reservoir_exempt,
        })
    }
}

/// What `feed_removal` hands to the rest of the run.
pub(super) struct FeedRemoval {
    pub(super) has_feed: bool,
    pub(super) has_removal: bool,
    pub(super) removed: Option<usize>,
    pub(super) n_total: usize,
    pub(super) step_feed: Vec<Vec<(usize, usize, f64)>>,
    pub(super) tracked_reservoir: std::collections::HashSet<usize>,
    pub(super) step_removal: Vec<Vec<(usize, usize, f64)>>,
    pub(super) removal_reservoir_exempt: Vec<String>,
}
