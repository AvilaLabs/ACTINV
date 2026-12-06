//! The documents the commands read and the readers of what they write: import arguments, mesh and twin specs, flux and mesh results.
use super::{
    state::{CellRow, Component, Flux, MeshRun, MeshState},
    COVARIANCE,
};
use crate::model::{self, ResultDocument};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
};

/// The most cell rows the page keeps for its table; the counts and totals cover every cell.
const KEPT_ROWS: usize = 500;
/// The most photon-carrying nuclides a banded mesh adds as responses.
const MAX_BANDED_NUCLIDES: usize = 40;

/// The `import-flux` arguments for the chosen file.
pub fn import_args(state: &MeshState) -> Result<Value, String> {
    let format = state
        .format
        .name()
        .ok_or("An ACTINV flux file needs no import.")?;
    let source = state
        .source
        .as_ref()
        .ok_or("Choose the file your transport run wrote.")?;
    let mut args = json!({"format": format, "source": path_text(source)?});
    if state.format.tally() {
        if state.tally == 0 {
            return Err("The tally ID is a positive number.".into());
        }
        if !(state.source_rate.is_finite() && state.source_rate > 0.) {
            return Err("Give the source rate: source particles per second.".into());
        }
        args["tally"] = json!(state.tally);
        args["source_rate"] = json!(state.source_rate);
    } else {
        let groups = state
            .groups
            .as_ref()
            .ok_or("Choose the group structure the FISPACT-II fluxes use.")?;
        args["groups"] = json!(path_text(groups)?);
    }
    Ok(args)
}

fn path_text(path: &Path) -> Result<String, String> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("{} is not valid UTF-8", path.display()))
}

/// A flux file ACTINV wrote: its header and its hash.
pub fn read_flux(path: &Path) -> Result<Flux, String> {
    let mut file = File::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut first = Vec::new();
    loop {
        let n = file
            .read(&mut buffer)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        if !first.contains(&b'\n') && first.len() < 1 << 24 {
            first.extend_from_slice(&buffer[..n]);
        }
        hasher.update(&buffer[..n]);
    }
    let line = first.split(|b| *b == b'\n').next().unwrap_or_default();
    let header: Value = serde_json::from_slice(line)
        .map_err(|_| format!("{} does not start with a flux header", path.display()))?;
    if header["schema"] != "actinv-flux-1" {
        return Err(format!(
            "{} is not an ACTINV flux file (actinv-flux-1); import the tally instead",
            path.display()
        ));
    }
    Ok(Flux {
        path: path.to_owned(),
        sha256: hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
        cells: header["cell_count"].as_u64().unwrap_or(0),
        groups: header["energy_boundaries_eV"]
            .as_array()
            .map_or(0, |b| b.len().saturating_sub(1) as u64),
        units: header["flux_units"].as_str().unwrap_or("").to_owned(),
    })
}

/// The nuclides that carry the decay photons in a result, strongest first: the activities a
/// banded source needs bands for.
pub fn photon_nuclides(result: &Value) -> Vec<String> {
    let mut strongest: Vec<(String, f64)> = Vec::new();
    for step in result["steps"].as_array().into_iter().flatten() {
        let total = step["photon_source"]["total_photons_s_g"]
            .as_f64()
            .unwrap_or(0.);
        if total <= 0. {
            continue;
        }
        for entry in step["photon_source"]["by_nuclide"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let Some(name) = entry["nuclide"].as_str() else {
                continue;
            };
            let share = entry["groups"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|g| g["photons_s_g"].as_f64().unwrap_or(0.))
                .sum::<f64>()
                / total;
            match strongest.iter_mut().find(|(n, _)| n == name) {
                Some((_, best)) => *best = best.max(share),
                None => strongest.push((name.to_owned(), share)),
            }
        }
    }
    strongest.retain(|(_, share)| *share >= 1e-4);
    strongest.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    strongest
        .into_iter()
        .take(MAX_BANDED_NUCLIDES)
        .map(|(name, _)| name)
        .collect()
}

/// What the run spec carries that a mesh run leaves out or refuses, in words.
pub fn mesh_notes(spec: &Value) -> (Vec<String>, Option<String>) {
    let mut notes = Vec::new();
    for (key, what) in [
        ("pathways", "pathways"),
        ("kerma", "KERMA"),
        ("overrides", "named data overrides"),
    ] {
        let set = match &spec[key] {
            Value::Null => false,
            Value::Array(list) => !list.is_empty(),
            _ => true,
        };
        if set {
            notes.push(format!(
                "The problem's {what} are left out: a mesh run does not compute them."
            ));
        }
    }
    let photons = spec["options"]["outputs"].as_array().is_none_or(|outputs| {
        outputs
            .iter()
            .any(|o| matches!(o.as_str(), Some("photons" | "dose")))
    });
    if !photons {
        notes.push(
            "The problem does not ask for photons, so there will be no shutdown-dose source; ask for photons or dose under What to compute."
                .into(),
        );
    }
    let refused = spec["schedule"]
        .as_array()
        .into_iter()
        .flatten()
        .position(|step| !step["spectrum"].is_null())
        .map(|i| {
            format!(
                "Step {} of the schedule has its own spectrum; in a mesh run each cell's flux is the spectrum, so take it out under Irradiation & cooling.",
                i + 1
            )
        });
    (notes, refused)
}

/// The mesh spec: the run spec as it is set up now, with each cell's flux in place of the
/// spectrum. `bands` are the responses to band when the problem has no uncertainty of its own.
pub fn mesh_spec(
    spec: &Value,
    flux: &Flux,
    bands: Option<&[String]>,
    threads: usize,
) -> Result<Value, String> {
    if let (_, Some(refused)) = mesh_notes(spec) {
        return Err(refused);
    }
    let mut out = Map::new();
    out.insert("spec".into(), json!("actinv-mesh-spec-1"));
    for key in [
        "title",
        "projectile",
        "library",
        "decay",
        "material",
        "schedule",
        "options",
        "photon",
        "fission_yields",
        "uncertainty",
        "radiological",
        "damage",
        "self_shielding",
        "summary",
    ] {
        if !spec[key].is_null() {
            out.insert(key.into(), spec[key].clone());
        }
    }
    out.insert(
        "flux".into(),
        json!({"path": path_text(&flux.path)?, "sha256": flux.sha256}),
    );
    if let Some(nuclides) = bands {
        let mut responses = vec!["activity.total".to_owned(), "heat.total".to_owned()];
        responses.extend(nuclides.iter().map(|n| format!("activity:{n}")));
        match out.get_mut("uncertainty") {
            Some(Value::Object(own)) => {
                let list = own.entry("responses").or_insert_with(|| json!([]));
                if let Value::Array(list) = list {
                    for response in responses {
                        if !list.iter().any(|r| r.as_str() == Some(&response)) {
                            list.push(json!(response));
                        }
                    }
                }
            }
            _ => {
                out.insert(
                    "uncertainty".into(),
                    json!({"covariance": {"path": COVARIANCE}, "responses": responses,
                           "confidence_level": 0.95}),
                );
            }
        }
    }
    out.insert("threads".into(), json!(threads.clamp(1, 256)));
    // the output is its own checkpoint, so a stopped run resumes where it stopped
    out.insert("resume".into(), json!(true));
    Ok(Value::Object(out))
}

/// Read a mesh result: the counts, the first cells' numbers, and what it can be used for.
pub fn read_mesh(path: &Path, spec: Option<PathBuf>) -> Result<MeshRun, String> {
    let file = File::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let mut run = MeshRun {
        path: path.to_owned(),
        spec,
        cells: 0,
        complete: false,
        rows: Vec::new(),
        first: None,
        banded: Vec::new(),
        geometry: false,
        photons: false,
    };
    let mut header = false;
    for line in BufReader::new(file).lines() {
        let line = line.map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(record) = serde_json::from_str::<Value>(&line) else {
            // a run stopped mid-write leaves a torn last line; resuming drops it
            break;
        };
        match record["record"].as_str() {
            Some("header") => {
                if record["schema"] != "actinv-mesh-result-1" {
                    return Err(format!(
                        "{} is not a mesh result (actinv-mesh-result-1)",
                        path.display()
                    ));
                }
                header = true;
                run.geometry = !record["geometry"].is_null();
            }
            Some("cell") => {
                run.cells += 1;
                let steps = record["result"]["steps"].as_array();
                if run.first.is_none() {
                    run.geometry |= !record["bounds_cm"].is_null();
                    if let Some(steps) = steps {
                        run.photons = steps.iter().any(|s| s["photon_source"].is_object());
                        let mut banded: Vec<String> = steps
                            .iter()
                            .flat_map(|s| {
                                s["uncertainty"]["responses"]
                                    .as_object()
                                    .into_iter()
                                    .flat_map(|r| r.keys().cloned())
                            })
                            .collect();
                        banded.sort();
                        banded.dedup();
                        run.banded = banded;
                    }
                    run.first =
                        ResultDocument::parse(record["result"].clone(), "first cell".into()).ok();
                }
                if run.rows.len() < KEPT_ROWS {
                    run.rows.push(CellRow {
                        id: record["id"].as_str().unwrap_or("?").to_owned(),
                        volume_cm3: record["volume_cm3"].as_f64(),
                        steps: steps
                            .into_iter()
                            .flatten()
                            .map(|s| {
                                (
                                    model::total_activity(s),
                                    model::metric(s, 1, ""),
                                    s["photon_source"]["contact_gamma_air_dose_proxy_Gy_h"]
                                        .as_f64(),
                                )
                            })
                            .collect(),
                    });
                }
            }
            Some("footer") => run.complete = true,
            _ => {}
        }
    }
    if !header {
        return Err(format!("{} has no mesh result header", path.display()));
    }
    Ok(run)
}

/// One cell's full result from a mesh result, to read on the result pages.
pub fn cell_result(path: &Path, id: &str) -> Result<ResultDocument, String> {
    let file = File::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    for line in BufReader::new(file).lines() {
        let line = line.map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let Ok(record) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if record["record"] == "cell" && record["id"] == id {
            let mut result = record["result"].clone();
            if let Some(title) = result["spec_title"].as_str() {
                result["spec_title"] = json!(format!("{title}, cell {id}"));
            }
            return ResultDocument::parse(result, format!("mesh cell {id}"));
        }
    }
    Err(format!("{} has no cell {id}", path.display()))
}

/// The banded source written by `export-r2s`: its cells and footer, for the table.
pub fn read_banded(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let mut cells = Vec::new();
    let mut footer = Value::Null;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let record: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        match record["record"].as_str() {
            Some("cell") if cells.len() < KEPT_ROWS => cells.push(json!({
                "id": record["id"],
                "photons_s": record["photons_s"],
                "independent": record["sigma_photons_s_independent"],
                "conservative": record["sigma_photons_s_conservative"],
                "unbanded": record["coverage"]["unbanded_photon_share"],
            })),
            Some("footer") => footer = record,
            _ => {}
        }
    }
    Ok(json!({"cells": cells, "footer": footer}))
}

/// The facility check spec.
pub fn twin_spec(state: &MeshState, mesh: &MeshRun) -> Result<Value, String> {
    if state.limits.is_empty() {
        return Err("Add at least one limit.".into());
    }
    let mut limits = Vec::new();
    for (i, limit) in state.limits.iter().enumerate() {
        let name = if limit.name.trim().is_empty() {
            format!("limit-{}", i + 1)
        } else {
            limit.name.trim().to_owned()
        };
        if !mesh.banded.contains(&limit.response) {
            return Err(format!(
                "{name}: the mesh has no band for {}; tick Uncertainty bands and activate again.",
                limit.response
            ));
        }
        if !limit.value.is_finite() {
            return Err(format!("{name}: the limit is not a number."));
        }
        limits.push(
            json!({"name": name, "response": limit.response, "limit": limit.value,
                           "sense": if limit.at_most { "le" } else { "ge" }}),
        );
    }
    let mut spec = json!({"spec": "actinv-twin-1", "mesh_output": path_text(&mesh.path)?,
                          "limits": limits});
    if let Some(step) = state.twin_step {
        let t = mesh
            .first
            .as_ref()
            .and_then(|r| r.steps().get(step).and_then(|s| s["t_s"].as_f64()))
            .ok_or("The mesh has no such step.")?;
        spec["times_s"] = json!([t]);
    }
    let components: Vec<&Component> = state
        .components
        .iter()
        .filter(|c| !c.name.trim().is_empty())
        .collect();
    if !components.is_empty() {
        let mut map = Map::new();
        for component in components {
            let cells: Vec<String> = component
                .cells
                .split([',', ' ', ';'])
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .map(str::to_owned)
                .collect();
            if cells.is_empty() {
                return Err(format!("{}: list its cells.", component.name.trim()));
            }
            map.insert(component.name.trim().to_owned(), json!(cells));
        }
        spec["components"] = Value::Object(map);
    }
    Ok(spec)
}
