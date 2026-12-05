//! Table rendering, scientific-notation numbers and nuclide-name conversion shared by every subcommand.

use actinv_core::report::{render_table, Table};
use actinv_data::composition::{material_key, symbol_of, MaterialKey};

pub(super) fn render_tables(tables: &[Table]) -> String {
    tables
        .iter()
        .map(render_table)
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub(crate) fn sci(value: f64) -> String {
    format!("{value:.6e}")
}

pub(super) fn nuclide_name(za: i32, liso: i32) -> String {
    let symbol = symbol_of(za / 1000);
    if liso > 0 {
        format!("{symbol}{}m{liso}", za % 1000)
    } else {
        format!("{symbol}{}", za % 1000)
    }
}

pub(super) fn parse_nuclide(name: &str) -> Result<(i32, i32), String> {
    match material_key(name)? {
        MaterialKey::Nuclide { za, liso, .. } => Ok((za, liso)),
        MaterialKey::Element(_) => Err(format!(
            "'{name}' must be an explicit nuclide such as Co60 or Ta182m1"
        )),
    }
}
