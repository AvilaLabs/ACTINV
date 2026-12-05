//! `inspect yields`: fission-yield tables, interpolation and the parent filter.

use super::format::{nuclide_name, sci};
use super::Output;
use actinv_core::report::Table;
use actinv_data::fission::{FissionYields, NuclideKey};
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub(super) fn product_entry(key: NuclideKey, value: f64, uncertainty: f64) -> Value {
    json!({
        "nuclide": nuclide_name(key.0, key.1),
        "za": key.0,
        "liso": key.1,
        "yield": value,
        "uncertainty": uncertainty,
    })
}

pub(super) fn yields_report(
    parsed: &[(String, FissionYields)],
    parent: Option<(i32, i32)>,
    energy: Option<f64>,
    cumulative: bool,
) -> Result<Output, String> {
    let kind = if cumulative {
        "cumulative"
    } else {
        "independent"
    };
    let selected: Vec<&(String, FissionYields)> = parsed
        .iter()
        .filter(|(_, yields)| parent.is_none_or(|wanted| yields.parent == wanted))
        .collect();
    if selected.is_empty() {
        let found: Vec<String> = parsed
            .iter()
            .map(|(_, yields)| nuclide_name(yields.parent.0, yields.parent.1))
            .collect();
        return Err(format!(
            "no fission-yield file has parent {}; found: {}",
            parent.map_or("(any)".to_string(), |(za, liso)| nuclide_name(za, liso)),
            found.join(", ")
        ));
    }
    let mut parents = Vec::with_capacity(selected.len());
    let mut tables = Vec::new();
    for (source, yields) in selected {
        let name = nuclide_name(yields.parent.0, yields.parent.1);
        let tabulated = if cumulative {
            &yields.cumulative
        } else {
            &yields.independent
        };
        if tabulated.is_empty() {
            return Err(format!(
                "{source}: evaluation has no {kind} yields{}",
                if cumulative { " (MT=459)" } else { "" }
            ));
        }
        let mut entry = json!({
            "source": source,
            "parent": name,
            "parent_za": yields.parent.0,
            "parent_liso": yields.parent.1,
            "awr": yields.awr,
        });
        match energy {
            Some(energy_ev) => {
                // Cumulative tables share the independent tables' energy grid and interpolation rule.
                let view = FissionYields {
                    parent: yields.parent,
                    awr: yields.awr,
                    independent: tabulated.clone(),
                    cumulative: Vec::new(),
                };
                let effective = view.effective(energy_ev)?;
                let products: Vec<Value> = effective
                    .products
                    .iter()
                    .map(|(&key, &value)| {
                        let uncertainty = effective.uncertainties.get(&key).copied().unwrap_or(0.0);
                        product_entry(key, value, uncertainty)
                    })
                    .collect();
                entry["requested_energy_eV"] = json!(effective.requested_energy_ev);
                entry["lower_energy_eV"] = json!(effective.lower_energy_ev);
                entry["upper_energy_eV"] = json!(effective.upper_energy_ev);
                entry["upper_weight"] = json!(effective.upper_weight);
                entry["clamped"] = json!(effective.clamped);
                entry["product_count"] = json!(effective.products.len());
                entry["sum"] = json!(effective.sum);
                entry["products"] = json!(products);
                tables.push(Table {
                    title: format!(
                        "{name} {kind} fission yields at {} eV (tabulated {} .. {} eV, weight {:.6}{})",
                        sci(energy_ev),
                        sci(effective.lower_energy_ev),
                        sci(effective.upper_energy_ev),
                        effective.upper_weight,
                        if effective.clamped { ", clamped" } else { "" }
                    ),
                    headers: ["Product", "Yield", "Uncertainty"]
                        .iter()
                        .map(|header| header.to_string())
                        .collect(),
                    rows: effective
                        .products
                        .iter()
                        .map(|(&key, &value)| {
                            let uncertainty =
                                effective.uncertainties.get(&key).copied().unwrap_or(0.0);
                            vec![nuclide_name(key.0, key.1), sci(value), sci(uncertainty)]
                        })
                        .collect(),
                });
            }
            None => {
                let energies: Vec<Value> = tabulated
                    .iter()
                    .map(|table| {
                        let products: Vec<Value> = table
                            .products
                            .iter()
                            .map(|(&key, value)| product_entry(key, value.value, value.uncertainty))
                            .collect();
                        json!({
                            "energy_eV": table.energy_ev,
                            "product_count": table.products.len(),
                            "sum": table.sum,
                            "products": products,
                        })
                    })
                    .collect();
                entry["energies"] = json!(energies);
                // One table, one yield column per tabulated incident energy.
                let keys: BTreeSet<NuclideKey> = tabulated
                    .iter()
                    .flat_map(|table| table.products.keys().copied())
                    .collect();
                let mut headers = vec!["Product".to_string()];
                headers.extend(
                    tabulated
                        .iter()
                        .map(|table| format!("Y @ {} eV", sci(table.energy_ev))),
                );
                let mut rows: Vec<Vec<String>> = keys
                    .iter()
                    .map(|key| {
                        let mut cells = vec![nuclide_name(key.0, key.1)];
                        cells.extend(tabulated.iter().map(|table| {
                            table
                                .products
                                .get(key)
                                .map_or("-".to_string(), |value| sci(value.value))
                        }));
                        cells
                    })
                    .collect();
                let mut sums = vec!["sum".to_string()];
                sums.extend(tabulated.iter().map(|table| sci(table.sum)));
                rows.push(sums);
                tables.push(Table {
                    title: format!("{name} {kind} fission yields"),
                    headers,
                    rows,
                });
            }
        }
        parents.push(entry);
    }
    Ok(Output {
        json: json!({
            "schema": "actinv-inspect-yields-1",
            "kind": kind,
            "parents": parents,
        }),
        tables,
    })
}
