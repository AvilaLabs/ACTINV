//! The derivative-free search engine (seeded RNG, LHS fill, coordinate refinement), axis application, and digest helpers.

use super::*;
use serde_json::Value;
use sha2::{Digest, Sha256};

// ---------------------------------------------------------------------------
// Seeded RNG: xorshift64* — the only randomness in the optimizer.
// ---------------------------------------------------------------------------

/// A small seeded xorshift random number generator for the search.
pub struct Rng(u64);

impl Rng {
    /// Creates a generator from `seed`, folded so that a zero seed still mixes.
    pub fn new(seed: u64) -> Self {
        // zero state is a fixed point; fold the seed so 0 still mixes
        Self(seed ^ 0x9E37_79B9_7F4A_7C15 | 1)
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }
}

// ---------------------------------------------------------------------------
// Optimizer engine — generic over the evaluator so controls can inject a
// synthetic landscape without touching the solver.
// ---------------------------------------------------------------------------

/// The outcome of evaluating one candidate: its objective, per-constraint violation margins and any extra objective values.
#[derive(Debug, Clone, Default)]
pub struct EvalOutcome {
    /// None when the run failed or the objective is not computable.
    pub objective: Option<f64>,
    /// Per-constraint violation margin (≤0 satisfied); None = not computable.
    pub violations: Vec<Option<f64>>,
    /// P67: per-`objectives`-entry values on the same solve; parallel to
    /// `OptimizeSpec.objectives`. Empty when no extra objectives declared.
    pub objective_values: Vec<Option<f64>>,
    pub status: String,
}

impl EvalOutcome {
    pub(super) fn violation_sum(&self) -> f64 {
        // a not-computable constraint counts as +inf violation
        if self.violations.iter().any(|v| v.is_none()) {
            return f64::INFINITY;
        }
        self.violations.iter().map(|v| v.unwrap().max(0.0)).sum()
    }
    /// True when the candidate has an objective and no positive constraint violation.
    pub fn feasible(&self) -> bool {
        self.objective.is_some() && self.violation_sum() <= 0.0
    }
}

/// Rank key: feasible first, then total positive violation, then objective.
pub(super) fn better(a: &EvalOutcome, b: &EvalOutcome, minimize: bool) -> bool {
    match (a.feasible(), b.feasible()) {
        (true, false) => return true,
        (false, true) => return false,
        _ => {}
    }
    let (va, vb) = (a.violation_sum(), b.violation_sum());
    if va != vb {
        return va < vb;
    }
    match (a.objective, b.objective) {
        (Some(x), Some(y)) if x != y => return if minimize { x < y } else { x > y },
        (Some(_), None) => return true,
        (None, Some(_)) => return false,
        _ => {}
    }
    false
}

/// Seeded LHS fill + coordinate-descent refinement. Returns (points evaluated,
/// in evaluation order) — the caller records each against the ledger.
pub fn run_search<F: FnMut(&[f64]) -> EvalOutcome>(
    bounds: &[[f64; 2]],
    cfg: &OptimizerCfg,
    minimize: bool,
    mut evaluate: F,
) -> Vec<(Vec<f64>, EvalOutcome)> {
    let d = bounds.len();
    let mut rng = Rng::new(cfg.seed);
    let mut evaluated: Vec<(Vec<f64>, EvalOutcome)> = Vec::new();

    // Stage 1: optional box corners, then Latin hypercube fill of the
    // remaining init budget (per-axis strata permuted by the seeded RNG).
    let n1 = cfg.init_points.min(MAX_EVALS);
    if n1 == 0 || d == 0 {
        return evaluated;
    }
    let n_corners = if cfg.algorithm == "lhs_corners_coordinate" {
        (1usize << d).min(n1)
    } else {
        0
    };
    for i in 0..n_corners {
        let x: Vec<f64> = (0..d)
            .map(|k| {
                if (i >> k) & 1 == 1 {
                    bounds[k][1]
                } else {
                    bounds[k][0]
                }
            })
            .collect();
        let out = evaluate(&x);
        evaluated.push((x, out));
    }
    let n_lhs = n1 - n_corners;
    if n_lhs > 0 {
        let mut strata: Vec<Vec<usize>> = (0..d).map(|_| (0..n_lhs).collect()).collect();
        for axis_strata in &mut strata {
            for i in (1..n_lhs).rev() {
                let j = (rng.next_u64() % (i as u64 + 1)) as usize;
                axis_strata.swap(i, j);
            }
        }
        // i selects one stratum per axis — it indexes strata, not the points
        #[allow(clippy::needless_range_loop)]
        for i in 0..n_lhs {
            let x: Vec<f64> = (0..d)
                .map(|k| {
                    let u = (strata[k][i] as f64 + rng.next_f64()) / n_lhs as f64;
                    bounds[k][0] + u * (bounds[k][1] - bounds[k][0])
                })
                .collect();
            let out = evaluate(&x);
            evaluated.push((x, out));
        }
    }

    // Stage 2: coordinate descent from the best-ranked point.
    let mut best_idx = 0usize;
    for (i, (_, out)) in evaluated.iter().enumerate() {
        if better(out, &evaluated[best_idx].1, minimize) {
            best_idx = i;
        }
    }
    let mut center = evaluated[best_idx].0.clone();
    let mut center_out = evaluated[best_idx].1.clone();
    let mut steps: Vec<f64> = bounds
        .iter()
        .map(|b| (b[1] - b[0]) * cfg.refine_step_fraction)
        .collect();
    let mut spent = 0usize;
    while spent < cfg.refine_points && evaluated.len() < MAX_EVALS {
        let mut improved = false;
        for k in 0..d {
            if spent >= cfg.refine_points || evaluated.len() >= MAX_EVALS {
                break;
            }
            let width = bounds[k][1] - bounds[k][0];
            if steps[k] < 1e-3 * width {
                continue;
            }
            for sign in [1.0f64, -1.0] {
                if spent >= cfg.refine_points || evaluated.len() >= MAX_EVALS {
                    break;
                }
                let mut x = center.clone();
                x[k] = (x[k] + sign * steps[k]).clamp(bounds[k][0], bounds[k][1]);
                if x[k] == center[k] {
                    continue;
                }
                let out = evaluate(&x);
                spent += 1;
                if better(&out, &center_out, minimize) {
                    center = x.clone();
                    center_out = out.clone();
                    improved = true;
                }
                evaluated.push((x, out));
            }
        }
        if !improved {
            for s in &mut steps {
                *s *= 0.5;
            }
            if steps
                .iter()
                .zip(bounds)
                .all(|(s, b)| *s < 1e-3 * (b[1] - b[0]))
            {
                break;
            }
        }
    }
    evaluated
}

// ---------------------------------------------------------------------------
// Axis application — joint multi-axis mutation of a spec document.
// ---------------------------------------------------------------------------

/// Applies the design-axis values `x` to a copy of the `base` spec, rescaling the other composition elements so the total stays 100 wt%.
pub fn apply_axes(base: &Value, axes: &[Axis], x: &[f64]) -> Result<Value, String> {
    let mut doc = base.clone();
    // composition axes are applied jointly: axed elements take their values,
    // all others are rescaled so the total is 100 wt%.
    let comp_axes: Vec<(usize, &str)> = axes
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match a {
            Axis::CompositionFraction { element, .. } => Some((i, element.as_str())),
            _ => None,
        })
        .collect();
    if !comp_axes.is_empty() {
        let comp = doc["material"]["composition"]
            .as_object_mut()
            .ok_or("material.composition is not a map")?;
        let axed_total: f64 = comp_axes.iter().map(|(i, _)| x[*i]).sum();
        if axed_total > 100.0 + 1e-9 {
            return Err(format!("axed composition sum {axed_total} exceeds 100 wt%"));
        }
        let rest: f64 = comp
            .iter()
            .filter(|(k, _)| !comp_axes.iter().any(|(_, e)| k.eq_ignore_ascii_case(e)))
            .map(|(_, v)| v.as_f64().unwrap_or(0.0))
            .sum();
        if rest <= 0.0 && axed_total < 100.0 {
            return Err("cannot renormalize: no free constituents".into());
        }
        let scale = (100.0 - axed_total).max(0.0) / rest;
        let mut set: Vec<bool> = vec![false; comp_axes.len()];
        for (k, v) in comp.iter_mut() {
            if let Some((pos, (i, _))) = comp_axes
                .iter()
                .enumerate()
                .find(|(_, (_, e))| k.eq_ignore_ascii_case(e))
            {
                *v = Value::from(x[*i]);
                set[pos] = true;
            } else {
                *v = Value::from(v.as_f64().unwrap_or(0.0) * scale);
            }
        }
        for (pos, (i, element)) in comp_axes.iter().enumerate() {
            if !set[pos] {
                comp.insert(element.to_string(), Value::from(x[*i]));
            }
        }
    }
    for (i, axis) in axes.iter().enumerate() {
        match axis {
            Axis::CompositionFraction { .. } => {}
            Axis::FluxScale { .. } => {
                let cur = doc["spectrum"]["total"].as_f64().unwrap_or(0.0);
                if cur <= 0.0 {
                    return Err("spectrum.total is not positive".into());
                }
                doc["spectrum"]["total"] = Value::from(cur * x[i]);
            }
            Axis::StepDt { step, .. } => {
                let steps = doc["schedule"]
                    .as_array_mut()
                    .ok_or("schedule is not a list")?;
                let s = steps
                    .get_mut(*step)
                    .ok_or("step_dt step index out of range")?;
                if x[i] <= 0.0 {
                    return Err("step duration must be positive".into());
                }
                s["dt"] = Value::from(format!("{} s", x[i]));
            }
        }
    }
    Ok(doc)
}

// ---------------------------------------------------------------------------
// Spec/document plumbing
// ---------------------------------------------------------------------------

/// The lowercase hexadecimal SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex_lower(&Sha256::digest(bytes))
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

pub(super) fn param_digest(x: &[f64]) -> String {
    // rounded to 12 significant digits so resume matches bitwise-equal params
    let mut s = String::new();
    for v in x {
        s.push_str(&format!("{v:.12e};"));
    }
    sha256_hex(s.as_bytes())
}
