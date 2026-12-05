//! Per-step tables: totals and the nuclide timeseries.

use super::*;

// ---- per-step tables: totals, timeseries ----

struct Column {
    header: String,
    cells: Vec<Cell>,
}

fn pointer_column(steps: &[StepView], header: &str, pointer: &str, int: bool) -> Option<Column> {
    let cells: Option<Vec<Cell>> = steps
        .iter()
        .map(|step| {
            let value = step.value.pointer(pointer)?;
            if int {
                value.as_u64().map(Cell::Int)
            } else {
                value.as_f64().map(Cell::Num)
            }
        })
        .collect();
    cells.map(|cells| Column {
        header: header.to_string(),
        cells,
    })
}

/// Total activity, the sum over the result's activity map in its (sorted) key order.
fn activity_total_column(steps: &[StepView]) -> Option<Column> {
    let cells: Option<Vec<Cell>> = steps
        .iter()
        .map(|step| {
            let map = step.value.get("activity_Bq_per_g")?.as_object()?;
            let values: Option<Vec<f64>> = map.values().map(Value::as_f64).collect();
            Some(Cell::Num(values?.iter().sum()))
        })
        .collect();
    cells.map(|cells| Column {
        header: "activity_Bq_per_g".into(),
        cells,
    })
}

const BASE_HEAT: [(&str, &str); 4] = [
    ("heat_total_W_per_g", "/heat_W_per_g/total"),
    ("heat_alpha_W_per_g", "/heat_W_per_g/alpha"),
    ("heat_beta_W_per_g", "/heat_W_per_g/beta"),
    ("heat_gamma_W_per_g", "/heat_W_per_g/gamma"),
];

/// Summary-derived total columns: (header, pointer, integer).
const SUMMARY_TOTALS: [(&str, &str, bool); 18] = [
    ("activity_Ci_per_g", "/summary/totals/activity_Ci", false),
    ("alpha_activity_Bq_per_g", "/summary/totals/alpha_Bq", false),
    ("beta_activity_Bq_per_g", "/summary/totals/beta_Bq", false),
    ("gamma_activity_Bq_per_g", "/summary/totals/gamma_Bq", false),
    (
        "activity_excl_H3_Bq_per_g",
        "/summary/totals/activity_excl_H3_Bq",
        false,
    ),
    (
        "heat_excl_H3_W_per_g",
        "/summary/totals/heat_excl_H3_W",
        false,
    ),
    ("mass_g_per_g", "/summary/totals/mass_g", false),
    ("n_nuclides", "/summary/totals/n_nuclides", true),
    (
        "mode_beta_minus_Bq_per_g",
        "/summary/totals/activity_by_mode/beta_minus_Bq",
        false,
    ),
    (
        "mode_ec_beta_plus_Bq_per_g",
        "/summary/totals/activity_by_mode/ec_beta_plus_Bq",
        false,
    ),
    (
        "mode_isomeric_transition_Bq_per_g",
        "/summary/totals/activity_by_mode/isomeric_transition_Bq",
        false,
    ),
    (
        "mode_alpha_Bq_per_g",
        "/summary/totals/activity_by_mode/alpha_Bq",
        false,
    ),
    (
        "mode_neutron_Bq_per_g",
        "/summary/totals/activity_by_mode/neutron_Bq",
        false,
    ),
    (
        "mode_spontaneous_fission_Bq_per_g",
        "/summary/totals/activity_by_mode/spontaneous_fission_Bq",
        false,
    ),
    (
        "mode_proton_Bq_per_g",
        "/summary/totals/activity_by_mode/proton_Bq",
        false,
    ),
    (
        "mode_other_Bq_per_g",
        "/summary/totals/activity_by_mode/other_Bq",
        false,
    ),
    (
        "material_mass_g",
        "/summary/totals/absolute/multiplier",
        false,
    ),
    ("activity_Bq", "/summary/totals/absolute/activity_Bq", false),
];

/// Absolute and per-cm3 columns that follow `SUMMARY_TOTALS`.
const SUMMARY_SCALED: [(&str, &str); 4] = [
    ("heat_W", "/summary/totals/absolute/heat_W"),
    ("density_g_cm3", "/summary/totals/per_cm3/multiplier"),
    ("activity_Bq_per_cm3", "/summary/totals/per_cm3/activity_Bq"),
    ("heat_W_per_cm3", "/summary/totals/per_cm3/heat_W"),
];

fn per_step_table(
    kind: TableKind,
    steps: &[StepView],
    columns: Vec<Column>,
    notes: Vec<String>,
) -> ReportTable {
    let mut header = headers(&["step", "time_s"]);
    header.extend(columns.iter().map(|column| column.header.clone()));
    let rows = steps
        .iter()
        .enumerate()
        .map(|(index, step)| {
            let mut cells = head(step);
            cells.extend(columns.iter().map(|column| column.cells[index].clone()));
            cells
        })
        .collect();
    ReportTable {
        kind,
        headers: header,
        rows,
        notes,
    }
}

/// Activity total and the four heat totals, the base fields of every result.
fn base_total_columns(
    steps: &[StepView],
    columns: &mut Vec<Column>,
    omitted: &mut Vec<&'static str>,
) {
    match activity_total_column(steps) {
        Some(column) => columns.push(column),
        None => omitted.push("activity_Bq_per_g"),
    }
    for (header, pointer) in BASE_HEAT {
        match pointer_column(steps, header, pointer, false) {
            Some(column) => columns.push(column),
            None => omitted.push(header),
        }
    }
}

pub(super) fn totals(steps: &[StepView]) -> Built {
    let mut columns = Vec::new();
    let mut omitted: Vec<&'static str> = Vec::new();
    base_total_columns(steps, &mut columns, &mut omitted);
    let scaled = SUMMARY_SCALED.map(|(header, pointer)| (header, pointer, false));
    for (header, pointer, int) in SUMMARY_TOTALS.into_iter().chain(scaled) {
        match pointer_column(steps, header, pointer, int) {
            Some(column) => columns.push(column),
            None => omitted.push(header),
        }
    }
    // Per-cm3 columns exist only when the material has a density; do not call that a missing
    // summary.
    let summary_present = steps
        .iter()
        .all(|step| step.value.pointer("/summary/totals").is_some());
    if summary_present {
        omitted.retain(|header| {
            !matches!(
                *header,
                "density_g_cm3" | "activity_Bq_per_cm3" | "heat_W_per_cm3"
            )
        });
    }
    let hint = if summary_present {
        "the result's `summary` lacks these fields"
    } else {
        SUMMARY_HINT
    };
    let notes = omitted_note(&omitted, hint).into_iter().collect();
    Ok(per_step_table(TableKind::Totals, steps, columns, notes))
}

pub(super) fn timeseries(steps: &[StepView], nuclides: &[String]) -> Built {
    let mut columns = Vec::new();
    let mut omitted: Vec<&'static str> = Vec::new();
    base_total_columns(steps, &mut columns, &mut omitted);
    // Dose-rate columns appear when any step has the value; a step without it stays empty.
    for (header, pointer) in [
        (
            "contact_gamma_air_dose_proxy_Gy_h",
            "/photon_source/contact_gamma_air_dose_proxy_Gy_h",
        ),
        (
            "point_source_gamma_air_dose_Sv_h",
            "/photon_source/point_source_dose/gamma_air_dose_Sv_h",
        ),
    ] {
        let cells: Vec<Cell> = steps
            .iter()
            .map(|step| ptr_num(step.value, pointer).map_or(Cell::Empty, Cell::Num))
            .collect();
        if cells.iter().any(|cell| *cell != Cell::Empty) {
            columns.push(Column {
                header: header.to_string(),
                cells,
            });
        }
    }
    let mut responses: Vec<(String, String)> = Vec::new();
    for step in steps {
        for response in step
            .value
            .pointer("/radiological/responses")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let (Some(id), Some(unit)) = (
                response.get("id").and_then(Value::as_str),
                response.get("unit").and_then(Value::as_str),
            ) {
                if !responses.iter().any(|(known, _)| known == id) {
                    responses.push((id.to_string(), unit.to_string()));
                }
            }
        }
    }
    for (id, unit) in responses {
        let cells = steps
            .iter()
            .map(|step| {
                step.value
                    .pointer("/radiological/responses")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .find(|response| {
                        response.get("id").and_then(Value::as_str) == Some(id.as_str())
                    })
                    .and_then(|response| response.get("value").and_then(Value::as_f64))
                    .map_or(Cell::Empty, Cell::Num)
            })
            .collect();
        columns.push(Column {
            header: format!("radiological.{id}[{unit}]"),
            cells,
        });
    }
    for nuclide in nuclides {
        let atoms = steps.iter().map(|step| {
            let entries = step.value.get("inventory").and_then(Value::as_array);
            let found = entries
                .into_iter()
                .flatten()
                .find(|entry| {
                    entry.get("nuclide").and_then(Value::as_str) == Some(nuclide.as_str())
                })
                .and_then(|entry| entry.get("atoms_per_g").and_then(Value::as_f64));
            Cell::Num(found.unwrap_or(0.0))
        });
        let activity = steps.iter().map(|step| {
            let found = step
                .value
                .get("activity_Bq_per_g")
                .and_then(|map| map.get(nuclide.as_str()))
                .and_then(Value::as_f64);
            Cell::Num(found.unwrap_or(0.0))
        });
        columns.push(Column {
            header: format!("{nuclide}_atoms_per_g"),
            cells: atoms.collect(),
        });
        columns.push(Column {
            header: format!("{nuclide}_activity_Bq_per_g"),
            cells: activity.collect(),
        });
    }
    let notes = omitted_note(&omitted, "the spec's `outputs` may have dropped them")
        .into_iter()
        .collect();
    Ok(per_step_table(TableKind::Timeseries, steps, columns, notes))
}
