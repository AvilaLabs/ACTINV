use super::{parse_duration, Spec, Spectrum, SpectrumRebin};
use proptest::prelude::*;
use serde_json::{json, Value};

const SECONDS_PER_UNIT: [(&str, f64); 18] = [
    ("s", 1.0),
    ("sec", 1.0),
    ("secs", 1.0),
    ("second", 1.0),
    ("seconds", 1.0),
    ("m", 60.0),
    ("min", 60.0),
    ("minutes", 60.0),
    ("h", 3600.0),
    ("hr", 3600.0),
    ("hours", 3600.0),
    ("d", 86400.0),
    ("day", 86400.0),
    ("days", 86400.0),
    ("y", 365.25 * 86400.0),
    ("yr", 365.25 * 86400.0),
    ("year", 365.25 * 86400.0),
    ("years", 365.25 * 86400.0),
];

fn minimal_spec() -> Value {
    json!({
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

const REAL_KEYS: [&str; 16] = [
    "spec",
    "library",
    "decay",
    "material",
    "spectrum",
    "schedule",
    "options",
    "photon",
    "fission_yields",
    "uncertainty",
    "radiological",
    "damage",
    "self_shielding",
    "summary",
    "pathways",
    "overrides",
];

const POINTERS: [&str; 13] = [
    "/spec",
    "/library/path",
    "/decay/primary",
    "/material/basis",
    "/material/composition",
    "/material/composition/FE",
    "/spectrum/structure",
    "/spectrum/boundaries_eV",
    "/spectrum/flux_per_group",
    "/schedule",
    "/schedule/0",
    "/schedule/0/dt",
    "/schedule/0/flux",
];

fn arbitrary_json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(|number| json!(number)),
        (-1e12f64..1e12).prop_map(|number| json!(number)),
        "[ -~]{0,12}".prop_map(Value::String),
    ];
    leaf.prop_recursive(3, 24, 4, |inner| {
        let key = prop_oneof![
            proptest::sample::select(REAL_KEYS.to_vec()).prop_map(String::from),
            "[a-z_]{1,8}",
        ];
        prop_oneof![
            proptest::collection::vec(inner.clone(), 0..4).prop_map(Value::Array),
            proptest::collection::btree_map(key, inner, 0..4)
                .prop_map(|map| Value::Object(map.into_iter().collect())),
        ]
    })
}

fn descending_flux() -> impl Strategy<Value = Vec<f64>> {
    proptest::collection::vec(1e-3f64..1e9, 1..=24).prop_map(|mut flux| {
        flux.sort_by(|a, b| b.partial_cmp(a).unwrap());
        flux
    })
}

fn spectrum(flux: Vec<f64>, total: Option<f64>, descending: bool) -> Spectrum {
    Spectrum {
        structure: "custom".into(),
        flux_per_group: flux,
        total,
        boundaries_eV: None,
        descending,
        relative_error: None,
        rebin: None,
        wall_loading_MW_m2: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn duration_with_unit_parses_to_value_times_unit_seconds(
        exponent in -6.0f64..9.0,
        unit in 0..SECONDS_PER_UNIT.len(),
        upper in any::<bool>(),
        spaced in any::<bool>(),
    ) {
        let value = 10f64.powf(exponent);
        let (name, seconds) = SECONDS_PER_UNIT[unit];
        let name = if upper { name.to_uppercase() } else { name.to_owned() };
        let separator = if spaced { " " } else { "" };
        let text = format!("{value}{separator}{name}");
        let parsed = parse_duration(&text).expect("a value and a supported unit parse");
        let expected = value * seconds;
        prop_assert!((parsed - expected).abs() <= 1e-12 * expected, "'{text}' -> {parsed}, expected {expected}");
    }

    #[test]
    fn duration_parser_never_panics_on_any_text(text in ".*") {
        let _ = parse_duration(&text);
    }

    #[test]
    fn duration_parser_never_panics_on_duration_alphabet(text in "[0-9a-z .+-]{0,20}") {
        let _ = parse_duration(&text);
    }

    #[test]
    fn descending_flux_with_total_reverses_and_keeps_the_total(
        flux in descending_flux(),
        total in 1e-3f64..1e15,
    ) {
        let shape_sum: f64 = flux.iter().sum();
        let ascending = spectrum(flux.clone(), Some(total), true).ascending_flux();
        prop_assert_eq!(ascending.len(), flux.len());
        let sum: f64 = ascending.iter().sum();
        prop_assert!((sum - total).abs() <= 1e-12 * total, "sum {sum}, total {total}");
        let n = flux.len();
        for (i, value) in ascending.iter().enumerate() {
            let expected = total * flux[n - 1 - i] / shape_sum;
            prop_assert!((value - expected).abs() <= 1e-12 * expected, "group {i}: {value} vs {expected}");
        }
        // Highest-energy-first input becomes ascending-energy order: the reversed list is non-decreasing.
        prop_assert!(ascending.windows(2).all(|pair| pair[0] <= pair[1] * (1.0 + 1e-12)));
    }

    #[test]
    fn rebin_onto_a_covering_structure_conserves_total_flux(
        steps in proptest::collection::vec(0.05f64..1.0, 2..=9),
        flux in proptest::collection::vec(1e-3f64..1e6, 9),
        equal_energy in any::<bool>(),
    ) {
        let destination = actinv_data::groups::GroupStructure::fispact_709().unwrap().boundaries_ev;
        let low = destination[0];
        let high = destination[destination.len() - 1];
        let span = (high / low).ln();
        let total_steps: f64 = steps.iter().sum();
        let mut position = 0.0;
        let mut boundaries = vec![low * (0.01 * span).exp()];
        for step in &steps {
            position += step;
            boundaries.push(low * ((0.01 + 0.98 * position / total_steps) * span).exp());
        }
        let groups = boundaries.len() - 1;
        let source_flux = flux[..groups].to_vec();
        let mut supplied = spectrum(source_flux.clone(), None, false);
        supplied.structure = "fispact-709".into();
        supplied.boundaries_eV = Some(boundaries);
        supplied.rebin = Some(SpectrumRebin {
            convention: if equal_energy { "equal_energy" } else { "equal_lethargy" }.into(),
            emin_eV: None,
            emax_eV: None,
        });
        let (converted, _record) = supplied.resolved_flux("spectrum").expect("covered rebin succeeds");
        prop_assert_eq!(converted.len(), destination.len() - 1);
        let before: f64 = source_flux.iter().sum();
        let after: f64 = converted.iter().sum();
        prop_assert!((after - before).abs() <= 1e-9 * before, "{before} -> {after}");
        prop_assert!(converted.iter().all(|value| *value >= 0.0));
    }

    #[test]
    fn spec_parser_never_panics_on_arbitrary_text(text in ".*") {
        let _ = Spec::from_json(&text);
    }

    #[test]
    fn spec_parser_never_panics_on_random_json_with_real_keys(
        entries in proptest::collection::btree_map(
            proptest::sample::select(REAL_KEYS.to_vec()).prop_map(String::from),
            arbitrary_json(),
            0..8,
        ),
    ) {
        let document = Value::Object(entries.into_iter().collect());
        let _ = Spec::from_json(&document.to_string());
    }

    #[test]
    fn spec_parser_never_panics_on_a_mutated_valid_spec(
        pointer in 0..POINTERS.len(),
        replacement in proptest::option::of(arbitrary_json()),
        extra_key in "[a-z_]{1,8}",
        extra_value in arbitrary_json(),
    ) {
        let mut document = minimal_spec();
        let path = POINTERS[pointer];
        match replacement {
            Some(value) => {
                if let Some(slot) = document.pointer_mut(path) {
                    *slot = value;
                }
            }
            None => {
                let (parent, key) = path.rsplit_once('/').unwrap();
                if let Some(Value::Object(map)) = document.pointer_mut(parent) {
                    map.remove(key);
                }
            }
        }
        if let Value::Object(map) = &mut document {
            map.insert(extra_key, extra_value);
        }
        let _ = Spec::from_json(&document.to_string());
    }
}
