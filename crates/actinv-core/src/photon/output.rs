//! Serialized photon source, dose, bremsstrahlung and diagnostics types.

use serde::{Deserialize, Serialize};

/// A photon source line: energy in eV with photons per second per gram and per second.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PhotonLineOut {
    pub energy_eV: f64,
    pub photons_s_g: f64,
    pub photons_s: f64,
}

/// A photon source group: its bounds and centroid in eV, photons per second and power, each per
/// gram and total.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PhotonGroupOut {
    pub low_eV: f64,
    pub high_eV: f64,
    pub centroid_eV: f64,
    pub photons_s_g: f64,
    pub photons_s: f64,
    pub power_W_g: f64,
    pub power_W: f64,
}

/// One of a nuclide's lines: energy in eV, the evaluated and source yields per decay, and photons
/// per second per gram.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NuclideLineOut {
    pub energy_eV: f64,
    pub evaluated_yield_per_decay: f64,
    pub source_yield_per_decay: f64,
    pub photons_s_g: f64,
}

/// One nuclide's photon source: activity in Bq/g, mean electromagnetic energy per decay, spectrum
/// normalization, photons and power, and its gamma-constant and dose figures.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NuclidePhotonOut {
    pub nuclide: String,
    pub activity_Bq_g: f64,
    pub mean_em_energy_eV_per_decay: f64,
    pub raw_spectrum_energy_eV_per_decay: f64,
    pub energy_normalization: f64,
    pub raw_photons_per_decay: f64,
    pub source_photons_per_decay: f64,
    pub source_power_W_g: f64,
    pub gamma_constant_Gy_m2_Bq_s: Option<f64>,
    pub gamma_constant_mGy_m2_GBq_h: Option<f64>,
    pub contact_gamma_air_dose_proxy_Gy_h: Option<f64>,
    /// This nuclide's share of the point-source dose; present only with `photon.point_source`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_source_gamma_air_dose_Sv_h: Option<f64>,
    /// Power (W/g) of the nuclide's X-ray spectra (STYP 9) removed from the source; present
    /// only with `photon.exclude_xrays`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excluded_xray_power_W_g: Option<f64>,
    pub lines: Vec<NuclideLineOut>,
    pub groups: Vec<PhotonGroupOut>,
}

/// Point-source dose (FISPACT-II `DOSE 2`, manual Eq. 63): the grouped photon source of the
/// step's `mass_g` of material as a point source, seen through `distance_m` of air.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PointSourceDoseOut {
    pub distance_m: f64,
    pub mass_g: f64,
    pub air_attenuation: bool,
    /// Present only when `air_attenuation` is applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub air_density_g_cm3: Option<f64>,
    /// Photon dose in air at the detector; numerically Gy/h and Sv/h coincide at unit quality factor.
    pub gamma_air_dose_Sv_h: Option<f64>,
    /// `gamma_air_dose_Sv_h / mass_g`, the FISPACT-II 1 g convention.
    pub gamma_air_dose_Sv_h_per_g: Option<f64>,
    /// Power (W) in groups whose centroid is below the response's lowest tabulated energy.
    pub subthreshold_power_W: f64,
    /// Power (W) outside the group structure or above the response's highest energy.
    pub excluded_power_W: f64,
    /// Why the dose is `null`, when it is.
    pub unavailable_reason: Option<String>,
}

/// One nuclide's bremsstrahlung photon source.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BremsstrahlungNuclideOut {
    pub nuclide: String,
    pub activity_Bq_g: f64,
    /// Beta-minus electrons per decay: the summed branching ratio of the decay modes whose
    /// RTYP carries a beta-minus electron.
    #[serde(default)]
    pub electrons_per_decay: f64,
    /// Mean energy of one beta-minus electron: the STYP=1 average energy per decay divided by
    /// `electrons_per_decay`.
    pub mean_beta_energy_eV: f64,
    pub photons_s_g: f64,
    pub power_W_g: f64,
    pub contact_gamma_air_dose_proxy_Gy_h: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_source_gamma_air_dose_Sv_h: Option<f64>,
    pub groups: Vec<PhotonGroupOut>,
}

/// A requested bremsstrahlung nuclide that could not be evaluated, and the input it lacks.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BremsstrahlungMissingInput {
    pub nuclide: String,
    pub missing: String,
}

/// FISPACT-II `BREMSSTRAHLUNG` analog (manual appendix C.7.4). Always a separate component:
/// nothing here is added into the step's decay-photon groups, powers or dose proxies.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BremsstrahlungOut {
    pub model: String,
    pub z_eff: Option<f64>,
    pub z_eff_unavailable_reason: Option<String>,
    pub groups: Vec<PhotonGroupOut>,
    pub by_nuclide: Vec<BremsstrahlungNuclideOut>,
    pub photons_s_g: f64,
    pub photons_s: f64,
    pub power_W_g: f64,
    pub power_W: f64,
    /// Energy the model emits into a group whose lower edge is 0 eV; Eq. (66) diverges there,
    /// so that group is left empty and its exact energy is reported instead.
    pub zero_lower_edge_group_power_W_g: f64,
    /// Share of the analytic emitted energy `a Z E0^2 / 2` per electron that the zero-lower-edge
    /// group holds and the grouped photons therefore lack; `None` when nothing was emitted.
    #[serde(default)]
    pub zero_lower_edge_energy_fraction: Option<f64>,
    /// Photon energy emitted into the groups plus the zero-lower-edge energy, over the analytic
    /// total `a Z E0^2 / 2` per electron. Eq. (67) gives each group's photons its bin midpoint,
    /// so this is not 1 in general: above 1 where the midpoint exceeds the photons' mean
    /// energy, below 1 where the spectrum extends past the last group. `None` when nothing was
    /// emitted.
    #[serde(default)]
    pub energy_closure: Option<f64>,
    pub contact_gamma_air_dose_proxy_Gy_h: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_source_gamma_air_dose_Sv_h: Option<f64>,
    /// False when a requested nuclide with activity lacks an input; its dose is then absent
    /// from the totals above.
    pub inputs_complete: bool,
    pub missing_inputs: Vec<BremsstrahlungMissingInput>,
    /// Requested nuclides that have no positive activity at this step.
    pub requested_nuclides_without_activity: Vec<String>,
}

/// A step's photon source: group structure and boundaries in eV, lines, groups, per-nuclide
/// sources, photon totals and power, and the dose figures.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PhotonSourceOut {
    pub group_structure: String,
    pub boundaries_eV: Vec<f64>,
    pub lines: Vec<PhotonLineOut>,
    pub groups: Vec<PhotonGroupOut>,
    pub by_nuclide: Vec<NuclidePhotonOut>,
    pub grouped_photons_s_g: f64,
    pub grouped_photons_s: f64,
    pub total_photons_s_g: f64,
    pub total_photons_s: f64,
    pub source_power_W_g: f64,
    pub source_power_W: f64,
    pub ungrouped_power_W_g: f64,
    pub unrepresented_gamma_power_W_g: f64,
    pub represented_gamma_power_fraction: f64,
    pub contact_gamma_air_dose_proxy_Gy_h: Option<f64>,
    pub dose_response_power_coverage: Option<f64>,
    /// Power (W/g) in groups whose centroid lies below the response's lowest tabulated energy.
    /// It is omitted from the proxy; present only when non-zero.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub dose_response_subthreshold_power_W_g: f64,
    /// FISPACT-II `DOSE 2` analog; present only with `photon.point_source`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_source_dose: Option<PointSourceDoseOut>,
    /// FISPACT-II `BREMSSTRAHLUNG` analog; present only with `photon.bremsstrahlung`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bremsstrahlung: Option<BremsstrahlungOut>,
    /// Power (W/g) of nuclides without a photon spectrum that `photon.missing_spectra: "estimate"`
    /// placed in the groups; included in `source_power_W_g`, not in `unrepresented_gamma_power_W_g`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_gamma_power_W_g: Option<f64>,
    /// Power (W/g) of the X-ray spectra removed by `photon.exclude_xrays`; not counted as
    /// unrepresented and not in `source_power_W_g`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excluded_xray_power_W_g: Option<f64>,
    /// The estimated nuclides and the range of each dose; present only with
    /// `photon.missing_spectra: "estimate"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_spectra: Option<EstimatedSpectraOut>,
}

/// One linear dose quantity of an estimated nuclide: the estimate and the bounds that hold for
/// any spectrum with the nuclide's power below its energy cap.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DoseRange {
    pub estimate: f64,
    pub lower: f64,
    pub upper: f64,
    /// This nuclide's share of the step's estimated dose; set when the step estimate exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share_of_step_estimate: Option<f64>,
}

/// A nuclide whose photon spectrum was estimated from its mean electromagnetic energy.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EstimatedNuclideOut {
    pub nuclide: String,
    pub activity_Bq_g: f64,
    pub mean_em_energy_eV_per_decay: f64,
    /// Class of the decay mode with the largest summed branching ratio.
    pub decay_mode: String,
    /// E_max before the Q-value cap.
    pub e_max_manual_eV: f64,
    pub e_max_eV: f64,
    /// Largest Q-value among the modes with positive branching, when one is positive.
    pub q_cap_eV: Option<f64>,
    /// Upper energy of the dose bounds: `q_cap_eV`, else the top of the group structure.
    pub e_cap_eV: f64,
    pub photons_per_decay: f64,
    pub photons_s_g: f64,
    pub power_W_g: f64,
    /// Power (W/g) of the estimate below or above the group structure.
    pub ungrouped_power_W_g: f64,
    pub groups: Vec<PhotonGroupOut>,
    pub contact_gamma_air_dose_proxy_Gy_h: Option<DoseRange>,
    /// Present only with `photon.point_source`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_source_gamma_air_dose_Sv_h: Option<DoseRange>,
}

/// One dose quantity of a step: the value from evaluated spectra alone, the estimate that adds
/// the estimated nuclides, and bounds that add each nuclide's lower or upper bound.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DoseBoundsOut {
    pub represented_only: Option<f64>,
    pub estimate: Option<f64>,
    pub lower: Option<f64>,
    pub upper: Option<f64>,
    /// Estimated nuclides' part of `estimate`.
    pub estimated_share: Option<f64>,
    pub unavailable_reason: Option<String>,
}

/// The estimated-spectra block of a step: the model, its exponent, dose bounds and per-nuclide
/// estimates.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EstimatedSpectraOut {
    pub model: String,
    pub exponent_a: f64,
    pub contact_gamma_air_dose_proxy_Gy_h: DoseBoundsOut,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_source_gamma_air_dose_Sv_h: Option<DoseBoundsOut>,
    pub by_nuclide: Vec<EstimatedNuclideOut>,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// How one nuclide's spectrum was rescaled to its mean electromagnetic energy: raw energy per decay
/// in eV, the closure and the source scale.
#[derive(Clone, Debug, Serialize)]
pub struct NormalizationDiagnostic {
    pub nuclide: String,
    pub raw_energy_eV_per_decay: f64,
    pub mean_em_energy_eV_per_decay: f64,
    pub relative_raw_closure: f64,
    pub source_scale: f64,
}

/// A nuclide with electromagnetic energy but no photon spectrum: its activity in Bq/g and the power
/// left out in W/g.
#[derive(Clone, Debug, Serialize)]
pub struct MissingSpectrumDiagnostic {
    pub nuclide: String,
    pub activity_Bq_g: f64,
    pub unrepresented_power_W_g: f64,
}

/// A nuclide whose missing spectrum `photon.missing_spectra: "estimate"` replaced by an estimate.
#[derive(Clone, Debug, Serialize)]
pub struct EstimatedSpectrumDiagnostic {
    pub nuclide: String,
    pub activity_Bq_g: f64,
    pub estimated_power_W_g: f64,
    pub decay_mode: String,
    pub e_max_manual_eV: f64,
    pub e_max_eV: f64,
    pub q_cap_eV: Option<f64>,
}

/// The photon diagnostics of a step: normalized and missing spectra, estimated and excluded powers,
/// group underflow and overflow, and response coverage.
#[derive(Clone, Debug, Default, Serialize)]
pub struct PhotonDiagnostics {
    pub energy_normalized_spectra: Vec<NormalizationDiagnostic>,
    pub nuclides_with_em_energy_but_no_photon_spectrum: Vec<MissingSpectrumDiagnostic>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub nuclides_with_estimated_photon_spectrum: Vec<EstimatedSpectrumDiagnostic>,
    #[serde(skip_serializing_if = "is_zero")]
    pub estimated_gamma_power_W_g: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub excluded_xray_power_W_g: f64,
    pub group_underflow_photons_s_g: f64,
    pub group_overflow_photons_s_g: f64,
    pub group_underflow_power_W_g: f64,
    pub group_overflow_power_W_g: f64,
    pub response_excluded_power_W_g: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub response_subthreshold_power_W_g: f64,
    pub response_missing_elements: Vec<String>,
}
