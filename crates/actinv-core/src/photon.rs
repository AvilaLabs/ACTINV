//! Decay-photon source terms and the P7 screening-dose response.
//!
//! Photon spectra come directly from ENDF-6 MF=8/MT=457. Evaluated intensities remain
//! visible, while the transport source is energy-normalized to the record's mean
//! electromagnetic energy. Any correction is returned in diagnostics for the run ledger.
#![allow(non_snake_case)] // names are the public JSON wire format and include physical units

use actinv_data::decay::Nuclide;
use std::collections::BTreeMap;

use crate::run::EV;

mod bremsstrahlung;
mod dose_response;
mod export;
mod output;
mod point_source;
mod spectrum;
#[cfg(test)]
mod tests;

pub use self::bremsstrahlung::*;
pub use self::dose_response::*;
pub use self::export::*;
pub use self::output::*;
pub use self::point_source::*;
pub use self::spectrum::*;

pub const FISPACT_24_BOUNDARIES_EV: [f64; 25] = [
    0.0, 1.0e4, 2.0e4, 5.0e4, 1.0e5, 2.0e5, 3.0e5, 4.0e5, 6.0e5, 8.0e5, 1.0e6, 1.22e6, 1.44e6,
    1.66e6, 2.0e6, 2.5e6, 3.0e6, 4.0e6, 5.0e6, 6.5e6, 8.0e6, 1.0e7, 1.2e7, 1.4e7, 2.0e7,
];

/// The 22-group "Steiner" gamma structure (`GROUP 1`): FISPACT-II User Manual, UKAEA-R(18)001
/// Table 6 (Table 5 of UKAEA-CCFE-RE(21)02), "22 Group" column, MeV converted to eV. The table
/// ends at 14 MeV, so photons above it fall in the overflow diagnostics.
pub const STEINER_22_BOUNDARIES_EV: [f64; 23] = [
    0.0, 1.0e4, 1.0e5, 2.0e5, 4.0e5, 1.0e6, 1.5e6, 2.0e6, 2.5e6, 3.0e6, 3.5e6, 4.0e6, 4.5e6, 5.0e6,
    5.5e6, 6.0e6, 6.5e6, 7.0e6, 7.5e6, 8.0e6, 1.0e7, 1.2e7, 1.4e7,
];

/// One nuclide's photon source in the step's groups: photons/s/g and power W/g per group, and
/// the nuclide's total source power W/g (the group sum plus anything outside the structure).
#[derive(Clone, Debug)]
pub struct NuclideGroupSource {
    pub photons_s_g: Vec<f64>,
    pub power_W_g: Vec<f64>,
    pub source_power_W_g: f64,
}

/// The contact proxy of a photon source built from grouped nuclide sources, and of each nuclide.
#[derive(Clone, Debug, Default)]
pub struct GroupedContactProxy {
    pub proxy_Gy_h: Option<f64>,
    /// Each nuclide's proxy; a nuclide with a group the response cannot evaluate is absent.
    pub by_nuclide_Gy_h: BTreeMap<String, f64>,
    /// Why `proxy_Gy_h` is `None`.
    pub unavailable_reason: Option<String>,
}

/// The contact proxy `source_for_step` reports, for nuclide sources that were summed outside a
/// run (a composition's photon source is linear in the pure elements' sources) and evaluated at
/// `fractions`, the material's mass fractions. The terms, the response's lowest energy, the
/// sub-threshold share and the exclusions are those of `source_for_step_with`.
/// `ungrouped_power_W_g` is the power outside the group structure, which withholds the proxy.
pub fn contact_proxy_of_groups(
    response: &PhotonResponse,
    fractions: &BTreeMap<String, f64>,
    build_up: f64,
    nuclides: &BTreeMap<String, NuclideGroupSource>,
    ungrouped_power_W_g: f64,
) -> GroupedContactProxy {
    let mut out = GroupedContactProxy::default();
    let missing: Vec<&str> = fractions
        .keys()
        .filter(|e| !response.element_mass_attenuation.contains_key(*e))
        .map(String::as_str)
        .collect();
    if !missing.is_empty() {
        out.unavailable_reason = Some(format!(
            "the photon response has no attenuation curve for {}",
            missing.join(", ")
        ));
        return out;
    }
    let response_e_lo = response_lowest_energy(response, fractions);
    let mut contact_total = 0.0;
    let mut excluded = ungrouped_power_W_g > 0.0;
    let mut total_subthreshold = 0.0;
    let mut response_total_power = 0.0;
    for (name, source) in nuclides {
        response_total_power += source.source_power_W_g / EV;
        let mut contact_nuclide = 0.0;
        let mut contact_ok = true;
        for (count, power) in source.photons_s_g.iter().zip(&source.power_W_g) {
            let moment_rate = power / EV;
            if moment_rate <= 0.0 {
                continue;
            }
            let e = moment_rate / count;
            if e < response_e_lo {
                total_subthreshold += moment_rate;
                continue;
            }
            match contact_term(response, fractions, build_up, e, moment_rate) {
                Some(term) => contact_nuclide += term,
                None => {
                    excluded = true;
                    contact_ok = false;
                }
            }
        }
        if contact_ok {
            contact_total += contact_nuclide;
            out.by_nuclide_Gy_h.insert(name.clone(), contact_nuclide);
        }
    }
    if excluded {
        out.unavailable_reason = Some(
            "photon power lies outside the group structure or above the response's highest energy"
                .into(),
        );
    } else if total_subthreshold > SUBTHRESHOLD_POWER_TOLERANCE * response_total_power {
        out.unavailable_reason = Some(format!(
            "photon power below the response's lowest energy exceeds {SUBTHRESHOLD_POWER_TOLERANCE:e} of the total"
        ));
    } else {
        out.proxy_Gy_h = Some(contact_total);
    }
    out
}

/// Opt-in treatments of the decay records' photon content. The default changes nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct SourceModel {
    /// Estimate the spectrum of a nuclide that has a mean electromagnetic energy and no photon
    /// spectrum (`photon.missing_spectra: "estimate"`) instead of booking its power unrepresented.
    pub estimate_missing: bool,
    /// Remove STYP 9 (X-ray) content after scaling to the mean electromagnetic energy.
    pub exclude_xrays: bool,
}

/// Build one step's source from `(name, decay record, activity Bq/g)` entries.
#[allow(clippy::too_many_arguments)]
pub fn source_for_step(
    active: &[(&str, &Nuclide, f64)],
    boundaries: &[f64],
    group_structure: &str,
    mass_g: f64,
    response: Option<&PhotonResponse>,
    material_mass_fractions: &BTreeMap<String, f64>,
    material_response_complete: bool,
    build_up: f64,
    gamma_cutoff_eV: f64,
) -> Result<(PhotonSourceOut, PhotonDiagnostics), String> {
    source_for_step_with(
        active,
        boundaries,
        group_structure,
        mass_g,
        response,
        material_mass_fractions,
        material_response_complete,
        build_up,
        gamma_cutoff_eV,
        &SourceModel::default(),
    )
}

/// `source_for_step` with the opt-in treatments of `model`.
#[allow(clippy::too_many_arguments)]
pub fn source_for_step_with(
    active: &[(&str, &Nuclide, f64)],
    boundaries: &[f64],
    group_structure: &str,
    mass_g: f64,
    response: Option<&PhotonResponse>,
    material_mass_fractions: &BTreeMap<String, f64>,
    material_response_complete: bool,
    build_up: f64,
    gamma_cutoff_eV: f64,
    model: &SourceModel,
) -> Result<(PhotonSourceOut, PhotonDiagnostics), String> {
    if boundaries.len() < 2 || boundaries.windows(2).any(|w| w[1] <= w[0]) {
        return Err("photon group boundaries must be strictly increasing".into());
    }
    let ng = boundaries.len() - 1;
    let mut aggregate_count = vec![0.0; ng];
    let mut aggregate_moment = vec![0.0; ng];
    let mut aggregate_lines: Vec<(f64, f64)> = Vec::new();
    let mut by_nuclide = Vec::new();
    let mut diag = PhotonDiagnostics::default();
    let mut missing_power = 0.0;
    let mut estimated_power = 0.0;
    let mut excluded_xray_power = 0.0;
    let mut estimated_nuclides: Vec<EstimatedNuclideOut> = Vec::new();
    let mut contact_total = 0.0;
    let mut contact_available = response.is_some() && material_response_complete;
    let mut response_included_power = 0.0;
    let mut response_total_power = 0.0;
    let mut total_subthreshold = 0.0;
    let response_e_lo = match response {
        Some(r) if material_response_complete => response_lowest_energy(r, material_mass_fractions),
        _ => 0.0,
    };

    if response.is_some() && !material_response_complete {
        diag.response_missing_elements = material_mass_fractions
            .keys()
            .filter(|e| !response.unwrap().element_mass_attenuation.contains_key(*e))
            .cloned()
            .collect();
        contact_available = false;
    }

    for &(name, nu, activity) in active {
        if activity <= 0.0 || nu.lambda() <= 0.0 {
            continue;
        }
        let expected_power = activity * nu.e_em().max(0.0) * EV;
        let Some(sh) = shape(nu, boundaries, model.exclude_xrays)? else {
            let estimate = if model.estimate_missing && expected_power > 0.0 {
                estimate_model(nu)
            } else {
                None
            };
            if let Some(em) = estimate {
                // The estimate joins the step source like an evaluated spectrum; its dose
                // range is reported apart, never inside the evaluated nuclides' totals.
                let est = estimate_shape(nu, &em, boundaries)?;
                diag.group_underflow_photons_s_g += activity * est.under_count;
                diag.group_overflow_photons_s_g += activity * est.over_count;
                diag.group_underflow_power_W_g += activity * est.under_energy * EV;
                diag.group_overflow_power_W_g += activity * est.over_energy * EV;
                let mut est_groups = Vec::with_capacity(ng);
                for g in 0..ng {
                    let rate = activity * est.group_count[g];
                    let moment_rate = activity * est.group_moment[g];
                    aggregate_count[g] += rate;
                    aggregate_moment[g] += moment_rate;
                    est_groups.push(group_out(
                        boundaries[g],
                        boundaries[g + 1],
                        rate,
                        moment_rate,
                        mass_g,
                    ));
                }
                estimated_power += expected_power;
                diag.nuclides_with_estimated_photon_spectrum
                    .push(EstimatedSpectrumDiagnostic {
                        nuclide: name.into(),
                        activity_Bq_g: activity,
                        estimated_power_W_g: expected_power,
                        decay_mode: em.mode.label().into(),
                        e_max_manual_eV: em.e_max_manual_eV,
                        e_max_eV: em.e_max_eV,
                        q_cap_eV: em.q_cap_eV,
                    });
                estimated_nuclides.push(EstimatedNuclideOut {
                    nuclide: name.into(),
                    activity_Bq_g: activity,
                    mean_em_energy_eV_per_decay: nu.e_em(),
                    decay_mode: em.mode.label().into(),
                    e_max_manual_eV: em.e_max_manual_eV,
                    e_max_eV: em.e_max_eV,
                    q_cap_eV: em.q_cap_eV,
                    e_cap_eV: em.q_cap_eV.unwrap_or_else(|| *boundaries.last().unwrap()),
                    photons_per_decay: est.source_count,
                    photons_s_g: activity * est.source_count,
                    power_W_g: expected_power,
                    ungrouped_power_W_g: activity * (est.under_energy + est.over_energy) * EV,
                    groups: est_groups,
                    contact_gamma_air_dose_proxy_Gy_h: None,
                    point_source_gamma_air_dose_Sv_h: None,
                });
            } else if expected_power > 0.0 {
                missing_power += expected_power;
                diag.nuclides_with_em_energy_but_no_photon_spectrum.push(
                    MissingSpectrumDiagnostic {
                        nuclide: name.into(),
                        activity_Bq_g: activity,
                        unrepresented_power_W_g: expected_power,
                    },
                );
            }
            continue;
        };
        let raw_rel = if nu.e_em() > 0.0 {
            (sh.raw_energy - nu.e_em()).abs() / nu.e_em()
        } else {
            0.0
        };
        if (sh.scale - 1.0).abs() > 1e-12 {
            diag.energy_normalized_spectra
                .push(NormalizationDiagnostic {
                    nuclide: name.into(),
                    raw_energy_eV_per_decay: sh.raw_energy,
                    mean_em_energy_eV_per_decay: nu.e_em(),
                    relative_raw_closure: raw_rel,
                    source_scale: sh.scale,
                });
        }
        diag.group_underflow_photons_s_g += activity * sh.under_count;
        diag.group_overflow_photons_s_g += activity * sh.over_count;
        diag.group_underflow_power_W_g += activity * sh.under_energy * EV;
        diag.group_overflow_power_W_g += activity * sh.over_energy * EV;

        let mut n_groups = Vec::with_capacity(ng);
        for g in 0..ng {
            let rate = activity * sh.group_count[g];
            let moment_rate = activity * sh.group_moment[g];
            aggregate_count[g] += rate;
            aggregate_moment[g] += moment_rate;
            n_groups.push(PhotonGroupOut {
                low_eV: boundaries[g],
                high_eV: boundaries[g + 1],
                centroid_eV: if rate > 0.0 { moment_rate / rate } else { 0.0 },
                photons_s_g: rate,
                photons_s: rate * mass_g,
                power_W_g: moment_rate * EV,
                power_W: moment_rate * EV * mass_g,
            });
        }
        let mut n_lines = Vec::with_capacity(sh.lines.len());
        for line in &sh.lines {
            let rate = activity * line.source;
            aggregate_lines.push((line.energy, rate));
            n_lines.push(NuclideLineOut {
                energy_eV: line.energy,
                evaluated_yield_per_decay: line.evaluated,
                source_yield_per_decay: line.source,
                photons_s_g: rate,
            });
        }

        let gc = match response {
            Some(r) => gamma_constant(&sh.group_moment, &sh.group_count, r, gamma_cutoff_eV).0,
            None => 0.0,
        };
        let mut contact_nuclide = 0.0;
        let mut contact_ok = contact_available;
        let mut nuclide_subthreshold = 0.0;
        let mut nuclide_response_power = 0.0;
        if let Some(r) = response {
            response_total_power += activity * sh.source_energy;
            nuclide_response_power = activity * sh.source_energy;
            if sh.under_energy > 0.0 || sh.over_energy > 0.0 {
                diag.response_excluded_power_W_g +=
                    activity * (sh.under_energy + sh.over_energy) * EV;
                contact_ok = false;
            }
            for g in 0..ng {
                let moment_rate = activity * sh.group_moment[g];
                if moment_rate <= 0.0 {
                    continue;
                }
                let e = sh.group_moment[g] / sh.group_count[g];
                if e < response_e_lo {
                    nuclide_subthreshold += moment_rate;
                    diag.response_subthreshold_power_W_g += moment_rate * EV;
                    continue;
                }
                match contact_term(r, material_mass_fractions, build_up, e, moment_rate) {
                    Some(term) => {
                        contact_nuclide += term;
                        response_included_power += moment_rate;
                    }
                    None => {
                        diag.response_excluded_power_W_g += moment_rate * EV;
                        contact_ok = false;
                    }
                }
            }
        }
        total_subthreshold += nuclide_subthreshold;
        if contact_ok {
            contact_total += contact_nuclide;
        }
        // A nuclide's own share above the tolerance withholds its proxy, not its covered
        // contribution to the total (which is governed by the total share).
        let nuclide_share_ok =
            nuclide_subthreshold <= SUBTHRESHOLD_POWER_TOLERANCE * nuclide_response_power;
        by_nuclide.push(NuclidePhotonOut {
            nuclide: name.into(),
            activity_Bq_g: activity,
            mean_em_energy_eV_per_decay: nu.e_em(),
            raw_spectrum_energy_eV_per_decay: sh.raw_energy,
            energy_normalization: sh.scale,
            raw_photons_per_decay: sh.raw_count,
            source_photons_per_decay: sh.source_count,
            source_power_W_g: activity * sh.source_energy * EV,
            gamma_constant_Gy_m2_Bq_s: response.map(|_| gc),
            gamma_constant_mGy_m2_GBq_h: response.map(|_| gc * 3.6e15),
            contact_gamma_air_dose_proxy_Gy_h: if contact_ok && nuclide_share_ok {
                Some(contact_nuclide)
            } else {
                None
            },
            point_source_gamma_air_dose_Sv_h: None,
            excluded_xray_power_W_g: model
                .exclude_xrays
                .then_some(activity * sh.excluded_xray_energy * EV),
            lines: n_lines,
            groups: n_groups,
        });
        excluded_xray_power += activity * sh.excluded_xray_energy * EV;
    }

    aggregate_lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged_lines: Vec<PhotonLineOut> = Vec::new();
    for (energy, rate) in aggregate_lines {
        if let Some(last) = merged_lines
            .last_mut()
            .filter(|x| x.energy_eV.to_bits() == energy.to_bits())
        {
            last.photons_s_g += rate;
            last.photons_s += rate * mass_g;
        } else {
            merged_lines.push(PhotonLineOut {
                energy_eV: energy,
                photons_s_g: rate,
                photons_s: rate * mass_g,
            });
        }
    }
    let groups: Vec<_> = (0..ng)
        .map(|g| PhotonGroupOut {
            low_eV: boundaries[g],
            high_eV: boundaries[g + 1],
            centroid_eV: if aggregate_count[g] > 0.0 {
                aggregate_moment[g] / aggregate_count[g]
            } else {
                0.0
            },
            photons_s_g: aggregate_count[g],
            photons_s: aggregate_count[g] * mass_g,
            power_W_g: aggregate_moment[g] * EV,
            power_W: aggregate_moment[g] * EV * mass_g,
        })
        .collect();
    let grouped_count: f64 = aggregate_count.iter().sum();
    let total_count =
        grouped_count + diag.group_underflow_photons_s_g + diag.group_overflow_photons_s_g;
    let grouped_energy: f64 = aggregate_moment.iter().sum();
    let ungrouped_power = diag.group_underflow_power_W_g + diag.group_overflow_power_W_g;
    let source_power = grouped_energy * EV + ungrouped_power;
    // `source_power` already includes the under/overflow power once.
    let represented = source_power.max(0.0);
    let denom = represented + missing_power;
    let coverage = if response_total_power > 0.0 {
        Some(response_included_power / response_total_power)
    } else {
        response.map(|_| 1.0)
    };
    let contact_proxy = if contact_available
        && diag.response_excluded_power_W_g == 0.0
        && total_subthreshold <= SUBTHRESHOLD_POWER_TOLERANCE * response_total_power
    {
        Some(contact_total)
    } else {
        None
    };
    let estimated_spectra = model.estimate_missing.then(|| {
        // Contact proxy per unit power at one energy (Gy/h per W/g), the proxy's own formula.
        let contact_rho = |e: f64| -> Option<f64> {
            let r = response.filter(|_| material_response_complete)?;
            let mu_air = curve_value(&r.air_mass_energy_absorption, e)?;
            let mu_mat = material_mu(r, material_mass_fractions, e)?;
            Some((build_up / 2.0) * (mu_air / mu_mat) * 1000.0 * 3600.0)
        };
        let contact_extrema_fn = |a: f64, b: f64| -> Option<(f64, f64)> {
            let r = response.filter(|_| material_response_complete)?;
            contact_extrema(r, material_mass_fractions, build_up, a, b)
        };
        let dose_model = DoseModel {
            value: &contact_rho,
            extrema: &contact_extrema_fn,
        };
        let mut ranges = Vec::with_capacity(estimated_nuclides.len());
        let mut subthreshold = total_subthreshold * EV;
        let mut total_power = response_total_power * EV;
        for n in &estimated_nuclides {
            let (range, sub) = nuclide_dose_range(n, response_e_lo, &dose_model);
            ranges.push(range);
            subthreshold += sub;
            total_power += n.power_W_g;
        }
        let contact = combine_dose_bounds(contact_proxy, &mut ranges, subthreshold, total_power);
        for (n, range) in estimated_nuclides.iter_mut().zip(ranges) {
            n.contact_gamma_air_dose_proxy_Gy_h = range;
        }
        EstimatedSpectraOut {
            model: ESTIMATE_MODEL_DESCRIPTION.into(),
            exponent_a: ESTIMATE_EXPONENT,
            contact_gamma_air_dose_proxy_Gy_h: contact,
            point_source_gamma_air_dose_Sv_h: None,
            by_nuclide: std::mem::take(&mut estimated_nuclides),
        }
    });
    if model.estimate_missing {
        diag.estimated_gamma_power_W_g = estimated_power;
    }
    diag.excluded_xray_power_W_g = excluded_xray_power;
    Ok((
        PhotonSourceOut {
            group_structure: group_structure.into(),
            boundaries_eV: boundaries.to_vec(),
            lines: merged_lines,
            groups,
            by_nuclide,
            grouped_photons_s_g: grouped_count,
            grouped_photons_s: grouped_count * mass_g,
            total_photons_s_g: total_count,
            total_photons_s: total_count * mass_g,
            source_power_W_g: source_power,
            source_power_W: source_power * mass_g,
            ungrouped_power_W_g: ungrouped_power,
            unrepresented_gamma_power_W_g: missing_power,
            represented_gamma_power_fraction: if denom > 0.0 {
                represented / denom
            } else {
                1.0
            },
            contact_gamma_air_dose_proxy_Gy_h: contact_proxy,
            dose_response_power_coverage: coverage,
            dose_response_subthreshold_power_W_g: diag.response_subthreshold_power_W_g,
            point_source_dose: None,
            bremsstrahlung: None,
            estimated_gamma_power_W_g: model.estimate_missing.then_some(estimated_power),
            excluded_xray_power_W_g: model.exclude_xrays.then_some(excluded_xray_power),
            estimated_spectra,
        },
        diag,
    ))
}
