//! Grid, block-shape and eigenvalue helpers shared by the MF=33 parser and the collapse.

use super::*;

pub(super) fn checked_grid(values: Vec<f64>, context: &str) -> Result<Vec<f64>, String> {
    if values.len() < 2 {
        return Err(format!(
            "{context}: covariance grid has fewer than two energies"
        ));
    }
    if values
        .iter()
        .any(|value| !value.is_finite() || *value < 0.0)
    {
        return Err(format!(
            "{context}: covariance energies must be finite and nonnegative"
        ));
    }
    if values.windows(2).any(|pair| pair[1] <= pair[0]) {
        return Err(format!(
            "{context}: covariance energies are not strictly increasing"
        ));
    }
    Ok(values)
}

pub(super) fn checked_values(values: &[f64], context: &str) -> Result<(), String> {
    if values.iter().any(|value| !value.is_finite()) {
        return Err(format!("{context}: covariance contains a nonfinite value"));
    }
    Ok(())
}

pub(super) fn pair_table(
    values: &[f64],
    pairs: usize,
    context: &str,
) -> Result<(Vec<f64>, Vec<f64>), String> {
    if values.len() != 2 * pairs {
        return Err(format!(
            "{context}: pair table has {} values, expected {}",
            values.len(),
            2 * pairs
        ));
    }
    let mut energies = Vec::with_capacity(pairs);
    let mut factors = Vec::with_capacity(pairs.saturating_sub(1));
    for (index, pair) in values.as_chunks::<2>().0.iter().enumerate() {
        energies.push(pair[0]);
        if index + 1 < pairs {
            factors.push(pair[1]);
        } else if pair[1] != 0.0 {
            return Err(format!(
                "{context}: final covariance-table F value must be zero, got {}",
                pair[1]
            ));
        }
    }
    Ok((checked_grid(energies, context)?, factors))
}

pub(super) fn outer(left: &[f64], right: &[f64]) -> Vec<f64> {
    let mut values = Vec::with_capacity(left.len() * right.len());
    for &a in left {
        values.extend(right.iter().map(|&b| a * b));
    }
    values
}

/// LB=0..4 expand O(n) ENDF values into a dense rows × columns block. Refuse a block
/// above the per-array cap before allocating it, so a large declared NP cannot
/// exhaust memory (the cap was otherwise enforced only when reading an artifact).
pub(super) fn checked_block(rows: usize, columns: usize, context: &str) -> Result<(), String> {
    let bytes = rows
        .checked_mul(columns)
        .and_then(|cells| cells.checked_mul(size_of::<f64>()))
        .map(|bytes| bytes as u64);
    match bytes {
        Some(bytes) if bytes < MAX_ARRAY_BYTES => Ok(()),
        _ => Err(format!(
            "{context}: a {rows}x{columns} covariance block exceeds the \
             {MAX_ARRAY_BYTES}-byte array cap"
        )),
    }
}

pub(super) fn diagonal(values: &[f64]) -> Vec<f64> {
    let mut matrix = vec![0.0; values.len() * values.len()];
    for (index, value) in values.iter().enumerate() {
        matrix[index * values.len() + index] = *value;
    }
    matrix
}

/// Cyclic Jacobi sweep on a symmetric row-major matrix; returns the extreme
/// eigenvalues (min, max) of the diagonalized limit. Block sizes here are the
/// per-(target, MT) parameter counts — small by construction.
pub(super) fn symmetric_eigen_extremes(symmetric: &[f64], size: usize) -> (f64, f64) {
    if size == 0 {
        return (0.0, 0.0);
    }
    let mut a = symmetric.to_vec();
    let scale = (0..size)
        .map(|i| a[i * size + i].abs())
        .fold(0.0f64, f64::max)
        .max(f64::MIN_POSITIVE);
    for _ in 0..100 {
        let mut off = 0.0f64;
        for i in 0..size {
            for j in (i + 1)..size {
                off += a[i * size + j] * a[i * size + j];
            }
        }
        if off <= 1e-28 * scale * scale {
            break;
        }
        for p in 0..size {
            for q in (p + 1)..size {
                let apq = a[p * size + q];
                if apq == 0.0 {
                    continue;
                }
                let app = a[p * size + p];
                let aqq = a[q * size + q];
                let theta = (aqq - app) / (2.0 * apq);
                let t = if theta >= 0.0 {
                    1.0 / (theta + (1.0 + theta * theta).sqrt())
                } else {
                    -1.0 / (-theta + (1.0 + theta * theta).sqrt())
                };
                let c = 1.0 / (1.0 + t * t).sqrt();
                let s = t * c;
                for k in 0..size {
                    if k == p || k == q {
                        continue;
                    }
                    let akp = a[k * size + p];
                    let akq = a[k * size + q];
                    a[k * size + p] = c * akp - s * akq;
                    a[p * size + k] = a[k * size + p];
                    a[k * size + q] = s * akp + c * akq;
                    a[q * size + k] = a[k * size + q];
                }
                let app_new = c * c * app - 2.0 * s * c * apq + s * s * aqq;
                let aqq_new = s * s * app + 2.0 * s * c * apq + c * c * aqq;
                a[p * size + p] = app_new;
                a[q * size + q] = aqq_new;
                a[p * size + q] = 0.0;
                a[q * size + p] = 0.0;
            }
        }
    }
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for i in 0..size {
        lo = lo.min(a[i * size + i]);
        hi = hi.max(a[i * size + i]);
    }
    (lo, hi)
}

pub(super) fn interval(grid: &[f64], energy: f64) -> Option<usize> {
    let upper = grid.partition_point(|value| *value <= energy);
    (upper > 0 && upper < grid.len()).then_some(upper - 1)
}

pub(super) fn union_grid(left: &[f64], right: &[f64], context: &str) -> Result<Vec<f64>, String> {
    let mut bits: BTreeSet<u64> = left
        .iter()
        .chain(right)
        .map(|value| value.to_bits())
        .collect();
    let mut values: Vec<f64> = bits.iter().map(|bits| f64::from_bits(*bits)).collect();
    values.sort_by(f64::total_cmp);
    bits.clear();
    checked_grid(values, context)
}
