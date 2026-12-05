//! Thick-target bremsstrahlung photons from beta-minus electrons.

use actinv_data::decay::Nuclide;
use std::collections::BTreeMap;

use crate::run::EV;
use crate::spec::BremsstrahlungOptions;

use super::*;

/// `a` of FISPACT-II manual Eq. (65), the bremsstrahlung yield constant, 2.76e-6 per keV.
const BREMSSTRAHLUNG_A_PER_KEV: f64 = 2.76e-6;

/// Photons per electron emitted into `[lo, hi]` keV by a mono-energetic electron of `e0` keV in
/// a matrix of mean atomic number `z`: manual Eq. (66). `lo` must be positive.
pub(super) fn bremsstrahlung_photons_per_electron(
    z: f64,
    e0_keV: f64,
    lo_keV: f64,
    hi_keV: f64,
) -> f64 {
    if e0_keV <= lo_keV {
        0.0
    } else if e0_keV >= hi_keV {
        BREMSSTRAHLUNG_A_PER_KEV * z * (e0_keV * (hi_keV / lo_keV).ln() - (hi_keV - lo_keV))
    } else {
        BREMSSTRAHLUNG_A_PER_KEV * z * (e0_keV * (e0_keV / lo_keV).ln() - (e0_keV - lo_keV))
    }
}

/// Exact energy (keV per electron) the Eq. (65) spectrum puts below `hi` keV, i.e. in a group
/// whose lower edge is 0, where Eq. (66)'s photon number diverges.
pub(super) fn bremsstrahlung_energy_below_keV(z: f64, e0_keV: f64, hi_keV: f64) -> f64 {
    let top = e0_keV.min(hi_keV);
    BREMSSTRAHLUNG_A_PER_KEV * z * (e0_keV * top - 0.5 * top * top)
}

/// Whether a decay mode's RTYP carries a beta-minus electron: the digit 1 in its decimal
/// spelling (1.0 beta-minus; 1.5 beta-minus then neutron). RTYP 10 (unknown origin) does not.
fn rtyp_has_beta_minus(rtyp: f64) -> bool {
    let spelled = format!("{rtyp}");
    let integer_part = spelled.split('.').next().unwrap_or("");
    integer_part != "10" && spelled.contains('1')
}

/// Beta-minus electrons per decay of the parent: the summed branching ratio of the decay modes
/// whose RTYP carries one. Zero when the record has no such mode.
fn beta_minus_electrons_per_decay(nu: &Nuclide) -> f64 {
    nu.modes
        .iter()
        .filter(|m| rtyp_has_beta_minus(m.rtyp) && m.br.is_finite() && m.br > 0.0)
        .map(|m| m.br)
        .sum()
}

/// The decay record's STYP=1 spectrum average energy (eV): the beta-minus energy per decay of
/// the parent (ENDF list item ER), already weighted by the branching ratio. Divide by
/// `beta_minus_electrons_per_decay` for the mean energy of one electron. `None` when the record
/// carries no such spectrum; the electron/light-particle mean energy is not substituted because
/// it also counts conversion and Auger electrons.
pub(super) fn mean_beta_energy_eV(nu: &Nuclide) -> Option<f64> {
    let total: f64 = nu
        .spectra
        .iter()
        .filter(|s| s.styp.round() as i32 == 1)
        .map(|s| s.average_energy)
        .sum();
    (total.is_finite() && total > 0.0).then_some(total)
}

/// Mean atomic number of the material, FISPACT-II manual Eq. (68): `Z = sum_j Z_j f_j`
/// with `f_j` the atom fraction of element j. `atoms_per_g` is the composition-resolved
/// material inventory keyed by `(ZA, LISO)`; `unresolved_elements` are material elements
/// without natural-isotope data, which make the mean unavailable rather than approximate.
pub fn material_z_eff(
    atoms_per_g: &BTreeMap<(i32, i32), f64>,
    unresolved_elements: &[String],
) -> Result<f64, String> {
    if !unresolved_elements.is_empty() {
        return Err(format!(
            "material elements without natural-isotope data: {}",
            unresolved_elements.join(", ")
        ));
    }
    let total: f64 = atoms_per_g.values().sum();
    if !(total.is_finite() && total > 0.0) {
        return Err("material has no atoms".into());
    }
    let z_sum: f64 = atoms_per_g
        .iter()
        .map(|(&(za, _), atoms)| f64::from(za / 1000) * atoms)
        .sum();
    Ok(z_sum / total)
}

pub(super) fn group_out(
    lo: f64,
    hi: f64,
    rate: f64,
    moment_rate: f64,
    mass_g: f64,
) -> PhotonGroupOut {
    PhotonGroupOut {
        low_eV: lo,
        high_eV: hi,
        centroid_eV: if rate > 0.0 { moment_rate / rate } else { 0.0 },
        photons_s_g: rate,
        photons_s: rate * mass_g,
        power_W_g: moment_rate * EV,
        power_W: moment_rate * EV * mass_g,
    }
}

/// Contact (semi-infinite slab) dose of bremsstrahlung `groups` in Gy/h, by the same
/// `B/2 * mu_a/mu_m` formula and sub-threshold rule as the decay-photon proxy.
fn contact_dose_from_groups(
    groups: &[PhotonGroupOut],
    response: Option<&PhotonResponse>,
    material_mass_fractions: &BTreeMap<String, f64>,
    material_response_complete: bool,
    build_up: f64,
) -> Option<f64> {
    let r = response.filter(|_| material_response_complete)?;
    let e_lo = response_lowest_energy(r, material_mass_fractions);
    let total: f64 = groups.iter().map(|g| g.power_W_g).sum();
    let (mut dose, mut subthreshold) = (0.0, 0.0);
    for g in groups {
        if g.power_W_g <= 0.0 {
            continue;
        }
        if g.centroid_eV < e_lo {
            subthreshold += g.power_W_g;
            continue;
        }
        let mu_air = curve_value(&r.air_mass_energy_absorption, g.centroid_eV)?;
        let mu_mat = material_mu(r, material_mass_fractions, g.centroid_eV)?;
        dose += (build_up / 2.0) * (mu_air / mu_mat) * g.power_W_g * 1000.0 * 3600.0;
    }
    (subthreshold <= SUBTHRESHOLD_POWER_TOLERANCE * total).then_some(dose)
}

/// Add the FISPACT-II `BREMSSTRAHLUNG` correction (manual appendix C.7.4) to a built step source
/// as the separate `bremsstrahlung` component. Each requested nuclide with positive activity
/// emits `f` beta-minus electrons per decay (the summed branching ratio of its beta-minus
/// modes), each at the mean beta energy `E0 = ER / f` where ER is the decay record's STYP=1
/// average energy per decay of the parent; Eqs. (66)-(67) give the photons and mean-energy
/// intensity in every group of the source's structure for the material's `z_eff`. A nuclide
/// lacking ER or `f`, or every nuclide when `z_eff` is unavailable, is listed in
/// `missing_inputs` and contributes nothing. The decay-photon fields of `source` are untouched.
#[allow(clippy::too_many_arguments)]
pub fn add_bremsstrahlung(
    source: &mut PhotonSourceOut,
    active: &[(&str, &Nuclide, f64)],
    options: &BremsstrahlungOptions,
    z_eff: &Result<f64, String>,
    mass_g: f64,
    response: Option<&PhotonResponse>,
    material_mass_fractions: &BTreeMap<String, f64>,
    material_response_complete: bool,
    build_up: f64,
) {
    let boundaries = source.boundaries_eV.clone();
    let ng = boundaries.len().saturating_sub(1);
    let mut aggregate_count = vec![0.0; ng];
    let mut aggregate_moment = vec![0.0; ng];
    let mut zero_edge_power = 0.0;
    let mut analytic_power = 0.0;
    let mut by_nuclide = Vec::new();
    let mut missing_inputs = Vec::new();
    for &(name, nu, activity) in active {
        if activity <= 0.0 || nu.lambda() <= 0.0 || !options.nuclides.iter().any(|n| n == name) {
            continue;
        }
        let per_decay_eV = mean_beta_energy_eV(nu);
        let electrons = beta_minus_electrons_per_decay(nu);
        let mut reasons = Vec::new();
        if per_decay_eV.is_none() {
            reasons.push(
                "mean beta-minus energy (the decay record has no STYP=1 spectrum average energy)"
                    .to_string(),
            );
        }
        if electrons <= 0.0 {
            reasons.push(
                "beta-minus electrons per decay (the decay record has no beta-minus decay mode)"
                    .to_string(),
            );
        }
        if let Err(reason) = z_eff {
            reasons.push(format!("material Z_eff: {reason}"));
        }
        let (Some(per_decay_eV), true, Ok(z)) = (per_decay_eV, electrons > 0.0, z_eff) else {
            missing_inputs.push(BremsstrahlungMissingInput {
                nuclide: name.into(),
                missing: reasons.join("; "),
            });
            continue;
        };
        // ER is the beta-minus energy per decay of the parent, already multiplied by the
        // branching ratio: f electrons per decay of E0 = ER / f each.
        let e0_eV = per_decay_eV / electrons;
        let e0_keV = e0_eV / 1000.0;
        // The Eq. (65) total, a Z E0^2 / 2 per electron, that the groups should add up to.
        let analytic_keV = bremsstrahlung_energy_below_keV(*z, e0_keV, e0_keV);
        analytic_power += activity * electrons * analytic_keV * 1000.0 * EV;
        let mut groups = Vec::with_capacity(ng);
        let (mut photons, mut moment_total) = (0.0, 0.0);
        for g in 0..ng {
            let (lo, hi) = (boundaries[g], boundaries[g + 1]);
            if lo <= 0.0 {
                zero_edge_power += activity
                    * electrons
                    * bremsstrahlung_energy_below_keV(*z, e0_keV, hi / 1000.0)
                    * 1000.0
                    * EV;
                groups.push(group_out(lo, hi, 0.0, 0.0, mass_g));
                continue;
            }
            let per_electron =
                bremsstrahlung_photons_per_electron(*z, e0_keV, lo / 1000.0, hi / 1000.0);
            let rate = activity * electrons * per_electron;
            // Eq. (67): the group's energy is its photon number times the bin midpoint.
            let moment_rate = rate * 0.5 * (lo + hi);
            aggregate_count[g] += rate;
            aggregate_moment[g] += moment_rate;
            photons += rate;
            moment_total += moment_rate;
            groups.push(group_out(lo, hi, rate, moment_rate, mass_g));
        }
        let contact = contact_dose_from_groups(
            &groups,
            response,
            material_mass_fractions,
            material_response_complete,
            build_up,
        );
        by_nuclide.push(BremsstrahlungNuclideOut {
            nuclide: name.into(),
            activity_Bq_g: activity,
            electrons_per_decay: electrons,
            mean_beta_energy_eV: e0_eV,
            photons_s_g: photons,
            power_W_g: moment_total * EV,
            contact_gamma_air_dose_proxy_Gy_h: contact,
            point_source_gamma_air_dose_Sv_h: None,
            groups,
        });
    }
    let requested_nuclides_without_activity: Vec<String> = options
        .nuclides
        .iter()
        .filter(|n| {
            !active.iter().any(|&(name, nu, activity)| {
                name == n.as_str() && activity > 0.0 && nu.lambda() > 0.0
            })
        })
        .cloned()
        .collect();
    let groups: Vec<_> = (0..ng)
        .map(|g| {
            group_out(
                boundaries[g],
                boundaries[g + 1],
                aggregate_count[g],
                aggregate_moment[g],
                mass_g,
            )
        })
        .collect();
    let photons: f64 = aggregate_count.iter().sum();
    let power: f64 = aggregate_moment.iter().sum::<f64>() * EV;
    let contact = contact_dose_from_groups(
        &groups,
        response,
        material_mass_fractions,
        material_response_complete,
        build_up,
    );
    source.bremsstrahlung = Some(BremsstrahlungOut {
        model: "fispact-ii-c74-jarvis-mean-beta-energy".into(),
        z_eff: z_eff.as_ref().ok().copied(),
        z_eff_unavailable_reason: z_eff.as_ref().err().cloned(),
        groups,
        by_nuclide,
        photons_s_g: photons,
        photons_s: photons * mass_g,
        power_W_g: power,
        power_W: power * mass_g,
        zero_lower_edge_group_power_W_g: zero_edge_power,
        zero_lower_edge_energy_fraction: (analytic_power > 0.0)
            .then(|| zero_edge_power / analytic_power),
        energy_closure: (analytic_power > 0.0).then(|| (power + zero_edge_power) / analytic_power),
        contact_gamma_air_dose_proxy_Gy_h: contact,
        point_source_gamma_air_dose_Sv_h: None,
        inputs_complete: missing_inputs.is_empty(),
        missing_inputs,
        requested_nuclides_without_activity,
    });
}
