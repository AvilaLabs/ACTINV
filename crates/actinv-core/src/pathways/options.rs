//! The opt-in `pathways` spec section: its fields, defaults and validation.

use super::*;

/// Longest route a spec may ask for (edges). The dense exponential is O(depth^3) per step per route.
const MAX_DEPTH_LIMIT: usize = 64;

/// Opt-in `pathways` spec section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathwayOptions {
    /// Target nuclides; empty selects the dominant nuclides of the final step automatically.
    #[serde(default)]
    pub targets: Vec<String>,
    /// Source nuclides; empty selects every initial nuclide (and, in a run with a feed, `feed`).
    #[serde(default)]
    pub sources: Vec<String>,
    /// Maximum number of edges between a source and a target (FISPACT-II default 10).
    #[serde(default = "default_max_depth")]
    pub max_depth: usize,
    /// A route is kept when it carries at least this fraction of its target's inventory.
    #[serde(default = "default_path_floor")]
    pub path_floor: f64,
    /// A loop walk is kept when it raises its loop-erased path's contribution by at least this fraction.
    #[serde(default = "default_loop_floor")]
    pub loop_floor: f64,
    /// Cap on routes reported per target; the excess is dropped smallest first and lands in the residual.
    #[serde(default = "default_max_paths")]
    pub max_paths: usize,
    /// Ranking for automatic targets: `activity` or `heat` at the final step.
    #[serde(default = "default_rank_by")]
    pub rank_by: String,
    /// Number of automatic targets.
    #[serde(default = "default_top_targets")]
    pub top_targets: usize,
    /// Also report every route's atoms at the end of each schedule step.
    #[serde(default)]
    pub by_step: bool,
    /// P153: when nonempty, routes may pass through fission edges only from these parents. The inventory is
    /// unchanged; what other parents' fission products received is reported as unexplained in the closure.
    /// Empty (the default) places no restriction.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fission_parents: Vec<String>,
}

fn default_max_depth() -> usize {
    10
}
fn default_path_floor() -> f64 {
    0.005
}
fn default_loop_floor() -> f64 {
    0.01
}
fn default_max_paths() -> usize {
    100
}
fn default_rank_by() -> String {
    "activity".into()
}
fn default_top_targets() -> usize {
    10
}

impl Default for PathwayOptions {
    fn default() -> Self {
        Self {
            targets: Vec::new(),
            sources: Vec::new(),
            max_depth: default_max_depth(),
            path_floor: default_path_floor(),
            loop_floor: default_loop_floor(),
            max_paths: default_max_paths(),
            rank_by: default_rank_by(),
            top_targets: default_top_targets(),
            by_step: false,
            fission_parents: Vec::new(),
        }
    }
}

/// Canonical nuclide name of a spec nuclide spelling, the same naming the result inventory uses.
pub(super) fn nuclide_name(raw: &str, field: &str) -> Result<String, String> {
    match actinv_data::composition::material_key(raw)
        .map_err(|error| format!("pathways.{field} '{raw}': {error}"))?
    {
        MaterialKey::Nuclide { za, liso, .. } => Ok(name_of(za, liso)),
        _ => Err(format!(
            "pathways.{field} '{raw}' must be an explicit nuclide, e.g. 'Mn56'"
        )),
    }
}

/// A source is a nuclide or the literal `feed` (the schedule's declared feed).
pub(super) fn source_name(raw: &str) -> Result<String, String> {
    if raw == "feed" {
        Ok(raw.to_owned())
    } else {
        nuclide_name(raw, "sources")
    }
}

impl PathwayOptions {
    /// Checks the option ranges, returning the reason when one is out of range.
    pub fn validate(&self) -> Result<(), String> {
        if self.max_depth == 0 || self.max_depth > MAX_DEPTH_LIMIT {
            return Err(format!(
                "pathways.max_depth must be between 1 and {MAX_DEPTH_LIMIT}"
            ));
        }
        if !self.path_floor.is_finite() || self.path_floor <= 0.0 || self.path_floor > 1.0 {
            return Err("pathways.path_floor must be in (0, 1]".into());
        }
        if !self.loop_floor.is_finite() || !(0.0..=1.0).contains(&self.loop_floor) {
            return Err("pathways.loop_floor must be in [0, 1]".into());
        }
        if self.max_paths == 0 || self.max_paths > 100_000 {
            return Err("pathways.max_paths must be between 1 and 100000".into());
        }
        if self.top_targets == 0 || self.top_targets > 1000 {
            return Err("pathways.top_targets must be between 1 and 1000".into());
        }
        if self.rank_by != "activity" && self.rank_by != "heat" {
            return Err(format!(
                "pathways.rank_by must be 'activity' or 'heat', got '{}'",
                self.rank_by
            ));
        }
        for raw in &self.targets {
            nuclide_name(raw, "targets")?;
        }
        for raw in &self.sources {
            source_name(raw)?;
        }
        for raw in &self.fission_parents {
            nuclide_name(raw, "fission_parents")?;
        }
        Ok(())
    }

    /// The nuclides `fission_parents` names as `(ZA, LISO)`; `None` when the restriction is off.
    pub fn allowed_fission_parents(&self) -> Result<Option<BTreeSet<(i32, i32)>>, String> {
        if self.fission_parents.is_empty() {
            return Ok(None);
        }
        self.fission_parents
            .iter()
            .map(|raw| crate::spec::nuclide_key(raw, "pathways.fission_parents"))
            .collect::<Result<_, _>>()
            .map(Some)
    }
}
