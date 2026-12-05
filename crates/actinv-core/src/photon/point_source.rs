//! Point-source dose at a stated distance, with estimated-spectrum bounds.

use crate::run::EV;
use crate::spec::{PointSourceOptions, POINT_SOURCE_MIN_DISTANCE_M};

use super::*;

/// The point-source dose of one set of groups, with the power it could not evaluate.
pub(super) struct PointDoseTerms {
    pub(super) dose_Sv_h: Option<f64>,
    pub(super) subthreshold_W: f64,
    pub(super) excluded_W: f64,
}

/// FISPACT-II manual Eq. (63) over `groups`, each taken at its centroid energy:
/// `D = C sum_i mu_a(E_i) exp(-mu(E_i) r) m_s S(E_i) / (4 pi r^2)`. There is no build-up factor.
/// `reference_power_W_g` is everything the groups' owner emits per gram, including power
/// outside the group structure, which can never reach the sum and withholds the dose.
pub(super) fn point_source_dose(
    groups: &[PhotonGroupOut],
    reference_power_W_g: f64,
    mass_g: f64,
    response: &PhotonResponse,
    options: &PointSourceOptions,
) -> Result<PointDoseTerms, String> {
    let attenuation = if options.air_attenuation {
        Some(response.air_mass_attenuation.as_ref().ok_or(
            "photon.point_source.air_attenuation needs an air_mass_attenuation curve in the \
             photon response (build it with scripts/build_photon_response.py --air-attenuation) \
             or air_attenuation: false",
        )?)
    } else {
        None
    };
    let mut e_lo = response.air_mass_energy_absorption.energy_eV[0];
    if let Some(curve) = attenuation {
        e_lo = e_lo.max(curve.energy_eV[0]);
    }
    let r = options.distance_m;
    let (mut dose, mut subthreshold, mut excluded) = (0.0, 0.0, 0.0);
    let mut grouped_power_W_g = 0.0;
    for g in groups {
        grouped_power_W_g += g.power_W_g;
        let power_W = g.power_W_g * mass_g;
        if power_W <= 0.0 {
            continue;
        }
        let e = g.centroid_eV;
        if e < e_lo {
            subthreshold += power_W;
            continue;
        }
        let Some(mu_en) = curve_value(&response.air_mass_energy_absorption, e) else {
            excluded += power_W;
            continue;
        };
        let transmission = match attenuation {
            None => 1.0,
            Some(curve) => match curve_value(curve, e) {
                // mu/rho [cm2/g] * rho [g/cm3] = mu [1/cm]; 100 cm per m.
                Some(mu_rho) => (-mu_rho * options.air_density_g_cm3 * 100.0 * r).exp(),
                None => {
                    excluded += power_W;
                    continue;
                }
            },
        };
        // mu_en: cm2/g -> 0.1 m2/kg; power in W = J/s, so the sum is Gy/s; x 3600 for Gy/h.
        dose +=
            mu_en * 0.1 * transmission * power_W / (4.0 * std::f64::consts::PI * r * r) * 3600.0;
    }
    let ungrouped_W_g = (reference_power_W_g - grouped_power_W_g).max(0.0);
    if ungrouped_W_g > 1e-9 * reference_power_W_g {
        excluded += ungrouped_W_g * mass_g;
    }
    let total_W = reference_power_W_g * mass_g;
    let complete = excluded == 0.0
        && subthreshold <= SUBTHRESHOLD_POWER_TOLERANCE * total_W
        && dose.is_finite();
    Ok(PointDoseTerms {
        dose_Sv_h: complete.then_some(dose),
        subthreshold_W: subthreshold,
        excluded_W: excluded,
    })
}

/// With `photon.missing_spectra: "estimate"`, the point-source dose range of each estimated
/// nuclide and of the step: the dose from evaluated spectra alone (rebuilt from the evaluated
/// nuclides' groups), the estimate and the bounds. The dose model is `point_source_dose`'s:
/// group energies at their centroids, response and air transmission by log-log interpolation.
/// Returns the step's estimate (the evaluated nuclides' dose plus each estimated nuclide's own
/// sum over its groups) and, when it is `None`, the reason; `None` without an estimate request.
/// That estimate is the step's point-source dose in estimate mode.
fn add_estimated_point_source_bounds(
    source: &mut PhotonSourceOut,
    response: &PhotonResponse,
    options: &PointSourceOptions,
    mass_g: f64,
) -> Option<(Option<f64>, Option<String>)> {
    if source.estimated_spectra.is_none() || source.boundaries_eV.len() < 2 {
        return None;
    }
    let attenuation = if options.air_attenuation {
        response.air_mass_attenuation.as_ref()
    } else {
        None
    };
    let mut e_lo = response.air_mass_energy_absorption.energy_eV[0];
    if let Some(curve) = attenuation {
        e_lo = e_lo.max(curve.energy_eV[0]);
    }
    let r = options.distance_m;
    // Dose (Sv/h) of the step's mass per unit power (W/g) placed at one energy.
    let rho = |e: f64| -> Option<f64> {
        let mu_en = curve_value(&response.air_mass_energy_absorption, e)?;
        let transmission = match attenuation {
            None => 1.0,
            Some(curve) => (-curve_value(curve, e)? * options.air_density_g_cm3 * 100.0 * r).exp(),
        };
        Some(mu_en * 0.1 * transmission / (4.0 * std::f64::consts::PI * r * r) * 3600.0 * mass_g)
    };
    let extrema = |a: f64, b: f64| point_extrema(response, attenuation, options, mass_g, a, b);
    let dose_model = DoseModel {
        value: &rho,
        extrema: &extrema,
    };
    let ng = source.boundaries_eV.len() - 1;
    let mut rate = vec![0.0; ng];
    let mut moment = vec![0.0; ng];
    let mut reference_W_g = 0.0;
    for n in &source.by_nuclide {
        reference_W_g += n.source_power_W_g;
        for (g, group) in n.groups.iter().enumerate() {
            rate[g] += group.photons_s_g;
            moment[g] += group.power_W_g / EV;
        }
    }
    let evaluated_groups: Vec<_> = (0..ng)
        .map(|g| {
            group_out(
                source.boundaries_eV[g],
                source.boundaries_eV[g + 1],
                rate[g],
                moment[g],
                mass_g,
            )
        })
        .collect();
    let evaluated =
        point_source_dose(&evaluated_groups, reference_W_g, mass_g, response, options).ok();
    let represented = evaluated.as_ref().and_then(|t| t.dose_Sv_h);
    let mut subthreshold_W = evaluated.as_ref().map_or(0.0, |t| t.subthreshold_W);
    let mut total_W = reference_W_g * mass_g;
    let estimated = source.estimated_spectra.as_mut()?;
    let mut ranges = Vec::with_capacity(estimated.by_nuclide.len());
    for n in &estimated.by_nuclide {
        let (range, sub_W_g) = nuclide_dose_range(n, e_lo, &dose_model);
        ranges.push(range);
        subthreshold_W += sub_W_g * mass_g;
        total_W += n.power_W_g * mass_g;
    }
    let bounds = combine_dose_bounds(represented, &mut ranges, subthreshold_W, total_W);
    let outcome = (bounds.estimate, bounds.unavailable_reason.clone());
    estimated.point_source_gamma_air_dose_Sv_h = Some(bounds);
    for (n, range) in estimated.by_nuclide.iter_mut().zip(ranges) {
        n.point_source_gamma_air_dose_Sv_h = range;
    }
    Some(outcome)
}

/// Add the FISPACT-II `DOSE 2` point-source dose to a built step source. `mass_g` is the
/// material mass the source rates were scaled by (`material.mass_g`, 1 g by default). When
/// `bremsstrahlung` has been added to `source` first, its point-source dose is filled too.
/// A distance below `POINT_SOURCE_MIN_DISTANCE_M` or a non-finite or non-positive distance,
/// mass or (with air attenuation) air density gives no dose and says why. The dose is also
/// withheld while decay-record gamma power has no photon spectrum to place it in the groups.
pub fn add_point_source_dose(
    source: &mut PhotonSourceOut,
    response: Option<&PhotonResponse>,
    options: &PointSourceOptions,
    mass_g: f64,
) {
    let mut out = PointSourceDoseOut {
        distance_m: options.distance_m,
        mass_g,
        air_attenuation: options.air_attenuation,
        air_density_g_cm3: options.air_attenuation.then_some(options.air_density_g_cm3),
        gamma_air_dose_Sv_h: None,
        gamma_air_dose_Sv_h_per_g: None,
        subthreshold_power_W: 0.0,
        excluded_power_W: 0.0,
        unavailable_reason: None,
    };
    let unusable =
        if !(options.distance_m.is_finite() && options.distance_m >= POINT_SOURCE_MIN_DISTANCE_M) {
            Some(format!(
                "photon.point_source distance {} m must be finite and at least \
             {POINT_SOURCE_MIN_DISTANCE_M} m",
                options.distance_m
            ))
        } else if !(mass_g.is_finite() && mass_g > 0.0) {
            Some(format!(
                "the source mass {mass_g} g must be finite and positive"
            ))
        } else if options.air_attenuation
            && !(options.air_density_g_cm3.is_finite() && options.air_density_g_cm3 > 0.0)
        {
            Some(format!(
                "the air density {} g/cm3 must be finite and positive",
                options.air_density_g_cm3
            ))
        } else {
            None
        };
    if let Some(reason) = unusable {
        out.unavailable_reason = Some(reason);
        for n in &mut source.by_nuclide {
            n.point_source_gamma_air_dose_Sv_h = None;
        }
        if let Some(b) = source.bremsstrahlung.as_mut() {
            b.point_source_gamma_air_dose_Sv_h = None;
            for n in &mut b.by_nuclide {
                n.point_source_gamma_air_dose_Sv_h = None;
            }
        }
        source.point_source_dose = Some(out);
        return;
    }
    match response {
        None => out.unavailable_reason = Some("no photon.response was supplied".into()),
        Some(r) => {
            match point_source_dose(&source.groups, source.source_power_W_g, mass_g, r, options) {
                Err(reason) => out.unavailable_reason = Some(reason),
                Ok(terms) => {
                    // Gamma power the decay record carries but no spectrum places in a group
                    // never reaches the sum, exactly like power outside the response.
                    let unrepresented_W = source.unrepresented_gamma_power_W_g * mass_g;
                    out.subthreshold_power_W = terms.subthreshold_W;
                    out.excluded_power_W = terms.excluded_W + unrepresented_W;
                    let dose = terms.dose_Sv_h.filter(|_| unrepresented_W <= 0.0);
                    out.gamma_air_dose_Sv_h = dose;
                    out.gamma_air_dose_Sv_h_per_g = dose.map(|d| d / mass_g);
                    let mut reasons = Vec::new();
                    if terms.dose_Sv_h.is_none() {
                        reasons.push(
                            "photon power outside the response's energy range or the group \
                             structure exceeds the tolerance",
                        );
                    }
                    if unrepresented_W > 0.0 {
                        reasons.push(
                            "decay-record gamma power without a photon spectrum is not \
                             represented in the groups",
                        );
                    }
                    if !reasons.is_empty() {
                        out.unavailable_reason = Some(reasons.join("; "));
                    }
                    for n in &mut source.by_nuclide {
                        if let Ok(t) =
                            point_source_dose(&n.groups, n.source_power_W_g, mass_g, r, options)
                        {
                            n.point_source_gamma_air_dose_Sv_h = t.dose_Sv_h;
                        }
                    }
                    // In estimate mode the step's dose is the estimate by definition: the
                    // evaluated groups' dose plus each estimated nuclide at its own centroids,
                    // not one dose of the combined groups. Unavailable together with it.
                    if let Some((estimate, reason)) =
                        add_estimated_point_source_bounds(source, r, options, mass_g)
                    {
                        out.gamma_air_dose_Sv_h = estimate;
                        out.gamma_air_dose_Sv_h_per_g = estimate.map(|d| d / mass_g);
                        if estimate.is_some() {
                            out.unavailable_reason = None;
                        } else if out.unavailable_reason.is_none() {
                            out.unavailable_reason = reason;
                        }
                    }
                    if let Some(b) = source.bremsstrahlung.as_mut() {
                        for n in &mut b.by_nuclide {
                            if let Ok(t) =
                                point_source_dose(&n.groups, n.power_W_g, mass_g, r, options)
                            {
                                n.point_source_gamma_air_dose_Sv_h = t.dose_Sv_h;
                            }
                        }
                        if let Ok(t) = point_source_dose(&b.groups, b.power_W_g, mass_g, r, options)
                        {
                            b.point_source_gamma_air_dose_Sv_h = t.dose_Sv_h;
                        }
                    }
                }
            }
        }
    }
    source.point_source_dose = Some(out);
}
