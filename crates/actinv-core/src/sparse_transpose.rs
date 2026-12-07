//! Transposed solves with a sparse LU factorization, for the adjoint CRAM sweep. Kept apart
//! from `sparse.rs`, whose bytes the fusion-isotope receipt pins.
use crate::sparse::{cdiv, Csc, Lu};
use num_complex::Complex64 as C64;

impl Lu {
    /// Solve the transposed system M^T x = b (plain transpose, not conjugate) with
    /// this factorization of P M = L U, so M^T = U^T L^T P.
    pub fn solve_transpose(&self, b: &[C64]) -> Vec<C64> {
        let n = self.n;
        let mut w = vec![C64::new(0.0, 0.0); n];
        for j in 0..n {
            let mut sum = b[j];
            for p in self.up[j]..self.up[j + 1] - 1 {
                sum -= self.ux[p] * w[self.ui[p]];
            }
            w[j] = cdiv(sum, self.ux[self.up[j + 1] - 1]);
        }
        for j in (0..n).rev() {
            let mut sum = w[j];
            for p in self.lp[j] + 1..self.lp[j + 1] {
                sum -= self.lx[p] * w[self.li[p]];
            }
            w[j] = cdiv(sum, self.lx[self.lp[j]]);
        }
        (0..n).map(|i| w[self.pinv[i]]).collect()
    }

    /// `solve_transpose` followed by up to three rounds of iterative refinement
    /// against the original matrix `a` (residual b - A^T x).
    pub fn solve_transpose_refined(&self, a: &Csc, b: &[C64]) -> Result<Vec<C64>, String> {
        if a.n != self.n || b.len() != self.n {
            return Err("transposed solve matrix/right-hand-side dimension mismatch".into());
        }
        let finite = |v: &C64| v.re.is_finite() && v.im.is_finite();
        if !b.iter().all(finite) {
            return Err("transposed solve has a non-finite right-hand side".into());
        }
        let mut x = self.solve_transpose(b);
        if !x.iter().all(finite) {
            return Err("non-finite transposed linear solution".into());
        }
        for _ in 0..3 {
            let mut residual = b.to_vec();
            for (column, slot) in residual.iter_mut().enumerate() {
                for entry in a.colptr[column]..a.colptr[column + 1] {
                    *slot -= a.vals[entry] * x[a.rowidx[entry]];
                }
            }
            if !residual.iter().all(finite) {
                return Err("non-finite transposed linear residual".into());
            }
            let correction = self.solve_transpose(&residual);
            if !correction.iter().all(finite) {
                return Err("non-finite transposed refinement correction".into());
            }
            let x_max = x.iter().map(|v| v.norm()).fold(0.0_f64, f64::max);
            let delta_max = correction.iter().map(|v| v.norm()).fold(0.0_f64, f64::max);
            for (value, delta) in x.iter_mut().zip(correction) {
                *value += delta;
            }
            if delta_max <= 1.0e-15 * x_max {
                break;
            }
        }
        if !x.iter().all(finite) {
            return Err("non-finite refined transposed linear solution".into());
        }
        Ok(x)
    }
}

#[cfg(test)]
mod tests {
    use crate::sparse::{lu, Csc};
    use num_complex::Complex64 as C64;

    /// Deterministic small complex sparse matrix with a dominant diagonal.
    fn random_matrix(n: usize, seed: u64) -> Csc {
        let mut state = seed;
        let mut next = || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((state >> 11) as f64) / ((1u64 << 53) as f64) - 0.5
        };
        let mut triplets = Vec::new();
        for i in 0..n {
            for j in 0..n {
                let keep = next() > -0.1;
                if i == j {
                    triplets.push((i, j, C64::new(next() * 2.0, next() * 2.0)));
                } else if keep {
                    triplets.push((i, j, C64::new(next() * 4.0, next() * 4.0)));
                }
            }
        }
        Csc::from_triplets(n, &triplets)
    }

    fn transposed(a: &Csc) -> Csc {
        let mut triplets = Vec::new();
        for column in 0..a.n {
            for entry in a.colptr[column]..a.colptr[column + 1] {
                triplets.push((column, a.rowidx[entry], a.vals[entry]));
            }
        }
        Csc::from_triplets(a.n, &triplets)
    }

    #[test]
    fn transpose_solve_matches_explicit_transpose() {
        for (n, seed) in [(3, 1), (5, 2), (8, 3), (12, 4), (20, 5)] {
            let matrix = random_matrix(n, seed);
            let Ok(factor) = lu(&matrix) else { continue };
            let rhs: Vec<C64> = (0..n)
                .map(|i| C64::new(1.0 + i as f64 * 0.37, 0.5 - i as f64 * 0.11))
                .collect();
            let direct = factor.solve_transpose(&rhs);
            let refined = factor.solve_transpose_refined(&matrix, &rhs).unwrap();
            let reference = lu(&transposed(&matrix)).unwrap().solve(&rhs);
            let scale = reference.iter().map(|v| v.norm()).fold(0.0_f64, f64::max);
            for ((d, r), e) in direct.iter().zip(&refined).zip(&reference) {
                assert!((*d - *e).norm() <= 1.0e-9 * scale, "n={n} seed={seed}");
                assert!((*r - *e).norm() <= 1.0e-9 * scale, "n={n} seed={seed}");
            }
            let mut residual = rhs.clone();
            for (column, slot) in residual.iter_mut().enumerate() {
                for entry in matrix.colptr[column]..matrix.colptr[column + 1] {
                    *slot -= matrix.vals[entry] * refined[matrix.rowidx[entry]];
                }
            }
            let rmax = residual.iter().map(|v| v.norm()).fold(0.0_f64, f64::max);
            assert!(rmax <= 1.0e-10 * scale.max(1.0), "n={n} seed={seed}");
        }
    }

    #[test]
    fn transpose_solve_rejects_bad_input() {
        let matrix = random_matrix(4, 9);
        let factor = lu(&matrix).unwrap();
        assert!(factor
            .solve_transpose_refined(&matrix, &[C64::new(1.0, 0.0)])
            .is_err());
        assert!(factor
            .solve_transpose_refined(&matrix, &[C64::new(f64::NAN, 0.0); 4])
            .is_err());
    }
}
