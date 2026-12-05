//! Tests for the `sampling_statistics` block.

use super::canonical::sha256_hex;
use super::document::{
    SamplingStatistics, Study, MAX_STAT_BOOTSTRAP_RESAMPLES, MAX_STAT_CORRELATION_TOP,
    MAX_STAT_HISTOGRAM_BINS,
};
use super::robustness::robustness_config_sha;
use super::statistics::sampling_statistics_block;
use std::collections::BTreeMap;

use super::*;

const RESP: &str = "total_activity_bq_per_g";

fn study_json(statistics: Option<Value>) -> Value {
    let mut v = json!({
        "study": "actinv-study-1",
        "study_id": "t",
        "library": {"path": "lib.npz"},
        "decay": {"primary": "d.dat"},
        "cases": {
            "materials": [{"name": "a", "composition": {"Fe": 100.0}}],
            "spectra": [{"name": "s", "flux_per_group": [1.0]}],
            "schedules": [{"name": "p", "steps": [{"dt": "5 s", "flux": 1.0}]}]
        },
        "responses": [RESP],
        "robustness": {
            "samples": 4,
            "seed": 7,
            "channels": {"flux_rel_std": 0.05},
            "responses": [RESP]
        }
    });
    if let Some(st) = statistics {
        v["robustness"]["statistics"] = st;
    }
    v
}

fn study_with(statistics: Option<Value>) -> Study {
    serde_json::from_value(study_json(statistics)).unwrap()
}

#[test]
fn statistics_defaults_and_validation() {
    let s = study_with(Some(json!({})));
    s.validate().unwrap();
    let st = s.robustness.unwrap().statistics.unwrap();
    assert_eq!(st.percentiles, vec![2.5, 5.0, 16.0, 50.0, 84.0, 95.0, 97.5]);
    assert_eq!(
        (
            st.histogram_bins,
            st.correlation_top,
            st.bootstrap_resamples
        ),
        (0, 10, 200)
    );
    for bad in [
        json!({"percentiles": [101.0]}),
        json!({"percentiles": [-1.0]}),
        json!({"histogram_bins": MAX_STAT_HISTOGRAM_BINS + 1}),
        json!({"correlation_top": MAX_STAT_CORRELATION_TOP + 1}),
        json!({"bootstrap_resamples": 1}),
        json!({"bootstrap_resamples": MAX_STAT_BOOTSTRAP_RESAMPLES + 1}),
    ] {
        let err = study_with(Some(bad)).validate().unwrap_err();
        assert!(err.contains("robustness.statistics"), "{err}");
    }
    // bootstrap 0 and top 0 switch the pieces off and are valid
    study_with(Some(
        json!({"bootstrap_resamples": 0, "correlation_top": 0}),
    ))
    .validate()
    .unwrap();
    let unknown = serde_json::from_value::<Study>(study_json(Some(json!({"bogus": 1}))));
    assert!(unknown.unwrap_err().to_string().contains("bogus"));
}

#[test]
fn default_off_adds_no_keys_and_keeps_the_digest() {
    let s = study_with(None);
    let rb = s.robustness.as_ref().unwrap();
    // the serialized block has no `statistics` key at all
    assert!(serde_json::to_value(rb)
        .unwrap()
        .get("statistics")
        .is_none());
    // the config digest is exactly the pre-existing one
    let legacy = sha256_hex(
        serde_json::to_vec(&json!({
            "samples": rb.samples,
            "seed": rb.seed,
            "channels": rb.channels,
            "covariance": rb.covariance,
            "responses": rb.responses,
            "resource_limit_runs": rb.resource_limit_runs,
            "first_order_comparison": rb.first_order_comparison,
            "study_responses": s.responses,
        }))
        .unwrap()
        .as_slice(),
    );
    assert_eq!(robustness_config_sha(&s, rb), legacy);
    // declaring the tables changes the digest, so a stale block is never resumed
    let with = study_with(Some(json!({})));
    let rbw = with.robustness.as_ref().unwrap();
    assert_ne!(robustness_config_sha(&with, rbw), legacy);
    let other = study_with(Some(json!({"histogram_bins": 5})));
    assert_ne!(
        robustness_config_sha(&other, other.robustness.as_ref().unwrap()),
        robustness_config_sha(&with, rbw)
    );
}

type Fixture = (
    BTreeMap<String, Vec<(f64, String, f64)>>,
    Vec<Value>,
    Vec<Vec<f64>>,
    Vec<Value>,
);

/// Eight samples: the activity is 10 exp(x0) (monotone in parameter 0, unrelated to
/// parameter 1) and the heat response is its exact negative.
fn fixture() -> Fixture {
    let x0 = [-1.5, -1.0, -0.5, 0.0, 0.5, 1.0, 1.5, 2.0];
    let x1 = [3.0, 1.0, 4.0, 1.5, 5.0, 9.0, 2.0, 6.0];
    let times = BTreeMap::from([
        (RESP.to_string(), vec![(3600.0, "3600".to_string(), 10.0)]),
        (
            "decay_heat_w_per_g".to_string(),
            vec![(3600.0, "3600".to_string(), 1.0)],
        ),
    ]);
    let values: Vec<Value> = x0
        .iter()
        .map(|x| {
            json!({"3600": {
                RESP: 10.0 * f64::exp(*x),
                "decay_heat_w_per_g": -10.0 * f64::exp(*x),
            }})
        })
        .collect();
    let inputs: Vec<Vec<f64>> = x0.iter().zip(&x1).map(|(a, b)| vec![*a, *b]).collect();
    let labels = vec![
        json!({"channel": "flux", "name": "flux"}),
        json!({"channel": "composition", "name": "composition:Fe", "element": "Fe"}),
    ];
    (times, values, inputs, labels)
}

fn opts(v: Value) -> SamplingStatistics {
    serde_json::from_value(v).unwrap()
}

fn block(seed: u64, fx: &Fixture, values: &[Value], st: &SamplingStatistics, lvn: &Value) -> Value {
    let responses = vec![RESP.to_string(), "decay_heat_w_per_g".to_string()];
    sampling_statistics_block(seed, &responses, st, &fx.0, values, &fx.2, &fx.3, lvn)
}

#[test]
fn block_distribution_correlation_and_determinism() {
    let fx = fixture();
    let st = opts(json!({"histogram_bins": 4, "bootstrap_resamples": 32}));
    let a = block(7, &fx, &fx.1, &st, &Value::Null);
    assert_eq!(
        a,
        block(7, &fx, &fx.1, &st, &Value::Null),
        "fixed seed repeats"
    );

    assert_eq!(a["samples"], 8);
    assert_eq!(a["samples_succeeded"], 8);
    assert_eq!(a["input_parameters"], 2);
    let e = &a["responses"][RESP]["3600"];
    let d = &e["distribution"];
    assert_eq!(d["n"], 8);
    // x0 runs -1.5..2 in steps of 0.5, so y = 10 exp(x0) is already ascending
    assert_eq!(d["min"], 10.0 * f64::exp(-1.5));
    assert_eq!(d["max"], 10.0 * f64::exp(2.0));
    assert_eq!(d["percentiles"]["50"], 10.0); // k = ceil(8 * 0.5) = 4, x0 = 0
    assert_eq!(d["percentiles"]["2.5"], d["min"]); // k = 1
    assert_eq!(d["percentiles"]["97.5"], d["max"]); // k = ceil(7.8) = 8
    assert!(d["skewness"].as_f64().unwrap() > 0.0); // exp is right-skewed
    let counts: u64 = d["histogram"]["counts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_u64().unwrap())
        .sum();
    assert_eq!(counts, 8);
    assert_eq!(d["histogram"]["bin_edges"].as_array().unwrap().len(), 5);

    // the response is a monotone function of parameter 0: Spearman exactly 1
    let ic = &e["input_correlations"];
    assert_eq!(ic["ranked_by"], "abs_spearman");
    assert_eq!(ic["n_pairs"], 8);
    assert_eq!(ic["top"][0]["parameter"]["name"], "flux");
    assert!((ic["top"][0]["spearman"].as_f64().unwrap() - 1.0).abs() < 1e-12);
    assert!(ic["top"][0]["pearson"].as_f64().unwrap() < 1.0);
    assert_eq!(ic["top"][1]["parameter"]["name"], "composition:Fe");

    // the heat response is the exact negative: perfectly anti-correlated
    let rc = &a["response_correlation"];
    assert_eq!(rc["labels"][0], format!("{RESP}@3600"));
    assert!((rc["pearson"][0][1].as_f64().unwrap() + 1.0).abs() < 1e-12);
    assert!((rc["pearson"][0][0].as_f64().unwrap() - 1.0).abs() < 1e-12);

    // convergence is present and positive; no first-order run was available
    let c = &e["convergence"];
    assert_eq!(c["resamples"], 32);
    assert!(c["std_standard_error"].as_f64().unwrap() > 0.0);
    assert!(c["percentile_standard_error"]["95"].as_f64().unwrap() >= 0.0);
    assert!(e["first_order"].is_null());

    // a different seed moves the bootstrap but not the sample statistics
    let b = block(8, &fx, &fx.1, &st, &Value::Null);
    assert_eq!(b["responses"][RESP]["3600"]["distribution"], *d);
    assert_ne!(b["responses"][RESP]["3600"]["convergence"], *c);
}

#[test]
fn block_optional_pieces_and_failed_samples() {
    let fx = fixture();
    let mut values = fx.1.clone();
    values[2] = Value::Null; // a failed sample
    let st = opts(json!({"bootstrap_resamples": 0, "correlation_top": 1}));
    let lvn = json!({"comparisons": {RESP: {"3600": {"first_order_std": 5.0}}}});
    let a = block(1, &fx, &values, &st, &lvn);
    assert_eq!(a["samples_succeeded"], 7);
    let e = &a["responses"][RESP]["3600"];
    assert_eq!(e["distribution"]["n"], 7);
    assert!(e["distribution"].get("histogram").is_none());
    assert!(
        e.get("convergence").is_none(),
        "bootstrap 0 omits the diagnostic"
    );
    // correlations use the 7 complete pairs and honor `top`
    assert_eq!(e["input_correlations"]["n_pairs"], 7);
    assert_eq!(e["input_correlations"]["top"].as_array().unwrap().len(), 1);
    // the linear prediction sits next to the sampled std
    let fo = &e["first_order"];
    assert_eq!(fo["std"], 5.0);
    let smp = e["distribution"]["std"].as_f64().unwrap();
    assert_eq!(fo["sampled_std"].as_f64().unwrap(), smp);
    assert!((fo["sampled_over_first_order"].as_f64().unwrap() - smp / 5.0).abs() < 1e-12);
    assert!(fo["deviation_in_std_standard_errors"].is_null());

    // top 0 omits the input table entirely
    let off = opts(json!({"correlation_top": 0}));
    let b = block(1, &fx, &values, &off, &Value::Null);
    assert!(b["responses"][RESP]["3600"]
        .get("input_correlations")
        .is_none());
}

/// The fixture with only the listed samples succeeding.
fn only_samples(fx: &Fixture, keep: &[usize]) -> Vec<Value> {
    (0..fx.1.len())
        .map(|i| {
            if keep.contains(&i) {
                fx.1[i].clone()
            } else {
                Value::Null
            }
        })
        .collect()
}

#[test]
fn p140_ps_f1_single_success_has_no_std_and_no_first_order_ratio() {
    let fx = fixture();
    let values = only_samples(&fx, &[3]);
    let st = opts(json!({"bootstrap_resamples": 0}));
    let lvn = json!({"comparisons": {RESP: {"3600": {"first_order_std": 5.0}}}});
    let a = block(1, &fx, &values, &st, &lvn);
    let e = &a["responses"][RESP]["3600"];
    assert_eq!(e["distribution"]["n"], 1);
    // one value has no unbiased spread: null, not 0
    assert!(
        e["distribution"]["std"].is_null(),
        "std of one sample is {}",
        e["distribution"]["std"]
    );
    // and a spread that does not exist cannot be compared with the first-order one
    let fo = &e["first_order"];
    assert!(
        fo.is_null() || fo["sampled_over_first_order"].is_null(),
        "first_order for one sample is {fo}"
    );
}

#[test]
fn p140_ps_f10_two_successes_report_no_correlation_table_and_no_bootstrap() {
    let fx = fixture();
    let st = opts(json!({"bootstrap_resamples": 32}));
    let two = block(1, &fx, &only_samples(&fx, &[1, 4]), &st, &Value::Null);
    let e = &two["responses"][RESP]["3600"];
    assert_eq!(e["distribution"]["n"], 2);
    assert_eq!(e["convergence"]["status"], "insufficient_samples", "{e}");
    // two pairs make every non-tied parameter a perfect +-1 correlation: no table, with a reason
    let ic = &e["input_correlations"];
    let rows = ic["top"].as_array().cloned().unwrap_or_default();
    assert!(
        rows.is_empty(),
        "two pairs ranked {} parameters: {ic}",
        rows.len()
    );
    assert!(
        ic.is_null() || ic.get("status").is_some() || ic.get("reason").is_some(),
        "an empty table must say why: {ic}"
    );
    // three pairs are enough to rank (guards against over-correcting)
    let three = block(1, &fx, &only_samples(&fx, &[1, 4, 6]), &st, &Value::Null);
    let rows = three["responses"][RESP]["3600"]["input_correlations"]["top"]
        .as_array()
        .unwrap();
    assert_eq!(rows.len(), 2);
}

#[test]
fn p140_ps_f10_response_correlation_is_null_below_three_pairs() {
    let fx = fixture();
    let st = opts(json!({"bootstrap_resamples": 0}));
    let two = block(1, &fx, &only_samples(&fx, &[1, 4]), &st, &Value::Null);
    // activity and heat are exact negatives; two pairs would print -1
    let off_diagonal = &two["response_correlation"]["pearson"][0][1];
    assert!(off_diagonal.is_null(), "two-pair Pearson is {off_diagonal}");
    let three = block(1, &fx, &only_samples(&fx, &[1, 4, 6]), &st, &Value::Null);
    let value = three["response_correlation"]["pearson"][0][1]
        .as_f64()
        .unwrap();
    assert!((value + 1.0).abs() < 1e-12);
}
