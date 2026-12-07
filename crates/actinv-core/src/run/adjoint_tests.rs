//! Reverse-mode band propagation on a synthetic chain Fe56 -> Fe57 -> Co57 -> Ni57 with the flux
//! channel (no covariance file needed): the adjoint sweep must reproduce the forward tangents' band,
//! over irradiation, cooling and partition steps.
use super::*;
use std::collections::HashSet;

const TARGET: (i32, i32) = (26_056, 0);
const FE57: (i32, i32) = (26_057, 0);
const CO57: (i32, i32) = (27_057, 0);
const NI57: (i32, i32) = (28_057, 0);

fn nuclide(
    za: (i32, i32),
    half_life: f64,
    modes: &[(f64, f64)],
    energies: &[f64],
) -> decay::Nuclide {
    decay::Nuclide {
        mat: 0,
        za: za.0,
        awr: f64::from(za.0 % 1000),
        liso: za.1,
        nst: if half_life > 0.0 { 0 } else { 1 },
        half_life,
        d_half_life: 0.0,
        energies: energies.to_vec(),
        modes: modes
            .iter()
            .map(|&(rtyp, br)| decay::Mode {
                rtyp,
                rfs: 0.0,
                q: 0.0,
                dq: 0.0,
                br,
                dbr: 0.0,
            })
            .collect(),
        spectra: Vec::new(),
    }
}

fn nuclides() -> HashMap<(i32, i32), decay::Nuclide> {
    HashMap::from([
        (TARGET, nuclide(TARGET, 0.0, &[], &[])),
        (
            FE57,
            nuclide(
                FE57,
                5.0e3,
                &[(1.0, 1.0)],
                &[1.0e5, 0.0, 2.0e5, 0.0, 0.0, 0.0],
            ),
        ),
        (
            CO57,
            nuclide(
                CO57,
                8.0e3,
                &[(1.0, 1.0)],
                &[3.0e5, 0.0, 1.0e5, 0.0, 5.0e4, 0.0],
            ),
        ),
        (NI57, nuclide(NI57, 0.0, &[], &[])),
    ])
}

fn synthetic_prepared(spec: &Spec) -> PreparedRun {
    let lib = library::Library {
        rows: vec![
            library::Row {
                target: 0,
                mt: 1,
                zap: -1,
                lfs: 0,
                lmf: 0,
            },
            library::Row {
                target: 0,
                mt: 102,
                zap: FE57.0,
                lfs: 0,
                lmf: -1,
            },
        ],
        sig: vec![1.0, 2.0, 3.0, 4.0, 1.0, 2.0, 3.0, 4.0],
        ngroups: 4,
        bounds: vec![1.0, 2.0, 3.0, 4.0, 5.0],
    };
    let nuclides = nuclides();
    let chain = chain::build(&nuclides);
    PreparedRun {
        library_path: "synthetic.npz".into(),
        library_sha_declared: None,
        library_sha: "0".repeat(64),
        index_path: "synthetic_index.json".into(),
        index_sha: "0".repeat(64),
        index: serde_json::json!({}),
        library: ActivationLibrary::Dense(lib),
        library_targets: vec![TARGET],
        decay_primary: "synthetic.dat".into(),
        decay_primary_sha: "0".repeat(64),
        decay_fallback: None,
        decay_fallback_sha: None,
        decay_overrides_sha: None,
        decay_overrides_applied: Vec::new(),
        nuclides,
        decay_fallback_keys: HashSet::new(),
        chain,
        gas_missing_light_states: Vec::new(),
        decay_nuclides_from_fallback: 0,
        photon_options: PhotonOptions::default(),
        response: None,
        response_sha: None,
        fission_options: FissionYieldOptions::default(),
        fission_yields: HashMap::new(),
        fission_yield_inputs: Vec::new(),
        spontaneous: None,
        projectile: Projectile::Neutron,
        library_group_structure: None,
        temperature_K: Kelvin::new(293.6).expect("293.6 K is valid"),
        uncertainty_options: spec.uncertainty.clone(),
        covariance: None,
        unmodeled_table: None,
        unmodeled_evalspread: None,
        radiological: None,
        damage: None,
        shielding: None,
        step_libraries: Vec::new(),
        uncertainty_rows: Mutex::default(),
    }
}

fn spec_with(method: &str, schedule: serde_json::Value) -> Spec {
    serde_json::from_value(serde_json::json!({
        "spec": "actinv-spec-1",
        "library": {"path": "synthetic.npz"},
        "decay": {"primary": "synthetic.dat"},
        "material": {"mass_g": 1.0, "basis": "wt_percent", "composition": {"Fe56": 100.0}},
        "spectrum": {"structure": "custom", "boundaries_eV": [1.0, 2.0, 3.0, 4.0, 5.0],
                     "flux_per_group": [1.0e17, 2.0e17, 3.0e17, 4.0e17], "descending": false,
                     "relative_error": [0.05, 0.10, 0.03, 0.07]},
        "schedule": schedule,
        "options": {"mode": "coupled", "prune": "none"},
        "uncertainty": {"channels": ["flux"], "sensitivity_method": method}
    }))
    .expect("synthetic uncertainty spec parses")
}

fn run_method(method: &str, schedule: &serde_json::Value) -> RunResult {
    run_spec(&spec_with(method, schedule.clone()))
}

fn run_spec(spec: &Spec) -> RunResult {
    let prepared = synthetic_prepared(spec);
    let physical = spec.physical_inputs().expect("physical inputs resolve");
    let mut profiler = RunProfiler::disabled();
    prepared
        .run_started_profiled(
            spec,
            &physical,
            "test",
            std::time::Instant::now(),
            &mut profiler,
            None,
            None,
        )
        .expect("run succeeds")
}

fn close(adjoint: f64, forward: f64, scale: f64, what: &str) {
    assert!(
        (adjoint - forward).abs() <= 1.0e-9 * scale.max(f64::MIN_POSITIVE),
        "{what}: adjoint {adjoint} vs forward {forward} (scale {scale})"
    );
}

fn assert_methods_agree(schedule: serde_json::Value) {
    let forward = run_method("forward", &schedule);
    let adjoint = run_method("adjoint", &schedule);
    assert!(forward.ledger["uncertainty"]
        .get("sensitivity_method")
        .is_none());
    assert_eq!(
        adjoint.ledger["uncertainty"]["sensitivity_method"],
        "adjoint"
    );
    assert_eq!(forward.steps.len(), adjoint.steps.len());
    let mut compared_nonzero = 0usize;
    for (step, (f_step, a_step)) in forward.steps.iter().zip(&adjoint.steps).enumerate() {
        let f_unc = f_step.uncertainty.as_ref().expect("forward band");
        let a_unc = a_step.uncertainty.as_ref().expect("adjoint band");
        assert_eq!(
            f_unc.responses.keys().collect::<Vec<_>>(),
            a_unc.responses.keys().collect::<Vec<_>>()
        );
        // nominal states do not depend on the method
        assert_eq!(f_step.total_atoms_per_g, a_step.total_atoms_per_g);
        for (name, f_band) in &f_unc.responses {
            let a_band = &a_unc.responses[name];
            assert_eq!(f_band.nominal, a_band.nominal, "step {step} {name}");
            assert_eq!(
                f_band.flux_sensitivities.len(),
                a_band.flux_sensitivities.len()
            );
            let scale = f_band
                .flux_sensitivities
                .iter()
                .map(|s| s.value.abs())
                .fold(0.0_f64, f64::max);
            for (f, a) in f_band
                .flux_sensitivities
                .iter()
                .zip(&a_band.flux_sensitivities)
            {
                close(
                    a.value,
                    f.value,
                    scale,
                    &format!("step {step} {name} sensitivity"),
                );
                if f.value != 0.0 {
                    compared_nonzero += 1;
                }
            }
            if let (Some(f), Some(a)) = (
                f_band.combined_standard_uncertainty,
                a_band.combined_standard_uncertainty,
            ) {
                close(a, f, f, &format!("step {step} {name} standard uncertainty"));
            }
            if let (Some(f), Some(a)) = (
                f_band.flux_fully_correlated_bound,
                a_band.flux_fully_correlated_bound,
            ) {
                close(a, f, f, &format!("step {step} {name} correlated bound"));
            }
        }
    }
    assert!(
        compared_nonzero > 0,
        "the fixture produced no nonzero sensitivity"
    );
}

#[test]
fn adjoint_band_matches_forward_over_irradiation_and_cooling() {
    assert_methods_agree(serde_json::json!([
        {"dt": "1000 s", "flux": 1.0},
        {"dt": "2000 s", "flux": 2.0},
        {"dt": "3000 s", "flux": 0.0}
    ]));
}

#[test]
fn adjoint_band_matches_forward_across_a_partition_step() {
    assert_methods_agree(serde_json::json!([
        {"dt": "1000 s", "flux": 1.0},
        {"dt": "1000 s", "flux": 0.0, "partition": {"Fe": 0.5}},
        {"dt": "2000 s", "flux": 1.5}
    ]));
}

#[test]
fn response_weights_reproduce_tangent_value() {
    let nuclides = nuclides();
    let chain = chain::build(&nuclides);
    let states = chain.keys.len() + 2;
    let keep: Vec<usize> = (0..states).collect();
    let positions: Vec<usize> = (0..states).collect();
    let tangent: Vec<f64> = (0..states)
        .map(|k| ((k as f64 + 1.0) * 0.731).sin() * 1.0e3)
        .collect();
    for response in [
        "heat.total",
        "heat.alpha",
        "heat.beta",
        "heat.gamma",
        "activity.total",
        "activity:Fe57",
        "activity:Co57",
        "activity:Fe56",
        "activity:Zz999",
    ] {
        let expected = tangent_value(&tangent, response, &keep, &positions, &chain, &nuclides);
        let weighted: f64 = response_weights(response, &keep, &positions, &chain, &nuclides)
            .iter()
            .map(|&(index, weight)| weight * tangent[index])
            .sum();
        let scale = expected.abs().max(weighted.abs()).max(1.0e-300);
        assert!(
            (expected - weighted).abs() <= 1.0e-14 * scale,
            "{response}: {expected} vs {weighted}"
        );
    }
}

#[test]
fn counted_lists_hold_the_full_lists_counted_entries() {
    let schedule = serde_json::json!([{"dt": "1 d", "flux": 1.0}, {"dt": "2 d", "flux": 0.0}]);
    let mut counted_spec = spec_with("forward", schedule.clone());
    counted_spec
        .uncertainty
        .as_mut()
        .expect("uncertainty block")
        .sensitivity_lists = SensitivityLists::Counted;
    let counted = run_spec(&counted_spec);
    let full = run_method("forward", &schedule);
    for (f_step, c_step) in full.steps.iter().zip(&counted.steps) {
        let (Some(f_unc), Some(c_unc)) = (&f_step.uncertainty, &c_step.uncertainty) else {
            continue;
        };
        for (name, f_band) in &f_unc.responses {
            let c_band = &c_unc.responses[name];
            let expected: Vec<f64> = f_band
                .flux_sensitivities
                .iter()
                .filter(|record| crate::uncertainty::counts_for_band(record.value, f_band.nominal))
                .map(|record| record.value)
                .collect();
            let written: Vec<f64> = c_band.flux_sensitivities.iter().map(|r| r.value).collect();
            assert_eq!(written, expected, "{name}");
            assert_eq!(c_band.total_parameters, f_band.total_parameters);
            assert_eq!(c_band.coverage, f_band.coverage);
            assert_eq!(
                c_band.combined_standard_uncertainty,
                f_band.combined_standard_uncertainty
            );
        }
    }
    assert_eq!(
        counted.ledger["uncertainty"]["sensitivity_lists"],
        "counted"
    );
    assert!(full.ledger["uncertainty"]
        .get("sensitivity_lists")
        .is_none());
    let serialized = serde_json::to_value(counted_spec.uncertainty.as_ref().expect("block"))
        .expect("options serialize");
    assert_eq!(serialized["sensitivity_lists"], "counted");
    let default = serde_json::to_value(spec_with("forward", schedule).uncertainty.expect("block"))
        .expect("options serialize");
    assert!(default.get("sensitivity_lists").is_none());
}

#[test]
fn auto_takes_the_forward_method_while_the_adjoint_is_unqualified() {
    let schedule = serde_json::json!([{"dt": "1 d", "flux": 1.0}, {"dt": "2 d", "flux": 0.0}]);
    let auto = run_method("auto", &schedule);
    let forward = run_method("forward", &schedule);
    assert!(auto.ledger["uncertainty"]
        .get("sensitivity_method")
        .is_none());
    let bands = |result: &RunResult| {
        result
            .steps
            .iter()
            .map(|step| serde_json::to_value(&step.uncertainty).expect("band serializes"))
            .collect::<Vec<_>>()
    };
    assert_eq!(bands(&auto), bands(&forward));
}

#[test]
fn sensitivity_method_is_omitted_when_default_and_serialized_otherwise() {
    let spec = spec_with("auto", serde_json::json!([{"dt": "1 s", "flux": 1.0}]));
    let options = spec.uncertainty.expect("uncertainty block");
    assert_eq!(options.sensitivity_method, SensitivityMethod::Auto);
    let serialized = serde_json::to_value(&options).expect("options serialize");
    assert!(serialized.get("sensitivity_method").is_none());
    let forced = UncertaintyOptions {
        sensitivity_method: SensitivityMethod::Adjoint,
        ..options
    };
    assert_eq!(
        serde_json::to_value(&forced).expect("options serialize")["sensitivity_method"],
        "adjoint"
    );
}

#[test]
fn auto_rule_compares_the_two_solve_counts() {
    let listed = |n: usize| -> Vec<String> { (0..n).map(|i| format!("activity:X{i}")).collect() };
    // the bracket: 5 responses, 3 steps, 13,265 tangents
    assert!(auto_prefers_adjoint(13_265, 3, &listed(5), 283));
    // R (S + 1) = 2 T exactly keeps forward; one fewer response takes the adjoint
    assert!(!auto_prefers_adjoint(10, 4, &listed(4), 0));
    assert!(auto_prefers_adjoint(10, 4, &listed(3), 0));
    // an empty list or activity:* counts the tracked states plus five
    assert!(!auto_prefers_adjoint(100, 9, &[], 15));
    assert!(auto_prefers_adjoint(100, 8, &[], 15));
    assert!(!auto_prefers_adjoint(
        100,
        9,
        &["activity:*".to_owned(), "heat.total".to_owned()],
        15
    ));
    // no tangents: forward
    assert!(!auto_prefers_adjoint(0, 1, &listed(1), 0));
}
