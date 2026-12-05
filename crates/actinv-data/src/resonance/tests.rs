//! Unit tests for resonance parsing and reconstruction.

use super::*;

fn breit_wigner_range(reported_total: f64) -> ResonanceRange {
    ResonanceRange {
        energy_min: 1.0,
        energy_max: 100.0,
        lru: 1,
        lrf: 2,
        naps: 1,
        scattering_radius: None,
        data: RangeData::BreitWigner(LegacyResolved {
            spin: 0.5,
            ap: 0.5,
            groups: vec![LegacyLGroup {
                awri: 100.0,
                apl: 0.0,
                qx: 0.0,
                l: 0,
                lrx: 0,
                resonances: vec![LegacyResonance {
                    energy: 10.0,
                    spin: 0.5,
                    total: reported_total,
                    neutron: 0.1,
                    capture: 0.5,
                    fission_a: 0.01,
                    fission_b: 0.0,
                }],
            }],
        }),
    }
}

#[test]
fn resolved_naps_outside_the_defined_set_fails_closed() {
    let mut range = breit_wigner_range(0.61);
    // p-wave: for l = 0 the channel radius cancels in the penetrability ratio.
    if let RangeData::BreitWigner(resolved) = &mut range.data {
        resolved.groups[0].l = 1;
    }
    let naps1 = reconstruct_legacy(&range, 10.0).unwrap();
    // Any other value used to fall through to the NAPS=0 computed radius.
    range.naps = 3;
    assert!(reconstruct_legacy(&range, 10.0)
        .unwrap_err()
        .contains("NAPS=3"));
    // NAPS=2 is defined only with an energy-dependent radius.
    range.naps = 2;
    assert!(reconstruct_legacy(&range, 10.0)
        .unwrap_err()
        .contains("NRO=1"));
    // With AP(E) equal to the CONT radius, NAPS=2 reproduces NAPS=1 exactly.
    range.scattering_radius = Some(Tabulated {
        interpolation: vec![(2, 2)],
        x: vec![1.0, 100.0],
        y: vec![0.5, 0.5],
    });
    assert_eq!(reconstruct_legacy(&range, 10.0).unwrap(), naps1);
    // NAPS=0 takes the computed channel radius instead of AP.
    range.naps = 0;
    range.scattering_radius = None;
    assert_ne!(reconstruct_legacy(&range, 10.0).unwrap(), naps1);
}

#[test]
fn omitted_fission_total_is_narrowly_accepted_and_reconstructed_from_components() {
    let tendl_record = LegacyResonance {
        energy: -38.85695,
        spin: 2.5,
        total: 0.01489947,
        neutron: 0.00001556771,
        capture: 0.01488390,
        fission_a: 0.00001,
        fission_b: 0.0,
    };
    assert!(omitted_fission_total_fields(0, &tendl_record));
    validate_breit_wigner_widths(0, &tendl_record).unwrap();

    let omitted = breit_wigner_range(0.6);
    let RangeData::BreitWigner(resolved) = &omitted.data else {
        unreachable!();
    };
    let group = &resolved.groups[0];
    let resonance = &group.resonances[0];
    assert!(omitted_fission_total_width(group, resonance));
    assert_eq!(legacy_effective_total_width(group, resonance), 0.61);
    validate_breit_wigner_widths(group.lrx, resonance).unwrap();

    let corrected = breit_wigner_range(0.61);
    assert_eq!(
        reconstruct_legacy(&omitted, 10.0).unwrap(),
        reconstruct_legacy(&corrected, 10.0).unwrap()
    );
}

#[test]
fn unrelated_breit_wigner_total_mismatches_still_fail_closed() {
    let range = breit_wigner_range(0.59);
    let RangeData::BreitWigner(resolved) = &range.data else {
        unreachable!();
    };
    let resonance = &resolved.groups[0].resonances[0];
    assert!(!omitted_fission_total_width(&resolved.groups[0], resonance));
    assert!(validate_breit_wigner_widths(0, resonance).is_err());
}

#[test]
fn undeclared_competitive_width_is_accepted_and_reconstructed() {
    // TENDL-2017-era convention: LRX=0 with GT exceeding GN+GG+GF. The
    // excess is the competitive width — it must appear in the denominator
    // and the competitive channel, exactly as declared LRX behaves.
    let range = breit_wigner_range(0.7);
    let RangeData::BreitWigner(resolved) = &range.data else {
        unreachable!();
    };
    let group = &resolved.groups[0];
    let resonance = &group.resonances[0];
    assert!(undeclared_competitive_width_fields(0, resonance));
    validate_breit_wigner_widths(group.lrx, resonance).unwrap();
    assert_eq!(legacy_effective_total_width(group, resonance), 0.7);
    // Declared-LRX and undeclared records with identical widths must
    // reconstruct identically.
    let mut declared = breit_wigner_range(0.7);
    if let RangeData::BreitWigner(resolved) = &mut declared.data {
        resolved.groups[0].lrx = 1;
    }
    assert_eq!(
        reconstruct_legacy(&range, 10.0).unwrap(),
        reconstruct_legacy(&declared, 10.0).unwrap()
    );
}

#[test]
fn reich_moore_far_tail_capture_avoids_total_elastic_cancellation() {
    let energy = 1e-5;
    let group = LegacyLGroup {
        awri: 100.0,
        apl: 0.5,
        qx: 0.0,
        l: 0,
        lrx: 0,
        resonances: vec![LegacyResonance {
            energy: -1e6,
            spin: 0.5,
            total: 0.0,
            neutron: 1e6,
            capture: 1e-10,
            fission_a: 0.0,
            fission_b: 0.0,
        }],
    };
    let range = ResonanceRange {
        energy_min: energy,
        energy_max: 1.0,
        lru: 1,
        lrf: 3,
        naps: 1,
        scattering_radius: None,
        data: RangeData::ReichMoore(LegacyResolved {
            spin: 0.5,
            ap: 0.5,
            groups: vec![group.clone()],
        }),
    };
    let actual = reconstruct_legacy(&range, energy).unwrap().capture;

    let wave = K_WAVE * group.awri / (group.awri + 1.0) * energy.sqrt();
    let resonance_wave = K_WAVE * group.awri / (group.awri + 1.0) * 1e6_f64.sqrt();
    let neutron = group.resonances[0].neutron * wave / resonance_wave;
    let denominator = Complex64::new(-1e6 - energy, -0.5e-10);
    let k_matrix = 0.5 * neutron / denominator;
    let collision_denominator = Complex64::new(1.0, 0.0) - Complex64::i() * k_matrix;
    let pi_over_k2 = std::f64::consts::PI / wave.powi(2);
    let expected = 4.0 * pi_over_k2 * 0.5 * k_matrix.im / collision_denominator.norm_sqr();
    assert!(actual > 0.0);
    assert!((actual - expected).abs() <= 2e-14 * expected);

    let w = Complex64::new(1.0, 0.0) / collision_denominator;
    let collision =
        Complex64::from_polar(1.0, -2.0 * wave * 0.5) * (2.0 * w - Complex64::new(1.0, 0.0));
    let total = 2.0 * pi_over_k2 * 0.5 * (1.0 - collision.re);
    let elastic = pi_over_k2 * 0.5 * (Complex64::new(1.0, 0.0) - collision).norm_sqr();
    let cancelled = total - elastic;
    assert!((cancelled - expected).abs() > 1e-3 * expected);
}

#[test]
fn reich_moore_sign_of_j_selects_separate_channel_spin() {
    let resonance = |energy: f64, spin: f64| LegacyResonance {
        energy,
        spin,
        total: 0.0,
        neutron: 40.0,
        capture: 1.0,
        fission_a: 0.0,
        fission_b: 0.0,
    };
    let range = |resonances: Vec<LegacyResonance>| ResonanceRange {
        energy_min: 1e-5,
        energy_max: 1e4,
        lru: 1,
        lrf: 3,
        naps: 1,
        scattering_radius: None,
        data: RangeData::ReichMoore(LegacyResolved {
            spin: 2.5,
            ap: 0.43,
            groups: vec![LegacyLGroup {
                awri: 26.75,
                apl: 0.43,
                qx: 0.0,
                l: 0,
                lrx: 0,
                resonances,
            }],
        }),
    };
    let energy = 1050.0;
    let potential = reconstruct_legacy(&range(vec![]), energy).unwrap().elastic;
    let only_a = reconstruct_legacy(&range(vec![resonance(1000.0, 2.0)]), energy).unwrap();
    let only_b = reconstruct_legacy(&range(vec![resonance(1100.0, -2.0)]), energy).unwrap();
    let both = reconstruct_legacy(
        &range(vec![resonance(1000.0, 2.0), resonance(1100.0, -2.0)]),
        energy,
    )
    .unwrap();
    let merged = reconstruct_legacy(
        &range(vec![resonance(1000.0, 2.0), resonance(1100.0, 2.0)]),
        energy,
    )
    .unwrap();
    let separate = only_a.elastic + only_b.elastic - potential;
    assert!((both.elastic - separate).abs() <= 1e-12 * separate);
    assert!((both.capture - (only_a.capture + only_b.capture)).abs() <= 1e-12 * both.capture);
    assert!((merged.elastic - separate).abs() > 1e-3 * separate);
}

fn energy_dependent_unresolved_range() -> ResonanceRange {
    ResonanceRange {
        energy_min: 10.0,
        energy_max: 20.0,
        lru: 2,
        lrf: 2,
        naps: 1,
        scattering_radius: None,
        data: RangeData::Unresolved(Unresolved {
            spin: 0.5,
            ap: 0.5,
            add_to_background: true,
            case: UnresolvedCase::C,
            sequences: vec![UnresolvedSequence {
                awri: 100.0,
                l: 0,
                spin: 0.5,
                interpolation: 2,
                competitive_dof: 1,
                neutron_dof: 1,
                fission_dof: 1,
                points: vec![
                    UnresolvedPoint {
                        energy: Some(10.0),
                        spacing: 1.0,
                        competitive: 0.2,
                        neutron: 0.02,
                        capture: 0.1,
                        fission: 0.3,
                    },
                    UnresolvedPoint {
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

fn scalar_rml_range() -> ResonanceRange {
    ResonanceRange {
        energy_min: 1e-5,
        energy_max: 1e4,
        lru: 1,
        lrf: 7,
        naps: 1,
        scattering_radius: None,
        data: RangeData::RMatrixLimited(RMatrixLimited {
            reduced_widths: false,
            krm: 3,
            particle_pairs: vec![
                ParticlePair {
                    mass_a: 0.0,
                    mass_b: 56.0,
                    za: 0,
                    zb: 26,
                    spin_a: 1.0,
                    spin_b: 0.0,
                    q_value: 0.0,
                    penetrability: 0,
                    shift: 0,
                    mt: 102,
                    parity_a: 0,
                    parity_b: 1,
                },
                ParticlePair {
                    mass_a: 1.0,
                    mass_b: 55.0,
                    za: 0,
                    zb: 26,
                    spin_a: 0.5,
                    spin_b: 0.0,
                    q_value: 0.0,
                    penetrability: 1,
                    shift: 0,
                    mt: 2,
                    parity_a: 1,
                    parity_b: 1,
                },
            ],
            spin_groups: vec![SpinGroup {
                spin: 0.5,
                parity: 1.0,
                channels: vec![
                    RmlChannel {
                        pair: 0,
                        l: 0,
                        spin: 0.0,
                        boundary: 0.0,
                        effective_radius: 0.0,
                        true_radius: 0.0,
                    },
                    RmlChannel {
                        pair: 1,
                        l: 0,
                        spin: 0.5,
                        boundary: 0.0,
                        effective_radius: 0.5,
                        true_radius: 0.5,
                    },
                ],
                resonances: vec![RmlResonance {
                    energy: 1e3,
                    widths: vec![0.2, 0.4],
                }],
                backgrounds: Vec::new(),
                phase_shifts: Vec::new(),
            }],
        }),
    }
}

#[test]
fn scalar_rml_capture_matches_breit_wigner_peak() {
    let range = scalar_rml_range();
    let actual = reconstruct_rmatrix_limited(&range, 1e3).unwrap();
    let awri = 55.0;
    let wave = K_WAVE * awri / (awri + 1.0) * 1e3f64.sqrt();
    let expected = std::f64::consts::PI / (wave * wave) * (4.0 * 0.4 * 0.2 / 0.6f64.powi(2));
    assert!((actual.capture - expected).abs() <= 2e-13 * expected);
    assert_eq!(actual.fission, 0.0);
    assert_eq!(actual.competitive, 0.0);
    assert!(actual.elastic.is_finite() && actual.elastic >= 0.0);
}

#[test]
fn rml_eliminated_capture_sums_levels_incoherently() {
    // One s-wave neutron channel, three levels (one bound). Reich-Moore
    // capture is (pi/k^2) g 4P sum_l (Gg_l/2) |alpha_l gamma_l / (1 - L R)|^2
    // with alpha_l = 1/(E_l - E - i Gg_l/2), R = sum_l alpha_l gamma_l^2 and
    // L = iP: no cross terms between levels. A coherent photon amplitude
    // sum_l sqrt(Gg_l/2) alpha_l gamma_l agreed for one level but gave
    // ENDF/B-VIII.1 Cu-63 2.44 b at thermal against NJOY's 4.48 b.
    let mut range = scalar_rml_range();
    let levels = [(-300.0, 0.3, 0.6), (1e3, 0.2, 0.4), (2.5e3, 0.25, 1.5)];
    let RangeData::RMatrixLimited(rml) = &mut range.data else {
        unreachable!()
    };
    rml.spin_groups[0].resonances = levels
        .iter()
        .map(|&(energy, capture, neutron)| RmlResonance {
            energy,
            widths: vec![capture, neutron],
        })
        .collect();
    let awri = 55.0;
    let wave = |energy: f64| K_WAVE * awri / (awri + 1.0) * energy.abs().sqrt();
    let radius = 0.5;
    let mut discriminated = false;
    for energy in [0.0253, 100.0, 600.0, 1e3, 1.7e3, 2.5e3, 5e3] {
        let p = wave(energy) * radius;
        let terms: Vec<(f64, Complex64)> = levels
            .iter()
            .map(|&(level, capture, neutron)| {
                let gamma = (neutron / (2.0 * wave(level) * radius)).sqrt();
                let alpha = Complex64::new(level - energy, -0.5 * capture).inv();
                (0.5 * capture, alpha * gamma)
            })
            .collect();
        let r: Complex64 = levels
            .iter()
            .zip(&terms)
            .map(|(&(level, _, neutron), (_, amplitude))| {
                amplitude * (neutron / (2.0 * wave(level) * radius)).sqrt()
            })
            .sum();
        let denominator = Complex64::new(1.0, 0.0) - Complex64::new(0.0, p) * r;
        let scale = std::f64::consts::PI / (wave(energy) * wave(energy));
        let incoherent = scale
            * 4.0
            * p
            * terms
                .iter()
                .map(|(half, amplitude)| half * (amplitude / denominator).norm_sqr())
                .sum::<f64>();
        let coherent = scale
            * 4.0
            * p
            * (terms
                .iter()
                .map(|(half, amplitude)| half.sqrt() * amplitude)
                .sum::<Complex64>()
                / denominator)
                .norm_sqr();
        let actual = reconstruct_rmatrix_limited(&range, energy).unwrap().capture;
        assert!(
            (actual - incoherent).abs() <= 1e-9 * incoherent,
            "E={energy}: capture {actual} against Reich-Moore {incoherent}"
        );
        discriminated |= (coherent - incoherent).abs() > 0.1 * incoherent;
    }
    assert!(discriminated, "fixture must separate the coherent form");
}

fn width_pair(mass_a: f64, mass_b: f64, q_value: f64, penetrability: i32, mt: i32) -> ParticlePair {
    ParticlePair {
        mass_a,
        mass_b,
        za: 0,
        zb: 26,
        spin_a: if mt == 2 { 0.5 } else { 0.0 },
        // ENDF-6 encodes parity in the sign; the target spin is 3/2.
        spin_b: if mt == 2 { -1.5 } else { 0.0 },
        q_value,
        penetrability,
        shift: 0,
        mt,
        parity_a: 1,
        parity_b: 1,
    }
}

fn width_channel(pair: usize, l: i32, radius: f64) -> RmlChannel {
    RmlChannel {
        pair,
        l,
        spin: 0.0,
        boundary: 0.0,
        effective_radius: radius,
        true_radius: radius,
    }
}

/// Capture, neutron (l=1), fission and an inelastic pair opening at
/// 2000*56/55 eV, one spin group of |J|=2.
fn width_fixture(reduced_widths: bool, resonances: Vec<RmlResonance>) -> RMatrixLimited {
    RMatrixLimited {
        reduced_widths,
        krm: 3,
        particle_pairs: vec![
            width_pair(0.0, 56.0, 0.0, 0, 102),
            width_pair(1.0, 55.0, 0.0, 1, 2),
            width_pair(0.0, 56.0, 0.0, 0, 18),
            width_pair(1.0, 55.0, -2000.0, 1, 51),
        ],
        spin_groups: vec![SpinGroup {
            spin: -2.0,
            parity: 1.0,
            channels: vec![
                width_channel(0, 0, 0.0),
                width_channel(1, 1, 0.7),
                width_channel(2, 0, 0.0),
                width_channel(3, 1, 0.7),
            ],
            resonances,
            backgrounds: Vec::new(),
            phase_shifts: Vec::new(),
        }],
    }
}

/// Penetrability of the l=1 neutron or inelastic channel of the fixture
/// for a channel energy above its threshold, computed independently.
fn width_fixture_penetrability(channel_energy: f64) -> f64 {
    let wave = K_WAVE * 55.0 / 56.0 * channel_energy.sqrt();
    penetration_shift(1, wave * 0.7).unwrap().0
}

#[test]
fn rml_widths_classify_channels_by_particle_pair() {
    // 10 keV: every channel, the inelastic one included, is open.
    let rml = width_fixture(
        false,
        vec![RmlResonance {
            energy: 1e4,
            widths: vec![0.02, 0.4, -0.05, 0.3],
        }],
    );
    let lines = rml_resonance_widths(&rml).unwrap();
    assert_eq!(lines.len(), 1);
    let line = &lines[0];
    assert_eq!(line.energy, 1e4);
    // |J| of the group, |I| of the elastic pair, A = m_b / m_a.
    assert_eq!(line.spin, 2.0);
    assert_eq!(line.target_spin, 1.5);
    assert_eq!(line.awri, 55.0);
    // Widths are magnitudes; fission and inelastic count only in the total.
    assert_eq!(line.neutron, 0.4);
    assert_eq!(line.capture, 0.02);
    assert!((line.total - (0.02 + 0.4 + 0.05 + 0.3)).abs() < 1e-15);
}

#[test]
fn rml_widths_skip_bound_levels_and_reject_unclassifiable_pairs() {
    let rml = width_fixture(
        false,
        vec![
            RmlResonance {
                energy: -5.0,
                widths: vec![0.02, 0.4, 0.05, 0.3],
            },
            RmlResonance {
                energy: 10.0,
                widths: vec![0.02, 0.4, 0.05, 0.3],
            },
        ],
    );
    let lines = rml_resonance_widths(&rml).unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].energy, 10.0);

    let mut dangling = rml.clone();
    dangling.spin_groups[0].channels[2].pair = 9;
    let error = rml_resonance_widths(&dangling).unwrap_err();
    assert!(error.contains("particle pair 10"), "{error}");

    let mut short = rml.clone();
    short.spin_groups[0].resonances[1].widths.pop();
    assert!(rml_resonance_widths(&short).is_err());

    let mut no_neutron = rml.clone();
    no_neutron.particle_pairs[1].mt = 5;
    let error = rml_resonance_widths(&no_neutron).unwrap_err();
    assert!(error.contains("neutron entrance"), "{error}");

    let mut other_model = rml;
    other_model.krm = 2;
    assert!(rml_resonance_widths(&other_model).is_err());
}

#[test]
fn rml_reduced_amplitudes_reproduce_listed_widths() {
    // The inelastic channel opens at 2000*56/55 eV; both resonances are above it.
    let threshold = 2000.0 * 56.0 / 55.0;
    let listed = [(1e4, [0.02, 0.4, 0.05, 0.3]), (5e4, [0.03, 1.2, 0.0, 2.5])];
    let widths = width_fixture(
        false,
        listed
            .iter()
            .map(|&(energy, widths)| RmlResonance {
                energy,
                widths: widths.to_vec(),
            })
            .collect(),
    );
    let amplitudes = width_fixture(
        true,
        listed
            .iter()
            .map(|&(energy, widths)| {
                let neutron_p = width_fixture_penetrability(energy);
                let inelastic_p = width_fixture_penetrability(energy - threshold);
                RmlResonance {
                    energy,
                    // Photon and fission channels have P = 1.
                    widths: vec![
                        (widths[0] / 2.0f64).sqrt(),
                        (widths[1] / (2.0 * neutron_p)).sqrt(),
                        -(widths[2] / 2.0f64).sqrt(),
                        (widths[3] / (2.0 * inelastic_p)).sqrt(),
                    ],
                }
            })
            .collect(),
    );
    let from_widths = rml_resonance_widths(&widths).unwrap();
    let from_amplitudes = rml_resonance_widths(&amplitudes).unwrap();
    assert_eq!(from_widths.len(), from_amplitudes.len());
    for (want, got) in from_widths.iter().zip(&from_amplitudes) {
        assert_eq!((want.energy, want.spin), (got.energy, got.spin));
        assert_eq!((want.target_spin, want.awri), (got.target_spin, got.awri));
        for (w, g) in [
            (want.neutron, got.neutron),
            (want.capture, got.capture),
            (want.total, got.total),
        ] {
            assert!((w - g).abs() <= 1e-12 * w, "{w} vs {g}");
        }
    }
}

#[test]
fn rml_reduced_amplitudes_drop_channels_closed_at_the_resonance() {
    // At 1 keV the inelastic pair (threshold ~2036 eV) is closed: its
    // amplitude adds nothing to the total, whatever it lists.
    let neutron_p = width_fixture_penetrability(1e3);
    let rml = width_fixture(
        true,
        vec![RmlResonance {
            energy: 1e3,
            widths: vec![0.1, 0.2, 0.0, 5.0],
        }],
    );
    let line = &rml_resonance_widths(&rml).unwrap()[0];
    assert!((line.capture - 2.0 * 0.1 * 0.1).abs() < 1e-15);
    let neutron = 2.0 * neutron_p * 0.2 * 0.2;
    assert!((line.neutron - neutron).abs() <= 1e-12 * neutron);
    assert!((line.total - (line.capture + line.neutron)).abs() <= 1e-15);
}

#[test]
fn rml_listed_widths_drop_channels_closed_at_the_resonance() {
    // P139 Amendment A: a closed channel adds nothing under IFG=0 either.
    let rml = width_fixture(
        false,
        vec![RmlResonance {
            energy: 1e3,
            widths: vec![0.02, 0.4, 0.0, 0.3],
        }],
    );
    let line = &rml_resonance_widths(&rml).unwrap()[0];
    assert_eq!((line.capture, line.neutron), (0.02, 0.4));
    assert_eq!(line.total, 0.02 + 0.4);
}

#[test]
fn rml_eliminated_capture_tail_is_smooth_1_over_v() {
    // Eliminated capture computed as 1 - Σ|U|² cancels catastrophically
    // where capture is a tiny fraction of the open-channel flux (TENDL
    // O-16 left a ~1e-3 relative noise floor at 1e-5 eV that no
    // linearization could resolve). The direct U_γc amplitude keeps the
    // s-wave tail exactly 1/v: sigma·sqrt(E) stays constant in f64.
    let range = scalar_rml_range();
    let mut previous = f64::NAN;
    let mut worst_step = 0.0f64;
    for i in 0..200 {
        let energy = 1e-5 * (1e-3f64 / 1e-5).powf(f64::from(i) / 199.0);
        let sigma = reconstruct_rmatrix_limited(&range, energy).unwrap().capture;
        assert!(sigma.is_finite() && sigma > 0.0);
        let normalized = sigma * energy.sqrt();
        if previous.is_finite() {
            worst_step = worst_step.max(((normalized - previous) / previous).abs());
        }
        previous = normalized;
    }
    // Smooth drift across the sweep is ~2e-6 total; the cancellation
    // signature was ~1e-3 between adjacent points.
    assert!(
        worst_step < 1e-4,
        "low-energy capture tail jitter {worst_step}"
    );
}

#[test]
fn rml_channel_thresholds_report_in_range_openings() {
    // A competitive channel with Q < 0 opens at E = -Q·(ma+mb)/mb_lab —
    // a genuine sigma discontinuity the linearizer must seed, not bisect.
    let mut range = scalar_rml_range();
    if let RangeData::RMatrixLimited(rml) = &mut range.data {
        rml.particle_pairs.push(ParticlePair {
            mass_a: 1.0,
            mass_b: 55.0,
            za: 0,
            zb: 26,
            spin_a: 0.5,
            spin_b: 0.0,
            q_value: -500.0,
            penetrability: 1,
            shift: 0,
            mt: 16,
            parity_a: 1,
            parity_b: 1,
        });
        rml.spin_groups[0].channels.push(RmlChannel {
            pair: 2,
            l: 0,
            spin: 0.5,
            boundary: 0.0,
            effective_radius: 0.5,
            true_radius: 0.5,
        });
    }
    let thresholds = rml_channel_thresholds(&range);
    // entrance masses 1,55: lab→cm = 55/56 → threshold 500·56/55
    assert_eq!(thresholds.len(), 1);
    assert!((thresholds[0] - 500.0 * 56.0 / 55.0).abs() < 1e-9);
}

#[test]
fn unresolved_interpolates_averaged_cross_sections_between_parameter_nodes() {
    let range = energy_dependent_unresolved_range();
    let left = reconstruct_unresolved_node(&range, 10.0).unwrap();
    let right = reconstruct_unresolved_node(&range, 20.0).unwrap();
    let midpoint = reconstruct_unresolved(&range, 15.0).unwrap();
    for (actual, expected) in [
        (midpoint.elastic, (left.elastic + right.elastic) / 2.0),
        (midpoint.capture, (left.capture + right.capture) / 2.0),
        (midpoint.fission, (left.fission + right.fission) / 2.0),
        (
            midpoint.competitive,
            (left.competitive + right.competitive) / 2.0,
        ),
    ] {
        assert!((actual - expected).abs() <= 2e-14 * expected.abs().max(1.0));
    }

    let width_interpolated = reconstruct_unresolved_node(&range, 15.0).unwrap();
    assert!((midpoint.capture - width_interpolated.capture).abs() > 1e-4 * midpoint.capture.abs());
}

#[test]
fn unresolved_cross_section_mesh_matches_unresr_refinement_rule() {
    let mesh = unresolved_cross_section_mesh(
        6_500.0,
        31_810.0,
        UnresolvedCase::C,
        vec![6_500.0, 7_400.0, 10_670.0, 13_940.0, 17_210.0, 31_810.0],
    );
    assert_eq!(
        mesh,
        vec![
            6_500.0, 7_400.0, 8_500.0, 10_000.0, 10_670.0, 12_500.0, 13_940.0, 17_210.0, 20_000.0,
            25_000.0, 30_000.0, 31_810.0,
        ]
    );
}

#[test]
fn hwang_samples_preserve_probability_and_declared_mean() {
    for degrees in 1..=4 {
        let samples = width_samples(0.125, degrees, "test").unwrap();
        let probability: f64 = samples.iter().map(|(_, weight)| weight).sum();
        let mean: f64 = samples.iter().map(|(width, weight)| width * weight).sum();
        assert!((probability - 1.0).abs() <= 4e-16);
        assert!((mean - 0.125).abs() <= 4e-16);
    }
}

#[test]
fn rml_extensions_and_reduced_widths_fail_closed() {
    let mut range = scalar_rml_range();
    if let RangeData::RMatrixLimited(rml) = &mut range.data {
        rml.reduced_widths = true;
    }
    assert!(reconstruct_rmatrix_limited(&range, 1e3)
        .unwrap_err()
        .contains("IFG=1"));
    if let RangeData::RMatrixLimited(rml) = &mut range.data {
        rml.reduced_widths = false;
        rml.spin_groups[0].backgrounds.push(RmlExtension {
            channel: 2,
            law: 3,
            real: None,
            imaginary: None,
            parameters: Vec::new(),
            energy_min: 0.0,
            energy_max: 0.0,
        });
    }
    assert!(reconstruct_rmatrix_limited(&range, 1e3)
        .unwrap_err()
        .contains("law 3"));
}

#[test]
fn rml_negative_spin_parity_encoding_is_admitted() {
    // ENDF-6 LRF=7 pair LIST carrying a negative spin (parity encoding),
    // as FENDL/TENDL Fe-57 and W-183 do for the elastic channel.
    let lines = [
        " 0.000000+0 0.000000+0          0          3          0          0",
        " 0.000000+0 0.000000+0          2          0         24          4",
        " 0.000000+0 5.743560+1 0.000000+0 2.600000+1 1.000000+0 0.000000+0",
        " 0.000000+0 0.000000+0 0.000000+0 1.020000+2 0.000000+0 1.000000+0",
        " 1.000000+0 5.644629+1 0.000000+0 2.600000+1 5.000000-1-5.000000-1",
        " 0.000000+0 1.000000+0 0.000000+0 2.000000+0 0.000000+0 0.000000+0",
    ];
    let (data, _next) = parse_rmatrix_limited(&lines, 0).unwrap();
    let RangeData::RMatrixLimited(rml) = data else {
        panic!("expected RML data");
    };
    assert_eq!(rml.particle_pairs.len(), 2);
    assert_eq!(rml.particle_pairs[1].spin_b, -0.5);
    assert_eq!(rml.particle_pairs[1].mt, 2);
}

#[test]
fn coulomb_neutral_limit() {
    // eta -> 0 must recover the neutral penetrabilities/shifts.
    for l in 0..=4 {
        for rho in [0.5, 2.0, 6.0, 15.0] {
            let (f, _fp, g, _gp) = coulomb_fg(l, 1e-6, rho).unwrap();
            let (p_neutral, s_neutral) = penetration_shift(l, rho).unwrap();
            let d = f * f + g * g;
            let (p, s) = (rho / d, rho * (f * _fp + g * _gp) / d);
            assert!(
                ((p - p_neutral) / p_neutral).abs() < 2e-3,
                "l={l} rho={rho}: coulomb P={p} neutral P={p_neutral}"
            );
            assert!(
                (s - s_neutral).abs() < 5e-2,
                "l={l} rho={rho}: coulomb S={s} neutral S={s_neutral}"
            );
        }
    }
}

#[test]
fn coulomb_reference_values() {
    // Reference (P, S) computed with mpmath coulombf/coulombg at 50 digits.
    let cases: &[(i32, f64, f64, f64, f64)] = &[
        (0, 0.5, 3.0, 2.490436, -0.0974152),
        (0, 1.0, 4.0, 2.909817, -0.1909323),
        (0, 1.0, 5.0, 3.917612, -0.1439151),
        (0, 2.0, 8.0, 5.713564, -0.2255358),
        (0, 5.0, 20.0, 14.16937, -0.2446878),
        (1, 2.0, 10.0, 7.649057, -0.1792963),
        (2, 0.5, 3.0, 1.516693, -0.6517423),
        (3, 4.0, 30.0, 25.46100, -0.1014268),
    ];
    for &(l, eta, rho, p_ref, s_ref) in cases {
        let (p, s) = coulomb_penetration_shift(l, eta, rho).unwrap();
        assert!(
            ((p - p_ref) / p_ref).abs() < 5e-3,
            "l={l} eta={eta} rho={rho}: P={p} ref={p_ref}"
        );
        assert!(
            (s - s_ref).abs() < 5e-2,
            "l={l} eta={eta} rho={rho}: S={s} ref={s_ref}"
        );
    }
}

#[test]
fn coulomb_wronskian_is_one() {
    for (l, eta, rho) in [(0, 1.0, 4.0), (1, 2.0, 10.0), (2, 0.5, 3.0), (3, 4.0, 30.0)] {
        let (f, fp, g, gp) = coulomb_fg(l, eta, rho).unwrap();
        let w = f * gp - fp * g;
        assert!((w + 1.0).abs() < 2e-3, "l={l} eta={eta} rho={rho}: W={w}");
    }
}

#[test]
fn coulomb_barrier_suppresses() {
    // deep sub-barrier: eta >> rho/2 suppresses P toward zero
    let (p, _s) = coulomb_penetration_shift(0, 30.0, 10.0).unwrap_or((0.0, 0.0));
    assert!(p < 1e-20, "expected suppressed P, got {p}");
}

#[test]
fn coulomb_region_dispatch() {
    // Deep sub-barrier with appreciable η: the raw solver must fail
    // fast (no expensive propagation), while the penetrability API
    // reports a closed channel.
    assert!(coulomb_fg(0, 30.0, 10.0).is_err());
    assert_eq!(
        coulomb_penetration_shift(0, 30.0, 10.0).unwrap(),
        (0.0, 0.0)
    );
    // At and above the turning point the evaluation must succeed:
    // r_turn = η + sqrt(η² + l(l+1)) = 30 for (l=0, η=15).
    assert!(coulomb_fg(0, 15.0, 30.0).is_ok());
    assert!(coulomb_fg(0, 15.0, 45.0).is_ok());
    // η ~ 0 below the centrifugal turning point still has to evaluate
    // (algebraic suppression, not exponential).
    assert!(coulomb_fg(2, 1e-6, 0.5).is_ok());
}

#[test]
fn riccati_bessel_matches_closed_forms() {
    // The generic recurrence must reproduce the l <= 4 closed forms
    // exactly, then extend smoothly through l = 5..8 (TENDL O-16 RML
    // declares an L=5 channel).
    for l in 0..=4 {
        for rho in [0.01_f64, 0.1, 0.5, 1.0, 3.0, 8.0, 25.0] {
            let (p_closed, s_closed) = match l {
                0 => (rho, 0.0),
                1 => (
                    rho * rho * rho / (1.0 + rho * rho),
                    -1.0 / (1.0 + rho * rho),
                ),
                2 => {
                    let d = 9.0 + 3.0 * rho * rho + rho.powi(4);
                    (rho.powi(5) / d, -(18.0 + 3.0 * rho * rho) / d)
                }
                _ => continue,
            };
            let (f, g, fp, gp) = riccati_bessel(l, rho).unwrap();
            let d = f * f + g * g;
            let p = rho / d;
            let s = rho * (f * fp + g * gp) / d;
            assert!(
                (p - p_closed).abs() < 1e-9 * p_closed.abs().max(1.0),
                "P l={l} rho={rho}: {p} vs {p_closed}"
            );
            assert!(
                (s - s_closed).abs() < 1e-6,
                "S l={l} rho={rho}: {s} vs {s_closed}"
            );
        }
    }
    // Wronskian F G' - F' G = -1 and monotonic suppression in l.
    for (l, rho) in [(5, 0.5), (5, 3.0), (6, 1.0), (7, 10.0), (8, 0.2)] {
        let (f, g, fp, gp) = riccati_bessel(l, rho).unwrap();
        let w = f * gp - fp * g;
        assert!((w + 1.0).abs() < 1e-6, "Wronskian l={l} rho={rho}: {w}");
        let (p, _) = penetration_shift(l, rho).unwrap();
        let phi = phase_shift(l, rho).unwrap();
        assert!(p.is_finite() && p > 0.0, "P l={l} rho={rho}: {p}");
        assert!(phi.is_finite(), "phi l={l} rho={rho}: {phi}");
    }
    // l=5 closed-form check (Bessel-polynomial denominator):
    // D5 = 893025 + 99225ρ² + 6300ρ⁴ + 315ρ⁶ + 15ρ⁸ + ρ¹⁰.
    let rho: f64 = 2.0;
    let r2 = rho * rho;
    let d5 = 893_025.0
        + 99_225.0 * r2
        + 6_300.0 * r2.powi(2)
        + 315.0 * r2.powi(3)
        + 15.0 * r2.powi(4)
        + r2.powi(5);
    let (p5, _s5) = penetration_shift(5, rho).unwrap();
    assert!((p5 - rho * r2.powi(5) / d5).abs() < 1e-12 * p5, "P5: {p5}");
}
