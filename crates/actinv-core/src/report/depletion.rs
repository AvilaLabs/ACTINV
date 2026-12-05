//! The depletion table and the requested-nuclide check.

use super::*;
use std::collections::BTreeSet;

// ---- depletion ----

/// One row per initial nuclide per step from `summary.depletion`, with the removal channels
/// ranked as the result lists them ("MT102 60%; decay 40%").
pub(super) fn depletion(steps: &[StepView], nuclides: &[String]) -> Result<Built, String> {
    let mut rows = Vec::new();
    let mut without = Vec::new();
    let mut uncertainty = false;
    let mut listed: BTreeSet<String> = BTreeSet::new();
    for step in steps {
        let Some(block) = step.value.pointer("/summary/depletion") else {
            without.push(step.step.to_string());
            continue;
        };
        let context = format!("step {} summary.depletion", step.step);
        let model = text(block, "model", &context)?.to_string();
        let entries = block
            .get("nuclides")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{context} lacks 'nuclides'"))?;
        for entry in entries {
            let context = format!("step {} summary.depletion nuclide", step.step);
            let name = text(entry, "nuclide", &context)?.to_string();
            listed.insert(name.clone());
            if !nuclides.is_empty() && !nuclides.contains(&name) {
                continue;
            }
            let relative = entry
                .get("removal_rate_relative_standard_uncertainty")
                .and_then(Value::as_f64);
            uncertainty |= relative.is_some();
            let channels = entry
                .get("channels")
                .and_then(Value::as_array)
                .ok_or_else(|| format!("{context} '{name}' lacks 'channels'"))?
                .iter()
                .map(|channel| {
                    let label = text(channel, "channel", &context)?;
                    let share = num(channel, "share", &context)?;
                    Ok(format!("{label} {:.4}%", share * 100.0))
                })
                .collect::<Result<Vec<_>, String>>()?
                .join("; ");
            let mut cells = head(step);
            cells.push(Cell::Text(name));
            cells.push(Cell::Text(model.clone()));
            for key in [
                "initial_atoms_per_g",
                "atoms_start_per_g",
                "atoms_end_per_g",
                "depleted_atoms_per_g",
                "depleted_fraction",
                "cumulative_depleted_atoms_per_g",
                "cumulative_depleted_fraction",
                "removal_rate_per_s",
            ] {
                cells.push(Cell::Num(num(entry, key, &context)?));
            }
            cells.push(relative.map_or(Cell::Empty, Cell::Num));
            cells.push(Cell::Text(channels));
            rows.push(cells);
        }
    }
    if without.len() == steps.len() {
        return Ok(Err(
            "the result has no `summary.depletion` table (set `summary.depletion` to true in the spec)"
                .into(),
        ));
    }
    let mut header = headers(&[
        "step",
        "time_s",
        "nuclide",
        "model",
        "initial_atoms_per_g",
        "atoms_start_per_g",
        "atoms_end_per_g",
        "depleted_atoms_per_g",
        "depleted_fraction",
        "cumulative_depleted_atoms_per_g",
        "cumulative_depleted_fraction",
        "removal_rate_per_s",
        "removal_rate_relative_standard_uncertainty",
        "channels",
    ]);
    let mut notes = Vec::new();
    if !uncertainty {
        // the column is empty throughout: leave it out
        let position = header
            .iter()
            .position(|name| name == "removal_rate_relative_standard_uncertainty")
            .expect("header has the column");
        header.remove(position);
        for row in &mut rows {
            row.remove(position);
        }
    }
    if !without.is_empty() {
        notes.push(format!(
            "steps without a depletion table: {}",
            without.join(", ")
        ));
    }
    let absent: Vec<&str> = nuclides
        .iter()
        .filter(|name| !listed.contains(name.as_str()))
        .map(String::as_str)
        .collect();
    if !absent.is_empty() {
        notes.push(format!(
            "not in the depletion table (it follows the initial-material nuclides only): {}",
            absent.join(", ")
        ));
    }
    Ok(Ok(ReportTable {
        kind: TableKind::Depletion,
        headers: header,
        rows,
        notes,
    }))
}

pub(super) fn check_nuclides(steps: &[StepView], nuclides: &[String]) -> Result<(), String> {
    for nuclide in nuclides {
        let present = steps.iter().any(|step| {
            names_of_inventory(step).contains(&nuclide.as_str())
                || step
                    .value
                    .get("activity_Bq_per_g")
                    .is_some_and(|map| map.get(nuclide.as_str()).is_some())
        });
        if !present {
            return Err(format!(
                "nuclide '{nuclide}' is in no selected step's inventory or activity; \
                 names are written as in the result, for example Co60 or Ta182m1"
            ));
        }
    }
    Ok(())
}
