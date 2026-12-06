//! The `actinv-study-1` document: schema constants, the study, grid, comparison
//! and robustness/refinement blocks as they are written in JSON, and their validation.

use super::cases::CASE_ID_SEPARATOR;
use super::sampling::validate_channels;
use crate::spec::{parse_duration, DecayRef, LibraryRef, Options, Step};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Schema tag of a study document.
pub const STUDY_SCHEMA: &str = "actinv-study-1";
/// Schema tag of a study record.
pub const RECORD_SCHEMA: &str = "actinv-study-record-1";
/// Hard population cap for this schema version: keeps a single study bounded
/// and resumable. Named refusal, never truncation.
pub const MAX_CASES: usize = 1024;
/// Responses the study layer may extract: exactly the set qualified for
/// ACT-STUDY-01 at the P27 G0 freeze.
pub const QUALIFIED_RESPONSES: &[&str] = &[
    "total_activity_bq_per_g",
    "decay_heat_w_per_g",
    "photon_source_per_group",
    "inventory_per_nuclide",
    "total_atoms_per_g",
];
/// The qualified responses carrying one value per time point. Robustness
/// statistics and comparison rules are defined only on these; the other two
/// qualified responses are per-group and per-nuclide arrays.
pub const SCALAR_RESPONSES: &[&str] = &[
    "total_activity_bq_per_g",
    "decay_heat_w_per_g",
    "total_atoms_per_g",
];
/// Per-case robustness draw cap: every draw is a full solve plus two files,
/// and each enabled channel is drawn again for attribution. Named refusal.
pub const MAX_ROBUSTNESS_SAMPLES: u32 = 4096;

/// The axes along which a comparison's cases may differ.
pub const AXES: &[&str] = &["material", "spectrum", "schedule"];
/// The decision-rule kinds a study accepts.
pub const RULE_KINDS: &[&str] = &[
    "within_rel",
    "max_rel",
    "min_rel",
    "ratio_band",
    "rank_equal",
];

const UNQUALIFIED_FAMILIES: &[(&str, &str, &str)] = &[("spatial_handoff", "ACT-SOURCE-01", "P32")];

/// An `actinv-study-1` document: its ids, optional template, library and decay references, case
/// grid, cooling times in seconds, responses, and the optional comparison, refinement and
/// robustness blocks.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Study {
    pub study: String,
    pub study_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub template: Option<TemplateRef>,
    pub library: LibraryRef,
    #[serde(default)]
    pub decay: DecayRef,
    pub cases: CasesGrid,
    /// absolute post-shutdown times appended as flux-0 schedule steps
    #[serde(default)]
    pub cooling_times_s: Vec<f64>,
    #[serde(default)]
    pub responses: Vec<String>,
    #[serde(default)]
    pub comparison: Option<Comparison>,
    #[serde(default)]
    pub options: Options,
    /// ACT-REFINE-01 (qualified by P29): per-(response, time) numerical
    /// criteria discharged against a reference solve with per-component
    /// error accounting.
    #[serde(default)]
    pub refinement: Option<Refinement>,
    /// ACT-ROBUST-01 (qualified by P30): nonlinear input sampling against
    /// the nominal case — correlated MF=33 cross-section draws, flux
    /// normalization and composition channels.
    #[serde(default)]
    pub robustness: Option<Robustness>,
    // Families not yet qualified: accepted by the schema, refused at
    // validation with `family_not_qualified` naming the delivering phase.
    #[serde(default)]
    pub spatial_handoff: Option<Value>,
}

/// Sampling channels for ACT-ROBUST-01.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RobustChannels {
    /// correlated draws on the spectrum-collapsed MF=33 covariance over
    /// active library rows (requires `robustness.covariance`).
    #[serde(default)]
    pub cross_section_mf33: bool,
    /// relative std on the total flux normalization, applied to every
    /// schedule step; draws are mean-preserving lognormal factors
    /// (positive by construction).
    #[serde(default)]
    pub flux_rel_std: f64,
    /// per-element relative stds on the wt_percent composition; draws are
    /// mean-preserving lognormal factors renormalized to the declared
    /// total.
    #[serde(default)]
    pub composition_rel_std: BTreeMap<String, f64>,
    /// mean-preserving lognormal draws on every radioactive nuclide's
    /// decay constant; each nuclide's relative sigma is its declared
    /// `d_half_life / half_life` from the decay archives (P43). A
    /// radioactive nuclide with no declared uncertainty carries factor
    /// 1.0 and is reported as an uncovered input.
    #[serde(default)]
    pub decay_constants: bool,
    /// mean-preserving lognormal draws on the effective independent
    /// fission yields of every material declaring `fission_yields`;
    /// each pair's relative sigma is its declared `sigma_yield / yield`
    /// (P43). A pair with no declared uncertainty — or a zero yield —
    /// carries factor 1.0 and is reported as an uncovered input.
    #[serde(default)]
    pub fission_yields: bool,
}

impl RobustChannels {
    /// Names of the channels that perturb anything, in declaration order.
    pub fn enabled_names(&self) -> Vec<&'static str> {
        [
            ("cross_section_mf33", self.cross_section_mf33),
            ("flux_rel_std", self.flux_rel_std > 0.0),
            ("composition_rel_std", !self.composition_rel_std.is_empty()),
            ("decay_constants", self.decay_constants),
            ("fission_yields", self.fission_yields),
        ]
        .into_iter()
        .filter_map(|(name, on)| on.then_some(name))
        .collect()
    }
}

/// ACT-ROBUST-01 block: sample count, seed, channels, responses.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Robustness {
    /// number of perturbed solves per case (>= 2)
    pub samples: u32,
    /// fixed PRNG seed; repeatability only, not convergence evidence
    pub seed: u64,
    #[serde(default)]
    pub channels: RobustChannels,
    /// covariance sidecar {path, sha256} for cross_section_mf33
    #[serde(default)]
    pub covariance: Option<LibraryRef>,
    /// qualified responses collected from every sample
    pub responses: Vec<String>,
    /// optional cap on total perturbed runs per case
    #[serde(default)]
    pub resource_limit_runs: Option<u32>,
    /// run the first-order local propagation comparison after sampling
    /// (P11 vs sampled spread). Its tangent system scales with the
    /// chain's active reaction rows, so on wide fission chains the
    /// comparison can cost more than the whole campaign; campaigns may
    /// switch it off — the mechanics gate still demonstrates it.
    #[serde(default = "default_true")]
    pub first_order_comparison: bool,
    /// opt-in Monte Carlo output tables: per-response distribution,
    /// input-output and response-response correlations, convergence.
    /// Absent: the record carries none of these keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub statistics: Option<SamplingStatistics>,
}

/// `robustness.statistics`: options for the opt-in sampling output tables.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SamplingStatistics {
    /// percentiles in [0, 100], exact order statistics (nearest rank)
    #[serde(default = "default_stat_percentiles")]
    pub percentiles: Vec<f64>,
    /// fixed-width histogram bin count; 0 omits the histogram
    #[serde(default)]
    pub histogram_bins: u32,
    /// parameters kept per response in the input-output table; 0 omits it
    #[serde(default = "default_correlation_top")]
    pub correlation_top: u32,
    /// bootstrap resamples for the std and percentile standard errors;
    /// 0 omits the convergence diagnostic
    #[serde(default = "default_bootstrap_resamples")]
    pub bootstrap_resamples: u32,
}

/// The most histogram bins a study may request.
pub const MAX_STAT_HISTOGRAM_BINS: u32 = 1000;
/// The most input-output correlation parameters a study may keep per response.
pub const MAX_STAT_CORRELATION_TOP: u32 = 1000;
/// The most bootstrap resamples a study may request.
pub const MAX_STAT_BOOTSTRAP_RESAMPLES: u32 = 2000;

fn default_stat_percentiles() -> Vec<f64> {
    crate::sample_stats::DEFAULT_PERCENTILES.to_vec()
}
fn default_correlation_top() -> u32 {
    10
}
fn default_bootstrap_resamples() -> u32 {
    200
}

/// One user-declared numerical criterion on a response at a cooling time.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Criterion {
    /// one of QUALIFIED_RESPONSES
    pub response: String,
    /// cooling time (s) the criterion applies to; 0 = shutdown
    pub time_s: f64,
    /// relative bound; applied when |reference| >= abs scale
    #[serde(default)]
    pub rel: Option<f64>,
    /// absolute bound; applied when |reference| < abs scale
    #[serde(default)]
    pub abs: Option<f64>,
}

/// ACT-REFINE-01 block: criteria + a declared escalation resource limit.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Refinement {
    pub criteria: Vec<Criterion>,
    /// maximum escalation ladder steps per case (P29 resource limit)
    #[serde(default = "default_resource_limit")]
    pub resource_limit_runs: u32,
}

fn default_true() -> bool {
    true
}
fn default_resource_limit() -> u32 {
    4
}

/// A template reference: the template id and version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateRef {
    pub id: String,
    #[serde(default = "template_v1")]
    pub version: u32,
}

fn template_v1() -> u32 {
    1
}

/// The grid of materials, spectra and schedules whose combinations are the study's cases.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CasesGrid {
    pub materials: Vec<StudyMaterial>,
    pub spectra: Vec<StudySpectrum>,
    pub schedules: Vec<StudySchedule>,
}

/// One material of the grid: name, optional mass in grams, weight-percent composition, and fission
/// yields.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudyMaterial {
    pub name: String,
    #[serde(default)]
    pub mass_g: Option<f64>,
    /// weight-percent composition (v1 fixes the wt_percent basis)
    pub composition: BTreeMap<String, f64>,
    /// per-material fission-yield declaration, propagated verbatim into
    /// the case spec (P43). Non-fissile materials leave it absent.
    #[serde(default)]
    pub fission_yields: crate::spec::FissionYieldOptions,
}

/// One spectrum of the grid: a name and either a spec reference, a flux file, or inline group
/// fluxes, with structure and boundaries.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudySpectrum {
    pub name: String,
    /// take the spectrum block from an existing `actinv-spec-1` file
    #[serde(default)]
    pub spec_ref: Option<String>,
    /// whitespace-separated group fluxes on disk, resolved against the
    /// study file's directory
    #[serde(default)]
    pub flux_file: Option<String>,
    /// inline group fluxes
    #[serde(default)]
    pub flux_per_group: Option<Vec<f64>>,
    #[serde(default = "fispact_709")]
    pub structure: String,
    #[serde(default)]
    pub descending: bool,
    #[serde(default)]
    pub total: Option<f64>,
    #[serde(default)]
    pub boundaries_eV: Option<Vec<f64>>,
}

fn fispact_709() -> String {
    "fispact-709".into()
}

/// One schedule of the grid: a name and its irradiation steps.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudySchedule {
    pub name: String,
    /// irradiation step(s); cooling steps are appended from
    /// `cooling_times_s`
    pub steps: Vec<Step>,
}

/// A comparison: the axes cases may differ along and the decision rules applied to each slice.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    /// axes along which cases may differ inside a comparison slice; each in
    /// {material, spectrum, schedule}
    pub axes: Vec<String>,
    pub decision_rules: Vec<DecisionRule>,
}

/// A decision rule: id, kind, response and the bound, band, expected order or times its kind uses.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecisionRule {
    pub id: String,
    /// bounded vocabulary frozen at G0
    pub kind: String,
    pub response: String,
    /// relative bound for within_rel / max_rel / min_rel
    #[serde(default)]
    pub bound: Option<f64>,
    /// [lo, hi] ratio bound for ratio_band
    #[serde(default)]
    pub band: Option<[f64; 2]>,
    /// expected rank order of case ids for rank_equal
    #[serde(default)]
    pub expected_order: Option<Vec<String>>,
    /// optional restriction to declared cooling times (seconds); when
    /// absent the rule evaluates at every shared time key
    #[serde(default)]
    pub times_s: Option<Vec<f64>>,
}

impl Study {
    /// Parses a study from JSON and validates it, returning the reason when it fails.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let study: Self = serde_json::from_str(text).map_err(|e| format!("study parse: {e}"))?;
        study.validate()?;
        Ok(study)
    }

    /// Schema + scope validation: every refusal is named, nothing
    /// unqualified is silently skipped.
    pub fn validate(&self) -> Result<(), String> {
        if self.study != STUDY_SCHEMA {
            return Err(format!(
                "unsupported study version '{}': this release accepts \
                 [{STUDY_SCHEMA}]",
                self.study
            ));
        }
        if self.spatial_handoff.is_some() {
            return Err(family_err("spatial_handoff"));
        }
        if let Some(rf) = &self.refinement {
            if rf.criteria.is_empty() {
                return Err("refinement.criteria must be non-empty".into());
            }
        }
        if let Some(rb) = &self.robustness {
            if rb.samples < 2 {
                return Err("robustness.samples must be >= 2".into());
            }
            if rb.samples > MAX_ROBUSTNESS_SAMPLES {
                return Err(format!(
                    "robustness_too_large: {} samples exceeds the \
                     {MAX_ROBUSTNESS_SAMPLES} cap",
                    rb.samples
                ));
            }
            if rb.responses.is_empty() {
                return Err("robustness.responses must be non-empty".into());
            }
            for response in &rb.responses {
                if !QUALIFIED_RESPONSES.contains(&response.as_str()) {
                    return Err(format!(
                        "robustness response '{response}' is not qualified \
                         (family_not_qualified)"
                    ));
                }
                if !SCALAR_RESPONSES.contains(&response.as_str()) {
                    return Err(format!(
                        "robustness response '{response}' is array-valued; \
                         sample statistics are defined for {SCALAR_RESPONSES:?}"
                    ));
                }
            }
            validate_channels(
                &rb.channels,
                rb.covariance.as_ref(),
                self.cases
                    .materials
                    .iter()
                    .any(|m| !m.fission_yields.files.is_empty()),
                "robustness",
            )?;
            if let Some(st) = &rb.statistics {
                if st.percentiles.iter().any(|p| !(0.0..=100.0).contains(p)) {
                    return Err("robustness.statistics.percentiles must be in [0, 100]".into());
                }
                if st.histogram_bins > MAX_STAT_HISTOGRAM_BINS {
                    return Err(format!(
                        "robustness.statistics.histogram_bins must be <= \
                         {MAX_STAT_HISTOGRAM_BINS}"
                    ));
                }
                if st.correlation_top > MAX_STAT_CORRELATION_TOP {
                    return Err(format!(
                        "robustness.statistics.correlation_top must be <= \
                         {MAX_STAT_CORRELATION_TOP}"
                    ));
                }
                if st.bootstrap_resamples == 1
                    || st.bootstrap_resamples > MAX_STAT_BOOTSTRAP_RESAMPLES
                {
                    return Err(format!(
                        "robustness.statistics.bootstrap_resamples must be 0 or in \
                         2..={MAX_STAT_BOOTSTRAP_RESAMPLES}"
                    ));
                }
            }
        }
        if let Some(rf) = &self.refinement {
            for c in &rf.criteria {
                if !QUALIFIED_RESPONSES.contains(&c.response.as_str()) {
                    return Err(format!(
                        "refinement criterion response '{}' is not \
                         qualified (family_not_qualified)",
                        c.response
                    ));
                }
                if !c.time_s.is_finite() || c.time_s < 0.0 {
                    return Err(format!(
                        "refinement criterion time_s {} must be finite \
                         >= 0",
                        c.time_s
                    ));
                }
                if c.rel.is_none() && c.abs.is_none() {
                    return Err(format!(
                        "refinement criterion {}@{} requires rel or abs",
                        c.response, c.time_s
                    ));
                }
                for (kind, b) in [("rel", c.rel), ("abs", c.abs)] {
                    if let Some(b) = b {
                        if !(b.is_finite() && b >= 0.0) {
                            return Err(format!(
                                "refinement criterion {kind} bound must \
                                 be finite >= 0"
                            ));
                        }
                    }
                }
            }
        }
        if self.study_id.is_empty() {
            return Err("study_id must be non-empty".into());
        }
        if self.cases.materials.is_empty()
            || self.cases.spectra.is_empty()
            || self.cases.schedules.is_empty()
        {
            return Err("cases grid requires nonempty materials, spectra and \
                        schedules"
                .into());
        }
        for (label, names) in [
            (
                "material",
                self.cases
                    .materials
                    .iter()
                    .map(|x| x.name.as_str())
                    .collect::<Vec<_>>(),
            ),
            (
                "spectrum",
                self.cases.spectra.iter().map(|x| x.name.as_str()).collect(),
            ),
            (
                "schedule",
                self.cases
                    .schedules
                    .iter()
                    .map(|x| x.name.as_str())
                    .collect(),
            ),
        ] {
            let mut seen = std::collections::HashSet::new();
            for n in names {
                if !seen.insert(n) {
                    return Err(format!("duplicate_{label} '{n}'"));
                }
            }
        }
        for m in &self.cases.materials {
            check_name("material", &m.name)?;
            if m.composition.is_empty() {
                return Err(format!("material '{}': empty composition", m.name));
            }
            if let Some(mass) = m.mass_g {
                if !(mass > 0.0 && mass.is_finite()) {
                    return Err(format!(
                        "material '{}': mass_g must be a positive finite \
                         number",
                        m.name
                    ));
                }
            }
        }
        for s in &self.cases.spectra {
            check_name("spectrum", &s.name)?;
            let forms = u8::from(s.spec_ref.is_some())
                + u8::from(s.flux_file.is_some())
                + u8::from(s.flux_per_group.is_some());
            if forms != 1 {
                return Err(format!(
                    "spectrum '{}': exactly one of spec_ref, flux_file, \
                     flux_per_group is required",
                    s.name
                ));
            }
        }
        for s in &self.cases.schedules {
            check_name("schedule", &s.name)?;
            if s.steps.is_empty() {
                return Err(format!("schedule '{}': no steps", s.name));
            }
            for step in &s.steps {
                // The study schema's step object has no spectrum; the shared
                // spec Step type would otherwise accept one silently.
                if step.spectrum.is_some() {
                    return Err(format!(
                        "schedule '{}': per-step spectrum is not part of \
                         actinv-study-1",
                        s.name
                    ));
                }
                if step.library.is_some() || step.projectile.is_some() {
                    return Err(format!(
                        "schedule '{}': per-step library is not part of \
                         actinv-study-1",
                        s.name
                    ));
                }
                if step.is_power_driven() {
                    return Err(format!(
                        "schedule '{}': power-driven steps are not part of actinv-study-1",
                        s.name
                    ));
                }
                parse_duration(&step.dt).map_err(|e| format!("schedule '{}': {e}", s.name))?;
                if step.wall_loading_MW_m2.is_some() || step.partition.is_some() {
                    return Err(format!(
                        "schedule '{}': wall_loading_MW_m2 and partition are not part of \
                         actinv-study-1",
                        s.name
                    ));
                }
                if !step.flux.is_finite() || step.flux < 0.0 {
                    return Err(format!(
                        "schedule '{}': flux must be a finite non-negative \
                         multiplier",
                        s.name
                    ));
                }
            }
        }
        for (i, &t) in self.cooling_times_s.iter().enumerate() {
            if !(t.is_finite() && t >= 0.0) {
                return Err("cooling_times_s entries must be finite non-negative".into());
            }
            if i > 0 && t <= self.cooling_times_s[i - 1] {
                return Err("cooling_times_s must be strictly increasing".into());
            }
        }
        for r in &self.responses {
            if !QUALIFIED_RESPONSES.contains(&r.as_str()) {
                return Err(format!(
                    "response '{r}' is not in the qualified set \
                     {QUALIFIED_RESPONSES:?} (family_not_qualified)"
                ));
            }
        }
        let n = self.cases.materials.len() * self.cases.spectra.len() * self.cases.schedules.len();
        if n > MAX_CASES {
            return Err(format!(
                "study_too_large: {n} cases exceeds the {MAX_CASES} cap"
            ));
        }
        if let Some(c) = &self.comparison {
            for a in &c.axes {
                if !AXES.contains(&a.as_str()) {
                    return Err(format!("comparison axis '{a}' not in {AXES:?}"));
                }
            }
            if c.decision_rules.is_empty() {
                return Err("comparison declares axes but no decision_rules".into());
            }
            for r in &c.decision_rules {
                validate_rule(r)?;
            }
        }
        Ok(())
    }
}

fn family_err(field: &str) -> String {
    for (f, family, phase) in UNQUALIFIED_FAMILIES {
        if *f == field {
            return format!(
                "family_not_qualified: {family} (field '{field}') is \
                 delivered by {phase}; this release supports ACT-STUDY-01 \
                 and ACT-COMPARE-01 only"
            );
        }
    }
    format!("family_not_qualified: '{field}'")
}

fn validate_rule(r: &DecisionRule) -> Result<(), String> {
    if !RULE_KINDS.contains(&r.kind.as_str()) {
        return Err(format!(
            "decision rule kind '{}' not in {RULE_KINDS:?}",
            r.kind
        ));
    }
    if !QUALIFIED_RESPONSES.contains(&r.response.as_str()) {
        return Err(format!(
            "decision rule '{}' response '{}' is not qualified",
            r.id, r.response
        ));
    }
    if !SCALAR_RESPONSES.contains(&r.response.as_str()) {
        return Err(format!(
            "decision rule '{}' response '{}' is array-valued; comparisons \
             use a scalar response {SCALAR_RESPONSES:?}",
            r.id, r.response
        ));
    }
    match r.kind.as_str() {
        "within_rel" | "max_rel" | "min_rel" => {
            let b = r
                .bound
                .ok_or_else(|| format!("rule '{}' requires bound", r.id))?;
            if !(b.is_finite() && b >= 0.0) {
                return Err(format!("rule '{}' bound must be finite >= 0", r.id));
            }
        }
        "ratio_band" => {
            let b = r
                .band
                .ok_or_else(|| format!("rule '{}' requires band", r.id))?;
            if !(b[0].is_finite() && b[1].is_finite() && b[0] > 0.0 && b[0] <= b[1]) {
                return Err(format!("rule '{}' band must satisfy 0 < lo <= hi", r.id));
            }
        }
        "rank_equal" if r.expected_order.is_none() => {
            return Err(format!("rule '{}' requires expected_order", r.id));
        }
        _ => {}
    }
    if let Some(ts) = &r.times_s {
        if ts.is_empty() || ts.iter().any(|t| !(t.is_finite() && *t >= 0.0)) {
            return Err(format!(
                "rule '{}' times_s must be nonempty and nonnegative",
                r.id
            ));
        }
    }
    Ok(())
}

fn check_name(kind: &str, name: &str) -> Result<(), String> {
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err(format!(
            "{kind} name '{name}' must be nonempty ASCII [a-zA-Z0-9_.-]"
        ));
    }
    // `__` joins the three names into a case id; allowing it in a name makes
    // the split ambiguous (two cases could share one id and one spec file).
    if name.contains(CASE_ID_SEPARATOR) {
        return Err(format!(
            "{kind} name '{name}' must not contain '{CASE_ID_SEPARATOR}', the \
             case-id separator"
        ));
    }
    Ok(())
}
