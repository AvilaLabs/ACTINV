//! Channel models: two-body levels, continuum ejectiles and capture photons, and the model that selects them.

use super::kinematics::{kalbach_a, km_pdf, two_body_cm_map, Recoil};
use super::numerics::{blend_resp, gl_integral, Resp};
use crate::displacement::NEUTRON_REST_EV;
use crate::endf_distributions::{
    interpolate, AngularDistribution, AngularRecord, Law1, Law1Energy,
};
use crate::groups::Tabulated;
use std::sync::atomic::{AtomicUsize, Ordering};

// ---------------------------------------------------------------------------------------------------------
// Channel models
// ---------------------------------------------------------------------------------------------------------

pub(super) struct TwoBody<'a> {
    pub(super) awr: f64,
    pub(super) m_ej: f64,
    pub(super) m_res: f64,
    pub(super) q: f64,
    /// Ejectile angles are in the laboratory frame.
    pub(super) lab: bool,
    pub(super) dist: &'a AngularDistribution,
    pub(super) rc: Recoil,
    /// Evaluations where laboratory data could not be converted (double-valued kinematics) and the
    /// centre-of-mass reading was used instead, as NJOY does for heavy targets.
    pub(super) cm_fallbacks: AtomicUsize,
}

impl TwoBody<'_> {
    pub(super) fn kernel(&self, e: f64) -> Resp {
        let Some((c0, c1)) = two_body_cm_map(self.awr, self.m_ej, self.m_res, self.q, e) else {
            return Resp::default();
        };
        let at = self.dist.at(e);
        let nodes = (at.order() / 2 + 8).clamp(8, 40);
        let mut breaks = Vec::new();
        at.breakpoints(&mut breaks);
        if self.lab {
            // Laboratory ejectile cosine: the ejectile momentum solves a quadratic whose positive root is
            // unique when the ejectile is faster than the centre of mass (c < 0).
            let a1 = self.awr + 1.0;
            let p_in = (2.0 * e).sqrt();
            let c = 2.0 * self.m_ej * (e - self.m_res * (e + self.q));
            if c < 0.0 {
                let t_of = |mu: f64| {
                    let b = self.m_ej * p_in * mu;
                    let x = (b + (b * b - a1 * c).max(0.0).sqrt()) / a1;
                    (p_in * p_in + x * x - 2.0 * p_in * x * mu) / (2.0 * self.m_res)
                };
                breaks.sort_by(f64::total_cmp);
                let mut cuts = vec![-1.0];
                cuts.extend(breaks.iter().copied().filter(|mu| *mu > -1.0 && *mu < 1.0));
                cuts.push(1.0);
                cuts.dedup();
                let mut total = Resp::default();
                for piece in cuts.windows(2) {
                    total += gl_integral(piece[0], piece[1], nodes.max(24), |mu| {
                        self.rc.response(t_of(mu)) * at.pdf(mu)
                    });
                }
                return total;
            }
            self.cm_fallbacks.fetch_add(1, Ordering::Relaxed);
        }
        self.rc.integrate(c0, c1, &|mu| at.pdf(mu), nodes, &breaks)
    }
}

pub(super) struct Continuum<'a> {
    pub(super) awr: f64,
    pub(super) z_t: i32,
    pub(super) a_t: i32,
    pub(super) ej_zap: i32,
    pub(super) m_ej: f64,
    pub(super) m_res: f64,
    pub(super) law1: &'a Law1,
    pub(super) lab: bool,
    pub(super) rc: Recoil,
    /// `--continuum-recoil evaluated`: per record `(E, yield * response)` of the evaluation's own residual-nucleus
    /// recoil spectrum (NJOY HEATR `getsix` label 400), interpolated linearly between records; replaces the
    /// momentum-conservation recoil.
    pub(super) evaluated_recoil: Option<Vec<(f64, Resp)>>,
}

/// Records bracketing `e` and the law blending them (`None` when one record applies).
fn bracket(energies: &[f64], laws: &[i32], e: f64) -> (usize, Option<(usize, i32)>) {
    let n = energies.len();
    if n == 1 || e <= energies[0] {
        return (0, None);
    }
    if e >= energies[n - 1] {
        return (n - 1, None);
    }
    let index = energies.partition_point(|energy| *energy <= e) - 1;
    let law = laws.get(index).copied().unwrap_or(2);
    if law == 1 {
        (index, None)
    } else {
        (index, Some((index + 1, law)))
    }
}

const GL3_NODES: [f64; 3] = [-0.774_596_669_241_483_4, 0.0, 0.774_596_669_241_483_4];
const GL3_WEIGHTS: [f64; 3] = [5.0 / 9.0, 8.0 / 9.0, 5.0 / 9.0];

impl Continuum<'_> {
    pub(super) fn kernel(&self, e: f64) -> Resp {
        if let Some(table) = &self.evaluated_recoil {
            return interpolate_records(table, e);
        }
        let energies: Vec<f64> = self.law1.energies.iter().map(|r| r.energy).collect();
        let (lo, hi) = bracket(&energies, &self.law1.laws, e);
        let low = self.record(&self.law1.energies[lo], e);
        match hi {
            None => low,
            Some((index, law)) => {
                let high = self.record(&self.law1.energies[index], e);
                blend_resp(law, energies[lo], energies[index], e, low, high)
            }
        }
    }

    /// Recoil response of one ejectile-energy-angle point `(E', f0, angular parameters)`.
    pub(super) fn point(&self, rec: &Law1Energy, i: usize, frac: f64, ep: f64, e: f64) -> Resp {
        let lerp = |a: f64, b: f64| a + frac * (b - a);
        let a1 = self.awr + 1.0;
        let (c0, c1) = if self.lab {
            (
                (e + self.m_ej * ep) / self.m_res,
                2.0 * (e * self.m_ej * ep).sqrt() / self.m_res,
            )
        } else {
            (
                e * self.m_res / (a1 * a1) + self.m_ej * ep / self.m_res,
                2.0 * (e * self.m_ej * ep).sqrt() / a1,
            )
        };
        let na = rec.na;
        let next = (i + 1).min(rec.eprime.len() - 1);
        let value = |k: usize| -> f64 {
            let first = rec.angular[i * na + k];
            if self.law1.lep == 2 {
                lerp(first, rec.angular[next * na + k])
            } else {
                first
            }
        };
        if self.law1.lang == 2 {
            let r = value(0);
            let a = if na >= 2 {
                value(1)
            } else {
                kalbach_a(self.z_t, self.a_t, self.ej_zap, e, ep)
            };
            self.rc.integrate(c0, c1, &|mu| km_pdf(a, r, mu), 8, &[])
        } else {
            let f0 = if self.law1.lep == 2 {
                lerp(rec.f0[i], rec.f0[next])
            } else {
                rec.f0[i]
            };
            if f0 <= 0.0 {
                return Resp::default();
            }
            let moments: Vec<f64> = (0..na).map(|k| value(k) / f0).collect();
            let record = AngularRecord::Legendre(moments);
            let nodes = (record.order() / 2 + 8).clamp(8, 40);
            self.rc.integrate(c0, c1, &|mu| record.pdf(mu), nodes, &[])
        }
    }

    /// Spectrum-averaged response of one incident-energy record at incident energy `e`.
    pub(super) fn record(&self, rec: &Law1Energy, e: f64) -> Resp {
        let nep = rec.eprime.len();
        let mut norm = 0.0;
        let mut total = Resp::default();
        for i in 0..rec.nd.min(nep) {
            let weight = rec.f0[i];
            norm += weight;
            if weight > 0.0 {
                total += self.point(rec, i, 0.0, rec.eprime[i], e) * weight;
            }
        }
        for i in rec.nd..nep.saturating_sub(1) {
            let (x0, x1) = (rec.eprime[i], rec.eprime[i + 1]);
            let (f0, f1) = (rec.f0[i], rec.f0[i + 1]);
            if x1 <= x0 {
                continue;
            }
            let width = x1 - x0;
            norm += if self.law1.lep == 1 {
                f0 * width
            } else {
                0.5 * (f0 + f1) * width
            };
            if f0 <= 0.0 && f1 <= 0.0 {
                continue;
            }
            for (node, weight) in GL3_NODES.iter().zip(GL3_WEIGHTS) {
                let frac = 0.5 * (node + 1.0);
                let ep = x0 + frac * width;
                let f = if self.law1.lep == 1 {
                    f0
                } else {
                    f0 + frac * (f1 - f0)
                };
                if f > 0.0 {
                    total += self.point(rec, i, frac, ep, e) * (f * weight * 0.5 * width);
                }
            }
        }
        if norm > 0.0 {
            total * (1.0 / norm)
        } else {
            Resp::default()
        }
    }
}

pub(super) struct Capture<'a> {
    pub(super) awr: f64,
    pub(super) q: Option<f64>,
    pub(super) photons: Option<(&'a Law1, &'a Tabulated)>,
    pub(super) rc: Recoil,
    /// NJOY HEATR `capdam`: one photon of the excitation energy, recoil `E/(A+1) + E_x^2 / (2 (A+1) m_n c^2)`
    /// with no photon-angle term (the cross term averages out), a single recoil energy per incident energy.
    pub(super) njoy_one_photon: bool,
    /// NJOY HEATR `tabsq6` (MF=6 photons): per incident-energy record the yield times the photon-averaged response
    /// of each photon's own recoil, `(E_record, response)`; `kernel` interpolates linearly between records.
    pub(super) per_photon: Option<Vec<(f64, Resp)>>,
}

/// `E[E'^2]` of the normalized photon spectrum of one record (discrete lines plus continuum).
fn record_second_moment(rec: &Law1Energy, lep: i32) -> Option<f64> {
    let nep = rec.eprime.len();
    let (mut norm, mut moment) = (0.0, 0.0);
    for i in 0..rec.nd.min(nep) {
        norm += rec.f0[i];
        moment += rec.f0[i] * rec.eprime[i] * rec.eprime[i];
    }
    for i in rec.nd..nep.saturating_sub(1) {
        let (x0, x1) = (rec.eprime[i], rec.eprime[i + 1]);
        let (f0, f1) = (rec.f0[i], rec.f0[i + 1]);
        if x1 <= x0 {
            continue;
        }
        let width = x1 - x0;
        norm += if lep == 1 {
            f0 * width
        } else {
            0.5 * (f0 + f1) * width
        };
        for (node, weight) in GL3_NODES.iter().zip(GL3_WEIGHTS) {
            let frac = 0.5 * (node + 1.0);
            let ep = x0 + frac * width;
            let f = if lep == 1 { f0 } else { f0 + frac * (f1 - f0) };
            moment += f * ep * ep * weight * 0.5 * width;
        }
    }
    (norm > 0.0).then(|| moment / norm)
}

/// `integral f(x) R(T(x)) dx / integral f(x) dx` over one `LAW=1` record: the discrete lines (probability `f0`) plus
/// the continuum density, linear inside a panel for `lep == 2` and a histogram for `lep == 1`. `recoil` maps the
/// tabulated abscissa `x` to the recoil energy and `cuts` are the abscissae where the response is not smooth; each
/// panel is split there and integrated by 8-point Gauss-Legendre. `None` when the spectrum has no weight.
fn spectrum_response<F: Fn(f64) -> f64>(
    rec: &Law1Energy,
    lep: i32,
    rc: &Recoil,
    recoil: F,
    cuts: &[f64],
) -> Option<Resp> {
    let nep = rec.eprime.len();
    let (mut norm, mut total) = (0.0, Resp::default());
    for i in 0..rec.nd.min(nep) {
        norm += rec.f0[i];
        if rec.f0[i] > 0.0 {
            total += rc.response(recoil(rec.eprime[i])) * rec.f0[i];
        }
    }
    for i in rec.nd..nep.saturating_sub(1) {
        let (x0, x1) = (rec.eprime[i], rec.eprime[i + 1]);
        let (f0, f1) = (rec.f0[i], rec.f0[i + 1]);
        if x1 <= x0 {
            continue;
        }
        norm += if lep == 1 {
            f0 * (x1 - x0)
        } else {
            0.5 * (f0 + f1) * (x1 - x0)
        };
        if f0 <= 0.0 && f1 <= 0.0 {
            continue;
        }
        let density = |x: f64| {
            if lep == 1 {
                f0
            } else {
                f0 + (x - x0) / (x1 - x0) * (f1 - f0)
            }
        };
        let mut edges = vec![x0, x1];
        edges.extend(cuts.iter().copied().filter(|x| *x > x0 && *x < x1));
        edges.sort_by(f64::total_cmp);
        for piece in edges.windows(2) {
            total += gl_integral(piece[0], piece[1], 8, |x| {
                rc.response(recoil(x)) * density(x)
            });
        }
    }
    (norm > 0.0).then(|| total * (1.0 / norm))
}

/// Photon-averaged response of one `LAW=1` photon record when every photon's recoil `E_g^2 / (2 (A + 1) m_n c^2)`
/// is partitioned separately (NJOY HEATR `tabsq6`, heatr.f90:4135-4212): `sum_i p_i R(T_i) / sum_i p_i` over the
/// discrete lines and the continuum density. `rc` is the capture recoil. Each continuum panel is split at the
/// photon energies whose recoil reaches `E_d` and the two NRT breakpoints, then integrated by 8-point
/// Gauss-Legendre (NJOY: 4-point over the whole panel); the density is linear inside a panel for `lep == 2`.
/// `None` when the spectrum has no weight.
pub(super) fn per_photon_record_response(
    rec: &Law1Energy,
    lep: i32,
    rc: &Recoil,
    a1: f64,
) -> Option<Resp> {
    let scale = 1.0 / (2.0 * a1 * NEUTRON_REST_EV);
    let cuts: Vec<f64> = rc
        .breakpoints()
        .iter()
        .filter(|t| t.is_finite() && **t > 0.0)
        .map(|t| (t / scale).sqrt())
        .collect();
    spectrum_response(rec, lep, rc, |x| x * x * scale, &cuts)
}

/// Per-record `(E, yield * response)` of an evaluated residual-nucleus recoil spectrum read as laboratory recoil
/// energies (`--continuum-recoil evaluated`; NJOY HEATR `getsix` label 400 with the record values interpolated
/// linearly in `E` and multiplied by the yield). Panels are split where the response is not smooth and integrated by
/// 8-point Gauss-Legendre (HEATR: trapezoid on the damage function). `None` when a record has no weight.
pub(super) fn recoil_spectrum_table(
    law1: &Law1,
    yield_table: &Tabulated,
    rc: &Recoil,
) -> Option<Vec<(f64, Resp)>> {
    let cuts: Vec<f64> = rc
        .breakpoints()
        .iter()
        .copied()
        .filter(|t| t.is_finite() && *t > 0.0)
        .collect();
    law1.energies
        .iter()
        .map(|rec| {
            let response = spectrum_response(rec, law1.lep, rc, |x| x, &cuts)?;
            let multiplicity = yield_table.evaluate(rec.energy).unwrap_or(0.0);
            Some((rec.energy, response * multiplicity))
        })
        .collect()
}

/// Per-record `(E, yield * photon-averaged response)` of the evaluated capture photons for the per-photon mode
/// (`tabsq6` applies the yield at each record energy); `None` when a record has no spectrum weight.
pub(super) fn per_photon_table(
    law1: &Law1,
    yield_table: &Tabulated,
    rc: &Recoil,
    a1: f64,
) -> Option<Vec<(f64, Resp)>> {
    law1.energies
        .iter()
        .map(|rec| {
            let response = per_photon_record_response(rec, law1.lep, rc, a1)?;
            let multiplicity = yield_table.evaluate(rec.energy).unwrap_or(0.0);
            Some((rec.energy, response * multiplicity))
        })
        .collect()
}

/// Linear interpolation of a per-record table at `e`; the end records apply outside the tabulated range.
pub(super) fn interpolate_records(table: &[(f64, Resp)], e: f64) -> Resp {
    let n = table.len();
    if n == 1 || e <= table[0].0 {
        return table[0].1;
    }
    if e >= table[n - 1].0 {
        return table[n - 1].1;
    }
    let hi = table.partition_point(|(energy, _)| *energy <= e);
    let ((e0, low), (e1, high)) = (table[hi - 1], table[hi]);
    blend_resp(2, e0, e1, e, low, high)
}

impl Capture<'_> {
    /// `E[sum of photon energies squared]` per capture (eV^2): the evaluated photon multiplicity times the
    /// second moment of its spectrum, else the excitation energy emitted as one photon.
    fn photon_energy_squared(&self, e: f64) -> f64 {
        if let Some((law1, yield_table)) = self.photons {
            let energies: Vec<f64> = law1.energies.iter().map(|r| r.energy).collect();
            let (lo, hi) = bracket(&energies, &law1.laws, e);
            let low = record_second_moment(&law1.energies[lo], law1.lep);
            let moment = match (low, hi) {
                (Some(low), None) => Some(low),
                (Some(low), Some((index, law))) => {
                    record_second_moment(&law1.energies[index], law1.lep)
                        .map(|high| interpolate(law, energies[lo], energies[index], e, low, high))
                }
                _ => None,
            };
            if let Some(moment) = moment {
                return yield_table.evaluate(e).unwrap_or(0.0) * moment;
            }
        }
        let a1 = self.awr + 1.0;
        let excitation = self.q.unwrap_or(0.0) + self.awr * e / a1;
        excitation * excitation
    }

    pub(super) fn kernel(&self, e: f64) -> Resp {
        if let Some(table) = &self.per_photon {
            return interpolate_records(table, e);
        }
        let a1 = self.awr + 1.0;
        let t0 = e / a1;
        let tg = self.photon_energy_squared(e) / (2.0 * a1 * NEUTRON_REST_EV);
        let c0 = t0 + tg;
        let c1 = if self.njoy_one_photon {
            0.0
        } else {
            2.0 * (t0 * tg).sqrt()
        };
        self.rc.integrate(c0, c1, &|_| 0.5, 8, &[])
    }
}

pub(super) enum Model<'a> {
    TwoBody(TwoBody<'a>),
    Continuum(Continuum<'a>),
    Capture(Capture<'a>),
}

impl Model<'_> {
    pub(super) fn kernel(&self, e: f64) -> Resp {
        match self {
            Self::TwoBody(model) => model.kernel(e),
            Self::Continuum(model) => model.kernel(e),
            Self::Capture(model) => model.kernel(e),
        }
    }

    /// Energies where the damage onset or reaction threshold lies, to seed the grid.
    pub(super) fn onsets(&self, ed: f64) -> Vec<f64> {
        match self {
            Self::TwoBody(model) => {
                let a1 = model.awr + 1.0;
                let mut onsets = Vec::new();
                if model.q < 0.0 {
                    onsets.push(-model.q * a1 / model.awr);
                }
                if model.q == 0.0 && model.m_ej == 1.0 && (model.m_res - model.awr).abs() < 1e-9 {
                    // elastic: T_max = 4 A E / (A + 1)^2 reaches E_d
                    onsets.push(ed * a1 * a1 / (4.0 * model.awr));
                }
                onsets
            }
            _ => Vec::new(),
        }
    }
}
