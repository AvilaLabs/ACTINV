//! Encapsulation credit and the classification of one target step.

use std::collections::BTreeMap;

use actinv_core::waste::{Coverage, WasteClass, WasteType};
use actinv_core::waste_btp::BtpData;
use serde_json::{json, Value};

use super::groups::classify_group;
use super::items::{total_activity, totals, worst, Ctx, Item, Unit};
use super::load::Loaded;
use super::spec::{BtpType, EncapsulationSpec, Screen};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Credit {
    /// loading at least the minimum and the container no larger than the limit
    Full,
    /// loading under the minimum: at most 0.2 m3 and 500 kg
    LowLoading,
    /// loading at least the minimum in a container above the volume limit
    Alternative,
}

pub(super) struct Capsule {
    pub(super) waste_volume_cm3: f64,
    pub(super) loading: f64,
    pub(super) credit: Credit,
    pub(super) credited_volume_cm3: f64,
    pub(super) credited_mass_g: f64,
    /// encapsulant mass credited, after the density cap
    pub(super) mass_credit_g: f64,
    /// item mass plus the credited encapsulant, before the 500 kg cap
    pub(super) total_mass_g: f64,
}

/// The volume and mass the encapsulated package is averaged over.
pub(super) fn capsule(
    btp: &BtpData,
    enc: &EncapsulationSpec,
    item_volume_cm3: f64,
    item_mass_g: f64,
) -> Capsule {
    let t = &btp.thresholds;
    let waste_volume_cm3 = enc.waste_volume_cm3.unwrap_or(item_volume_cm3);
    let loading = waste_volume_cm3 / enc.total_volume_cm3;
    let density = enc
        .encapsulant_density_g_cm3
        .min(t.encapsulant_max_density_g_cm3);
    let mass_credit_g = enc
        .encapsulant_mass_g
        .min(density * (enc.total_volume_cm3 - waste_volume_cm3));
    let total_mass_g = item_mass_g + mass_credit_g;
    let (credit, credited_volume_cm3, credited_mass_g) = if loading >= t.encapsulation_min_loading {
        if enc.total_volume_cm3 <= t.encapsulation_max_volume_cm3 {
            (Credit::Full, enc.total_volume_cm3, total_mass_g)
        } else {
            (Credit::Alternative, 0.0, 0.0)
        }
    } else {
        (
            Credit::LowLoading,
            enc.total_volume_cm3.min(t.low_loading_max_volume_cm3),
            total_mass_g.min(t.low_loading_max_mass_g),
        )
    };
    Capsule {
        waste_volume_cm3,
        loading,
        credit,
        credited_volume_cm3,
        credited_mass_g,
        mass_credit_g,
        total_mass_g,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// one target step

pub(super) struct StepClass {
    pub(super) groups: Vec<Value>,
    pub(super) sections: Vec<Value>,
    pub(super) class: WasteClass,
    pub(super) status: &'static str,
    pub(super) encapsulation: Value,
}

pub(super) fn plain_step(ctx: &Ctx, screen: Screen, items: &[Item]) -> Result<StepClass, String> {
    let mut by_type: BTreeMap<BtpType, Vec<Item>> = BTreeMap::new();
    for item in items {
        by_type.entry(item.btp_type).or_default().push(item.clone());
    }
    let mut class = WasteClass::A;
    let mut groups = Vec::new();
    let mut sections = Vec::new();
    for (btp_type, group_items) in &by_type {
        let group = classify_group(
            ctx,
            btp_type.name(),
            btp_type.rules(),
            group_items,
            screen,
            None,
        )?;
        class = worst(class, group.class);
        for (_, own) in &group.removed {
            class = worst(class, *own);
        }
        sections.extend(group.sections);
        groups.push(group.json);
    }
    Ok(StepClass {
        groups,
        sections,
        class,
        status: if class == WasteClass::Unknown {
            "unknown"
        } else {
            "classified"
        },
        encapsulation: Value::Null,
    })
}

pub(super) fn encapsulated_step(
    ctx: &Ctx,
    enc: &EncapsulationSpec,
    items: &[Item],
) -> Result<StepClass, String> {
    // One waste form. When its items carry both rule-row sets (activated metal and general), it is evaluated under
    // each set and the higher class is kept, so neither set's limits are escaped by mixing.
    let mut rule_sets: Vec<WasteType> = Vec::new();
    for waste_type in [WasteType::General, WasteType::ActivatedMetal] {
        if items.iter().any(|item| item.btp_type.rules() == waste_type) {
            rule_sets.push(waste_type);
        }
    }
    let units: Vec<Unit> = items.iter().map(Item::unit).collect();
    let (item_volume, item_mass, all_acts) = totals(&units);
    let cap = capsule(ctx.btp, enc, item_volume, item_mass);
    // the package average over the waste and the whole encapsulant must not exceed Class C
    let mut cap_class = WasteClass::A;
    let mut unknown = false;
    for &waste_type in &rule_sets {
        let cap_evaluation = ctx.evaluate(
            waste_type,
            enc.total_volume_cm3,
            cap.total_mass_g,
            &all_acts,
        )?;
        unknown |= cap_evaluation.coverage != Coverage::Complete;
        cap_class = worst(cap_class, cap_evaluation.class);
    }
    let cap_passes = !unknown && cap_class != WasteClass::AboveClassC;

    let mut group_outs = Vec::new();
    if cap.credit != Credit::Alternative {
        for &waste_type in &rule_sets {
            let label = match (rule_sets.len(), waste_type) {
                (1, _) => "encapsulated",
                (_, WasteType::ActivatedMetal) => "encapsulated_activated_metal_rules",
                _ => "encapsulated_general_rules",
            };
            group_outs.push(classify_group(
                ctx,
                label,
                waste_type,
                items,
                Screen::None,
                Some((cap.credited_volume_cm3, cap.credited_mass_g)),
            )?);
        }
    }
    let (class, status, block_class) = if unknown {
        (WasteClass::Unknown, "unknown", json!(WasteClass::Unknown))
    } else if cap.credit == Credit::Alternative {
        (
            WasteClass::Unknown,
            "alternative_approach_required",
            Value::Null,
        )
    } else if !cap_passes {
        (
            WasteClass::AboveClassC,
            "exceeds_class_c_cap",
            json!(WasteClass::AboveClassC),
        )
    } else {
        let mut class = WasteClass::A;
        let mut group_class = WasteClass::A;
        for group in &group_outs {
            group_class = worst(group_class, group.class);
            class = worst(class, group.class);
            for (_, own) in &group.removed {
                class = worst(class, *own);
            }
        }
        (class, "classified", json!(group_class))
    };
    let block_status = if cap.credit == Credit::Alternative {
        "alternative_approach_required"
    } else if status == "exceeds_class_c_cap" {
        "exceeds_class_c_cap"
    } else if cap.credit == Credit::LowLoading {
        "low_loading"
    } else {
        "credited"
    };
    let credited = cap.credit != Credit::Alternative;
    let encapsulation = json!({
        "waste_volume_cm3": cap.waste_volume_cm3,
        "loading": cap.loading,
        "total_volume_cm3": enc.total_volume_cm3,
        "credited_volume_cm3": credited.then_some(cap.credited_volume_cm3),
        "credited_mass_g": credited.then_some(cap.credited_mass_g),
        "encapsulant_mass_credit_g": cap.mass_credit_g,
        "status": block_status,
        "class": block_class,
        "class_c_cap": {"class": cap_class, "passes": cap_passes},
    });
    let mut groups = Vec::new();
    let mut sections = Vec::new();
    for (index, group) in group_outs.into_iter().enumerate() {
        groups.push(group.json);
        if index == 0 {
            sections = group.sections;
        }
    }
    Ok(StepClass {
        groups,
        sections,
        class,
        status,
        encapsulation,
    })
}

pub(super) fn classify_step(
    ctx: &Ctx,
    loaded: &Loaded,
    step: u64,
    t_s: Option<f64>,
    items: &[Item],
) -> Result<Value, String> {
    let small_cm3 = ctx.btp.thresholds.small_item_cm3;
    let mut item_rows = Vec::with_capacity(items.len());
    for item in items {
        let own = ctx.evaluate(
            item.btp_type.rules(),
            item.volume_cm3,
            item.mass_g,
            &item.acts,
        )?;
        item_rows.push(json!({
            "id": item.id,
            "waste_type": item.btp_type.name(),
            "volume_cm3": item.volume_cm3,
            "mass_g": item.mass_g,
            "small": item.volume_cm3 < small_cm3,
            "total_activity_bq": total_activity(&item.acts),
            "own_class": own.class,
            "activities_bq": item.acts,
            "section_of": item.section_of,
        }));
    }
    let outcome = match &loaded.encapsulation {
        Some(enc) => encapsulated_step(ctx, enc, items)?,
        None => plain_step(ctx, loaded.screen, items)?,
    };
    Ok(json!({
        "step": step,
        "t_s": t_s,
        "package_class": outcome.class,
        "status": outcome.status,
        "items": item_rows,
        "sections": outcome.sections,
        "groups": outcome.groups,
        "encapsulation": outcome.encapsulation,
    }))
}
