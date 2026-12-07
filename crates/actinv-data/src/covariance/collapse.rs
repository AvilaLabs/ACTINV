//! Spectrum collapse of the stored covariance onto activation-library reaction rows.

use super::grid::symmetric_eigen_extremes;
use super::*;

/// How far a state-resolved row may sit above its reaction total and still count as part of it: library rows that
/// carry a reaction's whole total match it only to rounding.
const SHARE_ROUNDING: f64 = 1e-6;

/// A state-resolved row's share of its reaction total in one group, or `None` where the share is undefined: the total
/// is zero there, or the row exceeds it by more than rounding. TENDL-2025 has MF=10 rows far above their MF=3 total
/// near thresholds; an absolute component's perturbation of the total, carried through such a share, would grow
/// without bound.
fn state_share(row: f64, total: f64) -> Option<f64> {
    (total > 0.0 && row <= total * (1.0 + SHARE_ROUNDING)).then(|| row / total)
}

impl CovarianceLibrary {
    /// Per activation group, whether (target, MT)'s self-covariance has a positive variance anywhere over the group:
    /// the diagonal of a square relative or absolute block, or a short-range (LB=8/9) factor, on a covariance bin that
    /// overlaps it. A rectangular self block's diagonal is not defined and adds nothing. `components` are the indices
    /// of the self components of (target, MT), in stored order.
    fn variance_reaches(&self, library: &Library, components: &[usize]) -> Vec<bool> {
        let mut reaches = vec![false; library.ngroups];
        for component in components.iter().map(|&index| &self.components[index]) {
            let grid = &self.grids[component.row_grid];
            let bins = grid.len() - 1;
            let values = self.component_values(component);
            let positive: Vec<bool> = match component.kind {
                ComponentKind::Relative | ComponentKind::Absolute => {
                    if component.row_grid != component.column_grid || values.len() != bins * bins {
                        continue;
                    }
                    (0..bins)
                        .map(|bin| values[bin * bins + bin] > 0.0)
                        .collect()
                }
                ComponentKind::ShortRange8 | ComponentKind::ShortRange9 => {
                    values.iter().map(|value| *value > 0.0).collect()
                }
                // The diagonal of F F^T is the row's sum of squares; `validate` fixed `values.len()` as a multiple
                // of `bins`.
                ComponentKind::RelativeFactor => values
                    .chunks_exact(values.len() / bins)
                    .map(|row| row.iter().map(|value| value * value).sum::<f64>() > 0.0)
                    .collect(),
            };
            // Both grids are strictly increasing (`validate`), so group [low, high) and bin [lo, hi) overlap with
            // positive width exactly when high > lo and low < hi: the groups a bin reaches are one contiguous run.
            let bounds = &library.bounds;
            for (bin, _) in positive
                .iter()
                .enumerate()
                .filter(|(_, positive)| **positive)
            {
                let (lo, hi) = (grid[bin], grid[bin + 1]);
                let first = bounds[1..].partition_point(|&high| high <= lo);
                let last = bounds[..library.ngroups].partition_point(|&low| low < hi);
                for reached in reaches.iter_mut().take(last).skip(first) {
                    *reached = true;
                }
            }
        }
        reaches
    }

    fn component_values(&self, component: &StoredComponent) -> &[f64] {
        &self.values[component.value_offset..component.value_offset + component.value_len]
    }

    fn base_rows(library: &Library) -> HashMap<(usize, i32), usize> {
        library
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.zap == -1)
            .map(|(index, row)| ((row.target, row.mt), index))
            .collect()
    }

    /// The response of one side on the energy bins of `grid`: its flux density times the row's
    /// cross section (`relative`) or the row's share of its reaction (absolute components).
    fn vector_for_grid(
        library: &Library,
        side: &Side<'_>,
        grid: &[f64],
        relative: bool,
    ) -> Result<Vec<f64>, String> {
        let row_sigma = library.sigma(side.row);
        let base_sigma = library.sigma(side.base);
        let mut vector = vec![0.0; grid.len() - 1];
        for (group, &group_flux) in side.flux.iter().enumerate() {
            if group_flux == 0.0 {
                continue;
            }
            let low = library.bounds[group];
            let high = library.bounds[group + 1];
            let density = group_flux * (side.scale)(group) / (high - low) / side.total;
            let multiplier = if relative {
                row_sigma[group]
            } else if side.row == side.base {
                1.0
            } else {
                // Where a state-resolved row has no defined share of its reaction total, it takes no part of the
                // reaction's perturbation; those groups are reported in `uncovered_rate_fraction`.
                state_share(row_sigma[group], base_sigma[group]).unwrap_or(0.0)
            };
            if multiplier == 0.0 {
                continue;
            }
            for bin in 0..grid.len() - 1 {
                let width = (high.min(grid[bin + 1]) - low.max(grid[bin])).max(0.0);
                if width > 0.0 {
                    vector[bin] += density * width * multiplier;
                }
            }
        }
        Ok(vector)
    }

    /// The response vector of one side on a component grid; a zero-total spectrum gives a zero
    /// vector rather than a NaN.
    fn response_vector(
        &self,
        library: &Library,
        side: &Side<'_>,
        grid: usize,
        relative: bool,
    ) -> Result<Vec<f64>, String> {
        if side.total == 0.0 {
            return Ok(vec![0.0; self.grids[grid].len() - 1]);
        }
        Self::vector_for_grid(library, side, &self.grids[grid], relative)
    }

    /// The value of one MF=33 component between two sides, reusing response vectors already
    /// collapsed for an earlier pair.
    fn component_value(
        &self,
        component: &StoredComponent,
        library: &Library,
        left: &Side<'_>,
        right: &Side<'_>,
        vector_cache: &mut VectorCache,
    ) -> Result<f64, String> {
        match component.kind {
            ComponentKind::Relative | ComponentKind::Absolute | ComponentKind::RelativeFactor => {
                let relative = component.kind != ComponentKind::Absolute;
                let left_key = (left.row, component.row_grid, relative, left.spectrum);
                if let std::collections::hash_map::Entry::Vacant(entry) =
                    vector_cache.entry(left_key)
                {
                    entry.insert(self.response_vector(
                        library,
                        left,
                        component.row_grid,
                        relative,
                    )?);
                }
                let right_key = (right.row, component.column_grid, relative, right.spectrum);
                if let std::collections::hash_map::Entry::Vacant(entry) =
                    vector_cache.entry(right_key)
                {
                    entry.insert(self.response_vector(
                        library,
                        right,
                        component.column_grid,
                        relative,
                    )?);
                }
                let left_vector = vector_cache.get(&left_key).expect("inserted vector");
                let right_vector = vector_cache.get(&right_key).expect("inserted vector");
                Ok(if component.kind == ComponentKind::RelativeFactor {
                    self.factor_component(component, left_vector, right_vector)
                } else {
                    self.matrix_component(component, left_vector, right_vector)
                })
            }
            ComponentKind::ShortRange8 | ComponentKind::ShortRange9 => {
                self.short_component(component, library, left, right)
            }
        }
    }

    fn matrix_component(&self, component: &StoredComponent, left: &[f64], right: &[f64]) -> f64 {
        let matrix = self.component_values(component);
        let columns = right.len();
        let mut sum = 0.0;
        for (row, left_value) in left.iter().enumerate() {
            for (column, right_value) in right.iter().enumerate() {
                sum += left_value * matrix[row * columns + column] * right_value;
            }
        }
        sum
    }

    /// A factor component (F F^T, F being bins x rank row-major) between two response vectors on its grid:
    /// the sum over the rank of (left^T F_k)(right^T F_k).
    fn factor_component(&self, component: &StoredComponent, left: &[f64], right: &[f64]) -> f64 {
        let factor = self.component_values(component);
        let rank = factor.len() / left.len();
        let mut sum = 0.0;
        for k in 0..rank {
            let (mut left_projection, mut right_projection) = (0.0, 0.0);
            for (bin, (left_value, right_value)) in left.iter().zip(right).enumerate() {
                let entry = factor[bin * rank + k];
                left_projection += left_value * entry;
                right_projection += right_value * entry;
            }
            sum += left_projection * right_projection;
        }
        sum
    }

    /// A short-range (LB=8/9) component between two sides. The sides carry separate spectra so the
    /// joint multi-spectrum collapse can evaluate cross-spectrum terms phi_left^T C phi_right; the
    /// single-spectrum collapse passes the same spectrum for both.
    fn short_component(
        &self,
        component: &StoredComponent,
        library: &Library,
        left: &Side<'_>,
        right: &Side<'_>,
    ) -> Result<f64, String> {
        if left.total == 0.0 || right.total == 0.0 {
            return Ok(0.0);
        }
        let grid = &self.grids[component.row_grid];
        let factors = self.component_values(component);
        let left_sigma = library.sigma(left.row);
        let left_base_sigma = library.sigma(left.base);
        let right_sigma = library.sigma(right.row);
        let right_base_sigma = library.sigma(right.base);
        // As in `vector_for_grid`: a row without a defined share of its reaction total takes none there.
        let ratio = |row: usize, base: usize, sigma: &[f64], base_sigma: &[f64], group: usize| {
            if row == base {
                1.0
            } else {
                state_share(sigma[group], base_sigma[group]).unwrap_or(0.0)
            }
        };
        let mut sum = 0.0;
        for group in 0..library.ngroups {
            let left_group_flux = left.flux[group];
            let right_group_flux = right.flux[group];
            if left_group_flux == 0.0 || right_group_flux == 0.0 {
                continue;
            }
            let low = library.bounds[group];
            let high = library.bounds[group + 1];
            let group_width = high - low;
            let left_ratio = ratio(left.row, left.base, left_sigma, left_base_sigma, group);
            let right_ratio = ratio(right.row, right.base, right_sigma, right_base_sigma, group);
            for bin in 0..grid.len() - 1 {
                let segment_width = (high.min(grid[bin + 1]) - low.max(grid[bin])).max(0.0);
                if segment_width == 0.0 {
                    continue;
                }
                let covariance_width = grid[bin + 1] - grid[bin];
                let left_weight = left_group_flux * (left.scale)(group) * segment_width
                    / group_width
                    / left.total;
                let right_weight = right_group_flux * (right.scale)(group) * segment_width
                    / group_width
                    / right.total;
                let variance = match component.kind {
                    ComponentKind::ShortRange8 => factors[bin] * covariance_width / segment_width,
                    ComponentKind::ShortRange9 => {
                        factors[bin] * (1.0 - segment_width / covariance_width)
                    }
                    _ => unreachable!(),
                };
                sum += left_weight * right_weight * left_ratio * right_ratio * variance;
            }
        }
        Ok(sum)
    }

    /// Collapse the represented MF=33 covariance onto selected activation rows under one group-integrated spectrum.
    pub fn collapse(
        &self,
        library: &Library,
        phi: &[f64],
        selected_rows: &[usize],
    ) -> Result<CollapsedCovariance, String> {
        self.collapse_weighted(library, phi, selected_rows, &|_, _| 1.0)
    }

    /// `collapse` with a per-(row, group) multiplicative scale folded into the
    /// flux weighting — the self-shielding convention w_i,g = phi_g * f_i,g
    /// over the shared unweighted total flux, matching `collapse_row_scaled`.
    /// `row_scale(library_row, group)` returns the scale (1.0 = unshielded).
    pub fn collapse_weighted(
        &self,
        library: &Library,
        phi: &[f64],
        selected_rows: &[usize],
        row_scale: &dyn Fn(usize, usize) -> f64,
    ) -> Result<CollapsedCovariance, String> {
        self.collapse_weighted_multi(library, &[phi], selected_rows, row_scale)
    }

    /// Joint collapse over several spectra: parameters are (spectrum, row)
    /// pairs ordered spectrum-major over the covered rows, so parameter
    /// `s * R + p` is covered row `p` collapsed under `phis[s]`. Cross-spectrum
    /// entries are the same MF=33 components collapsed with the left spectrum
    /// on the left and the right spectrum on the right — the exact joint
    /// covariance of one physical per-group perturbation seen through each
    /// step's own weighting.
    pub fn collapse_weighted_multi(
        &self,
        library: &Library,
        phis: &[&[f64]],
        selected_rows: &[usize],
        row_scale: &dyn Fn(usize, usize) -> f64,
    ) -> Result<CollapsedCovariance, String> {
        self.collapse_weighted_multi_sparse(library, phis, selected_rows, row_scale)
            .map(SparseCollapsedCovariance::into_dense)
    }

    /// `collapse_weighted_multi` with the covariance kept sparse, never allocating the `size²` matrix. Parameters
    /// of different targets are never coupled, so each target's rows and columns are assembled in a small dense
    /// block over just that target's parameters, accumulating every component in the same order as one big matrix
    /// would; the blocks are then diagnosed, excluded and emitted as sparse rows. Every stored value is the one the
    /// dense matrix holds at that position, and every position not stored is +0.0 there.
    pub fn collapse_weighted_multi_sparse(
        &self,
        library: &Library,
        phis: &[&[f64]],
        selected_rows: &[usize],
        row_scale: &dyn Fn(usize, usize) -> f64,
    ) -> Result<SparseCollapsedCovariance, String> {
        self.validate()?;

        library.validate()?;
        if phis.is_empty() {
            return Err("covariance collapse requires at least one spectrum".into());
        }
        for phi in phis {
            if phi.len() != library.ngroups
                || phi.iter().any(|value| !value.is_finite() || *value < 0.0)
            {
                return Err(
                    "covariance collapse flux must match the library and be finite/nonnegative"
                        .into(),
                );
            }
        }
        let mut selected = BTreeSet::new();
        for &row in selected_rows {
            if row >= library.rows.len() {
                return Err(format!("selected activation row {row} is out of range"));
            }
            if !selected.insert(row) {
                return Err(format!("duplicate selected activation row {row}"));
            }
        }
        let self_covered: BTreeSet<(usize, i32)> = self
            .components
            .iter()
            .filter(|component| component.mt == component.mt1)
            .map(|component| (component.target, component.mt))
            .collect();
        let mut covered_rows = Vec::new();
        let mut uncovered_rows = Vec::new();
        for row in selected {
            let descriptor = library.rows[row];
            // A state-resolved (MF=10) row takes its reaction's covariance, fully correlated with the reaction
            // total; its isomer-branching (MF=40) uncertainty is outside the band, which says so.
            if self_covered.contains(&(descriptor.target, descriptor.mt)) {
                covered_rows.push(row);
            } else {
                uncovered_rows.push(row);
            }
        }
        let totals: Vec<f64> = phis.iter().map(|phi| phi.iter().sum()).collect();
        let spans: Vec<(usize, usize)> = phis
            .iter()
            .map(|phi| {
                let first = phi
                    .iter()
                    .position(|flux| *flux != 0.0)
                    .unwrap_or(phi.len());
                let last = phi
                    .iter()
                    .rposition(|flux| *flux != 0.0)
                    .map_or(first, |group| group + 1);
                (first, last)
            })
            .collect();
        // Joint parameter list: every covered row under every spectrum,
        // spectrum-major. A row inactive under one spectrum keeps a parameter
        // with zero nominal and zero covariance row — harmless to the solve
        // and keeps the (spectrum, row) indexing regular.
        let n_covered = covered_rows.len();
        let size = n_covered * phis.len();
        let mut row_indices = Vec::with_capacity(size);
        let mut param_spectrum = Vec::with_capacity(size);
        let mut one_group_barns = Vec::with_capacity(size);
        for (spectrum, phi) in phis.iter().enumerate() {
            let (first, last) = spans[spectrum];
            for &row in &covered_rows {
                row_indices.push(row);
                param_spectrum.push(spectrum);
                one_group_barns.push(if totals[spectrum] == 0.0 {
                    0.0
                } else {
                    library.collapse_row_scaled(row, phi, totals[spectrum], first, last, &|group| {
                        row_scale(row, group)
                    })
                });
            }
        }

        let base_rows = Self::base_rows(library);
        // Each (target, MT)'s self components, in stored order, gathered in one pass.
        let mut self_components: HashMap<(usize, i32), Vec<usize>> = HashMap::new();
        for (index, component) in self.components.iter().enumerate() {
            if component.mt == component.mt1 {
                self_components
                    .entry((component.target, component.mt))
                    .or_default()
                    .push(index);
            }
        }
        let mut reaches_by_key: HashMap<(usize, i32), Vec<bool>> = HashMap::new();
        let mut uncovered_rate_fraction = Vec::with_capacity(size);
        for (&row, &spectrum) in row_indices.iter().zip(&param_spectrum) {
            let descriptor = library.rows[row];
            let reaches = reaches_by_key
                .entry((descriptor.target, descriptor.mt))
                .or_insert_with(|| {
                    self.variance_reaches(
                        library,
                        self_components
                            .get(&(descriptor.target, descriptor.mt))
                            .map_or(&[][..], Vec::as_slice),
                    )
                });
            let sigma = library.sigma(row);
            let base_sigma = base_rows
                .get(&(descriptor.target, descriptor.mt))
                .filter(|base| **base != row)
                .map(|base| library.sigma(*base));
            let (mut all, mut outside) = (0.0, 0.0);
            for (group, &flux) in phis[spectrum].iter().enumerate() {
                let rate = flux * row_scale(row, group) * sigma[group];
                if rate == 0.0 {
                    continue;
                }
                all += rate;
                if !reaches[group]
                    || base_sigma
                        .is_some_and(|base| state_share(sigma[group], base[group]).is_none())
                {
                    outside += rate;
                }
            }
            uncovered_rate_fraction.push(if all > 0.0 { outside / all } else { 0.0 });
        }

        if totals.iter().all(|total| *total == 0.0) {
            return Ok(SparseCollapsedCovariance {
                row_indices,
                param_spectrum,
                one_group_barns,
                uncovered_rate_fraction,
                covariance: SparseCovariance::zeros(size),
                uncovered_rows,
                absent_cross_parameter_pairs: n_covered * n_covered.saturating_sub(1) / 2,
                maximum_asymmetry_barn2: 0.0,
                excluded_blocks: Vec::new(),
            });
        }
        let mut by_key: BTreeMap<(usize, i32), Vec<usize>> = BTreeMap::new();
        // Each target's parameters in ascending order, and every parameter's position among them.
        let mut by_target_params: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        let mut local = vec![0usize; size];
        for (parameter, &row_index) in row_indices.iter().enumerate() {
            let row = library.rows[row_index];
            by_key
                .entry((row.target, row.mt))
                .or_default()
                .push(parameter);
            let params = by_target_params.entry(row.target).or_default();
            local[parameter] = params.len();
            params.push(parameter);
        }
        // One dense row-major block per target, over that target's parameters only.
        let mut blocks: BTreeMap<usize, Vec<f64>> = by_target_params
            .iter()
            .map(|(&target, params)| (target, vec![0.0; params.len() * params.len()]))
            .collect();
        let represented_pairs: BTreeSet<(usize, i32, i32)> = self
            .components
            .iter()
            .map(|component| {
                (
                    component.target,
                    component.mt.min(component.mt1),
                    component.mt.max(component.mt1),
                )
            })
            .collect();
        let mut vector_cache = VectorCache::new();

        for component in &self.components {
            let Some(left_parameters) = by_key.get(&(component.target, component.mt)) else {
                continue;
            };
            let Some(right_parameters) = by_key.get(&(component.target, component.mt1)) else {
                continue;
            };
            let width = by_target_params[&component.target].len();
            for &left_parameter in left_parameters {
                let left_row = row_indices[left_parameter];
                let left_spectrum = param_spectrum[left_parameter];
                let left_base = *base_rows
                    .get(&(component.target, component.mt))
                    .ok_or_else(|| {
                        format!(
                            "no loss row for target {}/MT{}",
                            component.target, component.mt
                        )
                    })?;
                for &right_parameter in right_parameters {
                    let right_row = row_indices[right_parameter];
                    let right_spectrum = param_spectrum[right_parameter];
                    let right_base = *base_rows
                        .get(&(component.target, component.mt1))
                        .ok_or_else(|| {
                            format!(
                                "no loss row for target {}/MT{}",
                                component.target, component.mt1
                            )
                        })?;
                    let left = Side {
                        spectrum: left_spectrum,
                        flux: phis[left_spectrum],
                        total: totals[left_spectrum],
                        row: left_row,
                        base: left_base,
                        scale: &|group| row_scale(left_row, group),
                    };
                    let right = Side {
                        spectrum: right_spectrum,
                        flux: phis[right_spectrum],
                        total: totals[right_spectrum],
                        row: right_row,
                        base: right_base,
                        scale: &|group| row_scale(right_row, group),
                    };
                    let value =
                        self.component_value(component, library, &left, &right, &mut vector_cache)?;
                    let block = blocks
                        .get_mut(&component.target)
                        .expect("a block exists for every covered target");
                    block[local[left_parameter] * width + local[right_parameter]] += value;
                    if component.mt != component.mt1 {
                        block[local[right_parameter] * width + local[left_parameter]] += value;
                    }
                }
            }
        }

        // Parameters of different targets are never coupled, so every pair across targets is exactly zero and the
        // largest asymmetry is the largest over each target's block.
        let mut maximum_asymmetry_barn2 = 0.0f64;
        for (target, block) in &blocks {
            let width = by_target_params[target].len();
            for left in 0..width {
                for right in left + 1..width {
                    maximum_asymmetry_barn2 = maximum_asymmetry_barn2
                        .max((block[left * width + right] - block[right * width + left]).abs());
                }
            }
        }
        let mut absent_cross_parameter_pairs = 0usize;
        // Cross-pair absence is a property of the row pair, not the
        // (spectrum, row) parameter pair — count each unordered row pair once.
        for left in 0..n_covered {
            let left_row = library.rows[covered_rows[left]];
            for &right in covered_rows.iter().skip(left + 1) {
                let right_row = library.rows[right];
                if left_row.target != right_row.target
                    || !represented_pairs.contains(&(
                        left_row.target,
                        left_row.mt.min(right_row.mt),
                        left_row.mt.max(right_row.mt),
                    ))
                {
                    absent_cross_parameter_pairs += 1;
                }
            }
        }
        // Frozen P20 defect rules, applied per (target, MT, MT1) block of the
        // assembled matrix. A self block is the principal submatrix over one
        // (target, MT) parameter set; a cross block is the symmetric joint
        // block over two such sets, and only its cross terms are its own
        // contribution. Every block is diagnosed on the unmodified assembled
        // matrix, so a defective self block cascades into any joint block
        // that contains it. Excluded blocks contribute nothing.

        let mut by_target: BTreeMap<usize, Vec<i32>> = BTreeMap::new();
        for &(target, mt) in by_key.keys() {
            by_target.entry(target).or_default().push(mt);
        }
        let mut excluded_blocks = Vec::new();
        for (&target, mts) in &by_target {
            let target_block = &blocks[&target];
            let width = by_target_params[&target].len();
            for (a_index, &mt_a) in mts.iter().enumerate() {
                for &mt_b in &mts[a_index..] {
                    let is_self = mt_a == mt_b;
                    if !is_self && !represented_pairs.contains(&(target, mt_a, mt_b)) {
                        continue;
                    }
                    let mut joint = by_key[&(target, mt_a)].clone();
                    if !is_self {
                        joint.extend_from_slice(&by_key[&(target, mt_b)]);
                    }
                    joint.sort_unstable();
                    let n = joint.len();
                    let mut max_asymmetry = 0.0f64;
                    let mut max_entry = 0.0f64;
                    let mut symmetric = vec![0.0f64; n * n];
                    for (i, &pi) in joint.iter().enumerate() {
                        for (j, &pj) in joint.iter().enumerate() {
                            let bij = target_block[local[pi] * width + local[pj]];
                            let bji = target_block[local[pj] * width + local[pi]];
                            max_asymmetry = max_asymmetry.max((bij - bji).abs());
                            max_entry = max_entry.max(bij.abs());
                            symmetric[i * n + j] = 0.5 * (bij + bji);
                        }
                    }
                    if max_asymmetry > 1e-9 * max_entry && max_asymmetry > 0.0 {
                        excluded_blocks.push(ExcludedBlock {
                            target,
                            mt: mt_a,
                            mt1: mt_b,
                            reason: "asymmetric_block",
                            measured_defect: max_asymmetry,
                        });
                        continue;
                    }
                    let (lambda_min, lambda_max) = symmetric_eigen_extremes(&symmetric, n);
                    if (lambda_max > 0.0 && lambda_min < -1e-10 * lambda_max)
                        || (lambda_max <= 0.0 && lambda_min < -1e-30)
                    {
                        excluded_blocks.push(ExcludedBlock {
                            target,
                            mt: mt_a,
                            mt1: mt_b,
                            reason: "non_positive_semidefinite",
                            measured_defect: lambda_min,
                        });
                    }
                }
            }
        }

        // Apply exclusions after every block has been diagnosed on the
        // unmodified assembled matrix. A self-block exclusion zeroes the whole
        // principal submatrix; a cross-block exclusion zeroes only the cross
        // terms — the self terms are the self blocks' own contributions.
        for block in &excluded_blocks {
            let left_params = &by_key[&(block.target, block.mt)];
            let width = by_target_params[&block.target].len();
            let target_block = blocks
                .get_mut(&block.target)
                .expect("a block exists for every covered target");
            if block.mt == block.mt1 {
                for &pi in left_params {
                    for &pj in left_params {
                        target_block[local[pi] * width + local[pj]] = 0.0;
                    }
                }
            } else {
                let right_params = &by_key[&(block.target, block.mt1)];
                for &pi in left_params {
                    for &pj in right_params {
                        target_block[local[pi] * width + local[pj]] = 0.0;
                        target_block[local[pj] * width + local[pi]] = 0.0;
                    }
                }
            }
        }
        // Emit the nonzero entries of every parameter's row in ascending column order.
        let mut rows: Vec<Vec<(u32, f64)>> = vec![Vec::new(); size];
        for (target, params) in &by_target_params {
            let block = &blocks[target];
            let width = params.len();
            for (i, &parameter) in params.iter().enumerate() {
                rows[parameter] = params
                    .iter()
                    .enumerate()
                    .filter_map(|(j, &other)| {
                        let value = block[i * width + j];
                        (value != 0.0).then_some((other as u32, value))
                    })
                    .collect();
            }
        }
        Ok(SparseCollapsedCovariance {
            row_indices,
            param_spectrum,
            one_group_barns,
            uncovered_rate_fraction,
            covariance: SparseCovariance::from_rows(rows),
            uncovered_rows,
            absent_cross_parameter_pairs,
            maximum_asymmetry_barn2,
            excluded_blocks,
        })
    }

    /// Sparse variant of `collapse_weighted_multi` for joint uncertainty
    /// across many spectra: the assembled (spectrum, row) covariance is
    /// returned as a map of nonzero entries (both directions stored, matching
    /// the dense path's symmetric fill) instead of a dense `size²` matrix.
    /// Exclusion rules are identical: every (target, MT, MT1) block is
    /// diagnosed on the assembled values and excluded blocks are removed
    /// from the map, so `JᵀΣJ` over the map equals the dense quadratic form.
    /// Intended for quadratic-form consumers (correlated dose bands); the
    /// assembled map stays sparse because MF=33 only couples parameters
    /// inside declared component blocks.
    pub fn collapse_sparse_weighted_multi(
        &self,
        library: &Library,
        phis: &[&[f64]],
        selected_rows: &[usize],
        row_scale: &dyn Fn(usize, usize) -> f64,
    ) -> Result<SparseJointCollapse, String> {
        self.validate()?;
        library.validate()?;
        if phis.is_empty() {
            return Err("covariance collapse requires at least one spectrum".into());
        }
        for phi in phis {
            if phi.len() != library.ngroups
                || phi.iter().any(|value| !value.is_finite() || *value < 0.0)
            {
                return Err(
                    "covariance collapse flux must match the library and be finite/nonnegative"
                        .into(),
                );
            }
        }
        let mut selected = BTreeSet::new();
        for &row in selected_rows {
            if row >= library.rows.len() {
                return Err(format!("selected activation row {row} is out of range"));
            }
            if !selected.insert(row) {
                return Err(format!("duplicate selected activation row {row}"));
            }
        }
        let self_covered: BTreeSet<(usize, i32)> = self
            .components
            .iter()
            .filter(|component| component.mt == component.mt1)
            .map(|component| (component.target, component.mt))
            .collect();
        let mut covered_rows = Vec::new();
        let mut uncovered_rows = Vec::new();
        for row in selected {
            let descriptor = library.rows[row];
            // A state-resolved (MF=10) row takes its reaction's covariance, fully correlated with the reaction
            // total; its isomer-branching (MF=40) uncertainty is outside the band, which says so.
            if self_covered.contains(&(descriptor.target, descriptor.mt)) {
                covered_rows.push(row);
            } else {
                uncovered_rows.push(row);
            }
        }
        let totals: Vec<f64> = phis.iter().map(|phi| phi.iter().sum()).collect();
        let spans: Vec<(usize, usize)> = phis
            .iter()
            .map(|phi| {
                let first = phi
                    .iter()
                    .position(|flux| *flux != 0.0)
                    .unwrap_or(phi.len());
                let last = phi
                    .iter()
                    .rposition(|flux| *flux != 0.0)
                    .map_or(first, |group| group + 1);
                (first, last)
            })
            .collect();
        // Joint parameter list: every covered row under every spectrum,
        // spectrum-major — identical indexing to the dense collapse.
        let n_covered = covered_rows.len();
        let size = n_covered * phis.len();
        let mut row_indices = Vec::with_capacity(size);
        let mut param_spectrum = Vec::with_capacity(size);
        let mut one_group_barns = Vec::with_capacity(size);
        for (spectrum, phi) in phis.iter().enumerate() {
            let (first, last) = spans[spectrum];
            for &row in &covered_rows {
                row_indices.push(row);
                param_spectrum.push(spectrum);
                one_group_barns.push(if totals[spectrum] == 0.0 {
                    0.0
                } else {
                    library.collapse_row_scaled(row, phi, totals[spectrum], first, last, &|group| {
                        row_scale(row, group)
                    })
                });
            }
        }
        let mut entries: BTreeMap<(usize, usize), f64> = BTreeMap::new();
        if totals.iter().all(|total| *total == 0.0) {
            return Ok(SparseJointCollapse {
                row_indices,
                param_spectrum,
                one_group_barns,
                entries,
                uncovered_rows,
                absent_cross_parameter_pairs: n_covered * n_covered.saturating_sub(1) / 2,
                maximum_asymmetry_barn2: 0.0,
                excluded_blocks: Vec::new(),
            });
        }
        let base_rows = Self::base_rows(library);
        let mut by_key: BTreeMap<(usize, i32), Vec<usize>> = BTreeMap::new();
        for (parameter, &row_index) in row_indices.iter().enumerate() {
            let row = library.rows[row_index];
            by_key
                .entry((row.target, row.mt))
                .or_default()
                .push(parameter);
        }
        let represented_pairs: BTreeSet<(usize, i32, i32)> = self
            .components
            .iter()
            .map(|component| {
                (
                    component.target,
                    component.mt.min(component.mt1),
                    component.mt.max(component.mt1),
                )
            })
            .collect();
        let mut vector_cache = VectorCache::new();
        for component in &self.components {
            let Some(left_parameters) = by_key.get(&(component.target, component.mt)) else {
                continue;
            };
            let Some(right_parameters) = by_key.get(&(component.target, component.mt1)) else {
                continue;
            };
            for &left_parameter in left_parameters {
                let left_row = row_indices[left_parameter];
                let left_spectrum = param_spectrum[left_parameter];
                let left_base = *base_rows
                    .get(&(component.target, component.mt))
                    .ok_or_else(|| {
                        format!(
                            "no loss row for target {}/MT{}",
                            component.target, component.mt
                        )
                    })?;
                for &right_parameter in right_parameters {
                    let right_row = row_indices[right_parameter];
                    let right_spectrum = param_spectrum[right_parameter];
                    let right_base = *base_rows
                        .get(&(component.target, component.mt1))
                        .ok_or_else(|| {
                            format!(
                                "no loss row for target {}/MT{}",
                                component.target, component.mt1
                            )
                        })?;
                    let left = Side {
                        spectrum: left_spectrum,
                        flux: phis[left_spectrum],
                        total: totals[left_spectrum],
                        row: left_row,
                        base: left_base,
                        scale: &|group| row_scale(left_row, group),
                    };
                    let right = Side {
                        spectrum: right_spectrum,
                        flux: phis[right_spectrum],
                        total: totals[right_spectrum],
                        row: right_row,
                        base: right_base,
                        scale: &|group| row_scale(right_row, group),
                    };
                    let value =
                        self.component_value(component, library, &left, &right, &mut vector_cache)?;
                    if value != 0.0 {
                        *entries
                            .entry((left_parameter, right_parameter))
                            .or_insert(0.0) += value;
                        if component.mt != component.mt1 {
                            *entries
                                .entry((right_parameter, left_parameter))
                                .or_insert(0.0) += value;
                        }
                    }
                }
            }
        }
        let mut maximum_asymmetry_barn2 = 0.0f64;
        for (&(left, right), &value) in &entries {
            if left == right {
                continue;
            }
            let reverse = entries.get(&(right, left)).copied().unwrap_or(0.0);
            maximum_asymmetry_barn2 = maximum_asymmetry_barn2.max((value - reverse).abs());
        }
        let mut absent_cross_parameter_pairs = 0usize;
        for left in 0..n_covered {
            let left_row = library.rows[covered_rows[left]];
            for &right in covered_rows.iter().skip(left + 1) {
                let right_row = library.rows[right];
                if left_row.target != right_row.target
                    || !represented_pairs.contains(&(
                        left_row.target,
                        left_row.mt.min(right_row.mt),
                        left_row.mt.max(right_row.mt),
                    ))
                {
                    absent_cross_parameter_pairs += 1;
                }
            }
        }
        // Frozen P20 defect rules, identical to the dense path: per
        // (target, MT, MT1) block, diagnosed on the assembled values.
        let entry = |p: usize, q: usize| entries.get(&(p, q)).copied().unwrap_or(0.0);
        let mut by_target: BTreeMap<usize, Vec<i32>> = BTreeMap::new();
        for &(target, mt) in by_key.keys() {
            by_target.entry(target).or_default().push(mt);
        }
        let mut excluded_blocks = Vec::new();
        for (&target, mts) in &by_target {
            for (a_index, &mt_a) in mts.iter().enumerate() {
                for &mt_b in &mts[a_index..] {
                    let is_self = mt_a == mt_b;
                    if !is_self && !represented_pairs.contains(&(target, mt_a, mt_b)) {
                        continue;
                    }
                    let mut joint = by_key[&(target, mt_a)].clone();
                    if !is_self {
                        joint.extend_from_slice(&by_key[&(target, mt_b)]);
                    }
                    joint.sort_unstable();
                    let n = joint.len();
                    let mut max_asymmetry = 0.0f64;
                    let mut max_entry = 0.0f64;
                    let mut symmetric = vec![0.0f64; n * n];
                    for (i, &pi) in joint.iter().enumerate() {
                        for (j, &pj) in joint.iter().enumerate() {
                            let bij = entry(pi, pj);
                            let bji = entry(pj, pi);
                            max_asymmetry = max_asymmetry.max((bij - bji).abs());
                            max_entry = max_entry.max(bij.abs());
                            symmetric[i * n + j] = 0.5 * (bij + bji);
                        }
                    }
                    if max_asymmetry > 1e-9 * max_entry && max_asymmetry > 0.0 {
                        excluded_blocks.push(ExcludedBlock {
                            target,
                            mt: mt_a,
                            mt1: mt_b,
                            reason: "asymmetric_block",
                            measured_defect: max_asymmetry,
                        });
                        continue;
                    }
                    let (lambda_min, lambda_max) = symmetric_eigen_extremes(&symmetric, n);
                    if (lambda_max > 0.0 && lambda_min < -1e-10 * lambda_max)
                        || (lambda_max <= 0.0 && lambda_min < -1e-30)
                    {
                        excluded_blocks.push(ExcludedBlock {
                            target,
                            mt: mt_a,
                            mt1: mt_b,
                            reason: "non_positive_semidefinite",
                            measured_defect: lambda_min,
                        });
                    }
                }
            }
        }
        // Exclusion = removal from the sparse map: self blocks remove every
        // pair inside the (target, MT) set; cross blocks remove only pairs
        // split across the two MT sets.
        for block in &excluded_blocks {
            let left_params = &by_key[&(block.target, block.mt)];
            if block.mt == block.mt1 {
                for &pi in left_params {
                    for &pj in left_params {
                        entries.remove(&(pi, pj));
                    }
                }
            } else {
                let right_params = &by_key[&(block.target, block.mt1)];
                for &pi in left_params {
                    for &pj in right_params {
                        entries.remove(&(pi, pj));
                        entries.remove(&(pj, pi));
                    }
                }
            }
        }
        Ok(SparseJointCollapse {
            row_indices,
            param_spectrum,
            one_group_barns,
            entries,
            uncovered_rows,
            absent_cross_parameter_pairs,
            maximum_asymmetry_barn2,
            excluded_blocks,
        })
    }
}

/// One side of a covariance term: a library row under one spectrum.
struct Side<'a> {
    /// Index of the spectrum in a joint collapse (part of the response-vector cache key).
    spectrum: usize,
    /// Group-integrated flux of that spectrum, and its total.
    flux: &'a [f64],
    total: f64,
    /// The library row, and the row of its reaction's total (the same row for a total).
    row: usize,
    base: usize,
    /// Per-group weight folded into the flux: the self-shielding factor, 1.0 when unshielded.
    scale: &'a dyn Fn(usize) -> f64,
}

/// (row, grid, relative, spectrum) -> collapsed response vector.
type VectorCache = HashMap<(usize, usize, bool, usize), Vec<f64>>;
