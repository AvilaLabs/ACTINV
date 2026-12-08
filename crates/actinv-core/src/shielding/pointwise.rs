//! Pointwise cross sections of one nuclide at the run temperature, and the interpolation helpers.

use super::CHANNELS;
use actinv_data::activation::Evaluation;
use actinv_data::composition::{self, MaterialKey};
use actinv_data::groups::{GroupStructure, Tabulated};
use actinv_data::processing::{
    has_resonance_contribution, process_reaction_clipped, ZeroKClipRecord,
};
use actinv_data::resonance::{RangeData, ResonanceEvaluation};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// One nuclide's pointwise cross sections at the run temperature, linear in E between points.
#[derive(Debug, Clone)]
pub(super) struct PointwiseXs {
    pub(super) energy: Vec<f64>,
    /// Barns on `energy`, in `CHANNELS` order: total, elastic, fission, capture.
    pub(super) sigma: [Vec<f64>; 4],
    /// Resolved resonance ranges (eV), ascending and non-overlapping.
    pub(super) ranges: Vec<(f64, f64)>,
    /// Reactions whose negative 0 K values were set to zero.
    pub(super) clips: Vec<ZeroKClipRecord>,
}

/// The resolved (LRU=1) ranges of an evaluation, sorted and merged.
pub(super) fn resolved_ranges(resonance: &ResonanceEvaluation) -> Vec<(f64, f64)> {
    let mut ranges: Vec<(f64, f64)> = resonance
        .isotopes
        .iter()
        .flat_map(|isotope| &isotope.ranges)
        .filter(|range| {
            matches!(
                range.data,
                RangeData::BreitWigner(_) | RangeData::ReichMoore(_) | RangeData::RMatrixLimited(_)
            )
        })
        .map(|range| (range.energy_min, range.energy_max))
        .filter(|(low, high)| low.is_finite() && high.is_finite() && high > low)
        .collect();
    ranges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (low, high) in ranges {
        match merged.last_mut() {
            Some(last) if low <= last.1 => last.1 = last.1.max(high),
            _ => merged.push((low, high)),
        }
    }
    merged
}

/// Format tag of a pointwise table file.
const POINTWISE_FORMAT: &str = "actinv-pointwise-1";
/// Largest gap between a pointwise table's temperature and the run temperature: 1 K keeps OpenMC's 294 K
/// tables for ACTINV's 293.6 K default and refuses any table broadened for another temperature.
pub(super) const POINTWISE_TEMPERATURE_TOLERANCE_K: f64 = 1.0;

/// One reaction's clipped negative 0 K values, as a table carries them (`ZeroKClipRecord` on the wire).
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClipWire {
    mt: i32,
    points: usize,
    min_barn: f64,
    min_energy_ev: f64,
    low_ev: f64,
    high_ev: f64,
}

impl From<&ZeroKClipRecord> for ClipWire {
    fn from(record: &ZeroKClipRecord) -> Self {
        Self {
            mt: record.mt,
            points: record.points,
            min_barn: record.min_barn,
            min_energy_ev: record.min_energy_ev,
            low_ev: record.low_ev,
            high_ev: record.high_ev,
        }
    }
}

impl From<ClipWire> for ZeroKClipRecord {
    fn from(wire: ClipWire) -> Self {
        Self {
            mt: wire.mt,
            points: wire.points,
            min_barn: wire.min_barn,
            min_energy_ev: wire.min_energy_ev,
            low_ev: wire.low_ev,
            high_ev: wire.high_ev,
        }
    }
}

/// One `actinv-pointwise-1` table: a nuclide's cross sections (barns) at `temperature_K`, linear in E.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(non_snake_case)]
pub(super) struct PointwiseWire {
    format: String,
    nuclide: String,
    temperature_K: f64,
    energy_eV: Vec<f64>,
    total_b: Vec<f64>,
    elastic_b: Vec<f64>,
    /// Absent for a nuclide without fission.
    #[serde(default)]
    fission_b: Option<Vec<f64>>,
    capture_b: Vec<f64>,
    /// Free-form provenance (the library and file it came from); not read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<serde_json::Value>,
    /// The resolved resonance ranges (eV) whose groups are shielded; absent shields every group within the
    /// table's energy range, an empty list shields none. `actinv build-pointwise` writes the evaluation's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    resolved_ranges_eV: Option<Vec<[f64; 2]>>,
    /// The reactions whose negative 0 K values were set to zero when the table was built, for the ledger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    zero_k_clips: Option<Vec<ClipWire>>,
}

/// The `meta.json` of an `.npz` table: the table's scalar and structured fields; the arrays are members.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(non_snake_case)]
struct PointwiseMeta {
    format: String,
    nuclide: String,
    temperature_K: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    zero_k_clips: Option<Vec<ClipWire>>,
}

impl PointwiseWire {
    /// A table from a file's bytes: an `.npz` when they start with the ZIP magic, else JSON text. The file's
    /// extension plays no part.
    pub(super) fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if actinv_data::pointwise::is_npz(bytes) {
            Self::from_npz(bytes)
        } else {
            Self::from_json(
                std::str::from_utf8(bytes)
                    .map_err(|_| "not an .npz archive and not UTF-8 JSON text".to_owned())?,
            )
        }
    }

    pub(super) fn from_json(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|error| error.to_string())
    }

    /// The table of an `.npz` (see `actinv_data::pointwise`); `into_table` validates it as it does a JSON table.
    pub(super) fn from_npz(bytes: &[u8]) -> Result<Self, String> {
        let (meta, arrays) = actinv_data::pointwise::read_pointwise_npz(bytes)?;
        let meta: PointwiseMeta =
            serde_json::from_value(meta).map_err(|error| format!("meta.json: {error}"))?;
        Ok(Self {
            format: meta.format,
            nuclide: meta.nuclide,
            temperature_K: meta.temperature_K,
            energy_eV: arrays.energy_ev,
            total_b: arrays.total_b,
            elastic_b: arrays.elastic_b,
            fission_b: arrays.fission_b,
            capture_b: arrays.capture_b,
            source: meta.source,
            resolved_ranges_eV: arrays.resolved_ranges_ev,
            zero_k_clips: meta.zero_k_clips,
        })
    }

    /// The bytes of this table as an `.npz`, deterministic. A fission array that is all (positive) zeros is
    /// left out, since a missing one reads as zeros.
    pub(super) fn to_npz_bytes(&self) -> Result<Vec<u8>, String> {
        let meta = serde_json::to_value(PointwiseMeta {
            format: self.format.clone(),
            nuclide: self.nuclide.clone(),
            temperature_K: self.temperature_K,
            source: self.source.clone(),
            zero_k_clips: self.zero_k_clips.clone(),
        })
        .map_err(|error| error.to_string())?;
        let fission_b = self
            .fission_b
            .as_ref()
            .filter(|values| values.iter().any(|value| value.to_bits() != 0))
            .cloned();
        actinv_data::pointwise::pointwise_npz_bytes(
            &meta,
            &actinv_data::pointwise::PointwiseArrays {
                energy_ev: self.energy_eV.clone(),
                total_b: self.total_b.clone(),
                elastic_b: self.elastic_b.clone(),
                capture_b: self.capture_b.clone(),
                fission_b,
                resolved_ranges_ev: self.resolved_ranges_eV.clone(),
            },
        )
    }

    pub(super) fn into_table(self) -> Result<((i32, i32), PointwiseTable), String> {
        if self.format != POINTWISE_FORMAT {
            return Err(format!(
                "format is {:?}, expected {POINTWISE_FORMAT:?}",
                self.format
            ));
        }
        let key = match composition::material_key(&self.nuclide)? {
            MaterialKey::Nuclide { za, liso, .. } => (za, liso),
            MaterialKey::Element(_) => {
                return Err(format!(
                    "nuclide {:?} names an element, not a nuclide",
                    self.nuclide
                ))
            }
        };
        if !self.temperature_K.is_finite() || self.temperature_K <= 0.0 {
            return Err("temperature_K must be positive".into());
        }
        let n = self.energy_eV.len();
        if n < 2
            || self
                .energy_eV
                .iter()
                .any(|energy| !energy.is_finite() || *energy <= 0.0)
            || self.energy_eV.windows(2).any(|w| w[1] < w[0])
            || self.energy_eV[n - 1] <= self.energy_eV[0]
        {
            return Err(
                "energy_eV must hold at least two positive, finite, ascending energies".into(),
            );
        }
        let fission = self.fission_b.unwrap_or_else(|| vec![0.0; n]);
        let sigma = [self.total_b, self.elastic_b, fission, self.capture_b];
        for (channel, values) in CHANNELS.iter().zip(&sigma) {
            if values.len() != n {
                return Err(format!(
                    "{channel} has {} values for {n} energies",
                    values.len()
                ));
            }
            if values
                .iter()
                .any(|value| !value.is_finite() || *value < 0.0)
            {
                return Err(format!(
                    "{channel} cross sections must be finite and nonnegative"
                ));
            }
        }
        let ranges = match self.resolved_ranges_eV {
            None => vec![(self.energy_eV[0], self.energy_eV[n - 1])],
            Some(listed) => {
                let mut ranges: Vec<(f64, f64)> = Vec::with_capacity(listed.len());
                for [low, high] in listed {
                    if !low.is_finite() || !high.is_finite() || low <= 0.0 || high <= low {
                        return Err(format!(
                            "resolved_ranges_eV entry [{low}, {high}] must be finite, positive and ascending"
                        ));
                    }
                    if ranges.last().is_some_and(|previous| low < previous.1) {
                        return Err(
                            "resolved_ranges_eV must be ascending and non-overlapping".into()
                        );
                    }
                    ranges.push((low, high));
                }
                ranges
            }
        };
        let clips = self
            .zero_k_clips
            .unwrap_or_default()
            .into_iter()
            .map(ZeroKClipRecord::from)
            .collect();
        let xs = PointwiseXs {
            energy: self.energy_eV,
            sigma,
            ranges,
            clips,
        };
        Ok((key, (self.temperature_K, Arc::new(xs))))
    }
}

impl PointwiseXs {
    /// The `actinv-pointwise-1` table of these cross sections for `nuclide` at `temperature_K`, carrying the
    /// resolved ranges and clips, so reading it back gives the same `PointwiseXs`.
    pub(super) fn to_wire(
        &self,
        nuclide: String,
        temperature_K: f64,
        source: Option<serde_json::Value>,
    ) -> PointwiseWire {
        PointwiseWire {
            format: POINTWISE_FORMAT.to_owned(),
            nuclide,
            temperature_K,
            energy_eV: self.energy.clone(),
            total_b: self.sigma[0].clone(),
            elastic_b: self.sigma[1].clone(),
            fission_b: Some(self.sigma[2].clone()),
            capture_b: self.sigma[3].clone(),
            source,
            resolved_ranges_eV: Some(self.ranges.iter().map(|&(low, high)| [low, high]).collect()),
            zero_k_clips: (!self.clips.is_empty())
                .then(|| self.clips.iter().map(ClipWire::from).collect()),
        }
    }

    /// Reconstruct MT 2, 18 and 102 (resonance + MF=3 background, Doppler broadened to `temperature_K`) with
    /// the `build-library` processor on the run's group structure, and the total as the MF=3 MT 1 background
    /// plus the resonance contribution of those three channels. Without an MT 1 section the total is the sum
    /// of the three channels.
    pub(super) fn from_evaluation(
        evaluation: &Evaluation,
        resonance: &ResonanceEvaluation,
        groups: &GroupStructure,
        temperature_K: f64,
    ) -> Result<Self, String> {
        let low = groups.boundaries_ev[0];
        let high = groups.boundaries_ev[groups.boundaries_ev.len() - 1];
        let zero = Tabulated {
            interpolation: vec![(2, 2)],
            x: vec![low, high],
            y: vec![0.0, 0.0],
        };
        let background = |mt: i32| evaluation.mf3.get(&mt).unwrap_or(&zero);
        let mut channels: Vec<Tabulated> = Vec::with_capacity(3);
        let mut clips = Vec::new();
        for mt in [2, 18, 102] {
            let table = background(mt);
            channels.push(if has_resonance_contribution(resonance, mt) {
                // NJOY RECONR sets a negative resonance-range cross section to zero.
                let (reaction, clipped) =
                    process_reaction_clipped(resonance, table, groups, mt, temperature_K, 1.0)
                        .map_err(|error| format!("MT{mt} resonance processing: {error}"))?;
                clips.extend(clipped);
                reaction.table
            } else {
                table.clone()
            });
        }
        let total_background = evaluation.mf3.get(&1);
        let mut energy: Vec<f64> = groups.boundaries_ev.clone();
        for table in channels.iter().chain(total_background) {
            energy.extend(table.x.iter().copied());
        }
        for &(range_low, range_high) in &resolved_ranges(resonance) {
            energy.push(range_low);
            energy.push(range_high);
        }
        energy.retain(|e| e.is_finite() && *e >= low && *e <= high);
        energy.sort_by(f64::total_cmp);
        energy.dedup();
        let mut sigma: [Vec<f64>; 4] = Default::default();
        for &e in &energy {
            let elastic = channels[0].evaluate(e)?;
            let fission = channels[1].evaluate(e)?;
            let capture = channels[2].evaluate(e)?;
            let total = match total_background {
                // Resonance contribution of each channel = processed value minus its own MF=3 background.
                Some(table) => {
                    table.evaluate(e)?
                        + (elastic - background(2).evaluate(e)?)
                        + (fission - background(18).evaluate(e)?)
                        + (capture - background(102).evaluate(e)?)
                }
                None => elastic + fission + capture,
            };
            for (column, value) in sigma.iter_mut().zip([total, elastic, fission, capture]) {
                column.push(value.max(0.0));
            }
        }
        Ok(Self {
            energy,
            sigma,
            ranges: resolved_ranges(resonance),
            clips,
        })
    }
}

/// Linear interpolation of `y(x)` at `e`, clamped to the end values outside the grid.
pub(super) fn interpolate_clamped(x: &[f64], y: &[f64], e: f64) -> f64 {
    let upper = x.partition_point(|&point| point <= e);
    if upper == 0 {
        return y[0];
    }
    if upper >= x.len() {
        return y[x.len() - 1];
    }
    let (x0, x1) = (x[upper - 1], x[upper]);
    y[upper - 1] + (y[upper] - y[upper - 1]) * (e - x0) / (x1 - x0)
}

/// The four channels of `xs` at ascending `nodes`, as `interpolate_clamped` gives them, walking the grid once.
pub(super) fn interpolate_ascending(xs: &PointwiseXs, nodes: &[f64]) -> Vec<[f64; 4]> {
    let x = &xs.energy;
    let mut upper = nodes
        .first()
        .map_or(0, |&e| x.partition_point(|&point| point <= e));
    nodes
        .iter()
        .map(|&e| {
            while upper < x.len() && x[upper] <= e {
                upper += 1;
            }
            std::array::from_fn(|c| {
                let y = &xs.sigma[c];
                if upper == 0 {
                    y[0]
                } else if upper >= x.len() {
                    y[x.len() - 1]
                } else {
                    let (x0, x1) = (x[upper - 1], x[upper]);
                    y[upper - 1] + (y[upper] - y[upper - 1]) * (e - x0) / (x1 - x0)
                }
            })
        })
        .collect()
}

/// The integration nodes of `[low, high]`: both ends and every union-grid point strictly between, with the union
/// index of the first interior node.
pub(super) fn segment_nodes(union: &[f64], low: f64, high: f64) -> (usize, Vec<f64>) {
    let start = union.partition_point(|&e| e <= low);
    let end = union.partition_point(|&e| e < high);
    let mut nodes = Vec::with_capacity(end.saturating_sub(start) + 2);
    nodes.push(low);
    if start < end {
        nodes.extend_from_slice(&union[start..end]);
    }
    nodes.push(high);
    (start, nodes)
}

/// A supplied pointwise table: (its temperature in K, the table).
pub(super) type PointwiseTable = (f64, Arc<PointwiseXs>);
