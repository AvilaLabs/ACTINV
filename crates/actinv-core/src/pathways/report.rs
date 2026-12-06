//! The pathway report types serialised into the result.

use super::*;

// ---- report ------------------------------------------------------------------------------------------------

fn is_zero(n: &usize) -> bool {
    *n == 0
}

fn is_false(flag: &bool) -> bool {
    !*flag
}

/// One route from a source to a target: the nuclides and edges along it, its atoms per gram and
/// share of the target's inventory, and, for loop walks, the gain and the loop-erased path.
#[derive(Debug, Serialize)]
pub struct PathRoute {
    pub source: String,
    pub nuclides: Vec<String>,
    pub edges: Vec<String>,
    /// Atoms g^-1 at the final step carried by this route.
    pub atoms_per_g: f64,
    /// Share of the target's real-run inventory.
    pub fraction: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub atoms_per_g_by_step: Option<Vec<f64>>,
    pub is_loop: bool,
    /// Loop walks only: the contribution relative to the loop-erased path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loop_gain: Option<f64>,
    /// Loop walks only: the loop-erased path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_path: Option<Vec<String>>,
}

/// Routes grouped by their edge types: the edge-type string, the route count, and the summed atoms
/// per gram and fraction.
#[derive(Debug, Serialize)]
pub struct GenericPath {
    /// Space-separated edge types from source to target, for example `(n,g) b-`.
    pub edge_types: String,
    pub n_paths: usize,
    pub atoms_per_g: f64,
    pub fraction: f64,
}

/// One target's pathway result: its inventory, the reported routes and what they explain, the
/// residual, the cap and truncation counts, and the routes grouped by edge types.
#[derive(Debug, Serialize)]
pub struct TargetPaths {
    pub target: String,
    /// The real run's final-step inventory of the target.
    pub total_atoms_per_g: f64,
    /// Sum of the reported routes.
    pub paths_atoms_per_g: f64,
    /// `total - paths`: the part of the inventory no reported route explains.
    pub residual_atoms_per_g: f64,
    pub residual_fraction: f64,
    pub explained_fraction: f64,
    /// Portion of `paths_atoms_per_g` carried by loop walks.
    pub loop_atoms_per_g: f64,
    /// Routes that passed the floors but fell outside `max_paths`.
    pub paths_dropped_by_cap: usize,
    /// Candidate routes of this target beyond `8 * max_paths` that were never integrated (smallest upper
    /// bound dropped first). Omitted when none.
    #[serde(skip_serializing_if = "is_zero")]
    pub candidates_dropped_by_cap: usize,
    /// The route search for this target ran out of budget, so routes may be missing. Omitted when it did not.
    #[serde(skip_serializing_if = "is_false")]
    pub search_truncated: bool,
    /// Sources whose search tree for this target was cut short by the budget. Omitted when none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub truncated_sources: Vec<String>,
    pub paths: Vec<PathRoute>,
    pub generic: Vec<GenericPath>,
}

/// The pathway analysis document: schema, method, options, sources, search counts, notes, and the
/// result for each target.
#[derive(Debug, Serialize)]
pub struct PathwayReport {
    pub schema: &'static str,
    pub method: &'static str,
    pub options: PathwayOptions,
    pub sources: Vec<String>,
    pub explored_walks: usize,
    pub routes_integrated: usize,
    pub candidates_dropped_by_cap: usize,
    pub search_truncated: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    pub targets: Vec<TargetPaths>,
}
