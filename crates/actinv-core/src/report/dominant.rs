//! The dominant-nuclide and per-element tables.

use super::*;

// ---- dominant and elements ----

const DOMINANT_LISTS: [(&str, &str); 5] = [
    ("activity", "Bq_per_g"),
    ("heat", "W_per_g"),
    ("alpha_heat", "W_per_g"),
    ("beta_heat", "W_per_g"),
    ("gamma_heat", "W_per_g"),
];

pub(super) fn dominant(steps: &[StepView]) -> Result<Built, String> {
    let mut rows = Vec::new();
    let mut without = Vec::new();
    for step in steps {
        let Some(block) = step.value.pointer("/summary/dominant") else {
            without.push(step.step.to_string());
            continue;
        };
        for (quantity, unit) in DOMINANT_LISTS {
            let context = format!("step {} summary.dominant.{quantity}", step.step);
            let list = block
                .get(quantity)
                .ok_or_else(|| format!("{context} is missing"))?;
            let total = num(list, "total", &context)?;
            let count = |key: &str| {
                list.get(key)
                    .and_then(Value::as_u64)
                    .ok_or_else(|| format!("{context} lacks '{key}'"))
            };
            let (n90, n99) = (count("n_for_90_percent")?, count("n_for_99_percent")?);
            let top = list
                .get("top")
                .and_then(Value::as_array)
                .ok_or_else(|| format!("{context} lacks 'top'"))?;
            for (rank, entry) in top.iter().enumerate() {
                let mut cells = head(step);
                cells.push(Cell::Text(quantity.to_string()));
                cells.push(Cell::Int(rank as u64 + 1));
                cells.push(Cell::Text(text(entry, "nuclide", &context)?.to_string()));
                cells.push(Cell::Num(num(entry, "value", &context)?));
                cells.push(Cell::Text(unit.to_string()));
                cells.push(Cell::Num(num(entry, "percent", &context)?));
                cells.push(Cell::Num(num(entry, "cumulative_percent", &context)?));
                cells.push(Cell::Num(total));
                cells.push(Cell::Int(n90));
                cells.push(Cell::Int(n99));
                rows.push(cells);
            }
        }
    }
    if without.len() == steps.len() {
        return Ok(Err(
            "the result has no `summary.dominant` lists (add a `summary` section to the spec)"
                .into(),
        ));
    }
    let mut notes = Vec::new();
    if !without.is_empty() {
        notes.push(format!("steps without a summary: {}", without.join(", ")));
    }
    Ok(Ok(ReportTable {
        kind: TableKind::Dominant,
        headers: headers(&[
            "step",
            "time_s",
            "quantity",
            "rank",
            "nuclide",
            "value",
            "unit",
            "percent",
            "cumulative_percent",
            "list_total",
            "n_for_90_percent",
            "n_for_99_percent",
        ]),
        rows,
        notes,
    }))
}

pub(super) fn elements(steps: &[StepView]) -> Result<Built, String> {
    let mut rows = Vec::new();
    let mut without = Vec::new();
    for step in steps {
        let Some(entries) = step
            .value
            .pointer("/summary/elements")
            .and_then(Value::as_array)
        else {
            without.push(step.step.to_string());
            continue;
        };
        let context = format!("step {} summary.elements entry", step.step);
        for entry in entries {
            let z = entry
                .get("Z")
                .and_then(Value::as_u64)
                .ok_or_else(|| format!("{context} lacks 'Z'"))?;
            let mut cells = head(step);
            cells.push(Cell::Int(z));
            cells.push(Cell::Text(text(entry, "symbol", &context)?.to_string()));
            for key in [
                "atoms",
                "grams",
                "activity_Bq",
                "alpha_W",
                "beta_W",
                "gamma_W",
            ] {
                cells.push(Cell::Num(num(entry, key, &context)?));
            }
            rows.push(cells);
        }
    }
    if without.len() == steps.len() {
        return Ok(Err(
            "the result has no `summary.elements` table (add a `summary` section to the spec)"
                .into(),
        ));
    }
    let mut notes = Vec::new();
    if !without.is_empty() {
        notes.push(format!(
            "steps without an element table: {}",
            without.join(", ")
        ));
    }
    Ok(Ok(ReportTable {
        kind: TableKind::Elements,
        headers: headers(&[
            "step",
            "time_s",
            "Z",
            "element",
            "atoms_per_g",
            "mass_g_per_g",
            "activity_Bq_per_g",
            "alpha_W_per_g",
            "beta_W_per_g",
            "gamma_W_per_g",
        ]),
        rows,
        notes,
    }))
}
