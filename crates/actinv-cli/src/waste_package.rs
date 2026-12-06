//! `actinv waste package` — concentration averaging of one container of discrete items under the NRC
//! Concentration Averaging and Encapsulation Branch Technical Position (Revision 1, Volume 1, February 2015).
//!
//! Each target step is classified in four layers: the nominal Part 61 evaluator for every item and every average;
//! the item tests of BTP Section 3.3.2 (BTP Table 2, BTP Table 3, the Factors of 2 and 10) at each candidate class;
//! sectioned components (Section 3.3.2.3) and the optional screens (Section 3.3.2.1); and encapsulation credit
//! (Section 3.3.4). The readings the BTP leaves open are fixed in `protocols/ACTINV-P147_PROTOCOL.md` and listed in
//! every result. Concentrations and limits come from the evaluator's own rows; this module adds no Part 61 data.

mod groups;
mod items;
mod load;
mod spec;
mod steps;
#[cfg(test)]
mod tests;

use std::path::Path;

use serde_json::{json, Value};

use crate::waste;

use self::items::{Ctx, Item};
use self::load::{load, Loaded};
use self::spec::{CHOICES, NOT_CLAIMED, READINGS, RESULT_SCHEMA};
use self::steps::classify_step;

fn evaluate(loaded: &Loaded) -> Result<Value, String> {
    let ctx = Ctx::new(&loaded.rules, &loaded.btp, &loaded.properties)?;
    let mut steps = Vec::with_capacity(loaded.targets.len());
    for &step in &loaded.targets {
        let items: Vec<Item> = loaded
            .items
            .iter()
            .map(|base| Item {
                id: base.id.clone(),
                btp_type: base.btp_type,
                volume_cm3: base.volume_cm3,
                mass_g: base.mass_g,
                acts: base.acts[&step].clone(),
                section_of: base.section_of.clone(),
            })
            .collect();
        steps.push(classify_step(
            &ctx,
            loaded,
            step,
            loaded.t_s[&step],
            &items,
        )?);
    }
    Ok(json!({
        "schema": RESULT_SCHEMA,
        "spec_sha256": loaded.spec_sha256,
        "rules": loaded.rules_name,
        "rule_pack_sha256": loaded.rules.sha256,
        "btp": loaded.btp.id,
        "btp_sha256": loaded.btp.sha256,
        "targets": loaded.targets,
        "screen": loaded.screen.name(),
        "encapsulated": loaded.encapsulation.is_some(),
        "inputs": loaded.inputs,
        "steps": steps,
        "readings": READINGS,
        "choices": CHOICES,
        "not_claimed": NOT_CLAIMED,
    }))
}

/// Runs `actinv waste package` on the spec file at `path`, optionally writing the result to `output`.
pub fn run(path: &str, output: Option<&str>) -> Result<Value, String> {
    let source = Path::new(path);
    let base = source.parent().unwrap_or_else(|| Path::new("."));
    let text = std::fs::read_to_string(source)
        .map_err(|error| format!("cannot read waste package spec {path}: {error}"))?;
    let result = run_doc(&text, base)?;
    waste::output_doc(&result, output)?;
    Ok(result)
}

pub(crate) fn run_doc(text: &str, base: &Path) -> Result<Value, String> {
    evaluate(&load(text, base)?)
}
