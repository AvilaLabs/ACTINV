//! One step's uncertainty: the flux parameters and the assembly of the step's sensitivity,
//! covariance and report blocks.
use super::*;

/// The forward source of a response's compact sensitivity vector: each propagated tangent
/// contracted with the response.
pub(super) fn forward_compact(
    runtime: &UncertaintyRuntime,
    context: &ResponseContext<'_>,
    response: &str,
) -> Vec<f64> {
    runtime
        .tangents
        .iter()
        .map(|tangent| {
            tangent_value(
                tangent,
                response,
                context.keep,
                context.positions,
                context.chain,
                context.nuclides,
            )
        })
        .collect()
}

/// `compact_of` yields, per selected response, one value per propagated parameter.
pub(super) fn build_step_uncertainty(
    runtime: &UncertaintyRuntime,
    options: &UncertaintyOptions,
    nominal: &ResponseSnapshot,
    alternate: &ResponseSnapshot,
    context: &ResponseContext<'_>,
    compact_of: &dyn Fn(&str) -> Vec<f64>,
) -> Result<StepUncertainty, RunError> {
    let mut responses = BTreeMap::new();
    for response in selected_responses(options, nominal) {
        // Compact tangents -> dense parameter positions: uncovered
        // parameters (no propagated row) emit zero sensitivity.
        let compact: Vec<f64> = compact_of(&response);
        let response_nominal = snapshot_value(nominal, &response);
        let mut values = vec![
            0.0;
            runtime.parameters.len()
                + runtime.decay_parameters.len()
                + runtime.yield_parameters.len()
                + runtime.flux_parameters.len()
        ];
        for (t, &position) in runtime.propagated_parameter_positions.iter().enumerate() {
            values[position] = compact[t];
        }
        let covered: Vec<f64> = runtime
            .covered_parameter_positions
            .iter()
            .map(|position| values[*position])
            .collect();
        let (variance, residue) =
            uncertainty_report::propagated_variance_sparse(&covered, &runtime.covariance)?;
        let response_unit = if response.starts_with("heat.") {
            "W g^-1"
        } else {
            "Bq g^-1"
        };
        let sensitivity_unit = format!("{response_unit} barn^-1");
        let xs_count = runtime.parameters.len();
        let decay_count = runtime.decay_parameters.len();
        let decay_channel = if decay_count > 0 || runtime.decay_channel_requested {
            let sensitivity_unit = format!("{response_unit} s");
            let activity_name = response.strip_prefix("activity:");
            let mut sensitivities = Vec::with_capacity(decay_count);
            let mut channel_variance = 0.0;
            let mut covered = 0usize;
            let mut total = 0usize;
            for (index, parameter) in runtime.decay_parameters.iter().enumerate() {
                let mut value = values[xs_count + index];
                // The response itself depends on lambda: activity X = lambda_X * n_X
                // carries the direct term n_X when X is the differentiated nuclide,
                // and each heat component carries n_X * E_X.
                let atoms = nominal
                    .activity
                    .get(parameter.nuclide.as_str())
                    .copied()
                    .unwrap_or(0.0)
                    / parameter.lambda_s;
                if activity_name == Some(parameter.nuclide.as_str()) {
                    value += atoms;
                } else if let Some(component) = response.strip_prefix("heat.") {
                    let energy = context
                        .nuclides
                        .get(&(parameter.za, parameter.liso))
                        .map(|nuclide| match component {
                            "alpha" => nuclide.e_heavy(),
                            "beta" => nuclide.e_light(),
                            "gamma" => nuclide.e_em(),
                            _ => nuclide.e_heavy() + nuclide.e_light() + nuclide.e_em(),
                        })
                        .unwrap_or(0.0);
                    value += atoms * energy * EV;
                }
                if value != 0.0 && parameter.covered {
                    channel_variance += (value * parameter.standard_uncertainty_s).powi(2);
                }
                if crate::uncertainty::counts_for_band(value * parameter.lambda_s, response_nominal)
                {
                    total += 1;
                    covered += usize::from(parameter.covered);
                }
                sensitivities.push(DecaySensitivityOut {
                    parameter: parameter.clone(),
                    value,
                    unit: sensitivity_unit.clone(),
                });
            }
            Some(ChannelData {
                variance: channel_variance,
                covered_parameters: covered,
                total_parameters: total,
                sensitivities,
            })
        } else {
            None
        };
        let yield_channel =
            if !runtime.yield_parameters.is_empty() || runtime.yield_channel_requested {
                let mut sensitivities = Vec::with_capacity(runtime.yield_parameters.len());
                let mut channel_variance = 0.0;
                let mut covered = 0usize;
                let mut total = 0usize;
                for (index, parameter) in runtime.yield_parameters.iter().enumerate() {
                    let value = values[xs_count + decay_count + index];
                    if value != 0.0 && parameter.covered {
                        channel_variance += (value * parameter.standard_uncertainty).powi(2);
                    }
                    if crate::uncertainty::counts_for_band(
                        value * parameter.yield_value,
                        response_nominal,
                    ) {
                        total += 1;
                        covered += usize::from(parameter.covered);
                    }
                    sensitivities.push(YieldSensitivityOut {
                        parameter: parameter.clone(),
                        value,
                        unit: response_unit.into(),
                    });
                }
                Some(ChannelData {
                    variance: channel_variance,
                    covered_parameters: covered,
                    total_parameters: total,
                    sensitivities,
                })
            } else {
                None
            };
        let yield_count = runtime.yield_parameters.len();
        let (flux_channel, flux_fully_correlated_bound) = if !runtime.flux_parameters.is_empty()
            || runtime.flux_channel_requested
        {
            let mut sensitivities = Vec::with_capacity(runtime.flux_parameters.len());
            let mut channel_variance = 0.0;
            let mut bound = 0.0;
            let mut covered = 0usize;
            let mut total = 0usize;
            for (index, parameter) in runtime.flux_parameters.iter().enumerate() {
                let value = values[xs_count + decay_count + yield_count + index];
                if value != 0.0 {
                    channel_variance += (value * parameter.standard_uncertainty_relative).powi(2);
                    bound += (value * parameter.standard_uncertainty_relative).abs();
                }
                if crate::uncertainty::counts_for_band(value, response_nominal) {
                    total += 1;
                    covered += 1;
                }
                sensitivities.push(FluxSensitivityOut {
                    parameter: parameter.clone(),
                    value,
                    unit: response_unit.into(),
                });
            }
            (
                Some(ChannelData {
                    variance: channel_variance,
                    covered_parameters: covered,
                    total_parameters: total,
                    sensitivities,
                }),
                Some(bound),
            )
        } else {
            (None, None)
        };
        // Restricted runs emit per-parameter records only for propagated
        // parameters — uncovered positions have no tangent and would emit
        // meaningless zeros at O(responses × all-rows) serialization cost.
        let sensitivities: Vec<SensitivityOut> = if options.restrict_tangents_to_covered {
            runtime
                .propagated_parameter_positions
                .iter()
                .filter(|&&position| position < xs_count)
                .map(|&position| SensitivityOut {
                    parameter: runtime.parameters[position].clone(),
                    value: values[position],
                    unit: sensitivity_unit.clone(),
                })
                .collect()
        } else {
            values
                .iter()
                .copied()
                .take(xs_count)
                .zip(&runtime.parameters)
                .map(|(value, parameter)| SensitivityOut {
                    parameter: parameter.clone(),
                    value,
                    unit: sensitivity_unit.clone(),
                })
                .collect()
        };
        let voi = if let Some(voi_options) = &options.voi {
            // Same total the band uses: MF=33 propagated variance plus the
            // declared diagonal channels.
            //
            // P93: the flux channel is deliberately left out of this total
            // and out of `build_voi` itself — VOI ranks *nuclear-data*
            // parameters an experiment could better-measure to shrink the
            // band, and a transport tally's statistical error is neither a
            // nuclear-data parameter nor something a measurement campaign
            // can improve (it shrinks only by running more particle
            // histories). Excluding it keeps every entry's share_fraction a
            // valid ratio over the nuclear-data variance it was designed to
            // rank, instead of being silently diluted by an unranked term.
            let total_variance = variance
                + decay_channel
                    .as_ref()
                    .map_or(0.0, |channel| channel.variance)
                + yield_channel
                    .as_ref()
                    .map_or(0.0, |channel| channel.variance);
            Some(build_voi(
                voi_options.top,
                runtime,
                &sensitivities,
                decay_channel.as_ref(),
                yield_channel.as_ref(),
                total_variance,
            )?)
        } else {
            None
        };
        let isomer = if let Some(isomer_options) = &options.isomer {
            // P93: flux excluded from this total for the same reason as VOI
            // above — it is not a nuclear-data channel the isomer partition
            // is classifying.
            let total_variance = variance
                + decay_channel
                    .as_ref()
                    .map_or(0.0, |channel| channel.variance)
                + yield_channel
                    .as_ref()
                    .map_or(0.0, |channel| channel.variance);
            let top = isomer_options
                .top
                .or_else(|| options.voi.as_ref().map(|v| v.top))
                .unwrap_or(20);
            Some(build_isomer(
                top,
                runtime,
                &sensitivities,
                decay_channel.as_ref(),
                yield_channel.as_ref(),
                total_variance,
            )?)
        } else {
            None
        };
        let design = if let Some(design_options) = &options.design {
            // P93: flux excluded from this total for the same reason as VOI
            // above — it is not a nuclear-data channel the design report is
            // classifying.
            let total_variance = variance
                + decay_channel
                    .as_ref()
                    .map_or(0.0, |channel| channel.variance)
                + yield_channel
                    .as_ref()
                    .map_or(0.0, |channel| channel.variance);
            let top = design_options
                .top
                .or_else(|| options.voi.as_ref().map(|v| v.top))
                .unwrap_or(20);
            Some(build_design(
                top,
                runtime,
                &sensitivities,
                decay_channel.as_ref(),
                yield_channel.as_ref(),
                total_variance,
            )?)
        } else {
            None
        };
        let mut report = uncertainty_report::response_band(BandInput {
            nominal: snapshot_value(nominal, &response),
            alternate: snapshot_value(alternate, &response),
            unit: response_unit.into(),
            confidence_level: options.confidence_level,
            normal_multiplier: runtime.normal_multiplier,
            variance,
            negative_variance_roundoff_removed: residue,
            sensitivities,
            decay_channel,
            fission_yield_channel: yield_channel,
            flux_channel,
            flux_fully_correlated_bound,
            unmodeled_relative: options.unmodeled_relative,
        })?;
        report.voi = voi;
        report.isomer = isomer;
        report.design = design;
        if options.require_complete && report.coverage != "complete" {
            return Err(RunError::ContractGap(format!(
                "uncertainty response '{response}' has partial coverage in a requested channel"
            )));
        }
        if options.sensitivity_lists == SensitivityLists::Counted {
            report.retain_counted();
        }
        responses.insert(response, report);
    }
    Ok(StepUncertainty {
        method: runtime.method,
        uncovered_library_rows: runtime.uncovered_library_rows.clone(),
        absent_cross_parameter_pairs: runtime.absent_cross_parameter_pairs,
        maximum_covariance_asymmetry_barn2: runtime.maximum_covariance_asymmetry_barn2,
        excluded_blocks: runtime.excluded_blocks.clone(),
        uncovered_decay_constants: runtime
            .decay_parameters
            .iter()
            .filter(|parameter| !parameter.covered)
            .map(|parameter| parameter.nuclide.clone())
            .collect(),
        uncovered_yield_products: runtime
            .yield_parameters
            .iter()
            .filter(|parameter| !parameter.covered)
            .map(|parameter| {
                format!(
                    "{} -> {}",
                    parameter.parent_nuclide, parameter.product_nuclide
                )
            })
            .collect(),
        responses,
    })
}

/// The spectrum-collapsed library normalizes its one-group rates by the flux
/// total, so it is defined only for a spectrum with a positive finite total. A
/// zero spectrum (an unreached mesh cell, a decay-only problem) is a legitimate
/// input that the groupwise data handle exactly, as pure decay.
pub(super) fn collapsible_spectrum(phi: &[f64]) -> Option<&[f64]> {
    let total: f64 = phi.iter().sum();
    (total.is_finite() && total > 0.0).then_some(phi)
}

/// P93: resolves the flux channel's per-group relative statistical error,
/// from the mesh cell's flux-file origin when present, otherwise from the
/// spec's own declared spectrum. Pulled out of `run_started_profiled` so the
/// "channel requested but no errors given" failure (for both the plain-spec
/// and the mesh-cell case) is unit-testable without a full run.
pub(super) fn resolve_flux_relative_error(
    spectrum: &Spectrum,
    flux_origin: Option<&MeshFluxOrigin<'_>>,
) -> Result<Vec<f64>, String> {
    match flux_origin {
        Some(origin) => origin
            .source_relative_error
            .map(|errors| errors.to_vec())
            .ok_or_else(|| {
                "uncertainty channel 'flux' requires the mesh cell's source relative_error"
                    .to_owned()
            }),
        None => spectrum.ascending_relative_error().ok_or_else(|| {
            "uncertainty channel 'flux' requires spectrum.relative_error".to_owned()
        }),
    }
}

/// P93: the flux channel's input-group basis for the base spectrum. A plain
/// spec's declared spectrum is always exactly library-group-aligned (an
/// existing invariant `run_started_profiled` checks), so its input groups
/// map to library groups by identity. A mesh cell's flux channel instead
/// uses the flux file's own source groups, mapped to library groups by the
/// same equal-lethargy rebin the nominal per-cell spectrum used.
pub(super) enum FluxInputGroups<'a> {
    Identity {
        boundaries_ev: &'a [f64],
        flux_per_group: &'a [f64],
        relative_error: &'a [f64],
        /// `spectrum.descending`: `flux_per_group`/`relative_error` here are
        /// already reordered ascending, but `FluxParameter.group` reports
        /// the group index as the spec declared it (protocol G1 "descending
        /// input mapped to the right groups"), so the reversal is undone
        /// only for that reported label.
        descending: bool,
    },
    Rebinned {
        boundaries_ev: &'a [f64],
        flux_per_group: &'a [f64],
        relative_error: &'a [f64],
        /// Per source group: the (library group, equal-lethargy weight)
        /// pairs its flux is distributed across.
        weights: Vec<Vec<(usize, f64)>>,
    },
}

/// P93: builds the flux channel's per-input-group parameters and directions
/// for the base spectrum. `derivative_sub_base` is `derivative_subs[0]`
/// (library_row -> kept-state (row, col, per_barn_s) triplets), already
/// computed for the nominal MF=33 differentiation and reused here without
/// re-assembling the reaction network.
///
/// The direction for library group `d` is the reaction-only matrix that a
/// unit flux confined to group `d` alone would produce (linearity: rate is
/// `sum_g phi_g * sigma_g`, so `d(rate)/d(phi_d) = sigma_d`), built once per
/// (row, group) pair actually active rather than by re-assembling the whole
/// reaction network per group. An input group's direction is that same
/// linear combination of destination-group blocks the flux file's own rebin
/// would send it through (identity for a plain spec). Summing every group's
/// direction reproduces the nominal reaction matrix exactly (P93 G1).
/// Per library row: `(library_row, (row, col, unit_factor))` triplets, where
/// `unit_factor = per_barn_s / total_flux` (the group-independent scale of
/// that row's direction, before the per-group cross section is folded in).
pub(super) type UnitRow = (usize, Vec<(usize, usize, f64)>);

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn build_flux_parameters(
    derivative_sub_base: &BTreeMap<usize, Vec<(usize, usize, C64)>>,
    dense_library: &library::Library,
    lib_targets: &[(i32, i32)],
    shield_plan: Option<&crate::shielding::ShieldPlan>,
    m: usize,
    phi: &[f64],
    input: &FluxInputGroups<'_>,
) -> Result<(Vec<FluxParameter>, Vec<Csc>), String> {
    let group_count = dense_library.group_count();
    let total_flux: f64 = phi.iter().sum();
    if total_flux.is_nan() || total_flux <= 0.0 {
        return Ok((Vec::new(), Vec::new()));
    }
    // Per active library row, the group-independent unit factor: +1 for a
    // normal or fission-product row, -1 for a loss row, the independent
    // yield for a fission-product row to an absent chain state — exactly
    // `per_barn_s / (rate_per_barn_s at the base spectrum)`, recovered
    // without re-deriving the row classification.
    let unit_rows: Vec<UnitRow> = derivative_sub_base
        .iter()
        .map(|(&library_row, entries)| {
            let scaled = entries
                .iter()
                .map(|&(row, col, per_barn_s)| (row, col, per_barn_s.re / total_flux))
                .collect();
            (library_row, scaled)
        })
        .collect();
    // D[d]: the reaction-only (row, col, value) triplets a unit flux in
    // library group d alone produces, summed once over every active row.
    let mut d_blocks: Vec<Vec<(usize, usize, f64)>> = vec![Vec::new(); group_count];
    for (library_row, entries) in &unit_rows {
        let row_descriptor = dense_library.rows[*library_row];
        let target = lib_targets.get(row_descriptor.target).copied();
        // `group` indexes `d_blocks` but is also used to look up the row's
        // cross section and its shielding scale at that same group, so a
        // plain range loop (not an iterator over `d_blocks`) is clearest.
        #[allow(clippy::needless_range_loop)]
        for group in 0..group_count {
            let mut sigma = dense_library.row_cross_section(*library_row, group);
            if sigma == 0.0 {
                continue;
            }
            if let Some(plan) = shield_plan {
                if let Some((za, liso)) = target {
                    if let Some(scales) = plan.row_scales(za, liso, row_descriptor.mt) {
                        sigma *= scales.get(&group).copied().unwrap_or(1.0);
                    }
                }
            }
            if sigma == 0.0 {
                continue;
            }
            for &(row, col, unit_factor) in entries {
                let value = unit_factor * sigma;
                if value != 0.0 {
                    d_blocks[group].push((row, col, value));
                }
            }
        }
    }
    let (boundaries_ev, flux_per_group, relative_error, descending) = match input {
        FluxInputGroups::Identity {
            boundaries_ev,
            flux_per_group,
            relative_error,
            descending,
        } => (
            *boundaries_ev,
            *flux_per_group,
            *relative_error,
            *descending,
        ),
        FluxInputGroups::Rebinned {
            boundaries_ev,
            flux_per_group,
            relative_error,
            ..
        } => (*boundaries_ev, *flux_per_group, *relative_error, false),
    };
    let mut parameters = Vec::new();
    let mut directions = Vec::new();
    for g in 0..flux_per_group.len() {
        let flux_g = flux_per_group[g];
        if flux_g.is_nan() || flux_g <= 0.0 {
            continue;
        }
        let e_g = relative_error[g];
        if e_g.is_nan() || e_g <= 0.0 {
            continue;
        }
        let mut combined: Vec<(usize, usize, C64)> = Vec::new();
        match input {
            FluxInputGroups::Identity { .. } => {
                for &(row, col, value) in &d_blocks[g] {
                    combined.push((row, col, C64::new(value * flux_g, 0.0)));
                }
            }
            FluxInputGroups::Rebinned { weights, .. } => {
                for &(destination, weight) in &weights[g] {
                    for &(row, col, value) in &d_blocks[destination] {
                        combined.push((row, col, C64::new(value * weight * flux_g, 0.0)));
                    }
                }
            }
        }
        // `group` is reported as the spec declared it: `g` is the
        // already-reordered ascending index, undone here only for the label.
        let declared_group = if descending {
            flux_per_group.len() - 1 - g
        } else {
            g
        };
        parameters.push(FluxParameter {
            spectrum: 0,
            group: declared_group,
            lower_bound_eV: boundaries_ev[g],
            upper_bound_eV: boundaries_ev[g + 1],
            flux_per_cm2_s: flux_g,
            standard_uncertainty_relative: e_g,
        });
        directions.push(Csc::from_triplets(m, &combined));
    }
    Ok((parameters, directions))
}
