//! The page's state: flux format, loaded flux and mesh run, the form's fields and the actions it returns.
use crate::{model::ResultDocument, views::summary};
use serde_json::Value;
use std::path::PathBuf;

/// Where the flux comes from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FluxFormat {
    Openmc,
    Meshtal,
    Mctal,
    Fispact,
    Actinv,
}

impl FluxFormat {
    pub const ALL: [FluxFormat; 5] = [
        FluxFormat::Openmc,
        FluxFormat::Meshtal,
        FluxFormat::Mctal,
        FluxFormat::Fispact,
        FluxFormat::Actinv,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FluxFormat::Openmc => "OpenMC statepoint",
            FluxFormat::Meshtal => "MCNP meshtal",
            FluxFormat::Mctal => "MCNP mctal",
            FluxFormat::Fispact => "FISPACT-II fluxes",
            FluxFormat::Actinv => "ACTINV flux file",
        }
    }

    /// The `import-flux` format name; `None` for a flux file ACTINV wrote already.
    pub fn name(self) -> Option<&'static str> {
        match self {
            FluxFormat::Openmc => Some("openmc"),
            FluxFormat::Meshtal => Some("meshtal"),
            FluxFormat::Mctal => Some("mctal"),
            FluxFormat::Fispact => Some("fispact"),
            FluxFormat::Actinv => None,
        }
    }

    /// Whether the format names a tally and needs the source rate to make it absolute.
    pub fn tally(self) -> bool {
        matches!(
            self,
            FluxFormat::Openmc | FluxFormat::Meshtal | FluxFormat::Mctal
        )
    }

    pub fn filter(self) -> (&'static str, &'static [&'static str]) {
        match self {
            FluxFormat::Openmc => ("OpenMC statepoint", &["h5"]),
            FluxFormat::Meshtal => ("MCNP meshtal", &["msht", "meshtal", "txt"]),
            FluxFormat::Mctal => ("MCNP mctal", &["m", "mctal", "txt"]),
            FluxFormat::Fispact => ("FISPACT-II fluxes", &["fluxes", "txt", "dat"]),
            FluxFormat::Actinv => ("ACTINV flux file", &["ndjson"]),
        }
    }
}

/// A flux file a mesh run can read, pinned by its hash.
#[derive(Clone, Debug, PartialEq)]
pub struct Flux {
    pub path: PathBuf,
    pub sha256: String,
    pub cells: u64,
    pub groups: u64,
    pub units: String,
}

/// One cell's numbers at every step.
#[derive(Clone, Debug, PartialEq)]
pub struct CellRow {
    pub id: String,
    pub volume_cm3: Option<f64>,
    /// (activity Bq/g, heat W/g, contact dose Gy/h) per step.
    pub steps: Vec<(f64, f64, Option<f64>)>,
}

/// A mesh result read for the page.
pub struct MeshRun {
    pub path: PathBuf,
    /// The mesh spec it was solved from, when the page wrote it; the correlated source needs it.
    pub spec: Option<PathBuf>,
    pub cells: u64,
    pub complete: bool,
    pub rows: Vec<CellRow>,
    /// The first cell's result, to say when each step is.
    pub first: Option<ResultDocument>,
    /// The banded responses of the first cell, for the facility limits.
    pub banded: Vec<String>,
    pub geometry: bool,
    pub photons: bool,
}

impl MeshRun {
    pub fn steps(&self) -> usize {
        self.first.as_ref().map_or(0, |r| r.steps().len())
    }

    /// When step `index` (zero-based) is, in words.
    pub fn when(&self, index: usize) -> String {
        self.first
            .as_ref()
            .map(|r| summary::when(r, index))
            .unwrap_or_default()
    }

    /// The end of irradiation, s: what ALARA counts its cooling from.
    pub fn shutdown_s(&self) -> Option<f64> {
        let first = self.first.as_ref()?;
        let i = summary::shutdown_step(first)?;
        first.steps()[i]["t_s"].as_f64()
    }

    /// Every cell id, for the components.
    pub fn ids(&self) -> Vec<&str> {
        self.rows.iter().map(|r| r.id.as_str()).collect()
    }
}

/// The source the transport code gets back.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SourceKind {
    /// One OpenMC source per cell (`export-openmc-mesh`).
    PerCell,
    /// The banded source (`export-r2s`), converted for one code (`export-source`).
    Banded,
}

/// The code the banded source is written for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Code {
    Openmc,
    Mcnp,
    Serpent,
    Alara,
}

impl Code {
    pub const ALL: [Code; 4] = [Code::Openmc, Code::Mcnp, Code::Serpent, Code::Alara];

    pub fn label(self) -> &'static str {
        match self {
            Code::Openmc => "OpenMC (XML)",
            Code::Mcnp => "MCNP (SDEF)",
            Code::Serpent => "Serpent",
            Code::Alara => "ALARA",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Code::Openmc => "openmc",
            Code::Mcnp => "mcnp",
            Code::Serpent => "serpent",
            Code::Alara => "alara",
        }
    }
}

/// A clearance limit of the facility check.
#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    pub name: String,
    pub response: String,
    pub value: f64,
    pub at_most: bool,
}

/// A named group of cells the facility check gives one verdict.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Component {
    pub name: String,
    pub cells: String,
}

/// The source the page wrote: the files, and the banded source read back for its table.
pub struct Written {
    pub files: Vec<PathBuf>,
    pub banded: Option<Value>,
}

pub struct MeshState {
    pub format: FluxFormat,
    pub source: Option<PathBuf>,
    pub tally: u64,
    pub source_rate: f64,
    pub groups: Option<PathBuf>,
    pub flux: Option<Flux>,
    /// The form is open to bring in a different flux.
    pub change_flux: bool,
    pub bands: bool,
    pub threads: usize,
    pub mesh: Option<MeshRun>,
    /// A mesh run that stopped before its last cell, in this folder; it can resume.
    pub unfinished: Option<PathBuf>,
    /// The step the table and the source read (zero-based).
    pub step: usize,
    pub kind: SourceKind,
    pub code: Code,
    pub joint: bool,
    pub written: Option<Written>,
    pub limits: Vec<Limit>,
    pub components: Vec<Component>,
    /// The step the limits apply at (zero-based); `None` applies them at every step.
    pub twin_step: Option<usize>,
    pub twin: Option<Value>,
}

impl Default for MeshState {
    fn default() -> Self {
        Self {
            format: FluxFormat::Openmc,
            source: None,
            tally: 1,
            source_rate: 0.,
            groups: None,
            flux: None,
            change_flux: false,
            bands: true,
            threads: 2,
            mesh: None,
            unfinished: None,
            step: 0,
            kind: SourceKind::Banded,
            code: Code::Openmc,
            joint: false,
            written: None,
            limits: Vec::new(),
            components: Vec::new(),
            twin_step: None,
            twin: None,
        }
    }
}

/// What the page must do after the form was drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum MeshAction {
    None,
    PickSource,
    PickGroups,
    Import,
    Activate,
    Resume,
    OpenMesh,
    OpenCell(String),
    WriteSource,
    SaveSource,
    Check,
    OpenData,
}
