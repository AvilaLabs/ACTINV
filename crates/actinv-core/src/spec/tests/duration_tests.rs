use super::{parse_duration, Projectile, Spec};

fn minimal_spec() -> serde_json::Value {
    serde_json::json!({
        "spec": "actinv-spec-1",
        "library": {"path": "activation.npz"},
        "decay": {"primary": "decay.endf"},
        "material": {
            "basis": "wt_percent",
            "composition": {"FE": 100.0},
        },
        "spectrum": {
            "structure": "custom",
            "boundaries_eV": [1.0, 2.0],
            "flux_per_group": [1.0],
        },
        "schedule": [{"dt": "1 s", "flux": 1.0}],
    })
}

#[test]
fn scientific_notation_is_not_a_unit_suffix() {
    assert_eq!(parse_duration("1e-8 s").unwrap(), 1e-8);
    assert_eq!(
        parse_duration("2.5E+3ms").unwrap_err(),
        "unknown time unit 'ms' in '2.5E+3ms'; use s, min, h, d or y (for example '30 d')"
    );
    assert_eq!(parse_duration("3e2").unwrap(), 300.0);
}

#[test]
fn equivalent_duration_spellings_share_the_physical_boundary() {
    let spellings = ["300 s", "300s", "5 min", "5min", "0.08333333333333333 h"];
    for spelling in spellings {
        let seconds = parse_duration(spelling).unwrap();
        assert!((seconds - 300.0).abs() <= f64::EPSILON * 300.0);
    }

    let mut value = minimal_spec();
    for invalid in ["-1 s", "nan s", "inf s", "1 fortnight"] {
        value["schedule"][0]["dt"] = serde_json::Value::String(invalid.into());
        assert!(Spec::from_json(&value.to_string()).is_err(), "{invalid}");
    }
}

#[test]
fn contradictory_or_unbounded_inputs_fail_validation() {
    // A positive total with no shape used to be dropped silently (pure-decay run).
    let mut value = minimal_spec();
    value["spectrum"]["flux_per_group"] = serde_json::json!([0.0]);
    value["spectrum"]["total"] = serde_json::json!(1.0e10);
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("no shape to scale"));
    // Duration parsing is quadratic in length; a long string is refused up front.
    let mut value = minimal_spec();
    value["schedule"][0]["dt"] = serde_json::json!("x".repeat(100_000));
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("longer than 64"));
    // Self-shielding is neutron-only at validation, not only at prepare time.
    let mut value = minimal_spec();
    value["projectile"] = serde_json::json!("proton");
    value["options"] = serde_json::json!({"temperature_K": 0.0});
    value["self_shielding"] = serde_json::json!({
        "table": {"path": "shield.json", "sha256": "0".repeat(64)},
        "dilution": "composition"
    });
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("neutron-only"));
}

#[test]
fn misspelt_composition_element_fails_validation() {
    let mut value = minimal_spec();
    value["material"]["composition"] = serde_json::json!({"Fe": 99.0, "Coo": 1.0});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("unknown element symbol"));
    value["material"]["composition"] = serde_json::json!({"Fe": 99.0, "Tc": 1.0});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("no natural isotopic abundance"));
}

#[test]
fn omitted_projectile_is_backward_compatible_neutron() {
    let spec = Spec::from_json(&minimal_spec().to_string()).unwrap();
    assert_eq!(spec.projectile, Projectile::Neutron);
    assert_eq!(spec.options.temperature_K, 293.6);
}

#[test]
fn gas_false_is_absent_from_the_serialized_options_others_default_present() {
    // G3: options.gas must vanish from the spec echo/fingerprint when false, exactly like
    // pre-P92 output, and appear only when explicitly turned on.
    let spec = Spec::from_json(&minimal_spec().to_string()).unwrap();
    assert!(!spec.options.gas);
    let echoed = serde_json::to_value(&spec.options).unwrap();
    assert!(echoed.get("gas").is_none(), "{echoed}");

    let mut value = minimal_spec();
    value["options"] = serde_json::json!({"gas": true});
    let spec = Spec::from_json(&value.to_string()).unwrap();
    assert!(spec.options.gas);
    let echoed = serde_json::to_value(&spec.options).unwrap();
    assert_eq!(echoed["gas"], serde_json::json!(true));
}

#[test]
fn gas_is_refused_with_uncertainty_and_with_non_neutron_projectiles() {
    let mut value = minimal_spec();
    value["options"] = serde_json::json!({"gas": true});
    value["uncertainty"] = serde_json::json!({
        "covariance": {"path": "cov.npz", "sha256": "0".repeat(64)},
    });
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("options.gas cannot be combined with uncertainty"));

    let mut value = minimal_spec();
    value["projectile"] = serde_json::json!("proton");
    value["options"] = serde_json::json!({"gas": true, "temperature_K": 0.0});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("options.gas is supported only for neutron activation"));

    // gas alone (neutron, no uncertainty) is a valid spec.
    let mut value = minimal_spec();
    value["options"] = serde_json::json!({"gas": true});
    assert!(Spec::from_json(&value.to_string()).is_ok());
}

#[test]
fn spontaneous_fission_and_fission_count_options_are_opt_in_and_validated() {
    // Absent options vanish from the echoed spec, so default output is unchanged.
    let spec = Spec::from_json(&minimal_spec().to_string()).unwrap();
    let echoed = serde_json::to_value(&spec).unwrap();
    assert!(echoed["fission_yields"].get("spontaneous").is_none());
    assert!(echoed["options"].get("fission").is_none());

    let mut value = minimal_spec();
    value["options"] = serde_json::json!({"fission": {}});
    let spec = Spec::from_json(&value.to_string()).unwrap();
    assert_eq!(
        spec.options
            .fission
            .as_ref()
            .unwrap()
            .energy_per_fission_MeV,
        200.0
    );
    value["options"] = serde_json::json!({"fission": {"energy_per_fission_MeV": 0.0}});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("energy_per_fission_MeV"));

    let mut value = minimal_spec();
    value["fission_yields"] = serde_json::json!({"spontaneous": {}});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("declares no files"));
    value["fission_yields"] = serde_json::json!({"spontaneous": {
        "files": [{"path": "sfy.endf", "sha256": "0".repeat(64)}],
        "nubar_table": {"path": "nubar.json", "sha256": "short"},
    }});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("nubar_table requires a path"));
    value["fission_yields"] = serde_json::json!({"spontaneous": {
        "files": [
            {"path": "sfy.endf", "sha256": "0".repeat(64)},
            {"path": "sfy.endf", "sha256": "1".repeat(64)},
        ],
    }});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("duplicate fission_yields.spontaneous file path"));
    value["fission_yields"] = serde_json::json!({"spontaneous": {
        "files": [{"path": "sfy.endf", "sha256": "0".repeat(64)}],
        "nubar_endf": {"path": "decay.endf", "sha256": "1".repeat(64)},
        "nubar_table": {"path": "nubar.json", "sha256": "2".repeat(64)},
    }});
    let spec = Spec::from_json(&value.to_string()).unwrap();
    let echoed = serde_json::to_value(&spec).unwrap();
    assert_eq!(
        echoed["fission_yields"]["spontaneous"]["nubar_table"]["path"],
        "nubar.json"
    );
}

#[test]
fn fission_yield_selection_options_are_opt_in_and_validated() {
    // absent: nothing new in the echoed spec
    let spec = Spec::from_json(&minimal_spec().to_string()).unwrap();
    let echoed = serde_json::to_value(&spec).unwrap();
    assert!(echoed["fission_yields"].get("yields").is_none());
    assert!(echoed["fission_yields"].get("parents").is_none());

    let files = serde_json::json!([{"path": "u235.endf", "sha256": "0".repeat(64)}]);
    let with = |extra: serde_json::Value| {
        let mut value = minimal_spec();
        let mut block = serde_json::json!({"files": files});
        for (key, item) in extra.as_object().unwrap() {
            block[key] = item.clone();
        }
        value["fission_yields"] = block;
        Spec::from_json(&value.to_string())
    };
    let spec = with(serde_json::json!({
        "energy": "rate_weighted",
        "yields": "cumulative",
        "parents": {"exclude": ["U238"]},
    }))
    .unwrap();
    assert_eq!(
        spec.fission_yields.yield_kind(),
        actinv_data::fission::YieldKind::Cumulative
    );
    assert!(spec.fission_yields.selects((92_235, 0)));
    assert!(!spec.fission_yields.selects((92_238, 0)));
    let echoed = serde_json::to_value(&spec).unwrap();
    assert_eq!(echoed["fission_yields"]["yields"], "cumulative");
    let spec = with(serde_json::json!({"parents": {"include": ["U235", "Am242m1"]}})).unwrap();
    assert!(spec.fission_yields.selects((92_235, 0)));
    assert!(spec.fission_yields.selects((95_242, 1)));
    assert!(!spec.fission_yields.selects((92_238, 0)));

    for (extra, expected) in [
        (
            serde_json::json!({"parents": {"include": ["U235"], "exclude": ["U238"]}}),
            "include or exclude, not both",
        ),
        (
            serde_json::json!({"parents": {}}),
            "needs include or exclude",
        ),
        (
            serde_json::json!({"parents": {"include": []}}),
            "must not be empty",
        ),
        (
            serde_json::json!({"parents": {"include": ["Uranium"]}}),
            "fission_yields.parents.include",
        ),
        (
            serde_json::json!({"yields": "total"}),
            "unknown fission_yields.yields",
        ),
        (
            serde_json::json!({"energy": "rate_weighted", "fixed_energy_eV": 1.0}),
            "forbidden with rate_weighted",
        ),
    ] {
        let message = with(extra).unwrap_err();
        assert!(message.contains(expected), "{message}");
    }
    // selection without a yield file is the default-settings refusal
    let mut value = minimal_spec();
    value["fission_yields"] = serde_json::json!({"yields": "cumulative"});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("empty fission_yields.files"));
}

#[test]
fn charged_projectiles_require_zero_kelvin_and_no_fission_yields() {
    let mut value = minimal_spec();
    value["projectile"] = serde_json::json!("proton");
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("temperature_K: 0"));

    value["options"] = serde_json::json!({"temperature_K": 0.0});
    assert_eq!(
        Spec::from_json(&value.to_string()).unwrap().projectile,
        Projectile::Proton
    );

    value["fission_yields"] = serde_json::json!({
        "files": [{"path": "yield.endf", "sha256": "0".repeat(64)}],
    });
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("not supported for proton"));
}

#[test]
fn gamma_spec_requires_zero_kelvin_and_no_fission_yields() {
    let mut value = minimal_spec();
    value["projectile"] = serde_json::json!("gamma");
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("temperature_K: 0"));

    value["options"] = serde_json::json!({"temperature_K": 0.0});
    assert_eq!(
        Spec::from_json(&value.to_string()).unwrap().projectile,
        Projectile::Gamma
    );

    value["fission_yields"] = serde_json::json!({
        "files": [{"path": "yield.endf", "sha256": "0".repeat(64)}],
    });
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("not supported for gamma"));
}

#[test]
fn feed_and_removal_are_optional_and_validated() {
    let spec = Spec::from_json(&minimal_spec().to_string()).unwrap();
    assert!(spec.schedule[0].feed.is_none() && spec.schedule[0].removal.is_none());

    let mut value = minimal_spec();
    value["schedule"][0]["feed"] = serde_json::json!({"Co60": 1e10, "Ta180m": 2.0});
    value["schedule"][0]["removal"] = serde_json::json!({"Co60": 1e-9, "Ni": 1e-8});
    let spec = Spec::from_json(&value.to_string()).unwrap();
    let feed = spec.schedule[0].feed.as_ref().unwrap();
    assert_eq!(feed.len(), 2);
    assert!(spec.schedule[0]
        .removal
        .as_ref()
        .unwrap()
        .contains_key("Ni"));
}

#[test]
fn feed_requires_explicit_nuclides() {
    let mut value = minimal_spec();
    value["schedule"][0]["feed"] = serde_json::json!({"Fe": 1.0});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("must name an explicit nuclide"));
    value["schedule"][0]["feed"] = serde_json::json!({"Xx99": 1.0});
    assert!(Spec::from_json(&value.to_string()).is_err());
    value["schedule"][0]["feed"] = serde_json::json!({"Co60": -1.0});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("finite and nonnegative"));
    value["schedule"][0]["feed"] = serde_json::json!({"Co60": null});
    assert!(Spec::from_json(&value.to_string()).is_err());
}

#[test]
fn per_step_spectrum_parses_and_validates() {
    // accepted when structure and group count match the base spectrum
    let mut value = minimal_spec();
    value["schedule"][0]["spectrum"] = serde_json::json!({
        "structure": "custom",
        "boundaries_eV": [1.0, 2.0],
        "flux_per_group": [2.0],
    });
    let spec = Spec::from_json(&value.to_string()).unwrap();
    let physical = spec.physical_inputs().unwrap();
    assert_eq!(
        physical.schedule[0]
            .spectrum_flux
            .as_ref()
            .unwrap()
            .values(),
        &[2.0]
    );
}

#[test]
fn per_step_spectrum_requires_matching_structure_and_groups() {
    // structure mismatch is rejected
    let mut value = minimal_spec();
    value["schedule"][0]["spectrum"] = serde_json::json!({
        "structure": "fispact-709",
        "flux_per_group": [1.0],
    });
    assert!(Spec::from_json(&value.to_string())
        .and_then(|s| s.physical_inputs())
        .unwrap_err()
        .contains("must match the base spectrum"));

    // group-count mismatch is rejected
    let mut value = minimal_spec();
    value["schedule"][0]["spectrum"] = serde_json::json!({
        "structure": "custom",
        "boundaries_eV": [1.0, 2.0, 3.0],
        "flux_per_group": [1.0, 1.0],
    });
    assert!(Spec::from_json(&value.to_string())
        .and_then(|s| s.physical_inputs())
        .unwrap_err()
        .contains("base spectrum declares 1"));
}

#[test]
fn per_step_spectrum_accepts_uncertainty() {
    // The joint MF=33 collapse covers (spectrum, row) parameters, so a
    // per-step spectrum combined with uncertainty is a valid spec.
    let mut value = minimal_spec();
    value["schedule"][0]["spectrum"] = serde_json::json!({
        "structure": "custom",
        "boundaries_eV": [1.0, 2.0],
        "flux_per_group": [1.0],
    });
    value["uncertainty"] = serde_json::json!({
        "covariance": {"path": "cov.npz", "sha256": "0".repeat(64)},
    });
    assert!(Spec::from_json(&value.to_string()).is_ok());
}

#[test]
fn removal_rates_are_finite_and_nonnegative() {
    let mut value = minimal_spec();
    value["schedule"][0]["removal"] = serde_json::json!({"Co60": -1e-9});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("finite and nonnegative"));
    value["schedule"][0]["removal"] = serde_json::json!({"Co60": "1e-9"});
    assert!(Spec::from_json(&value.to_string()).is_err());
}

#[test]
fn self_shielding_dilution_modes_are_validated() {
    let table = || serde_json::json!({"path": "t.json", "sha256": "0".repeat(64)});
    let mut value = minimal_spec();
    value["self_shielding"] = serde_json::json!({"table": table(), "dilution": "fixed"});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("positive finite sigma0_b"));

    value["self_shielding"]["sigma0_b"] = serde_json::json!(-0.5);
    assert!(Spec::from_json(&value.to_string()).is_err());

    value["self_shielding"]["sigma0_b"] = serde_json::json!(0.1);
    assert!(Spec::from_json(&value.to_string()).is_ok());

    value["self_shielding"]["dilution"] = serde_json::json!("composition");
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("sigma0_b: null"));

    value["self_shielding"]["sigma0_b"] = serde_json::Value::Null;
    let spec = Spec::from_json(&value.to_string()).unwrap();
    assert_eq!(spec.self_shielding.unwrap().dilution, "composition");

    value["self_shielding"]["dilution"] = serde_json::json!("bogus");
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("unknown self_shielding.dilution"));
}

#[test]
fn self_shielding_defaults_serialize_without_the_new_sections() {
    let table = serde_json::json!({"path": "t.json", "sha256": "0".repeat(64)});
    let mut value = minimal_spec();
    value["self_shielding"] = serde_json::json!({"table": table.clone()});
    let spec = Spec::from_json(&value.to_string()).unwrap();
    // The serialized form (and so the spec fingerprint) carries no
    // geometry or dilution_overrides key.
    assert_eq!(
        serde_json::to_value(&spec.self_shielding).unwrap(),
        serde_json::json!({"table": table, "dilution": "composition", "sigma0_b": null})
    );
}

#[test]
fn self_shielding_geometry_is_validated() {
    let geometry = || {
        serde_json::json!({
            "shape": "foil",
            "length_cm": 0.01,
            "density_g_cm3": 19.3,
            "resonance_files": [{"path": "w184.endf", "sha256": "0".repeat(64)}],
        })
    };
    let spec_with = |section: serde_json::Value| {
        let mut value = minimal_spec();
        value["self_shielding"] = section;
        Spec::from_json(&value.to_string())
    };
    let with_geometry = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut geometry = geometry();
        edit(&mut geometry);
        spec_with(serde_json::json!({ "geometry": geometry }))
    };
    let spec = with_geometry(&|_| {}).unwrap();
    let section = serde_json::to_value(&spec.self_shielding).unwrap();
    assert!(section.get("table").is_none());
    assert_eq!(section["geometry"]["reactions"], "all");

    for (edit, want) in [
        (
            serde_json::json!({"length_cm": 0.0}),
            "length_cm must be a positive finite",
        ),
        (
            serde_json::json!({"length_cm": -1.0}),
            "length_cm must be a positive finite",
        ),
        (
            serde_json::json!({"shape": "cylinder"}),
            "requires height_cm",
        ),
        (
            serde_json::json!({"shape": "cylinder", "height_cm": 0.0}),
            "height_cm must be a positive finite",
        ),
        (
            serde_json::json!({"height_cm": 1.0}),
            "applies only to a cylinder",
        ),
        (
            serde_json::json!({"shape": "slab"}),
            "unknown self_shielding.geometry.shape",
        ),
        (
            serde_json::json!({"density_g_cm3": 0.0}),
            "density_g_cm3 must be a positive finite",
        ),
        (
            serde_json::json!({"resonance_files": []}),
            "needs resonance data",
        ),
        (
            serde_json::json!({"reactions": "elastic"}),
            "unknown self_shielding.geometry.reactions",
        ),
        (serde_json::json!({"choose": []}), "at least one"),
        (serde_json::json!({"choose": ["Qq9"]}), "choose"),
    ] {
        let error = with_geometry(&|geometry| {
            for (key, value) in edit.as_object().unwrap() {
                geometry[key.as_str()] = value.clone();
            }
        })
        .unwrap_err();
        assert!(error.contains(want), "{edit}: {error}");
    }
    // A valid cylinder, restricted to capture and a chosen element.
    let spec = with_geometry(&|geometry| {
        geometry["shape"] = serde_json::json!("cylinder");
        geometry["height_cm"] = serde_json::json!(2.0);
        geometry["reactions"] = serde_json::json!("capture");
        geometry["choose"] = serde_json::json!(["W", "Mn55"]);
    })
    .unwrap();
    assert_eq!(
        spec.self_shielding.unwrap().geometry.unwrap().reactions,
        "capture"
    );

    let table = serde_json::json!({"path": "t.json", "sha256": "0".repeat(64)});
    let error = spec_with(serde_json::json!({"table": table, "geometry": geometry()})).unwrap_err();
    assert!(error.contains("not both"), "{error}");
    let error = spec_with(serde_json::json!({"dilution": "composition"})).unwrap_err();
    assert!(error.contains("requires a table or a geometry"), "{error}");
    let error = spec_with(serde_json::json!({
        "geometry": geometry(), "dilution": "fixed", "sigma0_b": 1.0
    }))
    .unwrap_err();
    assert!(error.contains("does not use dilution"), "{error}");
    let error = spec_with(serde_json::json!({
        "geometry": geometry(), "dilution_overrides": {"W184": {"3": 10.0}}
    }))
    .unwrap_err();
    assert!(error.contains("does not use dilution"), "{error}");
    // The tape normalization profile is optional, validated, and omitted from the echo when absent.
    let section = serde_json::to_value(
        &spec_with(serde_json::json!({"geometry": geometry()}))
            .unwrap()
            .self_shielding,
    )
    .unwrap();
    assert!(section["geometry"].get("profile").is_none());
    let spec =
        with_geometry(&|geometry| geometry["profile"] = serde_json::json!("endfb8")).unwrap();
    let geometry_spec = spec.self_shielding.unwrap().geometry.unwrap();
    assert_eq!(geometry_spec.profile.as_deref(), Some("endfb8"));
    assert_eq!(
        geometry_spec.normalize_profile().unwrap(),
        actinv_data::normalize::NormalizeProfile::EndfB8
    );
    let error =
        with_geometry(&|geometry| geometry["profile"] = serde_json::json!("bogus")).unwrap_err();
    assert!(
        error.contains("self_shielding.geometry.profile") && error.contains("bogus"),
        "{error}"
    );
    // Unknown geometry keys are errors.
    let error =
        with_geometry(&|geometry| geometry["thickness"] = serde_json::json!(1.0)).unwrap_err();
    assert!(error.contains("thickness"), "{error}");
}

#[test]
fn self_shielding_mixture_is_validated() {
    let mixture = || {
        serde_json::json!({
            "evaluation_files": [{"path": "n_Cu063.endf", "sha256": "0".repeat(64)}],
        })
    };
    let spec_with = |section: serde_json::Value| {
        let mut value = minimal_spec();
        value["self_shielding"] = section;
        Spec::from_json(&value.to_string())
    };
    let with_mixture = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut mixture = mixture();
        edit(&mut mixture);
        spec_with(serde_json::json!({ "mixture": mixture }))
    };
    // The defaults serialize away: no table, no geometry, no profile, no require_complete.
    let spec = with_mixture(&|_| {}).unwrap();
    let section = serde_json::to_value(&spec.self_shielding).unwrap();
    assert!(section.get("table").is_none());
    assert!(section.get("geometry").is_none());
    assert!(section["mixture"].get("profile").is_none());
    assert!(section["mixture"].get("require_complete").is_none());
    // Exclusive with the table and with the geometry; the message names both.
    let table = serde_json::json!({"path": "t.json", "sha256": "0".repeat(64)});
    let geometry = serde_json::json!({
        "shape": "foil",
        "length_cm": 0.01,
        "density_g_cm3": 19.3,
        "resonance_files": [{"path": "w184.endf", "sha256": "0".repeat(64)}],
    });
    let error = spec_with(serde_json::json!({"table": table, "mixture": mixture()})).unwrap_err();
    assert!(
        error.contains("table") && error.contains("mixture") && error.contains("not both"),
        "{error}"
    );
    let error =
        spec_with(serde_json::json!({"geometry": geometry, "mixture": mixture()})).unwrap_err();
    assert!(
        error.contains("geometry") && error.contains("mixture") && error.contains("not both"),
        "{error}"
    );
    // The dilution fields belong to the table mode.
    let error = spec_with(serde_json::json!({
        "mixture": mixture(), "dilution": "fixed", "sigma0_b": 1.0
    }))
    .unwrap_err();
    assert!(error.contains("does not use dilution"), "{error}");
    // An empty file list, an unknown key and an unknown profile are refused.
    let error =
        with_mixture(&|mixture| mixture["evaluation_files"] = serde_json::json!([])).unwrap_err();
    assert!(
        error.contains("evaluation_files and pointwise_files are empty"),
        "{error}"
    );
    let pointwise = serde_json::json!([{"path": "cu63.json", "sha256": "0".repeat(64)}]);
    let error =
        with_mixture(&|mixture| mixture["pointwise_files"] = pointwise.clone()).unwrap_err();
    assert!(error.contains("not both"), "{error}");
    let only_pointwise = |mixture: &mut serde_json::Value| {
        mixture.as_object_mut().unwrap().remove("evaluation_files");
        mixture["pointwise_files"] = pointwise.clone();
    };
    let spec = with_mixture(&only_pointwise).unwrap();
    let mixture_spec = spec
        .self_shielding
        .as_ref()
        .unwrap()
        .mixture
        .as_ref()
        .unwrap();
    assert_eq!(mixture_spec.data_kind(), "pointwise");
    assert_eq!(mixture_spec.data_files()[0].path, "cu63.json");
    let echoed = serde_json::to_value(spec.self_shielding.as_ref().unwrap()).unwrap();
    assert!(echoed["mixture"].get("evaluation_files").is_none());
    let error = with_mixture(&|mixture| {
        only_pointwise(mixture);
        mixture["profile"] = serde_json::json!("endfb8");
    })
    .unwrap_err();
    assert!(error.contains("pointwise_files take none"), "{error}");
    let error = with_mixture(&|mixture| mixture["thickness"] = serde_json::json!(1.0)).unwrap_err();
    assert!(error.contains("thickness"), "{error}");
    let error =
        with_mixture(&|mixture| mixture["profile"] = serde_json::json!("bogus")).unwrap_err();
    assert!(
        error.contains("self_shielding.mixture.profile") && error.contains("bogus"),
        "{error}"
    );
    // The profile and require_complete round-trip.
    let spec = with_mixture(&|mixture| {
        mixture["profile"] = serde_json::json!("endfb8");
        mixture["require_complete"] = serde_json::json!(true);
    })
    .unwrap();
    let mixture_spec = spec.self_shielding.clone().unwrap().mixture.unwrap();
    assert_eq!(mixture_spec.profile.as_deref(), Some("endfb8"));
    assert!(mixture_spec.require_complete);
    assert_eq!(
        mixture_spec.normalize_profile().unwrap(),
        actinv_data::normalize::NormalizeProfile::EndfB8
    );
    let echoed = serde_json::to_value(&spec.self_shielding).unwrap();
    assert_eq!(echoed["mixture"]["profile"], "endfb8");
    assert_eq!(echoed["mixture"]["require_complete"], true);
}

#[test]
fn self_shielding_dilution_overrides_are_validated() {
    let table = || serde_json::json!({"path": "t.json", "sha256": "0".repeat(64)});
    let spec_with = |overrides: serde_json::Value| {
        let mut value = minimal_spec();
        value["self_shielding"] =
            serde_json::json!({"table": table(), "dilution_overrides": overrides});
        Spec::from_json(&value.to_string())
    };
    let spec = spec_with(serde_json::json!({"W182": {"300": 100.0, "301": 80.0}})).unwrap();
    let overrides = spec.self_shielding.unwrap().dilution_overrides;
    assert_eq!(overrides["W182"][&300], 100.0);
    assert_eq!(overrides["W182"][&301], 80.0);
    for (overrides, want) in [
        (serde_json::json!({"W": {"3": 1.0}}), "elemental"),
        (serde_json::json!({"W184m": {"3": 1.0}}), "use 'W184m1'"),
        (serde_json::json!({"W184": {}}), "lists no groups"),
        (serde_json::json!({"W184": {"3": 0.0}}), "positive finite"),
        (serde_json::json!({"W184": {"3": -2.0}}), "positive finite"),
    ] {
        let error = spec_with(overrides.clone()).unwrap_err();
        assert!(error.contains(want), "{overrides}: {error}");
    }
}

#[test]
fn pathways_section_is_opt_in_validated_and_absent_from_the_echo() {
    let spec = Spec::from_json(&minimal_spec().to_string()).unwrap();
    assert!(spec.pathways.is_none());
    assert!(serde_json::to_value(&spec)
        .unwrap()
        .get("pathways")
        .is_none());

    let mut value = minimal_spec();
    value["pathways"] = serde_json::json!({"targets": ["Mn56"], "max_depth": 6});
    let spec = Spec::from_json(&value.to_string()).unwrap();
    let options = spec.pathways.unwrap();
    assert_eq!(options.max_depth, 6);
    assert_eq!(options.path_floor, 0.005);
    assert_eq!(options.loop_floor, 0.01);

    value["pathways"] = serde_json::json!({"max_depth": 0});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("pathways.max_depth"));
    value["pathways"] = serde_json::json!({"targets": ["Fe"]});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("explicit nuclide"));
    value["pathways"] = serde_json::json!({"depth": 3});
    assert!(Spec::from_json(&value.to_string()).is_err());
}

#[test]
fn self_shielding_accepts_uncertainty_combination() {
    let mut value = minimal_spec();
    value["self_shielding"] = serde_json::json!({
        "table": {"path": "t.json", "sha256": "0".repeat(64)},
        "dilution": "fixed",
        "sigma0_b": 0.1,
    });
    value["uncertainty"] = serde_json::json!({
        "covariance": {"path": "c.npy", "sha256": "0".repeat(64)}
    });
    assert!(Spec::from_json(&value.to_string()).is_ok());
}

#[test]
fn decay_scale_requires_explicit_nuclide_positive_factors() {
    let mut value = minimal_spec();
    value["options"] = serde_json::json!({"decay_scale": {"Mn56": 1.5, "Co60m1": 0.8}});
    let spec = Spec::from_json(&value.to_string()).unwrap();
    assert_eq!(spec.options.decay_scale.as_ref().unwrap()["Mn56"], 1.5);

    for (key, want) in [
        ("Fe", "must be an explicit nuclide"),
        ("Mn56:Co60", "malformed explicit nuclide key"),
        ("", "malformed material composition key"),
    ] {
        let mut v = minimal_spec();
        v["options"] = serde_json::json!({"decay_scale": {key: 1.0}});
        let e = Spec::from_json(&v.to_string()).unwrap_err();
        assert!(e.contains(want), "{key}: {e}");
    }
    for bad in [
        serde_json::json!(0.0),
        serde_json::json!(-1.0),
        serde_json::json!("x"),
    ] {
        let mut v = minimal_spec();
        v["options"] = serde_json::json!({"decay_scale": {"Mn56": bad}});
        assert!(Spec::from_json(&v.to_string()).is_err());
    }
}

#[test]
fn yield_scale_requires_parent_product_nuclide_pairs() {
    let mut value = minimal_spec();
    value["options"] = serde_json::json!({"yield_scale": {"U235:I135": 2.0, "U235:Xe135m1": 1.1}});
    let spec = Spec::from_json(&value.to_string()).unwrap();
    assert_eq!(spec.options.yield_scale.as_ref().unwrap()["U235:I135"], 2.0);

    for key in ["U235", "U235:", ":I135", "U235:I135:Xe135", "U235-I135"] {
        let mut v = minimal_spec();
        v["options"] = serde_json::json!({"yield_scale": {key: 2.0}});
        assert!(
            Spec::from_json(&v.to_string()).is_err(),
            "key '{key}' must be refused"
        );
    }
    for key in ["U235:Fe", "Fe:I135"] {
        let mut v = minimal_spec();
        v["options"] = serde_json::json!({"yield_scale": {key: 2.0}});
        let e = Spec::from_json(&v.to_string()).unwrap_err();
        assert!(e.contains("explicit nuclide"), "{key}: {e}");
    }
    let mut v = minimal_spec();
    v["options"] = serde_json::json!({"yield_scale": {"U235:I135": 0.0}});
    assert!(Spec::from_json(&v.to_string()).is_err());
}

#[test]
fn all_scale_maps_coexist_on_one_spec() {
    let mut value = minimal_spec();
    value["options"] = serde_json::json!({
        "rate_scale": {"0": 1.1},
        "decay_scale": {"Mn56": 1.5},
        "yield_scale": {"U235:I135": 2.0},
    });
    let spec = Spec::from_json(&value.to_string()).unwrap();
    assert!(spec.options.rate_scale.is_some());
    assert!(spec.options.decay_scale.is_some());
    assert!(spec.options.yield_scale.is_some());
}

// P93 G1: the flux channel's own validation (uncertainty.covariance's
// flux-only exemption, spectrum.relative_error's shape/sign checks, and
// that descending reorder keeps a group's error paired with its flux).

#[test]
fn covariance_is_required_unless_channels_is_exactly_flux() {
    // channels == ["flux"] alone: covariance may be omitted.
    let mut value = minimal_spec();
    value["spectrum"]["relative_error"] = serde_json::json!([0.1]);
    value["uncertainty"] = serde_json::json!({"channels": ["flux"]});
    assert!(Spec::from_json(&value.to_string()).is_ok());

    // Any other channel set still requires covariance, flux included or not.
    for channels in [
        serde_json::json!(["decay_constants"]),
        serde_json::json!(["flux", "decay_constants"]),
        serde_json::json!([]),
    ] {
        let mut value = minimal_spec();
        value["spectrum"]["relative_error"] = serde_json::json!([0.1]);
        value["uncertainty"] = serde_json::json!({"channels": channels});
        let err = Spec::from_json(&value.to_string()).unwrap_err();
        assert!(
            err.contains("uncertainty.covariance is required unless channels is exactly"),
            "{err}"
        );
    }

    // With covariance present, channels == ["flux"] still validates (MF=33
    // still runs; flux-only mode is about what's *required*, not what's allowed).
    let mut value = minimal_spec();
    value["spectrum"]["relative_error"] = serde_json::json!([0.1]);
    value["uncertainty"] = serde_json::json!({
        "channels": ["flux"],
        "covariance": {"path": "cov.npz", "sha256": "0".repeat(64)},
    });
    assert!(Spec::from_json(&value.to_string()).is_ok());
}

#[test]
fn spectrum_relative_error_length_must_match_flux_per_group() {
    let mut value = minimal_spec();
    value["spectrum"]["relative_error"] = serde_json::json!([0.1, 0.2]);
    let err = Spec::from_json(&value.to_string()).unwrap_err();
    assert!(
        err.contains("spectrum.relative_error has 2 entries; flux_per_group has 1"),
        "{err}"
    );
}

#[test]
fn spectrum_relative_error_must_be_finite_and_nonnegative() {
    // A negative value is expressible in JSON directly.
    let mut value = minimal_spec();
    value["spectrum"]["relative_error"] = serde_json::json!([-0.1]);
    let err = Spec::from_json(&value.to_string()).unwrap_err();
    assert!(err.contains("must be finite and nonnegative"), "{err}");

    // NaN/infinity have no JSON literal; exercise the check directly on a
    // parsed, otherwise-valid Spec (mirrors how other *_must_be_finite
    // checks in this file can only be reached this way).
    let base = Spec::from_json(&minimal_spec().to_string()).unwrap();
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut spec = base.clone();
        spec.spectrum.relative_error = Some(vec![bad]);
        let err = spec.validate().unwrap_err();
        assert!(
            err.contains("must be finite and nonnegative"),
            "{bad}: {err}"
        );
    }
}

#[test]
fn relative_error_is_optional_and_unused_without_the_flux_channel() {
    // No relative_error, no flux channel requested: unaffected (pre-P93 behavior).
    let value = minimal_spec();
    assert!(Spec::from_json(&value.to_string()).is_ok());

    // relative_error present but the flux channel not requested: accepted,
    // simply carried and unused (documented in the field's doc comment).
    let mut value = minimal_spec();
    value["spectrum"]["relative_error"] = serde_json::json!([0.1]);
    let spec = Spec::from_json(&value.to_string()).unwrap();
    assert_eq!(spec.spectrum.relative_error, Some(vec![0.1]));
}

#[test]
fn descending_reorder_keeps_a_groups_error_paired_with_its_flux() {
    let mut value = minimal_spec();
    value["spectrum"] = serde_json::json!({
        "structure": "custom",
        "boundaries_eV": [1.0, 2.0, 3.0],
        "flux_per_group": [2.0, 5.0],
        "relative_error": [0.02, 0.05],
        "descending": true,
    });
    let spec = Spec::from_json(&value.to_string()).unwrap();
    let ascending_flux = spec.spectrum.ascending_flux();
    let ascending_error = spec.spectrum.ascending_relative_error().unwrap();
    assert_eq!(ascending_flux, vec![5.0, 2.0]);
    assert_eq!(ascending_error, vec![0.05, 0.02]);
    // Every group's error stays attached to that same group's flux under reorder.
    let declared: Vec<(f64, f64)> = value["spectrum"]["flux_per_group"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .zip(
            value["spectrum"]["relative_error"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_f64().unwrap()),
        )
        .collect();
    let mut reordered: Vec<(f64, f64)> = ascending_flux.into_iter().zip(ascending_error).collect();
    reordered.reverse();
    assert_eq!(declared, reordered);
}

#[test]
fn fispact_neutron_structures_validate_flux_length_and_projectile() {
    for (name, groups) in [
        ("fispact-66", 66usize),
        ("fispact-175", 175),
        ("fispact-709", 709),
        ("fispact-1102", 1102),
    ] {
        let mut value = minimal_spec();
        value["spectrum"] =
            serde_json::json!({"structure": name, "flux_per_group": vec![1.0; groups]});
        assert!(Spec::from_json(&value.to_string()).is_ok(), "{name}");
        value["spectrum"]["flux_per_group"] = serde_json::json!(vec![1.0; groups - 1]);
        let error = Spec::from_json(&value.to_string()).unwrap_err();
        assert!(
            error.contains(&format!("requires {groups} flux values")),
            "{name}: {error}"
        );
    }
    // An `xN` refinement multiplies the vendored group count.
    let mut value = minimal_spec();
    value["spectrum"] =
        serde_json::json!({"structure": "fispact-1102x2", "flux_per_group": vec![1.0; 2204]});
    assert!(Spec::from_json(&value.to_string()).is_ok());
    // The neutron grids reject other projectiles; the CCFE-162 rule is unchanged.
    let mut value = minimal_spec();
    value["projectile"] = serde_json::json!("proton");
    value["options"]["temperature_K"] = serde_json::json!(0.0);
    value["spectrum"] =
        serde_json::json!({"structure": "fispact-1102", "flux_per_group": vec![1.0; 1102]});
    let error = Spec::from_json(&value.to_string()).unwrap_err();
    assert!(error.contains("requires projectile 'neutron'"), "{error}");
    let mut value = minimal_spec();
    value["spectrum"] =
        serde_json::json!({"structure": "fispact-162", "flux_per_group": vec![1.0; 162]});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("reserved for charged-particle"));
    value["spectrum"] =
        serde_json::json!({"structure": "fispact-24", "flux_per_group": vec![1.0; 24]});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("unknown spectrum.structure"));
}

#[test]
fn steiner_22_selects_the_manual_table_and_rejects_custom_boundaries() {
    let mut value = minimal_spec();
    value["photon"] = serde_json::json!({"group_structure": "steiner-22"});
    let spec = Spec::from_json(&value.to_string()).unwrap();
    assert_eq!(
        spec.photon_boundaries(),
        crate::photon::STEINER_22_BOUNDARIES_EV.to_vec()
    );
    assert_eq!(spec.photon_boundaries().len(), 23);
    // The default structure is unchanged.
    let spec = Spec::from_json(&minimal_spec().to_string()).unwrap();
    assert_eq!(
        spec.photon_boundaries(),
        crate::photon::FISPACT_24_BOUNDARIES_EV.to_vec()
    );
    value["photon"]["group_boundaries_eV"] = serde_json::json!([0.0, 1.0]);
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("only valid with group_structure 'custom'"));
}

#[test]
fn photon_parity_options_are_opt_in_and_absent_from_the_default_echo() {
    let spec = Spec::from_json(&minimal_spec().to_string()).unwrap();
    assert!(spec.photon.point_source.is_none());
    assert!(spec.photon.bremsstrahlung.is_none());
    let echoed = serde_json::to_value(&spec.photon).unwrap();
    assert!(echoed.get("point_source").is_none(), "{echoed}");
    assert!(echoed.get("bremsstrahlung").is_none(), "{echoed}");
}

#[test]
fn point_source_distance_and_air_density_are_validated() {
    let mut value = minimal_spec();
    value["photon"] = serde_json::json!({"point_source": {"distance_m": 1.0}});
    let spec = Spec::from_json(&value.to_string()).unwrap();
    let point = spec.photon.point_source.unwrap();
    assert_eq!(point.distance_m, 1.0);
    assert!(point.air_attenuation);
    assert_eq!(point.air_density_g_cm3, 1.20479e-3);
    // FISPACT-II raises a shorter distance to 0.3 m; ACTINV refuses it.
    for bad in [0.29, 0.0, -1.0] {
        value["photon"] = serde_json::json!({"point_source": {"distance_m": bad}});
        assert!(Spec::from_json(&value.to_string())
            .unwrap_err()
            .contains("at least 0.3 m"));
    }
    value["photon"] = serde_json::json!({"point_source": {"distance_m": 0.3}});
    assert!(Spec::from_json(&value.to_string()).is_ok());
    value["photon"] =
        serde_json::json!({"point_source": {"distance_m": 1.0, "air_density_g_cm3": 0.0}});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("air_density_g_cm3"));
    value["photon"] = serde_json::json!({"point_source": {"distance_m": 1.0, "typo": 1}});
    assert!(Spec::from_json(&value.to_string()).is_err());
}

#[test]
fn bremsstrahlung_nuclides_must_be_canonical_unique_nuclides() {
    let mut value = minimal_spec();
    value["photon"] = serde_json::json!({"bremsstrahlung": {"nuclides": ["Cl36", "K42"]}});
    assert!(Spec::from_json(&value.to_string()).is_ok());
    for (bad, message) in [
        (serde_json::json!([]), "must not be empty"),
        (serde_json::json!(["cl36"]), "not canonical"),
        (serde_json::json!(["Cl"]), "element"),
        (serde_json::json!(["Cl36", "Cl36"]), "more than once"),
    ] {
        value["photon"] = serde_json::json!({"bremsstrahlung": {"nuclides": bad}});
        let error = Spec::from_json(&value.to_string()).unwrap_err();
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn triton_and_helion_specs_use_the_charged_particle_grid() {
    for name in ["triton", "helion"] {
        let mut value = minimal_spec();
        value["projectile"] = serde_json::json!(name);
        value["options"] = serde_json::json!({"temperature_K": 0.0});
        value["spectrum"] = serde_json::json!({
            "structure": "fispact-162",
            "flux_per_group": vec![1.0; 162],
        });
        let spec = Spec::from_json(&value.to_string()).unwrap();
        assert_eq!(spec.projectile.name(), name);

        // The restrictions that hold for every charged projectile hold here.
        let mut hot = value.clone();
        hot["options"] = serde_json::json!({});
        assert!(Spec::from_json(&hot.to_string())
            .unwrap_err()
            .contains("temperature_K: 0"));
        let mut gas = value.clone();
        gas["options"] = serde_json::json!({"temperature_K": 0.0, "gas": true});
        assert!(Spec::from_json(&gas.to_string())
            .unwrap_err()
            .contains("options.gas is supported only for neutron activation"));
        let mut yields = value.clone();
        yields["fission_yields"] = serde_json::json!({
            "files": [{"path": "yield.endf", "sha256": "0".repeat(64)}],
        });
        assert!(Spec::from_json(&yields.to_string())
            .unwrap_err()
            .contains(&format!("not supported for {name}")));
        let mut neutron_grid = value.clone();
        neutron_grid["spectrum"] = serde_json::json!({
            "structure": "fispact-709",
            "flux_per_group": vec![1.0; 709],
        });
        assert!(Spec::from_json(&neutron_grid.to_string())
            .unwrap_err()
            .contains("requires projectile 'neutron'"));
    }
}

#[test]
fn projectile_names_round_trip_through_the_spec() {
    for name in [
        "neutron", "proton", "deuteron", "triton", "helion", "alpha", "gamma",
    ] {
        let mut value = minimal_spec();
        value["projectile"] = serde_json::json!(name);
        value["options"] = serde_json::json!({"temperature_K": 0.0});
        // A custom structure suits every projectile, so only the name is under test.
        let spec = Spec::from_json(&value.to_string()).unwrap();
        let echoed = serde_json::to_value(&spec).unwrap();
        assert_eq!(echoed["projectile"], serde_json::json!(name));
        assert_eq!(spec.projectile.name(), name);
    }
}

fn library_switch_spec() -> serde_json::Value {
    let mut value = minimal_spec();
    value["schedule"] = serde_json::json!([
        {"dt": "1 s", "flux": 1.0},
        {
            "dt": "2 s",
            "flux": 1.0,
            "library": {"path": "second.npz"},
            "spectrum": {
                "structure": "custom",
                "boundaries_eV": [1.0, 3.0, 5.0],
                "flux_per_group": [1.0, 2.0],
            },
        },
        {"dt": "3 s", "flux": 0.0},
    ]);
    value
}

#[test]
fn schedule_without_overrides_serializes_without_library_fields() {
    let spec = Spec::from_json(&minimal_spec().to_string()).unwrap();
    assert!(spec.step_libraries().unwrap().is_empty());
    let echoed = serde_json::to_value(&spec.schedule[0]).unwrap();
    assert!(echoed.get("library").is_none(), "{echoed}");
    assert!(echoed.get("projectile").is_none(), "{echoed}");
    let physical = spec.physical_inputs().unwrap();
    assert!(physical.schedule[0].library.is_none());
}

#[test]
fn schedule_library_override_is_sticky_and_carries_its_spectrum() {
    let spec = Spec::from_json(&library_switch_spec().to_string()).unwrap();
    let libraries = spec.step_libraries().unwrap();
    assert_eq!(libraries.len(), 1);
    assert_eq!(libraries[0].library.path, "second.npz");
    assert_eq!(libraries[0].projectile, Projectile::Neutron);
    let physical = spec.physical_inputs().unwrap();
    let slots: Vec<Option<usize>> = physical.schedule.iter().map(|step| step.library).collect();
    assert_eq!(slots, vec![None, Some(0), Some(0)]);
    assert!(physical.schedule[0].spectrum_flux.is_none());
    // the cooling step keeps the library and the spectrum it was switched in with
    assert_eq!(
        physical.schedule[2]
            .spectrum_flux
            .as_ref()
            .unwrap()
            .values(),
        &[1.0, 2.0]
    );
}

#[test]
fn schedule_library_override_can_return_to_the_base_library() {
    let mut value = library_switch_spec();
    let steps = value["schedule"].as_array_mut().unwrap();
    steps.push(serde_json::json!({
        "dt": "4 s", "flux": 1.0, "library": {"path": "activation.npz"},
    }));
    steps.push(serde_json::json!({
        "dt": "5 s",
        "flux": 1.0,
        "library": {"path": "second.npz"},
        "spectrum": {
            "structure": "custom",
            "boundaries_eV": [1.0, 3.0, 5.0],
            "flux_per_group": [3.0, 4.0],
        },
    }));
    let spec = Spec::from_json(&value.to_string()).unwrap();
    // the repeated library is one entry, not two
    assert_eq!(spec.step_libraries().unwrap().len(), 1);
    let physical = spec.physical_inputs().unwrap();
    let slots: Vec<Option<usize>> = physical.schedule.iter().map(|step| step.library).collect();
    assert_eq!(slots, vec![None, Some(0), Some(0), None, Some(0)]);
    // the returning step has no spectrum of its own, so it runs on the base spectrum
    assert!(physical.schedule[3].spectrum_flux.is_none());
    assert_eq!(
        physical.schedule[4]
            .spectrum_flux
            .as_ref()
            .unwrap()
            .values(),
        &[3.0, 4.0]
    );
}

#[test]
fn schedule_library_override_declares_its_projectile() {
    let mut value = library_switch_spec();
    value["schedule"][1]["projectile"] = serde_json::json!("triton");
    value["schedule"][1]["spectrum"] = serde_json::json!({
        "structure": "fispact-162",
        "flux_per_group": vec![1.0; 162],
    });
    let spec = Spec::from_json(&value.to_string()).unwrap();
    let libraries = spec.step_libraries().unwrap();
    assert_eq!(libraries[0].projectile, Projectile::Triton);
    spec.physical_inputs().unwrap();

    // The neutron grid does not suit a triton library.
    value["schedule"][1]["spectrum"] = serde_json::json!({
        "structure": "fispact-709",
        "flux_per_group": vec![1.0; 709],
    });
    let error = Spec::from_json(&value.to_string())
        .and_then(|spec| spec.physical_inputs().map(|_| ()))
        .unwrap_err();
    assert!(
        error.contains("does not suit the triton projectile"),
        "{error}"
    );

    // A projectile with no library to describe is a mistake, not a no-op.
    let mut value = minimal_spec();
    value["schedule"][0]["projectile"] = serde_json::json!("proton");
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("only valid together with a library override"));
}

#[test]
fn schedule_library_override_needs_a_spectrum_in_the_new_structure() {
    let mut value = library_switch_spec();
    value["schedule"][1]
        .as_object_mut()
        .unwrap()
        .remove("spectrum");
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("must declare a spectrum"));

    let mut value = library_switch_spec();
    value["schedule"][1]["spectrum"]["boundaries_eV"] = serde_json::json!([1.0, 3.0]);
    let error = Spec::from_json(&value.to_string())
        .and_then(|spec| spec.physical_inputs().map(|_| ()))
        .unwrap_err();
    assert!(error.contains("groups need 3"), "{error}");
}

#[test]
fn schedule_library_override_refuses_single_library_features() {
    let mut value = library_switch_spec();
    value["uncertainty"] = serde_json::json!({
        "covariance": {"path": "cov.npz", "sha256": "0".repeat(64)},
    });
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("cannot be combined with uncertainty"));

    let mut value = library_switch_spec();
    value["options"] = serde_json::json!({"gas": true});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("cannot be combined with options.gas"));

    let mut value = library_switch_spec();
    value["options"] = serde_json::json!({"rate_scale": {"0": 2.0}});
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("cannot be combined with options.rate_scale"));

    // The same spec without the conflict is valid.
    assert!(Spec::from_json(&library_switch_spec().to_string()).is_ok());
}

fn power_spec(step: serde_json::Value) -> serde_json::Value {
    let mut value = minimal_spec();
    value["schedule"] = serde_json::json!([step]);
    value["kerma"] = serde_json::json!({
        "table": {"path": "kerma.json", "sha256": "0".repeat(64)},
    });
    value["material"]["density_g_cm3"] = serde_json::json!(7.874);
    value
}

#[test]
fn power_target_and_flux_are_mutually_exclusive() {
    let both = power_spec(serde_json::json!({"dt": "1 s", "flux": 2.0, "power_W_per_g": 1.0}));
    assert!(Spec::from_json(&both.to_string())
        .unwrap_err()
        .contains("mutually exclusive"));
    let both_powers =
        power_spec(serde_json::json!({"dt": "1 s", "power_W_per_g": 1.0, "power_W_cm3": 7.0}));
    assert!(Spec::from_json(&both_powers.to_string())
        .unwrap_err()
        .contains("mutually exclusive"));
    // neither flux nor power is still an error
    let neither = power_spec(serde_json::json!({"dt": "1 s"}));
    assert!(Spec::from_json(&neither.to_string())
        .unwrap_err()
        .contains("needs one of flux"));
    // a power step on its own parses and carries the zero multiplier
    let power_only = power_spec(serde_json::json!({"dt": "1 s", "power_W_per_g": 1.0}));
    let spec = Spec::from_json(&power_only.to_string()).unwrap();
    assert!(spec.schedule[0].is_power_driven());
    assert_eq!(spec.schedule[0].flux, 0.0);
    // a hand-built contradictory step fails validation too
    let mut spec = spec;
    spec.schedule[0].flux = 3.0;
    assert!(spec.validate().unwrap_err().contains("mutually exclusive"));
}

#[test]
fn power_steps_serialize_and_reparse_and_flux_steps_are_unchanged() {
    let power_only = power_spec(serde_json::json!({"dt": "1 s", "power_W_cm3": 7.0}));
    let spec = Spec::from_json(&power_only.to_string()).unwrap();
    let echoed = serde_json::to_string(&spec).unwrap();
    assert!(Spec::from_json(&echoed).is_ok());
    // a flux-driven step echoes exactly its four historical keys
    let plain = Spec::from_json(&minimal_spec().to_string()).unwrap();
    let echoed = serde_json::to_value(&plain).unwrap();
    let step = echoed["schedule"][0].as_object().unwrap();
    let mut keys: Vec<&str> = step.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, vec!["dt", "feed", "flux", "removal", "spectrum"]);
    assert!(echoed.get("kerma").is_none());
    assert!(echoed["material"].get("density_g_cm3").is_none());
}

#[test]
fn power_steps_need_kerma_density_and_a_compatible_run() {
    let step = serde_json::json!({"dt": "1 s", "power_W_cm3": 7.0});
    let mut value = power_spec(step.clone());
    assert!(Spec::from_json(&value.to_string()).is_ok());
    value["material"]
        .as_object_mut()
        .unwrap()
        .remove("density_g_cm3");
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("density_g_cm3"));
    // power per gram needs no density
    let per_gram = {
        let mut v = power_spec(serde_json::json!({"dt": "1 s", "power_W_per_g": 1.0}));
        v["material"]
            .as_object_mut()
            .unwrap()
            .remove("density_g_cm3");
        v
    };
    assert!(Spec::from_json(&per_gram.to_string()).is_ok());
    let mut no_kerma = power_spec(step);
    no_kerma.as_object_mut().unwrap().remove("kerma");
    assert!(Spec::from_json(&no_kerma.to_string())
        .unwrap_err()
        .contains("kerma section"));
    for bad in [0.0, -1.0] {
        let invalid = power_spec(serde_json::json!({"dt": "1 s", "power_W_per_g": bad}));
        assert!(Spec::from_json(&invalid.to_string()).is_err(), "{bad}");
    }
    let mut with_uncertainty = power_spec(serde_json::json!({"dt": "1 s", "power_W_per_g": 1.0}));
    with_uncertainty["uncertainty"] = serde_json::json!({
        "covariance": {"path": "cov.npz", "sha256": "0".repeat(64)},
    });
    assert!(Spec::from_json(&with_uncertainty.to_string())
        .unwrap_err()
        .contains("uncertainty"));
}

#[test]
fn kerma_options_are_validated() {
    let mut value = power_spec(serde_json::json!({"dt": "1 s", "power_W_per_g": 1.0}));
    let spec = Spec::from_json(&value.to_string()).unwrap();
    let kerma = spec.kerma.as_ref().unwrap();
    assert_eq!(kerma.power_tolerance, 1.0e-3);
    assert_eq!(kerma.max_substeps, 64);
    assert_eq!(kerma.top, 10);
    for (key, bad) in [
        ("power_tolerance", serde_json::json!(0.0)),
        ("power_tolerance", serde_json::json!(1.0)),
        ("max_substeps", serde_json::json!(0)),
        ("max_substeps", serde_json::json!(5000)),
        ("top", serde_json::json!(0)),
    ] {
        value["kerma"][key] = bad.clone();
        assert!(Spec::from_json(&value.to_string()).is_err(), "{key}={bad}");
        value["kerma"].as_object_mut().unwrap().remove(key);
    }
    value["kerma"]["table"]["sha256"] = serde_json::json!("abc");
    assert!(Spec::from_json(&value.to_string()).is_err());
    value["material"]["density_g_cm3"] = serde_json::json!(-1.0);
    assert!(Spec::from_json(&value.to_string())
        .unwrap_err()
        .contains("density"));
}

#[test]
fn step_driver_wire_accepts_exactly_one_of_flux_wall_and_power() {
    let error_of =
        |step: serde_json::Value| Spec::from_json(&power_spec(step).to_string()).unwrap_err();
    // flux 0 beside a power target is the form a power step serializes
    let zero_flux = power_spec(serde_json::json!({"dt": "1 s", "flux": 0.0, "power_W_per_g": 1.0}));
    let spec = Spec::from_json(&zero_flux.to_string()).unwrap();
    assert!(spec.schedule[0].is_power_driven());
    assert!(spec.schedule[0].irradiates());
    assert!(
        error_of(serde_json::json!({"dt": "1 s", "flux": 1.0, "power_W_cm3": 7.0}))
            .contains("mutually exclusive")
    );
    assert!(error_of(
        serde_json::json!({"dt": "1 s", "wall_loading_MW_m2": 1.0, "power_W_per_g": 1.0})
    )
    .contains("wall_loading_MW_m2 and a power target"));
    assert!(
        error_of(serde_json::json!({"dt": "1 s", "flux": 0.0, "wall_loading_MW_m2": 1.0}))
            .contains("both flux and wall_loading_MW_m2")
    );
    assert!(error_of(serde_json::json!({"dt": "1 s"})).contains("needs one of flux"));
    // a hand-built wall plus power step fails validation too
    let mut spec = Spec::from_json(&zero_flux.to_string()).unwrap();
    spec.schedule[0].wall_loading_MW_m2 = Some(1.0);
    assert!(spec.validate().unwrap_err().contains("mutually exclusive"));
    // a power step with a partition and a flux step with a library echo and reparse
    let mut value = power_spec(
        serde_json::json!({"dt": "1 s", "power_W_per_g": 1.0, "partition": {"Fe": 0.5}}),
    );
    value["options"] = serde_json::json!({"mode": "coupled"});
    let spec = Spec::from_json(&value.to_string()).unwrap();
    let echoed = serde_json::to_string(&spec).unwrap();
    assert!(Spec::from_json(&echoed).is_ok());
    let spec = Spec::from_json(&library_switch_spec().to_string()).unwrap();
    let echoed = serde_json::to_string(&spec).unwrap();
    assert!(Spec::from_json(&echoed).is_ok());
}

#[test]
fn step_libraries_refuse_the_features_built_on_one_library() {
    let refused = |edit: &dyn Fn(&mut serde_json::Value), feature: &str| {
        let mut value = library_switch_spec();
        edit(&mut value);
        let error = Spec::from_json(&value.to_string()).unwrap_err();
        assert!(
            error.contains(&format!(
                "schedule step library overrides cannot be combined with {feature}"
            )),
            "{feature}: {error}"
        );
    };
    let kerma = serde_json::json!({
        "table": {"path": "kerma.json", "sha256": "0".repeat(64)},
    });
    refused(
        &|value: &mut serde_json::Value| {
            value["kerma"] = kerma.clone();
            value["schedule"][2] = serde_json::json!({"dt": "3 s", "power_W_per_g": 1.0});
        },
        "power-driven schedule steps",
    );
    refused(
        &|value: &mut serde_json::Value| value["kerma"] = kerma.clone(),
        "kerma",
    );
    refused(
        &|value: &mut serde_json::Value| {
            value["schedule"][2] =
                serde_json::json!({"dt": "3 s", "flux": 0.0, "partition": {"Fe": 0.5}});
        },
        "schedule partition",
    );
    refused(
        &|value: &mut serde_json::Value| value["options"] = serde_json::json!({"fission": {}}),
        "options.fission",
    );
    refused(
        &|value: &mut serde_json::Value| {
            value["overrides"] = serde_json::json!([
                {"nuclide": "Fe56", "kind": "cross_section", "mt": 102, "value": 1.0}
            ]);
        },
        "cross-section overrides",
    );
    refused(
        &|value: &mut serde_json::Value| {
            value["pathways"] = serde_json::json!({"targets": ["Fe57"]})
        },
        "pathways",
    );
    // Spontaneous-fission routing reads decay data only, so it composes with a library switch.
    let mut value = library_switch_spec();
    value["fission_yields"] = serde_json::json!({
        "spontaneous": {"files": [{"path": "sfy.endf", "sha256": "0".repeat(64)}]},
    });
    assert!(Spec::from_json(&value.to_string()).is_ok());
    // A named half-life override is decay data too.
    let mut value = library_switch_spec();
    value["overrides"] =
        serde_json::json!([{"nuclide": "Fe56", "kind": "half_life", "value": 10.0}]);
    assert!(Spec::from_json(&value.to_string()).is_ok());
}

#[test]
fn step_library_spectra_cannot_be_rebinned_and_decay_only_runs_have_no_libraries() {
    let mut value = library_switch_spec();
    value["schedule"][1]["spectrum"]["structure"] = serde_json::json!("fispact-709");
    value["schedule"][1]["spectrum"]["rebin"] = serde_json::json!({});
    let error = Spec::from_json(&value.to_string()).unwrap_err();
    assert!(
        error.contains("spectrum.rebin cannot accompany a step library override"),
        "{error}"
    );
    let decay_only = serde_json::json!({
        "spec": "actinv-spec-1",
        "decay": {"primary": "decay.endf"},
        "material": {"basis": "wt_percent", "composition": {"FE": 100.0}},
        "schedule": [{
            "dt": "1 s",
            "flux": 0.0,
            "library": {"path": "second.npz"},
            "spectrum": {
                "structure": "custom",
                "boundaries_eV": [1.0, 3.0, 5.0],
                "flux_per_group": [1.0, 2.0],
            },
        }],
    });
    let error = Spec::from_json(&decay_only.to_string()).unwrap_err();
    assert!(
        error.contains("schedule step library overrides are not available"),
        "{error}"
    );
}

#[test]
fn power_steps_and_partitions_refuse_the_per_step_matrix_analyses() {
    let step = serde_json::json!({"dt": "1 s", "power_W_per_g": 1.0});
    let mut value = power_spec(step.clone());
    value["options"] = serde_json::json!({"fission": {}});
    let error = Spec::from_json(&value.to_string()).unwrap_err();
    assert!(
        error.contains("power-driven schedule steps cannot be combined with options.fission"),
        "{error}"
    );
    let mut value = power_spec(step);
    value["pathways"] = serde_json::json!({"targets": ["Fe57"]});
    let error = Spec::from_json(&value.to_string()).unwrap_err();
    assert!(
        error.contains("power-driven schedule steps cannot be combined with pathways"),
        "{error}"
    );
    let mut value = minimal_spec();
    value["schedule"] = serde_json::json!([{"dt": "1 s", "flux": 1.0, "partition": {"Fe": 0.5}}]);
    value["pathways"] = serde_json::json!({"targets": ["Fe57"]});
    let error = Spec::from_json(&value.to_string()).unwrap_err();
    assert!(
        error.contains("schedule partition cannot be combined with pathways"),
        "{error}"
    );
    // a power step and a partition, and a fission count with a partition, are allowed together
    let mut value = power_spec(serde_json::json!({
        "dt": "1 s", "power_W_per_g": 1.0, "partition": {"Fe": 0.5}
    }));
    value["options"] = serde_json::json!({"mode": "coupled"});
    assert!(Spec::from_json(&value.to_string()).is_ok());
    let mut value = minimal_spec();
    value["schedule"] = serde_json::json!([{"dt": "1 s", "flux": 1.0, "partition": {"Fe": 0.5}}]);
    value["options"] = serde_json::json!({"mode": "coupled", "fission": {}});
    assert!(Spec::from_json(&value.to_string()).is_ok());
}

#[test]
fn a_misspelled_field_or_variant_names_the_nearest_allowed_one() {
    let field = super::with_suggestion(
        "unknown field `scheduel`, expected one of `spec`, `schedule`, `material` at line 1 column 9",
    );
    assert_eq!(
        field,
        "unknown field `scheduel` at line 1 column 9; did you mean `schedule`?"
    );
    let variant =
        super::with_suggestion("unknown variant `nuetron`, expected one of `neutron`, `proton`");
    assert_eq!(
        variant,
        "unknown variant `nuetron`; did you mean `neutron`?"
    );
    // Nothing near: the full list is kept, so the reader still sees what is allowed.
    let far = "unknown field `zzz`, expected one of `spec`, `schedule` at line 1 column 4";
    assert_eq!(super::with_suggestion(far), far);
}
