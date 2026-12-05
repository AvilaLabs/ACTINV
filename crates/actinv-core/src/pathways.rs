//! Full pathways/routes analysis (P127). Every route from a source nuclide to a target nuclide through the
//! reaction and decay graph is enumerated by a pruned depth-first search, and its contribution to the target
//! inventory is integrated exactly: the chain `x0 -> x1 -> ... -> xk` is a lower-bidiagonal linear system with
//! each node's full removal rate (decay, every reaction, declared removal) on the diagonal and only the route's
//! own edge as the source term. It is propagated through every schedule step with a dense matrix exponential
//! (scaling and squaring, Pade 13) of the (k+1)x(k+1) system, using the very per-step matrices the solve built.
//! There is no Bateman closed form, so equal rates are harmless.
//!
//! The decomposition is the walk expansion of the matrix exponential: the target inventory is the sum, over every
//! walk through the graph, of that walk's chain-system contribution, and every term is nonnegative. A walk that
//! repeats a nuclide is a loop walk; it is reported against its loop-erased path. Because the real run supplies
//! the target total, the report states a closure per target (sum of retained routes, total, residual), so the
//! decomposition is an accounting rather than a list.
//!
//! The analysis is linear in the source atoms, so it serves trace mode (reservoir sources through the unit
//! state) and coupled mode (initial nuclides) alike.
use crate::chain::{self, Chain};
use crate::gas;
use crate::run::name_of;
use actinv_data::composition::MaterialKey;
use actinv_data::decay::Nuclide;
use actinv_data::fission::EffectiveYields;
use actinv_data::library::Row;
use num_complex::Complex64 as C64;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

mod expm;
mod input;
mod options;
mod report;
mod search;
#[cfg(test)]
mod tests;

pub(crate) use self::expm::*;
pub use self::input::*;
pub use self::options::*;
pub use self::report::*;
use self::search::*;

/// Hard cap on search-tree nodes visited; hitting it is reported as `search_truncated`. The shared first pass
/// spends it over all sources and targets; when it runs out, every target is searched again on its own floor
/// with this budget, divided fairly among the sources.
const EXPLORE_LIMIT: usize = 2_000_000;
/// Candidate routes integrated per target, as a multiple of `max_paths` (the best by upper bound are kept).
const CANDIDATE_FACTOR: usize = 8;
/// Label of an edge the label tables do not cover (for example a gas-ejectile bookkeeping edge).
const UNKNOWN_EDGE: &str = "edge";

struct Hit {
    walk: Vec<usize>,
    by_step: Vec<f64>,
    atoms: f64,
    base: Option<Vec<usize>>,
    gain: Option<f64>,
}

fn node_label(input: &PathwayInput, node: usize) -> &str {
    let n_tracked = input.node_names.len();
    if node < n_tracked {
        &input.node_names[node]
    } else {
        &input.reservoirs[node - n_tracked]
    }
}

/// Label of an edge without a decay or reaction label: the declared feed and the removal sink name themselves.
fn edge_label(input: &PathwayInput, from: usize, to: usize) -> String {
    if let Some(label) = input.labels.get(&(to, from)) {
        return label.clone();
    }
    let n_tracked = input.node_names.len();
    if from >= n_tracked && input.reservoirs[from - n_tracked] == "feed" {
        "feed".to_owned()
    } else if to < n_tracked && input.node_names[to] == "removed" {
        "removal".to_owned()
    } else {
        UNKNOWN_EDGE.to_owned()
    }
}

/// Enumerate and integrate the routes into each target.
pub fn analyse(input: &PathwayInput, options: &PathwayOptions) -> Result<PathwayReport, String> {
    options.validate()?;
    let graph = Graph::build(input)?;
    let n_tracked = graph.n_tracked;
    let mut notes: Vec<String> = Vec::new();

    // ---- sources: reservoirs supply a constant unit population, initial nuclides their initial atoms
    let mut sources: Vec<(usize, f64, String)> = input
        .reservoirs
        .iter()
        .enumerate()
        .map(|(p, name)| (n_tracked + p, 1.0, name.clone()))
        .collect();
    for &(node, atoms) in &input.initial {
        if node >= n_tracked {
            return Err(format!(
                "pathway initial node {node} is outside the {n_tracked} tracked nodes"
            ));
        }
        if atoms > 0.0 {
            sources.push((node, atoms, input.node_names[node].clone()));
        }
    }
    if !options.sources.is_empty() {
        let mut wanted: BTreeSet<String> = BTreeSet::new();
        for raw in &options.sources {
            wanted.insert(source_name(raw)?);
        }
        for name in &wanted {
            if !sources.iter().any(|source| &source.2 == name) {
                notes.push(format!(
                    "source '{name}' is not an initial nuclide of this run"
                ));
            }
        }
        sources.retain(|source| wanted.contains(&source.2));
    }

    // ---- targets
    let target_names: Vec<String> = if options.targets.is_empty() {
        let table = if options.rank_by == "heat" {
            &input.heat
        } else {
            &input.activity
        };
        let mut ranked: Vec<(&String, f64)> = table
            .iter()
            .filter(|(_, value)| **value > 0.0)
            .map(|(name, value)| (name, *value))
            .collect();
        ranked.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(Ordering::Equal)
                .then_with(|| a.0.cmp(b.0))
        });
        ranked.truncate(options.top_targets);
        ranked.into_iter().map(|(name, _)| name.clone()).collect()
    } else {
        let mut seen: HashSet<String> = HashSet::new();
        let mut names = Vec::new();
        for raw in &options.targets {
            let name = nuclide_name(raw, "targets")?;
            if seen.insert(name.clone()) {
                names.push(name);
            }
        }
        names
    };
    let name_to_node: HashMap<&str, usize> = input
        .node_names
        .iter()
        .enumerate()
        .map(|(node, name)| (name.as_str(), node))
        .collect();
    let mut target_floor: HashMap<usize, f64> = HashMap::new();
    for name in &target_names {
        let total = input.final_atoms.get(name).copied().unwrap_or(0.0);
        match name_to_node.get(name.as_str()) {
            None => notes.push(format!(
                "target '{name}' is not a tracked state of this run"
            )),
            Some(&node) if total > 0.0 => {
                target_floor.insert(node, options.path_floor * total);
            }
            Some(_) => {}
        }
    }

    // ---- search: a route's atoms are bounded by the product of its edge weights, so a branch dies as soon as
    // the bound falls under the smallest target floor
    let floor_min = target_floor.values().copied().fold(f64::INFINITY, f64::min);
    let mut explored = 0usize;
    let mut found: Vec<Candidate> = Vec::new();
    // per target node: the sources whose tree was cut short by the budget
    let mut truncated_by_target: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    if floor_min.is_finite() {
        let mut search = Search {
            graph: &graph,
            max_depth: options.max_depth,
            floor_min,
            target_floor: &target_floor,
            limit: EXPLORE_LIMIT,
            explored: 0,
            truncated: false,
            found: Vec::new(),
        };
        for (node, atoms, _) in &sources {
            let mut walk = vec![*node];
            search.dfs(&mut walk, *atoms);
        }
        explored = search.explored;
        let shared_truncated = search.truncated;
        found = search.found;
        if shared_truncated {
            // The shared floor is the smallest target's and the budget is spent source by source, so one
            // tiny target or one wide source can starve the rest. Search every target again on its own
            // floor, with the budget divided fairly among the sources.
            notes.push(format!(
                "the shared route search stopped after {EXPLORE_LIMIT} tree nodes; each target was searched again on its own floor with a per-source budget"
            ));
            explored = 0;
            found.clear();
            let mut nodes: Vec<(usize, f64)> = target_floor.iter().map(|(&n, &f)| (n, f)).collect();
            nodes.sort_by_key(|(node, _)| *node);
            for (target, floor) in nodes {
                let floors = HashMap::from([(target, floor)]);
                let mut remaining = EXPLORE_LIMIT;
                for (index, (node, atoms, name)) in sources.iter().enumerate() {
                    let share = remaining / (sources.len() - index);
                    let mut one = Search {
                        graph: &graph,
                        max_depth: options.max_depth,
                        floor_min: floor,
                        target_floor: &floors,
                        limit: share,
                        explored: 0,
                        truncated: false,
                        found: Vec::new(),
                    };
                    let mut walk = vec![*node];
                    one.dfs(&mut walk, *atoms);
                    remaining -= one.explored;
                    explored += one.explored;
                    found.append(&mut one.found);
                    if one.truncated {
                        truncated_by_target
                            .entry(target)
                            .or_default()
                            .push(name.clone());
                    }
                }
            }
        }
    }
    let truncated = !truncated_by_target.is_empty();
    for (&node, names) in &truncated_by_target {
        notes.push(format!(
            "target '{}': the route search stopped after its budget of {EXPLORE_LIMIT} tree nodes (sources cut short: {}); raise path_floor or lower max_depth",
            input.node_names[node],
            names.join(", ")
        ));
    }
    found.sort_by(|a, b| {
        b.bound
            .partial_cmp(&a.bound)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.walk.cmp(&b.walk))
    });
    let candidate_cap = options.max_paths.saturating_mul(CANDIDATE_FACTOR);
    let mut per_target: HashMap<usize, usize> = HashMap::new();
    let mut dropped_by_target: BTreeMap<usize, usize> = BTreeMap::new();
    let mut kept: Vec<Candidate> = Vec::new();
    let mut candidates_dropped = 0usize;
    for candidate in found {
        let count = per_target.entry(candidate.target).or_insert(0);
        if *count >= candidate_cap {
            candidates_dropped += 1;
            *dropped_by_target.entry(candidate.target).or_insert(0) += 1;
        } else {
            *count += 1;
            kept.push(candidate);
        }
    }
    for (&node, &count) in &dropped_by_target {
        notes.push(format!(
            "target '{}': {count} candidate routes beyond the cap of {candidate_cap} (8 x max_paths) were not integrated, smallest upper bound first; raise max_paths",
            input.node_names[node]
        ));
    }
    // longest first: a long walk's chain system carries all of its prefixes
    kept.sort_by(|a, b| {
        b.walk
            .len()
            .cmp(&a.walk.len())
            .then_with(|| a.walk.cmp(&b.walk))
    });

    // ---- integrate
    let initial: HashMap<usize, f64> = sources.iter().map(|s| (s.0, s.1)).collect();
    let mut evaluator = Evaluator {
        graph: &graph,
        initial: &initial,
        cache: HashMap::new(),
        integrated: 0,
    };
    let mut hits: HashMap<usize, Vec<Hit>> = HashMap::new();
    for candidate in &kept {
        let total = input
            .final_atoms
            .get(&input.node_names[candidate.target])
            .copied()
            .unwrap_or(0.0);
        let by_step = evaluator.contribution(&candidate.walk)?;
        let atoms = by_step.last().copied().unwrap_or(0.0);
        if atoms <= 0.0 || total <= 0.0 || atoms / total < options.path_floor {
            continue;
        }
        let mut seen: HashSet<usize> = HashSet::new();
        let is_loop = candidate.walk.iter().any(|node| !seen.insert(*node));
        let (base, gain) = if is_loop {
            let base_walk = erase_loops(&candidate.walk);
            let base_atoms = evaluator
                .contribution(&base_walk)?
                .last()
                .copied()
                .unwrap_or(0.0);
            if base_atoms <= 0.0 || atoms / base_atoms < options.loop_floor {
                continue;
            }
            (Some(base_walk), Some(atoms / base_atoms))
        } else {
            (None, None)
        };
        hits.entry(candidate.target).or_default().push(Hit {
            walk: candidate.walk.clone(),
            by_step,
            atoms,
            base,
            gain,
        });
    }
    let routes_integrated = evaluator.integrated;

    // ---- assemble
    let mut targets_out = Vec::with_capacity(target_names.len());
    for name in &target_names {
        let total = input.final_atoms.get(name).copied().unwrap_or(0.0);
        let mut target_hits = name_to_node
            .get(name.as_str())
            .and_then(|node| hits.remove(node))
            .unwrap_or_default();
        target_hits.sort_by(|a, b| {
            b.atoms
                .partial_cmp(&a.atoms)
                .unwrap_or(Ordering::Equal)
                .then_with(|| a.walk.cmp(&b.walk))
        });
        let paths_dropped = target_hits.len().saturating_sub(options.max_paths);
        target_hits.truncate(options.max_paths);
        let paths_sum: f64 = target_hits.iter().map(|hit| hit.atoms).sum();
        let loop_sum: f64 = target_hits
            .iter()
            .filter(|hit| hit.base.is_some())
            .map(|hit| hit.atoms)
            .sum();
        let share = |atoms: f64| if total > 0.0 { atoms / total } else { 0.0 };
        let mut generic: BTreeMap<String, (usize, f64)> = BTreeMap::new();
        let mut paths = Vec::with_capacity(target_hits.len());
        for hit in &target_hits {
            let nuclides: Vec<String> = hit
                .walk
                .iter()
                .map(|&node| node_label(input, node).to_owned())
                .collect();
            let edges: Vec<String> = hit
                .walk
                .windows(2)
                .map(|w| edge_label(input, w[0], w[1]))
                .collect();
            let key = if edges.is_empty() {
                "(none)".to_owned()
            } else {
                edges.join(" ")
            };
            let entry = generic.entry(key).or_insert((0, 0.0));
            entry.0 += 1;
            entry.1 += hit.atoms;
            paths.push(PathRoute {
                source: nuclides[0].clone(),
                nuclides,
                edges,
                atoms_per_g: hit.atoms,
                fraction: share(hit.atoms),
                atoms_per_g_by_step: options.by_step.then(|| hit.by_step.clone()),
                is_loop: hit.base.is_some(),
                loop_gain: hit.gain,
                base_path: hit.base.as_ref().map(|base| {
                    base.iter()
                        .map(|&node| node_label(input, node).to_owned())
                        .collect()
                }),
            });
        }
        let mut generic: Vec<GenericPath> = generic
            .into_iter()
            .map(|(edge_types, (n_paths, atoms))| GenericPath {
                edge_types,
                n_paths,
                atoms_per_g: atoms,
                fraction: share(atoms),
            })
            .collect();
        generic.sort_by(|a, b| {
            b.atoms_per_g
                .partial_cmp(&a.atoms_per_g)
                .unwrap_or(Ordering::Equal)
                .then_with(|| a.edge_types.cmp(&b.edge_types))
        });
        targets_out.push(TargetPaths {
            target: name.clone(),
            total_atoms_per_g: total,
            paths_atoms_per_g: paths_sum,
            residual_atoms_per_g: total - paths_sum,
            residual_fraction: share(total - paths_sum),
            explained_fraction: share(paths_sum),
            loop_atoms_per_g: loop_sum,
            paths_dropped_by_cap: paths_dropped,
            candidates_dropped_by_cap: name_to_node
                .get(name.as_str())
                .and_then(|node| dropped_by_target.get(node))
                .copied()
                .unwrap_or(0),
            search_truncated: name_to_node
                .get(name.as_str())
                .is_some_and(|node| truncated_by_target.contains_key(node)),
            truncated_sources: name_to_node
                .get(name.as_str())
                .and_then(|node| truncated_by_target.get(node))
                .cloned()
                .unwrap_or_default(),
            paths,
            generic,
        });
    }
    Ok(PathwayReport {
        schema: "actinv-pathways-1",
        method: "exact chain-system integration of pruned walk enumeration",
        options: options.clone(),
        sources: sources.into_iter().map(|source| source.2).collect(),
        explored_walks: explored,
        routes_integrated,
        candidates_dropped_by_cap: candidates_dropped,
        search_truncated: truncated,
        notes,
        targets: targets_out,
    })
}
