//! Evaluated and estimated photon spectra: line and continuum moments grouped into energy bins.

use actinv_data::decay::{ContinuousRadiation, Nuclide};
use serde::Serialize;

use crate::chain::rtyp_digits;

#[derive(Clone, Debug)]
pub(super) struct ShapeLine {
    pub(super) energy: f64,
    pub(super) evaluated: f64,
    pub(super) source: f64,
}

#[derive(Clone, Debug)]
pub(super) struct Shape {
    pub(super) lines: Vec<ShapeLine>,
    pub(super) group_count: Vec<f64>,
    pub(super) group_moment: Vec<f64>,
    pub(super) raw_count: f64,
    pub(super) raw_energy: f64,
    pub(super) source_count: f64,
    pub(super) source_energy: f64,
    pub(super) scale: f64,
    pub(super) under_count: f64,
    pub(super) over_count: f64,
    pub(super) under_energy: f64,
    pub(super) over_energy: f64,
    /// Scaled energy (eV per decay) of the X-ray spectra removed by `exclude_xrays`.
    pub(super) excluded_xray_energy: f64,
}

fn law_for_interval(ranges: &[(usize, i32)], interval: usize) -> Result<i32, String> {
    let end_point = interval + 2; // ENDF NBT is a one-based point number.
    ranges
        .iter()
        .find(|(nbt, _)| end_point <= *nbt)
        .map(|(_, law)| *law)
        .ok_or_else(|| format!("no ENDF interpolation range covers point {end_point}"))
}

/// Interpolate and integrate y and E*y over `[a,b]` within one ENDF TAB1 interval.
pub(super) fn segment_moments(
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    law: i32,
    a: f64,
    b: f64,
) -> Result<(f64, f64), String> {
    // A repeated abscissa (ENDF's discontinuity idiom) is a legal zero-width segment.
    if x1 == x0 && a == x0 && b == x0 {
        return Ok((0.0, 0.0));
    }
    if !(x1 > x0 && b >= a && a >= x0 && b <= x1) {
        return Err("invalid TAB1 integration interval".into());
    }
    if b == a {
        return Ok((0.0, 0.0));
    }
    let (i0, i1) = match law {
        1 => (y0 * (b - a), 0.5 * y0 * (b * b - a * a)),
        2 => {
            let m = (y1 - y0) / (x1 - x0);
            let c = y0 - m * x0;
            (
                0.5 * m * (b * b - a * a) + c * (b - a),
                (m / 3.0) * (b.powi(3) - a.powi(3)) + 0.5 * c * (b * b - a * a),
            )
        }
        3 => {
            if x0 <= 0.0 || a <= 0.0 {
                return Err("lin-log TAB1 interpolation needs positive energy".into());
            }
            let q = (y1 - y0) / (x1 / x0).ln();
            let p = y0 - q * x0.ln();
            let f0 = |x: f64| p * x + q * (x * x.ln() - x);
            let f1 = |x: f64| 0.5 * p * x * x + q * (0.5 * x * x * x.ln() - 0.25 * x * x);
            (f0(b) - f0(a), f1(b) - f1(a))
        }
        4 => {
            if y0 <= 0.0 || y1 <= 0.0 {
                return Err("log-lin TAB1 interpolation needs positive probability".into());
            }
            let k = (y1 / y0).ln() / (x1 - x0);
            let ya = y0 * (k * (a - x0)).exp();
            let d = b - a;
            if k.abs() < 1e-14 {
                (ya * d, 0.5 * ya * (b * b - a * a))
            } else {
                let ek = (k * d).exp();
                let j0 = ya * (ek - 1.0) / k;
                let jt = ya * (ek * (k * d - 1.0) + 1.0) / (k * k);
                (j0, a * j0 + jt)
            }
        }
        5 => {
            if x0 <= 0.0 || a <= 0.0 || y0 <= 0.0 || y1 <= 0.0 {
                return Err(
                    "log-log TAB1 interpolation needs positive energy and probability".into(),
                );
            }
            let p = (y1 / y0).ln() / (x1 / x0).ln();
            let ya = y0 * (a / x0).powf(p);
            let r = b / a;
            let power_integral = |n: f64| {
                if n.abs() < 1e-12 {
                    r.ln()
                } else {
                    (r.powf(n) - 1.0) / n
                }
            };
            (
                ya * a * power_integral(p + 1.0),
                ya * a * a * power_integral(p + 2.0),
            )
        }
        _ => return Err(format!("unsupported ENDF TAB1 interpolation law {law}")),
    };
    Ok((i0, i1))
}

fn add_to_groups(
    boundaries: &[f64],
    count: &mut [f64],
    moment: &mut [f64],
    a: f64,
    b: f64,
    integral: impl Fn(f64, f64) -> Result<(f64, f64), String>,
) -> Result<(f64, f64, f64, f64), String> {
    let (mut under_count, mut under_energy) = (0.0, 0.0);
    let (mut over_count, mut over_energy) = (0.0, 0.0);
    if a < boundaries[0] {
        let z = b.min(boundaries[0]);
        if z > a {
            let (count, energy) = integral(a, z)?;
            under_count += count;
            under_energy += energy;
        }
    }
    for g in 0..count.len() {
        let lo = a.max(boundaries[g]);
        let hi = b.min(boundaries[g + 1]);
        if hi > lo {
            let (n, e) = integral(lo, hi)?;
            count[g] += n;
            moment[g] += e;
        }
    }
    if b > *boundaries.last().unwrap() {
        let z = a.max(*boundaries.last().unwrap());
        if b > z {
            let (count, energy) = integral(z, b)?;
            over_count += count;
            over_energy += energy;
        }
    }
    Ok((under_count, under_energy, over_count, over_energy))
}

fn continuous_moments(
    c: &ContinuousRadiation,
    boundaries: &[f64],
    count: &mut [f64],
    moment: &mut [f64],
    factor: f64,
) -> Result<(f64, f64, f64, f64, f64, f64), String> {
    if c.points.len() < 2 {
        return Err("continuous spectrum has fewer than two points".into());
    }
    let mut total_n = 0.0;
    let mut total_e = 0.0;
    let (mut under_count, mut under_energy) = (0.0, 0.0);
    let (mut over_count, mut over_energy) = (0.0, 0.0);
    for k in 0..c.points.len() - 1 {
        let ((x0, y0), (x1, y1)) = (c.points[k], c.points[k + 1]);
        let law = law_for_interval(&c.interpolation, k)?;
        let integrate = |a, b| {
            segment_moments(x0, y0, x1, y1, law, a, b).map(|(n, e)| (factor * n, factor * e))
        };
        let (n, e) = integrate(x0, x1)?;
        total_n += n;
        total_e += e;
        let (un, ue, on, oe) = add_to_groups(boundaries, count, moment, x0, x1, integrate)?;
        under_count += un;
        under_energy += ue;
        over_count += on;
        over_energy += oe;
    }
    Ok((
        total_n,
        total_e,
        under_count,
        under_energy,
        over_count,
        over_energy,
    ))
}

fn line_group(energy: f64, boundaries: &[f64]) -> Option<usize> {
    if energy < boundaries[0] || energy > *boundaries.last()? {
        return None;
    }
    if energy == *boundaries.last()? {
        return Some(boundaries.len() - 2);
    }
    let upper = boundaries.partition_point(|x| *x <= energy);
    upper.checked_sub(1).filter(|g| *g + 1 < boundaries.len())
}

/// The nuclide's grouped photon spectrum scaled to its mean electromagnetic energy. With
/// `exclude_xrays` the STYP 9 content counts toward the evaluated total, and so toward the
/// scale, but is left out of the groups, lines and source totals.
pub(super) fn shape(
    nu: &Nuclide,
    boundaries: &[f64],
    exclude_xrays: bool,
) -> Result<Option<Shape>, String> {
    let ng = boundaries.len() - 1;
    let mut group_count = vec![0.0; ng];
    let mut group_moment = vec![0.0; ng];
    let mut lines = Vec::new();
    let mut raw_count = 0.0;
    let mut raw_energy = 0.0;
    let mut kept_count = 0.0;
    let mut kept_energy = 0.0;
    let mut xray_energy = 0.0;
    let mut under_count = 0.0;
    let mut over_count = 0.0;
    let mut under_energy = 0.0;
    let mut over_energy = 0.0;
    for spectrum in nu
        .spectra
        .iter()
        .filter(|s| s.styp.round() as i32 == 0 || s.styp.round() as i32 == 9)
    {
        let removed = exclude_xrays && spectrum.styp.round() as i32 == 9;
        for d in &spectrum.discrete {
            let y = spectrum.fd * d.intensity;
            if y <= 0.0 || d.energy < 0.0 {
                continue;
            }
            raw_count += y;
            raw_energy += y * d.energy;
            if removed {
                xray_energy += y * d.energy;
                continue;
            }
            kept_count += y;
            kept_energy += y * d.energy;
            if let Some(g) = line_group(d.energy, boundaries) {
                group_count[g] += y;
                group_moment[g] += y * d.energy;
            } else if d.energy < boundaries[0] {
                under_count += y;
                under_energy += y * d.energy;
            } else {
                over_count += y;
                over_energy += y * d.energy;
            }
            lines.push(ShapeLine {
                energy: d.energy,
                evaluated: y,
                source: 0.0,
            });
        }
        if let Some(c) = &spectrum.continuous {
            if removed {
                let mut discarded_count = vec![0.0; ng];
                let mut discarded_moment = vec![0.0; ng];
                let (n, e, ..) = continuous_moments(
                    c,
                    boundaries,
                    &mut discarded_count,
                    &mut discarded_moment,
                    spectrum.fc,
                )?;
                raw_count += n;
                raw_energy += e;
                xray_energy += e;
                continue;
            }
            let (n, e, un, ue, on, oe) = continuous_moments(
                c,
                boundaries,
                &mut group_count,
                &mut group_moment,
                spectrum.fc,
            )?;
            raw_count += n;
            raw_energy += e;
            kept_count += n;
            kept_energy += e;
            under_count += un;
            under_energy += ue;
            over_count += on;
            over_energy += oe;
        }
    }
    if raw_count <= 0.0 || raw_energy <= 0.0 {
        return Ok(None);
    }
    let target = nu.e_em();
    let scale = if target > 0.0 {
        target / raw_energy
    } else {
        1.0
    };
    for line in &mut lines {
        line.source = line.evaluated * scale;
    }
    for v in &mut group_count {
        *v *= scale;
    }
    for v in &mut group_moment {
        *v *= scale;
    }
    Ok(Some(Shape {
        lines,
        group_count,
        group_moment,
        raw_count,
        raw_energy,
        source_count: kept_count * scale,
        source_energy: kept_energy * scale,
        scale,
        under_count: under_count * scale,
        over_count: over_count * scale,
        under_energy: under_energy * scale,
        over_energy: over_energy * scale,
        excluded_xray_energy: xray_energy * scale,
    }))
}

/// Exponent `a` of the estimated photon-number spectrum `n(E) ~ exp(-a E / E_max)`
/// (FISPACT-II `SPEK`).
pub const ESTIMATE_EXPONENT: f64 = 14.0;

/// `E_max` (eV) for beta-plus, electron-capture and every other decay mode, and the fallback
/// for a beta-minus record without a positive mean light-particle energy.
pub(crate) const ESTIMATE_DEFAULT_E_MAX_EV: f64 = 5.0e6;

/// Description of the estimator, written to the certificate and each step's block.
pub(crate) const ESTIMATE_MODEL_DESCRIPTION: &str = "photon-number density n(E) = C exp(-a E / E_max) on (0, E_max], a = 14, integrated exactly into each group and normalised to the nuclide's mean electromagnetic energy; E_max by the decay mode with the largest summed branching ratio (beta-minus 2 x mean light-particle energy, beta-plus/EC 5 MeV, IT mean EM energy, other 5 MeV; ties in that order), capped by the largest Q-value of the modes with positive branching when one is positive; dose bounds from the per-group dose per unit power over the groups below the energy cap";

/// Decay-mode class that sets `E_max`: the first RTYP digit, with RTYP 10 (unknown origin) as other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeClass {
    /// Beta-minus decay.
    BetaMinus,
    /// Beta-plus decay or electron capture.
    BetaPlusEc,
    /// Isomeric transition.
    IsomericTransition,
    /// Any other decay mode.
    Other,
}

impl ModeClass {
    /// The mode class's report label.
    pub fn label(self) -> &'static str {
        match self {
            Self::BetaMinus => "beta-minus",
            Self::BetaPlusEc => "beta-plus/EC",
            Self::IsomericTransition => "isomeric-transition",
            Self::Other => "other",
        }
    }
}

fn mode_class(rtyp: f64) -> ModeClass {
    if rtyp.trunc() == 10.0 {
        return ModeClass::Other;
    }
    match rtyp_digits(rtyp).first() {
        Some(1) => ModeClass::BetaMinus,
        Some(2) => ModeClass::BetaPlusEc,
        Some(3) => ModeClass::IsomericTransition,
        _ => ModeClass::Other,
    }
}

/// How `E_max` of one nuclide's estimated spectrum was chosen.
#[derive(Clone, Debug)]
pub struct EstimateModel {
    pub mode: ModeClass,
    /// `E_max` by the mode rule, before the Q-value cap.
    pub e_max_manual_eV: f64,
    pub e_max_eV: f64,
    /// Largest Q-value among the modes with positive branching, when one is positive.
    pub q_cap_eV: Option<f64>,
}

/// The estimator's `E_max` rule for a nuclide with a positive mean electromagnetic energy;
/// `None` otherwise. Modes count only with a finite positive branching ratio.
pub(crate) fn estimate_model(nu: &Nuclide) -> Option<EstimateModel> {
    let e_em = nu.e_em();
    if !(e_em.is_finite() && e_em > 0.0) {
        return None;
    }
    let mut sums = [0.0_f64; 4];
    let mut q_max = 0.0_f64;
    for m in &nu.modes {
        if !(m.br.is_finite() && m.br > 0.0) {
            continue;
        }
        let slot = match mode_class(m.rtyp) {
            ModeClass::BetaMinus => 0,
            ModeClass::BetaPlusEc => 1,
            ModeClass::IsomericTransition => 2,
            ModeClass::Other => 3,
        };
        sums[slot] += m.br;
        if m.q.is_finite() && m.q > q_max {
            q_max = m.q;
        }
    }
    let classes = [
        ModeClass::BetaMinus,
        ModeClass::BetaPlusEc,
        ModeClass::IsomericTransition,
        ModeClass::Other,
    ];
    let mut best = 3;
    let mut best_sum = 0.0;
    for (slot, &sum) in sums.iter().enumerate() {
        if sum > best_sum {
            best = slot;
            best_sum = sum;
        }
    }
    let mode = classes[best];
    let manual = match mode {
        ModeClass::BetaMinus => {
            let twice_light = 2.0 * nu.e_light();
            if twice_light.is_finite() && twice_light > 0.0 {
                twice_light
            } else {
                ESTIMATE_DEFAULT_E_MAX_EV
            }
        }
        ModeClass::IsomericTransition => e_em,
        ModeClass::BetaPlusEc | ModeClass::Other => ESTIMATE_DEFAULT_E_MAX_EV,
    };
    let q_cap_eV = (q_max > 0.0).then_some(q_max);
    Some(EstimateModel {
        mode,
        e_max_manual_eV: manual,
        e_max_eV: q_cap_eV.map_or(manual, |q| manual.min(q)),
        q_cap_eV,
    })
}

/// Photons (per unit `c`) and energy (eV per unit `c`) of `c exp(-k E)` between `lo` and `hi`,
/// from the closed form of the exponential integral. `expm1` keeps narrow groups exact.
pub(super) fn exp_moments(c: f64, k: f64, lo: f64, hi: f64) -> (f64, f64) {
    let d = hi - lo;
    let decay = (-k * d).exp();
    let u = -(-k * d).exp_m1();
    let w = c * (-k * lo).exp();
    (w * u / k, w * ((lo + 1.0 / k) * u - d * decay) / k)
}

/// The estimated spectrum of one nuclide as a `Shape` of the given group structure: photons per
/// decay of `C exp(-a E / E_max)` on (0, E_max], with `C` set so the energy is the nuclide's
/// mean electromagnetic energy. Photons outside the structure are counted as under or overflow.
pub(super) fn estimate_shape(
    nu: &Nuclide,
    model: &EstimateModel,
    boundaries: &[f64],
) -> Result<Shape, String> {
    let ng = boundaries.len() - 1;
    let k = ESTIMATE_EXPONENT / model.e_max_eV;
    let c = nu.e_em() / exp_moments(1.0, k, 0.0, model.e_max_eV).1;
    let mut group_count = vec![0.0; ng];
    let mut group_moment = vec![0.0; ng];
    let (under_count, under_energy, over_count, over_energy) = add_to_groups(
        boundaries,
        &mut group_count,
        &mut group_moment,
        0.0,
        model.e_max_eV,
        |lo, hi| Ok(exp_moments(c, k, lo, hi)),
    )?;
    let (count, energy) = exp_moments(c, k, 0.0, model.e_max_eV);
    Ok(Shape {
        lines: Vec::new(),
        group_count,
        group_moment,
        raw_count: count,
        raw_energy: energy,
        source_count: count,
        source_energy: energy,
        scale: 1.0,
        under_count,
        over_count,
        under_energy,
        over_energy,
        excluded_xray_energy: 0.0,
    })
}

/// One group of a per-decay grouped spectrum.
#[derive(Clone, Debug, Serialize)]
pub struct SpectrumGroup {
    pub low_eV: f64,
    pub high_eV: f64,
    pub centroid_eV: f64,
    pub photons_per_decay: f64,
    pub energy_eV_per_decay: f64,
}

/// A nuclide's grouped photon spectrum per decay, evaluated or estimated.
#[derive(Clone, Debug, Serialize)]
pub struct GroupedSpectrum {
    pub groups: Vec<SpectrumGroup>,
    pub photons_per_decay: f64,
    pub energy_eV_per_decay: f64,
    pub below_structure_photons_per_decay: f64,
    pub below_structure_energy_eV_per_decay: f64,
    pub above_structure_photons_per_decay: f64,
    pub above_structure_energy_eV_per_decay: f64,
}

fn grouped_spectrum(sh: &Shape, boundaries: &[f64]) -> GroupedSpectrum {
    let groups = (0..sh.group_count.len())
        .map(|g| SpectrumGroup {
            low_eV: boundaries[g],
            high_eV: boundaries[g + 1],
            centroid_eV: if sh.group_count[g] > 0.0 {
                sh.group_moment[g] / sh.group_count[g]
            } else {
                0.0
            },
            photons_per_decay: sh.group_count[g],
            energy_eV_per_decay: sh.group_moment[g],
        })
        .collect();
    GroupedSpectrum {
        groups,
        photons_per_decay: sh.source_count,
        energy_eV_per_decay: sh.source_energy,
        below_structure_photons_per_decay: sh.under_count,
        below_structure_energy_eV_per_decay: sh.under_energy,
        above_structure_photons_per_decay: sh.over_count,
        above_structure_energy_eV_per_decay: sh.over_energy,
    }
}

/// The estimator's grouped spectrum for `nu`, with the `E_max` choice; `None` without a
/// positive mean electromagnetic energy. For `actinv inspect decay --estimated-spectrum`.
pub fn estimated_grouped_spectrum(
    nu: &Nuclide,
    boundaries: &[f64],
) -> Result<Option<(EstimateModel, GroupedSpectrum)>, String> {
    if boundaries.len() < 2 || boundaries.windows(2).any(|w| w[1] <= w[0]) {
        return Err("photon group boundaries must be strictly increasing".into());
    }
    let Some(model) = estimate_model(nu) else {
        return Ok(None);
    };
    let sh = estimate_shape(nu, &model, boundaries)?;
    Ok(Some((model, grouped_spectrum(&sh, boundaries))))
}

/// The evaluated STYP 0 and 9 spectrum of `nu`, grouped and scaled to its mean electromagnetic
/// energy as the photon source does; `None` when the record has no such content.
pub fn evaluated_grouped_spectrum(
    nu: &Nuclide,
    boundaries: &[f64],
) -> Result<Option<GroupedSpectrum>, String> {
    if boundaries.len() < 2 || boundaries.windows(2).any(|w| w[1] <= w[0]) {
        return Err("photon group boundaries must be strictly increasing".into());
    }
    Ok(shape(nu, boundaries, false)?.map(|sh| grouped_spectrum(&sh, boundaries)))
}
