//! The activation-library sidecar index, target and structure naming, and `inspect library`.

use super::format::{nuclide_name, parse_nuclide, sci};
use super::Output;
use actinv_core::report::Table;
use actinv_data::groups::GroupStructure;
use actinv_data::library::Row;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The `<stem>_index.json` sidecar of an activation library.
pub(super) struct LibraryIndex {
    pub(super) doc: Value,
    pub(super) targets: Vec<(i32, i32)>,
}

impl LibraryIndex {
    pub(super) fn from_value(doc: Value) -> Self {
        let targets: Vec<(i32, i32)> = doc
            .get("targets")
            .and_then(Value::as_array)
            .map(|targets| {
                targets
                    .iter()
                    .map(|target| {
                        (
                            target["za"].as_i64().unwrap_or(0) as i32,
                            target["liso"].as_i64().unwrap_or(0) as i32,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self { doc, targets }
    }

    pub(super) fn text(&self, field: &str) -> Option<&str> {
        self.doc.get(field).and_then(Value::as_str)
    }
}

pub(super) fn index_path(library_path: &str) -> String {
    match library_path.strip_suffix(".npz") {
        Some(stem) => format!("{stem}_index.json"),
        None => format!("{library_path}_index.json"),
    }
}

pub(super) fn load_index(library_path: &str) -> Result<Option<LibraryIndex>, String> {
    let path = index_path(library_path);
    if !std::path::Path::new(&path).exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("cannot read library index {path}: {error}"))?;
    let doc: Value = serde_json::from_str(&text)
        .map_err(|error| format!("cannot parse library index {path}: {error}"))?;
    Ok(Some(LibraryIndex::from_value(doc)))
}

/// A target given as a nuclide name (needs the library index) or as a raw target index.
pub(super) fn resolve_target(spec: &str, targets: Option<&[(i32, i32)]>) -> Result<usize, String> {
    if let Ok(index) = spec.parse::<usize>() {
        // A ZA (26056) is not a target index; name the nuclide instead.
        if index >= 1000 && targets.is_none() {
            return Err(format!(
                "target '{spec}' looks like a ZA, not a target index; name the nuclide (e.g. Fe56)"
            ));
        }
        if let Some(targets) = targets {
            if index >= targets.len() {
                return Err(format!(
                    "target index {index} is out of range for {} targets",
                    targets.len()
                ));
            }
        }
        return Ok(index);
    }
    let key = parse_nuclide(spec)?;
    let targets = targets.ok_or_else(|| {
        format!(
            "target '{spec}' needs the library index file (<library>_index.json); pass a target index instead"
        )
    })?;
    targets
        .iter()
        .position(|candidate| *candidate == key)
        .ok_or_else(|| format!("target '{spec}' is not in the library"))
}

pub(super) fn same_boundaries_bitwise(left: &[f64], right: &[f64]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(left, right)| left.to_bits() == right.to_bits())
}

/// The energy-structure name: the index's `groups`, else any FISPACT-II named structure matched bitwise
/// on the boundaries, else `custom`.
pub(super) fn structure_name(
    ngroups: usize,
    bounds: &[f64],
    index: Option<&LibraryIndex>,
) -> String {
    if let Some(name) = index.and_then(|index| index.text("groups")) {
        return name.to_string();
    }
    for (name, _) in actinv_data::groups::NAMED_STRUCTURES {
        if let Ok(Some(named)) = GroupStructure::named(name) {
            if named.groups() == ngroups && same_boundaries_bitwise(&named.boundaries_ev, bounds) {
                return name.to_string();
            }
        }
    }
    "custom".to_string()
}

pub(super) fn mt_label(mt: i32) -> Option<&'static str> {
    Some(match mt {
        2 => "elastic",
        4 => "inelastic",
        16 => "(x,2n)",
        17 => "(x,3n)",
        18 => "fission",
        22 => "(x,na)",
        28 => "(x,np)",
        37 => "(x,4n)",
        51..=90 => "inelastic level",
        91 => "inelastic continuum",
        102 => "(x,g)",
        103 => "(x,p)",
        104 => "(x,d)",
        105 => "(x,t)",
        106 => "(x,3He)",
        107 => "(x,a)",
        111 => "(x,2p)",
        _ => return None,
    })
}

/// The residual nuclide a row produces; `None` when the row has no residual (ZAP below 1000).
pub(super) fn product_name(row: &Row) -> Option<String> {
    (row.zap >= 1000).then(|| nuclide_name(row.zap, row.lfs.max(0)))
}

pub(super) fn library_report(
    rows: &[Row],
    ngroups: usize,
    bounds: &[f64],
    index: Option<&LibraryIndex>,
    source: &str,
) -> Output {
    let structure = structure_name(ngroups, bounds, index);
    let mut targets_in_rows = BTreeSet::new();
    let mut by_mt: BTreeMap<i32, usize> = BTreeMap::new();
    for row in rows {
        targets_in_rows.insert(row.target);
        *by_mt.entry(row.mt).or_default() += 1;
    }
    let mut scalars = Map::new();
    let mut arrays = Map::new();
    let mut objects = Map::new();
    if let Some(doc) = index.and_then(|index| index.doc.as_object()) {
        for (key, value) in doc {
            match value {
                Value::Array(items) => {
                    arrays.insert(key.clone(), json!(items.len()));
                }
                Value::Object(_) => {
                    objects.insert(key.clone(), value.clone());
                }
                other => {
                    scalars.insert(key.clone(), other.clone());
                }
            }
        }
    }
    let target_names: Option<Vec<String>> = index.map(|index| {
        index
            .targets
            .iter()
            .map(|&(za, liso)| nuclide_name(za, liso))
            .collect()
    });
    let target_count = index.map_or(targets_in_rows.len(), |index| index.targets.len());
    let projectile = index.and_then(|index| index.text("projectile"));
    let reactions_by_mt: Map<String, Value> = by_mt
        .iter()
        .map(|(mt, count)| (mt.to_string(), json!(count)))
        .collect();
    let json = json!({
        "schema": "actinv-inspect-library-1",
        "source": source,
        "index_file": index.map(|_| index_path(source)),
        "targets": target_count,
        "targets_with_reactions": targets_in_rows.len(),
        "reactions": rows.len(),
        "reactions_by_mt": reactions_by_mt,
        "group_count": ngroups,
        "energy_structure": structure,
        "energy_range_eV": [bounds.first(), bounds.last()],
        "projectile": projectile.unwrap_or("neutron"),
        "projectile_declared": projectile.is_some(),
        "index": scalars,
        "index_array_lengths": arrays,
        "index_objects": objects,
        "target_names": target_names,
    });
    let mut table_rows: Vec<Vec<String>> = vec![
        vec!["source".into(), source.to_string()],
        vec!["targets".into(), target_count.to_string()],
        vec![
            "targets with reactions".into(),
            targets_in_rows.len().to_string(),
        ],
        vec!["reactions".into(), rows.len().to_string()],
        vec!["groups".into(), ngroups.to_string()],
        vec!["energy structure".into(), structure.clone()],
        vec![
            "energy range (eV)".into(),
            format!(
                "{} .. {}",
                bounds.first().map_or(String::new(), |value| sci(*value)),
                bounds.last().map_or(String::new(), |value| sci(*value))
            ),
        ],
        vec![
            "projectile".into(),
            match projectile {
                Some(name) => name.to_string(),
                None => "neutron (no index)".to_string(),
            },
        ],
    ];
    for (mt, count) in &by_mt {
        table_rows.push(vec![
            format!("MT {mt} {}", mt_label(*mt).unwrap_or(""))
                .trim_end()
                .to_string(),
            format!("{count} reactions"),
        ]);
    }
    for (key, value) in &scalars {
        table_rows.push(vec![
            format!("index.{key}"),
            match value {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            },
        ]);
    }
    for (key, value) in &objects {
        table_rows.push(vec![format!("index.{key}"), value.to_string()]);
    }
    Output {
        json,
        tables: vec![Table {
            title: "Activation library".to_string(),
            headers: vec!["Field".to_string(), "Value".to_string()],
            rows: table_rows,
        }],
    }
}
