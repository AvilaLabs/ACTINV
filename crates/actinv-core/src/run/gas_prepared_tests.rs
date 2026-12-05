//! P92 gas end-to-end tests: a hand-built `PreparedRun` wired directly from Rust structs (no
//! files, no ENDF text, no on-disk caching), exercising the same `run_started_profiled` path
//! `run()` uses. This is the minimal way to run a real schedule through trace and coupled mode
//! and compare, which needs the full per-step solve — not reachable from `chain.rs`'s own
//! triplet-assembly tests.
use super::*;
use std::collections::HashSet;

const TARGET: (i32, i32) = (26_056, 0); // stand-in "T"; Fe56 only because "Fe56" is a
                                        // material-composition key the real element table accepts

fn stand_in(za: (i32, i32)) -> decay::Nuclide {
    decay::Nuclide {
        mat: 0,
        za: za.0,
        awr: (za.0 % 1000) as f64,
        liso: za.1,
        nst: 1,
        half_life: 0.0,
        d_half_life: 0.0,
        energies: Vec::new(),
        modes: Vec::new(),
        spectra: Vec::new(),
    }
}

/// One stable target with a single covered (n,alpha) channel (MT 107): a loss row books the
/// target's total depletion, and an unmapped-residual product row (matching the existing
/// H3 case in `chain.rs`'s `gas_test_fixture`) still adds the He4 ejectile. Both rows carry
/// the same tiny cross section, so the loss row's rate is exactly the one channel's rate.
fn synthetic_gas_prepared(mode: &str) -> (Spec, PreparedRun) {
    let spec: Spec = serde_json::from_value(serde_json::json!({
        "spec": "actinv-spec-1",
        "library": {"path": "synthetic.npz"},
        "decay": {"primary": "synthetic.dat"},
        "material": {"mass_g": 1.0, "basis": "wt_percent", "composition": {"Fe56": 100.0}},
        "spectrum": {"structure": "custom", "boundaries_eV": [1.0, 2.0, 3.0, 4.0, 5.0],
                     "flux_per_group": [1.0e-2, 1.0e-2, 1.0e-2, 1.0e-2], "descending": false},
        "schedule": [{"dt": "1 s", "flux": 1.0}],
        "options": {"mode": mode, "prune": "none", "gas": true}
    }))
    .expect("synthetic gas spec parses");

    let lib = library::Library {
        rows: vec![
            library::Row {
                target: 0,
                mt: 1,
                zap: -1,
                lfs: 0,
                lmf: 0,
            }, // total loss
            library::Row {
                target: 0,
                mt: 107,
                zap: 999_999,
                lfs: 0,
                lmf: -2,
            }, // (n,alpha); unmapped residual, gas still applies
        ],
        sig: vec![1.0e-4; 2 * 4],
        ngroups: 4,
        bounds: vec![1.0, 2.0, 3.0, 4.0, 5.0],
    };
    let mut nuclides: HashMap<(i32, i32), decay::Nuclide> =
        HashMap::from([(TARGET, stand_in(TARGET))]);
    let chain = chain::build(&nuclides);
    let (mut chain, missing) = chain::ensure_light_states(chain);
    for za in &missing {
        nuclides.entry(*za).or_insert_with(|| stand_in(*za));
    }
    chain::add_gas_decay_edges(&nuclides, &mut chain);

    let prepared = PreparedRun {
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
        gas_missing_light_states: missing,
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
        temperature_K: Kelvin::new(293.6).expect("293.6 K is valid"), // spec.options.temperature_K default
        uncertainty_options: None,
        covariance: None,
        unmodeled_table: None,
        unmodeled_evalspread: None,
        radiological: None,
        damage: None,
        shielding: None,
        step_libraries: Vec::new(),
    };
    (spec, prepared)
}

fn run_he4_appm(mode: &str) -> f64 {
    let (spec, prepared) = synthetic_gas_prepared(mode);
    let physical = spec.physical_inputs().expect("physical inputs resolve");
    let mut profiler = RunProfiler::disabled();
    let result = prepared
        .run_started_profiled(
            &spec,
            &physical,
            "test",
            std::time::Instant::now(),
            &mut profiler,
            None,
            None,
        )
        .expect("run succeeds");
    assert_eq!(result.mode, mode);
    let last = result.steps.last().expect("at least one step");
    let gas = last
        .gas
        .as_ref()
        .expect("gas block present when options.gas is true");
    assert!(
        gas.He4.produced_atoms_per_g > 0.0,
        "the (n,alpha) channel must produce He4"
    );
    gas.He4.appm
}

#[test]
fn trace_and_coupled_gas_agree_at_low_fluence() {
    let trace = run_he4_appm("trace");
    let coupled = run_he4_appm("coupled");
    let rel = (trace - coupled).abs() / coupled.abs();
    assert!(
        rel < 1e-6,
        "trace He4 appm {trace} vs coupled {coupled}, relative difference {rel}"
    );
}

#[test]
fn gas_disabled_leaves_the_step_gas_block_absent() {
    let (mut spec, prepared) = synthetic_gas_prepared("coupled");
    spec.options.gas = false;
    let physical = spec.physical_inputs().expect("physical inputs resolve");
    let mut profiler = RunProfiler::disabled();
    let result = prepared
        .run_started_profiled(
            &spec,
            &physical,
            "test",
            std::time::Instant::now(),
            &mut profiler,
            None,
            None,
        )
        .expect("run succeeds");
    assert!(result.steps.last().unwrap().gas.is_none());
}

/// P95 G1: `inventory_appm` is FISPACT-II's printed `APPM OF` convention, which counts the
/// initial content. ACTINV emits no t = 0 step, so a zero-flux first step stands in for it:
/// at that step a material that is 10 at% H1 has H1 `inventory_appm` = 0.1 × 1e6 and produced
/// `appm` = 0.
#[test]
fn inventory_appm_counts_initial_hydrogen_and_appm_does_not() {
    let (mut spec, prepared) = synthetic_gas_prepared("coupled");
    spec.material = serde_json::from_value(serde_json::json!({
        "mass_g": 1.0, "basis": "atom_fraction", "composition": {"Fe56": 0.9, "H1": 0.1}
    }))
    .expect("material parses");
    spec.schedule = serde_json::from_value(serde_json::json!([
        {"dt": "1 s", "flux": 0.0},
        {"dt": "1 s", "flux": 1.0}
    ]))
    .expect("schedule parses");
    let physical = spec.physical_inputs().expect("physical inputs resolve");
    let mut profiler = RunProfiler::disabled();
    let result = prepared
        .run_started_profiled(
            &spec,
            &physical,
            "test",
            std::time::Instant::now(),
            &mut profiler,
            None,
            None,
        )
        .expect("run succeeds");
    let first = result.steps[0].gas.as_ref().expect("gas block present");
    let rel = (first.H1.inventory_appm - 1.0e5).abs() / 1.0e5;
    assert!(
        rel < 1e-12,
        "H1 inventory_appm {} vs 1e5",
        first.H1.inventory_appm
    );
    // Produced appm is atoms minus the initial content, so zero up to the cancellation
    // roundoff of that subtraction (observed 4.4e-11 appm against a 1e5 inventory).
    assert!(
        first.H1.appm.abs() <= 1e-12 * first.H1.inventory_appm,
        "H1 produced appm {} at zero flux",
        first.H1.appm
    );
    assert_eq!(first.H_inventory_appm, first.H1.inventory_appm);
    assert_eq!(first.He_inventory_appm, 0.0);
    // After irradiation, a species with no initial content has inventory_appm == appm.
    let last = result.steps.last().unwrap().gas.as_ref().unwrap();
    assert!(last.He4.appm > 0.0);
    let rel_he4 = (last.He4.inventory_appm - last.He4.appm).abs() / last.He4.appm;
    assert!(
        rel_he4 < 1e-12,
        "He4 inventory_appm {} vs appm {}",
        last.He4.inventory_appm,
        last.He4.appm
    );
}

// ---- P126 power normalization and kerma, end to end on the same hand-built PreparedRun.

/// Group flux of every one of the four synthetic groups (spec.spectrum.flux_per_group).
const PHI: f64 = 1.0e-2;

/// Heating of one atom at unit flux multiplier for a flat kerma factor, in W.
fn watts_per_atom(kerma_barn_ev: f64) -> f64 {
    4.0 * kerma_barn_ev * PHI * crate::power::square_cm_per_barn() * EV
}

/// Replace the library with one whose total-loss row has cross section `sigma_b` in every
/// group (the (n,alpha) product row keeps the same value).
fn with_cross_section(prepared: &mut PreparedRun, sigma_b: f64) {
    prepared.library = ActivationLibrary::Dense(library::Library {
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
                mt: 107,
                zap: 999_999,
                lfs: 0,
                lmf: -2,
            },
        ],
        sig: vec![sigma_b; 2 * 4],
        ngroups: 4,
        bounds: vec![1.0, 2.0, 3.0, 4.0, 5.0],
    });
}

/// Write a one-nuclide kerma table and point the spec at it; the caller removes the file.
fn attach_kerma(
    spec: &mut Spec,
    tag: &str,
    kerma_barn_ev: f64,
    tolerance: f64,
    max_substeps: usize,
) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("actinv-kerma-{}-{tag}.json", std::process::id()));
    let table = serde_json::json!({
        "format": "actinv-kerma-table-1",
        "source": {"citation": "synthetic", "edition": "test", "url": "local"},
        "projectile": "neutron",
        "group_structure": "test-4g",
        "boundaries_eV": [1.0, 2.0, 3.0, 4.0, 5.0],
        "units": "kerma_barn_eV_per_group",
        "targets": {"Fe56": vec![kerma_barn_ev; 4]},
    });
    std::fs::write(&path, table.to_string()).expect("kerma table is written");
    let location = path.to_string_lossy().into_owned();
    spec.kerma = Some(KermaOptions {
        table: HashedFileRef {
            sha256: file_sha256(&location).expect("kerma table hashes"),
            path: location,
        },
        require_complete: true,
        power_tolerance: tolerance,
        max_substeps,
        top: 5,
    });
    path
}

fn initial_atoms(spec: &Spec, prepared: &PreparedRun) -> f64 {
    composition::material_atoms_per_gram(
        &spec.material.composition,
        &spec.material.basis,
        &prepared.nuclides,
    )
    .expect("composition resolves")
    .0
    .values()
    .sum()
}

fn run_prepared(spec: &Spec, prepared: &PreparedRun) -> Result<RunResult, String> {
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

fn fe56_atoms(step: &StepOut) -> f64 {
    step.inventory
        .iter()
        .find(|nuclide| nuclide.nuclide == "Fe56")
        .expect("Fe56 is populated")
        .atoms_per_g
}

#[test]
fn power_step_reproduces_the_requested_power_without_substeps_when_burnup_is_negligible() {
    for (mode, tag) in [("trace", "static-trace"), ("coupled", "static-coupled")] {
        let (mut spec, mut prepared) = synthetic_gas_prepared(mode);
        with_cross_section(&mut prepared, 1.0e-4);
        let path = attach_kerma(&mut spec, tag, 1.0, 1.0e-3, 8);
        let n0 = initial_atoms(&spec, &prepared);
        let target = 1.0; // W/g
        spec.material.density_g_cm3 = Some(7.874);
        spec.schedule = serde_json::from_value(serde_json::json!([
            {"dt": "1 s", "power_W_cm3": target * 7.874}
        ]))
        .expect("schedule parses");
        spec.validate().expect("spec validates");
        let result = run_prepared(&spec, &prepared).expect("run succeeds");
        std::fs::remove_file(&path).ok();
        let step = &result.steps[0];
        let power = step.power.as_ref().expect("power record present");
        assert_eq!(power.substeps, 1, "{mode}");
        assert!(power.converged, "{mode}");
        assert!((power.requested_W_per_g - target).abs() < 1e-12, "{mode}");
        assert_eq!(power.requested_W_cm3, Some(target * 7.874));
        let expected = target / (watts_per_atom(1.0) * n0);
        let rel = (step.flux - expected).abs() / expected;
        assert!(rel < 1e-9, "{mode}: flux {} vs {expected}", step.flux);
        assert!(
            (power.flux_per_substep_cm2_s[0] - expected * 4.0 * PHI).abs()
                < 1e-9 * expected * 4.0 * PHI,
            "{mode}"
        );
        let kerma = step.kerma.as_ref().expect("kerma record present");
        assert!(
            (kerma.heating_W_per_g - target).abs() < 1e-6 * target,
            "{mode}"
        );
        assert!(
            (kerma.heating_W_cm3.unwrap() - target * 7.874).abs() < 1e-6 * target * 7.874,
            "{mode}"
        );
        assert_eq!(kerma.top_contributors[0].nuclide, "Fe56");
        assert_eq!(result.ledger["kerma"]["power"]["steps"], 1);
        assert_eq!(
            result.certificate["inputs"]["kerma_table"]["sha256"]
                .as_str()
                .map(str::len),
            Some(64)
        );
    }
}

#[test]
fn power_step_substeps_when_the_inventory_burns_during_the_step() {
    let (mut spec, mut prepared) = synthetic_gas_prepared("coupled");
    with_cross_section(&mut prepared, 1.0e3);
    let path = attach_kerma(&mut spec, "burn", 1.0, 5.0e-2, 256);
    let n0 = initial_atoms(&spec, &prepared);
    // constant power P burns c = P * b / w atoms/g/s, where b is the loss rate per atom at
    // unit multiplier and w the heating per atom; choose P to burn 58% of the inventory
    let burn_fraction = 0.58;
    let loss_per_unit_multiplier = 4.0 * 1.0e3 * PHI * crate::power::square_cm_per_barn();
    let target = burn_fraction * n0 * watts_per_atom(1.0) / loss_per_unit_multiplier;
    spec.schedule = serde_json::from_value(serde_json::json!([
        {"dt": "1 s", "power_W_per_g": target}
    ]))
    .expect("schedule parses");
    spec.validate().expect("spec validates");
    let result = run_prepared(&spec, &prepared).expect("run succeeds");
    std::fs::remove_file(&path).ok();
    let step = &result.steps[0];
    let power = step.power.as_ref().expect("power record present");
    assert!(power.substeps > 1, "substeps {}", power.substeps);
    assert!(power.converged);
    assert!(power.max_power_drift <= 5.0e-2);
    assert!(power.refinement.len() > 1);
    assert_eq!(power.refinement[0].substeps, 1);
    assert!(power.refinement[0].max_power_drift > 5.0e-2);
    assert_eq!(power.flux_multiplier_per_substep.len(), power.substeps);
    assert!(power.flux_multiplier_per_substep.last() > power.flux_multiplier_per_substep.first());
    let expected = (1.0 - burn_fraction) * n0;
    assert!(
        (fe56_atoms(step) - expected).abs() < 0.05 * expected,
        "Fe56 {} vs {expected}",
        fe56_atoms(step)
    );
    let kerma = step.kerma.as_ref().expect("kerma record present");
    assert!(
        (kerma.heating_W_per_g - target).abs() / target <= power.max_power_drift * (1.0 + 1e-9),
        "end-of-step heating {} vs {target}",
        kerma.heating_W_per_g
    );
}

#[test]
fn flux_driven_step_reports_kerma_and_no_power_record() {
    let (mut spec, mut prepared) = synthetic_gas_prepared("coupled");
    with_cross_section(&mut prepared, 1.0e-4);
    let path = attach_kerma(&mut spec, "flux", 2.0, 1.0e-3, 8);
    let n0 = initial_atoms(&spec, &prepared);
    spec.schedule = serde_json::from_value(serde_json::json!([
        {"dt": "1 s", "flux": 3.0},
        {"dt": "1 s", "flux": 0.0}
    ]))
    .expect("schedule parses");
    let result = run_prepared(&spec, &prepared).expect("run succeeds");
    std::fs::remove_file(&path).ok();
    assert!(result.steps.iter().all(|step| step.power.is_none()));
    let expected = 3.0 * watts_per_atom(2.0) * n0;
    let heating = result.steps[0].kerma.as_ref().unwrap().heating_W_per_g;
    assert!(
        (heating - expected).abs() < 1e-6 * expected,
        "{heating} vs {expected}"
    );
    // cooling: no flux, no heating, no listed contributors
    let cooled = result.steps[1].kerma.as_ref().unwrap();
    assert_eq!(cooled.heating_W_per_g, 0.0);
    assert!(cooled.top_contributors.is_empty());
    // the kerma block is a pure addition: the JSON of a spec without it carries neither key
    let (plain_spec, plain_prepared) = synthetic_gas_prepared("coupled");
    let plain = run_prepared(&plain_spec, &plain_prepared).expect("run succeeds");
    let value = serde_json::to_value(&plain.steps[0]).unwrap();
    assert!(value.get("kerma").is_none() && value.get("power").is_none());
    assert!(plain.ledger.get("kerma").is_none());
}

fn closure_row(nuclide: &str, atoms_per_g: f64) -> NuclideOut {
    NuclideOut {
        nuclide: nuclide.to_owned(),
        Z: 0,
        A: 0,
        LISO: 0,
        atoms_per_g,
    }
}

fn closure_chain(atoms_per_g: f64) -> Vec<Pathway> {
    vec![Pathway {
        from: "Fe58".to_owned(),
        first_product: "Fe59".to_owned(),
        atoms_per_g,
        fraction: 1.0,
    }]
}

#[test]
fn p161_a_noise_level_residue_does_not_raise_closure() {
    // the quick start's Mn58 at step 20: 2.7e-28 atoms/g, listed chains summing to 1.38e-27
    let inventory = [closure_row("Fe56", 1.0e22), closure_row("Mn58", 2.7e-28)];
    let per = BTreeMap::from([
        ("Fe56".to_owned(), closure_chain(1.0e22)),
        ("Mn58".to_owned(), closure_chain(1.38e-27)),
    ]);
    assert_eq!(closure_gap(&inventory, &per), 0.0);
}

#[test]
fn p161_gaps_above_the_noise_cut_are_still_reported() {
    // a resolved nuclide with a 10 % chain gap, and one with no chain at all
    let inventory = [
        closure_row("Fe56", 1.0e22),
        closure_row("Co58", 1.0e12),
        closure_row("Ni60", 1.0e11),
    ];
    let mut per = BTreeMap::from([
        ("Fe56".to_owned(), closure_chain(1.0e22)),
        ("Co58".to_owned(), closure_chain(1.1e12)),
    ]);
    assert!((closure_gap(&inventory, &per) - 1.0).abs() < 1e-15);
    per.insert("Ni60".to_owned(), closure_chain(1.0e11));
    assert!((closure_gap(&inventory, &per) - 0.1).abs() < 1e-12);
}

#[test]
fn trace_pathways_close_under_a_flux_multiplier_and_after_a_cooling_gap() {
    // the decomposition must use the multiplier the solve used, and a source must feed again
    // when irradiation resumes after cooling
    let (mut spec, prepared) = synthetic_gas_prepared("trace");
    spec.schedule = serde_json::from_value(serde_json::json!([
        {"dt": "1 s", "flux": 0.37},
        {"dt": "1 s", "flux": 0.0},
        {"dt": "1 s", "flux": 2.5}
    ]))
    .expect("schedule parses");
    let result = run_prepared(&spec, &prepared).expect("run succeeds");
    assert_eq!(result.mode, "trace");
    assert_eq!(result.pathways.len(), 3);
    assert!(!result.pathways[0].is_empty() && !result.pathways[2].is_empty());
    assert!(
        result.pathway_closure < 1e-10,
        "closure {}",
        result.pathway_closure
    );
}

#[test]
fn power_step_in_trace_mode_reports_pathways_that_close() {
    let (mut spec, mut prepared) = synthetic_gas_prepared("trace");
    with_cross_section(&mut prepared, 1.0e-4);
    let path = attach_kerma(&mut spec, "paths", 1.0, 1.0e-3, 8);
    spec.schedule = serde_json::from_value(serde_json::json!([
        {"dt": "1 s", "power_W_per_g": 0.3},
        {"dt": "1 s", "flux": 0.0}
    ]))
    .expect("schedule parses");
    spec.validate().expect("spec validates");
    let result = run_prepared(&spec, &prepared).expect("run succeeds");
    std::fs::remove_file(&path).ok();
    assert_eq!(result.mode, "trace");
    let power = result.steps[0]
        .power
        .as_ref()
        .expect("power record present");
    assert!((power.flux_multiplier_per_substep[0] - 1.0).abs() > 1e-3);
    assert!(!result.pathways.is_empty() && !result.pathways[0].is_empty());
    assert!(
        result.pathway_closure < 1e-10,
        "closure {}",
        result.pathway_closure
    );
    assert!(result.ledger["kerma"]["power"]
        .get("pathways_suppressed")
        .is_none());
}

#[test]
fn pathway_source_into_the_leakage_state_carries_no_chain() {
    // v1.6.0 indexed the nuclide list with the leakage row and panicked when such a column held a
    // positive round-off value at a real nuclide (unpruned W, 7 h, P149 S6)
    let keys = vec![(26056, 0), (26057, 0)];
    let ch = chain::Chain {
        index: keys.iter().enumerate().map(|(i, k)| (*k, i)).collect(),
        keys,
        lambda: vec![0.0; 2],
        decay: Vec::new(),
        leak: 2,
        unit: 3,
        n: 4,
        ledger: chain::ChainLedger::default(),
    };
    let keep = [0, 1, 2];
    let mut per = BTreeMap::new();
    attribute_pathway_column(
        &mut per,
        &[0.0, 1e-30, 5.0],
        &keep,
        &ch,
        None,
        &(ch.leak, (26056, 0)),
    );
    assert!(per.is_empty());
    attribute_pathway_column(
        &mut per,
        &[0.0, 3.0, 0.0],
        &keep,
        &ch,
        None,
        &(1, (26056, 0)),
    );
    let chains = &per["Fe57"];
    assert_eq!(chains.len(), 1);
    assert_eq!(
        (chains[0].from.as_str(), chains[0].first_product.as_str()),
        ("Fe56", "Fe57")
    );
    assert_eq!(chains[0].atoms_per_g, 3.0);
}

#[test]
fn power_step_without_a_kerma_section_is_refused() {
    let (mut spec, prepared) = synthetic_gas_prepared("coupled");
    spec.schedule = serde_json::from_value(serde_json::json!([
        {"dt": "1 s", "power_W_per_g": 1.0}
    ]))
    .expect("schedule parses");
    let error = match run_prepared(&spec, &prepared) {
        Ok(_) => panic!("a power step with no kerma table must fail"),
        Err(error) => error,
    };
    assert!(error.contains("kerma"), "{error}");
}

fn run_synthetic(spec: &Spec, prepared: &PreparedRun) -> Result<RunResult, String> {
    run_prepared(spec, prepared)
}

#[test]
fn partition_move_removes_exactly_the_fraction() {
    let mut vector = vec![8.0, 0.0, 4.0, 2.0, 0.0];
    let moved = partition_move(&mut vector, &[0, 2], 4, 0.25);
    assert_eq!(moved, 9.0);
    assert_eq!(vector, vec![2.0, 0.0, 1.0, 2.0, 9.0]);
    // kept = 1 leaves everything, kept = 0 moves everything
    assert_eq!(partition_move(&mut vector, &[0, 2], 4, 1.0), 0.0);
    assert_eq!(partition_move(&mut vector, &[0, 2], 4, 0.0), 3.0);
    assert_eq!(vector, vec![0.0, 0.0, 0.0, 2.0, 12.0]);
}

/// A zero-flux step with `partition: {Fe: kept}` moves exactly `1 - kept` of the Fe56
/// inventory into the removal sink, forces the coupled formulation under `auto`, and
/// reports the removal in the ledger.
#[test]
fn partition_step_moves_the_declared_fraction_to_the_sink() {
    let (mut spec, prepared) = synthetic_gas_prepared("auto");
    let removed_at = |spec: &mut Spec, kept: f64| {
        spec.schedule = serde_json::from_value(serde_json::json!([
            {"dt": "1 s", "flux": 0.0, "partition": {"Fe": kept}}
        ]))
        .expect("schedule parses");
        let result = run_synthetic(spec, &prepared).expect("run succeeds");
        assert_eq!(result.mode, "coupled");
        let initial = result.steps[0]
            .gas
            .as_ref()
            .expect("gas block present")
            .initial_atoms_per_g;
        let removed = result.steps[0]
            .removed_atoms_per_g
            .expect("a partition books the removal sink");
        (result, removed, initial)
    };
    let (result, removed, initial) = removed_at(&mut spec, 0.25);
    assert!(
        (removed - 0.75 * initial).abs() <= 1e-9 * initial,
        "removed {removed} vs 0.75 x {initial}"
    );
    let partition = &result.ledger["partition"];
    assert_eq!(partition["mode"], "coupled");
    assert_eq!(partition["mode_forced_coupled"], true);
    assert_eq!(partition["applied"][0]["element"], "Fe");
    assert_eq!(partition["applied"][0]["fraction_kept"], 0.25);
    let (_, removed_all, _) = removed_at(&mut spec, 0.0);
    assert!((removed_all - initial).abs() <= 1e-9 * initial);
    let (_, removed_none, _) = removed_at(&mut spec, 1.0);
    assert_eq!(removed_none, 0.0);
}

#[test]
fn partition_with_explicit_trace_mode_is_rejected_at_run() {
    let (mut spec, prepared) = synthetic_gas_prepared("trace");
    spec.schedule = serde_json::from_value(serde_json::json!([
        {"dt": "1 s", "flux": 0.0, "partition": {"Fe": 0.5}}
    ]))
    .expect("schedule parses");
    let error = match run_synthetic(&spec, &prepared) {
        Err(error) => error,
        Ok(_) => panic!("a trace-mode partition must be rejected"),
    };
    assert!(error.contains("partition is not supported"), "{error}");
}

fn radioactive_stand_in(za: i32, half_life: f64, daughter: bool) -> decay::Nuclide {
    let mut nuclide = decay::Nuclide {
        mat: 0,
        za,
        awr: (za % 1000) as f64,
        liso: 0,
        nst: 0,
        half_life,
        d_half_life: 0.0,
        energies: Vec::new(),
        modes: Vec::new(),
        spectra: Vec::new(),
    };
    if daughter {
        // beta-minus decay (RTYP 1.0) to the next element, the whole branching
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

/// A decay-only prepared run: no activation library, one radioactive parent (Co60 stand-in)
/// feeding a stable daughter (Ni60 stand-in).
fn synthetic_decay_only_prepared(overrides: serde_json::Value) -> (Spec, PreparedRun) {
    let spec = Spec::from_json(
        &serde_json::json!({
            "spec": "actinv-spec-1",
            "decay": {"primary": "synthetic.dat"},
            "material": {"mass_g": 1.0, "basis": "atoms_per_g", "composition": {"Co60": 1.0e20}},
            "schedule": [{"dt": "1000 s", "flux": 0.0}],
            "overrides": overrides,
        })
        .to_string(),
    )
    .expect("decay-only spec parses with no library and no spectrum");
    let mut nuclides: HashMap<(i32, i32), decay::Nuclide> = HashMap::from([
        ((27_060, 0), radioactive_stand_in(27_060, 1000.0, true)),
        ((28_060, 0), stand_in((28_060, 0))),
    ]);
    let chain = chain::build(&nuclides);
    let (chain, missing) = chain::ensure_light_states(chain);
    for za in &missing {
        nuclides.entry(*za).or_insert_with(|| stand_in(*za));
    }
    let prepared = PreparedRun {
        library_path: String::new(),
        library_sha_declared: None,
        library_sha: String::new(),
        index_path: String::new(),
        index_sha: String::new(),
        index: serde_json::Value::Null,
        library: ActivationLibrary::Absent,
        library_targets: Vec::new(),
        decay_primary: "synthetic.dat".into(),
        decay_primary_sha: "0".repeat(64),
        decay_fallback: None,
        decay_fallback_sha: None,
        decay_overrides_sha: None,
        decay_overrides_applied: Vec::new(),
        nuclides,
        decay_fallback_keys: HashSet::new(),
        chain,
        gas_missing_light_states: missing,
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
    };
    (spec, prepared)
}

#[test]
fn radioactive_initial_material_selects_coupled_and_refuses_trace() {
    // P133: a decaying initial inventory cannot be a constant trace reservoir.
    let (mut spec, prepared) = synthetic_decay_only_prepared(serde_json::json!([]));
    let auto = run_synthetic(&spec, &prepared).expect("auto run succeeds");
    assert_eq!(auto.mode, "coupled");
    assert_eq!(auto.ledger["bulk_decay_nuclide"], "Co60");
    let fraction = auto.ledger["bulk_decay_fraction_max"].as_f64().unwrap();
    assert!((fraction - 0.5).abs() < 1e-12, "{fraction}");
    // the daughter takes exactly what the parent lost
    let ni60 = auto.steps[0]
        .inventory
        .iter()
        .find(|row| row.nuclide == "Ni60")
        .map(|row| row.atoms_per_g)
        .unwrap();
    assert!((ni60 - 0.5e20).abs() <= 1e-9 * 0.5e20, "{ni60}");
    spec.options.mode = "trace".into();
    let error = run_synthetic(&spec, &prepared).err().unwrap();
    assert!(error.contains("Co60 decays"), "{error}");
}

#[test]
fn decay_only_run_needs_no_library_and_applies_a_half_life_override() {
    let (spec, prepared) = synthetic_decay_only_prepared(serde_json::json!([]));
    let plain = run_synthetic(&spec, &prepared).expect("decay-only run succeeds");
    assert_eq!(plain.ledger["decay_only"], true);
    assert_eq!(plain.certificate["decay_only"], true);
    let decayed = plain.steps[0].activity_Bq_per_g["Co60"];
    // one half-life of 1000 s: A = lambda N0 / 2
    let expected = std::f64::consts::LN_2 / 1000.0 * 1.0e20 * 0.5;
    assert!(
        (decayed - expected).abs() <= 1e-8 * expected,
        "{decayed} vs {expected}"
    );

    let (spec, prepared) = synthetic_decay_only_prepared(serde_json::json!([
        {"nuclide": "Co60", "kind": "half_life", "value": 2000.0, "units": "s"}
    ]));
    let overridden = run_synthetic(&spec, &prepared).expect("override run succeeds");
    // lambda halves and N decays by 2^-0.5 instead of 2^-1
    let ratio = overridden.steps[0].activity_Bq_per_g["Co60"] / decayed;
    assert!(
        (ratio - 0.5f64.sqrt()).abs() <= 1e-8,
        "activity ratio {ratio}"
    );
    assert_eq!(overridden.ledger["overrides"][0]["kind"], "half_life");
    assert_eq!(overridden.ledger["overrides"][0]["half_life_s"], 2000.0);
    assert_eq!(
        overridden.ledger["overrides"][0]["library_half_life_s"],
        1000.0
    );
}

#[test]
fn half_life_override_naming_a_stable_nuclide_is_an_error() {
    let (spec, prepared) = synthetic_decay_only_prepared(serde_json::json!([
        {"nuclide": "Ni60", "kind": "half_life", "value": 10.0}
    ]));
    let error = match run_synthetic(&spec, &prepared) {
        Err(error) => error,
        Ok(_) => panic!("a stable nuclide has no half-life to override"),
    };
    assert!(error.contains("stable nuclide"), "{error}");
}

/// P140: in trace mode the decay of a (practically constant) radioactive bulk nuclide feeds its daughter
/// through the unit state. The first-product table is built from the reaction sources only, so that
/// production must either appear in `pathways` or show up as a closure gap; it must not vanish silently.
#[test]
fn p140_ps_f4_trace_decay_fed_product_is_reported_or_flagged() {
    let (mut spec, mut prepared) = synthetic_gas_prepared("trace");
    // Co60 stand-in with a 1e9 s half-life (decays ~1e-9 of itself over the schedule, under the trace
    // limit) into stable Ni60
    prepared
        .nuclides
        .insert((27_060, 0), radioactive_stand_in(27_060, 1.0e9, true));
    prepared.nuclides.insert((28_060, 0), stand_in((28_060, 0)));
    let (mut chain, missing) = chain::ensure_light_states(chain::build(&prepared.nuclides));
    for za in &missing {
        prepared
            .nuclides
            .entry(*za)
            .or_insert_with(|| stand_in(*za));
    }
    chain::add_gas_decay_edges(&prepared.nuclides, &mut chain);
    prepared.chain = chain;
    prepared.gas_missing_light_states = missing;
    spec.material = serde_json::from_value(serde_json::json!({
        "mass_g": 1.0, "basis": "wt_percent", "composition": {"Fe56": 99.0, "Co60": 1.0}
    }))
    .expect("material parses");
    spec.schedule = serde_json::from_value(serde_json::json!([
        {"dt": "1 s", "flux": 1.0},
        {"dt": "1 s", "flux": 0.0}
    ]))
    .expect("schedule parses");
    let result = run_prepared(&spec, &prepared).expect("run succeeds");
    assert_eq!(result.mode, "trace");
    assert!(
        !result.pathways.is_empty(),
        "the Fe56 activation is attributed"
    );
    let last = result.steps.len() - 1;
    let ni60 = result.steps[last]
        .inventory
        .iter()
        .find(|row| row.nuclide == "Ni60")
        .map(|row| row.atoms_per_g)
        .expect("Ni60 is in the inventory");
    assert!(ni60 > 0.0);
    let listed: f64 = result
        .pathways
        .get(last)
        .and_then(|per| per.get("Ni60"))
        .map(|chains| chains.iter().map(|p| p.atoms_per_g).sum())
        .unwrap_or(0.0);
    let covered = (listed - ni60).abs() <= 1e-6 * ni60;
    let flagged = result.pathway_closure >= 0.5;
    assert!(
        covered || flagged,
        "Ni60 inventory {ni60:e}: pathways list {listed:e} and pathway_closure is {}",
        result.pathway_closure
    );
}

// ---- P140 H1 regressions: schedule controls and kerma coverage.

#[test]
fn p140_sc_f5_cross_section_override_ignores_spectra_of_cooling_steps() {
    let (mut spec, prepared) = synthetic_gas_prepared("coupled");
    spec.options.gas = false;
    spec.overrides = serde_json::from_value(serde_json::json!([
        {"nuclide": "Fe56", "kind": "cross_section", "mt": 1, "value": 0.4}
    ]))
    .expect("overrides parse");
    let empty_spectrum = serde_json::json!({
        "structure": "custom",
        "boundaries_eV": [1.0, 2.0, 3.0, 4.0, 5.0],
        "flux_per_group": vec![0.0; 4],
    });
    spec.schedule = serde_json::from_value(serde_json::json!([
        {"dt": "1 s", "flux": 1.0},
        {"dt": "1 d", "flux": 0.0, "spectrum": empty_spectrum}
    ]))
    .expect("schedule parses");
    spec.validate().expect("spec validates");
    // the cooling step never reads the cross section, so its all-zero spectrum is no reason
    // to refuse the override
    run_synthetic(&spec, &prepared)
        .expect("an override is checked against spectra the schedule irradiates with");
    // an irradiating step on the same spectrum does read it, and is still refused
    spec.schedule[1].flux = 1.0;
    let error = run_synthetic(&spec, &prepared)
        .err()
        .expect("an irradiating step on a spectrum the reaction vanishes under");
    assert!(error.contains("collapses to zero"), "{error}");
}

#[test]
fn p140_sc_f7_partition_acts_on_bulk_isotopes_absent_from_the_chain() {
    // natural iron: Fe54, Fe57 and Fe58 have no decay record and live only in the bulk
    // inventory, but a partition of Fe takes the whole element
    let (mut spec, prepared) = synthetic_gas_prepared("auto");
    spec.options.gas = false;
    spec.material = serde_json::from_value(serde_json::json!({
        "mass_g": 1.0, "basis": "wt_percent", "composition": {"Fe": 100.0}
    }))
    .expect("material parses");
    spec.summary = Some(serde_json::from_value(serde_json::json!({})).expect("summary parses"));
    spec.schedule = serde_json::from_value(serde_json::json!([
        {"dt": "1 s", "flux": 0.0, "partition": {"Fe": 0.25}}
    ]))
    .expect("schedule parses");
    let initial = initial_atoms(&spec, &prepared);
    match run_synthetic(&spec, &prepared) {
        // refusing a partition it cannot apply to the whole element is also correct
        Err(error) => assert!(
            error.contains("partition") && error.contains("decay"),
            "{error}"
        ),
        Ok(result) => {
            let removed = result.steps[0]
                .removed_atoms_per_g
                .expect("a partition books the removal sink");
            assert!(
                (removed - 0.75 * initial).abs() <= 1e-9 * initial,
                "removed {removed} vs 0.75 x {initial}"
            );
            let summary = result.steps[0].summary.as_ref().expect("summary present");
            let iron = summary
                .elements
                .as_ref()
                .expect("element table present")
                .iter()
                .find(|element| element.symbol == "Fe")
                .expect("an Fe row");
            assert!(
                (iron.atoms - 0.25 * initial).abs() <= 1e-9 * initial,
                "kept Fe {} vs 0.25 x {initial}",
                iron.atoms
            );
        }
    }
}

#[test]
fn p140_sc_f9_mode_forced_coupled_only_when_trace_would_have_run() {
    // burn-up alone selects the coupled formulation: the partition forced nothing
    let (mut spec, mut prepared) = synthetic_gas_prepared("auto");
    with_cross_section(&mut prepared, 1.0e3);
    spec.schedule = serde_json::from_value(serde_json::json!([
        {"dt": "1 s", "flux": 1.0e18, "partition": {"Fe": 0.5}}
    ]))
    .expect("schedule parses");
    let result = run_synthetic(&spec, &prepared).expect("run succeeds");
    assert_eq!(result.mode, "coupled");
    assert!(result.ledger["partition"].is_object());
    assert_eq!(
        result.ledger["partition"]["mode_forced_coupled"], false,
        "burn-up selects coupled with or without the partition"
    );

    // a decaying initial inventory does the same
    let (mut spec, prepared) = synthetic_decay_only_prepared(serde_json::json!([]));
    spec.schedule = serde_json::from_value(serde_json::json!([
        {"dt": "1000 s", "flux": 0.0, "partition": {"Co": 0.5}}
    ]))
    .expect("schedule parses");
    let result = run_synthetic(&spec, &prepared).expect("run succeeds");
    assert_eq!(result.mode, "coupled");
    assert!(result.ledger["partition"].is_object());
    assert_eq!(
        result.ledger["partition"]["mode_forced_coupled"], false,
        "bulk decay selects coupled with or without the partition"
    );
}

#[test]
fn p140_sc_f16_omitted_spectrum_with_a_library_is_not_reported_as_one_group() {
    let (_, prepared) = synthetic_gas_prepared("coupled");
    let value = serde_json::json!({
        "spec": "actinv-spec-1",
        "library": {"path": "synthetic.npz"},
        "decay": {"primary": "synthetic.dat"},
        "material": {"mass_g": 1.0, "basis": "wt_percent", "composition": {"Fe56": 100.0}},
        "schedule": [{"dt": "1 s", "flux": 0.0}],
        "options": {"mode": "coupled", "prune": "none"}
    });
    let outcome =
        Spec::from_json(&value.to_string()).and_then(|spec| run_synthetic(&spec, &prepared));
    let error = match outcome {
        Err(error) => error,
        Ok(_) => panic!("a library run with no spectrum has nothing to collapse against"),
    };
    assert!(
        !error.contains("1 groups"),
        "the zero-flux placeholder must not leak into the message: {error}"
    );
    let lowered = error.to_lowercase();
    assert!(
        lowered.contains("spectrum")
            && (lowered.contains("required")
                || lowered.contains("omitted")
                || lowered.contains("declare")),
        "{error}"
    );
}

/// Natural iron against a kerma table whose only row is the element `Fe`: the chain holds
/// Fe56 alone, so Fe54, Fe57 and Fe58 are composition isotopes that heat nothing.
fn run_natural_iron_with_element_kerma(require_complete: bool) -> Result<RunResult, String> {
    let (mut spec, prepared) = synthetic_gas_prepared("coupled");
    spec.options.gas = false;
    spec.material = serde_json::from_value(serde_json::json!({
        "mass_g": 1.0, "basis": "wt_percent", "composition": {"Fe": 100.0}
    }))
    .expect("material parses");
    spec.schedule = serde_json::from_value(serde_json::json!([{"dt": "1 s", "flux": 1.0}]))
        .expect("schedule parses");
    let path = std::env::temp_dir().join(format!(
        "actinv-kerma-{}-p140-pf-f2-{require_complete}.json",
        std::process::id()
    ));
    let table = serde_json::json!({
        "format": "actinv-kerma-table-1",
        "source": {"citation": "synthetic", "edition": "test", "url": "local"},
        "projectile": "neutron",
        "group_structure": "test-4g",
        "boundaries_eV": [1.0, 2.0, 3.0, 4.0, 5.0],
        "units": "kerma_barn_eV_per_group",
        "targets": {"Fe": vec![1.0; 4]},
    });
    std::fs::write(&path, table.to_string()).expect("kerma table is written");
    let location = path.to_string_lossy().into_owned();
    spec.kerma = Some(KermaOptions {
        table: HashedFileRef {
            sha256: file_sha256(&location).expect("kerma table hashes"),
            path: location,
        },
        require_complete,
        power_tolerance: 1.0e-3,
        max_substeps: 8,
        top: 5,
    });
    let result = run_synthetic(&spec, &prepared);
    std::fs::remove_file(&path).ok();
    result
}

#[test]
fn p140_pf_f2_require_complete_refuses_composition_isotopes_outside_the_chain() {
    let error = run_natural_iron_with_element_kerma(true)
        .err()
        .expect("Fe54 has a table row but is not a chain state, so it heats nothing");
    assert!(error.contains("kerma") && error.contains("Fe54"), "{error}");
}

#[test]
fn p140_pf_f2_composition_isotopes_outside_the_chain_are_listed_as_uncovered() {
    let result = run_natural_iron_with_element_kerma(false).expect("run succeeds");
    let listed = result.ledger["kerma"]["uncovered_composition_targets"]
        .as_array()
        .expect("uncovered list present");
    assert!(
        listed.iter().any(|name| name.as_str() == Some("Fe54")),
        "{listed:?}"
    );
    // Fe56 is a chain state with a row and is not listed
    assert!(!listed.iter().any(|name| name.as_str() == Some("Fe56")));
}
