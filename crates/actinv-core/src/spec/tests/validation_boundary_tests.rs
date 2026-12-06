//! Boundary pins for `Spec::validate`: each rule is probed on both sides of its limit, and each
//! compound condition (`a || b || c`) with a spec in which exactly one operand is true, so no
//! comparison, negation or connective can change without one of these specs changing its verdict.
//! Non-finite values have no JSON literal; a negative finite value flips the same connectives.
use super::Spec;
use serde_json::{json, Value};

fn base() -> Value {
    json!({
        "spec": "actinv-spec-1",
        "library": {"path": "activation.npz"},
        "decay": {"primary": "decay.endf"},
        "material": {"basis": "wt_percent", "composition": {"FE": 100.0}},
        "spectrum": {
            "structure": "custom",
            "boundaries_eV": [1.0, 2.0],
            "flux_per_group": [1.0],
        },
        "schedule": [{"dt": "1 s", "flux": 1.0}],
    })
}

fn sha() -> String {
    "a".repeat(64)
}

fn file_ref() -> Value {
    json!({"path": "x.bin", "sha256": sha()})
}

fn with(edit: impl FnOnce(&mut Value)) -> Value {
    let mut value = base();
    edit(&mut value);
    value
}

fn assert_ok(value: &Value, what: &str) {
    if let Err(error) = Spec::from_json(&value.to_string()) {
        panic!("{what}: unexpectedly rejected: {error}");
    }
}

fn assert_err(value: &Value, needle: &str, what: &str) {
    match Spec::from_json(&value.to_string()) {
        Ok(_) => panic!("{what}: unexpectedly accepted"),
        Err(error) => assert!(
            error.contains(needle),
            "{what}: '{needle}' not in '{error}'"
        ),
    }
}

#[test]
fn material_mass_density_and_summary_limits() {
    // mass_g > 0: a negative finite mass trips only the second operand of `!finite || <= 0`
    for bad in [-1.0, 0.0] {
        let value = with(|v| v["material"]["mass_g"] = json!(bad));
        assert_err(&value, "material.mass_g must be positive", "mass_g");
    }
    assert_ok(
        &with(|v| v["material"]["mass_g"] = json!(0.5)),
        "mass_g 0.5",
    );

    for bad in [-1.0, 0.0] {
        let value = with(|v| v["material"]["density_g_cm3"] = json!(bad));
        assert_err(
            &value,
            "density_g_cm3 must be finite and positive",
            "density",
        );
    }
    assert_ok(
        &with(|v| v["material"]["density_g_cm3"] = json!(7.8)),
        "density 7.8",
    );

    // summary.dominant_top is 1..=256
    for bad in [0, 257] {
        let value = with(|v| v["summary"] = json!({"dominant_top": bad}));
        assert_err(
            &value,
            "summary.dominant_top must be between 1 and 256",
            "top",
        );
    }
    for good in [1, 256] {
        assert_ok(
            &with(|v| v["summary"] = json!({"dominant_top": good})),
            "dominant_top edge",
        );
    }
    // summary.min_atoms >= 0: zero is allowed, a negative value is not
    let value = with(|v| v["summary"] = json!({"min_atoms": -1.0}));
    assert_err(
        &value,
        "summary.min_atoms must be a finite value >= 0",
        "min_atoms",
    );
    for good in [0.0, 5.0] {
        assert_ok(
            &with(|v| v["summary"] = json!({"min_atoms": good})),
            "min_atoms >= 0",
        );
    }
}

#[test]
fn library_sha256_must_be_exactly_64_hex_digits() {
    let with_sha = |text: String| with(|v| v["library"]["sha256"] = json!(text));
    assert_ok(&with_sha(sha()), "64 hex digits");
    assert_err(
        &with_sha("a".repeat(63)),
        "library.sha256 must contain 64",
        "63 digits",
    );
    assert_err(
        &with_sha("a".repeat(65)),
        "library.sha256 must contain 64",
        "65 digits",
    );
    assert_err(
        &with_sha("g".repeat(64)),
        "library.sha256 must contain 64",
        "non-hex",
    );
}

#[test]
fn every_hashed_file_reference_needs_a_path_and_a_64_hex_digit_sha256() {
    fn install(locus: usize, value: &mut Value, reference: Value) {
        match locus {
            0 => value["uncertainty"] = json!({"covariance": reference}),
            1 => {
                value["uncertainty"] =
                    json!({"covariance": file_ref(), "unmodeled_table": reference});
            }
            2 => {
                value["uncertainty"] =
                    json!({"covariance": file_ref(), "unmodeled_evalspread": reference});
            }
            3 => value["radiological"] = json!({"table": reference}),
            4 => value["damage"] = json!({"table": reference}),
            5 => value["kerma"] = json!({"table": reference}),
            6 => value["photon"] = json!({"response": reference}),
            7 => value["fission_yields"] = json!({"files": [reference]}),
            8 => value["fission_yields"] = json!({"spontaneous": {"files": [reference]}}),
            9 => value["fission_yields"] = json!({"spontaneous": {"nubar_endf": reference}}),
            _ => value["fission_yields"] = json!({"spontaneous": {"nubar_table": reference}}),
        }
    }
    let needles = [
        "uncertainty.covariance requires a path",
        "uncertainty.unmodeled_table requires a path",
        "uncertainty.unmodeled_evalspread requires a path",
        "radiological.table requires a path",
        "damage.table requires a path",
        "kerma.table requires a path",
        "photon.response requires a path",
        "every fission_yields file requires a path",
        "every fission_yields.spontaneous file requires a path",
        "fission_yields.spontaneous.nubar_endf requires a path",
        "fission_yields.spontaneous.nubar_table requires a path",
    ];
    for (locus, needle) in needles.into_iter().enumerate() {
        let build = |reference: Value| {
            let mut value = base();
            install(locus, &mut value, reference);
            value
        };
        assert_ok(&build(file_ref()), needle);
        // exactly one of the three conditions is true in each bad reference
        assert_err(
            &build(json!({"path": "", "sha256": sha()})),
            needle,
            "empty path",
        );
        assert_err(
            &build(json!({"path": "x.bin", "sha256": "a".repeat(63)})),
            needle,
            "63-digit sha",
        );
        assert_err(
            &build(json!({"path": "x.bin", "sha256": "a".repeat(65)})),
            needle,
            "65-digit sha",
        );
        assert_err(
            &build(json!({"path": "x.bin", "sha256": "g".repeat(64)})),
            needle,
            "non-hex sha",
        );
    }
}

fn uncertainty_with(extra: Value) -> Value {
    let mut section = json!({"covariance": file_ref()});
    for (key, item) in extra.as_object().unwrap() {
        section[key] = item.clone();
    }
    with(|v| v["uncertainty"] = section)
}

#[test]
fn uncertainty_confidence_level_is_strictly_inside_zero_and_one() {
    for bad in [0.0, 1.0, -0.5, 1.5] {
        assert_err(
            &uncertainty_with(json!({"confidence_level": bad})),
            "confidence_level must be strictly between zero and one",
            "confidence",
        );
    }
    assert_ok(&uncertainty_with(json!({"confidence_level": 0.5})), "0.5");
}

#[test]
fn uncertainty_response_selectors_are_recognised_and_unique() {
    assert_ok(
        &uncertainty_with(json!({"responses": [
            "heat.total", "heat.alpha", "heat.beta", "heat.gamma",
            "activity:*", "activity.total", "activity:Fe56",
        ]})),
        "valid selectors",
    );
    for bad in ["activity:", "bogus", "heat"] {
        assert_err(
            &uncertainty_with(json!({"responses": [bad]})),
            "unknown uncertainty response selector",
            bad,
        );
    }
    assert_err(
        &uncertainty_with(json!({"responses": ["heat.total", "heat.total"]})),
        "duplicate uncertainty response selector",
        "duplicate",
    );
}

#[test]
fn uncertainty_top_counts_are_between_1_and_256() {
    for (key, needle) in [
        ("voi", "uncertainty.voi.top must be between 1 and 256"),
        ("isomer", "uncertainty.isomer.top must be between 1 and 256"),
        ("design", "uncertainty.design.top must be between 1 and 256"),
    ] {
        for bad in [0, 257] {
            assert_err(
                &uncertainty_with(json!({ (key): {"top": bad} })),
                needle,
                key,
            );
        }
        for good in [1, 256] {
            assert_ok(&uncertainty_with(json!({ (key): {"top": good} })), key);
        }
    }
}

#[test]
fn unmodeled_terms_are_nonnegative_and_one_source_only() {
    // zero is a valid declared term; a negative one is not
    let value = uncertainty_with(json!({"unmodeled_relative": -0.1}));
    assert_err(
        &value,
        "unmodeled_relative must be a finite value >= 0",
        "negative",
    );
    for good in [0.0, 0.1] {
        assert_ok(
            &uncertainty_with(json!({"unmodeled_relative": good})),
            "u >= 0",
        );
    }

    let table = |fallback: Value| json!({"unmodeled_table": {"path": "t.json", "sha256": sha(), "fallback": fallback}});
    assert_err(
        &uncertainty_with(table(json!(-0.1))),
        "unmodeled_table.fallback must be a finite value >= 0",
        "negative fallback",
    );
    for good in [0.0, 0.2] {
        assert_ok(&uncertainty_with(table(json!(good))), "fallback >= 0");
    }
    let empty_key = json!({"unmodeled_table": {"path": "t.json", "sha256": sha(), "key": ""}});
    assert_err(
        &uncertainty_with(empty_key),
        "unmodeled_table.key must be non-empty",
        "empty key",
    );

    // the evalspread source excludes each of the others on its own
    let spread = json!({"path": "s.json", "sha256": sha()});
    assert_ok(
        &uncertainty_with(json!({"unmodeled_evalspread": spread})),
        "evalspread alone",
    );
    assert_err(
        &uncertainty_with(json!({"unmodeled_evalspread": spread, "unmodeled_relative": 0.1})),
        "unmodeled_evalspread is mutually exclusive",
        "evalspread + relative",
    );
    assert_err(
        &uncertainty_with(json!({
            "unmodeled_evalspread": spread,
            "unmodeled_table": {"path": "t.json", "sha256": sha()},
        })),
        "unmodeled_evalspread is mutually exclusive",
        "evalspread + table",
    );
}

#[test]
fn damage_displacement_energies_are_element_symbols_with_positive_values() {
    let damage = |energies: Value| {
        with(|v| v["damage"] = json!({"table": file_ref(), "displacement_energy_eV": energies}))
    };
    assert_ok(&damage(json!({"Fe": 40.0})), "Fe 40 eV");
    for bad in [-1.0, 0.0] {
        assert_err(
            &damage(json!({"Fe": bad})),
            "displacement_energy_eV for 'Fe' must be finite and positive",
            "energy",
        );
    }
    // 'fe' parses as the element Fe but is not spelled as the symbol
    assert_err(
        &damage(json!({"fe": 40.0})),
        "key 'fe' is not an element symbol",
        "lower-case symbol",
    );
    assert_err(
        &damage(json!({"Fe56": 40.0})),
        "key 'Fe56' is not an element symbol",
        "nuclide key",
    );
}

#[test]
fn schedule_step_numbers_sit_on_the_right_side_of_zero() {
    // a zero-length step and zero rates are allowed
    assert_ok(&with(|v| v["schedule"][0]["dt"] = json!("0 s")), "dt 0");
    assert_ok(&with(|v| v["schedule"][0]["flux"] = json!(0.0)), "flux 0");
    assert_err(
        &with(|v| v["schedule"][0]["flux"] = json!(-1.0)),
        "schedule[0]: flux multiplier must be finite and nonnegative",
        "negative flux",
    );
    assert_err(
        &with(|v| v["schedule"][0]["dt"] = json!("-1 s")),
        "schedule[0]: dt",
        "negative dt",
    );
    for key in ["feed", "removal"] {
        assert_ok(
            &with(|v| v["schedule"][0][key] = json!({"Co60": 0.0})),
            "zero rate",
        );
        assert_ok(
            &with(|v| v["schedule"][0][key] = json!({"Co60": 1.0e-6})),
            "positive rate",
        );
        assert_err(
            &with(|v| v["schedule"][0][key] = json!({"Co60": -1.0})),
            &format!("schedule {key} rate for 'Co60' must be finite and nonnegative"),
            key,
        );
    }
}

#[test]
fn options_numbers_sit_on_the_right_side_of_zero() {
    // screen bound
    let screen =
        |bound: f64| with(|v| v["options"] = json!({"screen": {"bmin_atoms_per_g": bound}}));
    assert_ok(&screen(0.0), "screen 0");
    assert_ok(&screen(1.0e-6), "screen positive");
    assert_err(
        &screen(-1.0),
        "options.screen.bmin_atoms_per_g must be finite and nonnegative",
        "screen negative",
    );
    // a screen certificate needs rate pruning
    for prune in ["reach", "none"] {
        let value = with(|v| {
            v["options"] = json!({"screen": {"bmin_atoms_per_g": 0.0}, "prune": prune});
        });
        assert_err(&value, "options.screen requires prune 'rate'", prune);
    }
    assert_ok(
        &with(|v| v["options"] = json!({"screen": {"bmin_atoms_per_g": 0.0}, "prune": "rate"})),
        "screen with rate pruning",
    );

    // global pruning bound and temperature
    for (key, needle) in [
        (
            "bmin_atoms_per_g",
            "options.bmin_atoms_per_g must be finite and nonnegative",
        ),
        (
            "temperature_K",
            "options.temperature_K must be finite and nonnegative",
        ),
    ] {
        assert_ok(&with(|v| v["options"] = json!({ (key): 0.0 })), key);
        assert_ok(&with(|v| v["options"] = json!({ (key): 2.0 })), key);
        assert_err(
            &with(|v| v["options"] = json!({ (key): -1.0 })),
            needle,
            key,
        );
    }

    // scale factors are positive
    for (options, needle) in [
        (
            json!({"rate_scale": {"0": -1.0}}),
            "options.rate_scale['0'] must be finite and positive",
        ),
        (
            json!({"decay_scale": {"Mn56": -1.0}}),
            "options.decay_scale['Mn56'] must be finite and positive",
        ),
        (
            json!({"yield_scale": {"Mn56:Co60": -1.0}}),
            "options.yield_scale['Mn56:Co60'] must be finite and positive",
        ),
    ] {
        assert_err(&with(|v| v["options"] = options.clone()), needle, needle);
    }
    for options in [
        json!({"rate_scale": {"0": 2.0}}),
        json!({"decay_scale": {"Mn56": 2.0}}),
        json!({"yield_scale": {"Mn56:Co60": 2.0}}),
    ] {
        assert_ok(&with(|v| v["options"] = options.clone()), "positive scale");
    }
}

#[test]
fn fixed_dilution_needs_a_strictly_positive_sigma0() {
    let shielding = |sigma0: f64| {
        with(|v| {
            v["self_shielding"] = json!({
                "table": file_ref(),
                "dilution": "fixed",
                "sigma0_b": sigma0,
            });
        })
    };
    assert_ok(&shielding(0.1), "sigma0 0.1");
    assert_err(
        &shielding(0.0),
        "requires a positive finite sigma0_b",
        "sigma0 0",
    );
    assert_err(
        &shielding(-1.0),
        "requires a positive finite sigma0_b",
        "sigma0 -1",
    );
}

#[test]
fn spectrum_flux_boundary_and_total_rules() {
    // custom boundaries must strictly ascend
    for bounds in [json!([2.0, 1.0]), json!([1.0, 1.0])] {
        let value = with(|v| v["spectrum"]["boundaries_eV"] = bounds.clone());
        assert_err(
            &value,
            "boundaries_eV must be finite and strictly ascending",
            "bounds",
        );
    }
    // group fluxes are nonnegative; zero is allowed
    assert_err(
        &with(|v| v["spectrum"]["flux_per_group"] = json!([-1.0])),
        "group fluxes must be finite and nonnegative",
        "negative flux",
    );
    assert_ok(
        &with(|v| v["spectrum"]["flux_per_group"] = json!([0.0])),
        "zero flux",
    );
    // relative errors are nonnegative; zero is allowed
    assert_ok(
        &with(|v| v["spectrum"]["relative_error"] = json!([0.0])),
        "zero relative error",
    );
    // the declared total is nonnegative; zero is allowed
    assert_err(
        &with(|v| v["spectrum"]["total"] = json!(-1.0)),
        "spectrum.total must be finite and nonnegative",
        "negative total",
    );
    assert_ok(&with(|v| v["spectrum"]["total"] = json!(0.0)), "zero total");
}

#[test]
fn refined_named_structures_multiply_the_group_count() {
    // fispact-709 refined by 2 has 1418 groups: a product, not a quotient
    let refined = |groups: usize| {
        with(|v| {
            v["spectrum"] = json!({
                "structure": "fispact-709x2",
                "flux_per_group": vec![1.0; groups],
            });
        })
    };
    assert_ok(&refined(1418), "709x2 with 1418 values");
    assert_err(
        &refined(709),
        "fispact-709x2 requires 1418 flux values, got 709",
        "709x2 with 709 values",
    );

    // the charged-particle grid fispact-162 refined by 2 has 324 groups
    let charged = |groups: usize| {
        with(|v| {
            v["projectile"] = json!("proton");
            v["options"] = json!({"temperature_K": 0.0});
            v["spectrum"] = json!({
                "structure": "fispact-162x2",
                "flux_per_group": vec![1.0; groups],
            });
        })
    };
    assert_ok(&charged(324), "162x2 with 324 values");
    assert_err(
        &charged(162),
        "fispact-162x2 requires 324 flux values, got 162",
        "162x2 with 162 values",
    );
}

#[test]
fn custom_photon_group_boundaries_need_two_ascending_nonnegative_edges() {
    let custom = |bounds: Value| {
        with(|v| v["photon"] = json!({"group_structure": "custom", "group_boundaries_eV": bounds}))
    };
    let needle = "photon.group_boundaries_eV must be finite, nonnegative and strictly increasing";
    // exactly two edges, starting at zero, is the smallest valid structure
    assert_ok(&custom(json!([0.0, 1.0])), "[0, 1]");
    assert_ok(&custom(json!([1.0, 2.0, 3.0])), "[1, 2, 3]");
    assert_err(&custom(json!([1.0])), needle, "one edge");
    assert_err(&custom(json!([-1.0, 1.0])), needle, "negative first edge");
    assert_err(&custom(json!([2.0, 1.0])), needle, "descending");
    assert_err(&custom(json!([1.0, 1.0])), needle, "repeated edge");
}

#[test]
fn photon_scalars_sit_on_the_right_side_of_zero() {
    assert_ok(
        &with(|v| v["photon"] = json!({"build_up_factor": 1.5})),
        "build-up 1.5",
    );
    for bad in [-1.0, 0.0] {
        assert_err(
            &with(|v| v["photon"] = json!({"build_up_factor": bad})),
            "photon.build_up_factor must be positive",
            "build-up",
        );
    }
    // the gamma-constant cutoff may be zero but not negative
    for good in [0.0, 1.0e4] {
        assert_ok(
            &with(|v| v["photon"] = json!({"gamma_constant_cutoff_eV": good})),
            "cutoff >= 0",
        );
    }
    assert_err(
        &with(|v| v["photon"] = json!({"gamma_constant_cutoff_eV": -1.0})),
        "photon.gamma_constant_cutoff_eV must be nonnegative",
        "negative cutoff",
    );
    // point-source air density is positive
    let point = |density: f64| {
        with(|v| {
            v["photon"] =
                json!({"point_source": {"distance_m": 1.0, "air_density_g_cm3": density}});
        })
    };
    assert_ok(&point(1.2e-3), "air density");
    assert_err(
        &point(-1.0),
        "photon.point_source.air_density_g_cm3 must be positive",
        "negative air density",
    );
}

#[test]
fn fission_yield_energy_and_default_settings_rules() {
    let yields = |block: Value| with(|v| v["fission_yields"] = block);
    let files = || json!([file_ref()]);

    // a fixed energy may be zero but not negative
    for good in [0.0, 1.0e6] {
        assert_ok(
            &yields(json!({"files": files(), "energy": "fixed", "fixed_energy_eV": good})),
            "fixed energy >= 0",
        );
    }
    assert_err(
        &yields(json!({"files": files(), "energy": "fixed", "fixed_energy_eV": -1.0})),
        "fission_yields.fixed_energy_eV must be finite and nonnegative",
        "negative fixed energy",
    );

    // rate_weighted conflicts only with the fission_yields uncertainty channel
    let rate_weighted = |channels: Value| {
        with(|v| {
            v["fission_yields"] = json!({"files": files(), "energy": "rate_weighted"});
            v["uncertainty"] = json!({"covariance": file_ref(), "channels": channels});
        })
    };
    assert_err(
        &rate_weighted(json!(["fission_yields"])),
        "cannot be combined with the fission_yields uncertainty channel",
        "rate_weighted + fission_yields channel",
    );
    assert_err(
        &rate_weighted(json!(["cross_section_mf33", "fission_yields"])),
        "cannot be combined with the fission_yields uncertainty channel",
        "rate_weighted + two channels",
    );
    assert_ok(
        &rate_weighted(json!(["cross_section_mf33"])),
        "rate_weighted + mf33",
    );
    assert_ok(
        &rate_weighted(json!(["decay_constants"])),
        "rate_weighted + decay",
    );

    // without yield files each non-default setting alone is refused
    let needle = "empty fission_yields.files requires the default energy settings";
    assert_ok(&yields(json!({})), "all defaults");
    for block in [
        json!({"energy": "rate_weighted"}),
        json!({"yields": "cumulative"}),
        json!({"parents": {"include": ["U235"]}}),
    ] {
        assert_err(&yields(block.clone()), needle, &block.to_string());
    }
}

fn overrides_with(uncertainty: Option<Value>, items: Value) -> Value {
    with(|v| {
        if let Some(section) = uncertainty {
            v["uncertainty"] = section;
        }
        v["overrides"] = items;
    })
}

#[test]
fn override_reaction_number_and_uncertainty_values_are_range_checked() {
    // cross-section overrides name a positive ENDF reaction number
    for mt in [0, -5] {
        let item = json!({"nuclide": "Fe56", "kind": "cross_section", "mt": mt, "value": 1.0});
        assert_err(
            &overrides_with(None, json!([item])),
            "mt must be a positive ENDF reaction number",
            "mt",
        );
    }
    let item = json!({"nuclide": "Fe56", "kind": "cross_section", "mt": 1, "value": 1.0});
    assert_ok(&overrides_with(None, json!([item])), "mt 1");

    // relative standard uncertainties are nonnegative; zero is allowed
    let section = json!({
        "covariance": file_ref(),
        "channels": ["cross_section_mf33", "decay_constants"],
    });
    let xs = |value: f64| json!({"nuclide": "Fe56", "kind": "cross_section_uncertainty", "mt": 102, "value": value});
    let hl =
        |value: f64| json!({"nuclide": "Co60", "kind": "half_life_uncertainty", "value": value});
    let needle = "value must be a nonnegative relative standard uncertainty";
    for good in [0.0, 0.1] {
        assert_ok(
            &overrides_with(Some(section.clone()), json!([xs(good), hl(good)])),
            "uncertainty >= 0",
        );
    }
    assert_err(
        &overrides_with(Some(section.clone()), json!([xs(-0.1)])),
        needle,
        "xs",
    );
    assert_err(
        &overrides_with(Some(section), json!([hl(-0.1)])),
        needle,
        "hl",
    );
}

#[test]
fn uncertainty_overrides_need_their_own_channel_requested() {
    let hl = json!({"nuclide": "Co60", "kind": "half_life_uncertainty", "value": 0.1});
    let xs = json!({
        "nuclide": "Fe56", "kind": "cross_section_uncertainty", "mt": 102, "value": 0.1,
    });
    let needle = |channel: &str| format!("requesting the {channel} channel");

    // default channels (empty) request the MF=33 cross-section channel only
    let default_channels = json!({"covariance": file_ref()});
    assert_ok(
        &overrides_with(Some(default_channels.clone()), json!([xs])),
        "xs with default channels",
    );
    assert_err(
        &overrides_with(Some(default_channels), json!([hl])),
        &needle("decay_constants"),
        "hl with default channels",
    );

    // a named channel list requests exactly the channels it names
    let decay_only = json!({"covariance": file_ref(), "channels": ["decay_constants"]});
    assert_ok(
        &overrides_with(Some(decay_only.clone()), json!([hl])),
        "hl with decay_constants",
    );
    assert_err(
        &overrides_with(Some(decay_only), json!([xs])),
        &needle("cross_section_mf33"),
        "xs with decay_constants only",
    );
    let flux_only = json!({"covariance": file_ref(), "channels": ["flux"]});
    let value = with(|v| {
        v["spectrum"]["relative_error"] = json!([0.1]);
        v["uncertainty"] = flux_only;
        v["overrides"] = json!([xs]);
    });
    assert_err(&value, &needle("cross_section_mf33"), "xs with flux only");

    // no uncertainty section at all
    assert_err(
        &overrides_with(None, json!([hl])),
        &needle("decay_constants"),
        "hl without uncertainty",
    );
}
