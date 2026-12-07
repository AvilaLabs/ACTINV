//! The `self_shielding` option and its geometry and mixture sections.
use super::*;

/// Finite-dilution self-shielding (P19): a hash-pinned `actinv-shield-table-1`
/// supplies per-(nuclide, group, channel) Bondarenko factors on the frozen
/// sigma0 x temperature grid. At run time the covered nuclide's effective
/// dilution selects the factor; each group's unresolved-range overlap fraction
/// blends it in. Missing coverage is named in the ledger, never silently
/// treated as factor one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelfShieldingOptions {
    /// The Bondarenko table. Required unless `geometry` selects the
    /// resolved-resonance sigmoid-curve model instead (the two are exclusive,
    /// as FISPACT-II's PROBTABLE and SSFGEOMETRY are).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<HashedFileRef>,
    /// "composition" (default) computes per-nuclide sigma0 from the material
    /// composition; "fixed" applies `sigma0_b` to every covered nuclide.
    #[serde(default = "dilution_composition")]
    pub dilution: String,
    /// Required positive sigma0 in barns for dilution "fixed"; must be null
    /// (or absent) for "composition".
    #[serde(default)]
    pub sigma0_b: Option<f64>,
    /// Per-nuclide, per-group dilution cross sections in barns (FISPACT-II
    /// SSFDILUTION) that replace the computed background dilution of the
    /// Bondarenko path: nuclide name -> library group index (0-based,
    /// ascending energy) -> sigma0. Table mode only.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dilution_overrides: BTreeMap<String, BTreeMap<usize, f64>>,
    /// Universal-sigmoid-curve self-shielding of the resolved resonances for a
    /// foil, wire, sphere or cylinder target (FISPACT-II SSFGEOMETRY).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<SelfShieldingGeometry>,
    /// Run-time narrow-resonance self-shielding from the material's own pointwise cross sections. Exclusive
    /// with `table` and `geometry`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mixture: Option<SelfShieldingMixture>,
}

fn dilution_composition() -> String {
    "composition".into()
}

/// Geometry self-shielding (P129): target shape and size, the material
/// density that turns the declared composition into number densities, and the
/// ENDF-6 evaluations whose MF=2 resolved resonance parameters drive the
/// universal sigmoid curve (Martinho, Goncalves and Salgado).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelfShieldingGeometry {
    /// "foil", "wire", "sphere" or "cylinder".
    pub shape: String,
    /// Foil thickness, or wire/sphere/cylinder radius, in cm.
    pub length_cm: f64,
    /// Cylinder height in cm; required for "cylinder", rejected otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_cm: Option<f64>,
    /// Material density in g/cm^3: number density = atoms_per_gram * density. May be omitted when
    /// `material.density_g_cm3` is declared (the geometry then takes that value); when both are given they
    /// must agree to 1e-9 relative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density_g_cm3: Option<f64>,
    /// Hash-pinned ENDF-6 neutron evaluations (one nuclide each) carrying
    /// MF=2/MT=151 resolved resonance parameters.
    pub resonance_files: Vec<HashedFileRef>,
    /// Restrict the correction to these nuclides or elements (SSFCHOOSE);
    /// absent means every material nuclide the resonance files supply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choose: Option<Vec<String>>,
    /// "all" (default, as FISPACT-II applies the factor to every reaction of a
    /// shielded nuclide) or "capture" (radiative capture, MT 102, only).
    #[serde(default = "geometry_reactions_all")]
    pub reactions: String,
    /// Tape normalization applied to each resonance file before parsing: "none" (default), "endfb8" or
    /// "tendl", the same profiles as `build-library --profile`. ENDF/B-VIII.1 R-matrix evaluations such as
    /// Cu-63 need "endfb8". Absent means "none", and the spec echo is unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// What else the material puts in a resonance's way: "none" (absent; the universal curve's pure absorber,
    /// whose z counts only the nuclide's own density) or "potential", which divides each resonance's z by
    /// `1 + y * Sigma_m`. `Sigma_m` is the macroscopic potential scattering of the material's other nuclides
    /// (`4 pi a^2` with the ENDF channel radius) and `y` the effective length. For a pure absorber the two agree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
}

fn geometry_reactions_all() -> String {
    "all".into()
}

/// The target density of geometry self-shielding: the geometry's own value, else the material's.
/// Both given must agree to 1e-9 relative; one of the two is required.
pub fn resolve_geometry_density(own: Option<f64>, material: Option<f64>) -> Result<f64, String> {
    let valid = |value: f64| value.is_finite() && value > 0.0;
    match (own, material) {
        (Some(own), _) if !valid(own) => {
            Err("self_shielding.geometry.density_g_cm3 must be a positive finite number".into())
        }
        (None, Some(material)) if !valid(material) => {
            Err("material.density_g_cm3 must be finite and positive".into())
        }
        (Some(own), Some(material)) => {
            if (own - material).abs() > 1e-9 * own.abs().max(material.abs()) {
                Err(format!(
                    "self_shielding.geometry.density_g_cm3 {own} disagrees with material.density_g_cm3 {material}; give one of them or make them equal"
                ))
            } else {
                Ok(own)
            }
        }
        (Some(value), None) | (None, Some(value)) => Ok(value),
        (None, None) => {
            Err("self_shielding.geometry needs density_g_cm3 (or material.density_g_cm3)".into())
        }
    }
}

impl SelfShieldingGeometry {
    /// The density that turns the declared composition into number densities: the geometry's own,
    /// else the material's. Both given must agree to 1e-9 relative; one of the two is required.
    pub fn effective_density(&self, material_density_g_cm3: Option<f64>) -> Result<f64, String> {
        resolve_geometry_density(self.density_g_cm3, material_density_g_cm3)
    }

    /// The tape normalization profile of the resonance files; absent is `none`.
    pub fn normalize_profile(&self) -> Result<actinv_data::normalize::NormalizeProfile, String> {
        actinv_data::normalize::NormalizeProfile::parse(self.profile.as_deref().unwrap_or("none"))
            .map_err(|error| format!("self_shielding.geometry.profile: {error}"))
    }

    pub(super) fn validate(&self, material_density_g_cm3: Option<f64>) -> Result<(), String> {
        let shape = crate::shielding::GeometryShape::parse(&self.shape)?;
        self.normalize_profile()?;
        crate::shielding::GeometryBackground::parse(self.background.as_deref())?;
        // Dimensions: finite and positive, height only for a cylinder.
        shape.effective_length_cm(self.length_cm, self.height_cm)?;
        self.effective_density(material_density_g_cm3)?;
        if self.resonance_files.is_empty() {
            return Err(
                "self_shielding.geometry needs resonance data: resonance_files is empty".into(),
            );
        }
        match self.reactions.as_str() {
            "all" | "capture" => {}
            value => {
                return Err(format!(
                    "unknown self_shielding.geometry.reactions '{value}' (expected all or capture)"
                ));
            }
        }
        if let Some(choose) = &self.choose {
            if choose.is_empty() {
                return Err(
                    "self_shielding.geometry.choose must name at least one nuclide or element when present"
                        .into(),
                );
            }
            for raw in choose {
                actinv_data::composition::material_key(raw)
                    .map_err(|error| format!("self_shielding.geometry.choose: {error}"))?;
            }
        }
        Ok(())
    }
}

/// Mixture self-shielding: per-group resonance self-shielding factors computed at run time from the
/// pointwise cross sections of the declared material's nuclides (narrow-resonance flux weighting with the
/// mixture's own total), either reconstructed from ENDF-6 evaluations over their resolved ranges or given
/// directly as pointwise tables at the run temperature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelfShieldingMixture {
    /// Hash-pinned raw (0 K) ENDF-6 neutron evaluations, one material per nuclide, carrying MF=2/MT=151
    /// resolved resonance parameters and the MF=3 background.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evaluation_files: Vec<HashedFileRef>,
    /// Hash-pinned `actinv-pointwise-1` tables, one nuclide each, already at the run temperature (for example
    /// exported from an OpenMC HDF5 library); exclusive with `evaluation_files`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pointwise_files: Vec<HashedFileRef>,
    /// Tape normalization applied to each evaluation before parsing: "none" (default), "endfb8" or "tendl",
    /// the same profiles as `build-library --profile`. Absent means "none", and the spec echo is unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// Refuse the run when a composition nuclide above 1e-6 atom fraction has no evaluation file; otherwise
    /// such nuclides contribute their potential-scattering estimate to the mixture total and are listed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub require_complete: bool,
}

impl SelfShieldingMixture {
    /// The tape normalization profile of the evaluation files; absent is `none`.
    pub fn normalize_profile(&self) -> Result<actinv_data::normalize::NormalizeProfile, String> {
        actinv_data::normalize::NormalizeProfile::parse(self.profile.as_deref().unwrap_or("none"))
            .map_err(|error| format!("self_shielding.mixture.profile: {error}"))
    }

    /// "evaluation" or "pointwise": which kind of data file the mixture declares.
    pub fn data_kind(&self) -> &'static str {
        if self.pointwise_files.is_empty() {
            "evaluation"
        } else {
            "pointwise"
        }
    }

    /// The declared data files: the evaluations, else the pointwise tables.
    pub fn data_files(&self) -> &[HashedFileRef] {
        if self.pointwise_files.is_empty() {
            &self.evaluation_files
        } else {
            &self.pointwise_files
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        self.normalize_profile()?;
        match (self.evaluation_files.is_empty(), self.pointwise_files.is_empty()) {
            (true, true) => Err(
                "self_shielding.mixture needs cross-section data: evaluation_files and pointwise_files are empty"
                    .into(),
            ),
            (false, false) => Err(
                "self_shielding.mixture takes evaluation_files or pointwise_files, not both".into(),
            ),
            (true, false) if self.profile.is_some() => Err(
                "self_shielding.mixture.profile normalizes evaluation files; pointwise_files take none"
                    .into(),
            ),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_material_density_is_rejected_when_the_geometry_has_none() {
        for bad in [-1.0, 0.0, f64::NAN, f64::INFINITY] {
            let error = resolve_geometry_density(None, Some(bad)).unwrap_err();
            assert!(
                error.contains("material.density_g_cm3 must be finite and positive"),
                "{bad}: {error}"
            );
        }
        assert_eq!(resolve_geometry_density(None, Some(7.87)).unwrap(), 7.87);
    }

    #[test]
    fn invalid_geometry_density_is_rejected_even_beside_a_valid_material() {
        let error = resolve_geometry_density(Some(-2.0), Some(7.87)).unwrap_err();
        assert!(
            error.contains("geometry.density_g_cm3 must be a positive finite number"),
            "{error}"
        );
        let error = resolve_geometry_density(Some(f64::NAN), None).unwrap_err();
        assert!(error.contains("positive finite number"), "{error}");
    }

    #[test]
    fn densities_agree_within_one_part_in_a_billion_relative() {
        // |own - material| = 1e-7 against a tolerance of 1e-9 * 1e3 = 1e-6: agree
        let own = 1.0e3;
        let material = own * (1.0 + 1.0e-10);
        assert_eq!(resolve_geometry_density(Some(own), Some(material)), Ok(own));
        // |own - material| = 1.0 is exactly 1e-9 * 1e9: the boundary is inclusive
        assert_eq!(
            resolve_geometry_density(Some(1.0e9), Some(1.0e9 - 1.0)),
            Ok(1.0e9)
        );
        // 1.1 against 1.0 is far outside the tolerance
        let error = resolve_geometry_density(Some(1.0), Some(1.1)).unwrap_err();
        assert!(
            error.contains("disagrees with material.density_g_cm3"),
            "{error}"
        );
        // just beyond the tolerance at 1e3: |diff| = 1e-5 > 1e-6
        let error = resolve_geometry_density(Some(own), Some(own * (1.0 + 1.0e-8))).unwrap_err();
        assert!(error.contains("disagrees"), "{error}");
    }

    #[test]
    fn one_declared_density_is_used_and_none_is_an_error() {
        assert_eq!(resolve_geometry_density(Some(2.5), None), Ok(2.5));
        assert_eq!(resolve_geometry_density(None, Some(3.5)), Ok(3.5));
        let error = resolve_geometry_density(None, None).unwrap_err();
        assert!(error.contains("needs density_g_cm3"), "{error}");
    }
}
