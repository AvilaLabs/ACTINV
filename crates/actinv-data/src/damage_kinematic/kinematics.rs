//! Recoil kinematics: the channel recoil, two-body maps and Kalbach-Mann angular distributions.

use super::numerics::{linear_response, Resp};
use crate::displacement::{arc_displacements, nrt_displacements, Partition, NRT_KAPPA};

/// The recoil of one channel: partition, displacement energy and the recoil energies at which the damage energy
/// reaches `E_d` and `2 E_d / 0.8`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Recoil {
    pub(super) partition: Partition,
    pub(super) ed: f64,
    pub(super) arc: Option<ArcRecoil>,
    t_on: f64,
    t_knee: f64,
}

/// The arc-dpa side of a recoil: the constants are defined at the reference `E_d` of the Nordlund et al. fit, so
/// arc has its own partition threshold and breakpoints, independent of the `E_d` of the NRT quantities.
#[derive(Clone, Copy, Debug)]
pub(super) struct ArcRecoil {
    pub(super) partition: Partition,
    pub(super) ed: f64,
    pub(super) b: f64,
    pub(super) c: f64,
    t_on: f64,
    t_knee: f64,
}

impl Recoil {
    /// `arc` is the reference `E_d`, `b` and `c` of the element's arc-dpa fit.
    pub(super) fn new(
        zr: f64,
        ar: f64,
        zl: f64,
        al: f64,
        ed: f64,
        arc: Option<(f64, f64, f64)>,
    ) -> Self {
        let partition = Partition::new(zr, ar, zl, al, ed);
        let arc = arc.map(|(ed_ref, b, c)| {
            let partition = Partition::new(zr, ar, zl, al, ed_ref);
            ArcRecoil {
                partition,
                ed: ed_ref,
                b,
                c,
                t_on: partition.recoil_for_damage(ed_ref).unwrap_or(f64::INFINITY),
                t_knee: partition
                    .recoil_for_damage(2.0 * ed_ref / NRT_KAPPA)
                    .unwrap_or(f64::INFINITY),
            }
        });
        Self {
            partition,
            ed,
            arc,
            t_on: partition.recoil_for_damage(ed).unwrap_or(f64::INFINITY),
            t_knee: partition
                .recoil_for_damage(2.0 * ed / NRT_KAPPA)
                .unwrap_or(f64::INFINITY),
        }
    }

    pub(super) fn response(&self, t: f64) -> Resp {
        let d = self.partition.damage_energy(t);
        // arc counts displacements at its own reference E_d, with the partition cut at that E_d
        let arc = self.arc.map_or(0.0, |a| {
            let da = a.partition.damage_energy(t);
            if da > 0.0 {
                arc_displacements(da, a.ed, a.b, a.c)
            } else {
                0.0
            }
        });
        if d <= 0.0 && arc <= 0.0 {
            return Resp::default();
        }
        Resp {
            d,
            nrt: nrt_displacements(d, self.ed),
            arc,
        }
    }

    /// Lowest recoil energy at which any quantity is nonzero. With an arc reference `E_d` below the NRT one
    /// (W: 70 against 90 eV) the arc integral must not be truncated at the NRT threshold.
    pub(super) fn threshold(&self) -> f64 {
        self.arc.map_or(self.ed, |a| self.ed.min(a.ed))
    }

    /// Recoil energies where the response is not smooth: `E_d` and the two NRT breakpoints, plus the arc ones
    /// when its reference `E_d` differs.
    pub(super) fn breakpoints(&self) -> Vec<f64> {
        let mut points = vec![self.ed, self.t_on, self.t_knee];
        if let Some(a) = self.arc.filter(|a| a.ed != self.ed) {
            points.extend([a.ed, a.t_on, a.t_knee]);
        }
        points
    }

    pub(super) fn integrate<P: Fn(f64) -> f64>(
        &self,
        c0: f64,
        c1: f64,
        pdf: &P,
        nodes: usize,
        extra: &[f64],
    ) -> Resp {
        // the NRT onset is a kink of its own only when arc starts below it; otherwise it is the threshold
        let points = self.breakpoints();
        let kinks = if self.threshold() < self.ed {
            &points[..]
        } else {
            &points[1..]
        };
        linear_response(
            &|t| self.response(t),
            self.threshold(),
            kinks,
            c0,
            c1,
            pdf,
            nodes,
            extra,
        )
    }
}

// ---------------------------------------------------------------------------------------------------------
// Kinematics
// ---------------------------------------------------------------------------------------------------------

/// Atomic masses over the neutron mass (the ENDF AWP convention) of the light ejectiles.
const NEUTRON_MASS_U: f64 = 1.008_664_915_95;

pub(super) fn ejectile_mass(zap: i32) -> Option<f64> {
    let atomic_u = match zap {
        1 => return Some(1.0),
        1001 => 1.007_825_032_23,
        1002 => 2.014_101_778_12,
        1003 => 3.016_049_277_9,
        2003 => 3.016_029_322_65,
        2004 => 4.002_603_254_13,
        _ => return None,
    };
    Some(atomic_u / NEUTRON_MASS_U)
}

/// Ejectile ZAP of a one-ejectile MT: 51-91 neutron, then proton, deuteron, triton, helion, alpha by range.
pub(super) fn ejectile_zap(mt: i32) -> Option<i32> {
    match mt {
        2 | 51..=91 => Some(1),
        103 | 600..=649 => Some(1001),
        104 | 650..=699 => Some(1002),
        105 | 700..=749 => Some(1003),
        106 | 750..=799 => Some(2003),
        107 | 800..=849 => Some(2004),
        _ => None,
    }
}

/// Centre-of-mass map `T = c0 - c1 mu` of the residual's laboratory recoil energy for a two-body reaction:
/// `mu` is the cosine of the ejectile in the centre of mass relative to the incident direction, `m_ej` and
/// `m_res` are the ejectile and residual masses in neutron masses (`m_ej + m_res = AWR + 1`) and `q` is the Q
/// value (eV). `None` below the reaction threshold.
pub(super) fn two_body_cm_map(
    awr: f64,
    m_ej: f64,
    m_res: f64,
    q: f64,
    e: f64,
) -> Option<(f64, f64)> {
    let a1 = awr + 1.0;
    let e_c = awr * e / a1 + q;
    if !(e_c > 0.0 && e > 0.0) {
        return None;
    }
    let v2 = 2.0 * e / (a1 * a1);
    let u2 = 2.0 * m_ej * e_c / (m_res * a1);
    Some((0.5 * m_res * (v2 + u2), m_res * (v2 * u2).sqrt()))
}

/// Kalbach-Mann angular density with slope `a` and precompound fraction `r`.
pub(super) fn km_pdf(a: f64, r: f64, mu: f64) -> f64 {
    if a.abs() < 1e-6 {
        0.5
    } else {
        a / (2.0 * a.sinh()) * ((a * mu).cosh() + r * (a * mu).sinh())
    }
}

/// Kalbach (1988) systematics for the slope `a(E, E')` of a neutron-induced reaction on a target with `z`
/// protons and `a_t` nucleons emitting the particle `ej_zap`; `e_ev` is the incident and `ep_ev` the outgoing
/// energy. A port of the formula NJOY ACER uses (`bachaa`), energies in MeV.
pub(super) fn kalbach_a(z: i32, a_t: i32, ej_zap: i32, e_ev: f64, ep_ev: f64) -> f64 {
    let (e, ep) = (e_ev / 1.0e6, ep_ev / 1.0e6);
    let a_ej = f64::from(ej_zap % 1000);
    let z_ej = f64::from(ej_zap / 1000);
    let aa = f64::from(a_t);
    let za = f64::from(z);
    let ac = aa + 1.0;
    let zc = za;
    let ab = ac - a_ej;
    let zb = zc - z_ej;
    if ab <= 0.0 || aa <= 0.0 {
        return 0.0;
    }
    let (nb, nc) = (ab - zb, ac - zc);
    let separation = |a_x: f64, z_x: f64, n_x: f64| {
        15.68 * (ac - a_x)
            - 28.07 * ((nc - zc).powi(2) / ac - (n_x - z_x).powi(2) / a_x)
            - 18.56 * (ac.powf(2.0 / 3.0) - a_x.powf(2.0 / 3.0))
            + 33.22
                * ((nc - zc).powi(2) / ac.powf(4.0 / 3.0)
                    - (n_x - z_x).powi(2) / a_x.powf(4.0 / 3.0))
            - 0.717 * (zc * zc / ac.powf(1.0 / 3.0) - z_x * z_x / a_x.powf(1.0 / 3.0))
            + 1.211 * (zc * zc / ac - z_x * z_x / a_x)
    };
    // the incident particle is a neutron: no light-particle binding correction
    let sa = separation(aa, za, aa - za);
    let mut sb = separation(ab, zb, nb);
    match ej_zap {
        1002 => sb -= 2.22,
        1003 => sb -= 8.48,
        2003 => sb -= 7.72,
        2004 => sb -= 28.3,
        _ => {}
    }
    let ecm = aa * e / ac;
    let ea = ecm + sa;
    let eb = ep * ac / ab + sb;
    let x1 = if ea > 130.0 { 130.0 * eb / ea } else { eb };
    let x3 = if ea > 41.0 { 41.0 * eb / ea } else { eb };
    let fb = match ej_zap {
        1 => 0.5,
        2004 => 2.0,
        _ => 1.0,
    };
    0.04 * x1 + 1.8e-6 * x1.powi(3) + 6.7e-7 * fb * x3.powi(4)
}
