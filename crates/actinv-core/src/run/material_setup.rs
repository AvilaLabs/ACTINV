//! Stage 11 of a run: the declared material converted to atoms per gram, its composition diagnostics and, when a photon response is read, its element mass fractions.
use super::*;

impl PreparedRun {
    /// Stage 11 of a run: the declared material converted to atoms per gram, its composition diagnostics and, when a photon response is read, its element mass fractions.
    pub(super) fn material_setup(
        &self,
        spec: &Spec,
        nuclides: &HashMap<(i32, i32), decay::Nuclide>,
    ) -> Result<MaterialSetup, String> {
        let response = &self.response;
        let composition_total: f64 = spec.material.composition.values().sum();
        let (bulk_inv, cdiag) = composition::material_atoms_per_gram(
            &spec.material.composition,
            &spec.material.basis,
            nuclides,
        )?;
        let material_mass_fractions = if response.is_some() {
            composition::material_mass_fractions(
                &spec.material.composition,
                &spec.material.basis,
                nuclides,
            )?
        } else {
            BTreeMap::new()
        };
        Ok(MaterialSetup {
            composition_total,
            bulk_inv,
            cdiag,
            material_mass_fractions,
        })
    }
}

/// What `material_setup` hands to the rest of the run.
pub(super) struct MaterialSetup {
    pub(super) composition_total: f64,
    pub(super) bulk_inv: composition::IsotopeInventory,
    pub(super) cdiag: composition::CompositionDiag,
    pub(super) material_mass_fractions: BTreeMap<String, f64>,
}
