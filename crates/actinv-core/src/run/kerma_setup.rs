//! Stage 5 of a run: the KERMA heating table (P126) loaded and matched to the chain, its uncovered composition nuclides, and each spectrum's heating terms per atom.
use super::*;

impl PreparedRun {
    /// Stage 5 of a run: the KERMA heating table (P126) loaded and matched to the chain, its uncovered composition nuclides, and each spectrum's heating terms per atom.
    pub(super) fn kerma_setup(
        &self,
        spec: &Spec,
        lib: &ActivationLibrary,
        ch: &chain::Chain,
        phi: &[f64],
        extra_spectra: &[&[f64]],
        bulk_inv: &composition::IsotopeInventory,
    ) -> Result<KermaSetup, RunError> {
        let kerma_loaded = match &spec.kerma {
            Some(options) => Some(LoadedKerma::load(
                options,
                spec.projectile.name(),
                lib.boundaries_ev(),
            )?),
            None => None,
        };
        // Heating is summed over chain states, so coverage is judged there: a composition isotope
        // with no decay record is not a chain state and heats nothing, whatever row matches it.
        let kerma_uncovered: Vec<String> = match &kerma_loaded {
            Some(loaded) => bulk_inv
                .keys()
                .filter(|&&(za, liso)| {
                    !ch.index.contains_key(&(za, liso)) || !loaded.table.covers(za, liso)
                })
                .map(|(za, liso)| name_of(*za, *liso))
                .collect(),
            None => Vec::new(),
        };
        // Chain-state composition nuclides with a heating row but no damage-energy row add nothing
        // to the damage-energy figure; listed only when the table carries damage rows at all.
        let kerma_damage_uncovered: Option<Vec<String>> = kerma_loaded
            .as_ref()
            .filter(|loaded| loaded.table.has_damage_energy())
            .map(|loaded| {
                bulk_inv
                    .keys()
                    .filter(|&&(za, liso)| {
                        ch.index.contains_key(&(za, liso))
                            && loaded.table.covers(za, liso)
                            && !loaded.table.covers_damage_energy(za, liso)
                    })
                    .map(|(za, liso)| name_of(*za, *liso))
                    .collect()
            });
        if let Some(loaded) = &kerma_loaded {
            if loaded.options.require_complete && !kerma_uncovered.is_empty() {
                let absent_note = if bulk_inv.keys().any(|key| !ch.index.contains_key(key)) {
                    " (a nuclide with no decay record is not a chain state and contributes no heating)"
                } else {
                    ""
                };
                return Err(RunError::ContractGap(format!(
                    "kerma: material nuclides lack table coverage: {}{absent_note}",
                    kerma_uncovered.join(", ")
                )));
            }
        }
        let kerma_terms: Vec<Vec<KermaTerm>> = match &kerma_loaded {
            Some(loaded) => std::iter::once(phi)
                .chain(extra_spectra.iter().copied())
                .map(|spectrum| kerma_terms_for(&loaded.table, &ch.keys, spectrum))
                .collect(),
            None => Vec::new(),
        };
        Ok(KermaSetup {
            kerma_loaded,
            kerma_uncovered,
            kerma_damage_uncovered,
            kerma_terms,
        })
    }
}

/// What `kerma_setup` hands to the rest of the run.
pub(super) struct KermaSetup {
    pub(super) kerma_loaded: Option<LoadedKerma>,
    pub(super) kerma_uncovered: Vec<String>,
    pub(super) kerma_damage_uncovered: Option<Vec<String>>,
    pub(super) kerma_terms: Vec<Vec<KermaTerm>>,
}
