//! The covariance blocks an uncertainty setup reads: only the targets its active rows belong to, kept for later runs
//! of the same preparation.
use super::*;

/// The stored covariance blocks of a few targets, in the sidecar's order, with their values copied out of the file.
pub(super) struct CovarianceSubset {
    /// The kept blocks and every grid; value offsets are rebased onto the kept values.
    pub(super) library: covariance::CovarianceLibrary,
    /// The targets whose blocks were kept, every block of each.
    targets: BTreeSet<usize>,
}

impl PreparedCovariance {
    /// The covariance blocks of `targets`, read from the sidecar the run was prepared with and kept for later runs of
    /// this preparation. A cached read that covers `targets` is reused; otherwise the union of both is read, so a
    /// prepared run that serves many spectra reads the file once per growth.
    pub(super) fn subset(
        &self,
        targets: &BTreeSet<usize>,
    ) -> Result<std::sync::Arc<CovarianceSubset>, String> {
        let mut cached = self
            .subset
            .lock()
            .map_err(|_| "covariance subset cache lock poisoned")?;
        if let Some(subset) = cached
            .as_ref()
            .filter(|subset| targets.is_subset(&subset.targets))
        {
            return Ok(subset.clone());
        }
        let wanted: BTreeSet<usize> = match cached.as_ref() {
            Some(subset) => subset.targets.union(targets).copied().collect(),
            None => targets.clone(),
        };
        // The values are not held from preparation, so they come from the file again; it must still be the file
        // that was verified when the run was prepared.
        let computed = file_sha256(&self.path)?;
        if !computed.eq_ignore_ascii_case(&self.sha256) {
            return Err(format!(
                "covariance sidecar {} changed since it was prepared: SHA-256 {computed}, prepared with {}",
                self.path, self.sha256
            ));
        }
        let library = covariance::read_npz_targets(&self.path, &wanted)?;
        let subset = std::sync::Arc::new(CovarianceSubset {
            library,
            targets: wanted,
        });
        *cached = Some(subset.clone());
        Ok(subset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn component(mat: i32, mt: i32, values: Vec<f64>) -> covariance::ParsedComponent {
        covariance::ParsedComponent {
            mat,
            mt,
            mt1: mt,
            lb: 5,
            kind: covariance::ComponentKind::Relative,
            row_grid: vec![1.0, 3.0, 5.0],
            column_grid: vec![1.0, 3.0, 5.0],
            values,
        }
    }

    fn prepared(path: &std::path::Path) -> PreparedCovariance {
        let library = covariance::CovarianceLibrary::from_parsed([
            (0, component(1, 102, vec![0.04, 0.01, 0.01, 0.09])),
            (1, component(2, 102, vec![0.05, 0.0, 0.0, 0.06])),
            (0, component(1, 16, vec![0.02, 0.0, 0.0, 0.05])),
            (2, component(3, 102, vec![0.07, 0.0, 0.0, 0.08])),
        ])
        .unwrap();
        covariance::write_npz(path, &library).unwrap();
        let path = path.display().to_string();
        PreparedCovariance {
            sha256: file_sha256(&path).unwrap(),
            index_path: String::new(),
            index_sha256: String::new(),
            index: serde_json::Value::Null,
            path,
            subset: Mutex::default(),
        }
    }

    #[test]
    fn the_cache_grows_to_the_union_and_serves_covered_requests_without_reading() {
        let path = std::env::temp_dir().join(format!(
            "actinv-covariance-subset-{}.npz",
            std::process::id()
        ));
        let prepared = prepared(&path);
        let full = covariance::read_npz(&path).unwrap();

        let first = prepared.subset(&BTreeSet::from([1])).unwrap();
        assert_eq!(first.library.components.len(), 1);
        assert_eq!(first.library.components[0].target, 1);
        // A covered request is the cached read itself.
        assert!(std::sync::Arc::ptr_eq(
            &first,
            &prepared.subset(&BTreeSet::from([1])).unwrap()
        ));
        assert!(std::sync::Arc::ptr_eq(
            &first,
            &prepared.subset(&BTreeSet::new()).unwrap()
        ));

        // A different target set grows the cache to the union, in the sidecar's order.
        let second = prepared.subset(&BTreeSet::from([0])).unwrap();
        let targets: Vec<usize> = second
            .library
            .components
            .iter()
            .map(|component| component.target)
            .collect();
        assert_eq!(targets, vec![0, 1, 0]);
        let third = prepared.subset(&BTreeSet::from([0, 1])).unwrap();
        assert!(std::sync::Arc::ptr_eq(&second, &third));
        for kept in &third.library.components {
            let original = full
                .components
                .iter()
                .find(|component| (component.target, component.mt) == (kept.target, kept.mt))
                .unwrap();
            assert_eq!(
                full.values[original.value_offset..][..original.value_len],
                third.library.values[kept.value_offset..][..kept.value_len]
            );
        }

        // The file must still be the one prepared with before values are read again.
        let mut bytes = std::fs::read(&path).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        std::fs::write(&path, bytes).unwrap();
        let error = prepared
            .subset(&BTreeSet::from([2]))
            .err()
            .expect("a changed sidecar is refused");
        assert!(error.contains("changed since it was prepared"), "{error}");
        std::fs::remove_file(path).unwrap();
    }
}
