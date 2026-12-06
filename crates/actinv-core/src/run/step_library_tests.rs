//! Schedule library overrides (`Step.library`) on a synthetic chain: two dense libraries over one decay chain,
//! solved by the full per-step path. Library A (4 groups) converts Fe56 to Fe57 at 0.5 s^-1 under the base
//! spectrum; library B (2 groups) converts Fe56 to Co59 at 0.3 s^-1 under its own spectrum. Every cross section
//! is 1 b, so a library's rate is 10^-24 times its spectrum's total flux.
use super::*;
use std::collections::HashSet;

const TARGET: (i32, i32) = (26_056, 0);
const PRODUCT_A: (i32, i32) = (26_057, 0);
const PRODUCT_B: (i32, i32) = (27_059, 0);
const RATE_A: f64 = 0.5;
const RATE_B: f64 = 0.3;

fn stand_in(za: (i32, i32)) -> decay::Nuclide {
    decay::Nuclide {
        mat: 0,
        za: za.0,
        awr: f64::from(za.0 % 1000),
        liso: za.1,
        nst: 1,
        half_life: 0.0,
        d_half_life: 0.0,
        energies: Vec::new(),
        modes: Vec::new(),
        spectra: Vec::new(),
    }
}

/// Loss row plus one capture-like product row, both 1 b in every group.
fn one_channel_library(mt: i32, product: (i32, i32), bounds: Vec<f64>) -> library::Library {
    let ngroups = bounds.len() - 1;
    library::Library {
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
                mt,
                zap: product.0,
                lfs: product.1,
                lmf: -1,
            },
        ],
        sig: vec![1.0; 2 * ngroups],
        ngroups,
        bounds,
    }
}

fn spec_json(with_switch: bool) -> Spec {
    let mut schedule = vec![serde_json::json!({"dt": "1 s", "flux": 1.0})];
    if with_switch {
        schedule.push(serde_json::json!({
            "dt": "2 s",
            "flux": 1.0,
            "library": {"path": "synthetic_b.npz"},
            "spectrum": {
                "structure": "custom",
                "boundaries_eV": [1.0, 3.0, 5.0],
                "flux_per_group": [1.0e23, 2.0e23],
            },
        }));
        // cooling: keeps library B and its spectrum, but flux 0 switches every rate off
        schedule.push(serde_json::json!({"dt": "3 s", "flux": 0.0}));
    } else {
        schedule.push(serde_json::json!({"dt": "2 s", "flux": 1.0}));
        schedule.push(serde_json::json!({"dt": "3 s", "flux": 0.0}));
    }
    serde_json::from_value(serde_json::json!({
        "spec": "actinv-spec-1",
        "library": {"path": "synthetic.npz"},
        "decay": {"primary": "synthetic.dat"},
        "material": {"mass_g": 1.0, "basis": "wt_percent", "composition": {"Fe56": 100.0}},
        "spectrum": {"structure": "custom", "boundaries_eV": [1.0, 2.0, 3.0, 4.0, 5.0],
                     "flux_per_group": [1.25e23, 1.25e23, 1.25e23, 1.25e23], "descending": false},
        "schedule": schedule,
        "options": {"mode": "coupled", "prune": "none"}
    }))
    .expect("synthetic switching spec parses")
}

fn prepared(with_step_library: bool) -> PreparedRun {
    let nuclides: HashMap<(i32, i32), decay::Nuclide> = HashMap::from([
        (TARGET, stand_in(TARGET)),
        (PRODUCT_A, stand_in(PRODUCT_A)),
        (PRODUCT_B, stand_in(PRODUCT_B)),
    ]);
    let chain = chain::build(&nuclides);
    let step_libraries = if with_step_library {
        vec![PreparedStepLibrary {
            reference: LibraryRef {
                path: "synthetic_b.npz".into(),
                sha256: None,
            },
            projectile: Projectile::Neutron,
            library_sha: "1".repeat(64),
            index_path: "synthetic_b_index.json".into(),
            index_sha: "2".repeat(64),
            library: ActivationLibrary::Dense(one_channel_library(
                105,
                PRODUCT_B,
                vec![1.0, 3.0, 5.0],
            )),
            library_targets: vec![TARGET],
            group_structure: None,
        }]
    } else {
        Vec::new()
    };
    PreparedRun {
        library_path: "synthetic.npz".into(),
        library_sha_declared: None,
        library_sha: "0".repeat(64),
        index_path: "synthetic_index.json".into(),
        index_sha: "0".repeat(64),
        index: serde_json::json!({}),
        library: ActivationLibrary::Dense(one_channel_library(
            102,
            PRODUCT_A,
            vec![1.0, 2.0, 3.0, 4.0, 5.0],
        )),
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
        step_libraries,
        uncertainty_rows: Mutex::default(),
    }
}

fn solve(spec: &Spec, prepared: &PreparedRun) -> Result<RunResult, String> {
    let physical = spec.physical_inputs()?;
    let mut profiler = RunProfiler::disabled();
    prepared.run_started_profiled(
        spec,
        &physical,
        "test",
        std::time::Instant::now(),
        &mut profiler,
        None,
        None,
    )
}

fn atoms(step: &StepOut, nuclide: &str) -> f64 {
    step.inventory
        .iter()
        .find(|entry| entry.nuclide == nuclide)
        .map_or(0.0, |entry| entry.atoms_per_g)
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-9 * expected.abs().max(1e-300),
        "{actual} vs {expected}"
    );
}

#[test]
fn inventory_carries_across_the_switch_and_the_second_library_applies_only_after_it() {
    let result = solve(&spec_json(true), &prepared(true)).expect("switching run succeeds");
    assert_eq!(result.steps.len(), 3);
    // all three nuclides are stable here, so the total is the initial inventory
    let n0: f64 = ["Fe56", "Fe57", "Co59"]
        .iter()
        .map(|name| atoms(&result.steps[2], name))
        .sum();
    assert!(n0 > 1.0e21, "{n0}");

    // step 1, base spectrum, library A: Fe56 -> Fe57 at RATE_A and no Co59 at all
    let n1 = n0 * (-RATE_A * 1.0).exp();
    let a1 = n0 - n1;
    close(atoms(&result.steps[0], "Fe56"), n1);
    close(atoms(&result.steps[0], "Fe57"), a1);
    assert!(atoms(&result.steps[0], "Co59") < 1.0e-9 * n0);

    // step 2, library B: the Fe56 left by step 1 depletes at RATE_B into Co59, and the Fe57 made before
    // the switch is carried across untouched
    let n2 = n1 * (-RATE_B * 2.0).exp();
    close(atoms(&result.steps[1], "Fe56"), n2);
    close(atoms(&result.steps[1], "Co59"), n1 - n2);
    close(atoms(&result.steps[1], "Fe57"), a1);

    // step 3, cooling on library B's context with flux 0: nothing is produced or lost
    close(atoms(&result.steps[2], "Fe56"), n2);
    close(atoms(&result.steps[2], "Co59"), n1 - n2);
    close(atoms(&result.steps[2], "Fe57"), a1);
}

#[test]
fn single_library_schedule_is_unchanged_and_reports_no_switch() {
    let result = solve(&spec_json(false), &prepared(false)).expect("plain run succeeds");
    assert!(result.ledger.get("step_libraries").is_none());
    assert!(result.certificate["inputs"].get("step_libraries").is_none());
    // Library A applies to step 2 as well: Fe57 keeps growing and Co59 never appears.
    let n0: f64 = ["Fe56", "Fe57"]
        .iter()
        .map(|name| atoms(&result.steps[2], name))
        .sum();
    close(atoms(&result.steps[1], "Fe56"), n0 * (-RATE_A * 3.0).exp());
    assert!(atoms(&result.steps[1], "Co59") < 1.0e-9 * n0);
}

#[test]
fn ledger_and_certificate_name_the_switched_library() {
    let result = solve(&spec_json(true), &prepared(true)).expect("switching run succeeds");
    let block = &result.ledger["step_libraries"];
    let library = &block["libraries"][0];
    assert_eq!(library["library"], serde_json::json!("synthetic_b.npz"));
    assert_eq!(library["steps"], serde_json::json!([2, 3]));
    assert_eq!(library["projectile"], serde_json::json!("neutron"));
    // step 2 only: 2 s at a spectrum total of 3e23; the cooling step contributes none
    close(
        library["fluence_particles_cm2"].as_f64().unwrap(),
        2.0 * 3.0e23,
    );
    assert!(block["pathways_suppressed"].is_null());
    let input = &result.certificate["inputs"]["step_libraries"][0];
    assert_eq!(
        input["library"]["path"],
        serde_json::json!("synthetic_b.npz")
    );
    assert_eq!(input["projectile"], serde_json::json!("neutron"));
}

#[test]
fn a_prepared_run_without_the_schedule_libraries_is_refused() {
    let error = solve(&spec_json(true), &prepared(false)).err().unwrap();
    assert!(
        error.contains("schedule libraries do not match the prepared data"),
        "{error}"
    );
}

#[test]
fn a_step_spectrum_must_have_the_step_librarys_group_count() {
    let mut spec = spec_json(true);
    spec.schedule[1].spectrum = Some(
        serde_json::from_value(serde_json::json!({
            "structure": "custom",
            "boundaries_eV": [1.0, 2.0, 3.0, 4.0],
            "flux_per_group": [1.0e23, 1.0e23, 1.0e23],
        }))
        .expect("three-group spectrum parses"),
    );
    let error = solve(&spec, &prepared(true)).err().unwrap();
    assert!(
        error.contains("has 3 groups but activation library 'synthetic_b.npz' has 2"),
        "{error}"
    );
}

#[test]
fn a_step_library_run_refuses_single_library_features_at_run_time() {
    let mut spec = spec_json(true);
    spec.options.gas = true;
    let error = solve(&spec, &prepared(true)).err().unwrap();
    assert!(
        error.contains("cannot be combined with options.gas"),
        "{error}"
    );
}

#[test]
fn depletion_table_follows_each_steps_own_library() {
    let mut spec = spec_json(true);
    spec.summary = Some(crate::spec::SummaryOptions {
        depletion: true,
        ..Default::default()
    });
    let result = solve(&spec, &prepared(true)).expect("switching run succeeds");
    let removal = |step: usize| {
        let table = result.steps[step]
            .summary
            .as_ref()
            .and_then(|summary| summary.depletion.as_ref())
            .expect("depletion table is present");
        assert_eq!(table.nuclides.len(), 1);
        assert_eq!(table.nuclides[0].nuclide, "Fe56");
        table.nuclides[0].removal_rate_per_s
    };
    // library A under the base spectrum, library B under its own, then flux off
    close(removal(0), RATE_A);
    close(removal(1), RATE_B);
    assert_eq!(removal(2), 0.0);
}

// ---- P140 regressions (SG-04, SG-05): they assert the intended behaviour ----

#[test]
fn p140_sg05_step_library_ledger_lists_material_nuclides_without_rows() {
    // Library B has rows for Co59 only, while the material is Fe56 alone: on the steps that use B
    // the Fe56 contributes no rate at all, and the ledger has to say so.
    let mut run_data = prepared(true);
    run_data.step_libraries[0].library =
        ActivationLibrary::Dense(one_channel_library(105, PRODUCT_A, vec![1.0, 3.0, 5.0]));
    run_data.step_libraries[0].library_targets = vec![PRODUCT_B];
    let result = solve(&spec_json(true), &run_data).expect("switching run succeeds");
    let library = &result.ledger["step_libraries"]["libraries"][0];
    let missing = library["material_nuclides_without_rows"]
        .as_array()
        .unwrap_or_else(|| panic!("no material_nuclides_without_rows list in {library}"));
    assert!(
        missing.iter().any(|name| name == "Fe56"),
        "Fe56 has no row in library B: {missing:?}"
    );
    // A library that does carry the nuclide (the default fixture's B) lists nothing of the kind.
    let covered = solve(&spec_json(true), &prepared(true)).expect("switching run succeeds");
    let listed = covered.ledger["step_libraries"]["libraries"][0]["material_nuclides_without_rows"]
        .as_array()
        .unwrap_or_else(|| panic!("no material_nuclides_without_rows list"));
    assert!(listed.is_empty(), "{listed:?}");
}

/// The cards of one ENDF-6 section: six right-aligned 11-column fields per record, then SEND.
fn p140_section(mat: i32, mf: i32, mt: i32, records: &[Vec<String>]) -> Vec<String> {
    let mut lines: Vec<String> = records
        .iter()
        .enumerate()
        .map(|(index, record)| {
            let mut fields = record.clone();
            fields.resize(6, "0".to_owned());
            let body: String = fields.iter().map(|field| format!("{field:>11}")).collect();
            format!("{body}{mat:>4}{mf:>2}{mt:>3}{:>5}", index + 1)
        })
        .collect();
    lines.push(format!("{:66}{mat:>4}{mf:>2}{:>3}{:>5}", "", 0, 99_999));
    lines
}

/// A neutron tape for Fe56 whose single resolved Breit-Wigner level sits at 2.5 eV.
fn p140_fe56_tape() -> String {
    let num = |value: f64| format!("{value:.6e}");
    let strings = |items: &[&str]| {
        items
            .iter()
            .map(|item| item.to_string())
            .collect::<Vec<_>>()
    };
    let mf1 = vec![
        vec!["26056".to_owned(), num(55.454)],
        vec![],
        vec![
            num(1.0),
            num(2.0e7),
            "0".into(),
            "0".into(),
            "10".into(),
            "6".into(),
        ],
        vec![],
    ];
    let mf2 = vec![
        [
            vec!["26056".to_owned(), num(55.454)],
            strings(&["0", "0", "1", "0"]),
        ]
        .concat(),
        [
            vec!["26056".to_owned(), num(1.0)],
            strings(&["0", "0", "1", "0"]),
        ]
        .concat(),
        [vec![num(1e-5), num(1e4)], strings(&["1", "1", "0", "0"])].concat(),
        [vec![num(0.0), num(0.7)], strings(&["0", "0", "1", "0"])].concat(),
        [vec![num(55.454), num(0.0)], strings(&["0", "0", "6", "1"])].concat(),
        vec![
            num(2.5),
            num(0.5),
            num(0.051),
            num(0.001),
            num(0.05),
            num(0.0),
        ],
    ];
    let mut lines = p140_section(2631, 1, 451, &mf1);
    lines.extend(p140_section(2631, 2, 151, &mf2));
    lines.join("\n")
}

#[test]
fn p140_sg04_geometry_certificate_method_limits_mention_r_matrix_limited_ranges() {
    let options: crate::spec::SelfShieldingOptions = serde_json::from_value(serde_json::json!({
        "geometry": {
            "shape": "foil",
            "length_cm": 0.01,
            "density_g_cm3": 7.874,
            "resonance_files": [{"path": "fe56.endf", "sha256": "0".repeat(64)}],
        }
    }))
    .unwrap();
    let geometry = crate::shielding::PreparedGeometry::from_evaluations(
        options.geometry.as_ref().unwrap(),
        &[("fe56.endf".to_owned(), p140_fe56_tape())],
    )
    .expect("the synthetic Fe56 tape parses");
    let mut run_data = prepared(false);
    run_data.shielding = Some(PreparedShielding {
        options: options.clone(),
        sha256: None,
        table: None,
        geometry: Some(geometry),
        resonance_sha256: vec!["0".repeat(64)],
        mixture: None,
        evaluation_sha256: Vec::new(),
    });
    let mut spec = spec_json(false);
    spec.self_shielding = Some(options);
    let result = solve(&spec, &run_data).expect("geometry run succeeds");
    let limits = result.certificate["shielding"]["method_limits"]
        .as_array()
        .expect("geometry certificate lists method limits");
    // Expected: the sentence names the R-matrix-limited (LRF=7) support added in P139. Current text
    // says only Breit-Wigner and Reich-Moore are used.
    assert!(
        limits
            .iter()
            .any(|limit| limit.as_str().is_some_and(|text| text.contains("LRF=7"))),
        "method_limits is stale for LRF=7: {limits:?}"
    );
    assert!(
        !limits.iter().any(|limit| limit
            .as_str()
            .is_some_and(|text| text.contains("only Breit-Wigner and Reich-Moore"))),
        "{limits:?}"
    );
}
