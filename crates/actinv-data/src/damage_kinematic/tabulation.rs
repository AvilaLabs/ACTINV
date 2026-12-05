//! Pointwise tabulation with refinement, and the upper bounds reported for uncovered channels.

use super::{MAX_GRID_POINTS, MAX_REFINE_PASSES, REFINE_TOLERANCE};
use crate::groups::{GroupStructure, Tabulated};
use rayon::prelude::*;

// ---------------------------------------------------------------------------------------------------------
// Pointwise tabulation with refinement
// ---------------------------------------------------------------------------------------------------------

pub(super) struct Tabulation<const N: usize> {
    pub(super) energies: Vec<f64>,
    pub(super) values: Vec<[f64; N]>,
    /// Segments still above tolerance after the last pass.
    pub(super) unresolved: usize,
}

fn midpoint(e0: f64, e1: f64) -> f64 {
    if e0 > 0.0 && e1 / e0 > 4.0 {
        (e0 * e1).sqrt()
    } else {
        0.5 * (e0 + e1)
    }
}

/// Evaluate `eval` on the channel's cross-section grid (plus group boundaries and `extra`) and bisect segments
/// whose midpoint departs from the lin-lin interpolant.
pub(super) fn tabulate<const N: usize, F>(
    sigma: &Tabulated,
    groups: &GroupStructure,
    extra: &[f64],
    eval: F,
) -> Result<Tabulation<N>, String>
where
    F: Fn(f64) -> [f64; N] + Sync,
{
    let low = sigma.x[0];
    let high = sigma.x[sigma.x.len() - 1];
    let mut grid: Vec<f64> = sigma.x.iter().copied().filter(|e| *e > 0.0).collect();
    for pair in sigma.x.windows(2) {
        if pair[0] == pair[1] && pair[0] > 0.0 {
            grid.push(pair[0].next_down());
        }
    }
    grid.extend(
        groups
            .boundaries_ev
            .iter()
            .copied()
            .filter(|b| *b > low && *b < high),
    );
    grid.extend(extra.iter().copied().filter(|e| *e > low && *e < high));
    grid.sort_by(f64::total_cmp);
    grid.dedup_by(|a, b| a.to_bits() == b.to_bits());
    if grid.len() < 2 {
        return Err("cross-section grid has fewer than two positive points".into());
    }
    let values: Vec<[f64; N]> = grid.par_iter().map(|&e| eval(e)).collect();
    let mut floor = [0.0_f64; N];
    for row in &values {
        for (slot, value) in floor.iter_mut().zip(row) {
            *slot = slot.max(value.abs());
        }
    }
    for slot in &mut floor {
        *slot *= 1e-9;
    }
    #[derive(Clone, Copy)]
    struct Segment<const N: usize> {
        e0: f64,
        v0: [f64; N],
        e1: f64,
        v1: [f64; N],
    }
    let mut frontier: Vec<Segment<N>> = grid
        .windows(2)
        .zip(values.windows(2))
        .map(|(e, v)| Segment {
            e0: e[0],
            v0: v[0],
            e1: e[1],
            v1: v[1],
        })
        .collect();
    let mut points: Vec<(f64, [f64; N])> = grid.iter().copied().zip(values).collect();
    for _ in 0..MAX_REFINE_PASSES {
        let mids: Vec<f64> = frontier.iter().map(|s| midpoint(s.e0, s.e1)).collect();
        let mid_values: Vec<[f64; N]> = mids.par_iter().map(|&e| eval(e)).collect();
        let mut next = Vec::new();
        let mut added = Vec::new();
        for ((segment, &m), vm) in frontier.iter().zip(&mids).zip(&mid_values) {
            if !(m > segment.e0 && m < segment.e1) {
                continue;
            }
            let fails = (0..N).any(|j| {
                let linear = 0.5 * (segment.v0[j] + segment.v1[j]);
                (vm[j] - linear).abs() > REFINE_TOLERANCE * vm[j].abs().max(linear.abs()) + floor[j]
            });
            if fails {
                added.push((m, *vm));
                next.push(Segment {
                    e0: segment.e0,
                    v0: segment.v0,
                    e1: m,
                    v1: *vm,
                });
                next.push(Segment {
                    e0: m,
                    v0: *vm,
                    e1: segment.e1,
                    v1: segment.v1,
                });
            }
        }
        if points.len() + added.len() > MAX_GRID_POINTS {
            return Err(format!(
                "damage-energy refinement would exceed the {MAX_GRID_POINTS}-point safety cap"
            ));
        }
        points.extend(added);
        frontier = next;
        if frontier.is_empty() {
            break;
        }
    }
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (energies, values) = points.into_iter().unzip();
    Ok(Tabulation {
        energies,
        values,
        unresolved: frontier.len(),
    })
}

/// Group values of component `j` of a tabulation with the builder's flat-lethargy flux weight.
pub(super) fn collapse_component<const N: usize>(
    tabulation: &Tabulation<N>,
    j: usize,
    groups: &GroupStructure,
) -> Result<Vec<f64>, String> {
    let n = tabulation.energies.len();
    let table = Tabulated {
        interpolation: vec![(n, 2)],
        x: tabulation.energies.clone(),
        y: tabulation.values.iter().map(|row| row[j]).collect(),
    };
    let collapsed = groups.collapse(&table)?;
    let scale = collapsed.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
    if collapsed
        .iter()
        .any(|v| !v.is_finite() || *v < -1e-9 * scale)
    {
        return Err("collapsed damage quantity is nonfinite or negative".into());
    }
    Ok(collapsed.into_iter().map(|v| v.max(0.0)).collect())
}

// ---------------------------------------------------------------------------------------------------------
// Uncovered channels
// ---------------------------------------------------------------------------------------------------------

/// Nucleons carried away by the emitted particles of an MT, where the MT fixes them.
pub(super) fn emitted_nucleons(mt: i32) -> Option<f64> {
    Some(match mt {
        4 | 50..=91 => 1.0,
        11 => 4.0,
        16 | 875..=891 => 2.0,
        17 => 3.0,
        22 => 5.0,
        23 => 13.0,
        24 => 6.0,
        25 => 7.0,
        28 => 2.0,
        29 => 9.0,
        30 => 10.0,
        32 => 3.0,
        33 | 34 => 4.0,
        35 => 11.0,
        36 => 12.0,
        37 => 4.0,
        41 => 3.0,
        42 => 4.0,
        44 => 3.0,
        45 => 6.0,
        103 | 600..=649 => 1.0,
        104 | 650..=699 => 2.0,
        105 | 700..=749 => 3.0,
        106 | 750..=799 => 3.0,
        107 | 800..=849 => 4.0,
        108 => 8.0,
        109 => 12.0,
        111 => 2.0,
        112 => 5.0,
        113 => 11.0,
        114 => 10.0,
        115 => 3.0,
        116 => 4.0,
        117 => 6.0,
        152 => 5.0,
        153 => 6.0,
        _ => return None,
    })
}

/// Upper bound (eV) on the damage energy of one event of a reaction with Q value `q`.
///
/// With the residual of mass `M_r` (neutron masses) and the other products of total mass `A + 1 - M_r`, the
/// residual's centre-of-mass kinetic energy cannot exceed `E_c' (A + 1 - M_r) / (A + 1)` (the others carry at
/// least that share, with equal and opposite momentum), and its laboratory speed at most the sum of its
/// centre-of-mass speed and the centre-of-mass drift: `T <= (sqrt(M_r E) / (A + 1) + sqrt(E_c' (A + 1 - M_r) /
/// (A + 1)))^2`, `E_c' = A E / (A + 1) + Q`. Damage energy never exceeds the recoil energy, so `T` also bounds
/// it. When the MT does not fix the emitted nucleons the bound is the total kinetic energy `E + Q`, which no
/// recoil can exceed.
pub(super) fn damage_upper_bound(awr: f64, q: f64, emitted: Option<f64>, e: f64) -> f64 {
    let a1 = awr + 1.0;
    let total = (e + q).max(0.0);
    let Some(n) = emitted else {
        return total;
    };
    let m_res = a1 - n;
    let kinetic = awr * e / a1 + q;
    if m_res <= 0.0 || kinetic <= 0.0 {
        return 0.0;
    }
    let t = ((m_res * e).sqrt() / a1 + (kinetic * (a1 - m_res) / a1).sqrt()).powi(2);
    t.min(total)
}
