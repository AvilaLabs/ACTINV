//! The JSON-lines records a mesh run writes (header, cell, footer), the rebin ledger and the compensated totals.

use crate::flux::{FluxGeometry, FluxSource, RebinResult};
use serde::Serialize;
use std::fs::File;
use std::io::{BufWriter, Write};

#[derive(Debug, Serialize)]
pub(super) struct MeshHeader {
    pub(super) record: &'static str,
    pub(super) schema: &'static str,
    pub(super) spec_title: String,
    pub(super) cell_count: u64,
    /// Canonical hash of the mesh spec's output-determining content; binds a
    /// resumed run to the same problem.
    pub(super) spec_fingerprint_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) projectile: Option<String>,
    pub(super) flux_units: &'static str,
    pub(super) source_energy_boundaries_eV: Vec<f64>,
    pub(super) activation_energy_boundaries_eV: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) geometry: Option<FluxGeometry>,
    pub(super) certificate: MeshCertificate,
}

#[derive(Debug, Serialize)]
pub(super) struct MeshCertificate {
    pub(super) solver: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) projectile: Option<String>,
    pub(super) canonical_flux: CanonicalFluxCertificate,
    pub(super) upstream_source: FluxSource,
}

#[derive(Debug, Serialize)]
pub(super) struct CanonicalFluxCertificate {
    pub(super) path: String,
    pub(super) sha256_declared: String,
    pub(super) sha256_computed: String,
}

/// The rebin closure ledger recorded for a mesh run: source and destination totals, underflow,
/// overflow and relative closure.
#[derive(Debug, Serialize)]
pub struct RebinLedger {
    pub(super) method: &'static str,
    pub(super) source_total: f64,
    pub(super) destination_total: f64,
    pub(super) underflow: f64,
    pub(super) overflow: f64,
    pub(super) relative_closure: f64,
}

#[derive(Debug, Serialize)]
pub(super) struct MeshCellRecord {
    pub(super) record: &'static str,
    pub(super) ordinal: u64,
    pub(super) id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) index: Option<[usize; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) bounds_cm: Option<[[f64; 2]; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) volume_cm3: Option<f64>,
    /// Canonical SHA-256 of the material this cell solved with — groups
    /// cells into material classes for downstream assimilation.
    pub(super) material_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) source_relative_error: Option<Vec<f64>>,
    pub(super) rebin: RebinLedger,
    /// The cell's result text, written verbatim (P82). With `float_roundtrip`, parsing it into a
    /// `Value` and serializing again would reproduce it byte for byte, so the round trip is skipped.
    pub(super) result: Box<serde_json::value::RawValue>,
}

#[derive(Debug, Serialize)]
pub(super) struct MeshFooter {
    pub(super) record: &'static str,
    pub(super) cell_count: u64,
    pub(super) source_flux_sum_over_cells: f64,
    pub(super) destination_flux_sum_over_cells: f64,
    pub(super) underflow_sum_over_cells: f64,
    pub(super) overflow_sum_over_cells: f64,
    pub(super) max_rebin_relative_closure: f64,
    pub(super) min_pruned_states: usize,
    pub(super) max_pruned_states: usize,
    pub(super) cells_served_from_reuse: u64,
    pub(super) wall_time_s: f64,
    pub(super) cells_per_s: f64,
}

/// The summary a mesh run returns: output path, canonical flux SHA-256, cell, source-group and
/// activation-group counts, output bytes, wall time in seconds and cells per second.
#[derive(Debug, Serialize)]
pub struct MeshSummary {
    pub output: String,
    pub canonical_flux_sha256: String,
    pub cells: u64,
    pub source_groups: usize,
    pub activation_groups: usize,
    pub output_bytes: u64,
    pub wall_time_s: f64,
    pub cells_per_s: f64,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Compensated {
    pub(super) sum: f64,
    pub(super) correction: f64,
}

impl Compensated {
    pub(super) fn add(&mut self, value: f64) {
        let next = self.sum + value;
        if self.sum.abs() >= value.abs() {
            self.correction += (self.sum - next) + value;
        } else {
            self.correction += (value - next) + self.sum;
        }
        self.sum = next;
    }

    pub(super) fn total(self) -> f64 {
        self.sum + self.correction
    }
}

#[derive(Default)]
pub(super) struct MeshTotals {
    pub(super) cells: u64,
    pub(super) source: Compensated,
    pub(super) destination: Compensated,
    pub(super) underflow: Compensated,
    pub(super) overflow: Compensated,
    pub(super) max_closure: f64,
    pub(super) min_pruned: Option<usize>,
    pub(super) max_pruned: usize,
}

impl MeshTotals {
    pub(super) fn add(&mut self, rebin: &RebinLedger, pruned: usize) {
        self.cells += 1;
        self.source.add(rebin.source_total);
        self.destination.add(rebin.destination_total);
        self.underflow.add(rebin.underflow);
        self.overflow.add(rebin.overflow);
        self.max_closure = self.max_closure.max(rebin.relative_closure);
        self.min_pruned = Some(self.min_pruned.map_or(pruned, |value| value.min(pruned)));
        self.max_pruned = self.max_pruned.max(pruned);
    }
}

impl RebinLedger {
    pub(super) fn from_result(rebinned: &RebinResult) -> Self {
        Self {
            method: if rebinned.exact_grid {
                "copy"
            } else {
                "equal-flux-per-unit-lethargy"
            },
            source_total: rebinned.source_total,
            destination_total: rebinned.destination_total,
            underflow: rebinned.underflow,
            overflow: rebinned.overflow,
            relative_closure: rebinned.relative_closure,
        }
    }
}

pub(super) fn write_record(
    output: &mut BufWriter<File>,
    record: &impl Serialize,
) -> Result<(), String> {
    serde_json::to_writer(&mut *output, record).map_err(|error| error.to_string())?;
    output.write_all(b"\n").map_err(|error| error.to_string())
}
