//! Reverse mode of the CRAM step: the adjoint of `cram::step_with_tangents`, carrying
//! response sensitivities backward through the same incomplete-partial-fraction recurrence
//! with transposed solves on the same factors. Kept apart from `cram.rs`, whose bytes the
//! fusion-isotope receipt pins.
use crate::cram::Cram;
use crate::sparse::{lu, Csc, Lu};
use num_complex::Complex64 as C64;

/// Reverse-mode result of one CRAM step: the adjoints at the step start and each
/// adjoint's gradient contribution from this step, indexed `[adjoint][direction]`.
pub struct AdjointStep {
    pub adjoints: Vec<Vec<f64>>,
    pub gradients: Vec<Vec<f64>>,
}

/// Reverse sweep of the recurrence `step_with_tangents` differentiates. `adjoints[a]`
/// is `dR_a / d n(t+dt)`; the result carries `dR_a / d n(t)` and the step's share of
/// `dR_a / d p` for every direction (scaled like the forward tangents). The forward
/// poles are recomputed with the same factor and refined solve, so `z` matches the
/// forward pass bit for bit.
pub fn step_adjoint(
    a: &Csc,
    n0: &[f64],
    adjoints: &[Vec<f64>],
    directions: &[Csc],
    direction_scales: &[f64],
    dt: f64,
    c: &Cram,
) -> Result<AdjointStep, String> {
    let n = a.n;
    if n0.len() != n {
        return Err(format!(
            "CRAM state has {} entries for an {n}x{n} matrix",
            n0.len()
        ));
    }
    if direction_scales.len() != directions.len() {
        return Err(format!(
            "CRAM has {} matrix directions and {} direction scales",
            directions.len(),
            direction_scales.len()
        ));
    }
    if adjoints.iter().any(|value| value.len() != n) || directions.iter().any(|value| value.n != n)
    {
        return Err("CRAM adjoint or matrix direction has the wrong dimension".into());
    }
    let mut y = n0.to_vec();
    let mut poles: Vec<(Csc, Lu, Vec<C64>)> = Vec::with_capacity(c.theta.len());
    for (theta, alpha) in c.theta.iter().zip(&c.alpha) {
        let matrix = a.scale_shift(C64::new(dt, 0.0), -*theta);
        let factor = lu(&matrix)?;
        let right_hand_side: Vec<C64> = y.iter().map(|value| C64::new(*value, 0.0)).collect();
        let z = factor.solve_refined(&matrix, &right_hand_side)?;
        for (value, solution) in y.iter_mut().zip(&z) {
            *value += 2.0 * (*alpha * solution).re;
        }
        poles.push((matrix, factor, z));
    }
    let mut ybar: Vec<Vec<f64>> = adjoints
        .iter()
        .map(|adjoint| adjoint.iter().map(|value| value * c.alpha0).collect())
        .collect();
    let mut gradients = vec![vec![0.0_f64; directions.len()]; adjoints.len()];
    // each direction's nonzero entries (row, column, value), gathered once per step: a
    // direction touches a few states, and walking every column per adjoint and pole
    // would cost as much as the forward tangents this sweep replaces
    let entries: Vec<Vec<(usize, usize, C64)>> = directions
        .iter()
        .zip(direction_scales)
        .map(|(direction, &scale)| {
            if scale == 0.0 {
                return Vec::new();
            }
            (0..n)
                .flat_map(|column| {
                    (direction.colptr[column]..direction.colptr[column + 1])
                        .map(move |entry| (direction.rowidx[entry], column, direction.vals[entry]))
                })
                .collect()
        })
        .collect();
    for ((matrix, factor, z), alpha) in poles.iter().zip(&c.alpha).rev() {
        for (adjoint, gradient) in ybar.iter_mut().zip(gradients.iter_mut()) {
            let rhs: Vec<C64> = adjoint.iter().map(|value| C64::new(*value, 0.0)).collect();
            let mut u = factor.solve_transpose_refined(matrix, &rhs)?;
            for value in &mut u {
                *value *= *alpha;
            }
            for ((slot, direction), &scale) in
                gradient.iter_mut().zip(&entries).zip(direction_scales)
            {
                if direction.is_empty() {
                    continue;
                }
                let mut sum = C64::new(0.0, 0.0);
                for &(row, column, value) in direction {
                    sum += value * u[row] * z[column];
                }
                *slot += -2.0 * dt * scale * sum.re;
            }
            for (value, derivative) in adjoint.iter_mut().zip(&u) {
                *value += 2.0 * derivative.re;
            }
        }
    }
    Ok(AdjointStep {
        adjoints: ybar,
        gradients,
    })
}

#[cfg(test)]
mod tests {
    use super::step_adjoint;
    use crate::cram::{step_with_tangents, Cram};
    use crate::cram_coeffs::{CRAM16_ALPHA, CRAM16_ALPHA0, CRAM16_THETA};
    use crate::sparse::Csc;
    use num_complex::Complex64 as C64;

    fn cram16() -> Cram {
        Cram {
            alpha0: CRAM16_ALPHA0,
            theta: CRAM16_THETA
                .iter()
                .map(|(real, imaginary)| C64::new(*real, *imaginary))
                .collect(),
            alpha: CRAM16_ALPHA
                .iter()
                .map(|(real, imaginary)| C64::new(*real, *imaginary))
                .collect(),
        }
    }

    /// Chain with decay and reaction-like couplings, 4 states.
    fn chain4() -> Csc {
        Csc::from_triplets(
            4,
            &[
                (0, 0, C64::new(-0.30, 0.0)),
                (1, 0, C64::new(0.20, 0.0)),
                (1, 1, C64::new(-0.15, 0.0)),
                (2, 1, C64::new(0.10, 0.0)),
                (2, 2, C64::new(-0.05, 0.0)),
                (3, 2, C64::new(0.05, 0.0)),
                (0, 3, C64::new(0.01, 0.0)),
            ],
        )
    }

    #[test]
    fn adjoint_gradient_matches_forward_tangent_over_two_steps() {
        let coefficients = cram16();
        let a = chain4();
        let directions = [
            Csc::from_triplets(
                4,
                &[(0, 0, C64::new(-1.0, 0.0)), (1, 0, C64::new(0.7, 0.0))],
            ),
            Csc::from_triplets(
                4,
                &[(1, 1, C64::new(-1.0, 0.0)), (2, 1, C64::new(1.0, 0.0))],
            ),
            Csc::from_triplets(
                4,
                &[(2, 2, C64::new(-1.0, 0.0)), (3, 2, C64::new(1.0, 0.0))],
            ),
        ];
        let weights = vec![vec![1.0, 0.0, 2.0, 0.5], vec![0.0, 1.0, 0.0, 0.0]];
        let n0 = [1.0, 0.5, 0.0, 0.25];
        let steps = [(0.8_f64, [1.5, 0.0, 1.0]), (1.3_f64, [0.5, 2.0, 0.0])];
        // Forward.
        let mut state = n0.to_vec();
        let mut tangents = vec![vec![0.0; 4]; 3];
        let mut starts = Vec::new();
        for (dt, scales) in &steps {
            starts.push(state.clone());
            let out = step_with_tangents(
                &a,
                &state,
                &tangents,
                &directions,
                scales,
                *dt,
                &coefficients,
            )
            .unwrap();
            state = out.state;
            tangents = out.tangents;
        }
        // Reverse.
        let mut adjoints = weights.clone();
        let mut totals = vec![vec![0.0; 3]; weights.len()];
        for (index, (dt, scales)) in steps.iter().enumerate().rev() {
            let out = step_adjoint(
                &a,
                &starts[index],
                &adjoints,
                &directions,
                scales,
                *dt,
                &coefficients,
            )
            .unwrap();
            adjoints = out.adjoints;
            for (total, gradient) in totals.iter_mut().zip(&out.gradients) {
                for (t, g) in total.iter_mut().zip(gradient) {
                    *t += g;
                }
            }
        }
        for (w, total) in weights.iter().zip(&totals) {
            for (p, tangent) in tangents.iter().enumerate() {
                let expected: f64 = w.iter().zip(tangent).map(|(a, b)| a * b).sum();
                let scale = expected.abs().max(1.0e-14);
                assert!(
                    (total[p] - expected).abs() / scale <= 1.0e-10,
                    "direction {p}: adjoint {} forward {expected}",
                    total[p]
                );
            }
        }
    }

    #[test]
    fn adjoint_skips_zero_scale_direction_and_checks_dimensions() {
        let coefficients = cram16();
        let a = chain4();
        let direction = Csc::from_triplets(4, &[(0, 0, C64::new(-1.0, 0.0))]);
        let out = step_adjoint(
            &a,
            &[1.0, 0.0, 0.0, 0.0],
            &[vec![1.0, 1.0, 1.0, 1.0]],
            std::slice::from_ref(&direction),
            &[0.0],
            1.0,
            &coefficients,
        )
        .unwrap();
        assert_eq!(out.gradients[0][0], 0.0);
        assert!(step_adjoint(
            &a,
            &[1.0, 0.0],
            &[vec![1.0; 4]],
            &[],
            &[],
            1.0,
            &coefficients
        )
        .is_err());
        assert!(
            step_adjoint(&a, &[1.0; 4], &[vec![1.0; 3]], &[], &[], 1.0, &coefficients).is_err()
        );
    }
}
