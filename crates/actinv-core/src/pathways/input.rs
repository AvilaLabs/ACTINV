//! The analysis input (per-step graphs) and the decay and reaction edge labels.

use super::*;

// ---- graph input -----------------------------------------------------------------------------------------------

/// One schedule step's graph, taken from the matrix the solve used for that step.
#[derive(Debug, Clone)]
pub struct StepGraph {
    pub duration_s: f64,
    /// `(to, from, value)` over tracked nodes: off-diagonal entries are edge rates (s^-1), diagonal entries are
    /// the negative total removal rates.
    pub edges: Vec<(usize, usize, f64)>,
    /// `(to, reservoir, rate)`: constant external supply from reservoir `reservoir`, in atoms g^-1 s^-1.
    pub feeds: Vec<(usize, usize, f64)>,
}

impl StepGraph {
    /// Remove the off-diagonal edges named by `dropped` (matrix positions `(to, from)`). Diagonal entries stay,
    /// so every node keeps its full removal rate; the reservoir feeds are filtered by the caller.
    pub fn without_edges(mut self, dropped: &HashSet<(usize, usize)>) -> Self {
        if !dropped.is_empty() {
            self.edges
                .retain(|&(to, from, _)| to == from || !dropped.contains(&(to, from)));
        }
        self
    }

    /// Split a step's assembled matrix triplets into tracked-node edges. Entries in the unit-state row or column
    /// are the reservoir supply, which the caller splits by origin into `feeds`.
    pub fn from_matrix(
        duration_s: f64,
        trip: &[(usize, usize, C64)],
        unit: usize,
        feeds: Vec<(usize, usize, f64)>,
    ) -> Self {
        let edges = trip
            .iter()
            .filter(|(i, j, _)| *i != unit && *j != unit)
            .map(|(i, j, v)| (*i, *j, v.re))
            .collect();
        Self {
            duration_s,
            edges,
            feeds,
        }
    }
}

/// Everything the analysis needs from a finished run.
#[derive(Debug, Clone)]
pub struct PathwayInput {
    /// Name of each tracked node (matrix position).
    pub node_names: Vec<String>,
    /// Constant reservoir sources (trace mode bulk nuclides, `feed`); reservoir p is node `node_names.len() + p`.
    pub reservoirs: Vec<String>,
    pub steps: Vec<StepGraph>,
    /// `(node, atoms g^-1)` initial inventory of tracked nodes (coupled mode).
    pub initial: Vec<(usize, f64)>,
    /// Edge labels keyed `(to, from)` over the extended node space.
    pub labels: HashMap<(usize, usize), String>,
    /// Final-step inventory by nuclide name (atoms g^-1), the real run's target totals.
    pub final_atoms: HashMap<String, f64>,
    /// Final-step activity by nuclide name, for automatic target ranking.
    pub activity: HashMap<String, f64>,
    /// Final-step decay heat by nuclide name, for automatic target ranking.
    pub heat: HashMap<String, f64>,
}

// ---- edge labels --------------------------------------------------------------------------------------------

/// Edge labels over global chain indices, `(row, column)`; a pair can carry several (a decay and a reaction).
pub type GlobalLabels = BTreeMap<(usize, usize), BTreeSet<String>>;

/// FISPACT-style name of a decay mode digit (ENDF RTYP).
fn decay_mode_name(digit: u32) -> &'static str {
    match digit {
        1 => "b-",
        2 => "b+/EC",
        3 => "IT",
        4 => "a",
        5 => "n",
        7 => "p",
        _ => "?",
    }
}

/// Decay edge labels, replaying the daughter resolution of `chain::build` mode by mode.
pub fn decay_edge_labels(
    nuclides: &HashMap<(i32, i32), Nuclide>,
    network: &Chain,
    labels: &mut GlobalLabels,
) {
    // gas bookkeeping edges (alpha into He4, proton into H1) exist only when the gas states are in the chain
    let he4 = network.index.get(&gas::HE4).copied();
    let h1 = network.index.get(&gas::H1).copied();
    for (k, key) in network.keys.iter().enumerate() {
        let Some(nuclide) = nuclides.get(key) else {
            continue;
        };
        if nuclide.lambda() == 0.0 {
            continue;
        }
        let (z, a) = (nuclide.za / 1000, nuclide.za % 1000);
        let mut spontaneous_fission = false;
        let mut decay_rows: BTreeSet<usize> = BTreeSet::new();
        for mode in &nuclide.modes {
            if mode.br <= 0.0 {
                continue;
            }
            let digits = chain::rtyp_digits(mode.rtyp);
            spontaneous_fission |= digits.first() == Some(&6);
            let (mut zz, mut aa) = (z, a);
            let mut names: Vec<&'static str> = Vec::new();
            let mut resolved = true;
            for digit in &digits {
                match chain::step_of(*digit) {
                    Some((dz, da)) => {
                        zz += dz;
                        aa += da;
                        names.push(decay_mode_name(*digit));
                    }
                    None => {
                        resolved = false;
                        break;
                    }
                }
            }
            if let Some(row) = he4.filter(|_| digits.contains(&4)) {
                labels.entry((row, k)).or_default().insert("a".to_owned());
                decay_rows.insert(row);
            }
            if let Some(row) = h1.filter(|_| digits.contains(&7)) {
                labels.entry((row, k)).or_default().insert("p".to_owned());
                decay_rows.insert(row);
            }
            if !resolved {
                continue;
            }
            let want = (zz * 1000 + aa, mode.rfs.round() as i32);
            let daughter = network
                .index
                .get(&want)
                .or_else(|| network.index.get(&(zz * 1000 + aa, 0)));
            if let Some(&j) = daughter {
                if j != k {
                    labels.entry((j, k)).or_default().insert(names.join(","));
                    decay_rows.insert(j);
                }
            }
        }
        // Spontaneous-fission products (P125) enter the matrix as edges from this state; any edge the
        // other modes do not explain is a fission product.
        if spontaneous_fission {
            for &(row, column, rate) in &network.decay {
                if column == k
                    && row != k
                    && row != network.leak
                    && row != network.unit
                    && rate > 0.0
                    && !decay_rows.contains(&row)
                {
                    labels.entry((row, k)).or_default().insert("SF".to_owned());
                }
            }
        }
    }
}

/// ENDF MT as a reaction name. Only neutron libraries have the conventional names; other projectiles keep `MTnnn`.
pub fn reaction_label(mt: i32, neutron: bool) -> String {
    if !neutron {
        return format!("MT{mt}");
    }
    let name = match mt {
        4 | 51..=91 => "(n,n')",
        11 => "(n,2nd)",
        16 => "(n,2n)",
        17 => "(n,3n)",
        18 => "(n,f)",
        22 => "(n,na)",
        23 => "(n,n3a)",
        24 => "(n,2na)",
        25 => "(n,3na)",
        28 => "(n,np)",
        29 => "(n,n2a)",
        30 => "(n,2n2a)",
        32 => "(n,nd)",
        33 => "(n,nt)",
        34 => "(n,nh)",
        35 => "(n,nd2a)",
        36 => "(n,nt2a)",
        37 => "(n,4n)",
        41 => "(n,2np)",
        42 => "(n,3np)",
        44 => "(n,n2p)",
        45 => "(n,npa)",
        102 => "(n,g)",
        103 => "(n,p)",
        104 => "(n,d)",
        105 => "(n,t)",
        106 => "(n,h)",
        107 => "(n,a)",
        108 => "(n,2a)",
        109 => "(n,3a)",
        111 => "(n,2p)",
        112 => "(n,pa)",
        113 => "(n,t2a)",
        114 => "(n,d2a)",
        115 => "(n,pd)",
        116 => "(n,pt)",
        117 => "(n,da)",
        _ => return format!("(n,MT{mt})"),
    };
    name.to_owned()
}

/// Reaction edge labels from the activation library's rows, replaying the product resolution of
/// `chain::reaction_rates` (the isomer fallback to the ground state, fission through the effective yields).
pub fn reaction_edge_labels(
    labels: &mut GlobalLabels,
    rows: &[Row],
    lib_targets: &[(i32, i32)],
    chain: &Chain,
    fission_yields: &HashMap<(i32, i32), EffectiveYields>,
    neutron: bool,
) {
    for row in rows {
        if row.zap == -1 {
            continue; // loss term: no product
        }
        let Some(&target) = lib_targets.get(row.target) else {
            continue;
        };
        let Some(&column) = chain.index.get(&target) else {
            continue;
        };
        if row.mt == 18 && row.zap == 0 {
            if let Some(yields) = fission_yields.get(&target) {
                for (product, yield_value) in &yields.products {
                    if *yield_value == 0.0 {
                        continue;
                    }
                    if let Some(&product_row) = chain.index.get(product) {
                        labels
                            .entry((product_row, column))
                            .or_default()
                            .insert("fission".to_owned());
                    }
                }
            }
            continue;
        }
        if row.lmf == -2 {
            continue; // unmapped residual: the product leaks
        }
        let product = chain
            .index
            .get(&(row.zap, row.lfs))
            .or_else(|| chain.index.get(&(row.zap, 0)));
        if let Some(&product_row) = product {
            labels
                .entry((product_row, column))
                .or_default()
                .insert(reaction_label(row.mt, neutron));
        }
    }
}

/// Fission-product edges the `fission_parents` restriction removes, as global `(product row, parent column)`
/// pairs: for each library fission row (MT 18) of a parent outside `allowed`, every chain product with a
/// nonzero yield in any table of `kind`. A pair that also carries a decay or non-fission reaction (`other`,
/// the labels of those edges) keeps its edge: the matrix entry cannot be split, so that attribution stays.
pub fn excluded_fission_edges(
    rows: &[Row],
    lib_targets: &[(i32, i32)],
    chain: &Chain,
    yields: &HashMap<(i32, i32), actinv_data::fission::FissionYields>,
    kind: actinv_data::fission::YieldKind,
    allowed: &BTreeSet<(i32, i32)>,
    other: &GlobalLabels,
) -> HashSet<(usize, usize)> {
    let mut out = HashSet::new();
    for row in rows {
        if row.mt != 18 || row.zap != 0 {
            continue;
        }
        let Some(&parent) = lib_targets.get(row.target) else {
            continue;
        };
        if allowed.contains(&parent) {
            continue;
        }
        let (Some(&column), Some(data)) = (chain.index.get(&parent), yields.get(&parent)) else {
            continue;
        };
        for table in data.tables(kind) {
            for (product, value) in &table.products {
                if value.value == 0.0 {
                    continue;
                }
                if let Some(&product_row) = chain.index.get(product) {
                    if other
                        .get(&(product_row, column))
                        .is_none_or(|set| set.is_empty())
                    {
                        out.insert((product_row, column));
                    }
                }
            }
        }
    }
    out
}

/// Map global-index labels onto matrix positions: `pos[global]` is the tracked position (`usize::MAX` if pruned),
/// `reservoir_states[p]` the chain state reservoir p stands for (`None` for `feed`). The result is keyed
/// `(to, from)` over the extended node space, where reservoir p is node `n_tracked + p` and carries the labels of
/// the chain state it stands for.
pub fn position_labels(
    global: &GlobalLabels,
    pos: &[usize],
    reservoir_states: &[Option<usize>],
    n_tracked: usize,
) -> HashMap<(usize, usize), String> {
    let reservoir_of: HashMap<usize, usize> = reservoir_states
        .iter()
        .enumerate()
        .filter_map(|(p, state)| state.map(|c| (c, p)))
        .collect();
    let mut out = HashMap::new();
    for (&(row, column), set) in global {
        if row >= pos.len() || column >= pos.len() || pos[row] == usize::MAX {
            continue;
        }
        let label = set.iter().cloned().collect::<Vec<_>>().join("/");
        if pos[column] != usize::MAX {
            out.insert((pos[row], pos[column]), label.clone());
        }
        if let Some(&p) = reservoir_of.get(&column) {
            out.insert((pos[row], n_tracked + p), label);
        }
    }
    out
}
