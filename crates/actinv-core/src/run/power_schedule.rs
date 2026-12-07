//! Stage 13 of a run: the power-driven schedule steps (P126) checked against the rest of the spec and given a start-of-run flux estimate, which pruning and the burnup-mode decision need before the schedule is solved.
use super::*;

impl PreparedRun {
    /// Stage 13 of a run: the power-driven schedule steps (P126) checked against the rest of the spec and given a start-of-run flux estimate, which pruning and the burnup-mode decision need before the schedule is solved.
    #[allow(
        clippy::too_many_arguments,
        reason = "a stage of the run reads that many of the earlier stages' values"
    )]
    pub(super) fn power_schedule(
        &self,
        spec: &Spec,
        sched: &[PhysicalStep],
        kerma_loaded: &Option<LoadedKerma>,
        kerma_terms: &[Vec<KermaTerm>],
        step_spectrum_id: &[Option<usize>],
        bulk: &HashMap<usize, f64>,
    ) -> Result<PowerSchedule, String> {
        let has_power = sched.iter().any(|step| step.power_w_per_g.is_some());
        if has_power {
            if kerma_loaded.is_none() {
                return Err("power-driven schedule steps require a kerma section".into());
            }
            if spec.uncertainty.is_some() {
                return Err(
                    "power-driven schedule steps cannot be combined with uncertainty".into(),
                );
            }
            // The fission count and the routes analysis each run one matrix per step; a power step
            // is solved as several sub-intervals at different multipliers.
            if spec.options.fission.is_some() {
                return Err(
                    "power-driven schedule steps cannot be combined with options.fission".into(),
                );
            }
            if spec.pathways.is_some() {
                return Err("power-driven schedule steps cannot be combined with pathways".into());
            }
        }
        if spec.pathways.is_some() && sched.iter().any(|step| !step.partition.is_empty()) {
            return Err("schedule partition cannot be combined with pathways".into());
        }
        let mut estimated_multiplier: Vec<Option<f64>> = vec![None; sched.len()];
        let resolved = if has_power {
            let mut resolved = Vec::with_capacity(sched.len());
            for (si, step) in sched.iter().enumerate() {
                match step.power_w_per_g {
                    Some(target) => {
                        let terms = &kerma_terms[step_spectrum_id[si].map_or(0, |id| id + 1)];
                        let heating_per_unit: f64 = terms
                            .iter()
                            .map(|term| {
                                term.watts_per_atom * bulk.get(&term.state).copied().unwrap_or(0.0)
                            })
                            .sum();
                        if !heating_per_unit.is_finite() || heating_per_unit <= 0.0 {
                            return Err(format!(
                                "schedule step {}: the starting material has no kerma heating under \
                                 this step's spectrum, so a power target cannot set a flux",
                                si + 1
                            ));
                        }
                        let estimate = target / heating_per_unit;
                        estimated_multiplier[si] = Some(estimate);
                        resolved.push(
                            step.with_multiplier(
                                FluxMultiplier::new(estimate).map_err(|error| {
                                    format!("schedule step {}: {error}", si + 1)
                                })?,
                            ),
                        );
                    }
                    None => resolved.push(step.clone()),
                }
            }
            Some(resolved)
        } else {
            None
        };
        Ok(PowerSchedule {
            has_power,
            estimated_multiplier,
            resolved,
        })
    }
}

/// What `power_schedule` hands to the rest of the run: whether any step is power-driven, each step's
/// start-of-run flux estimate, and the schedule with those estimates as its multipliers (present only when
/// a step is power-driven).
pub(super) struct PowerSchedule {
    pub(super) has_power: bool,
    pub(super) estimated_multiplier: Vec<Option<f64>>,
    pub(super) resolved: Option<Vec<PhysicalStep>>,
}
