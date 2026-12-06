//! Stage 7 of a run: the solve's matrices for the chosen mode — decay and reaction triplets (trace mode: bulk isotopes as constant sources through the unit state), their derivative sets, and the bulk heat and photon terms.
use super::*;

impl PreparedRun {
    /// Stage 7 of a run: the solve's matrices for the chosen mode — decay and reaction triplets (trace mode: bulk isotopes as constant sources through the unit state), their derivative sets, and the bulk heat and photon terms.
    #[allow(
        clippy::too_many_arguments,
        reason = "a stage of the run reads that many of the earlier stages' values"
    )]
    pub(super) fn formulation(
        &self,
        spec: &Spec,
        ch: &chain::Chain,
        mode: &str,
        nuclides: &HashMap<(i32, i32), decay::Nuclide>,
        decay_edges: Vec<(usize, usize, f64)>,
        lambda_eff: &[f64],
        react: Vec<(usize, usize, f64)>,
        react_extra: &[Vec<(usize, usize, f64)>],
        react_extra_assembly: Vec<chain::ReactionAssembly>,
        assembly_derivatives: Vec<chain::ReactionDerivative>,
        assembly_yield_derivatives: Vec<chain::YieldDerivative>,
        bulk: &HashMap<usize, f64>,
        tracked_reservoir: &std::collections::HashSet<usize>,
        led: &mut RateLedger,
    ) -> Formulation {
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
                for (r, c, v) in *react_i {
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
            for derivative in &assembly_derivatives {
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
            for derivative in &assembly_yield_derivatives {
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
            r_srcs.push(react);
            for extra in react_extra {
                r_srcs.push(extra.clone());
            }
            reaction_derivatives = assembly_derivatives;
            yield_derivatives = assembly_yield_derivatives;
            for (i, extra) in react_extra_assembly.into_iter().enumerate() {
                reaction_derivatives_extra[i] = extra.derivatives;
                yield_derivatives_extra[i] = extra.yield_derivatives;
            }
        }
        Formulation {
            want_routes,
            unit_origin_decay,
            unit_origin_react,
            sources,
            d_src,
            decay_fed,
            r_srcs,
            r_src,
            bulk_heat,
            bulk_heat_split,
            bulk_photon_active,
            derivatives: DerivativeSets {
                reaction_derivatives,
                reaction_derivatives_extra,
                yield_derivatives_extra,
                decay_derivatives,
                yield_derivatives,
            },
        }
    }
}

/// What `formulation` hands to the rest of the run.
pub(super) struct Formulation {
    pub(super) derivatives: DerivativeSets,
    pub(super) want_routes: bool,
    pub(super) unit_origin_decay: Vec<(usize, usize, f64)>,
    pub(super) unit_origin_react: Vec<Vec<(usize, usize, f64)>>,
    pub(super) sources: Vec<Vec<PathwaySource>>,
    pub(super) d_src: Vec<(usize, usize, f64)>,
    pub(super) decay_fed: Vec<(usize, (i32, i32), f64)>,
    pub(super) r_srcs: Vec<Vec<(usize, usize, f64)>>,
    pub(super) r_src: Vec<(usize, usize, f64)>,
    pub(super) bulk_heat: f64,
    pub(super) bulk_heat_split: (f64, f64, f64),
    pub(super) bulk_photon_active: Vec<(String, (i32, i32), f64)>,
}

/// The run's derivative sets, consumed when they are restricted to the kept states.
pub(super) struct DerivativeSets {
    pub(super) reaction_derivatives: Vec<chain::ReactionDerivative>,
    pub(super) reaction_derivatives_extra: Vec<Vec<chain::ReactionDerivative>>,
    pub(super) yield_derivatives_extra: Vec<Vec<chain::YieldDerivative>>,
    pub(super) decay_derivatives: Vec<(usize, usize, usize, f64)>,
    pub(super) yield_derivatives: Vec<chain::YieldDerivative>,
}
