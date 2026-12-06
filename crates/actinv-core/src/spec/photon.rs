//! The photon output section: group structure, point-source dose and bremsstrahlung options.
use super::*;

/// The photon output section: group structure or boundaries in eV, dose response, build-up factor,
/// gamma-constant cutoff, and the point-source, bremsstrahlung, missing-spectra and X-ray options.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhotonOptions {
    #[serde(default = "photon_groups")]
    pub group_structure: String,
    #[serde(default)]
    pub group_boundaries_eV: Option<Vec<f64>>,
    #[serde(default)]
    pub response: Option<HashedFileRef>,
    #[serde(default = "build_up_two")]
    pub build_up_factor: f64,
    #[serde(default = "gamma_cutoff")]
    pub gamma_constant_cutoff_eV: f64,
    /// FISPACT-II `DOSE 2` analog: also report the dose rate at a distance from the step's
    /// photon source treated as a point source. Absent leaves every output unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_source: Option<PointSourceOptions>,
    /// FISPACT-II `BREMSSTRAHLUNG` analog: a separately reported bremsstrahlung photon
    /// component for the listed beta emitters. Absent leaves every output unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bremsstrahlung: Option<BremsstrahlungOptions>,
    /// FISPACT-II `SPEK` analog: what to do with a nuclide whose decay record gives a mean
    /// electromagnetic energy but no photon spectrum. `"report"` (default) books its power as
    /// unrepresented; `"estimate"` places an exponential estimate in the groups and reports
    /// dose bounds. The default leaves every output unchanged.
    #[serde(default, skip_serializing_if = "MissingSpectra::is_report")]
    pub missing_spectra: MissingSpectra,
    /// FISPACT-II `NOXRAY` analog: drop the decay records' X-ray spectra (STYP 9) from the photon
    /// source after scaling each nuclide's spectrum to its mean electromagnetic energy.
    #[serde(default, skip_serializing_if = "is_false")]
    pub exclude_xrays: bool,
}

/// Treatment of nuclides with a mean electromagnetic energy and no photon spectrum.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MissingSpectra {
    /// Report nuclides that lack a photon spectrum without estimating one.
    #[default]
    Report,
    /// Estimate a spectrum for such nuclides.
    Estimate,
}

impl MissingSpectra {
    fn is_report(&self) -> bool {
        *self == Self::Report
    }
}
fn photon_groups() -> String {
    "fispact-24".into()
}
fn build_up_two() -> f64 {
    2.0
}
fn gamma_cutoff() -> f64 {
    2.0e4
}
impl Default for PhotonOptions {
    fn default() -> Self {
        Self {
            group_structure: photon_groups(),
            group_boundaries_eV: None,
            response: None,
            build_up_factor: build_up_two(),
            gamma_constant_cutoff_eV: gamma_cutoff(),
            point_source: None,
            bremsstrahlung: None,
            missing_spectra: MissingSpectra::Report,
            exclude_xrays: false,
        }
    }
}

/// Smallest source-to-detector distance FISPACT-II accepts for `DOSE 2` (manual section 4.14:
/// a smaller `dist` is reset to 0.3 m). ACTINV rejects it instead of clamping.
pub const POINT_SOURCE_MIN_DISTANCE_M: f64 = 0.3;

/// Dry air near sea level, density 1.20479e-3 g/cm3: NIST Hubbell & Seltzer, X-Ray Mass
/// Attenuation Coefficients (NISTIR 5632), Table 2 (the material of the table-4 air curve).
const NIST_DRY_AIR_DENSITY_G_CM3: f64 = 1.20479e-3;

fn point_source_air_attenuation() -> bool {
    true
}
fn point_source_air_density() -> f64 {
    NIST_DRY_AIR_DENSITY_G_CM3
}

/// The point-source dose options: distance in metres and whether to apply air transmission.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointSourceOptions {
    /// Source-to-detector distance in metres; at least `POINT_SOURCE_MIN_DISTANCE_M`.
    pub distance_m: f64,
    /// Apply the air transmission `exp(-mu r)` of manual Eq. (63). Needs an
    /// `air_mass_attenuation` curve in the photon response.
    #[serde(default = "point_source_air_attenuation")]
    pub air_attenuation: bool,
    /// Air density converting the response's air mass attenuation to a linear coefficient.
    #[serde(default = "point_source_air_density")]
    pub air_density_g_cm3: f64,
}

/// The bremsstrahlung options: the canonical names of the nuclides to include.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BremsstrahlungOptions {
    /// Canonical nuclide names (`Cl36`, `Ar42`, `K42`), as FISPACT-II's `BREMSSTRAHLUNG` list.
    pub nuclides: Vec<String>,
}

impl Spec {
    /// The photon group boundaries in eV: the spec's own, or those of its named group structure.
    pub fn photon_boundaries(&self) -> Vec<f64> {
        match (
            &self.photon.group_boundaries_eV,
            self.photon.group_structure.as_str(),
        ) {
            (Some(v), _) => v.clone(),
            (None, "steiner-22") => crate::photon::STEINER_22_BOUNDARIES_EV.to_vec(),
            (None, _) => crate::photon::FISPACT_24_BOUNDARIES_EV.to_vec(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omitted_photon_fields_take_the_documented_defaults() {
        for options in [
            serde_json::from_str::<PhotonOptions>("{}").unwrap(),
            PhotonOptions::default(),
        ] {
            assert_eq!(options.group_structure, "fispact-24");
            assert_eq!(options.build_up_factor, 2.0);
            assert_eq!(options.gamma_constant_cutoff_eV, 2.0e4);
            assert_eq!(options.missing_spectra, MissingSpectra::Report);
            assert!(!options.exclude_xrays);
        }
    }
}
