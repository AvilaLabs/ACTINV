//! Loading the spec: validation, activity sources and the per-item step activities.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::waste::{self, ComponentSpec, ExternalTritium, InputResults};
use actinv_core::waste::{normalize_nuclide_key, NuclideProperties, RulePack};
use actinv_core::waste_btp::BtpData;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::spec::{
    ActivitySpec, BtpType, EncapsulationSpec, PackageSpec, Screen, BUNDLED_BTP_ID, SPEC_SCHEMA,
};

/// An item with its activity at every target step.
pub(super) struct ItemBase {
    pub(super) id: String,
    pub(super) btp_type: BtpType,
    pub(super) volume_cm3: f64,
    pub(super) mass_g: f64,
    pub(super) section_of: Option<String>,
    pub(super) acts: BTreeMap<u64, BTreeMap<String, f64>>,
}

pub(super) struct Loaded {
    pub(super) spec_sha256: String,
    pub(super) rules_name: String,
    pub(super) rules: RulePack,
    pub(super) btp: BtpData,
    pub(super) targets: Vec<u64>,
    pub(super) properties: BTreeMap<String, NuclideProperties>,
    pub(super) screen: Screen,
    pub(super) encapsulation: Option<EncapsulationSpec>,
    pub(super) items: Vec<ItemBase>,
    pub(super) t_s: BTreeMap<u64, Option<f64>>,
    pub(super) inputs: Vec<Value>,
}

pub(super) fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(super) fn positive(value: Option<f64>, id: &str, field: &str) -> Result<f64, String> {
    match value {
        None => Err(format!("item {id}: {field} is missing")),
        Some(v) if v.is_finite() && v > 0.0 => Ok(v),
        Some(_) => Err(format!("item {id}: {field} must be finite and positive")),
    }
}

pub(super) fn selected_btp(btp: Option<&str>, base: &Path) -> Result<BtpData, String> {
    match btp {
        None => BtpData::bundled(),
        Some(id) if id == BUNDLED_BTP_ID => BtpData::bundled(),
        Some(path) => {
            let file = base.join(path);
            let text = std::fs::read_to_string(&file)
                .map_err(|error| format!("cannot read BTP data {}: {error}", file.display()))?;
            BtpData::parse(&text)
        }
    }
}

/// Canonical nuclide keys, finite nonnegative activities, no duplicates after normalization.
pub(super) fn normalize_activities(
    id: &str,
    step: u64,
    raw: impl IntoIterator<Item = (String, f64)>,
) -> Result<BTreeMap<String, f64>, String> {
    let mut acts = BTreeMap::new();
    for (name, bq) in raw {
        if !bq.is_finite() || bq < 0.0 {
            return Err(format!(
                "item {id}: activity of {name} at step {step} must be finite and nonnegative"
            ));
        }
        let key = normalize_nuclide_key(&name).map_err(|error| format!("item {id}: {error}"))?;
        if acts.insert(key.clone(), bq).is_some() {
            return Err(format!(
                "item {id}: duplicate activity keys after identity normalization: '{key}'"
            ));
        }
    }
    Ok(acts)
}

pub(super) fn load(text: &str, base: &Path) -> Result<Loaded, String> {
    let spec: PackageSpec = serde_json::from_str(text)
        .map_err(|error| format!("cannot parse waste package spec: {error}"))?;
    if spec.schema != SPEC_SCHEMA {
        return Err(format!(
            "unsupported waste package schema '{}'",
            spec.schema
        ));
    }
    if spec.targets.is_empty() {
        return Err("targets must name at least one result step".into());
    }
    waste::validate_targets(&spec.targets)?;
    let screen = Screen::parse(spec.screen.as_deref())?;
    if spec.items.is_empty() {
        return Err("items must contain at least one item".into());
    }

    // items: ids, types, geometry
    let mut ids = BTreeSet::new();
    let mut geometry = Vec::with_capacity(spec.items.len());
    for item in &spec.items {
        if item.id.trim().is_empty() {
            return Err("item id must not be empty".into());
        }
        if !ids.insert(item.id.as_str()) {
            return Err(format!("duplicate item id '{}'", item.id));
        }
        let btp_type = BtpType::parse(&item.waste_type).ok_or_else(|| {
            format!(
                "item {}: unknown waste_type '{}' (expected activated_metal, contaminated_material, design_radioactivity_component, sealed_source or cartridge_filter)",
                item.id, item.waste_type
            )
        })?;
        let mass = positive(item.mass_g, &item.id, "mass_g")?;
        let volume = if btp_type == BtpType::CartridgeFilter {
            if item.displaced_volume_cm3.is_some() {
                return Err(format!(
                    "item {}: a cartridge_filter takes envelope_volume_cm3 (BTP Table 4), not displaced_volume_cm3",
                    item.id
                ));
            }
            positive(item.envelope_volume_cm3, &item.id, "envelope_volume_cm3")?
        } else {
            if item.envelope_volume_cm3.is_some() {
                return Err(format!(
                    "item {}: only a cartridge_filter takes envelope_volume_cm3; use displaced_volume_cm3",
                    item.id
                ));
            }
            positive(item.displaced_volume_cm3, &item.id, "displaced_volume_cm3")?
        };
        geometry.push((btp_type, volume, mass));
    }

    // sectioned components
    let mut sections: BTreeMap<&str, Vec<(&str, BtpType)>> = BTreeMap::new();
    for (item, (btp_type, _, _)) in spec.items.iter().zip(&geometry) {
        if let Some(section) = &item.section_of {
            if section.trim().is_empty() {
                return Err(format!("item {}: section_of must not be empty", item.id));
            }
            sections
                .entry(section.as_str())
                .or_default()
                .push((item.id.as_str(), *btp_type));
        }
    }
    for (section, pieces) in &sections {
        if let Some((other, _)) = pieces.iter().find(|(_, t)| *t != pieces[0].1) {
            return Err(format!(
                "section_of '{section}': pieces '{}' and '{other}' have different waste types",
                pieces[0].0
            ));
        }
        if pieces.len() < 2 {
            return Err(format!(
                "section_of '{section}' has only one piece in the package: all pieces of a sectioned component must be in the same package (BTP 3.3.2.3)"
            ));
        }
    }

    // encapsulation
    let encapsulation = spec.encapsulation;
    match &encapsulation {
        Some(enc) => {
            for (name, value) in [
                ("total_volume_cm3", enc.total_volume_cm3),
                ("encapsulant_mass_g", enc.encapsulant_mass_g),
                ("encapsulant_density_g_cm3", enc.encapsulant_density_g_cm3),
            ] {
                if !(value.is_finite() && value > 0.0) {
                    return Err(format!("encapsulation {name} must be finite and positive"));
                }
            }
            if let Some(value) = enc.waste_volume_cm3 {
                if !(value.is_finite() && value > 0.0) {
                    return Err("encapsulation waste_volume_cm3 must be finite and positive".into());
                }
            }
            let encapsulated = spec
                .items
                .iter()
                .filter(|item| item.encapsulated.unwrap_or(true))
                .count();
            if encapsulated == 0 {
                return Err(
                    "the spec has an encapsulation block but no item is encapsulated".into(),
                );
            }
            if encapsulated != spec.items.len() {
                return Err("encapsulated and unencapsulated items cannot share a package: the encapsulation block applies to every item".into());
            }
            let item_volume: f64 = geometry.iter().map(|(_, volume, _)| volume).sum();
            let waste_volume = enc.waste_volume_cm3.unwrap_or(item_volume);
            if waste_volume > enc.total_volume_cm3 {
                return Err(format!(
                    "encapsulation waste volume {waste_volume} cm3 exceeds the total encapsulated volume {} cm3 (waste loading above 1)",
                    enc.total_volume_cm3
                ));
            }
            if screen != Screen::None {
                return Err(format!(
                    "screen '{}' is not available with encapsulation (BTP Figure 5 has no screening step)",
                    screen.name()
                ));
            }
        }
        None => {
            if let Some(item) = spec
                .items
                .iter()
                .find(|item| item.encapsulated == Some(true))
            {
                return Err(format!(
                    "item {} is marked encapsulated but the spec has no encapsulation block",
                    item.id
                ));
            }
        }
    }

    let rules = waste::load_rule_pack(&spec.rules, base)?;
    let btp = selected_btp(spec.btp.as_deref(), base)?;

    // activities
    let mut result_cache: BTreeMap<String, InputResults> = BTreeMap::new();
    let mut t_s: BTreeMap<u64, Option<f64>> = spec.targets.iter().map(|&s| (s, None)).collect();
    let mut inputs = Vec::new();
    let mut items = Vec::with_capacity(spec.items.len());
    for (item, (btp_type, volume_cm3, mass_g)) in spec.items.into_iter().zip(geometry) {
        let ActivitySpec {
            result,
            cells,
            declared_bq,
        } = item.activity;
        let mut per_step: BTreeMap<u64, (Option<f64>, BTreeMap<String, f64>)> = BTreeMap::new();
        match (result, declared_bq) {
            (Some(_), Some(_)) => {
                return Err(format!(
                    "item {}: activity declares both result and declared_bq",
                    item.id
                ))
            }
            (None, None) => {
                return Err(format!(
                    "item {}: activity needs result or declared_bq",
                    item.id
                ))
            }
            (Some(path), None) => {
                if !result_cache.contains_key(&path) {
                    let file = base.join(&path);
                    let bytes = std::fs::read(&file).map_err(|error| {
                        format!(
                            "item {}: cannot read result {}: {error}",
                            item.id,
                            file.display()
                        )
                    })?;
                    let input = waste::load_input_bytes(&bytes)
                        .map_err(|error| format!("item {}: {error}", item.id))?;
                    result_cache.insert(path.clone(), input);
                }
                let input = &result_cache[&path];
                let component = ComponentSpec {
                    id: item.id.clone(),
                    mass_g,
                    displaced_volume_cm3: Some(volume_cm3),
                    density_g_cm3: None,
                    waste_type: btp_type.rules(),
                    cells,
                    external_tritium: ExternalTritium::NotApplicable,
                };
                let found = waste::activity_for_component(input, &component, &spec.targets)?;
                for (step, (time, activities)) in found {
                    let acts = normalize_activities(&item.id, step, activities)?;
                    per_step.insert(step, (Some(time), acts));
                }
                inputs.push(json!({
                    "item": item.id,
                    "result": path,
                    "kind": input.kind,
                    "sha256": input.source_sha256,
                }));
            }
            (None, Some(declared)) => {
                if !cells.is_empty() {
                    return Err(format!(
                        "item {}: cells apply only to a mesh result, not to declared_bq",
                        item.id
                    ));
                }
                for (key, activities) in declared {
                    let step: u64 = key.parse().map_err(|_| {
                        format!(
                            "item {}: declared_bq step '{key}' is not a step number",
                            item.id
                        )
                    })?;
                    if !spec.targets.contains(&step) {
                        return Err(format!(
                            "item {}: declared_bq step {step} is not a target step",
                            item.id
                        ));
                    }
                    let acts = normalize_activities(&item.id, step, activities)?;
                    if per_step.insert(step, (None, acts)).is_some() {
                        return Err(format!("item {}: declared_bq repeats step {step}", item.id));
                    }
                }
                for step in &spec.targets {
                    if !per_step.contains_key(step) {
                        return Err(format!(
                            "item {}: declared_bq has no activity for target step {step}",
                            item.id
                        ));
                    }
                }
            }
        }
        let mut acts = BTreeMap::new();
        for (step, (time, activities)) in per_step {
            if let Some(time) = time {
                let previous = t_s.get(&step).copied().flatten();
                if let Some(previous) = previous.filter(|previous| *previous != time) {
                    return Err(format!(
                        "item {}: result timestamp {time} s at step {step} differs from {previous} s of another item",
                        item.id
                    ));
                }
                t_s.insert(step, Some(time));
            }
            acts.insert(step, activities);
        }
        items.push(ItemBase {
            id: item.id,
            btp_type,
            volume_cm3,
            mass_g,
            section_of: item.section_of,
            acts,
        });
    }

    Ok(Loaded {
        spec_sha256: sha256(text.as_bytes()),
        rules_name: spec.rules,
        rules,
        btp,
        targets: spec.targets,
        properties: spec.nuclide_properties,
        screen,
        encapsulation,
        items,
        t_s,
        inputs,
    })
}
