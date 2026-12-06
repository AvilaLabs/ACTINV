//! Tests for MF=33 parsing, the sidecar round trip and the covariance collapse.

use super::npz::validate_members;
use super::parse::parse_lb_0_to_4;
use super::*;

#[test]
fn unexpected_or_missing_sidecar_members_are_refused_by_name() {
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    let archive_of = |names: &[&str]| {
        let mut archive = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for name in names {
            archive
                .start_file(*name, SimpleFileOptions::default())
                .unwrap();
        }
        let bytes = archive.finish().unwrap().into_inner();
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap()
    };
    let mut extra = archive_of(&[
        "components.npy",
        "grid_offsets.npy",
        "grid_values.npy",
        "values.npy",
        "extra.npy",
    ]);
    let error = validate_members(&mut extra).unwrap_err();
    assert!(
        error.contains("unexpected covariance-sidecar member 'extra.npy'"),
        "{error}"
    );
    let mut missing = archive_of(&["components.npy", "grid_offsets.npy", "grid_values.npy"]);
    let error = validate_members(&mut missing).unwrap_err();
    assert!(
        error.contains("covariance sidecar has no values.npy"),
        "{error}"
    );
}

#[test]
fn oversized_dense_blocks_are_refused_before_allocation() {
    // 12,000 LB=1 pairs are ~190 kB of ENDF text but a ~1.15 GB dense block.
    let np = 12_000usize;
    let values = (0..np)
        .flat_map(|k| [1.0 + k as f64, if k + 1 == np { 0.0 } else { 0.01 }])
        .collect();
    let record = crate::endf::CheckedListRecord {
        head: ContRecord {
            c1: 0.0,
            c2: 0.0,
            l1: 0,
            l2: 1,
            n1: 2 * np,
            n2: np,
        },
        values,
    };
    match parse_lb_0_to_4(2631, 102, 102, &record, "test") {
        Err(error) => assert!(error.contains("array cap"), "{error}"),
        Ok(_) => panic!("an oversized LB=1 block was densified"),
    }
}

fn record(fields: [&str; 6], mat: i32, mf: i32, mt: i32, ns: i32) -> String {
    format!(
        "{:<11}{:<11}{:>11}{:>11}{:>11}{:>11}{mat:>4}{mf:>2}{mt:>3}{ns:>5}",
        fields[0], fields[1], fields[2], fields[3], fields[4], fields[5]
    )
}

fn synthetic_lb5() -> String {
    let mat = 2631;
    let mut lines = vec![
        record(["26056", "55.45", "0", "0", "0", "1"], mat, 33, 102, 1),
        record(["0", "0", "0", "102", "0", "1"], mat, 33, 102, 2),
        record(["0", "0", "1", "5", "6", "3"], mat, 33, 102, 3),
        record(["1", "2", "4", "0.01", "0.002", "0.04"], mat, 33, 102, 4),
        record(["0", "0", "0", "0", "0", "0"], mat, 33, 0, 5),
        record(["0", "0", "0", "0", "0", "0"], 0, 0, 0, 6),
    ];
    lines.push(String::new());
    lines.join("\n")
}

#[test]
fn symmetric_lb5_parses_and_expands() {
    let parsed = parse_mf33(&synthetic_lb5()).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].row_grid, vec![1.0, 2.0, 4.0]);
    assert_eq!(parsed[0].values, vec![0.01, 0.002, 0.002, 0.04]);
}

#[test]
fn sidecar_round_trip_is_deterministic() {
    let parsed = parse_mf33(&synthetic_lb5()).unwrap().remove(0);
    let library = CovarianceLibrary::from_parsed([(0, parsed)]).unwrap();
    let nonce = format!("{}", std::process::id());
    let first = std::env::temp_dir().join(format!("actinv-cov-{nonce}-a.npz"));
    let second = std::env::temp_dir().join(format!("actinv-cov-{nonce}-b.npz"));
    write_npz(&first, &library).unwrap();
    write_npz(&second, &library).unwrap();
    assert_eq!(
        std::fs::read(&first).unwrap(),
        std::fs::read(&second).unwrap()
    );
    assert_eq!(read_npz(&first).unwrap(), library);
    std::fs::remove_file(first).unwrap();
    std::fs::remove_file(second).unwrap();
}

#[test]
fn relative_matrix_collapses_on_boundary_union() {
    let component = ParsedComponent {
        mat: 1,
        mt: 102,
        mt1: 102,
        lb: 5,
        kind: ComponentKind::Relative,
        row_grid: vec![1.0, 3.0, 5.0],
        column_grid: vec![1.0, 3.0, 5.0],
        values: vec![0.04, 0.01, 0.01, 0.09],
    };
    let covariance = CovarianceLibrary::from_parsed([(0, component)]).unwrap();
    let activation = Library {
        rows: vec![
            crate::library::Row {
                target: 0,
                mt: 102,
                zap: -1,
                lfs: -1,
                lmf: 0,
            },
            crate::library::Row {
                target: 0,
                mt: 102,
                zap: 26057,
                lfs: 0,
                lmf: 3,
            },
        ],
        sig: vec![2.0, 4.0, 2.0, 4.0],
        ngroups: 2,
        bounds: vec![1.0, 2.0, 5.0],
    };
    let collapsed = covariance
        .collapse(&activation, &[1.0, 3.0], &[0, 1])
        .unwrap();
    assert_eq!(collapsed.row_indices, vec![0, 1]);
    for value in collapsed.covariance_barn2 {
        assert!((value - 0.51).abs() < 1e-14, "{value}");
    }
}

#[test]
fn weighted_collapse_matches_unweighted_at_unit_scale() {
    let component = ParsedComponent {
        mat: 1,
        mt: 102,
        mt1: 102,
        lb: 5,
        kind: ComponentKind::Relative,
        row_grid: vec![1.0, 3.0, 5.0],
        column_grid: vec![1.0, 3.0, 5.0],
        values: vec![0.04, 0.01, 0.01, 0.09],
    };
    let covariance = CovarianceLibrary::from_parsed([(0, component)]).unwrap();
    let activation = Library {
        rows: vec![
            crate::library::Row {
                target: 0,
                mt: 102,
                zap: -1,
                lfs: -1,
                lmf: 0,
            },
            crate::library::Row {
                target: 0,
                mt: 102,
                zap: 26057,
                lfs: 0,
                lmf: 3,
            },
        ],
        sig: vec![2.0, 4.0, 2.0, 4.0],
        ngroups: 2,
        bounds: vec![1.0, 2.0, 5.0],
    };
    let plain = covariance
        .collapse(&activation, &[1.0, 3.0], &[0, 1])
        .unwrap();
    let weighted = covariance
        .collapse_weighted(&activation, &[1.0, 3.0], &[0, 1], &|_, _| 1.0)
        .unwrap();
    assert_eq!(plain, weighted);
}

#[test]
fn weighted_collapse_applies_per_row_group_scales() {
    let component = ParsedComponent {
        mat: 1,
        mt: 102,
        mt1: 102,
        lb: 5,
        kind: ComponentKind::Relative,
        row_grid: vec![1.0, 3.0, 5.0],
        column_grid: vec![1.0, 3.0, 5.0],
        values: vec![0.04, 0.01, 0.01, 0.09],
    };
    let covariance = CovarianceLibrary::from_parsed([(0, component)]).unwrap();
    let activation = Library {
        rows: vec![
            crate::library::Row {
                target: 0,
                mt: 102,
                zap: -1,
                lfs: -1,
                lmf: 0,
            },
            crate::library::Row {
                target: 0,
                mt: 102,
                zap: 26057,
                lfs: 0,
                lmf: 3,
            },
        ],
        sig: vec![2.0, 4.0, 2.0, 4.0],
        ngroups: 2,
        bounds: vec![1.0, 2.0, 5.0],
    };
    // Shield row 0's first group to half weight; row 1 stays unshielded.
    let collapsed = covariance
        .collapse_weighted(&activation, &[1.0, 3.0], &[0, 1], &|row, group| {
            if row == 0 && group == 0 {
                0.5
            } else {
                1.0
            }
        })
        .unwrap();
    // sigma0 = sum_g sigma_g * f_g * phi_g / sum phi:
    //   row 0: (2*0.5*1 + 4*1*3)/4 = 3.25 ; row 1: (2*1 + 4*3)/4 = 3.5
    assert_eq!(collapsed.one_group_barns, vec![3.25, 3.5]);
    // Row-0 weight vector becomes [1.25, 2.0] (from [1.5, 2.0]); row 1
    // keeps [1.5, 2.0]. Bilinear over [[0.04,0.01],[0.01,0.09]]:
    //   cov00 = 0.4725, cov01 = cov10 = 0.49, cov11 = 0.51
    let expected = [0.4725, 0.49, 0.49, 0.51];
    for (value, want) in collapsed.covariance_barn2.iter().zip(expected) {
        assert!((value - want).abs() < 1e-14, "{value} != {want}");
    }
}

#[test]
fn state_resolved_rows_take_their_reaction_covariance() {
    let component = ParsedComponent {
        mat: 1,
        mt: 102,
        mt1: 102,
        lb: 5,
        kind: ComponentKind::Relative,
        row_grid: vec![1.0, 3.0, 5.0],
        column_grid: vec![1.0, 3.0, 5.0],
        values: vec![0.04, 0.01, 0.01, 0.09],
    };
    let covariance = CovarianceLibrary::from_parsed([(0, component)]).unwrap();
    let row = |zap, lfs, lmf| crate::library::Row {
        target: 0,
        mt: 102,
        zap,
        lfs,
        lmf,
    };
    // ground and isomer productions (MF=10) that sum to the reaction total
    let activation = Library {
        rows: vec![row(-1, -1, 0), row(26057, 0, 10), row(26057, 1, 10)],
        sig: vec![2.0, 4.0, 1.5, 1.0, 0.5, 3.0],
        ngroups: 2,
        bounds: vec![1.0, 2.0, 5.0],
    };
    let collapsed = covariance
        .collapse(&activation, &[1.0, 3.0], &[0, 1, 2])
        .unwrap();
    assert_eq!(collapsed.row_indices, vec![0, 1, 2]);
    assert!(collapsed.uncovered_rows.is_empty());
    let c = &collapsed.covariance_barn2;
    // ground state: response vector (0.625, 0.5) on the covariance grid
    assert!((c[4] - 0.044375).abs() < 1e-14, "{}", c[4]);
    // the states' joint variance is the reaction total's
    let states = c[4] + c[5] + c[7] + c[8];
    assert!((states - c[0]).abs() < 1e-12, "{states} vs {}", c[0]);
}

#[test]
fn state_row_nonzero_where_its_total_is_zero_is_reported_not_refused() {
    // TENDL-2025's K-41(n,a) MF=10 row to Cl-38 is nonzero at 115-871 keV where MF=3 is zero. An absolute
    // component needs the row's share of the total, which is undefined there: those groups take no
    // covariance and are reported as rate outside it, instead of failing every run.
    let component = ParsedComponent {
        mat: 1,
        mt: 107,
        mt1: 107,
        lb: 0,
        kind: ComponentKind::Absolute,
        row_grid: vec![1.0, 5.0],
        column_grid: vec![1.0, 5.0],
        values: vec![0.25],
    };
    let covariance = CovarianceLibrary::from_parsed([(0, component)]).unwrap();
    let row = |zap, lfs, lmf| crate::library::Row {
        target: 0,
        mt: 107,
        zap,
        lfs,
        lmf,
    };
    let activation = Library {
        rows: vec![row(-1, -1, 0), row(17038, 0, 10)],
        sig: vec![0.0, 4.0, 1.0, 2.0],
        ngroups: 2,
        bounds: vec![1.0, 2.0, 5.0],
    };
    let collapsed = covariance
        .collapse(&activation, &[1.0, 3.0], &[0, 1])
        .unwrap();
    assert_eq!(collapsed.row_indices, vec![0, 1]);
    assert_eq!(collapsed.uncovered_rate_fraction[0], 0.0);
    // state row: rate 1*1 in group 0 (total zero there) of 1*1 + 3*2
    assert!((collapsed.uncovered_rate_fraction[1] - 1.0 / 7.0).abs() < 1e-15);
    // the total's flux weights are 1/4 (group 0) and 3/4 (group 1); the state takes only group 1, at its
    // share 2/4 of the total there
    let c = &collapsed.covariance_barn2;
    assert!((c[0] - 0.25).abs() < 1e-15, "{}", c[0]);
    assert!((c[3] - 0.25 * 0.375 * 0.375).abs() < 1e-15, "{}", c[3]);
}

#[test]
fn state_row_above_its_total_takes_no_share_there() {
    // TENDL-2025's Mo-97(n,nd) MF=10 row to Nb-95 is 1.5e-5 b at 14.0-14.1 MeV, where the MF=3 total is 2e-19 b.
    // Carried through that share of 7e13, the total's absolute variance gave Nb-95 a band of thousands of percent.
    // A row above its total by more than rounding takes no share there, and that rate counts as outside; a row equal
    // to its total up to rounding keeps its share.
    let row = |zap, lfs, lmf| crate::library::Row {
        target: 0,
        mt: 32,
        zap,
        lfs,
        lmf,
    };
    let activation = Library {
        rows: vec![row(-1, -1, 0), row(41095, 0, 10), row(41095, 1, 10)],
        sig: vec![1e-12, 4.0, 3.0, 2.0, 1e-12 * (1.0 + 1e-7), 1.0],
        ngroups: 2,
        bounds: vec![1.0, 2.0, 5.0],
    };
    // the flux weights are 1/4 (group 0) and 3/4 (group 1), both inside the one covariance bin
    // the variance of a row with shares a and b in groups 0 and 1
    type Variance = fn(f64, f64) -> f64;
    let cases: [(ComponentKind, _, Variance); 2] = [
        (ComponentKind::Absolute, 0, |a, b| {
            0.25 * (0.25 * a + 0.75 * b).powi(2)
        }),
        // LB=8: each segment adds weight^2 * factor * bin width / segment width
        (ComponentKind::ShortRange8, 8, |a, b| {
            0.25 * 4.0 * ((0.25 * a).powi(2) / 1.0 + (0.75 * b).powi(2) / 3.0)
        }),
    ];
    for (kind, lb, per_share) in cases {
        let component = ParsedComponent {
            mat: 1,
            mt: 32,
            mt1: 32,
            lb,
            kind,
            row_grid: vec![1.0, 5.0],
            column_grid: vec![1.0, 5.0],
            values: vec![0.25],
        };
        let covariance = CovarianceLibrary::from_parsed([(0, component)]).unwrap();
        let collapsed = covariance
            .collapse(&activation, &[1.0, 3.0], &[0, 1, 2])
            .unwrap();
        let c = &collapsed.covariance_barn2;
        let close = |got: f64, want: f64| (got - want).abs() <= 1e-14 * want.abs();
        assert!(close(c[0], per_share(1.0, 1.0)), "{kind:?} total {}", c[0]);
        // the row above its total takes only group 1, at its share 2/4
        assert!(close(c[4], per_share(0.0, 0.5)), "{kind:?} above {}", c[4]);
        // the row equal to its total up to rounding keeps group 0
        assert!(
            close(c[8], per_share(1.0 + 1e-7, 0.25)),
            "{kind:?} equal {}",
            c[8]
        );
        // rates: above 1*3 (outside) of 1*3 + 3*2; equal wholly reached
        assert!((collapsed.uncovered_rate_fraction[1] - 1.0 / 3.0).abs() < 1e-15);
        assert_eq!(collapsed.uncovered_rate_fraction[2], 0.0);
    }
}

#[test]
fn rate_where_the_variance_is_zero_is_reported() {
    // TENDL's MF=33 capture covariance is zero through the resonance range (that uncertainty is MF=32).
    let component = ParsedComponent {
        mat: 1,
        mt: 102,
        mt1: 102,
        lb: 5,
        kind: ComponentKind::Relative,
        row_grid: vec![1.0, 3.0, 5.0],
        column_grid: vec![1.0, 3.0, 5.0],
        values: vec![0.0, 0.0, 0.0, 0.09],
    };
    let covariance = CovarianceLibrary::from_parsed([(0, component)]).unwrap();
    let activation = Library {
        rows: vec![crate::library::Row {
            target: 0,
            mt: 102,
            zap: -1,
            lfs: -1,
            lmf: 0,
        }],
        sig: vec![2.0, 4.0],
        ngroups: 2,
        bounds: vec![1.0, 2.0, 5.0],
    };
    // group 0 (1-2 eV) lies wholly in the zero-variance bin; group 1 (2-5 eV) reaches the positive one
    let collapsed = covariance.collapse(&activation, &[1.0, 3.0], &[0]).unwrap();
    assert!((collapsed.uncovered_rate_fraction[0] - 2.0 / 14.0).abs() < 1e-15);
    // a spectrum only in group 1 is wholly reached
    let fast = covariance.collapse(&activation, &[0.0, 3.0], &[0]).unwrap();
    assert_eq!(fast.uncovered_rate_fraction[0], 0.0);
    // and one only in group 0 is wholly outside
    let slow = covariance.collapse(&activation, &[1.0, 0.0], &[0]).unwrap();
    assert_eq!(slow.uncovered_rate_fraction[0], 1.0);
    assert_eq!(slow.covariance_barn2[0], 0.0);
}

fn two_row_activation() -> Library {
    Library {
        rows: vec![
            crate::library::Row {
                target: 0,
                mt: 102,
                zap: -1,
                lfs: -1,
                lmf: 0,
            },
            crate::library::Row {
                target: 0,
                mt: 102,
                zap: 26057,
                lfs: 0,
                lmf: 3,
            },
        ],
        sig: vec![2.0, 4.0, 2.0, 4.0],
        ngroups: 2,
        bounds: vec![1.0, 2.0, 5.0],
    }
}

#[test]
fn joint_collapse_matches_single_spectrum_bitwise() {
    let component = ParsedComponent {
        mat: 1,
        mt: 102,
        mt1: 102,
        lb: 5,
        kind: ComponentKind::Relative,
        row_grid: vec![1.0, 3.0, 5.0],
        column_grid: vec![1.0, 3.0, 5.0],
        values: vec![0.04, 0.01, 0.01, 0.09],
    };
    let covariance = CovarianceLibrary::from_parsed([(0, component)]).unwrap();
    let activation = two_row_activation();
    let phi = [1.0, 3.0];
    let single = covariance
        .collapse_weighted(&activation, &phi, &[0, 1], &|_, _| 1.0)
        .unwrap();
    let joint = covariance
        .collapse_weighted_multi(&activation, &[&phi], &[0, 1], &|_, _| 1.0)
        .unwrap();
    assert_eq!(joint.param_spectrum, vec![0, 0]);
    assert_eq!(single, joint);
}

#[test]
fn joint_collapse_is_cross_spectrum_consistent() {
    let component = ParsedComponent {
        mat: 1,
        mt: 102,
        mt1: 102,
        lb: 5,
        kind: ComponentKind::Relative,
        row_grid: vec![1.0, 3.0, 5.0],
        column_grid: vec![1.0, 3.0, 5.0],
        values: vec![0.04, 0.01, 0.01, 0.09],
    };
    let covariance = CovarianceLibrary::from_parsed([(0, component)]).unwrap();
    let activation = two_row_activation();
    // phi_a covers both groups; phi_b lives entirely in group 1.
    let phi_a = [1.0, 3.0];
    let phi_b = [0.0, 4.0];
    let joint = covariance
        .collapse_weighted_multi(&activation, &[&phi_a, &phi_b], &[0, 1], &|_, _| 1.0)
        .unwrap();
    assert_eq!(joint.param_spectrum, vec![0, 0, 1, 1]);
    assert_eq!(joint.row_indices, vec![0, 1, 0, 1]);
    // Nominals: under phi_a each row collapses to (2 + 12)/4 = 3.5; under
    // phi_b only group 1 survives -> 4.0.
    assert_eq!(joint.one_group_barns, vec![3.5, 3.5, 4.0, 4.0]);
    // Weight vectors: phi_a -> [1.5, 2.0]; phi_b -> [4/3, 8/3].
    // Diagonal blocks are the single-spectrum collapses; the off-diagonal
    // block is the bilinear cross-collapse v_a^T C v_b = 0.62666...
    let cov_a = 0.51f64;
    let cov_b = 0.04 * (16.0 / 9.0) + 2.0 * 0.01 * (4.0 / 3.0) * (8.0 / 3.0) + 0.09 * (64.0 / 9.0);
    let cov_ab = 1.5 * (0.04 * (4.0 / 3.0) + 0.01 * (8.0 / 3.0))
        + 2.0 * (0.01 * (4.0 / 3.0) + 0.09 * (8.0 / 3.0));
    let size = 4usize;
    for (param, &value) in joint.covariance_barn2.iter().enumerate() {
        let si = param / size / 2;
        let sj = param % size / 2;
        let want = match (si, sj) {
            (0, 0) => cov_a,
            (1, 1) => cov_b,
            _ => cov_ab,
        };
        assert!(
            (value - want).abs() < 1e-12,
            "param {param}: {value} != {want}"
        );
    }
    // The joint matrix is symmetric and its diagonal blocks equal the
    // standalone single-spectrum collapses.
    let single_a = covariance
        .collapse_weighted(&activation, &phi_a, &[0, 1], &|_, _| 1.0)
        .unwrap();
    let single_b = covariance
        .collapse_weighted(&activation, &phi_b, &[0, 1], &|_, _| 1.0)
        .unwrap();
    for i in 0..2 {
        for j in 0..2 {
            assert_eq!(
                joint.covariance_barn2[i * size + j],
                single_a.covariance_barn2[i * 2 + j]
            );
            assert_eq!(
                joint.covariance_barn2[(i + 2) * size + j + 2],
                single_b.covariance_barn2[i * 2 + j]
            );
            // Cross-spectrum mirror entries are computed independently per
            // direction, so they may differ by a summation-order ULP — the
            // same tolerance the block defect rules use.
            let (a, b) = (
                joint.covariance_barn2[i * size + j + 2],
                joint.covariance_barn2[(j + 2) * size + i],
            );
            assert!((a - b).abs() <= 1e-9 * a.abs().max(1.0), "{a} != {b}");
        }
    }
}

/// Several targets: a covered pair of reactions with a cross block, a target whose self block is asymmetric (so
/// excluded), and a target with an LB=8 short-range component.
fn multi_target_fixture() -> (CovarianceLibrary, Library) {
    let relative = |mat, mt, mt1, values: Vec<f64>| {
        (
            mat,
            ParsedComponent {
                mat: mat as i32 + 1,
                mt,
                mt1,
                lb: 5,
                kind: ComponentKind::Relative,
                row_grid: vec![1.0, 3.0, 5.0],
                column_grid: vec![1.0, 3.0, 5.0],
                values,
            },
        )
    };
    let components = vec![
        relative(0, 102, 102, vec![0.04, 0.01, 0.01, 0.09]),
        relative(0, 16, 16, vec![0.02, 0.0, 0.0, 0.05]),
        relative(0, 16, 102, vec![0.001, 0.002, 0.003, 0.004]),
        relative(1, 102, 102, vec![0.04, 0.03, 0.01, 0.09]),
        (
            2,
            ParsedComponent {
                mat: 3,
                mt: 32,
                mt1: 32,
                lb: 8,
                kind: ComponentKind::ShortRange8,
                row_grid: vec![1.0, 5.0],
                column_grid: vec![1.0, 5.0],
                values: vec![0.25],
            },
        ),
    ];
    let covariance = CovarianceLibrary::from_parsed(components).unwrap();
    let row = |target, mt, zap, lfs, lmf| crate::library::Row {
        target,
        mt,
        zap,
        lfs,
        lmf,
    };
    let activation = Library {
        rows: vec![
            row(0, 102, -1, -1, 0),
            row(0, 102, 26057, 0, 3),
            row(0, 16, -1, -1, 0),
            row(1, 102, -1, -1, 0),
            row(1, 102, 27060, 0, 3),
            row(2, 32, -1, -1, 0),
            row(2, 32, 41095, 0, 10),
        ],
        sig: vec![
            2.0, 4.0, 2.0, 4.0, 1.0, 3.0, 2.0, 4.0, 1.0, 2.0, 1.5, 2.5, 1.5, 2.5,
        ],
        ngroups: 2,
        bounds: vec![1.0, 2.0, 5.0],
    };
    (covariance, activation)
}

#[test]
fn sparse_collapse_equals_the_independent_sparse_assembly_and_the_dense_form_bitwise() {
    let (covariance, activation) = multi_target_fixture();
    let (phi_a, phi_b) = ([1.0, 3.0], [0.0, 4.0]);
    let rows = [0, 1, 2, 3, 4, 5, 6];
    let scale = |row: usize, group: usize| 1.0 - 0.1 * ((row + group) % 3) as f64;
    let sparse = covariance
        .collapse_weighted_multi_sparse(&activation, &[&phi_a, &phi_b], &rows, &scale)
        .unwrap();
    let dense = covariance
        .collapse_weighted_multi(&activation, &[&phi_a, &phi_b], &rows, &scale)
        .unwrap();
    let reference = covariance
        .collapse_sparse_weighted_multi(&activation, &[&phi_a, &phi_b], &rows, &scale)
        .unwrap();
    let size = sparse.row_indices.len();
    assert_eq!(size, 14);
    assert!(sparse
        .excluded_blocks
        .iter()
        .any(|block| block.target == 1 && block.reason == "asymmetric_block"));
    assert_eq!(sparse.excluded_blocks, reference.excluded_blocks);
    assert_eq!(sparse.excluded_blocks, dense.excluded_blocks);
    assert_eq!(
        sparse.maximum_asymmetry_barn2.to_bits(),
        reference.maximum_asymmetry_barn2.to_bits()
    );
    assert_eq!(
        sparse.absent_cross_parameter_pairs,
        reference.absent_cross_parameter_pairs
    );
    assert_eq!(sparse.uncovered_rows, reference.uncovered_rows);
    assert_eq!(sparse.row_indices, reference.row_indices);
    let bits = |values: &[f64]| values.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    assert_eq!(
        bits(&sparse.one_group_barns),
        bits(&reference.one_group_barns)
    );
    assert_eq!(
        bits(&sparse.uncovered_rate_fraction),
        bits(&dense.uncovered_rate_fraction)
    );
    // Every position matches both the independent assembly and the dense form, bit for bit.
    let mut nonzero = 0;
    for row in 0..size {
        for column in 0..size {
            let value = sparse.covariance.get(row, column);
            let want = reference
                .entries
                .get(&(row, column))
                .copied()
                .unwrap_or(0.0);
            assert_eq!(value.to_bits(), want.to_bits(), "({row}, {column})");
            assert_eq!(
                value.to_bits(),
                dense.covariance_barn2[row * size + column].to_bits()
            );
            nonzero += usize::from(value != 0.0);
        }
    }
    assert!(nonzero > 0 && nonzero < size * size);
    assert_eq!(sparse.covariance.stored(), nonzero);
    // The excluded target's parameters (rows 3, 4 under both spectra) have all-zero rows.
    for parameter in [3, 4, 10, 11] {
        assert_eq!(sparse.covariance.row(parameter).0.len(), 0);
    }
}

#[test]
fn sparse_contraction_matches_the_dense_loop_bitwise_including_zero_rows() {
    let (covariance, activation) = multi_target_fixture();
    let (phi_a, phi_b) = ([1.0, 3.0], [0.0, 4.0]);
    let rows = [0, 1, 2, 3, 4, 5, 6];
    let sparse = covariance
        .collapse_weighted_multi_sparse(&activation, &[&phi_a, &phi_b], &rows, &|_, _| 1.0)
        .unwrap();
    let size = sparse.row_indices.len();
    let dense = sparse.covariance.to_dense();
    // Negative entries make a skipped zero term -0.0 in the dense loop.
    let s: Vec<f64> = (0..size)
        .map(|i| (i as f64 - 6.5) * 0.37 * if i % 2 == 0 { 1.0 } else { -1.0 })
        .collect();
    for row in 0..size {
        let mut want = 0.0;
        for (column, &s_j) in s.iter().enumerate() {
            want += dense[row * size + column] * s_j;
        }
        assert_eq!(
            sparse.covariance.row_dot(row, &s).to_bits(),
            want.to_bits(),
            "row {row}"
        );
    }
    // The quadratic form, as `propagated_variance` accumulates it.
    let (mut dense_sum, mut sparse_sum) = (0.0, 0.0);
    for row in 0..size {
        for column in 0..size {
            dense_sum += s[row] * dense[row * size + column] * s[column];
        }
    }
    for (row, column, value) in sparse.covariance.iter() {
        sparse_sum += s[row] * value * s[column];
    }
    assert_eq!(dense_sum.to_bits(), sparse_sum.to_bits());
    // Rescaling stored entries matches rescaling the dense matrix.
    let scale: Vec<f64> = (0..size).map(|i| 0.5 + i as f64 * 0.125).collect();
    let mut rescaled = sparse.covariance;
    rescaled.rescale(&scale);
    let mut dense_rescaled = dense;
    for i in 0..size {
        for j in 0..size {
            dense_rescaled[i * size + j] *= scale[i] * scale[j];
        }
    }
    for i in 0..size {
        for j in 0..size {
            assert_eq!(
                rescaled.get(i, j).to_bits(),
                dense_rescaled[i * size + j].to_bits()
            );
        }
    }
}
