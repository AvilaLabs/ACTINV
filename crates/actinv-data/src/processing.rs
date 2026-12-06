//! Pointwise neutron resonance processing shared by the library builder and scientific controls.

mod grids;
mod linearization;
mod lines;
#[cfg(test)]
mod tests;

use self::grids::{
    push_background_thermal_features, push_broadened_resolved_grid, push_resolved_grid,
    push_table_grid, push_thermal_transition, push_unresolved_grid, sorted_grid,
};
use self::linearization::{
    discontinuity_boundaries, evaluate_zero_k, insert_exact_discontinuities, linearize,
};
use self::lines::{
    broaden_with_lines, push_analytic_core_grid, push_delta_grid, separate_ultra_narrow_lines,
};
use crate::groups::{GroupStructure, Tabulated};
use crate::resonance::{RangeData, ResonanceEvaluation, ResonanceRange};
use rayon::prelude::*;
use std::sync::Mutex;

const LINEARIZATION_TOLERANCE: f64 = 2e-4;
// Narrow RML resonances need ~log2(span/Γ) halvings to isolate; TENDL
// O-16 carries sub-eV-width spikes inside a 6-MeV range (~23 passes).
const MAX_LINEARIZATION_PASSES: usize = 30;
/// A saturated linearization frontier is accepted when the failing-segment
/// count stabilizes and the worst midpoint residual stays below this bound —
/// the residual is evaluator noise, not structure the grid can resolve.
const PLATEAU_TOLERANCE: f64 = 5e-3;
const MAX_GRID_POINTS: usize = 10_000_000;
/// Resonance-grid density multiplier cap: grids are generated before the point cap can
/// be checked, so an unbounded density could allocate gigabytes first. 1.0 is the default.
pub const MAX_GRID_DENSITY: f64 = 64.0;
const ULTRA_NARROW_RATIO: f64 = 1e-4;
const ULTRA_NARROW_ZERO_K_REFERENCE_K: f64 = 293.6;
const ULTRA_NARROW_ISOLATION_WIDTHS: f64 = 100.0;
const ULTRA_NARROW_CORE_OUTER_WIDTHS: f64 = 700_000.0;
const ULTRA_NARROW_CORE_TAPER_WIDTHS: f64 = 100_000.0;
const ULTRA_NARROW_RANGE_EDGE_MIN_WIDTHS: f64 = 1_000.0;
const ULTRA_NARROW_AREA_TOLERANCE: f64 = 1e-6;

/// The certificate of one ultra-narrow resonance line treated analytically: its energy, widths, areas (barn
/// eV) and affected group.
#[derive(Clone, Debug, PartialEq)]
pub struct UltraNarrowLineCertificate {
    pub isotope_zai: i32,
    pub isotope_abundance: f64,
    pub range_min_ev: f64,
    pub range_max_ev: f64,
    pub energy_ev: f64,
    pub total_width_ev: f64,
    pub classification_temperature_k: f64,
    pub doppler_width_ev: f64,
    pub width_to_doppler_ratio: f64,
    pub direct_area_barn_ev: f64,
    pub closed_form_area_barn_ev: f64,
    pub weighted_area_barn_ev: f64,
    pub affected_group: usize,
    pub range_edge_decomposition: bool,
    pub core_low_ev: f64,
    pub core_high_ev: f64,
}

/// The diagnostic for a candidate ultra-narrow line: its width ratios and distances, whether it was treated,
/// and the reason.
#[derive(Clone, Debug, PartialEq)]
pub struct UltraNarrowCandidateDiagnostic {
    pub isotope_zai: i32,
    pub energy_ev: f64,
    pub total_width_ev: f64,
    pub width_to_doppler_ratio: f64,
    pub edge_distance_widths: f64,
    pub nearest_line_distance_widths: f64,
    pub area_relative_difference: Option<f64>,
    pub treated: bool,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq)]
enum WingRetention {
    SmoothSymmetric {
        inner_widths: f64,
        outer_widths: f64,
    },
    RangeEdge {
        low_ev: f64,
        high_ev: f64,
        edge_is_upper: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
struct AnalyticLine {
    energy_ev: f64,
    total_width_ev: f64,
    weighted_area_barn_ev: f64,
    isotope_abundance: f64,
    wing_range: ResonanceRange,
    wing_retention: WingRetention,
}

struct AnalyticLineSeparation {
    smooth_evaluation: ResonanceEvaluation,
    analytic_lines: Vec<AnalyticLine>,
    certificates: Vec<UltraNarrowLineCertificate>,
    diagnostics: Vec<UltraNarrowCandidateDiagnostic>,
}

/// A record of how a reaction was processed: point counts, refinement passes and the ultra-narrow lines
/// treated analytically.
#[derive(Clone, Debug, PartialEq)]
pub struct ProcessingCertificate {
    pub mt: i32,
    pub zero_k_points: usize,
    pub output_points: usize,
    pub zero_k_refinement_passes: usize,
    pub output_refinement_passes: usize,
    pub ultra_narrow_lines: Vec<UltraNarrowLineCertificate>,
}

/// A processed reaction: its table, its certificate and the 0 K analytic lines added back on collapse.
#[derive(Clone, Debug, PartialEq)]
pub struct ProcessedReaction {
    pub table: Tabulated,
    pub certificate: ProcessingCertificate,
    zero_k_lines: Vec<AnalyticLine>,
}

impl ProcessedReaction {
    /// Collapses to one value per group and adds the weighted area of each 0 K analytic line to its group.
    pub fn collapse(&self, groups: &GroupStructure) -> Result<Vec<f64>, String> {
        let mut result = groups.collapse(&self.table)?;
        for line in &self.zero_k_lines {
            let group = containing_group(groups, line.energy_ev).ok_or_else(|| {
                format!(
                    "0 K analytic line at {} eV is outside or exactly on a group boundary",
                    line.energy_ev
                )
            })?;
            let low = groups.boundaries_ev[group];
            let high = groups.boundaries_ev[group + 1];
            result[group] += line.weighted_area_barn_ev / (line.energy_ev * (high / low).ln());
        }
        Ok(result)
    }

    /// Collapses the product of this reaction with `factors` to one value per group, adding the 0 K analytic
    /// lines weighted by the factors.
    pub fn collapse_product(
        &self,
        groups: &GroupStructure,
        factors: &[&Tabulated],
    ) -> Result<Vec<f64>, String> {
        let mut tables = Vec::with_capacity(factors.len() + 1);
        tables.push(&self.table);
        tables.extend_from_slice(factors);
        let mut result = groups.collapse_product(&tables)?;
        for line in &self.zero_k_lines {
            let group = containing_group(groups, line.energy_ev).ok_or_else(|| {
                format!(
                    "0 K analytic line at {} eV is outside or exactly on a group boundary",
                    line.energy_ev
                )
            })?;
            let factor = factors.iter().try_fold(1.0, |product, table| {
                Ok::<_, String>(product * table.evaluate(line.energy_ev)?)
            })?;
            let low = groups.boundaries_ev[group];
            let high = groups.boundaries_ev[group + 1];
            result[group] +=
                line.weighted_area_barn_ev * factor / (line.energy_ev * (high / low).ln());
        }
        Ok(result)
    }
}

fn containing_group(groups: &GroupStructure, energy: f64) -> Option<usize> {
    if energy <= groups.boundaries_ev[0]
        || energy >= groups.boundaries_ev[groups.boundaries_ev.len() - 1]
        || groups
            .boundaries_ev
            .binary_search_by(|value| value.total_cmp(&energy))
            .is_ok()
    {
        return None;
    }
    Some(
        groups
            .boundaries_ev
            .partition_point(|boundary| *boundary < energy)
            - 1,
    )
}

/// Whether MF=2 can add a nonzero contribution for a reaction. This lets the builder retain exact MF=3 processing
/// for channels (notably sub-actinide fission) that are present in the evaluation but absent from its resonances.
pub fn has_resonance_contribution(evaluation: &ResonanceEvaluation, mt: i32) -> bool {
    evaluation.isotopes.iter().any(|isotope| {
        isotope.abundance > 0.0
            && isotope.ranges.iter().any(|range| match &range.data {
                RangeData::BreitWigner(data) | RangeData::ReichMoore(data) => data
                    .groups
                    .iter()
                    .flat_map(|group| &group.resonances)
                    .any(|resonance| match mt {
                        2 => resonance.neutron != 0.0,
                        18 => resonance.fission_a != 0.0 || resonance.fission_b != 0.0,
                        102 => resonance.capture != 0.0,
                        _ => false,
                    }),
                RangeData::RMatrixLimited(data) => data.spin_groups.iter().any(|group| {
                    group.resonances.iter().any(|resonance| {
                        group.channels.iter().enumerate().any(|(index, channel)| {
                            data.particle_pairs[channel.pair].mt == mt
                                && resonance.widths[index] != 0.0
                        })
                    })
                }),
                RangeData::Unresolved(data) => {
                    data.add_to_background
                        && data.sequences.iter().any(|sequence| {
                            sequence.points.iter().any(|point| match mt {
                                2 => point.neutron != 0.0,
                                18 => point.fission != 0.0,
                                102 => point.capture != 0.0,
                                _ => false,
                            })
                        })
                }
                RangeData::ScatteringOnly { .. } => false,
            })
    })
}

/// Classify and certify analytic LRF=1/2 lines without running pointwise reconstruction or broadening.
pub fn ultra_narrow_certificates(
    evaluation: &ResonanceEvaluation,
    groups: &GroupStructure,
    mt: i32,
    temperature_k: f64,
) -> Result<Vec<UltraNarrowLineCertificate>, String> {
    if !matches!(mt, 18 | 102) {
        return Err(format!("MT={mt} has no analytic capture/fission line path"));
    }
    if !temperature_k.is_finite() || temperature_k < 0.0 {
        return Err("analytic-line temperature must be finite and nonnegative".into());
    }
    groups.validate()?;
    Ok(separate_ultra_narrow_lines(evaluation, groups, mt, temperature_k)?.certificates)
}

/// Report every width-ratio candidate and the deterministic reason it was treated or retained on the sampled path.
pub fn ultra_narrow_diagnostics(
    evaluation: &ResonanceEvaluation,
    groups: &GroupStructure,
    mt: i32,
    temperature_k: f64,
) -> Result<Vec<UltraNarrowCandidateDiagnostic>, String> {
    if !matches!(mt, 18 | 102) {
        return Err(format!("MT={mt} has no analytic capture/fission line path"));
    }
    if !temperature_k.is_finite() || temperature_k < 0.0 {
        return Err("analytic-line temperature must be finite and nonnegative".into());
    }
    groups.validate()?;
    Ok(separate_ultra_narrow_lines(evaluation, groups, mt, temperature_k)?.diagnostics)
}

/// Negative 0 K values set to zero (as NJOY RECONR does) while reconstructing one reaction.
#[derive(Clone, Debug, PartialEq)]
pub struct ZeroKClipRecord {
    pub mt: i32,
    pub points: usize,
    pub min_barn: f64,
    pub min_energy_ev: f64,
    pub low_ev: f64,
    pub high_ev: f64,
}

fn summarize_clips(mt: i32, mut clipped: Vec<(f64, f64)>) -> Option<ZeroKClipRecord> {
    // Bisection may evaluate one energy twice; count distinct energies.
    clipped.sort_by(|a, b| a.0.total_cmp(&b.0));
    clipped.dedup_by(|a, b| a.0 == b.0);
    let first = clipped.first()?;
    let last = clipped.last()?;
    let (min_energy_ev, min_barn) =
        clipped.iter().fold(
            *first,
            |best, &point| if point.1 < best.1 { point } else { best },
        );
    Some(ZeroKClipRecord {
        mt,
        points: clipped.len(),
        min_barn,
        min_energy_ev,
        low_ev: first.0,
        high_ev: last.0,
    })
}

/// Reconstruct, Doppler broaden and linearize MT=2/18/102 from raw MF=2 plus its MF=3 background.
pub fn process_reaction(
    evaluation: &ResonanceEvaluation,
    background: &Tabulated,
    groups: &GroupStructure,
    mt: i32,
    temperature_k: f64,
    grid_density: f64,
) -> Result<ProcessedReaction, String> {
    process_reaction_impl(
        evaluation,
        background,
        groups,
        mt,
        temperature_k,
        grid_density,
        None,
    )
}

/// As `process_reaction`, but a finite negative 0 K value is set to zero and
/// reported instead of failing (NJOY RECONR practice). Nonfinite values still fail.
pub fn process_reaction_clipped(
    evaluation: &ResonanceEvaluation,
    background: &Tabulated,
    groups: &GroupStructure,
    mt: i32,
    temperature_k: f64,
    grid_density: f64,
) -> Result<(ProcessedReaction, Option<ZeroKClipRecord>), String> {
    let clipped = Mutex::new(Vec::new());
    let processed = process_reaction_impl(
        evaluation,
        background,
        groups,
        mt,
        temperature_k,
        grid_density,
        Some(&clipped),
    )?;
    let clipped = clipped
        .into_inner()
        .map_err(|_| "zero-K clip record lock poisoned".to_owned())?;
    Ok((processed, summarize_clips(mt, clipped)))
}

fn process_reaction_impl(
    evaluation: &ResonanceEvaluation,
    background: &Tabulated,
    groups: &GroupStructure,
    mt: i32,
    temperature_k: f64,
    grid_density: f64,
    clip: Option<&Mutex<Vec<(f64, f64)>>>,
) -> Result<ProcessedReaction, String> {
    if !matches!(mt, 2 | 18 | 102) {
        return Err(format!("MT={mt} is not resonance-processable"));
    }
    if !temperature_k.is_finite() || temperature_k < 0.0 {
        return Err("resonance-processing temperature must be finite and nonnegative".into());
    }
    if !grid_density.is_finite() || grid_density <= 0.0 || grid_density > MAX_GRID_DENSITY {
        return Err(format!(
            "resonance grid density must be finite, positive and at most {MAX_GRID_DENSITY}"
        ));
    }
    groups.validate()?;
    background.validate()?;
    let AnalyticLineSeparation {
        smooth_evaluation,
        analytic_lines,
        certificates: ultra_narrow_lines,
        ..
    } = separate_ultra_narrow_lines(evaluation, groups, mt, temperature_k)?;
    let low = groups.boundaries_ev[0];
    let high = groups.boundaries_ev[groups.boundaries_ev.len() - 1];
    let discontinuities = discontinuity_boundaries(&smooth_evaluation, background, low, high);
    let mut initial = groups.boundaries_ev.clone();
    push_table_grid(&mut initial, background);
    for &boundary in &discontinuities {
        // A true sigma discontinuity (table edge, range edge, channel
        // threshold) cannot be linearized: bisection at the step fails
        // forever. Seed both one-sided neighbours so the step lands on a
        // zero-width segment the convergence loop never refines.
        let left = boundary.next_down();
        let right = boundary.next_up();
        if left > low {
            initial.push(left);
        }
        if right < high {
            initial.push(right);
        }
    }
    for isotope in &smooth_evaluation.isotopes {
        for range in &isotope.ranges {
            initial.push(range.energy_min);
            initial.push(range.energy_max);
            let left = range.energy_min.next_down();
            let right = range.energy_max.next_up();
            if left > 0.0 {
                initial.push(left);
            }
            initial.push(right);
            match range.data {
                RangeData::BreitWigner(_)
                | RangeData::ReichMoore(_)
                | RangeData::RMatrixLimited(_) => push_resolved_grid(
                    &mut initial,
                    range,
                    temperature_k,
                    smooth_evaluation.awr,
                    grid_density,
                ),
                RangeData::Unresolved(_) => push_unresolved_grid(&mut initial, range),
                RangeData::ScatteringOnly { .. } => {}
            }
        }
    }
    push_analytic_core_grid(&mut initial, &analytic_lines);
    let initial = sorted_grid(initial, low, high)?;
    let initial_sigma: Vec<f64> = initial
        .par_iter()
        .map(|&energy| {
            evaluate_zero_k(
                &smooth_evaluation,
                background,
                &analytic_lines,
                energy,
                mt,
                clip,
            )
        })
        .collect::<Result<_, _>>()?;
    let (zero_k_energy, zero_k_sigma, zero_k_passes) =
        linearize(initial, initial_sigma, |energies| {
            energies
                .par_iter()
                .map(|&energy| {
                    evaluate_zero_k(
                        &smooth_evaluation,
                        background,
                        &analytic_lines,
                        energy,
                        mt,
                        clip,
                    )
                })
                .collect()
        })
        .map_err(|error| format!("zero-K {error}"))?;
    let (zero_k_energy, zero_k_sigma) =
        insert_exact_discontinuities(zero_k_energy, zero_k_sigma, &discontinuities, |energy| {
            evaluate_zero_k(
                &smooth_evaluation,
                background,
                &analytic_lines,
                energy,
                mt,
                clip,
            )
        })?;
    let zero_k_points = zero_k_energy.len();

    let (output_energy, output_sigma, output_passes) = if temperature_k == 0.0 {
        (zero_k_energy, zero_k_sigma, 0)
    } else {
        let mut output_seed = groups.boundaries_ev.clone();
        push_table_grid(&mut output_seed, background);
        for &boundary in &discontinuities {
            push_thermal_transition(
                &mut output_seed,
                boundary,
                temperature_k,
                smooth_evaluation.awr,
            );
        }
        push_background_thermal_features(
            &mut output_seed,
            background,
            temperature_k,
            smooth_evaluation.awr,
        );
        for isotope in &smooth_evaluation.isotopes {
            for range in &isotope.ranges {
                output_seed.push(range.energy_min);
                output_seed.push(range.energy_max);
                match range.data {
                    RangeData::BreitWigner(_)
                    | RangeData::ReichMoore(_)
                    | RangeData::RMatrixLimited(_) => push_broadened_resolved_grid(
                        &mut output_seed,
                        range,
                        temperature_k,
                        smooth_evaluation.awr,
                        grid_density,
                    ),
                    RangeData::Unresolved(_) => push_unresolved_grid(&mut output_seed, range),
                    RangeData::ScatteringOnly { .. } => {}
                }
            }
        }
        push_delta_grid(
            &mut output_seed,
            &analytic_lines,
            temperature_k,
            smooth_evaluation.awr,
        );
        for line in &analytic_lines {
            match &line.wing_retention {
                WingRetention::SmoothSymmetric {
                    inner_widths,
                    outer_widths,
                } => {
                    for widths in [-*outer_widths, -*inner_widths, *inner_widths, *outer_widths] {
                        push_thermal_transition(
                            &mut output_seed,
                            line.energy_ev + widths * line.total_width_ev,
                            temperature_k,
                            smooth_evaluation.awr,
                        );
                    }
                }
                WingRetention::RangeEdge {
                    low_ev,
                    high_ev,
                    edge_is_upper,
                } => {
                    let inner = ULTRA_NARROW_CORE_OUTER_WIDTHS - ULTRA_NARROW_CORE_TAPER_WIDTHS;
                    let breaks = if *edge_is_upper {
                        [
                            line.energy_ev - ULTRA_NARROW_CORE_OUTER_WIDTHS * line.total_width_ev,
                            line.energy_ev - inner * line.total_width_ev,
                            *high_ev,
                        ]
                    } else {
                        [
                            *low_ev,
                            line.energy_ev + inner * line.total_width_ev,
                            line.energy_ev + ULTRA_NARROW_CORE_OUTER_WIDTHS * line.total_width_ev,
                        ]
                    };
                    for energy in breaks {
                        push_thermal_transition(
                            &mut output_seed,
                            energy,
                            temperature_k,
                            smooth_evaluation.awr,
                        );
                    }
                }
            }
        }
        let output_seed = sorted_grid(output_seed, low, high)?;
        let broadened = broaden_with_lines(
            &zero_k_energy,
            &zero_k_sigma,
            &analytic_lines,
            temperature_k,
            smooth_evaluation.awr,
            &output_seed,
        )?;
        linearize(output_seed, broadened, |energies| {
            broaden_with_lines(
                &zero_k_energy,
                &zero_k_sigma,
                &analytic_lines,
                temperature_k,
                smooth_evaluation.awr,
                energies,
            )
        })
        .map_err(|error| format!("Doppler {error}"))?
    };
    if output_sigma
        .iter()
        .any(|value| !value.is_finite() || *value < -1e-10)
    {
        return Err(format!(
            "MT={mt} Doppler processing produced a nonfinite or negative value"
        ));
    }
    let table = Tabulated {
        interpolation: vec![(output_energy.len(), 2)],
        x: output_energy,
        y: output_sigma
            .into_iter()
            .map(|value| value.max(0.0))
            .collect(),
    };
    table.validate()?;
    Ok(ProcessedReaction {
        certificate: ProcessingCertificate {
            mt,
            zero_k_points,
            output_points: table.x.len(),
            zero_k_refinement_passes: zero_k_passes,
            output_refinement_passes: output_passes,
            ultra_narrow_lines,
        },
        table,
        zero_k_lines: if temperature_k == 0.0 {
            analytic_lines
        } else {
            Vec::new()
        },
    })
}
