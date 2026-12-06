//! Resonance evaluation and the analytic ultra-narrow line separation, broadening, and wing handling.

use super::*;
use crate::doppler;
use crate::resonance::{
    legacy_effective_total_width, reconstruct_legacy, reconstruct_rmatrix_limited,
    reconstruct_unresolved, LegacyResonance, K_WAVE,
};
use rayon::prelude::*;
use std::collections::BTreeSet;

pub(super) fn range_contribution(
    range: &ResonanceRange,
    energy: f64,
    mt: i32,
) -> Result<f64, String> {
    let cross_sections = match &range.data {
        RangeData::BreitWigner(_) | RangeData::ReichMoore(_) => reconstruct_legacy(range, energy)?,
        RangeData::RMatrixLimited(_) => reconstruct_rmatrix_limited(range, energy)?,
        RangeData::Unresolved(_) => reconstruct_unresolved(range, energy)?,
        RangeData::ScatteringOnly { .. } => return Ok(0.0),
    };
    Ok(match mt {
        2 => cross_sections.elastic,
        18 => cross_sections.fission,
        102 => cross_sections.capture,
        _ => return Err(format!("MT={mt} is not a resonance-processed reaction")),
    })
}

pub(super) fn reaction_width(resonance: &LegacyResonance, mt: i32) -> f64 {
    match mt {
        18 => resonance.fission_a,
        102 => resonance.capture,
        _ => 0.0,
    }
}

pub(super) fn retained_wing_fraction(
    distance_in_widths: f64,
    inner_widths: f64,
    outer_widths: f64,
) -> f64 {
    if distance_in_widths <= inner_widths {
        0.0
    } else if distance_in_widths >= outer_widths {
        1.0
    } else {
        let fraction = (distance_in_widths - inner_widths) / (outer_widths - inner_widths);
        fraction * fraction * (3.0 - 2.0 * fraction)
    }
}

pub(super) fn simpson_theta<F>(function: &mut F, low: f64, high: f64) -> Result<f64, String>
where
    F: FnMut(f64) -> Result<f64, String>,
{
    let middle = low + 0.5 * (high - low);
    Ok((high - low) * (function(low)? + 4.0 * function(middle)? + function(high)?) / 6.0)
}

pub(super) fn adaptive_theta<F>(
    function: &mut F,
    low: f64,
    high: f64,
    whole: f64,
    tolerance: f64,
    depth: usize,
) -> Result<f64, String>
where
    F: FnMut(f64) -> Result<f64, String>,
{
    let middle = low + 0.5 * (high - low);
    let left = simpson_theta(function, low, middle)?;
    let right = simpson_theta(function, middle, high)?;
    let difference = left + right - whole;
    if depth == 0 || difference.abs() <= 15.0 * tolerance {
        return Ok(left + right + difference / 15.0);
    }
    Ok(
        adaptive_theta(function, low, middle, left, 0.5 * tolerance, depth - 1)?
            + adaptive_theta(function, middle, high, right, 0.5 * tolerance, depth - 1)?,
    )
}

pub(super) fn isolated_line_areas(
    range: &ResonanceRange,
    group_index: usize,
    resonance_index: usize,
    mt: i32,
) -> Result<(f64, f64, ResonanceRange, WingRetention, f64, f64), String> {
    let RangeData::BreitWigner(resolved) = &range.data else {
        return Err("analytic line area requires LRF=1/2 parameters".into());
    };
    let group = &resolved.groups[group_index];
    let resonance = &group.resonances[resonance_index];
    let total_width = legacy_effective_total_width(group, resonance);
    let reaction = reaction_width(resonance, mt);
    let wave = K_WAVE * group.awri / (group.awri + 1.0) * resonance.energy.sqrt();
    if wave <= 0.0 || total_width <= 0.0 || resonance.neutron <= 0.0 || reaction <= 0.0 {
        return Err("analytic line has nonpositive energy or width".into());
    }
    let statistical = (2.0 * resonance.spin.abs() + 1.0) / (2.0 * (2.0 * resolved.spin + 1.0));
    let full_closed_form = 2.0 * std::f64::consts::PI.powi(2) / (wave * wave)
        * statistical
        * resonance.neutron
        * reaction
        / total_width;

    let mut isolated_range = range.clone();
    let RangeData::BreitWigner(isolated) = &mut isolated_range.data else {
        unreachable!("range variant was checked above");
    };
    isolated.groups = vec![group.clone()];
    isolated.groups[0].resonances = vec![resonance.clone()];

    let available_left = (resonance.energy - range.energy_min) / total_width;
    let available_right = (range.energy_max - resonance.energy) / total_width;
    let integrate = |wing_retention: &WingRetention,
                     integration_low: f64,
                     integration_high: f64,
                     theta_low: f64,
                     theta_high: f64,
                     closed_form: f64|
     -> Result<f64, String> {
        if theta_high <= theta_low {
            return Err("analytic line has an empty transformed integration interval".into());
        }
        let mut integrand = |theta: f64| {
            let tangent = theta.tan();
            let energy = (resonance.energy + 0.5 * total_width * tangent)
                .clamp(integration_low, integration_high);
            let jacobian = 0.5 * total_width * (1.0 + tangent * tangent);
            let removed_fraction = match wing_retention {
                WingRetention::SmoothSymmetric {
                    inner_widths,
                    outer_widths,
                } => {
                    let distance = (energy - resonance.energy).abs() / total_width;
                    1.0 - retained_wing_fraction(distance, *inner_widths, *outer_widths)
                }
                WingRetention::RangeEdge { edge_is_upper, .. } => {
                    let far_side = if *edge_is_upper {
                        energy < resonance.energy
                    } else {
                        energy > resonance.energy
                    };
                    if far_side {
                        let distance = (energy - resonance.energy).abs() / total_width;
                        1.0 - retained_wing_fraction(
                            distance,
                            ULTRA_NARROW_CORE_OUTER_WIDTHS - ULTRA_NARROW_CORE_TAPER_WIDTHS,
                            ULTRA_NARROW_CORE_OUTER_WIDTHS,
                        )
                    } else {
                        1.0
                    }
                }
            };
            Ok(range_contribution(&isolated_range, energy, mt)? * removed_fraction * jacobian)
        };
        let whole = simpson_theta(&mut integrand, theta_low, theta_high)?;
        let direct = adaptive_theta(
            &mut integrand,
            theta_low,
            theta_high,
            whole,
            1e-8 * closed_form.abs().max(1e-300),
            20,
        )?;
        if !direct.is_finite() || direct <= 0.0 || !closed_form.is_finite() || closed_form <= 0.0 {
            return Err(
                "analytic line integration produced a nonfinite or nonpositive area".into(),
            );
        }
        Ok(direct)
    };

    if available_left >= ULTRA_NARROW_CORE_OUTER_WIDTHS
        && available_right >= ULTRA_NARROW_CORE_OUTER_WIDTHS
    {
        // Start with the smallest independently bounded core. Expand only a line whose energy-dependent core misses
        // the frozen-width area gate, leaving all already-certified lines unchanged.
        let mut last = None;
        for outer_widths in [700_000.0, 1_000_000.0, 1_500_000.0, 2_000_000.0] {
            if available_left < outer_widths || available_right < outer_widths {
                continue;
            }
            let inner_widths = outer_widths - ULTRA_NARROW_CORE_TAPER_WIDTHS;
            let low = resonance.energy - outer_widths * total_width;
            let high = resonance.energy + outer_widths * total_width;
            let theta = (2.0 * outer_widths).atan();
            let retention = WingRetention::SmoothSymmetric {
                inner_widths,
                outer_widths,
            };
            let direct = integrate(&retention, low, high, -theta, theta, full_closed_form)?;
            let relative =
                (direct - full_closed_form).abs() / direct.abs().max(full_closed_form.abs());
            last = Some((direct, retention, low, high));
            if relative <= ULTRA_NARROW_AREA_TOLERANCE {
                break;
            }
        }
        let (direct, retention, low, high) =
            last.ok_or("analytic line has no symmetric core inside its resonance range")?;
        return Ok((
            direct,
            full_closed_form,
            isolated_range,
            retention,
            low,
            high,
        ));
    }

    // A nearby resolved-range edge already truncates the evaluated line. Remove its complete in-range core and
    // compare against the exact arctangent integral of the same frozen-width truncated Lorentzian.
    let left = available_left.min(ULTRA_NARROW_CORE_OUTER_WIDTHS) * (1.0 - 1e-12);
    let right = available_right.min(ULTRA_NARROW_CORE_OUTER_WIDTHS) * (1.0 - 1e-12);
    let low = resonance.energy - left * total_width;
    let high = resonance.energy + right * total_width;
    let theta_low = (-2.0 * left).atan();
    let theta_high = (2.0 * right).atan();
    let closed_form = full_closed_form * (theta_high - theta_low) / std::f64::consts::PI;
    let retention = WingRetention::RangeEdge {
        low_ev: low,
        high_ev: high,
        edge_is_upper: available_right <= available_left,
    };
    let direct = integrate(&retention, low, high, theta_low, theta_high, closed_form)?;
    Ok((direct, closed_form, isolated_range, retention, low, high))
}

pub(super) fn separate_ultra_narrow_lines(
    evaluation: &ResonanceEvaluation,
    groups: &GroupStructure,
    mt: i32,
    temperature_k: f64,
) -> Result<AnalyticLineSeparation, String> {
    let classification_temperature = if temperature_k == 0.0 {
        // A 0 K delta has no Doppler width of its own. Use the canonical room-temperature build solely to classify
        // the same lines, then retain their exact areas for the flat-lethargy 0 K collapse.
        ULTRA_NARROW_ZERO_K_REFERENCE_K
    } else {
        temperature_k
    };
    let mut removed = BTreeSet::new();
    let mut lines = Vec::new();
    let mut certificates = Vec::new();
    let mut diagnostics = Vec::new();

    for (isotope_index, isotope) in evaluation.isotopes.iter().enumerate() {
        if isotope.abundance <= 0.0 {
            continue;
        }
        for (range_index, range) in isotope.ranges.iter().enumerate() {
            if !matches!(range.lrf, 1 | 2) {
                continue;
            }
            let RangeData::BreitWigner(resolved) = &range.data else {
                continue;
            };
            for (group_index, group) in resolved.groups.iter().enumerate() {
                for (resonance_index, resonance) in group.resonances.iter().enumerate() {
                    let total_width = legacy_effective_total_width(group, resonance);
                    let reaction = reaction_width(resonance, mt);
                    if resonance.energy <= range.energy_min
                        || resonance.energy >= range.energy_max
                        || total_width <= 0.0
                        || resonance.neutron <= 0.0
                        || reaction <= 0.0
                    {
                        continue;
                    }
                    let doppler_width = (4.0
                        * doppler::KB_EV_PER_K
                        * classification_temperature
                        * resonance.energy
                        / evaluation.awr)
                        .sqrt();
                    let ratio = total_width / doppler_width;
                    if !ratio.is_finite() || ratio > ULTRA_NARROW_RATIO {
                        continue;
                    }
                    let edge_distance_widths = ((resonance.energy - range.energy_min)
                        .min(range.energy_max - resonance.energy))
                        / total_width;
                    let nearest_line_distance_widths = resolved
                        .groups
                        .iter()
                        .enumerate()
                        .flat_map(|(other_group, data)| {
                            data.resonances.iter().enumerate().filter_map(
                                move |(other_index, other)| {
                                    (other_group != group_index || other_index != resonance_index)
                                        .then_some(
                                            (other.energy - resonance.energy).abs() / total_width,
                                        )
                                },
                            )
                        })
                        .min_by(f64::total_cmp)
                        .unwrap_or(f64::INFINITY);
                    if edge_distance_widths < ULTRA_NARROW_RANGE_EDGE_MIN_WIDTHS {
                        diagnostics.push(UltraNarrowCandidateDiagnostic {
                            isotope_zai: isotope.zai,
                            energy_ev: resonance.energy,
                            total_width_ev: total_width,
                            width_to_doppler_ratio: ratio,
                            edge_distance_widths,
                            nearest_line_distance_widths,
                            area_relative_difference: None,
                            treated: false,
                            reason: "too close to resolved-range edge for bounded decomposition"
                                .into(),
                        });
                        continue;
                    }
                    if nearest_line_distance_widths < ULTRA_NARROW_ISOLATION_WIDTHS {
                        diagnostics.push(UltraNarrowCandidateDiagnostic {
                            isotope_zai: isotope.zai,
                            energy_ev: resonance.energy,
                            total_width_ev: total_width,
                            width_to_doppler_ratio: ratio,
                            edge_distance_widths,
                            nearest_line_distance_widths,
                            area_relative_difference: None,
                            treated: false,
                            reason: "not isolated by 100 natural widths".into(),
                        });
                        continue;
                    }
                    let Some(affected_group) = containing_group(groups, resonance.energy) else {
                        diagnostics.push(UltraNarrowCandidateDiagnostic {
                            isotope_zai: isotope.zai,
                            energy_ev: resonance.energy,
                            total_width_ev: total_width,
                            width_to_doppler_ratio: ratio,
                            edge_distance_widths,
                            nearest_line_distance_widths,
                            area_relative_difference: None,
                            treated: false,
                            reason: "outside or exactly on a group boundary".into(),
                        });
                        continue;
                    };
                    let (
                        direct_area,
                        closed_form_area,
                        wing_range,
                        wing_retention,
                        core_low_ev,
                        core_high_ev,
                    ) = isolated_line_areas(range, group_index, resonance_index, mt)?;
                    let area_relative_difference = (direct_area - closed_form_area).abs()
                        / direct_area.abs().max(closed_form_area.abs());
                    let area_clears = area_relative_difference <= ULTRA_NARROW_AREA_TOLERANCE;
                    diagnostics.push(UltraNarrowCandidateDiagnostic {
                        isotope_zai: isotope.zai,
                        energy_ev: resonance.energy,
                        total_width_ev: total_width,
                        width_to_doppler_ratio: ratio,
                        edge_distance_widths,
                        nearest_line_distance_widths,
                        area_relative_difference: Some(area_relative_difference),
                        treated: area_clears,
                        reason: if area_clears {
                            "treated"
                        } else {
                            "direct/closed-form area difference exceeds 1e-6"
                        }
                        .into(),
                    });
                    if !area_clears {
                        // The core is not independently bounded by the frozen-width area. Keep the complete line on
                        // the ordinary adaptive path; only actually treated lines are certified below.
                        continue;
                    }
                    let weighted_area = isotope.abundance * direct_area;
                    let range_edge_decomposition =
                        matches!(&wing_retention, WingRetention::RangeEdge { .. });
                    removed.insert((isotope_index, range_index, group_index, resonance_index));
                    lines.push(AnalyticLine {
                        energy_ev: resonance.energy,
                        total_width_ev: total_width,
                        weighted_area_barn_ev: weighted_area,
                        isotope_abundance: isotope.abundance,
                        wing_range,
                        wing_retention,
                    });
                    certificates.push(UltraNarrowLineCertificate {
                        isotope_zai: isotope.zai,
                        isotope_abundance: isotope.abundance,
                        range_min_ev: range.energy_min,
                        range_max_ev: range.energy_max,
                        energy_ev: resonance.energy,
                        total_width_ev: total_width,
                        classification_temperature_k: classification_temperature,
                        doppler_width_ev: doppler_width,
                        width_to_doppler_ratio: ratio,
                        direct_area_barn_ev: direct_area,
                        closed_form_area_barn_ev: closed_form_area,
                        weighted_area_barn_ev: weighted_area,
                        affected_group,
                        range_edge_decomposition,
                        core_low_ev,
                        core_high_ev,
                    });
                }
            }
        }
    }

    let mut smooth = evaluation.clone();
    for (isotope_index, isotope) in smooth.isotopes.iter_mut().enumerate() {
        for (range_index, range) in isotope.ranges.iter_mut().enumerate() {
            let RangeData::BreitWigner(resolved) = &mut range.data else {
                continue;
            };
            for (group_index, group) in resolved.groups.iter_mut().enumerate() {
                let mut resonance_index = 0usize;
                group.resonances.retain(|_| {
                    let keep = !removed.contains(&(
                        isotope_index,
                        range_index,
                        group_index,
                        resonance_index,
                    ));
                    resonance_index += 1;
                    keep
                });
            }
        }
    }
    Ok(AnalyticLineSeparation {
        smooth_evaluation: smooth,
        analytic_lines: lines,
        certificates,
        diagnostics,
    })
}

pub(super) fn push_delta_grid(
    grid: &mut Vec<f64>,
    lines: &[AnalyticLine],
    temperature_k: f64,
    awr: f64,
) {
    for line in lines {
        let width = (4.0 * doppler::KB_EV_PER_K * temperature_k * line.energy_ev / awr).sqrt();
        for index in -96..=96 {
            let energy = line.energy_ev + width * f64::from(index) / 8.0;
            if energy > 0.0 {
                grid.push(energy);
            }
        }
    }
}

pub(super) fn push_analytic_core_grid(grid: &mut Vec<f64>, lines: &[AnalyticLine]) {
    for line in lines {
        grid.push(line.energy_ev);
        match &line.wing_retention {
            WingRetention::SmoothSymmetric {
                inner_widths,
                outer_widths,
            } => {
                for widths in [-*outer_widths, -*inner_widths, *inner_widths, *outer_widths] {
                    grid.push(line.energy_ev + widths * line.total_width_ev);
                }
            }
            WingRetention::RangeEdge {
                low_ev,
                high_ev,
                edge_is_upper,
            } => {
                let inner = ULTRA_NARROW_CORE_OUTER_WIDTHS - ULTRA_NARROW_CORE_TAPER_WIDTHS;
                if *edge_is_upper {
                    grid.push(
                        line.energy_ev - ULTRA_NARROW_CORE_OUTER_WIDTHS * line.total_width_ev,
                    );
                    grid.push(line.energy_ev - inner * line.total_width_ev);
                    grid.push(*high_ev);
                } else {
                    grid.push(*low_ev);
                    grid.push(line.energy_ev + inner * line.total_width_ev);
                    grid.push(
                        line.energy_ev + ULTRA_NARROW_CORE_OUTER_WIDTHS * line.total_width_ev,
                    );
                }
            }
        }
    }
}

pub(super) fn broaden_with_lines(
    zero_k_energy: &[f64],
    zero_k_sigma: &[f64],
    lines: &[AnalyticLine],
    temperature_k: f64,
    awr: f64,
    output_energy: &[f64],
) -> Result<Vec<f64>, String> {
    let mut result = doppler::broaden(
        zero_k_energy,
        zero_k_sigma,
        temperature_k,
        awr,
        output_energy,
    )?;
    for line in lines {
        output_energy
            .par_iter()
            .zip(result.par_iter_mut())
            .try_for_each(|(&energy, sigma)| {
                *sigma += doppler::delta_line(
                    line.weighted_area_barn_ev,
                    line.energy_ev,
                    temperature_k,
                    awr,
                    energy,
                )?;
                Ok::<_, String>(())
            })?;
    }
    Ok(result)
}

pub(super) fn resonance_at(
    evaluation: &ResonanceEvaluation,
    energy: f64,
    mt: i32,
) -> Result<f64, String> {
    let mut total = 0.0;
    for isotope in &evaluation.isotopes {
        // Reverse order makes a shared boundary right-continuous and prevents double counting adjacent ranges.
        if let Some(range) = isotope
            .ranges
            .iter()
            .rev()
            .find(|range| energy >= range.energy_min && energy <= range.energy_max)
        {
            total += isotope.abundance * range_contribution(range, energy, mt)?;
        }
    }
    if !total.is_finite() || total < -1e-10 {
        return Err(format!(
            "MT={mt} resonance reconstruction is nonfinite or negative at {energy} eV"
        ));
    }
    Ok(total.max(0.0))
}

pub(super) fn analytic_wings_at(
    lines: &[AnalyticLine],
    energy: f64,
    mt: i32,
) -> Result<f64, String> {
    lines.iter().try_fold(0.0, |total, line| {
        let retained = match &line.wing_retention {
            WingRetention::SmoothSymmetric {
                inner_widths,
                outer_widths,
            } => {
                let distance = (energy - line.energy_ev).abs() / line.total_width_ev;
                retained_wing_fraction(distance, *inner_widths, *outer_widths)
            }
            WingRetention::RangeEdge {
                low_ev,
                high_ev,
                edge_is_upper,
            } => {
                if energy < *low_ev || energy > *high_ev {
                    1.0
                } else {
                    let far_side = if *edge_is_upper {
                        energy < line.energy_ev
                    } else {
                        energy > line.energy_ev
                    };
                    if far_side {
                        let distance = (energy - line.energy_ev).abs() / line.total_width_ev;
                        retained_wing_fraction(
                            distance,
                            ULTRA_NARROW_CORE_OUTER_WIDTHS - ULTRA_NARROW_CORE_TAPER_WIDTHS,
                            ULTRA_NARROW_CORE_OUTER_WIDTHS,
                        )
                    } else {
                        0.0
                    }
                }
            }
        };
        if retained <= 0.0 {
            Ok(total)
        } else {
            Ok(total
                + retained
                    * line.isotope_abundance
                    * range_contribution(&line.wing_range, energy, mt)?)
        }
    })
}
