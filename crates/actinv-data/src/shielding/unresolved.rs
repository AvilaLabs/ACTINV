//! Unresolved-range ladder parameters (unresx) and analytic point cross sections.

use super::*;
use crate::resonance::{
    self, RangeData, ResonanceEvaluation, ResonanceRange, UnresolvedPoint, UnresolvedSequence,
};
use std::collections::BTreeSet;

// ---------------------------------------------------------------------------
// gnrx: MC2-2 ten-point fluctuation integrals (faithful port).
//   id=1 elastic (x_j^2 numerator), id=2 capture (x_j), id=3 fission (x_j*x_k).
//   mu -> neutron dof, nu -> fission dof, lamda -> competitive dof.
// ---------------------------------------------------------------------------

pub(super) fn gnrx(
    galpha: f64,
    gbeta: f64,
    gamma: f64,
    mu: i32,
    nu: i32,
    lamda: i32,
    df: f64,
    id: i32,
) -> f64 {
    if galpha <= 0.0 || gamma <= 0.0 || gbeta < 0.0 || (gbeta <= 0.0 && df < 0.0) {
        return 0.0;
    }
    let col = |dof: i32| -> usize { (dof.clamp(1, 4) - 1) as usize };
    let mut s = 0.0;
    if gbeta <= 0.0 {
        if df <= 0.0 {
            for j in 0..10 {
                let xj = QP[j][col(mu)];
                let wj = QW[j][col(mu)];
                match id {
                    1 => s += wj * xj * xj / (galpha * xj + gamma),
                    2 => s += wj * xj / (galpha * xj + gamma),
                    _ => {}
                }
            }
        } else {
            for j in 0..10 {
                let xj = QP[j][col(mu)];
                let wj = QW[j][col(mu)];
                for k in 0..10 {
                    let xk = QP[k][col(lamda)];
                    let wk = QW[k][col(lamda)];
                    match id {
                        1 => s += wj * wk * xj * xj / (galpha * xj + gamma + df * xk),
                        2 => s += wj * wk * xj / (galpha * xj + gamma + df * xk),
                        _ => {}
                    }
                }
            }
        }
    } else if df <= 0.0 {
        if df >= 0.0 {
            for j in 0..10 {
                let xj = QP[j][col(mu)];
                let wj = QW[j][col(mu)];
                for k in 0..10 {
                    let xk = QP[k][col(nu)];
                    let wk = QW[k][col(nu)];
                    match id {
                        1 => s += wj * wk * xj * xj / (galpha * xj + gbeta * xk + gamma),
                        2 => s += wj * wk * xj / (galpha * xj + gbeta * xk + gamma),
                        3 => s += wj * wk * xj * xk / (galpha * xj + gbeta * xk + gamma),
                        _ => {}
                    }
                }
            }
        }
    } else {
        for j in 0..10 {
            let xj = QP[j][col(mu)];
            let wj = QW[j][col(mu)];
            for k in 0..10 {
                let xk = QP[k][col(nu)];
                let wk = QW[k][col(nu)];
                for l in 0..10 {
                    let xl = QP[l][col(lamda)];
                    let wl = QW[l][col(lamda)];
                    match id {
                        1 => {
                            s += wj * wk * wl * xj * xj
                                / (galpha * xj + gbeta * xk + gamma + df * xl);
                        }
                        2 => s += wj * wk * wl * xj / (galpha * xj + gbeta * xk + gamma + df * xl),
                        3 => {
                            s += wj * wk * wl * xj * xk
                                / (galpha * xj + gbeta * xk + gamma + df * xl);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    s
}

/// PURR's `unfac2`: penetrability factor `v_l = nu * P_l/rho` (PURR's sign
/// convention folds the neutron degrees of freedom in) and the hard-sphere
/// phase shift.
pub(super) fn unfac2(l: i32, rho: f64, rhoc: f64, amun: f64) -> (f64, f64) {
    match l {
        0 => (amun, rhoc),
        1 => {
            let r2 = rho * rho;
            (amun * r2 / (1.0 + r2), rhoc - rhoc.atan())
        }
        2 => {
            let r2 = rho * rho;
            let r4 = r2 * r2;
            (
                amun * r4 / (9.0 + 3.0 * r2 + r4),
                rhoc - (3.0 * rhoc).atan2(3.0 - rhoc * rhoc),
            )
        }
        _ => (0.0, rhoc),
    }
}

/// Energy-dependent unresolved parameters at `energy` (PURR `intr2`), tolerant
/// of non-positive table entries: a zero or negative width endpoint makes the
/// log laws undefined; PURR's terp1 returns whatever the floating-point logs
/// produce and the downstream dof/small-width checks absorb it. The
/// deterministic analog is linear interpolation between the clamped values,
/// which is exact for the common case (both endpoints zero, or a dof=0 field
/// that PURR kills with `<1e-8` anyway).
pub(super) fn unresolved_point_at_shield(
    sequence: &UnresolvedSequence,
    energy: f64,
) -> Result<UnresolvedPoint, String> {
    if sequence.points.is_empty() {
        return Err("unresolved sequence has no parameter points".into());
    }
    if sequence.points[0].energy.is_none() {
        return Ok(sequence.points[0].clone());
    }
    let first = sequence.points[0]
        .energy
        .ok_or("mixed unresolved energies")?;
    let last = sequence.points[sequence.points.len() - 1]
        .energy
        .ok_or("mixed unresolved energies")?;
    if energy <= first {
        return Ok(sequence.points[0].clone());
    }
    if energy >= last {
        return Ok(sequence.points[sequence.points.len() - 1].clone());
    }
    let upper = sequence
        .points
        .partition_point(|p| p.energy.is_some_and(|v| v <= energy));
    let (left, right) = (&sequence.points[upper - 1], &sequence.points[upper]);
    let x1 = left.energy.unwrap();
    let x2 = right.energy.unwrap();
    let law = sequence.interpolation;
    let interp = |y1: f64, y2: f64| -> Result<f64, String> {
        let fraction = (energy - x1) / (x2 - x1);
        Ok(match law {
            1 => y1,
            2 => y1 + fraction * (y2 - y1),
            3 => y1 + (energy / x1).ln() / (x2 / x1).ln() * (y2 - y1),
            4 => {
                if y1 <= 0.0 || y2 <= 0.0 {
                    (y1.max(0.0)) + fraction * (y2.max(0.0) - y1.max(0.0))
                } else {
                    y1 * (y2 / y1).powf(fraction)
                }
            }
            5 => {
                if y1 <= 0.0 || y2 <= 0.0 {
                    (y1.max(0.0)) + fraction * (y2.max(0.0) - y1.max(0.0))
                } else {
                    y1 * (y2 / y1).powf((energy / x1).ln() / (x2 / x1).ln())
                }
            }
            _ => return Err(format!("unsupported unresolved interpolation INT={law}")),
        })
    };
    Ok(UnresolvedPoint {
        energy: Some(energy),
        spacing: interp(left.spacing, right.spacing)?,
        competitive: interp(left.competitive, right.competitive)?,
        neutron: interp(left.neutron, right.neutron)?,
        capture: interp(left.capture, right.capture)?,
        fission: interp(left.fission, right.fission)?,
    })
}

// ---------------------------------------------------------------------------
// Per-(l,J) ladder parameters at one energy: the unresx output record.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub(super) struct SeqParams {
    pub(super) csz: f64,
    pub(super) cth: f64,
    pub(super) cc2p: f64,
    pub(super) cs2p: f64,
    pub(super) cgn: f64,
    pub(super) cgg: f64,
    pub(super) cgf: f64,
    pub(super) cgx: f64,
    pub(super) dbar: f64,
    pub(super) ndfn: i32,
    pub(super) ndff: i32,
    pub(super) ndfx: i32,
}

pub(super) struct Unresx {
    pub(super) seqs: Vec<SeqParams>,
    pub(super) spot: f64,
    /// [total(0, filled later), elastic, fission, capture]
    pub(super) sigi: [f64; 4],
}

/// One MF=2 LRU=2 range contributing at an energy.
pub(super) struct UnresolvedSection<'a> {
    pub(super) abundance: f64,
    pub(super) naps: i32,
    pub(super) range: &'a ResonanceRange,
}

pub(super) fn unresolved_sections(eval: &ResonanceEvaluation) -> Vec<UnresolvedSection<'_>> {
    let mut sections = Vec::new();
    for isotope in &eval.isotopes {
        for range in &isotope.ranges {
            if matches!(range.data, RangeData::Unresolved(_)) {
                sections.push(UnresolvedSection {
                    abundance: isotope.abundance,
                    naps: range.naps,
                    range,
                });
            }
        }
    }
    sections
}

/// `unresx`: ladder parameters, potential scattering and analytic
/// infinite-dilution cross sections at energy `e`, parameters evaluated at
/// PURR's reference temperature.
pub(super) fn unresx_at(
    sections: &[UnresolvedSection<'_>],
    e: f64,
    t: f64,
) -> Result<Unresx, String> {
    let mut seqs = Vec::new();
    let mut spot = 0.0;
    let mut sigi = [0.0f64; 4];
    let e2 = e.sqrt();
    for section in sections {
        let range = section.range;
        if !(e >= range.energy_min && e <= range.energy_max) {
            continue;
        }
        let RangeData::Unresolved(unresolved) = &range.data else {
            continue;
        };
        let abn = section.abundance;
        // PURR: when NRO=1 the scattering radius table replaces ay outright;
        // our `scattering_radius` helper does exactly that.
        let ay = resonance::scattering_radius(range, unresolved.ap, e)?;
        let mut seen_l: BTreeSet<i32> = BTreeSet::new();
        for sequence in &unresolved.sequences {
            let awri = sequence.awri;
            if awri <= 0.0 {
                return Err("unresolved sequence has nonpositive AWRI".into());
            }
            let point = unresolved_point_at_shield(sequence, e)?;
            let rat = awri / (awri + 1.0);
            let aw = awri * AMASSN_AMU;
            // Channel radius: NAPS=0 computes it, NAPS=1 uses the (possibly
            // NRO=1-interpolated) scattering radius, NAPS=2&NRO=1 uses the
            // constant CONT value — exactly PURR's arry(inow+1) choice.
            let aa = match section.naps {
                0 => 0.123 * aw.cbrt() + 0.08,
                1 => ay,
                2 if range.scattering_radius.is_some() => unresolved.ap,
                naps => return Err(format!("unsupported unresolved NAPS={naps}")),
            };
            let k = cwaven() * rat * e2;
            let ab = 4.0 * PI / (k * k);
            let rho = k * aa;
            let rhoc = k * ay;
            let amun = f64::from(sequence.neutron_dof);
            let (vl, ps) = unfac2(sequence.l, rho, rhoc, amun);
            let gj = (2.0 * sequence.spin.abs() + 1.0) / (4.0 * unresolved.spin.abs() + 2.0);
            let nu = sequence.neutron_dof;
            let mu = sequence.fission_dof;
            let lu = sequence.competitive_dof;
            let gnx = point.neutron * vl * e2 * amun / f64::from(nu.max(1));
            let mut gfx = point.fission;
            let ggx = point.capture;
            let mut gxx = point.competitive;
            if mu <= 0 {
                gfx = 0.0;
            }
            if lu <= 0 {
                gxx = 0.0;
            }
            // PURR's post-interpolation small-width kills.
            if gxx < 1.0e-8 {
                gxx = 0.0;
            }
            if gfx < 1.0e-8 {
                gfx = 0.0;
            }
            if point.spacing <= 0.0 {
                return Err("unresolved sequence has nonpositive spacing".into());
            }
            if seen_l.insert(sequence.l) {
                spot += abn * ab * f64::from(2 * sequence.l + 1) * ps.sin().powi(2);
            }
            let tp = if t == 0.0 { 1.0 } else { t };
            let params = SeqParams {
                csz: abn * ab * gj,
                cth: (CON1 * awri / (e * tp)).sqrt(),
                cc2p: (2.0 * ps).cos(),
                cs2p: (2.0 * ps).sin(),
                cgn: gnx,
                cgg: ggx,
                cgf: gfx,
                cgx: gxx,
                dbar: point.spacing,
                ndfn: nu,
                ndff: mu,
                ndfx: lu,
            };
            let gs = gnrx(
                params.cgn, params.cgf, params.cgg, nu, mu, lu, params.cgx, 1,
            );
            let gc = gnrx(
                params.cgn, params.cgf, params.cgg, nu, mu, lu, params.cgx, 2,
            );
            let gfi = gnrx(
                params.cgn, params.cgf, params.cgg, nu, mu, lu, params.cgx, 3,
            );
            let temp = abn * PI * ab * gj * params.cgn / (2.0 * params.dbar);
            sigi[1] += temp * (gs * params.cgn - 2.0 * ps.sin().powi(2));
            sigi[2] += temp * gfi * params.cgf;
            sigi[3] += temp * gc * params.cgg;
            seqs.push(params);
        }
    }
    Ok(Unresx { seqs, spot, sigi })
}
