//! Composition frame, scalar endpoint algebra, limits and rankings.

use super::*;

/// The balance element, the fixed matrix and the impurity ranges.
#[derive(Clone, Debug)]
pub struct Frame {
    pub balance: String,
    pub matrix: BTreeMap<String, f64>,
    pub imps: BTreeMap<String, Range>,
}

impl Frame {
    /// The nominal weight (wt%) of each impurity element in the frame.
    pub fn nominal(&self) -> BTreeMap<String, f64> {
        self.imps
            .iter()
            .map(|(e, r)| (e.clone(), r.nominal))
            .collect()
    }

    /// Matrix plus the given impurity weights, balance to 100 wt%; zero entries are dropped.
    pub fn comp(&self, imp: &BTreeMap<String, f64>) -> Result<Comp, String> {
        let mut comp: Comp = BTreeMap::new();
        for (e, w) in self.matrix.iter().chain(imp.iter()) {
            *comp.entry(e.clone()).or_insert(0.0) += w;
        }
        let others: f64 = comp.values().sum();
        let rest = 100.0 - others;
        if rest.is_nan() || rest < -1e-9 {
            return Err(format!(
                "matrix and impurities sum to {others} wt%; the balance element {} needs a positive remainder",
                self.balance
            ));
        }
        comp.insert(self.balance.clone(), rest.max(0.0));
        comp.retain(|_, w| *w > 0.0);
        Ok(comp)
    }

    pub(super) fn matrix_total(&self) -> f64 {
        self.matrix.values().sum()
    }
}

pub(super) fn with_weight(
    weights: &BTreeMap<String, f64>,
    element: &str,
    x: f64,
) -> BTreeMap<String, f64> {
    let mut out = weights.clone();
    out.insert(element.to_owned(), x);
    out
}

/// How an endpoint's value follows from a composition.
pub enum Evaluator<'a> {
    /// `offset + sum_e w_e r_e / 100`, `r` the pure elements' values.
    Linear {
        r: &'a BTreeMap<String, f64>,
        offset: f64,
    },
    /// Any function of the composition; `None` where it is unavailable.
    General(&'a dyn Fn(&Comp) -> Option<f64>),
}

impl Evaluator<'_> {
    /// The evaluator's value for the composition `comp`, or `None` where it is unavailable.
    pub fn value(&self, comp: &Comp) -> Option<f64> {
        match self {
            Evaluator::Linear { r, offset } => Some(
                *offset
                    + comp
                        .iter()
                        .map(|(e, w)| w / 100.0 * r.get(e).copied().unwrap_or(0.0))
                        .sum::<f64>(),
            ),
            Evaluator::General(f) => f(comp),
        }
    }
}

/// A limit on one impurity, or the joint factor `k`: the value when it exists, else why not.
#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    pub value: Option<f64>,
    pub status: &'static str,
    pub detail: Option<String>,
    /// The cap, when the limit lies beyond it (the balance element would be exhausted).
    pub capped_at: Option<f64>,
}

impl Limit {
    pub(super) fn found(x: f64) -> Self {
        Self {
            value: Some(x),
            status: "limit",
            detail: None,
            capped_at: None,
        }
    }

    pub(super) fn none(status: &'static str, detail: &str) -> Self {
        Self {
            value: None,
            status,
            detail: Some(detail.to_owned()),
            capped_at: None,
        }
    }

    /// No response because the limit lies beyond `cap`.
    pub(super) fn beyond(cap: f64, detail: &str) -> Self {
        Self {
            capped_at: Some(cap),
            ..Self::none(NO_RESPONSE, detail)
        }
    }
}

/// The weight `x` at which a linear endpoint with slope `g` per wt% and value `v0` at `x = 0`
/// reaches `limit`, as `budget` defines it: no response when `g <= 0`, infeasible when the other
/// constituents already reach the limit. `cap` is the largest weight the balance can give up.
pub fn limit_linear(g: f64, v0: f64, cap: f64, limit: f64) -> Limit {
    if g <= 0.0 {
        Limit::none(NO_RESPONSE, "the impurity does not raise the endpoint")
    } else if v0 >= limit {
        Limit::none(INFEASIBLE, "the other constituents alone reach the limit")
    } else {
        let x = (limit - v0) / g;
        if x >= cap {
            Limit::beyond(
                cap,
                "the limit lies beyond the composition bound (the balance element would be exhausted)",
            )
        } else {
            Limit::found(x)
        }
    }
}

/// The weight `x` in `[0, cap]` at which `f` first reaches `limit`, by bisection to `BISECT_REL`
/// in `x`; assumes `f` increases with `x`. Statuses as `limit_linear`, plus `unavailable` where `f`
/// is `None`.
pub fn limit_bisect(f: &dyn Fn(f64) -> Option<f64>, cap: f64, limit: f64) -> Limit {
    let Some(f0) = f(0.0) else {
        return Limit::none(
            UNAVAILABLE,
            "the endpoint is unavailable without the impurity",
        );
    };
    if f0 >= limit {
        return Limit::none(INFEASIBLE, "the other constituents alone reach the limit");
    }
    let Some(fc) = f(cap) else {
        return Limit::none(
            UNAVAILABLE,
            "the endpoint is unavailable at the composition bound",
        );
    };
    if fc < limit {
        return Limit::beyond(
            cap,
            "the limit is not reached before the balance element is exhausted",
        );
    }
    let (mut lo, mut hi) = (0.0, cap);
    for _ in 0..200 {
        if hi - lo <= BISECT_REL * hi {
            break;
        }
        let mid = 0.5 * (lo + hi);
        match f(mid) {
            None => {
                return Limit::none(
                    UNAVAILABLE,
                    "the endpoint is unavailable inside the bracket",
                )
            }
            Some(v) if v >= limit => hi = mid,
            Some(_) => lo = mid,
        }
    }
    Limit::found(0.5 * (lo + hi))
}

/// Everything the algebra says about one scalar endpoint at one target.
#[derive(Clone, Debug)]
pub struct ImpurityResult {
    pub gradient: Option<f64>,
    pub contribution_nominal: Option<f64>,
    pub contribution_max: Option<f64>,
    pub alone: Option<Limit>,
    pub others_nominal: Option<Limit>,
    pub others_worst: Option<Limit>,
}

/// The analysis of one scalar endpoint: its matrix-only, nominal and worst-case values with the worst-case corner and weights.
#[derive(Clone, Debug)]
pub struct ScalarResult {
    pub matrix_only: Option<f64>,
    pub nominal: Option<f64>,
    pub worst: Option<f64>,
    pub worst_corner: BTreeMap<String, &'static str>,
    pub worst_weights: BTreeMap<String, f64>,
    /// True when the worst case is exact (a linear endpoint), false for a corner maximum.
    pub worst_exact: bool,
    pub corners_evaluated: usize,
    pub unavailable_corners: usize,
    pub impurities: BTreeMap<String, ImpurityResult>,
    pub joint: Option<Limit>,
}

/// Whether an impurity's nominal contribution is below zero.
pub(super) fn negative_at(res: &ScalarResult, element: &str) -> bool {
    res.impurities
        .get(element)
        .and_then(|r| r.contribution_nominal)
        .is_some_and(|c| c < 0.0)
}

pub(super) fn sub(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    Some(a? - b?)
}

/// The gradient of a general endpoint at nominal: a central difference over +-1% of the nominal
/// weight (one-sided at zero or at the composition bound).
pub(super) fn numeric_gradient(
    frame: &Frame,
    eval: &Evaluator,
    element: &str,
    nominal: &BTreeMap<String, f64>,
) -> Result<Option<f64>, String> {
    let w = nominal[element];
    let h = if w > 0.0 { 0.01 * w } else { 1e-6 };
    let lo = (w - h).max(0.0);
    let hi_comp = frame.comp(&with_weight(nominal, element, w + h));
    let hi = if hi_comp.is_ok() { w + h } else { w };
    if hi <= lo {
        return Ok(None);
    }
    let f_hi = eval.value(&frame.comp(&with_weight(nominal, element, hi))?);
    let f_lo = eval.value(&frame.comp(&with_weight(nominal, element, lo))?);
    Ok(sub(f_hi, f_lo).map(|d| d / (hi - lo)))
}

pub(super) type Corner = (
    BTreeMap<String, f64>,
    BTreeMap<String, &'static str>,
    Option<f64>,
    usize,
    usize,
);

/// The corner of the range box with the largest value. Impurities with min = max are fixed.
pub(super) fn enumerate_corners(frame: &Frame, eval: &Evaluator) -> Result<Corner, String> {
    let varying: Vec<&String> = frame
        .imps
        .iter()
        .filter(|(_, r)| r.min < r.max)
        .map(|(e, _)| e)
        .collect();
    if varying.len() > MAX_DOSE_VARYING {
        return Err(format!(
            "{} impurities have a range; a corner maximum is taken over at most {MAX_DOSE_VARYING}",
            varying.len()
        ));
    }
    let weights_of = |mask: u64| -> (BTreeMap<String, f64>, BTreeMap<String, &'static str>) {
        let mut w = BTreeMap::new();
        let mut label = BTreeMap::new();
        for (e, r) in &frame.imps {
            let up = match varying.iter().position(|v| *v == e) {
                Some(j) => (mask >> j) & 1 == 1,
                None => true,
            };
            w.insert(e.clone(), if up { r.max } else { r.min });
            label.insert(e.clone(), if up { "max" } else { "min" });
        }
        (w, label)
    };
    let total: u64 = 1u64 << varying.len();
    let mut best: Option<(f64, u64)> = None;
    let mut unavailable = 0usize;
    for mask in 0..total {
        let (w, _) = weights_of(mask);
        match eval.value(&frame.comp(&w)?) {
            Some(v) => {
                if best.is_none_or(|(b, _)| v > b) {
                    best = Some((v, mask));
                }
            }
            None => unavailable += 1,
        }
    }
    let mask = best.map_or(total - 1, |(_, m)| m);
    let (w, label) = weights_of(mask);
    Ok((w, label, best.map(|(v, _)| v), unavailable, total as usize))
}

pub(super) fn solve_limit(
    frame: &Frame,
    eval: &Evaluator,
    limit: f64,
    ctx: &BTreeMap<String, f64>,
    element: &str,
    gradient: Option<f64>,
) -> Result<Limit, String> {
    let cap = 100.0 - frame.matrix_total() - ctx.values().sum::<f64>();
    match eval {
        Evaluator::Linear { .. } => {
            let v0 = eval
                .value(&frame.comp(ctx)?)
                .ok_or("a linear endpoint has no value")?;
            Ok(limit_linear(gradient.unwrap_or(0.0), v0, cap, limit))
        }
        Evaluator::General(_) => {
            let f = |x: f64| -> Option<f64> {
                eval.value(&frame.comp(&with_weight(ctx, element, x)).ok()?)
            };
            Ok(limit_bisect(&f, cap, limit))
        }
    }
}

/// The joint factor `k` that scales every impurity's nominal weight so the endpoint equals `limit`.
pub(super) fn solve_joint(
    frame: &Frame,
    eval: &Evaluator,
    limit: f64,
    gradients: &BTreeMap<String, Option<f64>>,
    round_off: f64,
) -> Result<Limit, String> {
    let nominal = frame.nominal();
    let total: f64 = nominal.values().sum();
    if total <= 0.0 {
        return Ok(Limit::none(
            NO_RESPONSE,
            "every impurity has a nominal weight of zero",
        ));
    }
    let cap = (100.0 - frame.matrix_total()) / total;
    match eval {
        Evaluator::Linear { .. } => {
            let v_m = eval
                .value(&frame.comp(&BTreeMap::new())?)
                .ok_or("a linear endpoint has no value")?;
            let slope: f64 = nominal
                .iter()
                .map(|(e, w)| w * gradients[e].unwrap_or(0.0))
                .sum();
            let slope = if slope <= round_off { 0.0 } else { slope };
            Ok(limit_linear(slope, v_m, cap, limit))
        }
        Evaluator::General(_) => {
            let f = |k: f64| -> Option<f64> {
                let scaled: BTreeMap<String, f64> =
                    nominal.iter().map(|(e, w)| (e.clone(), k * w)).collect();
                eval.value(&frame.comp(&scaled).ok()?)
            };
            Ok(limit_bisect(&f, cap, limit))
        }
    }
}

/// Analyses a scalar endpoint over the frame's impurity ranges using `eval`, against the optional `limit`.
pub fn analyse_scalar(
    frame: &Frame,
    eval: &Evaluator,
    limit: Option<f64>,
) -> Result<ScalarResult, String> {
    let nominal_w = frame.nominal();
    let value_of = |imp: &BTreeMap<String, f64>| -> Result<Option<f64>, String> {
        Ok(eval.value(&frame.comp(imp)?))
    };
    let matrix_only = value_of(&BTreeMap::new())?;
    let nominal = value_of(&nominal_w)?;
    let r_bal = match eval {
        Evaluator::Linear { r, .. } => r.get(&frame.balance).copied().unwrap_or(0.0),
        Evaluator::General(_) => 0.0,
    };

    let mut gradients: BTreeMap<String, Option<f64>> = BTreeMap::new();
    let mut impurities: BTreeMap<String, ImpurityResult> = BTreeMap::new();
    for (e, range) in &frame.imps {
        let g = match eval {
            Evaluator::Linear { r, .. } => Some((r.get(e).copied().unwrap_or(0.0) - r_bal) / 100.0),
            Evaluator::General(_) => numeric_gradient(frame, eval, e, &nominal_w)?,
        };
        gradients.insert(e.clone(), g);
        let (c_nominal, c_max) = match (eval, g) {
            (Evaluator::Linear { .. }, Some(g)) => (Some(range.nominal * g), Some(range.max * g)),
            _ => {
                let v0 = value_of(&with_weight(&nominal_w, e, 0.0))?;
                let v_max = value_of(&with_weight(&nominal_w, e, range.max))?;
                (sub(nominal, v0), sub(v_max, v0))
            }
        };
        impurities.insert(
            e.clone(),
            ImpurityResult {
                gradient: g,
                contribution_nominal: c_nominal,
                contribution_max: c_max,
                alone: None,
                others_nominal: None,
                others_worst: None,
            },
        );
    }

    let (worst_weights, worst_corner, worst, unavailable_corners, corners_evaluated, exact) =
        match eval {
            Evaluator::Linear { .. } => {
                let mut w = BTreeMap::new();
                let mut label = BTreeMap::new();
                for (e, range) in &frame.imps {
                    // Each impurity at the end its gradient favours; a tie goes to max.
                    let up = gradients[e].unwrap_or(0.0) >= 0.0;
                    w.insert(e.clone(), if up { range.max } else { range.min });
                    label.insert(e.clone(), if up { "max" } else { "min" });
                }
                let v = value_of(&w)?;
                (w, label, v, 0, 1, true)
            }
            Evaluator::General(_) => {
                let (w, label, v, unavailable, count) = enumerate_corners(frame, eval)?;
                (w, label, v, unavailable, count, false)
            }
        };

    // A linear slope no larger than ROUND_OFF_REL of the largest pure-element value is the
    // round-off of two near-equal pure runs (a nuclide neither element makes): no response.
    let round_off = match eval {
        Evaluator::Linear { r, .. } => {
            ROUND_OFF_REL * r.values().fold(0.0_f64, |m, v| m.max(v.abs()))
        }
        Evaluator::General(_) => 0.0,
    };
    let mut joint = None;
    if let Some(l) = limit {
        for e in frame.imps.keys() {
            let g = gradients[e].map(|g| if g <= round_off { 0.0 } else { g });
            let alone = solve_limit(frame, eval, l, &BTreeMap::new(), e, g)?;
            let mut ctx_nominal = nominal_w.clone();
            ctx_nominal.remove(e);
            let mut ctx_worst = worst_weights.clone();
            ctx_worst.remove(e);
            let others_nominal = solve_limit(frame, eval, l, &ctx_nominal, e, g)?;
            let others_worst = solve_limit(frame, eval, l, &ctx_worst, e, g)?;
            if let Some(entry) = impurities.get_mut(e) {
                entry.alone = Some(alone);
                entry.others_nominal = Some(others_nominal);
                entry.others_worst = Some(others_worst);
            }
        }
        joint = Some(solve_joint(frame, eval, l, &gradients, round_off)?);
    }

    Ok(ScalarResult {
        matrix_only,
        nominal,
        worst,
        worst_corner,
        worst_weights,
        worst_exact: exact,
        corners_evaluated,
        unavailable_corners,
        impurities,
        joint,
    })
}

/// Impurity names by contribution at nominal, largest first; impurities without one come last.
pub fn ranking(result: &ScalarResult) -> Vec<String> {
    let mut v: Vec<(&String, Option<f64>)> = result
        .impurities
        .iter()
        .map(|(e, r)| (e, r.contribution_nominal))
        .collect();
    v.sort_by(|a, b| match (a.1, b.1) {
        (Some(x), Some(y)) => y.total_cmp(&x).then(a.0.cmp(b.0)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.0.cmp(b.0),
    });
    v.into_iter().map(|(e, _)| e.clone()).collect()
}

/// The largest per-nuclide shares of an impurity's linear contribution `w (p_i - p_balance) / 100`
/// of the contribution's sign (`negative` for a contribution below zero).
pub fn top_linear(
    parts: &BTreeMap<String, BTreeMap<String, f64>>,
    balance: &str,
    element: &str,
    weight: f64,
    negative: bool,
) -> Vec<(String, f64)> {
    let empty = BTreeMap::new();
    let pi = parts.get(element).unwrap_or(&empty);
    let pb = parts.get(balance).unwrap_or(&empty);
    let names: BTreeSet<&String> = pi.keys().chain(pb.keys()).collect();
    let values = names
        .into_iter()
        .map(|n| {
            let a = pi.get(n).copied().unwrap_or(0.0);
            let b = pb.get(n).copied().unwrap_or(0.0);
            (n.clone(), weight * (a - b) / 100.0)
        })
        .collect();
    top_of(values, negative)
}

/// The shares behind a contribution: the largest positive ones, or for a negative contribution the
/// most negative ones (the nuclides the impurity's balance displacement removes), by magnitude.
pub(super) fn top_of(values: BTreeMap<String, f64>, negative: bool) -> Vec<(String, f64)> {
    let mut v: Vec<(String, f64)> = values
        .into_iter()
        .filter(|(_, x)| if negative { *x < 0.0 } else { *x > 0.0 })
        .collect();
    v.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()).then(a.0.cmp(&b.0)));
    v.truncate(TOP_NUCLIDES);
    v
}
