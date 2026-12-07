//! ACT-ROBUST-01 evaluation of one case: the nominal and perturbed solves, per-response
//! sample statistics and coverage accounting.

use super::canonical::{file_sha256, sha256_hex};
use super::document::{RobustChannels, Robustness, Study};
use super::execution::PreparedCache;
use super::responses::{extract_per_time, first_order_std, response_times, sample_response};
use super::sampling::{
    build_sampling_plan, sample_result_text, sample_spec_text, DrawCounts, SAMPLE_SEED_TAG,
};
use super::statistics::sampling_statistics_block;
use crate::spec::Spec;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Digest of the study-level configuration a case record is derived
/// from: recorded per case so a rerun only resumes a case whose
/// recorded block was computed under the same sampling contract.
/// Nominal spec digests cannot see `samples`, `seed`, `channels`,
/// the comparison flag, or the study-level `responses` list that
/// `per_time`/`undefined_responses` are extracted with — without this
/// digest a config change would silently reuse stale sample
/// statistics.
pub(super) fn robustness_config_sha(study: &Study, rb: &Robustness) -> String {
    let mut config = json!({
        "samples": rb.samples,
        "seed": rb.seed,
        "channels": rb.channels,
        "covariance": rb.covariance,
        "responses": rb.responses,
        "resource_limit_runs": rb.resource_limit_runs,
        "first_order_comparison": rb.first_order_comparison,
        "study_responses": study.responses,
    });
    // opt-in tables enter the digest only when declared, so every existing
    // configuration keeps its digest
    if let Some(statistics) = &rb.statistics {
        config["statistics"] = json!(statistics);
    }
    sha256_hex(serde_json::to_vec(&config).unwrap_or_default().as_slice())
}

/// Evaluate ACT-ROBUST-01 for one case: nominal + `samples` perturbed
/// solves, per-response sample statistics and coverage accounting.
pub(super) fn evaluate_robustness(
    study: &Study,
    rb: &Robustness,
    spec: &Spec,
    nominal_out: &Value,
    base: &Path,
    cdir: &Path,
    prep: &mut PreparedCache,
) -> Value {
    match evaluate_robustness_inner(study, rb, spec, nominal_out, base, cdir, prep) {
        Ok(v) => v,
        Err(e) => json!({"status": "gap", "error": e}),
    }
}

fn evaluate_robustness_inner(
    study: &Study,
    rb: &Robustness,
    spec: &Spec,
    nominal_out: &Value,
    base: &Path,
    cdir: &Path,
    prep: &mut PreparedCache,
) -> Result<Value, String> {
    let plan = build_sampling_plan(
        &rb.channels,
        rb.covariance.as_ref(),
        spec,
        base,
        prep,
        rb.seed,
        rb.statistics.is_some(),
    )?;

    let n = rb
        .resource_limit_runs
        .map(|m| m.min(rb.samples))
        .unwrap_or(rb.samples);
    let truncated = n < rb.samples;

    let nominal_vals = response_times(nominal_out, &rb.responses);
    let mut samples_out: Vec<Value> = Vec::new();
    let mut sample_values: Vec<Value> = vec![Value::Null; n as usize];
    let mut sample_inputs: Vec<Vec<f64>> = vec![Vec::new(); n as usize];
    let mut n_failed = 0usize;
    let mut counts = DrawCounts::default();
    let mut n_applied_rows = 0usize;
    let mut n_reused_samples = 0usize;
    let mut sample_digests = Vec::new();

    // Sample-granular progress: one NDJSON line per finished sample is the
    // stream-safe resume record (P43). On a resumed run the last line per
    // index wins; a line is reused only when the re-drawn sample spec hash
    // and every on-disk artifact digest it records re-verify.
    let progress_path = cdir.join("rob_samples.ndjson");
    let mut progress: BTreeMap<usize, Value> = BTreeMap::new();
    if let Ok(text) = fs::read_to_string(&progress_path) {
        for line in text.lines() {
            if let Ok(v) = serde_json::from_str::<Value>(line) {
                if let Some(i) = v["sample"].as_u64() {
                    progress.insert(i as usize, v);
                }
            }
        }
    }

    let mut draw_samples = |channels: &RobustChannels,
                            prefix: &str,
                            seed_tag: u64,
                            keep_outs: bool,
                            outs: &mut Vec<Value>,
                            aligned: Option<&mut Vec<Value>>,
                            inputs: Option<&mut Vec<Vec<f64>>>|
     -> usize {
        let mut aligned = aligned;
        let mut inputs = inputs;
        let mut failed = 0usize;
        for i in 0..n {
            let mut sspec = spec.clone();
            let sample_seed = plan.sample_seed(seed_tag, i);
            let (flux_factor, n_rows, ln_factors) =
                plan.draw(sample_seed, channels, &mut sspec, &mut counts);
            n_applied_rows = n_applied_rows.max(n_rows);
            if let Some(iv) = inputs.as_deref_mut() {
                iv[i as usize] = ln_factors;
            }
            let spath = cdir.join(format!("{prefix}{i}.json"));
            let stext = sample_spec_text(&sspec);
            let spec_sha = format!("{:x}", Sha256::digest(stext.as_bytes()));
            // resume check: a recorded line is reused only when the
            // re-drawn spec hash and the on-disk artifacts re-verify
            if keep_outs {
                if let Some(line) = progress.get(&(i as usize)) {
                    let spec_ok = line["spec_sha256"].as_str() == Some(spec_sha.as_str())
                        && file_sha256(&spath).ok().as_deref() == Some(spec_sha.as_str());
                    match (spec_ok, line["status"].as_str()) {
                        (true, Some("executed")) => {
                            let opath = cdir.join(format!("{prefix}{i}.out.json"));
                            let out_ok = line["out_sha256"].as_str().is_some_and(|want| {
                                file_sha256(&opath).ok().as_deref() == Some(want)
                            });
                            if out_ok {
                                n_reused_samples += 1;
                                sample_digests.push(json!({
                                    "sample": i,
                                    "spec_sha256": spec_sha,
                                    "out_sha256": line["out_sha256"],
                                    "flux_factor": line["flux_factor"],
                                    "resumed": true,
                                }));
                                let vals = line["responses"].clone();
                                outs.push(vals.clone());
                                if let Some(av) = aligned.as_deref_mut() {
                                    av[i as usize] = vals;
                                }
                                continue;
                            }
                        }
                        (true, Some("failed")) => {
                            n_reused_samples += 1;
                            failed += 1;
                            n_failed += 1;
                            sample_digests.push(json!({
                                "sample": i,
                                "spec_sha256": spec_sha,
                                "failed": line["failed"],
                                "resumed": true,
                            }));
                            continue;
                        }
                        _ => {}
                    }
                }
            }
            let _ = fs::write(&spath, &stext);
            match prep.run_prepared(&sspec) {
                Ok(rr) => {
                    let ov = serde_json::to_value(&rr).unwrap_or_default();
                    let opath = cdir.join(format!("{prefix}{i}.out.json"));
                    let _ = fs::write(&opath, sample_result_text(&ov));
                    if keep_outs {
                        let out_sha = file_sha256(&opath).ok();
                        sample_digests.push(json!({
                            "sample": i,
                            "spec_sha256": spec_sha,
                            "out_sha256": out_sha,
                            "flux_factor": flux_factor,
                        }));
                        // Keep only the declared per-time responses; the full
                        // output is on disk, so memory does not grow with it.
                        let vals = Value::Object(extract_per_time(&ov, &rb.responses).0);
                        let line = json!({
                            "sample": i,
                            "status": "executed",
                            "spec_sha256": spec_sha,
                            "out_sha256": out_sha,
                            "flux_factor": flux_factor,
                            "responses": vals,
                        });
                        let _ = fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(&progress_path)
                            .and_then(|mut f| {
                                use std::io::Write;
                                writeln!(f, "{line}")
                            });
                        outs.push(vals.clone());
                        if let Some(av) = aligned.as_deref_mut() {
                            av[i as usize] = vals;
                        }
                    } else {
                        outs.push(Value::Object(extract_per_time(&ov, &rb.responses).0));
                    }
                }
                Err(e) => {
                    failed += 1;
                    n_failed += 1;
                    if keep_outs {
                        sample_digests.push(json!({
                            "sample": i,
                            "spec_sha256": spec_sha,
                            "failed": e,
                        }));
                        let line = json!({
                            "sample": i,
                            "status": "failed",
                            "spec_sha256": spec_sha,
                            "failed": e,
                        });
                        let _ = fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(&progress_path)
                            .and_then(|mut f| {
                                use std::io::Write;
                                writeln!(f, "{line}")
                            });
                    }
                }
            }
        }
        failed
    };
    draw_samples(
        &rb.channels,
        "rob_",
        SAMPLE_SEED_TAG,
        true,
        &mut samples_out,
        Some(&mut sample_values),
        Some(&mut sample_inputs),
    );

    // per-response statistics across samples
    let mut response_stats = serde_json::Map::new();
    for response in &rb.responses {
        for (_, tkey, nominal_v) in &nominal_vals[response] {
            let vals: Vec<f64> = samples_out
                .iter()
                .filter_map(|o| sample_response(o, tkey, response))
                .collect();
            let m = vals.len();
            let (mean, std) = if m > 0 {
                let mean = vals.iter().sum::<f64>() / m as f64;
                // one value has no unbiased spread: NaN (serialized null), not 0
                let var = if m >= 2 {
                    vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (m - 1) as f64
                } else {
                    f64::NAN
                };
                (mean, var.sqrt())
            } else {
                (f64::NAN, f64::NAN)
            };
            let half = 1.96 * std / (m.max(1) as f64).sqrt();
            let stat = json!({
                "nominal": nominal_v,
                "n_samples": m,
                "mean": mean,
                "std": std,
                "ci95_half_width": half,
                "sampling_error_std": std / (m.max(1) as f64).sqrt(),
            });
            let entry = response_stats
                .entry(response.clone())
                .or_insert_with(|| json!({}));
            if let Value::Object(map) = entry {
                map.insert(tkey.clone(), stat);
            }
        }
    }

    // --- channel attribution ----------------------------------------
    // Each enabled channel is sampled alone with the same count and a
    // stream-tagged seed; variance fractions and the unexplained
    // interaction remainder are reported per (response, time).
    let mut attribution = Map::new();
    {
        let isolations: Vec<(&str, RobustChannels)> = [
            (
                "cross_section_mf33",
                RobustChannels {
                    cross_section_mf33: rb.channels.cross_section_mf33,
                    ..Default::default()
                },
            ),
            (
                "flux",
                RobustChannels {
                    flux_rel_std: rb.channels.flux_rel_std,
                    ..Default::default()
                },
            ),
            (
                "composition",
                RobustChannels {
                    composition_rel_std: rb.channels.composition_rel_std.clone(),
                    ..Default::default()
                },
            ),
            (
                "decay_constants",
                RobustChannels {
                    decay_constants: rb.channels.decay_constants,
                    ..Default::default()
                },
            ),
            (
                "fission_yields",
                RobustChannels {
                    fission_yields: rb.channels.fission_yields,
                    ..Default::default()
                },
            ),
        ]
        .into_iter()
        .filter(|(_, c)| {
            c.cross_section_mf33
                || c.flux_rel_std > 0.0
                || !c.composition_rel_std.is_empty()
                || c.decay_constants
                || c.fission_yields
        })
        .collect();
        let mut channel_var: Map<String, Value> = Map::new();
        for (tag, chan) in &isolations {
            let mut outs = Vec::new();
            draw_samples(
                chan,
                &format!("attr_{tag}_"),
                match *tag {
                    "cross_section_mf33" => 0xA5A5_0000_0000_0001,
                    "flux" => 0xA5A5_0000_0000_0002,
                    "composition" => 0xA5A5_0000_0000_0003,
                    "decay_constants" => 0xA5A5_0000_0000_0004,
                    _ => 0xA5A5_0000_0000_0005,
                },
                false,
                &mut outs,
                None,
                None,
            );
            let mut vars = Map::new();
            for response in &rb.responses {
                let mut per_time = Map::new();
                for (_, tkey, _) in &nominal_vals[response] {
                    let vals: Vec<f64> = outs
                        .iter()
                        .filter_map(|o| sample_response(o, tkey, response))
                        .collect();
                    let m = vals.len();
                    // Fewer than two successful isolated draws leave the
                    // channel variance undetermined: null, never zero.
                    let var = (m > 1).then(|| {
                        let mean = vals.iter().sum::<f64>() / m as f64;
                        vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (m - 1) as f64
                    });
                    per_time.insert(tkey.clone(), json!(var));
                }
                vars.insert(response.clone(), Value::Object(per_time));
            }
            channel_var.insert(tag.to_string(), Value::Object(vars));
        }
        for response in &rb.responses {
            let mut per_time = Map::new();
            for (_, tkey, _) in &nominal_vals[response] {
                let total = response_stats
                    .get(response)
                    .and_then(|m| m.get(tkey))
                    .and_then(|v| v.get("std"))
                    .and_then(Value::as_f64)
                    .map(|x| x.powi(2));
                let mut parts = Map::new();
                let mut sum = 0.0;
                let mut undetermined = false;
                for (tag, _) in &isolations {
                    let v = channel_var
                        .get(*tag)
                        .and_then(|m| m.get(response))
                        .and_then(|m| m.get(tkey))
                        .and_then(Value::as_f64);
                    match v {
                        Some(v) => sum += v,
                        None => undetermined = true,
                    }
                    parts.insert(tag.to_string(), json!(v));
                }
                per_time.insert(
                    tkey.clone(),
                    json!({
                        "total_variance": total,
                        "channel_variances": parts,
                        // An undetermined channel makes the remainder unknown too.
                        "unexplained_remainder":
                            total.filter(|_| !undetermined).map(|t| t - sum),
                    }),
                );
            }
            attribution.insert(response.clone(), Value::Object(per_time));
        }
    }

    // --- pathway view -------------------------------------------------
    // For each declared response and cooling time: the dominant
    // contributing nuclides and their first production legs, plus the
    // run-level pathway-closure remainder. No pathway is fabricated;
    // only what the nominal run attributed is shown.
    let mut pathway_view = Map::new();
    {
        let steps = nominal_out["steps"].as_array().cloned().unwrap_or_default();
        let irr_end = steps
            .iter()
            .filter(|st| st["flux"].as_f64().unwrap_or(0.0) > 0.0)
            .filter_map(|st| st["t_s"].as_f64())
            .next_back()
            .unwrap_or(0.0);
        let closure = nominal_out["pathway_closure"].as_f64();
        for response in &rb.responses {
            let mut per_time = Map::new();
            for (time_s, tkey, _) in &nominal_vals[response] {
                let step = steps.iter().find(|st| {
                    (st["t_s"].as_f64().unwrap_or(f64::NAN) - irr_end - time_s).abs()
                        < 1e-6 * time_s.abs().max(1.0)
                });
                if let Some(st) = step {
                    let mut top: Vec<(&String, f64)> = st["activity_Bq_per_g"]
                        .as_object()
                        .map(|m| {
                            m.iter()
                                .map(|(k, v)| (k, v.as_f64().unwrap_or(0.0)))
                                .collect()
                        })
                        .unwrap_or_default();
                    top.sort_by(|a, b| b.1.total_cmp(&a.1));
                    let legs: Vec<Value> = top
                        .iter()
                        .take(3)
                        .filter(|(_n, a)| *a > 0.0)
                        .map(|(n, a)| {
                            let legs = nominal_out["pathways"]
                                .as_array()
                                .and_then(|p| p.iter().find_map(|e| e.get(*n)))
                                .cloned()
                                .unwrap_or(Value::Null);
                            json!({
                                "nuclide": n,
                                "activity_share": a,
                                "production_legs": legs,
                            })
                        })
                        .collect();
                    per_time.insert(
                        tkey.clone(),
                        json!({
                            "dominant_nuclides": legs,
                            "pathway_closure_unattributed": closure,
                        }),
                    );
                }
            }
            pathway_view.insert(response.clone(), Value::Object(per_time));
        }
    }

    // --- local-vs-nonlinear applicability check ---------------------
    // First-order MF=33 propagation on the nominal spec, compared with
    // the sampled std. For decay heat the `heat.total` selector gives an
    // exact first-order band; for total activity the per-nuclide bands
    // are combined by root-sum-square, which neglects cross-nuclide
    // covariance — that is recorded, not hidden.
    let mut local_vs_nonlinear: Value = Value::Null;
    if !rb.first_order_comparison {
        local_vs_nonlinear = json!({
            "status": "not_evaluated",
            "reason": "robustness.first_order_comparison is false",
        });
    }
    // The first-order propagation carries the MF=33 channel only, so it is comparable with the sampled
    // spread only when that is the sole channel sampled.
    let enabled_channels = rb.channels.enabled_names();
    let xs_only = enabled_channels == ["cross_section_mf33"];
    if rb.first_order_comparison && rb.channels.cross_section_mf33 && !xs_only {
        local_vs_nonlinear = json!({
            "status": "not_comparable",
            "reason": "the first-order propagation carries cross_section_mf33 only, but the sampled spread includes the other enabled channels; compare with channel_attribution.cross_section_mf33 instead",
            "enabled_channels": enabled_channels,
        });
    }
    if xs_only && !truncated && rb.first_order_comparison {
        if let Some(cov_ref) = &rb.covariance {
            let mut uspec = spec.clone();
            uspec.options.rate_scale = None;
            uspec.uncertainty = Some(crate::spec::UncertaintyOptions {
                covariance: Some(crate::spec::HashedFileRef {
                    path: cov_ref.path.clone(),
                    sha256: cov_ref.sha256.clone().unwrap_or_default(),
                }),
                responses: vec![
                    "activity:*".to_owned(),
                    "activity.total".to_owned(),
                    "heat.total".to_owned(),
                ],
                channels: vec!["cross_section_mf33".to_owned()],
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
                // The comparison consumes only response stds — a covered
                // contraction — so uncovered tangents never enter; on wide
                // fission chains this drops the tangent solve ~150x.
                // ACTINV_DENSE_COMPARISON_TANGENTS forces the dense build —
                // the mechanics gate uses it to demonstrate std equality.
                restrict_tangents_to_covered: std::env::var_os("ACTINV_DENSE_COMPARISON_TANGENTS")
                    .is_none(),
            });
            match prep.run_prepared(&uspec) {
                Ok(urr) => {
                    let uv = serde_json::to_value(&urr).unwrap_or_default();
                    let mut comparisons = Map::new();
                    for response in &rb.responses {
                        let mut per_time = Map::new();
                        for (time_s, tkey, _) in &nominal_vals[response] {
                            let lfo = first_order_std(&uv, response, *time_s);
                            let sampled = response_stats
                                .get(response)
                                .and_then(|m| m.get(tkey))
                                .and_then(|v| v.get("std"))
                                .and_then(Value::as_f64);
                            if let (Some(l), Some(smp)) = (lfo, sampled) {
                                per_time.insert(
                                    tkey.clone(),
                                    json!({
                                        "first_order_std": l,
                                        "sampled_std": smp,
                                        "sampled_over_first_order":
                                            if l > 0.0 { smp / l } else {
                                                f64::NAN
                                            },
                                    }),
                                );
                            }
                        }
                        comparisons.insert(response.clone(), Value::Object(per_time));
                    }
                    let mut lvn = Map::new();
                    lvn.insert(
                        "method".into(),
                        "first-order local propagation (P11) vs nonlinear sample spread".into(),
                    );
                    lvn.insert("comparisons".into(), Value::Object(comparisons));
                    // restricted tangent runs declare their working set —
                    // the mechanics gate verifies the count collapsed to
                    // the covered row set while stds stayed identical.
                    if let Some(n) = uv
                        .pointer("/ledger/uncertainty/tangents_integrated")
                        .cloned()
                    {
                        lvn.insert("tangents_integrated".into(), n);
                    }
                    if let Some(n) = uv.pointer("/ledger/uncertainty/active_parameters").cloned() {
                        lvn.insert("active_parameters".into(), n);
                    }
                    lvn.insert(
                        "total_activity_approximation".into(),
                        "activity.total propagated directly through the full covariance (s^T Σ s); no root-sum-square combination"
                            .into(),
                    );
                    local_vs_nonlinear = Value::Object(lvn);
                }
                Err(e) => {
                    local_vs_nonlinear = json!({
                        "status": "failed",
                        "error": e,
                    });
                }
            }
        }
    }

    // --- opt-in Monte Carlo output tables -----------------------------
    let sampling_statistics: Option<Value> = rb.statistics.as_ref().map(|st| {
        // parameter identities in the layout `draw` logged the factors in
        let mut labels: Vec<Value> = Vec::new();
        if rb.channels.flux_rel_std > 0.0 {
            labels.push(json!({"channel": "flux", "name": "flux"}));
        }
        for element in rb.channels.composition_rel_std.keys() {
            labels.push(json!({
                "channel": "composition",
                "name": format!("composition:{element}"),
                "element": element,
            }));
        }
        for ((_, _, rel), name) in plan.decay_inputs.iter().zip(&plan.decay_names) {
            if *rel > 0.0 {
                labels.push(json!({
                    "channel": "decay_constants",
                    "name": format!("decay:{name}"),
                    "nuclide": name,
                }));
            }
        }
        for ((_, _, rel), name) in plan.yield_inputs.iter().zip(&plan.yield_names) {
            if *rel > 0.0 {
                labels.push(json!({
                    "channel": "fission_yields",
                    "name": format!("yield:{name}"),
                    "edge": name,
                }));
            }
        }
        if let Some(ctx) = plan
            .cov_ctx
            .as_ref()
            .filter(|_| plan.xs_correlated() && rb.channels.cross_section_mf33)
        {
            for (i2, label) in ctx.labels.iter().enumerate() {
                if ctx.sigma0[i2] > 0.0 {
                    labels.push(label.clone());
                }
            }
        }
        sampling_statistics_block(
            rb.seed,
            &rb.responses,
            st,
            &nominal_vals,
            &sample_values,
            &sample_inputs,
            &labels,
            &local_vs_nonlinear,
        )
    });

    let (covered_rows, uncovered_rows) = plan
        .cov_ctx
        .as_ref()
        .map(|c| (c.rows.len(), c.uncovered.clone()))
        .unwrap_or_default();
    let xs_correlated = plan.xs_correlated();
    let mut record = json!({
        "local_vs_nonlinear": local_vs_nonlinear,
        "channel_attribution": attribution,
        "pathway_view": pathway_view,
        "status": "executed",
        "samples": n,
        "samples_declared": rb.samples,
        "seed": rb.seed,
        "truncated_by_resource_limit": truncated,
        "n_failed_samples": n_failed,
        "n_reused_samples": n_reused_samples,
        "config_sha256": robustness_config_sha(study, rb),
        "channels": {
            "cross_section_mf33": {
                "enabled": rb.channels.cross_section_mf33,
                "correlated": xs_correlated,
                "sampling": "correlated lognormal multiplicative factors with log covariance ln(1 + relative covariance), its correlation structure repaired in correlation space so every evaluated variance is kept",
                "negative_eigenvalue_mass_clipped_relative": if plan.xs_clipped.is_nan() {
                    Value::Null
                } else {
                    json!(plan.xs_clipped)
                },
                "independence_assumption": if xs_correlated {
                    Value::Null
                } else {
                    json!("collapsed covariance not samplable (nonfinite or absent)")
                },
                "covered_rows": covered_rows,
                "n_applied_rows": n_applied_rows,
                "uncovered_rows": uncovered_rows,
                "n_clamped_nonpositive_draws": counts.xs,
            },
            "flux_rel_std": rb.channels.flux_rel_std,
            "composition_rel_std": rb.channels.composition_rel_std,
            "n_composition_clamps": counts.composition,
            "decay_constants": {
                "enabled": rb.channels.decay_constants,
                "sampling": "per-nuclide mean-preserving lognormal factors; relative sigma = declared d_half_life/half_life",
                "n_active": plan.decay_inputs.len(),
                "covered": plan.decay_partition(true),
                "uncovered": plan.decay_partition(false),
                "n_clamped_nonpositive_draws": counts.decay,
            },
            "fission_yields": {
                "enabled": rb.channels.fission_yields,
                "sampling": "per-(parent,product) mean-preserving lognormal factors on effective independent yields; relative sigma = declared sigma_yield/yield",
                "n_active": plan.yield_inputs.len(),
                "covered": plan.yield_partition(true),
                "uncovered": plan.yield_partition(false),
                "n_clamped_nonpositive_draws": counts.yields,
            },
        },
        "responses": response_stats,
        // index-aligned per-sample response maps for paired rule
        // evaluation: entry i is null when sample i failed
        "sample_values": sample_values,
        "sample_artifacts": sample_digests,
        "semantics": "sample spread is a sensitivity over the declared input distributions — not a domain bound or an evaluation comparison; sampling error, covered uncertainty, missing covariance and failures are reported separately",
    });
    if let Some(block) = sampling_statistics {
        record["sampling_statistics"] = block;
    }
    Ok(record)
}
