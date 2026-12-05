use super::{Spec, Step, WALL_CURRENT_PER_MW_M2};
use serde_json::{json, Value};

fn library_spec() -> Value {
    json!({
        "spec": "actinv-spec-1",
        "library": {"path": "activation.npz"},
        "decay": {"primary": "decay.endf"},
        "material": {"basis": "wt_percent", "composition": {"FE": 100.0}},
        "spectrum": {
            "structure": "custom",
            "boundaries_eV": [1.0, 2.0],
            "flux_per_group": [1.0],
            "total": 1.0e14,
        },
        "schedule": [{"dt": "1 s", "flux": 1.0}],
    })
}

fn rebin_spec(convention: &str) -> Value {
    let mut value = library_spec();
    value["spectrum"] = json!({
        "structure": "fispact-709",
        "boundaries_eV": [1.0, 10.0, 100.0, 1000.0],
        "flux_per_group": [1.0, 2.0, 3.0],
        "rebin": {"convention": convention},
    });
    value
}

fn decay_only_spec() -> Value {
    json!({
        "spec": "actinv-spec-1",
        "decay": {"primary": "decay.endf"},
        "material": {"basis": "wt_percent", "composition": {"FE": 100.0}},
        "schedule": [{"dt": "1 d", "flux": 0.0}],
    })
}

pub(super) fn error_of(value: &Value) -> String {
    match Spec::from_json(&value.to_string()) {
        Err(error) => error,
        Ok(_) => panic!("spec unexpectedly validated: {value}"),
    }
}

#[test]
fn rebin_conserves_total_flux_under_both_conventions() {
    let mut distributions = Vec::new();
    for (convention, cnvtype) in [("equal_lethargy", 0), ("equal_energy", 1)] {
        let spec = Spec::from_json(&rebin_spec(convention).to_string()).unwrap();
        let physical = spec.physical_inputs().unwrap();
        let flux = physical.flux.values().to_vec();
        assert_eq!(flux.len(), 709, "{convention}");
        let total: f64 = flux.iter().sum();
        assert!((total - 6.0).abs() <= 1e-12 * 6.0, "{convention}: {total}");
        let record = &physical.spectrum_conversions[0];
        assert_eq!(record["convention"], convention);
        assert_eq!(record["cnvtype"], cnvtype);
        assert_eq!(record["destination_groups"], 709);
        assert!(record["flux_conservation_residual"].as_f64().unwrap() <= 1e-12);
        assert!((record["destination_total"].as_f64().unwrap() - 6.0).abs() <= 1e-12 * 6.0);
        distributions.push(flux);
    }
    // the two conventions split a source group differently
    assert_ne!(distributions[0], distributions[1]);
}

#[test]
fn rebin_default_convention_is_equal_lethargy_and_limgrp_is_recorded() {
    let mut value = rebin_spec("equal_lethargy");
    value["spectrum"]["rebin"] = json!({"emin_eV": 5.0, "emax_eV": 500.0});
    let spec = Spec::from_json(&value.to_string()).unwrap();
    assert_eq!(
        spec.spectrum.rebin.as_ref().unwrap().convention,
        "equal_lethargy"
    );
    let physical = spec.physical_inputs().unwrap();
    let record = &physical.spectrum_conversions[0];
    assert_eq!(record["emin_eV"], 5.0);
    assert_eq!(record["emax_eV"], 500.0);
    let total: f64 = physical.flux.values().iter().sum();
    assert!((total - 6.0).abs() <= 1e-12 * 6.0, "{total}");
}

#[test]
fn plain_spectrum_has_no_conversion_record() {
    let spec = Spec::from_json(&library_spec().to_string()).unwrap();
    let physical = spec.physical_inputs().unwrap();
    assert!(physical.spectrum_conversions.is_empty());
    assert!(physical.wall_conversions.is_empty());
}

#[test]
fn rebin_structural_errors() {
    let mut value = rebin_spec("equal_lethargy");
    value["spectrum"]["structure"] = json!("custom");
    assert!(error_of(&value).contains("must name one"));

    let mut value = rebin_spec("equal_lethargy");
    value["spectrum"]["relative_error"] = json!([0.1, 0.1, 0.1]);
    assert!(error_of(&value).contains("relative_error cannot accompany"));

    let mut value = rebin_spec("equal_lethargy");
    value["spectrum"]["boundaries_eV"] = json!([1.0, 100.0, 10.0, 1000.0]);
    assert!(error_of(&value).contains("strictly ascending"));

    let mut value = rebin_spec("equal_lethargy");
    value["spectrum"]["rebin"] = json!({"emin_eV": 100.0, "emax_eV": 10.0});
    assert!(error_of(&value).contains("emin_eV must be below emax_eV"));

    let value = rebin_spec("equal_width");
    assert!(error_of(&value).contains("unknown spectrum.rebin.convention"));
}

#[test]
fn wall_loading_uses_the_manual_current_equivalence_without_a_reference() {
    assert_eq!(WALL_CURRENT_PER_MW_M2, 4.44e13);
    let mut value = library_spec();
    value["schedule"] = json!([
        {"dt": "1 s", "wall_loading_MW_m2": 2.0},
        {"dt": "1 s", "flux": 0.5},
    ]);
    let spec = Spec::from_json(&value.to_string()).unwrap();
    let physical = spec.physical_inputs().unwrap();
    // the spectrum total is 1e14 n cm^-2 s^-1, so 2 MW m^-2 is a multiplier of 0.888
    let multiplier = physical.schedule[0].multiplier().get();
    assert!((multiplier - 2.0 * 4.44e13 / 1.0e14).abs() <= 1e-15);
    assert_eq!(physical.schedule[1].multiplier().get(), 0.5);
    assert_eq!(physical.wall_conversions.len(), 1);
    let record = &physical.wall_conversions[0];
    assert_eq!(record["step"], 1);
    assert_eq!(record["basis"], "14_MeV_current_equivalence");
    assert_eq!(record["current_per_MW_m2_cm2_s"], 4.44e13);
    let step_flux = record["step_total_flux_cm2_s"].as_f64().unwrap();
    assert!((step_flux - 8.88e13).abs() <= 1e-9 * 8.88e13, "{step_flux}");
}

#[test]
fn wall_loading_scales_against_the_spectrum_reference_when_declared() {
    let mut value = library_spec();
    value["spectrum"]["total"] = json!(1.8e15);
    value["spectrum"]["wall_loading_MW_m2"] = json!(4.15);
    value["schedule"] = json!([{"dt": "1 s", "wall_loading_MW_m2": 2.0}]);
    let spec = Spec::from_json(&value.to_string()).unwrap();
    let physical = spec.physical_inputs().unwrap();
    let multiplier = physical.schedule[0].multiplier().get();
    assert!((multiplier - 2.0 / 4.15).abs() <= 1e-15);
    let record = &physical.wall_conversions[0];
    assert_eq!(record["basis"], "spectrum_reference_wall_loading");
    assert_eq!(record["reference_wall_loading_MW_m2"], 4.15);
    assert!(record["current_per_MW_m2_cm2_s"].is_null());
    let step_flux = record["step_total_flux_cm2_s"].as_f64().unwrap();
    assert!((step_flux - 2.0 / 4.15 * 1.8e15).abs() <= 1e-9 * step_flux);
}

#[test]
fn a_step_declares_exactly_one_of_flux_and_wall_loading() {
    let mut value = library_spec();
    value["schedule"] = json!([{"dt": "1 s", "flux": 1.0, "wall_loading_MW_m2": 2.0}]);
    assert!(error_of(&value).contains("both flux and wall_loading_MW_m2"));

    let mut value = library_spec();
    value["schedule"] = json!([{"dt": "1 s"}]);
    assert!(error_of(&value).contains("needs one of flux and wall_loading_MW_m2"));

    // a hand-built step with both set is also refused by validate()
    let mut spec = Spec::from_json(&library_spec().to_string()).unwrap();
    spec.schedule[0].wall_loading_MW_m2 = Some(2.0);
    assert!(spec
        .validate()
        .unwrap_err()
        .contains("both flux and wall_loading_MW_m2"));

    let mut value = library_spec();
    value["schedule"] = json!([{"dt": "1 s", "wall_loading_MW_m2": -1.0}]);
    assert!(error_of(&value).contains("wall_loading_MW_m2 must be finite and nonnegative"));
}

#[test]
fn step_serialisation_adds_nothing_unless_a_new_field_is_used() {
    let spec = Spec::from_json(&library_spec().to_string()).unwrap();
    let plain = serde_json::to_value(&spec.schedule[0]).unwrap();
    let keys: Vec<&str> = plain
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, ["dt", "feed", "flux", "removal", "spectrum"]);

    let mut value = library_spec();
    value["schedule"] = json!([{"dt": "1 s", "wall_loading_MW_m2": 2.0}]);
    let spec = Spec::from_json(&value.to_string()).unwrap();
    let wall = serde_json::to_value(&spec.schedule[0]).unwrap();
    assert!(wall.get("flux").is_none());
    assert_eq!(wall["wall_loading_MW_m2"], 2.0);
    // the written form reads back to the same step
    let again: Step = serde_json::from_value(wall).unwrap();
    assert_eq!(again.wall_loading_MW_m2, Some(2.0));
}

#[test]
fn partition_keeps_the_stated_fraction_and_validates_its_range() {
    let mut value = library_spec();
    value["schedule"] = json!([
        {"dt": "1 s", "flux": 1.0},
        {"dt": "1 s", "flux": 0.0, "partition": {"Fe": 0.01, "Ar": 0.0}},
    ]);
    let spec = Spec::from_json(&value.to_string()).unwrap();
    let physical = spec.physical_inputs().unwrap();
    assert!(physical.schedule[0].partition.is_empty());
    let mut kept = physical.schedule[1].partition.clone();
    kept.sort_by_key(|(z, _)| *z);
    assert_eq!(kept, vec![(18, 0.0), (26, 0.01)]);

    for bad in [1.5, -0.1] {
        let mut value = library_spec();
        value["schedule"] = json!([{"dt": "1 s", "flux": 0.0, "partition": {"Fe": bad}}]);
        assert!(error_of(&value).contains("must lie in [0, 1]"), "{bad}");
    }
    let mut value = library_spec();
    value["schedule"] = json!([{"dt": "1 s", "flux": 0.0, "partition": {"Fe56": 0.5}}]);
    assert!(error_of(&value).contains("must name an element"));

    let mut value = library_spec();
    value["options"] = json!({"mode": "trace"});
    value["schedule"] = json!([{"dt": "1 s", "flux": 0.0, "partition": {"Fe": 0.5}}]);
    assert!(error_of(&value).contains("not supported with options.mode 'trace'"));
}

#[test]
fn decay_only_spec_omits_library_and_spectrum() {
    let spec = Spec::from_json(&decay_only_spec().to_string()).unwrap();
    assert!(spec.library.path.is_empty());
    assert!(!spec.schedule[0].irradiates());
    // the placeholder spectrum is a valid zero-flux input
    let physical = spec.physical_inputs().unwrap();
    assert_eq!(physical.flux.values(), [0.0]);
}

#[test]
fn decay_only_spec_rejects_anything_that_needs_an_activation_library() {
    let mut value = decay_only_spec();
    value["schedule"] = json!([{"dt": "1 d", "flux": 1.0}]);
    assert!(error_of(&value).contains("decay-only run"));

    let mut value = decay_only_spec();
    value["schedule"] = json!([{"dt": "1 d", "wall_loading_MW_m2": 1.0}]);
    assert!(error_of(&value).contains("decay-only run"));

    let mut value = decay_only_spec();
    value["library"] = json!({"path": "", "sha256": "0".repeat(64)});
    assert!(error_of(&value).contains("without a library.path"));

    let mut value = decay_only_spec();
    value["self_shielding"] = json!({"table": {"path": "table.json", "sha256": "0".repeat(64)}});
    assert!(error_of(&value).starts_with("self_shielding is not available"));

    let mut value = decay_only_spec();
    value["options"] = json!({"rate_scale": {"0": 1.1}});
    assert!(error_of(&value).contains("rate_scale"));

    let mut value = decay_only_spec();
    value["overrides"] =
        json!([{"nuclide": "Fe56", "kind": "cross_section", "mt": 102, "value": 1.0}]);
    assert!(error_of(&value).contains("override kind 'cross_section' is not available"));

    // a half-life override is a decay datum and stays allowed
    let mut value = decay_only_spec();
    value["overrides"] =
        json!([{"nuclide": "Co60", "kind": "half_life", "value": 5.0, "units": "y"}]);
    Spec::from_json(&value.to_string()).unwrap();
}

#[test]
fn library_runs_still_need_the_library_path() {
    let mut value = library_spec();
    value["library"] = json!({"path": ""});
    assert!(error_of(&value).contains("decay-only run"));
}

#[test]
fn override_validation_errors() {
    let cases = [
        (
            json!({"nuclide": "Fe56", "kind": "cross_section", "value": 1.0}),
            "mt is required",
        ),
        (
            json!({"nuclide": "Co60", "kind": "half_life", "mt": 102, "value": 1.0}),
            "mt applies to cross-section overrides only",
        ),
        (
            json!({"nuclide": "Fe56", "kind": "cross_section", "mt": 102, "value": -1.0}),
            "nonnegative barns",
        ),
        (
            json!({"nuclide": "Fe56", "kind": "cross_section_scale", "mt": 102, "value": 0.0}),
            "positive multiplier",
        ),
        (
            json!({"nuclide": "Fe56", "kind": "cross_section", "mt": 102, "value": 1.0,
                       "units": "s"}),
            "units apply to half_life only",
        ),
        (
            json!({"nuclide": "Co60", "kind": "half_life", "value": 1.0, "units": "fortnight"}),
            "unknown time unit",
        ),
        (
            json!({"nuclide": "Fe56", "kind": "resonance", "mt": 102, "value": 1.0}),
            "unknown override kind",
        ),
        (
            json!({"nuclide": "Fe56", "kind": "cross_section_uncertainty", "mt": 102,
                       "value": 0.1}),
            "needs an uncertainty section",
        ),
    ];
    for (item, expected) in cases {
        let mut value = library_spec();
        value["overrides"] = json!([item]);
        let error = error_of(&value);
        assert!(error.contains(expected), "{expected}: {error}");
    }

    let mut value = library_spec();
    value["overrides"] = json!([
        {"nuclide": "Fe56", "kind": "cross_section", "mt": 102, "value": 1.0},
        {"nuclide": "Fe56", "kind": "cross_section_scale", "mt": 102, "value": 2.0},
    ]);
    assert!(error_of(&value).contains("name the same reaction"));

    let mut value = library_spec();
    let item = json!({"nuclide": "Co60", "kind": "half_life", "value": 1.0});
    value["overrides"] = json!([item, item]);
    assert!(error_of(&value).contains("duplicate override"));

    let mut value = library_spec();
    value["overrides"] = json!([
        {"nuclide": "Fe56", "kind": "cross_section", "mt": 102, "value": 1.0},
        {"nuclide": "Co60", "kind": "half_life", "value": 5.0, "units": "y"},
        {"nuclide": "Fe56", "kind": "cross_section_scale", "mt": 16, "value": 0.5},
    ]);
    let spec = Spec::from_json(&value.to_string()).unwrap();
    assert_eq!(spec.overrides.len(), 3);
    assert_eq!(
        spec.overrides[1].half_life_seconds().unwrap(),
        5.0 * super::parse_duration("1 y").unwrap()
    );
}
