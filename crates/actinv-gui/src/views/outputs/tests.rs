//! Tests of the outputs page: spec edits, bundled tables and the card helpers.
use super::*;

struct NoPicker;
impl Picker for NoPicker {
    fn pick(&mut self, _title: &str, _extensions: &[&str]) -> Option<Pinned> {
        None
    }
}

fn decoded() -> Value {
    crate::model::decode_problem(crate::model::EXAMPLE).expect("example decodes")
}

#[test]
fn channels_keep_mf33_alone_absent_and_flux_only_drops_the_empty_covariance() {
    let mut doc = decoded();
    set_uncertainty(&mut doc, true);
    assert_eq!(channels(&doc), ["cross_section_mf33"]);
    set_channel(&mut doc, "flux", true);
    assert_eq!(
        doc["uncertainty"]["channels"],
        json!(["cross_section_mf33", "flux"])
    );
    set_channel(&mut doc, "cross_section_mf33", false);
    assert_eq!(doc["uncertainty"]["channels"], json!(["flux"]));
    assert!(doc["uncertainty"].get("covariance").is_none());
    // The last channel stays.
    set_channel(&mut doc, "flux", false);
    assert_eq!(doc["uncertainty"]["channels"], json!(["flux"]));
    set_channel(&mut doc, "cross_section_mf33", true);
    set_channel(&mut doc, "flux", false);
    assert!(doc["uncertainty"].get("channels").is_none());
    assert_eq!(
        doc["uncertainty"]["covariance"],
        json!({"path": "", "sha256": ""})
    );
}

#[test]
fn an_unmodeled_error_replaces_the_other_sources_and_zero_removes_it() {
    let mut doc = json!({"uncertainty": {"unmodeled_table": {"path": "t.json"}}});
    set_unmodeled(&mut doc, 0.032);
    assert_eq!(doc["uncertainty"], json!({"unmodeled_relative": 0.032}));
    set_unmodeled(&mut doc, 0.);
    assert_eq!(doc["uncertainty"], json!({}));
}

#[test]
fn the_estimate_is_the_largest_spread_among_the_banded_responses() {
    let mut doc = json!({
        "suggested_unmodeled_relative": 1.55,
        "per_nuclide_activity": {"Ti51": {"max_abs_ln_ratio": 1.55}, "Co60": {"max_abs_ln_ratio": 0.01}},
        "per_heat_component": {"total": {"max_abs_ln_ratio": 0.0075}},
        "per_response_nominal": {"heat.total": {"max_abs_ln_ratio": 0.0075}, "activity:Co60": {"max_abs_ln_ratio": 0.01}},
    });
    let (u, note) = spread_estimate(&doc).unwrap();
    assert_eq!(u, 0.01);
    assert!(note.starts_with("Set to 1.00 %"), "{note}");
    assert!(note.contains("largest for activity:Co60"), "{note}");
    doc["per_response_nominal"] = json!({});
    let (u, note) = spread_estimate(&doc).unwrap();
    assert_eq!(u, 1.55);
    assert!(note.contains("largest for the activity of Ti51"), "{note}");
    doc["suggested_unmodeled_relative"] = json!(0.0);
    assert!(spread_estimate(&doc).unwrap().1.contains("same answer"));
}

#[test]
fn flux_only_uncertainty_with_relative_errors_is_a_valid_spec() {
    let mut doc = decoded();
    set_uncertainty(&mut doc, true);
    set_channel(&mut doc, "flux", true);
    set_channel(&mut doc, "cross_section_mf33", false);
    // The missing relative errors are a run-time refusal, so the card's status names them.
    assert!(get(&doc, "spectrum.relative_error").is_null());
    let count = doc["spectrum"]["flux_per_group"].as_array().unwrap().len();
    let text = vec!["0.05"; count].join(" ");
    let values = parse_relative_errors(&format!("relative_error {text}"), count).unwrap();
    set(&mut doc, "spectrum.relative_error", json!(values));
    Spec::from_json(&doc.to_string()).expect("flux-only uncertainty validates");
}

#[test]
fn relative_errors_need_one_finite_nonnegative_value_per_group() {
    assert_eq!(
        parse_relative_errors("0 0.1,0.2", 3).unwrap(),
        [0., 0.1, 0.2]
    );
    assert!(parse_relative_errors("0.1 0.2", 3).is_err());
    assert!(parse_relative_errors("0.1 -0.2", 2).is_err());
    assert!(parse_relative_errors("0.1 x", 2).is_err());
    assert!(parse_relative_errors("0.1 inf", 2).is_err());
}

#[test]
fn gas_is_written_only_when_on_and_its_conflict_is_the_solvers() {
    let mut doc = decoded();
    assert!(doc["options"].get("gas").is_none());
    set(&mut doc, "options.gas", json!(true));
    Spec::from_json(&doc.to_string()).expect("gas validates for neutrons");
    set_uncertainty(&mut doc, true);
    set_channel(&mut doc, "flux", true);
    set_channel(&mut doc, "cross_section_mf33", false);
    let error = Spec::from_json(&doc.to_string()).unwrap_err();
    assert!(mentions(&Some(error.clone()), &["options.gas"]), "{error}");
    remove(&mut doc, "options.gas");
    assert!(doc["options"].get("gas").is_none());
}

#[test]
fn the_default_set_is_what_the_solver_computes_without_a_list() {
    // Absent `options.outputs` builds the photon source and the first-product pathways
    // (run.rs: `is_none_or`); the validator is the oracle that photons are in that set, since it
    // refuses point_source exactly when a list lacks photons or dose.
    let mut doc = decoded();
    assert!(doc["options"]["outputs"].is_null());
    doc["photon"]["point_source"] = json!({"distance_m": 1.0});
    assert!(Spec::from_json(&doc.to_string()).is_ok());
    doc["options"]["outputs"] = json!(DEFAULT_OUTPUTS);
    assert!(Spec::from_json(&doc.to_string()).is_ok());
    doc["options"]["outputs"] = json!(["inventory", "activity", "heat", "pathways"]);
    let error = Spec::from_json(&doc.to_string()).unwrap_err();
    assert!(error.contains("photon.point_source"), "{error}");
    assert_eq!(
        effective_outputs(&decoded()),
        ["inventory", "activity", "heat", "photons", "pathways"]
    );
}

#[test]
fn the_first_edit_keeps_what_the_solver_was_going_to_compute() {
    let mut doc = decoded();
    set_output(&mut doc, "pathways", false);
    assert_eq!(
        doc["options"]["outputs"],
        json!(["inventory", "activity", "heat", "photons"]),
        "turning pathways off must not drop photons"
    );
    let mut doc = decoded();
    set_output(&mut doc, "photons", false);
    assert_eq!(
        doc["options"]["outputs"],
        json!(["inventory", "activity", "heat", "pathways"])
    );
    assert!(output_enabled(&doc, "pathways"));
    assert!(!output_enabled(&doc, "photons"));
}

#[test]
fn dose_counts_as_photons_and_other_entries_survive_an_edit() {
    let mut doc = decoded();
    doc["options"]["outputs"] = json!(["heat", "dose", "audit"]);
    assert!(output_enabled(&doc, "photons"));
    set_output(&mut doc, "pathways", true);
    assert_eq!(
        doc["options"]["outputs"],
        json!(["heat", "dose", "audit", "pathways"])
    );
    set_output(&mut doc, "photons", false);
    assert_eq!(
        doc["options"]["outputs"],
        json!(["heat", "audit", "pathways"])
    );
}

#[test]
fn every_toggle_round_trips_an_unmodified_document() {
    type Toggle = (&'static str, fn(&Value) -> bool, fn(&mut Value, bool));
    let toggles: [Toggle; 9] = [
        ("summary", summary_on, set_summary),
        (
            "photons",
            |d| output_enabled(d, "photons"),
            |d, on| set_output(d, "photons", on),
        ),
        (
            "first products",
            |d| output_enabled(d, "pathways"),
            |d, on| set_output(d, "pathways", on),
        ),
        ("routes", routes_on, set_routes),
        (
            "regulatory",
            |d| get(d, "radiological").is_object(),
            set_regulatory,
        ),
        ("geometry", geometry_on, set_geometry),
        (
            "uncertainty",
            |d| get(d, "uncertainty").is_object(),
            set_uncertainty,
        ),
        (
            "point source",
            |d| get(d, "photon.point_source").is_object(),
            set_point_source,
        ),
        (
            "bremsstrahlung",
            |d| get(d, "photon.bremsstrahlung").is_object(),
            set_bremsstrahlung,
        ),
    ];
    let original = decoded();
    for (name, read, write) in toggles {
        let mut doc = original.clone();
        let initial = read(&doc);
        write(&mut doc, !initial);
        assert_eq!(read(&doc), !initial, "{name}");
        assert_ne!(doc, original, "{name} must change the document");
        write(&mut doc, initial);
        assert_eq!(doc, original, "{name} must restore the document");
    }
}

#[test]
fn depletion_turns_the_summary_on_and_off_again() {
    let mut doc = decoded();
    set_depletion(&mut doc, true);
    assert_eq!(doc["summary"], json!({"depletion": true}));
    set_depletion(&mut doc, false);
    assert_eq!(doc["summary"], json!({}));
    set_summary(&mut doc, false);
    assert_eq!(doc, decoded());
}

#[test]
fn geometry_keeps_a_bondarenko_table_it_did_not_create() {
    let mut doc = decoded();
    doc["self_shielding"] = json!({"table": {"path": "t.json", "sha256": "0".repeat(64)}});
    assert!(bondarenko(&doc));
    let before = doc.clone();
    set_geometry(&mut doc, true);
    set_geometry(&mut doc, false);
    assert_eq!(doc, before);
}

#[test]
fn choosing_a_bundled_table_writes_the_documented_fields() {
    let mut doc = decoded();
    set_regulatory(&mut doc, true);
    select_bundled(&mut doc, "us-49cfr173-a2");
    assert_eq!(
        doc["radiological"]["table"]["path"],
        "bundled:us-49cfr173-a2"
    );
    assert_eq!(
        doc["radiological"]["table"]["sha256"],
        radiological::bundled_sha256("us-49cfr173-a2").unwrap()
    );
    assert_eq!(doc["radiological"]["responses"], json!([]));
    assert_eq!(doc["radiological"]["require_complete"], json!(false));
    select_custom(&mut doc);
    assert_eq!(
        doc["radiological"]["table"],
        json!({"path": "", "sha256": ""})
    );
}

#[test]
fn uranium_lung_class_has_no_default_and_is_an_explicit_choice() {
    let info = table_info("us-49cfr173-a2").expect("bundled table");
    assert!(has_lung_classes(&info));
    let mut doc = decoded();
    set_regulatory(&mut doc, true);
    select_bundled(&mut doc, "us-49cfr173-a2");
    assert_eq!(chosen_lung(&doc), None);
    assert_eq!(
        regulatory_needs(&doc, Some(&info), false).as_deref(),
        Some("uranium lung class")
    );
    choose_lung(&mut doc, &info, Some("medium"));
    assert_eq!(doc["radiological"]["responses"], json!(["a2-u-medium"]));
    assert_eq!(chosen_lung(&doc), Some("medium"));
    assert_eq!(regulatory_needs(&doc, Some(&info), false), None);
    assert!(Spec::from_json(&doc.to_string()).is_ok());
    choose_lung(&mut doc, &info, Some("slow"));
    assert_eq!(doc["radiological"]["responses"], json!(["a2-u-slow"]));
    choose_lung(&mut doc, &info, None);
    assert_eq!(doc["radiological"]["responses"], json!([]));
}

#[test]
fn every_bundled_table_shows_its_scope_and_source() {
    for name in radiological::bundled_table_names() {
        let info = table_info(name).unwrap_or_else(|e| panic!("{name}: {e}"));
        for label in ["Jurisdiction", "Scope", "Citation"] {
            assert!(
                info.source
                    .iter()
                    .any(|(l, text)| *l == label && !text.is_empty()),
                "{name} lacks {label}"
            );
        }
        assert!(!info.responses.is_empty(), "{name}");
        let transport = name.starts_with("us-");
        assert_eq!(has_lung_classes(&info), transport, "{name}");
    }
    assert!(table_info("no-such-table").is_err());
}

#[test]
fn nuclide_entries_must_be_canonical_nuclides() {
    assert_eq!(canonical_nuclide("Cl36").unwrap(), "Cl36");
    assert_eq!(canonical_nuclide("K42").unwrap(), "K42");
    assert!(canonical_nuclide("Fe").is_err());
    assert!(canonical_nuclide("cl36").is_err());
    assert!(canonical_nuclide("").is_err());
}

#[test]
fn path_helpers_create_read_and_remove_nested_fields() {
    let mut doc = json!({"a": null});
    assert!(get(&doc, "a.b.c").is_null());
    set(&mut doc, "a.b.c", json!(3));
    assert_eq!(doc, json!({"a": {"b": {"c": 3}}}));
    assert_eq!(f64_at(&doc, "a.b.c", 0.), 3.);
    remove(&mut doc, "a.b.c");
    assert_eq!(doc, json!({"a": {"b": {}}}));
    remove(&mut doc, "missing.key");
    remove(&mut doc, "a");
    assert_eq!(doc, json!({}));
}

#[test]
fn pinning_writes_path_and_hash_together() {
    let mut doc = decoded();
    apply_pin(
        &mut doc,
        "photon.response",
        &Pinned {
            path: "response.json".into(),
            sha256: "ab".repeat(32),
        },
    );
    assert_eq!(doc["photon"]["response"]["path"], "response.json");
    assert_eq!(doc["photon"]["response"]["sha256"], "ab".repeat(32));
    assert!(Spec::from_json(&doc.to_string()).is_ok());
}

#[test]
fn the_conflict_text_is_the_solvers_own_message() {
    let mut doc = decoded();
    doc["photon"]["point_source"] = json!({"distance_m": 1.0});
    set_output(&mut doc, "photons", false);
    let mut state = OutputsState::default();
    state.refresh(&doc);
    let message = state.problem.clone().expect("conflict");
    assert_eq!(message, Spec::from_json(&doc.to_string()).unwrap_err());
    assert!(mentions(&state.problem, &["photon"]));
    set_output(&mut doc, "photons", true);
    state.refresh(&doc);
    assert_eq!(state.problem, None);
}

#[test]
fn rendering_every_card_in_both_themes_leaves_the_document_alone() {
    for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
        let ctx = egui::Context::default();
        ctx.set_theme(theme);
        ctx.memory_mut(|m| m.set_everything_is_visible(true));
        for all_on in [false, true] {
            let mut doc = decoded();
            if all_on {
                set_summary(&mut doc, true);
                set_point_source(&mut doc, true);
                set_bremsstrahlung(&mut doc, true);
                set_routes(&mut doc, true);
                set_regulatory(&mut doc, true);
                select_bundled(&mut doc, "us-49cfr173-a2");
                set_geometry(&mut doc, true);
                set_uncertainty(&mut doc, true);
            }
            let before = doc.clone();
            let mut state = OutputsState::default();
            let mut marks = Marks::default();
            let mut picker = NoPicker;
            let mut action = OutputsAction::None;
            let mut output = ctx.run_ui(Default::default(), |ui| {
                action = show(ui, &mut doc, &mut state, &mut picker, &mut marks);
            });
            output.textures_delta.clear();
            assert_eq!(doc, before, "rendering must not edit the problem");
            assert_eq!(action, OutputsAction::None);
            assert!(marks.0.iter().any(|(anchor, _)| *anchor == "outputs"));
        }
    }
}
