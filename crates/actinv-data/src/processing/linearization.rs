//! Zero-kelvin evaluation, discontinuity handling, and adaptive linearization of the pointwise grid.

use super::lines::{analytic_wings_at, resonance_at};
use super::*;
use crate::resonance::rml_channel_thresholds;

pub(super) fn evaluate_zero_k(
    evaluation: &ResonanceEvaluation,
    background: &Tabulated,
    analytic_lines: &[AnalyticLine],
    energy: f64,
    mt: i32,
    clip: Option<&Mutex<Vec<(f64, f64)>>>,
) -> Result<f64, String> {
    let value = background.evaluate(energy)?
        + resonance_at(evaluation, energy, mt)?
        + analytic_wings_at(analytic_lines, energy, mt)?;
    if let Some(clipped) = clip {
        // NJOY RECONR sets a negative resonance-range cross section to zero.
        if value.is_finite() && value < 0.0 {
            clipped
                .lock()
                .map_err(|_| "zero-K clip record lock poisoned".to_owned())?
                .push((energy, value));
            return Ok(0.0);
        }
    }
    if !value.is_finite() || value < -1e-10 {
        Err(format!(
            "MT={mt} zero-K reconstruction is nonfinite or negative at {energy} eV"
        ))
    } else {
        Ok(value.max(0.0))
    }
}

pub(super) fn discontinuity_boundaries(
    evaluation: &ResonanceEvaluation,
    background: &Tabulated,
    low: f64,
    high: f64,
) -> Vec<f64> {
    let mut boundaries = vec![background.x[0], background.x[background.x.len() - 1]];
    for pair in background.x.windows(2) {
        if pair[0].to_bits() == pair[1].to_bits() {
            boundaries.push(pair[0]);
        }
    }
    for isotope in &evaluation.isotopes {
        for range in &isotope.ranges {
            boundaries.push(range.energy_min);
            boundaries.push(range.energy_max);
            boundaries.extend(rml_channel_thresholds(range));
        }
    }
    boundaries.retain(|energy| *energy > low && *energy < high);
    boundaries.sort_by(f64::total_cmp);
    boundaries.dedup_by(|left, right| left.to_bits() == right.to_bits());
    boundaries
}

pub(super) fn insert_exact_discontinuities<F>(
    mut energy: Vec<f64>,
    mut sigma: Vec<f64>,
    boundaries: &[f64],
    mut evaluate: F,
) -> Result<(Vec<f64>, Vec<f64>), String>
where
    F: FnMut(f64) -> Result<f64, String>,
{
    if energy.len() != sigma.len() {
        return Err("discontinuity insertion needs matching energy/sigma arrays".into());
    }
    if energy.len() + boundaries.len() > MAX_GRID_POINTS {
        return Err(format!(
            "exact discontinuities would exceed the {MAX_GRID_POINTS}-point safety cap"
        ));
    }
    for &boundary in boundaries {
        let first = energy.partition_point(|value| *value < boundary);
        let last = energy.partition_point(|value| *value <= boundary);
        let left_value = evaluate(boundary.next_down())?;
        let right_value = evaluate(boundary.next_up())?;
        // A terminal TAB1/range edge is left-continuous while a starting or shared edge is right-continuous.
        // Replacing the point with both one-sided limits makes either case an exact zero-width step for SIGMA1;
        // the value at the measure-zero boundary itself cannot affect broadening or group collapse.
        energy.splice(first..last, [boundary, boundary]);
        sigma.splice(first..last, [left_value, right_value]);
    }
    Ok((energy, sigma))
}

pub(super) fn linearize<F>(
    energy: Vec<f64>,
    sigma: Vec<f64>,
    mut evaluate: F,
) -> Result<(Vec<f64>, Vec<f64>, usize), String>
where
    F: FnMut(&[f64]) -> Result<Vec<f64>, String>,
{
    if energy.len() != sigma.len() || energy.len() < 2 {
        return Err("linearization needs matching energy/sigma arrays of length >= 2".into());
    }
    let mut points: Vec<(f64, f64)> = energy.iter().copied().zip(sigma.iter().copied()).collect();
    let mut frontier: Vec<(f64, f64, f64, f64)> = energy
        .windows(2)
        .zip(sigma.windows(2))
        .map(|(energies, values)| (energies[0], values[0], energies[1], values[1]))
        .collect();
    let mut plateau_count = 0usize;
    let mut previous_additions = usize::MAX;
    let mut last_diagnostic = String::new();
    for pass in 0..MAX_LINEARIZATION_PASSES {
        let candidates: Vec<((f64, f64, f64, f64), f64)> = frontier
            .iter()
            .filter_map(|&segment| {
                // Arithmetic bisection stalls on threshold-adjacent ranges:
                // a segment like [1e-5, 10] eV under a 1/v-shaped section
                // needs ~30 passes before its width approaches the local
                // curvature scale. Segments spanning a wide energy ratio
                // subdivide geometrically instead — rel err shrinks per
                // decade — while narrow segments keep arithmetic midpoints
                // so sharp resonance features still isolate symmetrically.
                let midpoint = if segment.0 > 0.0 && segment.2 / segment.0 > 4.0 {
                    (segment.0 * segment.2).sqrt()
                } else {
                    segment.0 + 0.5 * (segment.2 - segment.0)
                };
                (midpoint > segment.0 && midpoint < segment.2).then_some((segment, midpoint))
            })
            .collect();
        let midpoints: Vec<f64> = candidates.iter().map(|candidate| candidate.1).collect();
        let midpoint_sigma = evaluate(&midpoints)?;
        let mut additions = Vec::new();
        let mut next_frontier = Vec::new();
        let mut worst = (0.0f64, 0.0f64);
        for (candidate, &(segment, midpoint)) in candidates.iter().enumerate() {
            let linear = 0.5 * (segment.1 + segment.3);
            let scale = midpoint_sigma[candidate].abs().max(linear.abs()).max(1e-6);
            let relative = (midpoint_sigma[candidate] - linear).abs() / scale;
            if relative > worst.0 {
                worst = (relative, midpoint);
            }
            if relative > LINEARIZATION_TOLERANCE {
                let middle_sigma = midpoint_sigma[candidate];
                additions.push((midpoint, middle_sigma));
                next_frontier.push((segment.0, segment.1, midpoint, middle_sigma));
                next_frontier.push((midpoint, middle_sigma, segment.2, segment.3));
            }
        }
        if std::env::var_os("ACTINV_DEBUG_LINEARIZE").is_some() {
            eprintln!(
                "pass {pass}: {} candidates, {} failing, worst {:.4e} at {:.6e}; first {:?}",
                candidates.len(),
                additions.len(),
                worst.0,
                worst.1,
                candidates.first().map(|c| c.0)
            );
        }
        if additions.is_empty() {
            points.sort_by(|left, right| left.0.total_cmp(&right.0));
            let (energy, sigma) = points.into_iter().unzip();
            return Ok((energy, sigma, pass));
        }
        if points.len() + additions.len() > MAX_GRID_POINTS {
            return Err(format!(
                "resonance linearization would exceed the {MAX_GRID_POINTS}-point safety cap"
            ));
        }
        // Some evaluations are intrinsically noisy (e.g. an RML capture
        // channel computed as 1 - P_explicit where P ~ 1 - 1e-14 hits the
        // f64 cancellation floor). Bisection then saturates: the failing
        // count plateaus while the worst residual stays bounded well below
        // any group-integrated significance. Accept a stable plateau rather
        // than subdividing noise forever.
        if pass >= 3 && worst.0 < PLATEAU_TOLERANCE {
            plateau_count = if (additions.len() as f64 - previous_additions as f64).abs()
                <= 0.05 * (previous_additions as f64).max(1.0)
            {
                plateau_count + 1
            } else {
                0
            };
            if plateau_count >= 3 {
                eprintln!(
                    "linearization accepted a saturated frontier: {} segment(s), worst relative error {:.3e}",
                    additions.len(),
                    worst.0
                );
                points.extend(additions);
                points.sort_by(|left, right| left.0.total_cmp(&right.0));
                let (energy, sigma) = points.into_iter().unzip();
                return Ok((energy, sigma, pass));
            }
        }
        previous_additions = additions.len();
        last_diagnostic = format!(
            "{} remaining segment(s), worst relative error {:.6e} at {:.17e} eV",
            additions.len(),
            worst.0,
            worst.1
        );
        points.extend(additions);
        frontier = next_frontier;
    }
    if std::env::var_os("ACTINV_DEBUG_LINEARIZE").is_some() {
        let mut decades: std::collections::BTreeMap<i32, usize> = Default::default();
        for seg in &frontier {
            *decades
                .entry(seg.0.max(1e-30).log10().floor() as i32)
                .or_default() += 1;
        }
        eprintln!("linearize nonconverged frontier by decade: {decades:?}");
    }
    Err(format!(
        "resonance linearization did not converge in {MAX_LINEARIZATION_PASSES} passes: {last_diagnostic}"
    ))
}
