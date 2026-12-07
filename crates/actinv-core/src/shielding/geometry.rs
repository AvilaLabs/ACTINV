//! Geometry self-shielding (P129): resolved resonance lines and the universal sigmoid curve.

use super::table::analytic_sigma_p_b;
use super::{name_of, GroupScales, PreparedNuclide, ShieldPlan};
use crate::run::RunError;
use actinv_data::activation::{parse_evaluations, Projectile};
use actinv_data::composition::{self, MaterialKey};
use actinv_data::normalize::{normalize_tape, NormalizeProfile};
use actinv_data::resonance::{
    legacy_effective_total_width, rml_resonance_widths, RangeData, ResonanceEvaluation, K_WAVE,
};
use serde::Serialize;
use std::collections::BTreeMap;

// ---- Geometry self-shielding (P129): the universal sigmoid curve -------------
//
// Martinho, Goncalves and Salgado's "universal sigmoid curve" model of resonance
// self-shielding, as FISPACT-II implements it behind SSFGEOMETRY (manual
// Appendix C.4.4): a dimensionless length z per resonance maps through one
// sigmoid to a factor G, the factors of the resonances whose peaks fall in a
// group are averaged with weights proportional to the resonance strength, and
// the group average scales that nuclide's group cross sections.

/// Sigmoid parameters A1, A2, z0 and p, fitted by Martinho et al. to MCNP
/// results; FISPACT-II manual Eqs. 45-48 (published uncertainties 0.005,
/// 0.011, 0.09 and 0.02 respectively).
pub const SIGMOID_A1: f64 = 1.000;
/// Sigmoid parameter A2 (the large-z limit of G).
pub const SIGMOID_A2: f64 = 0.060;
/// Sigmoid parameter z0 (the length scale).
pub const SIGMOID_Z0: f64 = 2.70;
/// Sigmoid parameter p (the exponent).
pub const SIGMOID_P: f64 = 0.82;

/// Universal sigmoid curve `G(z) = (A1 - A2) / (1 + (z/z0)^p) + A2`
/// (FISPACT-II manual Eq. 44). G -> A1 = 1 as z -> 0 (thin target) and falls
/// monotonically toward A2 as z grows.
pub fn sigmoid_factor(z: f64) -> f64 {
    if z.is_nan() || z <= 0.0 {
        return SIGMOID_A1;
    }
    (SIGMOID_A1 - SIGMOID_A2) / (1.0 + (z / SIGMOID_Z0).powf(SIGMOID_P)) + SIGMOID_A2
}

/// Target shapes of SSFGEOMETRY types 1-4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeometryShape {
    /// A flat foil, with the thickness as its length.
    Foil,
    /// A wire, with the radius as its length.
    Wire,
    /// A sphere, with the radius as its length.
    Sphere,
    /// A cylinder, with a radius and a height.
    Cylinder,
}

impl GeometryShape {
    /// Reads a shape name (foil, wire, sphere or cylinder), returning the reason when it is
    /// unknown.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "foil" => Ok(Self::Foil),
            "wire" => Ok(Self::Wire),
            "sphere" => Ok(Self::Sphere),
            "cylinder" => Ok(Self::Cylinder),
            other => Err(format!(
                "unknown self_shielding.geometry.shape '{other}' (expected foil, wire, sphere or cylinder)"
            )),
        }
    }

    /// The shape's name as written in a spec.
    pub fn name(self) -> &'static str {
        match self {
            Self::Foil => "foil",
            Self::Wire => "wire",
            Self::Sphere => "sphere",
            Self::Cylinder => "cylinder",
        }
    }

    /// The effective length y of FISPACT-II manual Table 25 in cm: foil of
    /// thickness t, y = 1.5 t; wire of radius r, y = 2 r; sphere of radius r,
    /// y = r; cylinder of radius r and height h, y = 1.65 r h / (r + h).
    /// `length_cm` is the thickness (foil) or radius; `height_cm` is required
    /// for, and only for, a cylinder. Dimensions must be finite and positive.
    pub fn effective_length_cm(
        self,
        length_cm: f64,
        height_cm: Option<f64>,
    ) -> Result<f64, String> {
        let positive = |value: f64, label: &str| -> Result<f64, String> {
            if value.is_finite() && value > 0.0 {
                Ok(value)
            } else {
                Err(format!(
                    "self_shielding.geometry.{label} must be a positive finite number of cm"
                ))
            }
        };
        let length = positive(length_cm, "length_cm")?;
        match (self, height_cm) {
            (Self::Cylinder, Some(height)) => {
                let height = positive(height, "height_cm")?;
                Ok(1.65 * length * height / (length + height))
            }
            (Self::Cylinder, None) => {
                Err("self_shielding.geometry shape 'cylinder' requires height_cm".into())
            }
            (_, Some(_)) => Err(format!(
                "self_shielding.geometry.height_cm applies only to a cylinder, not a {}",
                self.name()
            )),
            (Self::Foil, None) => Ok(1.5 * length),
            (Self::Wire, None) => Ok(2.0 * length),
            (Self::Sphere, None) => Ok(length),
        }
    }
}

/// What a resonance's optical thickness counts besides its own nuclide (`self_shielding.geometry.background`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeometryBackground {
    /// The universal curve as published: z from the nuclide's own density alone.
    None,
    /// z divided by `1 + y * Sigma_m`, `Sigma_m` the other nuclides' macroscopic potential scattering.
    Potential,
}

impl GeometryBackground {
    /// Parses `self_shielding.geometry.background`; absent is `none`.
    pub fn parse(value: Option<&str>) -> Result<Self, String> {
        match value {
            None | Some("none") => Ok(Self::None),
            Some("potential") => Ok(Self::Potential),
            Some(other) => Err(format!(
                "unknown self_shielding.geometry.background '{other}' (expected none or potential)"
            )),
        }
    }
}

/// One resolved resonance reduced to what the sigmoid model needs.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ResonanceLine {
    pub(super) energy_ev: f64,
    /// Peak total cross section of the isolated resonance, barns:
    /// `4 pi/k^2 * g * Gamma_n/Gamma`, the single-level Breit-Wigner peak. The
    /// FISPACT-II manual takes this from Froehner (JEFF Report 18, Eq. 186)
    /// without reproducing it.
    pub(super) peak_b: f64,
    /// `sqrt(Gamma_gamma / Gamma)`, the width factor of manual Eq. 43.
    pub(super) capture_root: f64,
    /// Averaging weight `(Gamma_gamma / E^2) * (g Gamma_n / Gamma)` of Salgado
    /// et al. (manual Eq. 49).
    pub(super) weight: f64,
}

impl ResonanceLine {
    /// None for a resonance the model cannot use: a bound level (E <= 0) or
    /// one without a positive neutron or capture width.
    pub(super) fn from_widths(
        energy_ev: f64,
        spin_j: f64,
        target_spin: f64,
        awri: f64,
        gamma_n: f64,
        gamma_g: f64,
        gamma_total: f64,
    ) -> Option<Self> {
        let finite = [
            energy_ev,
            spin_j,
            target_spin,
            awri,
            gamma_n,
            gamma_g,
            gamma_total,
        ]
        .iter()
        .all(|value| value.is_finite());
        if !finite
            || energy_ev <= 0.0
            || awri <= 0.0
            || target_spin < 0.0
            || gamma_n <= 0.0
            || gamma_g <= 0.0
        {
            return None;
        }
        // The listed total can fall below its components through rounding.
        let gamma = gamma_total.max(gamma_n + gamma_g);
        // Statistical factor g = (2J+1) / (2(2I+1)) (manual, after Eq. 49).
        let statistical = (2.0 * spin_j.abs() + 1.0) / (2.0 * (2.0 * target_spin + 1.0));
        // ENDF-6 wave number in 1/sqrt(barn): pi/k^2 is a cross section in barns.
        let wave = K_WAVE * awri / (awri + 1.0) * energy_ev.sqrt();
        let neutron_fraction = statistical * gamma_n / gamma;
        Some(Self {
            energy_ev,
            peak_b: 4.0 * std::f64::consts::PI / (wave * wave) * neutron_fraction,
            capture_root: (gamma_g / gamma).sqrt(),
            weight: gamma_g / (energy_ev * energy_ev) * neutron_fraction,
        })
    }

    /// `z = Sigma_tot(E_res) * y * sqrt(Gamma_gamma / Gamma)` (manual Eq. 43)
    /// with `Sigma_tot = N * sigma_peak` for the nuclide's own number density
    /// `N` (cm^-3) and the target's effective length `y` (cm).
    pub(super) fn z(&self, number_density_per_cm3: f64, effective_length_cm: f64) -> f64 {
        number_density_per_cm3
            * self.peak_b
            * crate::power::square_cm_per_barn()
            * effective_length_cm
            * self.capture_root
    }
}

/// The usable resolved lines of one MF=2 isotope and how many otherwise usable levels were dropped for
/// lying outside the range whose parameters list them.
#[derive(Debug, Default)]
pub(super) struct ResolvedLines {
    pub(super) lines: Vec<ResonanceLine>,
    outside_range: usize,
}

/// The resolved (LRU=1) Breit-Wigner, Reich-Moore and R-matrix-limited
/// resonances of the MF=2 isotope whose ZAI is `zai`, each kept only when it lies in
/// `[EL, EH]` of the range that lists it (an LRF=7 spin group routinely carries poles above EH that
/// feed the in-range cross section but are not resolved peaks). R-matrix-limited (LRF=7)
/// spin groups give Gamma_n, Gamma_gamma and Gamma by summing the neutron,
/// capture and all channel widths; a feature that cannot be read that way is
/// an error rather than silently dropped.
pub(super) fn resolved_lines(
    evaluation: &ResonanceEvaluation,
    zai: i32,
) -> Result<ResolvedLines, String> {
    let mut out = ResolvedLines::default();
    for isotope in evaluation
        .isotopes
        .iter()
        .filter(|isotope| isotope.zai == zai)
    {
        for range in &isotope.ranges {
            let mut keep = |line: Option<ResonanceLine>| {
                if let Some(line) = line {
                    if (range.energy_min..=range.energy_max).contains(&line.energy_ev) {
                        out.lines.push(line);
                    } else {
                        out.outside_range += 1;
                    }
                }
            };
            match &range.data {
                RangeData::BreitWigner(resolved) => {
                    for group in &resolved.groups {
                        for resonance in &group.resonances {
                            let total = legacy_effective_total_width(group, resonance);
                            keep(ResonanceLine::from_widths(
                                resonance.energy,
                                resonance.spin,
                                resolved.spin,
                                group.awri,
                                resonance.neutron,
                                resonance.capture,
                                total,
                            ));
                        }
                    }
                }
                RangeData::ReichMoore(resolved) => {
                    for group in &resolved.groups {
                        for resonance in &group.resonances {
                            // Reich-Moore lists no total; fission widths are signed.
                            let total = resonance.neutron
                                + resonance.capture
                                + resonance.fission_a.abs()
                                + resonance.fission_b.abs();
                            keep(ResonanceLine::from_widths(
                                resonance.energy,
                                resonance.spin,
                                resolved.spin,
                                group.awri,
                                resonance.neutron,
                                resonance.capture,
                                total,
                            ));
                        }
                    }
                }
                RangeData::RMatrixLimited(rml) => {
                    let resonances = rml_resonance_widths(rml).map_err(|error| {
                        format!(
                            "resolved range {}-{} eV (LRF=7): {error}",
                            range.energy_min, range.energy_max
                        )
                    })?;
                    for resonance in resonances {
                        keep(ResonanceLine::from_widths(
                            resonance.energy,
                            resonance.spin,
                            resonance.target_spin,
                            resonance.awri,
                            resonance.neutron,
                            resonance.capture,
                            resonance.total,
                        ));
                    }
                }
                RangeData::ScatteringOnly { .. } | RangeData::Unresolved(_) => {}
            }
        }
    }
    Ok(out)
}

/// Library group index containing `energy_ev` for ascending `boundaries_ev`
/// (`[b_g, b_{g+1})`), or None outside the structure.
fn group_of(boundaries_ev: &[f64], energy_ev: f64) -> Option<usize> {
    let at_or_below = boundaries_ev.partition_point(|&boundary| boundary <= energy_ev);
    (at_or_below >= 1 && at_or_below < boundaries_ev.len()).then(|| at_or_below - 1)
}

/// One SSFCHOOSE entry.
#[derive(Debug, Clone, Copy)]
pub(super) enum ChooseEntry {
    Nuclide(i32, i32),
    Element(i32),
}

impl ChooseEntry {
    fn matches(self, key: (i32, i32)) -> bool {
        match self {
            Self::Nuclide(za, liso) => key == (za, liso),
            Self::Element(z) => key.0 / 1000 == z,
        }
    }
}

/// Applied factor of one nuclide in one library group, for the output.
#[derive(Debug, Clone, Serialize)]
pub struct GeometryGroupFactor {
    pub group: usize,
    pub energy_min_eV: f64,
    pub energy_max_eV: f64,
    /// Resonances whose peaks fall in the group.
    pub resonances: usize,
    /// Weighted mean G of those resonances (manual Eq. 50).
    pub factor: f64,
}

/// What geometry mode applied, for the ledger and certificate.
#[derive(Debug, Clone, Serialize)]
pub struct GeometryReport {
    pub shape: String,
    pub length_cm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height_cm: Option<f64>,
    /// Effective length y of manual Table 25.
    pub effective_length_cm: f64,
    pub density_g_cm3: f64,
    /// "all" or "capture": which reactions of a shielded nuclide scale.
    pub reactions: String,
    /// nuclide -> number density (cm^-3) used for z.
    pub number_density_per_cm3: BTreeMap<String, f64>,
    /// nuclide -> per-group applied factors with their energy ranges.
    pub factors: BTreeMap<String, Vec<GeometryGroupFactor>>,
    /// Nuclides with resonance data that took no part (not in the material
    /// or not chosen), and MF=2 isotopes with no usable resolved resonance.
    pub resonance_data_unused: Vec<String>,
    /// nuclide -> usable levels dropped because they lie outside the `[EL, EH]` of the range that lists
    /// them (R-matrix poles above the resolved range); empty maps are not serialized.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub resonances_outside_range: BTreeMap<String, usize>,
    /// With `background: "potential"`, nuclide -> the other nuclides' macroscopic potential scattering
    /// `Sigma_m` (cm^-1) that divided its z by `1 + y * Sigma_m`; absent otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_per_cm: Option<BTreeMap<String, f64>>,
}

/// Parsed geometry-mode inputs: the target size and the resolved resonances
/// of each nuclide supplied by the declared evaluations.
#[derive(Debug)]
pub struct PreparedGeometry {
    pub(super) shape: GeometryShape,
    pub(super) length_cm: f64,
    pub(super) height_cm: Option<f64>,
    pub(super) effective_length_cm: f64,
    /// The geometry's own density; `None` takes the material's at plan time.
    pub(super) density_g_cm3: Option<f64>,
    pub(super) capture_only: bool,
    pub(super) background: GeometryBackground,
    pub(super) choose: Vec<(String, ChooseEntry)>,
    pub(super) lines: BTreeMap<(i32, i32), Vec<ResonanceLine>>,
    /// Levels dropped per nuclide for lying outside their range's `[EL, EH]`.
    pub(super) outside_range: BTreeMap<(i32, i32), usize>,
    /// MF=2 isotopes of a multi-isotope evaluation without any usable resolved resonance.
    pub(super) isotopes_without_lines: Vec<(i32, i32)>,
}

impl PreparedGeometry {
    /// `files` holds (label, ENDF-6 text) per declared resonance file; the
    /// caller has already verified each file's hash. Every evaluation must
    /// carry MF=2/MT=151 with resolved resonances. A geometry without its own
    /// density takes `material.density_g_cm3` when planned. Each MF=2 isotope is
    /// keyed by its own ZAI (the MAT's isomer number applies to the isotope that
    /// is the MAT's own ZA); the MAT's ZA never selects among isotopes.
    pub fn from_evaluations(
        geometry: &crate::spec::SelfShieldingGeometry,
        files: &[(String, String)],
    ) -> Result<Self, String> {
        let shape = GeometryShape::parse(&geometry.shape)?;
        let effective_length_cm =
            shape.effective_length_cm(geometry.length_cm, geometry.height_cm)?;
        if geometry.density_g_cm3.is_some() {
            geometry.effective_density(None)?;
        }
        let capture_only = match geometry.reactions.as_str() {
            "all" => false,
            "capture" => true,
            value => {
                return Err(format!(
                    "unknown self_shielding.geometry.reactions '{value}' (expected all or capture)"
                ));
            }
        };
        let background = GeometryBackground::parse(geometry.background.as_deref())?;
        let mut choose = Vec::new();
        for raw in geometry.choose.iter().flatten() {
            let entry = match composition::material_key(raw)
                .map_err(|error| format!("self_shielding.geometry.choose: {error}"))?
            {
                MaterialKey::Nuclide { za, liso, .. } => ChooseEntry::Nuclide(za, liso),
                MaterialKey::Element(symbol) => {
                    ChooseEntry::Element(composition::z_of(&symbol).ok_or_else(|| {
                        format!("self_shielding.geometry.choose: unknown element '{symbol}'")
                    })?)
                }
            };
            choose.push((raw.clone(), entry));
        }
        let profile = geometry.normalize_profile()?;
        let mut lines: BTreeMap<(i32, i32), Vec<ResonanceLine>> = BTreeMap::new();
        let mut outside_range = BTreeMap::new();
        let mut isotopes_without_lines = Vec::new();
        for (label, text) in files {
            // The same tape normalization as `build-library --profile`; `none` returns the text unchanged.
            let normalized = normalize_tape(text, profile);
            let evaluations = parse_evaluations(&normalized.text, Some(Projectile::Neutron))
                .map_err(|error| {
                    let hint = if profile == NormalizeProfile::None {
                        "; ENDF/B-VIII.1 evaluations may need \"profile\": \"endfb8\""
                    } else {
                        ""
                    };
                    format!("self_shielding.geometry resonance file {label}: {error}{hint}")
                })?;
            for evaluation in &evaluations {
                let mat_name = name_of(evaluation.metadata.za, evaluation.metadata.liso);
                let Some(resonance) = &evaluation.resonance else {
                    return Err(format!(
                        "self_shielding.geometry resonance file {label}: {mat_name} has no MF=2/MT=151 resonance parameters; geometry self-shielding needs resolved resonance data"
                    ));
                };
                let mut any_lines = false;
                for isotope in &resonance.isotopes {
                    let liso = if isotope.zai == evaluation.metadata.za {
                        evaluation.metadata.liso
                    } else {
                        0
                    };
                    let key = (isotope.zai, liso);
                    let name = name_of(key.0, key.1);
                    let found = resolved_lines(resonance, isotope.zai).map_err(|error| {
                        format!("self_shielding.geometry resonance file {label}: {name}: {error}")
                    })?;
                    if found.lines.is_empty() {
                        isotopes_without_lines.push(key);
                        continue;
                    }
                    any_lines = true;
                    if lines.insert(key, found.lines).is_some() {
                        return Err(format!(
                            "self_shielding.geometry resonance files supply {name} more than once"
                        ));
                    }
                    if found.outside_range > 0 {
                        outside_range.insert(key, found.outside_range);
                    }
                }
                if !any_lines {
                    return Err(format!(
                        "self_shielding.geometry resonance file {label}: {mat_name} has no usable resolved (LRU=1) resonances in any of its {} MF=2 isotope(s)",
                        resonance.isotopes.len()
                    ));
                }
            }
        }
        Ok(Self {
            shape,
            length_cm: geometry.length_cm,
            height_cm: geometry.height_cm,
            effective_length_cm,
            density_g_cm3: geometry.density_g_cm3,
            capture_only,
            background,
            choose,
            lines,
            outside_range,
            isotopes_without_lines,
        })
    }

    fn is_chosen(&self, key: (i32, i32)) -> bool {
        self.choose.is_empty() || self.choose.iter().any(|(_, entry)| entry.matches(key))
    }

    /// Build the per-run plan. `composition_atoms` is atoms per gram of the
    /// declared material; `boundaries_ev` the activation library's ascending
    /// group boundaries. Each shielded nuclide's number density is
    /// `atoms_per_gram * density`; per group, the Eq. 50 weighted mean of the
    /// resonances' G(z) scales that nuclide's cross sections. Groups without
    /// resonance peaks keep factor one.
    pub fn plan(
        &self,
        composition_atoms: &BTreeMap<(i32, i32), f64>,
        boundaries_ev: &[f64],
        require_complete: bool,
    ) -> Result<ShieldPlan, String> {
        self.plan_for_material(composition_atoms, boundaries_ev, None, require_complete)
    }

    /// [`Self::plan_for_material`] with a [`String`] error, for callers that do not file refusals by kind.
    pub fn plan_for_material(
        &self,
        composition_atoms: &BTreeMap<(i32, i32), f64>,
        boundaries_ev: &[f64],
        material_density_g_cm3: Option<f64>,
        require_complete: bool,
    ) -> Result<ShieldPlan, String> {
        self.plan_for_material_classified(
            composition_atoms,
            boundaries_ev,
            material_density_g_cm3,
            require_complete,
        )
        .map_err(String::from)
    }

    /// [`Self::plan`] for a material of known density: a geometry without its own density takes
    /// `material_density_g_cm3`, and the two must agree when both are given. Missing resonance coverage under
    /// `require_complete` is a [`RunError::ContractGap`], every other error [`RunError::Failed`].
    pub fn plan_for_material_classified(
        &self,
        composition_atoms: &BTreeMap<(i32, i32), f64>,
        boundaries_ev: &[f64],
        material_density_g_cm3: Option<f64>,
        require_complete: bool,
    ) -> Result<ShieldPlan, RunError> {
        let density_g_cm3 =
            crate::spec::resolve_geometry_density(self.density_g_cm3, material_density_g_cm3)?;
        if boundaries_ev.len() < 2
            || boundaries_ev
                .iter()
                .any(|boundary| !boundary.is_finite() || *boundary <= 0.0)
            || boundaries_ev.windows(2).any(|w| w[1] <= w[0])
        {
            return Err(
                "self_shielding geometry needs positive, strictly ascending activation-library group boundaries"
                    .into(),
            );
        }
        for (raw, entry) in &self.choose {
            if !composition_atoms.keys().any(|&key| entry.matches(key)) {
                return Err(format!(
                    "self_shielding.geometry.choose names '{raw}', which is not in the material"
                )
                .into());
            }
        }
        let mut covered = BTreeMap::new();
        let mut uncovered = Vec::new();
        let mut applied: BTreeMap<String, BTreeMap<usize, [f64; 4]>> = BTreeMap::new();
        let mut factors: BTreeMap<String, Vec<GeometryGroupFactor>> = BTreeMap::new();
        let mut densities = BTreeMap::new();
        let mut dropped = BTreeMap::new();
        // The whole material's macroscopic potential scattering, cm^-1; each nuclide's background leaves its own
        // share out.
        let potential_per_cm = |key: (i32, i32), atoms_per_gram: f64| {
            atoms_per_gram
                * density_g_cm3
                * analytic_sigma_p_b(key.0)
                * crate::power::square_cm_per_barn()
        };
        let material_potential_per_cm: f64 = composition_atoms
            .iter()
            .map(|(&key, &atoms)| potential_per_cm(key, atoms))
            .sum();
        let mut backgrounds = BTreeMap::new();
        for (&key, &atoms_per_gram) in composition_atoms {
            if !self.is_chosen(key) {
                continue;
            }
            let name = name_of(key.0, key.1);
            let Some(lines) = self.lines.get(&key) else {
                // An isotope selected through an element entry, or by the absence of `choose`, is
                // reported uncovered; only a nuclide named explicitly must have a file.
                let named_explicitly = self.choose.iter().any(|(_, entry)| {
                    matches!(entry, ChooseEntry::Nuclide(za, liso) if (*za, *liso) == key)
                });
                if !named_explicitly {
                    uncovered.push(name);
                    continue;
                }
                return Err(format!(
                    "self_shielding.geometry.choose selects {name}, but no resonance file supplies it"
                ).into());
            };
            let number_density = atoms_per_gram * density_g_cm3;
            let dilution = match self.background {
                GeometryBackground::None => 1.0,
                GeometryBackground::Potential => {
                    let others = (material_potential_per_cm
                        - potential_per_cm(key, atoms_per_gram))
                    .max(0.0);
                    backgrounds.insert(name.clone(), others);
                    1.0 + self.effective_length_cm * others
                }
            };
            // group -> (sum of w*G, sum of w, resonance count)
            let mut sums: BTreeMap<usize, (f64, f64, usize)> = BTreeMap::new();
            for line in lines {
                let Some(group) = group_of(boundaries_ev, line.energy_ev) else {
                    continue;
                };
                let g = sigmoid_factor(line.z(number_density, self.effective_length_cm) / dilution);
                let entry = sums.entry(group).or_insert((0.0, 0.0, 0));
                entry.0 += line.weight * g;
                entry.1 += line.weight;
                entry.2 += 1;
            }
            let mut scale_map = GroupScales::new();
            let mut rows = BTreeMap::new();
            let mut report_rows = Vec::new();
            for (group, (weighted, weight, count)) in sums {
                if weight <= 0.0 {
                    continue;
                }
                let factor = weighted / weight;
                scale_map.insert(group, factor);
                rows.insert(
                    group,
                    if self.capture_only {
                        [1.0, 1.0, 1.0, factor]
                    } else {
                        [factor; 4]
                    },
                );
                report_rows.push(GeometryGroupFactor {
                    group,
                    energy_min_eV: boundaries_ev[group],
                    energy_max_eV: boundaries_ev[group + 1],
                    resonances: count,
                    factor,
                });
            }
            let mut scales: [GroupScales; 4] = Default::default();
            if self.capture_only {
                scales[3] = scale_map;
            } else {
                for channel in &mut scales {
                    *channel = scale_map.clone();
                }
            }
            covered.insert(
                key,
                PreparedNuclide {
                    sigma_p_b: 0.0,
                    sigma0_eff_b: 0.0,
                    scales,
                },
            );
            applied.insert(name.clone(), rows);
            factors.insert(name.clone(), report_rows);
            if let Some(&count) = self.outside_range.get(&key) {
                dropped.insert(name.clone(), count);
            }
            densities.insert(name, number_density);
        }
        if require_complete && !uncovered.is_empty() {
            return Err(RunError::ContractGap(format!(
                "self_shielding: material nuclides lack resonance data: {}",
                uncovered.join(", ")
            )));
        }
        let mut unused: Vec<String> = self
            .lines
            .keys()
            .filter(|&&key| !composition_atoms.contains_key(&key) || !self.is_chosen(key))
            .map(|&(za, liso)| name_of(za, liso))
            .collect();
        unused.extend(
            self.isotopes_without_lines
                .iter()
                .map(|&(za, liso)| name_of(za, liso)),
        );
        Ok(ShieldPlan {
            covered,
            uncovered_targets: uncovered,
            sigma_p_estimated: Vec::new(),
            dilution: "geometry".into(),
            sigma0_fixed_b: None,
            sigma0_eff_b: BTreeMap::new(),
            applied,
            dilution_overrides: BTreeMap::new(),
            mixture: None,
            geometry: Some(GeometryReport {
                shape: self.shape.name().into(),
                length_cm: self.length_cm,
                height_cm: self.height_cm,
                effective_length_cm: self.effective_length_cm,
                density_g_cm3,
                reactions: if self.capture_only { "capture" } else { "all" }.into(),
                number_density_per_cm3: densities,
                factors,
                resonance_data_unused: unused,
                resonances_outside_range: dropped,
                background_per_cm: (self.background == GeometryBackground::Potential)
                    .then_some(backgrounds),
            }),
        })
    }
}
