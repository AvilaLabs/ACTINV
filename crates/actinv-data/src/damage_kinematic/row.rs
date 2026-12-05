//! One evaluation to one table row: the cross-section table and the per-group damage arrays.

use super::channel_models::Model;
use super::channels::{
    build_model, continuum_mt, is_channel_mt, is_redundant, level_range, lumped_charged,
    partial_of, Context, Partial,
};
use super::options::{ContinuumRecoil, KinematicOptions};
use super::tabulation::{
    collapse_component, damage_upper_bound, emitted_nucleons, tabulate, Tabulation,
};
use super::wire_format::Table2Row;
use crate::activation::Evaluation;
use crate::builder::damage_nuclide_name;
use crate::endf_distributions::DamageEndf;
use crate::groups::Tabulated;
use crate::processing::{has_resonance_contribution, process_reaction_clipped, ZeroKClipRecord};
use crate::resonance::{validate_rmatrix_limited, RangeData};
use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

/// Cross-section table of an MT on the 0 K pointwise grid: the reconstructed resonance sum for MT=2 and
/// MT=102 when the evaluation carries MF=2, else the MF=3 table as given.
fn sigma_table(
    evaluation: &Evaluation,
    mt: i32,
    use_resonance: bool,
    options: &KinematicOptions,
) -> Result<(Option<Tabulated>, Option<ZeroKClipRecord>), String> {
    let groups = &options.groups;
    if use_resonance && matches!(mt, 2 | 102) {
        let resonance = evaluation
            .resonance
            .as_ref()
            .expect("use_resonance implies resonance parameters");
        if has_resonance_contribution(resonance, mt) {
            let zero_background = (!evaluation.mf3.contains_key(&mt)).then(|| Tabulated {
                interpolation: vec![(2, 2)],
                x: vec![
                    groups.boundaries_ev[0],
                    groups.boundaries_ev[groups.groups()],
                ],
                y: vec![0.0, 0.0],
            });
            let background = evaluation
                .mf3
                .get(&mt)
                .or(zero_background.as_ref())
                .expect("an MF=3 or explicit zero background is present");
            // NJOY RECONR sets a negative resonance-range cross section to zero.
            let (reaction, clipped) = process_reaction_clipped(
                resonance,
                background,
                groups,
                mt,
                0.0,
                options.grid_density,
            )
            .map_err(|error| format!("MT{mt} resonance processing: {error}"))?;
            return Ok((Some(reaction.table), clipped));
        }
    }
    Ok((evaluation.mf3.get(&mt).cloned(), None))
}

/// Per-group arrays of one evaluation plus a note on every channel.
pub(super) fn compute_row(
    evaluation: &Evaluation,
    endf: &DamageEndf,
    options: &KinematicOptions,
    ed: f64,
    arc: Option<(f64, f64, f64)>,
) -> Result<Option<Table2Row>, String> {
    let metadata = &evaluation.metadata;
    let groups = &options.groups;
    let ng = groups.groups();
    let name = damage_nuclide_name(metadata.za, metadata.liso);
    let use_resonance = evaluation.resonance.is_some() && metadata.evaluation_temperature_k == 0.0;
    if use_resonance {
        if options.temperature_K != 0.0 {
            return Err(format!(
                "{name}: kinematic damage is computed on the 0 K reconstruction; --temperature-K must be 0"
            ));
        }
        if let Some(resonance) = &evaluation.resonance {
            for isotope in &resonance.isotopes {
                for range in &isotope.ranges {
                    if matches!(range.data, RangeData::RMatrixLimited(_)) {
                        validate_rmatrix_limited(range)
                            .map_err(|error| format!("{name}: RML validation: {error}"))?;
                    }
                }
            }
        }
    } else if metadata.evaluation_temperature_k.to_bits() != options.temperature_K.to_bits() {
        return Err(format!(
            "{name}: evaluation is at {} K but {} K was requested and no raw MF=2 reconstruction applies",
            metadata.evaluation_temperature_k, options.temperature_K
        ));
    }
    let present: BTreeSet<i32> = evaluation.mf3.keys().copied().collect();
    if !present.contains(&2) {
        return Ok(None);
    }
    let ctx = Context {
        z: metadata.za / 1000,
        a_nucleon: metadata.za % 1000,
        awr: metadata.awr,
        ed,
        arc,
    };
    let zeros = || vec![0.0; ng];
    let (mut elastic, mut inelastic, mut disappearance) = (zeros(), zeros(), zeros());
    let (mut nrt, mut arc_values) = (zeros(), zeros());
    let (mut uncovered_xs, mut uncovered_bound) = (zeros(), zeros());
    let mut covered_notes = Vec::new();
    let mut uncovered_notes = Vec::new();
    let mut clip_notes = Vec::new();
    let mut photon_mode = "not_applicable".to_owned();
    let mut lab_fallbacks = 0usize;
    let mut unresolved_segments = 0usize;
    let mut evaluated_recoil_channels = 0usize;

    for &mt in &present {
        if !is_channel_mt(mt) || is_redundant(mt, &present) {
            continue;
        }
        let (sigma, clipped) = sigma_table(evaluation, mt, use_resonance, options)?;
        let Some(sigma) = sigma else {
            continue;
        };
        if let Some(clipped) = clipped {
            clip_notes.push(serde_json::json!({
                "mt": clipped.mt,
                "points": clipped.points,
                "min_barn": clipped.min_barn,
                "min_energy_eV": clipped.min_energy_ev,
                "low_eV": clipped.low_ev,
                "high_eV": clipped.high_ev,
            }));
        }
        if sigma.y.iter().all(|value| *value == 0.0) {
            continue;
        }
        let covered =
            if mt == 2 || mt == 102 || level_range(mt) || continuum_mt(mt) || lumped_charged(mt) {
                Some(build_model(
                    mt,
                    &ctx,
                    endf,
                    options.capture_photons,
                    options.continuum_recoil,
                ))
            } else {
                None
            };
        match covered {
            Some(Ok(model)) => {
                let onsets = model.onsets(ed.min(arc.map_or(ed, |a| a.0)));
                let tabulation: Tabulation<3> = tabulate(&sigma, groups, &onsets, |e| {
                    let sigma_e = sigma.evaluate(e).unwrap_or(0.0);
                    let response = model.kernel(e);
                    [
                        sigma_e * response.d,
                        sigma_e * response.nrt,
                        sigma_e * response.arc,
                    ]
                })
                .map_err(|error| format!("{name} MT{mt}: {error}"))?;
                unresolved_segments += tabulation.unresolved;
                let damage = collapse_component(&tabulation, 0, groups)
                    .map_err(|error| format!("{name} MT{mt}: {error}"))?;
                let displaced = collapse_component(&tabulation, 1, groups)
                    .map_err(|error| format!("{name} MT{mt}: {error}"))?;
                let arc_displaced = collapse_component(&tabulation, 2, groups)
                    .map_err(|error| format!("{name} MT{mt}: {error}"))?;
                let target = match partial_of(mt) {
                    Some(Partial::Elastic) => &mut elastic,
                    Some(Partial::Inelastic) => &mut inelastic,
                    _ => &mut disappearance,
                };
                for g in 0..ng {
                    target[g] += damage[g];
                    nrt[g] += displaced[g];
                    arc_values[g] += arc_displaced[g];
                }
                let mut note = serde_json::json!({
                    "mt": mt,
                    "kind": match &model {
                        Model::TwoBody(_) if mt == 2 => "elastic",
                        Model::TwoBody(_) => "discrete_two_body",
                        Model::Continuum(_) => "single_particle_continuum",
                        Model::Capture(_) => "capture",
                    },
                });
                match &model {
                    Model::Capture(capture) => {
                        photon_mode = if capture.per_photon.is_some() {
                            "per_photon_spectrum"
                        } else if capture.photons.is_some() {
                            "evaluated_photon_spectrum"
                        } else {
                            "excitation_energy_one_photon_upper_bound"
                        }
                        .to_owned();
                        note["photon_recoil"] = photon_mode.clone().into();
                    }
                    Model::TwoBody(two_body) => {
                        let count = two_body.cm_fallbacks.load(Ordering::Relaxed);
                        if count > 0 {
                            lab_fallbacks += count;
                            note["lab_frame_cm_fallback_evaluations"] = count.into();
                        }
                    }
                    Model::Continuum(continuum) => {
                        if options.continuum_recoil == ContinuumRecoil::Evaluated {
                            note["recoil"] = if continuum.evaluated_recoil.is_some() {
                                "evaluated_recoil_spectrum"
                            } else {
                                "kinematic_no_evaluated_recoil"
                            }
                            .into();
                            evaluated_recoil_channels +=
                                usize::from(continuum.evaluated_recoil.is_some());
                        }
                    }
                }
                covered_notes.push(note);
            }
            other => {
                let reason = match other {
                    Some(Err(reason)) => reason,
                    _ => {
                        "multi-particle or unspecified emission, or no distribution data".to_owned()
                    }
                };
                let q = endf.q.get(&mt).map_or(0.0, |q| q.qi_ev);
                let emitted = emitted_nucleons(mt);
                let tabulation: Tabulation<2> = tabulate(&sigma, groups, &[], |e| {
                    let sigma_e = sigma.evaluate(e).unwrap_or(0.0);
                    [
                        sigma_e,
                        sigma_e * damage_upper_bound(ctx.awr, q, emitted, e),
                    ]
                })
                .map_err(|error| format!("{name} MT{mt}: {error}"))?;
                let cross_section = collapse_component(&tabulation, 0, groups)
                    .map_err(|error| format!("{name} MT{mt}: {error}"))?;
                let bound = collapse_component(&tabulation, 1, groups)
                    .map_err(|error| format!("{name} MT{mt}: {error}"))?;
                for g in 0..ng {
                    uncovered_xs[g] += cross_section[g];
                    uncovered_bound[g] += bound[g];
                }
                uncovered_notes.push(serde_json::json!({
                    "mt": mt,
                    "reason": reason,
                    "bound": if emitted.is_some() {
                        "residual-mass kinematic maximum recoil energy"
                    } else {
                        "total kinetic energy E + Q"
                    },
                }));
            }
        }
    }
    if covered_notes
        .iter()
        .all(|note| note["mt"].as_i64() != Some(2))
    {
        // no elastic damage could be computed: the target has no row
        return Ok(None);
    }
    let total: Vec<f64> = (0..ng)
        .map(|g| elastic[g] + inelastic[g] + disappearance[g])
        .collect();
    let mut channels = serde_json::json!({
        "covered": covered_notes,
        "uncovered": uncovered_notes,
        "capture_photon_recoil": photon_mode,
        "evaluated_recoil_channels": evaluated_recoil_channels,
        "lab_frame_cm_fallback_evaluations": lab_fallbacks,
        "unresolved_refinement_segments": unresolved_segments,
    });
    if !clip_notes.is_empty() {
        channels["zero_k_clipped"] = clip_notes.into();
    }
    Ok(Some(Table2Row {
        damage_energy_barn_eV: total,
        elastic,
        inelastic,
        disappearance,
        uncovered_xs_barn: uncovered_xs,
        uncovered_damage_upper_barn_eV: uncovered_bound,
        displacement_nrt_barn: nrt,
        displacement_arc_barn: arc.map(|_| arc_values),
        channels,
    }))
}
