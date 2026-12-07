//! The `uncertainty` section: which channels are sampled, how, and the tables it can reference.
use super::*;

/// The `uncertainty` section: the covariance and channels to sample, and how.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UncertaintyOptions {
    /// MF=33 cross-section covariance. Required unless `channels` is exactly
    /// `["flux"]` (P93 flux-only mode), in which case it may be omitted:
    /// then MF=33 is not propagated and the band is the flux channel alone.
    /// When present, MF=33 is propagated exactly as before regardless of
    /// what else `channels` requests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub covariance: Option<HashedFileRef>,
    #[serde(default)]
    pub responses: Vec<String>,
    /// Uncertainty channels propagated into the band. Absent or empty selects
    /// `cross_section_mf33` only (the P11/G2 behavior); `decay_constants` and
    /// `fission_yields` add first-order MF=8/MT=457 half-life and MF=8/MT=454
    /// independent-yield channels, each reported with its own coverage.
    /// `flux` (P93) adds the first-order transport-tally statistical-error
    /// channel from `spectrum.relative_error`.
    #[serde(default)]
    pub channels: Vec<String>,
    #[serde(default = "confidence_95")]
    pub confidence_level: f64,
    #[serde(default)]
    pub require_complete: bool,
    /// Optional value-of-information reporting: emit a ranked per-parameter
    /// variance-share table inside each requested response band (P50).
    /// Absence leaves the emitted record byte-identical to pre-P50 output.
    #[serde(default)]
    pub voi: Option<VoiOptions>,
    /// Optional isomer-resolved variance partition: each requested response
    /// band gains an `isomer` block splitting the propagated variance into
    /// isomer-product, isomer-target, isomer-decay and ground classes plus a
    /// ranked isomer-channel table (P58). Step-level pathway data gains an
    /// `isomer_pathway_shares` summary. Absence is byte-identical to pre-P58
    /// output.
    #[serde(default)]
    pub isomer: Option<IsomerOptions>,
    /// Optional measurement-design reporting: rank parameters and reaction
    /// blocks by the variance a perfect measurement would *remove*
    /// (Kalman-gain / Schur-complement reduction), not the share they carry
    /// (P60). Absence is byte-identical to pre-P60 output.
    #[serde(default)]
    pub design: Option<DesignOptions>,
    /// Optional declared unmodeled relative error u ≥ 0 (P63): every banded
    /// response's total variance gains `(u · nominal)²` in quadrature before
    /// intervals are formed. Declared, emitted, and re-derivable — never
    /// silently folded. A relative term cannot cover zero or missing-channel
    /// predictions; those are completeness defects, not uncertainty.
    /// Absence is byte-identical to pre-P63 output.
    #[serde(default)]
    pub unmodeled_relative: Option<f64>,
    /// Optional calibrated-error table (P72): resolves `unmodeled_relative`
    /// from an `actinv-unmodeled-table-1` artifact — `key` names the
    /// material family, else the dominant composition element is looked
    /// up; a miss falls to `fallback` if declared, else the table's own
    /// `default`. Mutually exclusive with `unmodeled_relative` — one
    /// declared source for the unmodeled term.
    #[serde(default)]
    pub unmodeled_table: Option<UnmodeledTableRef>,
    /// Optional D6a fold-in (P77): resolves `unmodeled_relative` from an
    /// `actinv-eval-spread-1` artifact — the sha-bound output of
    /// `actinv eval-spread`. The artifact's `suggested_unmodeled_relative`
    /// becomes the declared term. Mutually exclusive with
    /// `unmodeled_relative` and `unmodeled_table`.
    #[serde(default)]
    pub unmodeled_evalspread: Option<HashedFileRef>,
    /// How the first-order band is propagated through the schedule. `forward`
    /// integrates one tangent per parameter through every step; `adjoint`
    /// sweeps backward once per requested response, which is cheaper when the
    /// parameters outnumber the responses. Both give the same band to solver
    /// precision. `auto` (default) picks the cheaper by solve count; power-driven
    /// steps always use `forward`, and `adjoint` rejects them. Absent is the
    /// default and is not serialized.
    #[serde(default, skip_serializing_if = "SensitivityMethod::is_auto")]
    pub sensitivity_method: SensitivityMethod,
    /// Which per-parameter sensitivities each band writes. `full` (default) writes every parameter, roundoff
    /// included. `counted` writes only the parameters the band counts: those whose 100% change moves the response
    /// by more than `uncertainty::NEGLIGIBLE_RELATIVE_EFFECT` of its value, which makes results with many
    /// parameters much smaller. Counts, coverage, variances and the VOI, isomer and design reports are computed
    /// from every parameter either way. Absent is the default and is not serialized.
    #[serde(default, skip_serializing_if = "SensitivityLists::is_full")]
    pub sensitivity_lists: SensitivityLists,
    /// Internal: integrate tangents for covariance-covered cross-section
    /// parameters only. Response standard deviations are unchanged —
    /// uncovered parameters contribute nothing to the covered contraction —
    /// but per-parameter sensitivity records for uncovered rows read zero,
    /// so this is for internal diagnostics (the study robustness
    /// first_order_comparison) whose consumption is the response std only.
    /// Never serialized; never valid in a user spec.
    #[serde(skip)]
    pub restrict_tangents_to_covered: bool,
}

/// How an uncertainty band's sensitivities are computed (see `UncertaintyOptions::sensitivity_method`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SensitivityMethod {
    #[default]
    Auto,
    Forward,
    Adjoint,
}

impl SensitivityMethod {
    fn is_auto(&self) -> bool {
        *self == Self::Auto
    }
}

/// Which per-parameter sensitivities a band writes (see `UncertaintyOptions::sensitivity_lists`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SensitivityLists {
    #[default]
    Full,
    Counted,
}

impl SensitivityLists {
    fn is_full(&self) -> bool {
        *self == Self::Full
    }
}

/// A sha-bound reference to an `actinv-unmodeled-table-1` artifact.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnmodeledTableRef {
    pub path: String,
    pub sha256: String,
    /// material-family key into `per_material`; absent → the dominant
    /// composition element is looked up (title-cased).
    #[serde(default)]
    pub key: Option<String>,
    /// u used when the key is absent from `per_material` — else the
    /// table's own `default` applies.
    #[serde(default)]
    pub fallback: Option<f64>,
}

fn confidence_95() -> f64 {
    0.95
}
