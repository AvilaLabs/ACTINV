//! `actinv optimize` — chance-constrained activation design optimization (P49).
//!
//! A bounded, seeded, derivative-free search over a declared design box. Every
//! candidate is a generated `actinv-spec-1` document solved through the
//! identical `run::run` path; objectives and constraints are evaluated on
//! nominal values or propagated-band edges. Every attempted evaluation is
//! recorded in an append-only ledger before the next one begins.

use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

mod candidate;
mod response;
mod search;
mod spec;
#[cfg(test)]
mod tests;

use self::candidate::evaluate_candidate;
use self::response::*;
pub(crate) use self::response::{response_edge, select_step};
pub use self::search::*;
pub use self::spec::*;

// ---------------------------------------------------------------------------
// Driver
// ---------------------------------------------------------------------------

/// The outcome of an optimize run: evaluation count, best feasible index, infeasibility flag, wall time and output directory.
pub struct OptimizeSummary {
    pub n_evals: usize,
    pub best_feasible: Option<usize>,
    pub infeasible: bool,
    pub wall_s: f64,
    pub out_dir: PathBuf,
}

/// Resume cache: param digest -> ledger id, reconstructed outcome, spec sha.
type ResumeCache = std::collections::HashMap<String, (usize, EvalOutcome, Option<String>)>;

/// A fresh (non-resume) search must not append to an earlier search's
/// ledger or overwrite its `candidates/eval_NNNN.json`.
fn refuse_nonempty_outdir(out_dir: &Path) -> Result<(), String> {
    let has_candidates = std::fs::read_dir(out_dir.join("candidates"))
        .map(|mut d| d.next().is_some())
        .unwrap_or(false);
    if out_dir.join("optimize_ledger.jsonl").exists() || has_candidates {
        return Err(format!(
            "{} already holds an optimize ledger or candidates; pass --resume to continue that search or choose an empty folder",
            out_dir.display()
        ));
    }
    Ok(())
}

/// SHA-256 over the canonical (key-sorted) optspec and base spec documents.
fn run_identity_sha(opt_doc: &Value, base_doc: &Value) -> String {
    let mut s = serde_json::to_string(opt_doc).unwrap_or_default();
    s.push('\n');
    s.push_str(&serde_json::to_string(base_doc).unwrap_or_default());
    sha256_hex(s.as_bytes())
}

/// Rebuild the resume cache from ledger text. Refuses a ledger written
/// under a different optspec/base spec (or without that identity). Only
/// rows that actually executed are cached: failure rows are re-evaluated.
/// Returns the cache and the next free eval id (failure rows included).
fn parse_resume_ledger(
    text: &str,
    opt: &OptimizeSpec,
    run_hash: &str,
) -> Result<(ResumeCache, usize), String> {
    let mut resumed = ResumeCache::default();
    let mut next_id = 0usize;
    for line in text.lines() {
        let Ok(row) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(d) = row["param_digest"].as_str() else {
            continue;
        };
        if row["run_sha256"].as_str() != Some(run_hash) {
            return Err(
                "ledger was written under a different optspec or base spec (or predates run identity); refusing --resume — choose an empty OUTDIR"
                    .into(),
            );
        }
        let eval_id = row["eval_id"].as_u64().unwrap_or(0) as usize;
        next_id = next_id.max(eval_id + 1);
        let executed = row["status"]
            .as_str()
            .is_some_and(|s| s.starts_with("executed"));
        if !executed || row["objective"].as_f64().is_none() {
            continue;
        }
        let out = EvalOutcome {
            objective: row["objective"].as_f64(),
            violations: row["violations"]
                .as_array()
                .map(|a| a.iter().map(|v| v.as_f64()).collect())
                .unwrap_or_default(),
            objective_values: row["objectives"]
                .as_object()
                .map(|m| {
                    opt.objectives
                        .iter()
                        .map(|o| m.get(&objective_name(o)).and_then(Value::as_f64))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
            status: "resumed".into(),
        };
        resumed.insert(
            d.to_owned(),
            (eval_id, out, row["spec_sha256"].as_str().map(str::to_owned)),
        );
    }
    Ok((resumed, next_id))
}

/// Runs `actinv optimize` on the spec at `optspec_path`, writing under `out_arg` and continuing a previous search when `resume` is set.
pub fn run_optimize(
    optspec_path: &str,
    out_arg: Option<&str>,
    resume: bool,
) -> Result<OptimizeSummary, String> {
    let started = std::time::Instant::now();
    let opt_path = Path::new(optspec_path);
    let opt = load_optimize_spec(opt_path)?;
    let opt_dir = opt_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let base_path = opt_dir.join(&opt.base_spec);
    let base_text = std::fs::read_to_string(&base_path)
        .map_err(|e| format!("cannot read base spec {}: {e}", base_path.display()))?;
    let base_doc: Value =
        serde_json::from_str(&base_text).map_err(|e| format!("cannot parse base spec: {e}"))?;

    let out_dir = out_arg
        .map(PathBuf::from)
        .unwrap_or_else(|| opt_dir.join("optimize_out"));
    if !resume {
        refuse_nonempty_outdir(&out_dir)?;
    }
    // Identity of this search: the canonical optspec and base spec. A resumed
    // ledger written under a different pair would replay foreign results.
    let run_hash = {
        let opt_text = std::fs::read_to_string(opt_path)
            .map_err(|e| format!("cannot read {}: {e}", opt_path.display()))?;
        let opt_doc: Value =
            serde_json::from_str(&opt_text).map_err(|e| format!("cannot parse optspec: {e}"))?;
        run_identity_sha(&opt_doc, &base_doc)
    };
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("cannot create {}: {e}", out_dir.display()))?;
    let cand_dir = out_dir.join("candidates");
    std::fs::create_dir_all(&cand_dir)
        .map_err(|e| format!("cannot create {}: {e}", cand_dir.display()))?;
    let ledger_path = out_dir.join("optimize_ledger.jsonl");
    let result_path = out_dir.join("optimize_result.json");

    let bounds: Vec<[f64; 2]> = opt.design_axes.iter().map(|a| a.bounds()).collect();
    let minimize = opt.objective.direction == "min";

    // P74: certified surrogate tier — loaded once, axis identity verified
    // positionally against design_axes before any candidate may use it.
    let surrogate = match &opt.optimizer.surrogate {
        Some(path) => {
            let p = opt_dir.join(path);
            let s = crate::surrogate::Surrogate::load_file(p.to_str().unwrap_or_default())
                .map_err(|e| format!("optimizer.surrogate {path}: {e}"))?;
            let expected: Vec<String> = opt
                .design_axes
                .iter()
                .map(crate::surrogate::axis_name)
                .collect();
            if s.axis_names != expected {
                return Err(format!(
                    "optimizer.surrogate axes {:?} do not match design_axes {:?}",
                    s.axis_names, expected
                ));
            }
            Some(s)
        }
        None => None,
    };

    // Resume cache: param digest -> reconstructed outcome + its ledger id.
    let mut resumed: ResumeCache = Default::default();
    let mut ledger_next_id = 0usize;
    if resume && ledger_path.exists() {
        let text = std::fs::read_to_string(&ledger_path)
            .map_err(|e| format!("cannot read ledger: {e}"))?;
        (resumed, ledger_next_id) = parse_resume_ledger(&text, &opt, &run_hash)?;
    }

    struct Row {
        eval_id: usize,
        x: Vec<f64>,
        out: EvalOutcome,
        spec_sha: Option<String>,
        constraint_detail: BTreeMap<String, Value>,
    }
    let mut rows: Vec<Row> = Vec::new();
    let mut next_id = ledger_next_id;
    let mut eval_err: Option<String> = None;

    // The engine drives point selection; each point is evaluated through the
    // identical run::run path and ledgered before the next begins.
    let mut ledger_file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&ledger_path)
        .map_err(|e| format!("cannot open ledger: {e}"))?;
    {
        let ledger = &mut ledger_file;
        let run_hash_ref = &run_hash;
        let resumed = &resumed;
        let cand_dir = &cand_dir;
        let opt_ref = &opt;
        let base_ref = &base_doc;
        let rows_ref = &mut rows;
        let next_id_ref = &mut next_id;
        let err_ref = &mut eval_err;
        let mut cache = actinv_core::run::PreparedCache::new();
        let cache_ref = &mut cache;
        // Copyable reference so the move closure leaves `surrogate`
        // owned for winner re-verification below.
        let sur_ref = surrogate.as_ref();
        run_search(&bounds, &opt.optimizer, minimize, move |x| {
            // A failed write already doomed the run: stop paying for solves
            // (the search is bounded, so the remaining calls are cheap).
            if err_ref.is_some() {
                return EvalOutcome {
                    status: "aborted: write failure".into(),
                    ..Default::default()
                };
            }
            let digest = param_digest(x);
            if let Some((id, out, sha)) = resumed.get(&digest) {
                rows_ref.push(Row {
                    eval_id: *id,
                    x: x.to_vec(),
                    out: out.clone(),
                    spec_sha: sha.clone(),
                    constraint_detail: BTreeMap::new(),
                });
                return out.clone();
            }
            let t0 = std::time::Instant::now();
            let (outcome, canon, detail) =
                evaluate_candidate(base_ref, opt_ref, x, cache_ref, sur_ref);
            let row_detail = detail.clone();
            let wall = t0.elapsed().as_secs_f64();
            let spec_sha = canon.as_deref().map(|c| sha256_hex(c.as_bytes()));
            let eval_id = *next_id_ref;
            *next_id_ref += 1;
            let row = serde_json::json!({
                "eval_id": eval_id,
                "x": x,
                "param_digest": digest,
                "run_sha256": run_hash_ref,
                "spec_sha256": spec_sha,
                "status": outcome.status,
                "objective": outcome.objective,
                "objectives": opt_ref
                    .objectives
                    .iter()
                    .map(objective_name)
                    .zip(outcome.objective_values.iter().copied())
                    .collect::<BTreeMap<String, Option<f64>>>(),
                "violations": outcome.violations,
                "feasible": outcome.feasible(),
                "violation_sum": outcome.violation_sum(),
                "constraints": detail,
                "wall_s": wall,
            });
            if let Err(e) = writeln!(ledger, "{}", serde_json::to_string(&row).unwrap())
                .and_then(|_| ledger.flush())
            {
                *err_ref = Some(format!("ledger write: {e}"));
                return outcome;
            }
            if let Some(c) = &canon {
                let p = cand_dir.join(format!("eval_{eval_id:04}.json"));
                if let Err(e) = std::fs::write(&p, c) {
                    *err_ref = Some(format!("cannot write {}: {e}", p.display()));
                    return outcome;
                }
            }
            rows_ref.push(Row {
                eval_id,
                x: x.to_vec(),
                out: outcome.clone(),
                spec_sha,
                constraint_detail: row_detail,
            });
            outcome
        });
    }
    if let Some(e) = eval_err {
        return Err(e);
    }

    // rank
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|&a, &b| {
        let oa = &rows[a].out;
        let ob = &rows[b].out;
        if better(oa, ob, minimize) {
            std::cmp::Ordering::Less
        } else if better(ob, oa, minimize) {
            std::cmp::Ordering::Greater
        } else {
            rows[a].eval_id.cmp(&rows[b].eval_id)
        }
    });
    let best_idx = order.iter().copied().find(|&i| rows[i].out.feasible());
    let infeasible = best_idx.is_none();

    // winner re-verification: fresh in-process run of the winning spec
    let mut verify = serde_json::json!({"performed": false});
    let mut best_block = Value::Null;
    if let Some(bi) = best_idx {
        let row = &rows[bi];
        let cand_path = cand_dir.join(format!("eval_{:04}.json", row.eval_id));
        let canon = row
            .spec_sha
            .is_some()
            .then(|| std::fs::read_to_string(&cand_path).ok())
            .flatten();
        if let Some(c) = canon {
            // A prescreened row was ledgered on the *screened* solve, a
            // surrogate row on the certified band — the re-execution must
            // reproduce the tier that produced the row, not the full solve.
            let prescreened = row
                .constraint_detail
                .get("prescreen")
                .and_then(|p| p["tier"].as_str())
                == Some("screened");
            let surrogate_tier = row
                .constraint_detail
                .get("surrogate")
                .and_then(|p| p["tier"].as_str())
                == Some("surrogate");
            enum ReRun {
                Solve(Box<actinv_core::run::RunResult>),
                Surrogate(Vec<crate::surrogate::SurrogateResponseEval>),
            }
            let re = if surrogate_tier {
                let Some(sur) = surrogate.as_ref() else {
                    return Err("surrogate-tier winner but no artifact loaded".into());
                };
                ReRun::Surrogate(
                    sur.eval(&row.x)
                        .ok_or("surrogate-tier winner left the domain")?,
                )
            } else if prescreened {
                let doc: Value = serde_json::from_str(&c)
                    .map_err(|e| format!("cannot parse winner candidate spec: {e}"))?;
                let bmin = prescreen_bmin(&doc, &opt);
                let sdoc = screened_doc(&doc, bmin)
                    .ok_or("cannot inject screen options into winner spec")?;
                let scanon = serde_json::to_string(&sdoc)
                    .map_err(|e| format!("winner spec serialize: {e}"))?;
                let sspec =
                    actinv_core::spec::Spec::from_json(&crate::resolve_catalog_json(&scanon)?)?;
                ReRun::Solve(Box::new(actinv_core::run::run(&sspec, "optimize-verify")?))
            } else {
                let re_spec =
                    actinv_core::spec::Spec::from_json(&crate::resolve_catalog_json(&c)?)?;
                ReRun::Solve(Box::new(actinv_core::run::run(
                    &re_spec,
                    "optimize-verify",
                )?))
            };
            let re_certified = match &re {
                ReRun::Solve(r) => r.screen.as_ref().and_then(|s| s["certified"].as_object()),
                ReRun::Surrogate(_) => None,
            };
            let re_obj = match &re {
                ReRun::Surrogate(evals) => surrogate_edge(
                    evals,
                    opt.objective.time_s,
                    &opt.objective.response,
                    minimize,
                ),
                ReRun::Solve(r) if prescreened => re_certified.and_then(|cm| {
                    certified_edge_at(
                        &r.steps,
                        cm,
                        opt.objective.time_s,
                        &opt.objective.response,
                        minimize,
                    )
                }),
                ReRun::Solve(r) => {
                    select_step(&r.steps, opt.objective.time_s)
                        .ok()
                        .and_then(|st| {
                            response_edge(st, &opt.objective.response, opt.objective.edge)
                                .ok()
                                .flatten()
                        })
                }
            };
            let identical = re_obj == row.out.objective;
            // Re-execute the winner's banded constraint edges too — the
            // certification stands on the re-run, not only the ledgered
            // numbers.
            let mut constraint_checks = Vec::new();
            let mut constraints_identical = true;
            let has_detail = row
                .constraint_detail
                .keys()
                .any(|k| k.starts_with("constraint."));
            for c in opt.constraints.iter().filter(|c| c.kind == "response") {
                let name = format!("constraint.{}", c.name);
                let re_edge = match &re {
                    ReRun::Surrogate(evals) => surrogate_edge(
                        evals,
                        c.time_s,
                        c.response.as_deref().unwrap(),
                        c.sense == "le",
                    ),
                    ReRun::Solve(r) if prescreened => re_certified.and_then(|cm| {
                        certified_edge_at(
                            &r.steps,
                            cm,
                            c.time_s,
                            c.response.as_deref().unwrap(),
                            c.sense == "le",
                        )
                    }),
                    ReRun::Solve(r) => select_step(&r.steps, c.time_s).ok().and_then(|st| {
                        response_edge(st, c.response.as_deref().unwrap(), c.edge)
                            .ok()
                            .flatten()
                    }),
                };
                let ledgered = row
                    .constraint_detail
                    .get(&name)
                    .and_then(|d| {
                        d.get(if prescreened || surrogate_tier {
                            "certified_edge"
                        } else {
                            "edge"
                        })
                    })
                    .and_then(Value::as_f64);
                // Resumed rows carry no detail: the fresh re-run is the
                // certification edge on its own — skip the comparison.
                let same = if has_detail {
                    match (re_edge, ledgered) {
                        (Some(a), Some(b)) => a == b,
                        (None, None) => true,
                        _ => false,
                    }
                } else {
                    re_edge.is_some()
                };
                constraints_identical &= same;
                constraint_checks.push(serde_json::json!({
                    "name": c.name,
                    "edge_rule": format!("{:?}", c.edge).to_lowercase(),
                    "re_executed_edge": re_edge,
                    "ledgered_edge": ledgered,
                    "bit_identical": same,
                }));
            }
            verify = serde_json::json!({
                "performed": true,
                "re_executed_objective": re_obj,
                "ledgered_objective": row.out.objective,
                "bit_identical": identical,
                "constraint_edges": constraint_checks,
                "constraint_edges_bit_identical": constraints_identical
                    && !constraint_checks.is_empty(),
            });
            if !identical || !constraints_identical {
                return Err("winner re-execution diverged from the ledgered value".into());
            }
        } else {
            return Err("best candidate has no recorded spec — cannot verify".into());
        }
        best_block = serde_json::json!({
            "eval_id": row.eval_id,
            "x": row.x,
            "objective": row.out.objective,
            "spec_sha256": row.spec_sha,
            "spec_file": format!("candidates/eval_{:04}.json", row.eval_id),
        });
    }

    // ---- P56 certification: the formal statement that the winner satisfies
    // every response constraint at its declared band edge, plus the count of
    // candidates a nominal-only search would have over-certified.
    let banded: Vec<&Constraint> = opt
        .constraints
        .iter()
        .filter(|c| c.kind == "response" && c.edge != Edge::Nominal)
        .collect();
    let n_response = opt
        .constraints
        .iter()
        .filter(|c| c.kind == "response")
        .count();
    // Re-read the append-only ledger: covers resumed rows too.
    let mut nominal_overcertify = 0usize;
    if !banded.is_empty() {
        if let Ok(text) = std::fs::read_to_string(&ledger_path) {
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                let Ok(row) = serde_json::from_str::<Value>(line) else {
                    continue;
                };
                let violations = row["violations"].as_array();
                let detail = &row["constraints"];
                let mut nominal_ok = true;
                let mut banded_fail = false;
                let mut has_all = true;
                for (i, c) in opt.constraints.iter().enumerate() {
                    let v = violations.and_then(|vs| vs.get(i)).and_then(Value::as_f64);
                    if c.kind == "axis" {
                        if v.is_some_and(|x| x > 0.0) {
                            nominal_ok = false;
                        }
                        continue;
                    }
                    let entry = detail.get(format!("constraint.{}", c.name));
                    if c.edge == Edge::Nominal {
                        if v.is_none_or(|x| x > 0.0) {
                            nominal_ok = false;
                        }
                        continue;
                    }
                    let Some(entry) = entry else {
                        has_all = false;
                        break;
                    };
                    let nviol = entry["nominal_violation"].as_f64();
                    match nviol {
                        Some(x) if x <= 0.0 => {}
                        _ => nominal_ok = false,
                    }
                    if v.is_some_and(|x| x > 0.0) {
                        banded_fail = true;
                    }
                }
                if has_all && nominal_ok && banded_fail {
                    nominal_overcertify += 1;
                }
            }
        }
    }
    let (confidence, covariance_id) = base_doc
        .get("uncertainty")
        .map(|u| {
            (
                u.get("confidence_level").cloned().unwrap_or(Value::Null),
                u.get("covariance")
                    .map(|c| {
                        serde_json::json!({
                            "path": c.get("path"),
                            "sha256": c.get("sha256"),
                        })
                    })
                    .unwrap_or(Value::Null),
            )
        })
        .unwrap_or((Value::Null, Value::Null));
    let winner_constraints: Vec<Value> = best_idx
        .map(|bi| {
            opt.constraints
                .iter()
                .filter(|c| c.kind == "response")
                .map(|c| {
                    let entry = rows[bi]
                        .constraint_detail
                        .get(&format!("constraint.{}", c.name))
                        .cloned()
                        .unwrap_or(Value::Null);
                    // P73: a prescreened row's `edge` slot names the
                    // screen-certified bound; the certified edge is the
                    // recorded f64 — a strictly stronger statement than
                    // the declared edge (bound-widened).
                    let edge_v = entry
                        .get("edge")
                        .and_then(Value::as_f64)
                        .or_else(|| entry.get("certified_edge").and_then(Value::as_f64));
                    let margin = edge_v.map(|e| {
                        if c.sense == "le" {
                            (c.limit - e) / c.limit.abs().max(TINY)
                        } else {
                            (e - c.limit) / c.limit.abs().max(TINY)
                        }
                    });
                    serde_json::json!({
                        "name": c.name,
                        "edge_rule": format!("{:?}", c.edge).to_lowercase(),
                        "edge_value": edge_v,
                        "nominal_edge": entry.get("nominal_edge"),
                        "limit": c.limit,
                        "sense": c.sense,
                        "margin_fraction": margin,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let certification = if let Some(bi) = best_idx {
        let k = winner_constraints
            .iter()
            .filter(|c| c["margin_fraction"].as_f64().is_some_and(|m| m >= 0.0))
            .count();
        let prescreened_winner = rows[bi]
            .constraint_detail
            .get("prescreen")
            .and_then(|p| p["tier"].as_str())
            == Some("screened");
        let surrogate_winner = rows[bi]
            .constraint_detail
            .get("surrogate")
            .and_then(|p| p["tier"].as_str())
            == Some("surrogate");
        serde_json::json!({
            "statement": format!(
                "eval {} satisfies {}/{} response constraints at {} ({} at {}) under the base spec's covariance set",
                rows[bi].eval_id, k, n_response,
                if surrogate_winner {
                    "their surrogate-certified edges (y +/- eps_cert)"
                } else if prescreened_winner {
                    "their screen-certified bound-widened edges"
                } else {
                    "their declared band edges"
                },
                banded.iter().map(|c| format!("{:?}", c.edge).to_lowercase())
                    .collect::<Vec<_>>().join("/"),
                confidence),
            "confidence_level": confidence,
            "covariance": covariance_id,
            "winner": {
                "eval_id": rows[bi].eval_id,
                "objective": {
                    "value": rows[bi].out.objective,
                    "edge": format!("{:?}", opt.objective.edge).to_lowercase(),
                    "response": opt.objective.response,
                },
                "constraints": winner_constraints,
            },
            "nominal_would_overcertify": nominal_overcertify,
        })
    } else {
        serde_json::json!({
            "statement": "no candidate is feasible under the declared band \
                          edges — the design box contains no certifiable design",
            "confidence_level": confidence,
            "covariance": covariance_id,
            "winner": null,
            "nominal_would_overcertify": nominal_overcertify,
        })
    };

    // ---- P67 Pareto frontier: the nondominated subset of evals that are
    // certified under the declared constraint edges (violation_sum ≤ 0)
    // and have every listed objective computable.
    let pareto_block = if opt.objectives.len() >= 2 {
        let eligible: Vec<usize> = (0..rows.len())
            .filter(|&i| {
                rows[i].out.violation_sum() <= 0.0
                    && rows[i].out.objective_values.iter().all(Option::is_some)
            })
            .collect();
        let dominates = |a: usize, b: usize| -> bool {
            let mut strict = false;
            for (j, o) in opt.objectives.iter().enumerate() {
                let av = rows[a].out.objective_values[j].unwrap();
                let bv = rows[b].out.objective_values[j].unwrap();
                let (better, worse) = if o.direction == "min" {
                    (av < bv, av > bv)
                } else {
                    (av > bv, av < bv)
                };
                if worse {
                    return false;
                }
                strict |= better;
            }
            strict
        };
        let front: Vec<usize> = eligible
            .iter()
            .copied()
            .filter(|&a| !eligible.iter().any(|&b| b != a && dominates(b, a)))
            .collect();
        Some(serde_json::json!({
            "objectives": opt.objectives.iter().map(|o| serde_json::json!({
                "name": objective_name(o),
                "response": o.response,
                "time_s": o.time_s,
                "edge": format!("{:?}", o.edge).to_lowercase(),
                "direction": o.direction,
            })).collect::<Vec<_>>(),
            "n_evals": rows.len(),
            "n_certified": eligible.len(),
            "n_front": front.len(),
            "front": front.iter().map(|&i| serde_json::json!({
                "eval_id": rows[i].eval_id,
                "x": rows[i].x,
                "param_digest": param_digest(&rows[i].x),
                "objectives": opt.objectives.iter()
                    .map(objective_name)
                    .zip(rows[i].out.objective_values.iter().copied())
                    .collect::<BTreeMap<String, Option<f64>>>(),
                "violation_sum": rows[i].out.violation_sum(),
                "certified": true,
            })).collect::<Vec<_>>(),
        }))
    } else {
        None
    };

    let opt_text = std::fs::read_to_string(opt_path).unwrap_or_default();
    let mut result = serde_json::json!({
        "schema": "actinv-optimize-result-1",
        "optspec_sha256": sha256_hex(opt_text.as_bytes()),
        "base_spec": opt.base_spec,
        "optimizer": {
            "algorithm": opt.optimizer.algorithm,
            "seed": opt.optimizer.seed,
            "init_points": opt.optimizer.init_points,
            "refine_points": opt.optimizer.refine_points,
        },
        "objective": {
            "response": opt.objective.response,
            "time_s": opt.objective.time_s,
            "edge": format!("{:?}", opt.objective.edge).to_lowercase(),
            "direction": opt.objective.direction,
        },
        "constraints": opt.constraints.iter().map(|c| serde_json::json!({
            "name": c.name, "kind": c.kind, "response": c.response,
            "time_s": c.time_s, "axis": c.axis,
            "edge": format!("{:?}", c.edge).to_lowercase(),
            "sense": c.sense, "limit": c.limit,
        })).collect::<Vec<_>>(),
        "n_evals": rows.len(),
        "resumed_hits": resumed.len(),
        "resumed": resume && !resumed.is_empty(),
        "infeasible": infeasible,
        "certification": certification,
        "best_feasible": best_block,
        "ranked": order.iter().map(|&i| serde_json::json!({
            "eval_id": rows[i].eval_id,
            "x": rows[i].x,
            "objective": rows[i].out.objective,
            "feasible": rows[i].out.feasible(),
            "violation_sum": rows[i].out.violation_sum(),
            "status": rows[i].out.status,
        })).collect::<Vec<_>>(),
        "winner_verification": verify,
        "wall_s": started.elapsed().as_secs_f64(),
    });
    if let Some(p) = pareto_block {
        result
            .as_object_mut()
            .expect("result object")
            .insert("pareto".into(), p);
    }
    std::fs::write(&result_path, serde_json::to_string_pretty(&result).unwrap())
        .map_err(|e| format!("cannot write result: {e}"))?;

    Ok(OptimizeSummary {
        n_evals: rows.len(),
        best_feasible: best_idx,
        infeasible,
        wall_s: started.elapsed().as_secs_f64(),
        out_dir,
    })
}
