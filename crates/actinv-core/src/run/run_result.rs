//! The result of a run: the per-step, per-nuclide, gas and pathway output types, and the
//! pathway bookkeeping that closes a nuclide's inventory.
use super::*;

/// A nuclide in a step's output: name, Z, A, isomeric state and atoms per gram.
#[derive(serde::Serialize)]
pub struct NuclideOut {
    pub nuclide: String,
    pub Z: i32,
    pub A: i32,
    pub LISO: i32,
    pub atoms_per_g: f64,
}

/// A step's decay heat: the total and its alpha, beta and gamma parts.
#[derive(serde::Serialize)]
pub struct Heat {
    pub total: f64,
    pub alpha: f64,
    pub beta: f64,
    pub gamma: f64,
}

/// P92 gas: one light nuclide's current inventory, production and appm.
#[derive(serde::Serialize)]
pub struct GasSpecies {
    pub atoms_per_g: f64,
    /// `atoms_per_g` minus this nuclide's initial (material) population.
    pub produced_atoms_per_g: f64,
    /// `produced_atoms_per_g` per 1e6 initial atoms of the whole material.
    pub appm: f64,
    /// P95: `atoms_per_g` (initial content included) per 1e6 initial atoms of the whole
    /// material — the convention of FISPACT-II's printed `APPM OF`.
    pub inventory_appm: f64,
}

/// P92 gas: emitted only when `options.gas` is true.
#[derive(serde::Serialize)]
pub struct GasOut {
    pub H1: GasSpecies,
    pub H2: GasSpecies,
    pub H3: GasSpecies,
    pub He3: GasSpecies,
    pub He4: GasSpecies,
    /// H1 + H2 + H3 appm.
    pub H_appm: f64,
    /// He3 + He4 appm.
    pub He_appm: f64,
    /// H1 + H2 + H3 inventory appm (P95).
    pub H_inventory_appm: f64,
    /// He3 + He4 inventory appm (P95).
    pub He_inventory_appm: f64,
    /// The material's total initial atoms per gram — the appm normalization denominator.
    pub initial_atoms_per_g: f64,
}

/// One step of a run: its number and time in seconds, the flux, the flux-weighted time, and the
/// optional power block.
#[derive(serde::Serialize)]
pub struct StepOut {
    pub step: usize,
    pub t_s: f64,
    pub flux: f64,
    pub flux_weighted_time_s: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fluence_n_cm2: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fluence_particles_cm2: Option<f64>,
    pub inventory: Vec<NuclideOut>,
    pub activity_Bq_per_g: BTreeMap<String, f64>,
    pub heat_W_per_g: Heat,
    pub leakage_atoms_per_g: f64,
    /// Atoms accumulated in the dedicated first-order removal sink; present only when a
    /// schedule step declares `removal`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed_atoms_per_g: Option<f64>,
    pub negative_atoms_zeroed: f64,
    /// Sum over the whole state vector, leakage and removal sinks included. It also counts the
    /// unit source state, which holds exactly 1.0 in trace mode and in coupled runs with `feed`;
    /// `n_states_populated` counts that state too. Kept as-is: the value is a pinned study response.
    pub total_atoms_per_g: f64,
    pub n_states_populated: usize,
    /// Legacy CRAM asymptotic scale alpha0 * max(N), not a bound on total numerical
    /// error: floating-point factorization/solve errors can exceed this scale.
    /// Below-scale populations are reported, never silently removed.
    pub numerical_floor_atoms_per_g: f64,
    pub n_states_below_floor: usize,
    pub atoms_below_floor: f64,
    pub heat_bound_from_below_floor_W_per_g: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photon_source: Option<PhotonSourceOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uncertainty: Option<StepUncertainty>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radiological: Option<RadiologicalStepOut>,
    /// NRT damage observables; present only when the spec carries a `damage` section.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damage: Option<DamageStepOut>,
    /// P92 gas production; present only when `options.gas` is true.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gas: Option<GasOut>,
    /// P122 complete step summary; present only when the spec carries a `summary` section.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<StepSummary>,
    /// P125 fission count, burn-up and spontaneous-fission neutron source; present only when
    /// `options.fission` is set or `fission_yields.spontaneous` supplies nu-bar data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fission: Option<FissionStepOut>,
    /// P126 instantaneous kerma heating at the end of the step; present only when the spec
    /// carries a `kerma` section.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kerma: Option<KermaStepOut>,
    /// P126 power-normalization record; present only on power-driven steps.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub power: Option<PowerStepOut>,
}

/// A trace-mode pathway source: (product row fed, rate at unit multiplier, bulk nuclide it came from).
pub(super) type PathwaySource = (usize, f64, (i32, i32));

/// One production route of a nuclide: the bulk isotope it started from, the first product, and its
/// atoms per gram and share.
#[derive(serde::Serialize)]
pub struct Pathway {
    pub from: String,
    pub first_product: String,
    pub atoms_per_g: f64,
    pub fraction: f64,
}

/// The result of a run: title, entry point, projectile, mode, pruning counts, the steps, pathways,
/// and the optional blocks the spec asked for.
#[derive(serde::Serialize)]
pub struct RunResult {
    pub spec_title: String,
    pub entry_point: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projectile: Option<String>,
    pub mode: String,
    pub pruned_states: usize,
    pub total_states: usize,
    pub steps: Vec<StepOut>,
    /// Per step: nuclide -> production chains ranked by contribution, labelled by the bulk isotope the chain started
    /// from and the first product it made. Trace mode only; the system is linear in the source there, so the
    /// contributions are exact and sum to the nuclide's population.
    pub pathways: Vec<BTreeMap<String, Vec<Pathway>>>,
    /// P65 certified screening: emitted only when `options.screen` is
    /// declared. Absence is byte-identical to pre-P65 output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen: Option<serde_json::Value>,
    /// largest relative disagreement between the summed pathway contributions and the main solve
    pub pathway_closure: f64,
    /// P58: per-step pathway aggregation by isomer product; emitted only when
    /// `uncertainty.isomer` is requested. Absence is byte-identical to
    /// pre-P58 output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isomer_pathway_shares: Option<Vec<IsomerPathwayShare>>,
    /// P127: full routes analysis (`crate::pathways::PathwayReport`); emitted only when the spec declares
    /// `pathways`. Absence is byte-identical to pre-P127 output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pathway_routes: Option<serde_json::Value>,
    pub ledger: serde_json::Value,
    pub certificate: serde_json::Value,
    pub ms: f64,
}

/// Nominal value of a response name on a step — the subset of the CLI's
/// edge vocabulary the P65 screen certificate supports.
pub(super) fn nominal_response(step: &StepOut, response: &str) -> f64 {
    if let Some(kind) = response.strip_prefix("heat.") {
        match kind {
            "total" => step.heat_W_per_g.total,
            "alpha" => step.heat_W_per_g.alpha,
            "beta" => step.heat_W_per_g.beta,
            "gamma" => step.heat_W_per_g.gamma,
            _ => 0.0,
        }
    } else if response == "activity.total" {
        step.activity_Bq_per_g.values().sum()
    } else if let Some(name) = response.strip_prefix("activity:") {
        step.activity_Bq_per_g.get(name).copied().unwrap_or(0.0)
    } else {
        0.0
    }
}

pub(crate) fn name_of(za: i32, liso: i32) -> String {
    let s = composition::symbol_of(za / 1000);
    if liso > 0 {
        format!("{s}{}m{liso}", za % 1000)
    } else {
        format!("{s}{}", za % 1000)
    }
}

/// Adds one pathway source's column, over the `keep.len()` kept states, to the chains of each target.
/// A source whose first product is the leakage state feeds only that sink, which is never a target,
/// so its column carries no chain; anything else in it is round-off of an exact zero.
/// The largest relative gap between a nuclide's chains and its population at one step. A nuclide with no
/// chain at all is a gap of 1. Noise-level inventories, under 1e-12 of the step's largest, are not counted
/// either way: they are residues of the rational decay approximation, and their chains need not agree
/// with them (P161).
pub(super) fn closure_gap(inventory: &[NuclideOut], per: &BTreeMap<String, Vec<Pathway>>) -> f64 {
    let largest = inventory
        .iter()
        .map(|n| n.atoms_per_g)
        .fold(0.0f64, f64::max);
    let mut gap = 0.0f64;
    for n in inventory {
        if n.atoms_per_g <= 1e-12 * largest {
            continue;
        }
        gap = gap.max(match per.get(&n.nuclide) {
            Some(v) => {
                let sum: f64 = v.iter().map(|p| p.atoms_per_g).sum();
                (sum - n.atoms_per_g).abs() / n.atoms_per_g
            }
            None => 1.0,
        });
    }
    gap
}

pub(super) fn attribute_pathway_column(
    per: &mut BTreeMap<String, Vec<Pathway>>,
    col: &[f64],
    keep: &[usize],
    ch: &chain::Chain,
    removed: Option<usize>,
    (row, from): &(usize, (i32, i32)),
) {
    if *row == ch.leak {
        return;
    }
    for (idx, v) in col.iter().enumerate().take(keep.len()) {
        if *v <= 0.0 {
            continue;
        }
        let g = keep[idx];
        if g == ch.leak || g == ch.unit || Some(g) == removed {
            continue;
        }
        per.entry(name_of(ch.keys[g].0, ch.keys[g].1))
            .or_default()
            .push(Pathway {
                from: name_of(from.0, from.1),
                first_product: name_of(ch.keys[*row].0, ch.keys[*row].1),
                atoms_per_g: *v,
                fraction: 0.0,
            });
    }
}

/// Moves the fraction `1 - kept` of every listed state of `vector` to the removal sink at
/// `sink` and returns the amount moved (the PARTITION operator, one element). The same linear
/// map acts on the state, its tangents and the comparison solution.
pub(super) fn partition_move(vector: &mut [f64], members: &[usize], sink: usize, kept: f64) -> f64 {
    let mut moved_total = 0.0;
    for &k in members {
        let moved = vector[k] * (1.0 - kept);
        vector[k] -= moved;
        vector[sink] += moved;
        moved_total += moved;
    }
    moved_total
}
