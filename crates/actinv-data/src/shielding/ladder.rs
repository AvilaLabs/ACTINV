//! Resonance ladders (ladr2) and the zoned Voigt accumulation with probability-table moments (unrest).

use super::*;

// ---------------------------------------------------------------------------
// ladr2: one resonance ladder over [elow, ehigh] with stratified draws.
// ---------------------------------------------------------------------------

pub(super) struct LadderResonance {
    pub(super) er: f64,
    pub(super) gnr: f64,
    pub(super) gfr: f64,
    pub(super) ggr: f64,
    pub(super) gt: f64,
}

pub(super) fn ladr2(
    seq: &SeqParams,
    draws: &mut [Stratified; 4],
    elow: f64,
    ehigh: f64,
    nermax: usize,
) -> Result<Vec<LadderResonance>, String> {
    const START: f64 = 19.9999;
    let dcon = seq.dbar * (4.0 / PI).sqrt();
    let mut resonances: Vec<LadderResonance> = Vec::new();
    let mut er = elow + dcon * draws[0].draw();
    loop {
        if resonances.len() >= nermax {
            return Err("ladr2: too many resonances in ladder".into());
        }
        if !resonances.is_empty() {
            er += dcon * (-draws[0].draw().ln()).sqrt();
        }
        if er > ehigh {
            break;
        }
        let mut gn = seq.cgn;
        let mut gf = seq.cgf;
        let mut gx = seq.cgx;
        let gg = seq.cgg;
        let ndf = seq.ndfn;
        if ndf > 0 {
            gn /= f64::from(ndf);
        }
        let n = ((1.0 + START * draws[1].draw()) as usize).clamp(1, 20);
        gn *= CHISQ[n - 1][(ndf.clamp(1, 4) - 1) as usize];
        if seq.cgf != 0.0 && seq.ndff != 0 {
            let ndf = seq.ndff;
            if ndf > 0 {
                gf /= f64::from(ndf);
            }
            let n = ((1.0 + START * draws[2].draw()) as usize).clamp(1, 20);
            gf *= CHISQ[n - 1][(ndf.clamp(1, 4) - 1) as usize];
        }
        if seq.cgx != 0.0 && seq.ndfx != 0 {
            let ndf = seq.ndfx;
            if ndf > 0 {
                gx /= f64::from(ndf);
            }
            let dn = 20.0 - 20.0 / 10000.0;
            let n = ((1.0 + dn * draws[3].draw()) as usize).clamp(1, 20);
            gx *= CHISQ[n - 1][(ndf.clamp(1, 4) - 1) as usize];
        }
        let gt = gn + gf + gg + gx;
        resonances.push(LadderResonance {
            er,
            gnr: gn / gt,
            gfr: gf / gt,
            ggr: gg / gt,
            gt,
        });
    }
    Ok(resonances)
}

// ---------------------------------------------------------------------------
// unrest: cross-section accumulation on a fixed uniform grid over the
// estimator window, Bondarenko moments, probability table, and the final
// renormalization to the analytic infinite-dilution values (the emitted
// MT=152 convention).
// ---------------------------------------------------------------------------

pub(crate) struct BondarenkoResult {
    /// `sigf[channel][sigma0][temp]`; channels 0..4 = total, elastic, fission,
    /// capture, p1-total.
    pub(crate) sigf: Vec<Vec<Vec<f64>>>,
    /// Ladder-averaged unshielded (total, elastic, fission, capture);
    /// emitted per node as a sampling diagnostic.
    pub(crate) mean_unshielded: [f64; 4],
    /// Percent standard deviation across ladders (same ordering).
    pub(crate) ladder_sigma_percent: [f64; 4],
    pub(crate) nres: usize,
    /// Direct-sampling Bondarenko xs (pre-ptable estimate, same channels).
    pub(crate) sigf_direct: Vec<Vec<Vec<f64>>>,
    /// MT=153-equivalent probability tables per temperature:
    /// `ptable[temp] = (bounds[nbin], [prob, total, elastic, fission, capture][nbin])`.
    pub(crate) ptable: Vec<([f64; 20], [[f64; 20]; 5])>,
}

#[expect(
    clippy::too_many_arguments,
    reason = "mirrors the argument list of NJOY2016 unresr so the port can be read against it"
)]
pub(super) fn unrest(
    seqs: &[SeqParams],
    bkg: [f64; 4],
    spot: f64,
    sigi: [f64; 4],
    tables: &VoigtTables,
    sig0: &[f64],
    temps: &[f64],
    nladr: usize,
    ngrid: usize,
    nbin: usize,
    nermax: usize,
) -> Result<BondarenkoResult, String> {
    const CON1R: f64 = 31.83;
    const CON2R: f64 = 20.0;
    const BREAK1: f64 = 0.5;
    const BREAK2: f64 = 3.9;
    const BIG: f64 = 1.0e6;
    const C1: f64 = 0.5641895835;
    const C2R: f64 = 0.2752551;
    const C3: f64 = 2.724745;
    const C4: f64 = 0.5124242;
    const C5: f64 = 0.05176536;
    const D1: f64 = 0.4613135;
    const D2: f64 = 0.1901635;
    const D3: f64 = 0.09999216;
    const D4: f64 = 1.7844927;
    const D5: f64 = 0.002883894;
    const D6: f64 = 5.5253437;
    const NAVOID: usize = 300;

    let nsig0 = sig0.len();
    let ntemp = temps.len();
    let rpi = PI.sqrt();
    let dmin = seqs.iter().map(|s| s.dbar).fold(f64::INFINITY, f64::min);
    let dbarin: f64 = seqs.iter().map(|s| 1.0 / s.dbar).sum();
    if !dmin.is_finite() || dmin <= 0.0 || dbarin <= 0.0 {
        return Err("unrest: no resonance sequences".into());
    }
    let erange = 9.0 * nermax as f64 * dmin / 10.0;
    let nres = (erange * dbarin) as usize;
    let elow = 10.0;
    let ehigh = elow + erange;
    let emin = elow + NAVOID as f64 / dbarin;
    let emax = ehigh - NAVOID as f64 / dbarin;
    let espan = emax - emin;
    if nres == 0 || emax < emin {
        return Err("unrest: bad estimator window (increase dmin)".into());
    }
    let nrest = nres.saturating_sub(2 * NAVOID);

    let mut bval = vec![vec![vec![0.0f64; ntemp]; nsig0]; 7];
    let mut tabl = vec![vec![vec![0.0f64; ntemp]; 5]; nbin];
    let mut tval = vec![vec![0.0f64; ntemp]; nbin];
    let mut tmin = vec![0.0f64; ntemp];
    let mut tmax = vec![0.0f64; ntemp];
    let mut tsum = vec![0.0f64; ntemp];
    let mut bounds_init = vec![false; ntemp];

    let mut tav = 0.0;
    let mut tvar = 0.0;
    let mut eav = 0.0;
    let mut evar = 0.0;
    let mut fav = 0.0;
    let mut fvar = 0.0;
    let mut cav = 0.0;
    let mut cvar = 0.0;

    // Observation grid: PURR draws a fresh random 10000-point grid per ladder;
    // the deterministic port uses a uniform grid whose cell phase rotates per
    // ladder inside the loop below, so the ensemble sees ngrid*nladr distinct
    // sorted positions — the same coverage, declared and reproducible.
    let mut es: Vec<f64> = (0..ngrid)
        .map(|i| emin + espan * (i as f64 + 0.5) / ngrid as f64)
        .collect();
    let mut xs = vec![0.0f64; ngrid];
    let mut cap = vec![vec![0.0f64; ngrid]; ntemp];
    let mut fis = vec![vec![0.0f64; ngrid]; ntemp];
    let mut els = vec![vec![0.0f64; ngrid]; ntemp];

    for iladr in 0..nladr {
        // Rotate the observation grid's cell phase for this ladder.
        let phase = ((iladr * STRAT_STEP) % NSTRAT) as f64 / NSTRAT as f64;
        for (i, v) in es.iter_mut().enumerate() {
            *v = emin + espan * (i as f64 + phase) / ngrid as f64;
        }
        for it in 0..ntemp {
            for ie in 0..ngrid {
                cap[it][ie] = 0.0;
                fis[it][ie] = 0.0;
                els[it][ie] = spot;
            }
        }
        for (k, seq) in seqs.iter().enumerate() {
            let mut draws: [Stratified; 4] = std::array::from_fn(|p| Stratified::new(iladr, k, p));
            let resonances = ladr2(seq, &mut draws, elow, ehigh, nermax)?;
            for (itemp, &temp) in temps.iter().enumerate() {
                let ctx = seq.cth * (TREF_K / temp).sqrt();
                for res in &resonances {
                    let chek1 = CON1R * res.gt;
                    let chek2 = CON2R / ctx;
                    let delr = chek1 + chek1.max(chek2);
                    let elo = res.er - delr;
                    let ehi = res.er + delr;
                    let i0 = es.partition_point(|&v| v < elo);
                    let i7 = es.partition_point(|&v| v <= ehi).saturating_sub(1);
                    if i0 >= ngrid || i7 < i0 || i7 >= ngrid {
                        continue;
                    }
                    let y = ctx * res.gt / 2.0;
                    let yy = y * y;
                    let szy = seq.csz * res.gnr * rpi * y;
                    let cc2 = szy * (seq.cc2p - 1.0 + res.gnr);
                    let cs2 = szy * seq.cs2p;
                    let ccg = szy * res.ggr;
                    let ccf = szy * res.gfr;
                    for ie in i0..=i7 {
                        xs[ie] = ctx * (es[ie] - res.er);
                    }
                    for ie in i0..=i7 {
                        let x = xs[ie];
                        let ax = x.abs();
                        // PURR's piecewise Voigt scheme: asymptotic for
                        // |x|>100 or y>100; rational-1 for |x|>6 or y>6;
                        // rational-2 for |x|>3.9 or y>3; table interpolation
                        // otherwise (trs/tis for y<0.5, tr/ti for y>=0.5).
                        let (rew, aimw) = if y > 100.0 || ax > 100.0 {
                            let test = x * x + yy;
                            let a1 = C1 / test;
                            (y * a1, x * a1)
                        } else if ax > 6.0 || y > 6.0 {
                            let a1 = x * x - yy;
                            let a2 = 2.0 * x * y;
                            let a3 = a2 * a2;
                            let temp1 = a2 * x;
                            let temp2 = a2 * y;
                            let a4 = a1 - C2R;
                            let a5 = a1 - C3;
                            let f1 = C4 / (a4 * a4 + a3);
                            let f2 = C5 / (a5 * a5 + a3);
                            (
                                f1 * (temp1 - a4 * y) + f2 * (temp1 - a5 * y),
                                f1 * (a4 * x + temp2) + f2 * (a5 * x + temp2),
                            )
                        } else if ax > BREAK2 || y > 3.0 {
                            let a1 = x * x - yy;
                            let a2 = 2.0 * x * y;
                            let a3 = a2 * a2;
                            let temp1 = a2 * x;
                            let temp2 = a2 * y;
                            let a4 = a1 - D2;
                            let a5 = a1 - D4;
                            let a6 = a1 - D6;
                            let e1 = D1 / (a4 * a4 + a3);
                            let e2 = D3 / (a5 * a5 + a3);
                            let e3 = D5 / (a6 * a6 + a3);
                            (
                                e1 * (temp1 - a4 * y)
                                    + e2 * (temp1 - a5 * y)
                                    + e3 * (temp1 - a6 * y),
                                e1 * (a4 * x + temp2)
                                    + e2 * (a5 * x + temp2)
                                    + e3 * (a6 * x + temp2),
                            )
                        } else {
                            // Table interpolation into the w tables; Fortran
                            // 1-based (i, j) indices map to [i-1][j-1].
                            let (tr, ti) = if y >= BREAK1 {
                                (&tables.tr, &tables.ti)
                            } else {
                                (&tables.trs, &tables.tis)
                            };
                            let aki = if x < 0.0 { -1.0 } else { 1.0 };
                            let tempor = 10.0 * ax;
                            let ii = tempor as usize;
                            let i = ii + 2; // Fortran i
                            let p = tempor - ii as f64;
                            let p2 = p * p;
                            let hp = 0.5 * p;
                            let hp2 = 0.5 * p2;
                            let a2 = hp2 - hp;
                            let (j, n, q) = if y >= BREAK1 {
                                let tempor = 10.0 * y;
                                let jj = tempor as usize;
                                (jj - 3, jj - 4, tempor - jj as f64)
                            } else {
                                let tempor = 50.0 * y;
                                let jj = tempor as usize;
                                (jj + 2, jj + 1, tempor - jj as f64)
                            };
                            let q2 = q * q;
                            let hq = 0.5 * q;
                            let hq2 = 0.5 * q2;
                            let a1 = hq2 - hq;
                            let pq = p * q;
                            let a3 = 1.0 + pq - p2 - q2;
                            let a4 = hp2 - pq + hp;
                            let a5 = hq2 - pq + hq;
                            // t(fi, fj): Fortran indices; clamp only at the
                            // declared table bounds (PURR reads past them; the
                            // stratified port clamps deterministically).
                            let g = |t: &[[f64; 27]; 41], fi: usize, fj: usize| -> f64 {
                                t[(fi - 1).min(40)][(fj.max(1) - 1).min(26)]
                            };
                            let rew = a1 * g(tr, i, n)
                                + a2 * g(tr, i - 1, j)
                                + a3 * g(tr, i, j)
                                + a4 * g(tr, i + 1, j)
                                + a5 * g(tr, i, j + 1)
                                + pq * g(tr, i + 1, j + 1);
                            let aimw = a1 * g(ti, i, n)
                                + a2 * g(ti, i - 1, j)
                                + a3 * g(ti, i, j)
                                + a4 * g(ti, i + 1, j)
                                + a5 * g(ti, i, j + 1)
                                + pq * g(ti, i + 1, j + 1);
                            (rew, aimw * aki)
                        };
                        cap[itemp][ie] += ccg * rew;
                        fis[itemp][ie] += ccf * rew;
                        els[itemp][ie] += cc2 * rew + cs2 * aimw;
                    }
                }
            }
        }

        // Eliminate negative elastic cross sections.
        for it in 0..ntemp {
            for ie in 0..ngrid {
                if els[it][ie] < -bkg[1] {
                    els[it][ie] = -bkg[1] + 1.0 / BIG;
                }
            }
        }

        // Ladder means at the first temperature (PURR's reporting convention).
        let mut totf = 0.0;
        let mut elsf = 0.0;
        let mut capf = 0.0;
        let mut fisf = 0.0;
        for ie in 0..ngrid {
            totf += els[0][ie] + fis[0][ie] + cap[0][ie] + bkg[0];
            elsf += els[0][ie] + bkg[1];
            capf += cap[0][ie] + bkg[3];
            fisf += fis[0][ie] + bkg[2];
        }
        totf /= ngrid as f64;
        elsf /= ngrid as f64;
        capf /= ngrid as f64;
        fisf /= ngrid as f64;
        tav += totf;
        tvar += totf * totf;
        eav += elsf;
        evar += elsf * elsf;
        fav += fisf;
        fvar += fisf * fisf;
        cav += capf;
        cvar += capf * capf;

        // nmode==1 per-ladder renormalization is dead code in NJOY2016
        // (nmode is hardwired to 0); the emitted path renormalizes below.

        for itemp in 0..ntemp {
            if !bounds_init[itemp] {
                // Probability-table bounds from the first ladder's totals.
                let mut totals: Vec<f64> = (0..ngrid)
                    .map(|ie| els[itemp][ie] + fis[itemp][ie] + cap[itemp][ie] + bkg[0])
                    .collect();
                totals.sort_by(f64::total_cmp);
                tmin[itemp] = totals[0];
                tmax[itemp] = totals[ngrid - 1];
                let nebin = (ngrid as f64 / (nbin as f64 - 10.0 + 1.76)) as usize;
                let mut ibin = (nebin / 200).max(1);
                for i in 1..nbin {
                    if ibin > ngrid {
                        ibin = ngrid;
                    }
                    tval[i - 1][itemp] = totals[ibin.min(ngrid) - 1];
                    if i > 1 && tval[i - 1][itemp] <= tval[i - 2][itemp] {
                        tval[i - 1][itemp] = tval[i - 2][itemp] + tval[i - 2][itemp] / 20.0;
                    }
                    if i == 1 {
                        ibin += nebin / 40;
                    }
                    if i == 2 {
                        ibin += nebin / 10;
                    }
                    if i == 3 {
                        ibin += nebin / 4;
                    }
                    if i == 4 {
                        ibin += nebin / 2;
                    }
                    if i > 4 && i < nbin - 5 {
                        ibin += nebin;
                    }
                    if i == nbin - 5 {
                        ibin += nebin / 2;
                    }
                    if i == nbin - 4 {
                        ibin += nebin / 4;
                    }
                    if i == nbin - 3 {
                        ibin += nebin / 10;
                    }
                    if i == nbin - 2 {
                        ibin += nebin / 40;
                    }
                    if i == nbin - 1 {
                        ibin += nebin / 200;
                    }
                }
                tval[nbin - 1][itemp] = BIG;
                for i in 0..nbin {
                    for j in 0..5 {
                        tabl[i][j][itemp] = 0.0;
                    }
                }
                tsum[itemp] = 0.0;
                bounds_init[itemp] = true;
            }

            let column: Vec<f64> = tval.iter().map(|v| v[itemp]).collect();
            for ie in 0..ngrid {
                let tot = els[itemp][ie] + fis[itemp][ie] + cap[itemp][ie] + bkg[0];
                if tot < tmin[itemp] {
                    tmin[itemp] = tot;
                }
                if tot > tmax[itemp] {
                    tmax[itemp] = tot;
                }
                // PURR: ii = search position, +1 unless exact, clamp >=1.
                let bin = column.partition_point(|&v| v <= tot).min(nbin - 1);
                tsum[itemp] += 1.0;
                tabl[bin][0][itemp] += 1.0;
                tabl[bin][1][itemp] += tot;
                tabl[bin][2][itemp] += els[itemp][ie] + bkg[1];
                tabl[bin][3][itemp] += fis[itemp][ie] + bkg[2];
                tabl[bin][4][itemp] += cap[itemp][ie] + bkg[3];
                for (i, &s0) in sig0.iter().enumerate() {
                    let tem = s0 / (s0 + tot);
                    bval[0][i][itemp] += tot * tem;
                    bval[1][i][itemp] += (els[itemp][ie] + bkg[1]) * tem;
                    bval[2][i][itemp] += (fis[itemp][ie] + bkg[2]) * tem;
                    bval[3][i][itemp] += (cap[itemp][ie] + bkg[3]) * tem;
                    bval[4][i][itemp] += tot * tem * tem;
                    bval[5][i][itemp] += tem;
                    bval[6][i][itemp] += tem * tem;
                }
            }
        }
    }

    // Ladder statistics.
    let n = nladr as f64;
    tav /= n;
    let argt = (tvar / n - tav * tav).max(0.0);
    eav /= n;
    let arge = (evar / n - eav * eav).max(0.0);
    fav /= n;
    let argf = (fvar / n - fav * fav).max(0.0);
    cav /= n;
    let argc = (cvar / n - cav * cav).max(0.0);
    let ladder_sigma = [
        100.0 * argt.sqrt() / tav,
        100.0 * arge.sqrt() / eav,
        if fav == 0.0 {
            0.0
        } else {
            100.0 * argf.sqrt() / fav
        },
        100.0 * argc.sqrt() / cav,
    ];
    let mut sigi_full = sigi;
    sigi_full[0] = sigi[1] + sigi[2] + sigi[3] + spot + bkg[0];
    sigi_full[1] += spot + bkg[1];
    sigi_full[2] += bkg[2];
    sigi_full[3] += bkg[3];

    // Direct-sampling Bondarenko cross sections (first pass). PURR's
    // "direct sampling" table; MT=152 later carries the ptable-derived
    // values after the second pass below overwrites sigf.
    let mut sigf = vec![vec![vec![0.0f64; ntemp]; nsig0]; 5];
    for i in 0..nsig0 {
        for it in 0..ntemp {
            for j in 0..5 {
                let num = bval[j][i][it];
                let den = if j == 4 {
                    bval[6][i][it]
                } else {
                    bval[5][i][it]
                };
                if den != 0.0 {
                    sigf[j][i][it] = num / den;
                }
            }
        }
    }

    // Probability-table normalization.
    for i in 0..nbin {
        for it in 0..ntemp {
            tval[nbin - 1][it] = tmax[it];
            let denom = if tabl[i][0][it] == 0.0 {
                1.0
            } else {
                tabl[i][0][it]
            };
            tabl[i][0][it] /= tsum[it];
            for j in 1..5 {
                tabl[i][j][it] /= denom;
            }
        }
    }

    let mut sigf_direct = sigf.clone();
    // Bondarenko cross sections from the probability table.
    for i in 0..nsig0 {
        for j in 0..7 {
            for it in 0..ntemp {
                bval[j][i][it] = 0.0;
            }
        }
        for it in 0..ntemp {
            for j in 0..nbin {
                if tabl[j][0][it] != 0.0 {
                    let den = sig0[i] / (sig0[i] + tabl[j][1][it]);
                    let ttt = tabl[j][0][it];
                    bval[0][i][it] += ttt * tabl[j][1][it] * den;
                    bval[1][i][it] += ttt * tabl[j][2][it] * den;
                    bval[2][i][it] += ttt * tabl[j][3][it] * den;
                    bval[3][i][it] += ttt * tabl[j][4][it] * den;
                    bval[4][i][it] += ttt * tabl[j][1][it] * den * den;
                    bval[5][i][it] += ttt * den;
                    bval[6][i][it] += ttt * den * den;
                }
            }
            for j in 0..5 {
                let den = if j == 4 {
                    bval[6][i][it]
                } else {
                    bval[5][i][it]
                };
                if den != 0.0 {
                    sigf[j][i][it] = bval[j][i][it] / den;
                }
            }
        }
    }

    // Capture the sampled probability table pre-renormalization: the emitted
    // bins are the raw ladder-sampled sigma_t distribution, so an independent
    // reader can reconstruct the Bondarenko moments and apply the renorm
    // itself (PURR's MT=153 emits the post-renorm table; we record both ends
    // of the convention — sampled bins here, renormalized moments in sigf).
    let mut ptable = Vec::with_capacity(ntemp);
    for it in 0..ntemp {
        let mut bounds = [0.0f64; 20];
        let mut vals = [[0.0f64; 20]; 5];
        for i in 0..nbin {
            bounds[i] = tval[i][it];
            for j in 0..5 {
                vals[j][i] = tabl[i][j][it];
            }
        }
        ptable.push((bounds, vals));
    }

    // Renormalize the probability table and the Bondarenko cross sections to
    // the analytic infinite-dilution values (PURR's emitted MT=152 convention:
    // the sigma0=1e10 column reproduces sigi exactly).
    for it in 0..ntemp {
        for i in 1..5 {
            for j in 0..nbin {
                if sigf[i - 1][0][it] != 0.0 {
                    tabl[j][i][it] *= sigi_full[i - 1] / sigf[i - 1][0][it];
                }
            }
        }
    }
    for it in 0..ntemp {
        for i in 0..nsig0 {
            for j in 0..5 {
                let k = if j == 4 { 0 } else { j };
                if sigf_direct[j][0][it] != 0.0 {
                    sigf_direct[j][i][it] *= sigi_full[k] / sigf_direct[j][0][it];
                }
            }
        }
    }
    for it in 0..ntemp {
        for i in (0..nsig0).rev() {
            for j in 0..5 {
                let k = if j == 4 { 0 } else { j };
                if sigf[j][0][it] != 0.0 {
                    sigf[j][i][it] *= sigi_full[k] / sigf[j][0][it];
                }
            }
        }
    }

    Ok(BondarenkoResult {
        sigf,
        sigf_direct,
        mean_unshielded: [tav, eav, fav, cav],
        ladder_sigma_percent: ladder_sigma,
        nres: nrest,
        ptable,
    })
}
