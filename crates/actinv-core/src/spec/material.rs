//! The `material` section: mass and composition.
use super::*;

/// The `material` section: mass in grams, composition basis, composition by element, and optional
/// density in g/cm^3.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    #[serde(default = "one")]
    pub mass_g: f64,
    #[serde(default = "wt")]
    pub basis: String,
    pub composition: BTreeMap<String, f64>,
    /// Material mass density in g/cm^3. Converts a step's `power_W_cm3` to W per gram (P126) and
    /// supplies the step summary's per-cm^3 totals (P122).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density_g_cm3: Option<f64>,
}
fn one() -> f64 {
    1.0
}
fn wt() -> String {
    "wt_percent".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omitted_basis_and_mass_default_to_weight_percent_and_one_gram() {
        let material: Material = serde_json::from_str(r#"{"composition": {"FE": 100.0}}"#).unwrap();
        assert_eq!(material.basis, "wt_percent");
        assert_eq!(material.mass_g, 1.0);
        assert_eq!(material.density_g_cm3, None);
    }
}
