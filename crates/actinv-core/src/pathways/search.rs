//! Route search: the weighted graph, the pruned depth-first search, loop erasure and per-walk integration.

use super::*;

// ---- search ---------------------------------------------------------------------------------------------------

pub(super) struct Graph {
    pub(super) n_tracked: usize,
    durations: Vec<f64>,
    /// per step, per node: total removal rate (s^-1, nonnegative)
    removal: Vec<Vec<f64>>,
    /// per step: `(from, to)` -> edge rate (s^-1, or atoms g^-1 s^-1 from a reservoir)
    rate: Vec<HashMap<(usize, usize), f64>>,
    /// adjacency over the union of the steps
    out: Vec<Vec<usize>>,
    /// Upper bound on the fraction of atoms that ever enter `from` and leave through the edge to `to`:
    /// `min(max_s rate_s / removal_s, sum_s rate_s dt_s)`. The first bound is conservation, the second is
    /// `N <= cumulative inflow`. For a reservoir the removal is zero, so the bound is the atoms supplied.
    weight: HashMap<(usize, usize), f64>,
}

impl Graph {
    pub(super) fn build(input: &PathwayInput) -> Result<Self, String> {
        let n_tracked = input.node_names.len();
        let n_nodes = n_tracked + input.reservoirs.len();
        let mut durations = Vec::with_capacity(input.steps.len());
        let mut removal = Vec::with_capacity(input.steps.len());
        let mut rate = Vec::with_capacity(input.steps.len());
        let mut out_sets: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n_nodes];
        for step in &input.steps {
            let mut step_removal = vec![0.0f64; n_nodes];
            let mut step_rate: HashMap<(usize, usize), f64> = HashMap::new();
            for &(to, from, value) in &step.edges {
                if to >= n_tracked || from >= n_tracked {
                    return Err(format!(
                        "pathway edge ({to}, {from}) is outside the {n_tracked} tracked nodes"
                    ));
                }
                if to == from {
                    step_removal[from] -= value;
                } else if value > 0.0 {
                    *step_rate.entry((from, to)).or_insert(0.0) += value;
                    out_sets[from].insert(to);
                }
            }
            for &(to, reservoir, value) in &step.feeds {
                if to >= n_tracked || reservoir >= input.reservoirs.len() {
                    return Err(format!(
                        "pathway feed ({to}, {reservoir}) is outside the graph"
                    ));
                }
                if value > 0.0 {
                    let from = n_tracked + reservoir;
                    *step_rate.entry((from, to)).or_insert(0.0) += value;
                    out_sets[from].insert(to);
                }
            }
            for x in step_removal.iter_mut() {
                if *x < 0.0 {
                    *x = 0.0;
                }
            }
            durations.push(step.duration_s);
            removal.push(step_removal);
            rate.push(step_rate);
        }
        let mut weight = HashMap::new();
        for (from, targets) in out_sets.iter().enumerate() {
            for &to in targets {
                let mut ratio = 0.0f64;
                let mut cumulative = 0.0f64;
                for (s, step_rate) in rate.iter().enumerate() {
                    if let Some(&r) = step_rate.get(&(from, to)) {
                        cumulative += r * durations[s];
                        let loss = removal[s][from];
                        ratio = ratio.max(if loss > 0.0 { r / loss } else { f64::INFINITY });
                    }
                }
                weight.insert((from, to), ratio.min(cumulative));
            }
        }
        let out: Vec<Vec<usize>> = out_sets
            .into_iter()
            .map(|set| set.into_iter().collect())
            .collect();
        Ok(Self {
            n_tracked,
            durations,
            removal,
            rate,
            out,
            weight,
        })
    }

    /// Atoms at every node of the chain system for `walk`, after each schedule step, starting from `initial`
    /// atoms at the first node.
    fn history(&self, walk: &[usize], initial: f64) -> Result<Vec<Vec<f64>>, String> {
        let mut v = vec![0.0; walk.len()];
        v[0] = initial;
        let mut out = Vec::with_capacity(self.durations.len());
        for s in 0..self.durations.len() {
            let diag: Vec<f64> = walk.iter().map(|&u| -self.removal[s][u]).collect();
            let sub: Vec<f64> = walk
                .windows(2)
                .map(|w| self.rate[s].get(&(w[0], w[1])).copied().unwrap_or(0.0))
                .collect();
            chain_step(&diag, &sub, self.durations[s], &mut v)?;
            out.push(v.clone());
        }
        Ok(out)
    }
}

pub(super) struct Candidate {
    pub(super) target: usize,
    pub(super) walk: Vec<usize>,
    pub(super) bound: f64,
}

pub(super) struct Search<'a> {
    pub(super) graph: &'a Graph,
    pub(super) max_depth: usize,
    /// branches whose bound falls under this are pruned
    pub(super) floor_min: f64,
    pub(super) target_floor: &'a HashMap<usize, f64>,
    /// tree nodes this search may visit
    pub(super) limit: usize,
    pub(super) explored: usize,
    pub(super) truncated: bool,
    pub(super) found: Vec<Candidate>,
}

impl Search<'_> {
    pub(super) fn dfs(&mut self, walk: &mut Vec<usize>, bound: f64) {
        if self.explored >= self.limit {
            self.truncated = true;
            return;
        }
        self.explored += 1;
        let node = walk[walk.len() - 1];
        if let Some(&floor) = self.target_floor.get(&node) {
            if bound >= floor {
                self.found.push(Candidate {
                    target: node,
                    walk: walk.clone(),
                    bound,
                });
            }
        }
        if walk.len() > self.max_depth {
            return;
        }
        let graph = self.graph;
        for &next in &graph.out[node] {
            let next_bound = bound * graph.weight[&(node, next)];
            if next_bound >= self.floor_min {
                walk.push(next);
                self.dfs(walk, next_bound);
                walk.pop();
            }
        }
    }
}

/// Chronological loop erasure: drop every cycle, keeping the first visit of each node.
pub(super) fn erase_loops(walk: &[usize]) -> Vec<usize> {
    let mut stack: Vec<usize> = Vec::with_capacity(walk.len());
    for &node in walk {
        match stack.iter().position(|&n| n == node) {
            Some(at) => stack.truncate(at + 1),
            None => stack.push(node),
        }
    }
    stack
}

/// Per-walk integration with a prefix cache: the chain system of a long walk contains the exact contribution
/// of every prefix, so integrating the longest candidates first fills the cache for the shorter ones.
pub(super) struct Evaluator<'a> {
    pub(super) graph: &'a Graph,
    pub(super) initial: &'a HashMap<usize, f64>,
    pub(super) cache: HashMap<Vec<usize>, Vec<f64>>,
    pub(super) integrated: usize,
}

impl Evaluator<'_> {
    /// Atoms at the walk's last node after each schedule step.
    pub(super) fn contribution(&mut self, walk: &[usize]) -> Result<Vec<f64>, String> {
        if let Some(found) = self.cache.get(walk) {
            return Ok(found.clone());
        }
        let start = self.initial.get(&walk[0]).copied().unwrap_or(0.0);
        let history = self.graph.history(walk, start)?;
        self.integrated += 1;
        for j in 0..walk.len() {
            self.cache
                .entry(walk[..=j].to_vec())
                .or_insert_with(|| history.iter().map(|row| row[j]).collect());
        }
        Ok(self.cache[walk].clone())
    }
}
