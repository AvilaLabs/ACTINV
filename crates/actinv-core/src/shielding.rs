#![allow(non_snake_case)] // JSON wire names carry their physical units.
//! Finite-dilution self-shielding (P19 G2): a hash-pinned `actinv-shield-table-1`
//! supplies Bondarenko factors on the frozen sigma0 x temperature grid. The
//! covered nuclide's effective dilution picks the factor at run time; each
//! group's unresolved-range overlap fraction blends it into the group rate.
//!
//! The table is produced by `actinv build-shielding` (crates/actinv-data);
//! this module only consumes it. Factors interpolate linearly in ln(sigma0)
//! and in sqrt(T), clamped at the grid ends.

use crate::run::RunError;
use actinv_data::composition;
use std::collections::BTreeMap;

mod geometry;
mod mixture;
mod pointwise;
mod table;
#[cfg(test)]
mod tests;

pub use self::geometry::{
    sigmoid_factor, GeometryGroupFactor, GeometryReport, GeometryShape, PreparedGeometry,
    SIGMOID_A1, SIGMOID_A2, SIGMOID_P, SIGMOID_Z0,
};
pub use self::mixture::{MixtureChannelSummary, MixtureClip, MixtureReport, PreparedMixture};
pub use self::table::PreparedShieldTable;

/// Reaction-channel order inside each group row's factor matrix.
pub const CHANNELS: [&str; 4] = ["total", "elastic", "fission", "capture"];

fn name_of(za: i32, liso: i32) -> String {
    let s = composition::symbol_of(za / 1000);
    if liso > 0 {
        format!("{s}{}m{liso}", za % 1000)
    } else {
        format!("{s}{}", za % 1000)
    }
}

/// Per-group scale map for one nuclide and channel.
type GroupScales = BTreeMap<usize, f64>;

#[derive(Debug, Clone)]
#[allow(dead_code)]
struct PreparedNuclide {
    sigma_p_b: f64,
    sigma0_eff_b: f64,
    /// channel -> (group -> applied scale: the full-group Bondarenko factor
    /// when the table carries `group_factors`, else (1-c_g) + c_g*f_g);
    /// absent groups are 1.
    scales: [GroupScales; 4],
}

/// The per-run plan: which composition nuclides are covered, their effective
/// dilutions, and the per-(nuclide, channel, group) scale factors.
#[derive(Debug, Clone)]
pub struct ShieldPlan {
    covered: BTreeMap<(i32, i32), PreparedNuclide>,
    /// Composition nuclides named absent from the table.
    pub uncovered_targets: Vec<String>,
    /// Composition members whose sigma_p was estimated (not table-resident).
    pub sigma_p_estimated: Vec<String>,
    pub dilution: String,
    pub sigma0_fixed_b: Option<f64>,
    /// nuclide -> sigma0_eff (barns), for the ledger/certificate.
    pub sigma0_eff_b: BTreeMap<String, f64>,
    /// nuclide -> group -> per-channel applied factors, for the ledger.
    pub applied: BTreeMap<String, BTreeMap<usize, [f64; 4]>>,
    /// nuclide -> group -> user dilution (barns) that replaced the computed
    /// background dilution (SSFDILUTION); empty unless overrides were given.
    pub dilution_overrides: BTreeMap<String, BTreeMap<usize, f64>>,
    /// Sigmoid-curve geometry report; `None` on the Bondarenko path.
    pub geometry: Option<GeometryReport>,
    /// Pointwise mixture report; `None` outside mixture mode.
    pub mixture: Option<MixtureReport>,
}

/// Reaction-channel assignment for an activation MT: elastic for 2, fission
/// for 18/19, radiative capture for 102, and the total factor for every other
/// channel — the unresolved-region flux depression on a channel whose width
/// has no dedicated unresolved statistics.
fn channel_of_mt(mt: i32) -> usize {
    match mt {
        2 => 1,
        18 | 19 => 2,
        102 => 3,
        _ => 0,
    }
}

impl ShieldPlan {
    /// The plan for a `self_shielding` section: the Bondarenko table (with
    /// any dilution overrides), the sigmoid-curve geometry or the pointwise
    /// mixture, never more than one. `boundaries_ev` are the activation
    /// library's group boundaries.
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        table: Option<&PreparedShieldTable>,
        geometry: Option<&PreparedGeometry>,
        mixture: Option<&PreparedMixture>,
        options: &crate::spec::SelfShieldingOptions,
        composition_atoms: &BTreeMap<(i32, i32), f64>,
        boundaries_ev: &[f64],
        material_density_g_cm3: Option<f64>,
        temperature_K: f64,
        require_complete: bool,
    ) -> Result<Self, RunError> {
        match (table, geometry, mixture) {
            (Some(table), None, None) => table.plan_with_overrides_classified(
                composition_atoms,
                &options.dilution,
                options.sigma0_b,
                &options.dilution_overrides,
                temperature_K,
                require_complete,
            ),
            (None, Some(geometry), None) => geometry.plan_for_material_classified(
                composition_atoms,
                boundaries_ev,
                material_density_g_cm3,
                require_complete,
            ),
            (None, None, Some(mixture)) => mixture.plan_classified(
                composition_atoms,
                boundaries_ev,
                temperature_K,
                require_complete,
            ),
            _ => Err("self_shielding needs exactly one of table, geometry or mixture".into()),
        }
    }

    /// The per-group scale map for one library row, or None when the row's
    /// target is uncovered. Callers multiply `sigma_g * scale(g)` inside the
    /// group fold; groups absent from the map scale by 1.
    pub fn row_scales(&self, target_za: i32, target_liso: i32, mt: i32) -> Option<&GroupScales> {
        let nuc = self.covered.get(&(target_za, target_liso))?;
        let map = &nuc.scales[channel_of_mt(mt)];
        (!map.is_empty()).then_some(map)
    }
}
