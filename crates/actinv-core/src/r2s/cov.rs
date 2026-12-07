//! Photon-source covariance in factored form (`actinv-r2s-cov-1`).

use super::*;
use actinv_data::covariance::SparseJointCollapse;
use serde_json::Map;
use std::collections::{BTreeMap, BTreeSet};

// ---------------------------------------------------------------------------
// A1 — `actinv-r2s-cov-1`: the photon-source covariance in factored form.
//
// Over (region c, photon group g) the first-order source covariance is
//
//     C_S = sum_k L_k L_k^T  +  blockdiag_c( sum_j M_{c,j} M_{c,j}^T )
//
// with `dS_{c,g}/dp = sum_n (P_{c,n,g}/A_{c,n}) · dA_{c,n}/dp` (the photon
// yields per decay are constants, so a nuclide's group spectrum scales with
// its activity). Shared columns `L_k` carry the nuclear-data channels, which
// every region sees; independent columns `M_{c,j}` carry each region's own
// flux-tally noise. A consumer forms, for any dose response R[c][g],
//
//     Var(D) = R^T C_S R + sum_c S_c^2 sigma_{R,c}^2 .
//
// Nothing here is new physics: the sensitivities are the ones the mesh run
// already recorded per activity response.
// ---------------------------------------------------------------------------

const COV_SCHEMA: &str = "actinv-r2s-cov-1";
/// Largest dense (region, group) block the MF=33 factorization will form.
const COV_DENSE_CAP: usize = 5000;
/// Pivoted-Cholesky stops when the largest remaining diagonal falls below
/// this fraction of the largest initial one; the dropped trace is reported.
const COV_RANK_TOL: f64 = 1.0e-12;

/// One region's source and scaled sensitivity vectors over the photon groups.
struct CovCell {
    id: String,
    ordinal: u64,
    index: Value,
    volume_cm3: Value,
    t_s: Option<f64>,
    boundaries: Vec<f64>,
    /// S[g]: photons/s of the whole region in each photon group.
    mean: Vec<f64>,
    /// Source in nuclides carrying no usable activity response.
    unbanded_photons_s: f64,
    /// library row -> dS[g]/d(one-group barns) for covariance-covered rows.
    mf33: BTreeMap<usize, Vec<f64>>,
    /// decay constant of nuclide -> dS[g]/dlambda · sigma_lambda.
    decay: BTreeMap<String, Vec<f64>>,
    /// "parent>product" -> dS[g]/dy · sigma_y.
    yields: BTreeMap<String, Vec<f64>>,
    /// source neutron group j -> dS[g]/dln(phi_j) · e_j.
    flux: BTreeMap<usize, Vec<f64>>,
}

fn group_rates(groups: Option<&Value>) -> Vec<f64> {
    groups
        .and_then(Value::as_array)
        .map(|gs| {
            gs.iter()
                .map(|g| f(g, "photons_s").unwrap_or(0.0))
                .collect()
        })
        .unwrap_or_default()
}

fn axpy(dst: &mut [f64], w: &[f64], k: f64) {
    for (d, x) in dst.iter_mut().zip(w) {
        *d += x * k;
    }
}

fn response_entries<'a>(response: &'a Value, key: &str) -> &'a [Value] {
    response
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// Pivoted Cholesky of a symmetric positive-semidefinite `n x n` row-major
/// matrix: columns `L_k` (each length `n`) with `sum_k L_k L_k^T ~= a`, and
/// the fraction of the trace left unfactored.
fn psd_factor(a: &[f64], n: usize, rel_tol: f64) -> (Vec<Vec<f64>>, f64) {
    let mut d: Vec<f64> = (0..n).map(|i| a[i * n + i]).collect();
    let trace: f64 = d.iter().map(|v| v.max(0.0)).sum();
    let max0 = d.iter().copied().fold(0.0_f64, f64::max);
    let mut done = vec![false; n];
    let mut cols: Vec<Vec<f64>> = Vec::new();
    while cols.len() < n {
        let mut pivot = usize::MAX;
        let mut best = 0.0_f64;
        for (i, &v) in d.iter().enumerate() {
            if !done[i] && v > best {
                best = v;
                pivot = i;
            }
        }
        if pivot == usize::MAX || best <= rel_tol * max0 {
            break;
        }
        let root = best.sqrt();
        let mut col = vec![0.0; n];
        for (i, ci) in col.iter_mut().enumerate() {
            let mut s = a[i * n + pivot];
            for prev in &cols {
                s -= prev[i] * prev[pivot];
            }
            *ci = s / root;
        }
        for (di, ci) in d.iter_mut().zip(&col) {
            *di -= ci * ci;
        }
        done[pivot] = true;
        cols.push(col);
    }
    let rest: f64 = (0..n).filter(|&i| !done[i]).map(|i| d[i].max(0.0)).sum();
    (cols, if trace > 0.0 { rest / trace } else { 0.0 })
}

/// Read one mesh cell record at `step` into scaled sensitivity vectors.
fn parse_cov_cell(rec: &Value, step: usize) -> Result<CovCell, String> {
    let result = rec
        .get("result")
        .ok_or("record carries no 'result' object")?;
    let step_out = result
        .get("steps")
        .and_then(Value::as_array)
        .and_then(|s| s.iter().find(|v| u64v(v, "step") == step as u64))
        .ok_or_else(|| format!("result has no step {step}"))?;
    let photon = step_out
        .get("photon_source")
        .ok_or("step carries no photon_source — run mesh with photon emission")?;
    let responses = step_out
        .pointer("/uncertainty/responses")
        .and_then(Value::as_object)
        .ok_or(
            "step carries no uncertainty responses — the covariance export requires banded runs",
        )?;
    let groups = photon
        .get("groups")
        .and_then(Value::as_array)
        .filter(|g| !g.is_empty())
        .ok_or("photon_source carries no groups")?;
    let mut boundaries: Vec<f64> = groups.iter().filter_map(|g| f(g, "low_eV")).collect();
    if let Some(high) = groups.last().and_then(|g| f(g, "high_eV")) {
        boundaries.push(high);
    }
    if boundaries.len() != groups.len() + 1 {
        return Err("photon groups carry no low_eV/high_eV bounds".into());
    }
    let ng = groups.len();
    let mean = group_rates(photon.get("groups"));

    let mut cell = CovCell {
        id: cell_id(rec),
        ordinal: u64v(rec, "ordinal"),
        index: rec.get("index").cloned().unwrap_or(Value::Null),
        volume_cm3: num(rec, "volume_cm3"),
        t_s: f(step_out, "t_s"),
        boundaries,
        mean,
        unbanded_photons_s: 0.0,
        mf33: BTreeMap::new(),
        decay: BTreeMap::new(),
        yields: BTreeMap::new(),
        flux: BTreeMap::new(),
    };
    let Some(list) = photon.get("by_nuclide").and_then(Value::as_array) else {
        return Ok(cell);
    };
    for entry in list {
        let rates = group_rates(entry.get("groups"));
        let strength: f64 = rates.iter().sum();
        if !(strength.is_finite() && strength > 0.0) {
            continue;
        }
        let name = entry
            .get("nuclide")
            .and_then(Value::as_str)
            .unwrap_or("<unnamed>");
        if rates.len() != ng {
            return Err(format!(
                "nuclide '{name}' carries {} photon groups, the aggregate carries {ng}",
                rates.len()
            ));
        }
        let response = responses.get(&format!("activity:{name}"));
        let usable = response.and_then(|r| {
            f(r, "nominal")
                .filter(|a| a.is_finite() && *a > 0.0)
                .map(|a| (r, a))
        });
        let Some((response, activity)) = usable else {
            cell.unbanded_photons_s += strength;
            continue;
        };
        // dS_g/dp = (P_g / A) · dA/dp for every channel below.
        let w: Vec<f64> = rates.iter().map(|p| p / activity).collect();

        for s in response_entries(response, "sensitivities") {
            let param = s.get("parameter").unwrap_or(&Value::Null);
            if u64v(param, "spectrum") != 0 {
                return Err(format!(
                    "cell '{}': multi-spectrum sensitivity records are not supported by the \
                     covariance export (parameter spectrum {})",
                    cell.id,
                    u64v(param, "spectrum")
                ));
            }
            let Some(row) = param.get("library_row").and_then(Value::as_u64) else {
                continue;
            };
            if !param
                .get("covariance_covered")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                continue;
            }
            let value = f(s, "value").unwrap_or(0.0);
            if value != 0.0 {
                let col = cell
                    .mf33
                    .entry(row as usize)
                    .or_insert_with(|| vec![0.0; ng]);
                axpy(col, &w, value);
            }
        }
        for s in response_entries(response, "decay_sensitivities") {
            let param = s.get("parameter").unwrap_or(&Value::Null);
            let sigma = f(param, "standard_uncertainty_s").unwrap_or(0.0);
            let value = f(s, "value").unwrap_or(0.0);
            if sigma > 0.0 && value != 0.0 {
                let key = param
                    .get("nuclide")
                    .and_then(Value::as_str)
                    .unwrap_or("<unnamed>")
                    .to_owned();
                let col = cell.decay.entry(key).or_insert_with(|| vec![0.0; ng]);
                axpy(col, &w, value * sigma);
            }
        }
        for s in response_entries(response, "yield_sensitivities") {
            let param = s.get("parameter").unwrap_or(&Value::Null);
            if u64v(param, "spectrum") != 0 {
                return Err(format!(
                    "cell '{}': multi-spectrum yield sensitivities are not supported by the \
                     covariance export",
                    cell.id
                ));
            }
            let sigma = f(param, "standard_uncertainty").unwrap_or(0.0);
            let value = f(s, "value").unwrap_or(0.0);
            if sigma > 0.0 && value != 0.0 {
                let key = format!(
                    "{}>{}",
                    param
                        .get("parent_nuclide")
                        .and_then(Value::as_str)
                        .unwrap_or("<unnamed>"),
                    param
                        .get("product_nuclide")
                        .and_then(Value::as_str)
                        .unwrap_or("<unnamed>")
                );
                let col = cell.yields.entry(key).or_insert_with(|| vec![0.0; ng]);
                axpy(col, &w, value * sigma);
            }
        }
        for s in response_entries(response, "flux_sensitivities") {
            let param = s.get("parameter").unwrap_or(&Value::Null);
            if u64v(param, "spectrum") != 0 {
                continue; // P93 propagates the base spectrum only
            }
            let e = f(param, "standard_uncertainty_relative").unwrap_or(0.0);
            let value = f(s, "value").unwrap_or(0.0);
            if e > 0.0 && value != 0.0 {
                let col = cell
                    .flux
                    .entry(u64v(param, "group") as usize)
                    .or_insert_with(|| vec![0.0; ng]);
                axpy(col, &w, value * e);
            }
        }
    }
    Ok(cell)
}

/// Stream the cell records of a mesh result (header first, footer last).
fn parse_cov_cells(text: &str, step: usize) -> Result<(Value, Vec<CovCell>), String> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header_line = lines.next().ok_or("mesh result is empty")?;
    let header: Value =
        serde_json::from_str(header_line).map_err(|e| format!("mesh header is not JSON: {e}"))?;
    if header.get("record").and_then(Value::as_str) != Some("header") {
        return Err("first mesh record is not a header".into());
    }
    let mut cells = Vec::new();
    let mut footer_seen = false;
    for line in lines {
        let rec: Value =
            serde_json::from_str(line).map_err(|e| format!("mesh record is not JSON: {e}"))?;
        match rec.get("record").and_then(Value::as_str) {
            Some("cell") => cells.push(
                parse_cov_cell(&rec, step).map_err(|e| format!("cell '{}': {e}", cell_id(&rec)))?,
            ),
            Some("footer") => {
                footer_seen = true;
                break;
            }
            Some(other) => return Err(format!("unexpected mesh record '{other}'")),
            None => return Err("mesh record is missing its 'record' field".into()),
        }
    }
    if !footer_seen {
        return Err("mesh result carries no footer — input is truncated or incomplete".into());
    }
    if cells.is_empty() {
        return Err("mesh result carries no cell records".into());
    }
    Ok((header, cells))
}

/// Shared MF=33 columns: factor `G Σ G^T` over the active (region, group)
/// pairs, where `Σ` is the joint one-group covariance of the covered rows
/// (exclusions already applied). Returns columns laid out `[cell * ng + g]`,
/// the unfactored trace fraction and the dense order used.
fn mf33_shared_columns(
    cells: &[CovCell],
    ng: usize,
    sparse: &SparseJointCollapse,
) -> Result<(Vec<Vec<f64>>, f64, usize), String> {
    let n_cells = cells.len();
    let mut slot = vec![usize::MAX; n_cells * ng];
    let mut active = 0usize;
    for (c, cell) in cells.iter().enumerate() {
        for col in cell.mf33.values() {
            for (g, &x) in col.iter().enumerate() {
                if x != 0.0 && slot[c * ng + g] == usize::MAX {
                    slot[c * ng + g] = active;
                    active += 1;
                }
            }
        }
    }
    if active == 0 {
        return Ok((Vec::new(), 0.0, 0));
    }
    if active > COV_DENSE_CAP {
        return Err(format!(
            "MF=33 factorization needs a dense {active} x {active} block; the cap is \
             {COV_DENSE_CAP} (regions x photon groups with nonzero sensitivity)"
        ));
    }
    let mut dense = vec![0.0f64; active * active];
    for (&(l, r), &v) in &sparse.entries {
        let (Some(&cl), Some(&cr)) = (sparse.param_spectrum.get(l), sparse.param_spectrum.get(r))
        else {
            continue;
        };
        if cl >= n_cells || cr >= n_cells {
            continue;
        }
        let (Some(al), Some(ar)) = (
            cells[cl].mf33.get(&sparse.row_indices[l]),
            cells[cr].mf33.get(&sparse.row_indices[r]),
        ) else {
            continue;
        };
        for (g, &x) in al.iter().enumerate() {
            if x == 0.0 {
                continue;
            }
            let a = slot[cl * ng + g];
            for (g2, &y) in ar.iter().enumerate() {
                if y == 0.0 {
                    continue;
                }
                dense[a * active + slot[cr * ng + g2]] += x * v * y;
            }
        }
    }
    // The assembled map stores both triangles; symmetrize against round-off.
    for a in 0..active {
        for b in (a + 1)..active {
            let m = 0.5 * (dense[a * active + b] + dense[b * active + a]);
            dense[a * active + b] = m;
            dense[b * active + a] = m;
        }
    }
    if dense.iter().any(|v| !v.is_finite()) {
        return Err("MF=33 source covariance block is not finite".into());
    }
    let (factors, truncated) = psd_factor(&dense, active, COV_RANK_TOL);
    let columns = factors
        .into_iter()
        .map(|small| {
            let mut full = vec![0.0; n_cells * ng];
            for (i, &s) in slot.iter().enumerate() {
                if s != usize::MAX {
                    full[i] = small[s];
                }
            }
            full
        })
        .collect();
    Ok((columns, truncated, active))
}

fn rows_of(flat: &[f64], ng: usize) -> Vec<Vec<f64>> {
    flat.chunks(ng).map(<[f64]>::to_vec).collect()
}

fn to_line(v: &Value) -> Result<String, String> {
    let mut s = serde_json::to_string(v).map_err(|e| e.to_string())?;
    s.push('\n');
    Ok(s)
}

/// Assemble the document from parsed cells. `requested` names the propagated
/// channels; `sparse` is the joint MF=33 collapse when that channel is on.
fn build_cov_document(
    cells: &[CovCell],
    step: usize,
    mut header: Map<String, Value>,
    requested: &[&str],
    sparse: Option<&SparseJointCollapse>,
) -> Result<(String, Value), String> {
    let n_cells = cells.len();
    let first = cells.first().ok_or("no cells")?;
    let ng = first.mean.len();
    for cell in cells {
        if cell.boundaries != first.boundaries {
            return Err(format!(
                "cell '{}' has a photon group structure different from cell '{}'",
                cell.id, first.id
            ));
        }
    }
    let on = |name: &str| requested.contains(&name);

    // ---- shared columns ---------------------------------------------------
    let mut shared: Vec<(String, &'static str, Vec<f64>)> = Vec::new();
    let mut mf33_info = Value::Null;
    if on("cross_section_mf33") {
        let sparse = sparse.ok_or("MF=33 requested without a covariance collapse")?;
        let (cols, truncated, dense_order) = mf33_shared_columns(cells, ng, sparse)?;
        mf33_info = serde_json::json!({
            "representation": "pivoted-Cholesky factor of G Sigma G^T over the active (region, group) pairs; columns are uncorrelated",
            "dense_order": dense_order,
            "rank": cols.len(),
            "truncated_trace_fraction": truncated,
            "rank_tolerance": COV_RANK_TOL,
            "uncovered_rows": sparse.uncovered_rows.len(),
            "excluded_blocks": sparse.excluded_blocks.len(),
        });
        for (k, col) in cols.into_iter().enumerate() {
            shared.push((format!("mf33:factor:{k}"), "cross_section_mf33", col));
        }
    }
    let mut shared_param_counts = (0usize, 0usize);
    for (on_channel, channel, tag) in [
        (on("decay_constants"), "decay_constants", "decay"),
        (on("fission_yields"), "fission_yields", "yield"),
    ] {
        if !on_channel {
            continue;
        }
        let mut by_key: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for (c, cell) in cells.iter().enumerate() {
            let source = if tag == "decay" {
                &cell.decay
            } else {
                &cell.yields
            };
            for (key, col) in source {
                let dst = by_key
                    .entry(key.clone())
                    .or_insert_with(|| vec![0.0; n_cells * ng]);
                dst[c * ng..(c + 1) * ng].copy_from_slice(col);
            }
        }
        if tag == "decay" {
            shared_param_counts.0 = by_key.len();
        } else {
            shared_param_counts.1 = by_key.len();
        }
        for (key, col) in by_key {
            shared.push((format!("{tag}:{key}"), channel, col));
        }
    }

    // ---- independent per-region flux blocks -------------------------------
    struct Indep {
        columns: Vec<Vec<f64>>,
        neutron_groups: usize,
        truncated: f64,
    }
    let mut indep: Vec<Indep> = Vec::with_capacity(n_cells);
    if on("flux") {
        for cell in cells {
            let mut block = vec![0.0f64; ng * ng];
            for m in cell.flux.values() {
                for (a, &x) in m.iter().enumerate() {
                    if x == 0.0 {
                        continue;
                    }
                    for (b, &y) in m.iter().enumerate() {
                        block[a * ng + b] += x * y;
                    }
                }
            }
            let (columns, truncated) = psd_factor(&block, ng, COV_RANK_TOL);
            indep.push(Indep {
                columns,
                neutron_groups: cell.flux.len(),
                truncated,
            });
        }
    }

    // ---- totals (a cheap self-check for consumers) -------------------------
    let total_photons: f64 = cells.iter().map(|c| c.mean.iter().sum::<f64>()).sum();
    let var_shared: f64 = shared
        .iter()
        .map(|(_, _, col)| col.iter().sum::<f64>().powi(2))
        .sum();
    let var_indep: f64 = indep
        .iter()
        .flat_map(|i| i.columns.iter())
        .map(|col| col.iter().sum::<f64>().powi(2))
        .sum();

    // ---- channel ledger ----------------------------------------------------
    let mut channels: Vec<Value> = Vec::new();
    let mut missing: Vec<Value> = Vec::new();
    for name in [
        "cross_section_mf33",
        "decay_constants",
        "fission_yields",
        "flux",
    ] {
        if !on(name) {
            missing.push(serde_json::json!({
                "channel": name,
                "reason": "not requested in the mesh spec's uncertainty.channels",
            }));
            continue;
        }
        let entry = match name {
            "cross_section_mf33" => serde_json::json!({
                "channel": name, "block": "shared", "detail": mf33_info,
            }),
            "decay_constants" => serde_json::json!({
                "channel": name, "block": "shared",
                "parameters": shared_param_counts.0,
                "representation": "one column per radioactive nuclide with a half-life uncertainty (diagonal)",
            }),
            "fission_yields" => serde_json::json!({
                "channel": name, "block": "shared",
                "parameters": shared_param_counts.1,
                "representation": "one column per (parent, product) independent yield with a DY uncertainty (diagonal)",
            }),
            _ => serde_json::json!({
                "channel": name, "block": "independent",
                "representation": "per region, pivoted-Cholesky factor of the photon-group block sum_j M_j M_j^T over the source neutron groups j (independent between groups and regions)",
                "regions_with_sensitivities": cells.iter().filter(|c| !c.flux.is_empty()).count(),
            }),
        };
        channels.push(entry);
    }
    missing.push(serde_json::json!({
        "channel": "photon_emission_data",
        "reason": "photon yields per decay carry no published covariance; the group spectrum of each nuclide is nominal",
    }));

    let regions: Vec<Value> = cells
        .iter()
        .map(|c| {
            serde_json::json!({
                "ordinal": c.ordinal, "id": c.id, "index": c.index, "volume_cm3": c.volume_cm3,
            })
        })
        .collect();

    header.insert("record".into(), "header".into());
    header.insert("schema".into(), COV_SCHEMA.into());
    header.insert("step".into(), step.into());
    header.insert("step_t_s".into(), Value::from(first.t_s));
    header.insert("n_regions".into(), n_cells.into());
    header.insert("n_groups".into(), ng.into());
    header.insert("group_bounds_eV".into(), first.boundaries.clone().into());
    header.insert(
        "units".into(),
        serde_json::json!({
            "mean": "photons/s of the whole region per photon group (export-r2s groups[].photons_s)",
            "shared_columns": "photons/s; one-sigma shift of the group source per unit standard deviation of the column's parameter",
            "independent_columns": "photons/s; same convention, per region",
        }),
    );
    header.insert(
        "covariance_form".into(),
        serde_json::json!({
            "C_S": "sum_k L_k L_k^T + blockdiag_c(sum_j M_{c,j} M_{c,j}^T); L_k[c][g] from 'shared' records, M_{c,j}[g] from 'independent' records",
            "dose_variance": "Var(D) = R^T C_S R + sum_c S_c^2 sigma_{R,c}^2, R[c][g] the dose per source photon born in region c, group g",
            "sensitivity": "dS[c][g]/dp = sum_n (P_{c,n,g}/A_{c,n}) dA_{c,n}/dp, first order, photon yields per decay held constant",
        }),
    );
    header.insert("channels".into(), channels.into());
    header.insert("channels_missing".into(), missing.into());

    let mut out = String::new();
    out.push_str(&to_line(&Value::Object(header))?);
    let mean_rows: Vec<Vec<f64>> = cells.iter().map(|c| c.mean.clone()).collect();
    let unbanded: Vec<f64> = cells.iter().map(|c| c.unbanded_photons_s).collect();
    out.push_str(&to_line(&serde_json::json!({
        "record": "mean",
        "regions": regions,
        "S": mean_rows,
        "unbanded_photons_s": unbanded,
    }))?);
    for (label, channel, col) in &shared {
        out.push_str(&to_line(&serde_json::json!({
            "record": "shared",
            "label": label,
            "channel": channel,
            "column": rows_of(col, ng),
        }))?);
    }
    for (cell, block) in cells.iter().zip(&indep) {
        out.push_str(&to_line(&serde_json::json!({
            "record": "independent",
            "ordinal": cell.ordinal,
            "id": cell.id,
            "channel": "flux",
            "neutron_groups_used": block.neutron_groups,
            "truncated_trace_fraction": block.truncated,
            "columns": block.columns,
        }))?);
    }
    let indep_columns: usize = indep.iter().map(|i| i.columns.len()).sum();
    out.push_str(&to_line(&serde_json::json!({
        "record": "footer",
        "n_regions": n_cells,
        "shared_columns": shared.len(),
        "independent_columns": indep_columns,
        "total_photons_s": total_photons,
        "sigma_total_shared": var_shared.sqrt(),
        "sigma_total_independent": var_indep.sqrt(),
        "totals_cover": "banded nuclides only; unbanded source is listed per region in the mean record",
    }))?);

    Ok((
        out,
        serde_json::json!({
            "regions": n_cells,
            "groups": ng,
            "shared_columns": shared.len(),
            "total_photons_s": total_photons,
            "sigma_total_shared": var_shared.sqrt(),
            "sigma_total_independent": var_indep.sqrt(),
        }),
    ))
}

/// Emit the `actinv-r2s-cov-1` document for `step`: the factored photon-source
/// covariance over (region, photon group). `mesh_bytes` is the
/// `actinv-mesh-result-1` stream; `spec_bytes` the mesh spec it was run from,
/// fingerprint-verified against the mesh header.
pub fn emit_r2s_cov(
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
            "covariance export does not yet support self-shielded runs (row_scale assumed 1.0)"
                .into(),
        );
    }
    let uncertainty = spec
        .uncertainty
        .as_ref()
        .ok_or("covariance export requires an uncertainty-banded mesh run")?;
    let (header, cells) = parse_cov_cells(text, step)?;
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
    let flux_declared = header
        .pointer("/certificate/canonical_flux/sha256_computed")
        .and_then(Value::as_str)
        .ok_or("mesh header carries no canonical flux certificate")?
        .to_owned();

    let channel_list = &uncertainty.channels;
    let wanted = |name: &str| -> bool {
        (channel_list.is_empty() && name == "cross_section_mf33")
            || channel_list.iter().any(|c| c == name)
    };
    let requested: Vec<&str> = [
        "cross_section_mf33",
        "decay_constants",
        "fission_yields",
        "flux",
    ]
    .into_iter()
    .filter(|name| wanted(name))
    .collect();

    let mut base = Map::new();
    base.insert("mesh_result_sha256".into(), mesh_sha.into());
    base.insert("spec_fingerprint_sha256".into(), spec_fingerprint.into());
    base.insert("canonical_flux_sha256".into(), flux_declared.clone().into());

    let mut sparse: Option<SparseJointCollapse> = None;
    if requested.contains(&"cross_section_mf33") {
        let activation_boundaries: Vec<f64> = header
            .get("activation_energy_boundaries_eV")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_f64).collect())
            .ok_or("mesh header carries no activation_energy_boundaries_eV")?;
        let flux_actual = sha256_file(&spec.flux.path)?;
        if !flux_actual.eq_ignore_ascii_case(&spec.flux.sha256) {
            return Err(format!(
                "flux file {} sha256 does not match the spec's declared hash",
                spec.flux.path
            ));
        }
        if !flux_actual.eq_ignore_ascii_case(&flux_declared) {
            return Err(
                "flux file does not match the mesh header's canonical_flux certificate".into(),
            );
        }
        let lib_sha = sha256_file(&spec.library.path)?;
        if let Some(declared) = &spec.library.sha256 {
            if !lib_sha.eq_ignore_ascii_case(declared) {
                return Err("activation library does not match the spec's declared hash".into());
            }
        }
        let library = actinv_data::library::read_npz(&spec.library.path)?;
        let covariance_ref = uncertainty.covariance.as_ref().ok_or(
            "MF=33 propagation requires uncertainty.covariance (flux-only mode has no MF=33 block)",
        )?;
        let cov_sha = sha256_file(&covariance_ref.path)?;
        if !cov_sha.eq_ignore_ascii_case(&covariance_ref.sha256) {
            return Err("covariance sidecar does not match the spec's declared hash".into());
        }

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
        if cells.len() != phis.len() {
            return Err(format!(
                "mesh carries {} cell records but the flux file carries {} cells",
                cells.len(),
                phis.len()
            ));
        }
        let selected_rows: BTreeSet<usize> =
            cells.iter().flat_map(|c| c.mf33.keys().copied()).collect();
        let selected: Vec<usize> = selected_rows.into_iter().collect();
        // Only the selected rows' targets enter the collapse, so only their blocks are read.
        let covered_targets: BTreeSet<usize> = selected
            .iter()
            .filter_map(|&row| library.rows.get(row))
            .map(|row| row.target)
            .collect();
        let covariance =
            actinv_data::covariance::read_npz_targets(&covariance_ref.path, &covered_targets)?;
        let phi_refs: Vec<&[f64]> = phis.iter().map(Vec::as_slice).collect();
        sparse = Some(covariance.collapse_sparse_weighted_multi(
            &library,
            &phi_refs,
            &selected,
            &|_, _| 1.0,
        )?);
        base.insert("activation_library_sha256".into(), lib_sha.into());
        base.insert("covariance_sha256".into(), cov_sha.into());
    }

    build_cov_document(&cells, step, base, &requested, sparse.as_ref())
}

#[cfg(test)]
mod tests;
