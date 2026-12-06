//! Unresolved energy-node construction (rdf2un) and smooth MF=3 backgrounds (rdf3un).

use super::*;
use crate::resonance::{RangeData, ResonanceEvaluation, UnresolvedCase};

// ---------------------------------------------------------------------------
// rdf2un's energy-node construction (PURR eunr list): shaded range edges,
// first-(l,j) interior parameter energies, egridu densification, and resolved/
// unresolved overlap marking. Returns nodes with the same meaning as PURR's
// eunr: negative values mark out-of-unresolved-range overlap nodes; callers use
// abs(node) for evaluation.
// ---------------------------------------------------------------------------

pub(super) const ETOP: f64 = 5.0e6;
pub(super) const WIDE: f64 = 1.26;

pub(super) fn ilist2(list: &mut Vec<f64>, e: f64) {
    match list.binary_search_by(|v| v.total_cmp(&e)) {
        Ok(_) => {}
        Err(pos) => list.insert(pos, e),
    }
}

/// Build PURR's eunr node list for an evaluation. Returns `(node, covered)`:
/// `covered` is false for overlap-marked nodes (negative in PURR).
pub(crate) fn eunr_nodes(eval: &ResonanceEvaluation) -> Vec<(f64, bool)> {
    let mut eunr: Vec<f64> = vec![ETOP];
    let mut indep = false;
    let mut elr = 0.0f64;
    let mut ehr = ETOP;
    for isotope in &eval.isotopes {
        for range in &isotope.ranges {
            let el = sigfig(range.energy_min, 7, 0);
            let eh = sigfig(range.energy_max, 7, 0);
            match &range.data {
                RangeData::Unresolved(unresolved) => {
                    if eh < ehr {
                        ehr = eh;
                    }
                    ilist2(&mut eunr, sigfig(el, 7, -1));
                    ilist2(&mut eunr, sigfig(el, 7, 1));
                    ilist2(&mut eunr, sigfig(eh, 7, -1));
                    ilist2(&mut eunr, sigfig(eh, 7, 1));
                    match unresolved.case {
                        UnresolvedCase::A => indep = true,
                        UnresolvedCase::B | UnresolvedCase::C => {
                            // Interior parameter energies of the first
                            // (l, j) sequence become nodes.
                            if let Some(first) = unresolved.sequences.first() {
                                for (k, point) in first.points.iter().enumerate() {
                                    if k == 0 || k + 1 == first.points.len() {
                                        continue;
                                    }
                                    if let Some(enow) = point.energy {
                                        if enow >= el && enow <= eh {
                                            ilist2(&mut eunr, enow);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {
                    if eh > elr {
                        elr = eh;
                    }
                }
            }
        }
    }

    // Densification pass.
    let mut i = 1usize;
    if eunr.len() < 3 {
        return Vec::new();
    }
    let mut elast = eunr[1];
    loop {
        i += 1;
        if i >= eunr.len() {
            break;
        }
        let enext = eunr[i];
        if enext >= ETOP {
            break;
        }
        if enext >= WIDE * elast || indep {
            let mut et = elast;
            loop {
                let enut = EGRIDU
                    .iter()
                    .copied()
                    .find(|&g| g > et + et / 100.0)
                    .unwrap_or(enext);
                et = enut;
                if et >= enext {
                    break;
                }
                eunr.insert(i, et);
                i += 1;
            }
        }
        elast = eunr[i];
    }

    // Mark out-of-range nodes (PURR stores them negative) and drop the lowest
    // edge node, the highest edge node, and the etop sentinel.
    let mut out = Vec::with_capacity(eunr.len().saturating_sub(3));
    for k in 1..eunr.len().saturating_sub(2) {
        let et = eunr[k];
        let covered = et >= elr && et <= ehr;
        out.push((et, covered));
    }
    out
}

// ---------------------------------------------------------------------------
// rdf3un's smooth backgrounds: MF=3 MT 1/2/18/102 evaluated at the eunr nodes
// (first/last nodes nudged inside), with the LSSF=1 rule that replaces the
// partial-channel backgrounds by the competitive residual.
// ---------------------------------------------------------------------------

/// Evaluate one MF=3 section at `e`, or zero when absent.
pub(super) fn mf3_at(eval: &crate::activation::Evaluation, mt: i32, e: f64) -> Result<f64, String> {
    match eval.mf3.get(&mt) {
        Some(table) => table.evaluate(e),
        None => Ok(0.0),
    }
}

/// `rdf3un` port: per-node backgrounds [total, elastic, fission, capture].
/// `lssf_one` is the last unresolved section's LSSF flag (PURR's module-global
/// semantics). Returns an error on malformed structure; degenerate competition
/// bookkeeping follows PURR's message-then-zero rule.
pub(crate) fn unresolved_backgrounds(
    eval: &crate::activation::Evaluation,
    nodes: &[(f64, bool)],
    lssf_one: bool,
) -> Result<Vec<[f64; 4]>, String> {
    let nunr = nodes.len();
    let mut sb = vec![[0.0f64; 4]; nunr];
    for (ie, &(node, _)) in nodes.iter().enumerate() {
        let mut e = node.abs();
        if ie == 0 {
            e *= 1.00001;
        }
        if ie == nunr - 1 {
            e *= 0.99999;
        }
        sb[ie][0] = mf3_at(eval, 1, e)?;
        sb[ie][1] = mf3_at(eval, 2, e)?;
        sb[ie][2] = mf3_at(eval, 18, e)?;
        sb[ie][3] = mf3_at(eval, 102, e)?;
    }
    if !lssf_one {
        return Ok(sb);
    }
    // LSSF=1: MF=3 already contains the unresolved averages, so the "background"
    // is only the competitive residual total - elastic - fission - capture.
    // Detect the competition onset exactly as PURR does: the first node where
    // the residual exceeds `small`, then require a competitive-reaction
    // threshold below the last node.
    let mut icx = 0usize;
    for (ie, row) in sb.iter().enumerate() {
        let residual = row[0] - row[1] - row[2] - row[3];
        if icx == 0 && residual > SIGMIN {
            icx = ie;
        }
    }
    let ecomp = if icx > 0 {
        nodes[icx].0.abs()
    } else {
        f64::INFINITY
    };
    // A competitive reaction exists when some MF=3 section (MT>4 excluding
    // fission/capture) has a threshold below the last node.
    let elast_node = nodes.last().map_or(0.0, |(e, _)| e.abs());
    let mut has_competition = false;
    for (&mt, table) in &eval.mf3 {
        if mt > 4 && mt != 18 && mt != 19 && mt != 102 {
            if let Some(&first_e) = table.x.first() {
                if 1.00001 * first_e < elast_node {
                    has_competition = true;
                }
            }
        }
    }
    for (ie, row) in sb.iter_mut().enumerate() {
        let total = row[0];
        let mut residual = row[0] - row[1] - row[2] - row[3];
        let tol = 1.0e-6 * total;
        if residual > tol {
            if !has_competition || nodes[ie].0.abs() < ecomp {
                residual = 0.0;
            }
        } else {
            residual = 0.0;
        }
        *row = [residual, 0.0, 0.0, 0.0];
    }
    Ok(sb)
}
