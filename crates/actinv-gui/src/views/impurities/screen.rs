//! Building the screen: syncing rows to the material, checking that it can run, and the `actinv-impurities-1` document.
use super::state::{minimum_samples, percent, ImpuritiesState, Role, Row, COVARIANCE};
use super::{RESULT_SCHEMA, SCREEN_SCHEMA};
use crate::{model, views::check::display_name, visuals::compact_number};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

/// The canonical symbol of a natural element, or why the key is not one.
pub(super) fn element(raw: &str) -> Result<String, String> {
    match actinv_data::composition::material_key(raw.trim()) {
        Ok(actinv_data::composition::MaterialKey::Element(symbol)) => Ok(symbol),
        Ok(_) => Err(format!(
            "{raw} is a nuclide; impurity screening works with natural elements"
        )),
        Err(_) => Err(format!("{raw} is not an element symbol")),
    }
}

/// Rebuild the rows when the material changed, keeping the roles and ranges the user set for
/// elements that are still there and every element added on this page.
pub(super) fn sync(state: &mut ImpuritiesState, document: &Value) {
    let material = &document["material"];
    let key = (material["basis"].clone(), material["composition"].clone());
    if state.synced.as_ref() == Some(&key) {
        return;
    }
    let composition: Vec<(String, f64)> = material["composition"]
        .as_object()
        .map(|m| {
            m.iter()
                .map(|(k, v)| (element(k).unwrap_or_else(|_| k.clone()), model::number(v)))
                .collect()
        })
        .unwrap_or_default();
    let total: f64 = composition.iter().map(|(_, w)| w.max(0.)).sum();
    let scale = if total > 0. { 100. / total } else { 0. };
    let previous = std::mem::take(&mut state.rows);
    let mut rows: Vec<Row> = composition
        .iter()
        .map(|(e, w)| {
            let share = w.max(0.) * scale;
            match previous.iter().find(|r| &r.element == e) {
                Some(old) if old.role == Role::Impurity => Row {
                    share,
                    added: false,
                    ..old.clone()
                },
                Some(old) => Row {
                    element: e.clone(),
                    role: old.role,
                    share,
                    nominal: share,
                    min: share,
                    max: share,
                    added: false,
                },
                None => Row {
                    element: e.clone(),
                    role: Role::Fixed,
                    share,
                    nominal: share,
                    min: share,
                    max: share,
                    added: false,
                },
            }
        })
        .collect();
    rows.extend(
        previous
            .into_iter()
            .filter(|r| r.added && !composition.iter().any(|(e, _)| *e == r.element)),
    );
    if !rows.iter().any(|r| r.role == Role::Balance) {
        if let Some(largest) = rows
            .iter_mut()
            .filter(|r| !r.added)
            .max_by(|a, b| a.share.total_cmp(&b.share))
        {
            largest.role = Role::Balance;
        }
    }
    state.rows = rows;
    state.synced = Some(key);
}

/// One schedule step: its duration in seconds and whether it irradiates.
pub(super) fn schedule(document: &Value) -> Vec<(f64, bool)> {
    document["schedule"]
        .as_array()
        .map(|steps| {
            steps
                .iter()
                .map(|s| {
                    let dt = s["dt"]
                        .as_str()
                        .and_then(|t| actinv_core::spec::parse_duration(t).ok())
                        .or_else(|| s["dt"].as_f64())
                        .unwrap_or(0.);
                    let driven = ["wall_loading_MW_m2", "power_W_cm3", "power_W_per_g"]
                        .iter()
                        .any(|k| s[*k].as_f64().is_some_and(|x| x != 0.));
                    (dt, driven || s["flux"].as_f64().is_some_and(|f| f != 0.))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// When result step `step` (one-based, the end of schedule step `step`) falls: the cooling time
/// since the last irradiating step, or the end of irradiation.
pub(super) fn when(steps: &[(f64, bool)], step: u64) -> String {
    let k = step as usize;
    if k == 0 || k > steps.len() {
        return format!("step {step}");
    }
    if steps[k - 1].1 {
        return if steps[k..].iter().any(|s| s.1) {
            "during irradiation".into()
        } else {
            "at shutdown".into()
        };
    }
    match steps[..k].iter().rposition(|s| s.1) {
        Some(last) => {
            let cooled: f64 = steps[last + 1..k].iter().map(|s| s.0).sum();
            format!("{} cooling", model::readable_time(cooled))
        }
        None => format!(
            "t = {}",
            model::readable_time(steps[..k].iter().map(|s| s.0).sum())
        ),
    }
}

/// The steps chosen until the user picks: every cooling step after the last irradiation, else
/// the last step.
pub(super) fn default_targets(steps: &[(f64, bool)]) -> BTreeSet<u64> {
    let after = steps.iter().rposition(|s| s.1).map_or(0, |i| i + 1);
    let cooling: BTreeSet<u64> = (after + 1..=steps.len()).map(|k| k as u64).collect();
    if cooling.is_empty() && !steps.is_empty() {
        BTreeSet::from([steps.len() as u64])
    } else {
        cooling
    }
}

/// Why the base problem cannot be screened: `actinv impurities` refuses these because an
/// endpoint is then not linear in the composition.
pub(super) fn base_problems(document: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if document["material"]["basis"].as_str() != Some("wt_percent") {
        out.push("Impurity screening works in weight percent. Set the composition basis on Material to wt%.".into());
    }
    if !document["self_shielding"].is_null() {
        out.push("Self-shielding depends on the composition, so this problem cannot be screened. Turn it off on What to compute.".into());
    }
    if !document["uncertainty"].is_null() {
        out.push(
            "Remove the uncertainty section first; bands are not yet part of a screen.".into(),
        );
    }
    if !document["options"]["screen"].is_null() {
        out.push("The screened solver tier prunes by composition. Remove options.screen in Advanced JSON.".into());
    }
    if let Some(steps) = document["schedule"].as_array() {
        if steps
            .iter()
            .any(|s| !s["power_W_cm3"].is_null() || !s["power_W_per_g"].is_null())
        {
            out.push("A power-driven step sets its flux from the composition. Use flux or wall loading on Irradiation & cooling.".into());
        }
        if steps.iter().any(|s| !s["feed"].is_null()) {
            out.push(
                "A step with a feed adds atoms whatever the composition, so it cannot be screened."
                    .into(),
            );
        }
    }
    out
}

pub(super) fn has_photon_response(document: &Value) -> bool {
    document["photon"]["response"].is_object()
        && document["photon"]["missing_spectra"].as_str() != Some("estimate")
}

/// Everything that stops the screen from running, in the order to fix it.
pub fn problems(state: &ImpuritiesState, document: &Value) -> Vec<String> {
    let mut out = base_problems(document);
    for r in &state.rows {
        if let Err(e) = element(&r.element) {
            out.push(format!("{e}."));
        }
    }
    let balance: Vec<&Row> = state
        .rows
        .iter()
        .filter(|r| r.role == Role::Balance)
        .collect();
    if balance.len() != 1 {
        out.push("Choose one element as the balance.".into());
    }
    let impurities: Vec<&Row> = state
        .rows
        .iter()
        .filter(|r| r.role == Role::Impurity)
        .collect();
    if impurities.is_empty() {
        out.push("Mark at least one element as an impurity, or add one.".into());
    }
    for r in &impurities {
        let name = display_name(&r.element);
        if !(r.min <= r.nominal && r.nominal <= r.max) {
            out.push(format!("{name}: keep min ≤ nominal ≤ max."));
        } else if r.max <= 0. {
            out.push(format!("{name}: set the largest share it may have."));
        }
    }
    let at_max: f64 = state
        .rows
        .iter()
        .map(|r| match r.role {
            Role::Balance => 0.,
            Role::Fixed => r.share,
            Role::Impurity => r.max,
        })
        .sum();
    if at_max >= 100. {
        out.push(format!(
            "With every impurity at its maximum the other elements take {} wt%; lower the maxima so the balance keeps a share.",
            compact_number(at_max)
        ));
    }
    if state.targets.as_ref().is_none_or(BTreeSet::is_empty) {
        out.push("Choose at least one step to screen.".into());
    }
    if !state.scalars.iter().any(|s| s.on) && state.nuclides.is_empty() && !state.waste {
        out.push("Choose at least one thing to screen.".into());
    }
    if state
        .scalars
        .iter()
        .any(|s| s.on && s.id == "dose.contact_proxy")
        && !has_photon_response(document)
    {
        out.push("Contact dose needs a photon response; add one on What to compute.".into());
    }
    if state.waste && !document["material"]["density_g_cm3"].is_number() {
        out.push("Waste class needs the material's density; set it on Material.".into());
    }
    let b = &state.bands;
    if b.on {
        if !b.cross_sections && !b.decay {
            out.push("Choose cross sections, decay constants or both to sample.".into());
        }
        let least = minimum_samples(b.confidence);
        if b.samples < least {
            out.push(format!(
                "At {} confidence a bound needs at least {least} samples.",
                percent(b.confidence)
            ));
        }
    }
    out
}

/// The `actinv-impurities-1` document for the open problem. `base` is the run spec to embed:
/// the desktop passes the problem with its file paths resolved, the browser the problem as it is.
pub fn screen_document(
    state: &ImpuritiesState,
    document: &Value,
    base: Value,
) -> Result<Value, String> {
    if let Some(first) = problems(state, document).into_iter().next() {
        return Err(first);
    }
    let balance = state
        .rows
        .iter()
        .find(|r| r.role == Role::Balance)
        .map(|r| r.element.clone())
        .unwrap_or_default();
    let matrix: Map<String, Value> = state
        .rows
        .iter()
        .filter(|r| r.role == Role::Fixed)
        .map(|r| (r.element.clone(), json!(r.share)))
        .collect();
    let impurities: Map<String, Value> = state
        .rows
        .iter()
        .filter(|r| r.role == Role::Impurity)
        .map(|r| {
            (
                r.element.clone(),
                json!({"nominal": r.nominal, "min": r.min, "max": r.max}),
            )
        })
        .collect();
    let mut endpoints: Vec<Value> = state
        .scalars
        .iter()
        .filter(|s| s.on)
        .map(|s| match s.limit {
            Some(limit) => json!({"endpoint": s.id, "limit": limit}),
            None => json!({"endpoint": s.id}),
        })
        .collect();
    endpoints.extend(state.nuclides.iter().map(|(n, limit)| match limit {
        Some(limit) => json!({"endpoint": format!("activity:{n}"), "limit": limit}),
        None => json!({"endpoint": format!("activity:{n}")}),
    }));
    let mut screen = json!({
        "schema": SCREEN_SCHEMA,
        "base_spec": base,
        "balance": balance,
        "matrix": matrix,
        "impurities": impurities,
        "targets": state.targets.clone().unwrap_or_default(),
        "endpoints": endpoints,
    });
    if state.waste {
        screen["endpoints"]
            .as_array_mut()
            .expect("endpoints array")
            .push(json!({"endpoint": "waste_class", "class": state.target_class}));
        screen["waste"] = json!({
            "rules": "us-nrc-10cfr61.55-v1",
            "mass_g": model::number(&document["material"]["mass_g"]),
            "density_g_cm3": document["material"]["density_g_cm3"],
            "waste_type": if state.activated_metal { "activated_metal" } else { "general" },
            "external_tritium": {"status": "not_applicable"},
        });
    }
    let b = &state.bands;
    if b.on {
        let mut sampling = json!({
            "channels": {"cross_section_mf33": b.cross_sections, "decay_constants": b.decay},
            "samples": b.samples,
            "seed": b.seed,
        });
        if b.cross_sections {
            sampling["covariance"] = json!({"path": COVARIANCE});
        }
        screen["sampling"] = sampling;
        screen["confidence_level"] = json!(b.confidence);
    }
    Ok(screen)
}

/// A JSON value with every null member removed, so an optional field the spec serializer wrote
/// as null reads as absent.
// the browser embeds the problem as it is, so only the desktop calls it
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub fn without_nulls(value: Value) -> Value {
    match value {
        Value::Object(m) => Value::Object(
            m.into_iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| (k, without_nulls(v)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.into_iter().map(without_nulls).collect()),
        other => other,
    }
}

/// Check that a loaded file is a screen result.
pub fn check_result(value: &Value) -> Result<(), String> {
    match value["schema"].as_str() {
        Some(RESULT_SCHEMA) if value["targets"].is_array() => Ok(()),
        Some(RESULT_SCHEMA) => Err("This screen result has no targets.".into()),
        Some(other) => Err(format!(
            "This file is `{other}`, not an impurity screen result ({RESULT_SCHEMA})."
        )),
        None => Err(format!(
            "This file is not an impurity screen result ({RESULT_SCHEMA})."
        )),
    }
}
