//! JSON assembly helpers for the screening document.

use super::*;

pub(super) fn opt_num(x: Option<f64>) -> Value {
    x.map(Value::from).unwrap_or(Value::Null)
}

/// A limit as JSON: its value under `key` (`wt_pct`, or `k` for the joint factor), its status, and why.
pub(super) fn limit_json(l: &Limit, key: &str) -> Value {
    let mut m = Map::new();
    m.insert(key.to_string(), opt_num(l.value));
    m.insert("status".into(), Value::from(l.status));
    if let Some(d) = &l.detail {
        m.insert("detail".into(), Value::from(d.as_str()));
    }
    Value::Object(m)
}

pub(super) fn top_json(top: &Option<Vec<(String, f64)>>) -> Value {
    match top {
        Some(list) => Value::Array(list.iter().map(|(n, x)| json!([n, x])).collect()),
        None => Value::Null,
    }
}

pub(super) fn scalar_json(
    res: &ScalarResult,
    frame: &Frame,
    ep: &Endpoint,
    top: &BTreeMap<String, Option<Vec<(String, f64)>>>,
    reasons: &BTreeMap<&'static str, String>,
) -> Value {
    let mut imps = Map::new();
    for (e, r) in &res.impurities {
        let range = frame.imps[e];
        let mut entry = json!({
            "nominal_wt_pct": range.nominal,
            "min_wt_pct": range.min,
            "max_wt_pct": range.max,
            "gradient_per_wt_pct": opt_num(r.gradient),
            "contribution_nominal": opt_num(r.contribution_nominal),
            "contribution_at_max": opt_num(r.contribution_max),
            "top_nuclides": top_json(top.get(e).unwrap_or(&None)),
        });
        if let (Some(a), Some(n), Some(w)) = (&r.alone, &r.others_nominal, &r.others_worst) {
            entry["limits"] = json!({
                "alone": limit_json(a, "wt_pct"),
                "others_at_nominal": limit_json(n, "wt_pct"),
                "others_at_worst": limit_json(w, "wt_pct"),
            });
        }
        imps.insert(e.clone(), entry);
    }
    let method = if res.worst_exact {
        "exact for a linear endpoint: each impurity at min or max by the sign of its gradient (a tie goes to max)".to_string()
    } else {
        format!(
            "corner maximum: the largest of {} corners of the range box ({} unavailable); an interior maximum is not excluded",
            res.corners_evaluated, res.unavailable_corners
        )
    };
    let mut out = json!({
        "response": ep.id,
        "unit": ep.unit(),
        "kind": if ep.is_linear_scalar() { "linear" } else { "nonlinear" },
        "limit": opt_num(ep.limit),
        "matrix_only": opt_num(res.matrix_only),
        "nominal": opt_num(res.nominal),
        "worst_case": {
            "value": opt_num(res.worst),
            "corner": res.worst_corner,
            "method": method,
        },
        "impurities": imps,
        "ranking": ranking(res),
    });
    if let Some(j) = &res.joint {
        out["joint_k"] = limit_json(j, "value");
    }
    if !reasons.is_empty() {
        out["unavailable"] = json!(reasons);
    }
    out
}

/// Tightest limit across targets for one impurity and context (`key` is `wt_pct`, or `k` for the
/// joint factor): the first target without a limit (other than "no response") decides the status,
/// as in `budget`.
pub(super) fn tightest<'a>(items: impl Iterator<Item = (u64, &'a Limit)>, key: &str) -> Value {
    let mut tight: Option<(f64, u64)> = None;
    let mut blocked: Option<(u64, &'static str)> = None;
    for (k, l) in items {
        match l.value {
            Some(x) if tight.is_none_or(|(t, _)| x < t) => tight = Some((x, k)),
            Some(_) => {}
            None if l.status != NO_RESPONSE => {
                blocked.get_or_insert((k, l.status));
            }
            None => {}
        }
    }
    let (value, step, status) = match (blocked, tight) {
        (Some((k, s)), _) => (None, Some(k), s),
        (None, Some((x, k))) => (Some(x), Some(k), "limit"),
        (None, None) => (None, None, NO_RESPONSE),
    };
    let mut m = Map::new();
    m.insert(key.to_string(), opt_num(value));
    m.insert("step".into(), step.map_or(Value::Null, Value::from));
    m.insert("status".into(), Value::from(status));
    Value::Object(m)
}

/// Each target's limit of one kind for one impurity.
pub(super) fn pick_limits<'a>(
    by_step: &'a BTreeMap<u64, ScalarResult>,
    element: &str,
    which: fn(&ImpurityResult) -> &Option<Limit>,
) -> Vec<(u64, &'a Limit)> {
    by_step
        .iter()
        .filter_map(|(k, r)| which(&r.impurities[element]).as_ref().map(|l| (*k, l)))
        .collect()
}
