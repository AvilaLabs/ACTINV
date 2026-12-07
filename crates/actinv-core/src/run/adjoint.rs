//! Reverse-mode (adjoint) band propagation: the choice between the forward tangents and the
//! backward sweep, the per-step tape the forward pass records, and the sweep that turns the
//! deferred steps' responses into the compact sensitivity vectors `build_step_uncertainty` reads.
use super::*;

/// One schedule step as the backward sweep needs it.
pub(super) struct StepTape {
    /// The step matrix.
    pub(super) matrix: Csc,
    /// The state at the step's start, after any partition.
    pub(super) start: Vec<f64>,
    pub(super) dt: f64,
    pub(super) direction_scales: Vec<f64>,
    /// Partition operations applied before the step, in order: (members, sink position, kept).
    pub(super) partitions: Vec<(Vec<usize>, usize, f64)>,
    /// Tracked states whose negative nominal population was clipped to zero after the step.
    pub(super) clipped: Vec<usize>,
}

/// What a deferred step's band needs once the sweep has produced its sensitivities.
pub(super) struct DeferredBand {
    /// The options after the unmodeled-term resolution.
    pub(super) options: UncertaintyOptions,
    pub(super) nominal: ResponseSnapshot,
    pub(super) alternate: ResponseSnapshot,
}

/// Whether the band is propagated by the reverse sweep. `states` is the tracked state count.
///
/// Auto compares solve counts: a response injected at step `s` is swept back through `s` steps,
/// so `R` responses over `S` steps cost at most `R * (S + 1) / 2 * S` step solves per pole, against
/// the forward pass's `T * S` for `T` tangents; the adjoint is chosen when `R * (S + 1) < 2 * T`.
pub(super) fn use_adjoint(
    options: &UncertaintyOptions,
    runtime: &UncertaintyRuntime,
    steps: usize,
    states: usize,
) -> bool {
    if options.sensitivity_method == SensitivityMethod::Forward || runtime.tangents.is_empty() {
        return false;
    }
    if options.sensitivity_method == SensitivityMethod::Adjoint {
        return true;
    }
    AUTO_TAKES_ADJOINT
        && auto_prefers_adjoint(runtime.tangents.len(), steps, &options.responses, states)
}

/// Whether `auto` may take the adjoint. Off since P202-FAIL (ledger 405). The adjoint's sensitivities agreed with the
/// forward method's to 7e-15 of each response, but P202's band gate compared activity bands below the step's numerical
/// floor, whose numbers are roundoff in either method. A passing protocol turns it on.
const AUTO_TAKES_ADJOINT: bool = false;

/// The `auto` rule: the adjoint when `R * (S + 1) < 2 * T`, with `R` the listed responses, or the tracked states
/// plus five (every activity and the four heat responses, bounded above) when the list is empty or holds
/// `activity:*`.
pub(super) fn auto_prefers_adjoint(
    tangents: usize,
    steps: usize,
    responses: &[String],
    states: usize,
) -> bool {
    let listed = !responses.is_empty() && !responses.iter().any(|r| r == "activity:*");
    let responses = if listed { responses.len() } else { states + 5 };
    responses * (steps + 1) < tangents * 2
}

/// Runs the backward sweep over the recorded steps and returns, per step, each selected
/// response's compact sensitivity vector (one value per propagated parameter).
pub(super) fn adjoint_sweep(
    runtime: &UncertaintyRuntime,
    tapes: &[StepTape],
    deferred: &[DeferredBand],
    context: &ResponseContext<'_>,
    c: &Cram,
) -> Result<Vec<BTreeMap<String, Vec<f64>>>, String> {
    let parameter_count = runtime.directions.len();
    let state_count = tapes.first().map_or(0, |tape| tape.start.len());
    let mut active: Vec<Vec<f64>> = Vec::new();
    let mut gradients: Vec<Vec<f64>> = Vec::new();
    // (step, response) of each active adjoint, parallel to `active`
    let mut owners: Vec<(usize, String)> = Vec::new();
    for step in (0..tapes.len()).rev() {
        let tape = &tapes[step];
        let band = &deferred[step];
        for response in selected_responses(&band.options, &band.nominal) {
            let mut adjoint = vec![0.0; state_count];
            for (index, weight) in response_weights(
                &response,
                context.keep,
                context.positions,
                context.chain,
                context.nuclides,
            ) {
                adjoint[index] += weight;
            }
            active.push(adjoint);
            gradients.push(vec![0.0; parameter_count]);
            owners.push((step, response));
        }
        for adjoint in &mut active {
            for &k in &tape.clipped {
                adjoint[k] = 0.0;
            }
        }
        if std::env::var_os("ACTINV_TRACE").is_some() {
            eprintln!(
                "ACTINV_TRACE step={step} adjoint_step_start adjoints={}",
                active.len()
            );
        }
        let swept = step_adjoint(
            &tape.matrix,
            &tape.start,
            &active,
            &runtime.directions,
            &tape.direction_scales,
            tape.dt,
            c,
        )?;
        if std::env::var_os("ACTINV_TRACE").is_some() {
            eprintln!("ACTINV_TRACE step={step} adjoint_step_done");
        }
        active = swept.adjoints;
        for (total, contribution) in gradients.iter_mut().zip(&swept.gradients) {
            for (value, addition) in total.iter_mut().zip(contribution) {
                *value += addition;
            }
        }
        // the partition moved `(1 - kept)` of each member into the sink: the adjoint of
        // `t[k] -= (1 - kept) t[k]; t[sink] += (1 - kept) t[k]`, applied in reverse order
        for (members, sink, kept) in tape.partitions.iter().rev() {
            for adjoint in &mut active {
                let sink_value = adjoint[*sink];
                for &k in members {
                    adjoint[k] = kept * adjoint[k] + (1.0 - kept) * sink_value;
                }
            }
        }
    }
    let mut compact: Vec<BTreeMap<String, Vec<f64>>> = vec![BTreeMap::new(); tapes.len()];
    for ((step, response), gradient) in owners.into_iter().zip(gradients) {
        compact[step].insert(response, gradient);
    }
    Ok(compact)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(method: &str, responses: &[&str]) -> UncertaintyOptions {
        serde_json::from_value(serde_json::json!({
            "channels": ["flux"],
            "responses": responses,
            "sensitivity_method": method,
        }))
        .expect("uncertainty options parse")
    }

    fn runtime(tangents: usize) -> UncertaintyRuntime {
        UncertaintyRuntime {
            parameters: Vec::new(),
            decay_parameters: Vec::new(),
            yield_parameters: Vec::new(),
            flux_parameters: Vec::new(),
            flux_channel_requested: true,
            method: "test",
            band_name: "test",
            directions: Vec::new(),
            parameter_spectrum: Vec::new(),
            decay_channel_requested: false,
            yield_channel_requested: false,
            tangents: vec![vec![0.0]; tangents],
            propagated_parameter_positions: Vec::new(),
            covered_parameter_positions: Vec::new(),
            covariance: actinv_data::covariance::SparseCovariance::zeros(0),
            uncovered_library_rows: Vec::new(),
            absent_cross_parameter_pairs: 0,
            maximum_covariance_asymmetry_barn2: 0.0,
            excluded_blocks: Vec::new(),
            normal_multiplier: 1.96,
            alternate_y: Vec::new(),
            adjoint: false,
        }
    }

    #[test]
    fn use_adjoint_follows_the_method_the_tangents_and_the_auto_rule() {
        let few = ["activity:A", "activity:B"];
        // the forward method never takes the adjoint, with tangents or without
        assert!(!use_adjoint(
            &options("forward", &few),
            &runtime(100),
            3,
            10
        ));
        assert!(!use_adjoint(&options("forward", &few), &runtime(0), 3, 10));
        // an explicit adjoint is honoured when there are tangents, and refused when there are none
        assert!(use_adjoint(&options("adjoint", &few), &runtime(1), 3, 10));
        assert!(!use_adjoint(&options("adjoint", &few), &runtime(0), 3, 10));
        assert!(!use_adjoint(&options("auto", &few), &runtime(0), 3, 10));
        // auto: 2 responses x 4 < 2 x 100 tangents prefers the adjoint; 8 < 6 does not
        assert!(auto_prefers_adjoint(100, 3, &["a".into(), "b".into()], 10));
        assert!(!auto_prefers_adjoint(3, 3, &["a".into(), "b".into()], 10));
        assert_eq!(
            use_adjoint(&options("auto", &few), &runtime(100), 3, 10),
            AUTO_TAKES_ADJOINT && auto_prefers_adjoint(100, 3, &["a".into(), "b".into()], 10)
        );
        assert_eq!(
            use_adjoint(&options("auto", &few), &runtime(3), 3, 10),
            AUTO_TAKES_ADJOINT && auto_prefers_adjoint(3, 3, &["a".into(), "b".into()], 10)
        );
        // while the constant is off, auto stays forward even when the rule prefers the adjoint
        if !AUTO_TAKES_ADJOINT {
            assert!(!use_adjoint(&options("auto", &few), &runtime(100), 3, 10));
        }
    }
}
