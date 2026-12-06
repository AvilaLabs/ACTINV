//! Stage 10 of a run: the source matrices, the derivative directions and the start vector restricted to the kept states.
use super::uncertainty_setup::{DirectionMap, YieldTangents};
use super::*;

/// Stage 10 of a run: the source matrices, the derivative directions and the start vector restricted to the kept states.
pub(super) fn restrict(
    derivatives: super::formulation::DerivativeSets,
    d_src: &[(usize, usize, f64)],
    r_srcs: &[Vec<(usize, usize, f64)>],
    react_extra: &[Vec<(usize, usize, f64)>],
    n0: &[f64],
    pos: &[usize],
    m: usize,
) -> Restricted {
    let super::formulation::DerivativeSets {
        reaction_derivatives,
        reaction_derivatives_extra,
        yield_derivatives_extra,
        decay_derivatives,
        yield_derivatives,
    } = derivatives;
    let sub = |t: &[(usize, usize, f64)]| -> Vec<(usize, usize, C64)> {
        t.iter()
            .filter(|(i, j, _)| pos[*i] != usize::MAX && pos[*j] != usize::MAX)
            .map(|(i, j, v)| (pos[*i], pos[*j], C64::new(*v, 0.0)))
            .collect()
    };
    let dsub = sub(d_src);
    let rsubs: Vec<Vec<(usize, usize, C64)>> = r_srcs.iter().map(|t| sub(t)).collect();
    // derivative_subs[0] is the base spectrum; one entry per distinct
    // step-spectrum override follows. A row's tangent direction differs
    // per spectrum because the collapse weights differ.
    let to_sub = |derivatives: Vec<chain::ReactionDerivative>,
                  pos: &[usize]|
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
    let mut derivative_subs: Vec<DirectionMap> = Vec::with_capacity(1 + react_extra.len());
    derivative_subs.push(to_sub(reaction_derivatives, pos));
    for extra in reaction_derivatives_extra {
        derivative_subs.push(to_sub(extra, pos));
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
    let to_yield_sub = |derivatives: Vec<chain::YieldDerivative>, pos: &[usize]| -> YieldTangents {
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
    yield_subs.push(to_yield_sub(yield_derivatives, pos));
    for extra in yield_derivatives_extra {
        yield_subs.push(to_yield_sub(extra, pos));
    }
    let mut y = vec![0.0f64; m];
    for (g, v) in n0.iter().enumerate() {
        if *v != 0.0 && pos[g] != usize::MAX {
            y[pos[g]] = *v;
        }
    }
    Restricted {
        dsub,
        rsubs,
        derivative_subs,
        decay_sub,
        yield_subs,
        y,
    }
}

/// What `restrict` hands to the rest of the run: matrices and directions on the kept states.
pub(super) struct Restricted {
    pub(super) dsub: Vec<(usize, usize, C64)>,
    pub(super) rsubs: Vec<Vec<(usize, usize, C64)>>,
    pub(super) derivative_subs: Vec<DirectionMap>,
    pub(super) decay_sub: DirectionMap,
    pub(super) yield_subs: Vec<YieldTangents>,
    pub(super) y: Vec<f64>,
}
