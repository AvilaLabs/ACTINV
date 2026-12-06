//! Unit tests of the spectrum unfolding.

use super::*;

fn close(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance * a.abs().max(b.abs()).max(1e-300)
}

#[test]
fn exponential_kernel_matches_its_definition() {
    let sd = [0.3, 0.2, 0.1];
    let u = [0.0, 0.5, 2.0];
    let p = prior_covariance(&sd, &u, &Correlation::LethargyExponential { length: 1.0 });
    assert!(close(p[0][1], 0.3 * 0.2 * (-0.5f64).exp(), 1e-15));
    assert!(close(p[1][2], 0.2 * 0.1 * (-1.5f64).exp(), 1e-15));
    assert!(close(p[2][2], 0.01, 1e-15));
    assert_eq!(p[0][2], p[2][0]);
    assert!(
        cholesky(&p).is_some(),
        "the exponential kernel is positive definite"
    );
    let d = prior_covariance(&sd, &u, &Correlation::Diagonal);
    assert_eq!(d[0][1], 0.0);
    assert!(close(d[1][1], 0.04, 1e-15));
}

#[test]
fn local_model_is_exact_for_a_linear_response() {
    // m(φ) = Σ K_g φ_g; at φᵏ the derivatives are s_g = K_g φᵏ_g.
    let k = [2.0, 0.5, 3.0];
    let phi_k = [1.0, 4.0, 0.25];
    let m = [k.iter().zip(&phi_k).map(|(a, b)| a * b).sum::<f64>()];
    let s = vec![k
        .iter()
        .zip(&phi_k)
        .map(|(a, b)| a * b)
        .collect::<Vec<f64>>()];
    let xk: Vec<f64> = phi_k.iter().map(|v: &f64| v.ln()).collect();
    let model = LocalModel {
        m: &m,
        s: &s,
        xk: &xk,
    };
    let phi_new = [1.7, 2.2, 0.9];
    let x_new: Vec<f64> = phi_new.iter().map(|v: &f64| v.ln()).collect();
    let (f, jac) = model.evaluate(&x_new).expect("positive");
    let exact: f64 = k.iter().zip(&phi_new).map(|(a, b)| a * b).sum();
    assert!(close(f[0], exact.ln(), 1e-14));
    for g in 0..3 {
        assert!(close(jac[0][g], k[g] * phi_new[g] / exact, 1e-14));
    }
}

#[test]
fn inner_solve_matches_the_linear_gaussian_update() {
    // Each measurement sees one group, so f is linear in x and the MAP point is closed form.
    let m = [5.0, 2.0];
    let s = vec![vec![5.0, 0.0, 0.0], vec![0.0, 0.0, 2.0]];
    let x0 = [0.0, 0.1, -0.2];
    let model = LocalModel {
        m: &m,
        s: &s,
        xk: &x0,
    };
    let sd = [0.3, 0.3, 0.3];
    let u = [0.0, 1.0, 2.0];
    let p0 = prior_covariance(&sd, &u, &Correlation::LethargyExponential { length: 1.0 });
    let y = [5.5f64.ln(), 1.7f64.ln()];
    let c = vec![vec![0.03f64.powi(2), 0.0], vec![0.0, 0.05f64.powi(2)]];
    let objective = Objective {
        x0: &x0,
        p0: &p0,
        y: &y,
        c: &c,
    };
    let solution = inner_solve(&model, &objective, &x0, 100, 1e-12).expect("solve");
    // Closed form: x = x0 + P0 Hᵀ (H P0 Hᵀ + C)⁻¹ (y − ln m), H selecting groups 0 and 2.
    let h = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    let d = [y[0] - m[0].ln(), y[1] - m[1].ln()];
    let mut a = c.clone();
    for i in 0..2 {
        for j in 0..2 {
            for p in 0..3 {
                for q in 0..3 {
                    a[i][j] += h[i][p] * p0[p][q] * h[j][q];
                }
            }
        }
    }
    let w = cholesky_solve(&cholesky(&a).expect("pd"), &d);
    for g in 0..3 {
        let mut expected = x0[g];
        for i in 0..2 {
            let ph: f64 = (0..3).map(|q| p0[g][q] * h[i][q]).sum();
            expected += ph * w[i];
        }
        assert!(close(solution.x[g], expected, 1e-10), "group {g}");
    }
}

#[test]
fn inner_solve_never_raises_the_objective_on_a_nonlinear_case() {
    // Two groups feeding two measurements far from the prior's predictions: strongly nonlinear
    // in ln φ.
    let m = [1.0, 1.0];
    let s = vec![vec![0.9, 0.1], vec![0.2, 0.8]];
    let x0 = [0.0, 0.0];
    let model = LocalModel {
        m: &m,
        s: &s,
        xk: &x0,
    };
    let p0 = prior_covariance(&[2.0, 2.0], &[0.0, 1.0], &Correlation::Diagonal);
    let y = [30.0f64.ln(), 8.0f64.ln()];
    let c = vec![vec![1e-4, 0.0], vec![0.0, 1e-4]];
    let objective = Objective {
        x0: &x0,
        p0: &p0,
        y: &y,
        c: &c,
    };
    let factor = cholesky(&c).expect("pd");
    let start_value = {
        let (f, _) = model.evaluate(&x0).expect("positive");
        let r: Vec<f64> = y.iter().zip(&f).map(|(a, b)| a - b).collect();
        dot(&r, &cholesky_solve(&factor, &r))
    };
    let solution = inner_solve(&model, &objective, &x0, 200, 1e-12).expect("solve");
    assert!(solution.objective <= start_value);
    // Stationarity: Jᵀ C⁻¹ (y − f) = P⁰⁻¹ (x − x⁰) = z.
    let (f, jac) = model.evaluate(&solution.x).expect("positive");
    let r: Vec<f64> = y.iter().zip(&f).map(|(a, b)| a - b).collect();
    let w = cholesky_solve(&factor, &r);
    for k in 0..2 {
        let gradient: f64 = (0..2).map(|i| jac[i][k] * w[i]).sum();
        let prior = (solution.x[k] - x0[k]) / p0[k][k];
        assert!(
            close(gradient, prior, 1e-6),
            "group {k}: {gradient} vs {prior}"
        );
    }
}

#[test]
fn inner_solve_reaches_a_tight_tolerance_past_the_objective_rounding_floor() {
    // Many strongly correlated groups and three threshold responses: the last steps to a tight
    // tolerance change the objective by less than rounding.
    let n = 300;
    let lethargy: Vec<f64> = (0..n).map(|g| 0.06 * g as f64).collect();
    let x0 = vec![0.0; n];
    let s: Vec<Vec<f64>> = [100, 180, 260]
        .iter()
        .map(|&first| {
            (0..n)
                .map(|g| {
                    if g >= first {
                        1.0 + 0.01 * g as f64
                    } else {
                        0.0
                    }
                })
                .collect()
        })
        .collect();
    let m: Vec<f64> = s.iter().map(|row| row.iter().sum()).collect();
    let model = LocalModel {
        m: &m,
        s: &s,
        xk: &x0,
    };
    let p0 = prior_covariance(
        &vec![0.3; n],
        &lethargy,
        &Correlation::LethargyExponential { length: 1.0 },
    );
    let y: Vec<f64> = m
        .iter()
        .zip([1.15, 0.92, 1.1])
        .map(|(mi, k)| (mi * k).ln())
        .collect();
    let c: Vec<Vec<f64>> = (0..3)
        .map(|i| (0..3).map(|j| if i == j { 9e-4 } else { 0.0 }).collect())
        .collect();
    let objective = Objective {
        x0: &x0,
        p0: &p0,
        y: &y,
        c: &c,
    };
    let solution = inner_solve(&model, &objective, &x0, 100, 1e-10)
        .expect("converges below the rounding floor");
    assert!(solution.iterations < 100);
}

#[test]
fn inner_solve_converges_on_data_that_contradict_the_prior() {
    // Three overlapping responses asked to move by factors 21, 0.5 and 4 at 3%: Gauss–Newton
    // cycles here without converging; Newton with the model's Hessian converges.
    let n = 6;
    let lethargy: Vec<f64> = (0..n).map(|g| g as f64).collect();
    let x0 = vec![0.0; n];
    let s = vec![
        vec![0.0, 0.0, 1.0, 2.0, 4.0, 8.0],
        vec![0.0, 0.0, 0.0, 1.0, 4.0, 9.0],
        vec![0.0, 1.0, 2.0, 3.0, 3.0, 3.0],
    ];
    let m: Vec<f64> = s.iter().map(|row| row.iter().sum()).collect();
    let model = LocalModel {
        m: &m,
        s: &s,
        xk: &x0,
    };
    let p0 = prior_covariance(
        &vec![0.3; n],
        &lethargy,
        &Correlation::LethargyExponential { length: 1.0 },
    );
    let y: Vec<f64> = m
        .iter()
        .zip([21.0, 0.5, 4.0])
        .map(|(mi, k)| (mi * k).ln())
        .collect();
    let c: Vec<Vec<f64>> = (0..3)
        .map(|i| (0..3).map(|j| if i == j { 9e-4 } else { 0.0 }).collect())
        .collect();
    let objective = Objective {
        x0: &x0,
        p0: &p0,
        y: &y,
        c: &c,
    };
    let solution = inner_solve(&model, &objective, &x0, 100, 1e-10).expect("converges");
    // Stationarity in group space: Jᵀ C⁻¹ (y − f) = P⁰⁻¹ (x − x⁰), checked as
    // P⁰ Jᵀ C⁻¹ (y − f) = x − x⁰ so that P⁰ is not inverted.
    let (f, jac) = model.evaluate(&solution.x).expect("positive");
    let w: Vec<f64> = (0..3).map(|i| (y[i] - f[i]) / 9e-4).collect();
    let gradient: Vec<f64> = (0..n)
        .map(|k| (0..3).map(|i| jac[i][k] * w[i]).sum())
        .collect();
    let moved = mat_vec(&p0, &gradient);
    for k in 0..n {
        assert!(
            (moved[k] - (solution.x[k] - x0[k])).abs() < 1e-8,
            "group {k}: {} vs {}",
            moved[k],
            solution.x[k] - x0[k]
        );
    }
}

#[test]
fn bands_snap_to_the_nearest_boundary_and_collapse_duplicates() {
    let bounds = [1.0, 10.0, 100.0, 1000.0];
    let snapped = snap_bands(&bounds, &[1.0, 12.0, 15.0, 900.0]).expect("bands");
    assert_eq!(
        snapped.iter().map(|&(_, k)| k).collect::<Vec<_>>(),
        vec![0, 1, 3]
    );
    assert!(snap_bands(&bounds, &[100.0, 10.0]).is_err());
    assert!(snap_bands(&bounds, &[5.0, 6.0]).is_err());
    assert!(snap_bands(&bounds, &[0.0, 6.0]).is_err());
}

#[test]
fn window_index_is_the_first_group_reaching_the_level() {
    let weights = [1.0, 1.0, 2.0, 6.0];
    assert_eq!(window_index(&weights, 0.05), Some(0));
    assert_eq!(window_index(&weights, 0.2), Some(1));
    assert_eq!(window_index(&weights, 0.5), Some(3));
    assert_eq!(window_index(&[0.0, 0.0], 0.5), None);
}

fn spec_with(extra: impl FnOnce(&mut Value)) -> Spec {
    let mut value = json!({
        "spec": "actinv-spec-1",
        "title": "unfold refusal fixture",
        "projectile": "neutron",
        "library": {"path": "missing.npz"},
        "decay": {"primary": "missing.json"},
        "material": {"mass_g": 1.0, "basis": "wt_percent", "composition": {"FE": 100.0}},
        "spectrum": {"structure": "fispact-709", "flux_per_group": vec![1.0; 709]},
        "schedule": [{"dt": "1 h", "flux": 1.0}, {"dt": "1 h", "flux": 0.0}],
    });
    extra(&mut value);
    serde_json::from_value(value).expect("fixture spec")
}

#[test]
fn measured_nuclides_are_resolved_to_the_names_results_use() {
    assert_eq!(canonical_nuclide("In115m").unwrap(), "In115m1");
    assert_eq!(canonical_nuclide("In115m1").unwrap(), "In115m1");
    assert_eq!(canonical_nuclide("Hf178m2").unwrap(), "Hf178m2");
    assert_eq!(canonical_nuclide("Co58").unwrap(), "Co58");
    assert!(canonical_nuclide("Fe")
        .unwrap_err()
        .contains("explicit nuclide"));
}

#[test]
fn refusals_name_the_problem() {
    let ok = spec_with(|_| {});
    assert!(validate_problem(&ok, true).is_ok());
    let cases: Vec<(Spec, &str)> = vec![
        (
            spec_with(|v| v["spectrum"]["relative_error"] = json!(vec![0.1; 709])),
            "relative_error",
        ),
        (
            spec_with(|v| v["schedule"][0]["feed"] = json!({"Fe56": 1.0})),
            "feed or removal",
        ),
        (
            spec_with(|v| v["schedule"][0]["partition"] = json!({"Fe": 0.5})),
            "partitioned",
        ),
        (
            spec_with(|v| {
                v["uncertainty"] = json!({"channels": ["flux"], "responses": ["activity:Mn56"]});
            }),
            "only covariance and confidence_level",
        ),
        (
            spec_with(|v| v["self_shielding"] = json!({"dilution": "fixed", "sigma0_b": 10.0})),
            "self_shielding",
        ),
    ];
    for (spec, needle) in cases {
        match validate_problem(&spec, true) {
            Err(message) => assert!(message.contains(needle), "{message} lacks {needle}"),
            Ok(()) => panic!("expected a refusal naming {needle}"),
        }
    }
    let confidence_only = spec_with(|v| v["uncertainty"] = json!({"confidence_level": 0.9}));
    assert!(validate_problem(&confidence_only, false).is_ok());
}

#[test]
fn measured_values_need_positive_sigma() {
    assert!(check_measured("a", 1.0, 0.1, 0.0).is_ok());
    assert!(check_measured("a", 0.0, 0.1, 0.0)
        .unwrap_err()
        .contains("positive"));
    assert!(check_measured("a", 1.0, 0.0, 0.0)
        .unwrap_err()
        .contains("sigma"));
    assert!(check_measured("a", 1.0, 0.1, -0.1).is_err());
}
