//! ACT-COMPARE-01: the predeclared decision rules evaluated over the executed cases.

use super::cases::split_case_id;
use super::document::{Comparison, DecisionRule, AXES};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

fn case_parts_of(case_id: &str) -> (String, String, String) {
    let (m, s, c) = split_case_id(case_id);
    (m.to_string(), s.to_string(), c.to_string())
}

/// Evaluate the predeclared decision rules. Cases are grouped by the axes
/// NOT in the comparison; within a group the compared axes vary. For each
/// shared time point the group produces a spread `(max-min)/max` and ratio
/// `max/min` over the scalar response. A group containing a failed, gapped
/// or metric-undefined case is counted `undefined`, which leaves the rule
/// `undefined` — preserved, never dropped.
pub(super) fn evaluate_comparison(c: &Comparison, per_case: &[Value]) -> Value {
    let rules: Vec<Value> = c
        .decision_rules
        .iter()
        .map(|rule| evaluate_rule(rule, c, per_case))
        .collect();
    let count = |v: &str| rules.iter().filter(|r| r["verdict"] == v).count();
    json!({
        "axes": c.axes,
        "rules": rules,
        "verdicts": {
            "pass": count("pass"),
            "fail": count("fail"),
            "undefined": count("undefined"),
        },
    })
}

fn evaluate_rule(rule: &DecisionRule, cmp: &Comparison, per_case: &[Value]) -> Value {
    let axis_index = |a: &str| AXES.iter().position(|x| *x == a);
    // group key = values of the axes not being compared
    let fixed: Vec<usize> = AXES
        .iter()
        .enumerate()
        .filter(|(_, a)| !cmp.axes.contains(&a.to_string()))
        .map(|(i, _)| i)
        .collect();
    type CaseGroup = Vec<(String, Map<String, Value>)>;
    let mut groups: BTreeMap<String, CaseGroup> = BTreeMap::new();
    let mut groups_undefined = 0usize;
    for case in per_case {
        let id = case["case_id"].as_str().unwrap_or("?").to_string();
        let parts = {
            let (m, s, c) = case_parts_of(&id);
            vec![m, s, c]
        };
        let key = fixed
            .iter()
            .map(|&i| format!("{}={}", AXES[i], parts[i]))
            .collect::<Vec<_>>()
            .join(",");
        if case["status"].as_str() != Some("executed")
            || !(case["undefined_responses"]
                .as_array()
                .map(|u| u.is_empty())
                .unwrap_or(true))
        {
            groups_undefined += 1;
            continue;
        }
        let per_time = case["per_time"].as_object().cloned().unwrap_or_default();
        groups.entry(key).or_default().push((id, per_time));
    }
    let axis_i = cmp.axes.first().and_then(|a| axis_index(a));

    // per group: at every shared time key collect (case_id, scalar)
    let mut max_rel = 0.0f64;
    let mut min_rel = f64::INFINITY;
    let mut max_ratio = 1.0f64;
    let mut min_ratio = f64::INFINITY;
    let mut groups_evaluated = 0usize;
    let mut rank_mismatch = false;
    // per-group shared time keys, retained for paired-sample survival
    let mut group_times: Vec<(String, Vec<String>)> = Vec::new();
    for (gkey, cases) in &groups {
        // shared time keys across the group's cases
        let mut shared: Option<Vec<String>> = None;
        for (_id, pt) in cases {
            let keys: Vec<String> = pt.keys().cloned().collect();
            shared = Some(match shared {
                None => keys,
                Some(prev) => prev.into_iter().filter(|k| keys.contains(k)).collect(),
            });
        }
        let mut times = shared.unwrap_or_default();
        if let Some(scope) = &rule.times_s {
            times.retain(|k| {
                k.parse::<f64>()
                    .map(|v| scope.contains(&v))
                    .unwrap_or(false)
            });
        }
        if times.is_empty() {
            groups_undefined += 1;
            continue;
        }
        group_times.push((gkey.clone(), times.clone()));
        groups_evaluated += 1;
        for t in &times {
            let vals: Vec<(String, f64)> = cases
                .iter()
                .filter_map(|(id, pt)| {
                    pt[t][rule.response.as_str()]
                        .as_f64()
                        .map(|v| (id.clone(), v))
                })
                .collect();
            if vals.len() != cases.len() || vals.is_empty() {
                groups_undefined += 1;
                continue;
            }
            let (mn, mx) = vals
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), (_, x)| {
                    (a.min(*x), b.max(*x))
                });
            let rel = if mx.abs() > 0.0 {
                (mx - mn) / mx.abs()
            } else {
                0.0
            };
            let ratio = if mn > 0.0 { mx / mn } else { f64::INFINITY };
            max_rel = max_rel.max(rel);
            min_rel = min_rel.min(rel);
            max_ratio = max_ratio.max(ratio);
            min_ratio = min_ratio.min(ratio);
            if rule.kind == "rank_equal" {
                if let Some(eo) = &rule.expected_order {
                    let mut order = vals.clone();
                    order.sort_by(|a, b| b.1.total_cmp(&a.1));
                    let got: Vec<String> = order.into_iter().map(|(id, _)| id).collect();
                    // expected_order lists the compared-axis values in
                    // descending-response order, or full case ids
                    let got_axis: Vec<String> = got
                        .iter()
                        .map(|id| {
                            let (m, s, c) = case_parts_of(id);
                            match axis_i {
                                Some(0) => m,
                                Some(1) => s,
                                _ => c,
                            }
                        })
                        .collect();
                    if *eo != got && *eo != got_axis {
                        rank_mismatch = true;
                    }
                }
            }
        }
    }
    // ---- paired-sample survival (P43) ------------------------------
    // When every case in the evaluated groups carries index-aligned
    // robustness sample values (common random numbers: index i is the
    // same draw set in every case), the rule's nominal predicate is
    // re-evaluated per paired draw; the fraction of paired samples in
    // which the rule's nominal verdict survives is reported per rule.
    let sample_sets: BTreeMap<String, Vec<Value>> = per_case
        .iter()
        .filter_map(|case| {
            let id = case["case_id"].as_str()?;
            let sv = case["robustness"]["sample_values"].as_array()?.clone();
            Some((id.to_string(), sv))
        })
        .collect();
    let survival = {
        let evaluated: Vec<(&String, &CaseGroup)> = group_times
            .iter()
            .map(|(gkey, _)| (gkey, &groups[gkey]))
            .collect();
        let ready = !evaluated.is_empty()
            && evaluated
                .iter()
                .all(|(_, cases)| cases.iter().all(|(id, _)| sample_sets.contains_key(id)));
        if !ready {
            Value::Null
        } else {
            let n_paired = evaluated
                .iter()
                .flat_map(|(_, cases)| cases.iter().map(|(id, _)| sample_sets[id].len()))
                .min()
                .unwrap_or(0);
            let mut paired = 0usize;
            let mut satisfied = 0usize;
            let mut failed = 0usize;
            // i indexes the per-case rows of sample_sets (a map of vectors);
            // no single container exists to enumerate over.
            #[allow(clippy::needless_range_loop)]
            for i in 0..n_paired {
                let any_missing = evaluated
                    .iter()
                    .any(|(_, cases)| cases.iter().any(|(id, _)| sample_sets[id][i].is_null()));
                if any_missing {
                    failed += 1;
                    continue;
                }
                paired += 1;
                let mut ok = true;
                'groups: for (gkey, cases) in &evaluated {
                    let times = group_times
                        .iter()
                        .find(|(k, _)| k == *gkey)
                        .map(|(_, t)| t.as_slice())
                        .unwrap_or_default();
                    for t in times {
                        let vals: Vec<(String, f64)> = cases
                            .iter()
                            .filter_map(|(id, _)| {
                                sample_sets[id][i][t][rule.response.as_str()]
                                    .as_f64()
                                    .map(|v| (id.clone(), v))
                            })
                            .collect();
                        if vals.len() != cases.len() || !rule_predicate(rule, &vals, axis_i) {
                            ok = false;
                            break 'groups;
                        }
                    }
                }
                if ok {
                    satisfied += 1;
                }
            }
            json!({
                "paired_samples": paired,
                "failed_samples": failed,
                "satisfied": satisfied,
                "fraction_satisfied": if paired > 0 {
                    json!(satisfied as f64 / paired as f64)
                } else {
                    Value::Null
                },
                "semantics": "fraction of paired common-random-number draws in which the rule's nominal predicate holds over every evaluated group and time",
            })
        }
    };
    let any_undef = groups_undefined > 0;
    let (verdict, detail) = match rule.kind.as_str() {
        "within_rel" | "max_rel" => {
            let b = rule.bound.unwrap_or(f64::MAX);
            let v = if groups_evaluated == 0 || any_undef {
                "undefined"
            } else if max_rel <= b {
                "pass"
            } else {
                "fail"
            };
            (v, json!({"max_rel": max_rel, "bound": b}))
        }
        "min_rel" => {
            let b = rule.bound.unwrap_or(0.0);
            let mr = if min_rel.is_infinite() { 0.0 } else { min_rel };
            let v = if groups_evaluated == 0 || any_undef {
                "undefined"
            } else if mr >= b {
                "pass"
            } else {
                "fail"
            };
            (v, json!({"min_rel": mr, "bound": b}))
        }
        "ratio_band" => {
            let band = rule.band.unwrap_or([0.0, f64::MAX]);
            let lo = if min_ratio.is_infinite() {
                1.0
            } else {
                min_ratio
            };
            let v = if groups_evaluated == 0 || any_undef {
                "undefined"
            } else if lo >= band[0] && max_ratio <= band[1] {
                "pass"
            } else {
                "fail"
            };
            (
                v,
                json!({"min_ratio": lo, "max_ratio": max_ratio, "band": band}),
            )
        }
        "rank_equal" => {
            let v = if groups_evaluated == 0 || any_undef {
                "undefined"
            } else if rank_mismatch {
                "fail"
            } else {
                "pass"
            };
            (v, json!({}))
        }
        _ => ("undefined", json!({})),
    };
    json!({
        "id": rule.id,
        "kind": rule.kind,
        "response": rule.response,
        "verdict": verdict,
        "groups_evaluated": groups_evaluated,
        "groups_undefined": groups_undefined,
        "detail": detail,
        "survival": survival,
    })
}

/// The per-(group, time) boolean inside a decision rule's nominal
/// aggregation — reused verbatim for paired-sample survival evaluation
/// (P43), so a surviving draw satisfies exactly the nominal predicate.
pub(super) fn rule_predicate(
    rule: &DecisionRule,
    vals: &[(String, f64)],
    axis_i: Option<usize>,
) -> bool {
    let (mn, mx) = vals
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), (_, x)| {
            (a.min(*x), b.max(*x))
        });
    let rel = if mx.abs() > 0.0 {
        (mx - mn) / mx.abs()
    } else {
        0.0
    };
    match rule.kind.as_str() {
        "within_rel" | "max_rel" => rel <= rule.bound.unwrap_or(f64::MAX),
        "min_rel" => rel >= rule.bound.unwrap_or(0.0),
        "ratio_band" => {
            let band = rule.band.unwrap_or([0.0, f64::MAX]);
            let ratio = if mn > 0.0 { mx / mn } else { f64::INFINITY };
            ratio >= band[0] && ratio <= band[1]
        }
        "rank_equal" => match &rule.expected_order {
            Some(eo) => {
                let mut order = vals.to_vec();
                order.sort_by(|a, b| b.1.total_cmp(&a.1));
                let got: Vec<String> = order.into_iter().map(|(id, _)| id).collect();
                let got_axis: Vec<String> = got
                    .iter()
                    .map(|id| {
                        let (m, s, c) = case_parts_of(id);
                        match axis_i {
                            Some(0) => m,
                            Some(1) => s,
                            _ => c,
                        }
                    })
                    .collect();
                *eo == got || *eo == got_axis
            }
            None => true,
        },
        _ => false,
    }
}
