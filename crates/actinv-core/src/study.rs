#![allow(non_snake_case)] // field names are the JSON wire format (boundaries_eV)
//! `actinv-study-1`: the versioned study document and its deterministic expansion
//! into an `actinv-spec-1` case population (P27).
//!
//! A study names a shared library/decay context, a cases grid
//! (materials x spectra x schedules), the responses to extract and an optional
//! predeclared comparison. `expand` produces a byte-stable case manifest;
//! `execute` runs the population through the unchanged `run` path and writes a
//! `study_record` that preserves the eligible population — executed, failed,
//! contract-gap and undefined-metric cases are counted, never dropped.
//!
//! Families beyond the qualified pair (ACT-STUDY-01, ACT-COMPARE-01) are
//! recognised fields that fail `family_not_qualified` at validation; they are
//! never silently ignored. Records on this path are `unqualified`: the study
//! layer certifies completion and accounting, not scientific qualification.
use self::canonical::{canonical_json, sha256_hex, sha256_path};
use self::comparison::evaluate_comparison;
use self::execution::{case_resumable, write_partial_record, PreparedCache};
use self::refinement::evaluate_refinement;
use self::responses::extract_per_time;
use self::robustness::{evaluate_robustness, robustness_config_sha};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

mod canonical;
mod cases;
mod comparison;
mod document;
mod execution;
mod numerics;
mod refinement;
mod responses;
mod revocations;
mod robustness;
mod sampling;
mod statistics;

pub use self::document::{
    CasesGrid, Comparison, Criterion, DecisionRule, Refinement, RobustChannels, Robustness,
    SamplingStatistics, Study, StudyMaterial, StudySchedule, StudySpectrum, TemplateRef, AXES,
    MAX_CASES, MAX_ROBUSTNESS_SAMPLES, MAX_STAT_BOOTSTRAP_RESAMPLES, MAX_STAT_CORRELATION_TOP,
    MAX_STAT_HISTOGRAM_BINS, QUALIFIED_RESPONSES, RECORD_SCHEMA, RULE_KINDS, SCALAR_RESPONSES,
    STUDY_SCHEMA,
};
pub use self::revocations::revoked_templates;
pub use self::sampling::{
    apply_factor_block, draw_factor_blocks, run_samples, sample_result_text, sample_spec_text,
    validate_channels, FactorBlock, SAMPLE_SEED_TAG,
};

/// `study build`: expand, emit `manifest.json` + `specs/<case>.json`.
/// Byte-deterministic for identical study bytes and resolver inputs.
pub fn build(
    study: &Study,
    study_path: &Path,
    outdir: &Path,
    revocations: Option<&Path>,
) -> Result<Value, String> {
    if let (Some(t), Some(rv)) = (&study.template, revocations) {
        if revoked_templates(rv)?.contains(&t.id) {
            return Err(format!(
                "template_revoked: '{}' is revoked; it cannot produce new \
                 accepted runs",
                t.id
            ));
        }
    }
    let base = study_path.parent().unwrap_or(Path::new("."));
    let specs_dir = outdir.join("specs");
    fs::create_dir_all(&specs_dir).map_err(|e| format!("create {specs_dir:?}: {e}"))?;
    let mut manifest_cases = Vec::new();
    for id in study.case_ids() {
        let spec = study.case_spec(&id, base)?;
        let spec_json = canonical_json(
            &serde_json::to_value(&spec).map_err(|e| format!("spec serialise {id}: {e}"))?,
        );
        let path = specs_dir.join(format!("{id}.json"));
        fs::write(&path, format!("{spec_json}\n")).map_err(|e| format!("write {path:?}: {e}"))?;
        manifest_cases.push(json!({
            "case_id": id,
            "spec": format!("specs/{id}.json"),
            "spec_sha256": sha256_hex(format!("{spec_json}\n").as_bytes()),
        }));
    }
    let study_bytes = fs::read(study_path).map_err(|e| format!("study read: {e}"))?;
    let manifest = json!({
        "schema": "actinv-study-manifest-1",
        "study": STUDY_SCHEMA,
        "study_id": study.study_id,
        "study_sha256": sha256_hex(&study_bytes),
        "n_cases": manifest_cases.len(),
        "cases": manifest_cases,
    });
    let text = canonical_json(&manifest);
    fs::write(outdir.join("manifest.json"), format!("{text}\n"))
        .map_err(|e| format!("write manifest: {e}"))?;
    Ok(manifest)
}

/// `study run`: build + execute each case through the unchanged `run` path,
/// then evaluate the predeclared comparison. Writes `study_record.json`.
pub fn execute(
    study: &Study,
    study_path: &Path,
    outdir: &Path,
    revocations: Option<&Path>,
) -> Result<Value, String> {
    let manifest = build(study, study_path, outdir, revocations)?;
    let base = study_path.parent().unwrap_or(Path::new("."));
    let cases_dir = outdir.join("cases");
    fs::create_dir_all(&cases_dir).map_err(|e| format!("create {cases_dir:?}: {e}"))?;

    // Resume state: a prior record is authority only where its per-case
    // digests re-verify against the artifacts on disk.
    let prior_record: Option<Value> = fs::read_to_string(outdir.join("study_record.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());
    let prior_cases: Map<String, Value> = prior_record
        .as_ref()
        .and_then(|r| r["cases"].as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|c| c["case_id"].as_str().map(|id| (id.to_string(), c.clone())))
        .collect();

    let mut prep = PreparedCache::default();
    let mut resumed_cases: Vec<String> = Vec::new();
    let record_path = outdir.join("study_record.json");
    let study_sha = manifest["study_sha256"].clone();
    let manifest_sha = sha256_path(&outdir.join("manifest.json")).ok();
    let robustness_sha = study
        .robustness
        .as_ref()
        .map(|rb| robustness_config_sha(study, rb));

    let mut per_case = Vec::new();
    let (mut n_executed, mut n_failed, mut n_gap, mut n_undef) = (0usize, 0usize, 0usize, 0usize);
    for cent in manifest["cases"].as_array().cloned().unwrap_or_default() {
        let id = cent["case_id"].as_str().unwrap_or("?").to_string();
        let cdir = cases_dir.join(&id);
        let _ = fs::create_dir_all(&cdir);
        let started = Instant::now();
        // resume: reuse a prior case record only when the recorded
        // spec/out digests re-verify against the current artifacts
        if let Some(prev) = prior_cases.get(&id) {
            if case_resumable(prev, &cent, &cdir, robustness_sha.as_deref()) {
                let mut rec = prev.clone();
                rec["evidence_kind"] = json!("resumed");
                resumed_cases.push(id.clone());
                match prev["status"].as_str() {
                    Some("executed") => {
                        n_executed += 1;
                        n_undef += prev["undefined_responses"]
                            .as_array()
                            .map(|u| u.len())
                            .unwrap_or(0);
                    }
                    Some("contract_gap") => n_gap += 1,
                    _ => n_failed += 1,
                }
                rec["wall_s"] = json!(started.elapsed().as_secs_f64());
                per_case.push(rec);
                write_partial_record(
                    &record_path,
                    study,
                    &study_sha,
                    &manifest_sha,
                    &per_case,
                    &resumed_cases,
                    prep.count,
                );
                continue;
            }
        }
        let rec = match study
            .case_spec(&id, base)
            .and_then(|spec| prep.run_prepared(&spec).map(|rr| (spec, rr)))
        {
            Ok((spec, rr)) => {
                let outv = serde_json::to_value(&rr).map_err(|e| format!("serialise {id}: {e}"))?;
                let out_path = cdir.join("out.json");
                let out_text = serde_json::to_string_pretty(&outv).unwrap_or_default();
                let _ = fs::write(&out_path, format!("{out_text}\n"));
                let (per_time, undef) = extract_per_time(&outv, &study.responses);
                n_executed += 1;
                n_undef += undef.len();
                let mut rec = json!({
                    "case_id": id,
                    "status": "executed",
                    "evidence_kind": "fresh",
                    "spec_sha256": cent["spec_sha256"],
                    "out_sha256": sha256_path(&out_path).ok(),
                    "wall_s": started.elapsed().as_secs_f64(),
                    "per_time": per_time,
                    "undefined_responses": undef,
                });
                if let Some(rf) = &study.refinement {
                    let rr2 = evaluate_refinement(rf, &spec, &outv, &cdir);
                    rec["refinement"] = rr2;
                }
                if let Some(rb) = &study.robustness {
                    rec["robustness"] =
                        evaluate_robustness(study, rb, &spec, &outv, base, &cdir, &mut prep);
                }
                rec
            }
            Err(e) => {
                let gap = e.contains("family_not_qualified")
                    || e.contains("not in the qualified")
                    || e.contains("template_revoked")
                    || e.contains("coverage")
                    || e.contains("not found");
                if gap {
                    n_gap += 1;
                } else {
                    n_failed += 1;
                }
                json!({
                    "case_id": id,
                    "status": if gap { "contract_gap" } else { "failed" },
                    "evidence_kind": "fresh",
                    "spec_sha256": cent["spec_sha256"],
                    "wall_s": started.elapsed().as_secs_f64(),
                    "error": e,
                })
            }
        };
        per_case.push(rec);
        write_partial_record(
            &record_path,
            study,
            &study_sha,
            &manifest_sha,
            &per_case,
            &resumed_cases,
            prep.count,
        );
    }

    let comparison = study
        .comparison
        .as_ref()
        .map(|c| evaluate_comparison(c, &per_case));

    let population = per_case.len();
    let verdict = if n_executed == population && n_undef == 0 {
        "complete"
    } else if n_executed > 0 {
        "incomplete"
    } else {
        "failed"
    };

    let record = json!({
        "schema": RECORD_SCHEMA,
        "study_id": study.study_id,
        "study_sha256": manifest["study_sha256"],
        "manifest_sha256": sha256_path(&outdir.join("manifest.json")).ok(),
        "tool": {
            "actinv_version": env!("CARGO_PKG_VERSION"),
            "binary_sha256": std::env::current_exe().ok()
                .and_then(|p| sha256_path(&p).ok()),
            "entry_point": "study",
        },
        "status": "complete",
        "population": {
            "declared": population,
            "executed": n_executed,
            "failed": n_failed,
            "contract_gap": n_gap,
            "undefined_response_instances": n_undef,
        },
        "cases": per_case,
        "resumed_cases": resumed_cases,
        "prepared_runs": prep.count,
        "prepare_wall_s": prep.wall_s,
        "comparison": comparison,
        "qualification": "unqualified",
        "verdict": verdict,
    });
    fs::write(
        outdir.join("study_record.json"),
        serde_json::to_string_pretty(&record).unwrap_or_default() + "\n",
    )
    .map_err(|e| format!("write study_record: {e}"))?;
    Ok(record)
}

/// The output directory a `study` invocation resolves to.
pub fn outdir_for(study_path: &Path, outdir: Option<&str>) -> PathBuf {
    outdir
        .map(PathBuf::from)
        .unwrap_or_else(|| study_path.with_extension("study-out"))
}

#[cfg(test)]
mod robustness_tests;
#[cfg(test)]
mod sampling_statistics_tests;
#[cfg(test)]
mod tests;
