//! Tests for the result tables.

use super::render::delimited_cell;
use super::*;
use serde_json::json;

fn dominant_list(total: f64, top: Vec<Value>, n90: u64, n99: u64) -> Value {
    json!({
        "total": total,
        "top": top,
        "n_for_90_percent": n90,
        "n_for_99_percent": n99,
    })
}

fn ranked(nuclide: &str, value: f64, percent: f64, cumulative: f64) -> Value {
    json!({
        "nuclide": nuclide,
        "value": value,
        "percent": percent,
        "cumulative_percent": cumulative,
    })
}

/// A summary block whose Co60 and Mn54 quantities scale by `k` (a power of two, so exact).
fn summary_json(k: f64) -> Value {
    json!({
        "nuclides": [
            {"nuclide": "Fe56", "atoms": 1.0e22, "grams": 0.5, "activity_Bq": 0.0,
             "alpha_W": 0.0, "beta_W": 0.0, "gamma_W": 0.0, "half_life_s": null,
             "stable": true},
            {"nuclide": "Co60", "atoms": 2.0e15 * k, "grams": 2.5e-7 * k,
             "activity_Bq": 8.0e4 * k, "alpha_W": 0.0, "beta_W": 0.25 * k,
             "gamma_W": 0.5 * k, "half_life_s": 1.66e8, "stable": false},
            {"nuclide": "Mn54", "atoms": 5.0e14 * k, "grams": 5.0e-8 * k,
             "activity_Bq": 2.0e4 * k, "alpha_W": 0.0, "beta_W": 0.0,
             "gamma_W": 0.0, "half_life_s": 2.7e7, "stable": false},
        ],
        "totals": {
            "activity_Bq": 1.0e5 * k,
            "activity_Ci": 2.5e-6 * k,
            "alpha_W": 0.0,
            "beta_W": 0.25 * k,
            "gamma_W": 0.5 * k,
            "heat_W": 0.75 * k,
            "activity_by_mode": {
                "beta_minus_Bq": 1.0e5 * k,
                "ec_beta_plus_Bq": 0.0,
                "isomeric_transition_Bq": 0.0,
                "alpha_Bq": 0.0,
                "neutron_Bq": 0.0,
                "spontaneous_fission_Bq": 0.0,
                "proton_Bq": 0.0,
                "other_Bq": 0.0,
            },
            "alpha_Bq": 0.0,
            "beta_Bq": 1.0e5 * k,
            "gamma_Bq": 8.0e4 * k,
            "activity_excl_H3_Bq": 1.0e5 * k,
            "heat_excl_H3_W": 0.75 * k,
            "mass_g": 1.0,
            "leakage_atoms": 0.0,
            "n_nuclides": 3,
            "absolute": {"multiplier": 2.0, "activity_Bq": 2.0e5 * k, "heat_W": 1.5 * k},
            "per_cm3": {"multiplier": 4.0, "activity_Bq": 4.0e5 * k, "heat_W": 3.0 * k},
        },
        "elements": [
            {"Z": 25, "symbol": "Mn", "atoms": 5.0e14 * k, "grams": 5.0e-8 * k,
             "activity_Bq": 2.0e4 * k, "alpha_W": 0.0, "beta_W": 0.0, "gamma_W": 0.0},
            {"Z": 26, "symbol": "Fe", "atoms": 1.0e22, "grams": 0.5,
             "activity_Bq": 0.0, "alpha_W": 0.0, "beta_W": 0.0, "gamma_W": 0.0},
            {"Z": 27, "symbol": "Co", "atoms": 2.0e15 * k, "grams": 2.5e-7 * k,
             "activity_Bq": 8.0e4 * k, "alpha_W": 0.0, "beta_W": 0.25 * k,
             "gamma_W": 0.5 * k},
        ],
        "dominant": {
            "activity": dominant_list(
                1.0e5 * k,
                vec![
                    ranked("Co60", 8.0e4 * k, 80.0, 80.0),
                    ranked("Mn54", 2.0e4 * k, 20.0, 100.0),
                ],
                2,
                2,
            ),
            "heat": dominant_list(
                0.75 * k,
                vec![ranked("Co60", 0.75 * k, 100.0, 100.0)],
                1,
                1,
            ),
            "alpha_heat": dominant_list(0.0, vec![], 0, 0),
            "beta_heat": dominant_list(
                0.25 * k,
                vec![ranked("Co60", 0.25 * k, 100.0, 100.0)],
                1,
                1,
            ),
            "gamma_heat": dominant_list(
                0.5 * k,
                vec![ranked("Co60", 0.5 * k, 100.0, 100.0)],
                1,
                1,
            ),
        },
    })
}

fn step_json(step: u64, t_s: f64, k: f64, summary: bool) -> Value {
    let mut value = json!({
        "step": step,
        "t_s": t_s,
        "inventory": [
            {"nuclide": "Fe56", "Z": 26, "A": 56, "LISO": 0, "atoms_per_g": 1.0e22},
            {"nuclide": "Co60", "Z": 27, "A": 60, "LISO": 0, "atoms_per_g": 2.0e15 * k},
            {"nuclide": "Mn54", "Z": 25, "A": 54, "LISO": 0, "atoms_per_g": 5.0e14 * k},
        ],
        "activity_Bq_per_g": {"Co60": 8.0e4 * k, "Mn54": 2.0e4 * k},
        "heat_W_per_g": {
            "total": 0.75 * k, "alpha": 0.0, "beta": 0.25 * k, "gamma": 0.5 * k
        },
    });
    if summary {
        value["summary"] = summary_json(k);
    }
    value
}

/// Two steps at 10 s and 20 s; the second holds half the Co60 and Mn54 of the first.
fn result_json(summary: bool) -> Value {
    json!({
        "spec_title": "fixture",
        "steps": [step_json(1, 10.0, 1.0, summary), step_json(2, 20.0, 0.5, summary)],
    })
}

fn photon_json() -> Value {
    json!({
        "groups": [
            {"low_eV": 1.0e4, "high_eV": 1.0e5, "centroid_eV": 5.0e4,
             "photons_s_g": 1.0e3, "photons_s": 2.0e3, "power_W_g": 2.5e-3,
             "power_W": 5.0e-3},
            {"low_eV": 1.0e5, "high_eV": 1.0e6, "centroid_eV": 5.0e5,
             "photons_s_g": 4.0e2, "photons_s": 8.0e2, "power_W_g": 1.0e-3,
             "power_W": 2.0e-3},
        ],
        "contact_gamma_air_dose_proxy_Gy_h": 2.5e-6,
        "point_source_dose": {"gamma_air_dose_Sv_h": 4.0e-6},
    })
}

fn response_json(
    id: &str,
    value: f64,
    unit: &str,
    coverage: (f64, f64, f64),
    count: u64,
    names: &[&str],
) -> Value {
    json!({
        "id": id,
        "value": value,
        "unit": unit,
        "covered_activity_Bq_per_g": coverage.0,
        "missing_activity_Bq_per_g": coverage.1,
        "activity_coverage_fraction": coverage.2,
        "contributing_nuclide_count": count,
        "missing_active_nuclides": names,
    })
}

fn radiological_json() -> Value {
    let full = (1.0e5, 0.0, 1.0);
    json!({"responses": [
        response_json("ing", 2.5e-3, "Sv/g_material_intake", full, 2, &[]),
        response_json("clr", 4.0, "dimensionless", full, 2, &[]),
        response_json(
            "inh",
            0.125,
            "Sv/g_material_intake",
            (8.0e4, 2.0e4, 0.8),
            1,
            &["Mn54"],
        ),
    ]})
}

fn request(tables: &[TableKind], step: StepSelect, nuclides: &[&str]) -> Request {
    Request {
        tables: tables.to_vec(),
        step,
        nuclides: nuclides.iter().map(|name| name.to_string()).collect(),
    }
}

fn table(result: &Value, kind: TableKind, step: StepSelect, nuclides: &[&str]) -> Built {
    let request = request(&[kind], step, nuclides);
    build(result, &request).unwrap().remove(0).built
}

const FIRST: StepSelect = StepSelect::One(1);

fn csv(result: &Value, kind: TableKind) -> String {
    render(&table(result, kind, FIRST, &[]).unwrap(), Format::Csv)
}

#[test]
fn base_fields_alone_give_atoms_and_activity_and_name_the_missing_columns() {
    let result = result_json(false);
    let tab1 = table(&result, TableKind::Tab1, FIRST, &[]).unwrap();
    assert_eq!(
        render(&tab1, Format::Csv),
        "step,time_s,nuclide,atoms_per_g\n\
         1,1e1,Fe56,1e22\n\
         1,1e1,Co60,2e15\n\
         1,1e1,Mn54,5e14"
    );
    assert_eq!(
        tab1.notes,
        vec![
            "columns omitted because the result does not carry them (add a `summary` \
             section to the spec): mass_g_per_g, atoms, mass_g"
                .to_string()
        ]
    );
    let tab2 = table(&result, TableKind::Tab2, FIRST, &[]).unwrap();
    assert_eq!(
        render(&tab2, Format::Csv),
        "step,time_s,nuclide,activity_Bq_per_g\n\
         1,1e1,Co60,8e4\n\
         1,1e1,Mn54,2e4"
    );
    assert_eq!(
        tab2.notes,
        vec![
            "columns omitted because the result does not carry them (add a `summary` \
             section to the spec): heat_W_per_g, alpha_W_per_g, beta_W_per_g, \
             gamma_W_per_g, half_life_s, activity_Bq, heat_W"
                .to_string()
        ]
    );
}

#[test]
fn summary_tab1_in_every_format() {
    let result = result_json(true);
    let tab1 = table(&result, TableKind::Tab1, FIRST, &[]).unwrap();
    assert!(tab1.notes.is_empty());
    assert_eq!(
        render(&tab1, Format::Csv),
        "step,time_s,nuclide,atoms_per_g,mass_g_per_g,atoms,mass_g\n\
         1,1e1,Fe56,1e22,5e-1,2e22,1e0\n\
         1,1e1,Co60,2e15,2.5e-7,4e15,5e-7\n\
         1,1e1,Mn54,5e14,5e-8,1e15,1e-7"
    );
    assert_eq!(
        render(&tab1, Format::Tsv),
        "step\ttime_s\tnuclide\tatoms_per_g\tmass_g_per_g\tatoms\tmass_g\n\
         1\t1e1\tFe56\t1e22\t5e-1\t2e22\t1e0\n\
         1\t1e1\tCo60\t2e15\t2.5e-7\t4e15\t5e-7\n\
         1\t1e1\tMn54\t5e14\t5e-8\t1e15\t1e-7"
    );
    assert_eq!(
        render(&tab1, Format::Markdown),
        "### TAB1 atoms and mass per nuclide\n\n\
         | step | time_s | nuclide | atoms_per_g | mass_g_per_g | atoms | mass_g |\n\
         | --- | --- | --- | --- | --- | --- | --- |\n\
         | 1 | 1.00000e1 | Fe56 | 1.00000e22 | 5.00000e-1 | 2.00000e22 | 1.00000e0 |\n\
         | 1 | 1.00000e1 | Co60 | 2.00000e15 | 2.50000e-7 | 4.00000e15 | 5.00000e-7 |\n\
         | 1 | 1.00000e1 | Mn54 | 5.00000e14 | 5.00000e-8 | 1.00000e15 | 1.00000e-7 |"
    );
    assert_eq!(
        render(&tab1, Format::Text),
        "TAB1 atoms and mass per nuclide\n\
         step  time_s     nuclide  atoms_per_g  mass_g_per_g  atoms       mass_g\n\
         ----  ---------  -------  -----------  ------------  ----------  ----------\n\
         1     1.00000e1  Fe56     1.00000e22   5.00000e-1    2.00000e22  1.00000e0\n\
         1     1.00000e1  Co60     2.00000e15   2.50000e-7    4.00000e15  5.00000e-7\n\
         1     1.00000e1  Mn54     5.00000e14   5.00000e-8    1.00000e15  1.00000e-7"
    );
}

#[test]
fn csv_values_round_trip_exactly() {
    let mut result = result_json(false);
    let value = 0.1 + 0.2;
    result["steps"][0]["activity_Bq_per_g"]["Co60"] = json!(value);
    let text = csv(&result, TableKind::Tab2);
    let cell = text.lines().nth(2).unwrap().rsplit(',').next().unwrap();
    assert_eq!(cell.parse::<f64>().unwrap(), value);
    assert_eq!(cell, "3.0000000000000004e-1");
}

#[test]
fn summary_tab2_has_heat_split_half_life_and_absolute_columns() {
    let result = result_json(true);
    assert_eq!(
        csv(&result, TableKind::Tab2),
        "step,time_s,nuclide,activity_Bq_per_g,heat_W_per_g,alpha_W_per_g,beta_W_per_g,\
         gamma_W_per_g,half_life_s,activity_Bq,heat_W\n\
         1,1e1,Co60,8e4,7.5e-1,0e0,2.5e-1,5e-1,1.66e8,1.6e5,1.5e0\n\
         1,1e1,Mn54,2e4,0e0,0e0,0e0,0e0,2.7e7,4e4,0e0"
    );
}

#[test]
fn totals_report_base_and_summary_columns() {
    let header = [
        "step",
        "time_s",
        "activity_Bq_per_g",
        "heat_total_W_per_g",
        "heat_alpha_W_per_g",
        "heat_beta_W_per_g",
        "heat_gamma_W_per_g",
        "activity_Ci_per_g",
        "alpha_activity_Bq_per_g",
        "beta_activity_Bq_per_g",
        "gamma_activity_Bq_per_g",
        "activity_excl_H3_Bq_per_g",
        "heat_excl_H3_W_per_g",
        "mass_g_per_g",
        "n_nuclides",
        "mode_beta_minus_Bq_per_g",
        "mode_ec_beta_plus_Bq_per_g",
        "mode_isomeric_transition_Bq_per_g",
        "mode_alpha_Bq_per_g",
        "mode_neutron_Bq_per_g",
        "mode_spontaneous_fission_Bq_per_g",
        "mode_proton_Bq_per_g",
        "mode_other_Bq_per_g",
        "material_mass_g",
        "activity_Bq",
        "heat_W",
        "density_g_cm3",
        "activity_Bq_per_cm3",
        "heat_W_per_cm3",
    ]
    .join(",");
    let row = [
        "1", "1e1", "1e5", "7.5e-1", "0e0", "2.5e-1", "5e-1", "2.5e-6", "0e0", "1e5", "8e4", "1e5",
        "7.5e-1", "1e0", "3", "1e5", "0e0", "0e0", "0e0", "0e0", "0e0", "0e0", "0e0", "2e0", "2e5",
        "1.5e0", "4e0", "4e5", "3e0",
    ]
    .join(",");
    assert_eq!(
        csv(&result_json(true), TableKind::Totals),
        format!("{header}\n{row}")
    );

    let base = table(&result_json(false), TableKind::Totals, FIRST, &[]).unwrap();
    assert_eq!(
        render(&base, Format::Csv),
        "step,time_s,activity_Bq_per_g,heat_total_W_per_g,heat_alpha_W_per_g,\
         heat_beta_W_per_g,heat_gamma_W_per_g\n\
         1,1e1,1e5,7.5e-1,0e0,2.5e-1,5e-1"
    );
    assert_eq!(base.notes.len(), 1);
    assert!(base.notes[0].starts_with("columns omitted"));
    assert!(base.notes[0].contains("activity_Ci_per_g"));
    assert!(base.notes[0].contains("heat_W_per_cm3"));
}

#[test]
fn missing_density_is_not_reported_as_a_missing_summary() {
    let mut result = result_json(true);
    result["steps"][0]["summary"]["totals"]
        .as_object_mut()
        .unwrap()
        .remove("per_cm3");
    let totals = table(&result, TableKind::Totals, FIRST, &[]).unwrap();
    assert!(totals.notes.is_empty());
    assert!(!totals.headers.iter().any(|name| name.contains("cm3")));
}

#[test]
fn elements_and_dominant_come_from_the_summary() {
    let result = result_json(true);
    assert_eq!(
        csv(&result, TableKind::Elements),
        "step,time_s,Z,element,atoms_per_g,mass_g_per_g,activity_Bq_per_g,alpha_W_per_g,\
         beta_W_per_g,gamma_W_per_g\n\
         1,1e1,25,Mn,5e14,5e-8,2e4,0e0,0e0,0e0\n\
         1,1e1,26,Fe,1e22,5e-1,0e0,0e0,0e0,0e0\n\
         1,1e1,27,Co,2e15,2.5e-7,8e4,0e0,2.5e-1,5e-1"
    );
    assert_eq!(
        csv(&result, TableKind::Dominant),
        "step,time_s,quantity,rank,nuclide,value,unit,percent,cumulative_percent,\
         list_total,n_for_90_percent,n_for_99_percent\n\
         1,1e1,activity,1,Co60,8e4,Bq_per_g,8e1,8e1,1e5,2,2\n\
         1,1e1,activity,2,Mn54,2e4,Bq_per_g,2e1,1e2,1e5,2,2\n\
         1,1e1,heat,1,Co60,7.5e-1,W_per_g,1e2,1e2,7.5e-1,1,1\n\
         1,1e1,beta_heat,1,Co60,2.5e-1,W_per_g,1e2,1e2,2.5e-1,1,1\n\
         1,1e1,gamma_heat,1,Co60,5e-1,W_per_g,1e2,1e2,5e-1,1,1"
    );
}

#[test]
fn summary_only_tables_are_unavailable_without_a_summary() {
    let result = result_json(false);
    for (kind, needle) in [
        (TableKind::Dominant, "summary.dominant"),
        (TableKind::Elements, "summary.elements"),
    ] {
        let reason = table(&result, kind, StepSelect::All, &[]).unwrap_err();
        assert!(reason.contains(needle), "{reason}");
    }
}

#[test]
fn partial_summaries_degrade_to_the_base_columns() {
    let mut result = result_json(true);
    result["steps"][1]
        .as_object_mut()
        .unwrap()
        .remove("summary");
    let tab1 = table(&result, TableKind::Tab1, StepSelect::All, &[]).unwrap();
    assert_eq!(
        tab1.headers,
        headers(&["step", "time_s", "nuclide", "atoms_per_g"])
    );
    assert_eq!(tab1.rows.len(), 6);
    let elements = table(&result, TableKind::Elements, StepSelect::All, &[]).unwrap();
    assert_eq!(elements.rows.len(), 3);
    assert_eq!(
        elements.notes,
        vec!["steps without an element table: 2".to_string()]
    );
}

#[test]
fn summary_trimming_is_reported() {
    let mut result = result_json(true);
    result["steps"][0]["summary"]["nuclides"]
        .as_array_mut()
        .unwrap()
        .pop();
    let tab1 = table(&result, TableKind::Tab1, FIRST, &[]).unwrap();
    assert_eq!(tab1.rows.len(), 2);
    assert_eq!(
        tab1.notes,
        vec![
            "1 inventory entries are not in summary.nuclides (min_atoms or include_stable); \
             the table lists the summary rows"
                .to_string()
        ]
    );
}

#[test]
fn tab3_lists_dose_responses_only() {
    let mut result = result_json(true);
    result["steps"][0]["radiological"] = radiological_json();
    let tab3 = table(&result, TableKind::Tab3, StepSelect::All, &[]).unwrap();
    assert_eq!(
        render(&tab3, Format::Csv),
        "step,time_s,response,value,unit,covered_activity_Bq_per_g,\
         missing_activity_Bq_per_g,activity_coverage_fraction,contributing_nuclides,\
         missing_active_nuclides\n\
         1,1e1,ing,2.5e-3,Sv/g_material_intake,1e5,0e0,1e0,2,\n\
         1,1e1,inh,1.25e-1,Sv/g_material_intake,8e4,2e4,8e-1,1,Mn54"
    );
    assert_eq!(tab3.notes.len(), 1);
    assert!(tab3.notes[0].contains("per-nuclide dose"));
}

#[test]
fn tab3_says_why_it_is_unavailable() {
    let result = result_json(true);
    let reason = table(&result, TableKind::Tab3, StepSelect::All, &[]).unwrap_err();
    assert_eq!(
        reason,
        "the result has no `radiological` responses (declare `radiological` in the spec)"
    );
    let full = (1.0e5, 0.0, 1.0);
    let mut index_only = result_json(true);
    index_only["steps"][0]["radiological"] = json!({"responses": [
        response_json("clr", 4.0, "dimensionless", full, 2, &[]),
        response_json("a2", 0.5, "A2_per_g_material", full, 2, &[]),
    ]});
    let reason = table(&index_only, TableKind::Tab3, StepSelect::All, &[]).unwrap_err();
    assert_eq!(
        reason,
        "the result has radiological responses but none is an ingestion or inhalation dose \
         (units: A2_per_g_material, dimensionless)"
    );
}

#[test]
fn tab4_lists_photon_groups_and_names_steps_without_a_source() {
    let mut result = result_json(false);
    result["steps"][0]["photon_source"] = photon_json();
    let tab4 = table(&result, TableKind::Tab4, StepSelect::All, &[]).unwrap();
    assert_eq!(
        render(&tab4, Format::Csv),
        "step,time_s,group,low_eV,high_eV,centroid_eV,photons_s_g,power_W_g,photons_s,\
         power_W\n\
         1,1e1,1,1e4,1e5,5e4,1e3,2.5e-3,2e3,5e-3\n\
         1,1e1,2,1e5,1e6,5e5,4e2,1e-3,8e2,2e-3"
    );
    assert_eq!(
        tab4.notes,
        vec!["steps without a photon source: 2".to_string()]
    );
    let reason = table(&result_json(false), TableKind::Tab4, StepSelect::All, &[]);
    assert!(reason.unwrap_err().contains("no `photon_source` groups"));
}

#[test]
fn timeseries_has_totals_dose_rates_responses_and_chosen_nuclides() {
    let mut result = result_json(true);
    result["steps"][0]["photon_source"] = photon_json();
    result["steps"][0]["radiological"] = radiological_json();
    let series = table(
        &result,
        TableKind::Timeseries,
        StepSelect::All,
        &["Co60", "Mn54"],
    )
    .unwrap();
    assert!(series.notes.is_empty());
    let header = [
        "step",
        "time_s",
        "activity_Bq_per_g",
        "heat_total_W_per_g",
        "heat_alpha_W_per_g",
        "heat_beta_W_per_g",
        "heat_gamma_W_per_g",
        "contact_gamma_air_dose_proxy_Gy_h",
        "point_source_gamma_air_dose_Sv_h",
        "radiological.ing[Sv/g_material_intake]",
        "radiological.clr[dimensionless]",
        "radiological.inh[Sv/g_material_intake]",
        "Co60_atoms_per_g",
        "Co60_activity_Bq_per_g",
        "Mn54_atoms_per_g",
        "Mn54_activity_Bq_per_g",
    ]
    .join(",");
    let first = [
        "1", "1e1", "1e5", "7.5e-1", "0e0", "2.5e-1", "5e-1", "2.5e-6", "4e-6", "2.5e-3", "4e0",
        "1.25e-1", "2e15", "8e4", "5e14", "2e4",
    ]
    .join(",");
    let second = [
        "2", "2e1", "5e4", "3.75e-1", "0e0", "1.25e-1", "2.5e-1", "", "", "", "", "", "1e15",
        "4e4", "2.5e14", "1e4",
    ]
    .join(",");
    assert_eq!(
        render(&series, Format::Csv),
        format!("{header}\n{first}\n{second}")
    );
}

#[test]
fn nuclide_filter_restricts_tab1_and_tab2() {
    let result = result_json(true);
    let tab1 = table(&result, TableKind::Tab1, FIRST, &["Mn54"]).unwrap();
    assert_eq!(
        render(&tab1, Format::Csv),
        "step,time_s,nuclide,atoms_per_g,mass_g_per_g,atoms,mass_g\n\
         1,1e1,Mn54,5e14,5e-8,1e15,1e-7"
    );
    let tab2 = table(&result_json(false), TableKind::Tab2, FIRST, &["Co60"]).unwrap();
    assert_eq!(
        render(&tab2, Format::Csv),
        "step,time_s,nuclide,activity_Bq_per_g\n1,1e1,Co60,8e4"
    );
}

#[test]
fn unknown_nuclide_and_step_are_refused() {
    let result = result_json(false);
    let unknown = request(&[TableKind::Tab1], FIRST, &["U238"]);
    let error = build(&result, &unknown).err().unwrap();
    assert!(error.contains("nuclide 'U238'"), "{error}");
    let missing = request(&[TableKind::Tab1], StepSelect::One(3), &[]);
    let error = build(&result, &missing).err().unwrap();
    assert_eq!(error, "step 3 is not in the result (steps 1 to 2)");
    let error = build(&json!({"title": "x"}), &missing).err().unwrap();
    assert!(error.contains("no `steps` array"), "{error}");
    let error = build(&json!({"steps": []}), &missing).err().unwrap();
    assert_eq!(error, "the result has no steps");
}

#[test]
fn a_single_step_is_selected_by_number() {
    let result = result_json(false);
    let second = table(&result, TableKind::Tab2, StepSelect::One(2), &[]).unwrap();
    assert_eq!(
        render(&second, Format::Csv),
        "step,time_s,nuclide,activity_Bq_per_g\n\
         2,2e1,Co60,4e4\n\
         2,2e1,Mn54,1e4"
    );
    let all = table(&result, TableKind::Tab2, StepSelect::All, &[]).unwrap();
    assert_eq!(all.rows.len(), 4);
}

#[test]
fn stream_names_tables_when_there_are_several() {
    let result = result_json(false);
    let kinds = [TableKind::Tab1, TableKind::Tab2, TableKind::Tab3];
    let outcomes = build(&result, &request(&kinds, FIRST, &[])).unwrap();
    assert_eq!(
        render_stream(&outcomes, Format::Csv),
        "# tab1\nstep,time_s,nuclide,atoms_per_g\n\
         1,1e1,Fe56,1e22\n1,1e1,Co60,2e15\n1,1e1,Mn54,5e14\n\n\
         # tab2\nstep,time_s,nuclide,activity_Bq_per_g\n\
         1,1e1,Co60,8e4\n1,1e1,Mn54,2e4"
    );
    let only = build(&result, &request(&kinds[..1], FIRST, &[])).unwrap();
    assert!(render_stream(&only, Format::Csv).starts_with("step,time_s"));
    let unavailable = request(&kinds[2..], FIRST, &[]);
    let outcomes = build(&result, &unavailable).unwrap();
    assert_eq!(
        render_stream(&outcomes, Format::Markdown),
        "### TAB3 ingestion and inhalation dose\n\n\
         Unavailable: the result has no `radiological` responses \
         (declare `radiological` in the spec)"
    );
}

#[test]
fn text_and_markdown_carry_notes() {
    let result = result_json(false);
    let tab2 = table(&result, TableKind::Tab2, FIRST, &[]).unwrap();
    let note = format!("Note: {}", tab2.notes[0]);
    assert!(render(&tab2, Format::Text).ends_with(&format!("\n{note}")));
    assert!(render(&tab2, Format::Markdown).ends_with(&format!("\n\n{note}")));
    assert!(!render(&tab2, Format::Csv).contains("Note"));
}

#[test]
fn delimited_cells_are_escaped() {
    assert_eq!(delimited_cell("a,b\"c", Format::Csv), "\"a,b\"\"c\"");
    assert_eq!(delimited_cell("plain", Format::Csv), "plain");
    assert_eq!(delimited_cell("a\tb\nc", Format::Tsv), "a b c");
}

#[test]
fn p140_report_f10_tab2_says_when_summary_rows_are_trimmed() {
    let mut result = result_json(true);
    // Mn54 is in the inventory and the activity map but not in summary.nuclides
    result["steps"][0]["summary"]["nuclides"]
        .as_array_mut()
        .unwrap()
        .pop();
    let tab2 = table(&result, TableKind::Tab2, FIRST, &[]).unwrap();
    assert_eq!(tab2.rows.len(), 1);
    assert!(
        tab2.notes
            .iter()
            .any(|note| note.contains("not in summary.nuclides")),
        "TAB2 trims silently: {:?}",
        tab2.notes
    );
    // nothing trimmed, nothing to say
    let untrimmed = table(&result_json(true), TableKind::Tab2, FIRST, &[]).unwrap();
    assert!(untrimmed.notes.is_empty(), "{:?}", untrimmed.notes);
}

#[test]
fn p140_report_f10_nuclide_trimmed_from_the_summary_is_named() {
    let mut result = result_json(true);
    result["steps"][0]["summary"]["nuclides"]
        .as_array_mut()
        .unwrap()
        .pop();
    for kind in [TableKind::Tab1, TableKind::Tab2] {
        let asked = request(&[kind], FIRST, &["Mn54"]);
        // Either a refusal or a note, but it must name the nuclide and summary.nuclides.
        let message = match build(&result, &asked) {
            Err(error) => error,
            Ok(mut outcomes) => match outcomes.remove(0).built {
                Ok(built) => built.notes.join("\n"),
                Err(reason) => reason,
            },
        };
        assert!(
            message.contains("Mn54") && message.contains("summary.nuclides"),
            "{}: an empty table for a trimmed nuclide without explanation: '{message}'",
            kind.name()
        );
    }
}

#[test]
fn the_default_table_set_is_unchanged_and_the_opt_in_tables_are_named_only() {
    let names: Vec<&str> = ALL_TABLES.iter().map(|kind| kind.name()).collect();
    assert_eq!(
        names,
        [
            "tab1",
            "tab2",
            "tab3",
            "tab4",
            "totals",
            "dominant",
            "elements",
            "timeseries"
        ]
    );
    assert!(!ALL_TABLES.contains(&TableKind::Depletion));
    assert!(!ALL_TABLES.contains(&TableKind::Regulatory));
    assert_eq!(NAMED_TABLES[..ALL_TABLES.len()], ALL_TABLES);
    assert_eq!(
        NAMED_TABLES[ALL_TABLES.len()..],
        [TableKind::Depletion, TableKind::Regulatory]
    );
    for kind in NAMED_TABLES {
        assert_eq!(TableKind::from_name(kind.name()), Some(kind));
    }
    assert_eq!(TableKind::from_name("tab9"), None);
    let outcomes = build(&result_json(true), &request(&ALL_TABLES, FIRST, &[])).unwrap();
    let built: Vec<TableKind> = outcomes.iter().map(|outcome| outcome.kind).collect();
    assert_eq!(built, ALL_TABLES.to_vec());
}

/// `summary.depletion` of one step: Fe56 loses 10 % through (n,g) and (n,2n).
fn depletion_json() -> Value {
    json!({
        "model": "coupled",
        "nuclides": [{
            "nuclide": "Fe56", "Z": 26, "A": 56, "LISO": 0,
            "initial_atoms_per_g": 1.0e22,
            "atoms_start_per_g": 1.0e22,
            "atoms_end_per_g": 9.0e21,
            "depleted_atoms_per_g": 1.0e21,
            "depleted_fraction": 0.1,
            "cumulative_depleted_atoms_per_g": 1.0e21,
            "cumulative_depleted_fraction": 0.1,
            "removal_rate_per_s": 0.01,
            "channels": [
                {"channel": "MT102", "kind": "reaction", "mt": 102, "reaction": "(n,g)",
                 "rate_per_s": 0.006, "share": 0.6},
                {"channel": "MT16", "kind": "reaction", "mt": 16, "reaction": "(n,2n)",
                 "rate_per_s": 0.004, "share": 0.4},
            ],
        }],
    })
}

#[test]
fn depletion_lists_the_initial_nuclides_with_their_removal_channels() {
    let mut result = result_json(true);
    result["steps"][0]["summary"]["depletion"] = depletion_json();
    let depletion = table(&result, TableKind::Depletion, StepSelect::All, &[]).unwrap();
    assert_eq!(
        render(&depletion, Format::Csv),
        "step,time_s,nuclide,model,initial_atoms_per_g,atoms_start_per_g,atoms_end_per_g,\
         depleted_atoms_per_g,depleted_fraction,cumulative_depleted_atoms_per_g,\
         cumulative_depleted_fraction,removal_rate_per_s,channels\n\
         1,1e1,Fe56,coupled,1e22,1e22,9e21,1e21,1e-1,1e21,1e-1,1e-2,\
         MT102 60.0000%; MT16 40.0000%"
    );
    assert_eq!(
        depletion.notes,
        vec!["steps without a depletion table: 2".to_string()]
    );
    let text = render(&depletion, Format::Text);
    assert!(text.starts_with("Depletion of the initial nuclides\nstep  time_s"));
    // the uncertainty column appears only when the result carries one
    let entry = &mut result["steps"][0]["summary"]["depletion"]["nuclides"][0];
    entry["removal_rate_relative_standard_uncertainty"] = json!(0.05);
    let with = table(&result, TableKind::Depletion, FIRST, &["Fe56"]).unwrap();
    assert_eq!(
        with.headers[with.headers.len() - 2..],
        [
            "removal_rate_relative_standard_uncertainty".to_string(),
            "channels".to_string()
        ]
    );
    assert_eq!(with.rows[0][with.headers.len() - 2], Cell::Num(0.05));
}

#[test]
fn depletion_names_what_it_cannot_supply() {
    let reason = table(&result_json(true), TableKind::Depletion, FIRST, &[]).unwrap_err();
    assert_eq!(
        reason,
        "the result has no `summary.depletion` table (set `summary.depletion` to true in the spec)"
    );
    let mut result = result_json(true);
    result["steps"][0]["summary"]["depletion"] = depletion_json();
    let absent = table(&result, TableKind::Depletion, FIRST, &["Co60"]).unwrap();
    assert!(absent.rows.is_empty());
    assert_eq!(
        absent.notes,
        vec![
            "not in the depletion table (it follows the initial-material nuclides only): Co60"
                .to_string()
        ]
    );
}

#[test]
fn regulatory_lists_the_non_dose_responses_and_points_to_tab3_for_the_rest() {
    let mut result = result_json(true);
    result["steps"][0]["radiological"] = radiological_json();
    let regulatory = table(&result, TableKind::Regulatory, StepSelect::All, &[]).unwrap();
    assert_eq!(
        render(&regulatory, Format::Csv),
        "step,time_s,response,value,unit,covered_activity_Bq_per_g,\
         missing_activity_Bq_per_g,activity_coverage_fraction,contributing_nuclides,\
         missing_active_nuclides,unlimited_active_nuclides,covered_by_parent\n\
         1,1e1,clr,4e0,dimensionless,1e5,0e0,1e0,2,,,"
    );
    assert_eq!(regulatory.notes.len(), 2);
    assert!(regulatory.notes[0].starts_with("each value is the sum over nuclides"));
    assert_eq!(
        regulatory.notes[1],
        "ingestion and inhalation dose responses are in tab3: ing, inh"
    );
    let title = "Regulatory indices (clearance, waste, A2, activity limits)";
    assert!(render(&regulatory, Format::Text).starts_with(&format!("{title}\nstep")));
    assert!(render(&regulatory, Format::Markdown).starts_with(&format!("### {title}\n\n")));
}

#[test]
fn regulatory_carries_coverage_unlimited_and_progeny_columns() {
    let mut result = result_json(true);
    let mut a2 = response_json(
        "a2",
        0.5,
        "A2_per_g_material",
        (8.0e4, 2.0e4, 0.8),
        1,
        &["Mn54"],
    );
    a2["unlimited_active_nuclides"] = json!(["Ni63"]);
    a2["covered_by_parent"] = json!([
        {"nuclide": "Y90", "parent": "Sr90"},
        {"nuclide": "Ba137m1", "parent": "Cs137"},
    ]);
    result["steps"][1]["radiological"] = json!({"responses": [a2]});
    let regulatory = table(&result, TableKind::Regulatory, StepSelect::All, &[]).unwrap();
    assert_eq!(
        regulatory.rows,
        vec![vec![
            Cell::Int(2),
            Cell::Num(20.0),
            Cell::Text("a2".into()),
            Cell::Num(0.5),
            Cell::Text("A2_per_g_material".into()),
            Cell::Num(8.0e4),
            Cell::Num(2.0e4),
            Cell::Num(0.8),
            Cell::Int(1),
            Cell::Text("Mn54".into()),
            Cell::Text("Ni63".into()),
            Cell::Text("Y90<-Sr90;Ba137m1<-Cs137".into()),
        ]]
    );
    assert_eq!(regulatory.notes.len(), 1);
}

#[test]
fn regulatory_says_why_it_is_unavailable() {
    let reason = table(&result_json(true), TableKind::Regulatory, FIRST, &[]).unwrap_err();
    assert_eq!(
        reason,
        "the result has no `radiological` responses (declare `radiological` in the spec)"
    );
    let full = (1.0e5, 0.0, 1.0);
    let mut doses_only = result_json(true);
    doses_only["steps"][0]["radiological"] = json!({"responses": [
        response_json("ing", 2.5e-3, "Sv/g_material_intake", full, 2, &[]),
    ]});
    let reason = table(&doses_only, TableKind::Regulatory, FIRST, &[]).unwrap_err();
    assert_eq!(
        reason,
        "the result has radiological responses but all are dose responses (see tab3)"
    );
}
