//! Correlated spatial dose bands (`actinv-r2s-joint-1`).

use super::source::emit_cell;
use super::*;

// ---------------------------------------------------------------------------
// P53 — `actinv-r2s-joint-1`: correlated spatial dose bands.
//
// The per-cell bands of `actinv-r2s-source-1` are combined under bounding
// rules that pretend cells are independent (or fully correlated). Cells share
// the same underlying MF=33 covariances, so the honest system statement is the
// exact joint variance over the covered parameter set:
//
//     Var(T) = Jᵀ Σ_joint J ,  J_{c,p} = Σ_n (P_{c,n}/A_{c,n}) · s_{c,n,p}
//
// where Σ_joint is the multi-spectrum collapse across the cells' spectra and
// the sum runs over banded photon nuclides. This module streams the sparse
// assembled covariance (exclusions applied identically to the solve path)
// and accumulates the quadratic form and per-cell-pair covariances.
// ---------------------------------------------------------------------------

const JOINT_SCHEMA: &str = "actinv-r2s-joint-1";

/// Per-cell pooled quantities needed for the joint quadratic form:
/// `weights[(row)] = Σ_n (P_n/A_n)·s_{n,row}` accumulated later against the
/// collapse's (spectrum, covered-row) parameter indexing.
struct CellJoint {
    record: Value,
    /// Banded nuclide contributions: (sensitivity entries) already folded
    /// with the photon weight w_n = photons_s/activity_nominal.
    sens: Vec<(usize, f64)>, // (library_row, w_n · s_{n,row})
    photons_s: f64,
}

/// Emit the `actinv-r2s-joint-1` document for `step`. `mesh_bytes` is the
/// `actinv-mesh-result-1` stream; `spec_bytes` is the mesh spec, fingerprint-
/// verified against the mesh header so the collapse inputs are bound to the
/// run that produced the records.
pub fn emit_r2s_joint(
    mesh_bytes: &[u8],
    spec_bytes: &[u8],
    step: usize,
) -> Result<(String, Value), String> {
    use crate::flux::{rebin_equal_lethargy, sha256_file, FluxStream};

    let mesh_sha = sha256_hex(mesh_bytes);
    let text =
        std::str::from_utf8(mesh_bytes).map_err(|e| format!("mesh result is not UTF-8: {e}"))?;
    let spec = parse_mesh_spec(spec_bytes)?;
    let spec_fingerprint = spec.fingerprint_sha256()?;
    if spec.self_shielding.is_some() {
        return Err(
            "joint export does not yet support self-shielded runs (row_scale assumed 1.0)".into(),
        );
    }
    let uncertainty = spec
        .uncertainty
        .as_ref()
        .ok_or("joint export requires an uncertainty-banded mesh run")?;

    // ---- binding checks ---------------------------------------------------
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header_line = lines.next().ok_or("mesh result is empty")?;
    let header: Value =
        serde_json::from_str(header_line).map_err(|e| format!("mesh header is not JSON: {e}"))?;
    if header.get("record").and_then(Value::as_str) != Some("header") {
        return Err("first mesh record is not a header".into());
    }
    if header
        .get("spec_fingerprint_sha256")
        .and_then(Value::as_str)
        != Some(spec_fingerprint.as_str())
    {
        return Err(format!(
            "mesh spec fingerprint mismatch: header records {}, supplied spec computes {}",
            header
                .get("spec_fingerprint_sha256")
                .and_then(Value::as_str)
                .unwrap_or("<none>"),
            spec_fingerprint
        ));
    }
    let activation_boundaries: Vec<f64> = header
        .get("activation_energy_boundaries_eV")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_f64).collect())
        .ok_or("mesh header carries no activation_energy_boundaries_eV")?;
    let flux_declared = header
        .pointer("/certificate/canonical_flux/sha256_computed")
        .and_then(Value::as_str)
        .ok_or("mesh header carries no canonical flux certificate")?;
    let flux_actual = sha256_file(&spec.flux.path)?;
    if !flux_actual.eq_ignore_ascii_case(&spec.flux.sha256) {
        return Err(format!(
            "flux file {} sha256 does not match the spec's declared hash",
            spec.flux.path
        ));
    }
    if !flux_actual.eq_ignore_ascii_case(flux_declared) {
        return Err("flux file does not match the mesh header's canonical_flux certificate".into());
    }
    let lib_sha = sha256_file(&spec.library.path)?;
    if let Some(declared) = &spec.library.sha256 {
        if !lib_sha.eq_ignore_ascii_case(declared) {
            return Err("activation library does not match the spec's declared hash".into());
        }
    }
    let library = actinv_data::library::read_npz(&spec.library.path)?;
    let covariance_ref = uncertainty.covariance.as_ref().ok_or(
        "r2s uncertainty propagation requires uncertainty.covariance (P93 flux-only mode is not supported by r2s)",
    )?;
    let cov_sha = sha256_file(&covariance_ref.path)?;
    if !cov_sha.eq_ignore_ascii_case(&covariance_ref.sha256) {
        return Err("covariance sidecar does not match the spec's declared hash".into());
    }

    // ---- per-cell spectra (collapse weights), flux-file order -------------
    let mut stream = FluxStream::open(&spec.flux.path)?;
    let mut phis: Vec<Vec<f64>> = Vec::new();
    let source_boundaries = stream.header.energy_boundaries_eV.clone();
    loop {
        let chunk = stream.read_chunk(64)?;
        if chunk.is_empty() {
            break;
        }
        for cell in chunk {
            let rebinned = rebin_equal_lethargy(
                &source_boundaries,
                &cell.flux_per_group,
                &activation_boundaries,
            )
            .map_err(|e| format!("cell '{}': {e}", cell.id))?;
            phis.push(rebinned.flux_per_group);
        }
    }
    stream.finish()?;

    // ---- cell records + pooled sensitivities ------------------------------
    let mut cells: Vec<CellJoint> = Vec::new();
    let mut selected_rows: std::collections::BTreeSet<usize> = std::collections::BTreeSet::new();
    let mut cell_line_no = 0usize;
    for (line_no, line) in text.lines().enumerate().skip(1) {
        if line.trim().is_empty() {
            continue;
        }
        let rec: Value = serde_json::from_str(line)
            .map_err(|e| format!("line {}: not JSON: {e}", line_no + 1))?;
        match rec.get("record").and_then(Value::as_str) {
            Some("cell") => {
                let emitted =
                    emit_cell(&rec, step).map_err(|e| format!("cell '{}': {e}", cell_id(&rec)))?;
                let step_out = rec
                    .pointer("/result/steps")
                    .and_then(Value::as_array)
                    .and_then(|s| s.iter().find(|v| u64v(v, "step") == step as u64))
                    .ok_or("result has no emit step")?;
                let responses = step_out
                    .pointer("/uncertainty/responses")
                    .and_then(Value::as_object)
                    .ok_or("step carries no uncertainty responses")?;
                let mut sens: Vec<(usize, f64)> = Vec::new();
                if let Some(list) = step_out
                    .pointer("/photon_source/by_nuclide")
                    .and_then(Value::as_array)
                {
                    for entry in list {
                        let strength: f64 = entry
                            .get("groups")
                            .and_then(Value::as_array)
                            .map(|gs| gs.iter().map(|g| f(g, "photons_s").unwrap_or(0.0)).sum())
                            .unwrap_or(0.0);
                        if !(strength.is_finite() && strength > 0.0) {
                            continue;
                        }
                        let name = entry
                            .get("nuclide")
                            .and_then(Value::as_str)
                            .unwrap_or("<unnamed>");
                        let Some(response) = responses.get(&format!("activity:{name}")) else {
                            continue; // unbanded nuclide — coverage ledger, no J weight
                        };
                        let Some(activity) = f(response, "nominal") else {
                            continue;
                        };
                        if !(activity.is_finite() && activity > 0.0) {
                            continue;
                        }
                        let weight = strength / activity;
                        if let Some(entries) =
                            response.get("sensitivities").and_then(Value::as_array)
                        {
                            for s in entries {
                                let param = s.get("parameter").unwrap_or(&Value::Null);
                                let spectrum =
                                    param.get("spectrum").and_then(Value::as_u64).unwrap_or(0);
                                if spectrum != 0 {
                                    return Err(format!(
                                        "cell '{}': multi-spectrum sensitivity records are not \
                                         supported by joint export (parameter spectrum {spectrum})",
                                        cell_id(&rec)
                                    ));
                                }
                                let Some(row) = param.get("library_row").and_then(Value::as_u64)
                                else {
                                    continue;
                                };
                                if param
                                    .get("covariance_covered")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(false)
                                {
                                    selected_rows.insert(row as usize);
                                }
                                let value = f(s, "value").unwrap_or(0.0);
                                if value != 0.0 {
                                    sens.push((row as usize, weight * value));
                                }
                            }
                        }
                    }
                }
                cells.push(CellJoint {
                    photons_s: f(&emitted, "photons_s").unwrap_or(0.0),
                    record: emitted,
                    sens,
                });
                cell_line_no += 1;
            }
            Some("footer") => break,
            Some(other) => {
                return Err(format!(
                    "unexpected mesh record '{other}' on line {}",
                    line_no + 1
                ))
            }
            None => return Err(format!("line {}: missing 'record' field", line_no + 1)),
        }
    }
    if cells.len() != phis.len() {
        return Err(format!(
            "mesh carries {} cell records but the flux file carries {} cells",
            cells.len(),
            phis.len()
        ));
    }
    let _ = cell_line_no;

    // ---- joint collapse + quadratic forms ---------------------------------
    let phi_refs: Vec<&[f64]> = phis.iter().map(Vec::as_slice).collect();
    let selected: Vec<usize> = selected_rows.into_iter().collect();
    // Only the selected rows' targets enter the collapse, so only their blocks are read.
    let covered_targets: std::collections::BTreeSet<usize> = selected
        .iter()
        .filter_map(|&row| library.rows.get(row))
        .map(|row| row.target)
        .collect();
    let covariance =
        actinv_data::covariance::read_npz_targets(&covariance_ref.path, &covered_targets)?;
    let sparse =
        covariance.collapse_sparse_weighted_multi(&library, &phi_refs, &selected, &|_, _| 1.0)?;
    let n_covered = sparse
        .row_indices
        .len()
        .checked_div(phis.len())
        .unwrap_or(0);
    // row -> covered position (same ordering for every spectrum)
    let mut row_pos: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    for (i, &row) in sparse.row_indices.iter().enumerate() {
        if sparse.param_spectrum[i] == 0 {
            row_pos.insert(row, i);
        }
    }
    let n_cells = cells.len();
    let mut j = vec![0.0f64; n_covered * n_cells];
    for (c, cell) in cells.iter().enumerate() {
        let base = c * n_covered;
        for &(row, w) in &cell.sens {
            if let Some(&pos) = row_pos.get(&row) {
                j[base + pos] += w;
            }
        }
    }
    // Bucket the quadratic form by (spectrum, spectrum) → per-cell-pair
    // covariance of the photon totals; symmetric entries both stored.
    let mut cov: std::collections::BTreeMap<(usize, usize), f64> =
        std::collections::BTreeMap::new();
    for (&(l, r), &v) in &sparse.entries {
        let (sl, sr) = (sparse.param_spectrum[l], sparse.param_spectrum[r]);
        *cov.entry((sl, sr)).or_insert(0.0) += j[l] * v * j[r];
    }
    let mut var_total = 0.0f64;
    let mut cell_var = vec![0.0f64; n_cells];
    for (c, var) in cell_var.iter_mut().enumerate() {
        for c2 in 0..n_cells {
            let v = *cov.get(&(c, c2)).unwrap_or(&0.0);
            var_total += v;
            if c == c2 {
                *var = v;
            }
        }
    }
    let cell_sigma: Vec<f64> = cell_var.iter().map(|v| v.max(0.0).sqrt()).collect();
    let sigma_correlated = var_total.max(0.0).sqrt();
    let rho: Vec<Value> = (0..n_cells)
        .map(|c| {
            (0..n_cells)
                .map(|c2| {
                    if c == c2 {
                        Value::from(if cell_sigma[c] > 0.0 { 1.0 } else { 0.0 })
                    } else if cell_sigma[c] > 0.0 && cell_sigma[c2] > 0.0 {
                        Value::from(
                            *cov.get(&(c, c2)).unwrap_or(&0.0) / (cell_sigma[c] * cell_sigma[c2]),
                        )
                    } else {
                        Value::Null
                    }
                })
                .collect::<Vec<_>>()
        })
        .map(Value::from)
        .collect();

    // ---- emit -------------------------------------------------------------
    let mut out = String::new();
    out.push_str(&serde_json::to_string(&serde_json::json!({
        "record": "header",
        "schema": JOINT_SCHEMA,
        "mesh_result_sha256": mesh_sha,
        "spec_fingerprint_sha256": spec_fingerprint,
        "canonical_flux_sha256": flux_actual,
        "activation_library_sha256": lib_sha,
        "covariance_sha256": cov_sha,
        "step": step,
        "scope": {
            "channel": "cross_section_mf33 — the propagated channel per-cell bands cover",
            "joint_sensitivity": "J_{c,p} = sum_n (P_n/A_n)·s_{n,p} over banded photon nuclides",
            "sigma_correlated": "exact joint variance over covered MF33 parameters; not a bound — may fall below sigma_independent where cross-cell covariances are negative",
            "exclusions": "P20 block rules applied identically to the solve path",
            "self_shielding": "unsupported — export errors if the spec declares it",
        },
        "combination_rules": {
            "sigma_independent": "sqrt(sum sigma_i^2) — P52 bound, cells treated independent",
            "sigma_conservative": "sum sigma_i — P52 bound, full positive correlation",
            "sigma_correlated": "sqrt(J^T Sigma_joint J) — exact propagated band over covered parameters",
        }
    })).map_err(|e| e.to_string())?);
    out.push('\n');
    let mut total_photons = 0.0;
    let mut indep_sq = 0.0;
    let mut consv = 0.0;
    let mut partial_cells = 0u64;
    for (c, cell) in cells.iter().enumerate() {
        let mut record = cell.record.clone();
        record.as_object_mut().expect("cell record").insert(
            "sigma_photons_s_correlated".into(),
            Value::from(cell_sigma[c]),
        );
        out.push_str(&serde_json::to_string(&record).map_err(|e| e.to_string())?);
        out.push('\n');
        total_photons += cell.photons_s;
        if let Some(s) = f(&record, "sigma_photons_s_independent") {
            indep_sq += s * s;
        }
        if let Some(s) = f(&record, "sigma_photons_s_conservative") {
            consv += s;
        }
        if record
            .pointer("/coverage/partially_unbanded")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            partial_cells += 1;
        }
    }
    let excluded_block_keys: Vec<Value> = sparse
        .excluded_blocks
        .iter()
        .map(|b| {
            serde_json::json!({
                "target": b.target,
                "mt": b.mt,
                "mt1": b.mt1,
                "reason": b.reason,
                "measured_defect": b.measured_defect,
            })
        })
        .collect();
    out.push_str(
        &serde_json::to_string(&serde_json::json!({
            "record": "correlation",
            "cell_count": n_cells,
            "cell_sigma_correlated": cell_sigma,
            "rho": rho,
            "excluded_block_keys": excluded_block_keys,
        }))
        .map_err(|e| e.to_string())?,
    );
    out.push('\n');
    out.push_str(&serde_json::to_string(&serde_json::json!({
        "record": "footer",
        "cell_count": n_cells,
        "total_photons_s": total_photons,
        "sigma_total_independent": indep_sq.sqrt(),
        "sigma_total_conservative": consv,
        "sigma_total_correlated": sigma_correlated,
        "cells_partially_unbanded": partial_cells,
        "uncovered_rows": sparse.uncovered_rows.len(),
        "excluded_blocks": sparse.excluded_blocks.len(),
        "totals_cover": "banded contributions only; unbanded fractions are per-cell in coverage.unbanded_photon_share; correlated sigma covers the MF33 channel",
    }))
    .map_err(|e| e.to_string())?);
    out.push('\n');

    Ok((
        out,
        serde_json::json!({
            "cells": n_cells,
            "total_photons_s": total_photons,
            "sigma_total_correlated": sigma_correlated,
            "excluded_blocks": sparse.excluded_blocks.len(),
        }),
    ))
}
