//! Dense linear algebra (Cholesky, products) and the prior covariance of ln φ.

use super::*;

// ---- dense linear algebra ---------------------------------------------------------------------

/// Lower-triangular Cholesky factor of a symmetric positive-definite matrix.
#[allow(clippy::needless_range_loop)]
pub(super) fn cholesky(c: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let n = c.len();
    let mut l = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..=i {
            let mut s = c[i][j];
            for k in 0..j {
                s -= l[i][k] * l[j][k];
            }
            if i == j {
                if !s.is_finite() || s <= 0.0 {
                    return None;
                }
                l[i][i] = s.sqrt();
            } else {
                l[i][j] = s / l[j][j];
            }
        }
    }
    Some(l)
}

/// Solve (L Lᵀ) x = b.
#[allow(clippy::needless_range_loop)]
pub(super) fn cholesky_solve(l: &[Vec<f64>], b: &[f64]) -> Vec<f64> {
    let n = b.len();
    let mut y = vec![0.0; n];
    for i in 0..n {
        let mut s = b[i];
        for j in 0..i {
            s -= l[i][j] * y[j];
        }
        y[i] = s / l[i][i];
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let mut s = y[i];
        for j in i + 1..n {
            s -= l[j][i] * x[j];
        }
        x[i] = s / l[i][i];
    }
    x
}

pub(super) fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

pub(super) fn mat_vec(a: &[Vec<f64>], v: &[f64]) -> Vec<f64> {
    a.iter().map(|row| dot(row, v)).collect()
}

// ---- prior ------------------------------------------------------------------------------------

/// The prior covariance of ln φ over the adjustable groups: D R D.
#[allow(clippy::needless_range_loop)]
pub fn prior_covariance(sd: &[f64], lethargy: &[f64], correlation: &Correlation) -> Vec<Vec<f64>> {
    let n = sd.len();
    let mut p = vec![vec![0.0; n]; n];
    for a in 0..n {
        for b in 0..n {
            let rho = match correlation {
                Correlation::Diagonal => {
                    if a == b {
                        1.0
                    } else {
                        0.0
                    }
                }
                Correlation::LethargyExponential { length } => {
                    (-(lethargy[a] - lethargy[b]).abs() / length).exp()
                }
            };
            p[a][b] = sd[a] * rho * sd[b];
        }
    }
    p
}
