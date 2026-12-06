//! Conservative group-structure rebinning, spectrum clipping and rebin weights.

use super::*;

pub(super) fn apply_energy_floor(
    mut boundaries: Vec<f64>,
    energy_floor_eV: Option<f64>,
) -> Result<(Vec<f64>, Option<EnergyFloor>), String> {
    if boundaries.len() < 2 {
        return Err("source energy grid has fewer than two boundaries".into());
    }
    if boundaries[0] == 0.0 {
        let floor = energy_floor_eV.ok_or(
            "source energy grid begins at zero; supply an explicit positive --energy-floor-eV",
        )?;
        if !floor.is_finite() || floor <= 0.0 || floor >= boundaries[1] {
            return Err("energy floor must be finite, positive and below the next boundary".into());
        }
        boundaries[0] = floor;
        validate_boundaries(&boundaries)?;
        return Ok((
            boundaries,
            Some(EnergyFloor {
                original_lower_eV: 0.0,
                substituted_lower_eV: floor,
            }),
        ));
    }
    if energy_floor_eV.is_some() {
        return Err(
            "--energy-floor-eV is only valid when the source lower boundary is zero".into(),
        );
    }
    validate_boundaries(&boundaries)?;
    Ok((boundaries, None))
}

/// Rebins group flux from the source boundaries to the destination boundaries, equal in lethargy,
/// and reports the underflow, overflow and closure.
pub fn rebin_equal_lethargy(
    source_boundaries: &[f64],
    source_flux: &[f64],
    destination_boundaries: &[f64],
) -> Result<RebinResult, String> {
    validate_boundaries(source_boundaries)?;
    validate_boundaries(destination_boundaries)?;
    if source_boundaries.len() != source_flux.len() + 1 {
        return Err("source group count does not match its boundaries".into());
    }
    if source_flux
        .iter()
        .any(|value| !value.is_finite() || *value < 0.0)
    {
        return Err("source flux contains a nonfinite or negative value".into());
    }
    if source_boundaries == destination_boundaries {
        let total = compensated(source_flux);
        return Ok(RebinResult {
            flux_per_group: source_flux.to_vec(),
            underflow: 0.0,
            overflow: 0.0,
            source_total: total,
            destination_total: total,
            relative_closure: 0.0,
            exact_grid: true,
        });
    }

    let mut destination = vec![Neumaier::default(); destination_boundaries.len() - 1];
    let mut underflow = Neumaier::default();
    let mut overflow = Neumaier::default();
    let target_low = destination_boundaries[0];
    let target_high = *destination_boundaries.last().expect("validated boundaries");

    for (group, &flux) in source_flux.iter().enumerate() {
        if flux == 0.0 {
            continue;
        }
        let low = source_boundaries[group];
        let high = source_boundaries[group + 1];
        let width = (high / low).ln();
        if low < target_low {
            let overlap_high = high.min(target_low);
            if overlap_high > low {
                underflow.add(flux * (overlap_high / low).ln() / width);
            }
        }
        if high > target_high {
            let overlap_low = low.max(target_high);
            if high > overlap_low {
                overflow.add(flux * (high / overlap_low).ln() / width);
            }
        }
        let mut destination_group = destination_boundaries.partition_point(|value| *value <= low);
        destination_group = destination_group.saturating_sub(1);
        while destination_group < destination.len() {
            let overlap_low = low.max(destination_boundaries[destination_group]);
            let overlap_high = high.min(destination_boundaries[destination_group + 1]);
            if overlap_high > overlap_low {
                destination[destination_group]
                    .add(flux * (overlap_high / overlap_low).ln() / width);
            }
            if destination_boundaries[destination_group + 1] >= high {
                break;
            }
            destination_group += 1;
        }
    }

    let flux_per_group: Vec<f64> = destination.into_iter().map(Neumaier::total).collect();
    let source_total = compensated(source_flux);
    let destination_total = compensated(&flux_per_group);
    let underflow = underflow.total();
    let overflow = overflow.total();
    let accounted = destination_total + underflow + overflow;
    let relative_closure = relative_difference(source_total, accounted);
    if relative_closure > 1e-12 {
        return Err(format!(
            "equal-lethargy rebin failed conservation: source {source_total}, accounted {accounted}, relative {relative_closure}"
        ));
    }
    Ok(RebinResult {
        flux_per_group,
        underflow,
        overflow,
        source_total,
        destination_total,
        relative_closure,
        exact_grid: false,
    })
}

/// The equal-energy counterpart of [`rebin_equal_lethargy`] (FISPACT-II `CNVTYPE 1`): flux is
/// taken uniform per unit energy, not per unit lethargy, inside each source group, so a source
/// group splits between destination groups in proportion to the energy widths of the overlaps.
/// Conservation is accounted exactly as there: flux outside the destination range is returned as
/// underflow/overflow and the closure over all three must hold to 1e-12.
pub fn rebin_equal_energy(
    source_boundaries: &[f64],
    source_flux: &[f64],
    destination_boundaries: &[f64],
) -> Result<RebinResult, String> {
    validate_boundaries(source_boundaries)?;
    validate_boundaries(destination_boundaries)?;
    if source_boundaries.len() != source_flux.len() + 1 {
        return Err("source group count does not match its boundaries".into());
    }
    if source_flux
        .iter()
        .any(|value| !value.is_finite() || *value < 0.0)
    {
        return Err("source flux contains a nonfinite or negative value".into());
    }
    if source_boundaries == destination_boundaries {
        let total = compensated(source_flux);
        return Ok(RebinResult {
            flux_per_group: source_flux.to_vec(),
            underflow: 0.0,
            overflow: 0.0,
            source_total: total,
            destination_total: total,
            relative_closure: 0.0,
            exact_grid: true,
        });
    }

    let mut destination = vec![Neumaier::default(); destination_boundaries.len() - 1];
    let mut underflow = Neumaier::default();
    let mut overflow = Neumaier::default();
    let target_low = destination_boundaries[0];
    let target_high = *destination_boundaries.last().expect("validated boundaries");

    for (group, &flux) in source_flux.iter().enumerate() {
        if flux == 0.0 {
            continue;
        }
        let low = source_boundaries[group];
        let high = source_boundaries[group + 1];
        let width = high - low;
        if low < target_low {
            let overlap_high = high.min(target_low);
            if overlap_high > low {
                underflow.add(flux * (overlap_high - low) / width);
            }
        }
        if high > target_high {
            let overlap_low = low.max(target_high);
            if high > overlap_low {
                overflow.add(flux * (high - overlap_low) / width);
            }
        }
        let mut destination_group = destination_boundaries.partition_point(|value| *value <= low);
        destination_group = destination_group.saturating_sub(1);
        while destination_group < destination.len() {
            let overlap_low = low.max(destination_boundaries[destination_group]);
            let overlap_high = high.min(destination_boundaries[destination_group + 1]);
            if overlap_high > overlap_low {
                destination[destination_group].add(flux * (overlap_high - overlap_low) / width);
            }
            if destination_boundaries[destination_group + 1] >= high {
                break;
            }
            destination_group += 1;
        }
    }

    let flux_per_group: Vec<f64> = destination.into_iter().map(Neumaier::total).collect();
    let source_total = compensated(source_flux);
    let destination_total = compensated(&flux_per_group);
    let underflow = underflow.total();
    let overflow = overflow.total();
    let accounted = destination_total + underflow + overflow;
    let relative_closure = relative_difference(source_total, accounted);
    if relative_closure > 1e-12 {
        return Err(format!(
            "equal-energy rebin failed conservation: source {source_total}, accounted {accounted}, relative {relative_closure}"
        ));
    }
    Ok(RebinResult {
        flux_per_group,
        underflow,
        overflow,
        source_total,
        destination_total,
        relative_closure,
        exact_grid: false,
    })
}

/// A source spectrum after FISPACT-II `LIMGRP` clipping: the retained boundaries and fluxes and
/// the flux that was moved inward from outside `[emin, emax]`.
#[derive(Debug, Clone)]
pub struct ClippedSpectrum {
    pub boundaries: Vec<f64>,
    pub flux_per_group: Vec<f64>,
    pub moved_from_below: f64,
    pub moved_from_above: f64,
}

/// FISPACT-II `LIMGRP Emin Emax` (manual section 4.36): flux below `emin` is removed and added to the
/// first energy group above it, and flux above `emax` is added to the last group below it. A source
/// group that straddles a limit is that first (last) group, so its boundary moves to the limit and
/// it keeps its own flux; groups wholly outside are folded into it. The total is conserved exactly,
/// and a limit outside the spectrum leaves that side untouched, as the manual allows.
pub fn clip_spectrum_range(
    source_boundaries: &[f64],
    source_flux: &[f64],
    emin: Option<f64>,
    emax: Option<f64>,
) -> Result<ClippedSpectrum, String> {
    validate_boundaries(source_boundaries)?;
    if source_boundaries.len() != source_flux.len() + 1 {
        return Err("source group count does not match its boundaries".into());
    }
    for (name, limit) in [("emin", emin), ("emax", emax)] {
        if let Some(value) = limit {
            if !value.is_finite() || value <= 0.0 {
                return Err(format!("{name} must be finite and positive"));
            }
        }
    }
    if let (Some(low), Some(high)) = (emin, emax) {
        if low >= high {
            return Err("emin must be below emax".into());
        }
    }
    let mut boundaries = source_boundaries.to_vec();
    let mut flux = source_flux.to_vec();
    let mut moved_from_below = 0.0;
    let mut moved_from_above = 0.0;
    if let Some(limit) = emin.filter(|limit| *limit > boundaries[0]) {
        if limit >= *boundaries.last().expect("validated boundaries") {
            return Err("emin lies at or above the whole spectrum".into());
        }
        // Boundaries at or below the limit; the group containing it starts at the last of them.
        let group = boundaries.partition_point(|value| *value <= limit) - 1;
        moved_from_below = compensated(&flux[..group]);
        flux.drain(..group);
        boundaries.drain(..group);
        flux[0] += moved_from_below;
        boundaries[0] = limit;
    }
    if let Some(limit) = emax.filter(|limit| *limit < *boundaries.last().expect("boundaries")) {
        if limit <= boundaries[0] {
            return Err("emax lies at or below the whole spectrum".into());
        }
        // The group containing the limit ends at the first boundary at or above it.
        let end = boundaries.partition_point(|value| *value < limit);
        moved_from_above = compensated(&flux[end..]);
        flux.truncate(end);
        boundaries.truncate(end + 1);
        flux[end - 1] += moved_from_above;
        boundaries[end] = limit;
    }
    Ok(ClippedSpectrum {
        boundaries,
        flux_per_group: flux,
        moved_from_below,
        moved_from_above,
    })
}

/// P93: per-source-group equal-lethargy weight map onto destination groups —
/// the same overlap convention `rebin_equal_lethargy` uses to rebin a flux
/// array, but returned per source group so a single input group's own flux
/// channel parameter can be mapped onto the destination (activation-library)
/// groups its uncertainty direction touches. Flux outside `[destination[0],
/// destination[last]]` (underflow/overflow) carries no weight, matching how
/// that flux never reaches a destination group's rate in the nominal rebin.
pub fn group_rebin_weights(
    source_boundaries: &[f64],
    destination_boundaries: &[f64],
) -> Result<Vec<Vec<(usize, f64)>>, String> {
    validate_boundaries(source_boundaries)?;
    validate_boundaries(destination_boundaries)?;
    let source_groups = source_boundaries.len() - 1;
    let destination_groups = destination_boundaries.len() - 1;
    if source_boundaries == destination_boundaries {
        return Ok((0..source_groups).map(|g| vec![(g, 1.0)]).collect());
    }
    let mut weights: Vec<Vec<(usize, f64)>> = vec![Vec::new(); source_groups];
    for group in 0..source_groups {
        let low = source_boundaries[group];
        let high = source_boundaries[group + 1];
        let width = (high / low).ln();
        if width <= 0.0 {
            continue;
        }
        let mut destination_group = destination_boundaries.partition_point(|value| *value <= low);
        destination_group = destination_group.saturating_sub(1);
        while destination_group < destination_groups {
            let overlap_low = low.max(destination_boundaries[destination_group]);
            let overlap_high = high.min(destination_boundaries[destination_group + 1]);
            if overlap_high > overlap_low {
                let weight = (overlap_high / overlap_low).ln() / width;
                if weight > 0.0 {
                    weights[group].push((destination_group, weight));
                }
            }
            if destination_boundaries[destination_group + 1] >= high {
                break;
            }
            destination_group += 1;
        }
    }
    Ok(weights)
}
