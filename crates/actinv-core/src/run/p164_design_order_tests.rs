//! Unit tests for design report ordering and the positive-semidefinite reduction.
use super::*;

fn entry(za: i32, reduction: Option<f64>) -> DesignReactionEntry {
    DesignReactionEntry {
        target_za: za,
        target_liso: 0,
        mts: vec![102],
        status: if reduction.is_some() {
            "emitted"
        } else {
            "ill_conditioned"
        },
        covered_parameters: 1,
        variance_reduction: reduction,
        share_of_total: None,
        posterior_variance: None,
    }
}

#[test]
fn p164_computed_reductions_outrank_uncomputed_blocks() {
    // ZA order puts the ill-conditioned Ca blocks first; they must not lead.
    let mut blocks = [
        entry(20_043, None),
        entry(20_044, None),
        entry(26_056, Some(0.0)),
        entry(26_054, Some(3.0e-9)),
        entry(25_055, Some(1.0e-6)),
    ];
    blocks.sort_by(compare_reaction_entries);
    let order: Vec<i32> = blocks.iter().map(|b| b.target_za).collect();
    assert_eq!(order, vec![25_055, 26_054, 26_056, 20_043, 20_044]);
    assert!(blocks[3..].iter().all(|b| b.status == "ill_conditioned"));
}

#[test]
fn p164_uncomputed_blocks_keep_their_relative_order() {
    let mut blocks = [entry(20_047, None), entry(20_043, None)];
    blocks.sort_by(compare_reaction_entries);
    assert_eq!(blocks[0].target_za, 20_047);
    assert_eq!(blocks[1].target_za, 20_043);
}

fn quad(matrix: &[f64], n: usize, v: &[f64]) -> f64 {
    let mut total = 0.0;
    for i in 0..n {
        for j in 0..n {
            total += v[i] * matrix[i * n + j] * v[j];
        }
    }
    total
}

#[test]
fn p164_pseudo_inverse_matches_cholesky_on_positive_definite_blocks() {
    let n = 3;
    let a = [4.0, 1.0, 0.5, 1.0, 3.0, 0.25, 0.5, 0.25, 0.1];
    let b = [0.7, -0.2, 1.0e-3];
    let x = cholesky_solve(&a, n, &b).expect("positive definite");
    let expected: f64 = b.iter().zip(&x).map(|(p, q)| p * q).sum();
    let got = psd_block_reduction(&a, n, &b).expect("consistent");
    assert!(
        (got - expected).abs() <= 1.0e-12 * expected.abs(),
        "{got:e} vs {expected:e}"
    );
}

#[test]
fn p164_singular_block_in_range_gives_the_blocks_own_variance() {
    // Rank-1 fully correlated pair: Cholesky refuses it, the pseudo-inverse
    // must give b' A+ b = s' A s when b = A s.
    let n = 2;
    let a = [1.0, 1.0, 1.0, 1.0];
    assert!(cholesky_solve(&a, n, &[1.0, 1.0]).is_none());
    let s = [0.3, 0.9];
    let b = [a[0] * s[0] + a[1] * s[1], a[2] * s[0] + a[3] * s[1]];
    let expected = quad(&a, n, &s);
    let got = psd_block_reduction(&a, n, &b).expect("b is in the range");
    assert!(
        (got - expected).abs() <= 1.0e-12 * expected,
        "{got:e} vs {expected:e}"
    );
    // A rank-2 block of three parameters (one null mode), scaled small.
    let a3 = [
        2.0e-4, 1.0e-4, 3.0e-4, 1.0e-4, 1.0e-4, 2.0e-4, 3.0e-4, 2.0e-4, 5.0e-4,
    ];
    let s3 = [1.5, -0.5, 2.0];
    let b3: Vec<f64> = (0..3)
        .map(|i| (0..3).map(|j| a3[i * 3 + j] * s3[j]).sum())
        .collect();
    let expected3 = quad(&a3, 3, &s3);
    let got3 = psd_block_reduction(&a3, 3, &b3).expect("b is in the range");
    assert!((got3 - expected3).abs() <= 1.0e-10 * expected3);
}

#[test]
fn p164_vector_outside_the_range_is_ill_conditioned() {
    let a = [1.0, 1.0, 1.0, 1.0];
    assert!(psd_block_reduction(&a, 2, &[1.0, -1.0]).is_none());
    // Not positive-semidefinite.
    assert!(psd_block_reduction(&[1.0, 2.0, 2.0, 1.0], 2, &[1.0, 1.0]).is_none());
    // A zero vector is a computed zero, not a failure — also on a zero block.
    assert_eq!(psd_block_reduction(&a, 2, &[0.0, 0.0]), Some(0.0));
    assert_eq!(psd_block_reduction(&[0.0; 4], 2, &[0.0, 0.0]), Some(0.0));
}
