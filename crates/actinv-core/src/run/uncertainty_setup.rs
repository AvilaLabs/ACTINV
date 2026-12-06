//! Stage 8 of a run: the uncertainty runtime — collapsed covariance channels, their submatrix directions and the depletion table's loss covariance — built when the spec requests uncertainty and the library carries covariance.
use super::*;

/// Sparse directions of one spectrum's reaction derivatives, keyed by library row.
pub(super) type DirectionMap = BTreeMap<usize, Vec<(usize, usize, C64)>>;
/// Sparse directions of the independent fission yields, keyed by (parent ZA, parent LISO,
/// product ZA, product LISO).
pub(super) type YieldTangents = BTreeMap<(i32, i32, i32, i32), Vec<(usize, usize, C64)>>;
/// Builds the flux channel's parameters and directions from a dense library and the base
/// spectrum's derivative directions.
pub(super) type FluxChannelBuilder<'a> = dyn Fn(
        &library::Library,
        &BTreeMap<usize, Vec<(usize, usize, C64)>>,
    ) -> Result<(Vec<FluxParameter>, Vec<Csc>), String>
    + 'a;

/// Where the run is linearised for uncertainty: the spectra, the pruned start vector and the
/// derivative directions on the kept states.
#[derive(Clone, Copy)]
pub(super) struct Linearisation<'a> {
    pub(super) phi: &'a [f64],
    pub(super) extra_spectra: &'a [&'a [f64]],
    pub(super) m: usize,
    pub(super) y: &'a Vec<f64>,
    pub(super) derivative_subs: &'a [DirectionMap],
    pub(super) decay_sub: &'a DirectionMap,
    pub(super) yield_subs: &'a [YieldTangents],
}

impl PreparedRun {
    /// Stage 8 of a run: the uncertainty runtime — collapsed covariance channels, their submatrix directions and the depletion table's loss covariance — built when the spec requests uncertainty and the library carries covariance.
    #[allow(
        clippy::too_many_arguments,
        reason = "a stage of the run reads that many of the earlier stages' values"
    )]
    pub(super) fn uncertainty_setup(
        &self,
        collapse: &super::collapse_context::CollapseContext<'_>,
        lin: &Linearisation<'_>,
        nuclides: &HashMap<(i32, i32), decay::Nuclide>,
        build_flux_channel: &FluxChannelBuilder<'_>,
        flux_channel_requested: bool,
        want_depletion: bool,
        depletion_columns: &[(usize, (i32, i32), f64)],
        decay_relative_overrides: &BTreeMap<(i32, i32), f64>,
        override_ledger: &mut Vec<serde_json::Value>,
    ) -> Result<UncertaintySetup, String> {
        let super::collapse_context::CollapseContext {
            spec,
            lib,
            lib_targets,
            ch,
            shield_plan,
            effective_fission_yields,
            ..
        } = *collapse;
        let Linearisation {
            phi,
            extra_spectra,
            m,
            y,
            derivative_subs,
            decay_sub,
            yield_subs,
        } = *lin;
        let mut depletion_covariance: Option<LossCovariance> = None;
        let uncertainty_runtime = match (&self.covariance, &spec.uncertainty) {
            (Some(prepared), Some(options)) => {
                // Union of rows active under any step spectrum: a row's tangent
                // direction is spectrum-dependent, so parameters are (spectrum,
                // row) pairs and the covariance collapses jointly over all
                // spectra — the same physical per-group perturbation weighted
                // by each step's own flux shape.
                let active_rows: Vec<usize> = derivative_subs
                    .iter()
                    .flat_map(|subs| subs.keys().copied())
                    .collect::<BTreeSet<usize>>()
                    .into_iter()
                    .collect();
                let dense_library = lib.dense().ok_or(
                    "uncertainty propagation requires the verified dense activation library",
                )?;
                // When self-shielding is active the depletion folds per-group
                // scale factors into each row's collapsed cross section; the
                // covariance must collapse under the same per-row weights so
                // the sampled parameters mean the same thing the matrix uses.
                let row_scale = |row: usize, group: usize| -> f64 {
                    let Some(plan) = shield_plan.as_ref() else {
                        return 1.0;
                    };
                    let descriptor = dense_library.rows[row];
                    let Some(&(za, liso)) = lib_targets.get(descriptor.target) else {
                        return 1.0;
                    };
                    plan.row_scales(za, liso, descriptor.mt)
                        .and_then(|scales| scales.get(&group).copied())
                        .unwrap_or(1.0)
                };
                let phis: Vec<&[f64]> = std::iter::once(phi)
                    .chain(extra_spectra.iter().copied())
                    .collect();
                let mut collapsed = prepared.library.collapse_weighted_multi(
                    dense_library,
                    &phis,
                    &active_rows,
                    &row_scale,
                )?;
                let n_covered_rows = collapsed
                    .row_indices
                    .iter()
                    .copied()
                    .collect::<BTreeSet<usize>>()
                    .len();
                for (param, (&row, &cross_section)) in collapsed
                    .row_indices
                    .iter()
                    .zip(&collapsed.one_group_barns)
                    .enumerate()
                {
                    let phi_s = phis[collapsed.param_spectrum[param]];
                    let flux_denominator: f64 = phi_s.iter().sum();
                    let nominal = if flux_denominator == 0.0 {
                        0.0
                    } else if shield_plan.is_some() {
                        let first_flux_group = phi_s
                            .iter()
                            .position(|flux| *flux != 0.0)
                            .unwrap_or(phi_s.len());
                        let last_flux_group = phi_s
                            .iter()
                            .rposition(|flux| *flux != 0.0)
                            .map(|group| group + 1)
                            .unwrap_or(first_flux_group);
                        lib.collapse_row_scaled(
                            row,
                            phi_s,
                            flux_denominator,
                            first_flux_group,
                            last_flux_group,
                            &|group| row_scale(row, group),
                        )
                    } else {
                        lib.one_group(row, phi_s)
                    };
                    if cross_section.to_bits() != nominal.to_bits() {
                        return Err(format!(
                            "covariance collapse nominal cross section differs at library row {row}"
                        ));
                    }
                }
                // ADCROSS (P124): the named reaction's covered parameters take the declared
                // relative standard uncertainty; scaling a parameter's row and column leaves
                // every correlation unchanged.
                if spec
                    .overrides
                    .iter()
                    .any(|item| item.kind == "cross_section_uncertainty")
                {
                    let (scale, records) = crate::overrides::uncertainty_scales(
                        &spec.overrides,
                        lib.rows(),
                        lib_targets,
                        &collapsed.row_indices,
                        &collapsed.one_group_barns,
                        &collapsed.covariance_barn2,
                    )?;
                    crate::overrides::rescale_covariance(&mut collapsed.covariance_barn2, &scale);
                    override_ledger.extend(records);
                }
                if options.require_complete && !collapsed.uncovered_rows.is_empty() {
                    return Err(format!(
                        "require_complete rejected {} active activation rows without MF=33 self-covariance",
                        collapsed.uncovered_rows.len()
                    ));
                }
                let uncovered_share: HashMap<(usize, usize), f64> = collapsed
                    .row_indices
                    .iter()
                    .zip(&collapsed.param_spectrum)
                    .zip(&collapsed.uncovered_rate_fraction)
                    .map(|((&row, &spectrum), &share)| ((spectrum, row), share))
                    .collect();
                let covered_rows: BTreeMap<usize, usize> = collapsed
                    .row_indices
                    .iter()
                    .enumerate()
                    .map(|(position, row)| (*row, position))
                    .collect();
                let excluded_self: std::collections::BTreeSet<(usize, i32)> = collapsed
                    .excluded_blocks
                    .iter()
                    .filter(|block| block.mt == block.mt1)
                    .map(|block| (block.target, block.mt))
                    .collect();
                // One cross-section parameter per (spectrum, row): the
                // direction is the row's derivative set collapsed under that
                // spectrum, the nominal is its one-group value under that
                // spectrum, and the joint covariance rows keep the
                // cross-spectrum correlations.
                let n_spectra = phis.len();
                let restrict = options.restrict_tangents_to_covered;
                // Per-parameter reports index the emitted sensitivity vector
                // positionally — incompatible with a compact tangent set.
                // The flag is internal (study comparison); keep the guard
                // so any future caller gets an error, not wrong data.
                if restrict
                    && (options.voi.is_some()
                        || options.isomer.is_some()
                        || options.design.is_some())
                {
                    return Err("restrict_tangents_to_covered cannot combine with \
                         uncertainty.voi/isomer/design reporting"
                        .into());
                }
                // A covered parameter with zero collapsed variance has an
                // identically zero covariance row (Σ is PSD, so Σ_ii = 0
                // forces Σ_i* = 0): it contributes exactly zero to every
                // contraction and its tangent may be skipped without
                // approximation. Restricted runs drop it.
                let n_cov = n_covered_rows.min(collapsed.row_indices.len());
                let n_cov_total = n_spectra * n_cov;
                let mut zero_variance_pairs: HashSet<(usize, usize)> = HashSet::new();
                for spectrum in 0..n_spectra {
                    for (pi, &row_index) in collapsed.row_indices[..n_cov].iter().enumerate() {
                        let diag = spectrum * n_cov + pi;
                        if collapsed.covariance_barn2[diag * n_cov_total + diag] == 0.0 {
                            zero_variance_pairs.insert((spectrum, row_index));
                        }
                    }
                }
                if std::env::var_os("ACTINV_TRACE").is_some() {
                    eprintln!(
                        "ACTINV_TRACE cov covered_rows={n_covered_rows} \
                         covered_params={n_cov_total} zero_diag={} \
                         spectra={n_spectra}",
                        zero_variance_pairs.len()
                    );
                }
                let mut parameters = Vec::with_capacity(active_rows.len() * n_spectra);
                let mut directions = Vec::with_capacity(parameters.capacity());
                let mut parameter_spectrum = Vec::with_capacity(parameters.capacity());
                let mut position_of: HashMap<(usize, usize), usize> =
                    HashMap::with_capacity(parameters.capacity());
                let mut propagated_parameter_positions = Vec::new();
                for spectrum in 0..n_spectra {
                    let phi_s = phis[spectrum];
                    for &row_index in &active_rows {
                        let row = lib.rows()[row_index];
                        let &(za, liso) = lib_targets.get(row.target).ok_or_else(|| {
                            format!("activation row {row_index} has an invalid target index")
                        })?;
                        let covered = covered_rows.contains_key(&row_index);
                        let excluded = covered && excluded_self.contains(&(row.target, row.mt));
                        position_of.insert((spectrum, row_index), parameters.len());
                        parameters.push(SensitivityParameter {
                            library_row: row_index,
                            target: row.target,
                            target_nuclide: name_of(za, liso),
                            target_za: za,
                            target_liso: liso,
                            mt: row.mt,
                            zap: row.zap,
                            lfs: row.lfs,
                            lmf: row.lmf,
                            spectrum,
                            collapsed_cross_section_b: lib.one_group(row_index, phi_s),
                            covariance_covered: covered,
                            covariance_excluded: excluded,
                            uncovered_rate_fraction: uncovered_share
                                .get(&(spectrum, row_index))
                                .copied()
                                .unwrap_or(0.0),
                        });
                        // Restricted mode integrates a tangent only for
                        // covariance-covered rows: an uncovered parameter's
                        // tangent never enters the covered contraction, so
                        // integrating it is pure cost — its sensitivity
                        // record emits zero instead. A covered row whose
                        // collapsed variance is zero likewise contributes an
                        // exactly-zero row to every contraction — skipped.
                        if !restrict
                            || (covered && !zero_variance_pairs.contains(&(spectrum, row_index)))
                        {
                            propagated_parameter_positions.push(parameters.len() - 1);
                            let triplets = derivative_subs[spectrum]
                                .get(&row_index)
                                .map_or(&[][..], |triplets| triplets.as_slice());
                            directions.push(Csc::from_triplets(m, triplets));
                            parameter_spectrum.push(Some(spectrum));
                        }
                    }
                }
                // covered_parameter_positions aligns `parameters` positions to
                // the collapsed matrix's (spectrum-major) covered order.
                let mut covered_parameter_positions =
                    Vec::with_capacity(n_covered_rows * n_spectra);
                for spectrum in 0..n_spectra {
                    for &row_index in &collapsed.row_indices[..n_cov] {
                        if let Some(&position) = position_of.get(&(spectrum, row_index)) {
                            covered_parameter_positions.push(position);
                        }
                    }
                }
                let mut decay_parameters = Vec::new();
                let mut yield_parameters = Vec::new();
                let decay_channel_requested = options
                    .channels
                    .iter()
                    .any(|name| name == "decay_constants");
                let yield_channel_requested =
                    options.channels.iter().any(|name| name == "fission_yields");
                if decay_channel_requested {
                    for (&parent, triplets) in decay_sub {
                        let &(za, liso) = ch.keys.get(parent).ok_or_else(|| {
                            format!("decay parameter {parent} is outside the chain index")
                        })?;
                        // Effective lambda: honours a decay_scale factor
                        // the way every other response in this run does.
                        // The declared relative uncertainty attaches to the
                        // datum (unscaled half-life), so the propagated
                        // sigma scales with the effective lambda — the same
                        // convention as scaled yields.
                        let lambda = nuclides
                            .get(&(za, liso))
                            .map_or(0.0, |nuclide| nuclide.lambda());
                        let relative = self
                            .nuclides
                            .get(&(za, liso))
                            .filter(|nuclide| nuclide.half_life > 0.0)
                            .map_or(0.0, |nuclide| nuclide.d_half_life / nuclide.half_life);
                        // ADLAM (P124): a declared relative sigma replaces the datum's own.
                        let relative = decay_relative_overrides
                            .get(&(za, liso))
                            .copied()
                            .unwrap_or(relative);
                        decay_parameters.push(DecayParameter {
                            nuclide: name_of(za, liso),
                            za,
                            liso,
                            lambda_s: lambda,
                            standard_uncertainty_s: lambda * relative,
                            covered: relative > 0.0,
                        });
                        directions.push(Csc::from_triplets(m, triplets));
                        parameter_spectrum.push(None);
                    }
                }
                for &(za, liso) in decay_relative_overrides.keys() {
                    if !decay_parameters
                        .iter()
                        .any(|parameter| (parameter.za, parameter.liso) == (za, liso))
                    {
                        return Err(format!(
                            "override half_life_uncertainty '{}' names a nuclide with no decay-constant parameter in this run",
                            name_of(za, liso)
                        ));
                    }
                }
                if yield_channel_requested {
                    // A yield parameter exists per spectrum in which its parent
                    // fission rate is nonzero: the tangent direction rides the
                    // parent's collapsed rate, which is spectrum-dependent.
                    let yield_keys: BTreeSet<(i32, i32, i32, i32)> = yield_subs
                        .iter()
                        .flat_map(|subs| subs.keys().copied())
                        .collect();
                    for (spectrum, yield_sub) in yield_subs.iter().enumerate() {
                        for &(parent_za, parent_liso, product_za, product_liso) in &yield_keys {
                            let effective = effective_fission_yields.get(&(parent_za, parent_liso));
                            let yield_value = effective
                                .and_then(|yields| yields.products.get(&(product_za, product_liso)))
                                .copied()
                                .unwrap_or(0.0);
                            let standard_uncertainty = effective
                                .and_then(|yields| {
                                    yields.uncertainties.get(&(product_za, product_liso))
                                })
                                .copied()
                                .unwrap_or(0.0);
                            yield_parameters.push(YieldParameter {
                                parent_nuclide: name_of(parent_za, parent_liso),
                                parent_za,
                                parent_liso,
                                product_nuclide: name_of(product_za, product_liso),
                                product_za,
                                product_liso,
                                spectrum,
                                yield_value,
                                standard_uncertainty,
                                covered: standard_uncertainty > 0.0,
                            });
                            let triplets = yield_sub
                                .get(&(parent_za, parent_liso, product_za, product_liso))
                                .map_or(&[][..], |triplets| triplets.as_slice());
                            directions.push(Csc::from_triplets(m, triplets));
                            parameter_spectrum.push(Some(spectrum));
                        }
                    }
                }
                let (flux_parameters, flux_directions) =
                    build_flux_channel(dense_library, &derivative_subs[0])?;
                for direction in flux_directions {
                    directions.push(direction);
                    parameter_spectrum.push(Some(0));
                }
                // decay/yield parameters always propagate (declared-uncertainty
                // channels, few in number); their dense positions follow the
                // cross-section block.
                let xs_count = parameters.len();
                for i in 0..decay_parameters.len() {
                    propagated_parameter_positions.push(xs_count + i);
                }
                for i in 0..yield_parameters.len() {
                    propagated_parameter_positions.push(xs_count + decay_parameters.len() + i);
                }
                // P93 flux-channel parameters likewise always propagate; their
                // directions were pushed after the yield block.
                for i in 0..flux_parameters.len() {
                    propagated_parameter_positions
                        .push(xs_count + decay_parameters.len() + yield_parameters.len() + i);
                }
                // The depletion table's loss rows take their covariance from the same collapse
                // (flux weights, shielding scales and ADCROSS rescaling included).
                if want_depletion {
                    let tracked_columns: BTreeSet<usize> =
                        depletion_columns.iter().map(|c| c.0).collect();
                    depletion_covariance = Some(LossCovariance::from_collapsed(
                        &collapsed,
                        |row| {
                            let descriptor = lib.rows()[row];
                            descriptor.zap == -1
                                && lib_targets
                                    .get(descriptor.target)
                                    .and_then(|key| ch.index.get(key))
                                    .is_some_and(|column| tracked_columns.contains(column))
                        },
                        |row| {
                            let descriptor = lib.rows()[row];
                            (descriptor.target, descriptor.mt)
                        },
                    ));
                }
                // Restricted runs contract the quadratic form over nonzero
                // covariance entries only — MF=33 blocks are block-sparse, so
                // on wide-coverage chains this replaces a covered^2 scan per
                // response with one per stored pair. Row-major traversal is
                // bitwise-identical to the dense loop's nonzero terms.
                let (covariance_barn2, covariance_pairs) = if restrict {
                    let mut pairs = Vec::with_capacity(collapsed.covariance_barn2.len() / 16);
                    for row in 0..n_cov_total {
                        let base = row * n_cov_total;
                        for (column, &value) in collapsed.covariance_barn2[base..base + n_cov_total]
                            .iter()
                            .enumerate()
                        {
                            if value != 0.0 {
                                pairs.push((row as u32, column as u32, value));
                            }
                        }
                    }
                    (Vec::new(), Some(pairs))
                } else {
                    (collapsed.covariance_barn2, None)
                };
                Some(UncertaintyRuntime {
                    tangents: vec![vec![0.0; m]; propagated_parameter_positions.len()],
                    propagated_parameter_positions,
                    contract_pairs: covariance_pairs.is_some(),
                    covariance_pairs: covariance_pairs.unwrap_or_default(),
                    directions,
                    parameter_spectrum,
                    decay_channel_requested,
                    yield_channel_requested,
                    flux_channel_requested,
                    method: "local first-order propagation of spectrum-collapsed ENDF-6 MF=33 covariance",
                    band_name: "MF=33 nuclear-data band",
                    parameters,
                    decay_parameters,
                    yield_parameters,
                    flux_parameters,
                    covered_parameter_positions,
                    covariance_barn2,
                    uncovered_library_rows: collapsed.uncovered_rows,
                    absent_cross_parameter_pairs: collapsed.absent_cross_parameter_pairs,
                    maximum_covariance_asymmetry_barn2: collapsed.maximum_asymmetry_barn2,
                    excluded_blocks: collapsed.excluded_blocks,
                    normal_multiplier: uncertainty_report::normal_multiplier(
                        options.confidence_level,
                    ),
                    alternate_y: y.clone(),
                })
            }
            (None, Some(options)) => {
                // P93 flux-only mode: `spec.validate()` guarantees
                // `channels == ["flux"]` whenever covariance is absent.
                let dense_library = lib.dense().ok_or(
                    "uncertainty propagation requires the verified dense activation library",
                )?;
                let (flux_parameters, flux_directions) =
                    build_flux_channel(dense_library, &derivative_subs[0])?;
                let mut directions = Vec::with_capacity(flux_parameters.len());
                let mut parameter_spectrum = Vec::with_capacity(flux_parameters.len());
                for direction in flux_directions {
                    directions.push(direction);
                    parameter_spectrum.push(Some(0));
                }
                Some(UncertaintyRuntime {
                    tangents: vec![vec![0.0; m]; flux_parameters.len()],
                    propagated_parameter_positions: (0..flux_parameters.len()).collect(),
                    directions,
                    parameter_spectrum,
                    decay_channel_requested: false,
                    yield_channel_requested: false,
                    flux_channel_requested,
                    method: "first-order propagation of transport-tally statistical error (flux channel only)",
                    band_name: "transport-tally statistical-error band (flux channel only)",
                    parameters: Vec::new(),
                    decay_parameters: Vec::new(),
                    yield_parameters: Vec::new(),
                    flux_parameters,
                    covered_parameter_positions: Vec::new(),
                    covariance_barn2: Vec::new(),
                    covariance_pairs: Vec::new(),
                    contract_pairs: false,
                    uncovered_library_rows: Vec::new(),
                    absent_cross_parameter_pairs: 0,
                    maximum_covariance_asymmetry_barn2: 0.0,
                    excluded_blocks: Vec::new(),
                    normal_multiplier: uncertainty_report::normal_multiplier(
                        options.confidence_level,
                    ),
                    alternate_y: y.clone(),
                })
            }
            (None, None) => None,
            _ => return Err("prepared covariance state does not match the run spec".into()),
        };
        Ok(UncertaintySetup {
            uncertainty_runtime,
            depletion_covariance,
        })
    }
}

/// What `uncertainty_setup` hands to the rest of the run.
pub(super) struct UncertaintySetup {
    pub(super) uncertainty_runtime: Option<UncertaintyRuntime>,
    pub(super) depletion_covariance: Option<LossCovariance>,
}
