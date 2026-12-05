//! Unit tests of the pathway analysis.

use super::*;
use actinv_data::decay::Mode;

fn assert_close(actual: f64, expected: f64, relative: f64, what: &str) {
    let scale = expected.abs().max(f64::MIN_POSITIVE);
    assert!(
        (actual - expected).abs() <= relative * scale,
        "{what}: {actual} vs {expected}"
    );
}

/// Full-system reference: `exp(M t) x0` through the same dense exponential, but on the whole matrix.
fn full_solution(m: &[f64], n: usize, t: f64, x0: &[f64]) -> Vec<f64> {
    let scaled: Vec<f64> = m.iter().map(|x| x * t).collect();
    let e = expm(&scaled, n).unwrap();
    (0..n)
        .map(|i| (0..n).map(|j| e[i * n + j] * x0[j]).sum())
        .collect()
}

fn single_step(
    duration_s: f64,
    edges: Vec<(usize, usize, f64)>,
    feeds: Vec<(usize, usize, f64)>,
) -> StepGraph {
    StepGraph {
        duration_s,
        edges,
        feeds,
    }
}

fn input(
    names: &[&str],
    reservoirs: &[&str],
    steps: Vec<StepGraph>,
    initial: Vec<(usize, f64)>,
    totals: &[(&str, f64)],
) -> PathwayInput {
    let mut labels = HashMap::new();
    // every off-diagonal edge is a beta decay unless a test says otherwise
    for step in &steps {
        for &(to, from, v) in &step.edges {
            if to != from && v > 0.0 {
                labels.insert((to, from), "b-".to_owned());
            }
        }
        for &(to, reservoir, _) in &step.feeds {
            labels.insert((to, names.len() + reservoir), "(n,g)".to_owned());
        }
    }
    PathwayInput {
        node_names: names.iter().map(|n| (*n).to_owned()).collect(),
        reservoirs: reservoirs.iter().map(|n| (*n).to_owned()).collect(),
        steps,
        initial,
        labels,
        final_atoms: totals.iter().map(|(n, v)| ((*n).to_owned(), *v)).collect(),
        activity: totals.iter().map(|(n, v)| ((*n).to_owned(), *v)).collect(),
        heat: HashMap::new(),
    }
}

fn options_for(target: &str) -> PathwayOptions {
    PathwayOptions {
        targets: vec![target.to_owned()],
        path_floor: 1e-9,
        loop_floor: 1e-9,
        ..PathwayOptions::default()
    }
}

#[test]
fn expm_matches_the_analytic_two_by_two_exponentials() {
    // lower-triangular M = [[-a, 0], [a, -b]]: exp(Mt) = [[e^-at, 0], [a (e^-at - e^-bt) / (b - a), e^-bt]]
    let (a, b, t) = (0.7, 2.3, 1.9);
    let e = expm(&[-a * t, 0.0, a * t, -b * t], 2).unwrap();
    assert_close(e[0], (-a * t).exp(), 1e-14, "e00");
    assert!(e[1].abs() < 1e-15, "upper triangle stays empty");
    let lower = a * ((-a * t).exp() - (-b * t).exp()) / (b - a);
    assert_close(e[2], lower, 1e-13, "e10");
    assert_close(e[3], (-b * t).exp(), 1e-14, "e11");
    // rotation generator [[0, -w], [w, 0]]: exp = [[cos w, -sin w], [sin w, cos w]]
    let w = 25.0;
    let r = expm(&[0.0, -w, w, 0.0], 2).unwrap();
    assert_close(r[0], w.cos(), 1e-12, "cos");
    assert_close(r[1], -w.sin(), 1e-12, "-sin");
    assert_close(r[2], w.sin(), 1e-12, "sin");
    assert_close(r[3], w.cos(), 1e-12, "cos");
    // the identity for the zero matrix, and a loud failure for non-finite input
    assert_eq!(expm(&[0.0; 4], 2).unwrap(), vec![1.0, 0.0, 0.0, 1.0]);
    assert!(expm(&[f64::NAN, 0.0, 0.0, 0.0], 2).is_err());
}

#[test]
fn expm_of_a_large_norm_matrix_uses_scaling_and_squaring() {
    let e = expm(&[-1.0e6, 0.0, 0.0, -2.0], 2).unwrap();
    assert!(e[0].abs() < 1e-300, "fast mode underflows");
    assert_close(e[3], (-2.0f64).exp(), 1e-13, "slow mode");
}

/// The dense exponential as it was before the triangular refresh: Pade 13 scaling and squaring only.
fn expm_plain(a: &[f64], n: usize) -> Vec<f64> {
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
    let mut r = solve(denominator, numerator, n).unwrap();
    for _ in 0..squarings {
        r = matmul(&r, &r, n);
    }
    r
}

/// Entry `(i, j)` of `exp(t M)` for the chain `M` with `M[k][k] = -rates[k]` and `M[k+1][k] = rates[k]`, by the
/// Bateman sum over distinct rates.
fn bateman_entry(rates: &[f64], t: f64, i: usize, j: usize) -> f64 {
    if i < j {
        return 0.0;
    }
    let feed: f64 = rates[j..i].iter().product();
    let mut sum = 0.0;
    for k in j..=i {
        let mut denominator = 1.0;
        for (l, rate) in rates.iter().enumerate().take(i + 1).skip(j) {
            if l != k {
                denominator *= rate - rates[k];
            }
        }
        sum += (-rates[k] * t).exp() / denominator;
    }
    feed * sum
}

#[test]
fn expm_of_a_stiff_lower_bidiagonal_chain_matches_the_bateman_solution() {
    // rates span 1e3 .. 1e-9 /s over 1e8 s: the matrix 1-norm is 1e11 (about 34 squarings)
    let rates: [f64; 4] = [1.0e3, 3.0e-8, 1.0e-8, 1.0e-9];
    let t: f64 = 1.0e8;
    let n = rates.len();
    let mut lower = vec![0.0; n * n];
    for (k, rate) in rates.iter().enumerate() {
        lower[k * n + k] = -(rate * t);
        if k + 1 < n {
            lower[(k + 1) * n + k] = rate * t;
        }
    }
    let mut upper = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..n {
            upper[j * n + i] = lower[i * n + j];
        }
    }
    let e_lower = expm(&lower, n).unwrap();
    let e_upper = expm(&upper, n).unwrap();
    let mut checked = 0;
    for i in 0..n {
        for j in 0..n {
            let expected = bateman_entry(&rates, t, i, j);
            let what = format!("lower ({i},{j})");
            if expected > 1e-300 {
                assert_close(e_lower[i * n + j], expected, 1e-12, &what);
                assert_close(
                    e_upper[j * n + i],
                    expected,
                    1e-12,
                    &format!("upper ({j},{i})"),
                );
                checked += 1;
            } else {
                assert!(e_lower[i * n + j].abs() < 1e-300, "{what} should vanish");
                assert!(
                    e_upper[j * n + i].abs() < 1e-300,
                    "{what} (upper) should vanish"
                );
            }
        }
    }
    // everything on and below the diagonal survives except the fast mode itself
    assert_eq!(checked, 9);
}

#[test]
fn expm_of_a_non_triangular_matrix_is_unchanged_by_the_triangular_refresh() {
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f64 / (1u64 << 53) as f64 - 0.5
    };
    let mut cases: Vec<(Vec<f64>, usize)> = vec![
        (vec![0.0, -25.0, 25.0, 0.0], 2),
        (vec![-1.0e6, 1.0, 1.0, -2.0], 2),
        (vec![-3.0, 0.5, 0.0, 2.0, -4.0, 0.0, 0.0, 1.0e-3, -0.1], 3),
    ];
    for (n, magnitude) in [(3usize, 1.0), (4, 40.0), (5, 3.0e3), (6, 0.2)] {
        // Rate-matrix shaped: a negative, dominant diagonal keeps every eigenvalue in the
        // left half-plane (Gershgorin), so the exponential stays finite as in real chains.
        let mut a: Vec<f64> = (0..n * n).map(|_| magnitude * next()).collect();
        for i in 0..n {
            a[i * n + i] = -(magnitude * n as f64) - a[i * n + i].abs();
        }
        cases.push((a, n));
    }
    for (a, n) in &cases {
        let new = expm(a, *n).unwrap();
        let old = expm_plain(a, *n);
        let new_bits: Vec<u64> = new.iter().map(|x| x.to_bits()).collect();
        let old_bits: Vec<u64> = old.iter().map(|x| x.to_bits()).collect();
        assert_eq!(new_bits, old_bits, "{n}x{n} case");
    }
}

#[test]
fn triangular_refresh_handles_equal_and_close_diagonal_entries() {
    // equal diagonal: exp([[a, 0], [c, a]]) = e^a [[1, 0], [c, 1]]
    let (a, c): (f64, f64) = (-2.5, 4.0);
    let e = expm(&[a, 0.0, c, a], 2).unwrap();
    assert_close(e[2], c * a.exp(), 1e-14, "equal diagonal");
    // nearly equal diagonal still agrees with the confluent limit
    let e = expm(&[a, 0.0, c, a * (1.0 + 1e-12)], 2).unwrap();
    assert_close(e[2], c * a.exp(), 1e-10, "close diagonal");
    // block formula and the divided difference agree where they meet
    let (a11, a22, off): (f64, f64, f64) = (-1.2, -0.2, 3.0);
    let direct = off * (f64::exp(a22) - f64::exp(a11)) / (a22 - a11);
    assert_close(
        block_off_diagonal(a11, a22, off),
        direct,
        1e-14,
        "half gap 0.5",
    );
    let (a11, a22): (f64, f64) = (-2.0, 0.0);
    let direct = off * (f64::exp(a22) - f64::exp(a11)) / (a22 - a11);
    assert_close(
        block_off_diagonal(a11, a22, off),
        direct,
        1e-14,
        "half gap 1",
    );
}

#[test]
fn linear_chain_single_path_equals_the_full_solution() {
    let (la, lb, n0, t): (f64, f64, f64, f64) = (1.0e-3, 3.0e-4, 1.0e20, 5000.0);
    // Bateman, distinct rates: N_C = N0 (1 - (lb e^-la t - la e^-lb t) / (lb - la))
    let total = n0 * (1.0 - (lb * (-la * t).exp() - la * (-lb * t).exp()) / (lb - la));
    let graph = input(
        &["Mn54", "Fe54", "Co54"],
        &[],
        vec![single_step(
            t,
            vec![(0, 0, -la), (1, 1, -lb), (1, 0, la), (2, 1, lb)],
            vec![],
        )],
        vec![(0, n0)],
        &[("Co54", total)],
    );
    let report = analyse(&graph, &options_for("Co54")).unwrap();
    assert_eq!(report.targets.len(), 1);
    let target = &report.targets[0];
    assert_eq!(target.paths.len(), 1);
    assert_eq!(target.paths[0].nuclides, ["Mn54", "Fe54", "Co54"]);
    assert_eq!(target.paths[0].edges, ["b-", "b-"]);
    assert!(!target.paths[0].is_loop);
    assert_close(target.paths[0].atoms_per_g, total, 1e-11, "path atoms");
    assert!(target.residual_fraction.abs() < 1e-11, "{target:?}");
    assert_close(target.explained_fraction, 1.0, 1e-11, "explained");
    assert_eq!(target.generic.len(), 1);
    assert_eq!(target.generic[0].edge_types, "b- b-");
}

#[test]
fn branching_paths_sum_to_the_total_and_group_into_generic_paths() {
    // A -> B (30%), A -> C (70%), B -> D, C -> D
    let (la, lb, lc, t, n0) = (2.0e-3, 1.0e-3, 4.0e-4, 3000.0, 1.0e18);
    let edges = vec![
        (0, 0, -la),
        (1, 0, 0.3 * la),
        (2, 0, 0.7 * la),
        (1, 1, -lb),
        (3, 1, lb),
        (2, 2, -lc),
        (3, 2, lc),
    ];
    let mut m = vec![0.0; 16];
    for &(to, from, v) in &edges {
        m[to * 4 + from] += v;
    }
    let total = full_solution(&m, 4, t, &[n0, 0.0, 0.0, 0.0])[3];
    let graph = input(
        &["Cr54", "Mn54", "Fe54", "Co54"],
        &[],
        vec![single_step(t, edges, vec![])],
        vec![(0, n0)],
        &[("Co54", total)],
    );
    let report = analyse(&graph, &options_for("Co54")).unwrap();
    let target = &report.targets[0];
    assert_eq!(target.paths.len(), 2);
    let sum: f64 = target.paths.iter().map(|p| p.atoms_per_g).sum();
    assert_close(sum, total, 1e-10, "sum of the two paths");
    assert!(target.residual_fraction.abs() < 1e-10);
    // ranked by contribution, and both routes share one edge-type sequence
    assert!(target.paths[0].atoms_per_g >= target.paths[1].atoms_per_g);
    assert_eq!(target.generic.len(), 1);
    assert_eq!(target.generic[0].n_paths, 2);
    assert_close(target.generic[0].atoms_per_g, total, 1e-10, "generic");
}

#[test]
fn equal_rate_chain_has_no_bateman_singularity() {
    let (l, t, n0): (f64, f64, f64) = (2.0e-3, 3000.0, 1.0e15);
    let x = l * t;
    // equal rates: N_C = N0 (1 - e^-x (1 + x))
    let total = n0 * (1.0 - (-x).exp() * (1.0 + x));
    let graph = input(
        &["Mn54", "Fe54", "Co54"],
        &[],
        vec![single_step(
            t,
            vec![(0, 0, -l), (1, 1, -l), (1, 0, l), (2, 1, l)],
            vec![],
        )],
        vec![(0, n0)],
        &[("Co54", total)],
    );
    let report = analyse(&graph, &options_for("Co54")).unwrap();
    let path = &report.targets[0].paths[0];
    assert!(path.atoms_per_g.is_finite());
    assert_close(path.atoms_per_g, total, 1e-11, "equal-rate path");
    assert!(report.targets[0].residual_fraction.abs() < 1e-11);
}

#[test]
fn loops_are_reported_against_their_loop_erased_path() {
    // A -> B at a; B -> A at m, B -> C at n; C stable. Target B.
    let (a, m_rate, n_rate, t, n0) = (1.0e-3, 1.0e-4, 5.0e-4, 2000.0, 1.0e12);
    let edges = vec![
        (0, 0, -a),
        (1, 0, a),
        (1, 1, -(m_rate + n_rate)),
        (0, 1, m_rate),
        (2, 1, n_rate),
    ];
    let mut full = vec![0.0; 9];
    for &(to, from, v) in &edges {
        full[to * 3 + from] += v;
    }
    let total = full_solution(&full, 3, t, &[n0, 0.0, 0.0])[1];
    let graph = input(
        &["Mn54", "Fe54", "Co54"],
        &[],
        vec![single_step(t, edges, vec![])],
        vec![(0, n0)],
        &[("Fe54", total)],
    );
    let report = analyse(&graph, &options_for("Fe54")).unwrap();
    let target = &report.targets[0];
    let simple = target.paths.iter().find(|p| !p.is_loop).unwrap();
    assert_eq!(simple.nuclides, ["Mn54", "Fe54"]);
    let looped: Vec<_> = target.paths.iter().filter(|p| p.is_loop).collect();
    assert!(!looped.is_empty());
    for walk in &looped {
        let gain = walk.loop_gain.unwrap();
        assert!(gain > 0.0 && gain < 1.0, "{gain}");
        assert_eq!(walk.base_path.as_deref().unwrap(), ["Mn54", "Fe54"]);
        assert!(walk.nuclides.len() > 2);
    }
    assert!(target.loop_atoms_per_g > 0.0);
    // with every loop walk retained the decomposition closes
    assert!(target.residual_fraction.abs() < 1e-4, "{target:?}");
    assert!(target.residual_atoms_per_g >= -1e-9 * total);

    // a high loop floor keeps only the loop-free path and the closure shows what was left out
    let mut strict = options_for("Fe54");
    strict.loop_floor = 0.9;
    let report = analyse(&graph, &strict).unwrap();
    let target = &report.targets[0];
    assert!(target.paths.iter().all(|p| !p.is_loop));
    assert!(target.residual_fraction > 1e-4, "{target:?}");
}

#[test]
fn reservoir_source_with_two_steps_matches_the_full_solution() {
    // reservoir supplies A at r during step 1 only; A -> B; target B, read after the cooling step
    let (r, l, t1, t2): (f64, f64, f64, f64) = (5.0e9, 2.0e-4, 4000.0, 6000.0);
    let step1 = single_step(t1, vec![(0, 0, -l), (1, 0, l)], vec![(0, 0, r)]);
    let step2 = single_step(t2, vec![(0, 0, -l), (1, 0, l)], vec![]);
    // Closed form, not `full_solution`: the reservoir column gives the full matrix a norm of
    // r*t1 = 2e13, where plain scaling and squaring overscales and loses about 1e-4.
    let a1 = r / l * (1.0 - (-l * t1).exp());
    let after1 = [a1, r * t1 - a1, 1.0];
    let after2 = [
        a1 * (-l * t2).exp(),
        after1[1] + a1 * (1.0 - (-l * t2).exp()),
        1.0,
    ];
    let graph = input(
        &["Mn54", "Fe54"],
        &["Cr54"],
        vec![step1, step2],
        vec![],
        &[("Fe54", after2[1])],
    );
    let mut options = options_for("Fe54");
    options.by_step = true;
    let report = analyse(&graph, &options).unwrap();
    assert_eq!(report.sources, ["Cr54"]);
    let target = &report.targets[0];
    assert_eq!(target.paths.len(), 1);
    let path = &target.paths[0];
    assert_eq!(path.nuclides, ["Cr54", "Mn54", "Fe54"]);
    assert_eq!(path.edges, ["(n,g)", "b-"]);
    assert_close(path.atoms_per_g, after2[1], 1e-10, "final");
    let by_step = path.atoms_per_g_by_step.as_ref().unwrap();
    assert_eq!(by_step.len(), 2);
    assert_close(by_step[0], after1[1], 1e-10, "after the first step");
    assert!(target.residual_fraction.abs() < 1e-10);
}

#[test]
fn automatic_targets_follow_the_ranking_and_sources_can_be_filtered() {
    let (l, t, n0) = (1.0e-3, 1000.0, 1.0e10);
    let graph = input(
        &["Mn54", "Fe54", "Co54"],
        &[],
        vec![single_step(
            t,
            vec![(0, 0, -l), (1, 1, -l), (1, 0, l), (2, 1, l)],
            vec![],
        )],
        vec![(0, n0), (1, 1.0e10)],
        &[("Fe54", 3.0e9), ("Co54", 1.0e8)],
    );
    let mut options = PathwayOptions {
        top_targets: 1,
        path_floor: 1e-9,
        ..PathwayOptions::default()
    };
    let report = analyse(&graph, &options).unwrap();
    assert_eq!(report.targets.len(), 1);
    assert_eq!(report.targets[0].target, "Fe54");
    assert_eq!(report.sources, ["Mn54", "Fe54"]);
    // restrict to the Fe54 source: the Mn54 -> Fe54 route disappears
    options.sources = vec!["Fe54".into(), "Mn99".into()];
    let report = analyse(&graph, &options).unwrap();
    assert_eq!(report.sources, ["Fe54"]);
    assert!(report.notes.iter().any(|n| n.contains("Mn99")));
    assert!(report.targets[0].paths.iter().all(|p| p.source == "Fe54"));
    // a target that is not tracked is named, with an empty accounting
    let report = analyse(&graph, &options_for("Ni60")).unwrap();
    assert!(report.notes.iter().any(|n| n.contains("Ni60")));
    assert!(report.targets[0].paths.is_empty());
}

#[test]
fn max_paths_caps_the_report_and_the_closure_keeps_the_difference() {
    let (la, t, n0) = (1.0e-3, 4000.0, 1.0e14);
    // A feeds B1..B4 equally, each decaying to D
    let mut edges = vec![(0, 0, -la)];
    for b in 1..=4 {
        edges.push((b, 0, la / 4.0));
        edges.push((b, b, -1.0e-3));
        edges.push((5, b, 1.0e-3));
    }
    let mut m = vec![0.0; 36];
    for &(to, from, v) in &edges {
        m[to * 6 + from] += v;
    }
    let mut x0 = vec![0.0; 6];
    x0[0] = n0;
    let total = full_solution(&m, 6, t, &x0)[5];
    let graph = input(
        &["Mn54", "Fe54", "Co54", "Ni54", "Cu54", "Zn54"],
        &[],
        vec![single_step(t, edges, vec![])],
        vec![(0, n0)],
        &[("Zn54", total)],
    );
    let mut options = options_for("Zn54");
    options.max_paths = 3;
    let report = analyse(&graph, &options).unwrap();
    let target = &report.targets[0];
    assert_eq!(target.paths.len(), 3);
    assert_eq!(target.paths_dropped_by_cap, 1);
    assert_close(target.explained_fraction, 0.75, 1e-9, "three of four");
    assert_close(target.residual_fraction, 0.25, 1e-9, "residual");
}

#[test]
fn step_graph_drops_the_unit_state_entries() {
    let trip = vec![
        (0, 0, C64::new(-1.0, 0.0)),
        (1, 0, C64::new(0.5, 0.0)),
        (1, 2, C64::new(9.0, 0.0)), // reservoir supply through the unit state at position 2
    ];
    let step = StepGraph::from_matrix(10.0, &trip, 2, vec![(1, 0, 9.0)]);
    assert_eq!(step.edges, vec![(0, 0, -1.0), (1, 0, 0.5)]);
    assert_eq!(step.feeds, vec![(1, 0, 9.0)]);
}

#[test]
fn fission_parent_filter_drops_only_pure_fission_edges_of_other_parents() {
    use actinv_data::fission::{FissionYields, YieldKind, YieldTable, YieldValue};
    let keys = vec![(92_235, 0), (92_238, 0), (53_135, 0), (54_135, 0)];
    let chain = Chain {
        index: keys.iter().enumerate().map(|(i, &k)| (k, i)).collect(),
        keys,
        lambda: vec![0.0; 4],
        decay: Vec::new(),
        leak: 4,
        unit: 5,
        n: 6,
        ledger: chain::ChainLedger::default(),
    };
    let fission_row = |target| Row {
        target,
        mt: 18,
        zap: 0,
        lfs: 0,
        lmf: 3,
    };
    let rows = [fission_row(0), fission_row(1)];
    let lib_targets = [(92_235, 0), (92_238, 0)];
    let evaluation = |parent| FissionYields {
        parent,
        awr: 0.0,
        independent: vec![YieldTable {
            energy_ev: 0.0253,
            products: [(53_135, 0), (54_135, 0)]
                .into_iter()
                .map(|key| {
                    (
                        key,
                        YieldValue {
                            value: 0.5,
                            uncertainty: 0.0,
                        },
                    )
                })
                .collect(),
            sum: 1.0,
        }],
        cumulative: Vec::new(),
    };
    let yields: HashMap<_, _> = [(92_235, 0), (92_238, 0)]
        .into_iter()
        .map(|parent| (parent, evaluation(parent)))
        .collect();
    let allowed = BTreeSet::from([(92_235, 0)]);
    // Xe135 also arises from U238 by a non-fission label: that pair keeps its edge
    let mut other = GlobalLabels::new();
    other.entry((3, 1)).or_default().insert("(n,x)".to_owned());
    let dropped = excluded_fission_edges(
        &rows,
        &lib_targets,
        &chain,
        &yields,
        YieldKind::Independent,
        &allowed,
        &other,
    );
    assert_eq!(dropped, HashSet::from([(2, 1)]));
    // nothing is dropped for a parent that is allowed, and an empty `allowed` drops both parents' edges
    let all = excluded_fission_edges(
        &rows,
        &lib_targets,
        &chain,
        &yields,
        YieldKind::Independent,
        &BTreeSet::new(),
        &GlobalLabels::new(),
    );
    assert_eq!(all.len(), 4);
    // the graph loses the dropped edge and keeps the diagonal
    let step = StepGraph {
        duration_s: 1.0,
        edges: vec![(1, 1, -2.0), (2, 1, 0.5), (2, 0, 0.25)],
        feeds: Vec::new(),
    }
    .without_edges(&HashSet::from([(2, 1), (1, 1)]));
    assert_eq!(step.edges, vec![(1, 1, -2.0), (2, 0, 0.25)]);
}

#[test]
fn fission_parents_option_is_opt_in_and_validated() {
    let options = PathwayOptions::default();
    assert!(options.allowed_fission_parents().unwrap().is_none());
    assert!(serde_json::to_value(&options)
        .unwrap()
        .get("fission_parents")
        .is_none());
    let restricted = PathwayOptions {
        fission_parents: vec!["U235".into(), "Pu239".into()],
        ..options.clone()
    };
    assert!(restricted.validate().is_ok());
    assert_eq!(
        restricted.allowed_fission_parents().unwrap().unwrap(),
        BTreeSet::from([(92_235, 0), (94_239, 0)])
    );
    let bad = PathwayOptions {
        fission_parents: vec!["Unobtainium".into()],
        ..options
    };
    assert!(bad.validate().unwrap_err().contains("fission_parents"));
}

#[test]
fn options_reject_bad_values_and_unknown_fields() {
    let ok = PathwayOptions::default();
    assert!(ok.validate().is_ok());
    for bad in [
        PathwayOptions {
            max_depth: 0,
            ..ok.clone()
        },
        PathwayOptions {
            max_depth: 1000,
            ..ok.clone()
        },
        PathwayOptions {
            path_floor: 0.0,
            ..ok.clone()
        },
        PathwayOptions {
            path_floor: f64::NAN,
            ..ok.clone()
        },
        PathwayOptions {
            loop_floor: 1.5,
            ..ok.clone()
        },
        PathwayOptions {
            max_paths: 0,
            ..ok.clone()
        },
        PathwayOptions {
            rank_by: "dose".into(),
            ..ok.clone()
        },
        PathwayOptions {
            targets: vec!["Fe".into()],
            ..ok.clone()
        },
        PathwayOptions {
            sources: vec!["Qq9".into()],
            ..ok.clone()
        },
    ] {
        assert!(bad.validate().is_err(), "{bad:?}");
    }
    let defaults: PathwayOptions = serde_json::from_str("{}").unwrap();
    assert_eq!(defaults, ok);
    assert_eq!(defaults.max_depth, 10);
    assert_eq!(defaults.path_floor, 0.005);
    assert_eq!(defaults.loop_floor, 0.01);
    assert!(serde_json::from_str::<PathwayOptions>(r#"{"depth": 3}"#).is_err());
    let with_feed = PathwayOptions {
        sources: vec!["feed".into(), "Fe54".into()],
        ..ok
    };
    assert!(with_feed.validate().is_ok());
}

#[test]
fn loop_erasure_keeps_the_first_visit_of_each_node() {
    assert_eq!(erase_loops(&[0, 1, 0, 1]), vec![0, 1]);
    assert_eq!(erase_loops(&[0, 1, 2, 1, 3]), vec![0, 1, 3]);
    assert_eq!(erase_loops(&[4, 5, 4]), vec![4]);
    assert_eq!(erase_loops(&[7]), vec![7]);
}

#[test]
fn reaction_labels_use_fispact_names_for_neutrons() {
    assert_eq!(reaction_label(102, true), "(n,g)");
    assert_eq!(reaction_label(16, true), "(n,2n)");
    assert_eq!(reaction_label(57, true), "(n,n')");
    assert_eq!(reaction_label(999, true), "(n,MT999)");
    assert_eq!(reaction_label(102, false), "MT102");
}

#[test]
fn decay_labels_follow_the_chain_builder() {
    let nuclide = |za: i32, half_life: f64, modes: &[(f64, f64, f64)]| Nuclide {
        mat: 0,
        za,
        awr: 0.0,
        liso: 0,
        nst: if half_life > 0.0 { 0 } else { 1 },
        half_life,
        d_half_life: 0.0,
        energies: Vec::new(),
        modes: modes
            .iter()
            .map(|&(rtyp, rfs, br)| Mode {
                rtyp,
                rfs,
                q: 0.0,
                dq: 0.0,
                br,
                dbr: 0.0,
            })
            .collect(),
        spectra: Vec::new(),
    };
    let table: HashMap<(i32, i32), Nuclide> = [
        nuclide(26059, 3.8e6, &[(1.0, 0.0, 1.0)]),
        nuclide(27059, 0.0, &[]),
    ]
    .into_iter()
    .map(|n| ((n.za, n.liso), n))
    .collect();
    let chain = chain::build(&table);
    let mut labels = GlobalLabels::new();
    decay_edge_labels(&table, &chain, &mut labels);
    let fe = chain.index[&(26059, 0)];
    let co = chain.index[&(27059, 0)];
    assert_eq!(
        labels
            .get(&(co, fe))
            .map(|s| s.iter().cloned().collect::<Vec<_>>()),
        Some(vec!["b-".to_owned()])
    );
    // position mapping: both kept, and a reservoir standing for Fe59 inherits its edges
    let mut pos = vec![usize::MAX; chain.n];
    pos[fe] = 0;
    pos[co] = 1;
    let mapped = position_labels(&labels, &pos, &[Some(fe), None], 2);
    assert_eq!(mapped.get(&(1, 0)).map(String::as_str), Some("b-"));
    assert_eq!(mapped.get(&(1, 2)).map(String::as_str), Some("b-"));
}

#[test]
fn p140_ps_f2_a_tiny_target_does_not_starve_the_routes_of_a_later_source() {
    // Junk cluster J0..J5 (nodes 0..5): fully connected, every edge carries 1/5 of its source's atoms, and
    // none of it reaches a target. Source Fe54 (node 6) feeds the real target Ni58 (node 7). Ni60 (node 8) is
    // a target with a tiny inventory, so the shared floor drops to 1e-36 and the junk tree (5^10 leaves)
    // exhausts the 2,000,000-node budget inside the first source before Fe54 is ever expanded.
    let (rate, t, n0): (f64, f64, f64) = (1.0e-3, 1000.0, 1.0e12);
    let mut edges = Vec::new();
    for from in 0..6 {
        edges.push((from, from, -5.0 * rate));
        for to in (0..6).filter(|to| *to != from) {
            edges.push((to, from, rate));
        }
    }
    edges.push((6, 6, -rate));
    edges.push((7, 6, rate));
    let total_a = n0 * (1.0 - (-rate * t).exp());
    let graph = input(
        &[
            "Cr50", "Cr51", "Cr52", "Cr53", "Cr54", "Mn55", "Fe54", "Ni58", "Ni60",
        ],
        &[],
        vec![single_step(t, edges, vec![])],
        vec![(0, n0), (6, n0)],
        &[("Ni58", total_a), ("Ni60", 1.0e-30)],
    );
    let with_targets = |targets: &[&str]| PathwayOptions {
        targets: targets.iter().map(|name| (*name).to_owned()).collect(),
        path_floor: 1e-6,
        loop_floor: 1e-9,
        ..PathwayOptions::default()
    };
    let alone = analyse(&graph, &with_targets(&["Ni58"])).unwrap();
    assert!(
        !alone.search_truncated,
        "the single-target search must finish"
    );
    assert_close(alone.targets[0].explained_fraction, 1.0, 1e-9, "alone");

    let both = analyse(&graph, &with_targets(&["Ni58", "Ni60"])).unwrap();
    let ni58 = both.targets.iter().find(|t| t.target == "Ni58").unwrap();
    // the routes into Ni58 must not depend on which other targets were asked for
    assert_close(
        ni58.explained_fraction,
        alone.targets[0].explained_fraction,
        1e-9,
        "Ni58 explained fraction with a tiny second target",
    );
    assert!(
        ni58.paths.iter().any(|path| path.source == "Fe54"),
        "the Fe54 -> Ni58 route was never explored (search_truncated = {})",
        both.search_truncated
    );
}

#[test]
fn p140_ps_f5_candidate_cap_drops_are_reported_per_target_and_in_notes() {
    // one source, twelve parallel two-edge routes into the target; max_paths 1 keeps 8 candidates
    let (la, lm, t, n0) = (1.0e-3, 2.0e-3, 3000.0, 1.0e14);
    let mids = 12usize;
    let mut edges = vec![(0, 0, -(mids as f64) * la)];
    for m in 1..=mids {
        edges.push((m, 0, la));
        edges.push((m, m, -lm));
        edges.push((mids + 1, m, lm));
    }
    let n = mids + 2;
    let mut matrix = vec![0.0; n * n];
    for &(to, from, v) in &edges {
        matrix[to * n + from] += v;
    }
    let mut x0 = vec![0.0; n];
    x0[0] = n0;
    let total = full_solution(&matrix, n, t, &x0)[mids + 1];
    let mut names: Vec<String> = vec!["Fe54".to_owned()];
    names.extend((1..=mids).map(|m| format!("Mid{m}")));
    names.push("Zn54".to_owned());
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let graph = input(
        &names,
        &[],
        vec![single_step(t, edges, vec![])],
        vec![(0, n0)],
        &[("Zn54", total)],
    );
    let mut options = options_for("Zn54");
    options.max_paths = 1;
    let report = analyse(&graph, &options).unwrap();
    assert_eq!(report.candidates_dropped_by_cap, mids - 8);
    let target = serde_json::to_value(&report.targets[0]).unwrap();
    assert_eq!(
        target["candidates_dropped_by_cap"],
        mids - 8,
        "the target block must say how many of its candidates the cap dropped: {target}"
    );
    assert!(
        report.notes.iter().any(|note| note.contains("candidate")),
        "the cap must be mentioned in the notes: {:?}",
        report.notes
    );
}

#[test]
fn p140_ps_f8_spontaneous_fission_edges_are_labelled_sf() {
    let nuclide = |za: i32, half_life: f64, modes: &[(f64, f64, f64)]| Nuclide {
        mat: 0,
        za,
        awr: 0.0,
        liso: 0,
        nst: if half_life > 0.0 { 0 } else { 1 },
        half_life,
        d_half_life: 0.0,
        energies: Vec::new(),
        modes: modes
            .iter()
            .map(|&(rtyp, rfs, br)| Mode {
                rtyp,
                rfs,
                q: 0.0,
                dq: 0.0,
                br,
                dbr: 0.0,
            })
            .collect(),
        spectra: Vec::new(),
    };
    // Cf252 fissions spontaneously (RTYP 6) into two Ba140 per fission
    let table: HashMap<(i32, i32), Nuclide> = [
        nuclide(98252, 8.3e7, &[(6.0, 0.0, 1.0)]),
        nuclide(56140, 0.0, &[]),
    ]
    .into_iter()
    .map(|n| ((n.za, n.liso), n))
    .collect();
    let yields: chain::SpontaneousYields =
        HashMap::from([((98252, 0), BTreeMap::from([((56140, 0), 2.0)]))]);
    let network = chain::build_with_spontaneous(&table, Some(&yields));
    let (cf, ba) = (network.index[&(98252, 0)], network.index[&(56140, 0)]);
    assert!(
        network
            .decay
            .iter()
            .any(|&(row, column, rate)| row == ba && column == cf && rate > 0.0),
        "the spontaneous-fission edge must exist in the matrix"
    );
    let mut labels = GlobalLabels::new();
    decay_edge_labels(&table, &network, &mut labels);
    assert_eq!(
        labels
            .get(&(ba, cf))
            .map(|set| set.iter().cloned().collect::<Vec<_>>()),
        Some(vec!["SF".to_owned()])
    );
}

#[test]
fn p140_ps_f8_feed_edges_are_labelled_feed() {
    // the run builds no label for a declared feed (its reservoir stands for no chain state), so the
    // route's first edge must not fall back to the generic "edge"
    let (l, t) = (1.0e-3, 2000.0);
    let mut graph = input(
        &["Mn54", "Fe54"],
        &["feed"],
        vec![single_step(
            t,
            vec![(0, 0, -l), (1, 0, l)],
            vec![(0, 0, 1.0e6)],
        )],
        vec![],
        &[("Fe54", 1.0e9)],
    );
    graph.labels.remove(&(0, 2));
    let report = analyse(&graph, &options_for("Fe54")).unwrap();
    let route = report.targets[0]
        .paths
        .iter()
        .find(|path| path.source == "feed")
        .expect("the route fed from the reservoir is reported");
    assert_eq!(route.edges, ["feed", "b-"]);
}
