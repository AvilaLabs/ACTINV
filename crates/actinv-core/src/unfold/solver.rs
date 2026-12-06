//! The local model at the current spectrum and the damped Newton inner solve.

use super::*;

/// Largest number of damping increases tried before an inner step is declared stalled.
pub(super) const MAX_DAMPING_TRIES: usize = 60;
/// First damping tried when the Newton step is refused, and the level below which damping is dropped.
pub(super) const DAMPING_START: f64 = 1e-3;
pub(super) const DAMPING_FLOOR: f64 = 1e-6;
/// Relative rise of the objective treated as rounding by the step test.
pub(super) const OBJECTIVE_ROUNDING: f64 = 1e-12;

// ---- the local model and the inner solve ------------------------------------------------------

/// The local model built at xᵏ: f_i(x) = ln(m_i + Σ_a s_ia (exp(x_a − xᵏ_a) − 1)).
pub struct LocalModel<'a> {
    pub m: &'a [f64],
    pub s: &'a [Vec<f64>],
    pub xk: &'a [f64],
}

impl LocalModel<'_> {
    /// Model values and Jacobian at x, or `None` where a prediction is not positive.
    pub fn evaluate(&self, x: &[f64]) -> Option<(Vec<f64>, Vec<Vec<f64>>)> {
        let ratio: Vec<f64> = x.iter().zip(self.xk).map(|(a, b)| (a - b).exp()).collect();
        let mut f = Vec::with_capacity(self.m.len());
        let mut jac = Vec::with_capacity(self.m.len());
        for (mi, si) in self.m.iter().zip(self.s) {
            let mut q = *mi;
            for (sa, ra) in si.iter().zip(&ratio) {
                q += sa * (ra - 1.0);
            }
            if !q.is_finite() || q <= 0.0 {
                return None;
            }
            f.push(q.ln());
            jac.push(si.iter().zip(&ratio).map(|(sa, ra)| sa * ra / q).collect());
        }
        Some((f, jac))
    }
}

/// The Gaussian parts of the objective: prior mean and covariance, data and data covariance.
pub struct Objective<'a> {
    pub x0: &'a [f64],
    pub p0: &'a [Vec<f64>],
    pub y: &'a [f64],
    pub c: &'a [Vec<f64>],
}

/// The inner solve's result: the solution, its iteration count, how many Newton steps were damped,
/// and the objective value.
pub struct InnerSolution {
    pub x: Vec<f64>,
    pub iterations: usize,
    /// Iterations whose Newton step had to be damped.
    pub damped: usize,
    pub objective: f64,
}

/// One evaluation of the objective in whitened coordinates u, with x = x⁰ + L u and P⁰ = L Lᵀ.
pub(super) struct Trial {
    pub(super) u: Vec<f64>,
    pub(super) x: Vec<f64>,
    pub(super) f: Vec<f64>,
    pub(super) jac: Vec<Vec<f64>>,
    pub(super) value: f64,
}

pub(super) fn trial(
    model: &LocalModel,
    objective: &Objective,
    l: &[Vec<f64>],
    c_factor: &[Vec<f64>],
    u: Vec<f64>,
) -> Option<Trial> {
    let x: Vec<f64> = objective
        .x0
        .iter()
        .enumerate()
        .map(|(a, x0)| x0 + dot(&l[a][..=a], &u[..=a]))
        .collect();
    let (f, jac) = model.evaluate(&x)?;
    let r: Vec<f64> = objective.y.iter().zip(&f).map(|(a, b)| a - b).collect();
    let value = dot(&r, &cholesky_solve(c_factor, &r)) + dot(&u, &u);
    value.is_finite().then_some(Trial {
        u,
        x,
        f,
        jac,
        value,
    })
}

/// (x − x⁰)ᵀ P⁰⁻¹ (x − x⁰) as uᵀu with L u = x − x⁰, P⁰ = L Lᵀ.
#[allow(clippy::needless_range_loop)]
pub(super) fn prior_quadratic(p0: &[Vec<f64>], x: &[f64], x0: &[f64]) -> Option<f64> {
    let l = cholesky(p0)?;
    let n = x.len();
    let mut u = vec![0.0; n];
    for a in 0..n {
        let mut s = x[a] - x0[a];
        for b in 0..a {
            s -= l[a][b] * u[b];
        }
        u[a] = s / l[a][a];
    }
    Some(dot(&u, &u))
}

/// Damped Newton on (y − f(x))ᵀ C⁻¹ (y − f(x)) + (x − x⁰)ᵀ P⁰⁻¹ (x − x⁰), from x, in the whitened
/// coordinates u = L⁻¹ (x − x⁰) where the prior term is uᵀu and P⁰ is never inverted. The Hessian is
/// the model's own: f_i is the logarithm of a positive sum of exponentials, so
/// ∂²f_i/∂x_a∂x_b = δ_ab J_ia − J_ia J_ib exactly. Gauss–Newton drops that term and does not contract
/// when the data contradict the prior by many standard deviations; Newton converges there too.
#[allow(clippy::needless_range_loop)]
pub fn inner_solve(
    model: &LocalModel,
    objective: &Objective,
    start_x: &[f64],
    max_inner: usize,
    tolerance: f64,
) -> Result<InnerSolution, String> {
    let n = start_x.len();
    let m = objective.y.len();
    let c_factor = cholesky(objective.c)
        .ok_or("unfold: the measurement covariance is not positive definite")?;
    let l =
        cholesky(objective.p0).ok_or("unfold: the prior covariance is not positive definite")?;
    let c_inv: Vec<Vec<f64>> = (0..m)
        .map(|i| {
            let unit: Vec<f64> = (0..m).map(|j| if i == j { 1.0 } else { 0.0 }).collect();
            cholesky_solve(&c_factor, &unit)
        })
        .collect();
    // u = L⁻¹ (x − x⁰) by forward substitution.
    let mut u0 = vec![0.0; n];
    for a in 0..n {
        let mut s = start_x[a] - objective.x0[a];
        for b in 0..a {
            s -= l[a][b] * u0[b];
        }
        u0[a] = s / l[a][a];
    }
    let mut current = trial(model, objective, &l, &c_factor, u0)
        .ok_or("unfold: the starting point predicts a non-positive measurement")?;
    let mut damping = 0.0f64;
    let mut damped = 0usize;
    for iteration in 1..=max_inner {
        let r: Vec<f64> = objective
            .y
            .iter()
            .zip(&current.f)
            .map(|(a, b)| a - b)
            .collect();
        let lambda = mat_vec(&c_inv, &r);
        // B = J L (m × n), the Jacobian in u.
        let mut b = vec![vec![0.0; n]; m];
        for i in 0..m {
            for k in 0..n {
                let jik = current.jac[i][k];
                if jik != 0.0 {
                    for a in 0..=k {
                        b[i][a] += jik * l[k][a];
                    }
                }
            }
        }
        // Gradient of half the objective: −Bᵀ λ + u.
        let gradient: Vec<f64> = (0..n)
            .map(|a| current.u[a] - (0..m).map(|i| b[i][a] * lambda[i]).sum::<f64>())
            .collect();
        // Half the Hessian: I + Bᵀ (C⁻¹ + diag λ) B − Lᵀ diag(Σ_i λ_i J_i) L.
        let kernel: Vec<Vec<f64>> = (0..m)
            .map(|i| {
                (0..m)
                    .map(|j| c_inv[i][j] + if i == j { lambda[i] } else { 0.0 })
                    .collect()
            })
            .collect();
        let kb: Vec<Vec<f64>> = (0..m)
            .map(|i| {
                (0..n)
                    .map(|a| (0..m).map(|j| kernel[i][j] * b[j][a]).sum())
                    .collect()
            })
            .collect();
        let d: Vec<f64> = (0..n)
            .map(|k| (0..m).map(|i| lambda[i] * current.jac[i][k]).sum())
            .collect();
        let mut h = vec![vec![0.0; n]; n];
        for a in 0..n {
            for bb in 0..=a {
                let mut s = if a == bb { 1.0 } else { 0.0 };
                for i in 0..m {
                    s += b[i][a] * kb[i][bb];
                }
                // (Lᵀ D L)_{a,bb} = Σ_k L_ka d_k L_kbb over k ≥ a.
                for k in a..n {
                    s -= l[k][a] * d[k] * l[k][bb];
                }
                h[a][bb] = s;
                h[bb][a] = s;
            }
        }
        let ceiling = current.value + OBJECTIVE_ROUNDING * current.value.abs().max(1.0);
        let mut accepted = None;
        for _ in 0..MAX_DAMPING_TRIES {
            let mut shifted = h.clone();
            for a in 0..n {
                shifted[a][a] += damping;
            }
            if let Some(factor) = cholesky(&shifted) {
                let minus: Vec<f64> = gradient.iter().map(|g| -g).collect();
                let delta = cholesky_solve(&factor, &minus);
                let u: Vec<f64> = current.u.iter().zip(&delta).map(|(a, b)| a + b).collect();
                if let Some(next) = trial(model, objective, &l, &c_factor, u) {
                    if next.value <= ceiling {
                        accepted = Some(next);
                        break;
                    }
                }
            }
            damping = (4.0 * damping).max(DAMPING_START);
        }
        let Some(next) = accepted else {
            return Err(
                "unfold: the inner solve stalled: no damped Newton step lowers the objective"
                    .to_owned(),
            );
        };
        let step = next
            .x
            .iter()
            .zip(&current.x)
            .fold(0.0f64, |acc, (a, b)| acc.max((a - b).abs()));
        let undamped = damping == 0.0;
        if !undamped {
            damped += 1;
        }
        current = next;
        // Converged on a short undamped step: a damped step is shortened and says nothing about
        // how far the stationary point still is.
        if undamped && step <= tolerance {
            return Ok(InnerSolution {
                x: current.x,
                iterations: iteration,
                damped,
                objective: current.value,
            });
        }
        damping = if damping / 10.0 < DAMPING_FLOOR {
            0.0
        } else {
            damping / 10.0
        };
    }
    Err(format!(
        "unfold: the inner solve did not converge in {max_inner} iterations"
    ))
}
