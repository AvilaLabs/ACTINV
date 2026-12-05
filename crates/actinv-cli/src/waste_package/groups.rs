//! Sectioned components, the candidate-class loop and the classification of one waste-type group.

use std::collections::{BTreeMap, BTreeSet};

use actinv_core::waste::{Coverage, WasteClass, WasteType};
use serde_json::{json, Value};

use super::items::{
    averaged, rank, rows_of, table2_sum, table3_ok, test_unit, total_activity, totals, worst,
    Averaged, Ctx, Item, ItemTest, Unit,
};
use super::spec::{Screen, CANDIDATES};

pub(super) struct SectionInfo {
    pub(super) component: String,
    pub(super) pieces: Vec<String>,
    pub(super) merged: bool,
    pub(super) split_out: Vec<String>,
}

impl SectionInfo {
    pub(super) fn json(&self) -> Value {
        json!({
            "component": self.component,
            "pieces": self.pieces,
            "merged": self.merged,
            "split_out": self.split_out,
        })
    }
}

/// The units the BTP tests treat as items at candidate class index `x`. The pieces of a sectioned component form
/// one unit when they can be merged: pieces over BTP Table 3, or under the small-item size and over BTP Table 2,
/// are separate items, and the rest merge when at least two remain.
pub(super) fn build_units(ctx: &Ctx, items: &[Item], x: usize) -> (Vec<Unit>, Vec<SectionInfo>) {
    let small = ctx.btp.thresholds.small_item_cm3;
    let mut by_section: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, item) in items.iter().enumerate() {
        if let Some(section) = &item.section_of {
            by_section.entry(section.as_str()).or_default().push(index);
        }
    }
    let mut info = Vec::new();
    let mut merged_pieces: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (section, pieces) in &by_section {
        let mut keep = Vec::new();
        let mut split = Vec::new();
        for &index in pieces {
            let piece = &items[index];
            let fine = table3_ok(ctx, &piece.acts, x)
                && (piece.volume_cm3 >= small || table2_sum(ctx.btp, &piece.acts, x) <= 1.0);
            if fine {
                keep.push(index);
            } else {
                split.push(index);
            }
        }
        let merged = keep.len() >= 2;
        info.push(SectionInfo {
            component: (*section).to_string(),
            pieces: pieces.iter().map(|&i| items[i].id.clone()).collect(),
            merged,
            split_out: split.iter().map(|&i| items[i].id.clone()).collect(),
        });
        if merged {
            merged_pieces.insert(*section, keep);
        }
    }
    let mut units = Vec::new();
    let mut placed: BTreeSet<&str> = BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        let merged_section = item.section_of.as_deref().filter(|section| {
            merged_pieces
                .get(section)
                .is_some_and(|m| m.contains(&index))
        });
        match merged_section {
            Some(section) => {
                if placed.insert(section) {
                    let members = &merged_pieces[section];
                    let parts: Vec<Unit> = members.iter().map(|&i| items[i].unit()).collect();
                    let (volume_cm3, mass_g, acts) = totals(&parts);
                    units.push(Unit {
                        id: section.to_string(),
                        volume_cm3,
                        mass_g,
                        acts,
                        pieces: parts.iter().map(|p| p.id.clone()).collect(),
                    });
                }
            }
            None => units.push(item.unit()),
        }
    }
    (units, info)
}

// ---------------------------------------------------------------------------------------------------------------
// the candidate loop (BTP 3.3.2.2, p.26)

pub(super) struct Candidate {
    pub(super) json: Value,
    pub(super) sections: Vec<Value>,
    pub(super) qualifies: bool,
    /// removed items with the class each has alone
    pub(super) removed: Vec<(String, WasteClass)>,
}

/// Test every unit at candidate class `x`, remove the failures and classify the remainder on its averaged
/// concentrations. `credit` replaces the remainder's volume and mass with the credited geometry of an encapsulated
/// package.
pub(super) fn candidate(
    ctx: &Ctx,
    waste_type: WasteType,
    items: &[Item],
    averaged: &Averaged,
    x: usize,
    credit: Option<(f64, f64)>,
) -> Result<Candidate, String> {
    let small_cm3 = ctx.btp.thresholds.small_item_cm3;
    let (units, sections) = build_units(ctx, items, x);
    let mut evaluations = Vec::with_capacity(units.len());
    for unit in &units {
        evaluations.push(ctx.evaluate(waste_type, unit.volume_cm3, unit.mass_g, &unit.acts)?);
    }
    let small: Vec<usize> = (0..units.len())
        .filter(|&i| units[i].volume_cm3 < small_cm3)
        .collect();
    let pool_sum = if small.is_empty() {
        None
    } else {
        let (_, _, pooled) = totals(small.iter().map(|&i| &units[i]));
        Some(table2_sum(ctx.btp, &pooled, x))
    };

    let mut tests = Vec::with_capacity(units.len());
    let mut test_json = Vec::with_capacity(units.len());
    for (i, unit) in units.iter().enumerate() {
        let rows = rows_of(&evaluations[i]);
        let is_small = small.contains(&i);
        let sum = match pool_sum {
            Some(pooled) if is_small => pooled,
            _ => table2_sum(ctx.btp, &unit.acts, x),
        };
        let test = test_unit(ctx, unit, &rows, x, averaged.controlling, sum);
        test_json.push(item_test_json(&test, unit, is_small));
        tests.push(test);
    }

    let removed: Vec<(String, WasteClass)> = units
        .iter()
        .zip(&tests)
        .zip(&evaluations)
        .filter(|((_, test), _)| !test.passes)
        .map(|((unit, _), evaluation)| (unit.id.clone(), evaluation.class))
        .collect();
    let passing: Vec<&Unit> = units
        .iter()
        .zip(&tests)
        .filter(|(_, test)| test.passes)
        .map(|(unit, _)| unit)
        .collect();
    let remainder = if passing.is_empty() {
        None
    } else {
        let (volume, mass, acts) = totals(passing.iter().copied());
        let (volume, mass) = credit.unwrap_or((volume, mass));
        Some((ctx.evaluate(waste_type, volume, mass, &acts)?, volume, mass))
    };
    let qualifies = remainder
        .as_ref()
        .is_none_or(|(evaluation, _, _)| rank(evaluation.class) <= (x as u8));

    let section_values = section_json_for(&sections);
    let small_ids: Vec<&str> = small.iter().map(|&i| units[i].id.as_str()).collect();
    let removed_ids: Vec<&str> = removed.iter().map(|(id, _)| id.as_str()).collect();
    let pool =
        pool_sum.map(|sum| json!({"items": small_ids, "table2_sum": sum, "passes": sum <= 1.0}));
    let json = json!({
        "class": CANDIDATES[x],
        "small_pool": pool,
        "sections": section_values,
        "item_tests": test_json,
        "removed": removed_ids,
        "remainder_class": remainder.as_ref().map(|(evaluation, _, _)| evaluation.class),
        "remainder_volume_cm3": remainder.as_ref().map(|(_, volume, _)| *volume),
        "remainder_mass_g": remainder.as_ref().map(|(_, _, mass)| *mass),
        "qualifies": qualifies,
    });
    Ok(Candidate {
        json,
        sections: section_values,
        qualifies,
        removed,
    })
}

pub(super) fn section_json_for(sections: &[SectionInfo]) -> Vec<Value> {
    sections.iter().map(SectionInfo::json).collect()
}

pub(super) fn item_test_json(test: &ItemTest, unit: &Unit, small: bool) -> Value {
    let mut value = json!({
        "id": unit.id,
        "passes": test.passes,
        "small": small,
        "primary_gamma": {
            "limit_met": test.primary.limit_met,
            "table2_sum": test.primary.table2_sum,
            "factor": test.primary.factor,
            "tested": test.primary.tested,
            "failing": test.primary.failing,
        },
        "others": test.others.iter().map(|other| json!({
            "nuclide": other.nuclide,
            "limit_met": other.limit_met,
        })).collect::<Vec<_>>(),
    });
    if !unit.pieces.is_empty() {
        value["pieces"] = json!(unit.pieces);
    }
    value
}

// ---------------------------------------------------------------------------------------------------------------
// one group of one waste type

pub(super) struct GroupOut {
    pub(super) json: Value,
    pub(super) class: WasteClass,
    pub(super) removed: Vec<(String, WasteClass)>,
    pub(super) sections: Vec<Value>,
}

/// Classify the items of one waste type (BTP 3.3.2): the screens when selected, else the candidate-class loop.
pub(super) fn classify_group(
    ctx: &Ctx,
    label: &str,
    waste_type: WasteType,
    items: &[Item],
    screen: Screen,
    credit: Option<(f64, f64)>,
) -> Result<GroupOut, String> {
    let thresholds = &ctx.btp.thresholds;
    let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
    let mut unknown = Vec::new();
    for item in items {
        let evaluation = ctx.evaluate(waste_type, item.volume_cm3, item.mass_g, &item.acts)?;
        if evaluation.coverage != Coverage::Complete {
            unknown.push(item.id.clone());
        }
    }
    if !unknown.is_empty() {
        return Ok(GroupOut {
            json: json!({
                "waste_type": label,
                "items": ids,
                "screen_applied": null,
                "candidates": [],
                "mixture_class": WasteClass::Unknown,
                "removed_items": [],
                "unknown_items": unknown,
            }),
            class: WasteClass::Unknown,
            removed: Vec::new(),
            sections: Vec::new(),
        });
    }

    let all_units: Vec<Unit> = items.iter().map(Item::unit).collect();
    let average = averaged(ctx, waste_type, &all_units, credit)?;
    // a screen merges sections at the class of the whole group's average
    let star = usize::from(rank(average.evaluation.class).min(2));
    let screened = match screen {
        Screen::None => None,
        Screen::Activity37Mbq => {
            let (units, sections) = build_units(ctx, items, star);
            units
                .iter()
                .all(|unit| total_activity(&unit.acts) < thresholds.screen_activity_bq)
                .then_some((average.evaluation.class, "activity_37mbq", sections))
        }
        Screen::HighestItem => {
            let (units, sections) = build_units(ctx, items, star);
            let mut class = WasteClass::A;
            for unit in &units {
                let own = ctx.evaluate(waste_type, unit.volume_cm3, unit.mass_g, &unit.acts)?;
                class = worst(class, own.class);
            }
            Some((class, "highest_item", sections))
        }
    };

    type Parts = (
        Option<&'static str>,
        WasteClass,
        Vec<(String, WasteClass)>,
        Vec<Value>,
        Vec<Value>,
    );
    let (screen_applied, mixture, removed, section_values, candidates): Parts = match screened {
        Some((class, name, sections)) => (
            Some(name),
            class,
            Vec::new(),
            section_json_for(&sections),
            Vec::new(),
        ),
        None => {
            let mut first = None;
            let mut results = Vec::with_capacity(CANDIDATES.len());
            for x in 0..CANDIDATES.len() {
                let result = candidate(ctx, waste_type, items, &average, x, credit)?;
                if first.is_none() && result.qualifies {
                    first = Some(x);
                }
                results.push(result);
            }
            // when no class qualifies the group is above Class C; the items removed at Class C are reported
            let pick = first.unwrap_or(CANDIDATES.len() - 1);
            let mixture = match first {
                Some(x) => CANDIDATES[x],
                None => WasteClass::AboveClassC,
            };
            let removed = results[pick].removed.clone();
            let sections = results[pick].sections.clone();
            let candidates: Vec<Value> = results.into_iter().map(|result| result.json).collect();
            (None, mixture, removed, sections, candidates)
        }
    };
    let json = json!({
        "waste_type": label,
        "items": ids,
        "screen_applied": screen_applied,
        "restrictive_table": average.restrictive_table,
        "table1_sum": average.table1_sum,
        "table2_sum": average.table2_sum,
        "primary_gamma_share": average.share,
        "primary_gamma_controlling": average.controlling,
        "averaged_class": average.evaluation.class,
        "candidates": candidates,
        "mixture_class": mixture,
        "removed_items": removed.iter().map(|(id, class)| json!({"id": id, "own_class": class})).collect::<Vec<_>>(),
    });
    Ok(GroupOut {
        json,
        class: mixture,
        removed,
        sections: section_values,
    })
}
