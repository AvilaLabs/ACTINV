//! Reads and writes the spec document by dotted path, the `options.outputs` list and each card's enable toggle.
use super::*;

// ---- document access by dotted spec path ---------------------------------------------------------

pub(super) static NULL: Value = Value::Null;

pub(super) fn get<'a>(doc: &'a Value, path: &str) -> &'a Value {
    path.split('.')
        .try_fold(doc, |node, key| node.get(key))
        .unwrap_or(&NULL)
}

pub(super) fn set(doc: &mut Value, path: &str, value: Value) {
    let keys: Vec<&str> = path.split('.').collect();
    set_keys(doc, &keys, value);
}

pub(super) fn set_keys(node: &mut Value, keys: &[&str], value: Value) {
    match keys.split_first() {
        None => *node = value,
        Some((key, rest)) => {
            if !node.is_object() {
                *node = json!({});
            }
            if let Some(map) = node.as_object_mut() {
                set_keys(map.entry(*key).or_insert(Value::Null), rest, value);
            }
        }
    }
}

pub(super) fn remove(doc: &mut Value, path: &str) {
    let (parent, key) = match path.rsplit_once('.') {
        Some((parent, key)) => (Some(parent), key),
        None => (None, path),
    };
    let node = match parent {
        Some(parent) => parent
            .split('.')
            .try_fold(doc, |node, key| node.get_mut(key)),
        None => Some(doc),
    };
    if let Some(map) = node.and_then(Value::as_object_mut) {
        map.remove(key);
    }
}

pub(super) fn f64_at(doc: &Value, path: &str, default: f64) -> f64 {
    get(doc, path).as_f64().unwrap_or(default)
}

pub(super) fn bool_at(doc: &Value, path: &str, default: bool) -> bool {
    get(doc, path).as_bool().unwrap_or(default)
}

pub(super) fn str_at<'a>(doc: &'a Value, path: &str) -> &'a str {
    get(doc, path).as_str().unwrap_or("")
}

pub(super) fn strings_at(doc: &Value, path: &str) -> Vec<String> {
    get(doc, path)
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

// ---- options.outputs ----------------------------------------------------------------------------

/// The outputs the solver would compute for this document.
pub fn effective_outputs(doc: &Value) -> Vec<String> {
    match get(doc, "options.outputs").as_array() {
        Some(_) => strings_at(doc, "options.outputs"),
        None => DEFAULT_OUTPUTS.iter().map(|o| (*o).to_owned()).collect(),
    }
}

/// Whether the solver would compute `key`; `dose` is accepted wherever `photons` is.
pub fn output_enabled(doc: &Value, key: &str) -> bool {
    effective_outputs(doc)
        .iter()
        .any(|o| o == key || (key == "photons" && o == "dose"))
}

/// Switch one output. The first edit of a document without `options.outputs` starts from the
/// solver's real default set, so nothing else changes; a list that ends up equal to that set is
/// written back as absent.
pub fn set_output(doc: &mut Value, key: &str, on: bool) {
    if output_enabled(doc, key) == on {
        return;
    }
    let mut list = effective_outputs(doc);
    list.retain(|o| o != key && !(key == "photons" && o == "dose"));
    if on {
        list.push(key.to_owned());
    }
    let listed: BTreeSet<&str> = list.iter().map(String::as_str).collect();
    let default: BTreeSet<&str> = DEFAULT_OUTPUTS.iter().copied().collect();
    let value = if listed == default && list.len() == DEFAULT_OUTPUTS.len() {
        Value::Null
    } else {
        json!(list)
    };
    set(doc, "options.outputs", value);
}

// ---- card toggles: each writes one documented section ------------------------------------------

pub(super) fn summary_on(doc: &Value) -> bool {
    get(doc, "summary").is_object()
}

pub(super) fn set_summary(doc: &mut Value, on: bool) {
    if !on {
        remove(doc, "summary");
    } else if !summary_on(doc) {
        set(doc, "summary", json!({}));
    }
}

/// Depletion is a summary option, so turning it on turns the summary on.
pub(super) fn set_depletion(doc: &mut Value, on: bool) {
    if on {
        set_summary(doc, true);
        set(doc, "summary.depletion", json!(true));
    } else {
        remove(doc, "summary.depletion");
    }
}

pub(super) fn set_point_source(doc: &mut Value, on: bool) {
    if !on {
        remove(doc, "photon.point_source");
    } else if !get(doc, "photon.point_source").is_object() {
        set(doc, "photon.point_source", json!({"distance_m": 1.0}));
    }
}

pub(super) fn set_bremsstrahlung(doc: &mut Value, on: bool) {
    if !on {
        remove(doc, "photon.bremsstrahlung");
    } else if !get(doc, "photon.bremsstrahlung").is_object() {
        set(doc, "photon.bremsstrahlung", json!({"nuclides": []}));
    }
}

pub(super) fn routes_on(doc: &Value) -> bool {
    get(doc, "pathways").is_object()
}

pub(super) fn set_routes(doc: &mut Value, on: bool) {
    if !on {
        remove(doc, "pathways");
    } else if !routes_on(doc) {
        set(doc, "pathways", json!({}));
    }
}

pub(super) fn set_regulatory(doc: &mut Value, on: bool) {
    if !on {
        set(doc, "radiological", Value::Null);
    } else if !get(doc, "radiological").is_object() {
        set(
            doc,
            "radiological",
            json!({"table": {"path": "", "sha256": ""}, "responses": [], "require_complete": false}),
        );
    }
}

pub(super) fn set_uncertainty(doc: &mut Value, on: bool) {
    if !on {
        set(doc, "uncertainty", Value::Null);
    } else if !get(doc, "uncertainty").is_object() {
        set(
            doc,
            "uncertainty",
            json!({"covariance": {"path": "", "sha256": ""}, "responses": [], "confidence_level": 0.95, "require_complete": false}),
        );
    }
}

/// `uncertainty.channels` in the solver's order, with their labels. An absent list is MF=33 alone.
pub(super) const CHANNELS: [(&str, &str); 4] = [
    ("cross_section_mf33", "Cross sections (MF=33 covariance)"),
    ("decay_constants", "Half-lives (decay data)"),
    ("fission_yields", "Independent fission yields"),
    ("flux", "Flux tally statistics (relative error per group)"),
];

pub(super) fn channels(doc: &Value) -> Vec<String> {
    if get(doc, "uncertainty.channels").is_array() {
        strings_at(doc, "uncertainty.channels")
    } else {
        vec![CHANNELS[0].0.to_owned()]
    }
}

pub(super) fn flux_only(doc: &Value) -> bool {
    channels(doc) == ["flux"]
}

/// Turn one channel on or off. The last channel cannot be removed; MF=33 alone is written as the
/// absent list, so a default spec is unchanged. Flux-only mode needs no covariance sidecar, so an
/// unfilled covariance reference is dropped there and restored when MF=33 returns.
pub(super) fn set_channel(doc: &mut Value, channel: &str, on: bool) {
    let current = channels(doc);
    let chosen: Vec<&str> = CHANNELS
        .iter()
        .map(|(id, _)| *id)
        .filter(|id| {
            if *id == channel {
                on
            } else {
                current.iter().any(|c| c == id)
            }
        })
        .collect();
    if chosen.is_empty() {
        return;
    }
    if chosen == [CHANNELS[0].0] {
        remove(doc, "uncertainty.channels");
    } else {
        set(doc, "uncertainty.channels", json!(chosen));
    }
    if chosen == ["flux"] {
        if str_at(doc, "uncertainty.covariance.path").is_empty() {
            remove(doc, "uncertainty.covariance");
        }
    } else if !get(doc, "uncertainty.covariance").is_object() {
        set(
            doc,
            "uncertainty.covariance",
            json!({"path": "", "sha256": ""}),
        );
    }
}

/// Pasted relative errors: one finite, nonnegative fraction per flux group, with an optional
/// `relative_error` header.
pub(super) fn parse_relative_errors(text: &str, count: usize) -> Result<Vec<f64>, String> {
    let mut values = Vec::new();
    for (i, token) in text
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .enumerate()
    {
        if i == 0 && token.eq_ignore_ascii_case("relative_error") {
            continue;
        }
        let v: f64 = token
            .parse()
            .map_err(|_| format!("Value {} ('{token}') is not a number.", values.len() + 1))?;
        if !v.is_finite() || v < 0. {
            return Err(format!(
                "Group {} must be finite and nonnegative.",
                values.len() + 1
            ));
        }
        values.push(v);
    }
    if values.len() != count {
        return Err(format!(
            "Expected {count} values, one per flux group, found {}.",
            values.len()
        ));
    }
    Ok(values)
}

pub(super) fn geometry_on(doc: &Value) -> bool {
    get(doc, "self_shielding.geometry").is_object()
}

/// A Bondarenko table (or its dilution settings) is in use; geometry is exclusive with it.
pub(super) fn bondarenko(doc: &Value) -> bool {
    get(doc, "self_shielding").is_object()
        && (get(doc, "self_shielding.table").is_object()
            || get(doc, "self_shielding.sigma0_b").is_number()
            || get(doc, "self_shielding.dilution_overrides")
                .as_object()
                .is_some_and(|map| !map.is_empty())
            || get(doc, "self_shielding.dilution")
                .as_str()
                .is_some_and(|dilution| dilution != "composition"))
}

pub(super) fn set_geometry(doc: &mut Value, on: bool) {
    if !on {
        remove(doc, "self_shielding.geometry");
        if !get(doc, "self_shielding.table").is_object() {
            set(doc, "self_shielding", Value::Null);
        }
    } else if !geometry_on(doc) {
        set(
            doc,
            "self_shielding.geometry",
            json!({"shape": "foil", "length_cm": 0.01, "resonance_files": [], "reactions": "all"}),
        );
    }
}

pub(super) fn apply_pin(doc: &mut Value, path: &str, pinned: &Pinned) {
    set(
        doc,
        path,
        json!({"path": pinned.path, "sha256": pinned.sha256}),
    );
}
