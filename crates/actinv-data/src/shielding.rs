//! Deterministic finite-dilution self-shielding factors from ENDF-6 MF=2 LRU=2
//! unresolved-resonance statistics.
//!
//! This module is a deterministic port of the NJOY2016 PURR pipeline
//! (`purr.f90`): `rdf2un`'s energy-node construction, `rdf3un`'s smooth
//! backgrounds, `unresx`'s ladder parameters and analytic infinite-dilution
//! cross sections, `ladr2`'s resonance ladders, and `unrest`'s zoned Voigt
//! accumulation with probability-table moments. Every Monte-Carlo draw is
//! replaced by a fixed stratified-quantile stream `((off + j*STEP) mod N +
//! 1/2)/N` — a fixed permutation of the N-point quantile grid, so identical
//! inputs produce byte-identical tables and no RNG state exists anywhere.
//!
//! Scope follows the P19 protocol: unresolved-range Bondarenko factors for
//! total/elastic/fission/capture on the declared sigma0 x temperature grid.

// The numeric kernels below are line-faithful ports of purr.f90: index loops,
// the published constant tables, and the (ladder, sigma0, temperature)
// argument order are kept explicit so the translation stays auditable.
#![allow(clippy::needless_range_loop)]
#![allow(clippy::too_many_arguments)]
#![allow(clippy::type_complexity)]
#![allow(clippy::approx_constant)]

use crate::resonance::{RangeData, ResonanceRange};

mod collapse_kernels;
mod constants;
mod ladder;
mod nodes;
mod unresolved;
mod voigt;

use self::collapse_kernels::*;
use self::constants::*;
pub use self::constants::{NBIN, NERMAX, NGRID, NLADR, NSTRAT, STRAT_STEP, TREF_K};
use self::ladder::*;
use self::nodes::*;
use self::unresolved::*;
use self::voigt::*;

// ---------------------------------------------------------------------------
// Public driver: per-node Bondarenko factor computation for one evaluation.
// ---------------------------------------------------------------------------

/// Per-node result: PURR MT=152-equivalent Bondarenko cross sections.
#[derive(Clone, Debug)]
pub struct ShieldNode {
    pub energy_ev: f64,
    /// True when the node lies inside a declared unresolved range.
    pub covered: bool,
    /// Potential scattering (barns) at this node.
    pub sigma_p_b: f64,
    /// Analytic infinite-dilution values [total, elastic, fission, capture].
    pub infinite_dilution_b: [f64; 4],
    /// `sigf[channel][sigma0][temp]` — channels total/elastic/fission/capture.
    /// `None` when the node has no unresolved coverage.
    pub sigf: Option<Vec<Vec<Vec<f64>>>>,
    /// Probability tables per temperature: (bin bounds, [prob,σt,σe,σf,σγ]).
    pub ptable: Option<Vec<([f64; 20], [[f64; 20]; 5])>>,
    /// Direct-sampling Bondarenko xs (same layout as `sigf`), for the
    /// ptable-vs-direct diagnostic.
    pub sigf_direct: Option<Vec<Vec<Vec<f64>>>>,
    /// Ladder-averaged unshielded xs (total, elastic, fission, capture).
    pub mean_unshielded: [f64; 4],
    /// Stratified-ensemble percent standard deviation across ladders
    /// (total, elastic, fission, capture).
    pub ladder_sigma_percent: [f64; 4],
    pub ladder_count: usize,
    pub resonances_per_ladder: usize,
}

/// Frozen P19 grids.
pub const SIGMA0_B: [f64; 10] = [
    1.0e10, 1.0e5, 1.0e4, 1.0e3, 1.0e2, 1.0e1, 3.0, 1.0, 0.3, 0.1,
];
/// The temperatures (K) of the shielding table.
pub const TEMPERATURES_K: [f64; 4] = [293.6, 600.0, 900.0, 1200.0];

/// Run the deterministic PURR-equivalent over one parsed evaluation.
/// Returns one [`ShieldNode`] per eunr node (PURR's energy list).
pub(crate) fn shield_evaluation(
    eval: &crate::activation::Evaluation,
    sig0: &[f64],
    temps: &[f64],
    nladr: usize,
) -> Result<Vec<ShieldNode>, String> {
    let Some(resonance) = &eval.resonance else {
        return Ok(Vec::new());
    };
    let sections = unresolved_sections(resonance);
    if sections.is_empty() {
        return Ok(Vec::new());
    }
    let nodes = eunr_nodes(resonance);
    if nodes.is_empty() {
        return Ok(Vec::new());
    }
    // PURR's lssf is the flag of the last unresolved section read.
    let lssf_one = sections.last().is_some_and(|s| match &s.range.data {
        RangeData::Unresolved(u) => !u.add_to_background,
        _ => false,
    });
    let backgrounds = unresolved_backgrounds(eval, &nodes, lssf_one)?;
    let tables = build_voigt_tables();

    let mut out = Vec::with_capacity(nodes.len());
    for (ie, &(node, covered)) in nodes.iter().enumerate() {
        let e = node.abs();
        let bkg = backgrounds[ie];
        let params = unresx_at(&sections, e, TREF_K)?;
        if params.seqs.is_empty() {
            out.push(ShieldNode {
                energy_ev: e,
                covered,
                sigma_p_b: params.spot,
                infinite_dilution_b: [bkg[0], bkg[1], bkg[2], bkg[3]],
                sigf: None,
                ptable: None,
                sigf_direct: None,
                mean_unshielded: [0.0; 4],
                ladder_sigma_percent: [0.0; 4],
                ladder_count: 0,
                resonances_per_ladder: 0,
            });
            continue;
        }
        let spot = params.spot;
        let sigi = params.sigi;
        let result = unrest(
            &params.seqs,
            bkg,
            spot,
            sigi,
            &tables,
            sig0,
            temps,
            nladr,
            NGRID,
            NBIN,
            NERMAX,
        )?;
        let mut sigi_full = sigi;
        sigi_full[0] = sigi[1] + sigi[2] + sigi[3] + spot + bkg[0];
        sigi_full[1] += spot + bkg[1];
        sigi_full[2] += bkg[2];
        sigi_full[3] += bkg[3];
        out.push(ShieldNode {
            energy_ev: e,
            covered,
            sigma_p_b: spot,
            infinite_dilution_b: sigi_full,
            sigf: Some(result.sigf),
            ptable: Some(result.ptable),
            sigf_direct: Some(result.sigf_direct),
            mean_unshielded: result.mean_unshielded,
            ladder_sigma_percent: result.ladder_sigma_percent,
            ladder_count: nladr,
            resonances_per_ladder: result.nres,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Group collapse: lethargy-weighted trapezoid over nodes inside the group∩range
// segment, matching the library's unresolved-average convention.
// ---------------------------------------------------------------------------

/// One collapsed group entry in the emitted table.
#[derive(Clone, Debug)]
pub struct ShieldGroup {
    pub group: usize,
    /// Fraction of the group's lethargy width covered by resonance ranges
    /// (unresolved + resolved).
    pub overlap_fraction: f64,
    /// Fraction of the group's lethargy width covered by resolved-resonance
    /// ranges, integrated pointwise (D6e).
    pub resolved_overlap_fraction: f64,
    /// Lethargy-collapsed potential scattering (barns).
    pub sigma_p_b: f64,
    /// Lethargy-collapsed infinite-dilution xs [total, elastic, fission, capture].
    pub infinite_dilution_b: [f64; 4],
    /// `factors[channel][sigma0][temp]` = sigma_x(sigma0,T)/sigma_x(inf,T);
    /// channel order total/elastic/fission/capture.
    pub factors: Vec<Vec<Vec<f64>>>,
    /// `shielded_b[channel][sigma0][temp]` = lethargy-collapsed Bondarenko
    /// cross sections over the covered segments (barns).
    pub shielded_b: Vec<Vec<Vec<f64>>>,
    /// Lethargy mean of the smooth MF=3 section over the group's uncovered
    /// part [total, elastic, fission, capture]; zero when fully covered.
    pub background_b: [f64; 4],
    /// `weight_mean[sigma0][temp]` — segment mean of the Bondarenko weight
    /// w = sigma0/(sigma0+sigma_t) from the per-node probability tables.
    pub weight_mean: Vec<Vec<f64>>,
    /// `group_unshielded_b[channel]` = c·seg_inf + (1−c)·bkg — the model's
    /// full-group infinite-dilution cross section.
    pub group_unshielded_b: [f64; 4],
    /// `group_shielded_b[channel][sigma0][temp]` — the full-group Bondarenko
    /// cross section: covered segments carry the pointwise weight, the
    /// uncovered part is suppressed by sigma0/(sigma0 + bkg_total).
    pub group_shielded_b: Vec<Vec<Vec<f64>>>,
    /// `group_factors[channel][sigma0][temp]` = group_shielded/group_unshielded;
    /// 1.0 for channels whose unshielded group value vanishes.
    pub group_factors: Vec<Vec<Vec<f64>>>,
}

/// Collapse per-node results onto a group structure. `GroupStructure` boundaries are
/// ascending (group 0 = lowest energy); the collapse itself is order-agnostic.
/// `resolved` carries resolved-resonance ranges: their segment moments are
/// integrated pointwise (D6e) instead of inheriting the uncovered-segment
/// σ0/(σ0+background) suppression.
pub(crate) fn collapse_to_groups(
    nodes: &[ShieldNode],
    ranges: &[(f64, f64)],
    resolved: &[&ResonanceRange],
    groups: &crate::groups::GroupStructure,
    sig0: &[f64],
    temps: &[f64],
    eval: &crate::activation::Evaluation,
) -> Result<Vec<ShieldGroup>, String> {
    let bounds = &groups.boundaries_ev;
    let n_groups = bounds.len().saturating_sub(1);
    // D6e: the resolved-range quadrature is Doppler-broadened per
    // temperature — SIGMA1 on the 0 K reconstruction, sampled once per
    // (range, T) so every overlapping group segment shares the grid.
    let broadened: Vec<Vec<Option<Broadened>>> = resolved
        .iter()
        .map(|r| {
            temps
                .iter()
                .map(|&t| broaden_range(r, t))
                .collect::<Result<Vec<_>, String>>()
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut out = Vec::new();
    for g in 0..n_groups {
        let (hi, lo) = (bounds[g].max(bounds[g + 1]), bounds[g].min(bounds[g + 1]));
        // Segment = group ∩ union of unresolved ranges.
        let mut segs: Vec<(f64, f64)> = Vec::new();
        for &(el, eh) in ranges {
            let a = lo.max(el);
            let b = hi.min(eh);
            if a < b {
                segs.push((a, b));
            }
        }
        // Resolved segments: group ∩ union of resolved ranges.
        let mut res_segs: Vec<(f64, f64)> = Vec::new();
        for range in resolved {
            let a = lo.max(range.energy_min);
            let b = hi.min(range.energy_max);
            if a < b {
                res_segs.push((a, b));
            }
        }
        if segs.is_empty() && res_segs.is_empty() {
            continue;
        }
        segs.sort_by(|a, b| a.0.total_cmp(&b.0));
        res_segs.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Merge overlapping resolved segments into a disjoint union so the
        // coverage bookkeeping never double-counts lethargy.
        let mut merged: Vec<(f64, f64)> = Vec::new();
        for &(a, b) in &res_segs {
            if let Some(last) = merged.last_mut() {
                if a <= last.1 {
                    last.1 = last.1.max(b);
                    continue;
                }
            }
            merged.push((a, b));
        }
        let res_segs = merged;
        let group_width = hi.ln() - lo.ln();
        let covered_u: f64 = segs.iter().map(|(a, b)| b.ln() - a.ln()).sum();
        let covered_r: f64 = res_segs.iter().map(|(a, b)| b.ln() - a.ln()).sum();
        let covered = covered_u + covered_r;
        let (overlap, overlap_r) = if group_width > 0.0 {
            (covered / group_width, covered_r / group_width)
        } else {
            (0.0, 0.0)
        };
        // Node energies inside the unresolved segments (covered nodes only).
        let inside: Vec<&ShieldNode> = nodes
            .iter()
            .filter(|n| {
                n.covered
                    && segs
                        .iter()
                        .any(|&(a, b)| n.energy_ev >= a && n.energy_ev <= b)
            })
            .collect();
        if inside.is_empty() && res_segs.is_empty() {
            continue;
        }
        let ens: Vec<f64> = inside.iter().map(|n| n.energy_ev).collect();
        let mut factors = vec![vec![vec![0.0f64; temps.len()]; sig0.len()]; 4];
        let mut shielded = vec![vec![vec![0.0f64; temps.len()]; sig0.len()]; 4];
        let mut sigma_p = 0.0;
        let mut inf = [0.0f64; 4];
        // Collapse each segment independently and combine with lethargy weight.
        // The trapezoid interpolates log-linearly at interior nodes and extends
        // end values to the segment edges, so the whole segment contributes.
        if covered_u > 0.0 {
            for &(a, b) in &segs {
                let seg_nodes: Vec<f64> =
                    ens.iter().copied().filter(|&v| v >= a && v <= b).collect();
                if seg_nodes.is_empty() {
                    continue;
                }
                let weight = (b.ln() - a.ln()) / covered_u;
                let collapse = |pick: &dyn Fn(&ShieldNode) -> f64| -> f64 {
                    let vals: Vec<f64> = inside
                        .iter()
                        .filter(|n| seg_nodes.contains(&n.energy_ev))
                        .map(|n| pick(n))
                        .collect();
                    if seg_nodes.len() == 1 {
                        vals[0]
                    } else {
                        lethargy_trapezoid(&seg_nodes, &vals, a, b)
                    }
                };
                sigma_p += weight * collapse(&|n| n.sigma_p_b);
                for c in 0..4 {
                    let sigi_c = collapse(&|n| n.infinite_dilution_b[c]);
                    inf[c] += weight * sigi_c;
                    for (i, _) in sig0.iter().enumerate() {
                        for (t, _) in temps.iter().enumerate() {
                            let xs_c = collapse(&|n| {
                                n.sigf
                                    .as_ref()
                                    .map_or(n.infinite_dilution_b[c], |s| s[c][i][t])
                            });
                            shielded[c][i][t] += weight * xs_c;
                            if sigi_c != 0.0 {
                                factors[c][i][t] += weight * xs_c / sigi_c;
                            }
                        }
                    }
                }
            }
        }
        // D6e resolved-range moments: pointwise quadrature per segment.
        // `res_inf[t]` is the lethargy-mean infinite-dilution xs at that
        // temperature — SIGMA1 does not conserve the lethargy mean, so the
        // unshielded reference genuinely moves with T and the Bondarenko
        // factor must divide by its own column's dilute xs (against the
        // 0 K mean, a near-dilute σ0 column would report f > 1 — a
        // temperature shift masquerading as anti-shielding). `res_w` and
        // `res_xw` carry raw segment integrals for the full-group fold.
        let mut res_inf = vec![[0.0f64; 4]; temps.len()];
        let mut res_w = vec![vec![0.0f64; sig0.len()]; temps.len()];
        let mut res_xw = vec![vec![vec![0.0f64; sig0.len()]; temps.len()]; 4];
        let mut res_sigma_p = 0.0f64;
        if covered_r > 0.0 {
            for &(a, b) in &res_segs {
                let covering_idx: Vec<usize> = resolved
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.energy_min < b && r.energy_max > a)
                    .map(|(idx, _)| idx)
                    .collect();
                if covering_idx.is_empty() {
                    continue;
                }
                let covering: Vec<&ResonanceRange> =
                    covering_idx.iter().map(|&i| resolved[i]).collect();
                // σ_p keeps the exact 0 K reconstruction — the potential
                // scatter proxy is a smooth background term, not a
                // temperature column.
                let seg0 =
                    resolved_segment_moments(&ResolvedXs::Exact(&covering), &covering, a, b, sig0)?;
                // Potential scattering over a resolved range is approximated
                // by the lethargy-mean elastic channel.
                res_sigma_p += (seg0.lethargy / covered_r) * seg0.inf[1] / seg0.lethargy;
                // One quadrature per temperature on the SIGMA1-broadened
                // grids — resonance valleys fill with T, so the escape
                // weight honestly relaxes as the column warms.
                for (t, _) in temps.iter().enumerate() {
                    let grids: Vec<&Broadened> = covering_idx
                        .iter()
                        .filter_map(|&ri| broadened[ri][t].as_ref())
                        .collect();
                    if grids.is_empty() {
                        continue;
                    }
                    let seg = resolved_segment_moments(
                        &ResolvedXs::Broadened(&grids),
                        &covering,
                        a,
                        b,
                        sig0,
                    )?;
                    let weight = seg.lethargy / covered_r;
                    for c in 0..4 {
                        res_inf[t][c] += weight * seg.inf[c] / seg.lethargy;
                    }
                    for (i, _) in sig0.iter().enumerate() {
                        res_w[t][i] += seg.w[i];
                        for c in 0..4 {
                            res_xw[c][t][i] += seg.xw[c][i];
                        }
                    }
                }
            }
        }
        if covered > 0.0 {
            sigma_p = (covered_u * sigma_p + covered_r * res_sigma_p) / covered;
        }
        // Uncovered remainder: the group's lethargy outside the union of
        // covered (unresolved + resolved) segments.
        let mut all_segs = segs.clone();
        all_segs.extend_from_slice(&res_segs);
        all_segs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut uncovered: Vec<(f64, f64)> = Vec::new();
        let mut edge = lo;
        for &(a, b) in &all_segs {
            let a = a.max(edge);
            if a > edge {
                uncovered.push((edge, a));
            }
            edge = edge.max(b);
        }
        if edge < hi {
            uncovered.push((edge, hi));
        }
        let rest_width: f64 = uncovered.iter().map(|(a, b)| b.ln() - a.ln()).sum();
        let mut background = [0.0f64; 4];
        if rest_width > 0.0 {
            for (c, mt) in [1, 2, 18, 102].iter().enumerate() {
                let mut acc = 0.0;
                for &(a, b) in &uncovered {
                    acc += mf3_lethargy_mean(eval, *mt, a, b)? * (b.ln() - a.ln());
                }
                background[c] = acc / rest_width;
            }
        }
        // Segment mean weight and weighted moment via the node ptables.
        let sig0_max = sig0[0];
        let mut weight_mean = vec![vec![0.0f64; temps.len()]; sig0.len()];
        let mut xw_seg = vec![vec![vec![0.0f64; temps.len()]; sig0.len()]; 4];
        if covered_u > 0.0 {
            for &(a, b) in &segs {
                let seg_nodes: Vec<f64> =
                    ens.iter().copied().filter(|&v| v >= a && v <= b).collect();
                if seg_nodes.is_empty() {
                    continue;
                }
                let wseg = (b.ln() - a.ln()) / covered_u;
                let seg_inside: Vec<&ShieldNode> = inside
                    .iter()
                    .filter(|n| seg_nodes.contains(&n.energy_ev))
                    .copied()
                    .collect();
                for (i, &s0) in sig0.iter().enumerate() {
                    for (t, _) in temps.iter().enumerate() {
                        let (wm_vals, xw_vals): (Vec<f64>, [Vec<f64>; 4]) = if seg_nodes.len() == 1
                        {
                            let (wm, _) = node_w_and_xw(seg_inside[0], 0, s0, sig0_max, t);
                            let mut xv: [Vec<f64>; 4] = Default::default();
                            for c in 0..4 {
                                xv[c] = vec![node_w_and_xw(seg_inside[0], c, s0, sig0_max, t).1];
                            }
                            (vec![wm], xv)
                        } else {
                            let wm: Vec<f64> = seg_inside
                                .iter()
                                .map(|n| node_w_and_xw(n, 0, s0, sig0_max, t).0)
                                .collect();
                            let mut xv: [Vec<f64>; 4] = Default::default();
                            for c in 0..4 {
                                xv[c] = seg_inside
                                    .iter()
                                    .map(|n| node_w_and_xw(n, c, s0, sig0_max, t).1)
                                    .collect();
                            }
                            (wm, xv)
                        };
                        weight_mean[i][t] += wseg
                            * if wm_vals.len() == 1 {
                                wm_vals[0]
                            } else {
                                lethargy_trapezoid(&seg_nodes, &wm_vals, a, b)
                            };
                        for c in 0..4 {
                            xw_seg[c][i][t] += wseg
                                * if xw_vals[c].len() == 1 {
                                    xw_vals[c][0]
                                } else {
                                    lethargy_trapezoid(&seg_nodes, &xw_vals[c], a, b)
                                };
                        }
                    }
                }
            }
        }
        let bkg_t = background[0];
        // Unshielded is per-temperature internally: the resolved dilute
        // mean moves with T, so each column's factor divides by its own
        // dilute xs. The emitted `group_unshielded_b` is the lowest-T
        // column — the table's natural reference point.
        let mut unshielded_t = vec![[0.0f64; 4]; temps.len()];
        let mut group_shielded = vec![vec![vec![0.0f64; temps.len()]; sig0.len()]; 4];
        let mut group_factors = vec![vec![vec![1.0f64; temps.len()]; sig0.len()]; 4];
        let overlap_u = overlap - overlap_r;
        for c in 0..4 {
            // Unshielded group xs: unresolved segments carry their node
            // means, resolved segments carry the quadrature integral, the
            // remainder keeps the smooth MF=3 background.
            for t in 0..temps.len() {
                unshielded_t[t][c] = overlap_u * inf[c]
                    + overlap_r * res_inf[t][c]
                    + (1.0 - overlap) * background[c];
            }
            if unshielded_t.iter().all(|u| u[c] == 0.0) {
                continue;
            }
            for (i, &s0) in sig0.iter().enumerate() {
                let w_rest = s0 / (s0 + bkg_t);
                for t in 0..temps.len() {
                    if unshielded_t[t][c] == 0.0 {
                        continue;
                    }
                    if i == 0 {
                        // The infinite-dilution column is the reference by
                        // definition; pin it exactly rather than leaving the
                        // ~1e-10 float residual of the weight fold.
                        group_shielded[c][i][t] = unshielded_t[t][c];
                        group_factors[c][i][t] = 1.0;
                        continue;
                    }
                    // num = covered xs·w integrals: unresolved ptable
                    // means (normalized by covered_u), resolved pointwise
                    // integrals, plus the uncovered background under its
                    // own escape weight.
                    let num = covered_u * xw_seg[c][i][t]
                        + res_xw[c][t][i]
                        + rest_width * background[c] * w_rest;
                    let den = covered_u * weight_mean[i][t] + res_w[t][i] + rest_width * w_rest;
                    if den > 0.0 {
                        group_shielded[c][i][t] = num / den;
                        group_factors[c][i][t] = group_shielded[c][i][t] / unshielded_t[t][c];
                    }
                }
            }
        }
        let group_unshielded = unshielded_t[0];
        let _ = res_sigma_p;
        out.push(ShieldGroup {
            group: g,
            overlap_fraction: overlap,
            resolved_overlap_fraction: overlap_r,
            sigma_p_b: sigma_p,
            infinite_dilution_b: inf,
            factors,
            shielded_b: shielded,
            background_b: background,
            weight_mean,
            group_unshielded_b: group_unshielded,
            group_shielded_b: group_shielded,
            group_factors,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
