//! Voigt-profile (uw2) evaluation and the PURR lookup tables.

use super::*;

// ---------------------------------------------------------------------------
// uw2: complex probability integral w(z), faithful port of PURR's evaluator.
// Returns (Re w, Im w) for z = rez + i*aim1.
// ---------------------------------------------------------------------------

pub(super) fn uw2(rez: f64, aim1: f64) -> (f64, f64) {
    const C1: f64 = 1.1283792;
    const C2: f64 = 1.5;
    const UP: f64 = 1.0e15;
    const DN: f64 = 1.0e-15;
    const BRK1: f64 = 1.25;
    const BRK2: f64 = 5.0;
    const BRK3: f64 = 1.863636;
    const BRK4: f64 = 4.1;
    const BRK5: f64 = 1.71;
    const BRK6: f64 = 2.89;
    const BRK7: f64 = 1.18;
    const BRK8: f64 = 5.76;
    const BRK9: f64 = 1.5;
    const EPS: f64 = 1.0e-7;

    let rpi = PI.sqrt();
    let mut aimz = aim1.abs();
    let abrez = rez.abs();
    if abrez + aimz == 0.0 {
        return (1.0, 0.0);
    }
    let r2 = rez * rez;
    let ai2 = aimz * aimz;

    // Fortran region selection: reach label 350 (kw=1 path) when
    //   c1 OR c2 OR (r2+brk5*ai2 >= brk6 AND r2+brk7*ai2 < brk8 AND aimz >= brk9)
    // and kw stays 1 only for aim1 >= 0; otherwise the Taylor branch runs.
    let reach350 = abrez + BRK1 * aimz - BRK2 > 0.0
        || abrez + BRK3 * aimz - BRK4 > 0.0
        || (r2 + BRK5 * ai2 - BRK6 >= 0.0 && r2 + BRK7 * ai2 - BRK8 < 0.0 && aimz - BRK9 >= 0.0);
    let kw_asymptotic = reach350 && aim1 >= 0.0;
    if !kw_asymptotic {
        aimz = aim1;
    }

    let mut rew;
    let mut aimw;
    if kw_asymptotic {
        // Asymptotic continued fraction (Fortran labels 370/380/390).
        let rv = 2.0 * (r2 - ai2);
        let ak = 4.0 * rez * aimz;
        let mut c = -C1 * aimz;
        let mut d = C1 * rez;
        let mut a = 0.0;
        let mut b = 0.0;
        let mut am = rv - 1.0;
        let mut el = ak;
        let mut g = 1.0;
        let mut h = 0.0;
        let mut aak = 1.0;
        let mut iterations = 0usize;
        rew = 0.0;
        aimw = 0.0;
        loop {
            iterations += 1;
            assert!(
                iterations < 100_000,
                "uw2 asymptotic branch failed to converge"
            );
            // label 380: coefficients for this level
            let ajtemp = 2.0 * aak;
            let temp4 = (1.0 - ajtemp) * ajtemp;
            let ajp = rv - (4.0 * aak + 1.0);
            // label 480: shared recurrence
            let mut tempc = ajp * c + temp4 * a - ak * d;
            let mut tempd = ajp * d + temp4 * b + ak * c;
            let mut temel = ajp * el + temp4 * h + ak * am;
            let mut tempm = ajp * am + temp4 * g - ak * el;
            a = c;
            b = d;
            g = am;
            h = el;
            c = tempc;
            d = tempd;
            am = tempm;
            el = temel;
            let mag = tempm.abs() + temel.abs();
            if mag >= UP {
                for v in [
                    &mut c, &mut d, &mut am, &mut el, &mut tempc, &mut tempd, &mut tempm,
                    &mut temel,
                ] {
                    *v *= DN;
                }
            } else if mag <= DN {
                for v in [
                    &mut c, &mut d, &mut am, &mut el, &mut tempc, &mut tempd, &mut tempm,
                    &mut temel,
                ] {
                    *v *= UP;
                }
            }
            // label 390: next level + convergence
            aak += 1.0;
            let pr = rew;
            let pim = aimw;
            let amagn = tempm * tempm + temel * temel;
            rew = (tempc * tempm + tempd * temel) / amagn;
            aimw = (tempm * tempd - temel * tempc) / amagn;
            if (rew - pr).abs() < EPS {
                if rez == 0.0 {
                    return (rew, 0.0);
                }
                if (aimw - pim).abs() < EPS {
                    return (rew, aimw);
                }
            }
        }
    } else {
        // Taylor series branch (Fortran labels 420/430/440/470).
        let temp1 = r2 + ai2;
        let temp2 = 2.0 * temp1 * temp1;
        let aj = -(r2 - ai2) / temp2;
        let ak = 2.0 * rez * aimz / temp2;
        let mut c = 0.0;
        let mut b = 0.0;
        let mut d = 0.0;
        let mut a = 1.0;
        let mut g = 0.0;
        let mut h = 0.0;
        let mut am = 1.0;
        let mut el = 0.0;
        let mut ajsig = 0.0;
        let sigp = C2;
        let expon = (temp2 * aj).exp();
        let expc = expon * (temp2 * ak).cos();
        let exps = -expon * (temp2 * ak).sin();
        let mut sig2p = 2.0 * sigp;
        let mut iterations = 0usize;
        rew = 0.0;
        aimw = 0.0;
        loop {
            iterations += 1;
            assert!(iterations < 100_000, "uw2 Taylor branch failed to converge");
            // label 430: coefficients for this term
            let aj4sig = 4.0 * ajsig;
            let aj4sm1 = aj4sig - 1.0;
            let temp3 = 1.0 / (aj4sm1 * (aj4sig + 3.0));
            let tt4 = sig2p * (2.0 * ajsig - 1.0);
            let temp4 = tt4 / (aj4sm1 * (aj4sig + 1.0) * (aj4sig - 3.0) * aj4sm1);
            let ajp = aj + temp3;
            // label 480: shared recurrence
            let mut tempc = ajp * c + temp4 * a - ak * d;
            let mut tempd = ajp * d + temp4 * b + ak * c;
            let mut temel = ajp * el + temp4 * h + ak * am;
            let mut tempm = ajp * am + temp4 * g - ak * el;
            a = c;
            b = d;
            g = am;
            h = el;
            c = tempc;
            d = tempd;
            am = tempm;
            el = temel;
            let mag = tempm.abs() + temel.abs();
            if mag >= UP {
                for v in [
                    &mut c, &mut d, &mut am, &mut el, &mut tempc, &mut tempd, &mut tempm,
                    &mut temel,
                ] {
                    *v *= DN;
                }
            } else if mag <= DN {
                for v in [
                    &mut c, &mut d, &mut am, &mut el, &mut tempc, &mut tempd, &mut tempm,
                    &mut temel,
                ] {
                    *v *= UP;
                }
            }
            // label 440: term contribution + convergence
            ajsig += 1.0;
            let temp7 = rpi * (am * am + el * el);
            let refr = (aimz * (c * am + d * el) - rez * (am * d - c * el)) / temp7 / temp1;
            let aimf = (aimz * (am * d - c * el) + rez * (c * am + d * el)) / temp7 / temp1;
            let pr = rew;
            let pim = aimw;
            rew = expc - refr;
            aimw = exps - aimf;
            if (rew - pr).abs() < EPS {
                if rez == 0.0 {
                    return (rew, 0.0);
                }
                if (aimw - pim).abs() < EPS {
                    return (rew, aimw);
                }
            }
            // label 470
            sig2p = 2.0 * ajsig;
        }
    }
}

/// PURR's Voigt lookup tables (`uwtab2`): `tr`/`ti` on the coarse 0.1 y-grid
/// covering y >= 0.5 and `trs`/`tis` on the fine 0.02 y-grid for y < 0.5.
/// Fortran `(i, j)` indices map to `[i-1][j-1]` here.
pub(super) struct VoigtTables {
    pub(super) tr: [[f64; 27]; 41],
    pub(super) ti: [[f64; 27]; 41],
    pub(super) trs: [[f64; 27]; 41],
    pub(super) tis: [[f64; 27]; 41],
}

pub(super) fn build_voigt_tables() -> VoigtTables {
    let mut tables = VoigtTables {
        tr: [[0.0; 27]; 41],
        ti: [[0.0; 27]; 41],
        trs: [[0.0; 27]; 41],
        tis: [[0.0; 27]; 41],
    };
    let mut ax = [0.0f64; 41];
    ax[0] = -0.1;
    ax[1] = 0.0;
    for i in 2..41 {
        ax[i] = ax[i - 1] + 0.1;
    }
    let mut ay = [0.0f64; 27];
    ay[0] = 0.4;
    ay[1] = 0.5;
    for j in 2..27 {
        ay[j] = ay[j - 1] + 0.1;
    }
    for i in 1..41 {
        for j in 0..27 {
            let (rew, aimw) = uw2(ax[i], ay[j]);
            tables.tr[i][j] = rew;
            tables.ti[i][j] = aimw;
        }
    }
    for j in 0..27 {
        tables.tr[0][j] = tables.tr[2][j];
        tables.ti[0][j] = -tables.ti[2][j];
        tables.ti[1][j] = 0.0;
    }
    let mut ays = [0.0f64; 27];
    ays[0] = -0.02;
    ays[1] = 0.0;
    for j in 2..27 {
        ays[j] = ays[j - 1] + 0.02;
    }
    for i in 1..41 {
        for j in 0..27 {
            let (rew, aimw) = uw2(ax[i], ays[j]);
            tables.trs[i][j] = rew;
            tables.tis[i][j] = aimw;
        }
    }
    for j in 0..27 {
        tables.trs[0][j] = tables.trs[2][j];
        tables.tis[0][j] = -tables.tis[2][j];
        tables.tis[1][j] = 0.0;
    }
    tables
}
