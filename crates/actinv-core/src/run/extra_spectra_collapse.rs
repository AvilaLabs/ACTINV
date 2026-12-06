//! Stage 6 of a run: each extra step spectrum (and each overriding step library) collapsed to its own reaction triplets, derivative sets, fission rates and loss rates.
use super::*;

impl PreparedRun {
    /// Stage 6 of a run: each extra step spectrum (and each overriding step library) collapsed to its own reaction triplets, derivative sets, fission rates and loss rates.
    #[allow(
        clippy::too_many_arguments,
        reason = "a stage of the run reads that many of the earlier stages' values"
    )]
    pub(super) fn extra_spectra_collapse(
        &self,
        collapse: &super::collapse_context::CollapseContext<'_>,
        sched: &[PhysicalStep],
        step_spectrum_id: &[Option<usize>],
        extra_spectra: &[&[f64]],
        extra_libraries: &[Option<usize>],
        extra_irradiated: &[bool],
        fission_yield_weights: &mut Vec<serde_json::Value>,
        led: &mut RateLedger,
    ) -> Result<ExtraSpectraCollapse, String> {
        let super::collapse_context::CollapseContext {
            spec,
            lib,
            lib_targets,
            ch,
            override_view,
            shield_plan,
            effective_fission_yields,
            rate_scales,
            fixed_fission_energy_ev,
            yield_factors,
        } = *collapse;
        let mut react_extra: Vec<Vec<(usize, usize, f64)>> = Vec::new();
        // Extra spectra carry their own derivative sets under uncertainty: a
        // row's tangent direction is the collapse of its derivative edges under
        // that step's spectrum.
        let mut react_extra_assembly: Vec<chain::ReactionAssembly> = Vec::new();
        // The first collapse's ledger of each overriding library, emitted under `ledger.step_libraries`.
        let mut step_library_ledgers: Vec<Option<RateLedger>> =
            self.step_libraries.iter().map(|_| None).collect();
        // Per-atom fission rates under each override spectrum, for the opt-in fission count.
        let mut fission_rates_extra: Vec<BTreeMap<usize, f64>> = Vec::new();
        // Loss rates of the depletion table's nuclides under each override spectrum.
        let mut loss_rates_extra: Vec<Vec<chain::LossRate>> = Vec::new();
        // 1-based steps that use a spectrum (None = the base spectrum, Some(i) = extra spectrum i)
        let spectrum_steps = |id: Option<usize>| -> Vec<usize> {
            (0..sched.len())
                .filter(|&si| step_spectrum_id[si] == id)
                .map(|si| si + 1)
                .collect()
        };
        for entry in &mut *fission_yield_weights {
            entry["spectrum"] = 0.into();
            entry["steps"] = serde_json::json!(spectrum_steps(None));
            entry["library_slot"] = serde_json::Value::Null;
        }
        for (extra_index, (extra_phi, extra_slot)) in
            extra_spectra.iter().zip(extra_libraries).enumerate()
        {
            let (extra_lib, extra_targets): (&ActivationLibrary, &[(i32, i32)]) = match extra_slot {
                Some(slot) => (
                    &self.step_libraries[*slot].library,
                    self.step_libraries[*slot].library_targets.as_slice(),
                ),
                None => (lib, lib_targets.as_slice()),
            };
            // P153 rate_weighted: the mix depends on the spectrum, so each extra spectrum selects its own yields
            let extra_selected = if spec.fission_yields.energy == "rate_weighted" {
                let selected = self.select_fission_yields(
                    spec,
                    fixed_fission_energy_ev,
                    extra_lib,
                    extra_targets,
                    extra_phi,
                    yield_factors,
                )?;
                for entry in &selected.weights {
                    let mut entry = entry.clone();
                    entry["spectrum"] = (extra_index + 1).into();
                    entry["steps"] = serde_json::json!(spectrum_steps(Some(extra_index)));
                    entry["library_slot"] = serde_json::json!(extra_slot);
                    fission_yield_weights.push(entry);
                }
                Some(selected)
            } else {
                None
            };
            let extra_fission_yields = extra_selected
                .as_ref()
                .map_or(effective_fission_yields, |selected| &selected.effective);
            // a throwaway ledger per extra collapse: the base ledger already
            // recorded the channel universe; these calls only differ in phi
            let mut scratch = RateLedger {
                record_loss_columns: led.record_loss_columns.clone(),
                ..RateLedger::default()
            };
            if spec.uncertainty.is_some() {
                let assembly = chain::reaction_rates_with_derivatives(
                    extra_lib,
                    extra_targets,
                    extra_phi,
                    ch,
                    extra_fission_yields,
                    &mut scratch,
                    shield_plan.as_ref(),
                    rate_scales.as_ref(),
                    spec.options.gas,
                );
                react_extra.push(assembly.triplets.clone());
                react_extra_assembly.push(assembly);
            } else if let Some(view) = &override_view {
                if extra_irradiated[extra_index] {
                    view.check_spectrum(extra_phi)?;
                }
                react_extra.push(chain::reaction_rates(
                    view,
                    lib_targets,
                    extra_phi,
                    ch,
                    extra_fission_yields,
                    &mut scratch,
                    shield_plan.as_ref(),
                    rate_scales.as_ref(),
                    spec.options.gas,
                ));
            } else {
                react_extra.push(chain::reaction_rates(
                    extra_lib,
                    extra_targets,
                    extra_phi,
                    ch,
                    extra_fission_yields,
                    &mut scratch,
                    shield_plan.as_ref(),
                    rate_scales.as_ref(),
                    spec.options.gas,
                ));
            }
            fission_rates_extra.push(std::mem::take(&mut scratch.fission_rate_per_atom));
            loss_rates_extra.push(std::mem::take(&mut scratch.loss_rates));
            if let Some(slot) = extra_slot {
                if step_library_ledgers[*slot].is_none() {
                    step_library_ledgers[*slot] = Some(scratch);
                }
            }
        }
        Ok(ExtraSpectraCollapse {
            react_extra,
            react_extra_assembly,
            step_library_ledgers,
            fission_rates_extra,
            loss_rates_extra,
        })
    }
}

/// What `extra_spectra_collapse` hands to the rest of the run.
pub(super) struct ExtraSpectraCollapse {
    pub(super) react_extra: Vec<Vec<(usize, usize, f64)>>,
    pub(super) react_extra_assembly: Vec<chain::ReactionAssembly>,
    pub(super) step_library_ledgers: Vec<Option<RateLedger>>,
    pub(super) fission_rates_extra: Vec<BTreeMap<usize, f64>>,
    pub(super) loss_rates_extra: Vec<Vec<chain::LossRate>>,
}
