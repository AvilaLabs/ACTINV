//! P132a: FISPACT-II input deck -> `actinv-spec-1` problem importer.
//!
//! `actinv import-fispact DECK.i OUT.json [--fluxes FLUXES] [--files FILES] [--library LIB.npz]
//! [--decay DECAY] [--covariance COV.npz] [--fission-yields FILE...] [--damage TABLE]
//! [--self-shielding-table FILE] [--resonance FILE...] [--strict]`
//!
//! The deck is read with FISPACT-II's own lexical rules (free-format keywords, `<< ... >>`
//! comments that may span lines, `*` text lines, keywords recognised case-insensitively by
//! their leading characters) and interpreted keyword by keyword in order. Nothing is dropped
//! silently: every keyword lands in the `OUT.import.json` report with its line, the section of
//! the deck it appeared in and one status:
//!
//! * `mapped`       translated into a spec field;
//! * `approximated` translated with a stated caveat;
//! * `noted`        no effect on the calculated physics (output selectors, library bookkeeping);
//! * `unsupported`  would change the physics but has no ACTINV equivalent (or is not a FISPACT-II
//!   keyword at all). `--strict` fails the import when any exists.
//!
//! Honesty: the importer converts the problem description, not FISPACT-II's nuclear data. The
//! activation library and decay data of the resulting spec are ACTINV's, and a deck's own
//! `xs_endf` / `dk_endf` entries are reported but never read.
//!
//! Some keywords map to spec sections that need a data file no deck names (`POWER` needs a
//! `kerma.table`). The importer then emits what the deck states and lists the missing section
//! under `required_additions` in the report; the spec is not runnable until it is added.
//!
//! This module is the pure conversion, deck text to spec and report, with no file, process or
//! network access, so the browser build shares it. File handling and the command line stay in
//! `actinv_cli::fispact_import`, which re-exports everything here.

use crate::flux::parse_fispact_fluxes_text;
use crate::spec::{Spec, POINT_SOURCE_MIN_DISTANCE_M};
use actinv_data::activation::Projectile;
use actinv_data::composition::{material_key, symbol_of, MaterialKey, NA};
use actinv_data::groups::{GroupStructure, NAMED_STRUCTURES};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Upper bound on schedule steps after PULSE expansion.
const MAX_STEPS: usize = 100_000;
/// Deepest PULSE nesting the parser follows.
const MAX_PULSE_DEPTH: usize = 64;
/// Upper bound on command executions after PULSE expansion, steps or not: a loop body that adds
/// no step never reaches `MAX_STEPS`.
const MAX_EXPANDED_COMMANDS: u64 = 2_000_000;
/// Start of the error for a deck that irradiates with no fluxes file.
pub const IRRADIATES_WITHOUT_FLUXES: &str =
    "the deck irradiates (FLUX, POWER or WALL) but no FLUXES file was found";
/// Catalog identifier of the covariance sidecar paired with the default neutron library.
const DEFAULT_COVARIANCE: &str = "tendl-2025-irdff-ii-mf32-neutron-709g-covariance";
/// Catalog identifier of the shipped neutron damage table that ALLDISPEN and ATDISPEN refer to
/// when no `--damage` table is given.
const DEFAULT_DAMAGE_TABLE: &str = "tendl-2025-neutron-damage";
/// Length of the ranked variance-share table that `SENSITIVITY SIGMA` asks for (`uncertainty.voi.top`).
const SENSITIVITY_VOI_TOP: usize = 10;
/// The actinides FISPACT-II lets produce fission products when no FISYIELD narrows or widens the set:
/// U-235, U-238 and Pu-239, as `(ZA, LISO)`.
const DEFAULT_FISSION_PARENTS: [(i32, i32); 3] = [(92235, 0), (92238, 0), (94239, 0)];
/// The displacement energies in eV that FISPACT-II applies to the elements of its table 8 when no
/// ALLDISPEN or ATDISPEN gives one; every other element has [`OTHER_DISPLACEMENT_EV`].
const DEFAULT_DISPLACEMENT_EV: &[(&str, f64)] = &[
    ("Be", 31.0),
    ("C", 31.0),
    ("Mg", 25.0),
    ("Al", 27.0),
    ("Si", 25.0),
    ("Ca", 40.0),
    ("Ti", 40.0),
    ("V", 40.0),
    ("Cr", 40.0),
    ("Mn", 40.0),
    ("Fe", 40.0),
    ("Co", 40.0),
    ("Ni", 40.0),
    ("Cu", 40.0),
    ("Zr", 40.0),
    ("Nb", 40.0),
    ("Mo", 60.0),
    ("Ag", 60.0),
    ("Ta", 90.0),
    ("W", 55.0),
    ("Au", 30.0),
    ("Pb", 25.0),
];
/// FISPACT-II's displacement energy for an element outside its table 8, in eV.
const OTHER_DISPLACEMENT_EV: f64 = 25.0;

mod helpers;
mod interp;
mod keywords;
mod lexer;
mod parser;
#[cfg(test)]
mod tests;

use helpers::*;
use interp::{Interp, NuclideList};
use keywords::*;
pub use lexer::{lex, Lexed, Tok};
use lexer::{parse_number, time_unit};
use parser::*;

/// How a FISPACT-II deck entry was carried into the ACTINV spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Carried over with the same meaning.
    Mapped,
    /// Carried over with an approximation.
    Approximated,
    /// Read and recorded in the report without changing the spec.
    Noted,
    /// Not supported; the entry is listed in the report.
    Unsupported,
}

impl Status {
    /// The status's lowercase report name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mapped => "mapped",
            Self::Approximated => "approximated",
            Self::Noted => "noted",
            Self::Unsupported => "unsupported",
        }
    }
}

/// A group-flux file already read from disk.
#[derive(Debug, Clone)]
pub struct LoadedFlux {
    pub path: String,
    /// group values exactly as listed in the file: highest energy first
    pub values: Vec<f64>,
    pub wall_loading_mw_m2: f64,
    pub title: String,
}

/// A covariance file reference: its path and SHA-256.
#[derive(Debug, Clone)]
pub struct CovarianceRef {
    pub path: String,
    pub sha256: String,
}

/// Any other file the command line hashes into the spec (a damage table, a Bondarenko table, an
/// ENDF resonance evaluation).
pub type HashedFile = CovarianceRef;

/// One `--fission-yields` file: its hash and the parent nuclide its MF=8 header names, read by
/// the caller (the conversion itself touches no file).
#[derive(Debug, Clone)]
pub struct FissionYieldFile {
    pub file: HashedFile,
    pub parent_za: i32,
    pub parent_liso: i32,
}

/// The gamma group file a `ggbins` entry of the files file names, read by the caller.
#[derive(Debug, Clone)]
pub struct GammaGroupFile {
    pub path: String,
    pub text: String,
}

/// Everything the conversion needs from outside the deck.
#[derive(Debug, Clone, Default)]
pub struct ImportContext {
    pub flux: Option<LoadedFlux>,
    pub library: Option<String>,
    pub decay: Option<String>,
    pub covariance: Option<CovarianceRef>,
    /// `--fission-yields`: the ENDF neutron-induced yield files USEFISSION puts in the spec
    pub fission_yields: Vec<FissionYieldFile>,
    /// `--damage`: the damage table ALLDISPEN and ATDISPEN refer to
    pub damage: Option<HashedFile>,
    /// the displacement energies in eV (element -> eV) the damage table records, when it is an
    /// `actinv-damage-table-2` file; `None` for a table that records none. With no `damage` table
    /// it holds the energies of the installed catalog table, when the caller found one
    pub damage_energies_ev: Option<BTreeMap<String, f64>>,
    /// the files file's `ggbins` entry: `None` when it has none (or there is no files file),
    /// `Err` with the reason when its path cannot be read, else the file's text
    pub gamma_groups: Option<Result<GammaGroupFile, String>>,
    /// `--self-shielding-table`: the Bondarenko table PROBTABLE and SSFDILUTION refer to
    pub self_shielding_table: Option<HashedFile>,
    /// `--resonance`: the ENDF resonance evaluations SSFGEOMETRY refers to
    pub resonance: Vec<HashedFile>,
}

/// The number of deck entries in each `Status` class.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub mapped: usize,
    pub approximated: usize,
    pub noted: usize,
    pub unsupported: usize,
}

/// The outcome of converting a FISPACT-II deck: the spec document, the import report, the status
/// counts, and the unsupported entries with their line numbers.
pub struct Conversion {
    /// the `actinv-spec-1` document, plus a `summary` block when the deck asks for one
    pub spec: Value,
    /// the `actinv-fispact-import-report-1` document
    pub report: Value,
    pub counts: Counts,
    /// (keyword, line) of every unsupported entry
    pub unsupported: Vec<(String, usize)>,
}
/// The group boundaries of a FISPACT-II `ggbins` file (manual section 4.64): the group count N,
/// then N + 1 energies in eV, ascending and positive. Returns the reason when the text breaks
/// that format, phrased to follow the file's name.
pub fn parse_gamma_groups(text: &str) -> Result<Vec<f64>, String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let Some((first, rest)) = words.split_first() else {
        return Err("is empty".into());
    };
    let count = parse_number(first)
        .filter(|value| value.fract() == 0.0 && *value >= 1.0 && *value <= 1.0e6)
        .ok_or_else(|| format!("starts with '{first}', not a whole group count"))?
        as usize;
    let mut bounds = Vec::with_capacity(rest.len());
    for word in rest {
        bounds
            .push(parse_number(word).ok_or_else(|| format!("has the non-numeric word '{word}'"))?);
    }
    if bounds.len() != count + 1 {
        return Err(format!(
            "declares {count} group(s), so {} energies, but lists {}",
            count + 1,
            bounds.len()
        ));
    }
    if let Some(bad) = bounds.iter().find(|value| **value <= 0.0) {
        return Err(format!(
            "has the energy {bad}, which is not positive (zero is not allowed as the first energy)"
        ));
    }
    if bounds.windows(2).any(|pair| pair[1] <= pair[0]) {
        return Err("is not strictly ascending (the energies must increase, in eV)".into());
    }
    Ok(bounds)
}

/// Command executions the PULSE loops expand to (a zero-count body is interpreted once), refused
/// above [`MAX_EXPANDED_COMMANDS`] before anything is expanded.
fn expanded_work(nodes: &[Node]) -> Result<u64, String> {
    let mut total = 0u64;
    for node in nodes {
        match node {
            Node::Cmd(_) => total = total.saturating_add(1),
            Node::Pulse { cmd, count, body } => {
                let inner = expanded_work(body)?;
                let work = inner.saturating_add(1).saturating_mul((*count).max(1));
                total = total.saturating_add(work);
                if work > MAX_EXPANDED_COMMANDS || total > MAX_EXPANDED_COMMANDS {
                    return Err(format!(
                        "line {}: the PULSE loops expand to more than {MAX_EXPANDED_COMMANDS} command executions; reduce the repeat counts",
                        cmd.line
                    ));
                }
            }
        }
    }
    Ok(total)
}

/// Convert deck text to a spec plus its import report.
pub fn convert(deck: &str, ctx: &ImportContext) -> Result<Conversion, String> {
    let lexed = lex(deck);
    let mut parser = Parser {
        tokens: &lexed.tokens,
        pos: 0,
        phase: Phase::Library,
        ended: false,
    };
    let (nodes, _) = parser.parse_nodes(0)?;
    if !parser.ended {
        if let Some(error) = &lexed.error {
            return Err(error.clone());
        }
    }
    expanded_work(&nodes)?;
    let mut interp = Interp::new(ctx);
    interp.run_nodes(&nodes, true)?;
    let ended = parser.ended;
    interp.finish(ended)
}

// ---------------------------------------------------------------------------------------------
// Files and flux files
// ---------------------------------------------------------------------------------------------

/// Parse a FISPACT-II `files` file: `key path` lines, `#` comments. Keys are lower-cased.
pub fn parse_files_file(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let mut words = line.split_whitespace();
            let key = words.next()?.to_ascii_lowercase();
            let value = words.next()?.to_owned();
            Some((key, value))
        })
        .collect()
}

/// The group count of a FISPACT-II fluxes file: its numeric words, less the first-wall loading,
/// before the closing title line.
fn infer_group_count(text: &str) -> Result<usize, String> {
    let lines: Vec<&str> = text.lines().collect();
    let title = lines
        .iter()
        .rposition(|line| !line.trim().is_empty())
        .ok_or("the fluxes file is empty")?;
    let mut numeric = 0usize;
    for line in &lines[..title] {
        for word in line.split_whitespace() {
            if parse_number(word).is_none() {
                return Err(format!("non-numeric word '{word}' before the title line"));
            }
            numeric += 1;
        }
    }
    numeric
        .checked_sub(1)
        .filter(|groups| *groups > 0)
        .ok_or_else(|| "the fluxes file has no group values".to_owned())
}

/// A fluxes file's text as a [`LoadedFlux`]. `path` only labels the spectrum in the report and in
/// errors, so the browser can pass the picked file's name.
pub fn load_flux_text(path: &str, text: &str) -> Result<LoadedFlux, String> {
    let groups = infer_group_count(text).map_err(|error| format!("{path}: {error}"))?;
    let (values, wall_loading, title) = parse_fispact_fluxes_text(text, groups)?;
    Ok(LoadedFlux {
        path: path.to_owned(),
        values,
        wall_loading_mw_m2: wall_loading,
        title,
    })
}
