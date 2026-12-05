//! Unit tests for the mesh runner.

use super::resume::resume_scan;
use super::selection::{
    lean_cell_text, maximal_step_out, run_result_field, step_field, RUN_RESULT_ACCESSOR_FIELDS,
    STEP_FIELDS,
};
use super::solve::flux_signature;
use super::spec::{MAX_THREADS, MESH_SPEC_SCHEMA};
use super::*;
use crate::run::{Heat, StepOut};
use crate::spec::{
    DecayRef, FissionYieldOptions, HashedFileRef, LibraryRef, Options, PhotonOptions, Step,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[test]
fn spliced_result_text_equals_round_tripped_record_byte_for_byte() {
    #[derive(serde::Serialize)]
    struct Record<T> {
        record: &'static str,
        ordinal: u64,
        result: T,
    }
    let mut result = serde_json::Map::new();
    let floats = [
        -0.0,
        0.0,
        f64::MIN_POSITIVE / 3.0,
        5e-324,
        f64::MAX,
        -1.7976931348623157e308,
        0.1,
        1.0 / 3.0,
        2.0f64.powi(60) + 1.0,
        123456789.12345679,
        6.02214076e23,
        1e-17,
        f64::NAN,
        f64::INFINITY,
    ];
    result.insert("floats".into(), serde_json::json!(floats));
    result.insert(
        "u64".into(),
        serde_json::json!([u64::MAX, 0u64, 1u64 << 53]),
    );
    result.insert("i64".into(), serde_json::json!([i64::MIN, -1i64, i64::MAX]));
    result.insert(
        "strings".into(),
        serde_json::json!([
            "quote \" backslash \\ tab \t",
            "\u{1}\u{1f}",
            "é ☢ 𝔸",
            "</script>"
        ]),
    );
    result.insert(
        "nested".into(),
        serde_json::json!({"z": [1.5, {"b": -0.0, "a": null}], "a": true}),
    );
    let text = serde_json::to_string(&serde_json::Value::Object(result)).unwrap();
    let round_tripped = serde_json::to_string(&Record {
        record: "cell",
        ordinal: 7,
        result: serde_json::from_str::<serde_json::Value>(&text).unwrap(),
    })
    .unwrap();
    let spliced = serde_json::to_string(&Record {
        record: "cell",
        ordinal: 7,
        result: serde_json::value::RawValue::from_string(text).unwrap(),
    })
    .unwrap();
    assert_eq!(spliced, round_tripped);
}

fn minimal_spec() -> MeshSpec {
    MeshSpec {
        spec: MESH_SPEC_SCHEMA.into(),
        title: String::new(),
        projectile: Projectile::Neutron,
        library: LibraryRef {
            path: "library.npz".into(),
            sha256: None,
        },
        decay: DecayRef {
            primary: "decay.dat".into(),
            fallback: None,
            overrides: None,
        },
        material: Material {
            mass_g: 1.0,
            basis: "wt_percent".into(),
            composition: BTreeMap::from([("FE".into(), 100.0)]),
            density_g_cm3: None,
        },
        flux: HashedFileRef {
            path: "flux.ndjson".into(),
            sha256: "0".repeat(64),
        },
        schedule: vec![Step {
            dt: "1 s".into(),
            flux: 1.0,
            spectrum: None,
            feed: None,
            removal: None,
            library: None,
            projectile: None,
            power_W_cm3: None,
            power_W_per_g: None,
            wall_loading_MW_m2: None,
            partition: None,
        }],
        options: Options::default(),
        photon: PhotonOptions::default(),
        fission_yields: FissionYieldOptions::default(),
        uncertainty: None,
        radiological: None,
        damage: None,
        self_shielding: None,
        summary: None,
        chunk_cells: 1,
        threads: 1,
        group_workloads: true,
        cell_result_fields: None,
        memory_limit_bytes: None,
        resume: false,
        materials: None,
    }
}

#[test]
fn mesh_controls_are_bounded() {
    let mut spec = minimal_spec();
    assert!(spec.validate().is_ok());
    spec.chunk_cells = 0;
    assert!(spec.validate().unwrap_err().contains("chunk_cells"));
    spec.chunk_cells = 1;
    spec.threads = MAX_THREADS + 1;
    assert!(spec.validate().unwrap_err().contains("threads"));
}

#[test]
fn mesh_schedule_refuses_a_library_override() {
    let mut spec = minimal_spec();
    spec.schedule[0].library = Some(LibraryRef {
        path: "other.npz".into(),
        sha256: None,
    });
    assert!(spec
        .validate()
        .unwrap_err()
        .contains("cannot declare a library override"));
    let mut spec = minimal_spec();
    spec.schedule[0].projectile = Some(Projectile::Triton);
    assert!(spec
        .validate()
        .unwrap_err()
        .contains("cannot declare a library override"));
}

fn write_minimal_canonical_flux(path: &Path, flux_units: &str) -> String {
    // `run_mesh`'s projectile/particle-label check fires immediately after
    // `FluxStream::open`, which only parses and validates the header line; no
    // cell or footer record is needed to exercise it.
    let header = serde_json::json!({
        "record": "header",
        "schema": "actinv-flux-1",
        "source": {
            "format": "test-fixture",
            "path": "fixture",
            "sha256": "0".repeat(64),
        },
        "energy_boundaries_eV": [1.0, 2.0],
        "flux_units": flux_units,
        "cell_count": 1,
        "geometry": null,
        "energy_floor": null,
    });
    std::fs::write(path, format!("{}\n", header)).unwrap();
    sha256_file(path).unwrap()
}

fn fixture_temp_path(label: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    std::env::temp_dir().join(format!(
        "actinv-p94-mesh-fixture-{label}-{}-{}.ndjson",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ))
}

#[test]
fn gamma_mesh_run_rejects_legacy_unlabelled_neutron_flux() {
    let flux_path = fixture_temp_path("gamma-vs-neutron-flux");
    let sha256 = write_minimal_canonical_flux(&flux_path, "n cm^-2 s^-1");
    let mut spec = minimal_spec();
    spec.projectile = Projectile::Gamma;
    spec.options.temperature_K = 0.0;
    spec.flux = HashedFileRef {
        path: flux_path.display().to_string(),
        sha256,
    };
    let output = fixture_temp_path("gamma-vs-neutron-out");
    let error = run_mesh(&spec, &output).unwrap_err();
    assert!(
        error.contains("canonical flux units") && error.contains("gamma"),
        "{error}"
    );
    assert!(!output.exists());
    std::fs::remove_file(&flux_path).unwrap();
}

#[test]
fn neutron_mesh_run_rejects_particle_labelled_flux() {
    let flux_path = fixture_temp_path("neutron-vs-particles-flux");
    let sha256 = write_minimal_canonical_flux(&flux_path, "particles cm^-2 s^-1");
    let mut spec = minimal_spec();
    spec.projectile = Projectile::Neutron;
    spec.flux = HashedFileRef {
        path: flux_path.display().to_string(),
        sha256,
    };
    let output = fixture_temp_path("neutron-vs-particles-out");
    let error = run_mesh(&spec, &output).unwrap_err();
    assert!(
        error.contains("canonical flux units") && error.contains("neutron"),
        "{error}"
    );
    assert!(!output.exists());
    std::fs::remove_file(&flux_path).unwrap();
}

fn write_particle_flux(path: &Path, particle: Option<&str>) -> String {
    let mut source = serde_json::json!({
        "format": "test-fixture",
        "path": "fixture",
        "sha256": "0".repeat(64),
    });
    if let Some(particle) = particle {
        source["metadata"] = serde_json::json!({ "particle": particle });
    }
    let header = serde_json::json!({
        "record": "header",
        "schema": "actinv-flux-1",
        "source": source,
        "energy_boundaries_eV": [1.0, 2.0],
        "flux_units": "particles cm^-2 s^-1",
        "cell_count": 1,
    });
    std::fs::write(path, format!("{}\n", header)).unwrap();
    sha256_file(path).unwrap()
}

fn particle_label_error(projectile: Projectile, particle: Option<&str>) -> String {
    let flux_path = fixture_temp_path("particle-label-flux");
    let sha256 = write_particle_flux(&flux_path, particle);
    let mut spec = minimal_spec();
    spec.projectile = projectile;
    spec.options.temperature_K = 0.0;
    spec.flux = HashedFileRef {
        path: flux_path.display().to_string(),
        sha256,
    };
    let output = fixture_temp_path("particle-label-out");
    let error = run_mesh(&spec, &output).unwrap_err();
    assert!(!output.exists());
    std::fs::remove_file(&flux_path).unwrap();
    error
}

#[test]
fn gamma_mesh_run_rejects_unlabelled_particle_flux() {
    let error = particle_label_error(Projectile::Gamma, None);
    assert!(
        error.contains("particle label (none)") && error.contains("gamma"),
        "{error}"
    );
}

#[test]
fn charged_mesh_run_rejects_photon_labelled_flux() {
    let error = particle_label_error(Projectile::Proton, Some("photon"));
    assert!(
        error.contains("particle label 'photon'") && error.contains("proton"),
        "{error}"
    );
}

#[test]
fn resume_scan_streams_complete_records_and_stops_at_a_torn_tail() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "actinv-mesh-resume-{}-{stamp}.ndjson",
        std::process::id()
    ));
    let header = b"{\"record\":\"header\"}\n";
    let cell = |ordinal: u64| {
        format!(
            "{{\"record\":\"cell\",\"ordinal\":{ordinal},\"result\":{{\"pruned_states\":{}}}}}\n",
            ordinal + 3
        )
    };
    let scan = |bytes: &[u8]| {
        std::fs::write(&path, bytes).unwrap();
        resume_scan(&path, header)
    };
    let two = [header.as_slice(), cell(0).as_bytes(), cell(1).as_bytes()].concat();
    // Two complete records plus a torn tail: resume after the second.
    let prefix = scan(&[two.as_slice(), b"{\"record\":\"ce"].concat())
        .unwrap()
        .unwrap();
    assert_eq!(prefix.offset, two.len() as u64);
    assert_eq!(
        prefix.cell_offsets,
        vec![header.len() as u64, (header.len() + cell(0).len()) as u64]
    );
    assert_eq!(prefix.pruned_states, vec![3, 4]);
    // An unparseable final complete line is also a torn write.
    assert_eq!(
        scan(&[two.as_slice(), b"garbage\n"].concat())
            .unwrap()
            .unwrap()
            .offset,
        two.len() as u64
    );
    // ... but an unparseable record followed by more data is corruption.
    assert!(
        scan(&[header.as_slice(), b"garbage\n", cell(0).as_bytes()].concat())
            .unwrap_err()
            .contains("corrupt record")
    );
    // A footer means the run is complete; an empty file starts from zero.
    assert!(
        scan(&[two.as_slice(), b"{\"record\":\"footer\"}\n"].concat())
            .unwrap()
            .is_none()
    );
    assert_eq!(scan(b"").unwrap().unwrap().offset, 0);
    assert!(scan(b"{\"record\":\"other\"}\n")
        .unwrap_err()
        .contains("fingerprint"));
    std::fs::remove_file(&path).unwrap();
}

use std::collections::BTreeSet;

/// A `StepOut` with every optional field unset and every collection
/// empty — the opposite extreme from `maximal_step_out`, used to test
/// the accessors' and the lean route's absence handling.
fn minimal_step() -> StepOut {
    StepOut {
        step: 3,
        t_s: 1.5,
        flux: 2.5,
        flux_weighted_time_s: 0.25,
        fluence_n_cm2: None,
        fluence_particles_cm2: None,
        inventory: Vec::new(),
        activity_Bq_per_g: BTreeMap::new(),
        heat_W_per_g: Heat {
            total: 0.0,
            alpha: 0.0,
            beta: 0.0,
            gamma: 0.0,
        },
        leakage_atoms_per_g: 0.0,
        removed_atoms_per_g: None,
        negative_atoms_zeroed: 0.0,
        total_atoms_per_g: 0.0,
        n_states_populated: 0,
        numerical_floor_atoms_per_g: 0.0,
        n_states_below_floor: 0,
        atoms_below_floor: 0.0,
        heat_bound_from_below_floor_W_per_g: 0.0,
        photon_source: None,
        uncertainty: None,
        radiological: None,
        damage: None,
        gas: None,
        summary: None,
        fission: None,
        kerma: None,
        power: None,
    }
}

/// A `RunResult` with every optional field populated (one step from
/// `maximal_step_out`, one from `minimal_step`, exercising both the
/// present and the absent case for every `steps.*` optional field).
fn populated_result() -> RunResult {
    RunResult {
        spec_title: "t".into(),
        entry_point: "run".into(),
        projectile: Some("triton".into()),
        mode: "auto".into(),
        pruned_states: 5,
        total_states: 9,
        steps: vec![maximal_step_out(), minimal_step()],
        pathways: vec![BTreeMap::new()],
        screen: Some(serde_json::json!({"ok": true})),
        pathway_closure: 0.01,
        isomer_pathway_shares: Some(Vec::new()),
        pathway_routes: Some(serde_json::json!({"schema": "actinv-pathways-1"})),
        ledger: serde_json::json!({"k": 1}),
        certificate: serde_json::json!({"c": 2}),
        ms: 12.5,
    }
}

/// A `RunResult` with every optional field unset — the opposite extreme.
fn minimal_result() -> RunResult {
    RunResult {
        spec_title: String::new(),
        entry_point: String::new(),
        projectile: None,
        mode: String::new(),
        pruned_states: 0,
        total_states: 0,
        steps: Vec::new(),
        pathways: Vec::new(),
        screen: None,
        pathway_closure: 0.0,
        isomer_pathway_shares: None,
        pathway_routes: None,
        ledger: serde_json::Value::Null,
        certificate: serde_json::Value::Null,
        ms: 0.0,
    }
}

#[test]
fn run_result_field_matches_the_value_route_for_every_name() {
    for result in [populated_result(), minimal_result()] {
        let whole = serde_json::to_value(&result).unwrap();
        for &name in RUN_RESULT_ACCESSOR_FIELDS {
            let expected = whole.get(name).cloned().unwrap_or(serde_json::Value::Null);
            let actual = run_result_field(&result, name).unwrap().unwrap();
            assert_eq!(actual, expected, "field {name}");
        }
    }
    assert!(run_result_field(&populated_result(), "not-a-field").is_none());
}

#[test]
fn step_field_matches_the_value_route_for_every_name() {
    for step in [maximal_step_out(), minimal_step()] {
        let whole = serde_json::to_value(&step).unwrap();
        for &name in STEP_FIELDS {
            let expected = whole.get(name).cloned().unwrap_or(serde_json::Value::Null);
            let actual = step_field(&step, name).unwrap().unwrap();
            assert_eq!(actual, expected, "field {name}");
        }
    }
    assert!(step_field(&maximal_step_out(), "not-a-field").is_none());
}

#[test]
fn run_result_accessor_fields_cover_every_key_a_populated_result_serializes() {
    let whole = serde_json::to_value(populated_result()).unwrap();
    let keys: BTreeSet<&str> = whole
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let names: BTreeSet<&str> = RUN_RESULT_ACCESSOR_FIELDS.iter().copied().collect();
    assert_eq!(names, keys);
}

#[test]
fn step_field_names_cover_every_key_a_populated_step_out_serializes() {
    let whole = serde_json::to_value(maximal_step_out()).unwrap();
    let keys: BTreeSet<&str> = whole
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let names: BTreeSet<&str> = STEP_FIELDS.iter().copied().collect();
    assert_eq!(names, keys);
}

#[test]
fn cell_result_fields_rejects_a_non_step_field_dotted_path() {
    let mut spec = minimal_spec();
    spec.cell_result_fields = Some(vec!["steps.not_a_field".into()]);
    assert!(spec.validate().unwrap_err().contains("not_a_field"));
}

#[test]
fn cell_result_fields_rejects_a_path_past_a_scalar() {
    let mut spec = minimal_spec();
    spec.cell_result_fields = Some(vec!["steps.t_s.extra".into()]);
    assert!(spec.validate().unwrap_err().contains("non-object"));
}

#[test]
fn cell_result_fields_rejects_an_unknown_key_under_an_object_field() {
    let mut spec = minimal_spec();
    spec.cell_result_fields = Some(vec!["steps.photon_source.not_a_key".into()]);
    assert!(spec.validate().unwrap_err().contains("not_a_key"));
}

#[test]
fn cell_result_fields_accepts_a_dynamic_map_field_whole_but_not_a_key_inside_it() {
    // `activity_Bq_per_g` is a nuclide -> f64 map: its keys are data, not part of the
    // static shape, so only the whole field is a valid selection.
    let mut spec = minimal_spec();
    spec.cell_result_fields = Some(vec!["steps.activity_Bq_per_g".into()]);
    assert!(spec.validate().is_ok());
    spec.cell_result_fields = Some(vec!["steps.activity_Bq_per_g.FE56".into()]);
    assert!(spec.validate().is_err());
}

#[test]
fn cell_result_fields_rejects_plain_steps_combined_with_a_dotted_entry() {
    let mut spec = minimal_spec();
    spec.cell_result_fields = Some(vec!["steps".into(), "steps.t_s".into()]);
    assert!(spec.validate().unwrap_err().contains("cannot combine"));
    spec.cell_result_fields = Some(vec!["steps.t_s".into()]);
    assert!(spec.validate().is_ok());
    spec.cell_result_fields = Some(vec!["steps".into()]);
    assert!(spec.validate().is_ok());
}

#[test]
fn cell_result_fields_accepts_the_g3_selection() {
    let mut spec = minimal_spec();
    spec.cell_result_fields = Some(vec![
        "mode".into(),
        "ledger".into(),
        "pruned_states".into(),
        "steps.photon_source.groups".into(),
        "steps.heat_W_per_g".into(),
        "steps.t_s".into(),
    ]);
    assert!(spec.validate().is_ok());
}

#[test]
fn lean_cell_text_always_excludes_ms_even_if_selected() {
    let result = populated_result();
    let text = lean_cell_text(&result, &["ms", "mode"], &[vec!["t_s"]]).unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(!value.as_object().unwrap().contains_key("ms"));
    assert!(value.as_object().unwrap().contains_key("mode"));
}

#[test]
fn lean_text_matches_the_pruned_subtree_of_the_full_value_route() {
    // The full route: the whole `RunResult` as a `Value`, minus `ms` (as
    // `result_without_timing` does for the unchanged route).
    let result = populated_result();
    let mut full = serde_json::to_value(&result).unwrap();
    full.as_object_mut().unwrap().remove("ms");

    let top_fields = ["mode", "ledger", "pruned_states"];
    let step_paths: Vec<Vec<&str>> = vec![
        vec!["photon_source", "groups"],
        vec!["heat_W_per_g"],
        vec!["t_s"],
    ];
    let lean_text = lean_cell_text(&result, &top_fields, &step_paths).unwrap();
    let lean: serde_json::Value = serde_json::from_str(&lean_text).unwrap();

    let full_steps = full["steps"].as_array().unwrap();
    let mut expected_steps = Vec::new();
    for step in full_steps {
        let mut expected = serde_json::Map::new();
        expected.insert("step".into(), step["step"].clone());
        if let Some(photon) = step.get("photon_source") {
            let mut pruned_photon = serde_json::Map::new();
            pruned_photon.insert("groups".into(), photon["groups"].clone());
            expected.insert(
                "photon_source".into(),
                serde_json::Value::Object(pruned_photon),
            );
        }
        expected.insert("heat_W_per_g".into(), step["heat_W_per_g"].clone());
        expected.insert("t_s".into(), step["t_s"].clone());
        expected_steps.push(serde_json::Value::Object(expected));
    }
    let mut expected_top = serde_json::Map::new();
    expected_top.insert("mode".into(), full["mode"].clone());
    expected_top.insert("ledger".into(), full["ledger"].clone());
    expected_top.insert("pruned_states".into(), full["pruned_states"].clone());
    expected_top.insert("steps".into(), serde_json::Value::Array(expected_steps));

    assert_eq!(lean, serde_json::Value::Object(expected_top));
}

#[test]
fn output_alias_resolves_to_the_canonical_input() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root =
        std::env::temp_dir().join(format!("actinv-mesh-path-{}-{stamp}", std::process::id()));
    let child = root.join("child");
    std::fs::create_dir_all(&child).unwrap();
    let input = root.join("flux.ndjson");
    std::fs::write(&input, b"fixture").unwrap();
    let alias = child.join("..").join("flux.ndjson");
    assert_eq!(
        resolved_path(&input).unwrap(),
        resolved_path(&alias).unwrap()
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn flux_signature_without_relative_error_matches_the_pre_p93_digest() {
    // The dedup signature must be byte-identical to its pre-flux-channel
    // form whenever `relative_error` is not passed (i.e. whenever the mesh
    // spec did not request the flux channel), so memoization for every
    // existing mesh run is completely unaffected by P93.
    let flux = [0.0_f64, 1.25, -3.5, f64::MIN_POSITIVE, 6.02214076e23];
    let material_sha: [u8; 32] = Sha256::digest(b"fixture material").into();
    let mut expected = Sha256::new();
    expected.update(material_sha);
    for value in &flux {
        expected.update(value.to_le_bytes());
    }
    let expected: [u8; 32] = expected.finalize().into();
    assert_eq!(flux_signature(&flux, None, &material_sha), expected);
    // Passing errors changes the digest (this is the P93 extension).
    let errors = [0.0_f64, 0.05, 0.0, 0.1, 0.0];
    assert_ne!(
        flux_signature(&flux, Some(&errors), &material_sha),
        expected
    );
}
