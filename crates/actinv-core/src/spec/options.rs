//! The option sections of a spec: `options`, `screen`, and the isomer, design, VOI, radiological,
//! damage, kerma and summary analyses, each opt-in with its own defaults.
use super::*;

/// Reporting knob for `uncertainty.isomer` (P58): optional cap on the ranked
/// isomer-channel table per (step, response); defaults to `voi.top` when set,
/// else 20.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IsomerOptions {
    #[serde(default)]
    pub top: Option<usize>,
}

/// Reporting knob for `uncertainty.design` (P60): optional cap on the ranked
/// parameter and reaction tables per (step, response); defaults to `voi.top`
/// when set, else 20.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesignOptions {
    #[serde(default)]
    pub top: Option<usize>,
}

/// Reporting knob for `uncertainty.voi` (P50): how many ranked parameters to
/// emit per (step, response), in `|variance_share|` descending order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoiOptions {
    pub top: usize,
}

/// The radiological section: the table file, the responses to evaluate, and whether every active
/// nuclide needs a limit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RadiologicalOptions {
    pub table: HashedFileRef,
    #[serde(default)]
    pub responses: Vec<String>,
    #[serde(default)]
    pub require_complete: bool,
}

/// The damage section: the damage table file and the per-element displacement energies in eV.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamageOptions {
    pub table: HashedFileRef,
    /// Per-element displacement energies in eV, keyed by canonical element symbol ("Fe").
    /// Mandatory for every element a table-1 file covers in the material; with an `actinv-damage-table-2` file an
    /// omitted element takes the energy the table records, and an explicit value must equal it.
    #[serde(default)]
    pub displacement_energy_eV: BTreeMap<String, f64>,
    #[serde(default)]
    pub require_complete: bool,
}

/// P126 kerma and power normalization: a hash-pinned `actinv-kerma-table-1` supplies per-group
/// heating kerma factors (NJOY HEATR MT=301, optionally MT=444 damage energy). A step that declares
/// `power_W_cm3` or `power_W_per_g` instead of `flux` takes its flux amplitude from the table and
/// the evolving composition, renormalized at sub-step boundaries until the power drift inside a
/// sub-interval is at most `power_tolerance`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KermaOptions {
    pub table: HashedFileRef,
    /// Fail closed when a material nuclide lacks a heating row. Default false: uncovered
    /// nuclides contribute no heating and are named in the ledger.
    #[serde(default)]
    pub require_complete: bool,
    /// Largest relative departure of a sub-interval's end-of-interval power from the requested
    /// power before the step is split further. Open interval (0, 1).
    #[serde(default = "default_power_tolerance")]
    pub power_tolerance: f64,
    /// Cap on the equal sub-intervals one power-driven step is split into (1..=4096).
    #[serde(default = "default_max_substeps")]
    pub max_substeps: usize,
    /// How many of the largest heating contributors the per-step `kerma` block lists.
    #[serde(default = "default_kerma_top")]
    pub top: usize,
}

fn default_power_tolerance() -> f64 {
    1.0e-3
}

fn default_max_substeps() -> usize {
    64
}

fn default_kerma_top() -> usize {
    10
}

/// Step-summary report (P122): FISPACT-II inventory-report parity. The filters only trim the
/// nuclide table; every total, element row and dominant ranking includes all states.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SummaryOptions {
    /// Emit the per-nuclide table (`summary.nuclides`).
    #[serde(default = "summary_true")]
    pub nuclides: bool,
    /// Emit the per-element table (`summary.elements`).
    #[serde(default = "summary_true")]
    pub elements: bool,
    /// Entries kept in each `summary.dominant` list, 1..=256.
    #[serde(default = "summary_dominant_top")]
    pub dominant_top: usize,
    /// FISPACT MIND: nuclide-table rows whose absolute atoms (`atoms_per_g * material.mass_g`)
    /// fall below this are omitted. Zero keeps every row.
    #[serde(default)]
    pub min_atoms: f64,
    /// False is FISPACT NOSTABLE: stable rows are omitted from the nuclide table.
    #[serde(default = "summary_true")]
    pub include_stable: bool,
    /// FISPACT-II DEPLETION: add `summary.depletion`, the per-step depletion table of every
    /// initial-material nuclide with its removal rate split into decay and reaction channels.
    /// Absent from the serialized options when false, so existing specs keep their bytes.
    #[serde(default, skip_serializing_if = "is_false")]
    pub depletion: bool,
}

fn summary_true() -> bool {
    true
}

fn summary_dominant_top() -> usize {
    10
}

impl Default for SummaryOptions {
    fn default() -> Self {
        Self {
            nuclides: true,
            elements: true,
            dominant_top: summary_dominant_top(),
            min_atoms: 0.0,
            include_stable: true,
            depletion: false,
        }
    }
}

/// P65 certified screening options.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenOptions {
    /// The raised atom bound used for rate pruning.
    pub bmin_atoms_per_g: f64,
}

/// The `options` section: solver mode, pruning, the abundance floor in atoms per gram, temperature
/// in kelvin, and the optional outputs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options {
    #[serde(default = "auto")]
    pub mode: String,
    #[serde(default = "rate")]
    pub prune: String,
    #[serde(default = "bmin")]
    pub bmin_atoms_per_g: f64,
    #[serde(default = "t293")]
    pub temperature_K: f64,
    #[serde(default = "cram16_order")]
    pub cram_order: u8,
    #[serde(default)]
    pub outputs: Option<Vec<String>>,
    /// Fail closed when a material nuclide lacks shielding-table coverage
    /// (P19). Default false: uncovered nuclides are named in the ledger and
    /// their rates pass through unmodified.
    #[serde(default)]
    pub require_shielding_complete: bool,
    /// P65 certified screening: prune at this raised atom bound and emit a
    /// `screen` certificate mapping the dropped-state bounds onto every
    /// banded response edge. Requires `prune: "rate"` — a zero bound from
    /// disabled pruning is not a certificate.
    #[serde(default)]
    pub screen: Option<ScreenOptions>,
    /// Optional per-library-row multiplicative perturbation of collapsed
    /// reaction rates, keyed by activation-library row index (P30
    /// nonlinear sampling). Absent = unperturbed. The applied factors are
    /// named in the run ledger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_scale: Option<BTreeMap<String, f64>>,
    /// Optional per-nuclide multiplicative perturbation of decay
    /// constants, keyed by explicit-nuclide name such as "Mn56"
    /// (P43 nonlinear sampling). Scaling a nuclide's decay constant
    /// scales its decay edges, activity, decay heat, photon source and
    /// dose responses consistently. Absent or stable nuclides are
    /// named errors at run time. The applied factors are named in the
    /// run ledger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decay_scale: Option<BTreeMap<String, f64>>,
    /// Optional per-(parent, product) multiplicative perturbation of
    /// independent fission yields, keyed "<parent>:<product>"
    /// explicit-nuclide names such as "U235:I135" (P43 nonlinear
    /// sampling). The declared yield uncertainty scales with the
    /// yield so relative uncertainty is preserved. A pair absent
    /// from the effective yields is a named error at run time.
    /// The applied factors are named in the run ledger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yield_scale: Option<BTreeMap<String, f64>>,
    /// P92: gas production (H and He isotopes, appm). Default false; absent from any spec
    /// echo or fingerprint when false, so gas-off output is byte-identical to pre-P92 output.
    #[serde(default, skip_serializing_if = "is_false")]
    pub gas: bool,
    /// P125: cumulative fission count and burn-up per step. Absent from any spec echo or
    /// fingerprint when unset, so default output is byte-identical to pre-P125 output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fission: Option<FissionCountOptions>,
}
pub(super) fn is_false(b: &bool) -> bool {
    !*b
}
fn auto() -> String {
    "auto".into()
}
fn rate() -> String {
    "rate".into()
}
fn bmin() -> f64 {
    1e-8
}
fn t293() -> f64 {
    293.6
}
fn cram16_order() -> u8 {
    16
}
impl Default for Options {
    fn default() -> Self {
        Self {
            mode: auto(),
            prune: rate(),
            bmin_atoms_per_g: bmin(),
            temperature_K: t293(),
            cram_order: cram16_order(),
            outputs: None,
            require_shielding_complete: false,
            screen: None,
            rate_scale: None,
            decay_scale: None,
            yield_scale: None,
            gas: false,
            fission: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omitted_option_fields_take_the_documented_defaults() {
        for options in [
            serde_json::from_str::<Options>("{}").unwrap(),
            Options::default(),
        ] {
            assert_eq!(options.bmin_atoms_per_g, 1e-8);
            assert_eq!(options.temperature_K, 293.6);
            assert_eq!(options.cram_order, 16);
            assert_eq!(options.mode, "auto");
            assert_eq!(options.prune, "rate");
        }
    }
}
