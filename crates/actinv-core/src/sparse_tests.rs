//! Unit tests of the sparse LU solver kept beside `sparse.rs`, which stays byte-identical to the solver
//! source the fusion-isotope-001 receipt hashes.
use crate::sparse::{lu, refinement_stats, Csc};
use num_complex::Complex64 as C64;

/// Solve with refinement and return the solution plus the change in this thread's gate counters
/// (fast path, residual, range, growth, iterations).
fn solve_counted(matrix: &Csc, rhs: &[C64]) -> (Vec<C64>, [u64; 5]) {
    let factor = lu(matrix).unwrap();
    let before = refinement_stats();
    let x = factor.solve_refined(matrix, rhs).unwrap();
    let after = refinement_stats();
    let delta = std::array::from_fn(|k| after[k] - before[k]);
    (x, delta)
}

fn assert_close(actual: &[C64], expected: &[C64], tolerance: f64) {
    assert_eq!(actual.len(), expected.len());
    for (a, e) in actual.iter().zip(expected) {
        assert!(
            (*a - *e).norm() <= tolerance * e.norm().max(f64::MIN_POSITIVE),
            "{a} vs {e}"
        );
    }
}

fn mat_vec(triplets: &[(usize, usize, C64)], x: &[C64]) -> Vec<C64> {
    let mut b = vec![C64::new(0.0, 0.0); x.len()];
    for &(i, j, v) in triplets {
        b[i] += v * x[j];
    }
    b
}

#[test]
fn clean_complex_solve_takes_the_fast_path_without_refinement() {
    // All coefficient and solution components nonzero, so every residual term matters.
    let t = [
        (0, 0, C64::new(2.0, 1.0)),
        (1, 0, C64::new(1.0, 2.0)),
        (0, 1, C64::new(1.0, -1.0)),
        (1, 1, C64::new(3.0, -1.0)),
    ];
    let matrix = Csc::from_triplets(2, &t);
    let expected = [C64::new(1.0, 2.0), C64::new(-1.0, 1.0)];
    let rhs = mat_vec(&t, &expected);
    let (x, delta) = solve_counted(&matrix, &rhs);
    assert_close(&x, &expected, 1.0e-12);
    assert_eq!(delta, [1, 0, 0, 0, 0]);
}

#[test]
fn large_magnitude_system_still_passes_the_componentwise_gate() {
    // Entries near 1e10: the backward-error threshold scales with the row magnitude.
    let s = 1.0e10;
    let t = [
        (0, 0, C64::new(3.0 * s, s)),
        (1, 0, C64::new(s, -2.0 * s)),
        (0, 1, C64::new(s, s)),
        (1, 1, C64::new(7.0 * s, -s)),
    ];
    let matrix = Csc::from_triplets(2, &t);
    let expected = [C64::new(1.0, 2.0), C64::new(-1.0, 1.0)];
    let rhs = mat_vec(&t, &expected);
    let (x, delta) = solve_counted(&matrix, &rhs);
    assert_close(&x, &expected, 1.0e-12);
    assert_eq!(delta, [1, 0, 0, 0, 0]);
}

#[test]
fn tiny_right_hand_side_row_is_judged_against_the_matrix_row_magnitude() {
    // Row 0 is x0 + x1 = 1e-20 with x = (-0.5, 0.5): the residual 1e-20 is tiny against the
    // row's |A||x| = 1 although it is large against |b_0|, so the fast path holds.
    let t = [
        (0, 0, C64::new(1.0, 0.0)),
        (1, 0, C64::new(1.0, 0.0)),
        (0, 1, C64::new(1.0, 0.0)),
        (1, 1, C64::new(3.0, 0.0)),
    ];
    let matrix = Csc::from_triplets(2, &t);
    let rhs = [C64::new(1.0e-20, 0.0), C64::new(1.0, 0.0)];
    let (x, delta) = solve_counted(&matrix, &rhs);
    assert_close(&x, &[C64::new(-0.5, 0.0), C64::new(0.5, 0.0)], 1.0e-12);
    assert_eq!(delta, [1, 0, 0, 0, 0]);
}

#[test]
fn solution_growth_below_the_limit_keeps_the_fast_path() {
    // x = 5e8 against b = 1e3: growth 5e5 < 1e6, but x > 1e6 + |b|.
    let t = [(0, 0, C64::new(2.0e-6, 0.0)), (1, 1, C64::new(2.0e-6, 0.0))];
    let matrix = Csc::from_triplets(2, &t);
    let rhs = [C64::new(1.0e3, 0.0); 2];
    let (x, delta) = solve_counted(&matrix, &rhs);
    assert_close(&x, &[C64::new(5.0e8, 0.0); 2], 1.0e-12);
    assert_eq!(delta, [1, 0, 0, 0, 0]);
}

#[test]
fn solution_growth_above_the_limit_is_counted_as_growth_refinement() {
    // x = 1e7 against b = 1: growth 1e7 > 1e6 only. 1/1e-7 is inexact, so the correction is
    // nonzero but below half an ulp of x: nothing changes and refinement stops after one pass.
    let matrix = Csc::from_triplets(1, &[(0, 0, C64::new(1.0e-7, 0.0))]);
    let (x, delta) = solve_counted(&matrix, &[C64::new(1.0, 0.0)]);
    assert_close(&x, &[C64::new(1.0e7, 0.0)], 1.0e-12);
    assert_eq!(delta, [0, 0, 0, 1, 1]);
    let diag = Csc::from_triplets(
        2,
        &[(0, 0, C64::new(1.0e-7, 0.0)), (1, 1, C64::new(1.0e-7, 0.0))],
    );
    let (x, delta) = solve_counted(&diag, &[C64::new(1.0, 0.0); 2]);
    assert_close(&x, &[C64::new(1.0e7, 0.0); 2], 1.0e-12);
    assert_eq!(delta, [0, 0, 0, 1, 1]);
}

#[test]
fn mixed_scale_solution_is_counted_as_range_refinement() {
    // x = (1, 1e-13): a populated component 1e13 below the largest.
    let matrix = Csc::from_triplets(2, &[(0, 0, C64::new(1.0, 0.0)), (1, 1, C64::new(1.0, 0.0))]);
    let rhs = [C64::new(1.0, 0.0), C64::new(1.0e-13, 0.0)];
    let (x, delta) = solve_counted(&matrix, &rhs);
    assert_close(&x, &rhs, 1.0e-12);
    assert_eq!(delta, [0, 0, 1, 0, 1]);
}

#[test]
fn component_at_the_smallest_normal_is_not_populated() {
    let matrix = Csc::from_triplets(2, &[(0, 0, C64::new(1.0, 0.0)), (1, 1, C64::new(1.0, 0.0))]);
    let rhs = [C64::new(1.0, 0.0), C64::new(f64::MIN_POSITIVE, 0.0)];
    let (x, delta) = solve_counted(&matrix, &rhs);
    assert_close(&x, &rhs, 1.0e-12);
    assert_eq!(delta, [1, 0, 0, 0, 0]);
}

#[test]
fn pivot_mixed_system_is_refined_with_compensated_residual() {
    // The pivoted solve leaves a spurious x0 on a true zero; the compensated residual removes
    // it in one correction, and a second pass confirms convergence.
    let matrix = Csc::from_triplets(
        2,
        &[
            (0, 0, C64::new(-90.0, -20.0)),
            (1, 0, C64::new(100.0, 0.0)),
            (1, 1, C64::new(10.0, -20.0)),
        ],
    );
    let rhs = [C64::new(0.0, 0.0), C64::new(1.0e24, 0.0)];
    let (x, delta) = solve_counted(&matrix, &rhs);
    assert!(x[0].norm() <= 1.0e-6);
    let expected = crate::sparse::cdiv(rhs[1], C64::new(10.0, -20.0));
    assert!((x[1] - expected).norm() / expected.norm() <= 1.0e-12);
    assert_eq!(delta, [0, 1, 0, 0, 2]);
}

#[test]
fn non_finite_right_hand_side_is_named_in_the_error() {
    let matrix = Csc::from_triplets(2, &[(0, 0, C64::new(1.0, 0.0)), (1, 1, C64::new(1.0, 0.0))]);
    let factor = lu(&matrix).unwrap();
    let error = factor
        .solve_refined(&matrix, &[C64::new(f64::NAN, 0.0), C64::new(1.0, 0.0)])
        .unwrap_err();
    assert!(error.contains("non-finite right-hand side"), "{error}");
    let error = factor
        .solve_refined(&matrix, &[C64::new(1.0, f64::INFINITY), C64::new(1.0, 0.0)])
        .unwrap_err();
    assert!(error.contains("non-finite right-hand side"), "{error}");
}

#[test]
fn refinement_counters_count_fast_path_solves() {
    let before = refinement_stats();
    let matrix = Csc::from_triplets(1, &[(0, 0, C64::new(2.0, 0.0))]);
    let factor = lu(&matrix).unwrap();
    factor
        .solve_refined(&matrix, &[C64::new(4.0, 0.0)])
        .unwrap();
    let after = refinement_stats();
    assert_eq!(after[0], before[0] + 1);
    assert_eq!(&after[1..], &before[1..]);
}

#[test]
fn pivot_search_accepts_entries_below_one_and_rejects_singular_columns() {
    // Entries below 1: the running maximum must start below any magnitude, even zero.
    let small = Csc::from_triplets(
        2,
        &[
            (0, 0, C64::new(0.5, 0.0)),
            (1, 0, C64::new(0.25, 0.0)),
            (0, 1, C64::new(0.25, 0.0)),
            (1, 1, C64::new(0.5, 0.0)),
        ],
    );
    let factor = lu(&small).unwrap();
    assert_eq!(factor.pinv, vec![0, 1]);
    // [[1, 2], [2, 4]]: column 1 eliminates to an exact zero pivot.
    let singular = Csc::from_triplets(
        2,
        &[
            (0, 0, C64::new(1.0, 0.0)),
            (1, 0, C64::new(2.0, 0.0)),
            (0, 1, C64::new(2.0, 0.0)),
            (1, 1, C64::new(4.0, 0.0)),
        ],
    );
    let error = lu(&singular).err().unwrap();
    assert_eq!(error, "singular at column 1");
    // Column 1 only touches row 0, already pivoted by column 0: no pivot candidate remains.
    let structural =
        Csc::from_triplets(2, &[(0, 0, C64::new(1.0, 0.0)), (0, 1, C64::new(1.0, 0.0))]);
    let error = lu(&structural).err().unwrap();
    assert_eq!(error, "singular at column 1");
}

#[test]
fn tied_pivot_candidates_prefer_the_diagonal() {
    // Column 0 is (1, 1): a tie, so the diagonal row 0 is the pivot and the order is kept.
    let t = [
        (0, 0, C64::new(1.0, 0.0)),
        (1, 0, C64::new(1.0, 0.0)),
        (0, 1, C64::new(2.0, 0.0)),
        (1, 1, C64::new(3.0, 0.0)),
    ];
    let matrix = Csc::from_triplets(2, &t);
    let factor = lu(&matrix).unwrap();
    assert_eq!(factor.pinv, vec![0, 1]);
    let x = factor.solve(&[C64::new(3.0, 0.0), C64::new(4.0, 0.0)]);
    assert_close(&x, &[C64::new(1.0, 0.0), C64::new(1.0, 0.0)], 1.0e-14);
}

#[test]
fn factor_nonzero_counts_include_unit_diagonals() {
    // Full 2x2: L holds two unit diagonals plus one multiplier, U holds three entries.
    let matrix = Csc::from_triplets(
        2,
        &[
            (0, 0, C64::new(2.0, 0.0)),
            (1, 0, C64::new(1.0, 0.0)),
            (0, 1, C64::new(1.0, 0.0)),
            (1, 1, C64::new(3.0, 0.0)),
        ],
    );
    assert_eq!(lu(&matrix).unwrap().nnz(), (3, 3));
    let diagonal = Csc::from_triplets(2, &[(0, 0, C64::new(2.0, 0.0)), (1, 1, C64::new(3.0, 0.0))]);
    assert_eq!(lu(&diagonal).unwrap().nnz(), (2, 2));
}
