//! Stage 4 of a run: each schedule step's spectrum and library resolved (P42), the extra spectra collapsed to their own reaction triplets, and which spectra actually irradiate.
use super::*;

impl PreparedRun {
    /// Stage 4 of a run: each schedule step's spectrum and library resolved (P42), the extra spectra collapsed to their own reaction triplets, and which spectra actually irradiate.
    pub(super) fn step_spectra<'a>(
        &'a self,
        spec: &Spec,
        lib: &ActivationLibrary,
        sched: &'a [PhysicalStep],
        phi: &[f64],
        override_view: &Option<crate::overrides::OverriddenLibrary<'_>>,
    ) -> Result<StepSpectra<'a>, String> {
        // ---- per-step spectra (P42): each step may override the base
        // spectrum; distinct override spectra collapse once each on the
        // groupwise rows (multi-spectrum specs never take the pre-collapsed
        // library path) and map back to their declaring steps.
        //
        // Schedule library overrides (`Step.library`) ride the same mechanism: a step on another library always
        // owns an extra spectrum entry, tagged with that library's slot, because its rates are collapsed from
        // that library's rows. Every library shares the decay chain, so the rate triplets are over the same
        // state indices and the state vector crosses a switch unchanged.
        let has_step_library = !self.step_libraries.is_empty();
        if let Some(feature) = spec.step_library_conflict() {
            return Err(format!(
                "schedule step library overrides cannot be combined with {feature}"
            ));
        }
        let (_, step_contexts) = spec.resolve_step_libraries()?;
        let mut step_spectrum_id: Vec<Option<usize>> = Vec::with_capacity(sched.len());
        let mut extra_spectra: Vec<&[f64]> = Vec::new();
        // The library slot each extra spectrum collapses against (None = base library); parallel to extra_spectra.
        let mut extra_libraries: Vec<Option<usize>> = Vec::new();
        for (si, step) in sched.iter().enumerate() {
            if let Some(sf) = &step.spectrum_flux {
                let vals: &[f64] = sf.values();
                if let Some(slot) = step.library {
                    // ensure_compatible matched the prepared libraries to this spec's, so the slot exists.
                    let step_library = &self.step_libraries[slot];
                    let declared = step_contexts[si].spectrum.ok_or_else(|| {
                        format!(
                            "schedule step {} on a library override has no spectrum",
                            si + 1
                        )
                    })?;
                    if step_library.library.group_count() != vals.len() {
                        return Err(format!(
                            "schedule step {} spectrum has {} groups but activation library '{}' has {}",
                            si + 1,
                            vals.len(),
                            step_library.reference.path,
                            step_library.library.group_count()
                        ));
                    }
                    if group_structure_mismatch(
                        Some(&declared.structure),
                        step_library.group_structure.as_deref(),
                    ) {
                        return Err(format!(
                            "schedule step {} spectrum group structure '{}' does not match activation-library group structure '{}'",
                            si + 1,
                            declared.structure,
                            step_library.group_structure.as_deref().unwrap_or_default()
                        ));
                    }
                    if let Some(boundaries) = &declared.boundaries_eV {
                        let stored = step_library.library.boundaries_ev();
                        if boundaries.len() != stored.len()
                            || boundaries.iter().zip(stored).any(|(declared, stored)| {
                                (declared - stored).abs()
                                    > 1e-12 * declared.abs().max(stored.abs()).max(1.0)
                            })
                        {
                            return Err(format!(
                                "schedule step {} spectrum boundaries do not match activation library '{}'",
                                si + 1,
                                step_library.reference.path
                            ));
                        }
                    }
                    step_library.library.validate_flux(vals)?;
                }
                let id = if step.library.is_none() && vals == phi {
                    None
                } else {
                    let pos = (0..extra_spectra.len())
                        .find(|&i| extra_libraries[i] == step.library && extra_spectra[i] == vals);
                    let pos = if let Some(p) = pos {
                        p
                    } else {
                        if step.library.is_none() {
                            lib.validate_flux(vals)?;
                        }
                        extra_spectra.push(vals);
                        extra_libraries.push(step.library);
                        extra_spectra.len() - 1
                    };
                    Some(pos)
                };
                step_spectrum_id.push(id);
            } else if step.library.is_some() {
                return Err(format!(
                    "schedule step {} on a library override has no spectrum",
                    si + 1
                ));
            } else {
                step_spectrum_id.push(None);
            }
        }
        // An absolute cross-section override needs the reaction to collapse to a positive value
        // under every spectrum an irradiating step uses; a cooling step never reads the cross
        // section, so its spectrum is not checked.
        let step_irradiates =
            |step: &PhysicalStep| step.multiplier().get() > 0.0 || step.power_w_per_g.is_some();
        let mut extra_irradiated = vec![false; extra_spectra.len()];
        let mut base_irradiated = false;
        for (step, id) in sched.iter().zip(&step_spectrum_id) {
            if step_irradiates(step) {
                match id {
                    Some(id) => extra_irradiated[*id] = true,
                    None => base_irradiated = true,
                }
            }
        }
        if let (Some(view), true) = (&override_view, base_irradiated) {
            view.check_spectrum(phi)?;
        }
        Ok(StepSpectra {
            has_step_library,
            step_spectrum_id,
            extra_spectra,
            extra_libraries,
            extra_irradiated,
        })
    }
}

/// What `step_spectra` hands to the rest of the run.
pub(super) struct StepSpectra<'a> {
    pub(super) has_step_library: bool,
    pub(super) step_spectrum_id: Vec<Option<usize>>,
    pub(super) extra_spectra: Vec<&'a [f64]>,
    pub(super) extra_libraries: Vec<Option<usize>>,
    pub(super) extra_irradiated: Vec<bool>,
}
