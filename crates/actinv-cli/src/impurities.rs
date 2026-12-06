//! `actinv impurities` — impurity screening over composition ranges (P157).
//!
//! At fixed flux, coupled-mode activation is linear in the initial composition (P75b), so one solve
//! per element gives every activity, heat, clearance-index and Part 61 table sum of any composition
//! as a weighted sum, with the balance element taking up the remainder to 100 wt%. For each
//! declared endpoint and target the command reports the value with the matrix alone, at nominal and
//! at the worst case over the declared ranges, each impurity's gradient and contribution, a ranking,
//! and (with a limit) each impurity's limit alone, with the others at nominal and with the others at
//! their worst case, plus the joint scale factor.
//!
//! `dose.contact_proxy` is not linear: the material's own attenuation enters it. Its photon source
//! is linear (the weighted sum of the pure elements' grouped sources), and the proxy is evaluated at
//! the composition's attenuation by `photon::contact_proxy_of_groups`, the arithmetic a run uses. Its
//! worst case is a maximum over the corners of the range box and its limits are found by bisection.
//!
//! Every reported composition (nominal, worst-case corners, limits) is re-solved in full unless
//! `--no-verify` is given, and the result carries the predicted and solved values side by side.
//!
//! With a `sampling` block (P158) the same screen is repeated once per correlated draw of the nuclear
//! data. Every element run of one sample carries the same factors, so the response is again linear in
//! composition within the sample, and the bands in `uncertainty` are order statistics of the
//! per-sample results (see `uncertainty`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use actinv_core::clearance::{table_key, LimitsTable};
use actinv_core::photon::{
    contact_proxy_of_groups, GroupedContactProxy, NuclideGroupSource, PhotonResponse,
};
use actinv_core::spec::LibraryRef;
use actinv_core::waste::{evaluate_component, ClassConstraint, Evaluation, WasteClass, WasteType};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::optimize::sha256_hex;
use crate::{budget, waste_budget};

mod algebra;
mod classes;
mod element_runs;
mod input;
mod output;
#[cfg(test)]
mod tests;
mod uncertainty;
mod verify;

pub use self::algebra::*;
pub use self::classes::*;
pub use self::element_runs::*;
pub use self::input::*;
use self::output::*;
use self::verify::*;

/// Relative agreement required between composed and solved values.
pub const VERIFY_TOL: f64 = 1e-6;
/// Relative width of the bracket at which a bisection stops, in the impurity's weight fraction.
const BISECT_REL: f64 = 1e-9;
/// A linear slope (per wt%) at or below this fraction of the largest pure-element value is round-off.
const ROUND_OFF_REL: f64 = 1e-12;
/// The most impurities with a range (min < max) the dose proxy's corner maximum is taken over.
const MAX_DOSE_VARYING: usize = 12;
const TOP_NUCLIDES: usize = 3;
const NO_RESPONSE: &str = "no response";
const INFEASIBLE: &str = "infeasible";
const UNAVAILABLE: &str = "unavailable";

type Comp = BTreeMap<String, f64>;

// ---------------------------------------------------------------------------------------------
// The command
// ---------------------------------------------------------------------------------------------

/// Runs `actinv impurities` on the spec file at `path`, optionally writing the result to `out`; `verify` also solves directly to check the predictions.
pub fn run_impurities(path: &str, out: Option<&str>, verify: bool) -> Result<Value, String> {
    let spath = Path::new(path);
    let dir = spath
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let text = std::fs::read_to_string(spath)
        .map_err(|e| format!("cannot read impurities spec {}: {e}", spath.display()))?;
    let doc = run_impurities_doc(&text, &dir, verify)?;
    let pretty = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?;
    match out {
        Some(o) => std::fs::write(o, format!("{pretty}\n"))
            .map_err(|e| format!("cannot write {o}: {e}"))?,
        None => println!("{pretty}"),
    }
    Ok(doc)
}

/// Runs an impurities screen from the spec text `text`, resolving relative paths against `dir`; `verify` also solves directly to check the predictions.
pub fn run_impurities_doc(text: &str, dir: &Path, verify: bool) -> Result<Value, String> {
    let started = std::time::Instant::now();
    let Parsed {
        spec,
        frame,
        endpoints,
        base,
        base_text,
        base_label,
        sampling,
    } = parse_doc(text, dir)?;

    let table = if endpoints.iter().any(|e| e.kind == EndpointKind::Clearance) {
        Some(match &spec.limits {
            Some(rel) => {
                let p = dir.join(rel);
                LimitsTable::parse(
                    std::fs::read_to_string(&p)
                        .map_err(|e| format!("cannot read limits {}: {e}", p.display()))?,
                )?
            }
            None => LimitsTable::bundled()?,
        })
    } else {
        None
    };
    let limits: BTreeMap<String, f64> = table
        .as_ref()
        .map(|t| t.limits.iter().cloned().collect())
        .unwrap_or_default();

    let want_dose = endpoints
        .iter()
        .any(|e| e.kind == EndpointKind::ContactProxy);
    let outputs: Vec<&str> = if want_dose {
        vec!["ledger", "photons"]
    } else {
        vec!["ledger"]
    };

    // The factor blocks of every sample, drawn before any solve so a bad covariance or plan refuses early.
    let drawn = match &sampling {
        Some(cfg) => Some(uncertainty::draw(cfg, &frame, &base, &outputs)?),
        None => None,
    };

    // One solve per element, as a pure material.
    let elements: BTreeSet<String> = std::iter::once(frame.balance.clone())
        .chain(frame.matrix.keys().cloned())
        .chain(frame.imps.keys().cloned())
        .collect();
    let mut cache = actinv_core::run::PreparedCache::new();
    let mut runs: ElemRuns = BTreeMap::new();
    let mut solves = Vec::new();
    let mut build_up = 2.0;
    for e in &elements {
        let comp = BTreeMap::from([(e.clone(), 100.0)]);
        let title = format!("impurities element {e}");
        let run_spec = budget::element_spec_with_outputs(&base, &comp, &title, &outputs)?;
        build_up = run_spec.photon.build_up_factor;
        let (res, ms) = budget::solve_spec(&run_spec, &title, &mut cache)?;
        let mut by_step = BTreeMap::new();
        for &k in &spec.targets {
            by_step.insert(k, extract_target(&res, k, want_dose)?);
        }
        solves.push(json!({"element": e, "ms": ms, "mode": res["mode"]}));
        runs.insert(e.clone(), by_step);
    }
    let response: Option<PhotonResponse> =
        cache.prepared().and_then(|p| p.photon_response()).cloned();

    let mut warnings: Vec<String> = Vec::new();
    for ep in &endpoints {
        if let EndpointKind::Nuclide(n) = &ep.kind {
            let present = runs
                .values()
                .any(|m| m.values().any(|t| t.activity.contains_key(n)));
            if !present {
                warnings.push(format!(
                    "{}: no element run has activity in {n} at any target; the endpoint is zero",
                    ep.id
                ));
            }
        }
    }

    // Part 61 contexts: nuclide properties come from the run's decay data.
    let mut class_cx: Vec<ClassContext> = Vec::new();
    for (idx, ep) in endpoints.iter().enumerate() {
        let EndpointKind::WasteClass(target) = ep.kind else {
            continue;
        };
        let w = spec.waste.as_ref().ok_or("missing waste section")?;
        let prepared = cache.prepared().ok_or("no prepared run")?;
        let mut active: BTreeSet<String> = runs
            .values()
            .flat_map(|m| m.values().flat_map(|t| t.activity.keys().cloned()))
            .collect();
        active.insert("H3".to_owned());
        let properties = crate::waste_composition_verify::derive_properties(prepared, &active)?;
        let mut doc = json!({
            "schema": "actinv-waste-budget-1",
            "base_spec": base.clone(),
            "balance": frame.balance,
            "matrix": frame.matrix,
            "impurities": frame.nominal(),
            "targets": spec.targets,
            "rules": w.rules,
            "target_class": class_name(target),
            "mass_g": w.mass_g,
            "waste_type": w.waste_type,
            "nuclide_properties": properties,
            "external_tritium": w.external_tritium,
        });
        if let Some(v) = w.displaced_volume_cm3 {
            doc["displaced_volume_cm3"] = Value::from(v);
        }
        if let Some(v) = w.density_g_cm3 {
            doc["density_g_cm3"] = Value::from(v);
        }
        let setup = waste_budget::setup(&doc.to_string(), dir)?;
        let basis = class_basis(&setup, &runs)?;
        let external = waste_budget::external_basis(&setup)?;
        class_cx.push(ClassContext {
            endpoint: idx,
            target,
            setup,
            basis,
            external,
            doc,
        });
    }

    // Per target and endpoint.
    let mut requests: Vec<Request> = Vec::new();
    let mut targets_out = Vec::new();
    let mut scalar_by_ep: BTreeMap<String, BTreeMap<u64, ScalarResult>> = BTreeMap::new();
    let mut class_by_ep: BTreeMap<String, BTreeMap<u64, ClassSpan>> = BTreeMap::new();
    for &k in &spec.targets {
        let t_s = runs[&frame.balance][&k].t_s;
        let mut eps: Vec<Value> = Vec::new();
        for (idx, ep) in endpoints.iter().enumerate() {
            match &ep.kind {
                EndpointKind::WasteClass(_) => {
                    let cx = class_cx
                        .iter()
                        .find(|c| c.endpoint == idx)
                        .ok_or("missing class context")?;
                    let out = class_target(cx, &frame, &runs, k, &mut requests)?;
                    eps.push(out.json);
                    class_by_ep
                        .entry(ep.id.clone())
                        .or_default()
                        .insert(k, (out.nominal, out.worst, out.contributions));
                }
                EndpointKind::ContactProxy => {
                    let model = DoseModel {
                        response: response.as_ref(),
                        build_up,
                        runs: &runs,
                        step: k,
                    };
                    let f = |c: &Comp| model.value(c);
                    let res = analyse_scalar(&frame, &Evaluator::General(&f), ep.limit)?;
                    let mut top = BTreeMap::new();
                    for e in frame.imps.keys() {
                        top.insert(
                            e.clone(),
                            model.top_nuclides(&frame, e, negative_at(&res, e)),
                        );
                    }
                    let mut reasons: BTreeMap<&'static str, String> = BTreeMap::new();
                    let probes: [(&'static str, Option<Comp>); 3] = [
                        ("matrix_only", frame.comp(&BTreeMap::new()).ok()),
                        ("nominal", frame.comp(&frame.nominal()).ok()),
                        ("worst_case", frame.comp(&res.worst_weights).ok()),
                    ];
                    for (name, comp) in probes {
                        if let Some(c) = comp {
                            if let Some(r) = model.proxy(&c).unavailable_reason {
                                reasons.insert(name, r);
                            }
                        }
                    }
                    eps.push(scalar_json(&res, &frame, ep, &top, &reasons));
                    register_scalar(
                        &mut requests,
                        &frame,
                        &Evaluator::General(&f),
                        ep,
                        idx,
                        k,
                        &res,
                    )?;
                    scalar_by_ep
                        .entry(ep.id.clone())
                        .or_default()
                        .insert(k, res);
                }
                _ => {
                    let r: BTreeMap<String, f64> = runs
                        .iter()
                        .map(|(e, m)| (e.clone(), linear_value(&ep.kind, &m[&k], &limits)))
                        .collect();
                    let parts: BTreeMap<String, BTreeMap<String, f64>> = runs
                        .iter()
                        .map(|(e, m)| (e.clone(), linear_parts(&ep.kind, &m[&k], &limits)))
                        .collect();
                    let eval = Evaluator::Linear { r: &r, offset: 0.0 };
                    let res = analyse_scalar(&frame, &eval, ep.limit)?;
                    let mut top: BTreeMap<String, Option<Vec<(String, f64)>>> = BTreeMap::new();
                    for (e, range) in &frame.imps {
                        let resolved = parts.values().any(|p| !p.is_empty());
                        top.insert(
                            e.clone(),
                            resolved.then(|| {
                                top_linear(
                                    &parts,
                                    &frame.balance,
                                    e,
                                    range.nominal,
                                    negative_at(&res, e),
                                )
                            }),
                        );
                    }
                    eps.push(scalar_json(&res, &frame, ep, &top, &BTreeMap::new()));
                    register_scalar(&mut requests, &frame, &eval, ep, idx, k, &res)?;
                    scalar_by_ep
                        .entry(ep.id.clone())
                        .or_default()
                        .insert(k, res);
                }
            }
        }
        targets_out.push(json!({"step": k, "t_s": t_s, "endpoints": eps}));
    }

    // Per-impurity class limits as `waste budget` reports them, over all targets.
    let mut class_limits: BTreeMap<String, Value> = BTreeMap::new();
    for cx in &class_cx {
        let ext = waste_budget::external_basis(&cx.setup)?;
        let iv = waste_budget::intervals_from_basis(&cx.setup, &cx.basis, &ext, true)?;
        let mut per: Map<String, Value> = Map::new();
        for e in frame.imps.keys() {
            let mut entry = Map::new();
            for (name, kind, interval) in &iv.by_impurity {
                if name != e {
                    continue;
                }
                let key = if *kind == "sole" {
                    "alone"
                } else {
                    "others_at_nominal"
                };
                entry.insert(key.into(), interval_json(interval));
                register_class_limit(
                    &mut requests,
                    &frame,
                    cx,
                    &runs,
                    interval,
                    e,
                    key,
                    &spec.targets,
                )?;
            }
            per.insert(e.clone(), Value::Object(entry));
        }
        register_class_limit(
            &mut requests,
            &frame,
            cx,
            &runs,
            &iv.joint,
            "",
            "joint",
            &spec.targets,
        )?;
        class_limits.insert(
            endpoints[cx.endpoint].id.clone(),
            json!({
                "impurities": per,
                "joint_scale_factor": interval_json(&iv.joint),
                "note": "supremum values over all targets, as `actinv waste budget` reports them; an open boundary is a supremum, not an attained maximum",
            }),
        );
    }

    // Summary per endpoint.
    let mut summary = Map::new();
    for ep in &endpoints {
        if let EndpointKind::WasteClass(_) = ep.kind {
            let by_step = &class_by_ep[&ep.id];
            let worst = by_step
                .iter()
                .max_by_key(|(_, v)| class_rank(v.1))
                .map(|(k, v)| json!({"class": class_name(v.1), "step": k}));
            let nominal = by_step
                .iter()
                .max_by_key(|(_, v)| class_rank(v.0))
                .map(|(k, v)| json!({"class": class_name(v.0), "step": k}));
            let mut largest: BTreeMap<String, (f64, u64)> = BTreeMap::new();
            for (k, v) in by_step {
                for (e, c) in &v.2 {
                    let entry = largest.entry(e.clone()).or_insert((*c, *k));
                    if *c > entry.0 {
                        *entry = (*c, *k);
                    }
                }
            }
            summary.insert(
                ep.id.clone(),
                json!({
                    "worst": worst,
                    "worst_nominal": nominal,
                    "ranking": rank_largest(&largest),
                    "impurity_class_limits": class_limits.get(&ep.id),
                }),
            );
            continue;
        }
        let by_step = &scalar_by_ep[&ep.id];
        let mut largest: BTreeMap<String, (f64, u64)> = BTreeMap::new();
        for (k, r) in by_step {
            for (e, imp) in &r.impurities {
                if let Some(c) = imp.contribution_nominal {
                    let entry = largest.entry(e.clone()).or_insert((c, *k));
                    if c > entry.0 {
                        *entry = (c, *k);
                    }
                }
            }
        }
        let worst_value = by_step
            .iter()
            .filter_map(|(k, r)| r.worst.map(|v| (*k, v)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, v)| json!({"value": v, "step": k}));
        let mut entry = json!({
            "worst": worst_value,
            "ranking": rank_largest(&largest),
        });
        if ep.limit.is_some() {
            let mut tight = Map::new();
            for (kind, which) in [
                (
                    "alone",
                    (|r: &ImpurityResult| &r.alone) as fn(&ImpurityResult) -> &Option<Limit>,
                ),
                ("others_at_nominal", |r: &ImpurityResult| &r.others_nominal),
                ("others_at_worst", |r: &ImpurityResult| &r.others_worst),
            ] {
                let mut per = Map::new();
                for e in frame.imps.keys() {
                    per.insert(
                        e.clone(),
                        tightest(pick_limits(by_step, e, which).into_iter(), "wt_pct"),
                    );
                }
                tight.insert(kind.to_owned(), Value::Object(per));
            }
            entry["tightest_limit"] = Value::Object(tight);
            let joint: Vec<(u64, &Limit)> = by_step
                .iter()
                .filter_map(|(k, r)| r.joint.as_ref().map(|l| (*k, l)))
                .collect();
            entry["joint_k"] = tightest(joint.into_iter(), "value");
        }
        summary.insert(ep.id.clone(), entry);
    }

    let mut verification = if verify {
        verify_requests(
            &requests,
            &endpoints,
            &base,
            &outputs,
            &spec.targets,
            &limits,
            &class_cx,
            &mut cache,
        )?
    } else {
        json!({"skipped": true, "verified": false})
    };

    // Nuclear-data bands: the screen repeated per sample, on a prepared cache of its own.
    let mut uncertainty_block: Option<Value> = None;
    if let (Some(cfg), Some(drawn)) = (&sampling, &drawn) {
        let u = uncertainty::run(&uncertainty::Inputs {
            cfg,
            drawn,
            screen: uncertainty::ScreenInputs {
                frame: &frame,
                endpoints: &endpoints,
                targets: &spec.targets,
                limits: &limits,
                response: response.as_ref(),
                build_up,
                class_cx: &class_cx,
            },
            base: &base,
            outputs: &outputs,
            dir,
            want_dose,
            verify,
            prepared: cache.prepared(),
        })?;
        for t in &mut targets_out {
            let step = t["step"].as_u64().unwrap_or(0);
            if let Some(eps) = t["endpoints"].as_array_mut() {
                for (idx, e) in eps.iter_mut().enumerate() {
                    if let Some(band) = u.bands.get(&(step, idx)) {
                        e["uncertainty"] = band.clone();
                    }
                }
            }
        }
        if let Some(v) = u.verification {
            let pass = v["verified"] == true;
            verification["uncertainty"] = v;
            if verification["skipped"] != true {
                verification["verified"] = Value::from(verification["verified"] == true && pass);
            }
        }
        uncertainty_block = Some(u.summary);
    }

    let ranges: BTreeMap<String, Value> = frame
        .imps
        .iter()
        .map(|(e, r)| {
            let range = json!({"nominal": r.nominal, "min": r.min, "max": r.max});
            (e.clone(), range)
        })
        .collect();
    let endpoint_ids: Vec<String> = endpoints.iter().map(|e| e.id.clone()).collect();
    let mut result = json!({
        "schema": "actinv-impurities-result-1",
        "impurities_sha256": sha256_hex(text.as_bytes()),
        "base_spec": base_label,
        "base_spec_sha256": sha256_hex(base_text.as_bytes()),
        "solver": {"mode": "coupled", "prune": "reach", "outputs": outputs},
        "balance": frame.balance,
        "matrix": frame.matrix,
        "impurities": ranges,
        "endpoints": endpoint_ids,
        "element_solves": solves,
        "targets": targets_out,
        "summary": summary,
        "verification": verification,
        "elapsed_ms": started.elapsed().as_millis() as u64,
    });
    if let Some(u) = uncertainty_block {
        result["uncertainty"] = u;
    }
    if let Some(t) = &table {
        result["clearance_limits"] = json!({"source": t.source, "sha256": t.sha256});
    }
    if !warnings.is_empty() {
        result["warnings"] = json!(warnings);
    }
    Ok(result)
}
