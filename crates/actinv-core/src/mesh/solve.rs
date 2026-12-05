//! Solving one cell or a batch of cells, and the workload signature that lets equal cells share a result.

use super::records::MeshCellRecord;
use super::selection::{dotted_step_paths, drop_unselected_photon_lists, lean_cell_text};
use super::{result_without_timing, MeshSpec, RebinLedger};
use crate::flux::{FluxCell, RebinResult};
use crate::run::{CellCollapse, MeshFluxOrigin, PreparedRun};
use crate::spec::{Material, Spec};
use rayon::prelude::*;
use sha2::{Digest, Sha256};

/// SHA-256 of the rebinned activation-group flux vector — the workload
/// signature. Two cells with equal rebinned flux produce equal results, so
/// the second is served from the memo rather than re-solved.
///
/// P93: when the flux channel is requested, the caller also passes the cell's
/// own (pre-rebin) source `relative_error`: two cells with equal flux but
/// different tally statistical error propagate different bands and must not
/// be deduplicated together. With `None` the digest is the pre-P93 one.
pub(super) fn flux_signature(
    flux_per_group: &[f64],
    relative_error: Option<&[f64]>,
    material_sha: &[u8; 32],
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(material_sha);
    for value in flux_per_group {
        hasher.update(value.to_le_bytes());
    }
    if let Some(errors) = relative_error {
        hasher.update([1u8]);
        for value in errors {
            hasher.update(value.to_le_bytes());
        }
    }
    hasher.finalize().into()
}

pub(super) fn material_sha256(material: &Material) -> [u8; 32] {
    let canonical = serde_json::to_vec(material).unwrap_or_default();
    Sha256::digest(&canonical).into()
}

pub(super) fn hex32(digest: &[u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Cells whose flux collapse shares one pass over the library (P81); bounds the batch buffer to
/// `COLLAPSE_BATCH_CELLS` values per library row.
pub(super) const COLLAPSE_BATCH_CELLS: usize = 16;

/// Library rows per parallel task of a batched collapse.
pub(super) const COLLAPSE_ROW_BLOCK: usize = 4096;

/// Solve the cells `to_solve` (chunk indices), in order, collapsing each batch of cells in one
/// pass over the library. Every cell's result is the same as solving it alone.
#[allow(clippy::too_many_arguments)]
pub(super) fn solve_cells(
    mesh_spec: &MeshSpec,
    prepared: &PreparedRun,
    pool: &rayon::ThreadPool,
    source_boundaries: &[f64],
    activation_boundaries: &[f64],
    rebinned: &[RebinResult],
    cell_materials: &[&Material],
    input_cells: &[FluxCell],
    to_solve: &[usize],
) -> Vec<Result<(String, usize), String>> {
    // P93: a mesh cell's flux channel uses the flux file's own (pre-rebin)
    // source groups, not `cell_spec`'s activation-group-rebinned spectrum
    // (which never carries relative_error — see `cell_spec`). Built once
    // per cell only when the channel is actually requested, so a run
    // without it is unaffected.
    let flux_channel_requested = mesh_spec
        .uncertainty
        .as_ref()
        .is_some_and(|options| options.channels.iter().any(|name| name == "flux"));
    let mut solved = Vec::with_capacity(to_solve.len());
    for batch in to_solve.chunks(COLLAPSE_BATCH_CELLS) {
        let specs: Vec<Spec> = batch
            .iter()
            .map(|&index| {
                mesh_spec.cell_spec(
                    activation_boundaries.to_vec(),
                    rebinned[index].flux_per_group.clone(),
                    cell_materials[index],
                )
            })
            .collect();
        let fluxes: Vec<Vec<f64>> = specs.iter().map(Spec::flux_ascending).collect();
        let phis: Vec<&[f64]> = fluxes.iter().map(Vec::as_slice).collect();
        let rows = prepared.library_row_count();
        // A lone cell gains nothing from a shared pass (the pass costs a fixed number of lanes),
        // so it keeps the ordinary per-row collapse; the result is the same either way.
        let batch_worthwhile = phis.len() >= 2;
        let mut values = vec![0.0f64; rows * phis.len() * usize::from(batch_worthwhile)];
        let batched = batch_worthwhile
            && pool.install(|| {
                values
                    .par_chunks_mut(COLLAPSE_ROW_BLOCK * phis.len())
                    .enumerate()
                    .map(|(block, out)| {
                        let start = block * COLLAPSE_ROW_BLOCK;
                        let end = (start + COLLAPSE_ROW_BLOCK).min(rows);
                        prepared.collapse_rows_batched(&phis, start..end, out)
                    })
                    .collect::<Vec<bool>>()
                    .into_iter()
                    .all(|done| done)
            });
        let results: Vec<Result<(String, usize), String>> = pool.install(|| {
            batch
                .par_iter()
                .enumerate()
                .map(|(slot, &index)| {
                    let cell = batched.then_some(CellCollapse {
                        phi: phis[slot],
                        values: &values,
                        stride: phis.len(),
                        offset: slot,
                    });
                    let flux_origin = flux_channel_requested.then(|| MeshFluxOrigin {
                        source_boundaries_eV: source_boundaries,
                        source_flux_per_group: &input_cells[index].flux_per_group,
                        source_relative_error: input_cells[index].relative_error.as_deref(),
                    });
                    solve_result(
                        mesh_spec,
                        prepared,
                        &specs[slot],
                        cell,
                        flux_origin,
                        &input_cells[index].id,
                    )
                })
                .collect()
        });
        solved.extend(results);
    }
    solved
}

pub(super) fn solve_result(
    mesh_spec: &MeshSpec,
    prepared: &PreparedRun,
    spec: &Spec,
    cell: Option<CellCollapse<'_>>,
    flux_origin: Option<MeshFluxOrigin<'_>>,
    cell_id: &str,
) -> Result<(String, usize), String> {
    spec.validate()
        .map_err(|error| format!("cell '{cell_id}': {error}"))?;
    let mut result = prepared
        .run_with_collapse_and_flux_origin(spec, "mesh", cell, flux_origin)
        .map_err(|error| format!("cell '{cell_id}': {error}"))?;
    let step_paths = mesh_spec
        .cell_result_fields
        .as_deref()
        .map(dotted_step_paths)
        .unwrap_or_default();
    if !step_paths.is_empty() {
        // P90 lean route: no whole-`RunResult` `Value` is ever built.
        drop_unselected_photon_lists(&mut result, &step_paths);
        let pruned = result.pruned_states;
        let top_fields: Vec<&str> = mesh_spec
            .cell_result_fields
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .filter(|field| !field.starts_with("steps."))
            .map(String::as_str)
            .collect();
        let text = lean_cell_text(&result, &top_fields, &step_paths)
            .map_err(|error| format!("cell '{cell_id}': {error}"))?;
        return Ok((text, pruned));
    }
    // Unchanged route (P82/P88): byte-for-byte identical to pre-P90 behavior
    // when `cell_result_fields` has no `steps.` entry (including `None`).
    let mut result =
        result_without_timing(result).map_err(|error| format!("cell '{cell_id}': {error}"))?;
    // The field filter may strip `pruned_states` from the emitted record;
    // the runner itself needs it, so read it before filtering.
    let pruned = result["pruned_states"]
        .as_u64()
        .ok_or_else(|| format!("cell '{cell_id}': solver result has no numeric pruned_states"))?
        as usize;
    if let Some(fields) = &mesh_spec.cell_result_fields {
        result
            .as_object_mut()
            .ok_or_else(|| format!("cell '{cell_id}': result did not serialize as an object"))?
            .retain(|key, _| fields.iter().any(|field| field == key));
    }
    let text =
        serde_json::to_string(&result).map_err(|error| format!("cell '{cell_id}': {error}"))?;
    Ok((text, pruned))
}

pub(super) fn cell_record(
    cell: &FluxCell,
    rebinned: &RebinResult,
    result: Box<serde_json::value::RawValue>,
    material_sha256: String,
) -> MeshCellRecord {
    MeshCellRecord {
        record: "cell",
        ordinal: cell.ordinal,
        id: cell.id.clone(),
        index: cell.index,
        bounds_cm: cell.bounds_cm,
        volume_cm3: cell.volume_cm3,
        material_sha256,
        source_relative_error: cell.relative_error.clone(),
        rebin: RebinLedger::from_result(rebinned),
        result,
    }
}
