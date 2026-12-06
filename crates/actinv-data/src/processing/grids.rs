//! Energy-grid construction for resonance ranges, thermal features, and the unresolved region.

use super::*;
use crate::doppler;
use crate::resonance::legacy_effective_total_width;

pub(super) fn push_log_grid(grid: &mut Vec<f64>, low: f64, high: f64, density: f64) {
    if high <= low || low <= 0.0 {
        return;
    }
    let count = ((high / low).ln() * 900.0 * density).ceil().max(32.0) as usize;
    let logarithmic_width = (high / low).ln();
    for index in 0..=count {
        grid.push(low * (logarithmic_width * index as f64 / count as f64).exp());
    }
}

pub(super) fn push_table_grid(grid: &mut Vec<f64>, table: &Tabulated) {
    let below = table.x[0].next_down();
    if below > 0.0 {
        grid.push(below);
    }
    for (index, &energy) in table.x.iter().enumerate() {
        if index > 0 && table.x[index - 1].to_bits() == energy.to_bits() {
            let left = energy.next_down();
            if left > 0.0 {
                grid.push(left);
            }
        }
        grid.push(energy);
    }
    grid.push(table.x[table.x.len() - 1].next_up());
}

pub(super) fn approximate_resonances(range: &ResonanceRange) -> Vec<(f64, f64)> {
    match &range.data {
        RangeData::BreitWigner(data) | RangeData::ReichMoore(data) => data
            .groups
            .iter()
            .flat_map(|group| {
                group.resonances.iter().map(|resonance| {
                    let width = if range.lrf <= 2 {
                        legacy_effective_total_width(group, resonance).abs()
                    } else {
                        resonance.neutron.abs()
                            + resonance.capture.abs()
                            + resonance.fission_a.abs()
                            + resonance.fission_b.abs()
                    };
                    (resonance.energy, width)
                })
            })
            .collect(),
        RangeData::RMatrixLimited(data) => data
            .spin_groups
            .iter()
            .flat_map(|group| {
                group.resonances.iter().map(|resonance| {
                    (
                        resonance.energy,
                        resonance.widths.iter().map(|width| width.abs()).sum(),
                    )
                })
            })
            .collect(),
        _ => Vec::new(),
    }
}

pub(super) fn push_resolved_grid(
    grid: &mut Vec<f64>,
    range: &ResonanceRange,
    temperature_k: f64,
    awr: f64,
    density: f64,
) {
    push_log_grid(grid, range.energy_min, range.energy_max, density);
    let points = (161.0 * density).ceil().max(41.0) as usize | 1;
    let theta_limit = 200.0f64.atan();
    for (energy, declared_width) in approximate_resonances(range) {
        if energy <= 0.0 {
            continue;
        }
        let natural_width = declared_width.max(1e-12 * energy.max(1.0));
        let doppler_width = if temperature_k > 0.0 {
            (4.0 * doppler::KB_EV_PER_K * temperature_k * energy / awr).sqrt()
        } else {
            0.0
        };
        let mut widths = vec![natural_width];
        if doppler_width > 3.0 * natural_width {
            widths.push(doppler_width);
        }
        for width in widths {
            if energy + 200.0 * width <= range.energy_min
                || energy - 200.0 * width >= range.energy_max
            {
                continue;
            }
            for index in 0..points {
                let theta = -theta_limit + 2.0 * theta_limit * index as f64 / (points - 1) as f64;
                let point = energy + 0.5 * width * theta.tan();
                if point > range.energy_min && point < range.energy_max {
                    grid.push(point);
                }
            }
        }
    }
}

pub(super) fn push_broadened_resolved_grid(
    grid: &mut Vec<f64>,
    range: &ResonanceRange,
    temperature_k: f64,
    awr: f64,
    density: f64,
) {
    push_log_grid(grid, range.energy_min, range.energy_max, 0.2 * density);
    let points = (81.0 * density).ceil().max(31.0) as usize | 1;
    let theta_limit = 20.0f64.atan();
    for (energy, natural_width) in approximate_resonances(range) {
        if energy <= 0.0 {
            continue;
        }
        let doppler_width = (4.0 * doppler::KB_EV_PER_K * temperature_k * energy / awr).sqrt();
        let width = natural_width
            .max(doppler_width)
            .max(1e-12 * energy.max(1.0));
        for index in 0..points {
            let theta = -theta_limit + 2.0 * theta_limit * index as f64 / (points - 1) as f64;
            let point = energy + 0.5 * width * theta.tan();
            if point > range.energy_min && point < range.energy_max {
                grid.push(point);
            }
        }
    }
}

pub(super) fn push_thermal_transition(
    grid: &mut Vec<f64>,
    energy: f64,
    temperature_k: f64,
    awr: f64,
) {
    if energy <= 0.0 || temperature_k <= 0.0 {
        return;
    }
    let width = (4.0 * doppler::KB_EV_PER_K * temperature_k * energy / awr).sqrt();
    for index in -64..=64 {
        let point = energy + width * f64::from(index) / 8.0;
        if point > 0.0 {
            grid.push(point);
        }
    }
}

pub(super) fn push_background_thermal_features(
    grid: &mut Vec<f64>,
    background: &Tabulated,
    temperature_k: f64,
    awr: f64,
) {
    for index in 1..background.x.len() - 1 {
        let left_width = background.x[index] - background.x[index - 1];
        let right_width = background.x[index + 1] - background.x[index];
        if left_width <= 0.0 || right_width <= 0.0 {
            continue;
        }
        let left_slope = (background.y[index] - background.y[index - 1]) / left_width;
        let right_slope = (background.y[index + 1] - background.y[index]) / right_width;
        let thermal_width =
            (4.0 * doppler::KB_EV_PER_K * temperature_k * background.x[index] / awr).sqrt();
        let center = background.y[index];
        let local_scale = center
            .abs()
            .max((center - left_slope * thermal_width.min(left_width)).abs())
            .max((center + right_slope * thermal_width.min(right_width)).abs())
            .max(1e-12);
        if (right_slope - left_slope).abs() * thermal_width > LINEARIZATION_TOLERANCE * local_scale
        {
            push_thermal_transition(grid, background.x[index], temperature_k, awr);
        }
    }
}

pub(super) fn push_unresolved_grid(grid: &mut Vec<f64>, range: &ResonanceRange) {
    let RangeData::Unresolved(data) = &range.data else {
        return;
    };
    grid.push(range.energy_min);
    grid.push(range.energy_max);
    grid.extend(data.interpolation_energies.iter().copied());
}

pub(super) fn sorted_grid(mut grid: Vec<f64>, low: f64, high: f64) -> Result<Vec<f64>, String> {
    grid.retain(|energy| energy.is_finite() && *energy >= low && *energy <= high && *energy > 0.0);
    grid.sort_by(f64::total_cmp);
    grid.dedup_by(|left, right| left.to_bits() == right.to_bits());
    if grid.len() < 2 {
        return Err("resonance processing grid has fewer than two points".into());
    }
    if grid.len() > MAX_GRID_POINTS {
        return Err(format!(
            "resonance processing grid has {} points, exceeding the {}-point safety cap",
            grid.len(),
            MAX_GRID_POINTS
        ));
    }
    Ok(grid)
}
