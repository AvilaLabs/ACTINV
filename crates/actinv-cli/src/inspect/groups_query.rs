//! `inspect groups`: boundaries of a named group structure.

use super::format::sci;
use super::Output;
use actinv_core::report::Table;
use actinv_data::groups::GroupStructure;
use serde_json::json;

pub(super) fn groups_report(structure: &GroupStructure) -> Output {
    let json = json!({
        "schema": "actinv-inspect-groups-1",
        "name": structure.name,
        "group_count": structure.groups(),
        "boundary_sha256": structure.hash(),
        "boundaries_eV": structure.boundaries_ev,
    });
    let rows = structure
        .boundaries_ev
        .windows(2)
        .enumerate()
        .map(|(group, pair)| vec![group.to_string(), sci(pair[0]), sci(pair[1])])
        .collect();
    Output {
        json,
        tables: vec![Table {
            title: format!(
                "{}: {} groups, ascending energy",
                structure.name,
                structure.groups()
            ),
            headers: ["Group", "E low (eV)", "E high (eV)"]
                .iter()
                .map(|header| header.to_string())
                .collect(),
            rows,
        }],
    }
}
