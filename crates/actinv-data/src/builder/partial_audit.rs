//! State-partial audits and runtime reconciliation of emitted product states.

use super::*;

pub(super) const POINTWISE_PARTIAL_ABS_TOLERANCE_B: f64 = 1e-12;
pub(super) const COLLAPSED_PARTIAL_ABS_TOLERANCE_B: f64 = 1e-14;
pub(super) const PARTIAL_REL_TOLERANCE: f64 = 5e-10;

pub(super) fn state_partial_tolerance(total: f64, peak_total: f64, absolute: f64) -> f64 {
    absolute.max(PARTIAL_REL_TOLERANCE * total.max(peak_total))
}

/// The frozen P18b standard envelope: an emitted mutually-exclusive state sum
/// may exceed the runtime total by at most this relative amount and remain
/// eligible for common-factor reconciliation.
pub(super) const STANDARD_ENVELOPE_REL: f64 = 0.001;
/// For an exactly-zero runtime total, standard compatibility is this absolute
/// state-sum bound in barns.
pub(super) const STANDARD_ZERO_TOTAL_ABS_B: f64 = 0.001;
/// P25 Amendment B: an emitted-sum excess below this absolute bound in barns
/// is physically weightless and is accepted as `floor_reconciled` without
/// scaling (TENDL prints 1e-20 barn as an effectively-zero floor; observed
/// artifacts carry absolute excesses near that value).
pub(super) const FLOOR_EXCESS_ABS_B: f64 = 1e-15;
/// P25 Amendment B: the secondary reconciliation envelope, applied only to a
/// ZAP whose MF=10 state sum is proven consistent with the MF=3 total at every
/// declared product gridpoint — i.e. a demonstrated grid-density interpolation
/// artifact, never a declared-value contradiction.
pub(super) const INTERP_ARTIFACT_ENVELOPE_REL: f64 = 0.03;
/// P25 Amendment B: an MF=8 ELFS that conflicts with the QM-QI-derived
/// excitation by at most this many eV resolves to the evaluated ELFS
/// (`elfs_qm_qi_conflict_resolved`); a larger conflict fails closed.
pub(super) const ELFS_PRECEDENCE_BOUND_EV: f64 = 1.0e3;

/// Raw-section audit counters for the retired P18 stress gate. Excesses beyond
/// the stress tolerance are reported as source diagnostics; nonfinite or
/// negative values remain hard errors.
#[derive(Default)]
pub(super) struct SourcePartialAudit {
    pub(super) partial_excesses: usize,
    pub(super) sum_excesses: usize,
    pub(super) max_relative_excess: f64,
}

impl SourcePartialAudit {
    pub(super) fn observe(&mut self, is_sum: bool, partial: f64, total: f64) {
        if is_sum {
            self.sum_excesses += 1;
        } else {
            self.partial_excesses += 1;
        }
        self.max_relative_excess = self.max_relative_excess.max(if total > 0.0 {
            (partial - total) / total
        } else {
            f64::INFINITY
        });
    }
    pub(super) fn excesses(&self) -> usize {
        self.partial_excesses + self.sum_excesses
    }
}

/// Returns `Ok(true)` when the value exceeds the retired P18 stress tolerance.
/// Nonfinite or negative data remains an error.
pub(super) fn classify_state_partial_value(
    mt: i32,
    context: std::fmt::Arguments<'_>,
    identity: std::fmt::Arguments<'_>,
    partial: f64,
    total: f64,
    peak_total: f64,
    absolute_tolerance: f64,
) -> Result<bool, String> {
    if !partial.is_finite() || partial < 0.0 {
        return Err(format!(
            "MT{mt}/MF=10 {context} {identity} is nonfinite or negative ({partial:.17e} barn)"
        ));
    }
    if !total.is_finite() || total < 0.0 {
        return Err(format!(
            "MT{mt}/MF=3 {context} total is nonfinite or negative ({total:.17e} barn)"
        ));
    }
    Ok(partial > total + state_partial_tolerance(total, peak_total, absolute_tolerance))
}

pub(super) fn audit_pointwise_state_partials(
    mt: i32,
    total: &Tabulated,
    products: &[&ProductTable],
) -> Result<SourcePartialAudit, String> {
    if total
        .y
        .iter()
        .any(|value| !value.is_finite() || *value < 0.0)
    {
        return Err(format!(
            "MT{mt}/MF=3 total contains a nonfinite or negative cross section"
        ));
    }
    let state_products: Vec<_> = products
        .iter()
        .copied()
        .filter(|product| product.zap >= 0)
        .collect();
    if state_products.is_empty() {
        return Ok(SourcePartialAudit::default());
    }
    let peak_total = total.y.iter().copied().fold(0.0, f64::max);
    let mut energies = Vec::with_capacity(
        total.x.len()
            + state_products
                .iter()
                .map(|product| product.table.x.len())
                .sum::<usize>(),
    );
    energies.extend(total.x.iter().copied());
    for product in &state_products {
        energies.extend(product.table.x.iter().copied());
    }
    energies.sort_by(f64::total_cmp);
    energies.dedup_by(|left, right| *left == *right);
    let product_zaps: BTreeSet<_> = state_products.iter().map(|product| product.zap).collect();

    let mut audit = SourcePartialAudit::default();
    for energy in energies {
        for (side, left_limit) in [("right", false), ("left", true)] {
            let evaluate = |table: &Tabulated| {
                if left_limit {
                    table.evaluate_left_limit(energy)
                } else {
                    table.evaluate(energy)
                }
            };
            let total_value = evaluate(total)?;
            for product in &state_products {
                let partial_value = evaluate(&product.table)?;
                if classify_state_partial_value(
                    mt,
                    format_args!("pointwise {side} at {energy:.17e} eV"),
                    format_args!("ZAP={}/LFS={} partial", product.zap, product.lfs),
                    partial_value,
                    total_value,
                    peak_total,
                    POINTWISE_PARTIAL_ABS_TOLERANCE_B,
                )? {
                    audit.observe(false, partial_value, total_value);
                }
            }
            for zap in &product_zaps {
                let mut sum = 0.0;
                for product in state_products.iter().filter(|product| product.zap == *zap) {
                    sum += evaluate(&product.table)?;
                }
                if classify_state_partial_value(
                    mt,
                    format_args!("pointwise {side} at {energy:.17e} eV"),
                    format_args!("ZAP={zap} mutually-exclusive state sum"),
                    sum,
                    total_value,
                    peak_total,
                    POINTWISE_PARTIAL_ABS_TOLERANCE_B,
                )? {
                    audit.observe(true, sum, total_value);
                }
            }
        }
    }
    Ok(audit)
}

/// P25 Amendment B mechanism gate for the interpolation-artifact envelope:
/// returns the ZAPs whose MF=10 mutually-exclusive state sum is consistent
/// with the MF=3 total at *every* declared product gridpoint (the frozen
/// standard envelope, or the zero-total absolute bound where the total is
/// zero). For such a ZAP a collapsed group excess can only arise between
/// declared points — the discriminator that separates grid-density artifacts
/// from declared-value inconsistencies. Any failure excludes the ZAP; it is
/// not itself a construction error.
pub(super) fn declared_consistent_zaps(
    mt: i32,
    total: &Tabulated,
    products: &[&ProductTable],
) -> Result<BTreeSet<i32>, String> {
    let state_products: Vec<_> = products
        .iter()
        .copied()
        .filter(|product| product.zap >= 0)
        .collect();
    let zaps: BTreeSet<i32> = state_products.iter().map(|product| product.zap).collect();
    let mut qualified = BTreeSet::new();
    'zap: for zap in zaps {
        let members: Vec<_> = state_products
            .iter()
            .filter(|product| product.zap == zap)
            .collect();
        let mut gridpoints: Vec<f64> = members
            .iter()
            .flat_map(|product| product.table.x.iter().copied())
            .collect();
        gridpoints.sort_by(f64::total_cmp);
        gridpoints.dedup();
        for energy in gridpoints {
            let total_value = total.evaluate(energy)?;
            let mut sum = 0.0;
            for product in &members {
                sum += product.table.evaluate(energy)?;
            }
            if !sum.is_finite() || sum < 0.0 || !total_value.is_finite() || total_value < 0.0 {
                return Err(format!(
                    "MT{mt} declared-gridpoint consistency evaluation produced a nonfinite or negative value at {energy:.17e} eV"
                ));
            }
            let consistent = if total_value > 0.0 {
                sum - total_value <= STANDARD_ENVELOPE_REL * total_value
            } else {
                // the mechanism gate must agree with the decimal
                // discriminator: a declared ordinate carrying more than
                // floor-magnitude strength where the total is zero is a
                // zero-total source defect, not an interpolation artifact
                sum <= FLOOR_EXCESS_ABS_B
            };
            if !consistent {
                continue 'zap;
            }
        }
        qualified.insert(zap);
    }
    Ok(qualified)
}

pub(super) fn collapse_mf10_products<'a>(
    groups: &GroupStructure,
    mt: i32,
    products: &[&'a ProductTable],
) -> Result<Vec<(&'a ProductTable, Vec<f64>)>, String> {
    products
        .iter()
        .map(|product| {
            Ok((
                *product,
                checked_collapse(groups, &product.table, &format!("MT{mt}/MF=10"))?,
            ))
        })
        .collect()
}

pub(super) fn audit_collapsed_state_partials(
    mt: i32,
    total: &[f64],
    products: &[(&ProductTable, Vec<f64>)],
) -> Result<SourcePartialAudit, String> {
    if total.iter().any(|value| !value.is_finite() || *value < 0.0) {
        return Err(format!(
            "MT{mt}/MF=3 collapsed total contains a nonfinite or negative cross section"
        ));
    }
    let state_products: Vec<_> = products
        .iter()
        .filter(|(product, _)| product.zap >= 0)
        .collect();
    let product_zaps: BTreeSet<_> = state_products
        .iter()
        .map(|(product, _)| product.zap)
        .collect();
    let peak_total = total.iter().copied().fold(0.0, f64::max);
    let mut audit = SourcePartialAudit::default();
    for (product, partial) in &state_products {
        if partial.len() != total.len() {
            return Err(format!(
                "MT{mt}/MF=10 collapsed ZAP={}/LFS={} group count differs from MF=3",
                product.zap, product.lfs
            ));
        }
        for (group, (&partial_value, &total_value)) in partial.iter().zip(total).enumerate() {
            if classify_state_partial_value(
                mt,
                format_args!("collapsed group {group}"),
                format_args!("ZAP={}/LFS={} partial", product.zap, product.lfs),
                partial_value,
                total_value,
                peak_total,
                COLLAPSED_PARTIAL_ABS_TOLERANCE_B,
            )? {
                audit.observe(false, partial_value, total_value);
            }
        }
    }
    for zap in product_zaps {
        for (group, &total_value) in total.iter().enumerate() {
            let mut sum = 0.0;
            for (_, partial) in state_products
                .iter()
                .filter(|(product, _)| product.zap == zap)
            {
                sum += partial[group];
            }
            if classify_state_partial_value(
                mt,
                format_args!("collapsed group {group}"),
                format_args!("ZAP={zap} mutually-exclusive state sum"),
                sum,
                total_value,
                peak_total,
                COLLAPSED_PARTIAL_ABS_TOLERANCE_B,
            )? {
                audit.observe(true, sum, total_value);
            }
        }
    }
    Ok(audit)
}

/// Report for one emitted mutually-exclusive (MT, ZAP) state vector compared
/// group-by-group against the runtime total.
#[derive(Debug, Default)]
pub(super) struct RuntimeReconciliation {
    pub(super) checked: usize,
    pub(super) scaled: usize,
    pub(super) floor_reconciled: usize,
    pub(super) interp_reconciled: usize,
    /// Excesses normalized to the runtime total outside every envelope —
    /// only reachable when the build opts into a normalization profile.
    pub(super) normalized: usize,
    pub(super) min_scale: f64,
    pub(super) max_relative_excess: f64,
    pub(super) ulp_corrections: u64,
}

/// Applies the frozen P18b runtime rule to one emitted (MT, ZAP, MF) state
/// vector: sums at or below the runtime total stay byte-for-byte unchanged;
/// excesses inside the standard envelope are scaled by the common factor T/S
/// with at most a one-ULP downward correction on the largest row; anything
/// further fails construction closed. `strict_states` rejects every excess.
///
/// P25 Amendment B adds two mechanism-gated relaxations, in order: an excess
/// below `FLOOR_EXCESS_ABS_B` barn is accepted unchanged as `floor_reconciled`
/// (physically weightless), and an `interp_qualified` ZAP — proven consistent
/// at every declared product gridpoint — reconciles under the 0.03
/// interpolation-artifact envelope (`interp_artifact_reconciled`).
///
/// `normalize_excesses` (normalization-profile opt-in, overridden by
/// `strict_states`) replaces fail-closed rejection with per-group scaling to
/// the runtime total for any further excess; each such group is counted as
/// `state_sum_normalized` so the ledger records the declared inconsistency.
#[expect(
    clippy::too_many_arguments,
    reason = "reaction identity, flags and source identity; a context struct is a planned cleanup"
)]
pub(super) fn reconcile_emitted_states(
    mt: i32,
    lmf: i32,
    zap: i32,
    states: &mut [&mut Vec<f64>],
    total: &[f64],
    strict_states: bool,
    normalize_excesses: bool,
    interp_qualified: bool,
    mat: i32,
    za: i32,
    source_sha256: &str,
) -> Result<RuntimeReconciliation, String> {
    let mut report = RuntimeReconciliation {
        min_scale: f64::INFINITY,
        ..Default::default()
    };
    for (group, &comparator) in total.iter().enumerate() {
        if !comparator.is_finite() || comparator < 0.0 {
            return Err(format!(
                "MT{mt}/MF={lmf} runtime total group {group} is nonfinite or negative ({comparator:.17e} barn)"
            ));
        }
        let mut sum = 0.0;
        for state in states.iter() {
            let value = state[group];
            if !value.is_finite() || value < 0.0 {
                return Err(format!(
                    "MT{mt}/MF={lmf} ZAP={zap} group {group} emitted state value is nonfinite or negative ({value:.17e} barn)"
                ));
            }
            sum += value;
        }
        report.checked += 1;
        if sum <= comparator {
            continue;
        }
        if !strict_states && sum - comparator <= FLOOR_EXCESS_ABS_B {
            report.floor_reconciled += 1;
            continue;
        }
        let standard_ok = if comparator > 0.0 {
            sum - comparator <= STANDARD_ENVELOPE_REL * comparator
        } else {
            sum <= STANDARD_ZERO_TOTAL_ABS_B
        };
        let envelope = if interp_qualified {
            INTERP_ARTIFACT_ENVELOPE_REL
        } else {
            STANDARD_ENVELOPE_REL
        };
        let compatible = if comparator > 0.0 {
            sum - comparator <= envelope * comparator
        } else {
            standard_ok
        };
        let relative_excess = if comparator > 0.0 {
            (sum - comparator) / comparator
        } else {
            f64::INFINITY
        };
        if strict_states || (!compatible && !normalize_excesses) {
            let rule = if strict_states {
                "the strict state-conservation option rejects every emitted sum above the runtime total"
            } else if interp_qualified {
                "outside the frozen 0.001 standard envelope and the mechanism-gated 0.03 interpolation-artifact envelope"
            } else {
                "outside the frozen 0.001 standard envelope"
            };
            return Err(format!(
                "MT{mt}/MF={lmf} ZAP={zap} group {group}: emitted state sum {sum:.17e} barn exceeds runtime total {comparator:.17e} barn by relative excess {relative_excess:.6e} ({rule}); MAT={mat} ZA={za} source_sha256={source_sha256}; construction fails closed and no state row is emitted, scaled or relabeled"
            ));
        }
        if !compatible {
            report.normalized += 1;
        } else if !standard_ok {
            report.interp_reconciled += 1;
        }
        let scale = comparator / sum;
        for state in states.iter_mut() {
            state[group] *= scale;
        }
        let mut corrected: f64 = states.iter().map(|state| state[group]).sum();
        let mut steps = 0_u64;
        while corrected > comparator {
            let mut largest = 0_usize;
            for (index, state) in states.iter().enumerate() {
                if state[group] > states[largest][group] {
                    largest = index;
                }
            }
            let value = states[largest][group];
            if value <= 0.0 {
                break;
            }
            states[largest][group] = f64::from_bits(value.to_bits() - 1);
            steps += 1;
            if steps > 4096 {
                return Err(format!(
                    "MT{mt}/MF={lmf} ZAP={zap} group {group}: state-sum closure did not converge within 4096 one-ULP corrections"
                ));
            }
            corrected = states.iter().map(|state| state[group]).sum();
        }
        report.scaled += 1;
        report.ulp_corrections += steps;
        report.min_scale = report.min_scale.min(scale);
        report.max_relative_excess = report.max_relative_excess.max(relative_excess);
    }
    Ok(report)
}

pub(super) fn validate_descriptors(
    products: &[ProductRef],
    lmf: i32,
    actual: &BTreeSet<(i32, i32)>,
    orphan_ok: bool,
) -> Result<Option<String>, String> {
    let declared = descriptor_set(products, lmf)?;
    if !declared.is_empty() && &declared != actual {
        // TENDL keeps MF=8 product descriptors for reactions that carry no
        // emitted-state section; an empty actual set means nothing conflicts —
        // the descriptor is bookkeeping and produces no rows.
        if orphan_ok && actual.is_empty() {
            return Ok(Some(format!(
                "descriptor_orphan: MF=8/LMF={lmf} declares {declared:?} but MF={lmf} is absent; descriptor ignored"
            )));
        }
        return Err(format!(
            "MF=8/LMF={lmf} products {declared:?} conflict with MF={lmf} products {actual:?}"
        ));
    }
    Ok(None)
}

pub(super) fn excitation_tolerance(left_eV: f64, right_eV: f64) -> f64 {
    1.0_f64.max(5e-6 * left_eV.abs().max(right_eV.abs()))
}
