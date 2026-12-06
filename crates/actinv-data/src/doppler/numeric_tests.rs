//! Analytic checks of the SIGMA1 kernel: Gaussian moments, tails, closed-form broadened shapes and the
//! delta-line response.

use super::*;

/// Composite Simpson reference for the integral of `u^power * exp(-u^2)` over `[low, high]`.
fn moment_reference(power: i32, low: f64, high: f64) -> f64 {
    let intervals = 20_000usize;
    let h = (high - low) / intervals as f64;
    let f = |u: f64| u.powi(power) * (-u * u).exp();
    let mut sum = f(low) + f(high);
    for k in 1..intervals {
        let weight = if k % 2 == 1 { 4.0 } else { 2.0 };
        sum += weight * f(low + h * k as f64);
    }
    sum * h / 3.0
}

#[test]
fn gaussian_moments_match_quadrature_on_every_branch() {
    // Covers all three erf_difference branches (low >= 0, high <= 0, straddling) and both signs of
    // high^2 - low^2.
    let intervals = [
        (-1.0, 2.0),
        (0.5, 3.0),
        (-3.0, -0.5),
        (-2.0, 2.0),
        (-3.0, 1.0),
        (0.0, 0.75),
        (-0.4, -0.1),
    ];
    for (low, high) in intervals {
        let moments = gaussian_moments(low, high);
        for (power, &actual) in moments.iter().enumerate() {
            let expected = moment_reference(power as i32, low, high);
            assert!(
                (actual - expected).abs() <= 1e-10,
                "moment {power} on [{low}, {high}]: {actual} vs {expected}"
            );
        }
        let difference = erf_difference(low, high);
        assert!((0.5 * SQPI * difference - moments[0]).abs() <= 1e-15);
    }
}

#[test]
fn semi_infinite_integral_matches_a_far_upper_limit() {
    let coefficients = [1.0, -2.0, 0.5, 3.0, -0.25];
    for low in [-2.0, -0.3, 0.0, 0.8, 1.5, 3.0] {
        let tail = poly_integral_to_inf(&coefficients, low);
        let reference = poly_integral(&coefficients, low, 40.0);
        assert!(
            (tail - reference).abs() <= 1e-12 * (1.0 + reference.abs()),
            "low {low}: {tail} vs {reference}"
        );
    }
    // Each coefficient picks out exactly one moment.
    let moments = gaussian_moments(0.5, 2.0);
    for (index, moment) in moments.iter().enumerate() {
        let mut unit = [0.0; 5];
        unit[index] = 2.0;
        assert!((poly_integral(&unit, 0.5, 2.0) - 2.0 * moment).abs() <= 1e-15);
    }
}

#[test]
fn zero_kelvin_is_the_piecewise_linear_curve_with_one_over_v_below_the_grid() {
    let energy = [1.0, 2.0, 4.0];
    let sigma = [3.0, 5.0, 7.0];
    let output = [0.25, 1.0, 1.5, 2.0, 3.0, 4.0, 10.0];
    let expected = [6.0, 3.0, 4.0, 5.0, 6.0, 7.0, 7.0];
    let actual = broaden(&energy, &sigma, 0.0, 55.0, &output).unwrap();
    assert_eq!(actual.len(), output.len());
    for (a, e) in actual.iter().zip(expected) {
        assert!((a - e).abs() <= 1e-14 * e, "{a} vs {e}");
    }
}

#[test]
fn broadened_constant_and_linear_cross_sections_follow_the_closed_form() {
    // For sigma(E) = a + b E the SIGMA1 kernel gives, with y^2 = E / kT,
    //   a (1 + kT / 2E) + b (E + 3 kT + 3 kT^2 / 4E).
    let (temperature, awr) = (900.0, 55.0);
    let kt = KB_EV_PER_K * temperature / awr;
    let energy = [1.0e-4, 1.0e6];
    let output = [5.0, 100.0, 1000.0, 2.5e4];
    for (a, b) in [(2.0, 0.0), (1.5, 0.002), (0.0, 1.0e-3)] {
        let sigma = [a + b * energy[0], a + b * energy[1]];
        let broadened = broaden(&energy, &sigma, temperature, awr, &output).unwrap();
        assert_eq!(broadened.len(), output.len());
        for (&actual, &e) in broadened.iter().zip(&output) {
            let expected = a * (1.0 + kt / (2.0 * e)) + b * (e + 3.0 * kt + 0.75 * kt * kt / e);
            assert!(
                (actual - expected).abs() <= 1e-8 * expected.abs(),
                "a={a} b={b} E={e}: {actual} vs {expected}"
            );
        }
    }
}

#[test]
fn narrow_triangular_line_approaches_the_delta_line_response() {
    let (temperature, awr, resonance) = (900.0, 55.0, 100.0);
    let (half_width, height) = (0.01, 500.0);
    let energy = [resonance - half_width, resonance, resonance + half_width];
    let sigma = [0.0, height, 0.0];
    let area = height * half_width;
    let output = [resonance - 0.5, resonance, resonance + 0.3, resonance + 1.0];
    let broadened = broaden(&energy, &sigma, temperature, awr, &output).unwrap();
    for (&actual, &e) in broadened.iter().zip(&output) {
        let expected = delta_line(area, resonance, temperature, awr, e).unwrap();
        assert!(expected > 0.0);
        assert!(
            (actual - expected).abs() <= 2e-3 * expected,
            "E={e}: {actual} vs {expected}"
        );
    }
    // The response is linear in the line area and vanishes without any.
    assert_eq!(
        delta_line(0.0, resonance, temperature, awr, resonance).unwrap(),
        0.0
    );
    let doubled = delta_line(2.0 * area, resonance, temperature, awr, resonance + 0.3).unwrap();
    let single = delta_line(area, resonance, temperature, awr, resonance + 0.3).unwrap();
    assert!((doubled - 2.0 * single).abs() <= 1e-14 * doubled);
}

#[test]
fn invalid_arguments_are_rejected() {
    let (e, s, out) = ([1.0, 2.0, 3.0], [1.0, 2.0, 3.0], [1.5]);
    assert!(broaden(&e, &s, 300.0, 55.0, &out).is_ok());
    // Equal neighbouring energies are a legitimate ENDF double point.
    assert!(broaden(
        &[1.0, 2.0, 2.0, 3.0],
        &[1.0, 1.0, 2.0, 2.0],
        300.0,
        55.0,
        &out
    )
    .is_ok());
    assert!(broaden(&e[..1], &s[..1], 300.0, 55.0, &out).is_err());
    assert!(broaden(&e, &s[..2], 300.0, 55.0, &out).is_err());
    for temperature in [-1.0, f64::NAN, f64::INFINITY] {
        assert!(broaden(&e, &s, temperature, 55.0, &out).is_err());
    }
    for awr in [0.0, -5.0, f64::NAN, f64::INFINITY] {
        assert!(broaden(&e, &s, 300.0, awr, &out).is_err());
    }
    assert!(broaden(&[0.0, 2.0, 3.0], &s, 300.0, 55.0, &out).is_err());
    assert!(broaden(&[3.0, 2.0, 1.0], &s, 300.0, 55.0, &out).is_err());
    assert!(broaden(&[1.0, f64::NAN, 3.0], &s, 300.0, 55.0, &out).is_err());
    assert!(broaden(&e, &[1.0, f64::NAN, 3.0], 300.0, 55.0, &out).is_err());
    assert!(broaden(&e, &s, 300.0, 55.0, &[0.0]).is_err());
    assert!(broaden(&e, &s, 300.0, 55.0, &[f64::NAN]).is_err());
    assert!(delta_line(1.0, 100.0, 300.0, 55.0, 100.0).is_ok());
    assert!(delta_line(-1.0, 100.0, 300.0, 55.0, 100.0).is_err());
    assert!(delta_line(1.0, 0.0, 300.0, 55.0, 100.0).is_err());
    assert!(delta_line(1.0, 100.0, 0.0, 55.0, 100.0).is_err());
    assert!(delta_line(1.0, 100.0, 300.0, 0.0, 100.0).is_err());
    assert!(delta_line(1.0, 100.0, 300.0, 55.0, 0.0).is_err());
    assert!(delta_line(f64::NAN, 100.0, 300.0, 55.0, 100.0).is_err());
    assert!(delta_line(1.0, 100.0, 300.0, 55.0, f64::INFINITY).is_err());
}
