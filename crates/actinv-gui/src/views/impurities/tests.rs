//! Tests for the impurities view.
use super::readout::{bands_of, limit_bound};
use super::screen::{
    base_problems, check_result, default_targets, problems, schedule, screen_document, sync, when,
    without_nulls,
};
use super::state::{minimum_samples, ImpuritiesState, Role, Row, CONFIDENCES, COVARIANCE};
use super::{show, Context, ImpuritiesAction, RESULT_SCHEMA, SCREEN_SCHEMA};
use crate::model;
use eframe::egui;
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn problem() -> Value {
    json!({
        "material": {"mass_g": 1000.0, "basis": "wt_percent", "density_g_cm3": 7.8,
                     "composition": {"FE": 90.0, "CR": 9.0, "CO": 0.01, "NI": 0.99}},
        "schedule": [{"dt": "2 y", "flux": 1.0}, {"dt": "1 d", "flux": 0.0}, {"dt": "1 y", "flux": 0.0}],
    })
}

#[test]
fn the_largest_element_is_the_balance_and_the_rest_start_fixed() {
    let mut state = ImpuritiesState::default();
    sync(&mut state, &problem());
    let roles: Vec<(&str, Role)> = state
        .rows
        .iter()
        .map(|r| (r.element.as_str(), r.role))
        .collect();
    assert!(roles.contains(&("Fe", Role::Balance)), "{roles:?}");
    assert!(roles.contains(&("Co", Role::Fixed)), "{roles:?}");
    assert_eq!(roles.iter().filter(|(_, r)| *r == Role::Balance).count(), 1);
}

#[test]
fn cooling_steps_after_shutdown_are_the_default_targets() {
    let steps = schedule(&problem());
    assert_eq!(default_targets(&steps), BTreeSet::from([2, 3]));
    assert_eq!(when(&steps, 1), "at shutdown");
    assert_eq!(
        when(&steps, 2),
        format!("{} cooling", model::readable_time(86400.))
    );
}

#[test]
fn the_screen_document_follows_the_rows_and_choices() {
    let doc = problem();
    let mut state = ImpuritiesState::default();
    sync(&mut state, &doc);
    assert!(!problems(&state, &doc).is_empty(), "no impurity yet");
    for r in state.rows.iter_mut().filter(|r| r.element == "Co") {
        r.role = Role::Impurity;
        r.min = 0.;
        r.nominal = 0.01;
        r.max = 0.05;
    }
    state.nuclides.push(("Nb94".into(), Some(100.)));
    state.waste = true;
    state.targets = Some(default_targets(&schedule(&doc)));
    assert_eq!(problems(&state, &doc), Vec::<String>::new());
    let screen = screen_document(&state, &doc, json!({"title": "base"})).unwrap();
    assert_eq!(screen["schema"], SCREEN_SCHEMA);
    assert_eq!(screen["balance"], "Fe");
    assert_eq!(
        screen["impurities"]["Co"],
        json!({"nominal": 0.01, "min": 0.0, "max": 0.05})
    );
    assert_eq!(screen["matrix"]["Cr"], json!(9.0));
    assert!(screen["matrix"].get("Fe").is_none());
    assert_eq!(screen["targets"], json!([2, 3]));
    assert_eq!(
        screen["endpoints"],
        json!([{"endpoint": "activity.total"}, {"endpoint": "heat.total"},
               {"endpoint": "activity:Nb94", "limit": 100.0},
               {"endpoint": "waste_class", "class": "C"}])
    );
    assert_eq!(screen["waste"]["density_g_cm3"], json!(7.8));
    // The CLI's own parser accepts what the page writes.
    #[cfg(not(target_arch = "wasm32"))]
    for e in screen["endpoints"].as_array().unwrap() {
        actinv_cli::impurities::parse_endpoint(e).unwrap();
    }
}

#[test]
fn impurity_maxima_that_leave_no_balance_are_refused() {
    let doc = problem();
    let mut state = ImpuritiesState::default();
    sync(&mut state, &doc);
    for r in state.rows.iter_mut().filter(|r| r.element == "Co") {
        r.role = Role::Impurity;
        r.max = 95.;
    }
    assert!(problems(&state, &doc)
        .iter()
        .any(|p| p.contains("balance keeps a share")));
}

#[test]
fn power_driven_and_atom_fraction_problems_are_explained() {
    let mut doc = problem();
    doc["material"]["basis"] = json!("atom_fraction");
    doc["schedule"][0] = json!({"dt": "1 y", "power_W_per_g": 1.0});
    let p = base_problems(&doc);
    assert!(p.iter().any(|m| m.contains("weight percent")), "{p:?}");
    assert!(p.iter().any(|m| m.contains("power-driven")), "{p:?}");
}

#[test]
fn an_added_impurity_survives_a_material_edit() {
    let mut doc = problem();
    let mut state = ImpuritiesState::default();
    sync(&mut state, &doc);
    state.rows.push(Row {
        element: "Nb".into(),
        role: Role::Impurity,
        share: 0.,
        nominal: 0.,
        min: 0.,
        max: 0.005,
        added: true,
    });
    doc["material"]["composition"]["MN"] = json!(0.4);
    sync(&mut state, &doc);
    assert!(state.rows.iter().any(|r| r.element == "Nb" && r.added));
    assert!(state.rows.iter().any(|r| r.element == "Mn"));
}

#[test]
fn nulls_are_dropped_so_optional_fields_read_as_absent() {
    let v = without_nulls(json!({"a": null, "b": [{"c": null, "d": 1}]}));
    assert_eq!(v, json!({"b": [{"d": 1}]}));
}

#[test]
fn a_screen_result_renders_in_both_themes() {
    let result = json!({
        "schema": RESULT_SCHEMA, "balance": "Fe", "elapsed_ms": 1500.0,
        "impurities": {"Co": {"nominal": 0.005, "min": 0.0, "max": 0.01}},
        "element_solves": [{"element": "Fe"}, {"element": "Co"}],
        "endpoints": ["heat.total", "waste_class:C"],
        "base_spec": problem(),
        "summary": {
            "heat.total": {"ranking": [{"impurity": "Co", "step": 2}], "worst": {"step": 2, "value": 1e-3},
                "tightest_limit": {"others_at_nominal": {"Co": {"status": "limit", "step": 2, "wt_pct": 0.06}}}},
            "waste_class:C": {"ranking": [{"impurity": "Co", "step": 2}], "worst": {"class": "C", "step": 2},
                "impurity_class_limits": {"impurities": {"Co": {"alone": {"status": "composition_bound"},
                    "others_at_nominal": {"status": "limit", "upper_supremum": 1.5}}}}}
        },
        "targets": [{"step": 2, "t_s": 63201600.0, "endpoints": [
            {"response": "heat.total", "unit": "W/g", "kind": "linear", "limit": 0.014,
             "nominal": 9e-4, "matrix_only": 8e-4, "joint_k": {"status": "limit", "value": 7.3},
             "worst_case": {"value": 1e-3, "corner": {"Co": "max"}, "method": "exact"},
             "ranking": ["Co"],
             "impurities": {"Co": {"contribution_at_max": 2e-4, "nominal_wt_pct": 0.005, "min_wt_pct": 0.0,
                 "max_wt_pct": 0.01, "top_nuclides": [["Co60", 2e-4]],
                 "limits": {"alone": {"status": "limit", "wt_pct": 0.07},
                            "others_at_nominal": {"status": "no response", "wt_pct": null},
                            "others_at_worst": {"status": "infeasible", "wt_pct": null}}}}},
            {"response": "waste_class:C", "target_class": "C", "nominal_class": "A",
             "matrix_only": {"class": "A"}, "binding_constraint_at_nominal": "table_1",
             "worst_case": {"class": "B", "meets_target": true, "method": "corner"},
             "ranking": ["Co"], "impurities": {"Co": {"contribution_at_max": 0.1}}}]}],
        "verification": {"verified": true, "max_rel_dev": 1e-15, "tolerance_rel": 1e-6, "points": [{}]}
    });
    // the same screen with nuclear-data bounds
    let mut banded = result.clone();
    let value = |m: f64| json!({"status": "bounded", "median": m, "upper_bound": 1.5 * m, "by_sample": [m]});
    let limit = |b: f64| {
        json!({"status": "established", "bound": b, "by_sample": [b],
        "sample_status": {"bound": 1, "infeasible": 0, "failed": 0}})
    };
    banded["uncertainty"] = json!({
        "confidence_level": 0.95, "order_statistic": {"k": 1, "n": 72, "minimum_samples": 72},
        "sampling": {"channels": {"cross_section_mf33": true, "decay_constants": true}},
        "failed_samples": [],
        "impurity_class_limits": {"waste_class:C": {"impurities": {"Co": {
            "alone": {"status": "unbounded", "by_sample": []}, "others_at_nominal": limit(1.2)}}}},
    });
    let heat = &mut banded["targets"][0]["endpoints"][0];
    heat["uncertainty"] = json!({
        "matrix_only": value(8e-4), "nominal": value(9e-4), "worst_case": value(1e-3),
        "joint_k": {"status": "established", "bound": 0.0, "by_sample": [0.0, 7.0],
            "sample_status": {"bound": 1, "infeasible": 1, "failed": 0}},
        "impurities": {"Co": {"contribution_nominal": value(1e-4),
            "limits": {"alone": limit(0.05), "others_at_nominal": {"status": "not_established", "reason": null},
                       "others_at_worst": limit(0.0)}}},
    });
    banded["targets"][0]["endpoints"][1]["uncertainty"] = json!({"meets_target": {
        "nominal": {"count": 72, "lower": 0.95}, "worst_case": {"count": 70, "lower": 0.903}}});
    assert_eq!(bands_of(&banded), Some((0.95, 72)));
    assert_eq!(bands_of(&result), None);
    assert_eq!(
        limit_bound(&banded["targets"][0]["endpoints"][0]["uncertainty"]["joint_k"]).map(|b| b.0),
        Some("0".to_owned())
    );
    assert_eq!(
        limit_bound(&limit(0.05)).map(|b| b.0),
        Some("≥ 0.05".to_owned())
    );
    for (result, dark) in [
        (&result, false),
        (&result, true),
        (&banded, false),
        (&banded, true),
    ] {
        let ctx = egui::Context::default();
        ctx.set_visuals(if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });
        let mut state = ImpuritiesState {
            result: Some(("r.json".into(), result.clone())),
            showing_result: true,
            ..Default::default()
        };
        state.bands.on = bands_of(result).is_some();
        let context = Context {
            can_screen: true,
            running: false,
        };
        for _ in 0..2 {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                assert_eq!(
                    show(ui, &problem(), &mut state, &context),
                    ImpuritiesAction::None
                );
            });
            assert!(!output.shapes.is_empty());
            output.textures_delta.clear();
        }
        state.showing_result = false;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            show(ui, &problem(), &mut state, &context);
        });
        output.textures_delta.clear();
    }
}

#[test]
fn bounds_need_enough_samples_and_a_channel_and_go_into_the_screen() {
    assert_eq!(
        CONFIDENCES.map(minimum_samples),
        [29, 72, 528],
        "(1 - c)/2 >= c^n"
    );
    let mut state = ImpuritiesState::default();
    sync(&mut state, &problem());
    for r in &mut state.rows {
        if r.element == "Co" {
            r.role = Role::Impurity;
            r.min = 0.;
            r.nominal = 0.005;
            r.max = 0.01;
        }
    }
    state.targets = Some(default_targets(&schedule(&problem())));
    let plain = screen_document(&state, &problem(), json!({})).unwrap();
    assert!(plain.get("sampling").is_none() && plain.get("confidence_level").is_none());

    state.bands.on = true;
    state.bands.samples = 71;
    assert!(problems(&state, &problem())
        .iter()
        .any(|p| p.contains("at least 72 samples")));
    state.bands.samples = 72;
    state.bands.cross_sections = false;
    state.bands.decay = false;
    assert!(problems(&state, &problem())
        .iter()
        .any(|p| p.contains("decay constants or both")));
    state.bands.decay = true;
    let screen = screen_document(&state, &problem(), json!({})).unwrap();
    assert_eq!(
        screen["sampling"],
        json!({"channels": {"cross_section_mf33": false, "decay_constants": true}, "samples": 72, "seed": 1})
    );
    assert_eq!(screen["confidence_level"], json!(0.95));
    state.bands.cross_sections = true;
    let screen = screen_document(&state, &problem(), json!({})).unwrap();
    assert_eq!(screen["sampling"]["covariance"]["path"], COVARIANCE);
}

#[test]
fn only_a_screen_result_is_accepted() {
    assert!(check_result(&json!({"schema": RESULT_SCHEMA, "targets": []})).is_ok());
    assert!(check_result(&json!({"schema": "actinv-waste-result-1"})).is_err());
}
