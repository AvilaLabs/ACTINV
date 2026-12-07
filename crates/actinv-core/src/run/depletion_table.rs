//! Stage 20 of a run: the opt-in depletion table: trace mode holds the reservoir constant, so it is depleted analytically from the same rates; coupled mode reads the evolved populations.
use super::*;

impl PreparedRun {
    /// Stage 20 of a run: the opt-in depletion table: trace mode holds the reservoir constant, so it is depleted analytically from the same rates; coupled mode reads the evolved populations.
    #[allow(
        clippy::too_many_arguments,
        reason = "a stage of the run reads that many of the earlier stages' values"
    )]
    pub(super) fn depletion_table(
        &self,
        spec: &Spec,
        want_depletion: bool,
        depletion_columns: &[(usize, (i32, i32), f64)],
        decay_relative_overrides: &BTreeMap<(i32, i32), f64>,
        lambda_eff: &[f64],
        mode: &str,
        led: &mut RateLedger,
        loss_rates_extra: &mut Vec<Vec<chain::LossRate>>,
        depletion_covariance: Option<LossCovariance>,
    ) -> Option<DepletionTracker> {
        want_depletion.then(|| {
            let tracked: Vec<Tracked> = depletion_columns
                .iter()
                .map(|&(column, key, atoms)| {
                    let relative = decay_relative_overrides.get(&key).copied().or_else(|| {
                        self.nuclides
                            .get(&key)
                            .filter(|nuclide| nuclide.half_life > 0.0)
                            .map(|nuclide| nuclide.d_half_life / nuclide.half_life)
                    });
                    Tracked {
                        key,
                        column,
                        initial_atoms: atoms,
                        lambda: lambda_eff[column],
                        lambda_relative: relative.filter(|relative| *relative > 0.0),
                    }
                })
                .collect();
            let mut slot_rates = vec![std::mem::take(&mut led.loss_rates)];
            slot_rates.append(loss_rates_extra);
            DepletionTracker::new(
                mode == "trace",
                spec.projectile.is_neutron(),
                tracked,
                slot_rates,
                depletion_covariance,
            )
        })
    }
}
