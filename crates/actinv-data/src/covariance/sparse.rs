//! Row-major sparse storage for the collapsed parameter covariance.

/// A square matrix in compressed sparse row form: each row holds its stored `(column, value)` entries in ascending
/// column order, and every position not stored reads as zero. The collapsed MF=33 covariance couples parameters only
/// inside declared component blocks, so it stores a small fraction of the dense `n x n` positions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SparseCovariance {
    n: usize,
    row_ptr: Vec<usize>,
    cols: Vec<u32>,
    values: Vec<f64>,
}

impl SparseCovariance {
    /// A matrix of order `n` with every entry zero.
    pub fn zeros(n: usize) -> Self {
        Self {
            n,
            row_ptr: vec![0; n + 1],
            cols: Vec::new(),
            values: Vec::new(),
        }
    }

    /// Build from one entry list per row; each list must be in strictly ascending column order with columns below the
    /// number of rows.
    pub fn from_rows(rows: Vec<Vec<(u32, f64)>>) -> Self {
        let n = rows.len();
        let stored: usize = rows.iter().map(Vec::len).sum();
        let mut row_ptr = Vec::with_capacity(n + 1);
        let mut cols = Vec::with_capacity(stored);
        let mut values = Vec::with_capacity(stored);
        row_ptr.push(0);
        for row in &rows {
            debug_assert!(row.windows(2).all(|pair| pair[0].0 < pair[1].0));
            debug_assert!(row.iter().all(|&(column, _)| (column as usize) < n));
            for &(column, value) in row {
                cols.push(column);
                values.push(value);
            }
            row_ptr.push(cols.len());
        }
        Self {
            n,
            row_ptr,
            cols,
            values,
        }
    }

    /// Store the nonzero entries of a dense row-major `n x n` matrix.
    pub fn from_dense(n: usize, dense: &[f64]) -> Self {
        assert_eq!(dense.len(), n * n, "dense covariance must be n x n");
        Self::from_rows(
            (0..n)
                .map(|row| {
                    dense[row * n..(row + 1) * n]
                        .iter()
                        .enumerate()
                        .filter(|(_, value)| **value != 0.0)
                        .map(|(column, &value)| (column as u32, value))
                        .collect()
                })
                .collect(),
        )
    }

    /// The order `n` of the matrix.
    pub fn size(&self) -> usize {
        self.n
    }

    /// The number of stored entries.
    pub fn stored(&self) -> usize {
        self.values.len()
    }

    /// Row `row`'s stored columns and values, in ascending column order.
    pub fn row(&self, row: usize) -> (&[u32], &[f64]) {
        let range = self.row_ptr[row]..self.row_ptr[row + 1];
        (&self.cols[range.clone()], &self.values[range])
    }

    /// The entry at (`row`, `column`): zero where nothing is stored.
    pub fn get(&self, row: usize, column: usize) -> f64 {
        let (cols, values) = self.row(row);
        match cols.binary_search(&(column as u32)) {
            Ok(position) => values[position],
            Err(_) => 0.0,
        }
    }

    /// The diagonal entry of `row`.
    pub fn diag(&self, row: usize) -> f64 {
        self.get(row, row)
    }

    /// Every stored entry as `(row, column, value)` in row-major order.
    pub fn iter(&self) -> impl Iterator<Item = (usize, usize, f64)> + '_ {
        (0..self.n).flat_map(move |row| {
            let (cols, values) = self.row(row);
            cols.iter()
                .zip(values)
                .map(move |(&column, &value)| (row, column as usize, value))
        })
    }

    /// Row `row` times the vector `s`, summed over ascending columns from +0.0. A dense loop over the same row adds
    /// exact zeros for the absent columns; they leave a sum that started at +0.0 unchanged, so for finite `s` the two
    /// sums are bitwise equal.
    pub fn row_dot(&self, row: usize, s: &[f64]) -> f64 {
        let (cols, values) = self.row(row);
        let mut sum = 0.0;
        for (&column, &value) in cols.iter().zip(values) {
            sum += value * s[column as usize];
        }
        sum
    }

    /// Multiply every stored entry (i, j) by `scale[i] * scale[j]`.
    pub fn rescale(&mut self, scale: &[f64]) {
        assert_eq!(scale.len(), self.n, "one scale factor per parameter");
        for row in 0..self.n {
            for position in self.row_ptr[row]..self.row_ptr[row + 1] {
                let column = self.cols[position] as usize;
                self.values[position] *= scale[row] * scale[column];
            }
        }
    }

    /// The dense row-major `n x n` matrix, absent entries as +0.0.
    pub fn to_dense(&self) -> Vec<f64> {
        let mut dense = vec![0.0; self.n * self.n];
        for (row, column, value) in self.iter() {
            dense[row * self.n + column] = value;
        }
        dense
    }
}
