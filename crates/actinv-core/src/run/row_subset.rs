//! The activation-library rows an uncertainty setup reads: the whole targets its active rows belong to, kept
//! with their original row numbers so the solve's non-dense library and the covariance collapse agree on rows.
use super::*;

/// The rows of a few targets of the activation library, as a dense [`library::Library`] numbered from zero, and
/// the map between those numbers and the full library's. The covariance collapse and the flux channel need group
/// cross sections, which the solve's groupwise or collapsed library does not keep for every row.
pub(super) struct RowSubset {
    /// The kept rows, in the full library's order.
    pub(super) library: library::Library,
    /// The full-library row number of each kept row, ascending.
    original_row: Vec<usize>,
    /// The kept row number of each full-library row that was kept.
    subset_of: HashMap<usize, usize>,
    /// The targets whose rows were kept, every row of each.
    targets: BTreeSet<usize>,
}

impl RowSubset {
    pub(super) fn new(subset: library::TargetSubset, targets: BTreeSet<usize>) -> Self {
        let subset_of = subset
            .original_row
            .iter()
            .enumerate()
            .map(|(kept, &original)| (original, kept))
            .collect();
        Self {
            library: subset.library,
            original_row: subset.original_row,
            subset_of,
            targets,
        }
    }

    /// The rows of `targets` copied out of a library held whole.
    pub(super) fn from_dense(dense: &library::Library, targets: &BTreeSet<usize>) -> Self {
        let original_row: Vec<usize> = dense
            .rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| targets.contains(&row.target).then_some(index))
            .collect();
        let mut sig = Vec::with_capacity(original_row.len() * dense.ngroups);
        for &index in &original_row {
            sig.extend_from_slice(dense.sigma(index));
        }
        let library = library::Library {
            rows: original_row
                .iter()
                .map(|&index| dense.rows[index])
                .collect(),
            sig,
            ngroups: dense.ngroups,
            bounds: dense.bounds.clone(),
        };
        Self::new(
            library::TargetSubset {
                library,
                original_row,
            },
            targets.clone(),
        )
    }

    /// Whether every row of every target in `targets` is kept.
    pub(super) fn covers(&self, targets: &BTreeSet<usize>) -> bool {
        targets.is_subset(&self.targets)
    }

    /// The targets whose rows are kept.
    pub(super) fn targets(&self) -> &BTreeSet<usize> {
        &self.targets
    }

    /// The kept row number of full-library row `original`.
    pub(super) fn to_subset(&self, original: usize) -> Result<usize, String> {
        self.subset_of.get(&original).copied().ok_or_else(|| {
            format!(
                "activation row {original} is outside the rows read for uncertainty propagation"
            )
        })
    }

    /// The full-library row number of kept row `kept`.
    pub(super) fn to_original(&self, kept: usize) -> usize {
        self.original_row[kept]
    }

    /// Whether the kept rows are rows `rows` of the library the run solves with, with its group boundaries.
    fn matches(&self, rows: &[library::Row], boundaries_ev: &[f64]) -> bool {
        self.library.bounds.len() == boundaries_ev.len()
            && self
                .library
                .bounds
                .iter()
                .zip(boundaries_ev)
                .all(|(a, b)| a.to_bits() == b.to_bits())
            && self
                .original_row
                .iter()
                .zip(&self.library.rows)
                .all(|(&original, row)| rows.get(original) == Some(row))
    }
}

impl PreparedRun {
    /// The rows of `targets` for the uncertainty setup, read from the activation library the run solves with and
    /// kept for later runs of this preparation. A cached read that covers `targets` is reused; otherwise the
    /// union of both is read, so a prepared run that serves many spectra reads the file once per growth.
    pub(super) fn uncertainty_rows(
        &self,
        targets: &BTreeSet<usize>,
    ) -> Result<std::sync::Arc<RowSubset>, String> {
        let mut cached = self
            .uncertainty_rows
            .lock()
            .map_err(|_| "uncertainty row cache lock poisoned")?;
        if let Some(subset) = cached.as_ref().filter(|subset| subset.covers(targets)) {
            return Ok(subset.clone());
        }
        let wanted: BTreeSet<usize> = match cached.as_ref() {
            Some(subset) => subset.targets().union(targets).copied().collect(),
            None => targets.clone(),
        };
        let subset = match self.library.dense() {
            Some(dense) => RowSubset::from_dense(dense, &wanted),
            None => {
                // The solve's library no longer holds every group's cross section, so the rows come from the
                // file again; it must still be the file that was verified when the run was prepared.
                let computed = file_sha256(&self.library_path)?;
                if !computed.eq_ignore_ascii_case(&self.library_sha) {
                    return Err(format!(
                        "activation library {} changed since it was prepared: SHA-256 {computed}, \
                         prepared with {}",
                        self.library_path, self.library_sha
                    ));
                }
                let read = match memory_input(&self.library_path) {
                    Some(inputs) => library::read_npz_target_subset_bytes(
                        &inputs?[&self.library_path],
                        &wanted,
                    )?,
                    None => library::read_npz_target_subset_after_sha256_verification(
                        &self.library_path,
                        &wanted,
                    )?,
                };
                RowSubset::new(read, wanted)
            }
        };
        if !subset.matches(self.library.rows(), self.library.boundaries_ev()) {
            return Err(format!(
                "activation library {} does not match the rows and group boundaries the run was prepared with",
                self.library_path
            ));
        }
        let subset = std::sync::Arc::new(subset);
        *cached = Some(subset.clone());
        Ok(subset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(target: usize, mt: i32) -> library::Row {
        library::Row {
            target,
            mt,
            zap: -1,
            lfs: 0,
            lmf: 3,
        }
    }

    fn three_targets() -> library::Library {
        library::Library {
            rows: vec![
                row(0, 102),
                row(1, 102),
                row(2, 16),
                row(1, 16),
                row(2, 102),
            ],
            sig: (0..15).map(f64::from).collect(),
            ngroups: 3,
            bounds: vec![1.0, 2.0, 3.0, 4.0],
        }
    }

    #[test]
    fn subset_keeps_whole_targets_and_translates_both_ways() {
        let dense = three_targets();
        let subset = RowSubset::from_dense(&dense, &BTreeSet::from([1, 2]));
        assert_eq!(subset.library.rows.len(), 4);
        for original in [1, 2, 3, 4] {
            let kept = subset.to_subset(original).unwrap();
            assert_eq!(subset.to_original(kept), original);
            assert_eq!(subset.library.rows[kept], dense.rows[original]);
            assert_eq!(subset.library.sigma(kept), dense.sigma(original));
        }
        // Order is the full library's, so ascending original rows stay ascending.
        assert!((0..3).all(|kept| subset.to_original(kept) < subset.to_original(kept + 1)));
        assert!(subset.to_subset(0).is_err());
        assert!(subset.covers(&BTreeSet::from([2])));
        assert!(!subset.covers(&BTreeSet::from([0, 2])));
        assert!(subset.matches(&dense.rows, &dense.bounds));
        assert!(!subset.matches(&dense.rows, &[1.0, 2.0, 3.0, 5.0]));
    }
}
