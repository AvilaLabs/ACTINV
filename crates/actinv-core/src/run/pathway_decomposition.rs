//! Stage 24 of a run: the trace-mode pathway attribution: every source gets its own unit state, so one factorisation serves all of them and each source's contribution is the solve started from that unit state alone (exact by linearity).
use super::*;

impl PreparedRun {
    /// Stage 24 of a run: the trace-mode pathway attribution: every source gets its own unit state, so one factorisation serves all of them and each source's contribution is the solve started from that unit state alone (exact by linearity).
    pub(super) fn pathway_decomposition(
        &self,
        inputs: &super::solve::SolveInputs<'_>,
        steps: &[StepOut],
    ) -> Result<PathwayDecomposition, String> {
        let super::solve::SolveInputs {
            spec,
            ch,
            mode,
            sched,
            step_spectrum_id,
            has_feed,
            has_removal,
            has_step_library,
            removed,
            keep,
            pos,
            m,
            dsub,
            rsubs,
            sources,
            decay_fed,
            c,
            ..
        } = *inputs;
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
            for (row, from, rate) in decay_fed {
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
                        for (i, j, v) in &rsubs[spectrum] {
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
                    cols = crate::cram::step_multi(&a, &cols, h, c)?;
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
                for (nuclide, v) in &mut per {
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
        Ok(PathwayDecomposition {
            pathways,
            closure,
            pathways_suppressed,
        })
    }
}

/// What `pathway_decomposition` hands to the rest of the run.
pub(super) struct PathwayDecomposition {
    pub(super) pathways: Vec<BTreeMap<String, Vec<Pathway>>>,
    pub(super) closure: f64,
    pub(super) pathways_suppressed: bool,
}
