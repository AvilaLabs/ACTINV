//! The inputs every cross-section collapse of a run shares, borrowed once and passed as one value.
use super::*;

/// What a collapse of a spectrum through the library reads: the library (or its override view),
/// the chain it feeds, the self-shielding plan and every per-run rate modifier.
#[derive(Clone, Copy)]
pub(super) struct CollapseContext<'a> {
    pub(super) spec: &'a Spec,
    pub(super) lib: &'a ActivationLibrary,
    pub(super) lib_targets: &'a Vec<(i32, i32)>,
    pub(super) ch: &'a chain::Chain,
    pub(super) override_view: &'a Option<crate::overrides::OverriddenLibrary<'a>>,
    pub(super) shield_plan: &'a Option<crate::shielding::ShieldPlan>,
    pub(super) effective_fission_yields: &'a HashMap<(i32, i32), fission::EffectiveYields>,
    pub(super) rate_scales: &'a Option<std::collections::HashMap<usize, f64>>,
    pub(super) fixed_fission_energy_ev: Option<f64>,
    pub(super) yield_factors: &'a BTreeMap<(i32, i32, i32, i32), f64>,
}
