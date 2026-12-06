//! OpenMC and MCNP source exports, including mesh sources.

use serde::Serialize;

use super::*;

fn nonzero_distribution(source: &PhotonSourceOut) -> Result<(Vec<f64>, Vec<f64>), String> {
    let mut energy = Vec::new();
    let mut weight = Vec::new();
    for g in &source.groups {
        if g.photons_s > 0.0 && g.centroid_eV > 0.0 {
            energy.push(g.centroid_eV);
            weight.push(g.photons_s);
        }
    }
    let total: f64 = weight.iter().sum();
    if total <= 0.0 {
        return Err("selected step has no decay photons inside the export group structure".into());
    }
    let omitted = (source.total_photons_s - total).abs();
    if omitted > 1e-12 * source.total_photons_s.abs().max(1.0) {
        return Err(format!(
            "selected group structure omits {:.17e} photons/s; export would not conserve source strength",
            source.total_photons_s - total
        ));
    }
    for p in &mut weight {
        *p /= total;
    }
    Ok((energy, weight))
}

/// Writes the photon source as an OpenMC source distribution, returning the text.
pub fn export_openmc(source: &PhotonSourceOut) -> Result<String, String> {
    let (energy, probability) = nonzero_distribution(source)?;
    let es = energy
        .iter()
        .map(|v| format!("{v:.17e}"))
        .collect::<Vec<_>>()
        .join(", ");
    let ps = probability
        .iter()
        .map(|v| format!("{v:.17e}"))
        .collect::<Vec<_>>()
        .join(", ");
    Ok(format!(
        "# ACTINV decay-photon source; replace the point with the P8/user spatial distribution.\n\
import openmc\n\n\
energy = openmc.stats.Discrete([{es}], [{ps}])\n\
source = openmc.IndependentSource(\n\
    space=openmc.stats.Point((0.0, 0.0, 0.0)),\n\
    energy=energy, particle=\"photon\", strength={:.17e})\n",
        source.total_photons_s
    ))
}

/// One mesh cell's contribution to a spatial photon source.
#[derive(Clone, Debug, Serialize)]
pub struct MeshPhotonCell {
    pub id: String,
    pub bounds_cm: [[f64; 2]; 3],
    pub volume_cm3: f64,
    pub strength_photons_s: f64,
    pub energy_eV: Vec<f64>,
    pub weight: Vec<f64>,
}

/// Build one cell's spatial-source fragment from its step photon source.
/// `Ok(None)` means the cell emits no photons in the export group
/// structure and contributes no source entry; other failures are hard
/// errors — the contract never silently drops a non-empty cell.
pub fn mesh_cell_from_source(
    id: String,
    bounds_cm: [[f64; 2]; 3],
    volume_cm3: f64,
    source: &PhotonSourceOut,
) -> Result<Option<MeshPhotonCell>, String> {
    if !(volume_cm3.is_finite() && volume_cm3 > 0.0) {
        return Err(format!("cell '{id}': non-positive volume"));
    }
    let mut energy = Vec::new();
    let mut weight = Vec::new();
    for g in &source.groups {
        if g.photons_s > 0.0 && g.centroid_eV > 0.0 {
            energy.push(g.centroid_eV);
            weight.push(g.photons_s);
        }
    }
    let total: f64 = weight.iter().sum();
    if total <= 0.0 {
        return Ok(None);
    }
    let omitted = (source.total_photons_s - total).abs();
    if omitted > 1e-12 * source.total_photons_s.abs().max(1.0) {
        return Err(format!(
            "cell '{id}': group structure omits {:.17e} photons/s; export would not conserve source strength",
            source.total_photons_s - total
        ));
    }
    for p in &mut weight {
        *p /= total;
    }
    Ok(Some(MeshPhotonCell {
        id,
        bounds_cm,
        volume_cm3,
        strength_photons_s: total,
        energy_eV: energy,
        weight,
    }))
}

/// Serialize one cell's source fragment: uniform-in-bounds spatial
/// distribution, line/groups energy distribution, strength in photons/s.
fn mesh_cell_fragment(cell: &MeshPhotonCell) -> Result<String, String> {
    let [x, y, z] = cell.bounds_cm;
    if !(x[0] < x[1] && y[0] < y[1] && z[0] < z[1]) {
        return Err(format!("cell '{}': degenerate bounds", cell.id));
    }
    if cell.energy_eV.is_empty() || cell.weight.is_empty() {
        return Err(format!("cell '{}': empty energy distribution", cell.id));
    }
    if !(cell.strength_photons_s.is_finite() && cell.strength_photons_s > 0.0) {
        return Err(format!("cell '{}': non-positive strength", cell.id));
    }
    let es = cell
        .energy_eV
        .iter()
        .map(|v| format!("{v:.17e}"))
        .collect::<Vec<_>>()
        .join(", ");
    let ps = cell
        .weight
        .iter()
        .map(|v| format!("{v:.17e}"))
        .collect::<Vec<_>>()
        .join(", ");
    Ok(format!(
        "sources.append(openmc.IndependentSource(\n    \
         space=openmc.stats.Box([{x0:.17e}, {y0:.17e}, {z0:.17e}], \
         [{x1:.17e}, {y1:.17e}, {z1:.17e}]),\n    \
         energy=openmc.stats.Discrete([{es}], [{ps}]),\n    \
         particle=\"photon\", strength={s:.17e}))  # cell {id}\n",
        x0 = x[0],
        y0 = y[0],
        z0 = z[0],
        x1 = x[1],
        y1 = y[1],
        z1 = z[1],
        s = cell.strength_photons_s,
        id = cell.id,
    ))
}

/// Emit a complete OpenMC spatial-source module: `sources` is a list of
/// per-cell IndependentSources whose `strength` fields carry absolute
/// photons/s (OpenMC normalizes the mixture); the absolute total is
/// recorded as TOTAL_PHOTONS_S.
pub fn export_openmc_mesh(cells: &[MeshPhotonCell]) -> Result<String, String> {
    if cells.is_empty() {
        return Err("mesh result has no photon-bearing cells to export".into());
    }
    let total: f64 = cells.iter().map(|c| c.strength_photons_s).sum();
    if !(total.is_finite() && total > 0.0) {
        return Err("mesh photon source total is zero".into());
    }
    let mut out = String::from(
        "# ACTINV spatial decay-photon source (actinv-export-openmc-mesh-1)\n\
         import openmc\n\nsources = []\n",
    );
    for cell in cells {
        out.push_str(&mesh_cell_fragment(cell)?);
    }
    out.push_str(&format!("TOTAL_PHOTONS_S = {total:.17e}\n"));
    Ok(out)
}

fn wrap_mcnp(prefix: &str, values: &[String]) -> String {
    let mut out = String::new();
    let mut line = prefix.to_owned();
    for value in values {
        if line.len() + 1 + value.len() > 78 {
            out.push_str(&line);
            out.push('\n');
            line = "     ".into();
        }
        line.push(' ');
        line.push_str(value);
    }
    out.push_str(&line);
    out.push('\n');
    out
}

/// Writes the photon source as an MCNP source distribution, returning the text.
pub fn export_mcnp(source: &PhotonSourceOut) -> Result<String, String> {
    let (energy, probability) = nonzero_distribution(source)?;
    let mev = energy
        .iter()
        .map(|v| format!("{:.17e}", v * 1e-6))
        .collect::<Vec<_>>();
    let p = probability
        .iter()
        .map(|v| format!("{v:.17e}"))
        .collect::<Vec<_>>();
    let mut out = format!(
        "c ACTINV source; replace POS with the P8/user spatial distribution.\n\
MODE P\nSDEF PAR=P POS=0 0 0 ERG=D1 WGT={:.17e}\n",
        source.total_photons_s
    );
    out.push_str(&wrap_mcnp("SI1 L", &mev));
    out.push_str(&wrap_mcnp("SP1", &p));
    Ok(out)
}
