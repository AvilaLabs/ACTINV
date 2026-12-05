//! ACT-ROBUST-01 numerics: the deterministic random stream, the Jacobi eigensolver and
//! the repaired sampling factor of a covariance.

// ---- ACT-ROBUST-01: nonlinear input sampling (P30) ----

/// Deterministic PRNG (xorshift64* + Box-Muller). Fixed seed gives
/// repeatability, not convergence evidence.
pub(super) struct Rng(pub(super) u64);

impl Rng {
    pub(super) fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn uniform(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }
    pub(super) fn normal(&mut self) -> f64 {
        let u1 = self.uniform().max(1e-300);
        let u2 = self.uniform();
        (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
    }
}

/// Off-diagonal entries at or below this fraction of `sqrt(|a_pp·a_qq|)` count as converged.
const JACOBI_PAIR_TOL: f64 = 1e-14;
/// Sweep cap; a converging input needs far fewer.
const JACOBI_MAX_SWEEPS: usize = 200;

/// Symmetric eigendecomposition by cyclic Jacobi sweeps. Returns
/// (eigenvalues in descending order, row-major eigenvector matrix V with
/// column j the eigenvector of eigenvalue j), or None when the input is
/// nonfinite. Deterministic: same input, same rotations, same result.
///
/// A pair is rotated only while `|a_pq| > JACOBI_PAIR_TOL·sqrt(|a_pp·a_qq|)`,
/// and the sweeps stop when one rotates nothing. The test is per pair, so a
/// row with a huge diagonal cannot stop the sweeps before the small rows
/// converge (a global `off_norm ≤ tol·max|a_ii|` test did exactly that).
pub(super) fn jacobi_eigh(a: &[f64], n: usize) -> Option<(Vec<f64>, Vec<f64>)> {
    if a.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let mut m = a.to_vec();
    let mut v = vec![0.0f64; n * n];
    for i in 0..n {
        v[i * n + i] = 1.0;
    }
    for _ in 0..JACOBI_MAX_SWEEPS {
        let mut rotated = false;
        for p in 0..n {
            for q in (p + 1)..n {
                let apq = m[p * n + q];
                let app = m[p * n + p];
                let aqq = m[q * n + q];
                if apq.abs() <= JACOBI_PAIR_TOL * (app * aqq).abs().sqrt() {
                    continue;
                }
                rotated = true;
                let theta = 0.5 * (aqq - app) / apq;
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..n {
                    let mkp = m[k * n + p];
                    let mkq = m[k * n + q];
                    m[k * n + p] = c * mkp - s * mkq;
                    m[k * n + q] = s * mkp + c * mkq;
                }
                for k in 0..n {
                    let mpk = m[p * n + k];
                    let mqk = m[q * n + k];
                    m[p * n + k] = c * mpk - s * mqk;
                    m[q * n + k] = s * mpk + c * mqk;
                }
                for k in 0..n {
                    let vkp = v[k * n + p];
                    let vkq = v[k * n + q];
                    v[k * n + p] = c * vkp - s * vkq;
                    v[k * n + q] = s * vkp + c * vkq;
                }
            }
        }
        if !rotated {
            break;
        }
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&i, &j| m[j * n + j].total_cmp(&m[i * n + i]));
    let eigenvalues: Vec<f64> = order.iter().map(|&i| m[i * n + i]).collect();
    let mut vectors = vec![0.0f64; n * n];
    for (new_j, &old_j) in order.iter().enumerate() {
        for i in 0..n {
            vectors[i * n + new_j] = v[i * n + old_j];
        }
    }
    Some((eigenvalues, vectors))
}

/// Sampling factor of a covariance, repaired in correlation space:
/// `F = D·G` with `D = diag(√c_ii)` and `G` the eigen-clipped factor of the
/// correlation matrix `D⁻¹·C·D⁻¹`, each row of `G` rescaled to unit norm.
/// Draws `F·z` (z standard normal) then keep every variance `c_ii` exactly;
/// only an indefinite correlation structure is changed. Clipping the
/// covariance itself would instead add variance to its least uncertain
/// rows. Rows with a nonpositive or nonfinite variance get a zero row.
/// Returns (factor, clipped negative eigenvalue mass relative to the trace
/// of the correlation matrix) for the channel ledger.
pub(super) fn psd_factor(cov: &[f64], n: usize) -> Option<(Vec<f64>, f64)> {
    // Jacobi assumes symmetric input; collapsed covariances can carry a
    // ledgered asymmetry, so take the symmetric part first
    let active: Vec<usize> = (0..n)
        .filter(|&i| cov[i * n + i].is_finite() && cov[i * n + i] > 0.0)
        .collect();
    let k = active.len();
    let sd: Vec<f64> = active.iter().map(|&i| cov[i * n + i].sqrt()).collect();
    let mut corr = vec![0.0f64; k * k];
    for (a, &i) in active.iter().enumerate() {
        for (b, &j) in active.iter().enumerate() {
            corr[a * k + b] = if a == b {
                1.0
            } else {
                0.5 * (cov[i * n + j] + cov[j * n + i]) / (sd[a] * sd[b])
            };
        }
    }
    let mut factor = vec![0.0f64; n * n];
    if k == 0 {
        return Some((factor, 0.0));
    }
    let (eigenvalues, vectors) = jacobi_eigh(&corr, k)?;
    let clipped: f64 = eigenvalues.iter().map(|l| (-l).max(0.0)).sum::<f64>() / k as f64;
    for (a, &i) in active.iter().enumerate() {
        let row: Vec<f64> = (0..k)
            .map(|j| vectors[a * k + j] * eigenvalues[j].max(0.0).sqrt())
            .collect();
        let norm = row.iter().map(|g| g * g).sum::<f64>().sqrt();
        if norm == 0.0 {
            continue;
        }
        for (j, g) in row.iter().enumerate() {
            factor[i * n + j] = sd[a] * g / norm;
        }
    }
    Some((factor, clipped))
}
