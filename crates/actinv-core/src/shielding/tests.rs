//! Unit tests for self-shielding: the table, the sigmoid geometry and the mixture weighting.

use super::geometry::{
    resolved_lines, sigmoid_factor, ChooseEntry, ResonanceLine, SIGMOID_A1, SIGMOID_A2, SIGMOID_Z0,
};
use super::mixture::mixture_scales;
use super::pointwise::{interpolate_ascending, interpolate_clamped, PointwiseXs};
use super::table::analytic_sigma_p_b;
use super::*;
use actinv_data::groups::{GroupStructure, Tabulated};
use actinv_data::normalize::NormalizeProfile;
use actinv_data::resonance::{RangeData, ResonanceEvaluation, K_WAVE};
use std::sync::Arc;

fn table_json(factors: serde_json::Value) -> String {
    serde_json::json!({
        "format": "actinv-shield-table-1",
        "generator": "test",
        "source": {"citation": "t", "edition": "t", "url": "t"},
        "method": {},
        "sigma0_b": [1e10, 1e3, 1e2, 1e1, 1.0, 0.1],
        "temperatures_K": [293.6, 600.0, 900.0, 1200.0],
        "group_structure": {"name": "test", "boundaries_eV": [1.0, 100.0, 1.0e4]},
        "files": [],
        "uncovered": [],
        "nuclides": {
            "W186": {
                "za": 74186, "liso": 0,
                "unresolved_ranges_ev": [[100.0, 1.0e4]],
                "nodes": [],
                "groups": [{
                    "group": 1, "overlap_fraction": 0.5, "sigma_p_b": 9.0,
                    "infinite_dilution_b": [10.0, 9.0, 0.0, 1.0],
                    "factors": factors,
                    "shielded_b": {}
                }]
            }
        }
    })
    .to_string()
}

fn uniform_factors(v: f64) -> serde_json::Value {
    let rows: Vec<Vec<f64>> = vec![vec![v; 4]; 6];
    serde_json::json!({
        "total": rows, "elastic": rows, "fission": rows, "capture": rows
    })
}

#[test]
fn composition_dilution_and_overlap_blend() {
    let table = PreparedShieldTable::from_json(&table_json(uniform_factors(0.5))).unwrap();
    // Pure W186: no dilution partners -> sigma0 = 0 -> clamps to grid floor
    // (0.1) whose factor is 0.5 -> scale = 0.5 + 0.5*0.5 = 0.75.
    let atoms = BTreeMap::from([((74186, 0), 1.0e22)]);
    let plan = table
        .plan(&atoms, "composition", None, 293.6, false)
        .unwrap();
    let scale = plan.row_scales(74186, 0, 102).unwrap()[&1];
    assert!((scale - 0.75).abs() < 1e-12);
    // Outside the covered group the scale is the identity.
    assert!(plan.row_scales(74186, 0, 102).unwrap().get(&0).is_none());
}

#[test]
fn fixed_dilution_applies_user_sigma0() {
    let table = PreparedShieldTable::from_json(&table_json(uniform_factors(0.5))).unwrap();
    let atoms = BTreeMap::from([((74186, 0), 1.0e22)]);
    let plan = table
        .plan(&atoms, "fixed", Some(1e3), 293.6, false)
        .unwrap();
    assert_eq!(plan.sigma0_eff_b["W186"], 1e3);
}

#[test]
fn uncovered_composition_members_are_named() {
    let table = PreparedShieldTable::from_json(&table_json(uniform_factors(0.5))).unwrap();
    let atoms = BTreeMap::from([((74186, 0), 1.0), ((25055, 0), 1.0)]);
    let plan = table
        .plan(&atoms, "composition", None, 293.6, false)
        .unwrap();
    assert_eq!(plan.uncovered_targets, vec!["Mn55".to_owned()]);
    assert!(table
        .plan(&atoms, "composition", None, 293.6, true)
        .is_err());
}

#[test]
fn factor_interpolates_in_ln_sigma0() {
    // sigma0 grid [1e10,1e3,1e2,10,1,0.1]: capture f=0.8 at 1e3, 0.4 at 1e2.
    // sigma0 = sqrt(1e3*1e2) = 1e2.5 sits at the ln midpoint -> f = 0.6,
    // scale = (1-0.5) + 0.5*0.6 = 0.8.
    let mut factors = uniform_factors(1.0);
    factors["capture"][1] = serde_json::json!(vec![0.8; 4]);
    factors["capture"][2] = serde_json::json!(vec![0.4; 4]);
    let table = PreparedShieldTable::from_json(&table_json(factors)).unwrap();
    let atoms = BTreeMap::from([((74186, 0), 1.0e22)]);
    let plan = table
        .plan(&atoms, "fixed", Some(10f64.powf(2.5)), 293.6, false)
        .unwrap();
    let scale = plan.row_scales(74186, 0, 102).unwrap()[&1];
    assert!((scale - 0.8).abs() < 1e-9, "scale {scale}");
    // The total channel stays at its uniform factor.
    assert_eq!(plan.row_scales(74186, 0, 11).unwrap()[&1], 1.0);
}

#[test]
fn factor_weights_follow_the_nearer_sigma0_row() {
    // The midpoint test above cannot tell w from 1-w. Exact grid points and
    // off-midpoint queries can: capture f=0.8 at 1e3, 0.4 at 1e2, 1.0 at 1e10.
    let mut factors = uniform_factors(1.0);
    factors["capture"][1] = serde_json::json!(vec![0.8; 4]);
    factors["capture"][2] = serde_json::json!(vec![0.4; 4]);
    let table = PreparedShieldTable::from_json(&table_json(factors)).unwrap();
    let atoms = BTreeMap::from([((74186, 0), 1.0e22)]);
    let scale_at = |sigma0: f64| {
        let plan = table
            .plan(&atoms, "fixed", Some(sigma0), 293.6, false)
            .unwrap();
        plan.row_scales(74186, 0, 102).unwrap()[&1]
    };
    // scale = (1-0.5) + 0.5*f with overlap fraction 0.5.
    for (sigma0, f) in [
        (1e3, 0.8),                                   // exact interior grid point
        (1e2, 0.4),                                   // exact interior grid point
        (10f64.powf(2.75), 0.8 + 0.25 * (0.4 - 0.8)), // nearer 1e3
        (10f64.powf(2.25), 0.8 + 0.75 * (0.4 - 0.8)), // nearer 1e2
        (1e5, 1.0 + (5.0 / 7.0) * (0.8 - 1.0)),       // first interval, ln-weighted
    ] {
        let scale = scale_at(sigma0);
        assert!(
            (scale - (0.5 + 0.5 * f)).abs() < 1e-12,
            "sigma0 {sigma0}: scale {scale}, expected {}",
            0.5 + 0.5 * f
        );
    }
}

#[test]
fn factor_interpolates_in_sqrt_temperature() {
    // capture: 1.0 at 293.6 K, 0.6 at 600 K; T chosen at the sqrt midpoint.
    let mut factors = uniform_factors(1.0);
    for row in factors["capture"].as_array_mut().unwrap() {
        row[0] = serde_json::json!(1.0);
        row[1] = serde_json::json!(0.6);
    }
    let table = PreparedShieldTable::from_json(&table_json(factors)).unwrap();
    let sqrt_mid = ((293.6_f64.sqrt() + 600.0_f64.sqrt()) / 2.0).powi(2);
    let atoms = BTreeMap::from([((74186, 0), 1.0e22)]);
    let plan = table
        .plan(&atoms, "fixed", Some(1e10), sqrt_mid, false)
        .unwrap();
    // f = 0.8 at the sqrt midpoint -> scale = 0.5 + 0.5*0.8 = 0.9.
    let scale = plan.row_scales(74186, 0, 102).unwrap()[&1];
    assert!((scale - 0.9).abs() < 1e-9, "scale {scale}");
}

#[test]
fn group_factors_supersede_the_flat_blend() {
    // With group_factors present, the applied scale is the full-group
    // Bondarenko factor directly, not (1-c)+c*f.
    let mut doc: serde_json::Value =
        serde_json::from_str(&table_json(uniform_factors(0.5))).unwrap();
    let group = &mut doc["nuclides"]["W186"]["groups"][0];
    let gfac = uniform_factors(0.2);
    group["group_factors"] = gfac;
    group["background_b"] = serde_json::json!([15.0, 14.0, 0.0, 0.3]);
    group["weight_mean"] = serde_json::json!(vec![vec![0.1; 4]; 6]);
    group["group_unshielded_b"] = serde_json::json!([10.0, 9.0, 0.0, 1.0]);
    group["group_shielded_b"] = uniform_factors(0.5);
    let table = PreparedShieldTable::from_json(&doc.to_string()).unwrap();
    let atoms = BTreeMap::from([((74186, 0), 1.0e22)]);
    let plan = table
        .plan(&atoms, "composition", None, 293.6, false)
        .unwrap();
    // capture: group_factor 0.2 applies directly (flat blend gave 0.75).
    let scale = plan.row_scales(74186, 0, 102).unwrap()[&1];
    assert!((scale - 0.2).abs() < 1e-12, "scale {scale}");
    // The ledger still records the segment factor 0.5.
    assert!((plan.applied["W186"][&1][3] - 0.5).abs() < 1e-12);
}

#[test]
fn factor_clamps_at_grid_ends() {
    let mut factors = uniform_factors(1.0);
    factors["capture"][0] = serde_json::json!(vec![0.9; 4]); // sigma0 = 1e10
    factors["capture"][5] = serde_json::json!(vec![0.2; 4]); // sigma0 = 0.1
    let table = PreparedShieldTable::from_json(&table_json(factors)).unwrap();
    let atoms = BTreeMap::from([((74186, 0), 1.0e22)]);
    // Beyond the grid: sigma0 = 1e12 clamps to the 1e10 row -> 0.95.
    let plan = table
        .plan(&atoms, "fixed", Some(1e12), 293.6, false)
        .unwrap();
    assert!((plan.row_scales(74186, 0, 102).unwrap()[&1] - 0.95).abs() < 1e-12);
    // Below the floor: sigma0 = 1e-9 clamps to the 0.1 row -> 0.6.
    let plan = table
        .plan(&atoms, "fixed", Some(1e-9), 293.6, false)
        .unwrap();
    assert!((plan.row_scales(74186, 0, 102).unwrap()[&1] - 0.6).abs() < 1e-12);
}

#[test]
fn malformed_tables_are_rejected() {
    // Wrong format marker.
    let bad = table_json(uniform_factors(0.5)).replace("actinv-shield-table-1", "bogus-format");
    assert!(PreparedShieldTable::from_json(&bad).is_err());
    // Overlap fraction outside [0,1].
    let mut bad_overlap = table_json(uniform_factors(0.5));
    bad_overlap = bad_overlap.replace("0.5", "1.5");
    assert!(PreparedShieldTable::from_json(&bad_overlap).is_err());
    // Elemental nuclide key.
    let bad_key = table_json(uniform_factors(0.5)).replace("W186", "W");
    assert!(PreparedShieldTable::from_json(&bad_key).is_err());
}

#[test]
fn dilution_override_bypasses_the_computed_sigma0() {
    // capture f = 0.4 at sigma0 = 1e2, 1.0 elsewhere on the grid floor row.
    let mut factors = uniform_factors(1.0);
    factors["capture"][2] = serde_json::json!(vec![0.4; 4]);
    let table = PreparedShieldTable::from_json(&table_json(factors)).unwrap();
    let atoms = BTreeMap::from([((74186, 0), 1.0e22)]);
    // Pure W186 computes sigma0 = 0 (grid floor, f = 1): scale 1.
    let base = table
        .plan(&atoms, "composition", None, 293.6, false)
        .unwrap();
    assert_eq!(base.row_scales(74186, 0, 102).unwrap()[&1], 1.0);
    assert!(base.dilution_overrides.is_empty());
    // The user dilution 1e2 in group 1 replaces it: scale = 0.5 + 0.5*0.4.
    let overrides = BTreeMap::from([("W186".to_owned(), BTreeMap::from([(1usize, 1e2)]))]);
    let plan = table
        .plan_with_overrides(&atoms, "composition", None, &overrides, 293.6, false)
        .unwrap();
    let scale = plan.row_scales(74186, 0, 102).unwrap()[&1];
    assert!((scale - 0.7).abs() < 1e-12, "scale {scale}");
    // The computed effective dilution is still reported; the override is named.
    assert_eq!(plan.sigma0_eff_b["W186"], 0.0);
    assert_eq!(plan.dilution_overrides["W186"][&1], 1e2);
    // The override also wins over a fixed dilution.
    let plan = table
        .plan_with_overrides(&atoms, "fixed", Some(1e10), &overrides, 293.6, false)
        .unwrap();
    assert!((plan.row_scales(74186, 0, 102).unwrap()[&1] - 0.7).abs() < 1e-12);
}

#[test]
fn dilution_override_names_must_be_covered() {
    let table = PreparedShieldTable::from_json(&table_json(uniform_factors(0.5))).unwrap();
    let atoms = BTreeMap::from([((74186, 0), 1.0e22)]);
    let unknown = BTreeMap::from([("W184".to_owned(), BTreeMap::from([(1usize, 1e2)]))]);
    let error = table
        .plan_with_overrides(&atoms, "composition", None, &unknown, 293.6, false)
        .unwrap_err();
    assert!(error.contains("'W184'"), "{error}");
    let bad_group = BTreeMap::from([("W186".to_owned(), BTreeMap::from([(7usize, 1e2)]))]);
    let error = table
        .plan_with_overrides(&atoms, "composition", None, &bad_group, 293.6, false)
        .unwrap_err();
    assert!(error.contains("group 7"), "{error}");
}

#[test]
fn empty_overrides_leave_the_plan_unchanged() {
    let table = PreparedShieldTable::from_json(&table_json(uniform_factors(0.5))).unwrap();
    let atoms = BTreeMap::from([((74186, 0), 1.0e22)]);
    let plain = table
        .plan(&atoms, "composition", None, 293.6, false)
        .unwrap();
    let empty = table
        .plan_with_overrides(&atoms, "composition", None, &BTreeMap::new(), 293.6, false)
        .unwrap();
    assert_eq!(
        plain.row_scales(74186, 0, 102).unwrap(),
        empty.row_scales(74186, 0, 102).unwrap()
    );
    assert_eq!(plain.applied, empty.applied);
    assert!(plain.dilution_overrides.is_empty() && plain.geometry.is_none());
}

#[test]
fn sigmoid_limits_and_monotone_decrease() {
    // Thin limit: G -> A1 = 1.
    assert_eq!(sigmoid_factor(0.0), 1.0);
    assert!((sigmoid_factor(1e-12) - 1.0).abs() < 1e-9);
    // Thick limit: G -> A2 = 0.06.
    assert!((sigmoid_factor(1e30) - SIGMOID_A2).abs() < 1e-6);
    // At z = z0 the sigmoid is at its midpoint: (A1 - A2)/2 + A2 = 0.53.
    assert!((sigmoid_factor(SIGMOID_Z0) - 0.53).abs() < 1e-12);
    let mut previous = sigmoid_factor(0.0);
    for exponent in -6..=12 {
        let g = sigmoid_factor(10f64.powf(f64::from(exponent) / 2.0));
        assert!(g < previous, "G must fall with z: {g} !< {previous}");
        assert!((SIGMOID_A2..=SIGMOID_A1).contains(&g));
        previous = g;
    }
}

#[test]
fn effective_lengths_follow_the_manual_table() {
    let y = |shape: GeometryShape, length: f64, height: Option<f64>| {
        shape.effective_length_cm(length, height).unwrap()
    };
    assert!((y(GeometryShape::Foil, 0.8, None) - 1.2).abs() < 1e-15);
    assert!((y(GeometryShape::Wire, 0.5, None) - 1.0).abs() < 1e-15);
    assert!((y(GeometryShape::Sphere, 0.5, None) - 0.5).abs() < 1e-15);
    // 1.65 r h / (r + h) with r = 1, h = 3.
    assert!((y(GeometryShape::Cylinder, 1.0, Some(3.0)) - 1.2375).abs() < 1e-15);
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(GeometryShape::Foil.effective_length_cm(bad, None).is_err());
        assert!(GeometryShape::Cylinder
            .effective_length_cm(1.0, Some(bad))
            .is_err());
    }
    assert!(GeometryShape::Cylinder
        .effective_length_cm(1.0, None)
        .unwrap_err()
        .contains("height_cm"));
    assert!(GeometryShape::Sphere
        .effective_length_cm(1.0, Some(1.0))
        .is_err());
    assert!(GeometryShape::parse("slab").is_err());
    assert_eq!(GeometryShape::parse("wire").unwrap(), GeometryShape::Wire);
}

/// W184-like toy: two resonances in library group 1 ([100 eV, 1e4 eV)),
/// one below the structure.
fn toy_geometry(length_cm: f64, capture_only: bool) -> PreparedGeometry {
    let line = |energy: f64, gamma_n: f64, gamma_g: f64| {
        ResonanceLine::from_widths(energy, 0.5, 0.0, 183.0, gamma_n, gamma_g, gamma_n + gamma_g)
            .unwrap()
    };
    PreparedGeometry {
        shape: GeometryShape::Foil,
        length_cm,
        height_cm: None,
        effective_length_cm: 1.5 * length_cm,
        density_g_cm3: Some(19.3),
        capture_only,
        background: GeometryBackground::None,
        choose: Vec::new(),
        outside_range: BTreeMap::new(),
        isotopes_without_lines: Vec::new(),
        lines: BTreeMap::from([(
            (74184, 0),
            vec![
                line(0.5, 1e-3, 5e-2),
                line(200.0, 2e-3, 6e-2),
                line(900.0, 5e-3, 4e-2),
            ],
        )]),
    }
}

#[test]
fn geometry_background_is_the_published_curve_for_a_pure_absorber_and_dilutes_in_a_matrix() {
    let bounds = [1.0, 100.0, 1.0e4];
    let mut diluted = toy_geometry(0.05, false);
    diluted.background = GeometryBackground::Potential;
    let factors = |geometry: &PreparedGeometry, atoms: &BTreeMap<(i32, i32), f64>| {
        let plan = geometry.plan(atoms, &bounds, false).unwrap();
        let report = plan.geometry.clone().unwrap();
        (plan.row_scales(74184, 0, 102).unwrap().clone(), report)
    };
    // A pure absorber has no other nuclide, so its z is unchanged to the bit.
    let pure = BTreeMap::from([((74184, 0), 3.0e21)]);
    let (published, plain_report) = factors(&toy_geometry(0.05, false), &pure);
    let (alone, alone_report) = factors(&diluted, &pure);
    assert_eq!(published, alone);
    assert!(plain_report.background_per_cm.is_none());
    assert_eq!(alone_report.background_per_cm.unwrap()["W184"], 0.0);
    // Iron around it scatters neutrons back into the resonance: every factor moves towards one.
    let mixed = BTreeMap::from([((74184, 0), 3.0e21), ((26056, 0), 6.0e22)]);
    let (bare, _) = factors(&toy_geometry(0.05, false), &mixed);
    let (matrix, report) = factors(&diluted, &mixed);
    assert_eq!(
        bare, published,
        "without the background iron changes nothing"
    );
    for (group, factor) in &matrix {
        assert!(
            *factor > bare[group] && *factor <= 1.0,
            "group {group}: {factor} {}",
            bare[group]
        );
    }
    // Sigma_m is iron's N * 4 pi a^2, with N = atoms per gram * density.
    let expected = 6.0e22 * 19.3 * analytic_sigma_p_b(26056) * crate::power::square_cm_per_barn();
    let got = report.background_per_cm.unwrap()["W184"];
    assert!(
        (got - expected).abs() <= 1e-12 * expected,
        "{got} {expected}"
    );
    assert!(GeometryBackground::parse(Some("total")).is_err());
    assert_eq!(
        GeometryBackground::parse(None),
        Ok(GeometryBackground::None)
    );
}

#[test]
fn geometry_factor_tends_to_one_when_thin_and_falls_with_thickness() {
    let atoms = BTreeMap::from([((74184, 0), 3.0e21)]);
    let bounds = [1.0, 100.0, 1.0e4];
    let factor = |length: f64| {
        let plan = toy_geometry(length, false)
            .plan(&atoms, &bounds, false)
            .unwrap();
        plan.row_scales(74184, 0, 102).unwrap()[&1]
    };
    assert!((factor(1e-12) - 1.0).abs() < 1e-6);
    let (thin, mid, thick) = (factor(1e-4), factor(1e-2), factor(1.0));
    assert!(thin > mid && mid > thick, "{thin} {mid} {thick}");
    assert!(thick > SIGMOID_A2 && thin < 1.0);
}

#[test]
fn geometry_group_factor_is_the_weighted_sigmoid_mean() {
    let geometry = toy_geometry(0.01, false);
    let atoms = BTreeMap::from([((74184, 0), 3.0e21)]);
    let plan = geometry.plan(&atoms, &[1.0, 100.0, 1.0e4], false).unwrap();
    let lines = &geometry.lines[&(74184, 0)];
    let n = 3.0e21 * 19.3;
    // Only the 200 and 900 eV resonances fall inside the structure; the
    // 0.5 eV one lies below its first boundary.
    let (mut num, mut den) = (0.0, 0.0);
    for line in &lines[1..] {
        num += line.weight * sigmoid_factor(line.z(n, 0.015));
        den += line.weight;
    }
    let want = num / den;
    let got = plan.row_scales(74184, 0, 102).unwrap()[&1];
    assert!((got - want).abs() < 1e-15, "{got} vs {want}");
    assert!(plan.row_scales(74184, 0, 102).unwrap().get(&0).is_none());
    let report = plan.geometry.as_ref().unwrap();
    let rows = &report.factors["W184"];
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].group, 1);
    assert_eq!(rows[0].resonances, 2);
    assert_eq!(
        (rows[0].energy_min_eV, rows[0].energy_max_eV),
        (100.0, 1.0e4)
    );
    assert!((rows[0].factor - want).abs() < 1e-15);
    assert_eq!(plan.dilution, "geometry");
    assert!((report.effective_length_cm - 0.015).abs() < 1e-15);
    assert!((report.number_density_per_cm3["W184"] - n).abs() < 1e-9 * n);
}

#[test]
fn geometry_reaction_scope_and_selection() {
    let atoms = BTreeMap::from([((74184, 0), 3.0e21), ((25055, 0), 1.0e21)]);
    let bounds = [1.0, 100.0, 1.0e4];
    // All reactions: elastic and capture both scale.
    let all = toy_geometry(0.01, false)
        .plan(&atoms, &bounds, false)
        .unwrap();
    assert!(all.row_scales(74184, 0, 2).is_some());
    assert!(all.row_scales(74184, 0, 102).is_some());
    // Mn55 has no resonance data: named uncovered, untouched.
    assert_eq!(all.uncovered_targets, vec!["Mn55".to_owned()]);
    assert!(all.row_scales(25055, 0, 102).is_none());
    assert!(toy_geometry(0.01, false)
        .plan(&atoms, &bounds, true)
        .is_err());
    // Capture only: MT 102 scales, other channels do not.
    let capture = toy_geometry(0.01, true)
        .plan(&atoms, &bounds, false)
        .unwrap();
    assert!(capture.row_scales(74184, 0, 2).is_none());
    assert!(capture.row_scales(74184, 0, 16).is_none());
    assert_eq!(
        capture.row_scales(74184, 0, 102).unwrap(),
        all.row_scales(74184, 0, 102).unwrap()
    );
    assert_eq!(capture.applied["W184"][&1][0], 1.0);
    // Choosing a nuclide outside the material is an error.
    let mut chosen = toy_geometry(0.01, false);
    chosen.choose = vec![("W186".to_owned(), ChooseEntry::Nuclide(74186, 0))];
    let error = chosen.plan(&atoms, &bounds, false).unwrap_err();
    assert!(error.contains("W186"), "{error}");
    // Choosing the element selects its covered isotope and leaves Mn alone.
    chosen.choose = vec![("W".to_owned(), ChooseEntry::Element(74))];
    let plan = chosen.plan(&atoms, &bounds, false).unwrap();
    assert!(plan.uncovered_targets.is_empty());
    assert!(plan.row_scales(74184, 0, 102).is_some());
}

#[test]
fn geometry_rejects_bad_boundaries_and_unusable_files() {
    let atoms = BTreeMap::from([((74184, 0), 3.0e21)]);
    assert!(toy_geometry(0.01, false)
        .plan(&atoms, &[100.0, 1.0], false)
        .is_err());
    // Bound levels and resonances without a positive neutron or capture
    // width are not usable lines.
    assert!(ResonanceLine::from_widths(-1.0, 0.5, 0.0, 183.0, 1e-3, 1e-2, 1.1e-2).is_none());
    assert!(ResonanceLine::from_widths(5.0, 0.5, 0.0, 183.0, 0.0, 1e-2, 1e-2).is_none());
    assert!(ResonanceLine::from_widths(5.0, 0.5, 0.0, 183.0, 1e-3, 0.0, 1e-3).is_none());
    // Malformed ENDF text fails with the file label in the message.
    let geometry = crate::spec::SelfShieldingGeometry {
        shape: "foil".into(),
        length_cm: 0.01,
        height_cm: None,
        density_g_cm3: Some(19.3),
        resonance_files: Vec::new(),
        choose: None,
        reactions: "all".into(),
        profile: None,
        background: None,
    };
    let error = PreparedGeometry::from_evaluations(
        &geometry,
        &[("w184.endf".to_owned(), "not an ENDF tape".to_owned())],
    )
    .unwrap_err();
    assert!(error.contains("w184.endf"), "{error}");
    // With no profile the error points at the ENDF/B-VIII.1 profile; with one it does not repeat it.
    assert!(error.contains("\"profile\": \"endfb8\""), "{error}");
    let mut with_profile = geometry.clone();
    with_profile.profile = Some("endfb8".into());
    let error = PreparedGeometry::from_evaluations(
        &with_profile,
        &[("w184.endf".to_owned(), "not an ENDF tape".to_owned())],
    )
    .unwrap_err();
    assert!(error.contains("w184.endf"), "{error}");
    assert!(!error.contains("may need"), "{error}");
    let mut bad = geometry.clone();
    bad.length_cm = f64::NAN;
    assert!(PreparedGeometry::from_evaluations(&bad, &[]).is_err());
    let mut bad = geometry;
    bad.reactions = "elastic".into();
    assert!(PreparedGeometry::from_evaluations(&bad, &[]).is_err());
}

#[test]
fn resonance_peak_cross_section_scales_inversely_with_energy() {
    // Same widths and spins: sigma_peak = 4 pi/k^2 g Gn/G with k^2 ~ E.
    let a = ResonanceLine::from_widths(10.0, 0.5, 0.0, 100.0, 1e-3, 1e-2, 1.1e-2).unwrap();
    let b = ResonanceLine::from_widths(40.0, 0.5, 0.0, 100.0, 1e-3, 1e-2, 1.1e-2).unwrap();
    assert!((a.peak_b / b.peak_b - 4.0).abs() < 1e-12);
    // g = (2J+1)/(2(2I+1)) = 1 for J = 1/2, I = 0.
    let wave = K_WAVE * 100.0 / 101.0 * 10.0_f64.sqrt();
    let want = 4.0 * std::f64::consts::PI / (wave * wave) * (1e-3 / 1.1e-2);
    assert!((a.peak_b - want).abs() < 1e-9 * want);
    assert!((a.capture_root - (1e-2_f64 / 1.1e-2).sqrt()).abs() < 1e-12);
}

fn test_evaluation(data: RangeData) -> ResonanceEvaluation {
    use actinv_data::resonance::{ResonanceIsotope, ResonanceRange};
    ResonanceEvaluation {
        za: 74183,
        awr: 181.0,
        isotopes: vec![ResonanceIsotope {
            zai: 74183,
            abundance: 1.0,
            fission_widths: false,
            ranges: vec![ResonanceRange {
                energy_min: 1e-5,
                energy_max: 1e4,
                lru: 1,
                lrf: 7,
                naps: 1,
                scattering_radius: None,
                data,
            }],
        }],
    }
}

/// One spin group of J=2 on a spin-3/2 target (A=181): capture, neutron
/// (l=0, radius 0.7) and fission channels.
fn rml_test_evaluation(
    reduced_widths: bool,
    resonances: Vec<actinv_data::resonance::RmlResonance>,
) -> ResonanceEvaluation {
    use actinv_data::resonance::{ParticlePair, RMatrixLimited, RmlChannel, SpinGroup};
    let pair = |mass_a: f64, mass_b: f64, mt: i32, penetrability: i32| ParticlePair {
        mass_a,
        mass_b,
        za: 0,
        zb: 74,
        spin_a: if mt == 2 { 0.5 } else { 0.0 },
        spin_b: if mt == 2 { 1.5 } else { 0.0 },
        q_value: 0.0,
        penetrability,
        shift: 0,
        mt,
        parity_a: 1,
        parity_b: 1,
    };
    let channel = |pair: usize, radius: f64| RmlChannel {
        pair,
        l: 0,
        spin: 0.0,
        boundary: 0.0,
        effective_radius: radius,
        true_radius: radius,
    };
    test_evaluation(RangeData::RMatrixLimited(RMatrixLimited {
        reduced_widths,
        krm: 3,
        particle_pairs: vec![
            pair(0.0, 182.0, 102, 0),
            pair(1.0, 181.0, 2, 1),
            pair(0.0, 182.0, 18, 0),
        ],
        spin_groups: vec![SpinGroup {
            spin: 2.0,
            parity: 1.0,
            channels: vec![channel(0, 0.0), channel(1, 0.7), channel(2, 0.0)],
            resonances,
            backgrounds: Vec::new(),
            phase_shifts: Vec::new(),
        }],
    }))
}

fn assert_line_close(got: &ResonanceLine, want: &ResonanceLine) {
    for (g, w) in [
        (got.energy_ev, want.energy_ev),
        (got.peak_b, want.peak_b),
        (got.capture_root, want.capture_root),
        (got.weight, want.weight),
    ] {
        assert!((g - w).abs() <= 1e-12 * w.abs(), "{g} vs {w}");
    }
}

#[test]
fn rml_lines_match_the_equivalent_breit_wigner_lines() {
    use actinv_data::resonance::{LegacyLGroup, LegacyResolved, LegacyResonance, RmlResonance};
    // Neutron 0.4, capture 0.02, fission 0.05 (listed with a sign); J=2 on
    // a target of spin 3/2 gives g = 5/8, not the I=0 value.
    let resonance = |energy: f64, widths: [f64; 3]| RmlResonance {
        energy,
        widths: widths.to_vec(),
    };
    let evaluation = rml_test_evaluation(
        false,
        vec![
            resonance(10.0, [0.02, 0.4, -0.05]),
            // A bound level, a resonance without capture and one without
            // a neutron width are not lines.
            resonance(-3.0, [0.02, 0.4, 0.0]),
            resonance(20.0, [0.0, 0.4, 0.05]),
            resonance(30.0, [0.02, 0.0, 0.05]),
            resonance(40.0, [0.01, 0.9, 0.0]),
        ],
    );
    let lines = resolved_lines(&evaluation, 74183).unwrap().lines;
    assert_eq!(lines.len(), 2);
    let legacy = |energy: f64, neutron: f64, capture: f64, fission: f64| LegacyResonance {
        energy,
        spin: 2.0,
        total: neutron + capture + fission,
        neutron,
        capture,
        fission_a: fission,
        fission_b: 0.0,
    };
    let breit_wigner = test_evaluation(RangeData::BreitWigner(LegacyResolved {
        spin: 1.5,
        ap: 0.7,
        groups: vec![LegacyLGroup {
            awri: 181.0,
            apl: 0.7,
            qx: 0.0,
            l: 0,
            lrx: 0,
            resonances: vec![legacy(10.0, 0.4, 0.02, 0.05), legacy(40.0, 0.9, 0.01, 0.0)],
        }],
    }));
    let expected = resolved_lines(&breit_wigner, 74183).unwrap().lines;
    assert_eq!(expected.len(), 2);
    for (got, want) in lines.iter().zip(&expected) {
        assert_line_close(got, want);
    }
    // g = (2J+1)/(2(2I+1)) = 5/8 rather than the I=0 value.
    let wave = K_WAVE * 181.0 / 182.0 * 10.0_f64.sqrt();
    let want = 4.0 * std::f64::consts::PI / (wave * wave) * 0.625 * (0.4 / 0.47);
    assert!((lines[0].peak_b - want).abs() <= 1e-12 * want);
}

#[test]
fn rml_reduced_widths_give_the_same_lines_as_listed_widths() {
    use actinv_data::resonance::RmlResonance;
    // Neutron l=0 channel with true radius 0.7: P = rho = k a.
    let widths = [(10.0, [0.02, 0.4, 0.05]), (250.0, [0.03, 0.8, 0.0])];
    let listed = rml_test_evaluation(
        false,
        widths
            .iter()
            .map(|&(energy, widths)| RmlResonance {
                energy,
                widths: widths.to_vec(),
            })
            .collect(),
    );
    let reduced = rml_test_evaluation(
        true,
        widths
            .iter()
            .map(|&(energy, widths)| {
                let wave = K_WAVE * 181.0 / 182.0 * f64::sqrt(energy);
                let penetrability = wave * 0.7;
                RmlResonance {
                    energy,
                    widths: vec![
                        (widths[0] / 2.0).sqrt(),
                        (widths[1] / (2.0 * penetrability)).sqrt(),
                        (widths[2] / 2.0).sqrt(),
                    ],
                }
            })
            .collect(),
    );
    let from_listed = resolved_lines(&listed, 74183).unwrap().lines;
    let from_reduced = resolved_lines(&reduced, 74183).unwrap().lines;
    assert_eq!(from_listed.len(), 2);
    assert_eq!(from_reduced.len(), 2);
    for (got, want) in from_reduced.iter().zip(&from_listed) {
        assert_line_close(got, want);
    }
}

#[test]
fn rml_range_with_an_unclassifiable_channel_is_an_error() {
    use actinv_data::resonance::RmlResonance;
    let mut evaluation = rml_test_evaluation(
        false,
        vec![RmlResonance {
            energy: 10.0,
            widths: vec![0.02, 0.4, 0.05],
        }],
    );
    let RangeData::RMatrixLimited(rml) = &mut evaluation.isotopes[0].ranges[0].data else {
        unreachable!("fixture is R-matrix limited");
    };
    rml.spin_groups[0].channels[2].pair = 7;
    let error = resolved_lines(&evaluation, 74183).unwrap_err();
    assert!(error.contains("LRF=7"), "{error}");
    assert!(error.contains("particle pair 8"), "{error}");
}

// ---- P140 regressions (SG-01, SG-03, SG-07): they assert the intended behaviour ----

/// The cards of one ENDF-6 section: six right-aligned 11-column fields per record, then SEND.
fn p140_section(mat: i32, mf: i32, mt: i32, records: &[Vec<String>]) -> Vec<String> {
    let mut lines: Vec<String> = records
        .iter()
        .enumerate()
        .map(|(index, record)| {
            let mut fields = record.clone();
            fields.resize(6, "0".to_owned());
            let body: String = fields.iter().map(|field| format!("{field:>11}")).collect();
            format!("{body}{mat:>4}{mf:>2}{mt:>3}{:>5}", index + 1)
        })
        .collect();
    lines.push(format!("{:66}{mat:>4}{mf:>2}{:>3}{:>5}", "", 0, 99_999));
    lines
}

/// One MF=2 isotope: its ZAI and ranges, each range (EL, EH, levels as [E, J, GN, GG]).
type P140Isotope = (i32, Vec<(f64, f64, Vec<[f64; 4]>)>);

/// A neutron ENDF tape (one MAT) whose MF=2/MT=151 holds one single-level Breit-Wigner
/// L-group per range of every isotope (target spin 0, no fission width).
fn p140_tape(mat: i32, za: i32, awr: f64, isotopes: &[P140Isotope]) -> String {
    let num = |value: f64| format!("{value:.6e}");
    let count = |value: usize| value.to_string();
    let mf1 = vec![
        vec![za.to_string(), num(awr)],
        vec![],
        vec![
            num(1.0),
            num(2.0e7),
            "0".into(),
            "0".into(),
            "10".into(),
            "6".into(),
        ],
        vec![],
    ];
    let mut mf2 = vec![vec![
        za.to_string(),
        num(awr),
        "0".into(),
        "0".into(),
        count(isotopes.len()),
        "0".into(),
    ]];
    for (zai, ranges) in isotopes {
        mf2.push(vec![
            zai.to_string(),
            num(1.0),
            "0".into(),
            "0".into(),
            count(ranges.len()),
            "0".into(),
        ]);
        for (low, high, rows) in ranges {
            mf2.push(vec![
                num(*low),
                num(*high),
                "1".into(),
                "1".into(),
                "0".into(),
                "0".into(),
            ]);
            mf2.push(vec![
                num(0.0),
                num(0.7),
                "0".into(),
                "0".into(),
                "1".into(),
                "0".into(),
            ]);
            mf2.push(vec![
                num(awr),
                num(0.0),
                "0".into(),
                "0".into(),
                count(6 * rows.len()),
                count(rows.len()),
            ]);
            for [energy, spin, neutron, capture] in rows {
                mf2.push(vec![
                    num(*energy),
                    num(*spin),
                    num(neutron + capture),
                    num(*neutron),
                    num(*capture),
                    num(0.0),
                ]);
            }
        }
    }
    let mut lines = p140_section(mat, 1, 451, &mf1);
    lines.extend(p140_section(mat, 2, 151, &mf2));
    lines.join("\n")
}

fn p140_geometry_spec() -> crate::spec::SelfShieldingGeometry {
    serde_json::from_value(serde_json::json!({
        "shape": "foil",
        "length_cm": 0.01,
        "density_g_cm3": 19.3,
        "resonance_files": [{"path": "w.endf", "sha256": "0".repeat(64)}],
    }))
    .unwrap()
}

/// W186 with a resolved range of 1e-5 .. 1e4 eV: levels at 10 and 200 eV lie inside it, the one
/// at 12 000 eV is an R-matrix pole above the range (like W186's three levels near 10.1-10.4 keV).
fn p140_w186_geometry() -> PreparedGeometry {
    let tape = p140_tape(
        7437,
        74186,
        183.0,
        &[(
            74186,
            vec![(
                1e-5,
                1e4,
                vec![
                    [10.0, 0.5, 1e-3, 5e-2],
                    [200.0, 0.5, 2e-3, 6e-2],
                    [12_000.0, 0.5, 5e-3, 4e-2],
                ],
            )],
        )],
    );
    PreparedGeometry::from_evaluations(&p140_geometry_spec(), &[("w186.endf".to_owned(), tape)])
        .expect("the synthetic tape parses")
}

#[test]
fn geometry_profile_normalizes_the_tape_before_parsing() {
    let tape = p140_tape(
        7437,
        74186,
        183.0,
        &[(74186, vec![(1e-5, 1e4, vec![[10.0, 0.5, 1e-3, 5e-2]])])],
    );
    let none = PreparedGeometry::from_evaluations(
        &p140_geometry_spec(),
        &[("w186.endf".to_owned(), tape.clone())],
    )
    .unwrap();
    // A tape with nothing to repair reads identically under every profile.
    for profile in ["endfb8", "tendl"] {
        let mut spec = p140_geometry_spec();
        spec.profile = Some(profile.into());
        let prepared =
            PreparedGeometry::from_evaluations(&spec, &[("w186.endf".to_owned(), tape.clone())])
                .unwrap();
        assert_eq!(prepared.lines.len(), none.lines.len(), "{profile}");
        assert_eq!(prepared.lines[&(74186, 0)].len(), 1, "{profile}");
    }
    // An unknown profile is refused before any file is read.
    let mut spec = p140_geometry_spec();
    spec.profile = Some("bogus".into());
    let error = PreparedGeometry::from_evaluations(&spec, &[]).unwrap_err();
    assert!(error.contains("bogus"), "{error}");
}

#[test]
fn p140_sg01_resonances_above_the_resolved_range_are_not_shielding_peaks() {
    let geometry = p140_w186_geometry();
    // Expected: the level above EH is clipped away. Current code keeps all three.
    assert_eq!(
        geometry.lines[&(74186, 0)].len(),
        2,
        "a level above the evaluation's EH must not become a shielding line"
    );
    let atoms = BTreeMap::from([((74186, 0), 3.0e21)]);
    // Groups: [1, 100), [100, 1e4), [1e4, 1e5). The 12 000 eV level would land in group 2.
    let plan = geometry
        .plan(&atoms, &[1.0, 100.0, 1.0e4, 1.0e5], false)
        .unwrap();
    let rows = &plan.geometry.as_ref().unwrap().factors["W186"];
    assert!(
        rows.iter().all(|row| row.group != 2),
        "no applied factor may exist above EH: {rows:?}"
    );
    assert_eq!(rows.iter().map(|row| row.resonances).sum::<usize>(), 2);
    assert!(plan.row_scales(74186, 0, 102).unwrap().get(&2).is_none());
}

#[test]
fn p140_sg01_every_arm_keeps_only_levels_inside_its_own_range() {
    use actinv_data::resonance::{
        LegacyLGroup, LegacyResolved, LegacyResonance, ResonanceIsotope, ResonanceRange,
        RmlResonance,
    };
    let legacy_range = |low: f64, high: f64, energies: &[f64], reich_moore: bool| {
        let resolved = LegacyResolved {
            spin: 0.0,
            ap: 0.7,
            groups: vec![LegacyLGroup {
                awri: 183.0,
                apl: 0.7,
                qx: 0.0,
                l: 0,
                lrx: 0,
                resonances: energies
                    .iter()
                    .map(|&energy| LegacyResonance {
                        energy,
                        spin: 0.5,
                        total: 5.1e-2,
                        neutron: 1e-3,
                        capture: 5e-2,
                        fission_a: 0.0,
                        fission_b: 0.0,
                    })
                    .collect(),
            }],
        };
        ResonanceRange {
            energy_min: low,
            energy_max: high,
            lru: 1,
            lrf: if reich_moore { 3 } else { 1 },
            naps: 1,
            scattering_radius: None,
            data: if reich_moore {
                RangeData::ReichMoore(resolved)
            } else {
                RangeData::BreitWigner(resolved)
            },
        }
    };
    let rml_range = |low: f64, high: f64, energies: &[f64]| {
        let mut range = rml_test_evaluation(
            false,
            energies
                .iter()
                .map(|&energy| RmlResonance {
                    energy,
                    widths: vec![0.02, 0.4, 0.05],
                })
                .collect(),
        )
        .isotopes
        .remove(0)
        .ranges
        .remove(0);
        range.energy_min = low;
        range.energy_max = high;
        range
    };
    let evaluation = |ranges: Vec<ResonanceRange>| ResonanceEvaluation {
        za: 74183,
        awr: 181.0,
        isotopes: vec![ResonanceIsotope {
            zai: 74183,
            abundance: 1.0,
            fission_widths: false,
            ranges,
        }],
    };
    // Range 1 spans 1e-5 .. 100 eV, range 2 spans 100 .. 1e4 eV. Each lists one level below its
    // lower edge, one above its upper edge (150 eV belongs to range 2's span, but it is range
    // 1's parameter) and one inside.
    for (arm, ranges) in [
        (
            "Breit-Wigner",
            vec![
                legacy_range(1e-5, 100.0, &[1e-7, 50.0, 150.0], false),
                legacy_range(100.0, 1e4, &[500.0, 2.0e4, 20.0], false),
            ],
        ),
        (
            "Reich-Moore",
            vec![
                legacy_range(1e-5, 100.0, &[1e-7, 50.0, 150.0], true),
                legacy_range(100.0, 1e4, &[500.0, 2.0e4, 20.0], true),
            ],
        ),
        (
            "R-matrix limited",
            vec![
                rml_range(1e-5, 100.0, &[1e-7, 50.0, 150.0]),
                rml_range(100.0, 1e4, &[500.0, 2.0e4, 20.0]),
            ],
        ),
    ] {
        let mut energies: Vec<f64> = resolved_lines(&evaluation(ranges), 74183)
            .unwrap()
            .lines
            .iter()
            .map(|line| line.energy_ev)
            .collect();
        energies.sort_by(f64::total_cmp);
        assert_eq!(energies, vec![50.0, 500.0], "{arm} arm");
    }
}

#[test]
fn p140_sg01_geometry_ledger_counts_the_levels_it_dropped() {
    let atoms = BTreeMap::from([((74186, 0), 3.0e21)]);
    let plan = p140_w186_geometry()
        .plan(&atoms, &[1.0, 100.0, 1.0e4, 1.0e5], false)
        .unwrap();
    let report = serde_json::to_value(plan.geometry.as_ref().unwrap()).unwrap();
    assert_eq!(
        report["resonances_outside_range"]["W186"], 1,
        "the geometry ledger must count levels clipped to [EL, EH]: {report}"
    );
}

#[test]
fn p140_sg03_choose_element_reports_isotopes_without_files_as_uncovered() {
    let atoms = BTreeMap::from([((74184, 0), 3.0e21), ((74186, 0), 2.0e21)]);
    let bounds = [1.0, 100.0, 1.0e4];
    let mut geometry = toy_geometry(0.01, false);
    // Choosing the element selects W184 (supplied) and W186 (no file): the latter is uncovered,
    // exactly as without `choose`. Current code refuses the whole run.
    geometry.choose = vec![("W".to_owned(), ChooseEntry::Element(74))];
    let plan = geometry
        .plan(&atoms, &bounds, false)
        .expect("an element entry must not fail because one isotope has no file");
    assert_eq!(plan.uncovered_targets, vec!["W186".to_owned()]);
    assert!(plan.row_scales(74184, 0, 102).is_some());
    assert!(plan.row_scales(74186, 0, 102).is_none());
    // require_shielding_complete still turns the gap into an error.
    let error = geometry.plan(&atoms, &bounds, true).unwrap_err();
    assert!(error.contains("W186"), "{error}");
    // An explicit nuclide entry without a file stays a hard error.
    geometry.choose = vec![("W186".to_owned(), ChooseEntry::Nuclide(74186, 0))];
    let error = geometry.plan(&atoms, &bounds, false).unwrap_err();
    assert!(error.contains("W186"), "{error}");
}

#[test]
fn p140_sg07_natural_element_evaluation_is_keyed_by_isotope_or_refused_clearly() {
    // One MAT with ZA 40000 and two MF=2 isotopes, as a JEFF natural-element file has.
    let tape = p140_tape(
        4000,
        40000,
        91.22,
        &[
            (40090, vec![(1e-5, 1e4, vec![[10.0, 0.5, 1e-3, 5e-2]])]),
            (40091, vec![(1e-5, 1e4, vec![[20.0, 0.5, 2e-3, 6e-2]])]),
        ],
    );
    match PreparedGeometry::from_evaluations(&p140_geometry_spec(), &[("zr.endf".to_owned(), tape)])
    {
        Err(error) => assert!(
            error.contains("isotope"),
            "a multi-isotope refusal must say so: {error}"
        ),
        Ok(geometry) => {
            assert!(geometry.lines.contains_key(&(40090, 0)));
            assert!(geometry.lines.contains_key(&(40091, 0)));
        }
    }
}

#[test]
fn p140_sg07_multi_isotope_material_does_not_silently_drop_isotopes() {
    // The MAT's ZA equals the first isotope's, so the ad hoc filter keeps only that one.
    let tape = p140_tape(
        4009,
        40090,
        89.13,
        &[
            (40090, vec![(1e-5, 1e4, vec![[10.0, 0.5, 1e-3, 5e-2]])]),
            (40091, vec![(1e-5, 1e4, vec![[20.0, 0.5, 2e-3, 6e-2]])]),
        ],
    );
    match PreparedGeometry::from_evaluations(
        &p140_geometry_spec(),
        &[("zr90.endf".to_owned(), tape)],
    ) {
        Err(error) => assert!(error.contains("isotope"), "{error}"),
        Ok(geometry) => {
            assert!(geometry.lines.contains_key(&(40090, 0)));
            assert!(
                geometry.lines.contains_key(&(40091, 0)),
                "Zr91 was dropped without a word"
            );
        }
    }
}

#[test]
fn p140_sg07_isotope_zai_differing_from_the_mat_za_is_not_accepted_under_the_mat_name() {
    // MAT ZA 74186 whose single MF=2 isotope is W184: its levels must not be filed under W186.
    let tape = p140_tape(
        7437,
        74186,
        183.0,
        &[(74184, vec![(1e-5, 1e4, vec![[10.0, 0.5, 1e-3, 5e-2]])])],
    );
    match PreparedGeometry::from_evaluations(&p140_geometry_spec(), &[("w.endf".to_owned(), tape)])
    {
        Err(_) => {}
        Ok(geometry) => assert!(
            !geometry.lines.contains_key(&(74186, 0)),
            "W184 levels were silently registered as W186"
        ),
    }
}

// ---- Mixture self-shielding ----

/// Pointwise data on a log-uniform grid of `points` over `[low, high]` from an analytic channel function
/// returning (total, elastic, fission, capture).
fn analytic_xs(
    low: f64,
    high: f64,
    points: usize,
    ranges: Vec<(f64, f64)>,
    channels: &dyn Fn(f64) -> [f64; 4],
) -> PointwiseXs {
    let mut energy: Vec<f64> = (0..points)
        .map(|i| low * (high / low).powf(i as f64 / (points - 1) as f64))
        .collect();
    energy[0] = low;
    energy[points - 1] = high;
    let mut sigma: [Vec<f64>; 4] = Default::default();
    for &e in &energy {
        for (column, value) in sigma.iter_mut().zip(channels(e)) {
            column.push(value);
        }
    }
    PointwiseXs {
        energy,
        sigma,
        ranges,
        clips: Vec::new(),
    }
}

fn lorentzian(e: f64, peak_b: f64, e0: f64, width: f64) -> f64 {
    let half = width / 2.0;
    peak_b * half * half / ((e - e0) * (e - e0) + half * half)
}

/// A constant 5 b elastic channel plus a Lorentzian capture channel (peak 1000 b at 10 eV, width 2 eV).
fn lorentzian_channels(e: f64) -> [f64; 4] {
    let capture = lorentzian(e, 1000.0, 10.0, 2.0);
    [5.0 + capture, 5.0, 0.0, capture]
}

/// Composite Simpson integral of `f` on `[a, b]` with `n` (even) intervals.
fn simpson(f: &dyn Fn(f64) -> f64, a: f64, b: f64, n: usize) -> f64 {
    let h = (b - a) / n as f64;
    let mut sum = f(a) + f(b);
    for i in 1..n {
        sum += f(a + h * i as f64) * if i % 2 == 1 { 4.0 } else { 2.0 };
    }
    sum * h / 3.0
}

#[test]
fn mixture_constant_cross_sections_are_unshielded() {
    let flat = analytic_xs(1.0, 100.0, 50, vec![(1.0, 100.0)], &|_| {
        [12.0, 10.0, 1.0, 1.0]
    });
    let other = analytic_xs(1.0, 100.0, 7, vec![(1.0, 100.0)], &|_| {
        [30.0, 30.0, 0.0, 0.0]
    });
    let nuclides = BTreeMap::from([((26056, 0), flat), ((74186, 0), other)]);
    let atoms = BTreeMap::from([((26056, 0), 1.0), ((74186, 0), 2.0)]);
    let scales = mixture_scales(&nuclides, &atoms, 3.0, &[1.0, 10.0, 100.0]).unwrap();
    assert!(!scales[&(26056, 0)][0].is_empty());
    for channels in scales.values() {
        for map in channels {
            for (group, scale) in map {
                assert_eq!(*scale, 1.0, "group {group}");
            }
        }
    }
}

#[test]
fn mixture_flux_depression_matches_a_direct_numerical_integration() {
    let resonant = analytic_xs(
        1.0,
        100.0,
        200_001,
        vec![(1.0, 100.0)],
        &lorentzian_channels,
    );
    let diluent = analytic_xs(1.0, 100.0, 2, Vec::new(), &|_| [8.0, 8.0, 0.0, 0.0]);
    let nuclides = BTreeMap::from([((74186, 0), resonant), ((26056, 0), diluent)]);
    let atoms = BTreeMap::from([((74186, 0), 1.0), ((26056, 0), 3.0)]);
    let scales = mixture_scales(&nuclides, &atoms, 0.0, &[1.0, 100.0]).unwrap();
    // The diluent has no resolved range: no scales.
    assert!(scales[&(26056, 0)].iter().all(|map| map.is_empty()));
    // Direct integration in u = ln E with the analytic functions.
    let u_max = 100.0f64.ln();
    let mixture_total = |e: f64| lorentzian_channels(e)[0] + 3.0 * 8.0;
    let flux = |u: f64| 1.0 / mixture_total(u.exp());
    let n = 2_000_000;
    let flux_integral = simpson(&flux, 0.0, u_max, n);
    for (channel, name) in [(0, "total"), (3, "capture")] {
        let sigma = |u: f64| lorentzian_channels(u.exp())[channel];
        let weighted = simpson(&|u| sigma(u) * flux(u), 0.0, u_max, n) / flux_integral;
        let infinite = simpson(&sigma, 0.0, u_max, n) / u_max;
        let want = weighted / infinite;
        let got = scales[&(74186, 0)][channel][&0];
        assert!(
            want < 0.95,
            "{name}: the test resonance must shield, got {want}"
        );
        assert!(
            ((got - want) / want).abs() < 1e-6,
            "{name}: got {got}, want {want}"
        );
    }
    // A channel without resonance structure and constant weight inside the mixture is unshielded.
    assert_eq!(scales[&(74186, 0)][1][&0], 1.0);
    // A zero channel has no infinite-dilution integral and keeps scale 1 (absent).
    assert!(scales[&(74186, 0)][2].is_empty());
}

#[test]
fn mixture_range_edge_group_is_integrated_whole() {
    let resonant = |ranges: Vec<(f64, f64)>| {
        analytic_xs(1.0, 100.0, 20_001, ranges, &|e| {
            let capture = lorentzian(e, 500.0, 3.0, 1.0);
            [5.0 + capture, 5.0, 0.0, capture]
        })
    };
    let atoms = BTreeMap::from([((74186, 0), 1.0)]);
    // Resolved range [1, 10]: group [1, 10] lies inside it, group [10, 100] outside.
    let nuclides = BTreeMap::from([((74186, 0), resonant(vec![(1.0, 10.0)]))]);
    let split = mixture_scales(&nuclides, &atoms, 0.0, &[1.0, 10.0, 100.0]).unwrap();
    let split_capture = &split[&(74186, 0)][3];
    let f = split_capture[&0];
    assert!(f < 0.95, "the resonance must shield, got {f}");
    assert!(!split_capture.contains_key(&1));
    // Against the single group [1, 100], which the range only half covers, the whole group is integrated:
    // the factor is the one a range spanning the group gives, not a lethargy blend of f with 1.
    let edge = mixture_scales(&nuclides, &atoms, 0.0, &[1.0, 100.0]).unwrap();
    let spanning = BTreeMap::from([((74186, 0), resonant(vec![(1.0, 100.0)]))]);
    let whole = mixture_scales(&spanning, &atoms, 0.0, &[1.0, 100.0]).unwrap();
    let got = edge[&(74186, 0)][3][&0];
    let want = whole[&(74186, 0)][3][&0];
    assert_eq!(got, want);
    // The resonance holds nearly all of the group's capture, so the whole group shields at least as much as
    // its resonant half: the old blend 1 - c (1 - f) (here 1 - (1 - f)/2) understated it.
    assert!(got <= f, "got {got}, resonant half {f}");
    assert!(got < 1.0 - 0.5 * (1.0 - f));
}

fn p140_mixture_spec() -> crate::spec::SelfShieldingMixture {
    serde_json::from_value(serde_json::json!({
        "evaluation_files": [{"path": "w186.endf", "sha256": "0".repeat(64)}],
    }))
    .unwrap()
}

fn p140_w186_mixture(spec: &crate::spec::SelfShieldingMixture) -> Result<PreparedMixture, String> {
    let tape = p140_tape(
        7437,
        74186,
        183.0,
        &[(74186, vec![(1e-5, 1e4, vec![[10.0, 0.5, 1e-3, 5e-2]])])],
    );
    PreparedMixture::from_evaluations(spec, &[("w186.endf".to_owned(), tape)])
}

#[test]
fn mixture_capture_scale_rises_toward_one_with_dilution() {
    let mixture = p140_w186_mixture(&p140_mixture_spec()).expect("the synthetic tape parses");
    let boundaries = [1.0, 5.0, 20.0, 100.0];
    let mut previous = 0.0;
    let mut last = None;
    for diluent in [0.0, 10.0, 1e3, 1e5] {
        let mut composition = BTreeMap::from([((74186, 0), 1.0)]);
        if diluent > 0.0 {
            composition.insert((26056, 0), diluent);
        }
        let plan = mixture
            .plan(&composition, &boundaries, 300.0, false)
            .expect("the mixture plan builds");
        let scale = plan
            .row_scales(74186, 0, 102)
            .expect("W186 capture is shielded")[&1];
        assert!(
            scale > previous && scale <= 1.0,
            "diluent {diluent}: {scale} after {previous}"
        );
        previous = scale;
        last = Some(plan);
    }
    assert!(previous > 0.95, "{previous}");
    let plan = last.unwrap();
    let report = plan.mixture.as_ref().expect("mixture report");
    assert_eq!(report.mode, "mixture");
    assert_eq!(report.covered, vec!["W186".to_owned()]);
    assert_eq!(report.background_estimated, vec!["Fe56".to_owned()]);
    assert_eq!(plan.uncovered_targets, vec!["Fe56".to_owned()]);
    let summary = &report.scales["W186"]["capture"];
    assert!(summary.groups >= 1 && summary.min_scale <= previous);
    assert!(plan.applied["W186"].contains_key(&1));
    assert!(plan.geometry.is_none());
}

#[test]
fn mixture_memo_reuses_tables_and_plans_without_changing_them() {
    use rayon::prelude::*;
    let boundaries = [1.0, 5.0, 20.0, 100.0];
    let pure = BTreeMap::from([((74186, 0), 1.0)]);
    let diluted = BTreeMap::from([((74186, 0), 1.0), ((26056, 0), 10.0)]);
    let fresh = |composition: &BTreeMap<(i32, i32), f64>, temperature: f64| {
        p140_w186_mixture(&p140_mixture_spec())
            .unwrap()
            .plan(composition, &boundaries, temperature, false)
            .unwrap()
            .applied
    };
    let mixture = p140_w186_mixture(&p140_mixture_spec()).unwrap();
    // Many regions of two materials planned concurrently, as a mesh does: each plan equals one built from a
    // fresh mixture, the W-186 table is kept once, and each composition's plan once.
    let compositions: Vec<_> = (0..16)
        .map(|i| if i % 2 == 0 { &pure } else { &diluted })
        .collect();
    let plans: Vec<_> = compositions
        .par_iter()
        .map(|composition| {
            mixture
                .plan(composition, &boundaries, 300.0, false)
                .unwrap()
                .applied
        })
        .collect();
    let (expected_pure, expected_diluted) = (fresh(&pure, 300.0), fresh(&diluted, 300.0));
    assert_ne!(expected_pure, expected_diluted);
    for (i, applied) in plans.iter().enumerate() {
        let expected = if i % 2 == 0 {
            &expected_pure
        } else {
            &expected_diluted
        };
        assert_eq!(applied, expected, "region {i}");
    }
    assert_eq!(mixture.pointwise.lock().unwrap().len(), 1);
    assert_eq!(mixture.plans.lock().unwrap().len(), 2);
    // Another temperature is another table.
    let warm = mixture.plan(&pure, &boundaries, 600.0, false).unwrap();
    assert_eq!(warm.applied, fresh(&pure, 600.0));
    assert_eq!(mixture.pointwise.lock().unwrap().len(), 2);
    // A refused plan is not kept.
    assert!(mixture.plan(&pure, &boundaries, 0.0, false).is_err());
    assert_eq!(mixture.plans.lock().unwrap().len(), 3);
}

#[test]
fn mixture_pointwise_tables_reproduce_the_reconstructed_plan() {
    let boundaries = [1.0, 5.0, 20.0, 100.0];
    let composition = BTreeMap::from([((74186, 0), 1.0), ((26056, 0), 10.0)]);
    let evaluated = p140_w186_mixture(&p140_mixture_spec()).unwrap();
    let groups = GroupStructure {
        name: "test".into(),
        boundaries_ev: boundaries.to_vec(),
    };
    let xs = evaluated.pointwise((74186, 0), &groups, 300.0).unwrap();
    let table = |nuclide: &str, temperature: f64| {
        serde_json::json!({
            "format": "actinv-pointwise-1", "nuclide": nuclide, "temperature_K": temperature,
            "energy_eV": xs.energy, "total_b": xs.sigma[0], "elastic_b": xs.sigma[1],
            "capture_b": xs.sigma[3], "source": {"test": true},
        })
        .to_string()
    };
    let spec: crate::spec::SelfShieldingMixture = serde_json::from_value(serde_json::json!({
        "pointwise_files": [{"path": "w186.json", "sha256": "0".repeat(64)}],
    }))
    .unwrap();
    let pointwise =
        PreparedMixture::from_files(&spec, &[("w186.json".into(), table("W186", 300.4))]).unwrap();
    let expected = evaluated
        .plan(&composition, &boundaries, 300.0, false)
        .unwrap();
    let got = pointwise
        .plan(&composition, &boundaries, 300.0, false)
        .unwrap();
    assert_eq!(got.applied, expected.applied);
    let report = got.mixture.as_ref().unwrap();
    assert_eq!(report.pointwise_temperatures_K["W186"], 300.4);
    assert!(expected
        .mixture
        .as_ref()
        .unwrap()
        .pointwise_temperatures_K
        .is_empty());
    // A table broadened for another temperature is refused, not silently used.
    let error = pointwise
        .plan(&composition, &boundaries, 600.0, false)
        .unwrap_err();
    assert!(
        error.contains("300.4 K") && error.contains("600 K"),
        "{error}"
    );
    let refused = |text: String| {
        PreparedMixture::from_files(&spec, &[("bad.json".into(), text)]).unwrap_err()
    };
    assert!(refused(table("Fe", 300.0)).contains("element"));
    assert!(refused(table("W186", 300.0).replace("pointwise-1", "pointwise-2")).contains("format"));
    let mut short: serde_json::Value = serde_json::from_str(&table("W186", 300.0)).unwrap();
    short["capture_b"].as_array_mut().unwrap().pop();
    assert!(refused(short.to_string()).contains("capture has"));
    let mut negative: serde_json::Value = serde_json::from_str(&table("W186", 300.0)).unwrap();
    negative["elastic_b"][0] = serde_json::json!(-1.0);
    assert!(refused(negative.to_string()).contains("nonnegative"));
    let doubled = PreparedMixture::from_files(
        &spec,
        &[
            ("a.json".into(), table("W186", 300.0)),
            ("b.json".into(), table("W186", 300.0)),
        ],
    )
    .unwrap_err();
    assert!(doubled.contains("more than once"), "{doubled}");
}

#[test]
fn mixture_clips_a_negative_zero_k_elastic_and_reports_it() {
    // A negative MF=3 elastic background under the resonance (ENDF/B-VIII.1 Fe-54 has one above 1 keV) makes the
    // 0 K elastic negative away from the peak; mixture mode sets it to zero as NJOY RECONR does, and says so.
    let mut mixture = p140_w186_mixture(&p140_mixture_spec()).expect("the synthetic tape parses");
    mixture
        .evaluations
        .get_mut(&(74186, 0))
        .expect("W186 evaluation")
        .mf3
        .insert(
            2,
            Tabulated {
                interpolation: vec![(2, 2)],
                x: vec![1e-5, 2e7],
                y: vec![-50.0, -50.0],
            },
        );
    let composition = BTreeMap::from([((74186, 0), 1.0)]);
    let plan = mixture
        .plan(&composition, &[1.0, 5.0, 20.0, 100.0], 300.0, false)
        .expect("a negative 0 K elastic is clipped, not refused");
    let clips = &plan.mixture.as_ref().expect("mixture report").zero_k_clips["W186"];
    assert_eq!(clips.len(), 1);
    assert_eq!(clips[0].mt, 2);
    assert!(clips[0].points > 0 && clips[0].min_barn < 0.0, "{clips:?}");
    let unclipped = p140_w186_mixture(&p140_mixture_spec())
        .unwrap()
        .plan(&composition, &[1.0, 5.0, 20.0, 100.0], 300.0, false)
        .unwrap();
    assert!(unclipped.mixture.unwrap().zero_k_clips.is_empty());
}

#[test]
fn mixture_completeness_and_unusable_inputs_are_refused() {
    let mut spec = p140_mixture_spec();
    spec.require_complete = true;
    let mixture = p140_w186_mixture(&spec).unwrap();
    let boundaries = [1.0, 5.0, 20.0, 100.0];
    let composition = BTreeMap::from([((74186, 0), 1.0), ((26056, 0), 1.0)]);
    let error = mixture
        .plan(&composition, &boundaries, 300.0, false)
        .unwrap_err();
    assert!(error.contains("Fe56"), "{error}");
    // A trace nuclide below 1e-6 atom fraction does not trip require_complete.
    let trace = BTreeMap::from([((74186, 0), 1.0), ((26056, 0), 1e-9)]);
    assert!(mixture.plan(&trace, &boundaries, 300.0, false).is_ok());
    // The spec's own require_shielding_complete refuses any uncovered nuclide.
    let error = mixture.plan(&trace, &boundaries, 300.0, true).unwrap_err();
    assert!(error.contains("Fe56"), "{error}");
    // No supplied nuclide in the material, a bad temperature and bad boundaries.
    let iron = BTreeMap::from([((26056, 0), 1.0)]);
    let error = mixture.plan(&iron, &boundaries, 300.0, false).unwrap_err();
    assert!(error.contains("no nuclide"), "{error}");
    assert!(mixture.plan(&trace, &boundaries, 0.0, false).is_err());
    assert!(mixture.plan(&trace, &[5.0, 1.0], 300.0, false).is_err());
    // An unknown profile is refused before any file is read.
    let mut spec = p140_mixture_spec();
    spec.profile = Some("bogus".into());
    let error = PreparedMixture::from_evaluations(&spec, &[]).unwrap_err();
    assert!(error.contains("bogus"), "{error}");
    // A tape that is not ENDF names the file.
    let error = PreparedMixture::from_evaluations(
        &p140_mixture_spec(),
        &[("w186.endf".to_owned(), "not an ENDF tape".to_owned())],
    )
    .unwrap_err();
    assert!(error.contains("w186.endf"), "{error}");
}

#[test]
fn analytic_sigma_p_is_the_channel_radius_estimate() {
    // A = 56: a = 0.123*56^(1/3)+0.08 = 0.551 (1e-12 cm), 4*pi*a^2*(57/56)^2 = 3.95 b.
    let radius = 0.123 * 56.0f64.cbrt() + 0.08;
    let want = 4.0 * std::f64::consts::PI * radius * radius * (57.0f64 / 56.0).powi(2);
    assert!((analytic_sigma_p_b(26056) - want).abs() < 1e-12);
    // Potential scattering of medium and heavy nuclei is a few barns (Fe-56 R' = 5.4 fm gives 3.7 b,
    // O-16 about 3.8 b); an estimate a hundred times smaller understated the dilution.
    for za in [8016, 26056, 74184] {
        let sigma_p = analytic_sigma_p_b(za);
        assert!((1.0..20.0).contains(&sigma_p), "{za}: {sigma_p} b");
    }
}

#[test]
fn ascending_interpolation_matches_clamped_interpolation_bit_for_bit() {
    let xs = analytic_xs(1.0, 1.0e4, 401, vec![(1.0, 1.0e4)], &|e| {
        [
            5.0 + lorentzian(e, 1000.0, 10.0, 2.0),
            5.0,
            0.1 * e.sqrt(),
            lorentzian(e, 1000.0, 10.0, 2.0),
        ]
    });
    // Below and above the grid, exact grid points (repeated), and points between them.
    let mut nodes = vec![0.5, 1.0, 1.0];
    nodes.extend(xs.energy.iter().step_by(7).copied());
    nodes.extend((1..300).map(|i| 1.03f64.powi(i)));
    nodes.extend([1.0e4, 2.0e4]);
    nodes.sort_by(f64::total_cmp);
    for start in [0, 1, 5, nodes.len() - 2] {
        let walked = interpolate_ascending(&xs, &nodes[start..]);
        for (&e, row) in nodes[start..].iter().zip(&walked) {
            for (c, (value, y)) in row.iter().zip(&xs.sigma).enumerate() {
                let want = interpolate_clamped(&xs.energy, y, e);
                assert_eq!(value.to_bits(), want.to_bits(), "channel {c} at {e} eV");
            }
        }
    }
    assert!(interpolate_ascending(&xs, &[]).is_empty());
}

// ---- Mutation-pinning tests: exact values from the documented formulas ----

#[test]
fn resonance_line_pins_peak_capture_root_and_weight() {
    // E = 25 eV, J = 1 on a spin-1/2 target (g = 3/4), A = 50; the listed total (4e-3) lies below
    // Gn + Gg (5e-3), so Gamma = 5e-3.
    let line = ResonanceLine::from_widths(25.0, 1.0, 0.5, 50.0, 2e-3, 3e-3, 4e-3).unwrap();
    let wave = K_WAVE * 50.0 / 51.0 * 5.0;
    let fraction = 0.75 * 2e-3 / 5e-3;
    let peak = 4.0 * std::f64::consts::PI / (wave * wave) * fraction;
    assert_eq!(line.energy_ev, 25.0);
    assert!(
        (line.peak_b - peak).abs() <= 1e-12 * peak,
        "{}",
        line.peak_b
    );
    let root = (3e-3_f64 / 5e-3).sqrt();
    assert!((line.capture_root - root).abs() <= 1e-12 * root);
    let weight = 3e-3 / 625.0 * fraction;
    assert!(
        (line.weight - weight).abs() <= 1e-12 * weight,
        "{}",
        line.weight
    );
    // A listed total above the sum is used as it is.
    let wide = ResonanceLine::from_widths(25.0, 1.0, 0.5, 50.0, 2e-3, 3e-3, 1e-2).unwrap();
    let root = (3e-3_f64 / 1e-2).sqrt();
    assert!((wide.capture_root - root).abs() <= 1e-12 * root);
}

#[test]
fn resonance_line_rejects_each_unusable_input_on_its_own() {
    let ok = |energy: f64, spin: f64, target: f64, awri: f64, gn: f64, gg: f64, total: f64| {
        ResonanceLine::from_widths(energy, spin, target, awri, gn, gg, total)
    };
    assert!(ok(5.0, 0.5, 0.0, 183.0, 1e-3, 1e-2, 1.1e-2).is_some());
    assert!(ok(f64::INFINITY, 0.5, 0.0, 183.0, 1e-3, 1e-2, 1.1e-2).is_none());
    assert!(ok(5.0, f64::NAN, 0.0, 183.0, 1e-3, 1e-2, 1.1e-2).is_none());
    assert!(ok(5.0, 0.5, 0.0, 183.0, 1e-3, 1e-2, f64::INFINITY).is_none());
    assert!(ok(0.0, 0.5, 0.0, 183.0, 1e-3, 1e-2, 1.1e-2).is_none());
    assert!(ok(5.0, 0.5, 0.0, 0.0, 1e-3, 1e-2, 1.1e-2).is_none());
    assert!(ok(5.0, 0.5, -0.5, 183.0, 1e-3, 1e-2, 1.1e-2).is_none());
    assert!(ok(5.0, 0.5, 0.0, 183.0, -1e-3, 1e-2, 1.1e-2).is_none());
    assert!(ok(5.0, 0.5, 0.0, 183.0, 1e-3, -1e-2, 1.1e-2).is_none());
}

#[test]
fn resonance_line_z_is_the_product_of_its_five_factors() {
    let line = ResonanceLine {
        energy_ev: 1.0,
        peak_b: 2000.0,
        capture_root: 0.5,
        weight: 1.0,
    };
    let want = 1.0e22 * 2000.0 * crate::power::square_cm_per_barn() * 0.3 * 0.5;
    let got = line.z(1.0e22, 0.3);
    assert!((got - want).abs() <= 1e-12 * want, "{got} vs {want}");
    // Distinct, non-unit factors: swapping a product for a quotient changes the value.
    let other = 1.0e22 * 2000.0 * crate::power::square_cm_per_barn() * 0.6 * 0.5;
    assert!((line.z(1.0e22, 0.6) - other).abs() <= 1e-12 * other);
}

#[test]
fn sigmoid_factor_is_one_for_nan_and_negative_z() {
    assert_eq!(sigmoid_factor(f64::NAN), SIGMOID_A1);
    assert_eq!(sigmoid_factor(-1.0), SIGMOID_A1);
    assert_eq!(sigmoid_factor(-1.0e-30), SIGMOID_A1);
}

#[test]
fn shape_names_and_cylinder_length_with_unequal_dimensions() {
    assert_eq!(GeometryShape::Foil.name(), "foil");
    assert_eq!(GeometryShape::Wire.name(), "wire");
    assert_eq!(GeometryShape::Sphere.name(), "sphere");
    assert_eq!(GeometryShape::Cylinder.name(), "cylinder");
    for name in ["foil", "wire", "sphere", "cylinder"] {
        assert_eq!(GeometryShape::parse(name).unwrap().name(), name);
    }
    // 1.65 r h / (r + h) with r = 2, h = 3 (r = 1 hides a multiply-for-divide swap).
    let y = GeometryShape::Cylinder
        .effective_length_cm(2.0, Some(3.0))
        .unwrap();
    assert!((y - 1.98).abs() < 1e-15, "{y}");
    let y = GeometryShape::Cylinder
        .effective_length_cm(4.0, Some(0.5))
        .unwrap();
    assert!((y - 1.65 * 2.0 / 4.5).abs() < 1e-15, "{y}");
}

#[test]
fn reich_moore_total_width_sums_neutron_capture_and_both_fission_widths() {
    use actinv_data::resonance::{LegacyLGroup, LegacyResolved, LegacyResonance};
    let evaluation = test_evaluation(RangeData::ReichMoore(LegacyResolved {
        spin: 0.0,
        ap: 0.7,
        groups: vec![LegacyLGroup {
            awri: 181.0,
            apl: 0.7,
            qx: 0.0,
            l: 0,
            lrx: 0,
            resonances: vec![LegacyResonance {
                energy: 10.0,
                spin: 0.5,
                // ignored: Reich-Moore lists no total
                total: 123.0,
                neutron: 1e-3,
                capture: 2e-2,
                fission_a: -3e-3,
                fission_b: 4e-3,
            }],
        }],
    }));
    let lines = resolved_lines(&evaluation, 74183).unwrap().lines;
    assert_eq!(lines.len(), 1);
    // Gamma = 1e-3 + 2e-2 + |-3e-3| + 4e-3 = 0.028
    let want = ResonanceLine::from_widths(10.0, 0.5, 0.0, 181.0, 1e-3, 2e-2, 0.028).unwrap();
    assert_line_close(&lines[0], &want);
    let root = (2e-2_f64 / 0.028).sqrt();
    assert!((lines[0].capture_root - root).abs() <= 1e-12 * root);
}

#[test]
fn geometry_lines_on_group_boundaries_belong_to_the_group_they_open() {
    let mut geometry = toy_geometry(0.01, false);
    let template = geometry.lines[&(74184, 0)][1].clone();
    let at = |energy: f64| ResonanceLine {
        energy_ev: energy,
        ..template.clone()
    };
    // 1 eV opens group 0, 100 eV opens group 1, and 1e4 eV (the top boundary) is outside.
    geometry
        .lines
        .insert((74184, 0), vec![at(1.0), at(100.0), at(1.0e4)]);
    let atoms = BTreeMap::from([((74184, 0), 3.0e21)]);
    let plan = geometry.plan(&atoms, &[1.0, 100.0, 1.0e4], false).unwrap();
    let rows = &plan.geometry.as_ref().unwrap().factors["W184"];
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].group, rows[0].resonances), (0, 1));
    assert_eq!((rows[1].group, rows[1].resonances), (1, 1));
}

#[test]
fn geometry_boundary_structure_is_checked_part_by_part() {
    let atoms = BTreeMap::from([((74184, 0), 3.0e21)]);
    let plan = |bounds: &[f64]| toy_geometry(0.01, false).plan(&atoms, bounds, false);
    // Two boundaries make the smallest valid structure.
    assert!(plan(&[1.0, 1.0e4]).is_ok());
    assert!(plan(&[5.0]).is_err());
    assert!(plan(&[]).is_err());
    assert!(plan(&[1.0, f64::INFINITY]).is_err());
    assert!(plan(&[f64::NAN, 100.0]).is_err());
    assert!(plan(&[0.0, 100.0]).is_err());
    assert!(plan(&[-1.0, 100.0]).is_err());
    assert!(plan(&[100.0, 100.0]).is_err());
    assert!(plan(&[1.0, 100.0, 50.0]).is_err());
}

#[test]
fn geometry_reports_unused_resonance_data_by_material_and_choice() {
    let atoms = BTreeMap::from([((74184, 0), 3.0e21)]);
    let bounds = [1.0, 100.0, 1.0e4];
    let mut geometry = toy_geometry(0.01, false);
    let lines = geometry.lines[&(74184, 0)].clone();
    geometry.lines.insert((74186, 0), lines);
    // W186 has data but is not in the material.
    let plan = geometry.plan(&atoms, &bounds, false).unwrap();
    assert_eq!(
        plan.geometry.as_ref().unwrap().resonance_data_unused,
        vec!["W186".to_owned()]
    );
    // W186 is in the material but not chosen.
    let both = BTreeMap::from([((74184, 0), 3.0e21), ((74186, 0), 1.0e21)]);
    geometry.choose = vec![("W184".to_owned(), ChooseEntry::Nuclide(74184, 0))];
    let plan = geometry.plan(&both, &bounds, false).unwrap();
    let report = plan.geometry.as_ref().unwrap();
    assert_eq!(report.resonance_data_unused, vec!["W186".to_owned()]);
    assert!(report.factors.contains_key("W184") && !report.factors.contains_key("W186"));
    // Both in the material and both chosen: nothing is unused.
    geometry.choose = Vec::new();
    let plan = geometry.plan(&both, &bounds, false).unwrap();
    assert!(plan
        .geometry
        .as_ref()
        .unwrap()
        .resonance_data_unused
        .is_empty());
}

#[test]
fn from_evaluations_records_dropped_levels_only_when_there_are_some() {
    let tape = p140_tape(
        7437,
        74186,
        183.0,
        &[(
            74186,
            vec![(
                1e-5,
                1e4,
                vec![[10.0, 0.5, 1e-3, 5e-2], [200.0, 0.5, 2e-3, 6e-2]],
            )],
        )],
    );
    let geometry = PreparedGeometry::from_evaluations(
        &p140_geometry_spec(),
        &[("w186.endf".to_owned(), tape)],
    )
    .unwrap();
    assert!(geometry.outside_range.is_empty());
    let atoms = BTreeMap::from([((74186, 0), 3.0e21)]);
    let plan = geometry.plan(&atoms, &[1.0, 100.0, 1.0e4], false).unwrap();
    assert!(plan
        .geometry
        .as_ref()
        .unwrap()
        .resonances_outside_range
        .is_empty());
}

#[test]
fn from_evaluations_gives_the_isomer_number_only_to_the_mats_own_isotope() {
    let tape = p140_tape(
        4009,
        40090,
        89.13,
        &[
            (40090, vec![(1e-5, 1e4, vec![[10.0, 0.5, 1e-3, 5e-2]])]),
            (40091, vec![(1e-5, 1e4, vec![[20.0, 0.5, 2e-3, 6e-2]])]),
        ],
    );
    // LISO is field four of the second MF=1 record, columns 33..44 of the tape's second line.
    let tape = tape
        .lines()
        .enumerate()
        .map(|(index, line)| {
            if index == 1 {
                format!("{}{:>11}{}", &line[..33], 1, &line[44..])
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let geometry =
        PreparedGeometry::from_evaluations(&p140_geometry_spec(), &[("zr.endf".to_owned(), tape)])
            .unwrap();
    let keys: Vec<(i32, i32)> = geometry.lines.keys().copied().collect();
    assert_eq!(keys, vec![(40090, 1), (40091, 0)]);
}

fn p140_w186_tape() -> String {
    p140_tape(
        7437,
        74186,
        183.0,
        &[(74186, vec![(1e-5, 1e4, vec![[10.0, 0.5, 1e-3, 5e-2]])])],
    )
}

fn bits(values: &[f64]) -> Vec<u64> {
    values.iter().map(|value| value.to_bits()).collect()
}

fn wire_table(text: &str) -> Result<PointwiseXs, String> {
    let wire: super::pointwise::PointwiseWire =
        serde_json::from_str(text).map_err(|error| error.to_string())?;
    let (_, (_, xs)) = wire.into_table()?;
    Ok(Arc::try_unwrap(xs).expect("a fresh table has one owner"))
}

/// A table file's bytes (`.npz` or JSON, by content) read as `PointwiseXs`.
fn file_table(bytes: &[u8]) -> Result<PointwiseXs, String> {
    let (_, (_, xs)) = super::pointwise::PointwiseWire::from_bytes(bytes)?.into_table()?;
    Ok(Arc::try_unwrap(xs).expect("a fresh table has one owner"))
}

fn assert_same_table(read: &PointwiseXs, expected: &PointwiseXs) {
    assert_eq!(bits(&read.energy), bits(&expected.energy));
    for channel in 0..4 {
        assert_eq!(bits(&read.sigma[channel]), bits(&expected.sigma[channel]));
    }
    assert_eq!(
        read.ranges
            .iter()
            .map(|&(low, high)| (low.to_bits(), high.to_bits()))
            .collect::<Vec<_>>(),
        expected
            .ranges
            .iter()
            .map(|&(low, high)| (low.to_bits(), high.to_bits()))
            .collect::<Vec<_>>()
    );
    assert_eq!(read.clips.len(), expected.clips.len());
    for (a, b) in read.clips.iter().zip(&expected.clips) {
        assert_eq!((a.mt, a.points), (b.mt, b.points));
        for (x, y) in [
            (a.min_barn, b.min_barn),
            (a.min_energy_ev, b.min_energy_ev),
            (a.low_ev, b.low_ev),
            (a.high_ev, b.high_ev),
        ] {
            assert_eq!(x.to_bits(), y.to_bits());
        }
    }
}

#[test]
fn built_pointwise_table_reads_back_as_the_evaluation_reconstruction() {
    let boundaries = [1.0, 5.0, 20.0, 100.0];
    let groups = GroupStructure {
        name: "test".into(),
        boundaries_ev: boundaries.to_vec(),
    };
    let evaluated = p140_w186_mixture(&p140_mixture_spec()).unwrap();
    let expected = evaluated.pointwise((74186, 0), &groups, 293.6).unwrap();
    let source = serde_json::json!({"tape": "w186.endf"});
    let tables = build_pointwise_tables(
        "evaluation tape",
        "w186.endf",
        &p140_w186_tape(),
        &PointwiseBuild {
            profile: NormalizeProfile::None,
            boundaries_ev: &boundaries,
            temperature_K: 293.6,
            source: &source,
            format: PointwiseFormat::Json,
        },
    )
    .unwrap();
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].nuclide, "W186");
    assert_eq!(tables[0].points, expected.energy.len());
    assert!(tables[0].bytes.ends_with(b"\n"));
    let json = String::from_utf8(tables[0].bytes.clone()).unwrap();
    let read = wire_table(&json).unwrap();
    assert_eq!(bits(&read.energy), bits(&expected.energy));
    for channel in 0..4 {
        assert_eq!(bits(&read.sigma[channel]), bits(&expected.sigma[channel]));
    }
    assert_eq!(read.ranges, expected.ranges);
    assert_eq!(read.ranges, vec![(1e-5, 1e4)]);
    assert_eq!(read.clips, expected.clips);
    let written: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(written["source"], source);
    assert_eq!(written["nuclide"], "W186");

    // The mixture factors from the table and from the tape are identical.
    let spec: crate::spec::SelfShieldingMixture = serde_json::from_value(serde_json::json!({
        "pointwise_files": [{"path": "W186.json", "sha256": "0".repeat(64)}],
    }))
    .unwrap();
    let pointwise = PreparedMixture::from_files(&spec, &[("W186.json".into(), json)]).unwrap();
    for diluent in [0.0, 10.0, 1e4] {
        let mut composition = BTreeMap::from([((74186, 0), 1.0)]);
        if diluent > 0.0 {
            composition.insert((26056, 0), diluent);
        }
        let from_tape = evaluated
            .plan(&composition, &boundaries, 293.6, false)
            .unwrap();
        let from_table = pointwise
            .plan(&composition, &boundaries, 293.6, false)
            .unwrap();
        assert_eq!(from_table.applied, from_tape.applied);
        let (tape_report, table_report) = (
            from_tape.mixture.as_ref().unwrap(),
            from_table.mixture.as_ref().unwrap(),
        );
        let report_json = |report: &MixtureReport| {
            (
                serde_json::to_value(&report.scales).unwrap(),
                serde_json::to_value(&report.zero_k_clips).unwrap(),
                report.covered.clone(),
                report.background_estimated.clone(),
            )
        };
        assert_eq!(report_json(table_report), report_json(tape_report));
    }
}

#[test]
fn built_pointwise_table_refuses_what_the_evaluation_path_refuses() {
    let boundaries = [1.0, 5.0, 20.0, 100.0];
    let source = serde_json::json!({});
    let build = |text: &str, boundaries: &[f64], temperature: f64| {
        build_pointwise_tables(
            "evaluation tape",
            "bad.endf",
            text,
            &PointwiseBuild {
                profile: NormalizeProfile::None,
                boundaries_ev: boundaries,
                temperature_K: temperature,
                source: &source,
                format: PointwiseFormat::Npz,
            },
        )
        .err()
        .expect("refused")
    };
    let tape = p140_w186_tape();
    assert!(build("not a tape", &boundaries, 293.6).contains("evaluation tape bad.endf"));
    assert!(build(&tape, &[5.0, 1.0], 293.6).contains("boundaries"));
    assert!(build(&tape, &boundaries, 0.0).contains("temperature"));
}

#[test]
fn pointwise_table_clips_and_ranges_survive_the_wire() {
    let xs = PointwiseXs {
        energy: vec![1.0, 10.0, 100.0],
        sigma: [
            vec![3.0, 2.0, 1.0],
            vec![1.0, 1.0, 1.0],
            vec![0.0; 3],
            vec![0.5, 0.25, 0.125],
        ],
        ranges: vec![(2.0, 3.0), (5.0, 50.0)],
        clips: vec![actinv_data::processing::ZeroKClipRecord {
            mt: 2,
            points: 4,
            min_barn: -0.1 / 3.0,
            min_energy_ev: 7.5,
            low_ev: 6.0,
            high_ev: 9.0,
        }],
    };
    let text = serde_json::to_string(&xs.to_wire("W186".into(), 293.6, None)).unwrap();
    let read = wire_table(&text).unwrap();
    assert_eq!(read.ranges, xs.ranges);
    assert_eq!(read.clips, xs.clips);
    assert_eq!(bits(&read.sigma[3]), bits(&xs.sigma[3]));
}

#[test]
fn pointwise_table_resolved_ranges_default_to_the_whole_range_and_are_validated() {
    let table = |ranges: Option<serde_json::Value>| {
        let mut value = serde_json::json!({
            "format": "actinv-pointwise-1", "nuclide": "W186", "temperature_K": 293.6,
            "energy_eV": [1.0, 10.0, 100.0], "total_b": [1.0, 1.0, 1.0],
            "elastic_b": [1.0, 1.0, 1.0], "capture_b": [0.0, 0.0, 0.0],
        });
        if let Some(ranges) = ranges {
            value["resolved_ranges_eV"] = ranges;
        }
        value.to_string()
    };
    assert_eq!(wire_table(&table(None)).unwrap().ranges, vec![(1.0, 100.0)]);
    assert_eq!(
        wire_table(&table(Some(serde_json::json!([[2.0, 3.0], [3.0, 8.0]]))))
            .unwrap()
            .ranges,
        vec![(2.0, 3.0), (3.0, 8.0)]
    );
    // No resolved range: the table contributes to the mixture total and shields nothing.
    assert!(wire_table(&table(Some(serde_json::json!([]))))
        .unwrap()
        .ranges
        .is_empty());
    for bad in [
        serde_json::json!([[3.0, 2.0]]),
        serde_json::json!([[2.0, 2.0]]),
        serde_json::json!([[0.0, 2.0]]),
        serde_json::json!([[-1.0, 2.0]]),
        serde_json::json!([[2.0, 5.0], [4.0, 8.0]]),
        serde_json::json!([[5.0, 8.0], [2.0, 3.0]]),
    ] {
        let error = wire_table(&table(Some(bad.clone()))).unwrap_err();
        assert!(error.contains("resolved_ranges_eV"), "{bad}: {error}");
    }
    assert!(wire_table(&table(Some(serde_json::json!("all")))).is_err());
    assert!(wire_table(&table(Some(serde_json::json!([[1.0]])))).is_err());
}

/// The table of the pointwise-table tests: two ranges, a clip and a fission channel of zeros.
fn npz_test_xs() -> PointwiseXs {
    PointwiseXs {
        energy: vec![1.0, 0.1 + 0.2 + 9.7, 100.0, 1e4],
        sigma: [
            vec![3.0, 2.0, 1.0, 0.5],
            vec![1.0, 1.0, 1.0, 0.25],
            vec![0.0; 4],
            vec![0.5, 0.25, 0.125, 1.0 / 3.0],
        ],
        ranges: vec![(2.0, 3.0), (5.0, 50.0)],
        clips: vec![actinv_data::processing::ZeroKClipRecord {
            mt: 102,
            points: 4,
            min_barn: -0.1 / 3.0,
            min_energy_ev: 7.5,
            low_ev: 6.0,
            high_ev: 9.0,
        }],
    }
}

#[test]
fn pointwise_json_and_npz_tables_read_identically() {
    let source = serde_json::json!({"tape": "w186.endf"});
    let mut xs = npz_test_xs();
    for fission in [vec![0.0; 4], vec![0.0, 1e-3, 0.0, 2.0 / 3.0]] {
        xs.sigma[2] = fission;
        let wire = xs.to_wire("W186".into(), 293.6, Some(source.clone()));
        let json = serde_json::to_string(&wire).unwrap();
        let npz = wire.to_npz_bytes().unwrap();
        assert!(npz.starts_with(b"PK\x03\x04"));
        let from_json = file_table(json.as_bytes()).unwrap();
        let from_npz = file_table(&npz).unwrap();
        assert_same_table(&from_json, &xs);
        assert_same_table(&from_npz, &xs);
        assert_same_table(&from_npz, &from_json);
        // The same through the mixture's reader, whichever way the file is named.
        let spec: crate::spec::SelfShieldingMixture = serde_json::from_value(serde_json::json!({
            "pointwise_files": [{"path": "W186.dat", "sha256": "0".repeat(64)}],
        }))
        .unwrap();
        PreparedMixture::from_file_bytes(&spec, vec![("W186.dat".into(), npz)]).unwrap();
        PreparedMixture::from_file_bytes(&spec, vec![("W186.dat".into(), json.into_bytes())])
            .unwrap();
    }
    // No ranges and no clips: absent in both forms, and the whole energy range applies.
    let mut bare = npz_test_xs();
    bare.clips.clear();
    let wire = bare.to_wire("W186".into(), 293.6, None);
    let mut value = serde_json::to_value(&wire).unwrap();
    value.as_object_mut().unwrap().remove("resolved_ranges_eV");
    let bare_wire: super::pointwise::PointwiseWire = serde_json::from_value(value).unwrap();
    let from_npz = file_table(&bare_wire.to_npz_bytes().unwrap()).unwrap();
    assert_eq!(from_npz.ranges, vec![(1.0, 1e4)]);
    assert!(from_npz.clips.is_empty());
    let json = serde_json::to_string(&bare_wire).unwrap();
    assert_same_table(&from_npz, &file_table(json.as_bytes()).unwrap());
    // An empty range list stays empty.
    bare.ranges.clear();
    let wire = bare.to_wire("W186".into(), 293.6, None);
    assert!(file_table(&wire.to_npz_bytes().unwrap())
        .unwrap()
        .ranges
        .is_empty());
}

#[test]
fn pointwise_npz_bytes_are_deterministic() {
    let xs = npz_test_xs();
    let source = serde_json::json!({"tape": "w186.endf", "profile": "none"});
    let first = xs
        .to_wire("W186".into(), 293.6, Some(source.clone()))
        .to_npz_bytes()
        .unwrap();
    let second = xs
        .to_wire("W186".into(), 293.6, Some(source))
        .to_npz_bytes()
        .unwrap();
    assert_eq!(first, second);
}

#[test]
fn malformed_pointwise_npz_tables_are_refused() {
    // Archive-level problems (missing member, wrong dtype or shape, trailing bytes) are `actinv-data`'s tests;
    // here the table's own validation runs on what an archive carries.
    let json_table = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut value = serde_json::json!({
            "format": "actinv-pointwise-1", "nuclide": "W186", "temperature_K": 293.6,
            "energy_eV": [1.0, 10.0, 100.0], "total_b": [1.0, 1.0, 1.0],
            "elastic_b": [1.0, 1.0, 1.0], "capture_b": [0.0, 0.0, 0.0],
        });
        edit(&mut value);
        let wire: super::pointwise::PointwiseWire = serde_json::from_value(value).unwrap();
        (
            wire.to_npz_bytes().unwrap(),
            serde_json::to_string(&wire).unwrap(),
        )
    };
    let (baseline, _) = json_table(&|_| {});
    file_table(&baseline).expect("the baseline table is valid");
    let refused = |edit: &dyn Fn(&mut serde_json::Value), expected: &str| {
        let (npz, json) = json_table(edit);
        let from_npz = file_table(&npz).unwrap_err();
        assert!(from_npz.contains(expected), "{from_npz}");
        // The JSON table of the same content is refused with the same error.
        assert_eq!(file_table(json.as_bytes()).unwrap_err(), from_npz);
    };
    refused(
        &|value| value["elastic_b"] = serde_json::json!([1.0, 1.0]),
        "elastic has 2 values for 3 energies",
    );
    refused(
        &|value| value["energy_eV"] = serde_json::json!([10.0, 1.0, 100.0]),
        "energy_eV must hold",
    );
    refused(
        &|value| value["resolved_ranges_eV"] = serde_json::json!([[3.0, 2.0]]),
        "resolved_ranges_eV",
    );
    refused(
        &|value| value["temperature_K"] = serde_json::json!(-1.0),
        "temperature_K",
    );
    refused(
        &|value| value["nuclide"] = serde_json::json!("W"),
        "element",
    );

    let arrays = actinv_data::pointwise::PointwiseArrays {
        energy_ev: vec![1.0, 10.0],
        total_b: vec![1.0, 1.0],
        elastic_b: vec![1.0, 1.0],
        capture_b: vec![0.0, 0.0],
        fission_b: None,
        resolved_ranges_ev: None,
    };
    let from_meta = |meta: serde_json::Value| {
        let bytes = actinv_data::pointwise::pointwise_npz_bytes(&meta, &arrays).unwrap();
        file_table(&bytes)
    };
    let meta = serde_json::json!({
        "format": "actinv-pointwise-1", "nuclide": "W186", "temperature_K": 293.6,
    });
    from_meta(meta.clone()).expect("a minimal table is valid");
    let mut wrong_format = meta.clone();
    wrong_format["format"] = serde_json::json!("actinv-pointwise-2");
    assert!(from_meta(wrong_format).unwrap_err().contains("format"));
    let mut unknown = meta;
    unknown["colour"] = serde_json::json!("red");
    assert!(from_meta(unknown).unwrap_err().contains("meta.json"));
    assert!(
        from_meta(serde_json::json!({"format": "actinv-pointwise-1"}))
            .unwrap_err()
            .contains("meta.json")
    );
    assert!(file_table(b"PK\x03\x04 truncated").is_err());
    assert!(file_table(&[0xff, 0xfe, 0x00])
        .unwrap_err()
        .contains("UTF-8"));
}

#[test]
fn mixture_factors_from_an_npz_table_match_the_tape_and_the_json_table() {
    let boundaries = [1.0, 5.0, 20.0, 100.0];
    let evaluated = p140_w186_mixture(&p140_mixture_spec()).unwrap();
    let build = |format| {
        build_pointwise_tables(
            "evaluation tape",
            "w186.endf",
            &p140_w186_tape(),
            &PointwiseBuild {
                profile: NormalizeProfile::None,
                boundaries_ev: &boundaries,
                temperature_K: 293.6,
                source: &serde_json::json!({"tape": "w186.endf"}),
                format,
            },
        )
        .unwrap()
        .remove(0)
    };
    let (json, npz) = (build(PointwiseFormat::Json), build(PointwiseFormat::Npz));
    assert_eq!(npz.points, json.points);
    assert!(npz.bytes.starts_with(b"PK\x03\x04"));
    assert_same_table(
        &file_table(&npz.bytes).unwrap(),
        &file_table(&json.bytes).unwrap(),
    );
    let spec: crate::spec::SelfShieldingMixture = serde_json::from_value(serde_json::json!({
        "pointwise_files": [{"path": "W186.npz", "sha256": "0".repeat(64)}],
    }))
    .unwrap();
    let from_npz =
        PreparedMixture::from_file_bytes(&spec, vec![("W186.npz".into(), npz.bytes)]).unwrap();
    for diluent in [0.0, 10.0, 1e4] {
        let mut composition = BTreeMap::from([((74186, 0), 1.0)]);
        if diluent > 0.0 {
            composition.insert((26056, 0), diluent);
        }
        let from_tape = evaluated
            .plan(&composition, &boundaries, 293.6, false)
            .unwrap();
        let from_table = from_npz
            .plan(&composition, &boundaries, 293.6, false)
            .unwrap();
        assert_eq!(from_table.applied, from_tape.applied);
        let (tape_report, table_report) = (
            from_tape.mixture.as_ref().unwrap(),
            from_table.mixture.as_ref().unwrap(),
        );
        let report_json = |report: &MixtureReport| {
            (
                serde_json::to_value(&report.scales).unwrap(),
                serde_json::to_value(&report.zero_k_clips).unwrap(),
                report.covered.clone(),
                report.background_estimated.clone(),
            )
        };
        assert_eq!(report_json(table_report), report_json(tape_report));
    }
}
