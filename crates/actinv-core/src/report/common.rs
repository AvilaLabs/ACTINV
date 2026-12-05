//! JSON access, step selection and the helpers every table builder shares.

use super::*;
use std::collections::BTreeSet;

// ---- JSON access ----

pub(super) fn ptr_num(value: &Value, pointer: &str) -> Option<f64> {
    value.pointer(pointer).and_then(Value::as_f64)
}

pub(super) fn num(value: &Value, key: &str, context: &str) -> Result<f64, String> {
    value
        .get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| format!("{context} lacks a numeric '{key}'"))
}

pub(super) fn text<'a>(value: &'a Value, key: &str, context: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{context} lacks a string '{key}'"))
}

pub(super) fn select_steps(
    result: &Value,
    select: StepSelect,
) -> Result<Vec<StepView<'_>>, String> {
    let steps = result
        .get("steps")
        .and_then(Value::as_array)
        .ok_or("the file has no `steps` array; it is not an `actinv run` result")?;
    if steps.is_empty() {
        return Err("the result has no steps".into());
    }
    let mut views = Vec::with_capacity(steps.len());
    for (index, value) in steps.iter().enumerate() {
        let step = value
            .get("step")
            .and_then(Value::as_u64)
            .unwrap_or(index as u64 + 1);
        let time_s = value
            .get("t_s")
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("step {step} lacks a numeric 't_s'"))?;
        views.push(StepView {
            step,
            time_s,
            value,
        });
    }
    match select {
        StepSelect::All => Ok(views),
        StepSelect::One(wanted) => {
            views.retain(|view| view.step == wanted);
            if views.is_empty() {
                Err(format!(
                    "step {wanted} is not in the result (steps 1 to {})",
                    steps.len()
                ))
            } else {
                Ok(views)
            }
        }
    }
}

pub(super) fn names_of_inventory<'a>(step: &StepView<'a>) -> Vec<&'a str> {
    step.value
        .get("inventory")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.get("nuclide").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default()
}

/// Every selected step carries the summary's per-nuclide table.
pub(super) fn has_summary_nuclides(steps: &[StepView]) -> bool {
    steps.iter().all(|step| {
        step.value
            .pointer("/summary/nuclides")
            .is_some_and(Value::is_array)
    })
}

/// `material.mass_g` per step, when every selected step carries the summary's absolute scale.
pub(super) fn mass_multipliers(steps: &[StepView]) -> Option<Vec<f64>> {
    steps
        .iter()
        .map(|step| ptr_num(step.value, "/summary/totals/absolute/multiplier"))
        .collect()
}

pub(super) fn omitted_note(columns: &[&str], hint: &str) -> Option<String> {
    (!columns.is_empty()).then(|| {
        format!(
            "columns omitted because the result does not carry them ({hint}): {}",
            columns.join(", ")
        )
    })
}

/// Names in the step's `summary.nuclides`.
pub(super) fn summary_names<'a>(step: &StepView<'a>) -> BTreeSet<&'a str> {
    step.value
        .pointer("/summary/nuclides")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.get("nuclide").and_then(Value::as_str))
        .collect()
}

/// Requested nuclides the result carries (inventory or activity) but `summary.nuclides` lacks:
/// the summary trimmed them (`min_atoms` or `include_stable`), so the summary tables have no row.
pub(super) fn trimmed_requested(steps: &[StepView], nuclides: &[String]) -> Vec<String> {
    let mut names = BTreeSet::new();
    for step in steps {
        let listed = summary_names(step);
        for nuclide in nuclides {
            let carried = names_of_inventory(step).contains(&nuclide.as_str())
                || step
                    .value
                    .get("activity_Bq_per_g")
                    .is_some_and(|map| map.get(nuclide.as_str()).is_some());
            if carried && !listed.contains(nuclide.as_str()) {
                names.insert(nuclide.clone());
            }
        }
    }
    names.into_iter().collect()
}

pub(super) fn trimmed_requested_note(names: &[String]) -> Option<String> {
    (!names.is_empty()).then(|| {
        format!(
            "requested nuclides in the result's inventory but not in summary.nuclides \
             (min_atoms or include_stable trimmed them), so they have no rows: {}",
            names.join(", ")
        )
    })
}

pub(super) fn by_atoms_then_name<T>(rows: &mut [T], key: impl Fn(&T) -> (f64, &str)) {
    rows.sort_by(|a, b| {
        let (atoms_a, name_a) = key(a);
        let (atoms_b, name_b) = key(b);
        atoms_b.total_cmp(&atoms_a).then_with(|| name_a.cmp(name_b))
    });
}

pub(super) fn head(step: &StepView) -> Vec<Cell> {
    vec![Cell::Int(step.step), Cell::Num(step.time_s)]
}

pub(super) fn headers(first: &[&str]) -> Vec<String> {
    first.iter().map(|name| name.to_string()).collect()
}

pub(super) const SUMMARY_HINT: &str = "add a `summary` section to the spec";
