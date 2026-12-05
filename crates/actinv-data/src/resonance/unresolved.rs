//! Unresolved-range parameter interpolation and Hwang-quadrature reconstruction.

use super::*;

// Hwang ten-point chi-square quadrature used by NJOY UNRESR. The outer index is degrees of freedom minus one.
pub(super) const HWANG_WEIGHTS: [[f64; 10]; 4] = [
    [
        1.112_041_3e-1,
        2.354_679_8e-1,
        2.844_098_7e-1,
        2.241_912_7e-1,
        1.096_766_8e-1,
        3.049_378_9e-2,
        4.293_087_4e-3,
        2.582_704_7e-4,
        4.903_196_5e-6,
        1.407_920_6e-8,
    ],
    [
        3.377_341_8e-2,
        7.993_217_1e-2,
        1.283_593_7e-1,
        1.765_261_6e-1,
        2.134_704_3e-1,
        2.115_496_5e-1,
        1.336_518_6e-1,
        2.263_065_9e-2,
        1.631_363_8e-5,
        2.745_383e-31,
    ],
    [
        3.337_621_4e-4,
        1.850_610_8e-2,
        1.230_994_6e-1,
        2.991_892_3e-1,
        3.343_147_5e-1,
        1.776_665_7e-1,
        4.269_589_4e-2,
        4.076_057_5e-3,
        1.176_611_5e-4,
        5.098_954_6e-7,
    ],
    [
        1.762_378_8e-3,
        2.151_774_9e-2,
        8.097_984_9e-2,
        1.879_799_8e-1,
        3.015_633_5e-1,
        2.961_609_1e-1,
        1.077_564_9e-1,
        2.517_191_4e-3,
        8.963_038_8e-10,
        0.0,
    ],
];

pub(super) const HWANG_POINTS: [[f64; 10]; 4] = [
    [
        3.001_346_5e-3,
        7.859_288_6e-2,
        4.328_241_5e-1,
        1.334_526_7,
        3.048_184_6,
        5.826_319_8,
        9.945_265_6,
        1.578_212_8e1,
        2.399_682_4e1,
        3.621_620_8e1,
    ],
    [
        1.321_920_3e-2,
        7.234_962_4e-2,
        1.908_947_3e-1,
        3.952_884_2e-1,
        7.408_344_3e-1,
        1.349_829_3,
        2.529_798_3,
        5.238_489_4,
        1.382_177_2e1,
        7.564_752_5e1,
    ],
    [
        1.000_448_8e-3,
        2.619_762_9e-2,
        1.442_747_2e-1,
        4.448_422_3e-1,
        1.016_061_5,
        1.942_106_6,
        3.315_088_5,
        5.260_709_2,
        7.998_941_4,
        1.207_206_9e1,
    ],
    [
        1.321_920_3e-2,
        7.234_962_4e-2,
        1.908_947_3e-1,
        3.952_884_2e-1,
        7.408_344_3e-1,
        1.349_829_3,
        2.529_798_3,
        5.238_489_4,
        1.382_177_2e1,
        7.564_752_5e1,
    ],
];

pub(super) fn interpolate_parameter(
    law: i32,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    x: f64,
) -> Result<f64, String> {
    if x2 <= x1 {
        return Err("unresolved interpolation interval is not increasing".into());
    }
    let fraction = (x - x1) / (x2 - x1);
    Ok(match law {
        1 => y1,
        2 => y1 + fraction * (y2 - y1),
        3 => {
            if x1 <= 0.0 || x2 <= 0.0 || x <= 0.0 {
                return Err("unresolved log-energy interpolation needs positive energies".into());
            }
            y1 + (x / x1).ln() / (x2 / x1).ln() * (y2 - y1)
        }
        4 => {
            if y1 <= 0.0 || y2 <= 0.0 {
                return Err("unresolved log-width interpolation needs positive values".into());
            }
            y1 * (y2 / y1).powf(fraction)
        }
        5 => {
            if x1 <= 0.0 || x2 <= 0.0 || x <= 0.0 || y1 <= 0.0 || y2 <= 0.0 {
                return Err("unresolved log-log interpolation needs positive coordinates".into());
            }
            y1 * (y2 / y1).powf((x / x1).ln() / (x2 / x1).ln())
        }
        _ => return Err(format!("unsupported unresolved interpolation INT={law}")),
    })
}

pub(crate) fn unresolved_point_at(
    sequence: &UnresolvedSequence,
    energy: f64,
) -> Result<UnresolvedPoint, String> {
    if sequence.points.is_empty() {
        return Err("unresolved sequence has no parameter points".into());
    }
    if sequence.points[0].energy.is_none() {
        if sequence.points.len() != 1 {
            return Err("energy-independent unresolved sequence has multiple points".into());
        }
        return Ok(sequence.points[0].clone());
    }
    let first_energy = sequence.points[0]
        .energy
        .ok_or("mixed unresolved energy representation")?;
    let last_energy = sequence.points[sequence.points.len() - 1]
        .energy
        .ok_or("mixed unresolved energy representation")?;
    if energy <= first_energy {
        return Ok(sequence.points[0].clone());
    }
    if energy >= last_energy {
        return Ok(sequence.points[sequence.points.len() - 1].clone());
    }
    let upper = sequence
        .points
        .partition_point(|point| point.energy.is_some_and(|value| value <= energy));
    let lower = upper - 1;
    let (left, right) = (&sequence.points[lower], &sequence.points[upper]);
    let (x1, x2) = (
        left.energy
            .ok_or("mixed unresolved energy representation")?,
        right
            .energy
            .ok_or("mixed unresolved energy representation")?,
    );
    let interpolate = |left: f64, right: f64| {
        interpolate_parameter(sequence.interpolation, x1, left, x2, right, energy)
    };
    let point = UnresolvedPoint {
        energy: Some(energy),
        spacing: interpolate(left.spacing, right.spacing)?,
        competitive: interpolate(left.competitive, right.competitive)?,
        neutron: interpolate(left.neutron, right.neutron)?,
        capture: interpolate(left.capture, right.capture)?,
        fission: interpolate(left.fission, right.fission)?,
    };
    validate_unresolved_point(&point)?;
    Ok(point)
}

pub(super) fn width_samples(
    width: f64,
    degrees: i32,
    label: &str,
) -> Result<Vec<(f64, f64)>, String> {
    if width == 0.0 || degrees == 0 {
        return Ok(vec![(width, 1.0)]);
    }
    let index = usize::try_from(degrees - 1)
        .ok()
        .filter(|index| *index < HWANG_WEIGHTS.len())
        .ok_or_else(|| {
            format!("unsupported {label} degrees of freedom {degrees}; expected 0..4")
        })?;
    let weight_sum: f64 = HWANG_WEIGHTS[index].iter().sum();
    let sampled_mean: f64 = HWANG_POINTS[index]
        .iter()
        .zip(HWANG_WEIGHTS[index])
        .map(|(point, weight)| point * weight)
        .sum::<f64>()
        / weight_sum;
    if !weight_sum.is_finite()
        || weight_sum <= 0.0
        || !sampled_mean.is_finite()
        || sampled_mean <= 0.0
    {
        return Err(format!("invalid {label} Hwang quadrature normalization"));
    }
    // NJOY publishes the Hwang tables at limited decimal precision. Preserve their discrete shape while restoring
    // the probability and declared-width first moments that the truncated constants otherwise miss by up to 1e-3.
    Ok(HWANG_POINTS[index]
        .iter()
        .copied()
        .zip(HWANG_WEIGHTS[index].iter().copied())
        .map(|(point, weight)| (point * width / sampled_mean, weight / weight_sum))
        .collect())
}

pub(super) fn reconstruct_unresolved_node(
    range: &ResonanceRange,
    energy: f64,
) -> Result<CrossSections, String> {
    if energy <= 0.0 || energy < range.energy_min || energy > range.energy_max {
        return Ok(CrossSections::default());
    }
    let RangeData::Unresolved(unresolved) = &range.data else {
        return Err("range is not unresolved".into());
    };
    if !unresolved.add_to_background {
        return Ok(CrossSections::default());
    }
    let phase_radius = scattering_radius(range, unresolved.ap, energy)?;
    if phase_radius <= 0.0 {
        return Err("unresolved range has a nonpositive scattering radius".into());
    }
    let mut result = CrossSections::default();
    let mut potential_l = BTreeSet::new();
    for sequence in &unresolved.sequences {
        if sequence.awri <= 0.0 || sequence.l < 0 {
            return Err("unresolved sequence has invalid AWRI or L".into());
        }
        if !(0..=4).contains(&sequence.neutron_dof)
            || !(0..=4).contains(&sequence.fission_dof)
            || !(0..=4).contains(&sequence.competitive_dof)
        {
            return Err("unresolved degrees of freedom must be in 0..4".into());
        }
        let point = unresolved_point_at(sequence, energy)?;
        let wave = K_WAVE * sequence.awri / (sequence.awri + 1.0) * energy.sqrt();
        let channel_radius = match range.naps {
            0 => channel_radius(sequence.awri),
            1 => phase_radius,
            value => {
                return Err(format!(
                    "unsupported unresolved NAPS={value}; expected calculated or scattering radius"
                ));
            }
        };
        let rho = wave * channel_radius;
        if rho <= 0.0 {
            return Err("unresolved channel radius produced zero rho".into());
        }
        let penetrability_factor = penetration_shift(sequence.l, rho)?.0 / rho;
        let phase = phase_shift(sequence.l, wave * phase_radius)?;
        let neutron =
            point.neutron * penetrability_factor * energy.sqrt() * f64::from(sequence.neutron_dof);
        let statistical =
            (2.0 * sequence.spin.abs() + 1.0) / (2.0 * (2.0 * unresolved.spin.abs() + 1.0));
        if !neutron.is_finite() || !statistical.is_finite() || statistical <= 0.0 {
            return Err("unresolved sequence produced invalid neutron width or spin factor".into());
        }
        let scale =
            2.0 * std::f64::consts::PI.powi(2) / (wave * wave) * statistical / point.spacing;
        let neutron_samples = width_samples(neutron, sequence.neutron_dof, "neutron")?;
        let fission_samples = width_samples(point.fission, sequence.fission_dof, "fission")?;
        let competitive_samples =
            width_samples(point.competitive, sequence.competitive_dof, "competitive")?;
        let mut elastic_average = 0.0;
        let mut capture_average = 0.0;
        let mut fission_average = 0.0;
        let mut competitive_average = 0.0;
        for &(fission, fission_weight) in &fission_samples {
            for &(sampled_neutron, neutron_weight) in &neutron_samples {
                for &(competitive, competitive_weight) in &competitive_samples {
                    let weight = fission_weight * neutron_weight * competitive_weight;
                    let total = sampled_neutron + point.capture + fission + competitive;
                    if total <= 0.0 || !total.is_finite() {
                        return Err("unresolved sampled total width is nonpositive".into());
                    }
                    elastic_average += weight * sampled_neutron * sampled_neutron / total;
                    capture_average += weight * sampled_neutron * point.capture / total;
                    fission_average += weight * sampled_neutron * fission / total;
                    competitive_average += weight * sampled_neutron * competitive / total;
                }
            }
        }
        result.elastic += scale * elastic_average;
        result.capture += scale * capture_average;
        result.fission += scale * fission_average;
        result.competitive += scale * competitive_average;

        let sin_squared = phase.sin().powi(2);
        if potential_l.insert((sequence.awri.to_bits(), sequence.l)) {
            result.elastic += 4.0 * std::f64::consts::PI / (wave * wave)
                * f64::from(2 * sequence.l + 1)
                * sin_squared;
        }
        result.elastic -= 4.0 * std::f64::consts::PI.powi(2) / (wave * wave)
            * statistical
            * neutron
            * sin_squared
            / point.spacing;
    }
    result.checked("unresolved resonance reconstruction")
}

/// Infinite-dilution average cross sections for one unresolved range.
///
/// `LSSF=0` returns the resonance contribution to add to MF=3. `LSSF=1` returns exact zeros because MF=3 already
/// contains the evaluated average. Width-fluctuation averages use NJOY's published ten-point Hwang quadrature.
/// Energy-dependent cases are evaluated on their declared and UNRESR-refined energy mesh and the resulting cross
/// sections are linearly interpolated, matching UNRESR's ENDF output contract; interpolating widths through the
/// nonlinear fluctuation integral would agree at parameter nodes but produce different multigroup averages.
pub fn reconstruct_unresolved(
    range: &ResonanceRange,
    energy: f64,
) -> Result<CrossSections, String> {
    if energy <= 0.0 || energy < range.energy_min || energy > range.energy_max {
        return Ok(CrossSections::default());
    }
    let RangeData::Unresolved(unresolved) = &range.data else {
        return Err("range is not unresolved".into());
    };
    let nodes = &unresolved.interpolation_energies;
    if nodes.len() < 2 || energy <= nodes[0] || energy >= nodes[nodes.len() - 1] {
        return reconstruct_unresolved_node(range, energy);
    }
    match nodes.binary_search_by(|node| node.total_cmp(&energy)) {
        Ok(_) => reconstruct_unresolved_node(range, energy),
        Err(upper) => {
            let low = nodes[upper - 1];
            let high = nodes[upper];
            let left = reconstruct_unresolved_node(range, low)?;
            let right = reconstruct_unresolved_node(range, high)?;
            let fraction = (energy - low) / (high - low);
            CrossSections {
                elastic: left.elastic + fraction * (right.elastic - left.elastic),
                capture: left.capture + fraction * (right.capture - left.capture),
                fission: left.fission + fraction * (right.fission - left.fission),
                competitive: left.competitive + fraction * (right.competitive - left.competitive),
            }
            .checked("interpolated unresolved resonance reconstruction")
        }
    }
}
