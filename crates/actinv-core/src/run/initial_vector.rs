//! Stage 18 of a run: the start vector: the reservoir's unit state in trace mode, the bulk atoms (and the unit state when a feed is declared) in coupled mode.
use super::*;

impl PreparedRun {
    /// Stage 18 of a run: the start vector: the reservoir's unit state in trace mode, the bulk atoms (and the unit state when a feed is declared) in coupled mode.
    pub(super) fn initial_vector(
        &self,
        n_total: usize,
        ch: &chain::Chain,
        mode: &str,
        bulk: &HashMap<usize, f64>,
        has_feed: bool,
    ) -> Vec<f64> {
        let mut n0 = vec![0.0f64; n_total];
        if mode == "trace" {
            n0[ch.unit] = 1.0;
        } else {
            for (c, v) in bulk {
                n0[*c] = *v;
            }
            if has_feed {
                n0[ch.unit] = 1.0;
            }
        }
        n0
    }
}
