//! Property tests for the sparse LU and the CRAM step, through their public items only.
use crate::cram::{step, Cram};
use crate::cram_coeffs::{CRAM48_ALPHA, CRAM48_ALPHA0, CRAM48_THETA};
use crate::sparse::{lu, Csc};
use num_complex::Complex64 as C64;
use proptest::prelude::*;

fn cram48() -> Cram {
    Cram {
        alpha0: CRAM48_ALPHA0,
        theta: CRAM48_THETA.iter().map(|&(r, i)| C64::new(r, i)).collect(),
        alpha: CRAM48_ALPHA.iter().map(|&(r, i)| C64::new(r, i)).collect(),
    }
}

type System = (usize, Vec<(usize, usize, C64)>, Vec<C64>);

/// A strictly diagonally dominant (by rows and by columns) complex matrix with its right-hand side.
fn dominant_system() -> impl Strategy<Value = System> {
    (1usize..=6).prop_flat_map(|n| {
        (
            Just(n),
            proptest::collection::vec((-1.0f64..1.0, -1.0f64..1.0, any::<bool>()), n * n),
            proptest::collection::vec(0.0f64..std::f64::consts::TAU, n),
            proptest::collection::vec((-10.0f64..10.0, -10.0f64..10.0), n),
        )
            .prop_map(|(n, entries, phases, rhs)| {
                let mut dense = vec![C64::new(0.0, 0.0); n * n];
                for i in 0..n {
                    for j in 0..n {
                        let (re, im, present) = entries[i * n + j];
                        if i != j && present {
                            dense[i * n + j] = C64::new(re, im);
                        }
                    }
                }
                for i in 0..n {
                    let row: f64 = (0..n)
                        .filter(|&j| j != i)
                        .map(|j| dense[i * n + j].norm())
                        .sum();
                    let col: f64 = (0..n)
                        .filter(|&j| j != i)
                        .map(|j| dense[j * n + i].norm())
                        .sum();
                    dense[i * n + i] = C64::from_polar(1.0 + row + col, phases[i]);
                }
                let mut triplets = Vec::new();
                for i in 0..n {
                    for j in 0..n {
                        if dense[i * n + j] != C64::new(0.0, 0.0) {
                            triplets.push((i, j, dense[i * n + j]));
                        }
                    }
                }
                let b = rhs.into_iter().map(|(re, im)| C64::new(re, im)).collect();
                (n, triplets, b)
            })
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn refined_lu_solve_has_small_residual((n, triplets, b) in dominant_system()) {
        let a = Csc::from_triplets(n, &triplets);
        let factors = lu(&a).expect("a strictly diagonally dominant matrix is nonsingular");
        let x = factors.solve_refined(&a, &b).expect("refined solve of a well-conditioned system");
        prop_assert_eq!(x.len(), n);
        let mut residual = b.clone();
        for (j, &xj) in x.iter().enumerate() {
            for p in a.colptr[j]..a.colptr[j + 1] {
                residual[a.rowidx[p]] -= a.vals[p] * xj;
            }
        }
        let residual_norm = residual.iter().map(|v| v.norm_sqr()).sum::<f64>().sqrt();
        let b_norm = b.iter().map(|v| v.norm_sqr()).sum::<f64>().sqrt();
        prop_assert!(residual_norm <= 1e-9 * (1.0 + b_norm), "residual {residual_norm}, |b| {b_norm}");
    }

    #[test]
    fn decay_only_solve_conserves_atoms(
        half_life_exponents in proptest::collection::vec(-3.0f64..12.0, 1..=4),
        initial in proptest::collection::vec(0.1f64..1.0, 5),
        time_exponent in -3.0f64..12.0,
    ) {
        // A line of decaying states ending in one stable state: n = decaying states + 1.
        let n = half_life_exponents.len() + 1;
        let mut triplets = Vec::new();
        for (i, exponent) in half_life_exponents.iter().enumerate() {
            let lambda = std::f64::consts::LN_2 / 10f64.powf(*exponent);
            triplets.push((i, i, C64::new(-lambda, 0.0)));
            triplets.push((i + 1, i, C64::new(lambda, 0.0)));
        }
        let a = Csc::from_triplets(n, &triplets);
        let n0: Vec<f64> = initial[..n].to_vec();
        let total: f64 = n0.iter().sum();
        let dt = 10f64.powf(time_exponent);
        let (y, _) = step(&a, &n0, dt, &cram48()).expect("decay step");
        let after: f64 = y.iter().sum();
        prop_assert!((after - total).abs() <= 1e-9 * total, "atoms {total} -> {after}");
        for (i, v) in y.iter().enumerate() {
            prop_assert!(*v >= -1e-12 * total, "state {i} went negative: {v}");
        }
    }
}
