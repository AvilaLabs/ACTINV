#![allow(non_snake_case)] // field names carry their physical units (eV), matching the JSON wire format
//! First-order MF=33 response propagation and its explicit reporting types.

use serde::Serialize;
use std::collections::BTreeMap;

/// A cross-section parameter's identity: library row, target nuclide with its ZA and LISO, MT, ZAP,
/// LFS and LMF.
#[derive(Clone, Debug, Serialize)]
pub struct SensitivityParameter {
    pub library_row: usize,
    pub target: usize,
    pub target_nuclide: String,
    #[serde(rename = "target_ZA")]
    pub target_za: i32,
    #[serde(rename = "target_LISO")]
    pub target_liso: i32,
    #[serde(rename = "MT")]
    pub mt: i32,
    #[serde(rename = "ZAP")]
    pub zap: i32,
    #[serde(rename = "LFS")]
    pub lfs: i32,
    #[serde(rename = "LMF")]
    pub lmf: i32,
    /// Which schedule spectrum this parameter's collapse belongs to: 0 is the
    /// base spectrum, higher values index the schedule's distinct step
    /// overrides. Single-spectrum runs report 0 for every parameter.
    pub spectrum: usize,
    pub collapsed_cross_section_b: f64,
    pub covariance_covered: bool,
    /// The parameter's self block was excluded under the frozen
    /// asymmetry/PSD defect rules; it contributes nothing to the variance.
    pub covariance_excluded: bool,
    /// Share of this parameter's reaction rate, under its spectrum, in energy groups the MF=33 covariance does not
    /// reach (zero variance there, as in TENDL's resonance range, whose uncertainty is MF=32). Absent when zero.
    #[serde(skip_serializing_if = "is_zero_f64")]
    pub uncovered_rate_fraction: f64,
}

/// A decay-constant uncertainty parameter (P20 G4): one radioactive nuclide's
/// `lambda = ln2 / T_half`, propagated as a diagonal (uncorrelated) variance.
#[derive(Clone, Debug, Serialize)]
pub struct DecayParameter {
    pub nuclide: String,
    #[serde(rename = "ZA")]
    pub za: i32,
    #[serde(rename = "LISO")]
    pub liso: i32,
    /// Decay constant in s^-1.
    pub lambda_s: f64,
    /// Standard uncertainty of `lambda` in s^-1, `lambda * dThalf/Thalf` from
    /// the MF=8/MT=457 LIST field; zero marks a file carrying no such field.
    pub standard_uncertainty_s: f64,
    /// Whether the evaluated decay file provides a half-life uncertainty.
    pub covered: bool,
}

/// A fission-yield uncertainty parameter (P20 G4): one (parent, product)
/// independent yield at the case's incident energy, diagonal variance.
#[derive(Clone, Debug, Serialize)]
pub struct YieldParameter {
    pub parent_nuclide: String,
    #[serde(rename = "parent_ZA")]
    pub parent_za: i32,
    #[serde(rename = "parent_LISO")]
    pub parent_liso: i32,
    pub product_nuclide: String,
    #[serde(rename = "product_ZA")]
    pub product_za: i32,
    #[serde(rename = "product_LISO")]
    pub product_liso: i32,
    /// Which schedule spectrum this parameter's parent-rate collapse belongs
    /// to: 0 is the base spectrum. Single-spectrum runs report 0.
    pub spectrum: usize,
    /// Effective independent yield at the case's incident energy.
    pub yield_value: f64,
    /// Interpolated independent-yield standard uncertainty from the MF=8/MT=454
    /// `DY` field; zero marks an entry carrying no uncertainty data.
    pub standard_uncertainty: f64,
    /// Whether the yield evaluation provides an uncertainty for this entry.
    pub covered: bool,
}

/// A P93 flux-channel uncertainty parameter: one transport-tally input
/// group's absolute flux, ln-parameterized (`s = dR/d ln(phi_g)`), with a
/// diagonal (uncorrelated) variance contribution `(s * e_g)^2`.
#[derive(Clone, Debug, Serialize)]
pub struct FluxParameter {
    /// Which schedule spectrum this group belongs to: 0 is the base
    /// spectrum. P93 propagates the base spectrum only (index 0); schedule
    /// steps that override the spectrum carry no flux-channel direction.
    pub spectrum: usize,
    /// Group index in the input group's own ascending-energy order: the
    /// spectrum's declared group order for a plain spec, or the flux file's
    /// source-group order (before rebinning) for a mesh cell.
    pub group: usize,
    pub lower_bound_eV: f64,
    pub upper_bound_eV: f64,
    /// Absolute group flux phi_g (particles cm^-2 s^-1), after any declared
    /// `total` scaling.
    pub flux_per_cm2_s: f64,
    /// Standard uncertainty e_g (relative, dimensionless).
    pub standard_uncertainty_relative: f64,
}

/// A flux-group sensitivity: the group's parameter, the response derivative with respect to
/// ln(phi_g), and its unit.
#[derive(Debug, Serialize)]
pub struct FluxSensitivityOut {
    pub parameter: FluxParameter,
    /// Response derivative with respect to ln(phi_g).
    pub value: f64,
    pub unit: String,
}

/// Per-channel uncertainty breakdown for one response band.
#[derive(Debug, Serialize)]
pub struct ChannelReport {
    pub channel: &'static str,
    /// `propagated` (variance carried into the band) or `not_evaluated`
    /// (named as uncovered by this band).
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub standard_uncertainty: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coverage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub covered_parameters: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_parameters: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<&'static str>,
}

/// A cross-section sensitivity: the parameter, the response derivative and its unit.
#[derive(Clone, Debug, Serialize)]
pub struct SensitivityOut {
    pub parameter: SensitivityParameter,
    pub value: f64,
    pub unit: String,
}

/// A decay-constant sensitivity: the parameter, the response derivative with respect to the decay
/// constant, and its unit.
#[derive(Debug, Serialize)]
pub struct DecaySensitivityOut {
    pub parameter: DecayParameter,
    /// Response derivative with respect to the decay constant.
    pub value: f64,
    pub unit: String,
}

/// A fission-yield sensitivity: the parameter, the response derivative with respect to the
/// independent yield, and its unit.
#[derive(Debug, Serialize)]
pub struct YieldSensitivityOut {
    pub parameter: YieldParameter,
    /// Response derivative with respect to the independent yield.
    pub value: f64,
    pub unit: String,
}

/// One response's uncertainty band: nominal value and unit, the MF=33 standard uncertainty, the
/// normal and conservative intervals, coverage counts, and the isomer variance shares.
#[derive(Debug, Serialize)]
pub struct ResponseUncertainty {
    pub nominal: f64,
    pub unit: String,
    pub mf33_standard_uncertainty: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relative_standard_uncertainty: Option<f64>,
    pub confidence_level: f64,
    pub normal_multiplier: f64,
    pub normal_interval: [f64; 2],
    pub cram_order_bound: f64,
    pub conservative_interval: [f64; 2],
    pub negative_variance_roundoff_removed: f64,
    pub coverage: String,
    pub covered_parameters: usize,
    pub total_parameters: usize,
    /// Covered parameters that are state-resolved (MF=10) products: they take their reaction's MF=33 covariance,
    /// fully correlated with the reaction total, and their isomer-branching (MF=40) uncertainty is not propagated,
    /// so the band's coverage is `partial`. Absent when zero.
    #[serde(skip_serializing_if = "is_zero")]
    pub parameters_from_reaction_total: usize,
    /// Covered parameters with nonzero sensitivity whose `uncovered_rate_fraction` is at least
    /// `UNCOVERED_RATE_FRACTION_LIMIT`: part of their uncertainty is outside the band, so its coverage is `partial`.
    /// Absent when zero.
    #[serde(skip_serializing_if = "is_zero")]
    pub parameters_with_uncovered_energies: usize,
    /// Largest `uncovered_rate_fraction` over the covered parameters with nonzero sensitivity. Absent when zero.
    #[serde(skip_serializing_if = "is_zero_f64")]
    pub largest_uncovered_rate_fraction: f64,
    /// Per-channel breakdown; every band names the channels it does not cover.
    pub channels: Vec<ChannelReport>,
    /// Standard uncertainty over every propagated channel, emitted only when a
    /// channel beyond `cross_section_mf33` was requested. `normal_interval` and
    /// `conservative_interval` are built on this combined variance in that case.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub combined_standard_uncertainty: Option<f64>,
    /// P63: declared unmodeled relative error u folded into
    /// `standard_uncertainty` (and the intervals) as `(u · nominal)²`. Present
    /// only when the spec declared `uncertainty.unmodeled_relative`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unmodeled_relative: Option<f64>,
    /// P63: `|nominal| · unmodeled_relative` — the absolute σ contribution
    /// of the declared unmodeled term.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unmodeled_standard_uncertainty: Option<f64>,
    /// P63: the propagated σ before the unmodeled term was folded in
    /// (`combined_standard_uncertainty`'s value at that point).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modeled_standard_uncertainty: Option<f64>,
    /// P63: raw propagated variance before the fold — emitted so the
    /// band's σ_total² = modeled_variance + unmodeled_variance is
    /// re-derivable at bit precision (a σ-level round-trip loses the
    /// last bit).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modeled_variance: Option<f64>,
    /// P63: `(unmodeled_relative · nominal)²` — the declared variance
    /// contribution folded into the band.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unmodeled_variance: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub decay_sensitivities: Vec<DecaySensitivityOut>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub yield_sensitivities: Vec<YieldSensitivityOut>,
    /// P93: flux-channel per-group sensitivities; present only when
    /// `uncertainty.channels` requests `"flux"`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub flux_sensitivities: Vec<FluxSensitivityOut>,
    /// P93: `sum_g |s_g| * e_g`, an upper bound on the flux channel's
    /// standard uncertainty under any correlation between groups. Present
    /// only when the flux channel is propagated.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flux_fully_correlated_bound: Option<f64>,
    pub sensitivities: Vec<SensitivityOut>,
    /// P50 value-of-information table; present only when the spec requested
    /// `uncertainty.voi`. Absence is byte-identical to pre-P50 output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voi: Option<VoiReport>,
    /// P58 isomer-resolved variance partition; present only when the spec
    /// requests `uncertainty.isomer`. Absence is byte-identical to pre-P58
    /// output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isomer: Option<IsomerReport>,
    /// P60 measurement-design report; present only when the spec requests
    /// `uncertainty.design`. Absence is byte-identical to pre-P60 output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub design: Option<DesignReport>,
}

/// P58: variance-share partition of one response band by isomer-channel class.
/// Shares use the identical `variance_share / total_propagated_variance`
/// convention as `voi`; null when the total is zero or nonfinite.
#[derive(Debug, Serialize)]
pub struct IsomerReport {
    /// Fractions of the propagated variance by parameter class. Sums to 1
    /// (within fp round-off) when the total variance is finite and positive.
    pub variance_shares: IsomerVarianceShares,
    /// Ranked isomer-class parameters by |variance_share| descending.
    pub top_isomer_channels: Vec<IsomerChannelEntry>,
    /// The variance the emitted band was built on — same convention as `voi`.
    pub total_propagated_variance: f64,
}

/// The shares of the band's variance carried by isomer-product channels, isomer-target channels,
/// isomer decay constants and ground-state channels, with the L2 sensitivity of the uncovered
/// parameters.
#[derive(Debug, Serialize)]
pub struct IsomerVarianceShares {
    /// MF=33 parameters producing an excited residual state (LFS > 0), plus
    /// covered fission-yield parameters whose product is an isomer.
    pub isomer_product_channels: Option<f64>,
    /// MF=33 parameters on isomeric targets (target_LISO > 0) not already
    /// counted as isomer-product channels.
    pub isomer_target_channels: Option<f64>,
    /// Covered decay-constant parameters on isomeric nuclides (liso > 0).
    pub isomer_decay_constants: Option<f64>,
    /// All remaining covered parameters (ground-state xs, decay and yield).
    pub ground_channels: Option<f64>,
    /// sqrt(Σ s_i²) over parameters with sensitivity but no covariance
    /// coverage — a magnitude proxy, not a variance share.
    pub unranked_l2_sensitivity: f64,
}

/// One ranked isomer-channel parameter.
#[derive(Debug, Serialize)]
pub struct IsomerChannelEntry {
    /// Human-readable channel label, e.g. `W186 MT=16 -> W185[lfs=1]` or
    /// `W185m1 lambda`.
    pub channel_label: String,
    /// `cross_section_mf33`, `decay_constants` or `fission_yields`.
    pub channel: &'static str,
    /// The channel's parameter record, serialized as emitted elsewhere.
    pub parameter: serde_json::Value,
    pub sensitivity: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub standard_uncertainty: Option<f64>,
    pub variance_share: f64,
    pub share_fraction: Option<f64>,
}

/// Step-level pathway aggregation by isomer product (P58). Emitted only when
/// `uncertainty.isomer` is requested; `status` names why a share may be absent.
#[derive(Debug, Serialize)]
pub struct IsomerPathwayShare {
    /// `emitted` when pathway attribution exists for this step, else
    /// `unavailable` with a named `reason`.
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub atoms_through_isomer_products_per_g: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub top_isomer_products: Vec<IsomerPathwayProduct>,
}

/// One isomer product on the pathway: its first product, atoms per gram, and its share of the
/// isomer flow.
#[derive(Debug, Serialize)]
pub struct IsomerPathwayProduct {
    pub first_product: String,
    pub atoms_per_g: f64,
    pub share_of_isomer_flow: f64,
}

/// P60 measurement-design report for one response band: what a perfect
/// measurement of each candidate would remove. Under correlation this is a
/// Schur-complement quantity, not the marginal variance share — the two
/// coincide only on diagonal (uncorrelated) channels.
#[derive(Debug, Serialize)]
pub struct DesignReport {
    /// The variance the emitted band was built on — same convention as `voi`.
    pub total_propagated_variance: f64,
    /// Ranked single-parameter measurements by `variance_reduction`
    /// descending. MF=33 rows: `(Σ·s)_i^2 / Σ_ii`. Diagonal channels:
    /// `(s_i·σ_i)^2` (identical to the marginal share — no conditioning
    /// structure exists).
    pub top_parameters: Vec<DesignParameterEntry>,
    /// Ranked reaction-block measurements (MF=33 parameters grouped by
    /// target and MT): `variance_reduction` = `(Σ·s)_Bᵀ Σ_BB⁻¹ (Σ·s)_B`.
    pub top_reactions: Vec<DesignReactionEntry>,
    /// Sensitivity-bearing parameters with no covariance coverage; named
    /// honestly by family — same convention as `voi`.
    pub unranked: BTreeMap<&'static str, VoiUnranked>,
}

/// One ranked single-parameter measurement candidate.
#[derive(Debug, Serialize)]
pub struct DesignParameterEntry {
    /// `cross_section_mf33`, `decay_constants` or `fission_yields`.
    pub channel: &'static str,
    /// The channel's parameter record, serialized as emitted elsewhere.
    pub parameter: serde_json::Value,
    /// Response derivative with respect to the parameter.
    pub sensitivity: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub standard_uncertainty: Option<f64>,
    /// Variance a perfect measurement removes: `(Σ·s)_i^2/Σ_ii` for MF=33,
    /// `(s_i·σ_i)^2` for diagonal channels.
    pub variance_reduction: f64,
    /// `variance_reduction / total_propagated_variance`; null when the total
    /// is zero or nonfinite.
    pub share_of_total: Option<f64>,
    /// `total − variance_reduction`; null when the total is nonfinite.
    pub posterior_variance: Option<f64>,
    /// Diagonal channels only: variance removed by measuring at half the
    /// current standard uncertainty — `0.75·(s_i·σ_i)^2`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reduction_at_half_uncertainty: Option<f64>,
    /// `variance_share` from the `voi` convention (`s_i·(Σ·s)_i`); emitted so
    /// anticorrelated anchors (share small, reduction large) are visible.
    pub variance_share: Option<f64>,
    /// Present when the computed reduction was clamped from a small negative
    /// round-off value to zero.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub negative_reduction_roundoff_removed: Option<f64>,
}

/// One ranked reaction-block measurement candidate — parameters grouped by
/// target nuclide because covariance is per-(mat, MT): a measurement on the
/// nuclide's file conditions its whole correlated block.
#[derive(Debug, Serialize)]
pub struct DesignReactionEntry {
    pub target_za: i32,
    pub target_liso: i32,
    /// Sorted distinct MTs of the covered rows in this block.
    pub mts: Vec<i32>,
    /// `emitted` when the block solve succeeded, `ill_conditioned` when
    /// Σ_BB could not be Cholesky-solved (no fake numbers).
    pub status: &'static str,
    pub covered_parameters: usize,
    pub variance_reduction: Option<f64>,
    pub share_of_total: Option<f64>,
    pub posterior_variance: Option<f64>,
}

/// A step's uncertainty block: method, uncovered rows and parameters, excluded covariance blocks,
/// and the band of each response.
#[derive(Debug, Serialize)]
pub struct StepUncertainty {
    pub method: &'static str,
    pub uncovered_library_rows: Vec<usize>,
    pub absent_cross_parameter_pairs: usize,
    pub maximum_covariance_asymmetry_barn2: f64,
    pub excluded_blocks: Vec<actinv_data::covariance::ExcludedBlock>,
    /// Kept radioactive nuclides whose decay file carries no half-life
    /// uncertainty; present only when the `decay_constants` channel runs.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub uncovered_decay_constants: Vec<String>,
    /// Active (parent, product) yield edges whose evaluation carries no `DY`
    /// uncertainty; present only when the `fission_yields` channel runs.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub uncovered_yield_products: Vec<String>,
    pub responses: BTreeMap<String, ResponseUncertainty>,
}

/// One non-MF=33 channel's propagation result for a response band.
pub struct ChannelData<S> {
    /// Channel variance (diagonal: sum of (sensitivity * sigma)^2).
    pub variance: f64,
    /// Sensitivity-bearing parameters with a file-provided uncertainty.
    pub covered_parameters: usize,
    /// Sensitivity-bearing parameters in the channel.
    pub total_parameters: usize,
    pub sensitivities: Vec<S>,
}

/// The inputs for one response band: nominal and alternate values, unit, confidence level,
/// variance, sensitivities, and the optional decay, fission-yield and flux channels.
pub struct BandInput {
    pub nominal: f64,
    pub alternate: f64,
    pub unit: String,
    pub confidence_level: f64,
    pub normal_multiplier: f64,
    pub variance: f64,
    pub negative_variance_roundoff_removed: f64,
    pub sensitivities: Vec<SensitivityOut>,
    /// `Some` when the `decay_constants` channel was requested; `None`
    /// preserves the G2 output shape exactly.
    pub decay_channel: Option<ChannelData<DecaySensitivityOut>>,
    /// `Some` when the `fission_yields` channel was requested.
    pub fission_yield_channel: Option<ChannelData<YieldSensitivityOut>>,
    /// `Some` when the `flux` channel (P93) was requested.
    pub flux_channel: Option<ChannelData<FluxSensitivityOut>>,
    /// P93: `sum_g |s_g * e_g|` for the flux channel; `Some` exactly when
    /// `flux_channel` is `Some`.
    pub flux_fully_correlated_bound: Option<f64>,
    /// P63 declared unmodeled relative error u ≥ 0. When `Some(u)`, the
    /// combined variance gains `(u · nominal)²` in quadrature before
    /// `standard_uncertainty` and the intervals are formed. `None`
    /// preserves the pre-P63 fold byte-identically.
    pub unmodeled_relative: Option<f64>,
}

/// One ranked parameter in a P50 value-of-information table.
#[derive(Debug, Serialize)]
pub struct VoiEntry {
    /// `cross_section_mf33`, `decay_constants` or `fission_yields`.
    pub channel: &'static str,
    /// The channel's parameter record (SensitivityParameter, DecayParameter or
    /// YieldParameter), serialized as emitted elsewhere in this response.
    pub parameter: serde_json::Value,
    /// Response derivative with respect to the parameter, in this response's
    /// sensitivity unit.
    pub sensitivity: f64,
    /// Declared per-parameter standard uncertainty; emitted for the diagonal
    /// channels (decay, yield), absent for MF=33 rows whose dispersion lives
    /// in the covariance block.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub standard_uncertainty: Option<f64>,
    /// This parameter's share of the propagated variance:
    /// `s_i·(Σ·s)_i` for MF=33 (negative under anticorrelation),
    /// `(s_i·σ_i)^2` for the diagonal channels.
    pub variance_share: f64,
    /// `variance_share / total_propagated_variance`; null when the total
    /// variance is zero or nonfinite.
    pub share_fraction: Option<f64>,
}

/// Sensitivity-bearing parameters with no covariance coverage; named honestly,
/// never ranked at zero.
#[derive(Debug, Serialize)]
pub struct VoiUnranked {
    pub count: usize,
    /// sqrt(Σ s_i^2) over the family's uncovered sensitivity-bearing
    /// parameters — a magnitude proxy, not a variance.
    pub sensitivity_l2: f64,
}

/// Ranked variance-share table emitted inside a `ResponseUncertainty` when the
/// spec requests `uncertainty.voi` (P50).
#[derive(Debug, Serialize)]
pub struct VoiReport {
    /// Up to `top` parameters by `|variance_share|` descending.
    pub top: Vec<VoiEntry>,
    /// The variance the emitted band was built on (MF=33 plus declared
    /// diagonal channels), not a recomputation.
    pub total_propagated_variance: f64,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub unranked: BTreeMap<&'static str, VoiUnranked>,
}

/// The variance s^T C s of the sensitivities under a row-major covariance matrix, with the small
/// negative roundoff it removed; returns the reason when the sizes disagree or the variance is
/// materially negative.
pub fn propagated_variance(
    sensitivities: &[f64],
    covariance: &[f64],
) -> Result<(f64, f64), String> {
    let size = sensitivities.len();
    if covariance.len() != size * size {
        return Err(format!(
            "covariance has {} entries for {size} sensitivities",
            covariance.len()
        ));
    }
    if sensitivities.iter().any(|value| !value.is_finite())
        || covariance.iter().any(|value| !value.is_finite())
    {
        return Err("nonfinite sensitivity or covariance component".into());
    }
    let mut variance = 0.0;
    let mut absolute_sum = 0.0;
    for row in 0..size {
        for column in 0..size {
            let term = sensitivities[row] * covariance[row * size + column] * sensitivities[column];
            variance += term;
            absolute_sum += term.abs();
        }
    }
    if !variance.is_finite() || !absolute_sum.is_finite() {
        return Err("propagated response variance overflowed".into());
    }
    let tolerance = 128.0 * f64::EPSILON * absolute_sum;
    if variance < -tolerance {
        return Err(format!(
            "materially negative propagated response variance {variance:.17e} (round-off bound {tolerance:.17e})"
        ));
    }
    if variance < 0.0 {
        Ok((0.0, -variance))
    } else {
        Ok((variance, 0.0))
    }
}

/// Sparse-pair variant of `propagated_variance`: the pairs list holds every
/// nonzero `(row, column, value)` of the same covariance matrix in row-major
/// order. Since the dense loop's skipped terms are exactly zero, the two
/// sums are bitwise identical — same accumulation sequence.
pub fn propagated_variance_pairs(
    sensitivities: &[f64],
    pairs: &[(u32, u32, f64)],
) -> Result<(f64, f64), String> {
    if sensitivities.iter().any(|value| !value.is_finite())
        || pairs.iter().any(|&(_, _, value)| !value.is_finite())
    {
        return Err("nonfinite sensitivity or covariance component".into());
    }
    let size = sensitivities.len();
    if let Some(&(row, column, _)) = pairs
        .iter()
        .find(|&&(row, column, _)| row as usize >= size || column as usize >= size)
    {
        return Err(format!(
            "covariance pair ({row}, {column}) is outside {size} sensitivities"
        ));
    }
    let mut variance = 0.0;
    let mut absolute_sum = 0.0;
    for &(row, column, value) in pairs {
        let term = sensitivities[row as usize] * value * sensitivities[column as usize];
        variance += term;
        absolute_sum += term.abs();
    }
    if !variance.is_finite() || !absolute_sum.is_finite() {
        return Err("propagated response variance overflowed".into());
    }
    let tolerance = 128.0 * f64::EPSILON * absolute_sum;
    if variance < -tolerance {
        return Err(format!(
            "materially negative propagated response variance {variance:.17e} (round-off bound {tolerance:.17e})"
        ));
    }
    if variance < 0.0 {
        Ok((0.0, -variance))
    } else {
        Ok((variance, 0.0))
    }
}

/// `propagated_variance` over a sparse covariance, traversed row-major in ascending column order. The dense loop's
/// skipped terms are exact zeros, which leave sums that start at +0.0 unchanged, so for finite sensitivities (checked
/// here) the two results are bitwise identical.
pub fn propagated_variance_sparse(
    sensitivities: &[f64],
    covariance: &actinv_data::covariance::SparseCovariance,
) -> Result<(f64, f64), String> {
    let size = sensitivities.len();
    if covariance.size() != size {
        return Err(format!(
            "covariance has order {} for {size} sensitivities",
            covariance.size()
        ));
    }
    if sensitivities.iter().any(|value| !value.is_finite())
        || covariance.iter().any(|(_, _, value)| !value.is_finite())
    {
        return Err("nonfinite sensitivity or covariance component".into());
    }
    let mut variance = 0.0;
    let mut absolute_sum = 0.0;
    for (row, column, value) in covariance.iter() {
        let term = sensitivities[row] * value * sensitivities[column];
        variance += term;
        absolute_sum += term.abs();
    }
    if !variance.is_finite() || !absolute_sum.is_finite() {
        return Err("propagated response variance overflowed".into());
    }
    let tolerance = 128.0 * f64::EPSILON * absolute_sum;
    if variance < -tolerance {
        return Err(format!(
            "materially negative propagated response variance {variance:.17e} (round-off bound {tolerance:.17e})"
        ));
    }
    if variance < 0.0 {
        Ok((0.0, -variance))
    } else {
        Ok((variance, 0.0))
    }
}

/// The standard-normal multiplier of a two-sided interval at the given confidence level.
pub fn normal_multiplier(confidence_level: f64) -> f64 {
    let target = 0.5 * (1.0 + confidence_level);
    let mut low = 0.0;
    let mut high = 10.0;
    for _ in 0..80 {
        let middle = 0.5 * (low + high);
        let probability = 0.5 * (1.0 + libm::erf(middle / std::f64::consts::SQRT_2));
        if probability < target {
            low = middle;
        } else {
            high = middle;
        }
    }
    0.5 * (low + high)
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}

fn is_zero_f64(value: &f64) -> bool {
    *value == 0.0
}

/// A parameter whose full (100%) change moves a response by no more than this fraction of the response's nominal
/// value is roundoff to that response: its sensitivity is still reported and propagated, but it is not counted
/// among the parameters the band depends on (`covered_parameters`, `total_parameters`, the coverage labels and
/// `require_complete`). Exact zeros never count; a zero nominal counts every nonzero sensitivity.
pub const NEGLIGIBLE_RELATIVE_EFFECT: f64 = 1.0e-12;

/// Whether a parameter whose full change moves the response by `effect` counts for a response of value `nominal`
/// (see [`NEGLIGIBLE_RELATIVE_EFFECT`]).
pub fn counts_for_band(effect: f64, nominal: f64) -> bool {
    effect != 0.0 && effect.abs() > NEGLIGIBLE_RELATIVE_EFFECT * nominal.abs()
}

impl ResponseUncertainty {
    /// Drops from every per-parameter list the sensitivities the band does not count (`counts_for_band`):
    /// roundoff, whose effect on the response is at most `NEGLIGIBLE_RELATIVE_EFFECT` of its value. Every
    /// other field, counts and reports included, was computed from the full lists and stays as it is.
    pub fn retain_counted(&mut self) {
        let nominal = self.nominal;
        self.sensitivities.retain(|record| {
            counts_for_band(
                record.value * record.parameter.collapsed_cross_section_b,
                nominal,
            )
        });
        self.decay_sensitivities
            .retain(|record| counts_for_band(record.value * record.parameter.lambda_s, nominal));
        self.yield_sensitivities
            .retain(|record| counts_for_band(record.value * record.parameter.yield_value, nominal));
        self.flux_sensitivities
            .retain(|record| counts_for_band(record.value, nominal));
    }
}

/// A covered parameter with at least this share of its reaction rate outside the covariance's reach leaves its
/// band `partial`.
pub const UNCOVERED_RATE_FRACTION_LIMIT: f64 = 0.01;

const STATE_RESOLVED_NOTE: &str = "state-resolved (MF=10) products take their reaction's MF=33 covariance, fully correlated with the reaction total; their isomer-branching (MF=40) uncertainty is not propagated";
const UNCOVERED_ENERGIES_NOTE: &str = "some covered parameters take 1% or more of their reaction rate at energies where the covariance file gives no uncertainty (in TENDL-2025, the resonance range wherever the file lacks the resonance-parameter covariance, MF=32); their uncertainty there is missing from the band";
const BOTH_NOTES: &str = "state-resolved (MF=10) products take their reaction's MF=33 covariance, fully correlated with the reaction total; their isomer-branching (MF=40) uncertainty is not propagated. Some covered parameters take 1% or more of their reaction rate at energies where the covariance file gives no uncertainty (in TENDL-2025, the resonance range wherever the file lacks the resonance-parameter covariance, MF=32); their uncertainty there is missing from the band";

/// MF=10 product rows: the activation library's state-resolved productions.
const STATE_RESOLVED_LMF: i32 = 10;

fn channel_coverage(covered: usize, total: usize) -> &'static str {
    if covered == total {
        "complete"
    } else {
        "partial"
    }
}

/// Builds a response's uncertainty band from its propagated variance and channels, returning the
/// reason when an input is invalid.
pub fn response_band(input: BandInput) -> Result<ResponseUncertainty, String> {
    let extra_channels = input.decay_channel.is_some()
        || input.fission_yield_channel.is_some()
        || input.flux_channel.is_some();
    if !input.nominal.is_finite()
        || !input.alternate.is_finite()
        || !input.variance.is_finite()
        || input.variance < 0.0
        || input
            .decay_channel
            .as_ref()
            .is_some_and(|channel| !channel.variance.is_finite() || channel.variance < 0.0)
        || input
            .fission_yield_channel
            .as_ref()
            .is_some_and(|channel| !channel.variance.is_finite() || channel.variance < 0.0)
        || input
            .flux_channel
            .as_ref()
            .is_some_and(|channel| !channel.variance.is_finite() || channel.variance < 0.0)
    {
        return Err("nonfinite response value or invalid propagated variance".into());
    }
    let mf33_uncertainty = input.variance.sqrt();
    let modeled_variance = input.variance
        + input
            .decay_channel
            .as_ref()
            .map_or(0.0, |channel| channel.variance)
        + input
            .fission_yield_channel
            .as_ref()
            .map_or(0.0, |channel| channel.variance)
        + input
            .flux_channel
            .as_ref()
            .map_or(0.0, |channel| channel.variance);
    let modeled_standard_uncertainty = modeled_variance.sqrt();
    let unmodeled_variance = input.unmodeled_relative.map_or(0.0, |u| {
        let term = u * input.nominal;
        term * term
    });
    let combined_variance = modeled_variance + unmodeled_variance;
    let standard_uncertainty = combined_variance.sqrt();
    let half_width = input.normal_multiplier * standard_uncertainty;
    let cram_order_bound = (input.alternate - input.nominal).abs();
    let normal_interval = [input.nominal - half_width, input.nominal + half_width];
    let conservative_interval = [
        normal_interval[0] - cram_order_bound,
        normal_interval[1] + cram_order_bound,
    ];
    if normal_interval.iter().any(|value| !value.is_finite())
        || conservative_interval.iter().any(|value| !value.is_finite())
    {
        return Err("uncertainty interval overflowed".into());
    }
    let counts = |record: &&SensitivityOut| {
        counts_for_band(
            record.value * record.parameter.collapsed_cross_section_b,
            input.nominal,
        )
    };
    let covered_parameters = input
        .sensitivities
        .iter()
        .filter(counts)
        .filter(|record| {
            record.parameter.covariance_covered && !record.parameter.covariance_excluded
        })
        .count();
    let total_parameters = input.sensitivities.iter().filter(counts).count();
    let parameters_from_reaction_total = input
        .sensitivities
        .iter()
        .filter(counts)
        .filter(|record| {
            record.parameter.covariance_covered
                && !record.parameter.covariance_excluded
                && record.parameter.lmf == STATE_RESOLVED_LMF
        })
        .count();
    let propagated = || {
        input.sensitivities.iter().filter(counts).filter(|record| {
            record.parameter.covariance_covered && !record.parameter.covariance_excluded
        })
    };
    let parameters_with_uncovered_energies = propagated()
        .filter(|record| record.parameter.uncovered_rate_fraction >= UNCOVERED_RATE_FRACTION_LIMIT)
        .count();
    let largest_uncovered_rate_fraction = propagated()
        .map(|record| record.parameter.uncovered_rate_fraction)
        .fold(0.0, f64::max);
    let mf33_coverage =
        if parameters_from_reaction_total == 0 && parameters_with_uncovered_energies == 0 {
            channel_coverage(covered_parameters, total_parameters)
        } else {
            "partial"
        };
    let decay_coverage = input
        .decay_channel
        .as_ref()
        .map(|channel| channel_coverage(channel.covered_parameters, channel.total_parameters));
    let yield_coverage = input
        .fission_yield_channel
        .as_ref()
        .map(|channel| channel_coverage(channel.covered_parameters, channel.total_parameters));
    let flux_coverage = input
        .flux_channel
        .as_ref()
        .map(|channel| channel_coverage(channel.covered_parameters, channel.total_parameters));
    let band_complete = mf33_coverage == "complete"
        && decay_coverage.is_none_or(|coverage| coverage == "complete")
        && yield_coverage.is_none_or(|coverage| coverage == "complete")
        && flux_coverage.is_none_or(|coverage| coverage == "complete");
    let channel_coverage = if band_complete { "complete" } else { "partial" };
    let mut channels = vec![
        ChannelReport {
            channel: "cross_section_mf33",
            status: "propagated",
            standard_uncertainty: Some(mf33_uncertainty),
            coverage: Some(mf33_coverage.into()),
            covered_parameters: Some(covered_parameters),
            total_parameters: Some(total_parameters),
            note: match (
                parameters_from_reaction_total > 0,
                parameters_with_uncovered_energies > 0,
            ) {
                (true, true) => Some(BOTH_NOTES),
                (true, false) => Some(STATE_RESOLVED_NOTE),
                (false, true) => Some(UNCOVERED_ENERGIES_NOTE),
                (false, false) => None,
            },
        },
        match &input.decay_channel {
            Some(channel) => ChannelReport {
                channel: "decay_constants",
                status: "propagated",
                standard_uncertainty: Some(channel.variance.sqrt()),
                coverage: Some(decay_coverage.unwrap_or("partial").into()),
                covered_parameters: Some(channel.covered_parameters),
                total_parameters: Some(channel.total_parameters),
                note: Some(
                    "MF=8/MT=457 half-life uncertainties propagated as diagonal variances; the evaluations carry no correlation data",
                ),
            },
            None => ChannelReport {
                channel: "decay_constants",
                status: "not_evaluated",
                standard_uncertainty: None,
                coverage: None,
                covered_parameters: None,
                total_parameters: None,
                note: Some(
                    "MF=8/MT=457 half-life uncertainties are not propagated by this band",
                ),
            },
        },
        match &input.fission_yield_channel {
            Some(channel) => ChannelReport {
                channel: "fission_yields",
                status: "propagated",
                standard_uncertainty: Some(channel.variance.sqrt()),
                coverage: Some(yield_coverage.unwrap_or("partial").into()),
                covered_parameters: Some(channel.covered_parameters),
                total_parameters: Some(channel.total_parameters),
                note: Some(
                    "MF=8/MT=454 independent-yield uncertainties propagated as diagonal variances; the evaluations carry no correlation data",
                ),
            },
            None => ChannelReport {
                channel: "fission_yields",
                status: "not_evaluated",
                standard_uncertainty: None,
                coverage: None,
                covered_parameters: None,
                total_parameters: None,
                note: Some(
                    "MF=8/MT=454 independent-yield uncertainties are not propagated by this band",
                ),
            },
        },
        ChannelReport {
            channel: "uncovered_remainder",
            status: "not_evaluated",
            standard_uncertainty: None,
            coverage: None,
            covered_parameters: None,
            total_parameters: None,
            note: Some(if input.flux_channel.is_some() {
                "systematic flux (transport model, geometry, transport nuclear data), material-composition, response-coefficient and model-discrepancy terms are named uncovered; statistical flux tally error is covered by the flux channel"
            } else {
                "incident-flux, material-composition, response-coefficient and model-discrepancy terms are named uncovered"
            }),
        },
    ];
    // P93: the flux ChannelReport is appended only when requested, so the
    // pre-P93 array shape (and byte output) is unchanged when it is absent.
    if let Some(channel) = &input.flux_channel {
        channels.push(ChannelReport {
            channel: "flux",
            status: "propagated",
            standard_uncertainty: Some(channel.variance.sqrt()),
            coverage: Some(flux_coverage.unwrap_or("partial").into()),
            covered_parameters: Some(channel.covered_parameters),
            total_parameters: Some(channel.total_parameters),
            note: Some(
                "transport-tally statistical error (P93), one first-order parameter per input flux group, propagated as an uncorrelated diagonal variance; see flux_fully_correlated_bound for an upper bound under correlation",
            ),
        });
    }
    Ok(ResponseUncertainty {
        nominal: input.nominal,
        unit: input.unit,
        mf33_standard_uncertainty: mf33_uncertainty,
        relative_standard_uncertainty: (input.nominal != 0.0)
            .then_some(standard_uncertainty / input.nominal.abs()),
        confidence_level: input.confidence_level,
        normal_multiplier: input.normal_multiplier,
        normal_interval,
        cram_order_bound,
        conservative_interval,
        negative_variance_roundoff_removed: input.negative_variance_roundoff_removed,
        coverage: channel_coverage.into(),
        covered_parameters,
        total_parameters,
        parameters_from_reaction_total,
        parameters_with_uncovered_energies,
        largest_uncovered_rate_fraction,
        channels,
        combined_standard_uncertainty: extra_channels.then_some(standard_uncertainty),
        unmodeled_relative: input.unmodeled_relative,
        unmodeled_standard_uncertainty: input.unmodeled_relative.map(|u| u * input.nominal.abs()),
        modeled_standard_uncertainty: input
            .unmodeled_relative
            .map(|_| modeled_standard_uncertainty),
        modeled_variance: input.unmodeled_relative.map(|_| modeled_variance),
        unmodeled_variance: input.unmodeled_relative.map(|_| unmodeled_variance),
        decay_sensitivities: input
            .decay_channel
            .map(|channel| channel.sensitivities)
            .unwrap_or_default(),
        yield_sensitivities: input
            .fission_yield_channel
            .map(|channel| channel.sensitivities)
            .unwrap_or_default(),
        flux_sensitivities: input
            .flux_channel
            .map(|channel| channel.sensitivities)
            .unwrap_or_default(),
        flux_fully_correlated_bound: input.flux_fully_correlated_bound,
        sensitivities: input.sensitivities,
        voi: None,
        isomer: None,
        design: None,
    })
}

#[cfg(test)]
mod tests {

    #[test]
    fn state_resolved_parameters_leave_the_band_partial() {
        use super::*;
        let sensitivity = |row: usize, lmf: i32, covered: bool| SensitivityOut {
            parameter: SensitivityParameter {
                library_row: row,
                target: 0,
                target_nuclide: "Fe54".into(),
                target_za: 26054,
                target_liso: 0,
                mt: 16,
                zap: 26053,
                lfs: 0,
                lmf,
                spectrum: 0,
                collapsed_cross_section_b: 0.01,
                covariance_covered: covered,
                covariance_excluded: false,
                uncovered_rate_fraction: 0.0,
            },
            value: 1.0,
            unit: "Bq/g per b".into(),
        };
        let band = |sensitivities| {
            response_band(BandInput {
                nominal: 10.0,
                alternate: 10.0,
                unit: "Bq/g".into(),
                confidence_level: 0.95,
                normal_multiplier: 1.96,
                variance: 1.0,
                negative_variance_roundoff_removed: 0.0,
                sensitivities,
                decay_channel: None,
                fission_yield_channel: None,
                flux_channel: None,
                flux_fully_correlated_bound: None,
                unmodeled_relative: None,
            })
            .unwrap()
        };
        let plain = band(vec![sensitivity(0, -1, true)]);
        assert_eq!(plain.coverage, "complete");
        assert_eq!(plain.parameters_from_reaction_total, 0);
        assert!(!serde_json::to_string(&plain)
            .unwrap()
            .contains("parameters_from_reaction_total"));
        let states = band(vec![sensitivity(0, -1, true), sensitivity(1, 10, true)]);
        assert_eq!(states.coverage, "partial");
        assert_eq!((states.covered_parameters, states.total_parameters), (2, 2));
        assert_eq!(states.parameters_from_reaction_total, 1);
        assert!(states.channels[0]
            .note
            .unwrap()
            .contains("isomer-branching"));
        assert!(!states.channels[0].note.unwrap().contains("MF=32"));
    }

    #[test]
    fn rate_outside_the_covariance_leaves_the_band_partial() {
        use super::*;
        let sensitivity = |row: usize, outside: f64| SensitivityOut {
            parameter: SensitivityParameter {
                library_row: row,
                target: 0,
                target_nuclide: "Co59".into(),
                target_za: 27059,
                target_liso: 0,
                mt: 102,
                zap: -1,
                lfs: 0,
                lmf: -1,
                spectrum: 0,
                collapsed_cross_section_b: 10.0,
                covariance_covered: true,
                covariance_excluded: false,
                uncovered_rate_fraction: outside,
            },
            value: 1.0,
            unit: "Bq/g per b".into(),
        };
        let band = |sensitivities| {
            response_band(BandInput {
                nominal: 10.0,
                alternate: 10.0,
                unit: "Bq/g".into(),
                confidence_level: 0.95,
                normal_multiplier: 1.96,
                variance: 1.0,
                negative_variance_roundoff_removed: 0.0,
                sensitivities,
                decay_channel: None,
                fission_yield_channel: None,
                flux_channel: None,
                flux_fully_correlated_bound: None,
                unmodeled_relative: None,
            })
            .unwrap()
        };
        // Below the limit: complete, and no new fields in the output.
        let small = band(vec![sensitivity(0, 0.009)]);
        assert_eq!(small.coverage, "complete");
        assert_eq!(small.parameters_with_uncovered_energies, 0);
        assert_eq!(small.largest_uncovered_rate_fraction, 0.009);
        assert!(small.channels[0].note.is_none());
        let none = serde_json::to_string(&band(vec![sensitivity(0, 0.0)])).unwrap();
        assert!(!none.contains("uncovered_rate_fraction"));
        assert!(!none.contains("parameters_with_uncovered_energies"));
        // At the limit: partial, counted, with the MF=32 note.
        let cobalt = band(vec![sensitivity(0, 0.99), sensitivity(1, 0.01)]);
        assert_eq!(cobalt.coverage, "partial");
        assert_eq!(cobalt.channels[0].coverage.as_deref(), Some("partial"));
        assert_eq!(cobalt.parameters_with_uncovered_energies, 2);
        assert_eq!(cobalt.largest_uncovered_rate_fraction, 0.99);
        assert!(cobalt.channels[0].note.unwrap().contains("MF=32"));
    }

    #[test]
    fn roundoff_sensitivities_do_not_count_toward_the_band() {
        use super::*;
        assert!(!counts_for_band(0.0, 0.0));
        assert!(
            counts_for_band(1.0e-300, 0.0),
            "a zero nominal counts every nonzero effect"
        );
        assert!(
            !counts_for_band(1.0e-11, 1.0e2),
            "1e-13 of the nominal is roundoff"
        );
        assert!(
            !counts_for_band(-1.0e-10, 1.0e2),
            "exactly the limit does not count"
        );
        assert!(counts_for_band(-1.1e-10, 1.0e2));
        let sensitivity = |row: usize, value: f64, covered: bool, outside: f64| SensitivityOut {
            parameter: SensitivityParameter {
                library_row: row,
                target: 0,
                target_nuclide: "Al27".into(),
                target_za: 13027,
                target_liso: 0,
                mt: 102,
                zap: -1,
                lfs: 0,
                lmf: -1,
                spectrum: 0,
                collapsed_cross_section_b: 0.1,
                covariance_covered: covered,
                covariance_excluded: false,
                uncovered_rate_fraction: outside,
            },
            value,
            unit: "Bq/g per b".into(),
        };
        let band = |sensitivities| {
            response_band(BandInput {
                nominal: 10.0,
                alternate: 10.0,
                unit: "Bq/g".into(),
                confidence_level: 0.95,
                normal_multiplier: 1.96,
                variance: 1.0,
                negative_variance_roundoff_removed: 0.0,
                sensitivities,
                decay_channel: None,
                fission_yield_channel: None,
                flux_channel: None,
                flux_fully_correlated_bound: None,
                unmodeled_relative: None,
            })
            .unwrap()
        };
        // An uncovered parameter and one with rate outside the covariance, both at roundoff (1e-14 of the
        // nominal for a 100% change): reported, not counted, and the band stays complete.
        let noise = band(vec![
            sensitivity(0, 50.0, true, 0.0),
            sensitivity(1, 1.0e-12, false, 0.0),
            sensitivity(2, -1.0e-12, true, 0.9),
        ]);
        assert_eq!(noise.coverage, "complete");
        assert_eq!((noise.covered_parameters, noise.total_parameters), (1, 1));
        assert_eq!(noise.parameters_with_uncovered_energies, 0);
        assert_eq!(noise.sensitivities.len(), 3);
        let mut kept = noise;
        kept.retain_counted();
        assert_eq!(
            kept.sensitivities.len(),
            1,
            "only the counted parameter is written"
        );
        assert_eq!(kept.sensitivities[0].parameter.library_row, 0);
        assert_eq!(kept.coverage, "complete");
        assert_eq!((kept.covered_parameters, kept.total_parameters), (1, 1));
        // The same parameters at 1e-6 of the nominal count, and the band is partial.
        let real = band(vec![
            sensitivity(0, 50.0, true, 0.0),
            sensitivity(1, 1.0e-4, false, 0.0),
            sensitivity(2, -1.0e-4, true, 0.9),
        ]);
        assert_eq!(real.coverage, "partial");
        assert_eq!((real.covered_parameters, real.total_parameters), (2, 3));
        assert_eq!(real.parameters_with_uncovered_energies, 1);
    }

    #[test]
    fn pair_contraction_is_bitwise_dense_contraction() {
        // Block-sparse PSD covariance with exact zeros, including a
        // zero-variance row, and mixed-sign sensitivities.
        let size = 5;
        let mut covariance = vec![0.0; size * size];
        let entries = [
            (0, 0, 2.5e-3),
            (0, 1, -7.25e-4),
            (1, 0, -7.25e-4),
            (1, 1, 1.125e-3),
            (3, 3, 4.0e-2),
            (3, 4, 1.3e-2),
            (4, 3, 1.3e-2),
            (4, 4, 9.0e-3),
        ];
        for (row, column, value) in entries {
            covariance[row * size + column] = value;
        }
        let pairs: Vec<(u32, u32, f64)> = (0..size)
            .flat_map(|row| (0..size).map(move |column| (row, column)))
            .filter(|&(row, column)| covariance[row * size + column] != 0.0)
            .map(|(row, column)| (row as u32, column as u32, covariance[row * size + column]))
            .collect();
        let sensitivities = [3.0e-1, -1.7, 4.4e2, 2.0e-5, -6.5e-1];
        let dense = propagated_variance(&sensitivities, &covariance).unwrap();
        let sparse = propagated_variance_pairs(&sensitivities, &pairs).unwrap();
        assert_eq!(dense.0.to_bits(), sparse.0.to_bits());
        assert_eq!(dense.1.to_bits(), sparse.1.to_bits());
        // Every covered entry zero: an empty pair list is a zero variance,
        // not an error.
        assert_eq!(
            propagated_variance_pairs(&sensitivities, &[]).unwrap(),
            (0.0, 0.0)
        );
        assert!(propagated_variance_pairs(&sensitivities, &[(5, 0, 1.0)]).is_err());
        assert!(propagated_variance_pairs(&sensitivities, &[(0, 0, f64::NAN)]).is_err());
    }
    use super::{propagated_variance, propagated_variance_pairs, propagated_variance_sparse};

    #[test]
    fn sparse_covariance_variance_is_bitwise_identical_to_dense() {
        let size = 5;
        let mut covariance = vec![0.0; size * size];
        for (row, column, value) in [
            (0, 0, 2.5e-3),
            (0, 1, -7.25e-4),
            (1, 0, -7.25e-4),
            (1, 1, 1.125e-3),
            (3, 3, 4.0e-2),
        ] {
            covariance[row * size + column] = value;
        }
        let sparse = actinv_data::covariance::SparseCovariance::from_dense(size, &covariance);
        let sensitivities = [3.0e-1, -1.7, 4.4e2, 2.0e-5, -6.5e-1];
        let dense = propagated_variance(&sensitivities, &covariance).unwrap();
        let result = propagated_variance_sparse(&sensitivities, &sparse).unwrap();
        assert_eq!(dense.0.to_bits(), result.0.to_bits());
        assert_eq!(dense.1.to_bits(), result.1.to_bits());
        assert!(propagated_variance_sparse(&sensitivities[..4], &sparse).is_err());
    }

    #[test]
    fn cross_covariance_is_retained() {
        let sensitivity = [2.0, -3.0];
        let covariance = [4.0, 0.5, 0.5, 9.0];
        let (variance, residue) = propagated_variance(&sensitivity, &covariance).unwrap();
        assert_eq!(variance, 91.0);
        assert_eq!(residue, 0.0);
    }

    #[test]
    fn materially_negative_variance_fails() {
        assert!(propagated_variance(&[1.0, 1.0], &[1.0, -2.0, -2.0, 1.0]).is_err());
    }
}
