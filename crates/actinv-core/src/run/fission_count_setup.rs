//! Stage 22 of a run: the P125 fission count's counter edges: the neutron-induced and spontaneous counts are two extra states of a throwaway copy of each step's matrix, so each step's integral is exact in the same CRAM sense as the inventory and the nominal solve is untouched.
use super::*;

impl PreparedRun {
    /// Stage 22 of a run: the P125 fission count's counter edges: the neutron-induced and spontaneous counts are two extra states of a throwaway copy of each step's matrix, so each step's integral is exact in the same CRAM sense as the inventory and the nominal solve is untouched.
    pub(super) fn fission_count_setup(
        &self,
        inputs: &super::solve::SolveInputs<'_>,
    ) -> FissionCountSetup {
        let super::solve::SolveInputs {
            spec,
            ch,
            nuclides,
            bulk_inv,
            mode,
            bulk,
            tracked_reservoir,
            pos,
            led,
            fission_rates_extra,
            decay_factors,
            ..
        } = *inputs;
        let fission_count_options = spec.options.fission.as_ref();
        let sf_decay_eff: Vec<(usize, f64)> = ch
            .ledger
            .sf_decay
            .iter()
            .map(|&(column, rate)| {
                let factor = decay_factors.get(&ch.keys[column]).copied().unwrap_or(1.0);
                (column, rate * factor)
            })
            .collect();
        // Counter edges take the same trace form as the reaction and decay edges: a reservoir
        // nuclide feeds the counter through the unit state, and its tracked population directly.
        let counter_edges = |rates: &[(usize, f64)]| -> Vec<(usize, f64)> {
            let mut edges = Vec::new();
            for &(column, rate) in rates {
                if mode == "trace" && bulk.contains_key(&column) {
                    if pos[ch.unit] != usize::MAX {
                        edges.push((pos[ch.unit], rate * bulk[&column]));
                    }
                    if tracked_reservoir.contains(&column) && pos[column] != usize::MAX {
                        edges.push((pos[column], rate));
                    }
                } else if pos[column] != usize::MAX {
                    edges.push((pos[column], rate));
                }
            }
            edges
        };
        // Index 0 is the base spectrum, then one entry per distinct step-spectrum override.
        let induced_edges: Vec<Vec<(usize, f64)>> = if fission_count_options.is_some() {
            std::iter::once(&led.fission_rate_per_atom)
                .chain(fission_rates_extra.iter())
                .map(|rates| {
                    let rates: Vec<(usize, f64)> = rates
                        .iter()
                        .map(|(&column, &rate)| (column, rate))
                        .collect();
                    counter_edges(&rates)
                })
                .collect()
        } else {
            Vec::new()
        };
        let spontaneous_edges = if fission_count_options.is_some() {
            counter_edges(&sf_decay_eff)
        } else {
            Vec::new()
        };
        let heavy_metal = fission_count::heavy_metal(bulk_inv, |key| {
            nuclides
                .get(&key)
                .map(|nuclide| nuclide.awr)
                .filter(|awr| *awr > 0.0)
        });
        FissionCountSetup {
            sf_decay_eff,
            induced_edges,
            spontaneous_edges,
            heavy_metal,
        }
    }
}

/// What `fission_count_setup` hands to the schedule solve.
pub(super) struct FissionCountSetup {
    pub(super) sf_decay_eff: Vec<(usize, f64)>,
    pub(super) induced_edges: Vec<Vec<(usize, f64)>>,
    pub(super) spontaneous_edges: Vec<(usize, f64)>,
    pub(super) heavy_metal: fission_count::HeavyMetal,
}
