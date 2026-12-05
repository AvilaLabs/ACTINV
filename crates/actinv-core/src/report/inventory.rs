//! TAB1 to TAB4: the atoms, activity and per-nuclide inventory tables.

use super::*;
use std::collections::BTreeSet;

// ---- TAB1 and TAB2 ----

struct AtomsRow {
    name: String,
    atoms: f64,
    grams: Option<f64>,
}

pub(super) fn tab1(steps: &[StepView], nuclides: &[String]) -> Result<Built, String> {
    let summary = has_summary_nuclides(steps);
    let multipliers = mass_multipliers(steps);
    let mut trimmed = 0usize;
    let mut table_rows = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        let mut rows: Vec<AtomsRow> = Vec::new();
        if summary {
            let context = format!("step {} summary.nuclides entry", step.step);
            for entry in step
                .value
                .pointer("/summary/nuclides")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                rows.push(AtomsRow {
                    name: text(entry, "nuclide", &context)?.to_string(),
                    atoms: num(entry, "atoms", &context)?,
                    grams: Some(num(entry, "grams", &context)?),
                });
            }
            let listed: BTreeSet<&str> = rows.iter().map(|row| row.name.as_str()).collect();
            trimmed += names_of_inventory(step)
                .into_iter()
                .filter(|name| !listed.contains(name))
                .count();
        } else {
            let Some(entries) = step.value.get("inventory").and_then(Value::as_array) else {
                return Ok(Err(format!("step {} has no `inventory`", step.step)));
            };
            let context = format!("step {} inventory entry", step.step);
            for entry in entries {
                rows.push(AtomsRow {
                    name: text(entry, "nuclide", &context)?.to_string(),
                    atoms: num(entry, "atoms_per_g", &context)?,
                    grams: None,
                });
            }
        }
        if !nuclides.is_empty() {
            rows.retain(|row| nuclides.contains(&row.name));
        }
        by_atoms_then_name(&mut rows, |row| (row.atoms, row.name.as_str()));
        for row in rows {
            let mut cells = head(step);
            cells.push(Cell::Text(row.name));
            cells.push(Cell::Num(row.atoms));
            if let Some(grams) = row.grams {
                cells.push(Cell::Num(grams));
            }
            if let Some(multipliers) = &multipliers {
                cells.push(Cell::Num(row.atoms * multipliers[index]));
                if let Some(grams) = row.grams {
                    cells.push(Cell::Num(grams * multipliers[index]));
                }
            }
            table_rows.push(cells);
        }
    }
    let mut header = headers(&["step", "time_s", "nuclide", "atoms_per_g"]);
    let mut omitted = Vec::new();
    if summary {
        header.push("mass_g_per_g".into());
    } else {
        omitted.push("mass_g_per_g");
    }
    if multipliers.is_some() {
        header.push("atoms".into());
    } else {
        omitted.push("atoms");
    }
    if multipliers.is_some() && summary {
        header.push("mass_g".into());
    } else {
        omitted.push("mass_g");
    }
    let mut notes: Vec<String> = omitted_note(&omitted, SUMMARY_HINT).into_iter().collect();
    if trimmed > 0 {
        notes.push(format!(
            "{trimmed} inventory entries are not in summary.nuclides (min_atoms or \
             include_stable); the table lists the summary rows"
        ));
    }
    if summary {
        notes.extend(trimmed_requested_note(&trimmed_requested(steps, nuclides)));
    }
    Ok(Ok(ReportTable {
        kind: TableKind::Tab1,
        headers: header,
        rows: table_rows,
        notes,
    }))
}

struct ActivityRow {
    name: String,
    activity: f64,
    /// alpha, beta, gamma W per gram.
    heat: Option<[f64; 3]>,
    half_life_s: Option<f64>,
}

pub(super) fn tab2(steps: &[StepView], nuclides: &[String]) -> Result<Built, String> {
    let summary = has_summary_nuclides(steps);
    let multipliers = mass_multipliers(steps);
    let mut trimmed = 0usize;
    let mut table_rows = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        let mut rows: Vec<ActivityRow> = Vec::new();
        if summary {
            let listed = summary_names(step);
            trimmed += step
                .value
                .get("activity_Bq_per_g")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .filter(|(name, value)| {
                    value.as_f64().is_some_and(|activity| activity > 0.0)
                        && !listed.contains(name.as_str())
                })
                .count();
            let context = format!("step {} summary.nuclides entry", step.step);
            for entry in step
                .value
                .pointer("/summary/nuclides")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let activity = num(entry, "activity_Bq", &context)?;
                if activity > 0.0 {
                    rows.push(ActivityRow {
                        name: text(entry, "nuclide", &context)?.to_string(),
                        activity,
                        heat: Some([
                            num(entry, "alpha_W", &context)?,
                            num(entry, "beta_W", &context)?,
                            num(entry, "gamma_W", &context)?,
                        ]),
                        half_life_s: entry.get("half_life_s").and_then(Value::as_f64),
                    });
                }
            }
        } else {
            let Some(map) = step
                .value
                .get("activity_Bq_per_g")
                .and_then(Value::as_object)
            else {
                return Ok(Err(format!(
                    "step {} has no `activity_Bq_per_g`",
                    step.step
                )));
            };
            for (name, value) in map {
                let activity = value.as_f64().ok_or_else(|| {
                    format!("step {} activity for '{name}' is not a number", step.step)
                })?;
                if activity > 0.0 {
                    rows.push(ActivityRow {
                        name: name.clone(),
                        activity,
                        heat: None,
                        half_life_s: None,
                    });
                }
            }
        }
        if !nuclides.is_empty() {
            rows.retain(|row| nuclides.contains(&row.name));
        }
        by_atoms_then_name(&mut rows, |row| (row.activity, row.name.as_str()));
        for row in rows {
            let mut cells = head(step);
            cells.push(Cell::Text(row.name));
            cells.push(Cell::Num(row.activity));
            if let Some([alpha, beta, gamma]) = row.heat {
                cells.push(Cell::Num(alpha + beta + gamma));
                cells.push(Cell::Num(alpha));
                cells.push(Cell::Num(beta));
                cells.push(Cell::Num(gamma));
                cells.push(row.half_life_s.map_or(Cell::Empty, Cell::Num));
            }
            if let Some(multipliers) = &multipliers {
                cells.push(Cell::Num(row.activity * multipliers[index]));
                if let Some([alpha, beta, gamma]) = row.heat {
                    cells.push(Cell::Num((alpha + beta + gamma) * multipliers[index]));
                }
            }
            table_rows.push(cells);
        }
    }
    let mut header = headers(&["step", "time_s", "nuclide", "activity_Bq_per_g"]);
    let mut omitted = Vec::new();
    if summary {
        for name in [
            "heat_W_per_g",
            "alpha_W_per_g",
            "beta_W_per_g",
            "gamma_W_per_g",
            "half_life_s",
        ] {
            header.push(name.into());
        }
    } else {
        omitted.extend([
            "heat_W_per_g",
            "alpha_W_per_g",
            "beta_W_per_g",
            "gamma_W_per_g",
            "half_life_s",
        ]);
    }
    if multipliers.is_some() {
        header.push("activity_Bq".into());
    } else {
        omitted.push("activity_Bq");
    }
    if multipliers.is_some() && summary {
        header.push("heat_W".into());
    } else {
        omitted.push("heat_W");
    }
    let mut notes: Vec<String> = omitted_note(&omitted, SUMMARY_HINT).into_iter().collect();
    if trimmed > 0 {
        notes.push(format!(
            "{trimmed} nuclides with activity are not in summary.nuclides (min_atoms or \
             include_stable); the table lists the summary rows"
        ));
    }
    if summary {
        notes.extend(trimmed_requested_note(&trimmed_requested(steps, nuclides)));
    }
    Ok(Ok(ReportTable {
        kind: TableKind::Tab2,
        headers: header,
        rows: table_rows,
        notes,
    }))
}

// ---- TAB3 and TAB4 ----

pub(super) fn tab3(steps: &[StepView]) -> Result<Built, String> {
    let mut rows = Vec::new();
    let mut other_units = BTreeSet::new();
    let mut any = false;
    for step in steps {
        let Some(responses) = step
            .value
            .pointer("/radiological/responses")
            .and_then(Value::as_array)
        else {
            continue;
        };
        any = true;
        let context = format!("step {} radiological response", step.step);
        for response in responses {
            let unit = text(response, "unit", &context)?;
            if !unit.starts_with("Sv") {
                other_units.insert(unit.to_string());
                continue;
            }
            let missing: Vec<&str> = response
                .get("missing_active_nuclides")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let mut cells = head(step);
            cells.push(Cell::Text(text(response, "id", &context)?.to_string()));
            cells.push(Cell::Num(num(response, "value", &context)?));
            cells.push(Cell::Text(unit.to_string()));
            for key in [
                "covered_activity_Bq_per_g",
                "missing_activity_Bq_per_g",
                "activity_coverage_fraction",
            ] {
                cells.push(Cell::Num(num(response, key, &context)?));
            }
            let count = response
                .get("contributing_nuclide_count")
                .and_then(Value::as_u64)
                .ok_or_else(|| format!("{context} lacks 'contributing_nuclide_count'"))?;
            cells.push(Cell::Int(count));
            cells.push(Cell::Text(missing.join(";")));
            rows.push(cells);
        }
    }
    if !any {
        return Ok(Err(
            "the result has no `radiological` responses (declare `radiological` in the spec)"
                .into(),
        ));
    }
    if rows.is_empty() {
        let units: Vec<String> = other_units.into_iter().collect();
        return Ok(Err(format!(
            "the result has radiological responses but none is an ingestion or inhalation dose \
             (units: {})",
            units.join(", ")
        )));
    }
    Ok(Ok(ReportTable {
        kind: TableKind::Tab3,
        headers: headers(&[
            "step",
            "time_s",
            "response",
            "value",
            "unit",
            "covered_activity_Bq_per_g",
            "missing_activity_Bq_per_g",
            "activity_coverage_fraction",
            "contributing_nuclides",
            "missing_active_nuclides",
        ]),
        rows,
        notes: vec![
            "each value is the sum over nuclides; a per-nuclide dose needs the coefficient table, \
             which the result does not carry"
                .into(),
        ],
    }))
}

pub(super) fn tab4(steps: &[StepView]) -> Result<Built, String> {
    let mut rows = Vec::new();
    let mut without = Vec::new();
    for step in steps {
        let Some(groups) = step
            .value
            .pointer("/photon_source/groups")
            .and_then(Value::as_array)
        else {
            without.push(step.step.to_string());
            continue;
        };
        let context = format!("step {} photon group", step.step);
        for (index, group) in groups.iter().enumerate() {
            let mut cells = head(step);
            cells.push(Cell::Int(index as u64 + 1));
            for key in [
                "low_eV",
                "high_eV",
                "centroid_eV",
                "photons_s_g",
                "power_W_g",
                "photons_s",
                "power_W",
            ] {
                cells.push(Cell::Num(num(group, key, &context)?));
            }
            rows.push(cells);
        }
    }
    if without.len() == steps.len() {
        return Ok(Err(
            "the result has no `photon_source` groups (the spec must request photon output)".into(),
        ));
    }
    let mut notes = Vec::new();
    if !without.is_empty() {
        notes.push(format!(
            "steps without a photon source: {}",
            without.join(", ")
        ));
    }
    Ok(Ok(ReportTable {
        kind: TableKind::Tab4,
        headers: headers(&[
            "step",
            "time_s",
            "group",
            "low_eV",
            "high_eV",
            "centroid_eV",
            "photons_s_g",
            "power_W_g",
            "photons_s",
            "power_W",
        ]),
        rows,
        notes,
    }))
}
