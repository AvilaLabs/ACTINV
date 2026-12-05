//! Full evaluation of one candidate design: mutate the spec, solve, extract objective and constraints.

use super::*;
use serde_json::Value;
use std::collections::BTreeMap;

/// Full candidate evaluation: mutate spec, solve, extract objective/constraints.
/// Returns (outcome, canonical_spec_json, detail_map).
pub(super) fn evaluate_candidate(
    base_doc: &Value,
    opt: &OptimizeSpec,
    x: &[f64],
    cache: &mut actinv_core::run::PreparedCache,
    surrogate: Option<&crate::surrogate::Surrogate>,
) -> (EvalOutcome, Option<String>, BTreeMap<String, Value>) {
    let mut detail = BTreeMap::new();
    let doc = match apply_axes(base_doc, &opt.design_axes, x) {
        Ok(d) => d,
        Err(e) => {
            return (
                EvalOutcome {
                    objective: None,
                    violations: vec![None; opt.constraints.len()],
                    status: format!("axis_apply_error: {e}"),
                    ..Default::default()
                },
                None,
                detail,
            )
        }
    };
    let canon = serde_json::to_string(&doc).unwrap_or_default();

    // Axis constraints evaluate on the parameter vector — a violated one is
    // ledgered infeasible and never consumes a solver run.
    let axis_violations: Vec<Option<f64>> = opt
        .constraints
        .iter()
        .map(|c| {
            if c.kind != "axis" {
                return None;
            }
            let i = c.axis.unwrap();
            let v = x[i];
            let viol = if c.sense == "le" {
                (v - c.limit) / c.limit.abs().max(TINY)
            } else {
                (c.limit - v) / c.limit.abs().max(TINY)
            };
            detail.insert(
                format!("constraint.{}", c.name),
                serde_json::json!({"axis": i, "value": v, "limit": c.limit,
                                   "violation": viol}),
            );
            Some(viol)
        })
        .collect();
    if let Some(failed) = opt
        .constraints
        .iter()
        .zip(&axis_violations)
        .find(|(_, v)| v.map(|v| v > 0.0).unwrap_or(false))
    {
        // response constraints stay not-computable: no solve was run
        let violations: Vec<Option<f64>> = opt
            .constraints
            .iter()
            .zip(&axis_violations)
            .map(|(c, av)| if c.kind == "axis" { *av } else { None })
            .collect();
        for c in &opt.constraints {
            if c.kind == "response" {
                detail.insert(
                    format!("constraint.{}", c.name),
                    Value::from("constraint_not_evaluated: axis constraint violated"),
                );
            }
        }
        return (
            EvalOutcome {
                objective: None,
                violations,
                status: format!("infeasible_by_axis: {}", failed.0.name),
                ..Default::default()
            },
            Some(canon),
            detail,
        );
    }

    let resolved = match crate::resolve_catalog_json(&canon) {
        Ok(t) => t,
        Err(e) => {
            return (
                EvalOutcome {
                    objective: None,
                    violations: vec![None; opt.constraints.len()],
                    status: format!("catalog_resolve_error: {e}"),
                    ..Default::default()
                },
                Some(canon),
                detail,
            )
        }
    };
    let spec = match actinv_core::spec::Spec::from_json(&resolved) {
        Ok(s) => s,
        Err(e) => {
            return (
                EvalOutcome {
                    objective: None,
                    violations: vec![None; opt.constraints.len()],
                    status: format!("spec_error: {e}"),
                    ..Default::default()
                },
                Some(canon),
                detail,
            )
        }
    };
    // P74: certified surrogate tier — ŷ ± ε_cert certifies feasibility
    // with no solve at all; falls through when the band cannot certify.
    if let Some(sur) = surrogate {
        if let Some(outcome) = try_surrogate(x, opt, sur, &axis_violations, &mut detail) {
            return (outcome, Some(canon), detail);
        }
        detail.insert(
            "surrogate".into(),
            serde_json::json!({"tier": "surrogate_fallback",
                "reason": "surrogate band crossed a limit, a response was unfitted, or x left the surrogate domain"}),
        );
    }
    // P73: certified prescreen — the screen cert's bound-widened edges
    // dominate the declared edges, so a certified pass on the screened
    // record proves the candidate feasible and skips the full solve.
    if opt.optimizer.prescreen {
        match try_prescreen(&doc, opt, cache, &axis_violations, &mut detail) {
            Some(outcome) => return (outcome, Some(canon), detail),
            None => {
                detail.insert(
                    "prescreen".into(),
                    serde_json::json!({"tier": "full",
                        "reason": "certified bound crossed a limit, a response fell outside the screen vocabulary, or the screened solve failed"}),
                );
            }
        }
    }
    // Candidates share the prepared-input cache: design axes never touch
    // the file-derived inputs (library, decay, spectra), so after the
    // first solve preparation cost is paid once per optimize session.
    // The cache fingerprints every prep-relevant input, so an axis that
    // did change them would miss and reprepare — never a stale reuse.
    let result = match actinv_core::run::run_with_cache(&spec, "optimize", cache) {
        Ok(r) => {
            detail.insert(
                "prepared_cache".into(),
                serde_json::json!({"hit": cache.last_hit(),
                                   "fingerprint_ms": cache.last_fingerprint_ms()}),
            );
            r
        }
        Err(e) => {
            return (
                EvalOutcome {
                    objective: None,
                    violations: vec![None; opt.constraints.len()],
                    status: format!("run_error: {e}"),
                    ..Default::default()
                },
                Some(canon),
                detail,
            )
        }
    };
    if result.steps.is_empty() {
        return (
            EvalOutcome {
                objective: None,
                violations: vec![None; opt.constraints.len()],
                status: "run_error: empty steps".into(),
                ..Default::default()
            },
            Some(canon),
            detail,
        );
    }
    let steps = &result.steps;

    let objective = match select_step(steps, opt.objective.time_s)
        .and_then(|st| response_edge(st, &opt.objective.response, opt.objective.edge))
    {
        Ok(Some(v)) => {
            detail.insert(
                "objective_components".into(),
                serde_json::json!({"edge": format!("{:?}", opt.objective.edge)}),
            );
            Some(v)
        }
        Ok(None) => {
            detail.insert("objective_error".into(), Value::from("response absent"));
            None
        }
        Err(e) => {
            detail.insert("objective_error".into(), Value::from(e));
            None
        }
    };

    let mut violations = Vec::with_capacity(opt.constraints.len());
    for (c, av) in opt.constraints.iter().zip(&axis_violations) {
        if c.kind == "axis" {
            violations.push(*av);
            continue;
        }
        let step = match select_step(steps, c.time_s) {
            Ok(st) => st,
            Err(e) => {
                detail.insert(
                    format!("constraint.{}", c.name),
                    Value::from(format!("constraint_not_computable: {e}")),
                );
                violations.push(None);
                continue;
            }
        };
        match response_edge(step, c.response.as_deref().unwrap(), c.edge) {
            Ok(Some(edge)) => {
                let viol = if c.sense == "le" {
                    (edge - c.limit) / c.limit.abs().max(TINY)
                } else {
                    (c.limit - edge) / c.limit.abs().max(TINY)
                };
                let mut entry =
                    serde_json::json!({"edge": edge, "limit": c.limit, "violation": viol});
                if c.edge != Edge::Nominal {
                    if let Ok(Some(nominal)) =
                        response_edge(step, c.response.as_deref().unwrap(), Edge::Nominal)
                    {
                        let nviol = if c.sense == "le" {
                            (nominal - c.limit) / c.limit.abs().max(TINY)
                        } else {
                            (c.limit - nominal) / c.limit.abs().max(TINY)
                        };
                        entry["nominal_edge"] = serde_json::json!(nominal);
                        entry["nominal_violation"] = serde_json::json!(nviol);
                    }
                }
                detail.insert(format!("constraint.{}", c.name), entry);
                violations.push(Some(viol));
            }
            Ok(None) => {
                detail.insert(
                    format!("constraint.{}", c.name),
                    Value::from("constraint_not_computable"),
                );
                violations.push(None);
            }
            Err(e) => {
                detail.insert(
                    format!("constraint.{}", c.name),
                    Value::from(format!("constraint_not_computable: {e}")),
                );
                violations.push(None);
            }
        }
    }

    // P67: extra objectives are read off this same solve — no extra runs.
    let objective_values: Vec<Option<f64>> = opt
        .objectives
        .iter()
        .map(|o| {
            select_step(steps, o.time_s)
                .ok()
                .and_then(|st| response_edge(st, &o.response, o.edge).ok().flatten())
        })
        .collect();
    if !opt.objectives.is_empty() {
        detail.insert(
            "objectives".into(),
            serde_json::json!(opt
                .objectives
                .iter()
                .map(objective_name)
                .zip(objective_values.iter().copied())
                .collect::<BTreeMap<String, Option<f64>>>()),
        );
    }
    (
        EvalOutcome {
            objective,
            violations,
            objective_values,
            status: "executed".into(),
        },
        Some(canon),
        detail,
    )
}
