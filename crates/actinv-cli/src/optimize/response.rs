//! Reading responses off solved steps and the prescreened and surrogate evaluation tiers.

use super::*;
use serde_json::Value;
use std::collections::BTreeMap;

/// Extract a response value or band edge from a step — typed access, no
/// full-result serialization (a serialized step is ~100 MB and would blow
/// the bounded-memory envelope across candidates).
pub(crate) fn response_edge(
    step: &actinv_core::run::StepOut,
    response: &str,
    edge: Edge,
) -> Result<Option<f64>, String> {
    check_activity_response(response)?;
    let nominal = |st: &actinv_core::run::StepOut| -> Option<f64> {
        if let Some(k) = response.strip_prefix("heat.") {
            match k {
                "total" => Some(st.heat_W_per_g.total),
                "alpha" => Some(st.heat_W_per_g.alpha),
                "beta" => Some(st.heat_W_per_g.beta),
                "gamma" => Some(st.heat_W_per_g.gamma),
                _ => None,
            }
        } else if response == "activity.total" {
            // mirrors snapshot_value: sum over every activity entry
            Some(st.activity_Bq_per_g.values().sum())
        } else {
            response
                .strip_prefix("activity:")
                .map(|k| st.activity_Bq_per_g.get(k).copied().unwrap_or(0.0))
        }
    };
    if edge == Edge::Nominal {
        return Ok(nominal(step));
    }
    let u = step
        .uncertainty
        .as_ref()
        .and_then(|u| u.responses.get(response))
        .ok_or_else(|| format!("band edge for '{response}' not present in step uncertainty"))?;
    let iv = if matches!(edge, Edge::NormalLower | Edge::NormalUpper) {
        u.normal_interval
    } else {
        u.conservative_interval
    };
    Ok(Some(
        if matches!(edge, Edge::NormalLower | Edge::ConservativeLower) {
            iv[0]
        } else {
            iv[1]
        },
    ))
}

/// Select the step whose cumulative t_s is nearest `time_s`.
pub(crate) fn select_step(
    steps: &[actinv_core::run::StepOut],
    time_s: f64,
) -> Result<&actinv_core::run::StepOut, String> {
    // OPTIMIZE.md defines time_s only as a positive cumulative time; 0 has no
    // documented meaning, and a relative tolerance cannot be formed around it.
    if !time_s.is_finite() || time_s <= 0.0 {
        return Err(format!("time_s must be positive and finite (got {time_s})"));
    }
    let mut best: Option<(&actinv_core::run::StepOut, f64)> = None;
    for s in steps {
        let t = s.t_s;
        if !t.is_finite() {
            continue;
        }
        let rel = ((t - time_s) / time_s).abs();
        if best.map(|(_, b)| rel < b).unwrap_or(true) {
            best = Some((s, rel));
        }
    }
    let (step, rel) = best.ok_or("spec produced no steps with a finite t_s")?;
    if rel > TIME_REL_TOL {
        return Err(format!(
            "no step within {TIME_REL_TOL} of time_s={time_s} (nearest rel dev {rel:.3e})"
        ));
    }
    Ok(step)
}

/// Same selection as `select_step` but returns the step's index — the
/// screen certificate keys its certified map by step index.
fn select_step_index(steps: &[actinv_core::run::StepOut], time_s: f64) -> Result<usize, String> {
    let target = select_step(steps, time_s)? as *const _;
    steps
        .iter()
        .position(|s| std::ptr::eq(s, target))
        .ok_or_else(|| "select_step returned a step outside the list".into())
}

/// Certified edge read off a screened run's `screen.certified` map.
/// `upper` picks the upper bound (le-sense / min-direction); false picks
/// the lower bound.
pub(super) fn certified_edge_at(
    steps: &[actinv_core::run::StepOut],
    certified: &serde_json::Map<String, Value>,
    time_s: f64,
    response: &str,
    upper: bool,
) -> Option<f64> {
    let si = select_step_index(steps, time_s).ok()?;
    certified.get(&si.to_string())?.as_object()?.get(response)?
        [if upper { "upper" } else { "lower" }]
    .as_f64()
}

/// Screen floor for a prescreened solve: explicit override wins; else
/// material-relative — 1e-24 × the spec's declared composition total
/// (a floor that scales with the material's inventory); the absolute
/// 1e-1 constant applies only when the composition cannot be summed.
/// Winner re-verification must call this same helper on the winner's
/// own spec document — a different floor changes the screened solve.
pub(super) fn prescreen_bmin(doc: &Value, opt: &OptimizeSpec) -> f64 {
    opt.optimizer.prescreen_bmin_atoms_per_g.unwrap_or_else(|| {
        doc.get("material")
            .and_then(|m| m.get("composition"))
            .and_then(|c| c.as_object())
            .map(|c| c.values().filter_map(Value::as_f64).sum::<f64>())
            .filter(|t| t.is_finite() && *t > 0.0)
            .map(|t| t * 1e-24)
            .unwrap_or(PRESCREEN_BMIN)
    })
}

/// Inject the P65 screening options into a spec document.
pub(super) fn screened_doc(doc: &Value, bmin: f64) -> Option<Value> {
    let mut sdoc = doc.clone();
    let options = sdoc
        .as_object_mut()?
        .entry("options")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()?;
    options.insert("prune".into(), Value::from("rate"));
    options.insert(
        "screen".into(),
        serde_json::json!({"bmin_atoms_per_g": bmin}),
    );
    Some(sdoc)
}

/// P74 surrogate tier: evaluate the candidate through the certified
/// surrogate band (ŷ ± ε_cert) — no solve at all. A certified band that
/// satisfies every constraint edge certifies the candidate; one that
/// cannot (band crosses a limit, or x is out of domain) returns None and
/// the caller falls through to prescreen/full-solve. Band edges are
/// symmetric, so a `le` constraint reads ŷ+ε and `ge` reads ŷ−ε —
/// the surrogate's fitted `edge` kind is irrelevant to certification.
pub(super) fn try_surrogate(
    x: &[f64],
    opt: &OptimizeSpec,
    sur: &crate::surrogate::Surrogate,
    axis_violations: &[Option<f64>],
    detail: &mut BTreeMap<String, Value>,
) -> Option<EvalOutcome> {
    let evals = sur.eval(x)?;
    let edge = |time_s: f64, response: &str, upper: bool| -> Option<f64> {
        surrogate_edge(&evals, time_s, response, upper)
    };
    // objective edge in the search direction
    let minimize = opt.objective.direction == "min";
    let objective = edge(opt.objective.time_s, &opt.objective.response, minimize)?;
    let mut violations = Vec::with_capacity(opt.constraints.len());
    for (c, av) in opt.constraints.iter().zip(axis_violations) {
        if c.kind == "axis" {
            violations.push(*av);
            continue;
        }
        let le = c.sense == "le";
        let e = edge(c.time_s, c.response.as_deref()?, le)?;
        let viol = if le {
            (e - c.limit) / c.limit.abs().max(TINY)
        } else {
            (c.limit - e) / c.limit.abs().max(TINY)
        };
        detail.insert(
            format!("constraint.{}", c.name),
            serde_json::json!({"certified_edge": e, "edge": "surrogate_certified",
                               "limit": c.limit, "violation": viol}),
        );
        violations.push(Some(viol));
    }
    if violations.iter().flatten().any(|v| *v > 0.0) {
        return None;
    }
    let objective_values: Vec<Option<f64>> = opt
        .objectives
        .iter()
        .map(|o| edge(o.time_s, &o.response, o.direction == "min"))
        .collect();
    if objective_values.iter().any(|v| v.is_none()) && !opt.objectives.is_empty() {
        return None;
    }
    detail.insert(
        "surrogate".into(),
        serde_json::json!({
            "tier": "surrogate",
            "artifact_sha256": sur.artifact_sha256,
            "epsilon_cert": evals.iter().map(|e| serde_json::json!({
                "name": e.name, "eps": e.eps})).collect::<Vec<_>>(),
        }),
    );
    Some(EvalOutcome {
        objective: Some(objective),
        violations,
        objective_values,
        status: "executed·surrogate".into(),
    })
}

/// Certified surrogate edge for a fitted (response, time_s): `upper`
/// picks ŷ+ε_cert (le-sense / min-direction), `false` picks ŷ−ε_cert.
pub(super) fn surrogate_edge(
    evals: &[crate::surrogate::SurrogateResponseEval],
    time_s: f64,
    response: &str,
    upper: bool,
) -> Option<f64> {
    let e = evals.iter().find(|e| {
        e.response == response
            && (e.time_s - time_s).abs() <= time_s.abs().max(1e-300) * TIME_REL_TOL
    })?;
    e.y.map(|y| if upper { y + e.eps } else { y - e.eps })
}

/// P73 certified prescreen: evaluate the candidate on a screened solve.
/// The screen certificate widens every emitted response edge by the
/// dropped-state bound, so a constraint certified on the screened record
/// is provably satisfied — the full solve is skipped. Returns None when
/// the bound cannot certify feasibility (or the screened solve fails);
/// the caller then pays for the full solve.
pub(super) fn try_prescreen(
    doc: &Value,
    opt: &OptimizeSpec,
    cache: &mut actinv_core::run::PreparedCache,
    axis_violations: &[Option<f64>],
    detail: &mut BTreeMap<String, Value>,
) -> Option<EvalOutcome> {
    let bmin = prescreen_bmin(doc, opt);
    let sdoc = screened_doc(doc, bmin)?;
    let canon = serde_json::to_string(&sdoc).ok()?;
    let resolved = crate::resolve_catalog_json(&canon).ok()?;
    let spec = actinv_core::spec::Spec::from_json(&resolved).ok()?;
    let result = actinv_core::run::run_with_cache(&spec, "optimize", cache).ok()?;
    let certified = result
        .screen
        .as_ref()
        .and_then(|s| s["certified"].as_object())
        .cloned()?;
    if result.steps.is_empty() {
        return None;
    }
    let certified_edge = |time_s: f64, response: &str, upper: bool| {
        certified_edge_at(&result.steps, &certified, time_s, response, upper)
    };
    // Objective: the certified worst-case edge in the search direction.
    let minimize = opt.objective.direction == "min";
    let objective = certified_edge(opt.objective.time_s, &opt.objective.response, minimize)?;
    let mut violations = Vec::with_capacity(opt.constraints.len());
    for (c, av) in opt.constraints.iter().zip(axis_violations) {
        if c.kind == "axis" {
            violations.push(*av);
            continue;
        }
        let le = c.sense == "le";
        let edge = certified_edge(c.time_s, c.response.as_deref()?, le)?;
        let viol = if le {
            (edge - c.limit) / c.limit.abs().max(TINY)
        } else {
            (c.limit - edge) / c.limit.abs().max(TINY)
        };
        detail.insert(
            format!("constraint.{}", c.name),
            serde_json::json!({"certified_edge": edge, "edge": "screen_certified",
                               "limit": c.limit, "violation": viol}),
        );
        violations.push(Some(viol));
    }
    // Certified margins must all be satisfied — else the bound cannot
    // certify this candidate and the full solve is required.
    if violations.iter().flatten().any(|v| *v > 0.0) {
        return None;
    }
    let objective_values: Vec<Option<f64>> = opt
        .objectives
        .iter()
        .map(|o| certified_edge(o.time_s, &o.response, o.direction == "min"))
        .collect();
    if objective_values.iter().any(|v| v.is_none()) && !opt.objectives.is_empty() {
        return None;
    }
    detail.insert(
        "prescreen".into(),
        serde_json::json!({
            "tier": "screened",
            "bmin_atoms_per_g": bmin,
            "kept_states": result.screen.as_ref().map(|s| s["kept_states"].clone()),
            "dropped_states": result.screen.as_ref().map(|s| s["dropped_states"].clone()),
        }),
    );
    Some(EvalOutcome {
        objective: Some(objective),
        violations,
        objective_values,
        status: "executed·prescreened".into(),
    })
}
