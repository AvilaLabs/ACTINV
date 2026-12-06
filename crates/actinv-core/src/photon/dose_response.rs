//! Photon response curves and the exact dose bounds for nuclides with an estimated spectrum.

use serde::Deserialize;
use std::collections::BTreeMap;

use crate::run::EV;
use crate::spec::PointSourceOptions;

use super::*;

/// A tabulated response over energy: energies in eV and values in cm^2/g.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResponseCurve {
    pub energy_eV: Vec<f64>,
    pub values_cm2_g: Vec<f64>,
}

/// A photon response document: air mass energy absorption, optional air mass attenuation, and
/// element mass attenuation curves.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhotonResponse {
    pub schema: String,
    #[serde(default)]
    pub provenance: serde_json::Value,
    pub air_mass_energy_absorption: ResponseCurve,
    /// Dry-air mass attenuation (mu/rho, cm2/g), NIST table 4. Optional: only the point-source
    /// dose's air transmission uses it, and a response built without it still loads.
    #[serde(default)]
    pub air_mass_attenuation: Option<ResponseCurve>,
    pub element_mass_attenuation: BTreeMap<String, ResponseCurve>,
}

impl PhotonResponse {
    /// Parses a photon response from JSON, checking the schema and each curve, and returns the
    /// reason when it fails.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let r: Self = serde_json::from_str(text).map_err(|e| format!("photon response: {e}"))?;
        if r.schema != "actinv-photon-response-1" {
            return Err(format!("unsupported photon response schema '{}'", r.schema));
        }
        validate_curve("air_mass_energy_absorption", &r.air_mass_energy_absorption)?;
        if let Some(curve) = &r.air_mass_attenuation {
            validate_curve("air_mass_attenuation", curve)?;
        }
        for (element, curve) in &r.element_mass_attenuation {
            validate_curve(&format!("element_mass_attenuation.{element}"), curve)?;
        }
        Ok(r)
    }
}

fn validate_curve(name: &str, c: &ResponseCurve) -> Result<(), String> {
    if c.energy_eV.len() < 2 || c.energy_eV.len() != c.values_cm2_g.len() {
        return Err(format!(
            "{name}: energy/value arrays must have the same length >= 2"
        ));
    }
    if c.energy_eV.iter().any(|x| !x.is_finite() || *x <= 0.0)
        || c.values_cm2_g.iter().any(|x| !x.is_finite() || *x <= 0.0)
        || c.energy_eV.windows(2).any(|w| w[1] < w[0])
    {
        return Err(format!(
            "{name}: energies must be positive and nondecreasing; values must be positive"
        ));
    }
    Ok(())
}

/// Log-log interpolation. Duplicate energies at absorption edges are retained: values below
/// an edge approach its first entry and values above it leave from its last entry.
pub(super) fn curve_value(c: &ResponseCurve, energy: f64) -> Option<f64> {
    if energy < c.energy_eV[0] || energy > *c.energy_eV.last()? {
        return None;
    }
    let upper = c.energy_eV.partition_point(|x| *x <= energy);
    if upper > 0 && c.energy_eV[upper - 1] == energy {
        return Some(c.values_cm2_g[upper - 1]);
    }
    if upper == 0 || upper == c.energy_eV.len() {
        return None;
    }
    let (x0, x1) = (c.energy_eV[upper - 1], c.energy_eV[upper]);
    let (y0, y1) = (c.values_cm2_g[upper - 1], c.values_cm2_g[upper]);
    if x1 == x0 {
        return Some(y1);
    }
    let t = (energy / x0).ln() / (x1 / x0).ln();
    Some((y0.ln() + t * (y1 / y0).ln()).exp())
}

/// The energy intervals a nuclide's photons can occupy for the dose bounds: each group with its
/// lower edge below `e_cap`, clipped to `e_cap`.
pub fn allowed_intervals(boundaries: &[f64], e_cap: f64) -> Vec<[f64; 2]> {
    boundaries
        .windows(2)
        .filter(|w| w[0] < e_cap)
        .map(|w| [w[0], w[1].min(e_cap)])
        .collect()
}

/// Ascending knots of `curves` strictly inside `(a, b)`, with `a` and `b` as the ends.
fn split_points(curves: &[&ResponseCurve], a: f64, b: f64) -> Vec<f64> {
    let mut points = vec![a, b];
    for curve in curves {
        points.extend(curve.energy_eV.iter().copied().filter(|x| *x > a && *x < b));
    }
    points.sort_by(f64::total_cmp);
    points.dedup();
    points
}

/// The log-log power law `y = c E^p` that `curve_value` follows on the sub-interval `[a, b]`,
/// which must lie between two knots of the curve. `None` outside the tabulated range. At an
/// absorption edge (a repeated energy) this is the one-sided law of that sub-interval.
fn power_law_on(curve: &ResponseCurve, a: f64, b: f64) -> Option<(f64, f64)> {
    let mid = 0.5 * (a + b);
    let energies = &curve.energy_eV;
    if mid < energies[0] || mid > *energies.last()? {
        return None;
    }
    let upper = energies.partition_point(|x| *x <= mid);
    if upper == 0 || upper == energies.len() {
        return None;
    }
    let (x0, x1) = (energies[upper - 1], energies[upper]);
    let (y0, y1) = (curve.values_cm2_g[upper - 1], curve.values_cm2_g[upper]);
    let p = (y1 / y0).ln() / (x1 / x0).ln();
    Some((y0 / x0.powf(p), p))
}

/// Smallest and largest value of `f` over `candidates`.
pub(super) fn extent(candidates: &[f64]) -> (f64, f64) {
    candidates
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &v| {
            (lo.min(v), hi.max(v))
        })
}

/// Candidate energies for the extrema of `ln(num) - ln(den)` with `num = c_n E^p_n` and
/// `den = sum_j m_j E^p_j` on `[s, t]`: the ends and, where the slope changes sign, the
/// stationary point. With `w(E)` the `m_j E^p_j`-weighted mean of the `p_j`, the slope in `ln E`
/// is `p_n - w(E)`; `w` rises with `E` (its slope is the weighted variance of the `p_j`), so
/// `ln rho` is concave and has at most one interior maximum, found by bisection.
fn power_ratio_candidates(pn: f64, den: &[(f64, f64)], s: f64, t: f64) -> Vec<f64> {
    let slope = |e: f64| {
        let (mut total, mut weighted) = (0.0, 0.0);
        for &(m, p) in den {
            let term = m * e.powf(p);
            total += term;
            weighted += term * p;
        }
        pn - weighted / total
    };
    let mut candidates = vec![s, t];
    if slope(s) > 0.0 && slope(t) < 0.0 {
        let (mut lo, mut hi) = (s, t);
        for _ in 0..200 {
            let mid = (lo * hi).sqrt();
            if slope(mid) > 0.0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        candidates.push((lo * hi).sqrt());
    }
    candidates
}

/// Exact smallest and largest contact-proxy dose per unit power (Gy/h per W/g) of a photon at
/// any energy in `[a, b]`, `a` at or above the response's lowest energy: `(B/2)(mu_air/mu_mat)`
/// with the same log-log curves as the proxy. The interval is split at every knot of the air
/// and element curves; on each piece `mu_air` is a power law and `mu_mat` a sum of power laws
/// (see `power_ratio_candidates`). `None` when a curve or element is missing or the interval
/// leaves the tabulated range.
pub(super) fn contact_extrema(
    response: &PhotonResponse,
    fractions: &BTreeMap<String, f64>,
    build_up: f64,
    a: f64,
    b: f64,
) -> Option<(f64, f64)> {
    let mut curves = vec![&response.air_mass_energy_absorption];
    for element in fractions.keys() {
        curves.push(response.element_mass_attenuation.get(element)?);
    }
    let constant = (build_up / 2.0) * 1000.0 * 3600.0;
    let mut values = Vec::new();
    let points = split_points(&curves, a, b);
    for w in points.windows(2) {
        let (s, t) = (w[0], w[1]);
        let (c_air, p_air) = power_law_on(curves[0], s, t)?;
        let mut den = Vec::with_capacity(fractions.len());
        for (i, fraction) in fractions.values().enumerate() {
            let (c, p) = power_law_on(curves[i + 1], s, t)?;
            den.push((fraction * c, p));
        }
        for e in power_ratio_candidates(p_air, &den, s, t) {
            let mu_mat: f64 = den.iter().map(|&(m, p)| m * e.powf(p)).sum();
            values.push(constant * c_air * e.powf(p_air) / mu_mat);
        }
    }
    (!values.is_empty() && values.iter().all(|v| v.is_finite())).then(|| extent(&values))
}

/// Candidate values of `f(E) = scale c_q E^q exp(-c E^p)` on `[s, t]`: the ends and the
/// stationary point `E* = (q / (c p))^(1/p)` when it is real and inside. `attenuation` is
/// `Some((c, p))` for the air transmission `exp(-c E^p)`, or `None` without it.
pub(super) fn point_candidates(
    scale: f64,
    c_q: f64,
    q: f64,
    attenuation: Option<(f64, f64)>,
    s: f64,
    t: f64,
) -> Vec<f64> {
    let f = |e: f64| {
        let transmission = match attenuation {
            Some((c, p)) => (-c * e.powf(p)).exp(),
            None => 1.0,
        };
        scale * c_q * e.powf(q) * transmission
    };
    let mut values = vec![f(s), f(t)];
    if let Some((c, p)) = attenuation {
        if p != 0.0 && c > 0.0 {
            let ratio = q / (c * p);
            if ratio > 0.0 {
                let stationary = ratio.powf(1.0 / p);
                if stationary.is_finite() && stationary > s && stationary < t {
                    values.push(f(stationary));
                }
            }
        }
    }
    values
}

/// Exact smallest and largest point-source dose (Sv/h) of the step's mass per unit power
/// (W/g) of a photon at any energy in `[a, b]`, `a` at or above the lowest tabulated energy of
/// the curves involved: `mu_en(E) T(E) / (4 pi r^2)`, with `T` the air transmission
/// `exp(-mu_rho(E) rho_air 100 r)` when `attenuation` is given. The interval is split at every
/// knot of both curves; on each piece `f = A E^q exp(-c E^p)`, whose extrema lie at the ends or
/// at the stationary point of `point_candidates`.
pub(super) fn point_extrema(
    response: &PhotonResponse,
    attenuation: Option<&ResponseCurve>,
    options: &PointSourceOptions,
    mass_g: f64,
    a: f64,
    b: f64,
) -> Option<(f64, f64)> {
    let r = options.distance_m;
    let scale = 0.1 / (4.0 * std::f64::consts::PI * r * r) * 3600.0 * mass_g;
    let mut curves = vec![&response.air_mass_energy_absorption];
    curves.extend(attenuation);
    let mut values = Vec::new();
    for w in split_points(&curves, a, b).windows(2) {
        let (s, t) = (w[0], w[1]);
        let (c_q, q) = power_law_on(curves[0], s, t)?;
        let air = match attenuation {
            Some(curve) => {
                let (c_m, p) = power_law_on(curve, s, t)?;
                Some((c_m * options.air_density_g_cm3 * 100.0 * r, p))
            }
            None => None,
        };
        values.extend(point_candidates(scale, c_q, q, air, s, t));
    }
    (!values.is_empty() && values.iter().all(|v| v.is_finite())).then(|| extent(&values))
}

/// A linear dose model: the value per unit power at one energy, and its exact extrema over an
/// interval at or above the response's lowest energy. Both are `None` outside the response.
pub(super) struct DoseModel<'a> {
    pub(super) value: &'a dyn Fn(f64) -> Option<f64>,
    pub(super) extrema: &'a dyn Fn(f64, f64) -> Option<(f64, f64)>,
}

/// The estimated nuclides' dose per unit power, summed over their groups, and its bounds.
pub(super) struct RangeTerms {
    pub(super) range: Option<DoseRange>,
    /// Power (W/g) in groups whose centroid is below the response's lowest energy.
    pub(super) subthreshold_power_W_g: f64,
}

/// Dose of `groups` and its bounds for any spectrum of the same power below `e_cap`.
///
/// The dose model puts each group's power at the group's centroid energy. Whatever the spectrum
/// inside a group, that centroid lies in the group's interval clipped to `e_cap`
/// (`allowed_intervals`), so the dose per unit power is the model's value at some energy in the
/// union of those intervals. The bounds are the power times the exact extrema of that value
/// over the union, with zero below `e_lo` (the response's lowest energy), where the model
/// gives no dose. They hold for every energy-conserving spectrum, and contain the estimate by
/// construction. The estimate takes each group of the estimated spectrum at its centroid.
pub(super) fn dose_range(
    groups: &[PhotonGroupOut],
    e_cap: f64,
    e_lo: f64,
    model: &DoseModel,
) -> RangeTerms {
    let (mut estimate, mut power, mut subthreshold) = (0.0, 0.0, 0.0);
    let (mut lowest, mut highest) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut available = true;
    for g in groups {
        power += g.power_W_g;
        if g.power_W_g > 0.0 {
            if g.centroid_eV < e_lo {
                subthreshold += g.power_W_g;
            } else {
                match (model.value)(g.centroid_eV) {
                    Some(r) => estimate += g.power_W_g * r,
                    None => available = false,
                }
            }
        }
        if g.low_eV < e_cap {
            let (lo, hi) = (g.low_eV, g.high_eV.min(e_cap));
            if lo < e_lo {
                lowest = lowest.min(0.0);
                highest = highest.max(0.0);
            }
            if hi > e_lo {
                match (model.extrema)(lo.max(e_lo), hi) {
                    Some((mn, mx)) => {
                        lowest = lowest.min(mn);
                        highest = highest.max(mx);
                    }
                    None => available = false,
                }
            }
        }
    }
    let range = (available && lowest.is_finite()).then(|| {
        let (lower, upper) = (power * lowest, power * highest);
        debug_assert!(
            lower <= estimate * (1.0 + 1e-9) + 1e-300 && estimate <= upper * (1.0 + 1e-9) + 1e-300,
            "dose estimate {estimate} outside its bounds [{lower}, {upper}]"
        );
        DoseRange {
            estimate,
            lower,
            upper,
            share_of_step_estimate: None,
        }
    });
    RangeTerms {
        range,
        subthreshold_power_W_g: subthreshold,
    }
}

/// An estimated nuclide's dose range, withheld when power lies outside the group structure or
/// the sub-threshold share exceeds the tolerance, like the dose of an evaluated nuclide.
/// Returns the range and the nuclide's sub-threshold power (W/g).
pub(super) fn nuclide_dose_range(
    n: &EstimatedNuclideOut,
    e_lo: f64,
    model: &DoseModel,
) -> (Option<DoseRange>, f64) {
    let terms = dose_range(&n.groups, n.e_cap_eV, e_lo, model);
    let withheld = n.ungrouped_power_W_g > 1e-9 * n.power_W_g
        || terms.subthreshold_power_W_g > SUBTHRESHOLD_POWER_TOLERANCE * n.power_W_g;
    (
        terms.range.filter(|_| !withheld),
        terms.subthreshold_power_W_g,
    )
}

/// Combine the value from evaluated spectra with the estimated nuclides' ranges. The step's
/// estimate and bounds need every part; `subthreshold` and `total` (same power unit) apply the
/// sub-threshold tolerance to the step as a whole. Fills each nuclide's share of the estimate.
pub(super) fn combine_dose_bounds(
    represented: Option<f64>,
    ranges: &mut [Option<DoseRange>],
    subthreshold: f64,
    total: f64,
) -> DoseBoundsOut {
    let mut out = DoseBoundsOut {
        represented_only: represented,
        ..DoseBoundsOut::default()
    };
    let mut reasons = Vec::new();
    if represented.is_none() {
        reasons.push("the dose from evaluated spectra is unavailable");
    }
    if ranges.iter().any(|r| r.is_none()) {
        reasons.push("an estimated nuclide's dose range is unavailable");
    }
    if subthreshold > SUBTHRESHOLD_POWER_TOLERANCE * total {
        reasons.push("sub-threshold power exceeds the tolerance");
    }
    let Some(rep) = represented.filter(|_| reasons.is_empty()) else {
        out.unavailable_reason = Some(reasons.join("; "));
        return out;
    };
    let (mut est, mut lower, mut upper) = (0.0, 0.0, 0.0);
    for r in ranges.iter().flatten() {
        est += r.estimate;
        lower += r.lower;
        upper += r.upper;
    }
    let estimate = rep + est;
    out.estimate = Some(estimate);
    out.lower = Some(rep + lower);
    out.upper = Some(rep + upper);
    out.estimated_share = (estimate > 0.0).then(|| est / estimate);
    if estimate > 0.0 {
        for r in ranges.iter_mut().flatten() {
            r.share_of_step_estimate = Some(r.estimate / estimate);
        }
    }
    out
}

pub(super) fn material_mu(
    response: &PhotonResponse,
    fractions: &BTreeMap<String, f64>,
    energy: f64,
) -> Option<f64> {
    let mut out = 0.0;
    for (element, fraction) in fractions {
        let curve = response.element_mass_attenuation.get(element)?;
        out += fraction * curve_value(curve, energy)?;
    }
    Some(out).filter(|v| *v > 0.0)
}

pub(super) fn gamma_constant(
    moments_eV: &[f64],
    counts: &[f64],
    response: &PhotonResponse,
    cutoff_eV: f64,
) -> (f64, f64) {
    let mut weighted_eV_cm2_g = 0.0;
    let mut included_energy = 0.0;
    for (&moment, &count) in moments_eV.iter().zip(counts) {
        if count <= 0.0 {
            continue;
        }
        let e = moment / count;
        if e < cutoff_eV {
            continue;
        }
        if let Some(mu) = curve_value(&response.air_mass_energy_absorption, e) {
            weighted_eV_cm2_g += moment * mu;
            included_energy += moment;
        }
    }
    // E[eV] * 1.602e-19 J/eV * (cm2/g -> 0.1 m2/kg) / 4pi.
    (
        weighted_eV_cm2_g * EV * 0.1 / (4.0 * std::f64::consts::PI),
        included_energy,
    )
}

/// Largest sub-threshold power share (of the response's total photon power) for which the
/// contact proxy is still reported. Below the response's lowest energy the air/material
/// ratio is not tabulated; in low-Z materials it moves by up to about an order of magnitude,
/// so a share of 1e-4 leaves the proxy low by at most about 1e-3.
pub(super) const SUBTHRESHOLD_POWER_TOLERANCE: f64 = 1e-4;

/// Lowest energy at which the air curve and every material element curve are all tabulated.
/// Zero (no sub-threshold groups) when an element curve is missing.
pub(super) fn response_lowest_energy(
    response: &PhotonResponse,
    fractions: &BTreeMap<String, f64>,
) -> f64 {
    let mut e_lo = response.air_mass_energy_absorption.energy_eV[0];
    for element in fractions.keys() {
        match response.element_mass_attenuation.get(element) {
            Some(curve) => e_lo = e_lo.max(curve.energy_eV[0]),
            None => return 0.0,
        }
    }
    e_lo
}

/// One group's share of the contact proxy: `moment_rate` (eV/s/g) at energy `e` through the
/// material, in Gy/h, with the FISPACT B/2 slab factor. `None` where the air or the material
/// curve does not reach `e`.
pub(super) fn contact_term(
    response: &PhotonResponse,
    fractions: &BTreeMap<String, f64>,
    build_up: f64,
    e: f64,
    moment_rate: f64,
) -> Option<f64> {
    let mu_air = curve_value(&response.air_mass_energy_absorption, e)?;
    let mu_mat = material_mu(response, fractions, e)?;
    // eV/s/g -> Gy/h, with the FISPACT B/2 slab factor.
    Some((build_up / 2.0) * (mu_air / mu_mat) * moment_rate * EV * 1000.0 * 3600.0)
}
