//! What `execute` needs around each solve: the prepared-run cache, the resume check on a
//! prior case record, and the in-flight partial record.

use super::canonical::{canonical_json, sha256_path};
use super::document::{Study, RECORD_SCHEMA};
use crate::run::{PreparedRun, RunError, RunResult};
use crate::spec::Spec;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::time::Instant;

/// Prepared-run cache: contexts keyed by data-and-option signature,
/// with construction accounting. `ACTINV_STUDY_NO_REUSE` bypasses the
/// cache entirely (per-run prepare) for equivalence verification.
#[derive(Default)]
pub(super) struct PreparedCache {
    map: std::collections::HashMap<String, PreparedRun>,
    pub(super) count: usize,
    pub(super) wall_s: f64,
}

impl PreparedCache {
    /// The prepared run for `spec`, building and caching it on first use.
    /// The robustness driver uses this to read the per-case sampling
    /// input sets (decay constants, effective yields) without paying
    /// preparation cost per draw.
    pub(super) fn prepared(&mut self, spec: &Spec) -> Result<&PreparedRun, String> {
        let sig = prepared_signature(spec);
        if !self.map.contains_key(&sig) {
            let t0 = Instant::now();
            let p = PreparedRun::prepare(spec)?;
            self.wall_s += t0.elapsed().as_secs_f64();
            self.count += 1;
            self.map.insert(sig.clone(), p);
        }
        Ok(&self.map[&sig])
    }

    pub(super) fn run_prepared(&mut self, spec: &Spec) -> Result<RunResult, String> {
        self.run_prepared_classified(spec).map_err(String::from)
    }

    /// [`Self::run_prepared`] with the kind of a refusal kept, for the case record's status.
    pub(super) fn run_prepared_classified(&mut self, spec: &Spec) -> Result<RunResult, RunError> {
        let no_reuse = std::env::var_os("ACTINV_STUDY_NO_REUSE").is_some();
        let sig = if no_reuse {
            String::new()
        } else {
            prepared_signature(spec)
        };
        if no_reuse || !self.map.contains_key(&sig) {
            let t0 = Instant::now();
            let p = PreparedRun::prepare(spec)?;
            self.wall_s += t0.elapsed().as_secs_f64();
            self.count += 1;
            if no_reuse {
                return p.run_classified(spec, "study");
            }
            self.map.insert(sig.clone(), p);
        }
        self.map[&sig].run_classified(spec, "study")
    }
}

/// The status a case that did not run is recorded under. It follows the kind the refusal was raised
/// with and never the words of its message: a missing file whose text says "not found" is `failed`.
pub(super) fn refusal_status(error: &RunError) -> &'static str {
    if error.is_contract_gap() {
        "contract_gap"
    } else {
        "failed"
    }
}

/// Data-and-option signature of a spec for `PreparedRun` reuse: the
/// fields `ensure_compatible` verifies, plus the spectrum — the
/// collapsed activation library inside a prepared run is bound to the
/// flux vector (`validate_flux` fails closed on a different spectrum),
/// so spectrum is part of the reuse identity.
pub(super) fn prepared_signature(spec: &Spec) -> String {
    let mut signature = json!({
        "library": spec.library,
        "decay": spec.decay,
        "photon_response": spec.photon.response,
        "fission_yields": spec.fission_yields,
        "projectile": spec.projectile,
        // collapse-relevant spectrum fields only: `total` is a
        // normalization scalar that leaves the collapsed library
        // bit-identical, so flux-normalization perturbations share
        // the prepared run
        "spectrum_structure": spec.spectrum.structure,
        "spectrum_boundaries": spec.spectrum.boundaries_eV,
        "spectrum_descending": spec.spectrum.descending,
        "spectrum_flux_per_group": spec.spectrum.flux_per_group,
        "temperature_K": spec.options.temperature_K,
        "uncertainty": spec.uncertainty,
        "radiological": spec.radiological,
        "damage": spec.damage,
        "self_shielding": spec.self_shielding,
    });
    // P92: gas adds light states to the prepared chain. The key joins only when gas is on, so
    // every gas-off signature is unchanged.
    if spec.options.gas {
        signature["gas"] = json!(true);
    }
    canonical_json(&signature)
}

/// A prior case record is resumable only when every recorded artifact
/// digest re-verifies against the files on disk: spec identity, nominal
/// output, every robustness sample artifact, and the study-level
/// robustness configuration the recorded block was computed under.
pub(super) fn case_resumable(
    prev: &Value,
    cent: &Value,
    cdir: &Path,
    robustness_sha: Option<&str>,
) -> bool {
    if prev["status"].as_str() != Some("executed") {
        return false;
    }
    if prev["spec_sha256"] != cent["spec_sha256"] {
        return false;
    }
    if let Some(want) = robustness_sha {
        if prev["robustness"]["config_sha256"].as_str() != Some(want) {
            return false;
        }
    }
    let out_path = cdir.join("out.json");
    match (prev["out_sha256"].as_str(), sha256_path(&out_path).ok()) {
        (Some(a), Some(b)) if a == b => {}
        _ => return false,
    }
    if let Some(arts) = prev["robustness"]["sample_artifacts"].as_array() {
        for a in arts {
            let i = a["sample"].as_u64().unwrap_or(0);
            let sp = cdir.join(format!("rob_{i}.json"));
            match (a["spec_sha256"].as_str(), sha256_path(&sp).ok()) {
                (Some(x), Some(y)) if x == y => {}
                _ => return false,
            }
            if a.get("failed").is_none() {
                let op = cdir.join(format!("rob_{i}.out.json"));
                match (a["out_sha256"].as_str(), sha256_path(&op).ok()) {
                    (Some(x), Some(y)) if x == y => {}
                    _ => return false,
                }
            }
        }
    }
    true
}

/// Write the in-flight record after every case so an interrupted run
/// leaves a resumable, honest partial record.
pub(super) fn write_partial_record(
    path: &Path,
    study: &Study,
    study_sha: &Value,
    manifest_sha: &Option<String>,
    per_case: &[Value],
    resumed_cases: &[String],
    prepared_count: usize,
) {
    let n_exec = per_case
        .iter()
        .filter(|c| c["status"] == "executed")
        .count();
    let record = json!({
        "schema": RECORD_SCHEMA,
        "study_id": study.study_id,
        "study_sha256": study_sha,
        "manifest_sha256": manifest_sha,
        "status": "partial",
        "cases_completed": per_case.len(),
        "cases_declared": study.case_ids().len(),
        "cases_executed_so_far": n_exec,
        "resumed_cases": resumed_cases,
        "prepared_runs": prepared_count,
        "cases": per_case,
        "qualification": "unqualified",
    });
    let _ = fs::write(
        path,
        serde_json::to_string_pretty(&record).unwrap_or_default() + "\n",
    );
}
