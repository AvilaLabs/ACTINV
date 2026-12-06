//! Tests for study validation, case expansion, comparison rules and refinement verdicts.

use super::canonical::canonical_json;
use super::comparison::evaluate_comparison;
use super::document::{Comparison, Criterion, DecisionRule, Study};
use super::refinement::criterion_status;
use super::responses::{max_rel_diff, response_total};

use super::*;

fn study_json() -> Value {
    json!({
        "study": "actinv-study-1",
        "study_id": "t",
        "library": {"path": "lib.npz"},
        "decay": {"primary": "d.dat"},
        "cases": {
            "materials": [
                {"name": "a", "composition": {"Fe": 100.0}},
                {"name": "b", "composition": {"Fe": 99.0, "Co": 1.0}}
            ],
            "spectra": [
                {"name": "s1", "flux_per_group": [1.0, 2.0], "descending": true},
                {"name": "s2", "flux_per_group": [3.0]}
            ],
            "schedules": [
                {"name": "p", "steps": [{"dt": "5 s", "flux": 1.0}]}
            ]
        },
        "cooling_times_s": [0.0, 10.0, 20.0],
        "responses": ["total_activity_bq_per_g", "total_atoms_per_g"]
    })
}

#[test]
fn array_responses_compare_by_identity_not_position() {
    // Photon groups carry photons_s_g, not atoms_per_g: they must still
    // differ when they differ (they used to compare as 0).
    let group = |p: f64| {
        json!({"low_eV": 1.0, "high_eV": 2.0, "centroid_eV": 1.5,
                               "photons_s_g": p, "photons_s": p, "power_W_g": 0.0, "power_W": 0.0})
    };
    let a = json!([group(1.0), group(2.0)]);
    let b = json!([group(1.0), group(3.0)]);
    assert!((max_rel_diff(&a, &b).unwrap() - 1.0 / 3.0).abs() < 1e-15);
    assert_eq!(max_rel_diff(&a, &a), Some(0.0));
    // Inventories join by nuclide: an extra nuclide in the reference
    // (pruning kept fewer states) no longer shifts every later position.
    let n = |name: &str, atoms: f64| {
        json!({"nuclide": name, "Z": 0, "A": 0, "LISO": 0,
                                           "atoms_per_g": atoms})
    };
    let declared = json!([n("Fe55", 10.0), n("Mn54", 4.0)]);
    let reference = json!([n("Cr51", 1e-30), n("Fe55", 10.0), n("Mn54", 4.0)]);
    assert_eq!(max_rel_diff(&declared, &reference), Some(1.0)); // Cr51 absent: 100 %
    let reordered = json!([n("Mn54", 4.0), n("Fe55", 10.0)]);
    assert_eq!(max_rel_diff(&declared, &reordered), Some(0.0));
    let shifted = json!([n("Fe55", 10.0), n("Mn54", 5.0)]);
    assert!((max_rel_diff(&declared, &shifted).unwrap() - 0.2).abs() < 1e-15);
    // Scalars are unchanged; mixed shapes are not comparable.
    assert_eq!(max_rel_diff(&json!(2.0), &json!(4.0)), Some(0.5));
    assert_eq!(max_rel_diff(&json!(0.0), &json!(0.0)), Some(0.0));
    assert_eq!(max_rel_diff(&json!(1.0), &declared), None);
    // Near-zero tests use the physical total, not Z+A+LISO+atoms.
    assert_eq!(response_total(&declared), Some(14.0));
}

#[test]
fn scalar_only_consumers_refuse_array_responses() {
    let mut v = study_json();
    v["comparison"] = json!({"axes": ["material"], "decision_rules": [
        {"id": "r", "kind": "within_rel", "response": "photon_source_per_group", "bound": 0.1}]});
    let s: Study = serde_json::from_value(v).unwrap();
    assert!(s.validate().unwrap_err().contains("array-valued"));
}

#[test]
fn case_id_separator_is_reserved_in_names() {
    let mut v = study_json();
    v["cases"]["spectra"][0]["name"] = json!("s__1");
    let s: Study = serde_json::from_value(v).unwrap();
    assert!(s.validate().unwrap_err().contains("case-id separator"));
}

#[test]
fn study_steps_do_not_accept_per_step_spectra() {
    let mut v = study_json();
    v["cases"]["schedules"][0]["steps"][0]["spectrum"] =
        json!({"structure": "custom", "boundaries_eV": [1.0, 2.0], "flux_per_group": [1.0]});
    let s: Study = serde_json::from_value(v).unwrap();
    assert!(s.validate().unwrap_err().contains("per-step spectrum"));
}

#[test]
fn expansion_order_and_cooling_steps() {
    let s: Study = serde_json::from_value(study_json()).unwrap();
    s.validate().unwrap();
    assert_eq!(
        s.case_ids(),
        vec!["a__s1__p", "a__s2__p", "b__s1__p", "b__s2__p"]
    );
    let spec = s.case_spec("a__s1__p", Path::new(".")).unwrap();
    let fluxes: Vec<f64> = spec.schedule.iter().map(|st| st.flux).collect();
    assert_eq!(fluxes, vec![1.0, 0.0, 0.0]);
    // cooling deltas: 10 s then another 10 s to reach t=20
    let dts: Vec<String> = spec.schedule.iter().map(|st| st.dt.clone()).collect();
    assert_eq!(dts[1], "10 s");
    assert_eq!(dts[2], "10 s");
    assert_eq!(spec.spectrum.flux_per_group, vec![1.0, 2.0]);
    assert!(spec.spectrum.descending);
}

#[test]
fn version_and_unknown_fields_are_refused() {
    let mut v = study_json();
    v["study"] = json!("actinv-study-9");
    let e = Study::from_json(&v.to_string()).unwrap_err();
    assert!(e.contains("unsupported study version"));
    let mut v2 = study_json();
    v2["surprise"] = json!(1);
    let e2 = Study::from_json(&v2.to_string()).unwrap_err();
    assert!(e2.contains("study parse"));
}

#[test]
fn unqualified_families_are_named() {
    let (field, phase) = ("spatial_handoff", "P32");
    let mut v = study_json();
    v[field] = json!({});
    let e = Study::from_json(&v.to_string()).unwrap_err();
    assert!(e.contains("family_not_qualified"), "{e}");
    assert!(e.contains(phase), "{e}");
}

#[test]
fn refinement_criteria_are_validated() {
    let mut v = study_json();
    v["refinement"] = json!({
        "criteria": [{
            "response": "total_activity_bq_per_g",
            "time_s": 0.0, "rel": 1e-6}],
        "resource_limit_runs": 4});
    assert!(Study::from_json(&v.to_string()).is_ok());
    // unqualified response
    let mut v = study_json();
    v["refinement"] = json!({"criteria": [{
        "response": "dose_rate", "time_s": 0.0, "rel": 1e-6}]});
    let e = Study::from_json(&v.to_string()).unwrap_err();
    assert!(e.contains("not qualified"), "{e}");
    // no bound declared
    let mut v = study_json();
    v["refinement"] = json!({"criteria": [{
        "response": "total_activity_bq_per_g", "time_s": 0.0}]});
    assert!(Study::from_json(&v.to_string())
        .unwrap_err()
        .contains("requires rel or abs"));
    // negative bound
    let mut v = study_json();
    v["refinement"] = json!({"criteria": [{
        "response": "total_activity_bq_per_g", "time_s": 0.0,
        "rel": -1.0}]});
    assert!(Study::from_json(&v.to_string())
        .unwrap_err()
        .contains("finite >= 0"));
}

#[test]
fn criterion_verdict_semantics() {
    let crit = |rel, abs| Criterion {
        response: "total_activity_bq_per_g".into(),
        time_s: 0.0,
        rel,
        abs,
    };
    // above the abs scale the rel bound applies
    assert_eq!(
        criterion_status(&json!(1e5), 5e-8, &crit(Some(1e-6), None)),
        "satisfied"
    );
    assert_eq!(
        criterion_status(&json!(1e5), 5e-4, &crit(Some(1e-6), None)),
        "unmet"
    );
    // below the abs scale a rel-only criterion is unestablished,
    // not a silent pass
    assert_eq!(
        criterion_status(&json!(1e-9), 0.5, &crit(Some(1e-6), None)),
        "unestablished"
    );
    assert_eq!(
        criterion_status(&json!(1e-9), 0.5, &crit(None, Some(1.0))),
        "satisfied"
    );
    assert_eq!(
        criterion_status(&json!(1e-9), 2.0, &crit(None, Some(1.0))),
        "unmet"
    );
}

#[test]
fn spectrum_form_exactly_one() {
    let mut v = study_json();
    v["cases"]["spectra"][0]["flux_file"] = json!("x.flux");
    let e = Study::from_json(&v.to_string()).unwrap_err();
    assert!(e.contains("exactly one"));
}

#[test]
fn duplicate_axis_names_are_refused() {
    for axis in ["materials", "spectra", "schedules"] {
        let mut v = study_json();
        let dup = v["cases"][axis][0].clone();
        v["cases"][axis].as_array_mut().unwrap().push(dup);
        let e = Study::from_json(&v.to_string()).unwrap_err();
        assert!(e.contains("duplicate_"), "{axis}: {e}");
    }
}

#[test]
fn unqualified_response_and_rule_kinds_refused() {
    let mut v = study_json();
    v["responses"] = json!(["magic_w_per_g"]);
    let e = Study::from_json(&v.to_string()).unwrap_err();
    assert!(e.contains("not in the qualified set"));
    let mut v2 = study_json();
    v2["comparison"] = json!({
        "axes": ["material"],
        "decision_rules": [{"id": "r", "kind": "teleport",
                           "response": "total_activity_bq_per_g"}]
    });
    let e2 = Study::from_json(&v2.to_string()).unwrap_err();
    assert!(e2.contains("not in"));
}

#[test]
fn study_too_large_is_named() {
    let mut v = study_json();
    v["cases"]["materials"] = json!((0..64)
        .map(|i| json!({
            "name": format!("m{i}"),
            "composition": {"Fe": 100.0}
        }))
        .collect::<Vec<_>>());
    v["cases"]["spectra"] = json!((0..17)
        .map(|i| json!({
            "name": format!("s{i}"),
            "flux_per_group": [1.0]
        }))
        .collect::<Vec<_>>());
    let e = Study::from_json(&v.to_string()).unwrap_err();
    assert!(e.contains("study_too_large"), "{e}");
}

#[test]
fn comparison_counts_undefined_groups() {
    // one failed case leaves the containing group undefined -> the rule
    // verdict is undefined, and the group is counted, not dropped
    let s: Study = serde_json::from_value(study_json()).unwrap();
    let mut per_case = Vec::new();
    for (i, id) in s.case_ids().iter().enumerate() {
        let mut pt = Map::new();
        pt.insert(
            "0".to_owned(),
            json!({"total_activity_bq_per_g": if i % 2 == 0 {2.0} else {1.0}}),
        );
        per_case.push(json!({
            "case_id": id,
            "status": if i == 3 {"failed"} else {"executed"},
            "undefined_responses": [],
            "per_time": pt,
        }));
    }
    let cmp = Comparison {
        axes: vec!["spectrum".into()],
        decision_rules: vec![DecisionRule {
            id: "r".into(),
            kind: "within_rel".into(),
            response: "total_activity_bq_per_g".into(),
            bound: Some(0.9),
            band: None,
            expected_order: None,
            times_s: None,
        }],
    };
    let out = evaluate_comparison(&cmp, &per_case);
    assert_eq!(out["verdicts"]["undefined"], json!(1));
}

#[test]
fn canonical_json_is_key_stable() {
    let a = canonical_json(&json!({"b": 1, "a": [2.0, {"z": null}]}));
    assert_eq!(a, r#"{"a":[2.0,{"z":null}],"b":1}"#);
}

#[test]
fn a_case_is_a_contract_gap_only_by_the_kind_of_its_refusal() {
    use super::execution::refusal_status;
    // the same words in either kind: the status follows the kind, never the message
    let words = "library 'x.npz' not found; coverage lacking";
    assert_eq!(
        refusal_status(&RunError::Failed(words.to_owned())),
        "failed"
    );
    assert_eq!(
        refusal_status(&RunError::ContractGap(words.to_owned())),
        "contract_gap"
    );
    assert_eq!(
        refusal_status(&RunError::ContractGap("tagged by type".to_owned())),
        "contract_gap"
    );
    // an untyped message, however it reads, converts to a failure
    let converted = RunError::from(words.to_owned());
    assert_eq!(refusal_status(&converted), "failed");
    assert_eq!(converted.message(), words);
    assert_eq!(String::from(converted), words);
}

#[test]
fn a_missing_flux_file_is_a_failed_case_not_a_gap() {
    let mut v = study_json();
    v["cases"]["spectra"][0]["flux_file"] = json!("no_such_dir/not found.flux");
    let s: Study = serde_json::from_value(v).unwrap();
    let e = s
        .case_spec("a__s1__p", Path::new("."))
        .map_err(RunError::Failed)
        .unwrap_err();
    assert!(e.message().contains("flux_file read"), "{e}");
    assert_eq!(super::execution::refusal_status(&e), "failed");
}
