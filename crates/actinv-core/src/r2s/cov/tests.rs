//! Tests for the factored photon-source covariance.

use super::*;

const RATES: [f64; 2] = [6.0, 2.0];
const ACTIVITY: f64 = 2.0;

/// A two-group, one-nuclide region with every channel populated.
fn cov_test_cell(id: &str, ordinal: u64, scale: f64) -> Value {
    let groups = serde_json::json!([
        {"low_eV": 1.0e5, "high_eV": 1.0e6, "centroid_eV": 5.0e5, "photons_s": RATES[0] * scale},
        {"low_eV": 1.0e6, "high_eV": 1.0e7, "centroid_eV": 2.0e6, "photons_s": RATES[1] * scale},
    ]);
    serde_json::json!({
        "record": "cell", "ordinal": ordinal, "id": id, "volume_cm3": 1.0,
        "result": {"steps": [{
            "step": 1, "t_s": 100.0,
            "photon_source": {
                "groups": groups,
                "by_nuclide": [{"nuclide": "A", "groups": groups}],
            },
            "uncertainty": {"responses": {"activity:A": {
                "nominal": ACTIVITY * scale,
                "sensitivities": [
                    {"parameter": {"library_row": 0, "spectrum": 0, "covariance_covered": true}, "value": 0.4 * scale},
                    {"parameter": {"library_row": 1, "spectrum": 0, "covariance_covered": true}, "value": -0.3 * scale},
                    {"parameter": {"library_row": 2, "spectrum": 0, "covariance_covered": false}, "value": 9.0},
                ],
                "decay_sensitivities": [
                    {"parameter": {"nuclide": "A", "standard_uncertainty_s": 0.01}, "value": 3.0 * scale},
                ],
                "yield_sensitivities": [
                    {"parameter": {"parent_nuclide": "P", "product_nuclide": "A", "spectrum": 0,
                                   "standard_uncertainty": 0.02}, "value": 5.0 * scale},
                ],
                "flux_sensitivities": [
                    {"parameter": {"spectrum": 0, "group": 0, "standard_uncertainty_relative": 0.05}, "value": 0.8 * scale},
                    {"parameter": {"spectrum": 0, "group": 3, "standard_uncertainty_relative": 0.10}, "value": 0.5 * scale},
                ],
            }}},
        }]},
    })
}

fn cov_test_mesh() -> String {
    let lines = [
        serde_json::json!({"record": "header"}),
        cov_test_cell("c0", 0, 1.0),
        cov_test_cell("c1", 1, 1.5),
        serde_json::json!({"record": "footer"}),
    ];
    lines
        .iter()
        .map(|l| l.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Joint one-group covariance of (cell, row) parameters, PSD by
/// construction: a rank-one shared part plus a positive diagonal.
fn cov_test_sparse() -> SparseJointCollapse {
    let a = [1.0, 0.5, 0.8, 0.3];
    let d = [0.04, 0.09, 0.01, 0.16];
    let mut entries = BTreeMap::new();
    for (l, &al) in a.iter().enumerate() {
        for (r, &ar) in a.iter().enumerate() {
            let v = al * ar + if l == r { d[l] } else { 0.0 };
            entries.insert((l, r), v);
        }
    }
    SparseJointCollapse {
        row_indices: vec![0, 1, 0, 1],
        param_spectrum: vec![0, 0, 1, 1],
        one_group_barns: vec![1.0; 4],
        entries,
        uncovered_rows: Vec::new(),
        absent_cross_parameter_pairs: 0,
        maximum_asymmetry_barn2: 0.0,
        excluded_blocks: Vec::new(),
    }
}

fn cov_records(doc: &str) -> Vec<Value> {
    doc.lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn row_total(rows: &Value, c: usize) -> f64 {
    rows[c]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .sum()
}

#[test]
fn mf33_factor_reproduces_the_joint_total_covariance() {
    let (_, cells) = parse_cov_cells(&cov_test_mesh(), 1).unwrap();
    let sparse = cov_test_sparse();
    let (doc, summary) = build_cov_document(
        &cells,
        1,
        Map::new(),
        &["cross_section_mf33"],
        Some(&sparse),
    )
    .unwrap();
    let recs = cov_records(&doc);
    assert_eq!(recs[0]["schema"], COV_SCHEMA);
    assert_eq!(recs[0]["n_regions"], 2);
    assert_eq!(recs[0]["n_groups"], 2);
    let shared: Vec<&Value> = recs.iter().filter(|r| r["record"] == "shared").collect();
    assert!(!shared.is_empty());
    assert!(recs.iter().all(|r| r["record"] != "independent"));
    for rec in &shared {
        let col = rec["column"].as_array().unwrap();
        assert_eq!(col.len(), 2);
        for row in col {
            assert_eq!(row.as_array().unwrap().len(), 2);
            assert!(row
                .as_array()
                .unwrap()
                .iter()
                .all(|v| v.as_f64().unwrap().is_finite()));
        }
    }

    // Direct J^T Sigma J, as export-r2s-joint forms it: the photon total
    // per cell is the group sum of the activity-weighted sensitivities.
    let scale = [1.0, 1.5];
    // activity scale cancels in P/A, so J[c][row] = (sum P/A) * s_row(c)
    let j = |c: usize, row: usize| -> f64 {
        let s = [0.4, -0.3][row] * scale[c];
        let weight = (RATES[0] + RATES[1]) * scale[c] / (ACTIVITY * scale[c]);
        weight * s
    };
    let sigma = sparse.entries.clone();
    for c in 0..2 {
        for c2 in 0..2 {
            let mut expected = 0.0;
            for (&(l, r), &v) in &sigma {
                if sparse.param_spectrum[l] == c && sparse.param_spectrum[r] == c2 {
                    expected += j(c, sparse.row_indices[l]) * v * j(c2, sparse.row_indices[r]);
                }
            }
            let got: f64 = shared
                .iter()
                .map(|r| row_total(&r["column"], c) * row_total(&r["column"], c2))
                .sum();
            assert!(
                (got - expected).abs() <= 1e-9 * expected.abs().max(1.0),
                "cell pair ({c},{c2}): factor {got} vs joint {expected}"
            );
        }
    }
    assert_eq!(summary["regions"], 2);
}

#[test]
fn flux_block_is_independent_per_region_and_matches_direct_sum() {
    let (_, cells) = parse_cov_cells(&cov_test_mesh(), 1).unwrap();
    let (doc, _) = build_cov_document(&cells, 1, Map::new(), &["flux"], None).unwrap();
    let recs = cov_records(&doc);
    let indep: Vec<&Value> = recs
        .iter()
        .filter(|r| r["record"] == "independent")
        .collect();
    assert_eq!(indep.len(), 2);
    assert!(recs.iter().all(|r| r["record"] != "shared"));
    let scale = [1.0, 1.5];
    for (c, rec) in indep.iter().enumerate() {
        assert_eq!(rec["neutron_groups_used"], 2);
        let cols: Vec<Vec<f64>> = rec["columns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|col| {
                col.as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_f64().unwrap())
                    .collect()
            })
            .collect();
        assert!(!cols.is_empty() && cols.iter().all(|col| col.len() == 2));
        // Direct block sum_j m_j m_j^T with m_j[g] = (P_g/A) s_j e_j.
        let m: Vec<[f64; 2]> = [(0.8, 0.05), (0.5, 0.10)]
            .iter()
            .map(|&(s, e)| {
                [
                    RATES[0] / ACTIVITY * s * scale[c] * e,
                    RATES[1] / ACTIVITY * s * scale[c] * e,
                ]
            })
            .collect();
        for (a, b) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            let expected: f64 = m.iter().map(|mj| mj[a] * mj[b]).sum();
            let got: f64 = cols.iter().map(|col| col[a] * col[b]).sum();
            assert!(
                (got - expected).abs() <= 1e-12 * expected.abs().max(1e-12),
                "region {c} block ({a},{b}): {got} vs {expected}"
            );
        }
    }
}

#[test]
fn decay_and_yield_columns_are_shared_and_scaled_by_sigma() {
    let (_, cells) = parse_cov_cells(&cov_test_mesh(), 1).unwrap();
    let (doc, _) = build_cov_document(
        &cells,
        1,
        Map::new(),
        &["decay_constants", "fission_yields"],
        None,
    )
    .unwrap();
    let recs = cov_records(&doc);
    let find = |label: &str| {
        recs.iter()
            .find(|r| r["label"] == label)
            .unwrap_or_else(|| panic!("no shared column {label}"))
    };
    let decay = find("decay:A");
    // region 1: dS_g/dlambda · sigma = P_g/A · 3.0·1.5 · 0.01
    let expected = RATES[0] / ACTIVITY * 3.0 * 1.5 * 0.01;
    let got = decay["column"][1][0].as_f64().unwrap();
    assert!((got - expected).abs() <= 1e-15, "{got} vs {expected}");
    let yld = find("yield:P>A");
    let expected = RATES[1] / ACTIVITY * 5.0 * 0.02;
    assert!((yld["column"][0][1].as_f64().unwrap() - expected).abs() <= 1e-15);
}

#[test]
fn unrequested_channels_are_listed_as_missing() {
    let (_, cells) = parse_cov_cells(&cov_test_mesh(), 1).unwrap();
    let (doc, _) = build_cov_document(&cells, 1, Map::new(), &["flux"], None).unwrap();
    let recs = cov_records(&doc);
    let header = &recs[0];
    let missing: Vec<&str> = header["channels_missing"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["channel"].as_str().unwrap())
        .collect();
    assert!(missing.contains(&"cross_section_mf33"));
    assert!(missing.contains(&"decay_constants"));
    assert!(missing.contains(&"fission_yields"));
    assert!(missing.contains(&"photon_emission_data"));
    assert!(!missing.contains(&"flux"));
}

#[test]
fn missing_step_and_truncated_stream_are_errors() {
    assert!(parse_cov_cells(&cov_test_mesh(), 2).is_err());
    let truncated: String = cov_test_mesh()
        .lines()
        .take(3)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(parse_cov_cells(&truncated, 1).is_err());
}

#[test]
fn psd_factor_reproduces_a_rank_deficient_matrix() {
    // rank 2 in 3 dimensions
    let u = [1.0, 2.0, -1.0];
    let v = [0.5, 0.0, 3.0];
    let a: Vec<f64> = (0..9)
        .map(|k| u[k / 3] * u[k % 3] + v[k / 3] * v[k % 3])
        .collect();
    let (cols, truncated) = psd_factor(&a, 3, COV_RANK_TOL);
    assert_eq!(cols.len(), 2);
    assert!(truncated.abs() < 1e-12);
    for (k, &want) in a.iter().enumerate() {
        let got: f64 = cols.iter().map(|c| c[k / 3] * c[k % 3]).sum();
        assert!((got - want).abs() < 1e-12);
    }
    let (none, _) = psd_factor(&[0.0; 4], 2, COV_RANK_TOL);
    assert!(none.is_empty());
}
