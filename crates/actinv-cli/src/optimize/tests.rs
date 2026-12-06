//! Tests for the optimizer: synthetic landscapes only; no solver runs under cfg(test).

use super::*;

fn cfg(init: usize, refine: usize) -> OptimizerCfg {
    OptimizerCfg {
        algorithm: "lhs_coordinate".into(),
        seed: 49,
        init_points: init,
        refine_points: refine,
        refine_step_fraction: 0.25,
        prescreen: false,
        prescreen_bmin_atoms_per_g: None,
        surrogate: None,
    }
}

fn cfg_corners(init: usize, refine: usize) -> OptimizerCfg {
    OptimizerCfg {
        algorithm: "lhs_corners_coordinate".into(),
        ..cfg(init, refine)
    }
}

fn feasible(v: f64) -> EvalOutcome {
    EvalOutcome {
        objective: Some(v),
        violations: vec![],
        status: "ok".into(),
        ..Default::default()
    }
}

#[test]
fn lhs_is_seeded_and_deterministic() {
    let b = [[0.0, 1.0], [0.0, 1.0]];
    let a = run_search(&b, &cfg(8, 0), true, |x| feasible(x[0] + x[1]));
    let c = run_search(&b, &cfg(8, 0), true, |x| feasible(x[0] + x[1]));
    let pa: Vec<Vec<f64>> = a.iter().map(|(x, _)| x.clone()).collect();
    let pb: Vec<Vec<f64>> = c.iter().map(|(x, _)| x.clone()).collect();
    assert_eq!(pa, pb, "same seed must produce identical points");
    assert_eq!(pa.len(), 8);
    // every axis stratum is hit once per dimension
    for k in 0..2 {
        let mut strata: Vec<usize> = pa.iter().map(|x| (x[k] * 8.0).floor() as usize).collect();
        strata.sort_unstable();
        assert_eq!(strata, (0..8).collect::<Vec<_>>());
    }
}

#[test]
fn recovers_planted_optimum() {
    let b = [[0.0, 10.0]];
    // planted minimum at x=7.5
    let res = run_search(&b, &cfg(16, 12), true, |x| feasible((x[0] - 7.5).powi(2)));
    let best = res
        .iter()
        .min_by(|a, b| a.1.objective.partial_cmp(&b.1.objective).unwrap())
        .unwrap();
    assert!(
        (best.0[0] - 7.5).abs() < 1.0,
        "planted vertex not recovered: {}",
        best.0[0]
    );
}

#[test]
fn infeasible_landscape_stays_infeasible() {
    let b = [[0.0, 1.0]];
    let res = run_search(&b, &cfg(8, 4), true, |_| EvalOutcome {
        objective: Some(1.0),
        violations: vec![Some(1.0)], // always violated
        status: "ok".into(),
        ..Default::default()
    });
    assert!(res.iter().all(|(_, o)| !o.feasible()));
}

#[test]
fn constraint_ranking_prefers_feasible() {
    let b = [[0.0, 1.0]];
    // objective prefers x=1 but constraint kills x>0.5
    let res = run_search(&b, &cfg(16, 8), true, |x| EvalOutcome {
        objective: Some(-x[0]),
        violations: vec![Some(if x[0] > 0.5 { x[0] - 0.5 } else { -1.0 })],
        status: "ok".into(),
        ..Default::default()
    });
    let best = res
        .iter()
        .filter(|(_, o)| o.feasible())
        .min_by(|a, b| a.1.objective.partial_cmp(&b.1.objective).unwrap())
        .unwrap();
    assert!(best.0[0] <= 0.5 + 1e-9);
    assert!(best.0[0] > 0.3, "feasible best too far from boundary");
}

#[test]
fn composition_axes_renormalize_jointly() {
    let base = serde_json::json!({
        "material": {"composition": {"FE": 91.0, "CR": 9.0}},
    });
    let axes = vec![
        Axis::CompositionFraction {
            element: "NI".into(),
            bounds: [0.0, 3.0],
        },
        Axis::CompositionFraction {
            element: "MO".into(),
            bounds: [0.0, 1.0],
        },
    ];
    let doc = apply_axes(&base, &axes, &[2.0, 0.5]).unwrap();
    let c = &doc["material"]["composition"];
    let sum: f64 = ["FE", "CR", "NI", "MO"]
        .iter()
        .map(|k| c[*k].as_f64().unwrap_or(0.0))
        .sum();
    assert!((sum - 100.0).abs() < 1e-9, "composition sum {sum}");
    assert_eq!(c["NI"].as_f64().unwrap(), 2.0);
    assert_eq!(c["MO"].as_f64().unwrap(), 0.5);
}

#[test]
fn corner_variant_evaluates_corners_first() {
    let b = [[0.0, 3.0], [0.0, 1.0]];
    let res = run_search(&b, &cfg_corners(6, 0), true, |x| feasible(x[0] + x[1]));
    let pts: Vec<&Vec<f64>> = res.iter().map(|(x, _)| x).collect();
    // first 2^d=4 evals are the corners in binary-counting order
    assert_eq!(*pts[0], vec![0.0, 0.0]);
    assert_eq!(*pts[1], vec![3.0, 0.0]);
    assert_eq!(*pts[2], vec![0.0, 1.0]);
    assert_eq!(*pts[3], vec![3.0, 1.0]);
    assert_eq!(res.len(), 6, "corners + remaining LHS fill");
    // planted optimum at the lower corner is found as eval 0
    let res = run_search(&b, &cfg_corners(6, 4), true, |x| {
        feasible((x[0] - 0.0).powi(2) + (x[1] - 0.0).powi(2))
    });
    let best = res
        .iter()
        .min_by(|a, b| a.1.objective.partial_cmp(&b.1.objective).unwrap())
        .unwrap();
    assert_eq!(*best.0, vec![0.0, 0.0]);
}

#[test]
fn axis_constraint_validation() {
    let mut opt: OptimizeSpec = serde_json::from_value(serde_json::json!({
        "schema": "actinv-optimize-1",
        "base_spec": "b.json",
        "design_axes": [
            {"kind": "composition_fraction", "element": "NI",
             "bounds": [0.0, 3.0]}
        ],
        "objective": {"response": "heat.total", "time_s": 1.0,
                      "edge": "nominal", "direction": "min"},
        "constraints": [
            {"name": "ni_min", "kind": "axis", "axis": 0,
             "sense": "ge", "limit": 1.0}
        ],
        "optimizer": {"algorithm": "lhs_coordinate", "seed": 1,
                      "init_points": 4, "refine_points": 0}
    }))
    .unwrap();
    assert!(opt.validate().is_ok());

    // out-of-range axis index rejected
    opt.constraints[0].axis = Some(1);
    assert!(opt.validate().is_err());
    opt.constraints[0].axis = Some(0);

    // axis constraint missing the index rejected
    opt.constraints[0].axis = None;
    assert!(opt.validate().is_err());
    opt.constraints[0].axis = Some(0);

    // response constraint without response rejected
    opt.constraints[0].kind = "response".into();
    assert!(opt.validate().is_err());
}

#[test]
fn activity_response_names_are_checked() {
    assert!(check_activity_response("activity:Co60").is_ok());
    assert!(check_activity_response("activity:Ag110m1").is_ok());
    assert!(check_activity_response("heat.total").is_ok());
    assert!(check_activity_response("activity.total").is_ok());
    let dashed = check_activity_response("activity:Co-60").unwrap_err();
    assert!(dashed.contains("Co60"), "{dashed}");
    assert!(check_activity_response("activity:Cobalt60").is_err());
    assert!(check_activity_response("activity:Co").is_err());
    assert!(check_activity_response("activity:*").is_err());
}

#[test]
fn select_step_refuses_non_positive_time() {
    for t in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let e = select_step(&[], t).err().expect("must refuse");
        assert!(e.contains("time_s"), "{e}");
    }
    assert!(select_step(&[], 1.0).is_err());
}

fn resume_opt() -> OptimizeSpec {
    serde_json::from_value(serde_json::json!({
        "schema": "actinv-optimize-1",
        "base_spec": "b.json",
        "design_axes": [{"kind": "flux_scale", "bounds": [0.5, 2.0]}],
        "objective": {"response": "heat.total", "time_s": 1.0,
                      "edge": "nominal", "direction": "min"},
        "optimizer": {"algorithm": "lhs_coordinate", "seed": 1,
                      "init_points": 4, "refine_points": 0}
    }))
    .unwrap()
}

fn ledger_row(id: usize, digest: &str, status: &str, objective: Option<f64>, run: &str) -> String {
    serde_json::json!({
        "eval_id": id, "param_digest": digest, "run_sha256": run,
        "status": status, "objective": objective, "violations": [],
        "spec_sha256": null,
    })
    .to_string()
}

#[test]
fn resume_caches_only_executed_rows() {
    let opt = resume_opt();
    let text = [
        ledger_row(0, "a", "executed", Some(1.0), "h"),
        ledger_row(1, "b", "run_error: boom", None, "h"),
        ledger_row(2, "c", "catalog_resolve_error: x", None, "h"),
        ledger_row(3, "d", "executed·prescreened", Some(2.0), "h"),
    ]
    .join("\n");
    let (cache, next) = parse_resume_ledger(&text, &opt, "h").unwrap();
    assert!(cache.contains_key("a") && cache.contains_key("d"));
    assert!(!cache.contains_key("b") && !cache.contains_key("c"));
    assert_eq!(cache["a"].1.status, "resumed");
    // failed rows still reserve their ids so candidates are not overwritten
    assert_eq!(next, 4);
}

#[test]
fn resume_refuses_different_or_missing_run_identity() {
    let opt = resume_opt();
    let other = ledger_row(0, "a", "executed", Some(1.0), "old");
    assert!(parse_resume_ledger(&other, &opt, "new").is_err());
    let legacy = serde_json::json!({
        "eval_id": 0, "param_digest": "a", "status": "executed", "objective": 1.0
    })
    .to_string();
    assert!(parse_resume_ledger(&legacy, &opt, "new").is_err());
    assert!(parse_resume_ledger("", &opt, "new").is_ok());
}

#[test]
fn run_identity_tracks_both_documents() {
    let a = serde_json::json!({"x": 1});
    let b = serde_json::json!({"y": 2});
    let base = run_identity_sha(&a, &b);
    assert_eq!(base, run_identity_sha(&a, &b));
    assert_ne!(base, run_identity_sha(&serde_json::json!({"x": 2}), &b));
    assert_ne!(base, run_identity_sha(&a, &serde_json::json!({"y": 3})));
}

#[test]
fn fresh_search_refuses_populated_outdir() {
    let dir = std::env::temp_dir().join(format!("actinv-opt-outdir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(refuse_nonempty_outdir(&dir).is_ok(), "missing dir is fine");
    std::fs::create_dir_all(dir.join("candidates")).unwrap();
    assert!(
        refuse_nonempty_outdir(&dir).is_ok(),
        "empty candidates/ is fine"
    );
    std::fs::write(dir.join("candidates/eval_0000.json"), "{}").unwrap();
    let e = refuse_nonempty_outdir(&dir).unwrap_err();
    assert!(e.contains("--resume"), "{e}");
    std::fs::remove_file(dir.join("candidates/eval_0000.json")).unwrap();
    std::fs::write(dir.join("optimize_ledger.jsonl"), "").unwrap();
    assert!(refuse_nonempty_outdir(&dir).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
