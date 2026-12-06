//! P125 end-to-end tests: a hand-built `PreparedRun` (as in `gas_prepared_tests`) run through the
//! real per-step solve. The fission count is checked against the analytic depletion of a nuclide
//! whose only loss is fission, and spontaneous-fission routing, count and neutron source against
//! the decay law of a pure spontaneous-fission parent. The multiplicity and yields are synthetic.
use super::*;
use std::collections::HashSet;

const FUEL: (i32, i32) = (92_235, 0);
const SF_PARENT: (i32, i32) = (98_252, 0);
const FRAGMENT_A: (i32, i32) = (54_140, 0);
const FRAGMENT_B: (i32, i32) = (38_094, 0);
const SF_HALF_LIFE_S: f64 = 1.0e6;

fn nuclide(za: (i32, i32), half_life: f64, modes: Vec<decay::Mode>) -> decay::Nuclide {
    decay::Nuclide {
        mat: 0,
        za: za.0,
        awr: f64::from(za.0 % 1000),
        liso: za.1,
        nst: if half_life > 0.0 { 0 } else { 1 },
        half_life,
        d_half_life: 0.0,
        energies: Vec::new(),
        modes,
        spectra: Vec::new(),
    }
}

fn spontaneous() -> PreparedSpontaneous {
    PreparedSpontaneous {
        yield_inputs: Vec::new(),
        // Two fragments of yield 1: two product atoms per fission.
        yields: HashMap::from([(
            SF_PARENT,
            BTreeMap::from([(FRAGMENT_A, 1.0), (FRAGMENT_B, 1.0)]),
        )]),
        nubar: BTreeMap::from([(SF_PARENT, (3.0, "test table".to_owned()))]),
        nubar_inputs: Vec::new(),
    }
}

/// The fuel (stable stand-in) has a fission row and a loss row of equal cross section, so all
/// its depletion is fission. The parent decays only by spontaneous fission.
fn prepared_run(spontaneous: Option<PreparedSpontaneous>) -> PreparedRun {
    let lib = library::Library {
        rows: vec![
            library::Row {
                target: 0,
                mt: 18,
                zap: 0,
                lfs: 0,
                lmf: 3,
            },
            library::Row {
                target: 0,
                mt: 1,
                zap: -1,
                lfs: 0,
                lmf: 3,
            },
        ],
        sig: vec![1.0; 2 * 4],
        ngroups: 4,
        bounds: vec![1.0, 2.0, 3.0, 4.0, 5.0],
    };
    let sf_mode = decay::Mode {
        rtyp: 6.0,
        rfs: 0.0,
        q: 0.0,
        dq: 0.0,
        br: 1.0,
        dbr: 0.0,
    };
    let nuclides: HashMap<(i32, i32), decay::Nuclide> = HashMap::from([
        (FUEL, nuclide(FUEL, 0.0, Vec::new())),
        (SF_PARENT, nuclide(SF_PARENT, SF_HALF_LIFE_S, vec![sf_mode])),
        (FRAGMENT_A, nuclide(FRAGMENT_A, 0.0, Vec::new())),
        (FRAGMENT_B, nuclide(FRAGMENT_B, 0.0, Vec::new())),
    ]);
    let chain = chain::build_with_spontaneous(
        &nuclides,
        spontaneous.as_ref().map(|prepared| &prepared.yields),
    );
    PreparedRun {
        library_path: "synthetic.npz".into(),
        library_sha_declared: None,
        library_sha: "0".repeat(64),
        index_path: "synthetic_index.json".into(),
        index_sha: "0".repeat(64),
        index: serde_json::json!({}),
        library: ActivationLibrary::Dense(lib),
        library_targets: vec![FUEL],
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
        spontaneous,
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

fn spec(composition: serde_json::Value, dt: &str, fission: serde_json::Value) -> Spec {
    serde_json::from_value(serde_json::json!({
        "spec": "actinv-spec-1",
        "library": {"path": "synthetic.npz"},
        "decay": {"primary": "synthetic.dat"},
        "material": {"mass_g": 1.0, "basis": "wt_percent", "composition": composition},
        "spectrum": {"structure": "custom", "boundaries_eV": [1.0, 2.0, 3.0, 4.0, 5.0],
                     "flux_per_group": [1.0e12, 1.0e12, 1.0e12, 1.0e12], "descending": false},
        "schedule": [{"dt": dt, "flux": 1.0}],
        "options": {"mode": "coupled", "prune": "none",
                    "outputs": ["inventory", "activity", "heat"], "fission": fission}
    }))
    .expect("synthetic fission spec parses")
}

fn run_prepared(spec: &Spec, prepared: &PreparedRun) -> RunResult {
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

fn atoms(step: &StepOut, name: &str) -> f64 {
    step.inventory
        .iter()
        .find(|entry| entry.nuclide == name)
        .map_or(0.0, |entry| entry.atoms_per_g)
}

fn close(got: f64, want: f64, rel: f64) {
    assert!(
        (got - want).abs() <= rel * want.abs(),
        "got {got}, want {want}"
    );
}

#[test]
fn induced_fission_count_equals_the_depletion_of_a_fission_only_nuclide() {
    // Collapsed rate k = 1 b x 4e12 cm^-2 s^-1 = 4e-12 /s; k * t = 1 over the step.
    let spec = spec(
        serde_json::json!({"U235": 100.0}),
        "2.5e11 s",
        serde_json::json!({}),
    );
    let result = run_prepared(&spec, &prepared_run(None));
    let step = &result.steps[0];
    let fission = step.fission.as_ref().expect("fission block");
    let count = fission.count.as_ref().expect("fission count block");
    assert!(fission.spontaneous_neutron_source.is_none());
    let n0 = count.initial_heavy_metal_atoms_per_g;
    // The fuel's only loss is fission, so fissions = initial - remaining atoms.
    close(
        count.neutron_induced_fissions_per_g,
        n0 - atoms(step, "U235"),
        1e-9,
    );
    close(
        count.neutron_induced_fissions_per_g,
        n0 * (1.0 - (-1.0f64).exp()),
        1e-9,
    );
    assert_eq!(count.spontaneous_fissions_per_g, 0.0);
    close(
        count.fissions_per_g,
        count.neutron_induced_fissions_per_g,
        1e-15,
    );
    close(
        count.burnup_percent.unwrap(),
        100.0 * (1.0 - (-1.0f64).exp()),
        1e-9,
    );
    // Pure U-235 is 1 g of heavy metal per gram of material: 1e-3 kg.
    close(
        count.burnup_MWd_per_kg_hm.unwrap(),
        count.fissions_per_g * 200.0e6 * EV / 8.64e10 / 1.0e-3,
        1e-12,
    );
    assert_eq!(count.energy_per_fission_MeV, 200.0);
    assert!(
        result.ledger["fission"]["heavy_metal_isotopes_without_mass"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn spontaneous_fission_routes_products_counts_fissions_and_sources_neutrons() {
    let spec = spec(
        serde_json::json!({"Cf252": 100.0}),
        "1e6 s",
        serde_json::json!({"energy_per_fission_MeV": 180.0}),
    );
    let result = run_prepared(&spec, &prepared_run(Some(spontaneous())));
    let step = &result.steps[0];
    let fission = step.fission.as_ref().expect("fission block");
    let count = fission.count.as_ref().expect("count block");
    let n0 = count.initial_heavy_metal_atoms_per_g;
    // One half-life of a pure SF parent: half the atoms decayed, each decay one fission.
    close(count.spontaneous_fissions_per_g, 0.5 * n0, 1e-9);
    assert!(count.neutron_induced_fissions_per_g <= 1e-12 * n0);
    close(count.burnup_percent.unwrap(), 50.0, 1e-9);
    assert_eq!(count.energy_per_fission_MeV, 180.0);
    // Two product atoms per fission, and nothing booked to leakage.
    close(atoms(step, "Xe140"), 0.5 * n0, 1e-9);
    close(atoms(step, "Sr94"), 0.5 * n0, 1e-9);
    assert!(step.leakage_atoms_per_g <= 1e-9 * n0);
    assert_eq!(result.ledger["spontaneous_fission_branches_to_leakage"], 0);
    // P140 Amendment E: the unmodelled-mode count is absent when zero.
    assert!(result
        .ledger
        .get("unmodelled_decay_branches_to_leakage")
        .is_none());
    assert_eq!(
        result.ledger["spontaneous_fission"]["routed_to_products"],
        serde_json::json!(["Cf252"])
    );
    assert_eq!(
        result.ledger["spontaneous_fission"]["uncovered_to_leakage"],
        serde_json::json!([])
    );
    // Neutron source: lambda * N(t) * nu-bar.
    let source = fission
        .spontaneous_neutron_source
        .as_ref()
        .expect("neutron source block");
    let lambda = std::f64::consts::LN_2 / SF_HALF_LIFE_S;
    close(source.neutrons_per_s_per_g, lambda * 0.5 * n0 * 3.0, 1e-9);
    close(
        source.by_nuclide["Cf252"],
        source.neutrons_per_s_per_g,
        1e-15,
    );
    assert_eq!(source.uncovered_sf_decays_per_s_per_g, 0.0);
}

#[test]
fn spontaneous_fission_without_yields_stays_on_leakage_but_is_still_counted() {
    let spec = spec(
        serde_json::json!({"Cf252": 100.0}),
        "1e6 s",
        serde_json::json!({}),
    );
    let result = run_prepared(&spec, &prepared_run(None));
    let step = &result.steps[0];
    let count = step
        .fission
        .as_ref()
        .and_then(|fission| fission.count.as_ref())
        .expect("count block");
    let n0 = count.initial_heavy_metal_atoms_per_g;
    close(count.spontaneous_fissions_per_g, 0.5 * n0, 1e-9);
    assert_eq!(atoms(step, "Xe140"), 0.0);
    assert_eq!(atoms(step, "Sr94"), 0.0);
    close(step.leakage_atoms_per_g, 0.5 * n0, 1e-9);
    assert_eq!(result.ledger["spontaneous_fission_branches_to_leakage"], 1);
    assert!(result.ledger.get("spontaneous_fission").is_none());
}

#[test]
fn default_run_has_no_fission_output_and_no_fission_ledger_keys() {
    let mut value = serde_json::json!({
        "spec": "actinv-spec-1",
        "library": {"path": "synthetic.npz"},
        "decay": {"primary": "synthetic.dat"},
        "material": {"mass_g": 1.0, "basis": "wt_percent", "composition": {"Cf252": 100.0}},
        "spectrum": {"structure": "custom", "boundaries_eV": [1.0, 2.0, 3.0, 4.0, 5.0],
                     "flux_per_group": [1.0e12, 1.0e12, 1.0e12, 1.0e12], "descending": false},
        "schedule": [{"dt": "1e6 s", "flux": 1.0}],
        "options": {"mode": "coupled", "prune": "none", "outputs": ["inventory"]}
    });
    value["options"]["outputs"] = serde_json::json!(["inventory", "activity", "heat"]);
    let spec: Spec = serde_json::from_value(value).expect("default spec parses");
    let result = run_prepared(&spec, &prepared_run(None));
    assert!(result.steps[0].fission.is_none());
    assert!(serde_json::to_value(&result.steps[0])
        .unwrap()
        .get("fission")
        .is_none());
    assert!(result.ledger.get("fission").is_none());
    assert!(result.ledger.get("spontaneous_fission").is_none());
}
