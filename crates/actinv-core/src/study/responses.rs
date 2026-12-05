//! Response extraction: the qualified responses read out of a run result per cooling
//! time, their keyed comparison, and the per-sample accessors.

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// Keyed numeric view of one response value, so arrays compare element by
/// element. A scalar is a single entry. `inventory_per_nuclide` keys atoms/g
/// by nuclide name: pruning changes which nuclides are present, so position
/// is not identity. `photon_source_per_group` keys photons/s/g by group
/// index: the group structure is fixed across the variants of one case.
/// Returns `(is_array, values)`; any other shape is not a qualified response.
fn keyed_response(v: &Value) -> Option<(bool, BTreeMap<String, f64>)> {
    match v {
        Value::Number(n) => Some((false, BTreeMap::from([(String::new(), n.as_f64()?)]))),
        Value::Array(items) => {
            let mut values = BTreeMap::new();
            for (index, item) in items.iter().enumerate() {
                let (key, value) = if let Some(name) = item.get("nuclide").and_then(Value::as_str) {
                    (name.to_string(), item.get("atoms_per_g")?.as_f64()?)
                } else if let Some(rate) = item.get("photons_s_g") {
                    (format!("{index:08}"), rate.as_f64()?)
                } else {
                    (format!("{index:08}"), item.as_f64()?)
                };
                if values.insert(key, value).is_some() {
                    return None;
                }
            }
            Some((true, values))
        }
        _ => None,
    }
}

/// One number per response value: the scalar itself, or the array total
/// (atoms/g over nuclides, photons/s/g over groups).
pub(super) fn response_total(v: &Value) -> Option<f64> {
    keyed_response(v).map(|(_, values)| values.values().sum())
}

/// Maximum relative difference between two values of one response: scalars
/// compare directly; arrays compare element by element over the union of
/// keys (see `keyed_response`), a missing element counting as 0.
pub(super) fn max_rel_diff(a: &Value, b: &Value) -> Option<f64> {
    let (a_is_array, x) = keyed_response(a)?;
    let (b_is_array, y) = keyed_response(b)?;
    if a_is_array != b_is_array {
        return None;
    }
    let mut m = 0.0f64;
    for key in x.keys().chain(y.keys()) {
        let xa = x.get(key).copied().unwrap_or(0.0);
        let xb = y.get(key).copied().unwrap_or(0.0);
        if xa == 0.0 && xb == 0.0 {
            continue;
        }
        m = m.max((xa - xb).abs() / xa.abs().max(xb.abs()));
    }
    Some(m)
}

/// Response value at a cooling time, extracted from a run output Value.
pub(super) fn response_at(outv: &Value, response: &str, time_s: f64) -> Option<Value> {
    let (per_time, _) = extract_per_time(outv, &[response.to_string()]);
    per_time
        .get(&tkey(time_s))
        .and_then(|m| m.get(response))
        .cloned()
}

pub(super) fn tkey(t: f64) -> String {
    if t == t.trunc() && t.abs() < 1e17 {
        format!("{}", t.trunc() as i64)
    } else {
        format!("{t:e}")
    }
}

/// Extract the declared responses per post-shutdown time. Undefined
/// (absent) responses are named in `undefined_responses`, not dropped.
pub(super) fn extract_per_time(
    outv: &Value,
    responses: &[String],
) -> (Map<String, Value>, Vec<String>) {
    let mut per_time = Map::new();
    let mut undef = Vec::new();
    let steps = outv["steps"].as_array().cloned().unwrap_or_default();
    let irr_end = steps
        .iter()
        .filter(|st| st["flux"].as_f64().unwrap_or(0.0) > 0.0)
        .filter_map(|st| st["t_s"].as_f64())
        .next_back()
        .unwrap_or(0.0);
    for st in &steps {
        let t = st["t_s"].as_f64().unwrap_or(0.0) - irr_end;
        let mut metrics = Map::new();
        for r in responses {
            let v: Option<Value> = match r.as_str() {
                "total_activity_bq_per_g" => Some(json!(st["activity_Bq_per_g"]
                    .as_object()
                    .map(|m| m.values().filter_map(Value::as_f64).sum::<f64>())
                    .unwrap_or(0.0))),
                "decay_heat_w_per_g" => st["heat_W_per_g"]["total"].as_f64().map(Value::from),
                "photon_source_per_group" => {
                    st["photon_source"]["groups"].as_array().map(|g| json!(g))
                }
                "inventory_per_nuclide" => st["inventory"].as_array().map(|inv| json!(inv)),
                "total_atoms_per_g" => st["total_atoms_per_g"].as_f64().map(Value::from),
                _ => None,
            };
            match v {
                Some(v) => {
                    metrics.insert(r.clone(), v);
                }
                None => undef.push(format!("{r}@{}", tkey(t))),
            }
        }
        per_time.insert(tkey(t), Value::Object(metrics));
    }
    (per_time, undef)
}

/// First-order MF=33 standard uncertainty for a declared robustness
/// response at cooling time `time_s`, from a run whose `uncertainty`
/// block propagated `heat.total` and `activity:*`. `decay_heat_w_per_g`
/// maps to `heat.total`; `total_activity_bq_per_g` is the
/// root-sum-square over per-nuclide activity bands (cross-nuclide
/// covariance neglected — recorded upstream).
pub(super) fn first_order_std(uv: &Value, response: &str, time_s: f64) -> Option<f64> {
    let steps = uv["steps"].as_array()?;
    let irr_end = steps
        .iter()
        .filter(|st| st["flux"].as_f64().unwrap_or(0.0) > 0.0)
        .filter_map(|st| st["t_s"].as_f64())
        .next_back()
        .unwrap_or(0.0);
    let step = steps.iter().find(|st| {
        (st["t_s"].as_f64().unwrap_or(f64::NAN) - irr_end - time_s).abs()
            < 1e-6 * time_s.abs().max(1.0)
    })?;
    let responses = &step["uncertainty"]["responses"];
    match response {
        "decay_heat_w_per_g" => responses["heat.total"]["mf33_standard_uncertainty"].as_f64(),
        // direct propagated band on the aggregate response — no
        // root-sum-square approximation
        "total_activity_bq_per_g" => {
            responses["activity.total"]["mf33_standard_uncertainty"].as_f64()
        }
        _ => None,
    }
}

/// One sample's scalar response at a time key, from its compact per-time map.
pub(super) fn sample_response(sample: &Value, tkey: &str, response: &str) -> Option<f64> {
    sample.get(tkey)?.get(response)?.as_f64()
}

/// nominal response values as (time_s, tkey, value) triples
pub(super) fn response_times(
    nominal_out: &Value,
    responses: &[String],
) -> BTreeMap<String, Vec<(f64, String, f64)>> {
    let mut out = BTreeMap::new();
    for r in responses {
        let (per_time, _) = extract_per_time(nominal_out, std::slice::from_ref(r));
        let mut m = Vec::new();
        for (tk, entry) in per_time {
            // Robustness responses are validated scalar.
            if let Some(s) = entry.get(r.as_str()).and_then(Value::as_f64) {
                let time_s: f64 = tk.parse().unwrap_or(f64::NAN);
                m.push((time_s, tk, s));
            }
        }
        out.insert(r.clone(), m);
    }
    out
}
