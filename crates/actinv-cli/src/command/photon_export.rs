//! Photon-source selection from result files and the ALARA source export.
use super::*;

/// The photon source of one step of a result document; `label` names the result in messages.
/// Every failure is a bad input (exit status 2 on the command line).
pub fn photon_source_at(
    result_text: &str,
    label: &str,
    step: usize,
) -> Result<PhotonSourceOut, String> {
    let result: serde_json::Value = serde_json::from_str(result_text)
        .map_err(|e| format!("cannot parse result {label}: {e}"))?;
    let steps = result["steps"]
        .as_array()
        .ok_or_else(|| format!("{label} has no result steps array"))?;
    let selected = steps
        .iter()
        .find(|value| value["step"].as_u64() == Some(step as u64))
        .ok_or_else(|| format!("{label} has no step {step}"))?;
    let value = selected.get("photon_source").ok_or_else(|| {
        format!("step {step} has no photon_source; request photons or dose in the run spec")
    })?;
    serde_json::from_value(value.clone())
        .map_err(|e| format!("cannot decode photon_source at step {step}: {e}"))
}

pub(super) fn selected_source(result_path: &str, requested_step: &str) -> PhotonSourceOut {
    let step: usize = requested_step.parse().unwrap_or_else(|_| {
        die(
            format!("STEP must be a positive integer, got '{requested_step}'"),
            2,
        )
    });
    if step == 0 {
        die("STEP is one-based and must be positive", 2);
    }
    photon_source_at(&read(result_path), result_path, step).unwrap_or_else(|e| die(e, 2))
}

/// Stream an `actinv-mesh-result-1` file and collect every cell's
/// step-`step` photon source into a spatial-source fragment. Cells
/// without photons in the export group structure contribute no entry;
/// missing bounds, a missing step, or an unrequested photon source are
/// hard errors — the spatial contract never silently drops geometry.
pub fn mesh_photon_cells(path: &str, step: usize) -> Result<Vec<MeshPhotonCell>, Failure> {
    let file = std::fs::File::open(path)
        .map_err(|e| (2, format!("cannot open mesh result {path}: {e}")))?;
    let reader = std::io::BufReader::new(file);
    let mut cells = Vec::new();
    let mut seen_header = false;
    for (line_no, line) in std::io::BufRead::lines(reader).enumerate() {
        let line =
            line.map_err(|e| (2, format!("cannot read {path} line {}: {e}", line_no + 1)))?;
        if line.trim().is_empty() {
            continue;
        }
        let record: serde_json::Value = serde_json::from_str(&line)
            .map_err(|e| (2, format!("cannot parse {path} line {}: {e}", line_no + 1)))?;
        match record["record"].as_str() {
            Some("header") => {
                if record["schema"].as_str() != Some("actinv-mesh-result-1") {
                    return Err((2, format!("{path} is not an actinv-mesh-result-1 file")));
                }
                seen_header = true;
            }
            Some("cell") => {
                if !seen_header {
                    return Err((2, format!("{path} cell record precedes its header")));
                }
                let id = record["id"].as_str().unwrap_or("?").to_string();
                let bounds: [[f64; 2]; 3] = serde_json::from_value(record["bounds_cm"].clone())
                    .map_err(|_| {
                        (
                            1,
                            format!("cell '{id}' has no bounds_cm; cannot place its source"),
                        )
                    })?;
                let volume: f64 = serde_json::from_value(record["volume_cm3"].clone())
                    .map_err(|_| (1, format!("cell '{id}' has no volume_cm3")))?;
                let steps = record["result"]["steps"]
                    .as_array()
                    .ok_or_else(|| (1, format!("cell '{id}' result has no steps")))?;
                let selected = steps
                    .iter()
                    .find(|v| v["step"].as_u64() == Some(step as u64))
                    .ok_or_else(|| (1, format!("cell '{id}' has no step {step}")))?;
                let source: PhotonSourceOut = serde_json::from_value(
                    selected.get("photon_source").cloned().ok_or_else(|| {
                        (
                            1,
                            format!(
                                "cell '{id}' step {step} has no photon_source; \
                                         request photons in the mesh spec"
                            ),
                        )
                    })?,
                )
                .map_err(|e| (1, format!("cell '{id}' step {step} photon_source: {e}")))?;
                if let Some(cell) =
                    mesh_cell_from_source(id, bounds, volume, &source).map_err(|e| (1, e))?
                {
                    cells.push(cell);
                }
            }
            _ => {}
        }
    }
    if !seen_header {
        return Err((2, format!("{path} has no actinv-mesh-result-1 header")));
    }
    Ok(cells)
}

pub(super) fn collect_mesh_photon_cells(path: &str, step: usize) -> Vec<MeshPhotonCell> {
    mesh_photon_cells(path, step).unwrap_or_else(|(code, message)| die(message, code))
}

/// Write the ALARA export of the R2S source `bytes` into `out_dir` and return its one-line
/// summary. The caller decides whether `out_dir` may already hold files.
pub fn write_alara_export(
    bytes: &[u8],
    shutdown_t_s: f64,
    out_dir: &std::path::Path,
) -> Result<String, Failure> {
    let export = actinv_core::source_adapter::export_source_alara(bytes, shutdown_t_s)
        .map_err(|e| (1, e))?;
    std::fs::create_dir_all(out_dir)
        .map_err(|e| (1, format!("cannot create {}: {e}", out_dir.display())))?;
    for file in &export.files {
        std::fs::write(out_dir.join(&file.name), &file.text).map_err(|e| {
            (
                1,
                format!("cannot write {}/{}: {e}", out_dir.display(), file.name),
            )
        })?;
    }
    let index_text = serde_json::to_string_pretty(&export.index)
        .map_err(|e| (1, format!("cannot serialize alara index: {e}")))?;
    std::fs::write(out_dir.join("actinv-alara-index.json"), index_text).map_err(|e| {
        (
            1,
            format!(
                "cannot write {}/actinv-alara-index.json: {e}",
                out_dir.display()
            ),
        )
    })?;
    Ok(format!(
        "step {} alara source: {} cells, cooling {} s -> {}",
        export.index["step"],
        export.files.len(),
        export.index["cooling_s"],
        out_dir.display()
    ))
}
