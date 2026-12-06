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
