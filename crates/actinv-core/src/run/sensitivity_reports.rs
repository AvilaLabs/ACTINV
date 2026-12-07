//! Response snapshots and the reports built from them: value of information and isomer
//! channel attribution.
use super::*;

pub(super) struct ResponseSnapshot {
    pub(super) heat: [f64; 4],
    pub(super) activity: BTreeMap<String, f64>,
}

pub(super) struct ResponseContext<'a> {
    pub(super) keep: &'a [usize],
    pub(super) positions: &'a [usize],
    pub(super) chain: &'a chain::Chain,
    pub(super) nuclides: &'a HashMap<(i32, i32), decay::Nuclide>,
}

pub(super) fn response_snapshot(
    state: &[f64],
    keep: &[usize],
    chain: &chain::Chain,
    nuclides: &HashMap<(i32, i32), decay::Nuclide>,
    bulk_heat_split: (f64, f64, f64),
    bulk_activity: &BTreeMap<String, f64>,
) -> ResponseSnapshot {
    let (mut alpha, mut beta, mut gamma) = bulk_heat_split;
    let mut activity = bulk_activity.clone();
    for (subspace, &atoms) in state.iter().enumerate() {
        let global = keep[subspace];
        if global == chain.leak || global == chain.unit || atoms <= 0.0 {
            continue;
        }
        let Some(&key) = chain.keys.get(global) else {
            continue;
        };
        let Some(nuclide) = nuclides.get(&key) else {
            continue;
        };
        let decay_rate = nuclide.lambda();
        if decay_rate <= 0.0 {
            continue;
        }
        // a hybrid reservoir nuclide's tracked population adds to its bulk activity
        *activity.entry(name_of(key.0, key.1)).or_insert(0.0) += decay_rate * atoms;
        alpha += decay_rate * atoms * nuclide.e_heavy() * EV;
        beta += decay_rate * atoms * nuclide.e_light() * EV;
        gamma += decay_rate * atoms * nuclide.e_em() * EV;
    }
    ResponseSnapshot {
        heat: [alpha + beta + gamma, alpha, beta, gamma],
        activity,
    }
}

pub(super) fn selected_responses(
    options: &UncertaintyOptions,
    nominal: &ResponseSnapshot,
) -> Vec<String> {
    let mut selected = std::collections::BTreeSet::new();
    if options.responses.is_empty() {
        for response in ["heat.total", "heat.alpha", "heat.beta", "heat.gamma"] {
            selected.insert(response.to_owned());
        }
        for nuclide in nominal.activity.keys() {
            selected.insert(format!("activity:{nuclide}"));
        }
    } else {
        for response in &options.responses {
            if response == "activity:*" {
                for nuclide in nominal.activity.keys() {
                    selected.insert(format!("activity:{nuclide}"));
                }
            } else {
                selected.insert(response.clone());
            }
        }
    }
    selected.into_iter().collect()
}

pub(super) fn snapshot_value(snapshot: &ResponseSnapshot, response: &str) -> f64 {
    match response {
        "heat.total" => snapshot.heat[0],
        "heat.alpha" => snapshot.heat[1],
        "heat.beta" => snapshot.heat[2],
        "heat.gamma" => snapshot.heat[3],
        "activity.total" => snapshot.activity.values().sum(),
        _ => response
            .strip_prefix("activity:")
            .and_then(|name| snapshot.activity.get(name))
            .copied()
            .unwrap_or(0.0),
    }
}

pub(super) fn tangent_value(
    tangent: &[f64],
    response: &str,
    keep: &[usize],
    positions: &[usize],
    chain: &chain::Chain,
    nuclides: &HashMap<(i32, i32), decay::Nuclide>,
) -> f64 {
    if let Some(name) = response.strip_prefix("activity:") {
        return chain
            .keys
            .iter()
            .position(|key| name_of(key.0, key.1) == name)
            .and_then(|global| {
                let subspace = positions[global];
                (subspace != usize::MAX).then_some((global, subspace))
            })
            .map(|(global, subspace)| {
                nuclides
                    .get(&chain.keys[global])
                    .map(|nu| nu.lambda())
                    .unwrap_or(chain.lambda[global])
                    * tangent[subspace]
            })
            .unwrap_or(0.0);
    }
    if response == "activity.total" {
        // sensitivity of total activity: sum over radioactive nuclides of
        // λ·dn/dp — propagated through the full covariance, so
        // cross-nuclide terms are not dropped
        let mut value = 0.0;
        for (subspace, derivative) in tangent.iter().enumerate() {
            let global = keep[subspace];
            if global == chain.leak || global == chain.unit {
                continue;
            }
            value += nuclides
                .get(&chain.keys[global])
                .map(|nu| nu.lambda())
                .unwrap_or(chain.lambda[global])
                * derivative;
        }
        return value;
    }
    let component = match response {
        "heat.total" => 0,
        "heat.alpha" => 1,
        "heat.beta" => 2,
        "heat.gamma" => 3,
        _ => unreachable!("validated response selector"),
    };
    let mut value = 0.0;
    for (subspace, derivative) in tangent.iter().enumerate() {
        let global = keep[subspace];
        if global == chain.leak || global == chain.unit {
            continue;
        }
        let Some(nuclide) = chain.keys.get(global).and_then(|key| nuclides.get(key)) else {
            continue;
        };
        let energy = match component {
            1 => nuclide.e_heavy(),
            2 => nuclide.e_light(),
            3 => nuclide.e_em(),
            _ => nuclide.e_heavy() + nuclide.e_light() + nuclide.e_em(),
        };
        value += nuclide.lambda() * derivative * energy * EV;
    }
    value
}

/// The (subspace index, weight) pairs with `tangent_value(t) == sum(weight * t[index])`.
/// Rounding differs from `tangent_value` only in the order of the products.
pub(super) fn response_weights(
    response: &str,
    keep: &[usize],
    positions: &[usize],
    chain: &chain::Chain,
    nuclides: &HashMap<(i32, i32), decay::Nuclide>,
) -> Vec<(usize, f64)> {
    if let Some(name) = response.strip_prefix("activity:") {
        return chain
            .keys
            .iter()
            .position(|key| name_of(key.0, key.1) == name)
            .and_then(|global| {
                let subspace = positions[global];
                (subspace != usize::MAX).then_some((global, subspace))
            })
            .map(|(global, subspace)| {
                let lambda = nuclides
                    .get(&chain.keys[global])
                    .map(|nu| nu.lambda())
                    .unwrap_or(chain.lambda[global]);
                vec![(subspace, lambda)]
            })
            .unwrap_or_default();
    }
    if response == "activity.total" {
        let mut weights = Vec::new();
        for (subspace, &global) in keep.iter().enumerate() {
            if global == chain.leak || global == chain.unit {
                continue;
            }
            let lambda = nuclides
                .get(&chain.keys[global])
                .map(|nu| nu.lambda())
                .unwrap_or(chain.lambda[global]);
            weights.push((subspace, lambda));
        }
        return weights;
    }
    let component = match response {
        "heat.total" => 0,
        "heat.alpha" => 1,
        "heat.beta" => 2,
        "heat.gamma" => 3,
        _ => unreachable!("validated response selector"),
    };
    let mut weights = Vec::new();
    for (subspace, &global) in keep.iter().enumerate() {
        if global == chain.leak || global == chain.unit {
            continue;
        }
        let Some(nuclide) = chain.keys.get(global).and_then(|key| nuclides.get(key)) else {
            continue;
        };
        let energy = match component {
            1 => nuclide.e_heavy(),
            2 => nuclide.e_light(),
            3 => nuclide.e_em(),
            _ => nuclide.e_heavy() + nuclide.e_light() + nuclide.e_em(),
        };
        weights.push((subspace, nuclide.lambda() * energy * EV));
    }
    weights
}

/// P50 value-of-information table (protocol ACTINV-P50): rank each covered
/// uncertainty parameter by its share of this response's propagated variance.
/// MF=33 shares use the full collapsed covariance (`s_i·(Σ·s)_i`, negative
/// under anticorrelation); decay and yield channels are diagonal
/// (`(s_i·σ_i)^2`). Sensitivity-bearing parameters without covariance coverage
/// are summarized under `unranked`, never ranked at zero.
pub(super) fn build_voi(
    top: usize,
    runtime: &UncertaintyRuntime,
    sensitivities: &[SensitivityOut],
    decay_channel: Option<&ChannelData<DecaySensitivityOut>>,
    yield_channel: Option<&ChannelData<YieldSensitivityOut>>,
    total_variance: f64,
) -> Result<VoiReport, String> {
    let mut entries: Vec<VoiEntry> = Vec::new();
    let mut unranked: BTreeMap<&'static str, VoiUnranked> = BTreeMap::new();
    let mut add_unranked = |channel: &'static str, sensitivity: f64| {
        let bucket = unranked.entry(channel).or_insert(VoiUnranked {
            count: 0,
            sensitivity_l2: 0.0,
        });
        bucket.count += 1;
        bucket.sensitivity_l2 += sensitivity * sensitivity;
    };

    let covered_sensitivity: Vec<f64> = runtime
        .covered_parameter_positions
        .iter()
        .map(|&position| sensitivities[position].value)
        .collect();
    for (row, &position) in runtime.covered_parameter_positions.iter().enumerate() {
        let parameter = &sensitivities[position].parameter;
        if parameter.covariance_excluded {
            continue;
        }
        let row_contribution = runtime.covariance.row_dot(row, &covered_sensitivity);
        entries.push(VoiEntry {
            channel: "cross_section_mf33",
            parameter: serde_json::to_value(parameter)
                .map_err(|_| "voi parameter serialization failed")?,
            sensitivity: covered_sensitivity[row],
            standard_uncertainty: None,
            variance_share: covered_sensitivity[row] * row_contribution,
            share_fraction: None,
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
                entries.push(VoiEntry {
                    channel: "decay_constants",
                    parameter: serde_json::to_value(&record.parameter)
                        .map_err(|_| "voi parameter serialization failed")?,
                    sensitivity,
                    standard_uncertainty: Some(record.parameter.standard_uncertainty_s),
                    variance_share: (sensitivity * record.parameter.standard_uncertainty_s).powi(2),
                    share_fraction: None,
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
                entries.push(VoiEntry {
                    channel: "fission_yields",
                    parameter: serde_json::to_value(&record.parameter)
                        .map_err(|_| "voi parameter serialization failed")?,
                    sensitivity,
                    standard_uncertainty: Some(record.parameter.standard_uncertainty),
                    variance_share: (sensitivity * record.parameter.standard_uncertainty).powi(2),
                    share_fraction: None,
                });
            } else if sensitivity != 0.0 {
                add_unranked("fission_yields", sensitivity);
            }
        }
    }

    let share_ranked = total_variance.is_finite() && total_variance > 0.0;
    entries.sort_by(|left, right| {
        if share_ranked {
            right
                .variance_share
                .abs()
                .total_cmp(&left.variance_share.abs())
        } else {
            right.sensitivity.abs().total_cmp(&left.sensitivity.abs())
        }
    });
    entries.truncate(top);
    for entry in &mut entries {
        entry.share_fraction = share_ranked.then_some(entry.variance_share / total_variance);
    }
    for bucket in unranked.values_mut() {
        bucket.sensitivity_l2 = bucket.sensitivity_l2.sqrt();
    }
    Ok(VoiReport {
        top: entries,
        total_propagated_variance: total_variance,
        unranked,
    })
}

/// True for `name_of`-style labels carrying an isomer ordinal (`W185m1`):
/// the last `m` is digit-preceded and digit-terminated, so element symbols
/// ending in `m` (Am, Cm, Pm, Sm, Tm) without an ordinal do not match.
pub(super) fn is_isomer_name(name: &str) -> bool {
    match name.rfind('m') {
        Some(p) => {
            p > 0
                && name.as_bytes()[p - 1].is_ascii_digit()
                && p + 1 < name.len()
                && name[p + 1..].bytes().all(|b| b.is_ascii_digit())
        }
        None => false,
    }
}

pub(super) fn isomer_channel_label(parameter: &SensitivityParameter) -> String {
    let target = name_of(parameter.target_za, parameter.target_liso);
    let product = if parameter.zap > 0 {
        name_of(parameter.zap, 0)
    } else {
        format!("ZAP{}", parameter.zap)
    };
    format!(
        "{target} MT={} -> {product}[lfs={}]",
        parameter.mt, parameter.lfs
    )
}

/// P58: partition the propagated variance the band already computed into
/// isomer-product, isomer-target, isomer-decay and ground classes, and rank
/// the isomer-class channels. Uses the same quadratic forms as `build_voi`.
pub(super) fn build_isomer(
    top: usize,
    runtime: &UncertaintyRuntime,
    sensitivities: &[SensitivityOut],
    decay_channel: Option<&ChannelData<DecaySensitivityOut>>,
    yield_channel: Option<&ChannelData<YieldSensitivityOut>>,
    total_variance: f64,
) -> Result<IsomerReport, String> {
    let share_ranked = total_variance.is_finite() && total_variance > 0.0;
    let share = |variance_share: f64| share_ranked.then_some(variance_share / total_variance);
    let mut product = 0.0;
    let mut target = 0.0;
    let mut decay_isomer = 0.0;
    let mut ground = 0.0;
    let mut unranked_l2 = 0.0;
    let mut isomer_entries: Vec<IsomerChannelEntry> = Vec::new();

    let covered_sensitivity: Vec<f64> = runtime
        .covered_parameter_positions
        .iter()
        .map(|&position| sensitivities[position].value)
        .collect();
    for (row, &position) in runtime.covered_parameter_positions.iter().enumerate() {
        let parameter = &sensitivities[position].parameter;
        if parameter.covariance_excluded {
            continue;
        }
        let row_contribution = runtime.covariance.row_dot(row, &covered_sensitivity);
        let variance_share = covered_sensitivity[row] * row_contribution;
        if parameter.lfs > 0 {
            product += variance_share;
        } else if parameter.target_liso > 0 {
            target += variance_share;
        } else {
            ground += variance_share;
        }
        if parameter.lfs > 0 || parameter.target_liso > 0 {
            isomer_entries.push(IsomerChannelEntry {
                channel_label: isomer_channel_label(parameter),
                channel: "cross_section_mf33",
                parameter: serde_json::to_value(parameter)
                    .map_err(|_| "isomer parameter serialization failed")?,
                sensitivity: covered_sensitivity[row],
                standard_uncertainty: None,
                variance_share,
                share_fraction: share(variance_share),
            });
        }
    }
    for record in sensitivities {
        if record.value != 0.0
            && (!record.parameter.covariance_covered || record.parameter.covariance_excluded)
        {
            unranked_l2 += record.value * record.value;
        }
    }

    if let Some(channel) = decay_channel {
        for record in &channel.sensitivities {
            if !record.parameter.covered {
                if record.value != 0.0 {
                    unranked_l2 += record.value * record.value;
                }
                continue;
            }
            let variance_share = (record.value * record.parameter.standard_uncertainty_s).powi(2);
            if record.parameter.liso > 0 {
                decay_isomer += variance_share;
                isomer_entries.push(IsomerChannelEntry {
                    channel_label: format!("{} lambda", record.parameter.nuclide),
                    channel: "decay_constants",
                    parameter: serde_json::to_value(&record.parameter)
                        .map_err(|_| "isomer parameter serialization failed")?,
                    sensitivity: record.value,
                    standard_uncertainty: Some(record.parameter.standard_uncertainty_s),
                    variance_share,
                    share_fraction: share(variance_share),
                });
            } else {
                ground += variance_share;
            }
        }
    }
    if let Some(channel) = yield_channel {
        for record in &channel.sensitivities {
            if !record.parameter.covered {
                if record.value != 0.0 {
                    unranked_l2 += record.value * record.value;
                }
                continue;
            }
            let variance_share = (record.value * record.parameter.standard_uncertainty).powi(2);
            if record.parameter.product_liso > 0 {
                product += variance_share;
                isomer_entries.push(IsomerChannelEntry {
                    channel_label: format!(
                        "{} -> {} yield",
                        record.parameter.parent_nuclide, record.parameter.product_nuclide
                    ),
                    channel: "fission_yields",
                    parameter: serde_json::to_value(&record.parameter)
                        .map_err(|_| "isomer parameter serialization failed")?,
                    sensitivity: record.value,
                    standard_uncertainty: Some(record.parameter.standard_uncertainty),
                    variance_share,
                    share_fraction: share(variance_share),
                });
            } else {
                ground += variance_share;
            }
        }
    }

    isomer_entries.sort_by(|left, right| {
        if share_ranked {
            right
                .variance_share
                .abs()
                .total_cmp(&left.variance_share.abs())
        } else {
            right.sensitivity.abs().total_cmp(&left.sensitivity.abs())
        }
    });
    isomer_entries.truncate(top);
    Ok(IsomerReport {
        variance_shares: IsomerVarianceShares {
            isomer_product_channels: share(product),
            isomer_target_channels: share(target),
            isomer_decay_constants: share(decay_isomer),
            ground_channels: share(ground),
            unranked_l2_sensitivity: unranked_l2.sqrt(),
        },
        top_isomer_channels: isomer_entries,
        total_propagated_variance: total_variance,
    })
}
