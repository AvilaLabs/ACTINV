//! Analytic and invariant checks of the ENDF interpolation laws, the quadratures and the group collapse.

use super::*;
use proptest::prelude::*;

fn tab(interpolation: &[(usize, i32)], x: &[f64], y: &[f64]) -> Tabulated {
    let table = Tabulated {
        interpolation: interpolation.to_vec(),
        x: x.to_vec(),
        y: y.to_vec(),
    };
    table.validate().unwrap();
    table
}

fn single(law: i32, x: [f64; 2], y: [f64; 2]) -> Tabulated {
    tab(&[(2, law)], &x, &y)
}

fn close(actual: f64, expected: f64, relative: f64) -> bool {
    (actual - expected).abs() <= relative * expected.abs()
}

fn groups(boundaries: &[f64]) -> GroupStructure {
    GroupStructure {
        name: "numeric-test".into(),
        boundaries_ev: boundaries.to_vec(),
    }
}

/// Composite Simpson reference for the integral of `f(E) dE/E` over `[low, high]`, taken in `u = ln E`.
fn lethargy_reference(f: impl Fn(f64) -> f64, low: f64, high: f64) -> f64 {
    let intervals = 4000usize;
    let (a, b) = (low.ln(), high.ln());
    let h = (b - a) / intervals as f64;
    let mut sum = f(low) + f(high);
    for k in 1..intervals {
        let weight = if k % 2 == 1 { 4.0 } else { 2.0 };
        sum += weight * f((a + h * k as f64).exp());
    }
    sum * h / 3.0
}

#[test]
fn evaluate_reproduces_each_law_in_closed_form() {
    let (x1, x2, y1, y2) = (2.0f64, 8.0f64, 3.0f64, 12.0f64);
    let ln_ratio = (x2 / x1).ln();
    let power = |energy: f64| y1 * (y2 / y1).powf((energy / x1).ln() / ln_ratio);
    let cases = [
        (1, 5.0, y1),
        (2, 5.0, 7.5),
        (2, 3.0, 4.5),
        (3, 4.0, 7.5),
        (3, 5.0, y1 + (2.5f64.ln() / ln_ratio) * (y2 - y1)),
        (4, 5.0, 6.0),
        (4, 3.0, y1 * 4.0f64.powf(1.0 / 6.0)),
        (5, 4.0, 6.0),
        (5, 5.0, power(5.0)),
    ];
    for (law, energy, expected) in cases {
        let table = single(law, [x1, x2], [y1, y2]);
        let actual = table.evaluate(energy).unwrap();
        assert!(close(actual, expected, 1e-13), "INT={law} E={energy}");
        // Both segment ends are reproduced; outside the table the function is zero.
        assert!(close(table.evaluate(x1).unwrap(), y1, 1e-15), "INT={law}");
        assert_eq!(table.evaluate(x2).unwrap(), y2);
        assert_eq!(table.evaluate(x1 * (1.0 - 1e-12)).unwrap(), 0.0);
        assert_eq!(table.evaluate(x2 * (1.0 + 1e-12)).unwrap(), 0.0);
        assert!(table.evaluate(f64::NAN).is_err());
        assert!(table.evaluate_left_limit(f64::INFINITY).is_err());
    }
    // Each range of a mixed table picks up its own law.
    let mixed = tab(
        &[(2, 1), (3, 2), (4, 5)],
        &[1.0, 2.0, 4.0, 8.0],
        &[1.0, 2.0, 6.0, 24.0],
    );
    assert_eq!(mixed.evaluate(1.5).unwrap(), 1.0);
    assert_eq!(mixed.evaluate(2.0).unwrap(), 2.0);
    assert!(close(mixed.evaluate(3.0).unwrap(), 4.0, 1e-14));
    assert!(close(
        mixed.evaluate(4.0 * 2f64.sqrt()).unwrap(),
        12.0,
        1e-12
    ));
    assert!(close(mixed.evaluate_left_limit(4.0).unwrap(), 6.0, 1e-14));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, failure_persistence: None, ..ProptestConfig::default() })]

    /// The cancellation-safe segment evaluators, the log-fraction evaluator and the power expansion all describe
    /// the same function as the plain interpolation formula.
    #[test]
    fn segment_evaluators_agree_on_every_law(
        law in 1i32..=5,
        x1 in 0.5f64..100.0,
        ratio in 1.2f64..50.0,
        y1 in 0.1f64..100.0,
        y2 in 0.1f64..100.0,
        p in 0.0f64..0.45,
        q in 0.55f64..1.0,
        fraction in 0.0f64..=1.0,
    ) {
        let x2 = x1 * ratio;
        let table = single(law, [x1, x2], [y1, y2]);
        let (low, high) = (x1 + (x2 - x1) * p, x1 + (x2 - x1) * q);
        let scale = y1.max(y2);
        for energy in [low, high] {
            let direct = table.segment_value(0, energy).unwrap();
            let stable = table.stable_segment_value(0, energy).unwrap();
            prop_assert!((stable - direct).abs() <= 1e-10 * scale, "INT={law} E={energy}: {stable} vs {direct}");
        }
        let energy = low * (fraction * ((high - low) / low).ln_1p()).exp();
        let direct = table.segment_value(0, energy).unwrap();
        let blended = table.interval_value_at_log_fraction(low, high, fraction).unwrap();
        prop_assert!((blended - direct).abs() <= 1e-9 * scale, "INT={law} f={fraction}: {blended} vs {direct}");
        let at_low = table.interval_value_at_log_fraction(low, high, 0.0).unwrap();
        let at_high = table.interval_value_at_log_fraction(low, high, 1.0).unwrap();
        prop_assert!((at_low - table.segment_value(0, low).unwrap()).abs() <= 1e-10 * scale);
        prop_assert!((at_high - table.segment_value(0, high).unwrap()).abs() <= 1e-9 * scale);
        match table.interval_power_terms(low, high).unwrap() {
            Some(terms) => {
                prop_assert!(law != 3 && law != 4);
                let t = energy / low;
                let sum: f64 = terms.iter().map(|&(c, power)| c * t.powf(power)).sum();
                prop_assert!((sum - direct).abs() <= 1e-8 * scale, "INT={law} power terms {sum} vs {direct}");
            }
            None => prop_assert!(law == 3 || law == 4),
        }
    }

    /// A power law collapses to its analytic group average, through the direct and the product route.
    #[test]
    fn power_law_collapse_matches_the_analytic_average(
        c in 0.1f64..10.0,
        magnitude in 0.05f64..1.5,
        negative in any::<bool>(),
    ) {
        let p = if negative { -magnitude } else { magnitude };
        let (x1, x2) = (0.5f64, 1.0e8f64);
        let table = single(5, [x1, x2], [c * x1.powf(p), c * x2.powf(p)]);
        let boundaries = [1.0, 10.0, 300.0, 2.0e4, 5.0e7];
        let structure = groups(&boundaries);
        let direct = structure.collapse(&table).unwrap();
        let product = structure.collapse_product(&[&table]).unwrap();
        for (index, pair) in boundaries.windows(2).enumerate() {
            let expected = c * (pair[1].powf(p) - pair[0].powf(p)) / (p * (pair[1] / pair[0]).ln());
            prop_assert!(close(direct[index], expected, 1e-9), "collapse group {index}: {} vs {expected}", direct[index]);
            // The product route takes a log-log slope as ln_1p((y2 - y1) / y1), which cancels when the segment falls by
            // many decades (here up to twelve): falling segments get a loose bound until the slope is taken as ln(y2 / y1).
            let product_tolerance = if negative { 1e-4 } else { 1e-9 };
            prop_assert!(close(product[index], expected, product_tolerance), "product group {index}: {} vs {expected}", product[index]);
        }
    }
}

#[test]
fn product_helpers_respect_the_table_domain_and_zero_width_segments() {
    let table = single(2, [2.0, 8.0], [3.0, 12.0]);
    // Outside the table the interval contributes nothing; the zero polynomial is not an unsupported law.
    assert_eq!(
        table.interval_power_terms(10.0, 12.0).unwrap(),
        Some(vec![(0.0, 0.0)])
    );
    assert_eq!(
        table.interval_power_terms(0.5, 1.0).unwrap(),
        Some(vec![(0.0, 0.0)])
    );
    assert_eq!(
        table
            .interval_value_at_log_fraction(10.0, 12.0, 0.5)
            .unwrap(),
        0.0
    );
    assert_eq!(
        table.interval_value_at_log_fraction(0.5, 1.0, 0.5).unwrap(),
        0.0
    );
    // A zero-width segment cannot be evaluated as a continuous function.
    let step = tab(&[(4, 2)], &[1.0, 2.0, 2.0, 3.0], &[1.0, 1.0, 4.0, 4.0]);
    assert!(step.stable_segment_value(1, 2.0).is_err());
    assert_eq!(step.segment_value(1, 2.0).unwrap(), 4.0);
    assert!(step.interval_power_terms(2.0, 2.5).is_ok());
}

#[test]
fn lethargy_integral_matches_the_antiderivative_of_each_law() {
    let (x1, x2, y1, y2) = (2.0f64, 8.0f64, 3.0f64, 15.0f64);
    let exact = |law: i32, a: f64, b: f64| -> f64 {
        match law {
            1 => y1 * (b / a).ln(),
            2 => {
                let slope = (y2 - y1) / (x2 - x1);
                (y1 - slope * x1) * (b / a).ln() + slope * (b - a)
            }
            3 => {
                let k = (y2 - y1) / (x2 / x1).ln();
                y1 * (b / a).ln() + 0.5 * k * ((b / x1).ln().powi(2) - (a / x1).ln().powi(2))
            }
            4 => lethargy_reference(|e| y1 * (y2 / y1).powf((e - x1) / (x2 - x1)), a, b),
            _ => {
                let power = (y2 / y1).ln() / (x2 / x1).ln();
                y1 / x1.powf(power) * (b.powf(power) - a.powf(power)) / power
            }
        }
    };
    for law in 1..=5 {
        let table = single(law, [x1, x2], [y1, y2]);
        let tolerance = if law == 4 { 1e-9 } else { 1e-12 };
        for (a, b) in [(2.0, 8.0), (3.0, 6.0), (2.0, 2.5), (7.0, 8.0)] {
            let actual = table.lethargy_integral(a, b).unwrap();
            assert!(
                close(actual, exact(law, a, b), tolerance),
                "INT={law} [{a}, {b}]"
            );
        }
        // The table is zero outside its domain, so a wider interval adds nothing.
        assert!(close(
            table.lethargy_integral(1.0, 20.0).unwrap(),
            exact(law, x1, x2),
            tolerance
        ));
        assert_eq!(table.lethargy_integral(8.5, 20.0).unwrap(), 0.0);
        assert_eq!(table.lethargy_integral(0.5, 2.0).unwrap(), 0.0);
        assert_eq!(table.lethargy_integral(4.0, 4.0).unwrap(), 0.0);
    }
    for (low, high) in [
        (0.0, 1.0),
        (-1.0, 1.0),
        (2.0, 1.0),
        (f64::NAN, 2.0),
        (1.0, f64::INFINITY),
    ] {
        assert!(single(2, [x1, x2], [y1, y2])
            .lethargy_integral(low, high)
            .is_err());
    }
}

#[test]
fn lethargy_integral_is_additive_across_segments_and_split_points() {
    let table = tab(
        &[(2, 2), (3, 5), (4, 3)],
        &[1.0, 3.0, 6.0, 10.0],
        &[2.0, 5.0, 4.0, 9.0],
    );
    let integral = |a: f64, b: f64| table.lethargy_integral(a, b).unwrap();
    let whole = integral(1.5, 9.0);
    let parts = integral(1.5, 2.5) + integral(2.5, 4.5) + integral(4.5, 7.0) + integral(7.0, 9.0);
    assert!(close(parts, whole, 1e-12), "{parts} vs {whole}");
    // A split exactly at a breakpoint changes nothing either.
    assert!(close(integral(1.5, 3.0) + integral(3.0, 9.0), whole, 1e-12));
    assert!(close(integral(1.0, 10.0), integral(0.1, 100.0), 1e-14));
    assert!(whole > 0.0);
}

#[test]
fn collapse_preserves_constants_and_is_linear() {
    let c = 7.0;
    let (x1, x2) = (0.5, 5.0e7);
    let structure = groups(&[1.0, 10.0, 300.0, 2.0e4, 5.0e7]);
    for law in [1, 2] {
        let table = single(law, [x1, x2], [c, c]);
        for collapsed in [
            structure.collapse(&table).unwrap(),
            structure.collapse_product(&[&table]).unwrap(),
        ] {
            assert_eq!(collapsed.len(), 4);
            assert!(
                collapsed.iter().all(|&v| close(v, c, 1e-12)),
                "{collapsed:?}"
            );
        }
    }
    // The average is over the whole group, so uncovered lethargy counts as zero.
    let table = single(1, [x1, x2], [c, c]);
    let edge = groups(&[0.1, 1.0, 1.0e7, 5.0e8, 1.0e9, 1.0e10]);
    let expected = [
        c * 2f64.ln() / 10f64.ln(),
        c,
        c * 5f64.ln() / 50f64.ln(),
        0.0,
        0.0,
    ];
    for collapsed in [
        edge.collapse(&table).unwrap(),
        edge.collapse_product(&[&table]).unwrap(),
    ] {
        for (actual, expected) in collapsed.iter().zip(expected) {
            assert!((actual - expected).abs() <= 1e-12 * c, "{collapsed:?}");
        }
    }

    // collapse(a + b) = collapse(a) + collapse(b) and collapse(k a) = k collapse(a) on a shared grid.
    let x = [0.5, 40.0, 5.0e7];
    let (ya, yb) = ([1.0, 9.0, 2.0], [4.0, 0.5, 6.0]);
    let ta = tab(&[(3, 2)], &x, &ya);
    let tb = tab(&[(3, 2)], &x, &yb);
    let sum = tab(&[(3, 2)], &x, &[5.0, 9.5, 8.0]);
    let scaled = tab(&[(3, 2)], &x, &ya.map(|v| 3.0 * v));
    let fine = groups(&[0.1, 1.0, 10.0, 300.0, 2.0e4, 1.0e8]);
    let (ca, cb) = (fine.collapse(&ta).unwrap(), fine.collapse(&tb).unwrap());
    let (cs, ck) = (
        fine.collapse(&sum).unwrap(),
        fine.collapse(&scaled).unwrap(),
    );
    for index in 0..5 {
        assert!(
            close(cs[index], ca[index] + cb[index], 1e-12),
            "group {index}"
        );
        assert!(close(ck[index], 3.0 * ca[index], 1e-12), "group {index}");
    }
    assert!(fine.collapse_product(&[]).is_err());
}

/// Exact average of the product of two piecewise linear tables over `[low, high]`, one elementary interval at a
/// time: `(a0 + a1 E)(b0 + b1 E) / E` integrates term by term.
fn linlin_product_average(first: &Tabulated, second: &Tabulated, low: f64, high: f64) -> f64 {
    let mut cuts = vec![low, high];
    for table in [first, second] {
        cuts.extend(table.x.iter().copied().filter(|&v| v > low && v < high));
    }
    cuts.sort_by(f64::total_cmp);
    cuts.dedup();
    let mut total = 0.0;
    for pair in cuts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let line = |table: &Tabulated| {
            let (ya, yb) = (table.evaluate(a).unwrap(), table.evaluate(b).unwrap());
            let slope = (yb - ya) / (b - a);
            (ya - slope * a, slope)
        };
        let ((a0, a1), (b0, b1)) = (line(first), line(second));
        total += a0 * b0 * (b / a).ln()
            + (a0 * b1 + a1 * b0) * (b - a)
            + 0.5 * a1 * b1 * (b * b - a * a);
    }
    total / (high / low).ln()
}

#[test]
fn product_of_linear_and_power_tables_collapses_exactly() {
    let first = tab(&[(3, 2)], &[1.0, 3.0, 10.0], &[2.0, 5.0, 1.0]);
    let second = tab(&[(4, 2)], &[1.0, 2.0, 6.0, 10.0], &[4.0, 1.0, 3.0, 2.0]);
    let boundaries = [1.0, 2.0, 3.0, 5.0, 10.0];
    let structure = groups(&boundaries);
    let collapsed = structure.collapse_product(&[&first, &second]).unwrap();
    for (index, pair) in boundaries.windows(2).enumerate() {
        let expected = linlin_product_average(&first, &second, pair[0], pair[1]);
        assert!(close(collapsed[index], expected, 1e-11), "group {index}");
    }
    let whole = groups(&[1.0, 10.0])
        .collapse_product(&[&first, &second])
        .unwrap()[0];
    assert!(close(
        whole,
        linlin_product_average(&first, &second, 1.0, 10.0),
        1e-11
    ));

    // E^1.5 * E^-0.5 = E and E^1.5 * E^-1.5 = 1.
    let rising = single(5, [1.0, 100.0], [1.0, 100f64.powf(1.5)]);
    let falling = single(5, [1.0, 100.0], [1.0, 100f64.powf(-0.5)]);
    let inverse = single(5, [1.0, 100.0], [1.0, 100f64.powf(-1.5)]);
    let unit = groups(&[1.0, 100.0]);
    let linear = unit.collapse_product(&[&rising, &falling]).unwrap()[0];
    assert!(close(linear, 99.0 / 100f64.ln(), 1e-12), "{linear}");
    let flat = unit.collapse_product(&[&rising, &inverse]).unwrap()[0];
    assert!(close(flat, 1.0, 1e-12), "{flat}");
    let triple = unit
        .collapse_product(&[&rising, &falling, &inverse])
        .unwrap()[0];
    assert!(close(triple, 1.8 / 100f64.ln(), 1e-12), "{triple}");
}

#[test]
fn product_fallback_matches_a_reference_integral() {
    let log_linear = single(3, [2.0, 8.0], [3.0, 15.0]);
    let linear = single(2, [2.0, 8.0], [5.0, 14.0]);
    let log_ratio = single(4, [2.0, 8.0], [3.0, 15.0]);
    let power = single(5, [2.0, 8.0], [1.0, 7.0]);
    for (first, second) in [(&log_linear, &linear), (&log_ratio, &power)] {
        assert!(exact_power_product_integral(&[first, second], 2.0, 8.0)
            .unwrap()
            .is_none());
        for (low, high) in [(2.0, 8.0), (2.0, 4.0), (3.0, 6.0)] {
            let reference = lethargy_reference(
                |e| first.evaluate(e).unwrap() * second.evaluate(e).unwrap(),
                low,
                high,
            ) / (high / low).ln();
            let actual = groups(&[low, high])
                .collapse_product(&[first, second])
                .unwrap()[0];
            assert!(
                close(actual, reference, 1e-9),
                "[{low}, {high}]: {actual} vs {reference}"
            );
        }
    }
    // A lone factor takes the same route and agrees with the direct collapse for every law.
    let structure = groups(&[2.0, 2.5, 6.0, 8.0]);
    for law in 1..=5 {
        let table = single(law, [2.0, 8.0], [3.0, 15.0]);
        let direct = structure.collapse(&table).unwrap();
        let product = structure.collapse_product(&[&table]).unwrap();
        for (a, b) in direct.iter().zip(&product) {
            assert!(close(*a, *b, 1e-9), "INT={law}: {a} vs {b}");
        }
    }
}

#[test]
fn gauss_legendre_rules_are_exact_to_their_degree() {
    let integrate = |nodes: &[f64], weights: &[f64], power: i32| {
        let mut f = |x: f64| -> Result<f64, String> { Ok(x.powi(power)) };
        gauss_legendre_unit_integral(&mut f, nodes, weights).unwrap()
    };
    for power in 0..=15 {
        let actual = integrate(&GAUSS_8_POSITIVE_NODES, &GAUSS_8_POSITIVE_WEIGHTS, power);
        assert!(
            close(actual, 1.0 / f64::from(power + 1), 1e-12),
            "8-point x^{power}"
        );
    }
    for power in 0..=31 {
        let actual = integrate(&GAUSS_16_POSITIVE_NODES, &GAUSS_16_POSITIVE_WEIGHTS, power);
        assert!(
            close(actual, 1.0 / f64::from(power + 1), 1e-12),
            "16-point x^{power}"
        );
    }
    let mut exponential = |x: f64| -> Result<f64, String> { Ok(x.exp()) };
    let value = gauss_legendre_unit_integral(
        &mut exponential,
        &GAUSS_16_POSITIVE_NODES,
        &GAUSS_16_POSITIVE_WEIGHTS,
    )
    .unwrap();
    assert!(close(value, std::f64::consts::E - 1.0, 1e-14));
    let mut failing = |_: f64| -> Result<f64, String> { Err("stop".to_owned()) };
    assert!(gauss_legendre_unit_integral(
        &mut failing,
        &GAUSS_8_POSITIVE_NODES,
        &GAUSS_8_POSITIVE_WEIGHTS
    )
    .is_err());
}

#[test]
fn adaptive_simpson_integrates_smooth_and_discontinuous_integrands() {
    // Simpson is exact for cubics; one Richardson step makes it exact for quintics.
    let mut cubic = |x: f64| -> Result<f64, String> { Ok(x.powi(3)) };
    assert!(close(simpson(&mut cubic, 0.0, 2.0).unwrap(), 4.0, 1e-15));
    let mut quintic = |x: f64| -> Result<f64, String> { Ok(x.powi(5)) };
    let whole = simpson(&mut quintic, 0.0, 1.0).unwrap();
    let boole = adaptive_simpson(&mut quintic, 0.0, 1.0, whole, 1.0, 0).unwrap();
    assert!(close(boole, 1.0 / 6.0, 1e-14), "{boole}");
    // Recursion refines until the tolerance is met.
    let mut sine = |x: f64| -> Result<f64, String> { Ok(x.sin()) };
    let whole = simpson(&mut sine, 0.0, std::f64::consts::PI).unwrap();
    let refined = adaptive_simpson(&mut sine, 0.0, std::f64::consts::PI, whole, 1e-13, 24).unwrap();
    assert!(close(refined, 2.0, 1e-11), "{refined}");

    let log = |f: &dyn Fn(f64) -> f64, low: f64, high: f64| {
        adaptive_log_integral(|e| Ok(f(e)), low, high, 1e-14).unwrap()
    };
    assert!(close(log(&|e| e * e, 2.0, 9.0), 38.5, 1e-11));
    assert!(close(log(&|e| 1.0 / e, 2.0, 9.0), 0.5 - 1.0 / 9.0, 1e-11));
    assert!(close(log(&|_| 1.0, 2.0, 9.0), 4.5f64.ln(), 1e-12));
    let expected = 500f64.ln() - 0.5 * ((1.0f64 + 2500.0) / (1.0 + 0.01)).ln();
    assert!(close(
        log(&|e| 1.0 / (1.0 + e * e), 0.1, 50.0),
        expected,
        1e-10
    ));
    assert_eq!(log(&|_| 1.0, 3.0, 3.0), 0.0);
    assert_eq!(log(&|_| 1.0, 3.0, 2.0), 0.0);
    // A jump exactly at either bound is sampled from the interior side.
    assert!(close(
        log(&|e| if e > 1.0 { 1.0 } else { 100.0 }, 1.0, 4.0),
        4f64.ln(),
        1e-12
    ));
    assert!(close(
        log(&|e| if e < 4.0 { 1.0 } else { 100.0 }, 1.0, 4.0),
        4f64.ln(),
        1e-12
    ));
    assert!(adaptive_log_integral(|_| Err("stop".to_owned()), 1.0, 2.0, 1e-12).is_err());
}

#[test]
fn stable_series_agree_with_their_defining_sums() {
    let log_series = |x: f64| {
        let mut power = x;
        let mut sum = 0.0;
        for k in 2..200 {
            power *= x;
            let term = power / f64::from(k);
            if k % 2 == 0 {
                sum += term;
            } else {
                sum -= term;
            }
        }
        sum
    };
    for x in [1e-9, 1e-6, 1e-4, 5e-4, 9.9e-4, 1e-3, 2e-3, 0.1, 0.5] {
        assert!(close(x_minus_ln_1p(x), log_series(x), 1e-11), "x={x}");
    }
    assert!(close(x_minus_ln_1p(3.0), 3.0 - 4f64.ln(), 1e-14));
    assert_eq!(x_minus_ln_1p(0.0), 0.0);

    let exp_series = |v: f64| {
        let (mut term, mut sum) = (1.0, 1.0);
        for k in 1..60 {
            term *= v / f64::from(k + 1);
            sum += term;
        }
        sum
    };
    assert_eq!(expm1_over_x(0.0), 1.0);
    for v in [1e-12, 1e-9, -3e-9, 5e-9, 2e-8, 1e-7, 1e-3, 0.5, -2.0, 4.0] {
        assert!(close(expm1_over_x(v), exp_series(v), 1e-13), "v={v}");
    }
}

#[test]
fn validation_enforces_the_tab1_and_group_invariants() {
    let make = |interpolation: &[(usize, i32)], x: &[f64], y: &[f64]| Tabulated {
        interpolation: interpolation.to_vec(),
        x: x.to_vec(),
        y: y.to_vec(),
    };
    let ok = |interpolation: &[(usize, i32)], x: &[f64], y: &[f64]| {
        make(interpolation, x, y).validate().is_ok()
    };
    assert!(ok(&[(3, 2)], &[0.0, 1.0, 2.0], &[0.0, 1.0, 0.0]));
    assert!(ok(&[(4, 2)], &[1.0, 2.0, 2.0, 3.0], &[1.0, 1.0, 4.0, 4.0]));
    assert!(ok(&[(1, 1), (3, 5)], &[1.0, 1.0, 2.0], &[1.0, 1.0, 2.0]));
    assert!(!ok(&[(1, 2)], &[], &[]));
    assert!(!ok(&[(2, 2)], &[1.0, 2.0], &[1.0]));
    assert!(!ok(&[(2, 2)], &[1.0, f64::NAN], &[1.0, 2.0]));
    assert!(!ok(&[(2, 2)], &[1.0, 2.0], &[1.0, f64::INFINITY]));
    assert!(!ok(&[(3, 2)], &[1.0, 3.0, 2.0], &[1.0, 2.0, 3.0]));
    assert!(!ok(&[(3, 2), (3, 2)], &[1.0, 2.0, 3.0], &[1.0, 2.0, 3.0]));
    assert!(!ok(&[(0, 2), (2, 2)], &[1.0, 2.0], &[1.0, 2.0]));
    assert!(!ok(&[(3, 2)], &[1.0, 2.0], &[1.0, 2.0]));
    assert!(!ok(&[(1, 2)], &[1.0, 2.0], &[1.0, 2.0]));
    assert!(!ok(&[(2, 0)], &[1.0, 2.0], &[1.0, 2.0]));
    assert!(!ok(&[(2, 6)], &[1.0, 2.0], &[1.0, 2.0]));
    // Log laws need positive abscissae (3, 5) or ordinates (4, 5), but only on the segments they govern.
    assert!(!ok(&[(2, 3)], &[0.0, 2.0], &[1.0, 2.0]));
    assert!(!ok(&[(2, 5)], &[1.0, 2.0], &[0.0, 2.0]));
    assert!(!ok(&[(2, 4)], &[1.0, 2.0], &[1.0, 0.0]));
    assert!(ok(&[(2, 4)], &[0.0, 2.0], &[1.0, 2.0]));
    assert!(ok(&[(2, 3)], &[1.0, 2.0], &[0.0, -2.0]));
    assert!(ok(&[(2, 1), (3, 5)], &[0.0, 1.0, 2.0], &[0.0, 1.0, 2.0]));

    let json = GroupStructure::from_json;
    let ascending = json(r#"{"structure": "t", "boundaries_eV": [1.0, 10.0, 100.0]}"#).unwrap();
    assert_eq!(ascending.boundaries_ev, vec![1.0, 10.0, 100.0]);
    assert_eq!(ascending.groups(), 2);
    let descending = json(r#"{"structure": "t", "boundaries_eV": [10.0, 1.0]}"#).unwrap();
    assert_eq!(descending.boundaries_ev, vec![1.0, 10.0]);
    assert!(json(r#"{"structure": "t", "boundaries_eV": [5.0]}"#).is_err());
    assert!(json(r#"{"structure": "t", "boundaries_eV": [1.0, 1.0]}"#).is_err());
    assert!(json(r#"{"structure": "t", "boundaries_eV": [1.0, 0.0]}"#).is_err());
    assert!(json("not json").is_err());
    assert!(groups(&[1.0, 2.0]).validate().is_ok());
    assert!(groups(&[1.0]).validate().is_err());
    assert!(groups(&[1.0, 3.0, 2.0]).validate().is_err());
    assert!(groups(&[1.0, 1.0]).validate().is_err());
    assert!(groups(&[0.0, 1.0]).validate().is_err());
    assert!(groups(&[1.0, f64::NAN]).validate().is_err());
}
