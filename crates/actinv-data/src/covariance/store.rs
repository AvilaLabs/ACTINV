//! Construction, validation and merging of the stored covariance library.

use super::grid::checked_grid;
use super::*;

impl CovarianceLibrary {
    /// Builds a validated library from `(target, component)` pairs, sharing identical energy grids.
    pub fn from_parsed(
        components: impl IntoIterator<Item = (usize, ParsedComponent)>,
    ) -> Result<Self, String> {
        let mut library = Self::default();
        let mut grids: BTreeMap<Vec<u64>, usize> = BTreeMap::new();
        for (target, component) in components {
            let mut intern = |grid: Vec<f64>, stored: &mut Vec<Vec<f64>>| {
                let key: Vec<u64> = grid.iter().map(|value| value.to_bits()).collect();
                if let Some(index) = grids.get(&key) {
                    *index
                } else {
                    let index = stored.len();
                    stored.push(grid);
                    grids.insert(key, index);
                    index
                }
            };
            let row_grid = intern(component.row_grid, &mut library.grids);
            let column_grid = intern(component.column_grid, &mut library.grids);
            let value_offset = library.values.len();
            let value_len = component.values.len();
            library.values.extend(component.values);
            library.components.push(StoredComponent {
                target,
                mt: component.mt,
                mt1: component.mt1,
                lb: component.lb,
                kind: component.kind,
                row_grid,
                column_grid,
                value_offset,
                value_len,
            });
        }
        library.validate()?;
        Ok(library)
    }

    /// Checks the grids, values and components, erroring on the first inconsistency.
    pub fn validate(&self) -> Result<(), String> {
        self.validate_grids()?;
        if self.values.iter().any(|value| !value.is_finite()) {
            return Err("covariance sidecar contains a nonfinite value".into());
        }
        self.validate_components(self.values.len())
    }

    pub(super) fn validate_grids(&self) -> Result<(), String> {
        for (index, grid) in self.grids.iter().enumerate() {
            checked_grid(grid.clone(), &format!("covariance grid {index}"))?;
        }
        Ok(())
    }

    /// Checks every component against the grids and a value array of `value_count` elements, which need not be
    /// held: a subset read validates the whole component table this way before it keeps any values.
    pub(super) fn validate_components(&self, value_count: usize) -> Result<(), String> {
        for (index, component) in self.components.iter().enumerate() {
            let expected_kind = match component.lb {
                0 => ComponentKind::Absolute,
                1..=6 => ComponentKind::Relative,
                8 => ComponentKind::ShortRange8,
                9 => ComponentKind::ShortRange9,
                RELATIVE_FACTOR_LB => ComponentKind::RelativeFactor,
                value => {
                    return Err(format!(
                        "component {index} has unsupported covariance representation LB={value}"
                    ));
                }
            };
            if component.kind != expected_kind {
                return Err(format!(
                    "component {index} LB={} has kind {:?}, expected {:?}",
                    component.lb, component.kind, expected_kind
                ));
            }
            let row_grid = self.grids.get(component.row_grid).ok_or_else(|| {
                format!(
                    "component {index} row grid {} is absent",
                    component.row_grid
                )
            })?;
            let column_grid = self.grids.get(component.column_grid).ok_or_else(|| {
                format!(
                    "component {index} column grid {} is absent",
                    component.column_grid
                )
            })?;
            let expected = match component.kind {
                ComponentKind::Absolute | ComponentKind::Relative => (row_grid.len() - 1)
                    .checked_mul(column_grid.len() - 1)
                    .ok_or("covariance component dimensions overflow")?,
                ComponentKind::ShortRange8 | ComponentKind::ShortRange9 => {
                    if component.row_grid != component.column_grid || component.mt != component.mt1
                    {
                        return Err(format!(
                            "component {index} short-range covariance is not a self matrix"
                        ));
                    }
                    row_grid.len() - 1
                }
                ComponentKind::RelativeFactor => {
                    let bins = row_grid.len() - 1;
                    if component.row_grid != component.column_grid {
                        return Err(format!(
                            "component {index} (target {}, MT{}) MF=32 factor does not have one grid for rows and columns",
                            component.target, component.mt
                        ));
                    }
                    if component.value_len == 0 || component.value_len % bins != 0 {
                        return Err(format!(
                            "component {index} (target {}, MT{}) MF=32 factor has {} values, not a nonzero multiple of its {bins} bins",
                            component.target, component.mt, component.value_len
                        ));
                    }
                    component.value_len
                }
            };
            if component.value_len != expected
                || component
                    .value_offset
                    .checked_add(component.value_len)
                    .is_none_or(|end| end > value_count)
            {
                return Err(format!(
                    "component {index} has invalid value range {}+{}; expected {expected}",
                    component.value_offset, component.value_len
                ));
            }
        }
        Ok(())
    }

    pub(super) fn append(
        &mut self,
        other: Self,
        known: &mut BTreeMap<Vec<u64>, usize>,
    ) -> Result<(), String> {
        other.validate()?;
        let mut remap = Vec::with_capacity(other.grids.len());
        for grid in other.grids {
            let key: Vec<u64> = grid.iter().map(|value| value.to_bits()).collect();
            let mapped = if let Some(index) = known.get(&key) {
                *index
            } else {
                let index = self.grids.len();
                self.grids.push(grid);
                known.insert(key, index);
                index
            };
            remap.push(mapped);
        }
        let base = self.values.len();
        self.values.extend(other.values);
        for component in other.components {
            self.components.push(StoredComponent {
                row_grid: remap[component.row_grid],
                column_grid: remap[component.column_grid],
                value_offset: base + component.value_offset,
                ..component
            });
        }
        // Each checkpoint is validated above. The combined library is validated once by
        // `write_npz`; validating the full growing prefix here makes a corpus build quadratic.
        Ok(())
    }
}
