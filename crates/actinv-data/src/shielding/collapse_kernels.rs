//! Lethargy integrals and pointwise resolved-range quadrature used by the group collapse.

use super::*;
use crate::resonance::{self, ResonanceRange};

pub(super) fn lethargy_trapezoid(nodes: &[f64], values: &[f64], lo: f64, hi: f64) -> f64 {
    // Integrate value vs u=ln(E) over [lo,hi]; log-linear interpolation at
    // segment edges, trapezoids across interior nodes.
    debug_assert!(lo < hi && !nodes.is_empty());
    let interp = |e: f64| -> f64 {
        if e <= nodes[0] {
            return values[0];
        }
        if e >= *nodes.last().unwrap() {
            return *values.last().unwrap();
        }
        let up = nodes.partition_point(|&v| v <= e);
        let i = up - 1;
        let f = (e.ln() - nodes[i].ln()) / (nodes[i + 1].ln() - nodes[i].ln());
        values[i] + f * (values[i + 1] - values[i])
    };
    let mut xs: Vec<f64> = vec![lo];
    xs.extend(nodes.iter().copied().filter(|&v| v > lo && v < hi));
    xs.push(hi);
    let mut area = 0.0;
    for w in xs.windows(2) {
        let (a, b) = (w[0], w[1]);
        area += 0.5 * (interp(a) + interp(b)) * (b.ln() - a.ln());
    }
    area / (hi.ln() - lo.ln())
}

/// Lethargy mean of one MF=3 section over [a,b]: trapezoid in ln(E) on the
/// union of the interval edges and the table's knots inside it.
pub(super) fn mf3_lethargy_mean(
    eval: &crate::activation::Evaluation,
    mt: i32,
    a: f64,
    b: f64,
) -> Result<f64, String> {
    if a >= b {
        return Ok(0.0);
    }
    let knots: Vec<f64> = match eval.mf3.get(&mt) {
        Some(t) => {
            let mut v: Vec<f64> = t.x.iter().copied().filter(|&e| e > a && e < b).collect();
            v.insert(0, a);
            v.push(b);
            v
        }
        None => vec![a, b],
    };
    let mut area = 0.0;
    for w in knots.windows(2) {
        let (x0, x1) = (w[0], w[1]);
        let y0 = mf3_at(eval, mt, x0)?;
        let y1 = mf3_at(eval, mt, x1)?;
        area += 0.5 * (y0 + y1) * (x1.ln() - x0.ln());
    }
    Ok(area / (b.ln() - a.ln()))
}

/// Per-node Bondarenko weight and weighted-moment helpers from the emitted
/// probability table (conditional bin means). The table is stored pre-renorm,
/// so each call first recovers PURR's emitted convention: the sigma_t and
/// sigma_x columns are scaled by the ratios that put the sigma0=1e10 column
/// exactly on the analytic infinite-dilution values. Nodes without a table
/// use the smooth mean sigma_t.
/// Returns (w_mean, xw_mean) = (<w>, <sigma_x*w>) at (sigma0, temp t).
pub(super) fn node_w_and_xw(
    node: &ShieldNode,
    channel: usize,
    sig0: f64,
    sig0_max: f64,
    t: usize,
) -> (f64, f64) {
    let (prob, tot, xs) = if let Some(pt) = &node.ptable {
        let (_bounds, vals) = &pt[t];
        (&vals[0][..], &vals[1][..], &vals[channel + 1][..])
    } else {
        let w = sig0 / (sig0 + node.infinite_dilution_b[0]);
        return (w, node.infinite_dilution_b[channel] * w);
    };
    // Renorm ratios at the infinite-dilution end of the grid.
    let mut raw_den = 0.0;
    let mut raw_tot = 0.0;
    let mut raw_xs = 0.0;
    for i in 0..prob.len() {
        let w = sig0_max / (sig0_max + tot[i]);
        raw_den += prob[i] * w;
        raw_tot += prob[i] * tot[i] * w;
        raw_xs += prob[i] * xs[i] * w;
    }
    if raw_den <= 0.0 {
        return (0.0, 0.0);
    }
    let raw_tot_mean = raw_tot / raw_den;
    let raw_xs_mean = raw_xs / raw_den;
    let r_tot = if raw_tot_mean > 0.0 {
        node.infinite_dilution_b[0] / raw_tot_mean
    } else {
        1.0
    };
    let r_xs = if raw_xs_mean > 0.0 {
        node.infinite_dilution_b[channel] / raw_xs_mean
    } else {
        0.0
    };
    let mut w_acc = 0.0;
    let mut xw_acc = 0.0;
    for i in 0..prob.len() {
        let w = sig0 / (sig0 + tot[i] * r_tot);
        w_acc += prob[i] * w;
        xw_acc += prob[i] * xs[i] * r_xs * w;
    }
    (w_acc, xw_acc)
}

/// D6e: pointwise cross section at `energy` summed over every resolved
/// range covering it (a multi-isotope evaluation can overlap).
pub(super) fn resolved_pointwise(
    resolved: &[&ResonanceRange],
    energy: f64,
) -> Result<resonance::CrossSections, String> {
    use crate::resonance::RangeData;
    let mut acc = resonance::CrossSections::default();
    for range in resolved {
        if energy < range.energy_min || energy > range.energy_max {
            continue;
        }
        let xs = match &range.data {
            RangeData::RMatrixLimited(_) => resonance::reconstruct_rmatrix_limited(range, energy)?,
            RangeData::BreitWigner(_) | RangeData::ReichMoore(_) => {
                resonance::reconstruct_legacy(range, energy)?
            }
            _ => continue,
        };
        acc.elastic += xs.elastic;
        acc.capture += xs.capture;
        acc.fission += xs.fission;
        acc.competitive += xs.competitive;
    }
    Ok(acc)
}

/// The isotope's atomic-weight ratio for the SIGMA1 kernel: the L-group
/// AWRI for legacy formats, the neutron pair's target mass for RML.
pub(super) fn range_awri(range: &ResonanceRange) -> Option<f64> {
    use crate::resonance::RangeData;
    let a = match &range.data {
        RangeData::BreitWigner(res) | RangeData::ReichMoore(res) => res
            .groups
            .iter()
            .map(|g| g.awri.abs())
            .fold(0.0_f64, f64::max),
        RangeData::RMatrixLimited(rml) => rml
            .particle_pairs
            .iter()
            .map(|p| p.mass_a.abs())
            .fold(0.0_f64, f64::max),
        _ => 0.0,
    };
    (a.is_finite() && a > 0.0).then_some(a)
}

/// One temperature's SIGMA1-broadened view of a resolved range. The 0 K
/// pointwise reconstruction is sampled once on a shared grid — resonance
/// windows at ~Γ/8 plus a lethargy fill — and broadened per channel;
/// every quadrature node then interpolates instead of re-reconstructing.
pub(super) struct Broadened {
    pub(super) energy: Vec<f64>,
    /// Broadened curves in channel order [elastic, capture, fission,
    /// competitive] — broadening is linear so the total is their sum.
    pub(super) channel: [Vec<f64>; 4],
}

impl Broadened {
    /// Linear-in-E interpolation — the same convention `doppler::broaden`
    /// applies to its input grid.
    pub(super) fn xs_at(&self, energy: f64) -> resonance::CrossSections {
        let n = self.energy.len();
        let pick = |i: usize, j: usize, w: f64| -> resonance::CrossSections {
            let mut xs = resonance::CrossSections::default();
            for (v, ch) in [
                &mut xs.elastic,
                &mut xs.capture,
                &mut xs.fission,
                &mut xs.competitive,
            ]
            .into_iter()
            .zip(&self.channel)
            {
                *v = ch[i] + w * (ch[j] - ch[i]);
            }
            xs
        };
        if energy <= self.energy[0] {
            pick(0, 0, 0.0)
        } else if energy >= self.energy[n - 1] {
            pick(n - 1, n - 1, 0.0)
        } else {
            let upper = self.energy.partition_point(|&v| v <= energy);
            let lower = upper - 1;
            let w = (energy - self.energy[lower]) / (self.energy[upper] - self.energy[lower]);
            pick(lower, upper, w)
        }
    }
}

/// Reconstruction grid for one resolved range: every resonance padded
/// ±5·width and sampled at ~width/8, plus a Δu=1e-3 lethargy fill so the
/// smooth valleys between resonances are covered too.
pub(super) fn resolved_grid(range: &ResonanceRange) -> Vec<f64> {
    let mut e = Vec::new();
    let knots = resolved_knots(range);
    for [lo, hi] in knots.as_chunks::<2>().0 {
        let (lo, hi) = (*lo, *hi);
        if !(lo.is_finite() && hi.is_finite() && hi > lo) {
            continue;
        }
        // ~80 uniform-in-E samples over the padded window.
        for k in 0..=80 {
            e.push(lo + (hi - lo) * f64::from(k) / 80.0);
        }
    }
    let (emin, emax) = (range.energy_min.max(1e-12), range.energy_max);
    if emax > emin {
        let n = ((emax / emin).ln() / 1e-3).ceil().max(1.0) as usize;
        for k in 0..=n {
            e.push(emin * (k as f64 * 1e-3).exp());
        }
    }
    e.retain(|v| v.is_finite() && *v > 0.0);
    e.sort_by(f64::total_cmp);
    e.dedup_by(|a, b| (*b - *a).abs() <= a.abs().max(1e-12) * 1e-9);
    e
}

/// Broaden one resolved range to `temperature_k`. Returns `None` for
/// range kinds the pointwise path cannot reconstruct (they contribute
/// nothing to the resolved quadrature).
pub(super) fn broaden_range(
    range: &ResonanceRange,
    temperature_k: f64,
) -> Result<Option<Broadened>, String> {
    use crate::resonance::RangeData;
    let reconstructable = matches!(
        range.data,
        RangeData::RMatrixLimited(_) | RangeData::BreitWigner(_) | RangeData::ReichMoore(_)
    );
    if !reconstructable {
        return Ok(None);
    }
    let awri = range_awri(range).ok_or_else(|| {
        format!(
            "resolved range [{}, {}] has no positive AWRI for broadening",
            range.energy_min, range.energy_max
        )
    })?;
    let e = resolved_grid(range);
    if e.len() < 2 {
        return Ok(None);
    }
    let mut raw = Vec::with_capacity(e.len());
    for &v in &e {
        raw.push(resolved_pointwise(&[range], v)?);
    }
    let inputs: [Vec<f64>; 4] = [
        raw.iter().map(|x| x.elastic).collect(),
        raw.iter().map(|x| x.capture).collect(),
        raw.iter().map(|x| x.fission).collect(),
        raw.iter().map(|x| x.competitive).collect(),
    ];
    let mut channel: [Vec<f64>; 4] = Default::default();
    for (dst, input) in channel.iter_mut().zip(inputs.iter()) {
        *dst = if temperature_k > 0.0 {
            crate::doppler::broaden(&e, input, temperature_k, awri, &e)?
        } else {
            input.clone()
        };
    }
    Ok(Some(Broadened { energy: e, channel }))
}

/// The resolved-range cross-section source for one quadrature pass:
/// the exact 0 K reconstruction, or a temperature's broadened grids.
pub(super) enum ResolvedXs<'a> {
    Exact(&'a [&'a ResonanceRange]),
    Broadened(&'a [&'a Broadened]),
}

pub(super) fn resolved_xs(
    src: &ResolvedXs<'_>,
    energy: f64,
) -> Result<resonance::CrossSections, String> {
    match src {
        ResolvedXs::Exact(ranges) => resolved_pointwise(ranges, energy),
        ResolvedXs::Broadened(grids) => {
            let mut acc = resonance::CrossSections::default();
            for g in *grids {
                if energy < g.energy[0] || energy > g.energy[g.energy.len() - 1] {
                    continue;
                }
                let xs = g.xs_at(energy);
                acc.elastic += xs.elastic;
                acc.capture += xs.capture;
                acc.fission += xs.fission;
                acc.competitive += xs.competitive;
            }
            Ok(acc)
        }
    }
}

/// Resonance-centre knots for one resolved range, padded by ±5 total
/// widths so an adaptive quadrature can never stride over a narrow peak.
pub(super) fn resolved_knots(range: &ResonanceRange) -> Vec<f64> {
    use crate::resonance::RangeData;
    let mut out = Vec::new();
    match &range.data {
        RangeData::BreitWigner(res) | RangeData::ReichMoore(res) => {
            for group in &res.groups {
                for res in &group.resonances {
                    let width = if res.total > 0.0 {
                        res.total
                    } else {
                        res.neutron.abs()
                            + res.capture.abs()
                            + res.fission_a.abs()
                            + res.fission_b.abs()
                    };
                    let pad = (5.0 * width).max(res.energy.abs() * 1e-4);
                    out.push(res.energy - pad);
                    out.push(res.energy + pad);
                }
            }
        }
        RangeData::RMatrixLimited(rml) => {
            for group in &rml.spin_groups {
                for res in &group.resonances {
                    let width: f64 = res
                        .widths
                        .iter()
                        .map(|w| w.abs() * w.abs())
                        .sum::<f64>()
                        .sqrt();
                    let pad =
                        (5.0 * width.max(res.energy.abs() * 1e-3)).max(res.energy.abs() * 1e-4);
                    out.push(res.energy - pad);
                    out.push(res.energy + pad);
                }
            }
        }
        _ => {}
    }
    out
}

/// 8-point Gauss-Legendre on [-1,1].
pub(super) const GL8_X: [f64; 8] = [
    -0.960_289_856_497_536,
    -0.796_666_477_413_627,
    -0.525_532_409_916_329,
    -0.183_434_642_495_650,
    0.183_434_642_495_650,
    0.525_532_409_916_329,
    0.796_666_477_413_627,
    0.960_289_856_497_536,
];
pub(super) const GL8_W: [f64; 8] = [
    0.101_228_536_290_376,
    0.222_381_034_453_374,
    0.313_706_645_877_887,
    0.362_683_783_378_362,
    0.362_683_783_378_362,
    0.313_706_645_877_887,
    0.222_381_034_453_374,
    0.101_228_536_290_376,
];

/// One quadrature point's contribution to every moment at once.
/// Returns [xs_t, xs_e, xs_f, xs_g, w_0..w_K, xw(0,0)..xw(3,K)]
/// laid out as [4 + K + 4·K] values.
pub(super) fn resolved_integrand(
    source: &ResolvedXs<'_>,
    sig0: &[f64],
    u: f64,
) -> Result<Vec<f64>, String> {
    let xs = resolved_xs(source, u.exp())?;
    let sig_t = xs.total();
    let channels = [sig_t, xs.elastic, xs.fission, xs.capture];
    let mut out = Vec::with_capacity(4 + 5 * sig0.len());
    out.extend_from_slice(&channels);
    // Escape-probability weight w = σ0/(σ0 + σ_t), matching the
    // probability-table convention in `node_w_and_xw`: w → 1 at infinite
    // dilution and suppresses resonance peaks as σ0 shrinks.
    for &s0 in sig0 {
        out.push(s0 / (sig_t + s0));
    }
    for c in channels {
        for &s0 in sig0 {
            out.push(c * s0 / (sig_t + s0));
        }
    }
    Ok(out)
}

pub(super) fn gl8_integrate<F>(f: &F, lo: f64, hi: f64, n: usize) -> Result<Vec<f64>, String>
where
    F: Fn(f64) -> Result<Vec<f64>, String>,
{
    let mid = 0.5 * (lo + hi);
    let half = 0.5 * (hi - lo);
    let mut acc = vec![0.0f64; n];
    for (x, w) in GL8_X.iter().zip(GL8_W.iter()) {
        let v = f(mid + half * x)?;
        for (a, val) in acc.iter_mut().zip(v.iter()) {
            *a += w * val;
        }
    }
    for a in &mut acc {
        *a *= half;
    }
    Ok(acc)
}

/// Bisection cap for [`adaptive_integrate`]. The cap only decides when to
/// give up: an interval that converged at the old cap of 8 follows the same
/// path under any larger cap, so raising it changes no previously
/// successful result. Depth 8 resolves a knot interval to 1/256 of its
/// width, too coarse for a sub-eV resonance inside the wide pad window of an
/// R-matrix-limited knot (Si-28 at 31751.42 eV).
pub(super) const RESOLVED_QUAD_MAX_DEPTH: usize = 16;

/// Adaptive GL8: bisect until the three dominant components converge
/// relatively, or the depth cap trips (honest failure, not a silent
/// coarse answer).
pub(super) fn adaptive_integrate<F>(
    f: &F,
    lo: f64,
    hi: f64,
    n: usize,
    watch: &[usize],
    depth: usize,
) -> Result<Vec<f64>, String>
where
    F: Fn(f64) -> Result<Vec<f64>, String>,
{
    let whole = gl8_integrate(f, lo, hi, n)?;
    let mid = 0.5 * (lo + hi);
    let left = gl8_integrate(f, lo, mid, n)?;
    let right = gl8_integrate(f, mid, hi, n)?;
    let mut split: Vec<f64> = left.iter().zip(&right).map(|(a, b)| a + b).collect();
    let converged = watch.iter().all(|&k| {
        let scale = split[k].abs().max(whole[k].abs()).max(1e-30);
        (split[k] - whole[k]).abs() <= 1e-4 * scale
    });
    if converged {
        return Ok(split);
    }
    if depth == 0 {
        return Err(format!(
            "resolved-range quadrature did not converge on [{lo}, {hi}]"
        ));
    }
    let left = adaptive_integrate(f, lo, mid, n, watch, depth - 1)?;
    let right = adaptive_integrate(f, mid, hi, n, watch, depth - 1)?;
    for (s, (a, b)) in split.iter_mut().zip(left.iter().zip(&right)) {
        *s = *a + *b;
    }
    Ok(split)
}

/// Bondarenko moments for one resolved-range segment [a,b] (lethargy
/// integrals over the segment, un-normalized): infinite-dilution xs per
/// channel, weight integrals per σ0, channel×σ0 moments.
pub(super) struct ResolvedSeg {
    pub(super) lethargy: f64,
    pub(super) inf: [f64; 4],
    pub(super) w: Vec<f64>,
    pub(super) xw: Vec<Vec<f64>>,
}

pub(super) fn resolved_segment_moments(
    source: &ResolvedXs<'_>,
    knot_ranges: &[&ResonanceRange],
    a: f64,
    b: f64,
    sig0: &[f64],
) -> Result<ResolvedSeg, String> {
    let k = sig0.len();
    let n = 4 + 5 * k;
    let f = |u: f64| resolved_integrand(source, sig0, u);
    // Knots: segment edges plus padded resonance centres inside — the
    // broadened curves peak at the same centres as the 0 K ones. On a
    // broadened grid the integrand additionally carries a linear corner
    // at every grid energy; those land as knots too so no GL8 window
    // ever straddles an interpolation break.
    let mut knots = vec![a.ln(), b.ln()];
    for range in knot_ranges {
        for knot in resolved_knots(range) {
            if knot > a && knot < b && knot.is_finite() && knot > 0.0 {
                knots.push(knot.ln());
            }
        }
    }
    if let ResolvedXs::Broadened(grids) = source {
        for g in *grids {
            for &ev in &g.energy {
                if ev > a && ev < b {
                    knots.push(ev.ln());
                }
            }
        }
    }
    knots.sort_by(f64::total_cmp);
    knots.dedup_by(|x, y| (*x - *y).abs() < 1e-15);
    let mut acc = vec![0.0f64; n];
    // watch components: infinite-dilution total, weight at the smallest
    // σ0, capture moment at the smallest σ0 — the stiffest integrands.
    let watch = [0usize, 4, 4 + k + 3 * k];
    for w in knots.windows(2) {
        if w[1] <= w[0] {
            continue;
        }
        let part = adaptive_integrate(&f, w[0], w[1], n, &watch, RESOLVED_QUAD_MAX_DEPTH)?;
        for (a_, v) in acc.iter_mut().zip(part.iter()) {
            *a_ += *v;
        }
    }
    Ok(ResolvedSeg {
        lethargy: b.ln() - a.ln(),
        inf: [acc[0], acc[1], acc[2], acc[3]],
        w: acc[4..4 + k].to_vec(),
        xw: (0..4)
            .map(|c| acc[4 + k + c * k..4 + k + (c + 1) * k].to_vec())
            .collect(),
    })
}
