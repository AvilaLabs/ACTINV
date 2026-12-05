//! Unit tests for `actinv waste package`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use actinv_core::waste::{NuclideProperties, RulePack, WasteClass, WasteType};
use actinv_core::waste_btp::{BtpData, ALPHA_TRU_KEY};
use serde_json::{json, Value};

use super::groups::{build_units, classify_group, GroupOut};
use super::items::{averaged, rows_of, table2_sum, test_unit, Ctx, Item, ItemTest, Unit};
use super::spec::{
    BtpType, EncapsulationSpec, Screen, BUNDLED_BTP_ID, NOT_CLAIMED, READINGS, RESULT_SCHEMA,
    SPEC_SCHEMA,
};
use super::steps::{capsule, encapsulated_step, plain_step, Credit};

use super::{run, run_doc};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

const YEAR_S: f64 = 31_557_600.0;
const CI_BQ: f64 = 37_000_000_000.0;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "actinv-waste-package-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Fixture {
    rules: RulePack,
    btp: BtpData,
    properties: BTreeMap<String, NuclideProperties>,
}

impl Fixture {
    fn new() -> Self {
        let entries: [(&str, i32, f64, bool); 11] = [
            ("Co60", 27, 5.27, false),
            ("Nb94", 41, 2.03e4, false),
            ("Cs137", 55, 30.17, false),
            ("Sr90", 38, 28.8, false),
            ("H3", 1, 12.32, false),
            ("C14", 6, 5700.0, false),
            ("Ni59", 28, 7.6e4, false),
            ("Ni63", 28, 100.1, false),
            ("Am241", 95, 432.6, true),
            ("Pu239", 94, 24110.0, true),
            ("Pu241", 94, 14.3, false),
        ];
        let properties = entries
            .iter()
            .map(|(name, z, years, alpha)| {
                (
                    (*name).to_string(),
                    NuclideProperties {
                        z: *z,
                        half_life_s: years * YEAR_S,
                        alpha_emitting: *alpha,
                    },
                )
            })
            .collect();
        Self {
            rules: RulePack::bundled().unwrap(),
            btp: BtpData::bundled().unwrap(),
            properties,
        }
    }

    fn ctx(&self) -> Ctx<'_> {
        Ctx::new(&self.rules, &self.btp, &self.properties).unwrap()
    }
}

/// Bq in `volume_cm3` that make `ci_per_m3`.
fn bq(ci_per_m3: f64, volume_cm3: f64) -> f64 {
    ci_per_m3 * CI_BQ * volume_cm3 * 1.0e-6
}

fn item(id: &str, btp_type: BtpType, volume_cm3: f64, acts: &[(&str, f64)]) -> Item {
    Item {
        id: id.to_string(),
        btp_type,
        volume_cm3,
        mass_g: volume_cm3 * 7.8,
        acts: acts.iter().map(|(n, v)| ((*n).to_string(), *v)).collect(),
        section_of: None,
    }
}

fn piece(id: &str, section: &str, volume_cm3: f64, acts: &[(&str, f64)]) -> Item {
    Item {
        section_of: Some(section.to_string()),
        ..item(id, BtpType::ActivatedMetal, volume_cm3, acts)
    }
}

/// Test one item alone at class index `x`.
fn test_alone(fx: &Fixture, unit: &Item, x: usize, controlling: bool) -> ItemTest {
    let ctx = fx.ctx();
    let evaluation = ctx
        .evaluate(
            unit.btp_type.rules(),
            unit.volume_cm3,
            unit.mass_g,
            &unit.acts,
        )
        .unwrap();
    let rows = rows_of(&evaluation);
    // an item alone is its own pool
    let sum = table2_sum(ctx.btp, &unit.acts, x);
    test_unit(&ctx, &unit.unit(), &rows, x, controlling, sum)
}

fn group(fx: &Fixture, items: &[Item], screen: Screen) -> GroupOut {
    classify_group(
        &fx.ctx(),
        "activated_metal",
        WasteType::ActivatedMetal,
        items,
        screen,
        None,
    )
    .unwrap()
}

// ---- BTP examples 1 and 2 -------------------------------------------------------------------------------

#[test]
fn example_1_nb94_activity_limit_of_37_mbq_and_factor_2_concentration() {
    let fx = Fixture::new();
    // items of 0.1 m3, over 280 cc, in a Class A mixture (candidate index 0), Nb-94 controlling (factor 2)
    let at_limit = item("a", BtpType::ActivatedMetal, 1.0e5, &[("Nb94", 3.7e7)]);
    let test = test_alone(&fx, &at_limit, 0, true);
    assert!(test.passes);
    assert_eq!(test.primary.limit_met.as_deref(), Some("table2"));
    assert_eq!(test.primary.table2_sum, 1.0);

    // just over 37 MBq: BTP Table 2 fails, the concentration (0.01 Ci/m3) is under 2 x 0.02 Ci/m3
    let over = item(
        "b",
        BtpType::ActivatedMetal,
        1.0e5,
        &[("Nb94", 3.7e7 + 1.0)],
    );
    let test = test_alone(&fx, &over, 0, true);
    assert!(test.passes);
    assert_eq!(test.primary.limit_met.as_deref(), Some("factor2"));
    assert!(test.primary.table2_sum > 1.0);

    // 1 m3 items: the 0.04 Ci/m3 boundary (two times the Class A limit of 0.02 Ci/m3)
    let below = item(
        "c",
        BtpType::ActivatedMetal,
        1.0e6,
        &[("Nb94", bq(0.0399, 1.0e6))],
    );
    let test = test_alone(&fx, &below, 0, true);
    assert!(test.passes);
    assert_eq!(test.primary.limit_met.as_deref(), Some("factor2"));
    let above = item(
        "d",
        BtpType::ActivatedMetal,
        1.0e6,
        &[("Nb94", bq(0.0401, 1.0e6))],
    );
    let test = test_alone(&fx, &above, 0, true);
    assert!(!test.passes);
    assert_eq!(test.primary.limit_met, None);
    assert_eq!(test.primary.failing, ["Nb94"]);
}

#[test]
fn example_2_nb94_factor_10_concentration_when_not_controlling() {
    let fx = Fixture::new();
    // ten times the Class A limit: 0.2 Ci/m3
    let below = item(
        "a",
        BtpType::ActivatedMetal,
        1.0e6,
        &[("Nb94", bq(0.199, 1.0e6))],
    );
    let test = test_alone(&fx, &below, 0, false);
    assert!(test.passes);
    assert_eq!(test.primary.limit_met.as_deref(), Some("factor10"));
    assert_eq!(test.primary.factor, 10.0);
    let above = item(
        "b",
        BtpType::ActivatedMetal,
        1.0e6,
        &[("Nb94", bq(0.201, 1.0e6))],
    );
    assert!(!test_alone(&fx, &above, 0, false).passes);
    // the same concentration fails when Nb-94 is controlling
    assert!(!test_alone(&fx, &below, 0, true).passes);
    // an activity of 37 MBq or less always meets BTP Table 2, however concentrated
    let dense = item("c", BtpType::ActivatedMetal, 300.0, &[("Nb94", 3.7e7)]);
    let test = test_alone(&fx, &dense, 0, false);
    assert_eq!(test.primary.limit_met.as_deref(), Some("table2"));
}

#[test]
fn class_limit_used_by_the_factors_follows_the_candidate_class() {
    let fx = Fixture::new();
    // Nb-94 at 0.3 Ci/m3: over 2 x 0.02 and 2 x 0.02 (Class A, B), under 2 x 0.2 (Class C)
    let hot = item(
        "hot",
        BtpType::ActivatedMetal,
        1.0e6,
        &[("Nb94", bq(0.3, 1.0e6))],
    );
    assert!(!test_alone(&fx, &hot, 0, true).passes);
    assert!(!test_alone(&fx, &hot, 1, true).passes);
    assert!(test_alone(&fx, &hot, 2, true).passes);
    // 0.401 Ci/m3 is over 2 x 0.2 Ci/m3
    let hotter = item(
        "hot",
        BtpType::ActivatedMetal,
        1.0e6,
        &[("Nb94", bq(0.401, 1.0e6))],
    );
    assert!(!test_alone(&fx, &hotter, 2, true).passes);
}

#[test]
fn primary_gamma_below_the_concern_level_or_without_a_limit_is_not_factor_tested() {
    let fx = Fixture::new();
    // Co-60 has no CFR Table 2 limit in Class B and C: the factor test does not apply, and BTP Table 2 has no
    // limit either, so the sum of fractions is 0
    let co = item("co", BtpType::SealedSource, 1.0e5, &[("Co60", 1.0e14)]);
    let test = test_alone(&fx, &co, 1, true);
    assert!(test.passes);
    assert_eq!(test.primary.limit_met.as_deref(), Some("table2"));
    // a primary gamma at 1 % of the class limit or less is not of concern; above it is
    let tiny = item(
        "t",
        BtpType::ActivatedMetal,
        1.0e6,
        &[("Nb94", bq(0.0002, 1.0e6) * 0.99)],
    );
    assert!(test_alone(&fx, &tiny, 0, true).primary.tested.is_empty());
    let concerned = item(
        "c",
        BtpType::ActivatedMetal,
        1.0e6,
        &[("Nb94", bq(0.0002, 1.0e6) * 1.01)],
    );
    assert_eq!(
        test_alone(&fx, &concerned, 0, true).primary.tested,
        ["Nb94"]
    );
}

// ---- BTP Table 3 and the other nuclides -------------------------------------------------------------------

#[test]
fn other_nuclides_meet_table_3_or_factor_10() {
    let fx = Fixture::new();
    // Ni-63 (activated metal, CFR Table 2 Class A 35 Ci/m3): 1 m3, BTP Table 3 Class A is 2.6e11 Bq
    let within = item("a", BtpType::ActivatedMetal, 1.0e6, &[("Ni63", 2.6e11)]);
    let test = test_alone(&fx, &within, 0, false);
    assert!(test.passes);
    assert_eq!(test.others.len(), 1);
    assert_eq!(test.others[0].nuclide, "Ni63");
    assert_eq!(test.others[0].limit_met.as_deref(), Some("table3"));
    // over Table 3 but under 10 x 35 Ci/m3 (1.0e13 Bq in 1 m3 is 270 Ci/m3)
    let factor = item("b", BtpType::ActivatedMetal, 1.0e6, &[("Ni63", 1.0e13)]);
    let test = test_alone(&fx, &factor, 0, false);
    assert_eq!(test.others[0].limit_met.as_deref(), Some("factor10"));
    // over both
    let both = item(
        "c",
        BtpType::ActivatedMetal,
        1.0e6,
        &[("Ni63", bq(351.0, 1.0e6))],
    );
    let test = test_alone(&fx, &both, 0, false);
    assert!(!test.passes);
    assert_eq!(test.others[0].limit_met, None);
    // not in Table 3 (Sr-90, 0.04 Ci/m3 in Class A): the factor of 10 only
    let sr = item(
        "d",
        BtpType::SealedSource,
        1.0e6,
        &[("Sr90", bq(0.39, 1.0e6))],
    );
    let test = test_alone(&fx, &sr, 0, false);
    assert_eq!(test.others[0].limit_met.as_deref(), Some("factor10"));
    let sr_over = item(
        "e",
        BtpType::SealedSource,
        1.0e6,
        &[("Sr90", bq(0.41, 1.0e6))],
    );
    assert!(!test_alone(&fx, &sr_over, 0, false).passes);
}

#[test]
fn transuranics_are_one_table_3_entry_per_item() {
    let fx = Fixture::new();
    // Am-241 and Pu-239 sum to 1.2e8 Bq, over the Class A/B limit of 1.11e8 Bq, in a 1 kg item
    let mut over = item(
        "a",
        BtpType::SealedSource,
        128.0,
        &[("Am241", 6.0e7), ("Pu239", 6.0e7)],
    );
    over.mass_g = 1000.0;
    let test = test_alone(&fx, &over, 0, false);
    // 1.2e8 Bq is 3.2 mCi in 1000 g: 3243 nCi/g, over 10 x (100 nCi/g x 0.1)
    assert_eq!(test.others.len(), 1);
    assert_eq!(test.others[0].nuclide, ALPHA_TRU_KEY);
    // each nuclide alone is under 1.11e8 Bq
    let mut within = item("b", BtpType::SealedSource, 128.0, &[("Am241", 1.0e8)]);
    within.mass_g = 1000.0;
    let test = test_alone(&fx, &within, 0, false);
    assert_eq!(test.others[0].limit_met.as_deref(), Some("table3"));
    // the summed activity is over Table 3, and the summed concentration is over the factor of 10
    assert_eq!(test_alone(&fx, &over, 0, false).others[0].limit_met, None);
    // Pu-241 is not a member of the transuranic row: the factor of 10 only
    let mut pu241 = item("c", BtpType::SealedSource, 128.0, &[("Pu241", 1.0e6)]);
    pu241.mass_g = 1000.0;
    let test = test_alone(&fx, &pu241, 0, false);
    assert_eq!(test.others.len(), 1);
    assert_eq!(test.others[0].nuclide, "Pu241");
    assert_eq!(test.others[0].limit_met.as_deref(), Some("factor10"));
}

// ---- controlling share (BTP footnote 36) ------------------------------------------------------------------

fn general_unit(acts: &[(&str, f64)]) -> Vec<Unit> {
    vec![item("u", BtpType::SealedSource, 1.0e6, acts).unit()]
}

#[test]
fn footnote_36_two_of_three_tenths_control() {
    let fx = Fixture::new();
    // CFR Table 2 Class A in 1 m3: Co-60 0.1, Cs-137 0.1, Sr-90 0.1 -> sum 0.3, primary gammas 0.2
    let units = general_unit(&[
        ("Co60", bq(70.0, 1.0e6)),
        ("Cs137", bq(0.1, 1.0e6)),
        ("Sr90", bq(0.004, 1.0e6)),
    ]);
    let average = averaged(&fx.ctx(), WasteType::General, &units, None).unwrap();
    assert_eq!(average.restrictive_table, 2);
    assert!((average.table2_sum - 0.3).abs() < 1e-12);
    assert!((average.share - 2.0 / 3.0).abs() < 1e-12);
    assert!(average.controlling);
    // with Sr-90 at 0.3 the primary gammas are 0.2 of 0.5 (40 %)
    let units = general_unit(&[
        ("Co60", bq(70.0, 1.0e6)),
        ("Cs137", bq(0.1, 1.0e6)),
        ("Sr90", bq(0.012, 1.0e6)),
    ]);
    let average = averaged(&fx.ctx(), WasteType::General, &units, None).unwrap();
    assert!((average.share - 0.4).abs() < 1e-12);
    assert!(!average.controlling);
}

#[test]
fn the_more_restrictive_cfr_table_is_the_one_giving_the_higher_class() {
    let fx = Fixture::new();
    // Table 1: Tc-99 at 2 Ci/m3 is 0.667 of 3 (Class C by Table 1); Table 2: Cs-137 at 0.1 Ci/m3 is Class A
    let units = general_unit(&[("Cs137", bq(0.1, 1.0e6))]);
    let mut acts = units[0].acts.clone();
    acts.insert("Tc99".into(), bq(2.0, 1.0e6));
    let mut props = fx.properties.clone();
    props.insert(
        "Tc99".into(),
        NuclideProperties {
            z: 43,
            half_life_s: 2.1e5 * YEAR_S,
            alpha_emitting: false,
        },
    );
    let ctx = Ctx::new(&fx.rules, &fx.btp, &props).unwrap();
    let unit = Unit {
        acts,
        ..units[0].clone()
    };
    let average = averaged(&ctx, WasteType::General, &[unit], None).unwrap();
    assert_eq!(average.restrictive_table, 1);
    // Cs-137 (table 2 only) does not contribute to Table 1
    assert_eq!(average.share, 0.0);
    assert!(!average.controlling);
}

// ---- small-item pooling -----------------------------------------------------------------------------------

fn filler() -> Item {
    item("filler", BtpType::ActivatedMetal, 1.0e7, &[])
}

#[test]
fn small_items_are_pooled_for_table_2() {
    let fx = Fixture::new();
    let small = |id: &str| item(id, BtpType::ActivatedMetal, 100.0, &[("Nb94", 1.5e7)]);
    // two small items: 3.0e7 Bq in the pool, 0.81 of the Class A value
    let out = group(&fx, &[filler(), small("s1"), small("s2")], Screen::None);
    let candidate_a = &out.json["candidates"][0];
    assert_eq!(candidate_a["small_pool"]["items"], json!(["s1", "s2"]));
    assert!(
        (candidate_a["small_pool"]["table2_sum"].as_f64().unwrap() - 3.0e7 / 3.7e7).abs() < 1e-12
    );
    assert_eq!(candidate_a["small_pool"]["passes"], true);
    assert_eq!(
        candidate_a["item_tests"][1]["primary_gamma"]["limit_met"],
        "table2"
    );
    assert_eq!(out.json["mixture_class"], "A");
    assert!(out.removed.is_empty());

    // three: 4.5e7 Bq pooled is over 37 MBq, and each item (4 Ci/m3) is over the factor, so all are removed
    let out = group(
        &fx,
        &[filler(), small("s1"), small("s2"), small("s3")],
        Screen::None,
    );
    let candidate_a = &out.json["candidates"][0];
    assert_eq!(candidate_a["small_pool"]["passes"], false);
    assert_eq!(candidate_a["removed"], json!(["s1", "s2", "s3"]));
    assert_eq!(
        candidate_a["item_tests"][1]["primary_gamma"]["limit_met"],
        Value::Null
    );
    assert_eq!(out.removed.len(), 3);
}

#[test]
fn an_item_of_exactly_280_cm3_is_individual() {
    let fx = Fixture::new();
    let at = item("at", BtpType::ActivatedMetal, 280.0, &[("Nb94", 3.0e7)]);
    let below = item(
        "below",
        BtpType::ActivatedMetal,
        279.999,
        &[("Nb94", 3.0e7)],
    );
    let out = group(&fx, &[filler(), at, below], Screen::None);
    let candidate_a = &out.json["candidates"][0];
    assert_eq!(candidate_a["small_pool"]["items"], json!(["below"]));
    assert_eq!(candidate_a["item_tests"][1]["small"], false);
    assert_eq!(candidate_a["item_tests"][2]["small"], true);
}

// ---- removal of failing items -----------------------------------------------------------------------------

#[test]
fn failing_items_are_removed_and_classified_alone() {
    let fx = Fixture::new();
    let hot = item(
        "hot",
        BtpType::ActivatedMetal,
        1.0e6,
        &[("Nb94", bq(0.5, 1.0e6))],
    );
    let items = [item("filler", BtpType::ActivatedMetal, 2.0e6, &[]), hot];
    let out = group(&fx, &items, Screen::None);
    // the average (0.167 Ci/m3) is Class C; without the hot item the remainder is Class A
    assert_eq!(out.json["averaged_class"], "C");
    assert_eq!(out.json["primary_gamma_controlling"], true);
    assert_eq!(out.json["mixture_class"], "A");
    assert_eq!(out.json["candidates"].as_array().unwrap().len(), 3);
    assert_eq!(out.json["candidates"][0]["qualifies"], true);
    assert_eq!(out.json["candidates"][0]["removed"], json!(["hot"]));
    assert_eq!(
        out.json["removed_items"],
        json!([{"id": "hot", "own_class": "above_class_c"}])
    );
    // the package takes the class of the removed item
    let step = plain_step(&fx.ctx(), Screen::None, &items).unwrap();
    assert_eq!(step.class, WasteClass::AboveClassC);
    assert_eq!(step.status, "classified");
}

#[test]
fn tested_class_changes_the_items_that_pass() {
    let fx = Fixture::new();
    // 0.1 Ci/m3 fails the Class A and B tests (2 x 0.02) and passes the Class C test (2 x 0.2)
    let moderate = item(
        "m",
        BtpType::ActivatedMetal,
        1.0e6,
        &[("Nb94", bq(0.1, 1.0e6))],
    );
    let items = [
        item("filler", BtpType::ActivatedMetal, 2.0e6, &[]),
        moderate,
    ];
    let out = group(&fx, &items, Screen::None);
    assert_eq!(out.json["candidates"][0]["removed"], json!(["m"]));
    assert_eq!(out.json["candidates"][2]["removed"], json!([]));
    assert_eq!(out.json["candidates"][2]["remainder_class"], "C");
    assert_eq!(out.json["candidates"][2]["qualifies"], true);
    // the lowest qualifying class is A (the remainder is the filler alone); the item alone is Class C
    assert_eq!(out.json["mixture_class"], "A");
    assert_eq!(out.removed, vec![("m".to_string(), WasteClass::C)]);
}

#[test]
fn all_items_passing_gives_the_class_of_the_averaged_concentrations() {
    let fx = Fixture::new();
    let items = [
        item(
            "a",
            BtpType::ActivatedMetal,
            1.0e6,
            &[("Nb94", bq(0.01, 1.0e6))],
        ),
        item(
            "b",
            BtpType::ActivatedMetal,
            1.0e6,
            &[("Nb94", bq(0.02, 1.0e6))],
        ),
    ];
    let out = group(&fx, &items, Screen::None);
    // both pass the Class A factor of 2 (0.04 Ci/m3); the average is 0.015 Ci/m3
    assert_eq!(out.json["candidates"][0]["removed"], json!([]));
    assert_eq!(out.json["averaged_class"], "A");
    assert_eq!(out.json["mixture_class"], "A");
    assert!(out.removed.is_empty());
    assert_eq!(out.json["candidates"][0]["remainder_class"], "A");
}

#[test]
fn splitting_an_item_into_identical_passing_pieces_keeps_the_class() {
    let fx = Fixture::new();
    let whole = item(
        "w",
        BtpType::ActivatedMetal,
        1.0e6,
        &[("Nb94", bq(0.03, 1.0e6))],
    );
    let halves = [
        item(
            "h1",
            BtpType::ActivatedMetal,
            5.0e5,
            &[("Nb94", bq(0.03, 5.0e5))],
        ),
        item(
            "h2",
            BtpType::ActivatedMetal,
            5.0e5,
            &[("Nb94", bq(0.03, 5.0e5))],
        ),
    ];
    let one = group(&fx, &[whole], Screen::None);
    let two = group(&fx, &halves, Screen::None);
    assert_eq!(one.json["mixture_class"], two.json["mixture_class"]);
    assert_eq!(one.json["averaged_class"], two.json["averaged_class"]);
}

#[test]
fn a_single_item_package_has_the_class_of_the_item() {
    let fx = Fixture::new();
    for ci_m3 in [0.001, 0.03, 0.12, 0.5] {
        let acts = [("Nb94", bq(ci_m3, 1.0e6))];
        let only = item("only", BtpType::ActivatedMetal, 1.0e6, &acts);
        let alone = fx
            .ctx()
            .evaluate(WasteType::ActivatedMetal, 1.0e6, only.mass_g, &only.acts)
            .unwrap();
        let step = plain_step(&fx.ctx(), Screen::None, &[only]).unwrap();
        assert_eq!(step.class, alone.class, "{ci_m3}");
    }
}

// ---- sectioned components ---------------------------------------------------------------------------------

#[test]
fn sectioned_pieces_merge_into_the_original_component() {
    let fx = Fixture::new();
    let items: Vec<Item> = (1..=4)
        .map(|i| piece(&format!("p{i}"), "rod", 100.0, &[("Nb94", 1.0e7)]))
        .collect();
    let (units, info) = build_units(&fx.ctx(), &items, 0);
    assert_eq!(units.len(), 1);
    assert_eq!(units[0].id, "rod");
    assert_eq!(units[0].pieces, ["p1", "p2", "p3", "p4"]);
    assert_eq!(units[0].volume_cm3, 400.0);
    assert_eq!(units[0].acts["Nb94"], 4.0e7);
    assert!(info[0].merged);
    assert!(info[0].split_out.is_empty());
    // the merged component is above 280 cm3: it is tested individually (and fails: 4.0e7 Bq, 2.7 Ci/m3)
    let out = group(&fx, &items, Screen::None);
    assert_eq!(out.json["candidates"][0]["item_tests"][0]["id"], "rod");
    assert_eq!(out.json["candidates"][0]["item_tests"][0]["small"], false);
    assert_eq!(
        out.json["candidates"][0]["item_tests"][0]["pieces"],
        json!(["p1", "p2", "p3", "p4"])
    );
    assert_eq!(out.sections[0]["merged"], true);
}

#[test]
fn sectioned_pieces_over_table_2_or_table_3_are_split_out() {
    let fx = Fixture::new();
    let items = vec![
        piece("p1", "rod", 100.0, &[("Nb94", 1.0e7)]),
        piece("p2", "rod", 100.0, &[("Nb94", 1.0e7)]),
        // a piece under 280 cm3 over BTP Table 2 (Nb-94 37 MBq)
        piece("p3", "rod", 100.0, &[("Nb94", 3.8e7)]),
        // a piece over BTP Table 3 (Ni-63 2.6e11 Bq in Class A)
        piece("p4", "rod", 5000.0, &[("Ni63", 2.7e11)]),
        // a large piece is exempt from BTP Table 2
        piece("p5", "rod", 5000.0, &[("Nb94", 3.8e7)]),
    ];
    let (units, info) = build_units(&fx.ctx(), &items, 0);
    assert!(info[0].merged);
    assert_eq!(info[0].pieces, ["p1", "p2", "p3", "p4", "p5"]);
    assert_eq!(info[0].split_out, ["p3", "p4"]);
    let ids: Vec<&str> = units.iter().map(|u| u.id.as_str()).collect();
    assert_eq!(ids, ["rod", "p3", "p4"]);
    assert_eq!(units[0].pieces, ["p1", "p2", "p5"]);
    // the Table 3 limit of Class B and C differs: Ni-63 at 2.7e11 Bq is within the Class C limit 5.5e13 Bq
    let (_, info) = build_units(&fx.ctx(), &items, 2);
    assert_eq!(info[0].split_out, ["p3"]);
    // with only one piece left the component is not merged
    let two = vec![
        piece("q1", "rod", 100.0, &[("Nb94", 1.0e7)]),
        piece("q2", "rod", 100.0, &[("Nb94", 3.8e7)]),
    ];
    let (units, info) = build_units(&fx.ctx(), &two, 0);
    assert!(!info[0].merged);
    assert_eq!(info[0].split_out, ["q2"]);
    assert_eq!(units.len(), 2);
}

// ---- screens ----------------------------------------------------------------------------------------------

#[test]
fn the_37_mbq_screen_averages_when_every_item_is_below_the_activity() {
    let fx = Fixture::new();
    let below = [
        item("a", BtpType::ActivatedMetal, 1.0e6, &[("Nb94", 3.0e7)]),
        item("b", BtpType::ActivatedMetal, 1.0e6, &[("Nb94", 3.0e7)]),
    ];
    let out = group(&fx, &below, Screen::Activity37Mbq);
    assert_eq!(out.json["screen_applied"], "activity_37mbq");
    assert_eq!(out.json["mixture_class"], "A");
    assert_eq!(out.json["candidates"], json!([]));
    // exactly 37 MBq is not below it: the item tests run instead
    let at = [
        item("a", BtpType::ActivatedMetal, 1.0e6, &[("Nb94", 3.7e7)]),
        item("b", BtpType::ActivatedMetal, 1.0e6, &[("Nb94", 1.0)]),
    ];
    let out = group(&fx, &at, Screen::Activity37Mbq);
    assert_eq!(out.json["screen_applied"], Value::Null);
    assert_eq!(out.json["candidates"].as_array().unwrap().len(), 3);
    // the total activity counts, not only the primary gammas
    let total = [item(
        "a",
        BtpType::ActivatedMetal,
        1.0e6,
        &[("Nb94", 2.0e7), ("Ni63", 2.0e7)],
    )];
    assert_eq!(
        group(&fx, &total, Screen::Activity37Mbq).json["screen_applied"],
        Value::Null
    );
}

#[test]
fn the_highest_item_screen_takes_the_highest_item_class() {
    let fx = Fixture::new();
    let items = [
        item("filler", BtpType::ActivatedMetal, 1.0e7, &[]),
        item(
            "hot",
            BtpType::ActivatedMetal,
            1.0e6,
            &[("Nb94", bq(0.1, 1.0e6))],
        ),
    ];
    let out = group(&fx, &items, Screen::HighestItem);
    assert_eq!(out.json["screen_applied"], "highest_item");
    // the average is Class A; the hot item alone is Class C
    assert_eq!(out.json["averaged_class"], "A");
    assert_eq!(out.json["mixture_class"], "C");
    assert!(out.removed.is_empty());
}

// ---- encapsulation ----------------------------------------------------------------------------------------

fn enc(total: f64, mass: f64, density: f64, waste: Option<f64>) -> EncapsulationSpec {
    EncapsulationSpec {
        total_volume_cm3: total,
        encapsulant_mass_g: mass,
        encapsulant_density_g_cm3: density,
        waste_volume_cm3: waste,
    }
}

#[test]
fn loading_of_14_percent_gets_the_whole_encapsulated_volume() {
    let btp = BtpData::bundled().unwrap();
    let full = capsule(&btp, &enc(1.0e6, 1.0e6, 2.0, None), 2.0e5, 1000.0);
    assert_eq!(full.credit, Credit::Full);
    assert_eq!(full.loading, 0.2);
    assert_eq!(full.credited_volume_cm3, 1.0e6);
    assert_eq!(full.mass_credit_g, 1.0e6);
    assert_eq!(full.credited_mass_g, 1.0e6 + 1000.0);
    // the loading threshold is inclusive: 14 %
    let boundary = capsule(&btp, &enc(100.0, 100.0, 2.0, None), 14.0, 1.0);
    assert_eq!(boundary.loading, 0.14);
    assert_eq!(boundary.credit, Credit::Full);
    let under = capsule(&btp, &enc(100.0, 100.0, 2.0, None), 13.9, 1.0);
    assert_eq!(under.credit, Credit::LowLoading);
}

#[test]
fn loading_under_14_percent_is_capped_at_0_2_m3_and_500_kg() {
    let btp = BtpData::bundled().unwrap();
    let low = capsule(&btp, &enc(1.0e6, 1.0e6, 2.0, None), 1.0e5, 1000.0);
    assert_eq!(low.credit, Credit::LowLoading);
    assert_eq!(low.credited_volume_cm3, 2.0e5);
    assert_eq!(low.credited_mass_g, 5.0e5);
    // never more than the encapsulated volume or mass
    let small = capsule(&btp, &enc(1.0e5, 2.0e5, 2.0, Some(1.0e3)), 50.0, 100.0);
    assert_eq!(small.credit, Credit::LowLoading);
    assert_eq!(small.credited_volume_cm3, 1.0e5);
    assert_eq!(small.mass_credit_g, 2.0e5_f64.min(2.0 * (1.0e5 - 1.0e3)));
    assert_eq!(small.credited_mass_g, small.total_mass_g);
    assert_eq!(small.waste_volume_cm3, 1.0e3);
}

#[test]
fn containers_over_331_cubic_feet_need_an_alternative_approach() {
    let btp = BtpData::bundled().unwrap();
    let limit = btp.thresholds.encapsulation_max_volume_cm3;
    let at = capsule(&btp, &enc(limit, 1.0, 2.0, Some(limit * 0.5)), 1.0, 1.0);
    assert_eq!(at.credit, Credit::Full);
    let over = capsule(
        &btp,
        &enc(limit * 1.000001, 1.0, 2.0, Some(limit * 0.5)),
        1.0,
        1.0,
    );
    assert_eq!(over.credit, Credit::Alternative);
    // below the loading threshold the large container still gets the 0.2 m3 cap
    let low = capsule(&btp, &enc(limit * 1.5, 1.0, 2.0, Some(1.0e3)), 1.0, 1.0);
    assert_eq!(low.credit, Credit::LowLoading);
}

#[test]
fn encapsulant_density_credit_is_capped_at_2_5() {
    let btp = BtpData::bundled().unwrap();
    // 1e6 cm3 total, 2e5 waste: 8e5 cm3 of encapsulant at 3.0 g/cm3 is credited at 2.5 g/cm3
    let heavy = capsule(&btp, &enc(1.0e6, 3.0 * 8.0e5, 3.0, Some(2.0e5)), 2.0e5, 1.0);
    assert_eq!(heavy.mass_credit_g, 2.5 * 8.0e5);
    // a lighter declared density is taken as declared
    let light = capsule(&btp, &enc(1.0e6, 3.0 * 8.0e5, 1.5, Some(2.0e5)), 2.0e5, 1.0);
    assert_eq!(light.mass_credit_g, 1.5 * 8.0e5);
    // and the encapsulant mass itself caps the credit
    let thin = capsule(&btp, &enc(1.0e6, 1000.0, 2.0, Some(2.0e5)), 2.0e5, 1.0);
    assert_eq!(thin.mass_credit_g, 1000.0);
}

fn source(id: &str, volume_cm3: f64, mass_g: f64, acts: &[(&str, f64)]) -> Item {
    Item {
        mass_g,
        ..item(id, BtpType::SealedSource, volume_cm3, acts)
    }
}

#[test]
fn encapsulation_averages_a_passing_source_over_the_credited_volume() {
    let fx = Fixture::new();
    // 2.0e8 Bq Cs-137 (BTP Table 2 Class A: 2.66e8) in 100 cm3: 54 Ci/m3 alone, Class C
    let items = [source("src", 100.0, 500.0, &[("Cs137", 2.0e8)])];
    let alone = fx
        .ctx()
        .evaluate(WasteType::General, 100.0, 500.0, &items[0].acts)
        .unwrap();
    assert_eq!(alone.class, WasteClass::C);
    // low loading: credited 0.2 m3 and 500 kg
    let step = encapsulated_step(&fx.ctx(), &enc(5.0e5, 1.0e6, 2.0, None), &items).unwrap();
    assert_eq!(step.class, WasteClass::A);
    assert_eq!(step.status, "classified");
    assert_eq!(step.encapsulation["status"], "low_loading");
    assert_eq!(step.encapsulation["credited_volume_cm3"], 2.0e5);
    assert_eq!(step.encapsulation["credited_mass_g"], 5.0e5);
    assert_eq!(step.encapsulation["class"], "A");
    assert_eq!(step.encapsulation["class_c_cap"]["passes"], true);
    assert_eq!(step.groups.len(), 1);
    // loading 100 % of 100 cm3: the whole volume is credited
    let step = encapsulated_step(&fx.ctx(), &enc(100.0, 1.0, 2.0, Some(50.0)), &items).unwrap();
    assert_eq!(step.encapsulation["status"], "credited");
    assert_eq!(step.encapsulation["credited_volume_cm3"], 100.0);
}

#[test]
fn encapsulation_does_not_credit_an_item_that_fails_its_tests() {
    let fx = Fixture::new();
    // the BTP section 3.8.2 source: 33 TBq Cs-137 in 0.5 m3 is inside the Class C cap
    let items = [source("src", 1000.0, 1.0e4, &[("Cs137", 3.3e13)])];
    let step = encapsulated_step(&fx.ctx(), &enc(5.0e5, 1.0e6, 2.0, None), &items).unwrap();
    assert_eq!(step.encapsulation["class_c_cap"]["class"], "C");
    assert_eq!(step.encapsulation["class_c_cap"]["passes"], true);
    // but the item is over the BTP Table 2 and factor limits: it is removed and classified alone
    let group = &step.groups[0];
    assert_eq!(group["candidates"][2]["removed"], json!(["src"]));
    assert_eq!(step.class, WasteClass::AboveClassC);
}

#[test]
fn the_class_c_cap_applies_to_the_whole_package() {
    let fx = Fixture::new();
    // 4.8e12 Bq Cs-137 meets BTP Table 2 Class C, but 1000 cm3 of package is 130 000 Ci/m3
    let items = [source("src", 500.0, 1000.0, &[("Cs137", 4.8e12)])];
    let step = encapsulated_step(&fx.ctx(), &enc(1000.0, 1.0, 2.0, None), &items).unwrap();
    assert_eq!(step.status, "exceeds_class_c_cap");
    assert_eq!(step.encapsulation["status"], "exceeds_class_c_cap");
    assert_eq!(step.encapsulation["class_c_cap"]["passes"], false);
    assert_eq!(step.encapsulation["class_c_cap"]["class"], "above_class_c");
    assert_eq!(step.class, WasteClass::AboveClassC);
}

#[test]
fn mass_based_limits_use_the_credited_mass() {
    let fx = Fixture::new();
    // Am-241 1.0e6 Bq (27 uCi) in a 10 g source; table 3 allows 1.11e8 Bq
    let items = [source("am", 2.0, 10.0, &[("Am241", 1.0e6)])];
    let step = encapsulated_step(&fx.ctx(), &enc(5.0e5, 1.0e6, 2.0, None), &items).unwrap();
    assert_eq!(step.encapsulation["credited_mass_g"], 5.0e5);
    assert_eq!(step.class, WasteClass::A);
}

#[test]
fn container_over_the_volume_limit_has_no_class() {
    let fx = Fixture::new();
    let items = [source("src", 4.0e6, 1.0e6, &[("Cs137", 1.0e6)])];
    let step = encapsulated_step(&fx.ctx(), &enc(1.0e7, 1.0e6, 2.0, None), &items).unwrap();
    assert_eq!(step.status, "alternative_approach_required");
    assert_eq!(step.class, WasteClass::Unknown);
    assert_eq!(step.encapsulation["class"], Value::Null);
    assert_eq!(step.encapsulation["credited_volume_cm3"], Value::Null);
    assert!(step.groups.is_empty());
}

#[test]
fn unknown_coverage_makes_the_group_and_package_unknown() {
    let fx = Fixture::new();
    let items = [
        item("a", BtpType::ActivatedMetal, 1.0e6, &[("Nb94", 1.0e6)]),
        item("b", BtpType::ActivatedMetal, 1.0e6, &[("Fe55", 1.0e6)]),
    ];
    let step = plain_step(&fx.ctx(), Screen::None, &items).unwrap();
    assert_eq!(step.class, WasteClass::Unknown);
    assert_eq!(step.status, "unknown");
    assert_eq!(step.groups[0]["unknown_items"], json!(["b"]));
    assert_eq!(step.groups[0]["mixture_class"], "unknown");
}

#[test]
fn package_class_is_the_highest_of_the_waste_type_groups() {
    let fx = Fixture::new();
    let items = [
        item(
            "metal",
            BtpType::ActivatedMetal,
            1.0e6,
            &[("Nb94", bq(0.001, 1.0e6))],
        ),
        source("src", 1.0e6, 1.0e6, &[("Cs137", bq(3.0, 1.0e6))]),
        source("src2", 1.0e6, 1.0e6, &[]),
    ];
    let step = plain_step(&fx.ctx(), Screen::None, &items).unwrap();
    assert_eq!(step.groups.len(), 2);
    assert_eq!(step.groups[0]["waste_type"], "activated_metal");
    assert_eq!(step.groups[0]["mixture_class"], "A");
    assert_eq!(step.groups[1]["waste_type"], "sealed_source");
    // 3 Ci/m3 Cs-137 in 1 m3 fails the Class A tests (BTP Table 2 and twice the 1 Ci/m3 limit) and is removed
    assert_eq!(step.groups[1]["averaged_class"], "B");
    assert_eq!(
        step.groups[1]["removed_items"],
        json!([{"id": "src", "own_class": "B"}])
    );
    assert_eq!(step.class, WasteClass::B);
}

// ---- end to end: spec, refusals, determinism -------------------------------------------------------------

fn spec() -> Value {
    json!({
        "schema": SPEC_SCHEMA,
        "rules": "us-nrc-10cfr61.55-v1",
        "targets": [2, 3],
        "nuclide_properties": {
            "Nb94": {"z": 41, "half_life_s": 2.03e4 * YEAR_S, "alpha_emitting": false},
            "Cs137": {"z": 55, "half_life_s": 30.17 * YEAR_S, "alpha_emitting": false},
        },
        "items": [
            {"id": "a", "waste_type": "activated_metal", "mass_g": 7800.0,
             "displaced_volume_cm3": 1000.0,
             "activity": {"declared_bq": {"2": {"Nb94": 1.0e6}, "3": {"Nb-94": 5.0e5}}}},
            {"id": "b", "waste_type": "cartridge_filter", "mass_g": 500.0,
             "envelope_volume_cm3": 2000.0,
             "activity": {"declared_bq": {"2": {"Cs137": 1.0e6}, "3": {"Cs137": 5.0e5}}}},
        ],
    })
}

fn refused(spec: &Value) -> String {
    run_doc(&spec.to_string(), Path::new(".")).unwrap_err()
}

#[test]
fn a_declared_spec_runs_and_the_result_is_deterministic() {
    let first = run_doc(&spec().to_string(), Path::new(".")).unwrap();
    let second = run_doc(&spec().to_string(), Path::new(".")).unwrap();
    assert_eq!(first.to_string(), second.to_string());
    assert_eq!(first["schema"], RESULT_SCHEMA);
    assert_eq!(first["screen"], "none");
    assert_eq!(first["encapsulated"], false);
    assert_eq!(first["btp"], BUNDLED_BTP_ID);
    assert_eq!(first["steps"].as_array().unwrap().len(), 2);
    let step = &first["steps"][0];
    assert_eq!(step["step"], 2);
    assert_eq!(step["t_s"], Value::Null);
    assert_eq!(step["items"][0]["activities_bq"]["Nb94"], 1.0e6);
    assert_eq!(
        first["steps"][1]["items"][0]["activities_bq"]["Nb94"],
        5.0e5
    );
    assert_eq!(step["items"][1]["volume_cm3"], 2000.0);
    assert_eq!(step["groups"].as_array().unwrap().len(), 2);
    assert_eq!(step["encapsulation"], Value::Null);
    assert_eq!(first["readings"].as_array().unwrap().len(), READINGS.len());
    assert_eq!(
        first["not_claimed"].as_array().unwrap().len(),
        NOT_CLAIMED.len()
    );
    assert_eq!(first["spec_sha256"].as_str().unwrap().len(), 64);
    assert_eq!(first["btp_sha256"], BtpData::bundled().unwrap().sha256);
}

#[test]
fn a_run_result_gives_per_gram_activity_times_mass() {
    let scratch = Scratch::new();
    let run = json!({"entry_point": "test", "mode": "coupled", "steps": [
        {"step": 2, "t_s": 100.0, "activity_Bq_per_g": {"Nb94": 10.0}},
        {"step": 3, "t_s": 200.0, "activity_Bq_per_g": {"Nb94": 5.0}},
    ]});
    std::fs::write(scratch.0.join("run.json"), run.to_string()).unwrap();
    let mut doc = spec();
    doc["items"] = json!([
        {"id": "a", "waste_type": "activated_metal", "mass_g": 1000.0, "displaced_volume_cm3": 128.0,
         "activity": {"result": "run.json"}},
        {"id": "b", "waste_type": "activated_metal", "mass_g": 300.0, "displaced_volume_cm3": 38.0,
         "activity": {"result": "run.json"}},
    ]);
    let result = run_doc(&doc.to_string(), &scratch.0).unwrap();
    assert_eq!(result["steps"][0]["t_s"], 100.0);
    assert_eq!(result["steps"][1]["t_s"], 200.0);
    assert_eq!(
        result["steps"][0]["items"][0]["activities_bq"]["Nb94"],
        10_000.0
    );
    assert_eq!(
        result["steps"][1]["items"][1]["activities_bq"]["Nb94"],
        1500.0
    );
    assert_eq!(result["inputs"].as_array().unwrap().len(), 2);
    assert_eq!(result["steps"][0]["items"][1]["small"], true);
}

#[test]
fn refusals_have_distinct_messages() {
    let mut messages = BTreeSet::new();
    let mut check = |label: &str, edit: &dyn Fn(&mut Value), expect: &str| {
        let mut doc = spec();
        edit(&mut doc);
        let message = refused(&doc);
        assert!(message.contains(expect), "{label}: {message}");
        assert!(messages.insert(message), "{label}: repeated message");
    };
    check(
        "schema",
        &|d| d["schema"] = json!("nope"),
        "unsupported waste package schema",
    );
    check(
        "empty items",
        &|d| d["items"] = json!([]),
        "at least one item",
    );
    check(
        "targets",
        &|d| d["targets"] = json!([0]),
        "positive one-based",
    );
    check(
        "screen",
        &|d| d["screen"] = json!("middle"),
        "unknown screen",
    );
    check(
        "type",
        &|d| d["items"][0]["waste_type"] = json!("rubble"),
        "unknown waste_type",
    );
    check(
        "duplicate",
        &|d| d["items"][1]["id"] = json!("a"),
        "duplicate item id",
    );
    check(
        "empty id",
        &|d| d["items"][1]["id"] = json!(" "),
        "id must not be empty",
    );
    check(
        "mass missing",
        &|d| d["items"][0]["mass_g"] = Value::Null,
        "mass_g is missing",
    );
    check(
        "mass zero",
        &|d| d["items"][0]["mass_g"] = json!(0.0),
        "mass_g must be finite and positive",
    );
    check(
        "volume missing",
        &|d| d["items"][0]["displaced_volume_cm3"] = Value::Null,
        "displaced_volume_cm3 is missing",
    );
    check(
        "volume negative",
        &|d| d["items"][0]["displaced_volume_cm3"] = json!(-1.0),
        "displaced_volume_cm3 must be finite and positive",
    );
    check(
        "filter volume",
        &|d| d["items"][1]["envelope_volume_cm3"] = Value::Null,
        "envelope_volume_cm3 is missing",
    );
    check(
        "filter displaced",
        &|d| d["items"][1]["displaced_volume_cm3"] = json!(10.0),
        "takes envelope_volume_cm3",
    );
    check(
        "metal envelope",
        &|d| d["items"][0]["envelope_volume_cm3"] = json!(10.0),
        "only a cartridge_filter",
    );
    check(
        "activity both",
        &|d| d["items"][0]["activity"]["result"] = json!("x.json"),
        "both result and declared_bq",
    );
    check(
        "activity none",
        &|d| d["items"][0]["activity"] = json!({}),
        "needs result or declared_bq",
    );
    check(
        "step not target",
        &|d| d["items"][0]["activity"]["declared_bq"]["9"] = json!({}),
        "not a target step",
    );
    check(
        "step missing",
        &|d| {
            d["items"][0]["activity"]["declared_bq"]
                .as_object_mut()
                .unwrap()
                .remove("3");
        },
        "no activity for target step 3",
    );
    check(
        "step key",
        &|d| d["items"][0]["activity"]["declared_bq"]["x"] = json!({}),
        "not a step number",
    );
    check(
        "negative activity",
        &|d| d["items"][0]["activity"]["declared_bq"]["2"]["Nb94"] = json!(-1.0),
        "nonnegative",
    );
    check(
        "alias duplicate",
        &|d| d["items"][0]["activity"]["declared_bq"]["2"]["Nb-94"] = json!(1.0),
        "duplicate activity keys",
    );
    check("unknown key", &|d| d["extra"] = json!(1), "unknown field");
}

#[test]
fn section_refusals() {
    let mut doc = spec();
    doc["items"][0]["section_of"] = json!("rod");
    assert!(refused(&doc).contains("only one piece"));
    doc["items"][1]["section_of"] = json!("rod");
    assert!(refused(&doc).contains("different waste types"));
    doc["items"][1]["waste_type"] = json!("activated_metal");
    doc["items"][1]["displaced_volume_cm3"] = json!(10.0);
    doc["items"][1]["envelope_volume_cm3"] = Value::Null;
    assert!(run_doc(&doc.to_string(), Path::new(".")).is_ok());
}

#[test]
fn encapsulation_refusals() {
    let block = json!({"total_volume_cm3": 1.0e5, "encapsulant_mass_g": 1.0e5, "encapsulant_density_g_cm3": 2.0});
    let mut doc = spec();
    doc["encapsulation"] = block.clone();
    assert!(run_doc(&doc.to_string(), Path::new(".")).is_ok());

    let mut mixed = doc.clone();
    mixed["items"][1]["encapsulated"] = json!(false);
    assert!(refused(&mixed).contains("cannot share a package"));
    let mut none = doc.clone();
    none["items"][0]["encapsulated"] = json!(false);
    none["items"][1]["encapsulated"] = json!(false);
    assert!(refused(&none).contains("no item is encapsulated"));
    let mut flagged = spec();
    flagged["items"][0]["encapsulated"] = json!(true);
    assert!(refused(&flagged).contains("no encapsulation block"));

    for field in [
        "total_volume_cm3",
        "encapsulant_mass_g",
        "encapsulant_density_g_cm3",
    ] {
        let mut bad = doc.clone();
        bad["encapsulation"][field] = json!(0.0);
        assert!(refused(&bad).contains(field), "{field}");
    }
    let mut waste_volume = doc.clone();
    waste_volume["encapsulation"]["waste_volume_cm3"] = json!(-1.0);
    assert!(refused(&waste_volume).contains("waste_volume_cm3"));
    let mut loading = doc.clone();
    loading["encapsulation"]["waste_volume_cm3"] = json!(2.0e5);
    assert!(refused(&loading).contains("waste loading above 1"));
    // the item volumes (1000 + 2000 cm3) are the waste volume unless declared
    let mut summed = doc.clone();
    summed["encapsulation"]["total_volume_cm3"] = json!(3000.0);
    assert!(run_doc(&summed.to_string(), Path::new(".")).is_ok());
    summed["encapsulation"]["total_volume_cm3"] = json!(2999.0);
    assert!(refused(&summed).contains("waste loading above 1"));
    let mut screen = doc;
    screen["screen"] = json!("highest_item");
    assert!(refused(&screen).contains("not available with encapsulation"));
}

#[test]
fn a_refusal_writes_nothing() {
    let scratch = Scratch::new();
    let mut doc = spec();
    doc["items"][0]["waste_type"] = json!("rubble");
    let path = scratch.0.join("spec.json");
    std::fs::write(&path, doc.to_string()).unwrap();
    let out = scratch.0.join("out.json");
    let error = run(path.to_str().unwrap(), Some(out.to_str().unwrap())).unwrap_err();
    assert!(error.contains("unknown waste_type"));
    assert!(!out.exists());
    // and an accepted spec writes the same document it returns
    std::fs::write(&path, spec().to_string()).unwrap();
    let result = run(path.to_str().unwrap(), Some(out.to_str().unwrap())).unwrap();
    let written: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(written["schema"], RESULT_SCHEMA);
    assert_eq!(written["spec_sha256"], result["spec_sha256"]);
    assert_eq!(written["steps"].as_array().unwrap().len(), 2);
}

#[test]
fn mismatched_timestamps_and_missing_files_are_refused() {
    let scratch = Scratch::new();
    let run = |t: f64| {
        json!({"entry_point": "t", "mode": "coupled", "steps": [
        {"step": 2, "t_s": t, "activity_Bq_per_g": {"Nb94": 1.0}},
        {"step": 3, "t_s": t + 1.0, "activity_Bq_per_g": {"Nb94": 1.0}}]})
    };
    std::fs::write(scratch.0.join("r1.json"), run(10.0).to_string()).unwrap();
    std::fs::write(scratch.0.join("r2.json"), run(20.0).to_string()).unwrap();
    let mut doc = spec();
    doc["items"][0]["activity"] = json!({"result": "r1.json"});
    doc["items"][1] = json!({"id": "b", "waste_type": "activated_metal", "mass_g": 5.0,
        "displaced_volume_cm3": 1.0, "activity": {"result": "r2.json"}});
    let error = run_doc(&doc.to_string(), &scratch.0).unwrap_err();
    assert!(error.contains("differs from"), "{error}");
    doc["items"][1]["activity"] = json!({"result": "absent.json"});
    let error = run_doc(&doc.to_string(), &scratch.0).unwrap_err();
    assert!(error.contains("cannot read result"), "{error}");
}
