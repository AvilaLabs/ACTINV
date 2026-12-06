//! Compact groupwise and spectrum-collapsed library types served from prepared artifacts.

use crate::library::{self, flux_window, ReactionLibrary, Row};

/// The stored groups of one row: its source row, first group, number of values and offset into the values
/// array.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreparedSpan {
    pub source_row: usize,
    pub first_group: usize,
    pub value_count: usize,
    pub(super) value_offset: usize,
}

/// Compact groupwise activation data. Leading and trailing positive-zero groups are implicit;
/// every value between the first and last nonzero bit pattern remains byte-exact.
#[derive(Clone, Debug)]
pub struct PreparedLibrary {
    pub(super) rows: Vec<Row>,
    pub(super) spans: Vec<PreparedSpan>,
    pub(super) values: Vec<f64>,
    pub(super) group_count: usize,
    pub(super) boundaries_ev: Vec<f64>,
    pub(super) source_row_count: usize,
}

impl PreparedLibrary {
    /// One-group values of `rows` for several spectra in one pass over the stored data (P81).
    ///
    /// `out[(row - rows.start) * phis.len() + cell]` receives exactly
    /// `collapse_row(row, phis[cell], ..)` with the window and denominator of
    /// [`flux_window`]: for every (row, cell) the same products are added in the same increasing
    /// group order from `+0.0` and divided by the same denominator. Only the independent sums of
    /// different cells are interleaved, which changes no bit of any of them.
    #[allow(
        clippy::needless_range_loop,
        reason = "indexed loops keep the per-cell windows and the interleave explicit"
    )]
    pub fn collapse_rows_batched(
        &self,
        phis: &[&[f64]],
        rows: std::ops::Range<usize>,
        out: &mut [f64],
    ) {
        let cells = phis.len();
        assert_eq!(
            out.len(),
            rows.len() * cells,
            "batched collapse output size"
        );
        let windows: Vec<(f64, usize, usize)> = phis
            .iter()
            .map(|phi| flux_window(phi, self.group_count))
            .collect();
        let mut lows = vec![0usize; cells];
        let mut highs = vec![0usize; cells];
        let mut numerators = vec![0.0f64; cells];
        // Fluxes transposed to a fixed stride of `LANES` cells per group (zero padding), so the
        // common case below adds one independent accumulator per cell in fixed-width lanes.
        const LANES: usize = 16;
        let lanes = cells <= LANES;
        let mut transposed = Vec::new();
        if lanes {
            transposed = vec![0.0f64; self.group_count * LANES];
            for (cell, phi) in phis.iter().enumerate() {
                for (group, flux) in phi[..self.group_count].iter().enumerate() {
                    transposed[group * LANES + cell] = *flux;
                }
            }
        }
        for (slot, row) in rows.enumerate() {
            let span = self.spans[row];
            let span_end = span.first_group + span.value_count;
            let mut union_low = usize::MAX;
            let mut union_high = 0usize;
            for cell in 0..cells {
                let (_, first, last) = windows[cell];
                // The same bounds as `collapse_row`.
                let low = first.max(span.first_group);
                let high = last.min(span_end).min(phis[cell].len());
                lows[cell] = low;
                highs[cell] = high;
                if low < high {
                    union_low = union_low.min(low);
                    union_high = union_high.max(high);
                }
            }
            numerators.fill(0.0);
            if lanes && union_low < union_high {
                // Every cell adds every group of the union, in increasing order, into its own lane.
                // Inside the union but outside a cell's own window the cell's flux is ±0 (the union
                // lies within the span, so those groups are outside the cell's nonzero flux), and
                // adding sigma * ±0 = ±0 to a sum that starts at +0.0 never changes its bits.
                let mut accumulators = [0.0f64; LANES];
                let stored = &self.values[span.value_offset + (union_low - span.first_group)
                    ..span.value_offset + (union_high - span.first_group)];
                for (sigma, fluxes) in stored.iter().zip(
                    transposed[union_low * LANES..union_high * LANES]
                        .as_chunks::<LANES>()
                        .0,
                ) {
                    for lane in 0..LANES {
                        accumulators[lane] += sigma * fluxes[lane];
                    }
                }
                numerators.copy_from_slice(&accumulators[..cells]);
            } else {
                for group in union_low..union_high {
                    let sigma = self.values[span.value_offset + (group - span.first_group)];
                    for cell in 0..cells {
                        if group >= lows[cell] && group < highs[cell] {
                            numerators[cell] += sigma * phis[cell][group];
                        }
                    }
                }
            }
            let row_out = &mut out[slot * cells..(slot + 1) * cells];
            for cell in 0..cells {
                let denominator = windows[cell].0;
                row_out[cell] = if denominator > 0.0 {
                    numerators[cell] / denominator
                } else {
                    0.0
                };
            }
        }
    }

    /// The library rows.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The stored span of each row.
    pub fn spans(&self) -> &[PreparedSpan] {
        &self.spans
    }

    /// The stored cross-section values (barns) of all spans, back to back.
    pub fn values(&self) -> &[f64] {
        &self.values
    }

    /// The number of energy groups.
    pub fn group_count(&self) -> usize {
        self.group_count
    }

    /// The group boundaries in eV.
    pub fn boundaries_ev(&self) -> &[f64] {
        &self.boundaries_ev
    }

    /// The row count of the source library.
    pub fn source_row_count(&self) -> usize {
        self.source_row_count
    }

    /// Heap storage owned by this materialized selection, excluding allocator bookkeeping.
    pub fn materialized_bytes(&self) -> usize {
        self.rows.capacity() * size_of::<Row>()
            + self.spans.capacity() * size_of::<PreparedSpan>()
            + self.values.capacity() * size_of::<f64>()
            + self.boundaries_ev.capacity() * size_of::<f64>()
    }

    /// The cross section (barns) of `row` in `group`; zero outside the row's stored span.
    pub fn cross_section(&self, row: usize, group: usize) -> f64 {
        let span = self.spans[row];
        if group < span.first_group || group >= span.first_group + span.value_count {
            return 0.0;
        }
        self.values[span.value_offset + group - span.first_group]
    }
}

impl ReactionLibrary for PreparedLibrary {
    fn rows(&self) -> &[Row] {
        &self.rows
    }

    fn group_count(&self) -> usize {
        self.group_count
    }

    fn boundaries_ev(&self) -> &[f64] {
        &self.boundaries_ev
    }

    fn collapse_row(
        &self,
        row: usize,
        phi: &[f64],
        flux_denominator: f64,
        first_flux_group: usize,
        last_flux_group: usize,
    ) -> f64 {
        // Only the row's stored span can contribute. Outside it every term of the former
        // whole-window loop was 0.0 * flux = +0.0 (fluxes are validated finite and non-negative),
        // and adding +0.0 to a running sum that starts at +0.0 never changes its bits, so
        // iterating the intersection is exact while skipping the implicit zeros.
        let span = self.spans[row];
        let lo = first_flux_group.max(span.first_group);
        let hi = last_flux_group
            .min(span.first_group + span.value_count)
            .min(phi.len());
        let mut numerator = 0.0;
        if lo < hi {
            let start = span.value_offset + (lo - span.first_group);
            let end = span.value_offset + (hi - span.first_group);
            for (sigma, flux) in self.values[start..end].iter().zip(&phi[lo..hi]) {
                numerator += sigma * flux;
            }
        }
        if flux_denominator > 0.0 {
            numerator / flux_denominator
        } else {
            0.0
        }
    }

    fn row_cross_section(&self, row: usize, group: usize) -> f64 {
        self.cross_section(row, group)
    }

    fn fission_average_energy_ev(&self, row: usize, phi: &[f64]) -> Result<Option<f64>, String> {
        library::fission_average_energy_ev(self.group_count, &self.boundaries_ev, phi, |group| {
            self.cross_section(row, group)
        })
    }
}

/// Exact one-spectrum activation data. The original rows and group boundaries remain present so
/// all validation, ledger, certificate, and fission-yield behavior is unchanged.
#[derive(Clone, Debug)]
pub struct CollapsedLibrary {
    pub(super) rows: Vec<Row>,
    pub(super) group_count: usize,
    pub(super) boundaries_ev: Vec<f64>,
    pub(super) flux: Vec<f64>,
    pub(super) one_group_barns: Vec<f64>,
    pub(super) fission_average_energy_ev: Vec<f64>,
    pub(super) fission_average_present: Vec<bool>,
}

impl CollapsedLibrary {
    /// The library rows.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The number of energy groups.
    pub fn group_count(&self) -> usize {
        self.group_count
    }

    /// The group boundaries in eV.
    pub fn boundaries_ev(&self) -> &[f64] {
        &self.boundaries_ev
    }

    /// The flux the library was collapsed with.
    pub fn flux(&self) -> &[f64] {
        &self.flux
    }

    /// The one-group cross section (barns) of each row.
    pub fn one_group_barns(&self) -> &[f64] {
        &self.one_group_barns
    }

    /// Checks that `phi` is usable with this collapsed library; its rates depend on the spectrum shape, not
    /// its normalization.
    pub fn validate_flux(&self, phi: &[f64]) -> Result<(), String> {
        // Collapsed one-group rates are normalized by the flux
        // denominator, so they depend only on the spectrum *shape*: a
        // change of normalization scalar (spectrum.total) must not
        // reject reuse. Compare the normalized shapes, not raw bits.
        if phi.len() != self.flux.len() {
            return Err(format!(
                "collapsed activation cache has {} groups; the run spectrum has {}",
                self.flux.len(),
                phi.len()
            ));
        }
        // A zero-flux collapse is valid for another all-zero request. It
        // has no normalized shape, so handle it before dividing by sums.
        if !phi.is_empty()
            && phi.iter().all(|value| *value == 0.0)
            && self.flux.iter().all(|value| *value == 0.0)
        {
            return Ok(());
        }
        let actual_sum: f64 = phi.iter().sum();
        if !(actual_sum.is_finite() && actual_sum > 0.0) {
            return Err("run spectrum has no positive finite total flux; the \
                        spectrum-collapsed library is undefined over it (the run \
                        must use the groupwise data)"
                .into());
        }
        let cached_sum: f64 = self.flux.iter().sum();
        if !(cached_sum.is_finite() && cached_sum > 0.0) {
            return Err(
                "collapsed activation cache carries a spectrum with no positive \
                        finite total flux; remove the artifact"
                    .into(),
            );
        }
        let mismatched = phi.iter().zip(&self.flux).any(|(actual, cached)| {
            let a = *actual / actual_sum;
            let c = *cached / cached_sum;
            (a - c).abs() > 1e-12 * c.abs().max(a.abs()).max(f64::MIN_POSITIVE)
        });
        if mismatched {
            return Err("collapsed activation cache does not match the run spectrum".into());
        }
        Ok(())
    }
}

impl ReactionLibrary for CollapsedLibrary {
    fn rows(&self) -> &[Row] {
        &self.rows
    }

    fn group_count(&self) -> usize {
        self.group_count
    }

    fn boundaries_ev(&self) -> &[f64] {
        &self.boundaries_ev
    }

    fn collapse_row(
        &self,
        row: usize,
        _phi: &[f64],
        _flux_denominator: f64,
        _first_flux_group: usize,
        _last_flux_group: usize,
    ) -> f64 {
        self.one_group_barns[row]
    }

    fn row_cross_section(&self, _row: usize, _group: usize) -> f64 {
        unreachable!(
            "collapsed activation libraries carry no per-group data; self-shielding requires a groupwise library"
        )
    }

    fn fission_average_energy_ev(&self, row: usize, _phi: &[f64]) -> Result<Option<f64>, String> {
        Ok(self.fission_average_present[row].then_some(self.fission_average_energy_ev[row]))
    }
}
