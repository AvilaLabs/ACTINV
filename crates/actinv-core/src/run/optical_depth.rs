//! Stage 14 of a run: the burn-up optical depth of every bulk nuclide over the schedule (kept on the rate ledger) and the largest product-column optical depth, the scale on which a flux re-normalisation stops being linear.
use super::*;

impl PreparedRun {
    /// Stage 14 of a run: the burn-up optical depth of every bulk nuclide over the schedule (kept on the rate ledger) and the largest product-column optical depth, the scale on which a flux re-normalisation stops being linear.
    #[allow(
        clippy::too_many_arguments,
        reason = "a stage of the run reads that many of the earlier stages' values"
    )]
    pub(super) fn optical_depth(
        &self,
        sched: &[PhysicalStep],
        has_step_library: bool,
        step_spectrum_id: &[Option<usize>],
        react: &[(usize, usize, f64)],
        react_extra: &[Vec<(usize, usize, f64)>],
        bulk: &HashMap<usize, f64>,
        ch: &chain::Chain,
        led: &mut RateLedger,
    ) -> OpticalDepth {
        let flux_weighted_time_s: f64 = sched
            .iter()
            .map(|step| (step.duration() * step.multiplier()).get())
            .sum();
        let mut burnup_optical_depth: BTreeMap<usize, f64> = BTreeMap::new();
        if has_step_library {
            // Each step depletes under its own library's rates, so the depth is summed step by step instead of
            // scaling the base rates by the whole schedule's flux-weighted time.
            for (si, step) in sched.iter().enumerate() {
                let step_time_s = (step.duration() * step.multiplier()).get();
                let step_react: &[(usize, usize, f64)] = match step_spectrum_id[si] {
                    Some(id) => &react_extra[id],
                    None => react,
                };
                for (r, c, v) in step_react {
                    if *r == *c && *v < 0.0 {
                        *burnup_optical_depth.entry(*c).or_insert(0.0) += -v * step_time_s;
                    }
                }
            }
        } else {
            for (r, c, v) in react {
                if *r == *c && *v < 0.0 {
                    *burnup_optical_depth.entry(*c).or_insert(0.0) += -v * flux_weighted_time_s;
                }
            }
        }
        // Product-column optical depth: the scale on which a flux
        // re-normalisation stops being linear — second-hop capture along
        // a product chain contributes at order (product depth)^2, so the
        // linear-scaling certificate bounds the correction by this depth.
        let mut product_optical_depth_max = 0.0f64;
        let mut product_optical_depth_nuclide = None;
        for (index, optical_depth) in burnup_optical_depth {
            let fraction = -(-optical_depth).exp_m1();
            if bulk.contains_key(&index) {
                if optical_depth > led.burnup_optical_depth_max {
                    led.burnup_optical_depth_max = optical_depth;
                    led.burnup_fraction_max = fraction;
                    led.burnup_nuclide = Some(ch.keys[index]);
                }
            } else if optical_depth > product_optical_depth_max {
                product_optical_depth_max = optical_depth;
                product_optical_depth_nuclide = Some(ch.keys[index]);
            }
        }
        OpticalDepth {
            flux_weighted_time_s,
            product_optical_depth_max,
            product_optical_depth_nuclide,
        }
    }
}

/// What `optical_depth` hands to the rest of the run.
pub(super) struct OpticalDepth {
    pub(super) flux_weighted_time_s: f64,
    pub(super) product_optical_depth_max: f64,
    pub(super) product_optical_depth_nuclide: Option<(i32, i32)>,
}
