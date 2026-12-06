//! Unit tests for resonance processing.

use super::*;
use crate::doppler;
use crate::resonance::{
    LegacyLGroup, LegacyResolved, LegacyResonance, ResonanceIsotope, ResonanceRange,
};

fn ultra_narrow_evaluation() -> ResonanceEvaluation {
    ResonanceEvaluation {
        za: 1001,
        awr: 100.0,
        isotopes: vec![ResonanceIsotope {
            zai: 1001,
            abundance: 1.0,
            fission_widths: false,
            ranges: vec![ResonanceRange {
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
                            total: 1e-8,
                            neutron: 4e-9,
                            capture: 6e-9,
                            fission_a: 0.0,
                            fission_b: 0.0,
                        }],
                    }],
                }),
            }],
        }],
    }
}

fn upper_range_edge_evaluation() -> ResonanceEvaluation {
    let mut evaluation = ultra_narrow_evaluation();
    evaluation.isotopes[0].ranges[0].energy_max = 10.002;
    evaluation
}

fn zero_background() -> Tabulated {
    Tabulated {
        interpolation: vec![(2, 2)],
        x: vec![1.0, 100.0],
        y: vec![0.0, 0.0],
    }
}

fn test_groups() -> GroupStructure {
    GroupStructure {
        name: "analytic-line-test".into(),
        boundaries_ev: vec![1.0, 9.0, 11.0, 100.0],
    }
}

#[test]
fn negative_zero_k_fails_closed_but_clips_when_requested() {
    let groups = test_groups();
    let background = Tabulated {
        interpolation: vec![(2, 2)],
        x: vec![1.0, 100.0],
        y: vec![-0.5, -0.5],
    };
    let evaluation = ultra_narrow_evaluation();
    let error = process_reaction(&evaluation, &background, &groups, 102, 0.0, 0.01).unwrap_err();
    assert!(error.contains("nonfinite or negative"), "{error}");
    let (processed, record) =
        process_reaction_clipped(&evaluation, &background, &groups, 102, 0.0, 0.01).unwrap();
    let record = record.expect("negative values were clipped");
    assert_eq!(record.mt, 102);
    assert!(record.points >= 2);
    assert!(record.min_barn < 0.0 && record.min_barn >= -0.5 - 1e-12);
    assert!(record.low_ev >= 1.0 && record.high_ev <= 100.0);
    assert!(record.low_ev <= record.min_energy_ev && record.min_energy_ev <= record.high_ev);
    assert!(processed.table.y.iter().all(|&value| value >= 0.0));
    // Nothing negative: no record.
    let (_, none) =
        process_reaction_clipped(&evaluation, &zero_background(), &groups, 102, 0.0, 0.01).unwrap();
    assert!(none.is_none());
}

#[test]
fn ultra_narrow_zero_k_collapse_preserves_area_and_product_factor() {
    let groups = test_groups();
    let processed = process_reaction(
        &ultra_narrow_evaluation(),
        &zero_background(),
        &groups,
        102,
        0.0,
        0.01,
    )
    .unwrap();
    assert_eq!(processed.certificate.ultra_narrow_lines.len(), 1);
    let line = &processed.certificate.ultra_narrow_lines[0];
    let relative_area = (line.direct_area_barn_ev - line.closed_form_area_barn_ev).abs()
        / line.closed_form_area_barn_ev;
    assert!(relative_area <= ULTRA_NARROW_AREA_TOLERANCE);
    assert_eq!(line.affected_group, 1);
    assert!(processed.table.evaluate(line.energy_ev).unwrap() <= 1e-30);

    let delta = line.weighted_area_barn_ev / (line.energy_ev * (11.0f64 / 9.0).ln());
    let smooth = groups.collapse(&processed.table).unwrap();
    let expected = smooth[1] + delta;
    let collapsed = processed.collapse(&groups).unwrap();
    assert!((collapsed[1] - expected).abs() <= 2e-14 * expected);

    let factor = Tabulated {
        interpolation: vec![(2, 2)],
        x: vec![1.0, 100.0],
        y: vec![0.25, 0.25],
    };
    let product = processed.collapse_product(&groups, &[&factor]).unwrap();
    for (actual, reference) in product.iter().zip(&collapsed) {
        assert!((actual - 0.25 * reference).abs() <= 2e-14 * reference.abs().max(1e-30));
    }
}

#[test]
fn ultra_narrow_finite_temperature_uses_exact_delta_kernel() {
    let groups = test_groups();
    let temperature = 293.6;
    let evaluation = ultra_narrow_evaluation();
    let processed = process_reaction(
        &evaluation,
        &zero_background(),
        &groups,
        102,
        temperature,
        0.01,
    )
    .unwrap();
    let line = &processed.certificate.ultra_narrow_lines[0];
    let expected = doppler::delta_line(
        line.weighted_area_barn_ev,
        line.energy_ev,
        temperature,
        evaluation.awr,
        line.energy_ev,
    )
    .unwrap();
    let actual = processed.table.evaluate(line.energy_ev).unwrap();
    assert!(actual >= expected);
    assert!((actual - expected).abs() <= 1e-6 * expected);
    assert!(processed.zero_k_lines.is_empty());
}

#[test]
fn exact_discontinuity_records_both_one_sided_limits() {
    let (energy, sigma) =
        insert_exact_discontinuities(vec![1.0, 2.0, 4.0], vec![1.0, 1.0, 0.0], &[2.0], |value| {
            Ok(if value <= 2.0 { 1.0 } else { 0.0 })
        })
        .unwrap();
    assert_eq!(energy, vec![1.0, 2.0, 2.0, 4.0]);
    assert_eq!(sigma, vec![1.0, 1.0, 0.0, 0.0]);
}

#[test]
fn linearization_reaches_a_deep_seeded_kink() {
    let threshold = 349_525.0 / 524_288.0;
    let evaluate = |energy: f64| (energy - threshold).max(0.0);
    let (energy, _, passes) = linearize(
        vec![0.0, 1.0],
        vec![evaluate(0.0), evaluate(1.0)],
        |energies| Ok(energies.iter().map(|&value| evaluate(value)).collect()),
    )
    .unwrap();
    assert_eq!(passes, 19);
    assert!(energy
        .iter()
        .any(|value| value.to_bits() == threshold.to_bits()));
}

#[test]
fn sharp_background_kink_gets_a_thermal_transition_grid() {
    let background = Tabulated {
        interpolation: vec![(4, 2)],
        x: vec![1.95e7, 2.0e7, 2.000_001e7, 2.0e8],
        y: vec![2.427e-5, 2.041e-5, 0.0, 0.0],
    };
    let mut grid = Vec::new();
    push_background_thermal_features(&mut grid, &background, 293.6, 106.0);
    let width = (4.0 * doppler::KB_EV_PER_K * 293.6 * 2.0e7 / 106.0).sqrt();
    assert!(grid
        .iter()
        .any(|energy| (*energy - (2.0e7 + width / 8.0)).abs() <= 1e-8));
}

#[test]
fn distant_threshold_ordinate_does_not_hide_local_thermal_kink() {
    let background = Tabulated {
        interpolation: vec![(3, 2)],
        x: vec![1.0e5, 2.0e5, 3.0e5],
        y: vec![1.226274e-9, 1.502061e-9, 2.747336],
    };
    let mut grid = Vec::new();
    push_background_thermal_features(&mut grid, &background, 293.6, 275.7643);
    let width = (4.0 * doppler::KB_EV_PER_K * 293.6 * 2.0e5 / 275.7643).sqrt();
    for expected in [2.0e5 - width / 8.0, 2.0e5 + width / 8.0] {
        assert!(grid
            .iter()
            .any(|energy| (*energy - expected).abs() <= 1e-10));
    }
}

#[test]
fn ultra_narrow_range_edge_decomposition_is_finite() {
    let groups = test_groups();
    let evaluation = upper_range_edge_evaluation();
    let processed =
        process_reaction(&evaluation, &zero_background(), &groups, 102, 293.6, 0.01).unwrap();

    let [line] = processed.certificate.ultra_narrow_lines.as_slice() else {
        panic!("expected exactly one analytic line")
    };
    assert!(line.range_edge_decomposition);
    let relative_area = (line.direct_area_barn_ev - line.closed_form_area_barn_ev).abs()
        / line.closed_form_area_barn_ev;
    assert!(relative_area <= ULTRA_NARROW_AREA_TOLERANCE);
    assert!(processed
        .table
        .y
        .iter()
        .all(|value| value.is_finite() && *value >= 0.0));
}
