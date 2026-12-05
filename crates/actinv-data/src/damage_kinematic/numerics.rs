//! Small numerical tools: the response triple, Gauss-Legendre quadrature and the linear-recoil integral.

use crate::endf_distributions::interpolate;
use std::sync::OnceLock;

// ---------------------------------------------------------------------------------------------------------
// Small numerical tools
// ---------------------------------------------------------------------------------------------------------

/// Gauss-Legendre nodes and weights on `[-1, 1]`, computed by Newton iteration and cached per order.
pub(super) fn gauss_legendre(n: usize) -> &'static (Vec<f64>, Vec<f64>) {
    static CACHE: [OnceLock<(Vec<f64>, Vec<f64>)>; 65] = [const { OnceLock::new() }; 65];
    let n = n.clamp(1, 64);
    CACHE[n].get_or_init(|| {
        let mut nodes = Vec::with_capacity(n);
        let mut weights = Vec::with_capacity(n);
        for i in 0..n {
            let mut z = (std::f64::consts::PI * (i as f64 + 0.75) / (n as f64 + 0.5)).cos();
            let mut derivative = 1.0;
            for _ in 0..100 {
                let (mut p0, mut p1) = (1.0_f64, z);
                for k in 2..=n {
                    let kf = k as f64;
                    let p2 = ((2.0 * kf - 1.0) * z * p1 - (kf - 1.0) * p0) / kf;
                    p0 = p1;
                    p1 = p2;
                }
                derivative = n as f64 * (z * p1 - p0) / (z * z - 1.0);
                let step = p1 / derivative;
                z -= step;
                if step.abs() < 1e-15 {
                    break;
                }
            }
            nodes.push(z);
            weights.push(2.0 / ((1.0 - z * z) * derivative * derivative));
        }
        (nodes, weights)
    })
}

/// Response of one reaction event: damage energy and the two displacement counts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Resp {
    pub d: f64,
    pub nrt: f64,
    pub arc: f64,
}

impl std::ops::Add for Resp {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self {
            d: self.d + other.d,
            nrt: self.nrt + other.nrt,
            arc: self.arc + other.arc,
        }
    }
}

impl std::ops::AddAssign for Resp {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl std::ops::Mul<f64> for Resp {
    type Output = Self;
    fn mul(self, factor: f64) -> Self {
        Self {
            d: self.d * factor,
            nrt: self.nrt * factor,
            arc: self.arc * factor,
        }
    }
}

pub(super) fn blend_resp(law: i32, e0: f64, e1: f64, e: f64, low: Resp, high: Resp) -> Resp {
    Resp {
        d: interpolate(law, e0, e1, e, low.d, high.d),
        nrt: interpolate(law, e0, e1, e, low.nrt, high.nrt),
        arc: interpolate(law, e0, e1, e, low.arc, high.arc),
    }
}

/// Integral over `[-1, 1]`-mapped `[a, b]` of `f` by `n`-point Gauss-Legendre.
pub(super) fn gl_integral<F: Fn(f64) -> Resp>(a: f64, b: f64, n: usize, f: F) -> Resp {
    let (nodes, weights) = gauss_legendre(n);
    let (half, middle) = (0.5 * (b - a), 0.5 * (b + a));
    let mut total = Resp::default();
    for (x, w) in nodes.iter().zip(weights) {
        total += f(middle + half * x) * (w * half);
    }
    total
}

/// `integral pdf(mu) * response(c0 - c1 mu) dmu` over the cosines with `T >= threshold`. `kinks` are recoil
/// energies at which the response is not smooth; `extra` are cosines at which the density is not smooth.
#[expect(
    clippy::too_many_arguments,
    reason = "each argument is an independent piece of one quadrature: integrand, limits, breaks, nodes"
)]
pub(super) fn linear_response<R, P>(
    response: &R,
    threshold: f64,
    kinks: &[f64],
    c0: f64,
    c1: f64,
    pdf: &P,
    nodes: usize,
    extra: &[f64],
) -> Resp
where
    R: Fn(f64) -> Resp,
    P: Fn(f64) -> f64,
{
    if !(c0 + c1 >= threshold && c0.is_finite() && c1.is_finite()) {
        return Resp::default();
    }
    if c1 <= 0.0 {
        return if c0 >= threshold {
            response(c0)
        } else {
            Resp::default()
        };
    }
    let hi = ((c0 - threshold) / c1).min(1.0);
    if hi <= -1.0 {
        return Resp::default();
    }
    let mut cuts = vec![-1.0, hi];
    for &t in kinks {
        if t.is_finite() {
            let mu = (c0 - t) / c1;
            if mu > -1.0 && mu < hi {
                cuts.push(mu);
            }
        }
    }
    cuts.extend(extra.iter().copied().filter(|mu| *mu > -1.0 && *mu < hi));
    cuts.sort_by(f64::total_cmp);
    cuts.dedup();
    let mut total = Resp::default();
    for piece in cuts.windows(2) {
        if piece[1] > piece[0] {
            total += gl_integral(piece[0], piece[1], nodes, |mu| {
                response(c0 - c1 * mu) * pdf(mu)
            });
        }
    }
    total
}
