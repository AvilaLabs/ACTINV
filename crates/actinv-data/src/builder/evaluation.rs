//! Per-evaluation build: MF=3/6/10 reaction collapse into library rows.

use super::*;

/// P98: TENDL-2017 gamma evaluations write the MT18 total photofission cross
/// section as one MF=10 IZAP=0 LFS=0 section (optionally declared by an MF=8
/// ZAP=0 LMF=10 LFS=0 descriptor, with no MF=3 MT18) instead of the IZAP=-1
/// total-fission sentinel. Under a normalization profile exactly that shape is
/// read as the sentinel; any other shape is left to the fail-closed path.
pub(super) fn read_zero_izap_photofission_total(evaluation: &mut Evaluation) -> Option<String> {
    if evaluation.mf3.contains_key(&18) {
        return None;
    }
    let sections = evaluation.mf10.get(&18)?;
    if sections.len() != 1 || sections[0].zap != 0 || sections[0].lfs != 0 {
        return None;
    }
    let descriptors = evaluation.mf8.get(&18).map(Vec::as_slice).unwrap_or(&[]);
    if !descriptors
        .iter()
        .all(|descriptor| descriptor.zap == 0 && descriptor.lmf == 10 && descriptor.lfs == 0)
    {
        return None;
    }
    evaluation.mf10.get_mut(&18)?[0].zap = -1;
    if let Some(descriptors) = evaluation.mf8.get_mut(&18) {
        for descriptor in descriptors {
            descriptor.zap = -1;
        }
    }
    Some(
        "MT18: MF=10 IZAP=0 LFS=0 total-photofission encoding (TENDL-2017) read as the IZAP=-1 total-fission sentinel under the normalization profile"
            .into(),
    )
}

/// The interpolation law of a TAB1 segment (segment `i` ends at one-based point `i + 2`).
pub(super) fn segment_law(table: &Tabulated, segment: usize) -> Option<i32> {
    let endpoint = segment + 2;
    table
        .interpolation
        .iter()
        .find_map(|&(nbt, law)| (endpoint <= nbt).then_some(law))
}

/// P100: TENDL-2017 gamma evaluations often start an MT's MF=3 total at a round energy above the
/// reaction threshold, while the MT's MF=10 states ramp from the threshold. Below the first MF=3
/// point the total would be zero and the state rows would be scaled away with it. Under a
/// normalization profile the MF=3 table is extended below that point by the summed MF=10 states
/// (ZAP >= 0), which is exact when every such state is lin-lin there; otherwise the MT is left
/// unchanged and the reason is ledgered.
pub(super) fn extend_mf3_below_states(evaluation: &mut Evaluation) -> Result<Vec<String>, String> {
    let mut ledger = Vec::new();
    let mts: Vec<i32> = evaluation.mf10.keys().copied().collect();
    for mt in mts {
        let Some(total) = evaluation.mf3.get(&mt) else {
            continue;
        };
        let start = total.x[0];
        let states: Vec<&ProductTable> = evaluation.mf10[&mt]
            .iter()
            .filter(|section| section.zap >= 0)
            .collect();
        let mut left = 0.0;
        for state in &states {
            left += state.table.evaluate_left_limit(start)?;
        }
        let positive_below = states.iter().any(|state| {
            state
                .table
                .x
                .iter()
                .zip(&state.table.y)
                .any(|(&x, &y)| x < start && y > 0.0)
        });
        if !positive_below && left <= 0.0 {
            continue;
        }
        if let Some(state) = states.iter().find(|state| {
            (0..state.table.x.len().saturating_sub(1)).any(|segment| {
                state.table.x[segment] < start && segment_law(&state.table, segment) != Some(2)
            })
        }) {
            ledger.push(format!(
                "MT{mt}: MF=3 threshold extension not applied: MF=10 ZAP={}/LFS={} is not lin-lin below the first MF=3 energy {start:e} eV",
                state.zap, state.lfs
            ));
            continue;
        }
        let mut energies: Vec<f64> = states
            .iter()
            .flat_map(|state| state.table.x.iter().copied().filter(|&x| x < start))
            .collect();
        energies.sort_by(f64::total_cmp);
        energies.dedup();
        let mut x = Vec::with_capacity(energies.len() + 1 + total.x.len());
        let mut y = Vec::with_capacity(x.capacity());
        for &energy in &energies {
            let mut sum = 0.0;
            for state in &states {
                sum += state.table.evaluate(energy)?;
            }
            x.push(energy);
            y.push(sum);
        }
        if left != total.y[0] {
            x.push(start);
            y.push(left);
        }
        let added = x.len();
        if added == 0 {
            continue;
        }
        let first_added = x[0];
        x.extend_from_slice(&total.x);
        y.extend_from_slice(&total.y);
        let mut interpolation = vec![(added + 1, 2)];
        interpolation.extend(
            total
                .interpolation
                .iter()
                .map(|&(nbt, law)| (nbt + added, law))
                .filter(|&(nbt, _)| nbt > added + 1),
        );
        let extended = Tabulated {
            interpolation,
            x,
            y,
        };
        extended.validate()?;
        evaluation.mf3.insert(mt, extended);
        ledger.push(format!(
            "MT{mt}: MF=3 threshold extension: the MF=3 table starts at {start:e} eV; below it the total is the MF=10 state sum from {first_added:e} eV ({added} added point(s)) under the normalization profile"
        ));
    }
    Ok(ledger)
}

pub(super) fn build_evaluation(
    mut evaluation: Evaluation,
    format: LibraryFormat,
    file: &str,
    source_sha256: &str,
    settings: EvaluationBuildSettings<'_>,
    products_by_mt: &BTreeMap<i32, (i32, i32)>,
) -> Result<BuiltTarget, String> {
    let EvaluationBuildSettings {
        groups,
        temperature_K,
        grid_density,
        strict_states,
        normalize_state_sums,
        drop_orphan_sections,
    } = settings;
    let mut ledger = Vec::new();
    if normalize_state_sums && evaluation.metadata.projectile.is_gamma() {
        ledger.extend(read_zero_izap_photofission_total(&mut evaluation));
        ledger.extend(extend_mf3_below_states(&mut evaluation)?);
    }
    let metadata = &evaluation.metadata;
    if metadata.projectile != Projectile::Neutron && temperature_K != 0.0 {
        return Err(format!(
            "{} target requires 0 K, requested {temperature_K} K",
            metadata.projectile.name()
        ));
    }
    let mut processed: BTreeMap<i32, ProcessedReaction> = BTreeMap::new();
    if format != LibraryFormat::Eaf && !evaluation.mf2_sections.is_empty() {
        if metadata.projectile != Projectile::Neutron {
            return Err(format!(
                "MF=2 resonance processing is unsupported for {} evaluations",
                metadata.projectile.name()
            ));
        }
        if metadata.evaluation_temperature_k != 0.0 {
            return Err(format!(
                "raw MF=2 processing requires a 0 K evaluation, got {} K",
                metadata.evaluation_temperature_k
            ));
        }
        if evaluation.mf2_sections != BTreeSet::from([151]) {
            return Err(format!(
                "unsupported MF=2 sections {:?}; expected only MT=151",
                evaluation.mf2_sections
            ));
        }
        let resonance = evaluation
            .resonance
            .as_ref()
            .ok_or("MF=2/MT=151 was declared without parsed resonance parameters")?;
        let omitted_fission_totals = omitted_fission_total_width_count(resonance);
        if omitted_fission_totals > 0 {
            ledger.push(format!(
                "MF=2: {omitted_fission_totals} LRX=0 Breit-Wigner GT fields omit GF; effective total widths reconstructed from GN+GG+GF per P10 Amendment D"
            ));
        }
        let undeclared_competitive = undeclared_competitive_width_count(resonance);
        if undeclared_competitive > 0 {
            ledger.push(format!(
                "MF=2: {undeclared_competitive} LRX=0 Breit-Wigner GT fields exceed GN+GG+GF; excess treated as undeclared competitive width (LRX semantics)"
            ));
        }
        for isotope in &resonance.isotopes {
            for range in &isotope.ranges {
                if matches!(range.data, RangeData::RMatrixLimited(_)) {
                    validate_rmatrix_limited(range)
                        .map_err(|error| format!("RML validation: {error}"))?;
                }
            }
        }
        for mt in [18, 102] {
            if has_resonance_contribution(resonance, mt) {
                // ENDF-6 permits File 3 background cross sections in resonance ranges but does not require them.
                // Represent an absent optional background explicitly so resonance-only reactions remain complete.
                let zero_background = (!evaluation.mf3.contains_key(&mt)).then(|| Tabulated {
                    interpolation: vec![(2, 2)],
                    x: vec![
                        groups.boundaries_ev[0],
                        groups.boundaries_ev[groups.groups()],
                    ],
                    y: vec![0.0, 0.0],
                });
                let background = evaluation
                    .mf3
                    .get(&mt)
                    .or(zero_background.as_ref())
                    .expect("an MF=3 or explicit zero background is present");
                if zero_background.is_some() {
                    ledger.push(format!(
                        "MT{mt}: optional MF=3 resonance background absent; explicit zero background used"
                    ));
                }
                let reaction = process_reaction(
                    resonance,
                    background,
                    groups,
                    mt,
                    temperature_K,
                    grid_density,
                )
                .map_err(|error| format!("MT{mt} resonance processing: {error}"))?;
                ledger.push(format!(
                    "MT{mt}: raw 0 K MF=2+MF=3 reconstructed on {} points and processed to {} K on {} points",
                    reaction.certificate.zero_k_points,
                    temperature_K,
                    reaction.certificate.output_points
                ));
                for line in &reaction.certificate.ultra_narrow_lines {
                    ledger.push(format!(
                        "MT{mt}: ultra-narrow ZAI={} E={:.17e} eV Gamma={:.17e} eV, Gamma/Gamma_D={:.17e} at {:.17e} K, direct area={:.17e} barn eV, closed area={:.17e} barn eV, abundance-weighted area={:.17e} barn eV, group={}, range-edge={}, core=[{:.17e},{:.17e}] eV",
                        line.isotope_zai,
                        line.energy_ev,
                        line.total_width_ev,
                        line.width_to_doppler_ratio,
                        line.classification_temperature_k,
                        line.direct_area_barn_ev,
                        line.closed_form_area_barn_ev,
                        line.weighted_area_barn_ev,
                        line.affected_group,
                        line.range_edge_decomposition,
                        line.core_low_ev,
                        line.core_high_ev
                    ));
                }
                processed.insert(mt, reaction);
            }
        }
    } else if metadata.evaluation_temperature_k.to_bits() != temperature_K.to_bits() {
        return Err(format!(
            "tabulated evaluation is at {} K but {temperature_K} K was requested and no raw MF=2 reconstruction applies",
            metadata.evaluation_temperature_k
        ));
    }

    let mut rows = Vec::new();
    if format == LibraryFormat::Eaf && !evaluation.mf2_sections.is_empty() {
        ledger.push(format!(
            "EAF processed MF=3 used at its declared temperature; MF=2 sections {:?} are not added a second time",
            evaluation.mf2_sections
        ));
    }
    let mut mts: BTreeSet<i32> = evaluation.mf3.keys().copied().collect();
    mts.extend(evaluation.mf10.keys().copied());
    mts.extend(processed.keys().copied());
    // A product section whose MT has no MF=3, MF=10 or resonance entry would never be
    // visited below, silently dropping its products; the MF=6/MF=9 checks that name
    // this defect only run for visited MTs, so reject such sections up front.
    let orphan = (evaluation.mf6.keys().map(|mt| (6, *mt)))
        .chain(evaluation.mf9.keys().map(|mt| (9, *mt)))
        .chain(
            evaluation
                .mf8
                .keys()
                .filter(|mt| !matches!(**mt, 454 | 457 | 459))
                .map(|mt| (8, *mt)),
        )
        .find(|(_, mt)| !mts.contains(mt));
    if let Some((mf, mt)) = orphan {
        // TENDL evaluations keep orphan MF=6/MF=8/MF=9 records (distribution
        // bookkeeping without a cross section); they can emit no rows, so the
        // normalization profile ledgers them instead of rejecting the file.
        if drop_orphan_sections {
            let orphans: Vec<String> = (evaluation.mf6.keys().map(|mt| (6, *mt)))
                .chain(evaluation.mf9.keys().map(|mt| (9, *mt)))
                .chain(
                    evaluation
                        .mf8
                        .keys()
                        .filter(|mt| !matches!(**mt, 454 | 457 | 459))
                        .map(|mt| (8, *mt)),
                )
                .filter(|(_, mt)| !mts.contains(mt))
                .map(|(mf, mt)| format!("MF{mf}/MT{mt}"))
                .collect();
            ledger.push(format!(
                "orphan_sections: product sections without MF=3/MF=10 reactions ignored: {}",
                orphans.join(", ")
            ));
        } else {
            return Err(format!(
                "MT{mt}/MF={mf} has no matching MF=3 or MF=10 reaction"
            ));
        }
    }
    for mt in mts {
        // TENDL declarations are audited even when the reaction is later omitted. EAF keeps its established
        // skip-before-product-validation behavior and initializes these rows only after the skip decision.
        let mut mf10_products = if format == LibraryFormat::Tendl {
            unique_product_tables(
                evaluation.mf10.get(&mt).map(Vec::as_slice).unwrap_or(&[]),
                &format!("MT{mt}/MF=10"),
            )?
        } else {
            Vec::new()
        };
        let mut collapsed_mf10 = if mf10_products.is_empty() {
            Vec::new()
        } else {
            collapse_mf10_products(groups, mt, &mf10_products)?
        };
        if !mf10_products.is_empty() {
            if let Some(raw_total) = evaluation.mf3.get(&mt) {
                // The retired P18 stress gate is retained as a raw-source
                // diagnostic: the two evaluated sections are compared pointwise and
                // collapsed, but excesses are recorded rather than rejected. The
                // runtime gate below applies the frozen P18b envelope to emitted
                // rows against the processed runtime total.
                let pointwise_audit =
                    audit_pointwise_state_partials(mt, raw_total, &mf10_products)?;
                let collapsed_total = checked_collapse(groups, raw_total, &format!("MT{mt}/MF=3"))?;
                let collapsed_audit =
                    audit_collapsed_state_partials(mt, &collapsed_total, &collapsed_mf10)?;
                let excesses = pointwise_audit.excesses() + collapsed_audit.excesses();
                if excesses > 0 {
                    ledger.push(format!(
                    "MT{mt}: raw MF=10-vs-MF=3 audit recorded {excesses} excess(es) beyond the retired P18 stress tolerance ({} pointwise, {} collapsed; max relative excess {:.6e}); kept as source diagnostics",
                    pointwise_audit.excesses(),
                    collapsed_audit.excesses(),
                    pointwise_audit
                        .max_relative_excess
                        .max(collapsed_audit.max_relative_excess)
                ));
                }
            } else if mt == 18 && mf10_products.iter().any(|product| product.zap == -1) {
                ledger.push(
                    "MT18: no MF=3 total; the MF=10 IZAP=-1 total-fission sentinel supplies the permitted runtime comparator"
                        .into(),
                );
            } else {
                // P38: any MT with MF=10 products but no MF=3 total uses its
                // own MF=10 partial sum as the runtime comparator — internal
                // completeness, not an independently anchored total. The
                // P25 Amendment B path for fission generalizes here: ENDF-6
                // does not require an MF=3 section for every MF=10 section,
                // and activation-oriented files lawfully ship production-only
                // channels. The emitted-row envelope still applies against
                // this comparator downstream.
                ledger.push(format!(
                    "MT{mt}: no MF=3 total{}; the MF=10 partial sum supplies the runtime comparator (missing_total_self_comparator: conservation is internal completeness, not anchored to an independent total)",
                    if mt == 18 { " or total-fission sentinel" } else { "" }
                ));
            }
        }
        let has_lmf6 = evaluation
            .mf8
            .get(&mt)
            .is_some_and(|products| products.iter().any(|product| product.lmf == 6));
        if skip_mt(mt, metadata.projectile, has_lmf6) {
            if mt == 5 && evaluation.mf8.contains_key(&mt) {
                ledger.push("MT5 aggregate products omitted for a neutron evaluation".into());
            }
            continue;
        }
        // Gamma-specific: ENDF-6 defines MT=4 as the total single-neutron-production
        // channel, the sum of the discrete/continuum detail MTs 50-91, so exactly one of
        // the two may emit rows. Scoped to the gamma projectile only (neutron already
        // special-cases 4/51-91 via `inelastic`, and proton/deuteron/alpha corpora that
        // reach here today do so without MT50-91 detail present, so widening this to them
        // would change already-shipped charged-particle library bytes).
        // - MT=4 with its own MF=8 declaration (TENDL-2025 Ta-181, W-186: state-resolved
        //   MF=10 residual production) carries the channel through the normal descriptor
        //   path, and every MT50-91 detail section is skipped.
        // - MT=4 without MF=8 is skipped when MT50-91 detail is present; the detail MTs
        //   carry the channel through the missing-MF=8 ground-state rule.
        if metadata.projectile.is_gamma()
            && (50..=91).contains(&mt)
            && evaluation.mf8.contains_key(&4)
        {
            ledger.push(format!(
                "MT{mt}: gamma single-neutron-production detail duplicates MT4, which carries its own MF=8 state-resolved declaration; skipped to avoid double counting"
            ));
            continue;
        }
        if mt == 4
            && metadata.projectile.is_gamma()
            && !evaluation.mf8.contains_key(&mt)
            && (50..=91).any(|detail_mt| evaluation.mf3.contains_key(&detail_mt))
        {
            ledger.push(
                "MT4: gamma total single-neutron-production duplicates MT50-91 detail already present (no MF=8 declaration of its own); skipped to avoid double counting".into(),
            );
            continue;
        }
        if format != LibraryFormat::Tendl {
            mf10_products = unique_product_tables(
                evaluation.mf10.get(&mt).map(Vec::as_slice).unwrap_or(&[]),
                &format!("MT{mt}/MF=10"),
            )?;
            collapsed_mf10 = collapse_mf10_products(groups, mt, &mf10_products)?;
        }
        let descriptors = evaluation.mf8.get(&mt).map(Vec::as_slice).unwrap_or(&[]);

        if inelastic(mt, metadata.projectile) {
            if mf10_products.iter().any(|product| product.zap < 0) {
                return Err(format!("MT{mt}/MF=10 contains an invalid negative product"));
            }
            let actual: BTreeSet<_> = mf10_products
                .iter()
                .map(|product| (product.zap, product.lfs))
                .collect();
            // Inelastic MF=10 commonly tabulates both return to the ground state and production of a metastable
            // state. Validate the complete declaration before intentionally retaining only transmuting LFS>0 rows.
            if let Some(note) =
                validate_descriptors(descriptors, 10, &actual, drop_orphan_sections)?
            {
                ledger.push(format!("MT{mt}: {note}"));
            }
            let retained: BTreeSet<_> = mf10_products
                .iter()
                .filter(|product| product.lfs > 0)
                .map(|product| (product.zap, product.lfs))
                .collect();
            if retained.is_empty() {
                continue;
            }
            let mut loss = vec![0.0; groups.groups()];
            let mut product_rows = Vec::new();
            for (product, sigma) in collapsed_mf10
                .into_iter()
                .filter(|(product, _)| product.lfs > 0)
            {
                sum_groups(&mut loss, &sigma)?;
                let raw_state = RawProductState::from_table(
                    descriptor_for(descriptors, 10, product.zap, product.lfs),
                    product,
                )?;
                if let Some(delta) = raw_state.elfs_qm_qi_conflict_eV() {
                    ledger.push(format!(
                        "MT{mt} ZAP={}/LFS={}: MF=8 ELFS conflicts with QM-QI by {delta:.6e} eV within the 1 keV precedence bound; resolved to the evaluated ELFS (elfs_qm_qi_conflict_resolved)",
                        product.zap, product.lfs
                    ));
                }
                product_rows.push(BuiltRow {
                    mt,
                    zap: product.zap,
                    lfs: product.lfs,
                    lmf: 10,
                    sigma,
                    raw_state: Some(raw_state),
                });
            }
            rows.push(BuiltRow {
                mt,
                zap: -1,
                lfs: -1,
                lmf: 0,
                sigma: loss,
                raw_state: None,
            });
            rows.extend(product_rows);
            ledger.push(format!(
                "MT{mt}: retained {} metastable inelastic product channel(s)",
                retained.len()
            ));
            continue;
        }

        let total = if let Some(reaction) = processed.get(&mt) {
            checked_groups(reaction.collapse(groups)?, &format!("MT{mt}/MF=2+MF=3"))?
        } else if let Some(table) = evaluation.mf3.get(&mt) {
            checked_collapse(groups, table, &format!("MT{mt}/MF=3"))?
        } else {
            if !evaluation.mf10.contains_key(&mt) {
                return Err(format!("MT{mt} has neither MF=3 nor MF=10 data"));
            }
            if let Some((_, total_fission)) = collapsed_mf10
                .iter_mut()
                .find(|(product, _)| product.zap == -1)
            {
                std::mem::take(total_fission)
            } else {
                let mut total = vec![0.0; groups.groups()];
                for (_, partial) in collapsed_mf10
                    .iter()
                    .filter(|(product, _)| product.zap >= 0)
                {
                    sum_groups(&mut total, partial)?;
                }
                total
            }
        };
        rows.push(BuiltRow {
            mt,
            zap: -1,
            lfs: -1,
            lmf: 0,
            sigma: total.clone(),
            raw_state: None,
        });
        let mut done = HashSet::new();

        if evaluation.mf10.contains_key(&mt) {
            let total_fission = mf10_products
                .iter()
                .filter(|product| product.zap == -1)
                .count();
            if total_fission > 1 || (total_fission == 1 && mt != 18) {
                return Err(format!(
                    "MT{mt}/MF=10 contains an invalid total-fission sentinel"
                ));
            }
            if total_fission == 1 {
                ledger.push(
                    "MT18: MF=10 IZAP=-1 total-fission sentinel validated and omitted as an inventory product"
                        .into(),
                );
            }
            let actual: BTreeSet<_> = mf10_products
                .iter()
                .filter(|product| product.zap >= 0)
                .map(|product| (product.zap, product.lfs))
                .collect();
            if metadata.projectile.is_gamma() && mt == 18 && !actual.is_empty() {
                return Err(format!(
                    "MT18: {} declared photofission product yield(s) present; photofission yields are out of scope for v1 (the total-fission IZAP=-1 sentinel is the only permitted MT18 content for gamma)",
                    actual.len()
                ));
            }
            if let Some(note) =
                validate_descriptors(descriptors, 10, &actual, drop_orphan_sections)?
            {
                ledger.push(format!("MT{mt}: {note}"));
            }
            // Amendment B mechanism gate: the secondary envelope is available
            // only to a ZAP whose declared product gridpoints are all
            // consistent with the raw MF=3 total — proven grid-density
            // interpolation artifacts, never declared-value contradictions.
            let interp_zaps: BTreeSet<i32> = match evaluation.mf3.get(&mt) {
                Some(raw_total) if !processed.contains_key(&mt) => {
                    declared_consistent_zaps(mt, raw_total, &mf10_products)?
                }
                _ => BTreeSet::new(),
            };
            let mut vectors: BTreeMap<i32, Vec<&mut Vec<f64>>> = BTreeMap::new();
            for (product, sigma) in &mut collapsed_mf10 {
                if product.zap >= 0 {
                    vectors.entry(product.zap).or_default().push(sigma);
                }
            }
            for (zap, mut states) in vectors {
                let report = reconcile_emitted_states(
                    mt,
                    10,
                    zap,
                    states.as_mut_slice(),
                    &total,
                    strict_states,
                    normalize_state_sums,
                    interp_zaps.contains(&zap),
                    metadata.mat,
                    metadata.za,
                    source_sha256,
                )?;
                if report.floor_reconciled > 0 {
                    ledger.push(format!(
                        "MT{mt}/MF=10 ZAP={zap}: emitted state sum exceeded the runtime total by a physically weightless amount in {} of {} group(s); accepted unchanged as floor_reconciled (absolute excess below 1e-15 barn)",
                        report.floor_reconciled,
                        report.checked
                    ));
                }
                if report.interp_reconciled > 0 {
                    ledger.push(format!(
                        "MT{mt}/MF=10 ZAP={zap}: emitted state sum exceeded the runtime total beyond the standard envelope in {} of {} group(s); scaled by the common factor T/S under the mechanism-gated 0.03 interpolation-artifact envelope (interp_artifact_reconciled; declared product gridpoints all consistent with MF=3)",
                        report.interp_reconciled,
                        report.checked
                    ));
                }
                if report.scaled > 0 {
                    ledger.push(format!(
                        "MT{mt}/MF=10 ZAP={zap}: emitted state sum exceeded the runtime total in {} of {} group(s); scaled by the common factor T/S (min scale {:.6e}, max relative excess {:.6e}, {} one-ULP closure correction(s))",
                        report.scaled,
                        report.checked,
                        report.min_scale,
                        report.max_relative_excess,
                        report.ulp_corrections
                    ));
                }
                if report.normalized > 0 {
                    ledger.push(format!(
                        "state_sum_normalized: MT{mt}/MF=10 ZAP={zap} emitted state sum exceeded the runtime total outside every envelope in {} of {} group(s); scaled by the common factor T/S under the normalization profile (max relative excess {:.6e})",
                        report.normalized,
                        report.checked,
                        report.max_relative_excess
                    ));
                }
            }
            for (product, sigma) in collapsed_mf10
                .into_iter()
                .filter(|(product, _)| product.zap >= 0)
            {
                if !done.insert((product.zap, product.lfs)) {
                    return Err(format!(
                        "MT{mt} product ZAP={}/LFS={} has conflicting definitions",
                        product.zap, product.lfs
                    ));
                }
                let raw_state = RawProductState::from_table(
                    descriptor_for(descriptors, 10, product.zap, product.lfs),
                    product,
                )?;
                if let Some(delta) = raw_state.elfs_qm_qi_conflict_eV() {
                    ledger.push(format!(
                        "MT{mt} ZAP={}/LFS={}: MF=8 ELFS conflicts with QM-QI by {delta:.6e} eV within the 1 keV precedence bound; resolved to the evaluated ELFS (elfs_qm_qi_conflict_resolved)",
                        product.zap, product.lfs
                    ));
                }
                rows.push(BuiltRow {
                    mt,
                    zap: product.zap,
                    lfs: product.lfs,
                    lmf: 10,
                    sigma,
                    raw_state: Some(raw_state),
                });
            }
        }

        if let Some(declared_products) = evaluation.mf9.get(&mt) {
            let products = unique_product_tables(declared_products, &format!("MT{mt}/MF=9"))?;
            let reaction = evaluation
                .mf3
                .get(&mt)
                .ok_or_else(|| format!("MT{mt}/MF=9 has no matching MF=3 reaction"))?;
            let actual: BTreeSet<_> = products
                .iter()
                .map(|product| (product.zap, product.lfs))
                .collect();
            if let Some(note) = validate_descriptors(descriptors, 9, &actual, drop_orphan_sections)?
            {
                ledger.push(format!("MT{mt}: {note}"));
            }
            let mut collapsed_mf9: Vec<(&ProductTable, Vec<f64>)> = Vec::new();
            for product in products {
                if !done.insert((product.zap, product.lfs)) {
                    return Err(format!(
                        "MT{mt} product ZAP={}/LFS={} has conflicting definitions",
                        product.zap, product.lfs
                    ));
                }
                let sigma = if let Some(processed) = processed.get(&mt) {
                    checked_groups(
                        processed.collapse_product(groups, &[&product.table])?,
                        &format!("MT{mt}/MF=2+MF=3*MF=9"),
                    )?
                } else {
                    checked_product(
                        groups,
                        &[reaction, &product.table],
                        &format!("MT{mt}/MF=3*MF=9"),
                    )?
                };
                collapsed_mf9.push((product, sigma));
            }
            let mut vectors: BTreeMap<i32, Vec<&mut Vec<f64>>> = BTreeMap::new();
            for (product, sigma) in &mut collapsed_mf9 {
                vectors.entry(product.zap).or_default().push(sigma);
            }
            for (zap, mut states) in vectors {
                let report = reconcile_emitted_states(
                    mt,
                    9,
                    zap,
                    states.as_mut_slice(),
                    &total,
                    strict_states,
                    normalize_state_sums,
                    false,
                    metadata.mat,
                    metadata.za,
                    source_sha256,
                )?;
                if report.floor_reconciled > 0 {
                    ledger.push(format!(
                        "MT{mt}/MF=9 ZAP={zap}: emitted production sum exceeded the runtime total by a physically weightless amount in {} of {} group(s); accepted unchanged as floor_reconciled (absolute excess below 1e-15 barn)",
                        report.floor_reconciled,
                        report.checked
                    ));
                }
                if report.scaled > 0 {
                    ledger.push(format!(
                        "MT{mt}/MF=9 ZAP={zap}: emitted production sum exceeded the runtime total in {} of {} group(s); scaled by the common factor T/S under the frozen standard envelope (min scale {:.6e}, max relative excess {:.6e}, {} one-ULP closure correction(s))",
                        report.scaled,
                        report.checked,
                        report.min_scale,
                        report.max_relative_excess,
                        report.ulp_corrections
                    ));
                }
                if report.normalized > 0 {
                    ledger.push(format!(
                        "state_sum_normalized: MT{mt}/MF=9 ZAP={zap} emitted production sum exceeded the runtime total outside every envelope in {} of {} group(s); scaled by the common factor T/S under the normalization profile (max relative excess {:.6e})",
                        report.normalized,
                        report.checked,
                        report.max_relative_excess
                    ));
                }
            }
            for (product, sigma) in collapsed_mf9 {
                let raw_state = RawProductState::from_table(
                    descriptor_for(descriptors, 9, product.zap, product.lfs),
                    product,
                )?;
                if let Some(delta) = raw_state.elfs_qm_qi_conflict_eV() {
                    ledger.push(format!(
                        "MT{mt} ZAP={}/LFS={}: MF=8 ELFS conflicts with QM-QI by {delta:.6e} eV within the 1 keV precedence bound; resolved to the evaluated ELFS (elfs_qm_qi_conflict_resolved)",
                        product.zap, product.lfs
                    ));
                }
                rows.push(BuiltRow {
                    mt,
                    zap: product.zap,
                    lfs: product.lfs,
                    lmf: 9,
                    sigma,
                    raw_state: Some(raw_state),
                });
            }
        }

        for descriptor in descriptors.iter().filter(|product| product.lmf == 3) {
            if !done.insert((descriptor.zap, descriptor.lfs)) {
                return Err(format!(
                    "MT{mt} product ZAP={}/LFS={} has conflicting definitions",
                    descriptor.zap, descriptor.lfs
                ));
            }
            rows.push(BuiltRow {
                mt,
                zap: descriptor.zap,
                lfs: descriptor.lfs,
                lmf: 3,
                sigma: total.clone(),
                raw_state: Some(RawProductState::from_descriptor(descriptor)),
            });
        }

        if has_lmf6 {
            let reaction = evaluation
                .mf3
                .get(&mt)
                .ok_or_else(|| format!("MT{mt}/MF=6 has no matching MF=3 reaction"))?;
            let yields = evaluation
                .mf6
                .get(&mt)
                .ok_or_else(|| format!("MT{mt}/MF=8 declares LMF=6 but MF=6 is missing"))?;
            let (products, omitted_neutron) = match_mf6(descriptors, yields)?;
            if omitted_neutron {
                ledger.push(format!(
                    "MT{mt}: emitted free-neutron MF=6 product omitted from inventory"
                ));
            }
            for (product, descriptor) in products {
                if !done.insert((descriptor.zap, descriptor.lfs)) {
                    return Err(format!(
                        "MT{mt} product ZAP={}/LFS={} has conflicting definitions",
                        descriptor.zap, descriptor.lfs
                    ));
                }
                rows.push(BuiltRow {
                    mt,
                    zap: descriptor.zap,
                    lfs: descriptor.lfs,
                    lmf: 6,
                    sigma: checked_product(
                        groups,
                        &[reaction, &product.yield_table],
                        &format!("MT{mt}/MF=3*MF=6"),
                    )?,
                    raw_state: Some(RawProductState::from_descriptor(&descriptor)),
                });
            }
        }

        if done.is_empty() {
            if mt == 18 {
                rows.push(BuiltRow {
                    mt,
                    zap: 0,
                    lfs: 0,
                    lmf: 0,
                    sigma: total,
                    raw_state: None,
                });
            } else if let Some(delta) = products_by_mt.get(&mt) {
                if let Some(zap) = residual_product(metadata.za, metadata.projectile, *delta) {
                    rows.push(BuiltRow {
                        mt,
                        zap,
                        lfs: 0,
                        lmf: -1,
                        sigma: total,
                        raw_state: None,
                    });
                } else {
                    rows.push(BuiltRow {
                        mt,
                        zap: 0,
                        lfs: 0,
                        lmf: -2,
                        sigma: total,
                        raw_state: None,
                    });
                    ledger.push(format!(
                        "MT{mt}: residual arithmetic is not a bound nuclide"
                    ));
                }
            } else if metadata.projectile.is_gamma() && missing_mf8_ground_state_delta(mt).is_some()
            {
                let delta = missing_mf8_ground_state_delta(mt).expect("checked Some above");
                if let Some(zap) = residual_product(metadata.za, metadata.projectile, delta) {
                    rows.push(BuiltRow {
                        mt,
                        zap,
                        lfs: 0,
                        lmf: -1,
                        sigma: total,
                        raw_state: None,
                    });
                    ledger.push(format!(
                        "MT{mt}: no MF=8 product declaration; residual resolved from the ENDF MT reaction definition (ground state, missing_mf8_ground_state_delta)"
                    ));
                } else {
                    rows.push(BuiltRow {
                        mt,
                        zap: 0,
                        lfs: 0,
                        lmf: -2,
                        sigma: total,
                        raw_state: None,
                    });
                    ledger.push(format!(
                        "MT{mt}: residual arithmetic is not a bound nuclide"
                    ));
                }
            } else {
                rows.push(BuiltRow {
                    mt,
                    zap: 0,
                    lfs: 0,
                    lmf: -2,
                    sigma: total,
                    raw_state: None,
                });
                ledger.push(format!("MT{mt}: product is unmapped leakage"));
            }
        }
    }

    // Lumped-channel synthesis (P39): ENDF-6 carries discrete-state +
    // continuum charged-particle production in MT600-849. Where the
    // summary MT (103-107) has no coverage in MF3, the processed set, or
    // MF10, the family's collapsed tables sum into one canonical-MT row;
    // excitation-level branching to residual isomers is not attributed
    // (REAC-equivalent lumped semantics). Where summary coverage exists
    // the lumped sections are redundant decomposition and skipped.
    const LUMPED_FAMILIES: &[(std::ops::RangeInclusive<i32>, i32)] = &[
        (600..=649, 103),
        (650..=699, 104),
        (700..=749, 105),
        (750..=799, 106),
        (800..=849, 107),
    ];
    for (range, summary_mt) in LUMPED_FAMILIES {
        let lumped: Vec<i32> = evaluation
            .mf3
            .keys()
            .filter(|mt| range.contains(mt))
            .copied()
            .collect();
        if lumped.is_empty() {
            continue;
        }
        if processed.contains_key(summary_mt)
            || evaluation.mf3.contains_key(summary_mt)
            || evaluation.mf10.contains_key(summary_mt)
        {
            ledger.push(format!(
                "MT{}-{}: {} lumped channel(s) present but MT{summary_mt} coverage already governs the residual; lumped sections skipped",
                lumped.first().unwrap(),
                lumped.last().unwrap(),
                lumped.len()
            ));
            continue;
        }
        let mut sigma = vec![0.0; groups.groups()];
        for mt in &lumped {
            let collapsed = checked_collapse(groups, &evaluation.mf3[mt], &format!("MT{mt}/MF=3"))?;
            sum_groups(&mut sigma, &collapsed)?;
        }
        let delta = products_by_mt
            .get(summary_mt)
            .copied()
            .ok_or_else(|| format!("MT{summary_mt} has no product mapping"))?;
        let Some(zap) = residual_product(metadata.za, metadata.projectile, delta) else {
            ledger.push(format!(
                "MT{summary_mt}: lumped-channel residual arithmetic is not a bound nuclide"
            ));
            continue;
        };
        rows.push(BuiltRow {
            mt: *summary_mt,
            zap,
            lfs: 0,
            lmf: -1,
            sigma,
            raw_state: None,
        });
        ledger.push(format!(
            "MT{summary_mt}: synthesized from {} lumped MF=3 channel(s) (lumped_channel_synthesis: discrete-level and continuum production summed; excitation-level branching to residual isomers not attributed)",
            lumped.len()
        ));
    }

    if format == LibraryFormat::Eaf {
        remap_eaf_levels(&mut rows, &mut ledger);
    }
    let index = TargetIndex {
        file: file.into(),
        source_sha256: source_sha256.into(),
        mat: metadata.mat,
        za: metadata.za,
        liso: metadata.liso,
        lis: metadata.lis,
        elis_eV: metadata.elis_ev,
        awr: metadata.awr,
        evaluation_temperature_K: metadata.evaluation_temperature_k,
        n_mf2: evaluation.mf2_sections.len(),
        n_mf3: evaluation.mf3.len(),
        n_mf6: evaluation.mf6.len(),
        n_mf8: evaluation.mf8.len(),
        n_mf9: evaluation.mf9.len(),
        n_mf10: evaluation.mf10.len(),
        n_rows: rows.len(),
        state_mappings: Vec::new(),
        ledger,
    };
    Ok(BuiltTarget { index, rows })
}
