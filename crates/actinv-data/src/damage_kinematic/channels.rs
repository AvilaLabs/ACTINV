//! Channel selection by MT and construction of the channel model of one MT.

use super::channel_models::{
    per_photon_table, recoil_spectrum_table, Capture, Continuum, Model, TwoBody,
};
use super::kinematics::{ejectile_mass, ejectile_zap, Recoil};
use super::numerics::Resp;
use super::options::{CapturePhotons, ContinuumRecoil};
use crate::endf_distributions::{AngularDistribution, DamageEndf, Mf6Body, Mf6Data, Mf6Particle};
use std::collections::BTreeSet;
use std::sync::atomic::AtomicUsize;

/// Which table partial an MT belongs to (NJOY's MT=445/446/447 grouping).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Partial {
    Elastic,
    Inelastic,
    Disappearance,
}

pub(super) fn level_range(mt: i32) -> bool {
    matches!(
        mt,
        51..=90 | 600..=648 | 650..=698 | 700..=748 | 750..=798 | 800..=848
    )
}

pub(super) fn continuum_mt(mt: i32) -> bool {
    matches!(mt, 91 | 649 | 699 | 749 | 799 | 849)
}

pub(super) fn lumped_charged(mt: i32) -> bool {
    matches!(mt, 103..=107)
}

pub(super) fn partial_of(mt: i32) -> Option<Partial> {
    match mt {
        2 => Some(Partial::Elastic),
        51..=91 => Some(Partial::Inelastic),
        102..=120 | 600..=849 => Some(Partial::Disappearance),
        _ => None,
    }
}

/// MTs that are redundant sums of others when their parts are present, or never a damage channel.
pub(super) fn is_redundant(mt: i32, present: &BTreeSet<i32>) -> bool {
    let any = |range: std::ops::RangeInclusive<i32>| present.iter().any(|m| range.contains(m));
    match mt {
        1 | 3 | 27 | 101 => true,
        4 => any(50..=91),
        16 => any(875..=891),
        18 => [19, 20, 21, 38].iter().any(|m| present.contains(m)),
        103 => any(600..=649),
        104 => any(650..=699),
        105 => any(700..=749),
        106 => any(750..=799),
        107 => any(800..=849),
        _ => false,
    }
}

/// MTs considered by the damage method: elastic, the non-elastic reaction channels and discrete (n,2n) levels.
pub(super) fn is_channel_mt(mt: i32) -> bool {
    matches!(mt, 2 | 4..=200 | 600..=849 | 875..=891)
}

pub(super) struct Context {
    pub(super) z: i32,
    pub(super) a_nucleon: i32,
    pub(super) awr: f64,
    pub(super) ed: f64,
    pub(super) arc: Option<(f64, f64, f64)>,
}

/// Whether an MF=6 ejectile's distribution is in the laboratory frame. LCT=3 gives light particles (ZAP 1 to 2004,
/// neutron to alpha) in the centre of mass and heavier products in the laboratory (as NJOY's groupr reads it).
pub(super) fn light_ejectile_in_lab(lct: i32, ej_zap: i32) -> bool {
    lct == 1 || (lct == 3 && !(1..=2004).contains(&ej_zap))
}

fn find_product(products: &[Mf6Particle], zap: i32, want_law: i32) -> Option<&Mf6Particle> {
    products
        .iter()
        .find(|product| product.zap == zap && product.law == want_law)
}

/// The residual-nucleus recoil subsection of an MF=6 section as a per-record response table, when HEATR would read
/// it as a laboratory energy spectrum: a heavy product (`ZAP > 2004`) with a `LAW=1` distribution under `LCT=1` or
/// `LCT=3` (getsix, heatr.f90:3155-3157). Anything else (`LAW=4` two-body recoils, centre-of-mass recoil
/// spectra, no recoil subsection) returns `None` and the kinematic recoil applies.
pub(super) fn evaluated_recoil_table(data: &Mf6Data, rc: &Recoil) -> Option<Vec<(f64, Resp)>> {
    if !matches!(data.lct, 1 | 3) {
        return None;
    }
    data.products
        .iter()
        .find_map(|product| match &product.body {
            Mf6Body::Law1(law1)
                if product.zap > 2004
                    && !law1.energies.is_empty()
                    && law1.energies.iter().all(|rec| rec.eprime.len() >= 2) =>
            {
                recoil_spectrum_table(law1, &product.yield_table, rc)
            }
            _ => None,
        })
}

/// Build the channel model of one MT, or the reason the channel is not covered.
pub(super) fn build_model<'a>(
    mt: i32,
    ctx: &Context,
    endf: &'a DamageEndf,
    capture_photons: CapturePhotons,
    continuum_recoil: ContinuumRecoil,
) -> Result<Model<'a>, String> {
    let awr = ctx.awr;
    let z = f64::from(ctx.z);
    let q_of = |mt: i32| endf.q.get(&mt).map(|q| q.qi_ev);
    if mt == 102 {
        let q = q_of(102);
        let photons = if capture_photons == CapturePhotons::OnePhoton {
            None
        } else {
            endf.mf6
                .get(&102)
                .and_then(|data| data.as_ref().ok())
                .and_then(|data| {
                    data.products
                        .iter()
                        .find_map(|product| match &product.body {
                            Mf6Body::Law1(law1)
                                if product.zap == 0 && !law1.energies.is_empty() =>
                            {
                                Some((law1, &product.yield_table))
                            }
                            _ => None,
                        })
                })
        };
        let rc = Recoil::new(z, awr + 1.0, z, awr, ctx.ed, ctx.arc);
        // per-photon needs a weighted spectrum in every record; otherwise it is the one-photon treatment
        let per_photon = match (capture_photons, photons) {
            (CapturePhotons::PerPhoton, Some((law1, yield_table))) => {
                per_photon_table(law1, yield_table, &rc, awr + 1.0)
            }
            _ => None,
        };
        let photons = match capture_photons {
            CapturePhotons::PerPhoton if per_photon.is_none() => None,
            _ => photons,
        };
        if photons.is_none() && q.is_none() {
            return Err(
                "no evaluated photon spectrum and no Q value for the excitation energy".into(),
            );
        }
        return Ok(Model::Capture(Capture {
            awr,
            q,
            photons,
            rc,
            njoy_one_photon: capture_photons == CapturePhotons::OnePhoton
                || (capture_photons == CapturePhotons::PerPhoton && per_photon.is_none()),
            per_photon,
        }));
    }
    let ej_zap = ejectile_zap(mt).ok_or("no single-ejectile kinematics for this MT")?;
    let z_ej = f64::from(ej_zap / 1000);
    if continuum_mt(mt) || lumped_charged(mt) {
        let data = endf
            .mf6
            .get(&mt)
            .ok_or("no MF=6 distribution")?
            .as_ref()
            .map_err(|error| format!("MF=6 not readable: {error}"))?;
        let product = data
            .products
            .iter()
            .find(|product| product.zap == ej_zap && matches!(product.body, Mf6Body::Law1(_)))
            .ok_or("no MF=6 LAW=1 distribution for the ejectile")?;
        let Mf6Body::Law1(law1) = &product.body else {
            return Err("no MF=6 LAW=1 distribution for the ejectile".into());
        };
        if !matches!(law1.lang, 1 | 2) {
            return Err(format!("MF=6 LAW=1 LANG={} is not supported", law1.lang));
        }
        if law1.energies.is_empty()
            || law1.energies.iter().any(|rec| {
                rec.eprime.len() < 2
                    || (law1.lang == 2 && rec.na == 0)
                    || rec.angular.len() != rec.eprime.len() * rec.na
            })
        {
            return Err("MF=6 LAW=1 record is empty or lacks angular parameters".into());
        }
        if product.yield_table.y.iter().any(|y| (y - 1.0).abs() > 1e-6) {
            return Err("ejectile multiplicity differs from one".into());
        }
        let m_ej = if product.awp > 0.0 {
            product.awp
        } else {
            ejectile_mass(ej_zap).ok_or("unknown ejectile mass")?
        };
        let m_res = awr + 1.0 - m_ej;
        let rc = Recoil::new(z - z_ej, m_res, z, awr, ctx.ed, ctx.arc);
        let evaluated_recoil = if continuum_recoil == ContinuumRecoil::Evaluated {
            evaluated_recoil_table(data, &rc)
        } else {
            None
        };
        return Ok(Model::Continuum(Continuum {
            awr,
            z_t: ctx.z,
            a_t: ctx.a_nucleon,
            ej_zap,
            m_ej,
            m_res,
            law1,
            lab: light_ejectile_in_lab(data.lct, ej_zap),
            rc,
            evaluated_recoil,
        }));
    }
    // discrete two-body: MF=4 first, then MF=6 LAW=2
    let q = if mt == 2 {
        0.0
    } else {
        q_of(mt).ok_or("no MF=3 Q value")?
    };
    let (dist, lab, m_ej): (&AngularDistribution, bool, f64) = match endf.mf4.get(&mt) {
        Some(Ok(mf4)) => (
            &mf4.distribution,
            mf4.lct == 1,
            ejectile_mass(ej_zap).ok_or("unknown ejectile mass")?,
        ),
        Some(Err(error)) => return Err(format!("MF=4 not readable: {error}")),
        None => {
            let data = endf
                .mf6
                .get(&mt)
                .ok_or("no MF=4 or MF=6 angular distribution")?
                .as_ref()
                .map_err(|error| format!("MF=6 not readable: {error}"))?;
            let product = find_product(&data.products, ej_zap, 2)
                .ok_or("no MF=6 LAW=2 distribution for the ejectile")?;
            let Mf6Body::Law2(dist) = &product.body else {
                return Err("no MF=6 LAW=2 distribution for the ejectile".into());
            };
            let m_ej = if product.awp > 0.0 {
                product.awp
            } else {
                ejectile_mass(ej_zap).ok_or("unknown ejectile mass")?
            };
            (dist, light_ejectile_in_lab(data.lct, ej_zap), m_ej)
        }
    };
    let m_res = awr + 1.0 - m_ej;
    Ok(Model::TwoBody(TwoBody {
        awr,
        m_ej,
        m_res,
        q,
        lab,
        dist,
        rc: Recoil::new(z - z_ej, m_res, z, awr, ctx.ed, ctx.arc),
        cm_fallbacks: AtomicUsize::new(0),
    }))
}
