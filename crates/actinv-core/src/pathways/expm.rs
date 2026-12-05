//! Dense matrix exponential (scaling and squaring, Pade 13) and the per-step chain propagation built on it.

// ---- dense matrix exponential -------------------------------------------------------------------------------

pub(super) const PADE13: [f64; 14] = [
    64764752532480000.0,
    32382376266240000.0,
    7771770303897600.0,
    1187353796428800.0,
    129060195264000.0,
    10559470521600.0,
    670442572800.0,
    33522128640.0,
    1323241920.0,
    40840800.0,
    960960.0,
    16380.0,
    182.0,
    1.0,
];
/// Largest 1-norm for which the degree-13 Pade approximant meets double-precision backward error (Higham 2005).
pub(super) const THETA13: f64 = 5.371920351148152;

pub(super) fn identity(n: usize) -> Vec<f64> {
    let mut m = vec![0.0; n * n];
    for i in 0..n {
        m[i * n + i] = 1.0;
    }
    m
}

/// Row-major `n x n` product.
pub(super) fn matmul(a: &[f64], b: &[f64], n: usize) -> Vec<f64> {
    let mut c = vec![0.0; n * n];
    for i in 0..n {
        for k in 0..n {
            let aik = a[i * n + k];
            if aik == 0.0 {
                continue;
            }
            for j in 0..n {
                c[i * n + j] += aik * b[k * n + j];
            }
        }
    }
    c
}

/// Solve `a x = b` for an `n x n` right-hand-side block by Gaussian elimination with partial pivoting.
pub(super) fn solve(mut a: Vec<f64>, mut b: Vec<f64>, n: usize) -> Result<Vec<f64>, String> {
    for col in 0..n {
        let mut pivot = col;
        let mut best = a[col * n + col].abs();
        for row in col + 1..n {
            let value = a[row * n + col].abs();
            if value > best {
                best = value;
                pivot = row;
            }
        }
        if best == 0.0 || !best.is_finite() {
            return Err("matrix exponential: singular Pade denominator".into());
        }
        if pivot != col {
            for j in 0..n {
                a.swap(col * n + j, pivot * n + j);
                b.swap(col * n + j, pivot * n + j);
            }
        }
        let diagonal = a[col * n + col];
        for row in col + 1..n {
            let factor = a[row * n + col] / diagonal;
            if factor == 0.0 {
                continue;
            }
            for j in col..n {
                let above = a[col * n + j];
                a[row * n + j] -= factor * above;
            }
            for j in 0..n {
                let above = b[col * n + j];
                b[row * n + j] -= factor * above;
            }
        }
    }
    for col in 0..n {
        for row in (0..n).rev() {
            let mut value = b[row * n + col];
            for j in row + 1..n {
                value -= a[row * n + j] * b[j * n + col];
            }
            b[row * n + col] = value / a[row * n + row];
        }
    }
    Ok(b)
}

/// `sinh(x) / x`, with a short series where the quotient would lose digits.
fn sinhc(x: f64) -> f64 {
    if x.abs() < 0.1 {
        let x2 = x * x;
        1.0 + x2 / 6.0
            * (1.0 + x2 / 20.0 * (1.0 + x2 / 42.0 * (1.0 + x2 / 72.0 * (1.0 + x2 / 110.0))))
    } else {
        x.sinh() / x
    }
}

/// Off-diagonal entry of `exp([[a11, 0], [off, a22]])` (or its transpose, which is the same value): Higham,
/// Functions of Matrices (2008), eq. (10.42), `off * exp((a11 + a22) / 2) * sinhc((a22 - a11) / 2)`. For well
/// separated diagonal entries the algebraically equal divided difference avoids overflow of the half-sum form.
pub(super) fn block_off_diagonal(a11: f64, a22: f64, off: f64) -> f64 {
    if off == 0.0 {
        return 0.0;
    }
    let half_gap = 0.5 * (a22 - a11);
    if half_gap.abs() < 1.0 {
        off * (0.5 * (a11 + a22)).exp() * sinhc(half_gap)
    } else {
        off * (a22.exp() - a11.exp()) / (a22 - a11)
    }
}

/// Overwrite the diagonal and first off-diagonal of the triangular `r ~ exp(factor * a)` with values computed
/// directly from `a` (Al-Mohy and Higham, SIAM J. Matrix Anal. Appl. 31(3):970-989, 2009, section 2 and Code
/// Fragment 2.1). Repeated squaring otherwise multiplies the rounding error of a tiny leading exponential into
/// the slow modes ("overscaling"); the exact diagonal and first off-diagonal stop that.
fn triangular_refresh(r: &mut [f64], a: &[f64], n: usize, lower: bool, factor: f64) {
    for i in 0..n {
        r[i * n + i] = (factor * a[i * n + i]).exp();
    }
    for i in 0..n.saturating_sub(1) {
        let (row, col) = if lower { (i + 1, i) } else { (i, i + 1) };
        r[row * n + col] = block_off_diagonal(
            factor * a[i * n + i],
            factor * a[(i + 1) * n + i + 1],
            factor * a[row * n + col],
        );
    }
}

/// `Some(true)` when every entry above the diagonal is exactly zero, `Some(false)` when every entry below it is
/// (and some above is not), `None` for a general matrix.
fn triangular_kind(a: &[f64], n: usize) -> Option<bool> {
    let upper_zero = (0..n).all(|i| (i + 1..n).all(|j| a[i * n + j] == 0.0));
    if upper_zero {
        return Some(true);
    }
    let lower_zero = (0..n).all(|i| (0..i).all(|j| a[i * n + j] == 0.0));
    lower_zero.then_some(false)
}

/// Dense matrix exponential of a row-major `n x n` matrix: scaling and squaring with the degree-13 Pade
/// approximant (Higham, SIAM J. Matrix Anal. Appl. 26, 2005). Exactly triangular input (the chain matrices)
/// additionally gets the Al-Mohy and Higham (2009) diagonal and first off-diagonal correction after the Pade
/// step and after every squaring, so a huge norm from a short-lived nuclide does not cost the slow modes digits.
pub(crate) fn expm(a: &[f64], n: usize) -> Result<Vec<f64>, String> {
    if a.len() != n * n {
        return Err(format!(
            "matrix exponential: {} entries for an {n}x{n} matrix",
            a.len()
        ));
    }
    if n == 0 {
        return Ok(Vec::new());
    }
    if a.iter().any(|x| !x.is_finite()) {
        return Err("matrix exponential: input is not finite".into());
    }
    let norm = (0..n)
        .map(|j| (0..n).map(|i| a[i * n + j].abs()).sum::<f64>())
        .fold(0.0, f64::max);
    let squarings = if norm > THETA13 {
        ((norm / THETA13).log2().ceil() as usize).min(1000)
    } else {
        0
    };
    let scale = 0.5f64.powi(squarings as i32);
    let a1: Vec<f64> = a.iter().map(|x| x * scale).collect();
    let a2 = matmul(&a1, &a1, n);
    let a4 = matmul(&a2, &a2, n);
    let a6 = matmul(&a4, &a2, n);
    let ident = identity(n);
    let b = &PADE13;
    let combine = |terms: &[(f64, &[f64])]| -> Vec<f64> {
        let mut out = vec![0.0; n * n];
        for (coefficient, matrix) in terms {
            for (o, x) in out.iter_mut().zip(matrix.iter()) {
                *o += coefficient * x;
            }
        }
        out
    };
    // U = A [ A6 (b13 A6 + b11 A4 + b9 A2) + b7 A6 + b5 A4 + b3 A2 + b1 I ]
    let inner_u = combine(&[
        (b[13], a6.as_slice()),
        (b[11], a4.as_slice()),
        (b[9], a2.as_slice()),
    ]);
    let mut w = matmul(&a6, &inner_u, n);
    let low_u = combine(&[
        (b[7], a6.as_slice()),
        (b[5], a4.as_slice()),
        (b[3], a2.as_slice()),
        (b[1], ident.as_slice()),
    ]);
    for (x, y) in w.iter_mut().zip(&low_u) {
        *x += y;
    }
    let u = matmul(&a1, &w, n);
    // V = A6 (b12 A6 + b10 A4 + b8 A2) + b6 A6 + b4 A4 + b2 A2 + b0 I
    let inner_v = combine(&[
        (b[12], a6.as_slice()),
        (b[10], a4.as_slice()),
        (b[8], a2.as_slice()),
    ]);
    let mut v = matmul(&a6, &inner_v, n);
    let low_v = combine(&[
        (b[6], a6.as_slice()),
        (b[4], a4.as_slice()),
        (b[2], a2.as_slice()),
        (b[0], ident.as_slice()),
    ]);
    for (x, y) in v.iter_mut().zip(&low_v) {
        *x += y;
    }
    let numerator: Vec<f64> = v.iter().zip(&u).map(|(v, u)| v + u).collect();
    let denominator: Vec<f64> = v.iter().zip(&u).map(|(v, u)| v - u).collect();
    let mut r = solve(denominator, numerator, n)?;
    if let Some(lower) = triangular_kind(a, n) {
        triangular_refresh(&mut r, a, n, lower, scale);
        for j in 1..=squarings {
            r = matmul(&r, &r, n);
            triangular_refresh(&mut r, a, n, lower, 0.5f64.powi((squarings - j) as i32));
        }
    } else {
        for _ in 0..squarings {
            r = matmul(&r, &r, n);
        }
    }
    if r.iter().any(|x| !x.is_finite()) {
        return Err("matrix exponential: result is not finite".into());
    }
    Ok(r)
}

/// Advance the chain system `x0 -> x1 -> ... -> xk` by `dt` seconds: `diag[i]` is node i's (nonpositive) removal
/// rate and `sub[i]` the rate of the edge i -> i+1. When every edge rate is positive the system is first
/// rescaled by the diagonal similarity that makes each sub-diagonal entry 1 (`D^-1 M D`, exact), so the
/// exponential works on an O(1)-balanced matrix whatever the rate magnitudes; otherwise it works on the raw matrix.
pub(super) fn chain_step(diag: &[f64], sub: &[f64], dt: f64, v: &mut [f64]) -> Result<(), String> {
    let k = diag.len();
    if k == 1 {
        v[0] *= (diag[0] * dt).exp();
        return Ok(());
    }
    let mut scale = vec![1.0f64; k];
    let mut balanced = true;
    for i in 0..k - 1 {
        let a = sub[i] * dt;
        let s = scale[i] * a;
        if a > 0.0 && s.is_finite() && s > 1e-250 && s < 1e250 {
            scale[i + 1] = s;
        } else {
            balanced = false;
            break;
        }
    }
    let mut m = vec![0.0; k * k];
    for i in 0..k {
        m[i * k + i] = diag[i] * dt;
        if i + 1 < k {
            m[(i + 1) * k + i] = if balanced { 1.0 } else { sub[i] * dt };
        }
    }
    let e = expm(&m, k)?;
    let start: Vec<f64> = if balanced {
        v.iter().zip(&scale).map(|(x, s)| x / s).collect()
    } else {
        v.to_vec()
    };
    for i in 0..k {
        let mut acc = 0.0;
        for (j, x) in start.iter().enumerate().take(i + 1) {
            acc += e[i * k + j] * x;
        }
        v[i] = if balanced { acc * scale[i] } else { acc };
    }
    for x in v.iter_mut() {
        if !x.is_finite() {
            return Err("pathway propagation produced a non-finite value".into());
        }
        // round-off can leave a -1e-30 where the exact entry is zero; every true term is nonnegative
        if *x < 0.0 {
            *x = 0.0;
        }
    }
    Ok(())
}
