//! Stage 15 of a run: the formulation chosen for the run: trace (bulk held constant) or coupled, forced coupled by a partition (P124) or by a bulk nuclide that decays appreciably over the schedule (P133), and the refusals when an explicit mode contradicts that.
use super::*;

impl PreparedRun {
    /// Stage 15 of a run: the formulation chosen for the run: trace (bulk held constant) or coupled, forced coupled by a partition (P124) or by a bulk nuclide that decays appreciably over the schedule (P133), and the refusals when an explicit mode contradicts that.
    pub(super) fn mode_decision(
        &self,
        spec: &Spec,
        sched: &[PhysicalStep],
        decay_edges: &[(usize, usize, f64)],
        bulk: &HashMap<usize, f64>,
        ch: &chain::Chain,
        led: &RateLedger,
    ) -> Result<ModeDecision, String> {
        // A partition (P124) removes bulk atoms mid-run; the trace formulation holds the bulk
        // undepleted, so a partition schedule always solves the full coupled system.
        let has_partition = sched.iter().any(|step| !step.partition.is_empty());
        // P133: the trace reservoir is constant, so a bulk nuclide that decays appreciably over the
        // schedule (an activated restart inventory) needs the coupled system just as burn-up does.
        // Decay depth uses the effective lambda (decay_scale and half-life overrides included).
        let schedule_time_s: f64 = sched.iter().map(|step| step.duration().get()).sum();
        let mut bulk_decay_fraction_max = 0.0f64;
        let mut bulk_decay_nuclide = None;
        for &(r, c, v) in decay_edges {
            if r == c && v < 0.0 && bulk.contains_key(&c) {
                let fraction = -(v * schedule_time_s).exp_m1();
                if fraction > bulk_decay_fraction_max {
                    bulk_decay_fraction_max = fraction;
                    bulk_decay_nuclide = Some(ch.keys[c]);
                }
            }
        }
        let bulk_decays = bulk_decay_fraction_max >= 1e-6;
        let mode = match spec.options.mode.as_str() {
            "auto" if has_partition || bulk_decays => "coupled",
            "auto" => {
                if led.burnup_fraction_max < 1e-6 {
                    "trace"
                } else {
                    "coupled"
                }
            }
            m => m,
        }
        .to_owned();
        // the partition changed the formulation only when `auto` would otherwise have run trace
        let partition_forced_coupled = has_partition
            && spec.options.mode == "auto"
            && !bulk_decays
            && led.burnup_fraction_max < 1e-6;
        if bulk_decays && mode == "trace" {
            let (za, liso) = bulk_decay_nuclide.expect("set with the fraction");
            return Err(format!(
                "options.mode 'trace' holds the initial material constant, but {} decays by a fraction of \
                 {bulk_decay_fraction_max:.3e} over the schedule; use 'coupled' or 'auto'",
                name_of(za, liso)
            ));
        }
        if has_partition && mode == "trace" {
            return Err(
                "schedule partition is not supported with options.mode 'trace': the trace \
                 formulation holds the bulk material undepleted; use 'coupled' or 'auto'"
                    .into(),
            );
        }
        Ok(ModeDecision {
            has_partition,
            bulk_decays,
            bulk_decay_fraction_max,
            bulk_decay_nuclide,
            mode,
            partition_forced_coupled,
        })
    }
}

/// What `mode_decision` hands to the rest of the run.
pub(super) struct ModeDecision {
    pub(super) has_partition: bool,
    pub(super) bulk_decays: bool,
    pub(super) bulk_decay_fraction_max: f64,
    pub(super) bulk_decay_nuclide: Option<(i32, i32)>,
    pub(super) mode: String,
    pub(super) partition_forced_coupled: bool,
}
