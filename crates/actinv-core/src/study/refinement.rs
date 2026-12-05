//! ACT-REFINE-01: re-solve a case at reference settings and judge each declared
//! criterion, escalating the declared spec when it is not met.

use super::document::{Criterion, Refinement};
use super::responses::{max_rel_diff, response_at, response_total, tkey};
use crate::run::run;
use crate::spec::Spec;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

/// Absolute scale below which a criterion applies its `abs` bound
/// (atoms/Bq/W per gram). Matches the P29 G0 seal.
const ABS_SCALE: f64 = 1e-6;

/// ACT-REFINE-01 discharge: re-solve the case at reference settings
/// (prune none, bmin 0, cram 48, coupled), isolate the solver and pruning
/// components with two intermediate variants, then evaluate each
/// criterion. Escalation strengthens the declared spec one ladder step at
/// a time until the criterion is satisfied or `resource_limit_runs` is
/// exhausted.
pub(super) fn evaluate_refinement(
    rf: &Refinement,
    spec: &Spec,
    declared_out: &Value,
    cdir: &Path,
) -> Value {
    let mut variant_specs: Vec<(&str, Spec)> = Vec::new();
    let mut v_solver = spec.clone();
    v_solver.options.cram_order = 48;
    variant_specs.push(("cram48_variant", v_solver));
    let mut v_ref = spec.clone();
    v_ref.options.prune = "none".into();
    v_ref.options.bmin_atoms_per_g = 0.0;
    v_ref.options.cram_order = 48;
    v_ref.options.mode = "coupled".into();
    variant_specs.push(("reference", v_ref));

    let mut outs: Vec<(String, Value)> = Vec::new();
    let mut runs_used = 1u32; // the declared run
    let mut reference_err = None;
    for (label, vs) in &variant_specs {
        match run(vs, "study") {
            Ok(rr) => {
                let outv = serde_json::to_value(&rr).unwrap_or_default();
                let _ = fs::write(
                    cdir.join(format!("ref_{label}.json")),
                    serde_json::to_string_pretty(&outv).unwrap_or_default(),
                );
                outs.push((label.to_string(), outv));
            }
            Err(e) => {
                if *label == "reference" {
                    reference_err = Some(e.clone());
                }
            }
        }
        runs_used += 1;
    }
    let solver_out = outs.iter().find(|(l, _)| l == "cram48_variant");
    let reference_out = outs.iter().find(|(l, _)| l == "reference");

    // Escalation ladder applied to the declared spec when a criterion is
    // unmet: [+bmin 0, +prune none, +cram 48, +mode coupled].
    type Ladder = Vec<(&'static str, Box<dyn Fn(&mut Spec)>)>;
    let ladder: Ladder = vec![
        (
            "bmin0",
            Box::new(|s: &mut Spec| s.options.bmin_atoms_per_g = 0.0),
        ),
        (
            "prune_none",
            Box::new(|s: &mut Spec| s.options.prune = "none".into()),
        ),
        ("cram48", Box::new(|s: &mut Spec| s.options.cram_order = 48)),
        (
            "coupled",
            Box::new(|s: &mut Spec| s.options.mode = "coupled".into()),
        ),
    ];

    let mut criteria = Vec::new();
    for c in &rf.criteria {
        let declared_v = response_at(declared_out, &c.response, c.time_s);
        let (mut best_diff, mut verdict, mut esc_runs) = (f64::INFINITY, "unestablished", 0u32);
        let mut initial_diff = f64::INFINITY;
        let mut components = json!({});
        if reference_err.is_none() {
            if let (Some(dv), Some(rv)) = (&declared_v, reference_out.map(|(_, o)| o)) {
                let r_ref = response_at(rv, &c.response, c.time_s);
                if let Some(rv_) = r_ref {
                    if let Some(d) = max_rel_diff(dv, &rv_) {
                        best_diff = d;
                        initial_diff = d;
                        verdict = criterion_status(&rv_, d, c);
                        // per-component empirical estimates
                        if let Some((_, sv)) = solver_out {
                            if let Some(sv_) = response_at(sv, &c.response, c.time_s) {
                                if let Some(ds) = max_rel_diff(dv, &sv_) {
                                    components["solver_time_integration"] = json!({"estimate": ds,
                                               "class": "empirically_estimated"});
                                }
                                if let Some(dp) = max_rel_diff(&sv_, &rv_) {
                                    components["population_pruning_and_mode"] = json!({"estimate": dp,
                                               "class": "empirically_estimated"});
                                }
                            }
                        }
                        components["processing_collapse"] = json!({
                            "bound": 1e-6,
                            "class": "bounded",
                            "basis": "P25c/P28 measured tolerances"});
                        components["total_empirical"] = json!({"estimate": d});
                    }
                    // escalate while unmet, within the resource limit
                    let mut esc_spec = spec.clone();
                    while verdict == "unmet"
                        && esc_runs < rf.resource_limit_runs
                        && (esc_runs as usize) < ladder.len()
                    {
                        ladder[esc_runs as usize].1(&mut esc_spec);
                        esc_runs += 1;
                        runs_used += 1;
                        match run(&esc_spec, "study") {
                            Ok(rr) => {
                                let ov = serde_json::to_value(&rr).unwrap_or_default();
                                let _ = fs::write(
                                    cdir.join(format!(
                                        "esc_{}_{}_{}.json",
                                        c.response,
                                        tkey(c.time_s),
                                        esc_runs
                                    )),
                                    serde_json::to_string_pretty(&ov).unwrap_or_default(),
                                );
                                if let (Some(ea), Some(rb)) = (
                                    response_at(&ov, &c.response, c.time_s),
                                    response_at(rv, &c.response, c.time_s),
                                ) {
                                    if let Some(d) = max_rel_diff(&ea, &rb) {
                                        best_diff = d;
                                        verdict = criterion_status(&rb, d, c);
                                    }
                                }
                            }
                            Err(_) => break,
                        }
                    }
                }
            }
        }
        criteria.push(json!({
            "response": c.response,
            "time_s": c.time_s,
            "rel": c.rel, "abs": c.abs,
            "initial_rel_diff": (initial_diff.is_finite())
                .then_some(initial_diff),
            "observed_rel_diff": (best_diff.is_finite()).then_some(best_diff),
            "verdict": verdict,
            "escalation_runs": esc_runs,
            "resource_limit_reached": verdict == "unmet"
                && esc_runs >= rf.resource_limit_runs,
            "components": components,
            "reference_error": reference_err,
        }));
    }
    let n_sat = criteria
        .iter()
        .filter(|c| c["verdict"] == "satisfied")
        .count();
    let n_unmet = criteria.iter().filter(|c| c["verdict"] == "unmet").count();
    let n_unest = criteria
        .iter()
        .filter(|c| c["verdict"] == "unestablished")
        .count();
    json!({
        "criteria": criteria,
        "runs_used": runs_used,
        "satisfied": n_sat, "unmet": n_unmet, "unestablished": n_unest,
        "verdict": if n_unest > 0 { "unestablished" }
                   else if n_unmet > 0 { "unmet" }
                   else { "satisfied" },
    })
}

/// A criterion verdict: `abs` applies when |reference| < ABS_SCALE and is
/// declared; `rel` applies otherwise. If no applicable bound exists the
/// criterion is `unestablished`, never a silent pass.
pub(super) fn criterion_status(reference: &Value, diff: f64, c: &Criterion) -> &'static str {
    let near_zero = response_total(reference)
        .map(|v| v.abs() < ABS_SCALE)
        .unwrap_or(false);
    if near_zero {
        match c.abs {
            Some(a) if diff <= a.max(1e-300) => "satisfied",
            Some(_) => "unmet",
            None => "unestablished",
        }
    } else {
        match c.rel {
            Some(r) if diff <= r => "satisfied",
            Some(_) => "unmet",
            None => "unestablished",
        }
    }
}
