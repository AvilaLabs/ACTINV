//! FISPACT-II DEPLETION table on a synthetic chain run through the full per-step solve. The
//! radioactive target Fe56 (lambda 0.25 s^-1) has two reactions, MT102 at 1 b and MT16 at 2 b, so
//! under a 5e23 flux the channels remove it at 0.5 and 1.0 s^-1 and every product is stable; the
//! target is fed by nothing, so its population is the exact exponential of the total removal.
use super::*;
use std::collections::HashSet;

const TARGET: (i32, i32) = (26_056, 0);
const DAUGHTER: (i32, i32) = (27_056, 0);
const CAPTURE_PRODUCT: (i32, i32) = (26_057, 0);
const N2N_PRODUCT: (i32, i32) = (26_055, 0);
const LAMBDA: f64 = 0.25;
const RATE_CAPTURE: f64 = 0.5;
const RATE_N2N: f64 = 1.0;
const N0: f64 = 1.0e20;

fn stand_in(za: (i32, i32), half_life: f64) -> decay::Nuclide {
    let mut nuclide = decay::Nuclide {
        mat: 0,
        za: za.0,
        awr: f64::from(za.0 % 1000),
        liso: za.1,
        nst: if half_life > 0.0 { 0 } else { 1 },
        half_life,
        d_half_life: 0.0,
        energies: Vec::new(),
        modes: Vec::new(),
        spectra: Vec::new(),
    };
    if half_life > 0.0 {
        // beta-minus decay (RTYP 1.0) to the daughter, the whole branching
        nuclide.modes.push(decay::Mode {
            rtyp: 1.0,
            rfs: 0.0,
            q: 0.0,
            dq: 0.0,
            br: 1.0,
            dbr: 0.0,
        });
    }
    nuclide
}

fn library() -> library::Library {
    let row = |mt: i32, zap: i32, lfs: i32| library::Row {
        target: 0,
        mt,
        zap,
        lfs,
        lmf: if zap == -1 { 0 } else { -1 },
    };
    let mut sig = Vec::new();
    sig.extend([1.0; 8]); // MT102 loss row and product row
    sig.extend([2.0; 8]); // MT16 loss row and product row
    library::Library {
        rows: vec![
            row(102, -1, -1),
            row(102, CAPTURE_PRODUCT.0, 0),
            row(16, -1, -1),
            row(16, N2N_PRODUCT.0, 0),
        ],
        sig,
        ngroups: 4,
        bounds: vec![1.0, 2.0, 3.0, 4.0, 5.0],
    }
}

fn prepared(radioactive: bool) -> PreparedRun {
    let nuclides: HashMap<(i32, i32), decay::Nuclide> = HashMap::from([
        (
            TARGET,
            stand_in(
                TARGET,
                if radioactive {
                    std::f64::consts::LN_2 / LAMBDA
                } else {
                    0.0
                },
            ),
        ),
        (DAUGHTER, stand_in(DAUGHTER, 0.0)),
        (CAPTURE_PRODUCT, stand_in(CAPTURE_PRODUCT, 0.0)),
        (N2N_PRODUCT, stand_in(N2N_PRODUCT, 0.0)),
    ]);
    let chain = chain::build(&nuclides);
    PreparedRun {
        library_path: "synthetic.npz".into(),
        library_sha_declared: None,
        library_sha: "0".repeat(64),
        index_path: "synthetic_index.json".into(),
        index_sha: "0".repeat(64),
        index: serde_json::json!({}),
        library: ActivationLibrary::Dense(library()),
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
        uncertainty_options: None,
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

fn spec(mode: &str, summary: Option<serde_json::Value>) -> Spec {
    let mut value = serde_json::json!({
        "spec": "actinv-spec-1",
        "library": {"path": "synthetic.npz"},
        "decay": {"primary": "synthetic.dat"},
        "material": {"mass_g": 1.0, "basis": "atoms_per_g", "composition": {"Fe56": N0}},
        "spectrum": {"structure": "custom", "boundaries_eV": [1.0, 2.0, 3.0, 4.0, 5.0],
                     "flux_per_group": [1.25e23, 1.25e23, 1.25e23, 1.25e23],
                     "descending": false},
        "schedule": [
            {"dt": "1 s", "flux": 1.0},
            {"dt": "2 s", "flux": 0.5},
            {"dt": "3 s", "flux": 0.0},
        ],
        "options": {"mode": mode, "prune": "none"},
    });
    if let Some(summary) = summary {
        value["summary"] = summary;
    }
    serde_json::from_value(value).expect("synthetic depletion spec parses")
}

fn solve(spec: &Spec, prepared: &PreparedRun) -> RunResult {
    let physical = spec.physical_inputs().expect("physical inputs");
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
        .expect("synthetic depletion run succeeds")
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-9 * expected.abs().max(1e-300),
        "{actual} vs {expected}"
    );
}

fn table(result: &RunResult, step: usize) -> &crate::depletion::StepDepletion {
    result.steps[step]
        .summary
        .as_ref()
        .and_then(|summary| summary.depletion.as_ref())
        .expect("depletion table is present")
}

fn rate_of(nuclide: &crate::depletion::DepletionNuclide, channel: &str) -> Option<f64> {
    nuclide
        .channels
        .iter()
        .find(|entry| entry.channel == channel)
        .map(|entry| entry.rate_per_s)
}

#[test]
fn coupled_table_matches_the_analytic_depletion_channel_by_channel() {
    let spec = spec("coupled", Some(serde_json::json!({"depletion": true})));
    let result = solve(&spec, &prepared(true));
    assert_eq!(result.steps.len(), 3);
    // (flux multiplier, seconds) of the three steps
    let schedule = [(1.0, 1.0), (0.5, 2.0), (0.0, 3.0)];
    let mut expected_start = N0;
    for (step, (multiplier, seconds)) in schedule.into_iter().enumerate() {
        let step_table = table(&result, step);
        assert_eq!(step_table.model, "coupled");
        assert_eq!(step_table.nuclides.len(), 1);
        let nuclide = &step_table.nuclides[0];
        assert_eq!(nuclide.nuclide, "Fe56");
        let capture = RATE_CAPTURE * multiplier;
        let n2n = RATE_N2N * multiplier;
        let total = LAMBDA + capture + n2n;
        close(nuclide.removal_rate_per_s, total);
        close(rate_of(nuclide, "decay").unwrap(), LAMBDA);
        if multiplier > 0.0 {
            close(rate_of(nuclide, "MT102").unwrap(), capture);
            close(rate_of(nuclide, "MT16").unwrap(), n2n);
            assert_eq!(nuclide.channels.len(), 3);
        } else {
            assert!(rate_of(nuclide, "MT102").is_none());
            assert_eq!(nuclide.channels.len(), 1);
        }
        // shares sum to one and the ranking is descending
        let share_sum: f64 = nuclide.channels.iter().map(|channel| channel.share).sum();
        assert!((share_sum - 1.0).abs() < 1e-12, "{share_sum}");
        for channel in &nuclide.channels {
            close(channel.share, channel.rate_per_s / total);
        }
        assert!(nuclide
            .channels
            .windows(2)
            .all(|pair| pair[0].rate_per_s >= pair[1].rate_per_s));
        // atoms: the start is the previous end, the end the solver's own population
        let expected_end = expected_start * (-total * seconds).exp();
        close(nuclide.atoms_start_per_g, expected_start);
        close(nuclide.atoms_end_per_g, expected_end);
        let solved = result.steps[step]
            .inventory
            .iter()
            .find(|entry| entry.nuclide == "Fe56")
            .map_or(0.0, |entry| entry.atoms_per_g);
        assert_eq!(nuclide.atoms_end_per_g, solved);
        close(nuclide.depleted_atoms_per_g, expected_start - expected_end);
        close(
            nuclide.depleted_fraction,
            (expected_start - expected_end) / expected_start,
        );
        close(nuclide.cumulative_depleted_atoms_per_g, N0 - expected_end);
        close(
            nuclide.cumulative_depleted_fraction,
            (N0 - expected_end) / N0,
        );
        assert_eq!(nuclide.initial_atoms_per_g, N0);
        expected_start = expected_end;
    }
    // decay-only cooling step: the whole removal is decay
    let cooling = &table(&result, 2).nuclides[0];
    assert_eq!(cooling.channels[0].channel, "decay");
    assert_eq!(cooling.channels[0].kind, "decay");
    assert!((cooling.channels[0].share - 1.0).abs() < 1e-12);
    // no covariance in this run: no uncertainty keys at all
    let json = serde_json::to_value(table(&result, 0)).unwrap();
    let nuclide = &json["nuclides"][0];
    assert!(nuclide
        .get("removal_rate_relative_standard_uncertainty")
        .is_none());
    assert!(nuclide.get("uncertainty_covered_share").is_none());
    assert!(nuclide["channels"][0]
        .get("relative_standard_uncertainty")
        .is_none());
    assert_eq!(nuclide["channels"][0]["channel"], "MT16");
    assert_eq!(nuclide["channels"][0]["reaction"], "(n,2n)");
    // the request is recorded in the ledger and the certificate
    assert_eq!(result.ledger["depletion"]["requested"], true);
    assert_eq!(result.ledger["depletion"]["model"], "coupled");
    assert_eq!(result.ledger["depletion"]["uncertainty"], "none");
    assert!(result.certificate.get("depletion").is_some());
}

#[test]
fn trace_mode_depletes_the_reservoir_analytically_and_leaves_the_rest_alone() {
    let spec = spec("trace", Some(serde_json::json!({"depletion": true})));
    let result = solve(&spec, &prepared(false));
    assert_eq!(result.ledger["mode"], "trace");
    assert_eq!(result.ledger["depletion"]["model"], "trace_analytic");
    let first = &table(&result, 0);
    assert_eq!(first.model, "trace_analytic");
    let nuclide = &first.nuclides[0];
    close(nuclide.removal_rate_per_s, RATE_CAPTURE + RATE_N2N);
    close(nuclide.atoms_end_per_g, N0 * (-1.5f64).exp());
    close(nuclide.depleted_fraction, 1.0 - (-1.5f64).exp());
    // step 2 runs at half the flux for two seconds: another exp(-0.75 x 2)
    let second = &table(&result, 1).nuclides[0];
    close(second.atoms_start_per_g, nuclide.atoms_end_per_g);
    close(second.atoms_end_per_g, N0 * (-3.0f64).exp());
    close(second.cumulative_depleted_fraction, 1.0 - (-3.0f64).exp());
    // a stable target with the flux off has nothing left to remove it
    let cooling = &table(&result, 2).nuclides[0];
    assert!(cooling.channels.is_empty());
    assert_eq!(cooling.atoms_start_per_g, cooling.atoms_end_per_g);
    // the ordinary inventory table still holds the reservoir constant
    let summary = result.steps[0].summary.as_ref().unwrap();
    let reservoir = summary
        .nuclides
        .as_ref()
        .and_then(|rows| rows.iter().find(|row| row.nuclide == "Fe56"))
        .expect("Fe56 row");
    close(reservoir.atoms, N0);
}

#[test]
fn default_runs_carry_no_depletion_keys_and_the_rest_is_unchanged() {
    let without = solve(
        &spec("coupled", Some(serde_json::json!({}))),
        &prepared(true),
    );
    let explicit_off = solve(
        &spec("coupled", Some(serde_json::json!({"depletion": false}))),
        &prepared(true),
    );
    let with = solve(
        &spec("coupled", Some(serde_json::json!({"depletion": true}))),
        &prepared(true),
    );
    let plain = solve(&spec("coupled", None), &prepared(true));
    for result in [&without, &explicit_off] {
        assert!(result.ledger.get("depletion").is_none());
        assert!(result.certificate.get("depletion").is_none());
        for step in &result.steps {
            let summary = serde_json::to_value(step.summary.as_ref().unwrap()).unwrap();
            assert!(summary.get("depletion").is_none());
        }
    }
    assert!(plain.ledger.get("depletion").is_none());
    assert!(plain.certificate.get("depletion").is_none());
    assert!(plain.steps.iter().all(|step| step.summary.is_none()));
    // the opt-in key is the only difference from the same summary without it
    for (a, b) in without.steps.iter().zip(&explicit_off.steps) {
        assert_eq!(
            serde_json::to_value(a.summary.as_ref().unwrap()).unwrap(),
            serde_json::to_value(b.summary.as_ref().unwrap()).unwrap()
        );
    }
    for (a, b) in without.steps.iter().zip(&with.steps) {
        let mut stripped = serde_json::to_value(b.summary.as_ref().unwrap()).unwrap();
        stripped.as_object_mut().unwrap().remove("depletion");
        assert_eq!(
            serde_json::to_value(a.summary.as_ref().unwrap()).unwrap(),
            stripped
        );
        assert_eq!(a.inventory.len(), b.inventory.len());
        for (x, y) in a.inventory.iter().zip(&b.inventory) {
            assert_eq!(x.atoms_per_g, y.atoms_per_g);
        }
    }
}

#[test]
fn spec_option_parses_and_defaults_off() {
    let parsed: crate::spec::SummaryOptions =
        serde_json::from_value(serde_json::json!({})).unwrap();
    assert!(!parsed.depletion);
    // serialising the default leaves the key out, so existing specs keep their bytes
    let json = serde_json::to_value(&parsed).unwrap();
    assert!(json.get("depletion").is_none());
    let on: crate::spec::SummaryOptions =
        serde_json::from_value(serde_json::json!({"depletion": true})).unwrap();
    assert!(on.depletion);
    assert_eq!(serde_json::to_value(&on).unwrap()["depletion"], true);
}

// ---- P140 H1 regression tests (hardening pass) ----

/// The synthetic spec with a single step of `dt`, flux multiplier `flux` and a first-order
/// `removal` map, depletion on.
fn removal_spec(mode: &str, dt: &str, flux: f64, removal: serde_json::Value) -> Spec {
    let value = serde_json::json!({
        "spec": "actinv-spec-1",
        "library": {"path": "synthetic.npz"},
        "decay": {"primary": "synthetic.dat"},
        "material": {"mass_g": 1.0, "basis": "atoms_per_g", "composition": {"Fe56": N0}},
        "spectrum": {"structure": "custom", "boundaries_eV": [1.0, 2.0, 3.0, 4.0, 5.0],
                     "flux_per_group": [1.25e23, 1.25e23, 1.25e23, 1.25e23],
                     "descending": false},
        "schedule": [{"dt": dt, "flux": flux, "removal": removal}],
        "options": {"mode": mode, "prune": "none"},
        "summary": {"depletion": true},
    });
    serde_json::from_value(value).expect("synthetic removal spec parses")
}

/// The channels explain the whole removal: their rates sum to `removal_rate_per_s` and their
/// shares to one.
fn assert_channels_explain_removal(nuclide: &crate::depletion::DepletionNuclide) {
    assert!(
        !nuclide.channels.is_empty(),
        "no channel carries the removal (removal_rate_per_s {})",
        nuclide.removal_rate_per_s
    );
    let rates: f64 = nuclide.channels.iter().map(|c| c.rate_per_s).sum();
    close(rates, nuclide.removal_rate_per_s);
    let shares: f64 = nuclide.channels.iter().map(|c| c.share).sum();
    assert!((shares - 1.0).abs() < 1e-12, "{shares}");
}

#[test]
fn p140_dep_f1_removal_is_a_channel() {
    // Stable Fe56, flux off, scheduled first-order removal 1e-3 s^-1 for 1000 s. The state
    // falls by exp(-1); the matrix diagonal is exactly the declared removal.
    let spec = removal_spec(
        "coupled",
        "1000 s",
        0.0,
        serde_json::json!({"Fe56": 1.0e-3}),
    );
    let result = solve(&spec, &prepared(false));
    let nuclide = &table(&result, 0).nuclides[0];
    assert_eq!(nuclide.nuclide, "Fe56");
    close(nuclide.depleted_fraction, 1.0 - (-1.0f64).exp());
    close(nuclide.removal_rate_per_s, 1.0e-3);
    assert_channels_explain_removal(nuclide);
    assert!(nuclide.removal_rate_per_s.is_sign_positive());
}

#[test]
fn p140_dep_f1_removal_adds_to_decay_and_reaction_channels() {
    // Radioactive Fe56 under flux 1 (capture 0.5, n2n 1.0, decay 0.25) plus removal 0.1: the
    // diagonal is 1.85 and the table must say so; the state follows exp(-1.85 dt).
    let spec = removal_spec("coupled", "1 s", 1.0, serde_json::json!({"Fe56": 0.1}));
    let result = solve(&spec, &prepared(true));
    let nuclide = &table(&result, 0).nuclides[0];
    close(nuclide.atoms_end_per_g, N0 * (-1.85f64).exp());
    close(nuclide.removal_rate_per_s, 1.85);
    assert_channels_explain_removal(nuclide);
    // the table's own rate reproduces the solved depletion of this unfed nuclide
    let implied = (nuclide.atoms_start_per_g / nuclide.atoms_end_per_g).ln();
    close(implied, nuclide.removal_rate_per_s);
}

#[test]
fn p140_dep_f1_element_removal_is_a_channel() {
    let spec = removal_spec("coupled", "1000 s", 0.0, serde_json::json!({"Fe": 1.0e-3}));
    let result = solve(&spec, &prepared(false));
    let nuclide = &table(&result, 0).nuclides[0];
    close(nuclide.depleted_fraction, 1.0 - (-1.0f64).exp());
    close(nuclide.removal_rate_per_s, 1.0e-3);
    assert_channels_explain_removal(nuclide);
}

#[test]
fn p140_dep_negzero_cooling_step_removal_rate_is_positive_zero() {
    // Stable Fe56 in the flux-off third step has no channel: removal_rate_per_s is 0.0, not
    // -0.0, in the struct and in the serialised table.
    let spec = spec("coupled", Some(serde_json::json!({"depletion": true})));
    let result = solve(&spec, &prepared(false));
    let cooling = &table(&result, 2);
    let nuclide = &cooling.nuclides[0];
    assert!(nuclide.channels.is_empty());
    assert_eq!(nuclide.removal_rate_per_s, 0.0);
    assert!(
        nuclide.removal_rate_per_s.is_sign_positive(),
        "removal_rate_per_s is negative zero"
    );
    let json = serde_json::to_string(cooling).unwrap();
    assert!(!json.contains("-0.0"), "{json}");
}
