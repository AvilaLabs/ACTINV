//! The regulatory table.

use super::*;
use std::collections::BTreeSet;

// ---- regulatory ----

fn strings<'a>(value: &'a Value, key: &str) -> Vec<&'a str> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

/// The radiological responses that are not an ingestion or inhalation dose (those are TAB3):
/// clearance and waste indices, the A2 transport index and absolute activity limits, one row
/// per step and response.
pub(super) fn regulatory(steps: &[StepView]) -> Result<Built, String> {
    let mut rows = Vec::new();
    let mut dose_ids = BTreeSet::new();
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
            let id = text(response, "id", &context)?;
            let unit = text(response, "unit", &context)?;
            if unit.starts_with("Sv") {
                dose_ids.insert(id.to_string());
                continue;
            }
            let mut covered_by_parent = Vec::new();
            for entry in response
                .get("covered_by_parent")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                covered_by_parent.push(format!(
                    "{}<-{}",
                    text(entry, "nuclide", &context)?,
                    text(entry, "parent", &context)?
                ));
            }
            let mut cells = head(step);
            cells.push(Cell::Text(id.to_string()));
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
            cells.push(Cell::Text(
                strings(response, "missing_active_nuclides").join(";"),
            ));
            cells.push(Cell::Text(
                strings(response, "unlimited_active_nuclides").join(";"),
            ));
            cells.push(Cell::Text(covered_by_parent.join(";")));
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
        return Ok(Err(
            "the result has radiological responses but all are dose responses (see tab3)".into(),
        ));
    }
    let mut notes = vec![
        "each value is the sum over nuclides; a nuclide listed as unlimited or covered by its \
         parent is covered but adds nothing of its own"
            .to_string(),
    ];
    if !dose_ids.is_empty() {
        let ids: Vec<String> = dose_ids.into_iter().collect();
        notes.push(format!(
            "ingestion and inhalation dose responses are in tab3: {}",
            ids.join(", ")
        ));
    }
    Ok(Ok(ReportTable {
        kind: TableKind::Regulatory,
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
            "unlimited_active_nuclides",
            "covered_by_parent",
        ]),
        rows,
        notes,
    }))
}
