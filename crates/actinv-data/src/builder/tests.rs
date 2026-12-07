//! Unit tests for the library builder.

use super::*;

#[test]
fn write_json_atomic_publishes_and_leaves_no_temporary() {
    let directory = std::env::temp_dir().join(format!(
        "actinv-json-atomic-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    let path = directory.join("index.json");
    write_json_atomic(&path, &serde_json::json!({"a": 1})).unwrap();
    let value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(value["a"], 1);
    assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
    std::fs::remove_dir_all(&directory).unwrap();
}

fn table(y: [f64; 2]) -> Tabulated {
    Tabulated {
        interpolation: vec![(2, 2)],
        x: vec![1.0, 4.0],
        y: y.to_vec(),
    }
}

fn state_product(zap: i32, lfs: i32, table: Tabulated) -> ProductTable {
    ProductTable {
        zap,
        qm_ev: 1_000_000.0,
        qi_ev: 1_000_000.0 - f64::from(lfs) * 100_000.0,
        lfs,
        table,
    }
}

fn evaluation(projectile: Projectile) -> Evaluation {
    Evaluation {
        metadata: crate::activation::TargetMetadata {
            mat: 1,
            za: 26056,
            awr: 55.45,
            elis_ev: 0.0,
            lis: 0,
            liso: 0,
            awi: f64::from(projectile.za().1),
            nsub: projectile.nsub(),
            projectile,
            evaluation_temperature_k: 0.0,
        },
        mf2_sections: BTreeSet::new(),
        resonance: None,
        mf3: BTreeMap::from([(102, table([2.0, 2.0]))]),
        mf6: BTreeMap::new(),
        mf8: BTreeMap::new(),
        mf9: BTreeMap::new(),
        mf10: BTreeMap::new(),
    }
}

fn target_index(file: &str) -> TargetIndex {
    TargetIndex {
        file: file.into(),
        source_sha256: "0".repeat(64),
        mat: 1,
        za: 26056,
        liso: 0,
        lis: 0,
        elis_eV: 0.0,
        awr: 55.45,
        evaluation_temperature_K: 0.0,
        n_mf2: 0,
        n_mf3: 1,
        n_mf6: 0,
        n_mf8: 0,
        n_mf9: 0,
        n_mf10: 0,
        n_rows: 2,
        state_mappings: Vec::new(),
        ledger: Vec::new(),
    }
}

fn state_row(mt: i32, zap: i32, raw_lfs: i32, excitation_eV: Option<f64>) -> BuiltRow {
    BuiltRow {
        mt,
        zap,
        lfs: raw_lfs,
        lmf: 10,
        sigma: vec![0.25, 0.5],
        raw_state: Some(RawProductState {
            raw_lfs,
            elfs_eV: excitation_eV,
            qm_eV: excitation_eV.map(|value| value + 1_000_000.0),
            qi_eV: excitation_eV.map(|_| 1_000_000.0),
        }),
    }
}

fn state_target(
    file: &str,
    za: i32,
    liso: i32,
    lis: i32,
    elis_eV: f64,
    rows: Vec<BuiltRow>,
) -> BuiltTarget {
    let mut index = target_index(file);
    index.za = za;
    index.liso = liso;
    index.lis = lis;
    index.elis_eV = elis_eV;
    index.n_rows = rows.len();
    BuiltTarget { index, rows }
}

fn fixture_record(values: [&str; 6], mat: i32, mf: i32, mt: i32, sequence: i32) -> String {
    let data: String = values
        .into_iter()
        .map(|value| format!("{value:>11}"))
        .collect();
    format!("{data}{mat:>4}{mf:>2}{mt:>3}{sequence:>5}")
}

fn fixture_send(mat: i32, mf: i32) -> String {
    fixture_record(["", "", "", "", "", ""], mat, mf, 0, 99_999)
}

fn fixture_header(za: i32, mat: i32, elis: &str, lis: i32, liso: i32) -> Vec<String> {
    vec![
        fixture_record(
            [&za.to_string(), "55.45", "0", "0", "0", "0"],
            mat,
            1,
            451,
            1,
        ),
        fixture_record(
            [elis, "0", &lis.to_string(), &liso.to_string(), "0", "0"],
            mat,
            1,
            451,
            2,
        ),
        fixture_record(["1", "4", "1", "0", "10", "2025"], mat, 1, 451, 3),
        fixture_record(["0", "0", "0", "0", "0", "0"], mat, 1, 451, 4),
        fixture_send(mat, 1),
    ]
}

fn fixture_tab1(
    mat: i32,
    mf: i32,
    mt: i32,
    sequence: i32,
    head: [&str; 4],
    value: &str,
) -> Vec<String> {
    vec![
        fixture_record(
            [head[0], head[1], head[2], head[3], "1", "2"],
            mat,
            mf,
            mt,
            sequence,
        ),
        fixture_record(["2", "2", "", "", "", ""], mat, mf, mt, sequence + 1),
        fixture_record(["1", value, "4", value, "", ""], mat, mf, mt, sequence + 2),
    ]
}

fn fixture_product_tape() -> String {
    let mat = 2759;
    let mut lines = fixture_header(27059, mat, "0", 0, 0);
    lines.push(fixture_record(
        ["27059", "58.9", "0", "0", "0", "0"],
        mat,
        3,
        102,
        1,
    ));
    lines.extend(fixture_tab1(mat, 3, 102, 2, ["0", "0", "0", "0"], "2"));
    lines.push(fixture_send(mat, 3));
    lines.push(fixture_record(
        ["27059", "58.9", "0", "0", "2", "1"],
        mat,
        8,
        102,
        1,
    ));
    lines.push(fixture_record(
        ["26056", "0", "10", "0", "0", "0"],
        mat,
        8,
        102,
        2,
    ));
    lines.push(fixture_record(
        ["26056", "250000", "10", "5", "0", "0"],
        mat,
        8,
        102,
        3,
    ));
    lines.push(fixture_send(mat, 8));
    lines.push(fixture_record(
        ["27059", "58.9", "0", "0", "2", "0"],
        mat,
        10,
        102,
        1,
    ));
    lines.extend(fixture_tab1(
        mat,
        10,
        102,
        2,
        ["1000000", "1000000", "26056", "0"],
        "0.5",
    ));
    lines.extend(fixture_tab1(
        mat,
        10,
        102,
        5,
        ["1000000", "750000", "26056", "5"],
        "0.25",
    ));
    lines.push(fixture_send(mat, 10));
    format!("{}\n", lines.join("\n"))
}

#[test]
fn duplicate_target_error_names_both_sources() {
    let error = duplicate_target_error(&target_index("first.endf"), &target_index("second.endf"));
    assert!(error.contains("ZA=26056/LISO=0"), "{error}");
    assert!(error.contains("first.endf"), "{error}");
    assert!(error.contains("second.endf"), "{error}");
}

#[test]
fn generated_endf_fixture_builds_a_v2_physical_state_index() {
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);
    let fixture = std::env::temp_dir().join(format!(
        "actinv-p18-state-fixture-{}-{}-{}",
        std::process::id(),
        NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&fixture).unwrap();
    let input = fixture.join("input");
    std::fs::create_dir(&input).unwrap();
    let ground = fixture_header(26056, 2631, "0", 0, 0);
    let isomer = fixture_header(26056, 2632, "250000", 2, 1);
    std::fs::write(
        input.join("a-ground.endf"),
        format!("{}\n", ground.join("\n")),
    )
    .unwrap();
    std::fs::write(
        input.join("b-isomer.endf"),
        format!("{}\n", isomer.join("\n")),
    )
    .unwrap();
    std::fs::write(input.join("c-source.endf"), fixture_product_tape()).unwrap();

    let output = fixture.join("candidate.npz");
    let summary = build_library(
        &input,
        &output,
        &BuildOptions {
            format: LibraryFormat::Tendl,
            projectile: Some(Projectile::Neutron),
            groups: GroupStructure {
                name: "p18-fixture".into(),
                boundaries_ev: vec![1.0, 4.0],
            },
            temperature_K: 0.0,
            workers: 1,
            cache: None,
            grid_density: 1.0,
            strict_states: false,
            decay_path: None,
            decay_fallback_path: None,
            normalize_profile: NormalizeProfile::None,
            continue_on_error: false,
            spallation: None,
        },
    )
    .unwrap();
    let index: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&summary.index).unwrap()).unwrap();
    assert_eq!(index["schema"], "actinv-library-index-2");
    let mapping = index["targets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|target| target["za"] == 27059)
        .unwrap()["state_mappings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|mapping| mapping["raw_lfs"] == 5)
        .unwrap();
    assert_eq!(mapping["canonical_liso"], 1);
    assert_eq!(mapping["catalog_lis"], 2);
    assert_eq!(mapping["catalog_elis_eV"], 250_000.0);
    assert_eq!(mapping["decision"], "catalog_excitation_match");

    let library = crate::library::read_npz(output.to_str().unwrap()).unwrap();
    let row_number = library
        .rows
        .iter()
        .position(|row| (row.mt, row.zap, row.lfs, row.lmf) == (102, 26056, 1, 10))
        .unwrap();
    assert_eq!(library.sigma(row_number), &[0.25]);
    std::fs::remove_dir_all(fixture).unwrap();
}

#[test]
fn covariance_mf33_can_come_from_a_same_named_file() {
    use crate::covariance::{build_covariance, CovarianceBuildOptions};
    let fixture = std::env::temp_dir().join(format!(
        "actinv-mf33-from-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let input = fixture.join("input");
    std::fs::create_dir_all(&input).unwrap();
    let ground = fixture_header(26056, 2631, "0", 0, 0);
    let isomer = fixture_header(26056, 2632, "250000", 2, 1);
    std::fs::write(
        input.join("a-ground.endf"),
        format!("{}\n", ground.join("\n")),
    )
    .unwrap();
    std::fs::write(
        input.join("b-isomer.endf"),
        format!("{}\n", isomer.join("\n")),
    )
    .unwrap();
    std::fs::write(input.join("c-source.endf"), fixture_product_tape()).unwrap();
    let activation = fixture.join("activation.npz");
    build_library(
        &input,
        &activation,
        &BuildOptions {
            format: LibraryFormat::Tendl,
            projectile: Some(Projectile::Neutron),
            groups: GroupStructure {
                name: "p18-fixture".into(),
                boundaries_ev: vec![1.0, 4.0],
            },
            temperature_K: 0.0,
            workers: 1,
            cache: None,
            grid_density: 1.0,
            strict_states: false,
            decay_path: None,
            decay_fallback_path: None,
            normalize_profile: NormalizeProfile::None,
            continue_on_error: false,
            spallation: None,
        },
    )
    .unwrap();
    let mf33 = |mat: i32| {
        let lines = [
            fixture_record(["27059", "58.9", "0", "0", "0", "1"], mat, 33, 102, 1),
            fixture_record(["0", "0", "0", "102", "0", "1"], mat, 33, 102, 2),
            fixture_record(["0", "0", "1", "5", "6", "3"], mat, 33, 102, 3),
            fixture_record(["1", "2", "4", "0.01", "0.002", "0.04"], mat, 33, 102, 4),
            fixture_send(mat, 33),
        ];
        format!("{}{}\n", fixture_product_tape(), lines.join("\n"))
    };
    let build = |name: &str, mf33_from: Option<PathBuf>| {
        let output = fixture.join(name);
        build_covariance(
            &input,
            &activation,
            &output,
            &CovarianceBuildOptions {
                workers: 1,
                cache: None,
                mf33_from,
                mf32_capture: None,
            },
        )
        .map(|summary| {
            let index: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(summary.index).unwrap()).unwrap();
            (summary.components, index)
        })
    };

    let (components, plain) = build("plain.cov.npz", None).unwrap();
    assert_eq!(components, 0);
    assert!(plain["targets"]
        .as_array()
        .unwrap()
        .iter()
        .all(|target| target.get("mf33_source_sha256").is_none()));

    let overlay = fixture.join("mf33");
    std::fs::create_dir(&overlay).unwrap();
    std::fs::write(overlay.join("c-source.endf"), mf33(2759)).unwrap();
    let overlay_sha256 = sha256_file(overlay.join("c-source.endf")).unwrap();
    let (components, patched) = build("patched.cov.npz", Some(overlay.clone())).unwrap();
    assert_eq!(components, 1);
    for target in patched["targets"].as_array().unwrap() {
        let expected = (target["file"] == "c-source.endf").then_some(overlay_sha256.as_str());
        assert_eq!(target["mf33_source_sha256"].as_str(), expected);
        // the evaluation still binds by its own SHA-256
        let plain_target = &plain["targets"][target["target"].as_u64().unwrap() as usize];
        assert_eq!(target["source_sha256"], plain_target["source_sha256"]);
    }
    assert_ne!(
        patched["source_manifest_sha256"],
        plain["source_manifest_sha256"]
    );

    std::fs::write(overlay.join("c-source.endf"), mf33(9999)).unwrap();
    let error = build("foreign.cov.npz", Some(overlay.clone())).unwrap_err();
    assert!(
        error.contains("MAT=9999 has no matching activation target"),
        "{error}"
    );

    std::fs::write(overlay.join("c-source.endf"), fixture_product_tape()).unwrap();
    let error = build("empty.cov.npz", Some(overlay.clone())).unwrap_err();
    assert!(error.contains("has no MF=33 covariance"), "{error}");

    std::fs::write(overlay.join("c-source.endf"), mf33(2759)).unwrap();
    std::fs::write(overlay.join("d-unknown.endf"), mf33(2759)).unwrap();
    let error = build("unknown.cov.npz", Some(overlay)).unwrap_err();
    assert!(error.contains("has no input of the same name"), "{error}");
    std::fs::remove_dir_all(fixture).unwrap();
}

#[test]
fn aggregate_mt1_and_mt3_values_cannot_change_emitted_rows() {
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    let mut left = evaluation(Projectile::Neutron);
    left.mf3.insert(1, table([1.0, 2.0]));
    left.mf3.insert(3, table([3.0, 4.0]));
    let mut right = left.clone();
    right.mf3.insert(1, table([1e100, 1e-100]));
    right.mf3.insert(3, table([7.0, 8.0]));
    let settings = EvaluationBuildSettings {
        groups: &groups,
        temperature_K: 0.0,
        grid_density: 1.0,
        strict_states: false,
        normalize_state_sums: false,

        drop_orphan_sections: false,
    };
    let products = BTreeMap::from([(102, (0, 1))]);
    let left = build_evaluation(
        left,
        LibraryFormat::Tendl,
        "n-Fe056",
        &"0".repeat(64),
        settings,
        &products,
    )
    .unwrap();
    let right = build_evaluation(
        right,
        LibraryFormat::Tendl,
        "n-Fe056",
        &"0".repeat(64),
        settings,
        &products,
    )
    .unwrap();
    assert_eq!(left.rows.len(), right.rows.len());
    for (left, right) in left.rows.iter().zip(&right.rows) {
        assert_eq!(
            (left.mt, left.zap, left.lfs, left.lmf, &left.sigma),
            (right.mt, right.zap, right.lfs, right.lmf, &right.sigma)
        );
    }
}

#[test]
fn checkpoint_restores_exact_target_float_bits() {
    let original = target_index("rb94.endf");
    let awr = 105.98700000000001_f64;
    let temperature = -0.0_f64;
    let excitation = 123_456.789_012_345_67_f64;
    let mut cached = original;
    cached.awr = awr;
    cached.evaluation_temperature_K = temperature;
    cached.elis_eV = excitation;
    let bits = [
        cached.awr.to_bits(),
        cached.evaluation_temperature_K.to_bits(),
        cached.elis_eV.to_bits(),
    ];
    let text = serde_json::to_string(&cached).unwrap();
    let mut restored: TargetIndex = serde_json::from_str(&text).unwrap();
    restore_target_float_bits(&mut restored, bits);
    assert_eq!(restored.awr.to_bits(), awr.to_bits());
    assert_eq!(
        restored.evaluation_temperature_K.to_bits(),
        temperature.to_bits()
    );
    assert_eq!(restored.elis_eV.to_bits(), excitation.to_bits());
}

#[test]
fn charged_residual_arithmetic_includes_projectile() {
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    let products = BTreeMap::from([(102, (0, 1))]);
    let built = build_evaluation(
        evaluation(Projectile::Proton),
        LibraryFormat::Tendl,
        "p-Fe056",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,

            drop_orphan_sections: false,
        },
        &products,
    )
    .unwrap();
    assert_eq!(built.rows.len(), 2);
    assert_eq!(built.rows[0].zap, -1);
    assert_eq!(built.rows[1].zap, 27057);
    assert_eq!(built.rows[1].sigma, vec![2.0]);
}

/// Build the one-row capture evaluation of Fe-56 under `projectile` and return the residual ZAP of the MT=102 row.
fn capture_residual(projectile: Projectile) -> i32 {
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    let products = BTreeMap::from([(102, (0, 1))]);
    let built = build_evaluation(
        evaluation(projectile),
        LibraryFormat::Tendl,
        "x-Fe056",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,
            drop_orphan_sections: false,
        },
        &products,
    )
    .unwrap();
    assert_eq!(built.rows.len(), 2);
    built.rows[1].zap
}

#[test]
fn triton_and_helion_residual_arithmetic_includes_projectile() {
    // MT=102 is (x,gamma): the compound nucleus is target + projectile, so Fe-56 + t = Co-59 (Z+1, A+3)
    // and Fe-56 + He-3 = Ni-59 (Z+2, A+3). The delta table is written for a neutron incident; the
    // projectile (Z, A) in `residual_product` supplies the rest.
    assert_eq!(capture_residual(Projectile::Proton), 27057);
    assert_eq!(capture_residual(Projectile::Triton), 27059);
    assert_eq!(capture_residual(Projectile::Helion), 28059);
}

#[test]
fn triton_and_helion_residuals_follow_the_ejectile_mt_numbering() {
    // Net deltas are for the neutron-incident convention (target + n - ejectile); the same arithmetic
    // is exact for any projectile. Fe-56 (x,p): MT=103 delta (-1, 0).
    let proton_out = (-1, 0);
    // (t,p) -> Fe-58; (He-3,p) -> Co-58.
    assert_eq!(
        residual_product(26056, Projectile::Triton, proton_out),
        Some(26058)
    );
    assert_eq!(
        residual_product(26056, Projectile::Helion, proton_out),
        Some(27058)
    );
    // Same-particle emission closes on the target: (t,t') MT=105 delta (-1, -2), (He-3,He-3') MT=106
    // delta (-2, -2).
    assert_eq!(
        residual_product(26056, Projectile::Triton, (-1, -2)),
        Some(26056)
    );
    assert_eq!(
        residual_product(26056, Projectile::Helion, (-2, -2)),
        Some(26056)
    );
    // An unbound residual is refused rather than wrapped.
    assert_eq!(residual_product(1001, Projectile::Triton, (-3, -5)), None);
}

#[test]
fn triton_and_helion_libraries_use_the_charged_particle_group_structure() {
    for projectile in [Projectile::Triton, Projectile::Helion] {
        let mut options = BuildOptions {
            format: LibraryFormat::Tendl,
            projectile: Some(projectile),
            groups: GroupStructure::fispact_709().unwrap(),
            temperature_K: 0.0,
            workers: 1,
            cache: None,
            grid_density: 1.0,
            strict_states: false,
            decay_path: None,
            decay_fallback_path: None,
            normalize_profile: NormalizeProfile::None,
            continue_on_error: false,
            spallation: None,
        };
        let error = validate_options(&options).unwrap_err();
        assert!(error.contains("require fispact-162"), "{error}");
        options.groups = GroupStructure::fispact_162().unwrap();
        assert!(validate_options(&options).is_ok());
        options.temperature_K = 293.6;
        let error = validate_options(&options).unwrap_err();
        assert!(error.contains("0 K"), "{error}");
    }
}

#[test]
fn gamma_residual_arithmetic_shifts_by_one_mass_unit() {
    // MT=102 (radiative capture, mt_products.json delta (0,1), written for a neutron
    // incident) on Fe-56: for gamma the projectile mass is (0,0), so the formula's
    // "+incident.1-1" correction contributes -1 instead of neutron's 0, cancelling the
    // delta table's "+1 neutron absorbed" baseline exactly. Net: target unchanged
    // (26056), unlike the same MT/delta on a proton file (27057, Z+1/A+0).
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    let products = BTreeMap::from([(102, (0, 1))]);
    let built = build_evaluation(
        evaluation(Projectile::Gamma),
        LibraryFormat::Tendl,
        "g-Fe056",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,
            drop_orphan_sections: false,
        },
        &products,
    )
    .unwrap();
    assert_eq!(built.rows.len(), 2);
    assert_eq!(built.rows[1].zap, 26056);
    assert_eq!(built.rows[1].sigma, vec![2.0]);
}

#[test]
fn gamma_missing_mf8_resolves_ground_state_from_mt_definition() {
    // MT=50 ((gamma,n0)) with MF=3 but no MF=8 and no mt_products.json entry: the P94
    // missing-MF=8 rule must resolve the ground-state residual rather than dropping the
    // row or leaving it as unmapped leakage.
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    let mut input = evaluation(Projectile::Gamma);
    input.mf3 = BTreeMap::from([(50, table([2.0, 2.0]))]);
    let built = build_evaluation(
        input,
        LibraryFormat::Tendl,
        "g-Fe056",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,
            drop_orphan_sections: false,
        },
        &BTreeMap::new(),
    )
    .unwrap();
    let row = built
        .rows
        .iter()
        .find(|row| row.mt == 50 && row.zap > 0)
        .expect("MT50 product row present");
    assert_eq!(row.zap, 26055, "(gamma,n0): Z unchanged, A-1");
    assert_eq!(row.lmf, -1);
    assert!(
        built
            .index
            .ledger
            .iter()
            .any(|line| line.contains("MT50") && line.contains("ENDF MT reaction definition")),
        "ledger: {:?}",
        built.index.ledger
    );
}

#[test]
fn gamma_mt4_skipped_when_detail_present_but_resolved_when_sole_coverage() {
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    // MT4 duplicates MT50 detail already present: MT4 must be skipped, not double-counted.
    let mut with_detail = evaluation(Projectile::Gamma);
    with_detail.mf3 = BTreeMap::from([(4, table([9.0, 9.0])), (50, table([2.0, 2.0]))]);
    let built = build_evaluation(
        with_detail,
        LibraryFormat::Tendl,
        "g-Fe056",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,
            drop_orphan_sections: false,
        },
        &BTreeMap::new(),
    )
    .unwrap();
    assert!(!built.rows.iter().any(|row| row.mt == 4));
    assert!(built.rows.iter().any(|row| row.mt == 50 && row.zap > 0));

    // MT4 is the only coverage of the channel: it must be resolved, not dropped.
    let mut sole = evaluation(Projectile::Gamma);
    sole.mf3 = BTreeMap::from([(4, table([9.0, 9.0]))]);
    let built = build_evaluation(
        sole,
        LibraryFormat::Tendl,
        "g-Fe056",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,
            drop_orphan_sections: false,
        },
        &BTreeMap::new(),
    )
    .unwrap();
    let row = built
        .rows
        .iter()
        .find(|row| row.mt == 4 && row.zap > 0)
        .expect("MT4 product row present as sole coverage");
    assert_eq!(row.zap, 26055);

    // Real TENDL-2025 evaluations (Ta-181, W-186) carry genuine MF=8+MF=10 state
    // data for MT=4 *simultaneously* with MT50/51/91 detail in MF=3. The declared
    // MT=4 carries the channel (state-resolved) and the detail MTs are skipped, so
    // the single-neutron channel is counted exactly once.
    let mut both = evaluation(Projectile::Gamma);
    both.mf3 = BTreeMap::from([(4, table([9.0, 9.0])), (50, table([2.0, 2.0]))]);
    both.mf8.insert(
        4,
        vec![ProductRef {
            zap: 26055,
            elfs_ev: 0.0,
            lfs: 0,
            lmf: 10,
        }],
    );
    both.mf10
        .insert(4, vec![state_product(26055, 0, table([9.0, 9.0]))]);
    let built = build_evaluation(
        both,
        LibraryFormat::Tendl,
        "g-Fe056",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,
            drop_orphan_sections: false,
        },
        &BTreeMap::new(),
    )
    .unwrap();
    let mt4_row = built
        .rows
        .iter()
        .find(|row| row.mt == 4 && row.zap > 0)
        .expect("MT4 product row present via its own MF=8 declaration, not skipped");
    assert_eq!(mt4_row.zap, 26055);
    assert!(
        !built.rows.iter().any(|row| row.mt == 50),
        "MT50 detail must be skipped when MT4 carries its own MF=8 declaration"
    );
    assert!(built
        .index
        .ledger
        .iter()
        .any(|line| line.starts_with("MT50:") && line.contains("duplicates MT4")));
}

#[test]
fn gamma_photofission_yields_fail_closed() {
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    let mut input = evaluation(Projectile::Gamma);
    input.mf3.clear();
    input.mf10.insert(
        18,
        vec![
            state_product(-1, -1, table([1.0, 1.0])),
            state_product(54140, 0, table([0.1, 0.1])),
        ],
    );
    let error = build_evaluation(
        input,
        LibraryFormat::Tendl,
        "g-U238",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,
            drop_orphan_sections: false,
        },
        &BTreeMap::new(),
    )
    .unwrap_err();
    assert!(
        error.contains("photofission") && error.contains("out of scope"),
        "{error}"
    );
}

fn threshold_ramp(y_at_start: f64, law: i32) -> Tabulated {
    Tabulated {
        interpolation: vec![(3, law)],
        x: vec![13.2, 14.0, 20.0],
        y: vec![0.0, y_at_start, y_at_start],
    }
}

fn threshold_evaluation(projectile: Projectile, states: Vec<ProductTable>) -> Evaluation {
    let mut input = evaluation(projectile);
    input.mf3.clear();
    input.mf3.insert(
        4,
        Tabulated {
            interpolation: vec![(2, 2)],
            x: vec![14.0, 20.0],
            y: vec![1.0e-3, 1.0e-3],
        },
    );
    input.mf8.insert(
        4,
        states
            .iter()
            .map(|state| ProductRef {
                zap: state.zap,
                elfs_ev: state.qm_ev - state.qi_ev,
                lfs: state.lfs,
                lmf: 10,
            })
            .collect(),
    );
    input.mf10.insert(4, states);
    input
}

fn threshold_build(input: Evaluation, normalize_state_sums: bool) -> BuiltTarget {
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![13.0, 14.0, 20.0],
    };
    build_evaluation(
        input,
        LibraryFormat::Tendl,
        "g-Fe056",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums,
            drop_orphan_sections: false,
        },
        &BTreeMap::new(),
    )
    .unwrap()
}

fn mt4_group_sum(built: &BuiltTarget, group: usize) -> f64 {
    built
        .rows
        .iter()
        .filter(|row| row.mt == 4 && row.zap > 0)
        .map(|row| row.sigma[group])
        .sum()
}

#[test]
fn p100_threshold_extension_prepends_the_state_sum_under_a_profile() {
    let states = vec![
        state_product(26055, 0, threshold_ramp(0.4e-3, 2)),
        state_product(26055, 1, threshold_ramp(0.5e-3, 2)),
    ];
    let mut input = threshold_evaluation(Projectile::Gamma, states.clone());
    let ledger = extend_mf3_below_states(&mut input).unwrap();
    assert_eq!(ledger.len(), 1, "{ledger:?}");
    assert!(
        ledger[0].starts_with("MT4: MF=3 threshold extension:"),
        "{ledger:?}"
    );
    let extended = &input.mf3[&4];
    assert_eq!(extended.x, vec![13.2, 14.0, 14.0, 20.0]);
    assert_eq!(extended.y, vec![0.0, 0.9e-3, 1.0e-3, 1.0e-3]);
    assert_eq!(extended.interpolation, vec![(3, 2), (4, 2)]);

    let built = threshold_build(threshold_evaluation(Projectile::Gamma, states), true);
    assert!(
        mt4_group_sum(&built, 0) > 0.0,
        "threshold group lost: {:?}",
        built.index.ledger
    );
    assert!(built
        .index
        .ledger
        .iter()
        .any(|line| line.starts_with("MT4: MF=3 threshold extension:")));
}

#[test]
fn p100_threshold_extension_is_absent_without_a_profile() {
    let states = vec![
        state_product(26055, 0, threshold_ramp(0.4e-3, 2)),
        state_product(26055, 1, threshold_ramp(0.5e-3, 2)),
    ];
    let built = threshold_build(threshold_evaluation(Projectile::Gamma, states), false);
    assert_eq!(mt4_group_sum(&built, 0), 0.0);
    assert!(!built
        .index
        .ledger
        .iter()
        .any(|line| line.contains("MF=3 threshold extension")));
}

#[test]
fn p100_threshold_extension_is_gamma_only() {
    let states = vec![state_product(26055, 0, threshold_ramp(0.9e-3, 2))];
    let input = threshold_evaluation(Projectile::Neutron, states);
    let built = threshold_build(input, true);
    assert_eq!(mt4_group_sum(&built, 0), 0.0);
    assert!(!built
        .index
        .ledger
        .iter()
        .any(|line| line.contains("MF=3 threshold extension")));
}

#[test]
fn p100_threshold_extension_requires_lin_lin_states_below_the_first_point() {
    let states = vec![
        state_product(26055, 0, threshold_ramp(0.4e-3, 2)),
        state_product(26055, 1, threshold_ramp(0.5e-3, 1)),
    ];
    let mut input = threshold_evaluation(Projectile::Gamma, states);
    let original = input.mf3[&4].clone();
    let ledger = extend_mf3_below_states(&mut input).unwrap();
    assert_eq!(input.mf3[&4], original);
    assert_eq!(ledger.len(), 1, "{ledger:?}");
    assert!(
        ledger[0].starts_with("MT4: MF=3 threshold extension not applied:")
            && ledger[0].contains("ZAP=26055/LFS=1"),
        "{ledger:?}"
    );
}

#[test]
fn p100_threshold_extension_ignores_states_that_are_zero_below_the_first_point() {
    let zero_below = Tabulated {
        interpolation: vec![(3, 2)],
        x: vec![13.2, 14.0, 20.0],
        y: vec![0.0, 0.0, 0.9e-3],
    };
    let mut input =
        threshold_evaluation(Projectile::Gamma, vec![state_product(26055, 0, zero_below)]);
    let original = input.mf3[&4].clone();
    assert!(extend_mf3_below_states(&mut input).unwrap().is_empty());
    assert_eq!(input.mf3[&4], original);
}

#[test]
fn p100_threshold_extension_joins_without_a_doubled_point_when_values_agree() {
    let mut input = threshold_evaluation(
        Projectile::Gamma,
        vec![state_product(26055, 0, threshold_ramp(1.0e-3, 2))],
    );
    let ledger = extend_mf3_below_states(&mut input).unwrap();
    assert_eq!(ledger.len(), 1, "{ledger:?}");
    let extended = &input.mf3[&4];
    assert_eq!(extended.x, vec![13.2, 14.0, 20.0]);
    assert_eq!(extended.y, vec![0.0, 1.0e-3, 1.0e-3]);
    assert_eq!(extended.interpolation, vec![(2, 2), (3, 2)]);
}

fn zero_izap_photofission_build(
    mf3_total: bool,
    sections: Vec<ProductTable>,
    normalize_state_sums: bool,
) -> Result<BuiltTarget, String> {
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    let mut input = evaluation(Projectile::Gamma);
    input.mf3.clear();
    input.mf6.clear();
    input.mf8.clear();
    input.mf9.clear();
    input.mf10.clear();
    if mf3_total {
        input.mf3.insert(18, table([1.0, 1.0]));
    }
    input.mf8.insert(
        18,
        vec![ProductRef {
            zap: 0,
            elfs_ev: 0.0,
            lfs: 0,
            lmf: 10,
        }],
    );
    input.mf10.insert(18, sections);
    build_evaluation(
        input,
        LibraryFormat::Tendl,
        "g-Pb208",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums,
            drop_orphan_sections: false,
        },
        &BTreeMap::new(),
    )
}

#[test]
fn gamma_zero_izap_photofission_total_is_the_sentinel_under_a_profile() {
    let built =
        zero_izap_photofission_build(false, vec![state_product(0, 0, table([2.0, 2.0]))], true)
            .unwrap();
    assert!(
        built
            .index
            .ledger
            .iter()
            .any(|line| line.contains("IZAP=0 LFS=0 total-photofission encoding")),
        "{:?}",
        built.index.ledger
    );
    // The same rows as the TENDL-2025 IZAP=-1 sentinel encoding of the same data.
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    let mut sentinel = evaluation(Projectile::Gamma);
    sentinel.mf3.clear();
    sentinel.mf6.clear();
    sentinel.mf8.clear();
    sentinel.mf9.clear();
    sentinel.mf10.clear();
    sentinel
        .mf10
        .insert(18, vec![state_product(-1, 0, table([2.0, 2.0]))]);
    let reference = build_evaluation(
        sentinel,
        LibraryFormat::Tendl,
        "g-Pb208",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: true,
            drop_orphan_sections: false,
        },
        &BTreeMap::new(),
    )
    .unwrap();
    let shape = |target: &BuiltTarget| {
        target
            .rows
            .iter()
            .map(|row| (row.mt, row.zap, row.lfs, row.lmf, row.sigma.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(shape(&built), shape(&reference));
    assert!(shape(&built).iter().all(|row| row.0 != 18 || row.1 <= 0));
}

#[test]
fn gamma_zero_izap_photofission_total_fails_closed_without_a_profile() {
    let error =
        zero_izap_photofission_build(false, vec![state_product(0, 0, table([2.0, 2.0]))], false)
            .unwrap_err();
    assert!(error.contains("photofission"), "{error}");
}

#[test]
fn gamma_zero_izap_photofission_rejects_other_shapes() {
    let second_section = zero_izap_photofission_build(
        false,
        vec![
            state_product(0, 0, table([2.0, 2.0])),
            state_product(54140, 0, table([0.1, 0.1])),
        ],
        true,
    );
    let with_mf3 =
        zero_izap_photofission_build(true, vec![state_product(0, 0, table([1.0, 1.0]))], true);
    let isomer =
        zero_izap_photofission_build(false, vec![state_product(0, 1, table([2.0, 2.0]))], true);
    for (name, result) in [
        ("second MF=10 section", second_section),
        ("MF=3 MT18 present", with_mf3),
        ("LFS=1", isomer),
    ] {
        let Err(error) = result else {
            panic!("{name}: the IZAP=0 reading must not apply")
        };
        assert!(error.contains("photofission"), "{name}: {error}");
    }
}

#[test]
fn gamma_build_options_reject_nonzero_temperature() {
    let options = BuildOptions {
        format: LibraryFormat::Tendl,
        projectile: Some(Projectile::Gamma),
        groups: GroupStructure::fispact_162().unwrap(),
        temperature_K: 293.6,
        workers: 1,
        cache: None,
        grid_density: 1.0,
        strict_states: false,
        decay_path: None,
        decay_fallback_path: None,
        normalize_profile: NormalizeProfile::None,
        continue_on_error: false,
        spallation: None,
    };
    let error = validate_options(&options).unwrap_err();
    assert!(error.contains("gamma") && error.contains("0 K"), "{error}");
}

#[test]
fn gamma_build_options_require_162_groups() {
    let options = BuildOptions {
        format: LibraryFormat::Tendl,
        projectile: Some(Projectile::Gamma),
        groups: GroupStructure::fispact_709().unwrap(),
        temperature_K: 0.0,
        workers: 1,
        cache: None,
        grid_density: 1.0,
        strict_states: false,
        decay_path: None,
        decay_fallback_path: None,
        normalize_profile: NormalizeProfile::None,
        continue_on_error: false,
        spallation: None,
    };
    let error = validate_options(&options).unwrap_err();
    assert!(error.contains("162"), "{error}");
}

#[test]
fn fispact_structures_are_matched_to_projectiles() {
    for name in [
        "fispact-66",
        "fispact-175",
        "fispact-616",
        "fispact-709",
        "fispact-1102",
    ] {
        let groups = GroupStructure::resolve(name).unwrap();
        check_fispact_structure(&groups, Projectile::Neutron, "libraries").unwrap();
        let error = check_fispact_structure(&groups, Projectile::Proton, "libraries").unwrap_err();
        assert!(error.contains("fispact-162"), "{name}: {error}");
    }
    let ccfe_162 = GroupStructure::fispact_162().unwrap();
    check_fispact_structure(&ccfe_162, Projectile::Gamma, "libraries").unwrap();
    assert!(check_fispact_structure(&ccfe_162, Projectile::Neutron, "libraries").is_err());
    // Custom names carry their own boundaries; a refined fispact name is still not a vendored grid.
    let custom = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 2.0],
    };
    check_fispact_structure(&custom, Projectile::Neutron, "libraries").unwrap();
    let refined = GroupStructure::resolve("fispact-709x2").unwrap();
    assert!(check_fispact_structure(&refined, Projectile::Neutron, "libraries").is_err());
}

#[test]
fn resonance_sections_fail_closed_until_processed() {
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    let mut evaluation = evaluation(Projectile::Neutron);
    evaluation.mf2_sections.insert(151);
    let error = build_evaluation(
        evaluation,
        LibraryFormat::Tendl,
        "n-Fe056",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,

            drop_orphan_sections: false,
        },
        &BTreeMap::new(),
    )
    .unwrap_err();
    assert!(
        error.contains("without parsed resonance parameters"),
        "{error}"
    );
}

#[test]
fn unsupported_rml_cannot_fall_back_to_mf3() {
    use crate::resonance::{
        ParticlePair, RMatrixLimited, RangeData, ResonanceEvaluation, ResonanceIsotope,
        ResonanceRange, RmlChannel, RmlResonance, SpinGroup,
    };

    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    let mut input = evaluation(Projectile::Neutron);
    input.mf2_sections.insert(151);
    input.resonance = Some(ResonanceEvaluation {
        za: 26056,
        awr: 55.45,
        isotopes: vec![ResonanceIsotope {
            zai: 26056,
            abundance: 1.0,
            fission_widths: false,
            ranges: vec![ResonanceRange {
                energy_min: 1.0,
                energy_max: 4.0,
                lru: 1,
                lrf: 7,
                naps: 1,
                scattering_radius: None,
                data: RangeData::RMatrixLimited(RMatrixLimited {
                    reduced_widths: false,
                    krm: 3,
                    particle_pairs: vec![ParticlePair {
                        mass_a: 1.0,
                        mass_b: 55.0,
                        za: 0,
                        zb: 26,
                        spin_a: 0.5,
                        spin_b: 0.0,
                        q_value: 0.0,
                        penetrability: 1,
                        shift: 0,
                        mt: 2,
                        parity_a: 1,
                        parity_b: 1,
                    }],
                    spin_groups: vec![SpinGroup {
                        spin: 0.5,
                        parity: 1.0,
                        channels: vec![RmlChannel {
                            pair: 0,
                            l: 0,
                            spin: 0.5,
                            boundary: 0.0,
                            effective_radius: 0.5,
                            true_radius: 0.5,
                        }],
                        resonances: vec![RmlResonance {
                            energy: 2.0,
                            widths: vec![0.4],
                        }],
                        backgrounds: Vec::new(),
                        phase_shifts: Vec::new(),
                    }],
                }),
            }],
        }],
    });
    let error = build_evaluation(
        input,
        LibraryFormat::Tendl,
        "n-Fe056",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,

            drop_orphan_sections: false,
        },
        &BTreeMap::new(),
    )
    .unwrap_err();
    assert!(
        error.contains("needs exactly one eliminated MT=102 channel"),
        "{error}"
    );
}

#[test]
fn resonance_only_capture_uses_an_explicit_zero_background() {
    use crate::resonance::{
        LegacyLGroup, LegacyResolved, LegacyResonance, RangeData, ResonanceEvaluation,
        ResonanceIsotope, ResonanceRange,
    };

    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    let mut input = evaluation(Projectile::Neutron);
    input.mf3.clear();
    input.mf2_sections.insert(151);
    input.resonance = Some(ResonanceEvaluation {
        za: 26056,
        awr: 55.45,
        isotopes: vec![ResonanceIsotope {
            zai: 26056,
            abundance: 1.0,
            fission_widths: false,
            ranges: vec![ResonanceRange {
                energy_min: 1.0,
                energy_max: 4.0,
                lru: 1,
                lrf: 1,
                naps: 1,
                scattering_radius: None,
                data: RangeData::BreitWigner(LegacyResolved {
                    spin: 0.0,
                    ap: 0.5,
                    groups: vec![LegacyLGroup {
                        awri: 55.45,
                        apl: 0.0,
                        qx: 0.0,
                        l: 0,
                        lrx: 0,
                        resonances: vec![LegacyResonance {
                            energy: 2.0,
                            spin: 0.5,
                            total: 0.2,
                            neutron: 0.1,
                            capture: 0.1,
                            fission_a: 0.0,
                            fission_b: 0.0,
                        }],
                    }],
                }),
            }],
        }],
    });
    let built = build_evaluation(
        input,
        LibraryFormat::Tendl,
        "n-Fe056",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,

            drop_orphan_sections: false,
        },
        &BTreeMap::from([(102, (0, 1))]),
    )
    .unwrap();

    assert_eq!(built.rows.len(), 2);
    assert!(built.rows.iter().all(|row| row.mt == 102));
    assert!(built.rows.iter().all(|row| row.sigma[0] > 0.0));
    assert!(built
        .index
        .ledger
        .iter()
        .any(|entry| entry.contains("explicit zero background used")));
}

#[test]
fn inelastic_descriptors_validate_ground_and_metastable_before_ground_omission() {
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    let mut input = evaluation(Projectile::Neutron);
    input.mf3.clear();
    input.mf8.insert(
        4,
        vec![
            ProductRef {
                zap: 26056,
                elfs_ev: 0.0,
                lfs: 0,
                lmf: 10,
            },
            ProductRef {
                zap: 26056,
                elfs_ev: 250_000.0,
                lfs: 2,
                lmf: 10,
            },
        ],
    );
    input.mf10.insert(
        4,
        vec![
            ProductTable {
                zap: 26056,
                qm_ev: 1_000_000.0,
                qi_ev: 1_000_000.0,
                lfs: 0,
                table: table([3.0, 3.0]),
            },
            ProductTable {
                zap: 26056,
                qm_ev: 1_000_000.0,
                qi_ev: 750_000.0,
                lfs: 2,
                table: table([0.25, 0.25]),
            },
        ],
    );
    // P38: an MF=10-only MT is admitted with the self-comparator —
    // internal completeness, ledgered, not an independent total.
    let missing_total = build_evaluation(
        input.clone(),
        LibraryFormat::Tendl,
        "n-Fe056m",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,

            drop_orphan_sections: false,
        },
        &BTreeMap::new(),
    )
    .unwrap();
    assert!(
        missing_total
            .index
            .ledger
            .iter()
            .any(|entry| entry.contains("missing_total_self_comparator")),
        "{:?}",
        missing_total.index.ledger
    );
    input.mf3.insert(4, table([4.0, 4.0]));
    let built = build_evaluation(
        input.clone(),
        LibraryFormat::Tendl,
        "n-Fe056m",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,

            drop_orphan_sections: false,
        },
        &BTreeMap::new(),
    )
    .unwrap();
    assert_eq!(built.rows.len(), 2);
    assert_eq!((built.rows[0].mt, built.rows[0].zap), (4, -1));
    assert_eq!(built.rows[0].sigma, vec![0.25]);
    assert_eq!(
        (
            built.rows[1].mt,
            built.rows[1].zap,
            built.rows[1].lfs,
            built.rows[1].lmf,
        ),
        (4, 26056, 2, 10)
    );
    assert_eq!(built.rows[1].sigma, vec![0.25]);

    input.mf8.get_mut(&4).unwrap()[0].zap = 25056;
    let error = build_evaluation(
        input,
        LibraryFormat::Tendl,
        "n-Fe056m",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,

            drop_orphan_sections: false,
        },
        &BTreeMap::new(),
    )
    .unwrap_err();
    assert!(error.contains("conflict with MF=10 products"), "{error}");
}

#[test]
fn pointwise_state_partial_audit_counts_union_grid_and_state_sum() {
    let total = table([1.0, 1.0]);
    let excess = state_product(
        26056,
        1,
        Tabulated {
            interpolation: vec![(3, 2)],
            x: vec![1.0, 2.0, 4.0],
            y: vec![0.5, 1.1, 0.5],
        },
    );
    let audit = audit_pointwise_state_partials(102, &total, &[&excess]).unwrap();
    assert_eq!(audit.partial_excesses, 2);
    assert_eq!(audit.sum_excesses, 2);
    assert!(audit.max_relative_excess > 0.0);

    let ground = state_product(26056, 0, table([0.6, 0.6]));
    let isomer = state_product(26056, 1, table([0.5, 0.5]));
    let audit = audit_pointwise_state_partials(102, &total, &[&ground, &isomer]).unwrap();
    assert_eq!(audit.partial_excesses, 0);
    // The left limit at the leftmost union abscissa is zero for every
    // table, so only three (energy, side) comparisons carry the 1.1 b sum.
    assert_eq!(audit.sum_excesses, 3);
}

#[test]
fn pointwise_state_partial_audit_checks_left_side_of_double_points() {
    let total = Tabulated {
        interpolation: vec![(4, 2)],
        x: vec![1.0, 2.0, 2.0, 4.0],
        y: vec![2.0, 0.5, 2.0, 2.0],
    };
    let partial = state_product(
        26056,
        1,
        Tabulated {
            interpolation: vec![(4, 2)],
            x: vec![1.0, 2.0, 2.0, 4.0],
            y: vec![1.0, 1.0, 1.0, 1.0],
        },
    );
    let audit = audit_pointwise_state_partials(102, &total, &[&partial]).unwrap();
    assert_eq!(audit.partial_excesses, 1);
    assert_eq!(audit.sum_excesses, 1);
}

#[test]
fn collapsed_state_partial_audit_uses_the_stricter_frozen_tolerance() {
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    let total = table([0.0, 0.0]);
    let partial = state_product(26056, 1, table([5e-13, 5e-13]));
    let pointwise = audit_pointwise_state_partials(102, &total, &[&partial]).unwrap();
    assert_eq!(pointwise.excesses(), 0);
    let collapsed_total = checked_collapse(&groups, &total, "total").unwrap();
    let collapsed_products = collapse_mf10_products(&groups, 102, &[&partial]).unwrap();
    let audit = audit_collapsed_state_partials(102, &collapsed_total, &collapsed_products).unwrap();
    assert_eq!(audit.partial_excesses, 1);
    assert_eq!(audit.sum_excesses, 1);
    assert_eq!(audit.max_relative_excess, f64::INFINITY);
}

#[test]
fn runtime_reconciliation_leaves_conformant_sums_byte_identical() {
    let total = vec![1.0, 2.0];
    let mut ground = vec![0.6, 0.4];
    let mut isomer = vec![0.3, 0.0];
    let report = reconcile_emitted_states(
        102,
        10,
        26056,
        &mut [&mut ground, &mut isomer],
        &total,
        false,
        false,
        false,
        2631,
        26000,
        &"f".repeat(64),
    )
    .unwrap();
    assert_eq!(report.checked, 2);
    assert_eq!(report.scaled, 0);
    assert_eq!(ground, vec![0.6, 0.4]);
    assert_eq!(isomer, vec![0.3, 0.0]);
}

#[test]
fn runtime_reconciliation_scales_inside_envelope_preserving_ratios_and_zero() {
    let total = vec![1.0, 4.0];
    let mut ground = vec![0.6005, 0.0];
    let mut isomer = vec![0.4, 2.0];
    let report = reconcile_emitted_states(
        102,
        10,
        26056,
        &mut [&mut ground, &mut isomer],
        &total,
        false,
        false,
        false,
        2631,
        26000,
        &"f".repeat(64),
    )
    .unwrap();
    assert_eq!(report.scaled, 1);
    assert_eq!(report.checked, 2);
    let sum: f64 = ground[0] + isomer[0];
    assert!(sum <= 1.0, "reconciled sum {sum} exceeds the runtime total");
    assert!(
        (ground[0] / isomer[0] - 0.6005 / 0.4).abs() < 1e-15,
        "common-factor scaling must preserve state ratios: {ground:?} {isomer:?}"
    );
    assert_eq!(ground[1], 0.0);
    assert_eq!(isomer[1], 2.0);
    assert!((0.6005 * report.min_scale - ground[0]).abs() < 1e-16);
}

#[test]
fn runtime_reconciliation_fails_closed_outside_the_standard_envelope() {
    let total = vec![1.0];
    let mut ground = vec![0.7];
    let mut isomer = vec![0.302];
    let error = reconcile_emitted_states(
        16,
        10,
        85197,
        &mut [&mut ground, &mut isomer],
        &total,
        false,
        false,
        false,
        8533,
        85000,
        &"a".repeat(64),
    )
    .unwrap_err();
    for required in [
        "MT16/MF=10 ZAP=85197 group 0",
        "emitted state sum 1.002",
        "runtime total 1.00000000000000000e0",
        "outside the frozen 0.001 standard envelope",
        "MAT=8533",
        "ZA=85000",
        "source_sha256=",
        "fails closed",
    ] {
        assert!(error.contains(required), "{error} missing '{required}'");
    }
    assert_eq!(ground, vec![0.7], "failed rows must not be scaled");
    assert_eq!(isomer, vec![0.302]);
}

#[test]
fn runtime_reconciliation_zero_total_uses_the_absolute_bound() {
    let total = vec![0.0];
    let mut ground = vec![0.0006];
    let mut isomer = vec![0.0003];
    let report = reconcile_emitted_states(
        102,
        10,
        26056,
        &mut [&mut ground, &mut isomer],
        &total,
        false,
        false,
        false,
        2631,
        26000,
        &"f".repeat(64),
    )
    .unwrap();
    assert_eq!(report.scaled, 1);
    assert_eq!(ground, vec![0.0]);
    assert_eq!(isomer, vec![0.0]);

    let mut excess = vec![0.002];
    let error = reconcile_emitted_states(
        102,
        10,
        26056,
        &mut [&mut excess],
        &total,
        false,
        false,
        false,
        2631,
        26000,
        &"f".repeat(64),
    )
    .unwrap_err();
    assert!(error.contains("outside the frozen 0.001"), "{error}");
}

#[test]
fn runtime_reconciliation_strict_option_rejects_every_excess() {
    let total = vec![1.0];
    let mut ground = vec![0.6005];
    let mut isomer = vec![0.4];
    let error = reconcile_emitted_states(
        102,
        10,
        26056,
        &mut [&mut ground, &mut isomer],
        &total,
        true,
        false,
        false,
        2631,
        26000,
        &"f".repeat(64),
    )
    .unwrap_err();
    assert!(error.contains("strict state-conservation"), "{error}");
    assert_eq!(ground, vec![0.6005]);
}

#[test]
fn emitted_mf10_states_reconcile_inside_the_envelope_and_audit_stays_diagnostic() {
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    let mut input = evaluation(Projectile::Neutron);
    input.mf10.insert(
        102,
        vec![
            state_product(26057, 0, table([1.2, 1.2])),
            state_product(26057, 1, table([0.801, 0.801])),
        ],
    );
    let built = build_evaluation(
        input,
        LibraryFormat::Tendl,
        "n-Fe056",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,

            drop_orphan_sections: false,
        },
        &BTreeMap::new(),
    )
    .unwrap();
    let scale = 2.0 / 2.001;
    assert_eq!(built.rows[0].sigma, vec![2.0], "loss row must not change");
    assert!(
        (built.rows[1].sigma[0] - 1.2 * scale).abs() < 1e-15,
        "{:?}",
        built.rows[1].sigma
    );
    assert!((built.rows[2].sigma[0] - 0.801 * scale).abs() < 1e-15);
    let sum: f64 = built.rows[1].sigma[0] + built.rows[2].sigma[0];
    assert!(sum <= 2.0, "reconciled sum {sum} exceeds the runtime total");
    assert!(built
        .index
        .ledger
        .iter()
        .any(|line| line.contains("ZAP=26057") && line.contains("scaled by the common factor")));
    assert!(built
        .index
        .ledger
        .iter()
        .any(|line| line.contains("raw MF=10-vs-MF=3 audit") && line.contains("diagnostics")));
}

#[test]
fn emitted_mf10_states_fail_closed_outside_the_envelope() {
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    let mut input = evaluation(Projectile::Neutron);
    input.mf10.insert(
        102,
        vec![
            state_product(26057, 0, table([1.2, 1.2])),
            state_product(26057, 1, table([0.81, 0.81])),
        ],
    );
    let error = build_evaluation(
        input,
        LibraryFormat::Tendl,
        "n-Fe056",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,

            drop_orphan_sections: false,
        },
        &BTreeMap::new(),
    )
    .unwrap_err();
    assert!(error.contains("MT102/MF=10 ZAP=26057 group 0"), "{error}");
    assert!(error.contains("fails closed"), "{error}");
}

#[test]
fn damage_and_shielding_checkpoints_are_keyed_by_projectile() {
    // A cache hit skips the projectile check, so the key itself must carry it.
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    let damage = DamageBuildOptions {
        projectile: None,
        groups: groups.clone(),
        temperature_K: 293.6,
        cache: None,
    };
    assert_ne!(
        damage_cache_key("s", &damage, Projectile::Neutron),
        damage_cache_key("s", &damage, Projectile::Proton)
    );
    let shielding = ShieldingBuildOptions {
        projectile: None,
        groups,
        cache: None,
        normalize_profile: NormalizeProfile::None,
        workers: 1,
    };
    assert_ne!(
        shielding_cache_key("s", &shielding, Projectile::Neutron),
        shielding_cache_key("s", &shielding, Projectile::Proton)
    );
    let normalized = ShieldingBuildOptions {
        normalize_profile: NormalizeProfile::EndfB8,
        ..shielding.clone()
    };
    assert_ne!(
        shielding_cache_key("s", &shielding, Projectile::Neutron),
        shielding_cache_key("s", &normalized, Projectile::Neutron)
    );
}

#[test]
fn shielding_table_does_not_depend_on_the_input_directory() {
    let root = std::env::temp_dir().join(format!(
        "actinv-shield-path-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut tables = Vec::new();
    for name in ["first-dir", "nested/second-evaluation-dir"] {
        let input = root.join(name);
        std::fs::create_dir_all(&input).unwrap();
        let ground = fixture_header(26056, 2631, "0", 0, 0);
        std::fs::write(
            input.join("a-ground.endf"),
            format!("{}\n", ground.join("\n")),
        )
        .unwrap();
        let output = root.join(format!("{}.json", name.replace('/', "-")));
        build_shielding(
            &input,
            &output,
            &ShieldingBuildOptions {
                projectile: Some(Projectile::Neutron),
                groups: GroupStructure {
                    name: "path-fixture".into(),
                    boundaries_ev: vec![1.0, 4.0],
                },
                cache: None,
                normalize_profile: NormalizeProfile::None,
                workers: 1,
            },
        )
        .unwrap();
        tables.push(std::fs::read(&output).unwrap());
    }
    assert_eq!(tables[0], tables[1]);
    let text = String::from_utf8(tables[0].clone()).unwrap();
    assert!(!text.contains("first-dir") && !text.contains(&root.display().to_string()));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn source_without_tests_cuts_at_the_test_module() {
    let src = b"fn a() {}\n\n#[cfg(test)]\nmod tests {\n    fn t() {}\n}\n";
    assert_eq!(source_without_tests(src), b"fn a() {}\n");
    let plain = b"fn a() {}\n#[cfg(test)]\nmod other {}\n";
    assert_eq!(source_without_tests(plain), plain);
    assert_eq!(source_without_tests(b""), b"");
}

#[test]
fn product_sections_without_a_reaction_fail_instead_of_vanishing() {
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    // MT103 has MF=9 multiplicities but no MF=3 or MF=10 section: it used to be
    // skipped by the per-MT loop with no error and no ledger line.
    let mut input = evaluation(Projectile::Neutron);
    input
        .mf9
        .insert(103, vec![state_product(25056, 0, table([0.5, 0.5]))]);
    let error = build_evaluation(
        input,
        LibraryFormat::Tendl,
        "n-Fe056",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,

            drop_orphan_sections: false,
        },
        &BTreeMap::new(),
    )
    .unwrap_err();
    assert!(
        error.contains("MT103/MF=9 has no matching MF=3 or MF=10 reaction"),
        "{error}"
    );
}

#[test]
fn emitted_mf9_production_reconciles_against_the_runtime_total() {
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    let mut input = evaluation(Projectile::Neutron);
    input.mf9.insert(
        102,
        vec![
            state_product(26057, 0, table([0.6, 0.6])),
            state_product(26057, 1, table([0.4005, 0.4005])),
        ],
    );
    let built = build_evaluation(
        input,
        LibraryFormat::Tendl,
        "n-Fe056",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,

            drop_orphan_sections: false,
        },
        &BTreeMap::new(),
    )
    .unwrap();
    let scale = 2.0 / 2.001;
    assert!(
        (built.rows[1].sigma[0] - 1.2 * scale).abs() < 1e-15,
        "{:?}",
        built.rows[1].sigma
    );
    assert!((built.rows[2].sigma[0] - 0.801 * scale).abs() < 1e-15);
    assert!(built
        .index
        .ledger
        .iter()
        .any(|line| line.contains("MF=9 ZAP=26057") && line.contains("scaled")));
}

#[test]
fn strict_states_option_rejects_an_envelope_compatible_excess() {
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    let mut input = evaluation(Projectile::Neutron);
    input
        .mf10
        .insert(102, vec![state_product(26057, 0, table([2.001, 2.001]))]);
    let error = build_evaluation(
        input,
        LibraryFormat::Tendl,
        "n-Fe056",
        &"0".repeat(64),
        EvaluationBuildSettings {
            groups: &groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: true,
            normalize_state_sums: false,

            drop_orphan_sections: false,
        },
        &BTreeMap::new(),
    )
    .unwrap_err();
    assert!(error.contains("strict state-conservation"), "{error}");
}

#[test]
fn physical_state_mapping_uses_excitation_and_catalog_liso() {
    let mut sources = vec![BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![
            state_target(
                "n-Fe056.endf",
                26056,
                0,
                0,
                0.0,
                vec![state_row(4, 26056, 5, Some(250_000.0))],
            ),
            state_target("n-Fe056m.endf", 26056, 1, 2, 250_000.0, Vec::new()),
        ],
        from_cache: false,
    }];
    let catalog = build_state_catalog(&sources).unwrap();
    let row_before = sources[0].targets[0].rows[0].sigma.clone();
    map_product_states(&mut sources[0].targets[0], &catalog, None).unwrap();

    let target = &sources[0].targets[0];
    assert_eq!(target.rows[0].lfs, 1);
    assert_eq!(target.rows[0].sigma, row_before);
    assert_eq!(target.index.state_mappings.len(), 1);
    let mapping = &target.index.state_mappings[0];
    assert_eq!(mapping.raw_lfs, 5);
    assert_eq!(mapping.canonical_liso, Some(1));
    assert_eq!(mapping.catalog_lis, Some(2));
    assert_eq!(mapping.catalog_elis_eV, Some(250_000.0));
    assert_eq!(mapping.catalog_file.as_deref(), Some("n-Fe056m.endf"));
    let expected_source = "0".repeat(64);
    assert_eq!(
        mapping.catalog_source_sha256.as_deref(),
        Some(expected_source.as_str())
    );
    assert_eq!(mapping.catalog_evaluations, Some(1));
    assert_eq!(mapping.excitation_delta_eV, Some(0.0));
    assert_eq!(mapping.decision, "catalog_excitation_match");
}

#[test]
fn distinct_isomers_map_by_physics_without_rank_compression() {
    let source = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![
            state_target("ground.endf", 26056, 0, 0, 0.0, Vec::new()),
            state_target("m1.endf", 26056, 1, 2, 250_000.0, Vec::new()),
            state_target("m2.endf", 26056, 2, 5, 750_000.0, Vec::new()),
        ],
        from_cache: false,
    };
    let catalog = build_state_catalog(&[source]).unwrap();
    let mut target = state_target(
        "source.endf",
        27059,
        0,
        0,
        0.0,
        vec![
            state_row(16, 26056, 8, Some(750_000.0)),
            state_row(102, 26056, 4, Some(250_000.0)),
        ],
    );
    map_product_states(&mut target, &catalog, None).unwrap();
    assert_eq!(target.rows[0].lfs, 2);
    assert_eq!(target.rows[1].lfs, 1);
}

#[test]
fn state_mapping_is_independent_of_reaction_and_row_order() {
    let catalog_source = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![
            state_target("ground.endf", 26056, 0, 0, 0.0, Vec::new()),
            state_target("isomer.endf", 26056, 1, 3, 250_000.0, Vec::new()),
        ],
        from_cache: false,
    };
    let catalog = build_state_catalog(&[catalog_source]).unwrap();
    let mut forward = state_target(
        "forward.endf",
        27059,
        0,
        0,
        0.0,
        vec![
            state_row(4, 26056, 2, Some(250_000.0)),
            state_row(102, 26056, 9, Some(250_000.0)),
        ],
    );
    let mut reverse = state_target(
        "reverse.endf",
        27059,
        0,
        0,
        0.0,
        vec![
            state_row(102, 26056, 9, Some(250_000.0)),
            state_row(4, 26056, 2, Some(250_000.0)),
        ],
    );

    map_product_states(&mut forward, &catalog, None).unwrap();
    map_product_states(&mut reverse, &catalog, None).unwrap();
    let mut forward_identity: Vec<_> = forward
        .rows
        .iter()
        .map(|row| (row.mt, row.zap, row.lfs, row.lmf, row.sigma.clone()))
        .collect();
    let mut reverse_identity: Vec<_> = reverse
        .rows
        .iter()
        .map(|row| (row.mt, row.zap, row.lfs, row.lmf, row.sigma.clone()))
        .collect();
    forward_identity.sort_by_key(|row| row.0);
    reverse_identity.sort_by_key(|row| row.0);
    assert_eq!(forward_identity, reverse_identity);
    assert!(forward_identity.iter().all(|row| row.2 == 1));
}

#[test]
fn unmapped_state_rank_maps_to_isomer_ordinal_without_changing_strength() {
    let source = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![
            state_target("ground.endf", 26056, 0, 0, 0.0, Vec::new()),
            state_target("isomer.endf", 26056, 1, 2, 250_000.0, Vec::new()),
        ],
        from_cache: false,
    };
    let catalog = build_state_catalog(&[source]).unwrap();
    let mut target = state_target(
        "source.endf",
        27059,
        0,
        0,
        0.0,
        vec![state_row(102, 26056, 3, Some(400_000.0))],
    );
    let before: f64 = target.rows[0].sigma.iter().sum();
    map_product_states(&mut target, &catalog, None).unwrap();

    // No catalog state exists for the product; the single declared LFS
    // rank-compresses to isomer ordinal 1 for decay-library resolution.
    let row = &target.rows[0];
    assert_eq!((row.zap, row.lfs, row.lmf), (26056, 1, 10));
    assert_eq!(row.sigma.iter().sum::<f64>().to_bits(), before.to_bits());
    assert_eq!(
        target.index.state_mappings[0].decision,
        "no_catalog_rank_mapped_lfs"
    );
}

#[test]
fn level_index_labels_rank_compress_onto_isomer_ordinals() {
    // TENDL-style MF=8: the product's LFS is a level index inside the
    // evaluation's level scheme (DATA_TRAPS #1). With no catalog states
    // the distinct declared labels renumber onto isomer ordinals —
    // {1, 29} becomes {m, n} exactly as a decay sublibrary counts them.
    let source = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![state_target("ground.endf", 73182, 0, 0, 0.0, Vec::new())],
        from_cache: false,
    };
    let catalog = build_state_catalog(&[source]).unwrap();
    let mut target = state_target(
        "source.endf",
        73181,
        0,
        0,
        0.0,
        vec![
            state_row(102, 73182, 1, Some(16_280.0)),
            state_row(102, 73182, 29, Some(519_580.0)),
        ],
    );
    map_product_states(&mut target, &catalog, None).unwrap();
    assert_eq!((target.rows[0].zap, target.rows[0].lfs), (73182, 1));
    assert_eq!((target.rows[1].zap, target.rows[1].lfs), (73182, 2));
    assert_eq!(
        target.index.state_mappings[1].decision,
        "no_catalog_rank_mapped_lfs"
    );
}

fn decay_tables(map: HashMap<i32, Vec<DecayStateEntry>>) -> DecayStateTables {
    DecayStateTables {
        primary: map,
        fallback: None,
    }
}

#[test]
fn catalog_file_liso_relabels_through_decay_state_table() {
    // TENDL-2017's Ta-182M file declares LISO=1 for the 519.58 keV
    // state, but the decay sublibrary numbers it LIS=29 / LISO=2 — the
    // emitted LFS must be the decay ordinal, not the file label.
    let source = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![
            state_target("ground.endf", 73182, 0, 0, 0.0, Vec::new()),
            state_target("m.endf", 73182, 1, 29, 519_577.0, Vec::new()),
        ],
        from_cache: false,
    };
    let catalog = build_state_catalog(&[source]).unwrap();
    let mut decay = HashMap::new();
    decay.insert(
        73182,
        vec![
            DecayStateEntry {
                liso: 1,
                lis: 1,
                elis_eV: 16_263.0,
            },
            DecayStateEntry {
                liso: 2,
                lis: 29,
                elis_eV: 519_587.0,
            },
        ],
    );
    let mut target = state_target(
        "source.endf",
        73181,
        0,
        0,
        0.0,
        vec![state_row(102, 73182, 29, Some(519_580.0))],
    );
    map_product_states(&mut target, &catalog, Some(&decay_tables(decay))).unwrap();
    assert_eq!((target.rows[0].zap, target.rows[0].lfs), (73182, 2));
    let mapping = &target.index.state_mappings[0];
    assert_eq!(mapping.canonical_liso, Some(2));
    assert_eq!(mapping.decay_liso, Some(2));
}

#[test]
fn no_catalog_product_resolves_through_decay_state_table() {
    // Sc-50m: produced with a real excitation but no cross-section
    // home; the decay sublibrary resolves it to its isomer ordinal.
    let source = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![state_target("ground.endf", 21050, 0, 0, 0.0, Vec::new())],
        from_cache: false,
    };
    let catalog = build_state_catalog(&[source]).unwrap();
    let mut decay = HashMap::new();
    decay.insert(
        21050,
        vec![DecayStateEntry {
            liso: 1,
            lis: 1,
            elis_eV: 256_895.0,
        }],
    );
    let mut target = state_target(
        "source.endf",
        22050,
        0,
        0,
        0.0,
        vec![state_row(103, 21050, 1, Some(256_890.0))],
    );
    map_product_states(&mut target, &catalog, Some(&decay_tables(decay))).unwrap();
    assert_eq!((target.rows[0].zap, target.rows[0].lfs), (21050, 1));
    let mapping = &target.index.state_mappings[0];
    assert_eq!(mapping.decision, "decay_elis_match");
    assert_eq!(mapping.decay_liso, Some(1));
}

#[test]
fn unmatched_isomer_level_routes_to_ground_under_decay_table() {
    // A declared level that matches no decay-sublibrary isomer decays
    // promptly — the ground state keeps the production strength.
    let source = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![state_target("ground.endf", 26056, 0, 0, 0.0, Vec::new())],
        from_cache: false,
    };
    let catalog = build_state_catalog(&[source]).unwrap();
    let mut decay = HashMap::new();
    decay.insert(
        26056,
        vec![DecayStateEntry {
            liso: 1,
            lis: 2,
            elis_eV: 250_000.0,
        }],
    );
    let mut target = state_target(
        "source.endf",
        27059,
        0,
        0,
        0.0,
        vec![state_row(102, 26056, 5, Some(400_000.0))],
    );
    let before: f64 = target.rows[0].sigma.iter().sum();
    map_product_states(&mut target, &catalog, Some(&decay_tables(decay))).unwrap();
    assert_eq!((target.rows[0].zap, target.rows[0].lfs), (26056, 0));
    assert_eq!(
        target.rows[0].sigma.iter().sum::<f64>().to_bits(),
        before.to_bits()
    );
    assert_eq!(
        target.index.state_mappings[0].decision,
        "decay_no_isomer_match_to_ground"
    );
}

#[test]
fn isomer_target_identity_relabels_through_decay_state_table() {
    // An isomer evaluation's own LISO label is file-order bookkeeping;
    // the emitted target identity uses the decay ordinal so secondary
    // reactions on the state resolve to the physical level.
    let source = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![state_target("ground.endf", 73182, 0, 0, 0.0, Vec::new())],
        from_cache: false,
    };
    let catalog = build_state_catalog(&[source]).unwrap();
    let mut decay = HashMap::new();
    decay.insert(
        73182,
        vec![
            DecayStateEntry {
                liso: 1,
                lis: 1,
                elis_eV: 16_263.0,
            },
            DecayStateEntry {
                liso: 2,
                lis: 29,
                elis_eV: 519_587.0,
            },
        ],
    );
    let mut target = state_target("m.endf", 73182, 1, 29, 519_577.0, Vec::new());
    map_product_states(&mut target, &catalog, Some(&decay_tables(decay))).unwrap();
    assert_eq!(target.index.liso, 2);
}

#[test]
fn unmatched_isomer_target_cannot_alias_a_decay_occupied_ordinal() {
    // Tb-156N: the file declares LISO=2 for its 154 keV state but the
    // decay sublibrary's LISO=2 is Tb-156's 88.4 keV isomer — keeping
    // the file label would alias the target's reactions onto the wrong
    // physical state and collide with Tb-156M's resolved identity.
    let source = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![state_target("ground.endf", 65156, 0, 0, 0.0, Vec::new())],
        from_cache: false,
    };
    let catalog = build_state_catalog(&[source]).unwrap();
    let mut decay = HashMap::new();
    decay.insert(
        65156,
        vec![
            DecayStateEntry {
                liso: 1,
                lis: 3,
                elis_eV: 69_600.0,
            },
            DecayStateEntry {
                liso: 2,
                lis: 4,
                elis_eV: 88_400.0,
            },
        ],
    );
    let mut target = state_target("n.endf", 65156, 2, 6, 154_000.0, Vec::new());
    map_product_states(&mut target, &catalog, Some(&decay_tables(decay))).unwrap();
    assert_eq!(target.index.liso, SYNTHETIC_LISO_BASE + 2);
}

#[test]
fn fallback_decay_table_resolves_state_the_primary_numbers_differently() {
    // Sb-120M: TENDL-2017 declares the 200 keV / LIS=6 isomer that
    // JEFF-3.3 carries verbatim while ENDF/B-VIII describes the same
    // 5.76-day state from a different scheme (151 keV / LIS=4). The
    // fallback table identifies the physical state; emitting its
    // ordinal 1 lands on the primary's entry in the merged chain.
    let source = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![state_target("ground.endf", 51120, 0, 0, 0.0, Vec::new())],
        from_cache: false,
    };
    let catalog = build_state_catalog(&[source]).unwrap();
    let mut primary = HashMap::new();
    primary.insert(
        51120,
        vec![DecayStateEntry {
            liso: 1,
            lis: 4,
            elis_eV: 151_000.0,
        }],
    );
    let mut fallback = HashMap::new();
    fallback.insert(
        51120,
        vec![DecayStateEntry {
            liso: 1,
            lis: 6,
            elis_eV: 200_000.0,
        }],
    );
    let tables = DecayStateTables {
        primary,
        fallback: Some(fallback),
    };
    let mut target = state_target("m.endf", 51120, 1, 6, 200_000.0, Vec::new());
    map_product_states(&mut target, &catalog, Some(&tables)).unwrap();
    assert_eq!(target.index.liso, 1);
}

#[test]
fn sole_candidate_loose_energy_resolves_cross_library_scheme_drift() {
    // Cs-135M: TENDL declares 1632.9 keV / LIS=10; the decay sublibrary
    // carries the same isomer at 1633.3 keV / LIS=1 — inside the loose
    // window (0.4 keV at 1.6 MeV) as the only candidate, so the ordinal
    // resolves where the tight window could not.
    let source = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![state_target("ground.endf", 55135, 0, 0, 0.0, Vec::new())],
        from_cache: false,
    };
    let catalog = build_state_catalog(&[source]).unwrap();
    let mut decay = HashMap::new();
    decay.insert(
        55135,
        vec![DecayStateEntry {
            liso: 1,
            lis: 1,
            elis_eV: 1_633_300.0,
        }],
    );
    let mut target = state_target("m.endf", 55135, 1, 10, 1_632_900.0, Vec::new());
    map_product_states(&mut target, &catalog, Some(&decay_tables(decay))).unwrap();
    assert_eq!(target.index.liso, 1);
}

#[test]
fn ambiguous_loose_energy_refuses_to_choose_between_isomers() {
    // Two decay isomers straddle the declared excitation inside the
    // loose window; guessing would alias a physical state, so the
    // unmatched target still gets a synthesized ordinal.
    let source = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![state_target("ground.endf", 99999, 0, 0, 0.0, Vec::new())],
        from_cache: false,
    };
    let catalog = build_state_catalog(&[source]).unwrap();
    let mut decay = HashMap::new();
    decay.insert(
        99999,
        vec![
            DecayStateEntry {
                liso: 1,
                lis: 3,
                elis_eV: 100_150.0,
            },
            DecayStateEntry {
                liso: 2,
                lis: 5,
                elis_eV: 99_800.0,
            },
        ],
    );
    let mut target = state_target("m.endf", 99999, 1, 9, 100_000.0, Vec::new());
    map_product_states(&mut target, &catalog, Some(&decay_tables(decay))).unwrap();
    assert_eq!(target.index.liso, SYNTHETIC_LISO_BASE + 1);
}

#[test]
fn duplicated_lis_label_cannot_resolve_isomer_identity() {
    // Nb-90's merged decay table carries LIS=1 on two different isomers
    // (LISO=2 at 124.67 keV and LISO=7 at 382.01 keV in both pinned
    // archives): each decay material numbers its own level scheme, so
    // the label alone cannot pick one. A unique label still resolves.
    let mut primary = HashMap::new();
    primary.insert(
        41090,
        vec![
            DecayStateEntry {
                liso: 2,
                lis: 1,
                elis_eV: 124_670.0,
            },
            DecayStateEntry {
                liso: 7,
                lis: 1,
                elis_eV: 382_010.0,
            },
            DecayStateEntry {
                liso: 3,
                lis: 5,
                elis_eV: 90_000.0,
            },
        ],
    );
    let tables = decay_tables(primary);
    assert_eq!(decay_resolve(&tables, 41090, Some(1), None), None);
    assert_eq!(
        decay_resolve(&tables, 41090, Some(5), None).map(|hit| hit.0),
        Some(3)
    );
}

#[test]
fn identical_elis_isomers_cannot_resolve_by_energy() {
    // ENDF-B-VIII.0 declares two Eu-136 isomers at ELIS=0; a product
    // declaring a small excitation sits at the same distance from both
    // and energy cannot choose between them.
    let mut primary = HashMap::new();
    primary.insert(
        63136,
        vec![
            DecayStateEntry {
                liso: 1,
                lis: 1,
                elis_eV: 0.0,
            },
            DecayStateEntry {
                liso: 2,
                lis: 2,
                elis_eV: 0.0,
            },
        ],
    );
    let tables = decay_tables(primary);
    assert_eq!(decay_resolve(&tables, 63136, None, Some(50.0)), None);
    // A clearly separated match still resolves.
    assert_eq!(
        decay_resolve(&tables, 63136, Some(1), Some(40.0)).map(|hit| hit.0),
        Some(1)
    );
}

#[test]
fn lumped_channels_synthesize_only_when_summary_coverage_is_absent() {
    let groups = GroupStructure {
        name: "custom".into(),
        boundaries_ev: vec![1.0, 4.0],
    };
    fn settings(groups: &GroupStructure) -> EvaluationBuildSettings<'_> {
        EvaluationBuildSettings {
            groups,
            temperature_K: 0.0,
            grid_density: 1.0,
            strict_states: false,
            normalize_state_sums: false,

            drop_orphan_sections: false,
        }
    }
    let products = mt_products().unwrap();

    // Lumped-only (n,p) 600-649 + (n,alpha) 800-849 synthesize the
    // canonical summary-MT rows on the family residuals.
    let mut input = evaluation(Projectile::Neutron);
    input.mf3.insert(600, table([1.0, 1.0]));
    input.mf3.insert(649, table([0.5, 0.5]));
    input.mf3.insert(800, table([2.0, 2.0]));
    let built = build_evaluation(
        input,
        LibraryFormat::Tendl,
        "n-Fe056",
        &"0".repeat(64),
        settings(&groups),
        &products,
    )
    .unwrap();
    let synthesized: Vec<_> = built
        .rows
        .iter()
        .filter(|row| row.mt == 103 || row.mt == 107)
        .collect();
    assert_eq!(synthesized.len(), 2);
    let np = synthesized.iter().find(|row| row.mt == 103).unwrap();
    assert_eq!((np.zap, np.lfs), (25056, 0));
    assert_eq!(np.sigma.iter().sum::<f64>(), 1.5);
    let na = synthesized.iter().find(|row| row.mt == 107).unwrap();
    assert_eq!((na.zap, na.lfs), (24053, 0));
    assert_eq!(na.sigma.iter().sum::<f64>(), 2.0);
    assert!(built
        .index
        .ledger
        .iter()
        .any(|entry| entry.contains("lumped_channel_synthesis")));

    // A present summary MT governs: lumped sections skip, no double row.
    let mut input = evaluation(Projectile::Neutron);
    input.mf3.insert(103, table([4.0, 4.0]));
    input.mf3.insert(600, table([1.0, 1.0]));
    let built = build_evaluation(
        input,
        LibraryFormat::Tendl,
        "n-Fe056",
        &"0".repeat(64),
        settings(&groups),
        &products,
    )
    .unwrap();
    let np_rows: Vec<_> = built
        .rows
        .iter()
        .filter(|row| row.mt == 103 && row.zap == 25056)
        .collect();
    assert_eq!(np_rows.len(), 1);
    assert_eq!(np_rows[0].sigma.iter().sum::<f64>(), 4.0);
    assert!(built
        .index
        .ledger
        .iter()
        .any(|entry| entry.contains("coverage already governs")));

    // MF10 partial coverage of the summary MT also skips lumped.
    let mut input = evaluation(Projectile::Neutron);
    input.mf3.insert(600, table([1.0, 1.0]));
    input
        .mf10
        .insert(103, vec![state_product(25056, 0, table([3.0, 3.0]))]);
    let built = build_evaluation(
        input,
        LibraryFormat::Tendl,
        "n-Fe056",
        &"0".repeat(64),
        settings(&groups),
        &products,
    )
    .unwrap();
    let np_rows: Vec<_> = built
        .rows
        .iter()
        .filter(|row| row.mt == 103 && row.zap == 25056)
        .collect();
    assert_eq!(np_rows.len(), 1);
    assert_eq!(np_rows[0].sigma.iter().sum::<f64>(), 3.0);
    assert!(built
        .index
        .ledger
        .iter()
        .any(|entry| entry.contains("coverage already governs")));
}

#[test]
fn ambiguous_catalog_and_conflicting_excitation_fail_closed() {
    let source = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![
            state_target("ground.endf", 26056, 0, 0, 0.0, Vec::new()),
            state_target("m1.endf", 26056, 1, 1, 250_000.0, Vec::new()),
            state_target("m2.endf", 26056, 2, 2, 250_000.5, Vec::new()),
        ],
        from_cache: false,
    };
    let catalog = build_state_catalog(&[source]).unwrap();
    let mut target = state_target(
        "source.endf",
        27059,
        0,
        0,
        0.0,
        vec![state_row(102, 26056, 4, Some(250_000.25))],
    );
    let error = map_product_states(&mut target, &catalog, None).unwrap_err();
    assert!(error.contains("matches multiple catalog states"), "{error}");

    let conflict = RawProductState {
        raw_lfs: 1,
        elfs_eV: Some(250_000.0),
        qm_eV: Some(1_000_000.0),
        qi_eV: Some(600_000.0),
    };
    let error = conflict.excitation_eV().unwrap_err();
    assert!(error.contains("conflicts with QM-QI"), "{error}");
}

#[test]
fn sentinel_excitation_maps_ground_but_plausible_excitation_fails() {
    let source = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![state_target("ground.endf", 26056, 0, 0, 0.0, Vec::new())],
        from_cache: false,
    };
    let catalog = build_state_catalog(&[source]).unwrap();

    // LFS=0 + 2e8 eV sentinel: the declaration is authoritative, the
    // excitation is discarded and ledgered.
    let mut target = state_target(
        "sentinel.endf",
        27059,
        0,
        0,
        0.0,
        vec![state_row(18, 26056, 0, Some(2.0e8))],
    );
    map_product_states(&mut target, &catalog, None).unwrap();
    assert_eq!(target.rows[0].lfs, 0);
    assert!(target
        .index
        .ledger
        .iter()
        .any(|entry| entry.contains("sentinel value")));
    assert_eq!(
        target.index.state_mappings[0].decision,
        "ground_lfs0_discard_sentinel_excitation"
    );

    // LFS=0 + 250 keV excitation: a physically plausible isomer energy is
    // a genuine contradiction and still fails closed.
    let mut contradictory = state_target(
        "contradictory.endf",
        27059,
        0,
        0,
        0.0,
        vec![state_row(18, 26056, 0, Some(250_000.0))],
    );
    let error = map_product_states(&mut contradictory, &catalog, None).unwrap_err();
    assert!(error.contains("declares ground LFS=0"), "{error}");
}

#[test]
fn isomer_label_matches_when_excitation_is_unreliable_or_missing() {
    let source = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![
            state_target("ground.endf", 26056, 0, 0, 0.0, Vec::new()),
            state_target("isomer.endf", 26056, 1, 2, 250_000.0, Vec::new()),
        ],
        from_cache: false,
    };
    let catalog = build_state_catalog(&[source]).unwrap();

    // TENDL-era rounding: the declared excitation disagrees with the
    // catalog ELIS beyond tolerance but the LFS label names the isomer.
    let mut target = state_target(
        "rounded.endf",
        27059,
        0,
        0,
        0.0,
        vec![state_row(102, 26056, 2, Some(250_040.0))],
    );
    map_product_states(&mut target, &catalog, None).unwrap();
    assert_eq!(target.rows[0].lfs, 1);
    assert_eq!(
        target.index.state_mappings[0].decision,
        "catalog_lis_label_match"
    );
    assert!(target
        .index
        .ledger
        .iter()
        .any(|entry| entry.contains("isomer by label")));

    // Missing excitation entirely: the label is the only state identity.
    let mut target = state_target(
        "missing.endf",
        27059,
        0,
        0,
        0.0,
        vec![state_row(102, 26056, 2, None)],
    );
    map_product_states(&mut target, &catalog, None).unwrap();
    assert_eq!(target.rows[0].lfs, 1);
    assert_eq!(
        target.index.state_mappings[0].decision,
        "catalog_lis_label_match_no_excitation"
    );

    // A label with no catalog LIS counterpart is rank-compressed onto
    // the isomer ordinal for the chain to resolve against decay data.
    let mut target = state_target(
        "unknown.endf",
        27059,
        0,
        0,
        0.0,
        vec![state_row(102, 26056, 5, Some(250_040.0))],
    );
    map_product_states(&mut target, &catalog, None).unwrap();
    assert_eq!((target.rows[0].zap, target.rows[0].lfs), (26056, 1));
    assert_eq!(
        target.index.state_mappings[0].decision,
        "no_catalog_rank_mapped_lfs"
    );
}

#[test]
fn duplicate_catalog_agreement_is_order_independent_and_conflict_fails() {
    let low = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![state_target("low.endf", 26056, 1, 2, 250_000.0, Vec::new())],
        from_cache: false,
    };
    let high = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![state_target(
            "high.endf",
            26056,
            1,
            2,
            250_000.5,
            Vec::new(),
        )],
        from_cache: false,
    };
    let forward = build_state_catalog(&[low.clone(), high.clone()]).unwrap();
    let reverse = build_state_catalog(&[high.clone(), low.clone()]).unwrap();
    let forward_state = &forward[&26056][0];
    let reverse_state = &reverse[&26056][0];
    assert_eq!(forward_state.representative.elis_eV, 250_000.0);
    assert_eq!(forward_state.representative.file, "low.endf");
    assert_eq!(forward_state.evaluations.len(), 2);
    assert_eq!(forward_state.decision, "duplicate_evaluations_agree");
    assert_eq!(
        (
            forward_state.representative.elis_eV,
            &forward_state.representative.file,
        ),
        (
            reverse_state.representative.elis_eV,
            &reverse_state.representative.file,
        )
    );

    let mut conflicting = high;
    conflicting.targets[0].index.elis_eV = 250_010.0;
    let error = build_state_catalog(&[low, conflicting]).unwrap_err();
    assert!(error.contains("conflicting ELIS values"), "{error}");
}

#[test]
fn duplicate_product_declarations_require_exact_agreement() {
    let product = ProductTable {
        zap: 26056,
        qm_ev: 1_000_000.0,
        qi_ev: 750_000.0,
        lfs: 2,
        table: table([0.25, 0.5]),
    };
    let products = vec![product.clone(), product.clone()];
    let unique = unique_product_tables(&products, "MT102/MF=10").unwrap();
    assert_eq!(unique, vec![&product]);

    let mut conflict = product.clone();
    conflict.qi_ev = 749_999.0;
    let error = unique_product_tables(&[product, conflict], "MT102/MF=10").unwrap_err();
    assert!(error.contains("conflicting duplicate product"), "{error}");

    let descriptor = ProductRef {
        zap: 26056,
        elfs_ev: 250_000.0,
        lfs: 2,
        lmf: 10,
    };
    assert_eq!(
        descriptor_set(&[descriptor, descriptor], 10).unwrap(),
        BTreeSet::from([(26056, 2)])
    );
    let conflicting_descriptor = ProductRef {
        elfs_ev: 250_002.0,
        ..descriptor
    };
    let error = descriptor_set(&[descriptor, conflicting_descriptor], 10).unwrap_err();
    assert!(error.contains("conflicting duplicate MF=8"), "{error}");
}

#[test]
fn unsupported_state_metadata_is_explicit_and_tolerance_is_inclusive() {
    let source = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![state_target("ground.endf", 26056, 0, 0, 0.0, Vec::new())],
        from_cache: false,
    };
    let catalog = build_state_catalog(&[source]).unwrap();
    let mut target = state_target(
        "source.endf",
        27059,
        0,
        0,
        0.0,
        vec![
            state_row(4, 26056, 0, Some(0.0)),
            state_row(16, 26056, 98, Some(250_000.0)),
            state_row(102, 26056, 2, None),
        ],
    );
    map_product_states(&mut target, &catalog, None).unwrap();
    assert_eq!((target.rows[0].zap, target.rows[0].lfs), (26056, 0));
    assert_eq!((target.rows[1].zap, target.rows[1].lmf), (0, -3));
    assert_eq!((target.rows[2].zap, target.rows[2].lfs), (26056, 1));
    assert_eq!(
        target.index.state_mappings[1].decision,
        "unspecified_lfs98_to_leakage"
    );
    assert_eq!(
        target.index.state_mappings[2].decision,
        "no_catalog_rank_mapped_lfs"
    );

    let boundary = RawProductState {
        raw_lfs: 1,
        elfs_eV: Some(200_000.0),
        qm_eV: Some(1_200_001.0),
        qi_eV: Some(1_000_000.0),
    };
    assert_eq!(boundary.excitation_eV().unwrap(), Some(200_000.0));
    // P25 Amendment B: a 2 eV conflict is inside the 1 keV precedence
    // bound and resolves to the evaluated ELFS; beyond the bound fails.
    let within_bound = RawProductState {
        qm_eV: Some(1_200_002.0),
        ..boundary
    };
    assert_eq!(within_bound.excitation_eV().unwrap(), Some(200_000.0));
    assert_eq!(within_bound.elfs_qm_qi_conflict_eV(), Some(2.0));
    let outside = RawProductState {
        qm_eV: Some(1_202_000.0),
        ..boundary
    };
    let error = outside.excitation_eV().unwrap_err();
    assert!(error.contains("conflicts with QM-QI"), "{error}");
    assert!(error.contains("precedence bound"), "{error}");
}

#[test]
fn product_coverage_counts_emitted_states_without_targets() {
    let mk_target = |za: i32, liso: i32| TargetIndex {
        file: "t.endf".into(),
        source_sha256: "x".into(),
        mat: 1,
        za,
        liso,
        lis: 0,
        elis_eV: 0.0,
        awr: 1.0,
        evaluation_temperature_K: 0.0,
        n_mf2: 0,
        n_mf3: 0,
        n_mf6: 0,
        n_mf8: 0,
        n_mf9: 0,
        n_mf10: 0,
        n_rows: 0,
        state_mappings: vec![],
        ledger: vec![],
    };
    let mk_row = |zap: i32, lfs: i32| Row {
        target: 0,
        mt: 102,
        zap,
        lfs,
        lmf: 10,
    };
    let targets = vec![mk_target(26056, 0), mk_target(25056, 0)];
    let rows = vec![
        mk_row(25056, 0), // covered
        mk_row(25057, 0), // emitted, no target
        mk_row(25057, 1), // emitted isomer, no target
        mk_row(0, 0),     // ejectile marker — not a residual
        mk_row(-1, -1),   // no product
        mk_row(25056, 0), // duplicate emission
    ];
    let cov = product_coverage_audit(&rows, &targets);
    assert_eq!(cov["product_states_emitted"], 3);
    assert_eq!(cov["product_states_with_target"], 1);
    assert_eq!(cov["product_states_without_target"], 2);
    let names: Vec<&str> = cov["unbuilt_products"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(names, ["Mn57", "Mn57m1"]);
}

#[test]
fn p99_anchored_collision_rank_row_becomes_leakage_catalog_row_unchanged() {
    // One catalog-anchored isomer (LISO=1 at 250 keV) and a per-MT
    // rank label in a different MT that ranks to the same canonical
    // LISO=1 but at an excitation nowhere near the catalog state: the
    // rank row collides with an anchored identity rather than
    // observing it, so only the rank row leaks.
    let catalog_source = BuiltSource {
        format: LibraryFormat::Tendl,
        projectile: Projectile::Neutron,
        targets: vec![state_target("iso.endf", 26056, 1, 2, 250_000.0, Vec::new())],
        from_cache: false,
    };
    let catalog = build_state_catalog(&[catalog_source]).unwrap();
    let mut target = state_target(
        "source.endf",
        27059,
        0,
        0,
        0.0,
        vec![
            state_row(102, 26056, 2, Some(250_000.0)),
            state_row(16, 26056, 1, Some(900_000.0)),
        ],
    );
    map_product_states(&mut target, &catalog, None).unwrap();

    let catalog_row = &target.rows[0];
    let catalog_mapping = &target.index.state_mappings[0];
    assert_eq!(
        (catalog_row.zap, catalog_row.lfs, catalog_row.lmf),
        (26056, 1, 10)
    );
    assert_eq!(catalog_mapping.decision, "catalog_excitation_match");
    assert_eq!(catalog_mapping.canonical_liso, Some(1));

    let rank_row = &target.rows[1];
    let rank_mapping = &target.index.state_mappings[1];
    assert_eq!((rank_row.zap, rank_row.lfs, rank_row.lmf), (0, 0, -3));
    assert_eq!(rank_mapping.canonical_liso, None);
    assert_eq!(
        rank_mapping.decision,
        "no_catalog_rank_collision_to_leakage"
    );
}

#[test]
fn p99_cross_mt_rank_collision_without_anchor_leaks_all() {
    // No catalog state for the product at all: both rows rank-map to
    // the same canonical LISO=1 from their own (MT, ZAP) declared
    // sets, but their excitations are far apart. Nothing anchors
    // either one as the true identity, so both leak.
    let catalog = build_state_catalog(&[]).unwrap();
    let mut target = state_target(
        "source.endf",
        27059,
        0,
        0,
        0.0,
        vec![
            state_row(102, 26056, 1, Some(250_000.0)),
            state_row(16, 26056, 1, Some(900_000.0)),
        ],
    );
    map_product_states(&mut target, &catalog, None).unwrap();

    for (row, mapping) in target.rows.iter().zip(target.index.state_mappings.iter()) {
        assert_eq!((row.zap, row.lfs, row.lmf), (0, 0, -3));
        assert_eq!(mapping.canonical_liso, None);
        assert_eq!(mapping.decision, "no_catalog_rank_collision_to_leakage");
    }
}

#[test]
fn p99_agreeing_rank_row_in_shared_group_is_kept() {
    // Same shape as the no-anchor collision above, but the two
    // rank-mapped excitations agree within tolerance: the group is
    // kept exactly as rank mapping produced it.
    let catalog = build_state_catalog(&[]).unwrap();
    let mut target = state_target(
        "source.endf",
        27059,
        0,
        0,
        0.0,
        vec![
            state_row(102, 26056, 1, Some(250_000.0)),
            state_row(16, 26056, 1, Some(250_000.3)),
        ],
    );
    map_product_states(&mut target, &catalog, None).unwrap();

    for (row, mapping) in target.rows.iter().zip(target.index.state_mappings.iter()) {
        assert_eq!((row.zap, row.lfs, row.lmf), (26056, 1, 10));
        assert_eq!(mapping.canonical_liso, Some(1));
        assert_eq!(mapping.decision, "no_catalog_rank_mapped_lfs");
    }
}

#[test]
fn p99_excitation_less_rank_row_in_shared_group_becomes_leakage() {
    // A rank-mapped row with no declared excitation at all cannot be
    // shown to agree with anything. Sharing a canonical LISO with
    // another rank-mapped row makes both of them unprovable, so both
    // leak even though the second row does carry an excitation.
    let catalog = build_state_catalog(&[]).unwrap();
    let mut target = state_target(
        "source.endf",
        27059,
        0,
        0,
        0.0,
        vec![
            state_row(102, 26056, 1, None),
            state_row(16, 26056, 1, Some(250_000.0)),
        ],
    );
    map_product_states(&mut target, &catalog, None).unwrap();

    for (row, mapping) in target.rows.iter().zip(target.index.state_mappings.iter()) {
        assert_eq!((row.zap, row.lfs, row.lmf), (0, 0, -3));
        assert_eq!(mapping.canonical_liso, None);
        assert_eq!(mapping.decision, "no_catalog_rank_collision_to_leakage");
    }
}

#[test]
fn p99_same_evaluation_with_decay_data_is_untouched() {
    // Same raw rows as the no-anchor cross-MT collision above, but
    // built with decay data: both rows resolve through the decay
    // sublibrary by their LIS label, so neither ever becomes
    // `no_catalog_rank_mapped_lfs` — the collision rule, which only
    // ever touches that decision, has nothing to act on even though
    // the two excitations are as far apart as before.
    let catalog = build_state_catalog(&[]).unwrap();
    let mut decay = HashMap::new();
    decay.insert(
        26056,
        vec![DecayStateEntry {
            liso: 1,
            lis: 1,
            elis_eV: 1.0,
        }],
    );
    let mut target = state_target(
        "source.endf",
        27059,
        0,
        0,
        0.0,
        vec![
            state_row(102, 26056, 1, Some(250_000.0)),
            state_row(16, 26056, 1, Some(900_000.0)),
        ],
    );
    map_product_states(&mut target, &catalog, Some(&decay_tables(decay))).unwrap();

    for (row, mapping) in target.rows.iter().zip(target.index.state_mappings.iter()) {
        assert_eq!((row.zap, row.lfs, row.lmf), (26056, 1, 10));
        assert_eq!(mapping.canonical_liso, Some(1));
        assert_eq!(mapping.decision, "decay_lis_label_match");
    }
}
