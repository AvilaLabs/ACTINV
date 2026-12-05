//! Verification bookkeeping and the full re-solve of every reported composition.

use super::*;

/// The class and the four raw table sums of an evaluation.
#[derive(Clone, Debug)]
pub(super) struct ClassSnapshot {
    pub(super) class: WasteClass,
    pub(super) raw: [f64; 4],
}

pub(super) fn snapshot(ev: &Evaluation) -> Result<ClassSnapshot, String> {
    Ok(ClassSnapshot {
        class: ev.class,
        raw: raw_sums(ev)?,
    })
}

#[derive(Clone, Debug)]
pub(super) enum Expected {
    Scalar {
        predicted: Option<f64>,
        limit: Option<f64>,
    },
    Class(ClassSnapshot),
    /// A class limit: the normalized sum of one constraint at the limit composition, which is 1.
    Boundary {
        target: WasteClass,
        table: u8,
        column: Option<u8>,
        predicted: f64,
    },
}

#[derive(Clone, Debug)]
pub(super) struct Request {
    pub(super) id: String,
    pub(super) comp: Comp,
    pub(super) endpoint: usize,
    pub(super) step: u64,
    pub(super) role: String,
    pub(super) expected: Expected,
}

pub(super) fn comp_key(comp: &Comp) -> String {
    comp.iter()
        .map(|(e, w)| format!("{e}:{:016x}", w.to_bits()))
        .collect::<Vec<_>>()
        .join(",")
}

pub(super) fn rel_dev(predicted: f64, solved: f64) -> f64 {
    let scale = predicted.abs().max(solved.abs());
    if scale == 0.0 {
        0.0
    } else {
        (solved - predicted).abs() / scale
    }
}

pub(super) fn rank_largest(largest: &BTreeMap<String, (f64, u64)>) -> Vec<Value> {
    let mut v: Vec<(&String, &(f64, u64))> = largest.iter().collect();
    v.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0).then(a.0.cmp(b.0)));
    v.into_iter()
        .map(|(e, (c, k))| json!({"impurity": e, "largest_contribution": c, "step": k}))
        .collect()
}

/// Queue the full-solve checks of a scalar endpoint: nominal, the worst-case corner, and every
/// limit that exists.
pub(super) fn register_scalar(
    requests: &mut Vec<Request>,
    frame: &Frame,
    eval: &Evaluator,
    ep: &Endpoint,
    endpoint: usize,
    step: u64,
    res: &ScalarResult,
) -> Result<(), String> {
    let nominal_w = frame.nominal();
    let mut push = |id: String, comp: Comp, role: String, limit: Option<f64>| {
        let predicted = eval.value(&comp);
        requests.push(Request {
            id,
            comp,
            endpoint,
            step,
            role,
            expected: Expected::Scalar { predicted, limit },
        });
    };
    push(
        "nominal".into(),
        frame.comp(&nominal_w)?,
        "nominal".into(),
        None,
    );
    push(
        format!("worst@{}", ep.id),
        frame.comp(&res.worst_weights)?,
        "worst_case".into(),
        None,
    );
    let Some(l) = ep.limit else {
        return Ok(());
    };
    for (e, r) in &res.impurities {
        let mut ctx_nominal = nominal_w.clone();
        ctx_nominal.remove(e);
        let mut ctx_worst = res.worst_weights.clone();
        ctx_worst.remove(e);
        let contexts: [(&str, &Option<Limit>, BTreeMap<String, f64>); 3] = [
            ("alone", &r.alone, BTreeMap::new()),
            ("others_at_nominal", &r.others_nominal, ctx_nominal),
            ("others_at_worst_case", &r.others_worst, ctx_worst),
        ];
        for (name, limit, ctx) in contexts {
            if let Some(Limit { value: Some(x), .. }) = limit {
                push(
                    format!("limit_{e}_{name}@{}", ep.id),
                    frame.comp(&with_weight(&ctx, e, *x))?,
                    format!("limit_{e}_{name}"),
                    Some(l),
                );
            }
        }
    }
    if let Some(Limit { value: Some(k), .. }) = &res.joint {
        let scaled: BTreeMap<String, f64> =
            nominal_w.iter().map(|(e, w)| (e.clone(), k * w)).collect();
        push(
            format!("joint_k@{}", ep.id),
            frame.comp(&scaled)?,
            "joint_k".into(),
            Some(l),
        );
    }
    Ok(())
}

/// Queue the check that a class limit's composition sits on its binding constraint.
#[allow(clippy::too_many_arguments)]
pub(super) fn register_class_limit(
    requests: &mut Vec<Request>,
    frame: &Frame,
    cx: &ClassContext,
    runs: &ElemRuns,
    interval: &waste_budget::Interval,
    element: &str,
    kind: &str,
    targets: &[u64],
) -> Result<(), String> {
    let (Some(key), true) = (interval.upper.binding, interval.feasible) else {
        return Ok(());
    };
    if interval.status != "limit" || interval.no_response || !targets.contains(&key.step) {
        return Ok(());
    }
    let x = interval.upper.value;
    let nominal = frame.nominal();
    let imp: BTreeMap<String, f64> = match kind {
        "alone" => BTreeMap::from([(element.to_string(), x)]),
        "joint" => nominal.iter().map(|(e, w)| (e.clone(), x * w)).collect(),
        _ => with_weight(&nominal, element, x),
    };
    let Ok(comp) = frame.comp(&imp) else {
        return Ok(());
    };
    let ev = eval_composition(&cx.setup, runs, key.step, &comp)?;
    let predicted = constraint(&ev, cx.target, key.table, key.column)?.normalized_sum;
    requests.push(Request {
        id: format!("class_limit_{kind}_{element}@{}", key.step),
        comp,
        endpoint: cx.endpoint,
        step: key.step,
        role: format!("class_limit_{kind}_{element}"),
        expected: Expected::Boundary {
            target: cx.target,
            table: key.table,
            column: key.column,
            predicted,
        },
    });
    Ok(())
}

/// Re-solve every distinct composition in full and compare each queued prediction.
#[allow(clippy::too_many_arguments)]
pub(super) fn verify_requests(
    requests: &[Request],
    endpoints: &[Endpoint],
    base: &Value,
    outputs: &[&str],
    targets: &[u64],
    limits: &BTreeMap<String, f64>,
    class_cx: &[ClassContext],
    cache: &mut actinv_core::run::PreparedCache,
) -> Result<Value, String> {
    let mut order: Vec<String> = Vec::new();
    let mut groups: BTreeMap<String, Vec<&Request>> = BTreeMap::new();
    for r in requests {
        let key = comp_key(&r.comp);
        if !groups.contains_key(&key) {
            order.push(key.clone());
        }
        groups.entry(key).or_default().push(r);
    }
    let want_photons = outputs.contains(&"photons");
    let mut points = Vec::new();
    let mut worst: f64 = 0.0;
    let mut all_pass = true;
    for key in &order {
        let group = &groups[key];
        let first = group[0];
        let title = format!("impurities verify {}", first.id);
        let spec = budget::element_spec_with_outputs(base, &first.comp, &title, outputs)?;
        let (res, ms) = budget::solve_spec(&spec, &title, cache)?;
        let mut solved: BTreeMap<u64, ElemTarget> = BTreeMap::new();
        for &k in targets {
            solved.insert(k, extract_target(&res, k, want_photons)?);
        }
        let prepared = cache.prepared().ok_or("no prepared run")?;
        let mut checks = Vec::new();
        let mut point_dev: f64 = 0.0;
        let mut point_pass = true;
        for r in group {
            let ep = &endpoints[r.endpoint];
            let t = &solved[&r.step];
            let (entry, dev, pass) = match &r.expected {
                Expected::Scalar { predicted, limit } => {
                    let s = if ep.kind == EndpointKind::ContactProxy {
                        t.photon.as_ref().and_then(|p| p.contact_proxy)
                    } else {
                        Some(linear_value(&ep.kind, t, limits))
                    };
                    let mut dev = match (predicted, s) {
                        (Some(p), Some(s)) => rel_dev(*p, s),
                        (None, None) => 0.0,
                        _ => 1.0,
                    };
                    if let (Some(l), Some(s)) = (limit, s) {
                        dev = dev.max(rel_dev(*l, s));
                    }
                    (
                        json!({
                            "endpoint": ep.id, "step": r.step, "role": r.role,
                            "predicted": opt_num(*predicted), "solved": opt_num(s),
                            "limit": opt_num(*limit), "rel_dev": dev, "pass": dev <= VERIFY_TOL,
                        }),
                        dev,
                        dev <= VERIFY_TOL,
                    )
                }
                Expected::Class(p) => {
                    let cx = class_cx
                        .iter()
                        .find(|c| c.endpoint == r.endpoint)
                        .ok_or("missing class context")?;
                    let sv = snapshot(&eval_solved(&cx.setup, t, r.step, prepared)?)?;
                    let dev = p
                        .raw
                        .iter()
                        .zip(&sv.raw)
                        .map(|(a, b)| rel_dev(*a, *b))
                        .fold(0.0, f64::max);
                    let pass = dev <= VERIFY_TOL && p.class == sv.class;
                    (
                        json!({
                            "endpoint": ep.id, "step": r.step, "role": r.role,
                            "predicted_class": class_name(p.class), "solved_class": class_name(sv.class),
                            "predicted_table_sums": p.raw, "solved_table_sums": sv.raw,
                            "rel_dev": dev, "pass": pass,
                        }),
                        dev,
                        pass,
                    )
                }
                Expected::Boundary {
                    target,
                    table,
                    column,
                    predicted,
                } => {
                    let cx = class_cx
                        .iter()
                        .find(|c| c.endpoint == r.endpoint)
                        .ok_or("missing class context")?;
                    let ev = eval_solved(&cx.setup, t, r.step, prepared)?;
                    let s = constraint(&ev, *target, *table, *column)?.normalized_sum;
                    let dev = rel_dev(*predicted, s).max((s - 1.0).abs());
                    (
                        json!({
                            "endpoint": ep.id, "step": r.step, "role": r.role,
                            "table": table, "column": column,
                            "predicted_normalized_sum": predicted, "solved_normalized_sum": s,
                            "rel_dev": dev, "pass": dev <= VERIFY_TOL,
                        }),
                        dev,
                        dev <= VERIFY_TOL,
                    )
                }
            };
            point_dev = point_dev.max(dev);
            point_pass &= pass;
            checks.push(entry);
        }
        worst = worst.max(point_dev);
        all_pass &= point_pass;
        points.push(json!({
            "id": first.id,
            "composition_wt_pct": first.comp,
            "checks": checks,
            "max_rel_dev": point_dev,
            "pass": point_pass,
            "ms": ms,
        }));
    }
    Ok(json!({
        "tolerance_rel": VERIFY_TOL,
        "points": points,
        "max_rel_dev": worst,
        "verified": all_pass && worst <= VERIFY_TOL,
    }))
}
