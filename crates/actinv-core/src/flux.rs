#![allow(non_snake_case)] // JSON wire names carry their physical units (energy_boundaries_eV, volume_cm3)
//! P8 flux interchange, source readers and conservative group conversion.
//!
//! `actinv-flux-1` is newline-delimited JSON: one header, ordered cells, one footer.  The
//! reader and writer both validate the stream so a truncated file cannot be mistaken for a
//! complete transport-to-activation handoff.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod canonical;
mod fispact;
mod mcnp;
mod mctal;
mod meshtal;
mod openmc;
mod rebin;
#[cfg(test)]
mod tests;

pub(crate) use self::canonical::atomic_output;
pub use self::canonical::{sha256_file, FluxStream, MAX_IMPORTED_MESH_CELLS};
pub use self::fispact::{import_fispact, parse_fispact_fluxes_text, read_fispact_fluxes};
pub use self::mctal::import_mctal;
pub use self::meshtal::import_meshtal;
pub use self::openmc::import_openmc;
pub use self::rebin::{
    clip_spectrum_range, group_rebin_weights, rebin_equal_energy, rebin_equal_lethargy,
    ClippedSpectrum,
};

use self::canonical::*;
use self::mcnp::*;
use self::rebin::*;

const FLUX_SCHEMA: &str = "actinv-flux-1";
const FLUX_UNITS: &str = "n cm^-2 s^-1";
const PARTICLE_FLUX_UNITS: &str = "particles cm^-2 s^-1";

/// A file recorded in a flux header: its path and SHA-256.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FileProvenance {
    pub path: String,
    pub sha256: String,
}

/// The source of a canonical flux: format, path and SHA-256, plus the selector, normalization,
/// auxiliary input files and metadata of the import.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FluxSource {
    pub format: String,
    pub path: String,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub selector: BTreeMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub normalization: BTreeMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auxiliary_inputs: Vec<FileProvenance>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, serde_json::Value>,
}

/// The mesh geometry of a canonical flux: the kind, the cell counts per axis, and the axis
/// boundaries in cm.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FluxGeometry {
    pub kind: String,
    pub dimension: [usize; 3],
    pub axis_boundaries_cm: [Vec<f64>; 3],
}

/// A substituted lower energy bound: the original lower bound (zero) and the one used in its place,
/// both in eV.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EnergyFloor {
    pub original_lower_eV: f64,
    pub substituted_lower_eV: f64,
}

/// The first record of an `actinv-flux-1` file: source, energy boundaries in eV, flux units, cell
/// count, and the optional geometry and energy floor.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FluxHeader {
    pub record: String,
    pub schema: String,
    pub source: FluxSource,
    pub energy_boundaries_eV: Vec<f64>,
    pub flux_units: String,
    pub cell_count: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geometry: Option<FluxGeometry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub energy_floor: Option<EnergyFloor>,
}

/// One cell record of a canonical flux: ordinal, id, optional index, bounds in cm and volume in
/// cm^3, the flux per group, optional relative errors, and the total flux.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FluxCell {
    pub record: String,
    pub ordinal: u64,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<[usize; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds_cm: Option<[[f64; 2]; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume_cm3: Option<f64>,
    pub flux_per_group: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relative_error: Option<Vec<f64>>,
    pub flux_total: f64,
}

/// The last record of a canonical flux: the cell count and the flux summed over cells, with
/// optional volume-integrated flux and source-total check error.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FluxFooter {
    pub record: String,
    pub cell_count: u64,
    pub flux_sum_over_cells: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume_integrated_flux: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_total_checks_max_relative_error: Option<f64>,
}

/// The summary an import returns: output path and SHA-256, source SHA-256, cell and group counts,
/// and the flux summed over cells.
#[derive(Debug, Clone, Serialize)]
pub struct ImportSummary {
    pub output: String,
    pub sha256: String,
    pub source_sha256: String,
    pub cells: u64,
    pub groups: usize,
    pub flux_sum_over_cells: f64,
}

/// The result of an equal-lethargy rebin: flux per destination group, the underflow and overflow,
/// the source and destination totals, the relative closure, and whether the grids matched exactly.
#[derive(Debug, Clone, Serialize)]
pub struct RebinResult {
    pub flux_per_group: Vec<f64>,
    pub underflow: f64,
    pub overflow: f64,
    pub source_total: f64,
    pub destination_total: f64,
    pub relative_closure: f64,
    pub exact_grid: bool,
}
