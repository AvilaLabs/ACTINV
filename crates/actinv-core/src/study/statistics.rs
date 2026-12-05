//! The opt-in `sampling_statistics` block of a robustness case.

use super::document::SamplingStatistics;
use super::responses::sample_response;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// Tag mixed into the bootstrap seed so its stream never coincides with a sampling stream.
const STAT_BOOTSTRAP_TAG: u64 = 0xB007_57A9_0000_0001;

/// The opt-in `sampling_statistics` block: per-(response, time) distribution summary,
/// bootstrap convergence of the sampled std and percentiles, the first-order std when the run
/// computed it, input-output correlations, and the response-response Pearson matrix.
/// `sample_values[i]` is null for a failed sample; `sample_inputs[i]` holds that sample's
/// log-factors in the order of `labels`. Deterministic given its arguments.
#[allow(clippy::too_many_arguments)]
pub(super) fn sampling_statistics_block(
    seed: u64,
    responses: &[String],
    st: &SamplingStatistics,
    times: &BTreeMap<String, Vec<(f64, String, f64)>>,
    sample_values: &[Value],
    sample_inputs: &[Vec<f64>],
    labels: &[Value],
    local_vs_nonlinear: &Value,
) -> Value {
    use crate::sample_stats as ss;
    let n = sample_values.len();
    let pkey = |p: f64| format!("{p}");
    let pct_map = |pairs: &[(f64, f64)]| -> Value {
        Value::Object(pairs.iter().map(|&(p, v)| (pkey(p), json!(v))).collect())
    };
    let layout_ok =
        sample_inputs.len() == n && sample_inputs.iter().all(|r| r.len() == labels.len());
    let ranked = (layout_ok && st.correlation_top > 0 && !labels.is_empty()).then(|| {
        ss::RankedInputs::new(
            (0..labels.len())
                .map(|j| sample_inputs.iter().map(|r| r[j]).collect())
                .collect(),
        )
    });

    let mut series_labels: Vec<String> = Vec::new();
    let mut series: Vec<Vec<Option<f64>>> = Vec::new();
    let mut by_response = Map::new();
    let mut counter = 0u64;
    for response in responses {
        let mut per_time = Map::new();
        for (_, tkey, _) in times.get(response).map(Vec::as_slice).unwrap_or_default() {
            let y: Vec<Option<f64>> = sample_values
                .iter()
                .map(|o| sample_response(o, tkey, response).filter(|v| v.is_finite()))
                .collect();
            let vals: Vec<f64> = y.iter().flatten().copied().collect();
            counter += 1;
            let mut entry = Map::new();

            let summary = ss::summarize(&vals, &st.percentiles);
            let mut dist = Map::new();
            dist.insert("n".into(), json!(vals.len()));
            if let Some(s) = &summary {
                dist.insert("mean".into(), json!(s.mean));
                dist.insert("std".into(), json!(s.std));
                dist.insert("skewness".into(), json!(s.skewness));
                dist.insert("min".into(), json!(s.min));
                dist.insert("max".into(), json!(s.max));
                dist.insert("percentiles".into(), pct_map(&s.percentiles));
                if st.histogram_bins > 0 {
                    if let Some(h) = ss::histogram(&vals, st.histogram_bins as usize) {
                        dist.insert(
                            "histogram".into(),
                            json!({"bin_edges": h.edges, "counts": h.counts}),
                        );
                    }
                }
            }
            entry.insert("distribution".into(), Value::Object(dist));

            let sampled_std = summary.as_ref().map(|s| s.std).filter(|v| v.is_finite());
            let mut std_se = None;
            if st.bootstrap_resamples > 0 {
                let boot_seed =
                    seed ^ STAT_BOOTSTRAP_TAG ^ counter.wrapping_mul(0x9E37_79B9_7F4A_7C15);
                let conv = match ss::bootstrap_se(
                    &vals,
                    &st.percentiles,
                    st.bootstrap_resamples as usize,
                    boot_seed,
                ) {
                    Some(b) => {
                        std_se = Some(b.std_se);
                        json!({
                            "method": "nonparametric bootstrap, fixed seed",
                            "resamples": b.resamples,
                            "std_standard_error": b.std_se,
                            "std_relative_standard_error":
                                sampled_std.filter(|s| *s > 0.0).map(|s| b.std_se / s),
                            "percentile_standard_error": pct_map(&b.percentile_se),
                        })
                    }
                    None => json!({
                        "status": "insufficient_samples",
                        "n": vals.len(),
                        "minimum": ss::MIN_SAMPLES,
                    }),
                };
                entry.insert("convergence".into(), conv);
            }

            // the linear prediction, when the run computed one for this response and time
            let first_order = local_vs_nonlinear["comparisons"][response.as_str()][tkey.as_str()]
                ["first_order_std"]
                .as_f64();
            entry.insert(
                "first_order".into(),
                match (first_order, sampled_std) {
                    (Some(l), Some(smp)) => json!({
                        "std": l,
                        "sampled_std": smp,
                        "sampled_over_first_order": (l > 0.0).then(|| smp / l),
                        "deviation_in_std_standard_errors":
                            std_se.filter(|e| *e > 0.0).map(|e| (smp - l) / e),
                    }),
                    _ if local_vs_nonlinear["status"] == "not_comparable" => json!({
                        "status": "not_comparable",
                        "enabled_channels": local_vs_nonlinear["enabled_channels"],
                    }),
                    _ => Value::Null,
                },
            );

            if let Some(r) = &ranked {
                let ok: Vec<usize> = (0..n).filter(|&i| y[i].is_some()).collect();
                let table = if ok.len() < ss::MIN_SAMPLES {
                    // two pairs make every non-tied parameter a perfect +-1 correlation
                    json!({
                        "status": "insufficient_samples",
                        "n_pairs": ok.len(),
                        "minimum": ss::MIN_SAMPLES,
                    })
                } else {
                    let all = if ok.len() == n {
                        r.correlate(&vals)
                    } else {
                        r.subset(&ok).correlate(&vals)
                    };
                    let top = ss::top_correlations(&all, st.correlation_top as usize);
                    let rows: Vec<Value> = top
                        .iter()
                        .map(|c| {
                            json!({
                                "parameter": labels[c.parameter],
                                "pearson": c.pearson,
                                "spearman": c.spearman,
                            })
                        })
                        .collect();
                    json!({
                        "ranked_by": "abs_spearman",
                        "n_pairs": ok.len(),
                        "n_parameters": labels.len(),
                        "n_constant_parameters": all.iter().filter(|c| c.is_none()).count(),
                        "top": rows,
                    })
                };
                entry.insert("input_correlations".into(), table);
            }

            series_labels.push(format!("{response}@{tkey}"));
            series.push(y);
            per_time.insert(tkey.clone(), Value::Object(entry));
        }
        by_response.insert(response.clone(), Value::Object(per_time));
    }

    let matrix: Vec<Vec<Value>> = ss::pearson_matrix(&series)
        .into_iter()
        .map(|row| row.into_iter().map(|v| json!(v)).collect())
        .collect();
    json!({
        "samples": n,
        "samples_succeeded": sample_values.iter().filter(|v| !v.is_null()).count(),
        "input_parameters": labels.len(),
        "definitions": {
            "percentile": "exact order statistic (nearest rank): the smallest sample value x_(k) with k/n >= p/100, k = max(1, ceil(n*p/100)); no interpolation",
            "std": "unbiased sample standard deviation (divisor n-1), two-pass; null for a single value",
            "skewness": "moment skewness m3/m2^1.5 with population central moments (divisor n)",
            "input": "natural log of the applied multiplicative factor (flux and composition factors are the draws before composition renormalization); parameters constant over the sample are omitted",
            "pearson_spearman": "Pearson on the values and on average ranks (ties share the mean rank) over the samples where the response is defined",
        },
        "responses": by_response,
        "response_correlation": {
            "method": "Pearson over the samples where both responses are defined; null when undefined (fewer than 3 common samples, or a constant series)",
            "labels": series_labels,
            "pearson": matrix,
        },
    })
}
