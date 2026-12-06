//! Resonance parameter records, cross-section result type, and legacy Breit-Wigner width checks.

use super::*;

/// The neutron wave-number constant of the ENDF-6 resonance formulae.
pub const K_WAVE: f64 = 2.196_771e-3;
pub(super) const NEUTRON_MASS_AMU: f64 = 1.008_664_915_95;
pub(super) const BREIT_WIGNER_FIELD_ROUNDING_RELATIVE: f64 = 5e-6;

/// The MF=2 resonance parameters of one evaluation: ZA, AWR and its isotopes.
#[derive(Clone, Debug, PartialEq)]
pub struct ResonanceEvaluation {
    pub za: i32,
    pub awr: f64,
    pub isotopes: Vec<ResonanceIsotope>,
}

/// One isotope of a resonance evaluation: ZAI, abundance and resonance ranges.
#[derive(Clone, Debug, PartialEq)]
pub struct ResonanceIsotope {
    pub zai: i32,
    pub abundance: f64,
    pub fission_widths: bool,
    pub ranges: Vec<ResonanceRange>,
}

/// One energy range of an isotope: its bounds, `LRU` and `LRF`, scattering radius and data.
#[derive(Clone, Debug, PartialEq)]
pub struct ResonanceRange {
    pub energy_min: f64,
    pub energy_max: f64,
    pub lru: i32,
    pub lrf: i32,
    pub naps: i32,
    pub scattering_radius: Option<Tabulated>,
    pub data: RangeData,
}

/// The data of a resonance range, by representation.
#[derive(Clone, Debug, PartialEq)]
pub enum RangeData {
    /// A range that gives only the spin and scattering radius.
    ScatteringOnly { spin: f64, ap: f64 },
    /// Single-level or multi-level Breit-Wigner resonances.
    BreitWigner(LegacyResolved),
    /// Reich-Moore resonances.
    ReichMoore(LegacyResolved),
    /// R-matrix limited (LRF=7) parameters.
    RMatrixLimited(RMatrixLimited),
    /// Unresolved-range parameters.
    Unresolved(Unresolved),
}

/// Breit-Wigner or Reich-Moore range data: spin, scattering radius and `L` groups of resonances.
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyResolved {
    pub spin: f64,
    pub ap: f64,
    pub groups: Vec<LegacyLGroup>,
}

/// One `L` group of a legacy resolved range: `AWRI`, `APL`, `QX`, `L`, `LRX` and its resonances.
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyLGroup {
    pub awri: f64,
    pub apl: f64,
    pub qx: f64,
    pub l: i32,
    pub lrx: i32,
    pub resonances: Vec<LegacyResonance>,
}

/// One Breit-Wigner or Reich-Moore resonance: energy, spin and its total, neutron, capture and fission
/// widths.
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyResonance {
    pub energy: f64,
    pub spin: f64,
    /// LRF=1/2 evaluator-reported total width. Zero for Reich-Moore.
    pub total: f64,
    pub neutron: f64,
    pub capture: f64,
    /// LRF=1/2 fission width or Reich-Moore signed first fission width.
    pub fission_a: f64,
    /// Reich-Moore signed second fission width.
    pub fission_b: f64,
}

pub(super) fn width_rounding_tolerance(left: f64, right: f64) -> f64 {
    BREIT_WIGNER_FIELD_ROUNDING_RELATIVE * left.abs().max(right.abs()).max(f64::MIN_POSITIVE)
}

pub(super) fn omitted_fission_total_fields(lrx: i32, resonance: &LegacyResonance) -> bool {
    if lrx != 0 || resonance.fission_a <= 0.0 {
        return false;
    }
    let without_fission = resonance.neutron + resonance.capture;
    let components = without_fission + resonance.fission_a;
    resonance.total + width_rounding_tolerance(resonance.total, components) < components
        && (resonance.total - without_fission).abs()
            <= width_rounding_tolerance(resonance.total, without_fission)
}

/// Whether this LRF=1/2 record has the narrowly recognized TENDL omitted-fission `GT` pattern.
pub fn omitted_fission_total_width(group: &LegacyLGroup, resonance: &LegacyResonance) -> bool {
    omitted_fission_total_fields(group.lrx, resonance)
}

/// Natural LRF=1/2 width at the resonance energy, following NJOY's component-width reconstruction.
/// `max(total, components)` for every LRX: declared-LRX files and LRX=0 files
/// whose GT omits a listed component (Amendment D) reconstruct to the component
/// sum, while LRX=0 files carrying an undeclared competitive width keep GT in
/// the denominator — the excess is the competitive width.
pub fn legacy_effective_total_width(_group: &LegacyLGroup, resonance: &LegacyResonance) -> f64 {
    let components = resonance.neutron + resonance.capture + resonance.fission_a;
    resonance.total.max(components)
}

/// Count of LRX=0 LRF=1/2 resonances carrying an undeclared competitive width.
pub fn undeclared_competitive_width_count(evaluation: &ResonanceEvaluation) -> usize {
    evaluation
        .isotopes
        .iter()
        .flat_map(|isotope| &isotope.ranges)
        .filter_map(|range| match &range.data {
            RangeData::BreitWigner(resolved) => Some(resolved),
            _ => None,
        })
        .flat_map(|resolved| &resolved.groups)
        .map(|group| {
            group
                .resonances
                .iter()
                .filter(|resonance| undeclared_competitive_width_fields(group.lrx, resonance))
                .count()
        })
        .sum()
}

/// The number of Breit-Wigner resonances whose fission width is omitted from the total width.
pub fn omitted_fission_total_width_count(evaluation: &ResonanceEvaluation) -> usize {
    evaluation
        .isotopes
        .iter()
        .flat_map(|isotope| &isotope.ranges)
        .filter_map(|range| match &range.data {
            RangeData::BreitWigner(resolved) => Some(resolved),
            _ => None,
        })
        .flat_map(|resolved| &resolved.groups)
        .map(|group| {
            group
                .resonances
                .iter()
                .filter(|resonance| omitted_fission_total_width(group, resonance))
                .count()
        })
        .sum()
}

/// Whether this LRF=1/2 record carries a total width exceeding the listed
/// components without declaring LRX — undeclared competitive width, the
/// TENDL-2017-era convention the `max(total, components)` reconstruction
/// already implements for declared LRX.
pub(super) fn undeclared_competitive_width_fields(lrx: i32, resonance: &LegacyResonance) -> bool {
    lrx == 0
        && resonance.total
            > resonance.neutron
                + resonance.capture
                + resonance.fission_a
                + width_rounding_tolerance(
                    resonance.total,
                    resonance.neutron + resonance.capture + resonance.fission_a,
                )
}

pub(super) fn validate_breit_wigner_widths(
    lrx: i32,
    resonance: &LegacyResonance,
) -> Result<(), String> {
    let component_sum = resonance.neutron + resonance.capture + resonance.fission_a;
    let rounding_tolerance = width_rounding_tolerance(resonance.total, component_sum);
    if resonance.total + rounding_tolerance < component_sum
        && !omitted_fission_total_fields(lrx, resonance)
    {
        return Err(format!(
            "Breit-Wigner total width {} is below component sum {component_sum} for LRX={lrx} (GN={}, GG={}, GF={})",
            resonance.total, resonance.neutron, resonance.capture, resonance.fission_a
        ));
    }
    Ok(())
}

/// The R-matrix limited (LRF=7) parameters of a range: particle pairs and spin groups.
#[derive(Clone, Debug, PartialEq)]
pub struct RMatrixLimited {
    pub reduced_widths: bool,
    pub krm: i32,
    pub particle_pairs: Vec<ParticlePair>,
    pub spin_groups: Vec<SpinGroup>,
}

/// One particle pair of an R-matrix limited range: masses, charges, spins, Q value and its MT.
#[derive(Clone, Debug, PartialEq)]
pub struct ParticlePair {
    pub mass_a: f64,
    pub mass_b: f64,
    pub za: i32,
    pub zb: i32,
    pub spin_a: f64,
    pub spin_b: f64,
    pub q_value: f64,
    pub penetrability: i32,
    pub shift: i32,
    pub mt: i32,
    pub parity_a: i32,
    pub parity_b: i32,
}

/// One spin group of an R-matrix limited range: spin, parity, channels and resonances.
#[derive(Clone, Debug, PartialEq)]
pub struct SpinGroup {
    pub spin: f64,
    pub parity: f64,
    pub channels: Vec<RmlChannel>,
    pub resonances: Vec<RmlResonance>,
    pub backgrounds: Vec<RmlExtension>,
    pub phase_shifts: Vec<RmlExtension>,
}

/// One channel of a spin group: its particle pair, orbital momentum, spin and radii.
#[derive(Clone, Debug, PartialEq)]
pub struct RmlChannel {
    /// Zero-based particle-pair index.
    pub pair: usize,
    pub l: i32,
    pub spin: f64,
    pub boundary: f64,
    pub effective_radius: f64,
    pub true_radius: f64,
}

/// One resonance of a spin group: its energy and the width of each channel.
#[derive(Clone, Debug, PartialEq)]
pub struct RmlResonance {
    pub energy: f64,
    /// One signed width or reduced-width amplitude per declared channel, including eliminated channels.
    pub widths: Vec<f64>,
}

/// A background or phase-shift extension of an R-matrix limited channel, with its law and validity bounds.
#[derive(Clone, Debug, PartialEq)]
pub struct RmlExtension {
    pub channel: usize,
    pub law: i32,
    pub real: Option<Tabulated>,
    pub imaginary: Option<Tabulated>,
    pub parameters: Vec<f64>,
    /// [E_c^down, E_c^up] validity bounds from the law 2/3 LIST head.
    pub energy_min: f64,
    pub energy_max: f64,
}

/// The case of an unresolved-range parameter set.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnresolvedCase {
    /// Energy-independent parameters without fission widths (ENDF LRF=1, LFW=0).
    A,
    /// Energy-independent parameters with energy-dependent fission widths (ENDF LRF=1, LFW=1).
    B,
    /// Energy-dependent parameters (ENDF LRF=2).
    C,
}

/// The unresolved-range parameters of an energy range: spin, radius, case and sequences.
#[derive(Clone, Debug, PartialEq)]
pub struct Unresolved {
    pub spin: f64,
    pub ap: f64,
    pub add_to_background: bool,
    pub case: UnresolvedCase,
    pub sequences: Vec<UnresolvedSequence>,
    pub interpolation_energies: Vec<f64>,
}

/// One unresolved sequence of `L` and `J`: degrees of freedom, interpolation law and parameter points.
#[derive(Clone, Debug, PartialEq)]
pub struct UnresolvedSequence {
    pub awri: f64,
    pub l: i32,
    pub spin: f64,
    pub interpolation: i32,
    pub competitive_dof: i32,
    pub neutron_dof: i32,
    pub fission_dof: i32,
    pub points: Vec<UnresolvedPoint>,
}

/// The unresolved parameters at one energy: spacing and the competitive, neutron, capture and fission widths.
#[derive(Clone, Debug, PartialEq)]
pub struct UnresolvedPoint {
    /// `None` denotes the energy-independent case-A parameters.
    pub energy: Option<f64>,
    pub spacing: f64,
    pub competitive: f64,
    pub neutron: f64,
    pub capture: f64,
    pub fission: f64,
}

/// Reaction cross sections: elastic, capture, fission and competitive.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CrossSections {
    pub elastic: f64,
    pub capture: f64,
    pub fission: f64,
    pub competitive: f64,
}

impl CrossSections {
    /// The sum of the elastic, capture, fission and competitive cross sections.
    pub fn total(self) -> f64 {
        self.elastic + self.capture + self.fission + self.competitive
    }

    pub(super) fn checked(self, context: &str) -> Result<Self, String> {
        if [self.elastic, self.capture, self.fission, self.competitive]
            .into_iter()
            .any(|value| !value.is_finite() || value < -1e-10)
        {
            return Err(format!(
                "{context} produced a nonfinite or negative cross section"
            ));
        }
        Ok(Self {
            elastic: self.elastic.max(0.0),
            capture: self.capture.max(0.0),
            fission: self.fission.max(0.0),
            competitive: self.competitive.max(0.0),
        })
    }
}
