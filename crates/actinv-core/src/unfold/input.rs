//! The measurement-input file: prior, foils, reaction rates and iteration controls.

use crate::spec::Material;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct InputFile {
    pub(super) format: String,
    pub(super) prior: PriorIn,
    #[serde(default)]
    pub(super) foils: Vec<FoilIn>,
    #[serde(default)]
    pub(super) reaction_rates: Vec<RateIn>,
    #[serde(default)]
    pub(super) report_bands_eV: Option<Vec<f64>>,
    #[serde(default)]
    pub(super) emit_covariance: bool,
    #[serde(default)]
    pub(super) iterations: IterationsIn,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PriorIn {
    pub(super) relative_uncertainty: UncertaintyIn,
    pub(super) correlation: Correlation,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(super) enum UncertaintyIn {
    Uniform(f64),
    PerGroup(Vec<f64>),
}

/// Correlation of the prior's ln φ between groups.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Correlation {
    /// Independent groups.
    Diagonal,
    /// ρ_gh = exp(−|u_g − u_h| / length), u the logarithm of the group's geometric-mean energy.
    LethargyExponential { length: f64 },
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FoilIn {
    pub(super) id: String,
    #[serde(default)]
    pub(super) material: Option<Material>,
    pub(super) measurements: Vec<FoilMeasurementIn>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FoilMeasurementIn {
    pub(super) nuclide: String,
    pub(super) step: usize,
    pub(super) activity_Bq_per_g: f64,
    pub(super) sigma_Bq_per_g: f64,
    #[serde(default)]
    pub(super) model_relative_uncertainty: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RateIn {
    pub(super) id: String,
    pub(super) target: String,
    pub(super) mt: i32,
    #[serde(default)]
    pub(super) product: Option<String>,
    pub(super) rate_per_atom_s: f64,
    pub(super) sigma_per_atom_s: f64,
    #[serde(default)]
    pub(super) model_relative_uncertainty: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(super) struct IterationsIn {
    pub(super) max_outer: usize,
    pub(super) max_inner: usize,
    pub(super) inner_tolerance: f64,
    pub(super) outer_tolerance: f64,
}

impl Default for IterationsIn {
    fn default() -> Self {
        Self {
            max_outer: 20,
            max_inner: 100,
            inner_tolerance: 1e-10,
            outer_tolerance: 1e-9,
        }
    }
}
