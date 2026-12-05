//! The design report: positive-semidefinite reduction of a covariance block and the
//! ranked design parameters and reaction entries.
use super::*;

/// Dense Cholesky solve `A x = b`, kept as the independent positive-definite
/// reference for the P164 pseudo-inverse tests; `None` when not positive-definite.
#[cfg(test)]
pub(super) fn cholesky_solve(matrix: &[f64], n: usize, rhs: &[f64]) -> Option<Vec<f64>> {
    let mut lower = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..=i {
            let mut sum = matrix[i * n + j];
            for k in 0..j {
                sum -= lower[i * n + k] * lower[j * n + k];
            }
            if i == j {
                if !sum.is_finite() || sum <= 0.0 {
                    return None;
                }
                lower[i * n + i] = sum.sqrt();
            } else {
                lower[i * n + j] = sum / lower[j * n + j];
            }
        }
    }
    let mut x = rhs.to_vec();
    for i in 0..n {
        let mut sum = x[i];
        for j in 0..i {
            sum -= lower[i * n + j] * x[j];
        }
        x[i] = sum / lower[i * n + i];
    }
    for i in (0..n).rev() {
        let mut sum = x[i];
        for j in i + 1..n {
            sum -= lower[j * n + i] * x[j];
        }
        x[i] = sum / lower[i * n + i];
    }
    Some(x)
}

/// Relative eigenvalue floor for the P164 pseudo-inverse: modes with
/// `λ <= n · 1e-12 · λ_max` are treated as the block's null space. Block
/// entries are products of relative covariances and cross sections carried in
/// f64 (round-off ~1e-16), so exactly singular MF=33 blocks (fully correlated
/// groups, MT sums) show null eigenvalues at ~1e-16·λ_max; the floor leaves four
/// orders of headroom. A mode below the floor that carries real weight in `b`
/// is caught by the range check, not silently dropped.
pub(super) const PSD_EIGENVALUE_FLOOR: f64 = 1.0e-12;

/// A block is inconsistent when the part of `b` outside the kept eigenmodes
/// exceeds this fraction of `‖b‖`. For a positive-semidefinite joint covariance
/// `b` lies in the range of the block, so anything material is a defect.
pub(super) const PSD_RANGE_RESIDUAL: f64 = 1.0e-6;

/// Symmetric eigendecomposition by cyclic Jacobi sweeps run to round-off
/// (the study module's solver stops at 1e-12, too coarse to separate null
/// modes from the floor above). Returns (eigenvalues, row-major eigenvectors
/// with column j belonging to eigenvalue j), or `None` for nonfinite input.
pub(super) fn symmetric_eigen(a: &[f64], n: usize) -> Option<(Vec<f64>, Vec<f64>)> {
    if a.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let mut m = a.to_vec();
    // Symmetrise: the input is symmetric to round-off.
    for i in 0..n {
        for j in 0..i {
            let avg = 0.5 * (m[i * n + j] + m[j * n + i]);
            m[i * n + j] = avg;
            m[j * n + i] = avg;
        }
    }
    let mut v = vec![0.0f64; n * n];
    for i in 0..n {
        v[i * n + i] = 1.0;
    }
    let scale = m.iter().fold(0.0f64, |acc, x| acc.max(x.abs())).max(1e-300);
    for _ in 0..100 {
        let mut off = 0.0;
        for i in 0..n {
            for j in (i + 1)..n {
                off += m[i * n + j] * m[i * n + j];
            }
        }
        if off.sqrt() <= f64::EPSILON * 1.0e-2 * scale {
            break;
        }
        for p in 0..n {
            for q in (p + 1)..n {
                let apq = m[p * n + q];
                if apq == 0.0 {
                    continue;
                }
                let theta = 0.5 * (m[q * n + q] - m[p * n + p]) / apq;
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let t = if theta == 0.0 { 1.0 } else { t };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..n {
                    let (kp, kq) = (m[k * n + p], m[k * n + q]);
                    m[k * n + p] = c * kp - s * kq;
                    m[k * n + q] = s * kp + c * kq;
                }
                for k in 0..n {
                    let (pk, qk) = (m[p * n + k], m[q * n + k]);
                    m[p * n + k] = c * pk - s * qk;
                    m[q * n + k] = s * pk + c * qk;
                }
                for k in 0..n {
                    let (kp, kq) = (v[k * n + p], v[k * n + q]);
                    v[k * n + p] = c * kp - s * kq;
                    v[k * n + q] = s * kp + c * kq;
                }
            }
        }
    }
    Some(((0..n).map(|i| m[i * n + i]).collect(), v))
}

/// `bᵀ A⁺ b` for a symmetric positive-semidefinite block `A` (Moore–Penrose
/// pseudo-inverse over the eigenmodes above the floor). `None` when the block
/// is not positive-semidefinite (an eigenvalue below `-floor`), is nonfinite,
/// or `b` is materially outside the kept range — the caller names it
/// `ill_conditioned` rather than emitting a fake reduction. A zero `b` gives 0.
pub(super) fn psd_block_reduction(matrix: &[f64], n: usize, rhs: &[f64]) -> Option<f64> {
    let (eigenvalues, vectors) = symmetric_eigen(matrix, n)?;
    let lambda_max = eigenvalues.iter().cloned().fold(0.0f64, f64::max);
    let floor = n as f64 * PSD_EIGENVALUE_FLOOR * lambda_max;
    let mut reduction = 0.0;
    let mut explained = 0.0;
    for (k, &lambda) in eigenvalues.iter().enumerate() {
        if lambda < -floor {
            return None;
        }
        if lambda <= floor {
            continue;
        }
        let mut projection = 0.0;
        for (i, &b_i) in rhs.iter().enumerate() {
            projection += vectors[i * n + k] * b_i;
        }
        reduction += projection * projection / lambda;
        explained += projection * projection;
    }
    let norm_sq: f64 = rhs.iter().map(|b| b * b).sum();
    let residual_sq = (norm_sq - explained).max(0.0);
    if !norm_sq.is_finite() || !reduction.is_finite() {
        return None;
    }
    if residual_sq.sqrt() > PSD_RANGE_RESIDUAL * norm_sq.sqrt() {
        return None;
    }
    Some(reduction)
}

/// P60 measurement-design report: rank candidates by the variance a perfect
/// measurement *removes* — the Kalman-gain quantity `(Σ·s)_i²/Σ_ii` per
/// parameter and `(Σ·s)_Bᵀ Σ_BB⁻¹ (Σ·s)_B` per (target, MT) reaction block —
/// over the identical collapsed covariance `voi` and `isomer` already use.
pub(super) fn build_design(
    top: usize,
    runtime: &UncertaintyRuntime,
    sensitivities: &[SensitivityOut],
    decay_channel: Option<&ChannelData<DecaySensitivityOut>>,
    yield_channel: Option<&ChannelData<YieldSensitivityOut>>,
    total_variance: f64,
) -> Result<DesignReport, String> {
    let share_ranked = total_variance.is_finite() && total_variance > 0.0;
    let total_finite = total_variance.is_finite();
    let share = |reduction: f64| share_ranked.then_some(reduction / total_variance);
    let posterior = |reduction: f64| total_finite.then_some(total_variance - reduction);
    // A reduction is a nonnegative quadratic form; a materially negative value
    // indicates a non-PSD block, not round-off — fail rather than emit it.
    let clamp_roundoff = |reduction: f64| -> Result<(f64, Option<f64>), String> {
        if reduction >= 0.0 {
            return Ok((reduction, None));
        }
        if -reduction <= 1.0e-9 * total_variance.abs().max(1.0e-300) {
            return Ok((0.0, Some(reduction)));
        }
        Err(format!(
            "materially negative measurement reduction {reduction:.17e}"
        ))
    };

    let n_covered = runtime.covered_parameter_positions.len();
    let covered_sensitivity: Vec<f64> = runtime
        .covered_parameter_positions
        .iter()
        .map(|&position| sensitivities[position].value)
        .collect();
    // (Σ·s)_i for every covered row — shared by per-parameter reductions and
    // the per-reaction block solves.
    let mut sigma_s = vec![0.0; n_covered];
    for (row, slot) in sigma_s.iter_mut().enumerate() {
        let mut value = 0.0;
        for (column, &s_j) in covered_sensitivity.iter().enumerate() {
            value += runtime.covariance_barn2[row * n_covered + column] * s_j;
        }
        *slot = value;
    }

    let mut parameter_entries: Vec<DesignParameterEntry> = Vec::new();
    let mut unranked: BTreeMap<&'static str, VoiUnranked> = BTreeMap::new();
    let mut add_unranked = |channel: &'static str, sensitivity: f64| {
        let bucket = unranked.entry(channel).or_insert(VoiUnranked {
            count: 0,
            sensitivity_l2: 0.0,
        });
        bucket.count += 1;
        bucket.sensitivity_l2 += sensitivity * sensitivity;
    };
    // Covariance is per-(mat, MT): a measurement on a nuclide's file
    // conditions every MT block it touches, so blocks group by target.
    let mut reactions: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();

    for (row, &position) in runtime.covered_parameter_positions.iter().enumerate() {
        let parameter = &sensitivities[position].parameter;
        if parameter.covariance_excluded {
            continue;
        }
        let sigma_ii = runtime.covariance_barn2[row * n_covered + row];
        let variance_share = covered_sensitivity[row] * sigma_s[row];
        if !sigma_ii.is_finite() || sigma_ii <= 0.0 {
            continue;
        }
        // A zero-diagonal row is already perfectly known — conditioning on it
        // removes nothing — so it stays out of the block solve entirely.
        reactions
            .entry((parameter.target_za, parameter.target_liso))
            .or_default()
            .push(row);
        let (reduction, removed) = clamp_roundoff(sigma_s[row] * sigma_s[row] / sigma_ii)?;
        parameter_entries.push(DesignParameterEntry {
            channel: "cross_section_mf33",
            parameter: serde_json::to_value(parameter)
                .map_err(|_| "design parameter serialization failed")?,
            sensitivity: covered_sensitivity[row],
            standard_uncertainty: None,
            variance_reduction: reduction,
            share_of_total: share(reduction),
            posterior_variance: posterior(reduction),
            reduction_at_half_uncertainty: None,
            variance_share: Some(variance_share),
            negative_reduction_roundoff_removed: removed,
        });
    }
    for record in sensitivities {
        if record.value != 0.0
            && (!record.parameter.covariance_covered || record.parameter.covariance_excluded)
        {
            add_unranked("cross_section_mf33", record.value);
        }
    }
    if let Some(channel) = decay_channel {
        for record in &channel.sensitivities {
            let sensitivity = record.value;
            if record.parameter.covered {
                let reduction = (sensitivity * record.parameter.standard_uncertainty_s).powi(2);
                parameter_entries.push(DesignParameterEntry {
                    channel: "decay_constants",
                    parameter: serde_json::to_value(&record.parameter)
                        .map_err(|_| "design parameter serialization failed")?,
                    sensitivity,
                    standard_uncertainty: Some(record.parameter.standard_uncertainty_s),
                    variance_reduction: reduction,
                    share_of_total: share(reduction),
                    posterior_variance: posterior(reduction),
                    reduction_at_half_uncertainty: Some(0.75 * reduction),
                    variance_share: Some(reduction),
                    negative_reduction_roundoff_removed: None,
                });
            } else if sensitivity != 0.0 {
                add_unranked("decay_constants", sensitivity);
            }
        }
    }
    if let Some(channel) = yield_channel {
        for record in &channel.sensitivities {
            let sensitivity = record.value;
            if record.parameter.covered {
                let reduction = (sensitivity * record.parameter.standard_uncertainty).powi(2);
                parameter_entries.push(DesignParameterEntry {
                    channel: "fission_yields",
                    parameter: serde_json::to_value(&record.parameter)
                        .map_err(|_| "design parameter serialization failed")?,
                    sensitivity,
                    standard_uncertainty: Some(record.parameter.standard_uncertainty),
                    variance_reduction: reduction,
                    share_of_total: share(reduction),
                    posterior_variance: posterior(reduction),
                    reduction_at_half_uncertainty: Some(0.75 * reduction),
                    variance_share: Some(reduction),
                    negative_reduction_roundoff_removed: None,
                });
            } else if sensitivity != 0.0 {
                add_unranked("fission_yields", sensitivity);
            }
        }
    }

    let mut reaction_entries: Vec<DesignReactionEntry> = Vec::new();
    for (&(target_za, target_liso), rows) in &reactions {
        let n = rows.len();
        let mts: Vec<i32> = {
            let mut set: BTreeSet<i32> = BTreeSet::new();
            for &row in rows {
                set.insert(
                    sensitivities[runtime.covered_parameter_positions[row]]
                        .parameter
                        .mt,
                );
            }
            set.into_iter().collect()
        };
        let mut block = vec![0.0; n * n];
        for (a, &row_a) in rows.iter().enumerate() {
            for (b, &row_b) in rows.iter().enumerate() {
                block[a * n + b] = runtime.covariance_barn2[row_a * n_covered + row_b];
            }
        }
        let rhs: Vec<f64> = rows.iter().map(|&row| sigma_s[row]).collect();
        match psd_block_reduction(&block, n, &rhs) {
            Some(reduction) => {
                let (reduction, _) = clamp_roundoff(reduction)?;
                reaction_entries.push(DesignReactionEntry {
                    target_za,
                    target_liso,
                    mts,
                    status: "emitted",
                    covered_parameters: n,
                    variance_reduction: Some(reduction),
                    share_of_total: share(reduction),
                    posterior_variance: posterior(reduction),
                });
            }
            None => reaction_entries.push(DesignReactionEntry {
                target_za,
                target_liso,
                mts,
                status: "ill_conditioned",
                covered_parameters: n,
                variance_reduction: None,
                share_of_total: None,
                posterior_variance: None,
            }),
        }
    }

    parameter_entries.sort_by(|left, right| {
        right
            .variance_reduction
            .abs()
            .total_cmp(&left.variance_reduction.abs())
    });
    parameter_entries.truncate(top);
    reaction_entries.sort_by(compare_reaction_entries);
    reaction_entries.truncate(top);
    for bucket in unranked.values_mut() {
        bucket.sensitivity_l2 = bucket.sensitivity_l2.sqrt();
    }
    Ok(DesignReport {
        total_propagated_variance: total_variance,
        top_parameters: parameter_entries,
        top_reactions: reaction_entries,
        unranked,
    })
}

/// P164 ordering of reaction-block candidates: blocks with a computed
/// reduction first, largest first; blocks without one (`ill_conditioned`) keep
/// their relative order after every computed block.
pub(super) fn compare_reaction_entries(
    left: &DesignReactionEntry,
    right: &DesignReactionEntry,
) -> std::cmp::Ordering {
    match (left.variance_reduction, right.variance_reduction) {
        (Some(l), Some(r)) => r.total_cmp(&l),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}
