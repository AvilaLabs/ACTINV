//! Tests for the PURR-equivalent shielding pipeline.

use super::*;
use crate::resonance;

/// A Lorentzian of half-width 3e-6 inside a 9e-3 interval (the shape of
/// a sub-eV resonance in a wide R-matrix pad window) is out of reach at
/// the old depth of 8 and converges under the current cap.
#[test]
fn adaptive_quadrature_resolves_narrow_peak_beyond_old_depth() {
    let (c, g) = (0.0031_f64, 3.0e-6_f64);
    let f = |x: f64| -> Result<Vec<f64>, String> { Ok(vec![g / ((x - c) * (x - c) + g * g)]) };
    let (lo, hi) = (0.0, 0.009);
    assert!(adaptive_integrate(&f, lo, hi, 1, &[0], 8).is_err());
    let got = adaptive_integrate(&f, lo, hi, 1, &[0], RESOLVED_QUAD_MAX_DEPTH).unwrap()[0];
    let exact = ((hi - c) / g).atan() - ((lo - c) / g).atan();
    assert!((got - exact).abs() <= 1e-3 * exact, "{got} vs {exact}");
}

#[test]
fn stratified_draws_are_a_fixed_permutation_of_the_quantile_grid() {
    let mut stream = Stratified::new(3, 1, 2);
    let mut seen = vec![false; NSTRAT];
    for _ in 0..NSTRAT {
        let u = stream.draw();
        assert!(u > 0.0 && u < 1.0);
        let cell = (u * NSTRAT as f64) as usize;
        assert!(!seen[cell], "quantile cell {cell} drawn twice");
        seen[cell] = true;
    }
    assert!(seen.iter().all(|&v| v));
    // Deterministic: a fresh stream reproduces the same sequence.
    let mut again = Stratified::new(3, 1, 2);
    assert_eq!(stream.draw(), again.draw());
}

#[test]
fn stratified_streams_differ_by_purpose() {
    let mut a = Stratified::new(0, 0, 0);
    let mut b = Stratified::new(0, 0, 1);
    assert_ne!(a.draw(), b.draw());
}

#[test]
fn uw2_asymptotic_matches_c1_over_x2() {
    // Deep wing: rew -> y*c1/(x^2+y^2), aimw -> x*c1/(x^2+y^2).
    let (rew, aimw) = uw2(200.0, 0.3);
    let expect_re = 0.3 * 0.5641895835 / (200.0 * 200.0 + 0.09);
    assert!((rew - expect_re).abs() / expect_re < 1e-4);
    assert!(aimw > 0.0);
    // Symmetry: real part even in x, imaginary odd.
    let (rew_neg, aimw_neg) = uw2(-200.0, 0.3);
    assert_eq!(rew, rew_neg);
    assert_eq!(aimw, -aimw_neg);
}

#[test]
fn gnrx_identity_consistent_widths() {
    // Constant widths (dof=0 on all) reduce to the plain ratio.
    // galpha/(galpha+gamma) via id=2: sum w*x/(gn*x+gg) with the x draws
    // collapsing is not exact, but the ratio must stay inside (0,1).
    let s = gnrx(1.0, 0.0, 1.0, 1, 0, 0, 0.0, 2);
    assert!(s > 0.0 && s < 1.0);
    // The fluctuation moment falls as the neutron width dominates: a
    // larger mean gn suppresses the capture share.
    let s_hi = gnrx(1.0e6, 0.0, 1.0, 1, 0, 0, 0.0, 2);
    assert!(s_hi < s);
}

#[test]
fn shield_node_uncovered_has_no_sigf() {
    // A node outside every unresolved range carries no table.
    let node = ShieldNode {
        energy_ev: 1.0,
        covered: false,
        sigma_p_b: 0.0,
        infinite_dilution_b: [1.0; 4],
        sigf: None,
        ptable: None,
        sigf_direct: None,
        mean_unshielded: [0.0; 4],
        ladder_sigma_percent: [0.0; 4],
        ladder_count: 0,
        resonances_per_ladder: 0,
    };
    assert!(node.sigf.is_none());
}

fn bw_range(energy: f64, neutron_w: f64, capture_w: f64) -> ResonanceRange {
    ResonanceRange {
        energy_min: energy * 0.5,
        energy_max: energy * 2.0,
        lru: 1,
        lrf: 2,
        naps: 0,
        scattering_radius: None,
        data: RangeData::BreitWigner(resonance::LegacyResolved {
            spin: 0.5,
            ap: 6.0e-15,
            groups: vec![resonance::LegacyLGroup {
                awri: 55.0,
                apl: 0.0,
                qx: 0.0,
                l: 0,
                lrx: 0,
                resonances: vec![resonance::LegacyResonance {
                    energy,
                    spin: 1.0,
                    total: neutron_w + capture_w,
                    neutron: neutron_w,
                    capture: capture_w,
                    fission_a: 0.0,
                    fission_b: 0.0,
                }],
            }],
        }),
    }
}

#[test]
fn resolved_quadrature_captures_narrow_resonance() {
    // A resonance 2 orders narrower than the segment width must not be
    // stepped over: knot-seeded adaptive quadrature recovers the peak's
    // contribution where a plain fixed subdivision would miss it.
    let range = bw_range(1000.0, 0.5, 0.5);
    let ranges = [&range];
    let seg = resolved_segment_moments(
        &ResolvedXs::Exact(&ranges),
        &ranges,
        500.0,
        2000.0,
        &[1.0e10, 1.0],
    )
    .expect("segment moments");
    assert!(seg.inf[3] > 0.0, "capture moment vanished: {:?}", seg.inf);
    // The capture integral must be dominated by the peak: compare
    // against the two-sided Breit-Wigner estimate
    // ∫σγ dlnE ≈ σγ_peak · Γ / (2 E0) · π for a narrow line.
    let xs = resolved_pointwise(&[&range], 1000.0).expect("peak xs");
    let peak_g = xs.capture;
    let rough = peak_g * (0.5 + 0.5) / (2.0 * 1000.0) * std::f64::consts::PI;
    assert!(
        seg.inf[3] > 0.2 * rough && seg.inf[3] < 5.0 * rough,
        "capture integral {} far from BW estimate {rough}",
        seg.inf[3]
    );
    // Escape weight suppresses the line at small σ0: w(σ0=1) << w(σ0=1e10).
    assert!(seg.w[1] < seg.w[0]);
    assert!(seg.w[1] > 0.0 && seg.xw[3][1] > 0.0);
    // Determinism: repeating the integration is bit-identical.
    let again = resolved_segment_moments(
        &ResolvedXs::Exact(&ranges),
        &ranges,
        500.0,
        2000.0,
        &[1.0e10, 1.0],
    )
    .unwrap();
    assert_eq!(seg.inf, again.inf);
    assert_eq!(seg.w, again.w);
}

#[test]
fn resolved_segment_moments_empty_outside_ranges() {
    // A segment disjoint from every range integrates to zero, never to
    // a fabricated background.
    let range = bw_range(1000.0, 0.5, 0.5);
    let ranges = [&range];
    let res = resolved_segment_moments(
        &ResolvedXs::Exact(&ranges),
        &ranges,
        4000.0,
        8000.0,
        &[1.0e10],
    );
    assert!(res.is_err() || res.unwrap().inf.iter().all(|v| *v == 0.0));
}

#[test]
fn knots_merge_overlapping_windows() {
    let range = bw_range(1000.0, 0.5, 0.5);
    let knots = resolved_knots(&range);
    assert!(!knots.is_empty());
    // Window edges around the resonance, sorted ascending.
    assert!(knots.iter().any(|&k| k < 1000.0));
    assert!(knots.iter().any(|&k| k > 1000.0));
    let mut sorted = knots.clone();
    sorted.sort_by(f64::total_cmp);
    assert_eq!(knots, sorted);
}

// ---------------------------------------------------------------------------
// Group collapse and the per-evaluation driver on hand-built inputs.
// ---------------------------------------------------------------------------

use crate::activation::{Evaluation, Projectile, TargetMetadata};
use crate::groups::{GroupStructure, Tabulated};
use std::collections::{BTreeMap, BTreeSet};

fn shield_near(actual: f64, expected: f64, relative: f64) -> bool {
    (actual - expected).abs() <= relative * expected.abs()
}

/// An evaluation whose MF=3 total/elastic/fission/capture sections are the constants in `backgrounds`.
fn flat_evaluation(
    resonance: Option<resonance::ResonanceEvaluation>,
    backgrounds: [f64; 4],
) -> Evaluation {
    let mut mf3 = BTreeMap::new();
    for (mt, value) in [1, 2, 18, 102].into_iter().zip(backgrounds) {
        mf3.insert(
            mt,
            Tabulated {
                interpolation: vec![(2, 2)],
                x: vec![1.0, 1.0e6],
                y: vec![value, value],
            },
        );
    }
    Evaluation {
        metadata: TargetMetadata {
            mat: 2631,
            za: 26056,
            awr: 55.0,
            elis_ev: 0.0,
            lis: 0,
            liso: 0,
            awi: 1.0,
            nsub: 10,
            projectile: Projectile::Neutron,
            evaluation_temperature_k: 293.6,
        },
        mf2_sections: BTreeSet::new(),
        resonance,
        mf3,
        mf6: BTreeMap::new(),
        mf8: BTreeMap::new(),
        mf9: BTreeMap::new(),
        mf10: BTreeMap::new(),
    }
}

fn collapse_node(
    energy: f64,
    covered: bool,
    sigma_p: f64,
    inf: [f64; 4],
    shielded_scale: f64,
) -> ShieldNode {
    // sigma0 = [1e10, 10], one temperature: the dilute column is the infinite-dilution value.
    let sigf = (0..4)
        .map(|c| vec![vec![inf[c]], vec![inf[c] * shielded_scale]])
        .collect();
    ShieldNode {
        energy_ev: energy,
        covered,
        sigma_p_b: sigma_p,
        infinite_dilution_b: inf,
        sigf: Some(sigf),
        ptable: None,
        sigf_direct: None,
        mean_unshielded: [0.0; 4],
        ladder_sigma_percent: [0.0; 4],
        ladder_count: 0,
        resonances_per_ladder: 0,
    }
}

#[test]
fn group_collapse_averages_nodes_and_folds_in_the_background() {
    let sig0 = [1.0e10, 10.0];
    let temps = [300.0];
    let background = [8.0, 5.0, 0.5, 2.0];
    let eval = flat_evaluation(None, background);
    let inf = [[10.0, 6.0, 1.0, 3.0], [20.0, 12.0, 2.0, 6.0]];
    let (sigma_p, scale) = ([4.0, 2.0], [0.5, 0.25]);
    // The node at 500 eV is flagged uncovered and must not enter the segment mean.
    let nodes = [
        collapse_node(100.0, true, sigma_p[0], inf[0], scale[0]),
        collapse_node(500.0, false, 1.0e6, [1.0e6; 4], 0.1),
        collapse_node(1000.0, true, sigma_p[1], inf[1], scale[1]),
    ];
    let structure = GroupStructure {
        name: "collapse-test".into(),
        boundaries_ev: vec![1.0, 10.0, 1000.0, 1.0e5],
    };
    let out = collapse_to_groups(
        &nodes,
        &[(100.0, 1000.0)],
        &[],
        &structure,
        &sig0,
        &temps,
        &eval,
    )
    .unwrap();
    // Only [10, 1000] meets the unresolved range [100, 1000] over a finite width.
    assert_eq!(out.len(), 1);
    let group = &out[0];
    assert_eq!(group.group, 1);
    assert!(shield_near(group.overlap_fraction, 0.5, 1e-13));
    assert_eq!(group.resolved_overlap_fraction, 0.0);
    // The nodes sit on the segment edges, so each segment mean is the plain average of the two.
    let mean = |a: f64, b: f64| 0.5 * (a + b);
    assert!(shield_near(
        group.sigma_p_b,
        mean(sigma_p[0], sigma_p[1]),
        1e-13
    ));
    let weight = |node: usize, s0: f64| s0 / (s0 + inf[node][0]);
    let weight_mean = mean(weight(0, 10.0), weight(1, 10.0));
    let w_rest = 10.0 / (10.0 + background[0]);
    assert!(shield_near(group.weight_mean[1][0], weight_mean, 1e-13));
    for c in 0..4 {
        let dilute = mean(inf[0][c], inf[1][c]);
        let shielded = mean(inf[0][c] * scale[0], inf[1][c] * scale[1]);
        let unshielded = 0.5 * dilute + 0.5 * background[c];
        assert!(
            shield_near(group.infinite_dilution_b[c], dilute, 1e-13),
            "c={c}"
        );
        assert!(
            shield_near(group.background_b[c], background[c], 1e-13),
            "c={c}"
        );
        assert!(
            shield_near(group.shielded_b[c][0][0], dilute, 1e-13),
            "c={c}"
        );
        assert!(
            shield_near(group.shielded_b[c][1][0], shielded, 1e-13),
            "c={c}"
        );
        assert!(shield_near(group.factors[c][0][0], 1.0, 1e-13), "c={c}");
        assert!(
            shield_near(group.factors[c][1][0], shielded / dilute, 1e-13),
            "c={c}"
        );
        // Full-group values: covered half at the node means, uncovered half at the smooth background.
        assert!(
            shield_near(group.group_unshielded_b[c], unshielded, 1e-13),
            "c={c}"
        );
        assert!(
            shield_near(group.group_shielded_b[c][0][0], unshielded, 1e-13),
            "c={c}"
        );
        assert_eq!(group.group_factors[c][0][0], 1.0);
        let xw = mean(inf[0][c] * weight(0, 10.0), inf[1][c] * weight(1, 10.0));
        let expected = (xw + background[c] * w_rest) / (weight_mean + w_rest);
        assert!(
            shield_near(group.group_shielded_b[c][1][0], expected, 1e-13),
            "c={c}"
        );
        assert!(
            shield_near(group.group_factors[c][1][0], expected / unshielded, 1e-13),
            "c={c}"
        );
    }
}

fn unresolved_test_range() -> ResonanceRange {
    ResonanceRange {
        energy_min: 10.0,
        energy_max: 20.0,
        lru: 2,
        lrf: 2,
        naps: 1,
        scattering_radius: None,
        data: RangeData::Unresolved(resonance::Unresolved {
            spin: 0.5,
            ap: 0.5,
            add_to_background: true,
            case: resonance::UnresolvedCase::C,
            sequences: vec![resonance::UnresolvedSequence {
                awri: 100.0,
                l: 0,
                spin: 0.5,
                interpolation: 2,
                competitive_dof: 1,
                neutron_dof: 1,
                fission_dof: 1,
                points: vec![
                    resonance::UnresolvedPoint {
                        energy: Some(10.0),
                        spacing: 1.0,
                        competitive: 0.2,
                        neutron: 0.02,
                        capture: 0.1,
                        fission: 0.3,
                    },
                    resonance::UnresolvedPoint {
                        energy: Some(20.0),
                        spacing: 5.0,
                        competitive: 2.0,
                        neutron: 0.5,
                        capture: 3.0,
                        fission: 1.0,
                    },
                ],
            }],
            interpolation_energies: vec![10.0, 20.0],
        }),
    }
}

fn single_range_resonances(range: ResonanceRange) -> resonance::ResonanceEvaluation {
    resonance::ResonanceEvaluation {
        za: 26056,
        awr: 55.0,
        isotopes: vec![resonance::ResonanceIsotope {
            zai: 26056,
            abundance: 1.0,
            fission_widths: false,
            ranges: vec![range],
        }],
    }
}

#[test]
fn shield_evaluation_builds_consistent_nodes() {
    let sig0 = [1.0e10, 10.0];
    let temps = [300.0];
    let ladders = 4;
    let background = [8.0, 5.0, 0.5, 2.0];
    // Without resonance data, or with only a resolved range, there is nothing to shield.
    let none = flat_evaluation(None, background);
    assert!(shield_evaluation(&none, &sig0, &temps, ladders)
        .unwrap()
        .is_empty());
    let resolved = flat_evaluation(
        Some(single_range_resonances(bw_range(1000.0, 0.5, 0.5))),
        background,
    );
    assert!(shield_evaluation(&resolved, &sig0, &temps, ladders)
        .unwrap()
        .is_empty());

    let eval = flat_evaluation(
        Some(single_range_resonances(unresolved_test_range())),
        background,
    );
    let nodes = shield_evaluation(&eval, &sig0, &temps, ladders).unwrap();
    assert!(!nodes.is_empty());
    assert!(nodes
        .windows(2)
        .all(|pair| pair[0].energy_ev < pair[1].energy_ev));
    let mut shielded_nodes = 0;
    for node in &nodes {
        let Some(sigf) = &node.sigf else {
            // Outside the unresolved parameters only the smooth MF=3 background remains.
            assert_eq!(node.ladder_count, 0);
            assert_eq!(node.infinite_dilution_b, background);
            continue;
        };
        shielded_nodes += 1;
        assert!(node.covered);
        assert_eq!(node.ladder_count, ladders);
        assert!(node.resonances_per_ladder > 0);
        assert!(node.sigma_p_b > 0.0);
        // Channels: total, elastic, fission, capture and the P1-weighted total.
        assert_eq!(sigf.len(), 5);
        assert!(sigf
            .iter()
            .all(|channel| channel.len() == 2 && channel[0].len() == 1));
        assert_eq!(node.ptable.as_ref().map(Vec::len), Some(1));
        assert_eq!(node.sigf_direct.as_ref().map(Vec::len), Some(5));
        // total = elastic + fission + capture + (background total - background partials).
        let inf = node.infinite_dilution_b;
        let residual = inf[0] - inf[1] - inf[2] - inf[3];
        assert!(
            (residual - 0.5).abs() <= 1e-9 * inf[0],
            "residual {residual}"
        );
        assert!(inf[1] > background[1] && inf[3] > background[3]);
        // Shielding can only lower the total cross section as sigma0 falls.
        assert!(sigf[0][1][0] <= sigf[0][0][0] * (1.0 + 1e-9));
    }
    assert!(shielded_nodes > 0);
}
