//! Transmutation network: decay matrix from the decay sublibraries, reaction columns from the activation library,
//! and the trace formulation (constant bulk as a source through a unit state). Mirrors controls/chain.py and the
//! trace formulation of controls/run_fns.py, which the P5-G4 control checks to 1e-12 on 132 experiments.
use std::collections::{BTreeMap, HashMap};

/// The transmutation network: the (ZA, LISO) to index map, per-state decay constants, decay
/// triplets with the leakage row, and the assembly ledger.
pub struct Chain {
    /// (ZA, LISO) -> matrix index
    pub index: HashMap<(i32, i32), usize>,
    pub keys: Vec<(i32, i32)>,
    pub lambda: Vec<f64>,
    /// decay triplets (row, col, value), including the leakage row
    pub decay: Vec<(usize, usize, f64)>,
    pub leak: usize,
    pub unit: usize,
    pub n: usize,
    pub ledger: ChainLedger,
}

/// Counts and lists of what the chain assembly booked to leakage or could not route
/// (spontaneous-fission branches, states without yields or decay data).
#[derive(Default, Debug)]
pub struct ChainLedger {
    /// Spontaneous-fission branches booked to leakage: every one when no spontaneous-fission yields
    /// are supplied, otherwise those of states without yield data.
    pub sf_branches: usize,
    /// Every spontaneous-fission branch as (state index, lambda * branching) in 1/s per atom, whether
    /// its products were routed or not: each decay is one fission for the fission count and the
    /// neutron source.
    pub sf_decay: Vec<(usize, f64)>,
    /// States whose spontaneous-fission branch was routed to products by independent yields.
    pub sf_routed: Vec<(i32, i32)>,
    /// States with a spontaneous-fission branch and no yield data; the branch stays on leakage.
    /// Populated only when spontaneous-fission yields were supplied.
    pub sf_uncovered: Vec<(i32, i32)>,
    /// Routed products absent from the decay library, whose production is booked to leakage.
    pub sf_product_leakage: Vec<SpontaneousProductLeakage>,
    pub unknown_modes: usize,
    pub daughters_missing: Vec<(i32, i32, f64)>,
    /// Radioactive states whose positive branching ratios sum further than `BRANCHING_TOLERANCE`
    /// from 1, with that sum. A shortfall is booked to leakage; an excess is scaled away.
    pub branching_sums: Vec<((i32, i32), f64)>,
}

/// Evaluations round each branching ratio to about six figures, leaving sums within ~1e-6 of 1
/// (ENDF/B-VIII.0 decay: at most 9e-7). Past this a branch is missing or duplicated: JEFF-3.3 and
/// UKDD-2020 each carry states summing to 0.9 or less, and 1.01.
pub const BRANCHING_TOLERANCE: f64 = 1e-5;

/// One routed spontaneous-fission product that has no state in the decay library.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct SpontaneousProductLeakage {
    pub parent: String,
    pub product: String,
    pub yield_value: f64,
    pub production_rate_per_parent_s: f64,
}

/// Independent spontaneous-fission yields per fission: decaying state (ZA, LISO) -> product
/// (ZA, state) -> yield. The yields of one state sum to 2.
pub type SpontaneousYields = HashMap<(i32, i32), BTreeMap<(i32, i32), f64>>;

mod decay;
mod ledger;
mod light_states;
mod reactions;
#[cfg(test)]
mod tests;

pub use self::decay::*;
pub use self::ledger::*;
pub use self::light_states::*;
pub use self::reactions::*;
