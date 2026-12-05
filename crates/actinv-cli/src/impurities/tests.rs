//! Unit tests for the impurity screen.

use super::*;

fn m(pairs: &[(&str, f64)]) -> BTreeMap<String, f64> {
    pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
}

fn range(nominal: f64, min: f64, max: f64) -> Range {
    Range { nominal, min, max }
}

/// Fe balance, 1 wt% Ni matrix, Co and Nb impurities with ranges.
fn frame() -> Frame {
    Frame {
        balance: "Fe".into(),
        matrix: m(&[("Ni", 1.0)]),
        imps: BTreeMap::from([
            ("Co".to_string(), range(0.0005, 0.0, 0.002)),
            ("Nb".to_string(), range(0.001, 0.0005, 0.004)),
            ("Al".to_string(), range(0.01, 0.0, 0.05)),
        ]),
    }
}

fn r() -> BTreeMap<String, f64> {
    m(&[
        ("Fe", 0.01),
        ("Ni", 10.0),
        ("Co", 1000.0),
        ("Nb", 2000.0),
        ("Al", 0.001),
    ])
}

#[test]
fn range_parsing_and_refusals() {
    assert_eq!(
        parse_range("Co", &json!(0.01)).unwrap(),
        range(0.01, 0.01, 0.01)
    );
    assert_eq!(
        parse_range("Co", &json!({"nominal": 0.01, "min": 0.0, "max": 0.02})).unwrap(),
        range(0.01, 0.0, 0.02)
    );
    let min_over = parse_range("Co", &json!({"nominal": 0.01, "min": 0.02, "max": 0.03}));
    assert!(min_over.unwrap_err().contains("min"));
    let nominal_over = parse_range("Co", &json!({"nominal": 0.05, "min": 0.0, "max": 0.03}));
    assert!(nominal_over.unwrap_err().contains("nominal"));
    assert!(parse_range("Co", &json!({"nominal": 0.01, "min": 0.0})).is_err());
    assert!(parse_range(
        "Co",
        &json!({"nominal": 0.01, "min": 0.0, "max": 1.0, "x": 1})
    )
    .is_err());
    assert!(parse_range("Co", &json!(-1.0)).is_err());
    assert!(parse_range("Co", &json!("x")).is_err());
}

#[test]
fn endpoint_parsing_and_refusals() {
    let ok = |v: Value| parse_endpoint(&v).unwrap();
    assert_eq!(
        ok(json!("activity.total")).kind,
        EndpointKind::ActivityTotal
    );
    assert_eq!(
        ok(json!({"endpoint": "heat.total", "limit": 1e-3})).limit,
        Some(1e-3)
    );
    assert_eq!(
        ok(json!("activity:Nb94")).kind,
        EndpointKind::Nuclide("Nb94".into())
    );
    assert_eq!(ok(json!("clearance_index")).limit, Some(1.0));
    let wc = ok(json!({"endpoint": "waste_class", "class": "C"}));
    assert_eq!(wc.kind, EndpointKind::WasteClass(WasteClass::C));
    assert_eq!(wc.id, "waste_class:C");
    assert!(parse_endpoint(&json!("magnetism")).is_err());
    assert!(parse_endpoint(&json!("activity:")).is_err());
    // a limit on waste_class, a class on another endpoint, a missing or bad class
    assert!(
        parse_endpoint(&json!({"endpoint": "waste_class", "class": "C", "limit": 1.0})).is_err()
    );
    assert!(parse_endpoint(&json!({"endpoint": "heat.total", "class": "C"})).is_err());
    assert!(parse_endpoint(&json!("waste_class")).is_err());
    assert!(parse_endpoint(&json!({"endpoint": "waste_class", "class": "D"})).is_err());
    assert!(parse_endpoint(&json!({"endpoint": "heat.total", "limit": -1.0})).is_err());
    assert!(parse_endpoint(&json!({"endpoint": "heat.total", "extra": 1})).is_err());
}

fn doc(extra: Value) -> String {
    let mut v = json!({
        "schema": "actinv-impurities-1", "base_spec": {"spec": "actinv-spec-1"},
        "balance": "Fe", "matrix": {"Cr": 9.0},
        "impurities": {"Co": {"nominal": 0.01, "min": 0.0, "max": 0.02}},
        "targets": [1], "endpoints": ["activity.total"],
    });
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v.to_string()
}

#[test]
fn documents_with_nonlinear_or_unsupported_content_are_refused_before_any_solve() {
    let dir = Path::new(".");
    let refused = |extra: Value, needle: &str| {
        let err = parse_doc(&doc(extra), dir)
            .err()
            .expect("accepted a bad document");
        assert!(err.contains(needle), "{err}");
    };
    refused(json!({"uncertainty": {"covariance": {}}}), "uncertainty");
    refused(json!({"endpoints": ["magnetism"]}), "unknown endpoint");
    refused(
        json!({"impurities": {"Co": {"nominal": 0.01, "min": 0.02, "max": 0.03}}}),
        "min",
    );
    refused(
        json!({"endpoints": [{"endpoint": "waste_class", "class": "C", "limit": 1.0}]}),
        "waste_class",
    );
    refused(
        json!({"endpoints": ["dose.contact_proxy"]}),
        "photon section",
    );
    refused(json!({"endpoints": ["waste_class:C"]}), "unknown endpoint");
    refused(
        json!({"endpoints": [{"endpoint": "waste_class", "class": "C"}]}),
        "waste section",
    );
    refused(json!({"schema": "x"}), "schema");
    refused(json!({"targets": [0]}), "targets");
    refused(json!({"matrix": {"Fe": 1.0}}), "balance");
    refused(json!({"matrix": {"Co": 1.0}}), "both");
    refused(json!({"matrix": {"Cr": 99.99}}), "balance");
    refused(json!({"endpoints": ["heat.total", "heat.total"]}), "twice");
    refused(
        json!({"base_spec": {"spec": "actinv-spec-1", "self_shielding": {"table": {}}}}),
        "self_shielding",
    );
    refused(
        json!({"base_spec": {"spec": "actinv-spec-1", "options": {"screen": {"bmin_atoms_per_g": 1e-4}}}}),
        "screen",
    );
    refused(
        json!({"base_spec": {"spec": "actinv-spec-1", "schedule": [{"dt": "1 s", "flux": 1.0, "feed": {"Fe56": 1.0}}]}}),
        "feed",
    );
    // the same document with none of the above parses
    assert!(parse_doc(&doc(json!({})), dir).is_ok());
}

fn sampling(extra: Value) -> Value {
    let mut block = json!({"channels": {"decay_constants": true}, "samples": 100, "seed": 158001});
    for (k, x) in extra.as_object().unwrap() {
        block[k] = x.clone();
    }
    block
}

#[test]
fn a_sampling_block_is_parsed_and_every_refusal_comes_before_any_solve() {
    let dir = Path::new(".");
    let refused = |extra: Value, needle: &str| {
        let err = parse_doc(&doc(extra), dir)
            .err()
            .expect("accepted a bad document");
        assert!(err.contains(needle), "{err}");
    };
    // without sampling there is nothing sampled
    assert!(parse_doc(&doc(json!({})), dir).unwrap().sampling.is_none());
    let parsed = parse_doc(&doc(json!({"sampling": sampling(json!({}))})), dir).unwrap();
    let cfg = parsed.sampling.unwrap();
    assert_eq!(cfg.samples, 100);
    assert_eq!(cfg.confidence, 0.95);
    assert_eq!(cfg.minimum_samples, 72);
    assert_eq!(
        cfg.k as u64,
        actinv_core::sample_stats::order_index(100, 0.95).unwrap()
    );
    // comment keys in the block are ignored, as in the other sampling blocks
    assert!(parse_doc(
        &doc(json!({"sampling": sampling(json!({"_note": "x"}))})),
        dir
    )
    .is_ok());
    // a higher level moves the minimum
    let at_99 = parse_doc(
        &doc(json!({"sampling": sampling(json!({"samples": 600})), "confidence_level": 0.99})),
        dir,
    )
    .unwrap()
    .sampling
    .unwrap();
    assert_eq!(at_99.minimum_samples, 528);
    // the composition channel
    refused(
        json!({"sampling": sampling(json!({"channels": {"composition_rel_std": {"Fe": 0.01}}}))}),
        "composition",
    );
    // too few samples names the minimum, 72 at 0.95
    refused(json!({"sampling": sampling(json!({"samples": 50}))}), "72");
    refused(
        json!({"sampling": sampling(json!({"samples": 100})), "confidence_level": 0.99}),
        "528",
    );
    refused(
        json!({"sampling": sampling(json!({"samples": 10}))}),
        "between 20",
    );
    refused(
        json!({"sampling": sampling(json!({"samples": 5000}))}),
        "between 20",
    );
    // a confidence level outside 0.5 to 0.999, or one without sampling
    refused(
        json!({"sampling": sampling(json!({})), "confidence_level": 0.4}),
        "confidence_level",
    );
    refused(
        json!({"sampling": sampling(json!({})), "confidence_level": 0.9999}),
        "confidence_level",
    );
    refused(json!({"confidence_level": 0.95}), "needs a sampling");
    // unknown keys, channels that need a covariance, an empty channel set
    refused(json!({"sampling": sampling(json!({"x": 1}))}), "sampling");
    refused(
        json!({"sampling": sampling(json!({"channels": {"cross_section_mf33": true}}))}),
        "covariance",
    );
    refused(
        json!({"sampling": sampling(json!({"channels": {}}))}),
        "no channel",
    );
    // the base spec: own scales, gas, switches
    let base = |options: Value, schedule: Value| {
        json!({"sampling": sampling(json!({})),
            "base_spec": {"spec": "actinv-spec-1", "options": options, "schedule": schedule}})
    };
    refused(
        base(json!({"rate_scale": {"Fe56": 1.0}}), json!([])),
        "rate_scale",
    );
    refused(
        base(json!({"decay_scale": {"Mn54": 1.0}}), json!([])),
        "decay_scale",
    );
    refused(
        base(json!({"yield_scale": {"Cs137": 1.0}}), json!([])),
        "yield_scale",
    );
    refused(base(json!({"gas": true}), json!([])), "gas");
    refused(
        base(
            json!({}),
            json!([{"dt": "1 s", "flux": 1.0, "projectile": "proton"}]),
        ),
        "projectile",
    );
    refused(
        base(
            json!({}),
            json!([{"dt": "1 s", "flux": 1.0, "spectrum": {}}]),
        ),
        "spectrum",
    );
    assert!(parse_doc(&doc(base(json!({"gas": false}), json!([]))), dir).is_ok());
    // the base spec's own first-order uncertainty section stays refused, as does a top-level one
    refused(
        json!({"sampling": sampling(json!({})),
            "base_spec": {"spec": "actinv-spec-1", "uncertainty": {"covariance": {}}}}),
        "uncertainty",
    );
    refused(
        json!({"sampling": sampling(json!({})), "uncertainty": {"covariance": {}}}),
        "use sampling",
    );
}

#[test]
fn dose_without_a_photon_section_or_with_too_many_ranges_is_refused() {
    let dir = Path::new(".");
    let with_photon = json!({
        "endpoints": ["dose.contact_proxy"],
        "base_spec": {"spec": "actinv-spec-1", "photon": {"response": {"path": "p", "sha256": "s"}}},
    });
    assert!(parse_doc(&doc(with_photon), dir).is_ok());
    let mut imps = serde_json::Map::new();
    for e in [
        "Al", "B", "C", "Ca", "Co", "Cu", "Eu", "K", "Mg", "Mn", "Mo", "N", "Na",
    ] {
        imps.insert(
            e.into(),
            json!({"nominal": 0.001, "min": 0.0, "max": 0.002}),
        );
    }
    let many = json!({
        "endpoints": ["dose.contact_proxy"], "impurities": imps,
        "base_spec": {"spec": "actinv-spec-1", "photon": {"response": {"path": "p", "sha256": "s"}}},
    });
    let err = parse_doc(&doc(many), dir).err().unwrap();
    assert!(err.contains("at most 12"), "{err}");
}

#[test]
fn linear_gradient_contribution_and_worst_corner_by_sign() {
    let f = frame();
    let rv = r();
    let res = analyse_scalar(
        &f,
        &Evaluator::Linear {
            r: &rv,
            offset: 0.0,
        },
        None,
    )
    .unwrap();
    // gradient = (r_i - r_balance) / 100
    let g_co = (1000.0 - 0.01) / 100.0;
    let g_al = (0.001 - 0.01) / 100.0;
    assert!((res.impurities["Co"].gradient.unwrap() - g_co).abs() < 1e-12);
    assert!((res.impurities["Al"].gradient.unwrap() - g_al).abs() < 1e-15);
    // contribution at nominal and at the range maximum
    assert!((res.impurities["Co"].contribution_nominal.unwrap() - 0.0005 * g_co).abs() < 1e-12);
    assert!((res.impurities["Co"].contribution_max.unwrap() - 0.002 * g_co).abs() < 1e-12);
    // values
    let nominal = f.comp(&f.nominal()).unwrap();
    let direct: f64 = nominal.iter().map(|(e, w)| w / 100.0 * rv[e]).sum();
    assert!((res.nominal.unwrap() - direct).abs() < 1e-12);
    let matrix = (99.0 * 0.01 + 1.0 * 10.0) / 100.0;
    assert!((res.matrix_only.unwrap() - matrix).abs() < 1e-14);
    // worst corner: Co and Nb at max (positive gradient), Al at min (negative)
    assert_eq!(res.worst_corner["Co"], "max");
    assert_eq!(res.worst_corner["Nb"], "max");
    assert_eq!(res.worst_corner["Al"], "min");
    assert!(res.worst_exact);
    assert_eq!(res.worst_weights["Al"], 0.0);
    // no corner exceeds the reported worst value
    for mask in 0..8u32 {
        let w: BTreeMap<String, f64> = f
            .imps
            .iter()
            .enumerate()
            .map(|(j, (e, rg))| {
                (
                    e.clone(),
                    if (mask >> j) & 1 == 1 { rg.max } else { rg.min },
                )
            })
            .collect();
        let v = Evaluator::Linear {
            r: &rv,
            offset: 0.0,
        }
        .value(&f.comp(&w).unwrap())
        .unwrap();
        assert!(v <= res.worst.unwrap() + 1e-15, "{v} > {:?}", res.worst);
    }
}

#[test]
fn a_zero_gradient_ties_to_max() {
    let f = frame();
    let rv = m(&[
        ("Fe", 1.0),
        ("Co", 1.0),
        ("Nb", 1.0),
        ("Al", 1.0),
        ("Ni", 1.0),
    ]);
    let res = analyse_scalar(
        &f,
        &Evaluator::Linear {
            r: &rv,
            offset: 0.0,
        },
        None,
    )
    .unwrap();
    assert!(res.worst_corner.values().all(|c| *c == "max"));
}

#[test]
fn linear_limits_in_three_contexts_and_their_statuses() {
    let f = frame();
    let rv = r();
    let ev = Evaluator::Linear {
        r: &rv,
        offset: 0.0,
    };
    let l = 0.5;
    let res = analyse_scalar(&f, &ev, Some(l)).unwrap();
    assert!(res.impurities["Co"].gradient.is_some());
    // alone: only Co present
    let alone = res.impurities["Co"].alone.clone().unwrap();
    assert_eq!(alone.status, "limit");
    let comp = f.comp(&m(&[("Co", alone.value.unwrap())])).unwrap();
    assert!((ev.value(&comp).unwrap() - l).abs() < 1e-12);
    // others at nominal
    let on = res.impurities["Co"].others_nominal.clone().unwrap();
    let mut w = f.nominal();
    w.insert("Co".into(), on.value.unwrap());
    assert!((ev.value(&f.comp(&w).unwrap()).unwrap() - l).abs() < 1e-12);
    // others at their worst case: Nb at max, Al at min
    let ow = res.impurities["Co"].others_worst.clone().unwrap();
    let mut w = res.worst_weights.clone();
    w.insert("Co".into(), ow.value.unwrap());
    assert!((ev.value(&f.comp(&w).unwrap()).unwrap() - l).abs() < 1e-12);
    assert_eq!(w["Nb"], 0.004);
    assert_eq!(w["Al"], 0.0);
    // tighter with worse others
    assert!(ow.value.unwrap() < on.value.unwrap() && on.value.unwrap() < alone.value.unwrap());
    // joint factor k
    let k = res.joint.clone().unwrap();
    assert_eq!(k.status, "limit");
    let scaled: BTreeMap<String, f64> = f
        .nominal()
        .iter()
        .map(|(e, x)| (e.clone(), k.value.unwrap() * x))
        .collect();
    assert!((ev.value(&f.comp(&scaled).unwrap()).unwrap() - l).abs() < 1e-12);
    // Al is below the balance: no response
    let al = res.impurities["Al"].alone.clone().unwrap();
    assert_eq!(al.status, NO_RESPONSE);
    assert_eq!(al.value, None);
}

#[test]
fn linear_limits_infeasible_when_the_others_already_reach_the_limit() {
    let f = frame();
    let rv = r();
    let ev = Evaluator::Linear {
        r: &rv,
        offset: 0.0,
    };
    // matrix alone is 0.1099 > 0.05
    let res = analyse_scalar(&f, &ev, Some(0.05)).unwrap();
    for e in ["Co", "Nb"] {
        assert_eq!(res.impurities[e].alone.as_ref().unwrap().status, INFEASIBLE);
        assert_eq!(
            res.impurities[e].others_nominal.as_ref().unwrap().status,
            INFEASIBLE
        );
    }
    assert_eq!(res.joint.as_ref().unwrap().status, INFEASIBLE);
    assert_eq!(res.joint.as_ref().unwrap().value, None);
}

#[test]
fn round_off_slope_is_no_response_before_infeasible() {
    let f = frame();
    // Al differs from the balance only by round-off: 1e-160 against a largest value of 2000.
    let rv = m(&[
        ("Fe", 1e-160),
        ("Ni", 10.0),
        ("Co", 1000.0),
        ("Nb", 2000.0),
        ("Al", 2e-160),
    ]);
    let ev = Evaluator::Linear {
        r: &rv,
        offset: 0.0,
    };
    // matrix alone is 0.1 > 0.05: a real slope is infeasible, a round-off one no response
    let res = analyse_scalar(&f, &ev, Some(0.05)).unwrap();
    assert_eq!(
        res.impurities["Co"].alone.as_ref().unwrap().status,
        INFEASIBLE
    );
    for limit in [
        &res.impurities["Al"].alone,
        &res.impurities["Al"].others_nominal,
        &res.impurities["Al"].others_worst,
    ] {
        assert_eq!(limit.as_ref().unwrap().status, NO_RESPONSE);
    }
    assert!(res.impurities["Al"].gradient.unwrap() > 0.0);
}

#[test]
fn linear_limit_helper_boundaries() {
    assert_eq!(limit_linear(0.0, 0.0, 10.0, 1.0).status, NO_RESPONSE);
    assert_eq!(limit_linear(-1.0, 0.0, 10.0, 1.0).status, NO_RESPONSE);
    assert_eq!(limit_linear(1.0, 1.0, 10.0, 1.0).status, INFEASIBLE);
    assert_eq!(limit_linear(1.0, 0.5, 10.0, 1.0).value, Some(0.5));
    // beyond the composition bound
    assert_eq!(limit_linear(1.0, 0.0, 0.5, 1.0).status, NO_RESPONSE);
}

#[test]
fn bisection_on_a_monotone_nonlinear_function() {
    // f(x) = 3 x + x^2 / 10 reaches 7 at x = 2 (3*2 + 0.4 = 6.4 -> adjust)
    let f = |x: f64| -> Option<f64> { Some(3.0 * x + x * x / 10.0) };
    let want = {
        // solve x^2/10 + 3x - 7 = 0
        let (a, b, c): (f64, f64, f64) = (0.1, 3.0, -7.0);
        (-b + (b * b - 4.0 * a * c).sqrt()) / (2.0 * a)
    };
    let got = limit_bisect(&f, 50.0, 7.0);
    assert_eq!(got.status, "limit");
    assert!(
        (got.value.unwrap() - want).abs() <= 2e-9 * want,
        "{got:?} vs {want}"
    );
    // not reached before the bound
    assert_eq!(limit_bisect(&f, 1.0, 7.0).status, NO_RESPONSE);
    // already reached with nothing added
    let g = |x: f64| -> Option<f64> { Some(8.0 + x) };
    assert_eq!(limit_bisect(&g, 50.0, 7.0).status, INFEASIBLE);
    // unavailable
    let h = |_: f64| -> Option<f64> { None };
    assert_eq!(limit_bisect(&h, 50.0, 7.0).status, UNAVAILABLE);
}

#[test]
fn a_general_evaluator_gets_a_corner_maximum_and_bisected_limits() {
    // a saturating response: v = 100 * s / (s + 0.01), s = 1000 Co + 2000 Nb (wt fractions)
    let f = frame();
    let func = |c: &Comp| -> Option<f64> {
        let s = 1000.0 * c.get("Co").copied().unwrap_or(0.0) / 100.0
            + 2000.0 * c.get("Nb").copied().unwrap_or(0.0) / 100.0;
        Some(100.0 * s / (s + 0.01))
    };
    let ev = Evaluator::General(&func);
    let res = analyse_scalar(&f, &ev, Some(80.0)).unwrap();
    assert!(!res.worst_exact);
    assert_eq!(res.corners_evaluated, 8);
    assert_eq!(res.worst_corner["Co"], "max");
    assert_eq!(res.worst_corner["Nb"], "max");
    // brute force agrees
    let mut best = f64::MIN;
    for mask in 0..8u32 {
        let w: BTreeMap<String, f64> = f
            .imps
            .iter()
            .enumerate()
            .map(|(j, (e, rg))| {
                (
                    e.clone(),
                    if (mask >> j) & 1 == 1 { rg.max } else { rg.min },
                )
            })
            .collect();
        best = best.max(func(&f.comp(&w).unwrap()).unwrap());
    }
    assert!((res.worst.unwrap() - best).abs() < 1e-12);
    // contribution by difference, gradient by central difference
    let co = &res.impurities["Co"];
    let v0 = func(&f.comp(&with_weight(&f.nominal(), "Co", 0.0)).unwrap()).unwrap();
    assert!((co.contribution_nominal.unwrap() - (res.nominal.unwrap() - v0)).abs() < 1e-12);
    assert!(co.gradient.unwrap() > 0.0);
    // a limit is found by bisection and lands on the limit
    let lim = co.others_nominal.clone().unwrap();
    assert_eq!(lim.status, "limit");
    let mut w = f.nominal();
    w.insert("Co".into(), lim.value.unwrap());
    assert!((func(&f.comp(&w).unwrap()).unwrap() - 80.0).abs() < 1e-6);
    // Al does not enter the function
    assert_eq!(
        res.impurities["Al"].others_nominal.as_ref().unwrap().status,
        NO_RESPONSE
    );
}

#[test]
fn ranking_orders_by_contribution_and_puts_missing_last() {
    let f = frame();
    let rv = r();
    let res = analyse_scalar(
        &f,
        &Evaluator::Linear {
            r: &rv,
            offset: 0.0,
        },
        None,
    )
    .unwrap();
    // Nb: 0.001 * 19.9999 ; Co: 0.0005 * 9.9999 ; Al negative
    assert_eq!(ranking(&res), vec!["Nb", "Co", "Al"]);
    let mut cut = res.clone();
    cut.impurities.get_mut("Nb").unwrap().contribution_nominal = None;
    assert_eq!(ranking(&cut), vec!["Co", "Al", "Nb"]);
}

#[test]
fn top_nuclides_are_the_largest_shares_of_the_contributions_sign() {
    let parts: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::from([
        ("Fe".into(), m(&[("Mn54", 1.0), ("Fe55", 5.0)])),
        (
            "Nb".into(),
            m(&[
                ("Nb94", 50.0),
                ("Mn54", 3.0),
                ("Nb92", 10.0),
                ("Zr95", 7.0),
                ("Fe55", 1.0),
            ]),
        ),
    ]);
    let top = top_linear(&parts, "Fe", "Nb", 100.0, false);
    let names: Vec<&str> = top.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, vec!["Nb94", "Nb92", "Zr95"]);
    assert!((top[0].1 - 50.0).abs() < 1e-12);
    // Mn54 gains 2, Fe55 loses 4 (excluded)
    let all = top_linear(&parts, "Fe", "Nb", 1.0, false);
    assert!(all.iter().all(|(n, _)| n != "Fe55"));
    // A negative contribution is explained by the shares it removes, largest magnitude first.
    let lost = top_linear(&parts, "Nb", "Fe", 100.0, true);
    let names: Vec<&str> = lost.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, vec!["Nb94", "Nb92", "Zr95"]);
    assert!((lost[0].1 + 50.0).abs() < 1e-12);
}

#[test]
fn worst_class_from_maximised_sums() {
    let pass = |x: f64| SumCheck {
        normalized_sum: x,
        strict: true,
    };
    // A passes both: class A
    assert_eq!(
        class_of_checks(&[
            [pass(0.5), pass(0.5)],
            [pass(0.5), pass(0.5)],
            [pass(0.5), pass(0.5)]
        ]),
        WasteClass::A
    );
    // Table 1 normalized for A/B at 0.1 fails A, passes B
    assert_eq!(
        class_of_checks(&[
            [pass(1.5), pass(0.5)],
            [pass(0.9), pass(0.5)],
            [pass(0.09), pass(0.5)]
        ]),
        WasteClass::B
    );
    // Table 2 column 2 over: B fails, C passes
    assert_eq!(
        class_of_checks(&[
            [pass(0.5), pass(2.0)],
            [pass(0.5), pass(1.2)],
            [pass(0.05), pass(0.4)]
        ]),
        WasteClass::C
    );
    // everything over
    assert_eq!(
        class_of_checks(&[
            [pass(5.0), pass(5.0)],
            [pass(5.0), pass(5.0)],
            [pass(5.0), pass(5.0)]
        ]),
        WasteClass::AboveClassC
    );
    // a sum of exactly 1 passes for a single nuclide and fails for a mixture
    let single = SumCheck {
        normalized_sum: 1.0,
        strict: false,
    };
    let mixture = SumCheck {
        normalized_sum: 1.0,
        strict: true,
    };
    assert!(single.passes() && !mixture.passes());
    let low = pass(0.1);
    assert_eq!(
        class_of_checks(&[[single, low], [low, low], [low, low]]),
        WasteClass::A
    );
    assert_eq!(
        class_of_checks(&[[mixture, low], [low, low], [low, low]]),
        WasteClass::B
    );
    // the class is non-decreasing in every sum
    let sums = [0.05, 0.5, 0.99, 1.5, 12.0];
    let mut last = 0u8;
    for s in sums {
        let c = class_of_checks(&[
            [pass(s * 10.0), pass(s)],
            [pass(s * 10.0), pass(s / 2.0)],
            [pass(s), pass(s / 4.0)],
        ]);
        assert!(class_rank(c) >= last);
        last = class_rank(c);
    }
}

#[test]
fn composition_frame_fills_the_balance_and_drops_zeros() {
    let f = frame();
    let c = f.comp(&m(&[("Co", 0.0), ("Nb", 0.5)])).unwrap();
    assert!(!c.contains_key("Co"));
    assert!((c.values().sum::<f64>() - 100.0).abs() < 1e-12);
    assert!((c["Fe"] - 98.5).abs() < 1e-12);
    assert!(f.comp(&m(&[("Nb", 99.5)])).is_err());
    // the balance may be exhausted exactly
    let g = f.comp(&m(&[("Nb", 99.0)])).unwrap();
    assert!(!g.contains_key("Fe"));
}

#[test]
fn tightest_picks_the_smallest_limit_and_blocking_status() {
    let lims = [
        (1u64, Limit::found(0.5)),
        (2, Limit::found(0.2)),
        (3, Limit::none(NO_RESPONSE, "")),
    ];
    let v = tightest(lims.iter().map(|(k, l)| (*k, l)), "wt_pct");
    assert_eq!(v["wt_pct"], json!(0.2));
    assert_eq!(v["step"], json!(2));
    let blocked = [(1u64, Limit::found(0.5)), (2, Limit::none(INFEASIBLE, ""))];
    let v = tightest(blocked.iter().map(|(k, l)| (*k, l)), "wt_pct");
    assert_eq!(v["status"], json!(INFEASIBLE));
    assert_eq!(v["step"], json!(2));
    let none = [(1u64, Limit::none(NO_RESPONSE, ""))];
    assert_eq!(
        tightest(none.iter().map(|(k, l)| (*k, l)), "wt_pct")["status"],
        json!(NO_RESPONSE)
    );
}

#[test]
fn rel_dev_is_symmetric_and_zero_safe() {
    assert_eq!(rel_dev(0.0, 0.0), 0.0);
    assert!((rel_dev(1.0, 1.0 + 1e-8) - 1e-8).abs() < 1e-12);
    assert_eq!(rel_dev(1.0, 2.0), rel_dev(2.0, 1.0));
}

#[test]
fn the_summary_line_names_the_sample_checks_and_what_missed() {
    let mut doc = json!({
        "element_solves": [1, 2, 3],
        "targets": [{}, {}],
        "verification": {"verified": true, "max_rel_dev": 2e-15},
    });
    assert_eq!(
        summary_line(&doc, "out.json"),
        "impurities: 3 element solves, 2 targets, verification passed (max rel dev 2e-15) -> out.json",
        "a screen without bounds keeps its line"
    );
    doc["uncertainty"] = json!({"order_statistic": {"n": 72}});
    doc["verification"]["uncertainty"] =
        json!({"max_rel_dev": 3e-15, "points": [{"pass": true}, {"pass": true}]});
    assert_eq!(
        summary_line(&doc, "out.json"),
        "impurities: 3 element solves × 72 samples, 2 targets, verification passed (max rel dev 2e-15; \
         samples behind the bounds: 2 points, max rel dev 3e-15) -> out.json"
    );
    doc["verification"]["verified"] = json!(false);
    doc["verification"]["uncertainty"] =
        json!({"max_rel_dev": 1.0, "points": [{"pass": true}, {"pass": false}]});
    assert_eq!(
        summary_line(&doc, "out.json"),
        "impurities: 3 element solves × 72 samples, 2 targets, verification FAILED (max rel dev 2e-15; \
         samples behind the bounds: 1 of 2 points missed, max rel dev 1.0) -> out.json",
        "a miss in the samples is named, not hidden behind the nominal deviation"
    );
}

#[test]
fn value_floor_absorbs_only_noise_below_it() {
    // Within the tolerance nothing changes, whatever the floor.
    assert_eq!(
        value_dev(1.0, 1.0 + 1e-8, 5.0),
        (rel_dev(1.0, 1.0 + 1e-8), None)
    );
    // A nuclide far below the numerical floor, zeroed in the solve, against an endpoint at 0.1.
    assert_eq!(value_dev(2.08e-162, 0.0, 1e-13), (0.0, Some(1.0)));
    // A difference beyond the floor still fails, by what is left after it.
    let (dev, raw) = value_dev(1.0, 0.5, 0.1);
    assert!((dev - 0.4).abs() < 1e-12 && raw == Some(0.5));
    assert_eq!(value_dev(1.0, 0.5, 0.0), (0.5, None));
}

#[test]
fn composition_keys_distinguish_weights() {
    let a = m(&[("Fe", 99.0), ("Co", 1.0)]);
    let b = m(&[("Fe", 99.0), ("Co", 1.0 + 1e-15)]);
    assert_eq!(comp_key(&a), comp_key(&a.clone()));
    assert_ne!(comp_key(&a), comp_key(&b));
}
