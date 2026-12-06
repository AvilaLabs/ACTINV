//! The optimize spec: schema, axes, objectives, constraints, optimizer settings, and spec loading and validation.

use serde::Deserialize;
use std::path::Path;

/// Schema tag of optimize specs.
pub const OPT_SCHEMA: &str = "actinv-optimize-1";
/// The most solver evaluations one optimize run may request.
pub const MAX_EVALS: usize = 64;
pub(super) const TIME_REL_TOL: f64 = 1e-3;
pub(super) const TINY: f64 = 1e-300;

/// An `actinv-optimize-1` spec: a base spec path, the design axes, the objective and its constraints.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptimizeSpec {
    pub schema: String,
    pub base_spec: String,
    pub design_axes: Vec<Axis>,
    pub objective: Objective,
    /// P67: additional objectives measured on every candidate's solve
    /// (free — same run) and used to emit the certified Pareto frontier
    /// over the feasible set. ≥2 entries required when present; names
    /// `"{response}@{time_s}"` must be unique.
    #[serde(default)]
    pub objectives: Vec<Objective>,
    #[serde(default)]
    pub constraints: Vec<Constraint>,
    pub optimizer: OptimizerCfg,
}

/// A design axis the optimizer varies within `bounds`.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Axis {
    /// The weight fraction of one element.
    CompositionFraction { element: String, bounds: [f64; 2] },
    /// A scale factor on the flux.
    FluxScale { bounds: [f64; 2] },
    /// The duration of one schedule step.
    StepDt { step: usize, bounds: [f64; 2] },
}

impl Axis {
    pub(crate) fn bounds(&self) -> [f64; 2] {
        match self {
            Self::CompositionFraction { bounds, .. }
            | Self::FluxScale { bounds }
            | Self::StepDt { bounds, .. } => *bounds,
        }
    }
}

/// Edge selector for an objective or constraint. `nominal` is the computed
/// value; `normal_*` and `conservative_*` select the propagated-band edges
/// produced by the spec's `uncertainty` block at its declared confidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    /// The nominal response value.
    Nominal,
    /// The lower edge of the normal band.
    NormalLower,
    /// The upper edge of the normal band.
    NormalUpper,
    /// The lower edge of the conservative band.
    ConservativeLower,
    /// The upper edge of the conservative band.
    ConservativeUpper,
}

/// The quantity to optimize: a response at `time_s`, read at a band `edge`, in the stated `direction` (min or max).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Objective {
    pub response: String,
    pub time_s: f64,
    #[serde(default = "edge_nominal")]
    pub edge: Edge,
    pub direction: String,
}

pub(crate) fn edge_nominal() -> Edge {
    Edge::Nominal
}

/// Stable ledger key for a named objective: `"{response}@{time_s}"`.
pub(super) fn objective_name(o: &Objective) -> String {
    format!("{}@{}", o.response, o.time_s)
}

fn constraint_response() -> String {
    "response".into()
}

/// One optimize constraint: a named response edge, or a bound on a design-axis value.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Constraint {
    pub name: String,
    /// "response" (default): evaluate a solver response edge at a time.
    /// "axis": bound a design-axis value directly — evaluated on the
    /// parameter vector before solving; a violation is ledgered
    /// `infeasible_by_axis` and never consumes a solver run.
    #[serde(default = "constraint_response")]
    pub kind: String,
    /// Required for kind="response".
    #[serde(default)]
    pub response: Option<String>,
    #[serde(default)]
    pub time_s: f64,
    #[serde(default = "edge_nominal")]
    pub edge: Edge,
    /// Required for kind="axis": index into `design_axes`.
    #[serde(default)]
    pub axis: Option<usize>,
    pub sense: String,
    pub limit: f64,
}

/// The optimizer settings: algorithm, seed and the numbers of initial and refinement points.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptimizerCfg {
    pub algorithm: String,
    pub seed: u64,
    pub init_points: usize,
    pub refine_points: usize,
    #[serde(default = "default_refine_fraction")]
    pub refine_step_fraction: f64,
    /// P73: per-candidate band-cost early exit — evaluate the candidate on
    /// a certified screened solve first. The screen certificate widens
    /// every emitted response edge by the dropped-state bound, so a
    /// constraint certified on the screened record is provably satisfied;
    /// only candidates the bound cannot certify pay for the full solve.
    /// Recorded prescreened outcomes carry certified-edge margins and are
    /// ledgered with `prescreen.tier = "screened"`.
    #[serde(default)]
    pub prescreen: bool,
    /// Screen floor for the prescreened solve. The dropped-state bound
    /// scales with this value — too large and the certified edge is
    /// swamped (the prescreen then always defers to the full solve).
    /// Default: material-relative — 1e-24 × the spec's declared
    /// composition total, falling back to 1e-1 atoms/g only when the
    /// composition cannot be summed.
    #[serde(default)]
    pub prescreen_bmin_atoms_per_g: Option<f64>,
    /// Path to an `actinv-surrogate-1` artifact fitted over the same
    /// design axes. When set, every candidate first evaluates through
    /// the surrogate's certified band (ŷ ± ε_cert); candidates whose
    /// constraints are all certified-feasible skip the solver entirely.
    /// Axis identity is verified positionally against `design_axes`.
    /// A surrogate that cannot certify falls through to the prescreen/
    /// full-solve tiers.
    #[serde(default)]
    pub surrogate: Option<String>,
}

/// Prescreen floor fallback — the same conservative screen depth the
/// workbench's certified-screening tier uses; applies only when the
/// spec's composition cannot be summed to a material-relative floor.
pub(super) const PRESCREEN_BMIN: f64 = 1e-1;

fn default_refine_fraction() -> f64 {
    0.25
}

/// Reads and validates the optimize spec at `path`.
pub fn load_optimize_spec(path: &Path) -> Result<OptimizeSpec, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let spec: OptimizeSpec =
        serde_json::from_str(&text).map_err(|e| format!("cannot parse {}: {e}", path.display()))?;
    spec.validate()?;
    Ok(spec)
}

impl OptimizeSpec {
    pub(super) fn validate(&self) -> Result<(), String> {
        if self.schema != OPT_SCHEMA {
            return Err(format!("schema must be '{OPT_SCHEMA}'"));
        }
        if self.design_axes.is_empty() || self.design_axes.len() > 6 {
            return Err("design_axes needs 1..=6 entries".into());
        }
        for (i, a) in self.design_axes.iter().enumerate() {
            let [lo, hi] = a.bounds();
            if !lo.is_finite() || !hi.is_finite() || lo >= hi {
                return Err(format!("axis {i} bounds must satisfy lo < hi"));
            }
        }
        if !matches!(
            self.optimizer.algorithm.as_str(),
            "lhs_coordinate" | "lhs_corners_coordinate"
        ) {
            return Err(format!(
                "unknown optimizer algorithm '{}'",
                self.optimizer.algorithm
            ));
        }
        let total = self.optimizer.init_points + self.optimizer.refine_points;
        if self.optimizer.init_points == 0 || total == 0 || total > MAX_EVALS {
            return Err(format!(
                "optimizer budget must be 1..={MAX_EVALS} evaluations"
            ));
        }
        if !matches!(self.objective.direction.as_str(), "min" | "max") {
            return Err("objective.direction must be 'min' or 'max'".into());
        }
        if self.objective.response == "activity:*" {
            return Err("activity:* cannot be an objective".into());
        }
        if !self.objectives.is_empty() {
            if self.objectives.len() < 2 {
                return Err("objectives needs >=2 entries when present".into());
            }
            let mut names = std::collections::BTreeSet::new();
            for (i, o) in self.objectives.iter().enumerate() {
                if !matches!(o.direction.as_str(), "min" | "max") {
                    return Err(format!("objectives[{i}].direction must be 'min' or 'max'"));
                }
                if o.response == "activity:*" {
                    return Err(format!(
                        "objectives[{i}]: activity:* cannot be an objective"
                    ));
                }
                if !names.insert(objective_name(o)) {
                    return Err(format!(
                        "objectives[{i}] duplicates the name '{}'",
                        objective_name(o)
                    ));
                }
            }
        }
        for c in &self.constraints {
            if c.name.is_empty() {
                return Err("constraint name must be nonempty".into());
            }
            if !matches!(c.sense.as_str(), "le" | "ge") {
                return Err(format!(
                    "constraint '{}' sense must be 'le' or 'ge'",
                    c.name
                ));
            }
            match c.kind.as_str() {
                "axis" => {
                    let ok = c.axis.map(|i| i < self.design_axes.len()).unwrap_or(false);
                    if !ok {
                        return Err(format!(
                            "constraint '{}': axis index required and must be < design_axes.len()",
                            c.name
                        ));
                    }
                }
                "response" => {
                    if c.response.as_deref() == Some("activity:*") {
                        return Err(format!(
                            "constraint '{}': activity:* cannot be constrained",
                            c.name
                        ));
                    }
                    if c.response.is_none() {
                        return Err(format!("constraint '{}': response required", c.name));
                    }
                    if !c.time_s.is_finite() {
                        return Err(format!("constraint '{}': time_s must be finite", c.name));
                    }
                }
                other => return Err(format!("constraint '{}': unknown kind '{other}'", c.name)),
            }
            if !c.limit.is_finite() {
                return Err(format!("constraint '{}': limit must be finite", c.name));
            }
        }
        if !self.objective.time_s.is_finite() {
            return Err("objective.time_s must be finite".into());
        }
        Ok(())
    }
}

/// A mistyped nuclide must not read as "never produced" (0 Bq/g): that
/// would certify any `le` constraint on it. A valid name absent from the
/// step's activity map is a real zero, so only the spelling is checked.
pub(super) fn check_activity_response(response: &str) -> Result<(), String> {
    let Some(k) = response.strip_prefix("activity:") else {
        return Ok(());
    };
    match actinv_core::waste::normalize_nuclide_key(k) {
        Ok(canon) if canon == k => Ok(()),
        Ok(canon) => Err(format!(
            "response '{response}': nuclide '{k}' is not in ACTINV's canonical form; use '{canon}'"
        )),
        Err(e) => Err(format!("response '{response}': {e}")),
    }
}
