//! Stage 2 of a run: the self-shielding plan, the fission-yield selection, the rate ledger, the depletion columns and the per-reaction rate scales the cross-section collapse uses.
use super::*;

impl PreparedRun {
    /// Stage 2 of a run: the self-shielding plan, the fission-yield selection, the rate ledger, the depletion columns and the per-reaction rate scales the cross-section collapse uses.
    #[allow(
        clippy::too_many_arguments,
        reason = "a stage of the run reads that many of the earlier stages' values"
    )]
    pub(super) fn collapse_inputs(
        &self,
        spec: &Spec,
        physical: &PhysicalInputs,
        lib: &ActivationLibrary,
        lib_targets: &[(i32, i32)],
        ch: &chain::Chain,
        phi: &[f64],
        bulk_inv: &composition::IsotopeInventory,
        yield_factors: &BTreeMap<(i32, i32, i32, i32), f64>,
        profiler: &mut RunProfiler,
    ) -> Result<CollapseInputs, String> {
        // ---- self-shielding (P19): the plan is fixed once per run — effective
        // dilution comes from the declared material composition, not evolved
        // inventories, and the spec temperature selects the table row.
        let shield_plan = match &self.shielding {
            Some(prepared) => {
                if let Some(table) = &prepared.table {
                    if table.boundaries_eV() != lib.boundaries_ev() {
                        return Err(
                            "self-shielding table boundaries_eV do not match the activation library boundaries"
                                .into(),
                        );
                    }
                }
                Some(
                    crate::shielding::ShieldPlan::build(
                        prepared.table.as_ref(),
                        prepared.geometry.as_ref(),
                        prepared.mixture.as_ref(),
                        &prepared.options,
                        bulk_inv,
                        lib.boundaries_ev(),
                        spec.material.density_g_cm3,
                        self.temperature_K.get(),
                        spec.options.require_shielding_complete,
                    )
                    .map_err(|error| profiler.refuse(error))?,
                )
            }
            None => None,
        };
        let fixed_fission_energy_ev = physical.fixed_fission_energy.map(|energy| energy.get());
        let selected_yields = self.select_fission_yields(
            spec,
            fixed_fission_energy_ev,
            lib,
            lib_targets,
            phi,
            yield_factors,
        )?;
        let effective_fission_yields = selected_yields.effective;
        let fission_yield_selection = selected_yields.selection;
        let fission_yield_weights = selected_yields.weights;
        for &(pza, pliso, ..) in yield_factors.keys() {
            if !effective_fission_yields.contains_key(&(pza, pliso)) {
                return Err(format!(
                    "yield_scale parent '{}' has no effective fission yields",
                    name_of(pza, pliso)
                ));
            }
        }
        let mut led = RateLedger::default();
        // P153: parents with a yield file that `fission_yields.parents` deselects send their fission to leakage
        if spec.fission_yields.parents.is_some() {
            led.fission_unselected_parents = self
                .fission_yields
                .keys()
                .copied()
                .filter(|&parent| !spec.fission_yields.selects(parent))
                .collect();
        }
        // FISPACT-II DEPLETION: the initial nuclides the table follows, and the loss rows the
        // rate assembly records for them (the solver's own collapsed rates; nothing is
        // recomputed). Present only when `summary.depletion` is true.
        let want_depletion = spec
            .summary
            .as_ref()
            .is_some_and(|options| options.depletion);
        let depletion_columns: Vec<(usize, (i32, i32), f64)> = if want_depletion {
            bulk_inv
                .iter()
                .filter(|(_, atoms)| **atoms > 0.0)
                .filter_map(|(&key, &atoms)| ch.index.get(&key).map(|&column| (column, key, atoms)))
                .collect()
        } else {
            Vec::new()
        };
        if want_depletion {
            led.record_loss_columns = Some(depletion_columns.iter().map(|c| c.0).collect());
        }
        let rate_scales: Option<std::collections::HashMap<usize, f64>> = spec
            .options
            .rate_scale
            .as_ref()
            .map(|m| {
                m.iter()
                    .map(|(k, v)| {
                        let row = k
                            .parse::<usize>()
                            .map_err(|_| format!("rate_scale key '{k}' is not a row index"))?;
                        if !v.is_finite() || *v <= 0.0 {
                            return Err(format!("rate_scale['{k}'] must be finite and positive"));
                        }
                        if row >= lib.rows().len() {
                            return Err(format!("rate_scale row {row} out of range"));
                        }
                        Ok((row, *v))
                    })
                    .collect()
            })
            .transpose()?;
        Ok(CollapseInputs {
            shield_plan,
            fixed_fission_energy_ev,
            effective_fission_yields,
            fission_yield_selection,
            fission_yield_weights,
            led,
            want_depletion,
            depletion_columns,
            rate_scales,
        })
    }
}

/// What `collapse_inputs` hands to the rest of the run.
pub(super) struct CollapseInputs {
    pub(super) shield_plan: Option<crate::shielding::ShieldPlan>,
    pub(super) fixed_fission_energy_ev: Option<f64>,
    pub(super) effective_fission_yields: HashMap<(i32, i32), fission::EffectiveYields>,
    pub(super) fission_yield_selection: Vec<serde_json::Value>,
    pub(super) fission_yield_weights: Vec<serde_json::Value>,
    pub(super) led: RateLedger,
    pub(super) want_depletion: bool,
    pub(super) depletion_columns: Vec<(usize, (i32, i32), f64)>,
    pub(super) rate_scales: Option<std::collections::HashMap<usize, f64>>,
}
