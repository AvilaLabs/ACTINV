//! Reaction-assembly ledgers and the derivative records the assembly returns.
use super::*;

/// One fission product whose yield went to leakage because it has no decay-library state: parent,
/// product, independent yield, and the production rate per parent atom.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct FissionProductLeakage {
    pub parent: String,
    pub product: String,
    pub yield_value: f64,
    pub production_rate_per_parent_s: f64,
}

/// The per-parent fission bookkeeping: fission rate per parent atom in 1/s, raw and mapped yield
/// sums, and the leaked remainder.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct FissionBalance {
    pub fission_rate_per_parent_s: f64,
    pub raw_yield_sum: f64,
    pub mapped_yield_sum: f64,
    pub leakage_yield_sum: f64,
}

/// Reaction-assembly ledger of rates sent to leakage: products with no decay data, fission parents
/// with no yields, and the parents a spec deselects.
#[derive(Default, Debug, PartialEq)]
pub struct RateLedger {
    pub products_no_decay_data: BTreeMap<String, f64>,
    pub fission_no_yields: BTreeMap<String, f64>,
    /// P153: parents the spec's `fission_yields.parents` deselects. Set by the caller before assembly; their
    /// whole fission rate goes to leakage like a parent without yields, booked in `fission_unselected` instead.
    pub fission_unselected_parents: std::collections::BTreeSet<(i32, i32)>,
    pub fission_unselected: BTreeMap<String, f64>,
    pub fission_product_leakage: Vec<FissionProductLeakage>,
    pub fission_balance: BTreeMap<String, FissionBalance>,
    pub products_unmapped: BTreeMap<String, f64>,
    pub isomer_fell_back_to_ground: BTreeMap<String, f64>,
    pub targets_absent_from_decay_lib: Vec<(i32, i32)>,
    pub bulk_production_dropped: Vec<(String, String, f64)>,
    pub burnup_optical_depth_max: f64,
    pub burnup_fraction_max: f64,
    pub burnup_nuclide: Option<(i32, i32)>,
    /// Total fission rate per atom (1/s) of every chain state with a nonzero MT=18 row, keyed by
    /// the state's chain index, under this ledger's flux. Feeds the opt-in fission count.
    pub fission_rate_per_atom: BTreeMap<usize, f64>,
    /// P92 gas: reaction rate of product rows whose MT has no ejectile-table entry (for
    /// example MT 18, fission), keyed by MT. Populated only when gas is enabled.
    pub gas_uncovered: BTreeMap<String, f64>,
    /// Chain columns whose loss rows are recorded in `loss_rates`. `None` records nothing, so a
    /// default collapse carries no extra allocation. Set by the opt-in depletion table.
    pub record_loss_columns: Option<std::collections::BTreeSet<usize>>,
    /// Per-(target, MT) loss rates under this ledger's flux, in library row order, for the
    /// columns named in `record_loss_columns`: the exact rates the solver's diagonal carries.
    pub loss_rates: Vec<LossRate>,
}

/// One loss row's collapsed rate per atom (1/s) under a group flux, before the step's flux
/// multiplier. The depletion table splits a nuclide's removal by `mt` from these.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LossRate {
    /// Chain column of the target nuclide.
    pub column: usize,
    /// Activation-library row of the loss term.
    pub library_row: usize,
    pub mt: i32,
    pub rate_per_s: f64,
}

/// The derivative of one matrix entry with respect to its collapsed cross section: library row,
/// matrix row and column, and the derivative in s^-1 barn^-1.
#[derive(Clone, Copy, Debug)]
pub struct ReactionDerivative {
    pub library_row: usize,
    pub row: usize,
    pub column: usize,
    /// Matrix derivative with respect to the row's collapsed cross section, in s^-1 barn^-1.
    pub per_barn_s: f64,
}

/// The derivative of one matrix entry with respect to an independent fission yield: parent,
/// product, matrix row and column, and the derivative in s^-1.
#[derive(Clone, Copy, Debug)]
pub struct YieldDerivative {
    /// Fission parent (ZA, LISO) whose independent yield is differentiated.
    pub parent: (i32, i32),
    /// Fission product (ZA, state) the yield feeds; the destination row may be
    /// the chain's leak state when the product is absent from the decay library.
    pub product: (i32, i32),
    pub row: usize,
    pub column: usize,
    /// Matrix derivative with respect to the independent yield, in s^-1.
    /// Equals the parent's total fission rate for that library row.
    pub per_yield_s: f64,
}

/// The result of assembling reaction columns: matrix triplets plus the cross-section and yield
/// derivative records.
#[derive(Debug)]
pub struct ReactionAssembly {
    pub triplets: Vec<(usize, usize, f64)>,
    pub derivatives: Vec<ReactionDerivative>,
    /// Per-(parent, product) independent-yield matrix directions, populated
    /// under the same flag as `derivatives`.
    pub yield_derivatives: Vec<YieldDerivative>,
}
