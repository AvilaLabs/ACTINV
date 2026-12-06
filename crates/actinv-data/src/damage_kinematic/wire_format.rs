//! Table-2 wire format shared with the reader in actinv-core.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------------------------------------
// Table-2 wire format (shared by the writer here and the reader in actinv-core)
// ---------------------------------------------------------------------------------------------------------

/// Citation, edition and URL of the source a Table-2 damage table was built from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table2Source {
    pub citation: String,
    pub edition: String,
    pub url: String,
}

/// A file that went into a Table-2 damage table, with its path and SHA-256.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table2File {
    pub path: String,
    pub sha256: String,
}

/// An evaluation whose processing failed under `--continue-on-error`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table2Failed {
    pub file: String,
    pub sha256: String,
    pub error: String,
}

/// The arc-dpa constants `b` and `c` of one element, with the displacement energy (eV) of the paper's fit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table2ArcParameter {
    pub b: f64,
    pub c: f64,
    /// The displacement energy of the paper's fit, for comparison with the build value.
    pub reference_displacement_energy_eV: f64,
}

/// The arc-dpa parameters of the elements a cited paper covers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table2Arc {
    pub citation: String,
    /// Element symbol -> constants; elements the paper does not cover are absent.
    pub parameters: BTreeMap<String, Table2ArcParameter>,
}

/// The displacement energies (eV) a Table-2 table was built with, and the arc-dpa constants for comparison.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table2Displacement {
    /// Element symbol -> the displacement energy `E_d` (eV) the recoil integrals were built with.
    pub displacement_energy_eV: BTreeMap<String, f64>,
    pub arc_dpa: Table2Arc,
}

/// One target's Table-2 damage row: damage energy (barn eV per group) by channel, uncovered terms and
/// displacement counts (barn per group).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table2Row {
    /// Total damage energy production (barn eV per group): `elastic + inelastic + disappearance`.
    pub damage_energy_barn_eV: Vec<f64>,
    pub elastic: Vec<f64>,
    /// MT=51-91.
    pub inelastic: Vec<f64>,
    /// MT=102-120 and 600-849.
    pub disappearance: Vec<f64>,
    pub uncovered_xs_barn: Vec<f64>,
    pub uncovered_damage_upper_barn_eV: Vec<f64>,
    /// Exact-NRT displacements times barn per group at the element's `E_d`.
    pub displacement_nrt_barn: Vec<f64>,
    /// arc-dpa displacements times barn per group; absent for elements without published constants.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub displacement_arc_barn: Option<Vec<f64>>,
    /// Covered and uncovered channels and the treatments used (informational).
    #[serde(default)]
    pub channels: serde_json::Value,
}

/// A Table-2 damage table as written to and read from JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamageTable2 {
    pub format: String,
    pub source: Table2Source,
    pub projectile: String,
    pub group_structure: String,
    pub boundaries_eV: Vec<f64>,
    pub units: String,
    #[serde(default)]
    pub temperature_K: Option<f64>,
    pub method: String,
    #[serde(default)]
    pub files: Vec<Table2File>,
    /// Evaluations with no damage row (no MT=2 cross section).
    #[serde(default)]
    pub uncovered: Vec<String>,
    /// Evaluations skipped under `--continue-on-error`, sorted by file; absent when none failed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<Table2Failed>,
    pub displacement: Table2Displacement,
    #[serde(default)]
    pub model: serde_json::Value,
    pub targets: BTreeMap<String, Table2Row>,
}
