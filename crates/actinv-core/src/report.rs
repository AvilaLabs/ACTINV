//! FISPACT-style result tables (P132b), shared by `actinv report` and the GUI.
//!
//! The FISPACT-II `TAB1`-`TAB4`, `GRAPH`, `NUCGRAPH` and DEPLETION analog. It is a pure function of the
//! result file: no solver, no data files, no I/O. Each table is built from fields the result carries
//! (the P122 `summary` and its depletion table, `inventory`, `activity_Bq_per_g`, `heat_W_per_g`, `photon_source`,
//! `radiological`); a column whose source is absent is left out and named in a note, never
//! filled in. Every quantity keeps the result's own basis: `_per_g` columns are per gram of
//! initial material, the unsuffixed absolute columns scale them by `summary` `material.mass_g`.
//! `csv` and `tsv` carry every value as a shortest round-trip `{:e}` string; `text` and
//! `markdown` use six significant digits.

use serde_json::Value;

mod common;
mod depletion;
mod dominant;
mod inventory;
mod per_step;
mod regulatory;
mod render;
#[cfg(test)]
mod tests;

use self::common::*;
use self::depletion::*;
use self::dominant::*;
use self::inventory::*;
use self::per_step::*;
use self::regulatory::*;

pub use self::render::{render, render_stream, render_table};

/// A table a report can build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableKind {
    /// Atoms and mass per nuclide.
    Tab1,
    /// Activity and heat per nuclide.
    Tab2,
    /// Ingestion and inhalation dose.
    Tab3,
    /// Photon source per energy group.
    Tab4,
    /// Totals for each step.
    Totals,
    /// The dominant nuclides.
    Dominant,
    /// Per-element results.
    Elements,
    /// Time series of the quantities the GRAPH and NUCGRAPH outputs plot.
    Timeseries,
    /// Depletion of the initial nuclides.
    Depletion,
    /// Regulatory indices: clearance, waste, A2 and activity limits.
    Regulatory,
}

/// The tables a report without `--tables` builds.
pub const ALL_TABLES: [TableKind; 8] = [
    TableKind::Tab1,
    TableKind::Tab2,
    TableKind::Tab3,
    TableKind::Tab4,
    TableKind::Totals,
    TableKind::Dominant,
    TableKind::Elements,
    TableKind::Timeseries,
];

/// Every table `--tables` accepts. The depletion and regulatory tables are left out of the
/// default set: the first exists only for runs that asked for `summary.depletion`, the second
/// only for runs that declared `radiological` responses, and the default output stays as it was.
pub const NAMED_TABLES: [TableKind; 10] = [
    TableKind::Tab1,
    TableKind::Tab2,
    TableKind::Tab3,
    TableKind::Tab4,
    TableKind::Totals,
    TableKind::Dominant,
    TableKind::Elements,
    TableKind::Timeseries,
    TableKind::Depletion,
    TableKind::Regulatory,
];

impl TableKind {
    /// The table's name as `--tables` accepts it, such as "tab1".
    pub fn name(self) -> &'static str {
        match self {
            Self::Tab1 => "tab1",
            Self::Tab2 => "tab2",
            Self::Tab3 => "tab3",
            Self::Tab4 => "tab4",
            Self::Totals => "totals",
            Self::Dominant => "dominant",
            Self::Elements => "elements",
            Self::Timeseries => "timeseries",
            Self::Depletion => "depletion",
            Self::Regulatory => "regulatory",
        }
    }

    /// The table's title line.
    pub fn title(self) -> &'static str {
        match self {
            Self::Tab1 => "TAB1 atoms and mass per nuclide",
            Self::Tab2 => "TAB2 activity and heat per nuclide",
            Self::Tab3 => "TAB3 ingestion and inhalation dose",
            Self::Tab4 => "TAB4 photon source per energy group",
            Self::Totals => "Step totals",
            Self::Dominant => "Dominant nuclides",
            Self::Elements => "Elements",
            Self::Timeseries => "Time series (GRAPH, NUCGRAPH)",
            Self::Depletion => "Depletion of the initial nuclides",
            Self::Regulatory => "Regulatory indices (clearance, waste, A2, activity limits)",
        }
    }

    /// Finds the named table, or none when the name is not one `--tables` accepts.
    pub fn from_name(name: &str) -> Option<Self> {
        NAMED_TABLES.into_iter().find(|kind| kind.name() == name)
    }
}

/// An output format for a report table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Comma-separated values.
    Csv,
    /// Tab-separated values.
    Tsv,
    /// A markdown table.
    Markdown,
    /// Fixed-width plain text.
    Text,
}

impl Format {
    /// The file extension for the format.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Tsv => "tsv",
            Self::Markdown => "md",
            Self::Text => "txt",
        }
    }
}

/// Which steps a report covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepSelect {
    /// Every step.
    All,
    /// The step with the given number.
    One(u64),
}

/// Which tables to build, from which steps, and the nuclides `tab1`, `tab2`, `depletion` and
/// `timeseries` restrict to (empty: all).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub tables: Vec<TableKind>,
    pub step: StepSelect,
    pub nuclides: Vec<String>,
}

/// A fixed-width table: left-aligned columns separated by two spaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub title: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// One table cell. `Num` is a floating-point value; `Int` is a count or index.
#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    /// A text cell.
    Text(String),
    /// A count or index.
    Int(u64),
    /// A floating-point value.
    Num(f64),
    /// A blank cell.
    Empty,
}

impl Cell {
    /// The exact form: `{:e}` is the shortest string that parses back to the same `f64`.
    pub fn exact(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Int(value) => value.to_string(),
            Self::Num(value) => format!("{value:e}"),
            Self::Empty => String::new(),
        }
    }

    /// The display form: numbers to six significant digits, other cells as in `exact`.
    pub fn human(&self) -> String {
        match self {
            // `{:.5e}`: one digit before the point and five after, six significant digits.
            Self::Num(value) => format!("{value:.5e}"),
            other => other.exact(),
        }
    }
}

/// A built table: its kind, headers, rows of cells, and notes on columns left out or rows trimmed.
#[derive(Debug)]
pub struct ReportTable {
    pub kind: TableKind,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
    /// Columns left out or rows trimmed, with the reason.
    pub notes: Vec<String>,
}

/// A built table, or the reason it cannot be built from this result.
pub type Built = Result<ReportTable, String>;

/// A table kind with its result, either the built table or the reason it could not be built.
#[derive(Debug)]
pub struct Outcome {
    pub kind: TableKind,
    pub built: Built,
}

struct StepView<'a> {
    step: u64,
    time_s: f64,
    value: &'a Value,
}

// ---- assembly ----

/// Build the requested tables from a result JSON. A malformed result or an unknown step or
/// nuclide is an `Err`; a table the result cannot supply is an `Err` inside its `Outcome`.
pub fn build(result: &Value, request: &Request) -> Result<Vec<Outcome>, String> {
    let steps = select_steps(result, request.step)?;
    check_nuclides(&steps, &request.nuclides)?;
    let mut outcomes = Vec::new();
    for &kind in &request.tables {
        let built = match kind {
            TableKind::Tab1 => tab1(&steps, &request.nuclides)?,
            TableKind::Tab2 => tab2(&steps, &request.nuclides)?,
            TableKind::Tab3 => tab3(&steps)?,
            TableKind::Tab4 => tab4(&steps)?,
            TableKind::Totals => totals(&steps),
            TableKind::Dominant => dominant(&steps)?,
            TableKind::Elements => elements(&steps)?,
            TableKind::Timeseries => timeseries(&steps, &request.nuclides),
            TableKind::Depletion => depletion(&steps, &request.nuclides)?,
            TableKind::Regulatory => regulatory(&steps)?,
        };
        outcomes.push(Outcome { kind, built });
    }
    Ok(outcomes)
}
