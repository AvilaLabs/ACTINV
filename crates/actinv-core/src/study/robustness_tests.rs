//! Tests for the robustness block: validation, the sampler numerics, factor blocks, the prepared-run
//! cache signature and case resumption.

use super::comparison::rule_predicate;
use super::document::{DecisionRule, RobustChannels, Study, MAX_ROBUSTNESS_SAMPLES};
use super::execution::{case_resumable, prepared_signature};
use super::numerics::{jacobi_eigh, psd_factor, Rng};
use super::sampling::{
    apply_factor_block, draw_factor_blocks, perturb_spec, run_samples, FactorBlock,
};
use crate::spec::Spec;
use std::collections::BTreeMap;

use super::*;

fn base_study() -> Value {
    json!({
        "study": "actinv-study-1",
        "study_id": "t",
        "library": {"path": "lib.npz"},
        "decay": {"primary": "d.dat"},
        "cases": {
            "materials": [{"name": "a", "composition": {"Fe": 100.0}}],
            "spectra": [{"name": "s", "flux_per_group": [1.0]}],
            "schedules": [{"name": "p", "steps": [{"dt": "5 s", "flux": 1.0}]}]
        },
        "responses": ["total_activity_bq_per_g"],
        "robustness": {
            "samples": 4,
            "seed": 7,
            "channels": {"flux_rel_std": 0.05},
            "responses": ["total_activity_bq_per_g"]
        }
    })
}

#[test]
fn robustness_validation() {
    let s: Study = serde_json::from_value(base_study()).unwrap();
    s.validate().unwrap();

    let mut v = base_study();
    v["robustness"]["samples"] = json!(1);
    let s: Study = serde_json::from_value(v).unwrap();
    assert!(s.validate().unwrap_err().contains("samples"));

    let mut v = base_study();
    v["robustness"]["samples"] = json!(MAX_ROBUSTNESS_SAMPLES + 1);
    let s: Study = serde_json::from_value(v).unwrap();
    assert!(s.validate().unwrap_err().contains("robustness_too_large"));

    // Array responses used to summarise as a fabricated 0 +/- 0.
    for array in ["photon_source_per_group", "inventory_per_nuclide"] {
        let mut v = base_study();
        v["robustness"]["responses"] = json!([array]);
        let s: Study = serde_json::from_value(v).unwrap();
        assert!(
            s.validate().unwrap_err().contains("array-valued"),
            "{array}"
        );
    }

    let mut v = base_study();
    v["robustness"]["channels"]["flux_rel_std"] = json!(-0.5);
    let s: Study = serde_json::from_value(v).unwrap();
    assert!(s.validate().unwrap_err().contains("flux_rel_std"));

    let mut v = base_study();
    v["robustness"]["channels"]["bogus"] = json!(true);
    assert!(serde_json::from_value::<Study>(v).is_err());

    let mut v = base_study();
    v["robustness"]["channels"]["cross_section_mf33"] = json!(true);
    let s: Study = serde_json::from_value(v).unwrap();
    assert!(s.validate().unwrap_err().contains("covariance"));

    let mut v = base_study();
    v["robustness"]["channels"] = json!({});
    let s: Study = serde_json::from_value(v).unwrap();
    assert!(s.validate().unwrap_err().contains("no channel"));

    let mut v = base_study();
    v["robustness"]["responses"] = json!(["bogus_response"]);
    let s: Study = serde_json::from_value(v).unwrap();
    assert!(s.validate().unwrap_err().contains("family_not_qualified"));
}

#[test]
fn p43_channel_validation() {
    // decay_constants alone is a complete channel declaration
    let mut v = base_study();
    v["robustness"]["channels"] = json!({"decay_constants": true});
    let s: Study = serde_json::from_value(v).unwrap();
    s.validate().unwrap();

    // fission_yields requires a material declaring yield files
    let mut v = base_study();
    v["robustness"]["channels"] = json!({"fission_yields": true});
    let s: Study = serde_json::from_value(v.clone()).unwrap();
    assert!(s.validate().unwrap_err().contains("fission_yields.files"));

    // a fissile material satisfies the requirement
    v["cases"]["materials"][0]["fission_yields"] = json!({
        "files": [{"path": "nfy.endf", "sha256": "0".repeat(64)}],
        "energy": "spectrum_average"
    });
    let s: Study = serde_json::from_value(v.clone()).unwrap();
    s.validate().unwrap();
    // and the block propagates verbatim into the case spec
    let spec = s.case_spec("a__s__p", Path::new(".")).unwrap();
    assert_eq!(spec.fission_yields.files.len(), 1);
    assert_eq!(spec.fission_yields.energy, "spectrum_average");

    // a non-fissile material leaves the field at its default
    let mut v = base_study();
    v["cases"]["materials"].as_array_mut().unwrap().push(json!({
        "name": "b", "composition": {"Fe": 100.0}
    }));
    let s: Study = serde_json::from_value(v).unwrap();
    let spec = s.case_spec("b__s__p", Path::new(".")).unwrap();
    assert!(spec.fission_yields.files.is_empty());
}

#[test]
fn rule_predicate_evaluates_paired_sample_values() {
    let rule = DecisionRule {
        id: "r".into(),
        kind: "rank_equal".into(),
        response: "total_activity_bq_per_g".into(),
        times_s: Some(vec![0.0]),
        expected_order: Some(vec!["u".into(), "b".into(), "a".into()]),
        bound: None,
        band: None,
    };
    let vals = |a: f64, b: f64, u: f64| {
        vec![
            ("a__s__p".to_owned(), a),
            ("b__s__p".to_owned(), b),
            ("u__s__p".to_owned(), u),
        ]
    };
    // expected order by axis value (material names)
    assert!(rule_predicate(&rule, &vals(1.0, 2.0, 3.0), Some(0)));
    assert!(!rule_predicate(&rule, &vals(3.0, 2.0, 1.0), Some(0)));

    let wr = DecisionRule {
        id: "w".into(),
        kind: "within_rel".into(),
        response: "r".into(),
        times_s: None,
        expected_order: None,
        bound: Some(0.25),
        band: None,
    };
    // group spread (max-min)/max: (3-2)/3 = 0.333 > 0.25 -> fail;
    // tight draws satisfy the bound
    assert!(!rule_predicate(&wr, &vals(3.0, 2.0, 2.5), Some(0)));
    assert!(rule_predicate(&wr, &vals(2.9, 3.0, 2.8), Some(0)));
}

#[test]
fn rng_deterministic() {
    let mut a = Rng(42);
    let mut b = Rng(42);
    for _ in 0..32 {
        assert_eq!(a.next_u64(), b.next_u64());
    }
    let mut c = Rng(43);
    assert_ne!(c.next_u64(), Rng(42).next_u64());
}

#[test]
fn jacobi_recovers_known_eigensystem() {
    // [[4,2],[2,3]] has eigenvalues (7±√17)/2 = 5.5615..., 1.4384...
    let a = [4.0, 2.0, 2.0, 3.0];
    let (w, v) = jacobi_eigh(&a, 2).unwrap();
    let e1 = (7.0 + 17.0f64.sqrt()) / 2.0;
    let e2 = (7.0 - 17.0f64.sqrt()) / 2.0;
    assert!((w[0] - e1).abs() < 1e-12);
    assert!((w[1] - e2).abs() < 1e-12);
    // A·v_j = λ_j·v_j for both columns of V
    for j in 0..2 {
        for i in 0..2 {
            let av = a[i * 2] * v[j] + a[i * 2 + 1] * v[2 + j];
            assert!((av - w[j] * v[i * 2 + j]).abs() < 1e-12);
        }
    }
    // nonfinite input refuses
    assert!(jacobi_eigh(&[1.0, f64::NAN, f64::NAN, 1.0], 2).is_none());
}

#[test]
fn psd_factor_reproduces_spd_and_clips_indefinite() {
    // SPD input: factor reconstructs the matrix exactly, zero clipped
    let a = [4.0, 2.0, 2.0, 3.0];
    let (f, clipped) = psd_factor(&a, 2).unwrap();
    assert_eq!(clipped, 0.0);
    for i in 0..2 {
        for j in 0..2 {
            let mut rec = 0.0;
            for k in 0..2 {
                rec += f[i * 2 + k] * f[j * 2 + k];
            }
            assert!((rec - a[i * 2 + j]).abs() < 1e-12);
        }
    }
    // indefinite input: the correlation matrix [[1,2],[2,1]] has
    // eigenvalues 3 and -1; the clipped mass is 1 over a trace of 2, and
    // the repaired factor keeps both unit variances at correlation 1
    let b = [1.0, 2.0, 2.0, 1.0];
    let (f, clipped) = psd_factor(&b, 2).unwrap();
    assert!((clipped - 0.5).abs() < 1e-12);
    for i in 0..2 {
        for j in 0..2 {
            let mut rec = 0.0;
            for k in 0..2 {
                rec += f[i * 2 + k] * f[j * 2 + k];
            }
            assert!((rec - 1.0).abs() < 1e-12);
        }
    }
}

/// A threshold row's relative variance can be 1e20 beside physical rows near 1e-2. The
/// factor must still reproduce the small block: a convergence test scaled by the largest
/// diagonal stopped the sweeps before it did.
#[test]
fn psd_factor_converges_beside_a_huge_variance_row() {
    let v = [1e20_f64, 0.03, 0.02, 0.01];
    let corr = [
        [1.0, 0.1, 0.0, 0.05],
        [0.1, 1.0, 0.5, 0.2],
        [0.0, 0.5, 1.0, -0.3],
        [0.05, 0.2, -0.3, 1.0],
    ];
    let mut a = [0.0f64; 16];
    for i in 0..4 {
        for j in 0..4 {
            a[i * 4 + j] = corr[i][j] * (v[i] * v[j]).sqrt();
        }
    }
    let (f, clipped) = psd_factor(&a, 4).unwrap();
    assert_eq!(clipped, 0.0);
    for i in 0..4 {
        for j in 0..4 {
            let rec: f64 = (0..4).map(|k| f[i * 4 + k] * f[j * 4 + k]).sum();
            let scale = (v[i] * v[j]).sqrt();
            assert!(
                (rec - a[i * 4 + j]).abs() <= 1e-10 * scale,
                "({i},{j}): {rec} vs {}",
                a[i * 4 + j]
            );
        }
    }
    let (w, vecs) = jacobi_eigh(&a, 4).unwrap();
    for i in 1..4 {
        for j in 1..4 {
            let rec: f64 = (0..4)
                .map(|k| vecs[i * 4 + k] * w[k] * vecs[j * 4 + k])
                .sum();
            assert!((rec - a[i * 4 + j]).abs() <= 1e-10 * (v[i] * v[j]).sqrt());
        }
    }
}

fn min_spec() -> Spec {
    serde_json::from_value(json!({
        "spec": "actinv-spec-1",
        "library": {"path": "lib.npz"},
        "decay": {"primary": "d.dat"},
        "material": {"mass_g": 1.0, "basis": "wt_percent",
                     "composition": {"Fe": 99.0, "Co": 1.0}},
        "spectrum": {"structure": "fispact_709",
                     "flux_per_group": [1.0], "descending": false},
        "schedule": [{"dt": "5 s", "flux": 1.0}]
    }))
    .unwrap()
}

/// A spec whose sampling plan needs no data file under the flux channel alone.
fn flux_only_spec() -> Spec {
    let mut spec = min_spec();
    spec.spectrum.structure = "custom".into();
    spec.spectrum.boundaries_eV = Some(vec![1.0, 2.0]);
    spec
}

#[test]
fn factor_blocks_equal_what_run_samples_applies() {
    let spec = flux_only_spec();
    let channels = RobustChannels {
        flux_rel_std: 0.2,
        ..RobustChannels::default()
    };
    let (blocks, coverage) =
        draw_factor_blocks(&channels, None, &spec, Path::new("."), 6, 77).unwrap();
    let mut visited: Vec<Spec> = Vec::new();
    let sampled_coverage = run_samples(
        &channels,
        None,
        &spec,
        Path::new("."),
        6,
        77,
        |index, sample_spec, _result| {
            assert_eq!(index, visited.len());
            visited.push(sample_spec.clone());
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(coverage, sampled_coverage);
    assert_eq!(blocks.len(), 6);
    assert_eq!(visited.len(), 6);
    for (index, (block, sampled)) in blocks.iter().zip(&visited).enumerate() {
        // the block is what the perturbed spec carries
        assert_eq!(FactorBlock::from_spec(sampled, block.flux_factor), *block);
        // and applying it to the unperturbed spec reproduces the sampled spec
        let mut applied = spec.clone();
        apply_factor_block(block, &mut applied);
        assert_eq!(
            serde_json::to_value(&applied).unwrap(),
            serde_json::to_value(sampled).unwrap(),
            "sample {index}"
        );
        assert!(block.flux_factor > 0.0 && block.flux_factor != 1.0);
        assert!(block.rate_scale.is_empty() && block.decay_scale.is_empty());
    }
    // a different seed draws different factors; the same seed draws the same ones
    let (other, _) = draw_factor_blocks(&channels, None, &spec, Path::new("."), 6, 78).unwrap();
    let (again, _) = draw_factor_blocks(&channels, None, &spec, Path::new("."), 6, 77).unwrap();
    assert_ne!(other, blocks);
    assert_eq!(again, blocks);
}

#[test]
fn apply_factor_block_sets_options_and_scales_the_spectrum() {
    let block = FactorBlock {
        flux_factor: 2.0,
        rate_scale: BTreeMap::from([("12".to_owned(), 0.9)]),
        decay_scale: BTreeMap::from([("Co60".to_owned(), 1.1)]),
        yield_scale: BTreeMap::new(),
    };
    // group fluxes are scaled when the spectrum declares no total
    let mut spec = flux_only_spec();
    apply_factor_block(&block, &mut spec);
    assert_eq!(spec.spectrum.flux_per_group, vec![2.0]);
    assert_eq!(spec.spectrum.total, None);
    assert_eq!(spec.options.rate_scale, Some(block.rate_scale.clone()));
    assert_eq!(spec.options.decay_scale, Some(block.decay_scale.clone()));
    assert_eq!(spec.options.yield_scale, None);
    assert_eq!(FactorBlock::from_spec(&spec, 2.0), block);
    // the declared total is scaled instead when there is one
    let mut with_total = flux_only_spec();
    with_total.spectrum.total = Some(5.0);
    apply_factor_block(&block, &mut with_total);
    assert_eq!(with_total.spectrum.total, Some(10.0));
    assert_eq!(with_total.spectrum.flux_per_group, vec![1.0]);
    // and perturb_spec makes the same change
    let mut perturbed = flux_only_spec();
    perturb_spec(
        &mut perturbed,
        &[(12, 0.9)],
        2.0,
        &BTreeMap::new(),
        &block.decay_scale,
        &BTreeMap::new(),
    );
    assert_eq!(
        serde_json::to_value(&perturbed).unwrap(),
        serde_json::to_value(&spec).unwrap()
    );
    // the block round-trips through JSON
    let text = serde_json::to_string(&block).unwrap();
    assert_eq!(serde_json::from_str::<FactorBlock>(&text).unwrap(), block);
}

#[test]
fn perturb_spec_preserves_composition_sum() {
    let mut spec = min_spec();
    let comp = BTreeMap::from([("Fe".to_owned(), 1.1), ("Co".to_owned(), -0.5)]);
    let clamps = perturb_spec(
        &mut spec,
        &[],
        1.0,
        &comp,
        &BTreeMap::new(),
        &BTreeMap::new(),
    );
    let total: f64 = spec.material.composition.values().sum();
    assert!((total - 100.0).abs() < 1e-9);
    assert_eq!(clamps, 1);
    assert!(spec.material.composition.values().all(|v| *v >= 0.0));
}

#[test]
fn prepared_signature_tracks_compatible_fields() {
    let mut spec = min_spec();
    let sig0 = prepared_signature(&spec);
    // material and schedule are runtime inputs — same signature
    spec.material.composition.insert("Ni".into(), 1.0);
    spec.schedule[0].flux = 2.0;
    assert_eq!(prepared_signature(&spec), sig0);
    // a different flux vector is a different collapse — different
    // signature
    spec.spectrum.flux_per_group = vec![2.0];
    assert_ne!(prepared_signature(&spec), sig0);
    // normalization scalar alone does not change the collapse
    let mut spec2 = min_spec();
    spec2.spectrum.total = Some(5.0);
    assert_eq!(prepared_signature(&spec2), sig0);
    // uncertainty options form their own signature
    spec2.uncertainty = Some(crate::spec::UncertaintyOptions {
        covariance: Some(crate::spec::HashedFileRef {
            path: "c.npz".into(),
            sha256: "ab".repeat(32),
        }),
        responses: vec![],
        channels: vec![],
        confidence_level: 0.95,
        require_complete: false,
        voi: None,
        isomer: None,
        design: None,
        unmodeled_relative: None,
        unmodeled_table: None,
        unmodeled_evalspread: None,
        sensitivity_method: Default::default(),
        sensitivity_lists: Default::default(),
        restrict_tangents_to_covered: false,
    });
    assert_ne!(prepared_signature(&spec2), sig0);
}

#[test]
fn prepared_signature_separates_gas_and_keeps_gas_off_unchanged() {
    let spec = min_spec();
    let off = prepared_signature(&spec);
    assert!(!off.contains("\"gas\""));
    let mut gas = min_spec();
    gas.options.gas = true;
    assert_ne!(prepared_signature(&gas), off);
}

#[test]
fn case_resumable_requires_matching_digests() {
    let dir = std::env::temp_dir().join(format!(
        "actinv-p31-resume-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("out.json");
    std::fs::write(&out, "{}").unwrap();
    let out_sha = {
        let mut h = sha2::Sha256::new();
        use sha2::Digest;
        h.update(b"{}");
        format!("{:x}", h.finalize())
    };
    let cent = json!({"case_id": "c", "spec_sha256": "spec1"});
    let prev = json!({
        "case_id": "c", "status": "executed",
        "spec_sha256": "spec1", "out_sha256": out_sha,
    });
    assert!(case_resumable(&prev, &cent, &dir, None));
    // wrong status
    let mut p2 = prev.clone();
    p2["status"] = json!("failed");
    assert!(!case_resumable(&p2, &cent, &dir, None));
    // spec drift
    let mut c2 = cent.clone();
    c2["spec_sha256"] = json!("other");
    assert!(!case_resumable(&prev, &c2, &dir, None));
    // missing artifact
    std::fs::remove_file(&out).unwrap();
    assert!(!case_resumable(&prev, &cent, &dir, None));
    std::fs::write(&out, "{}").unwrap();
    // study-level robustness config must match the recorded digest:
    // the nominal spec cannot see samples, seed or channels, so a
    // config change must not silently reuse the stale block
    let mut p3 = prev.clone();
    p3["robustness"] = json!({"config_sha256": "abc"});
    assert!(case_resumable(&p3, &cent, &dir, Some("abc")));
    assert!(!case_resumable(&p3, &cent, &dir, Some("xyz")));
    // a record lacking the digest is not resumable under a
    // robustness-bearing study
    assert!(!case_resumable(&prev, &cent, &dir, Some("abc")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rate_scale_spec_validation() {
    let mut spec = min_spec();
    spec.options.rate_scale = Some(BTreeMap::from([("not_a_row".into(), 1.0)]));
    assert!(spec.validate().is_err());
    spec.options.rate_scale = Some(BTreeMap::from([("7".into(), 0.0)]));
    assert!(spec.validate().is_err());
    spec.options.rate_scale = Some(BTreeMap::from([("7".into(), 1.5)]));
    // remaining fields fail spec validation for unrelated reasons;
    // ensure the rate_scale check itself accepts a positive factor
    let err = spec.validate().unwrap_err();
    assert!(!err.contains("rate_scale"), "{err}");
}
