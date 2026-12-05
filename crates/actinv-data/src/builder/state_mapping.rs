//! Product-state descriptors, the state catalog, decay-isomer matching, and mapping emitted states.

use super::*;

impl RawProductState {
    pub(super) fn from_descriptor(descriptor: &ProductRef) -> Self {
        Self {
            raw_lfs: descriptor.lfs,
            elfs_eV: Some(descriptor.elfs_ev),
            qm_eV: None,
            qi_eV: None,
        }
    }

    pub(super) fn from_table(
        descriptor: Option<&ProductRef>,
        table: &ProductTable,
    ) -> Result<Self, String> {
        let state = Self {
            raw_lfs: table.lfs,
            elfs_eV: descriptor.map(|value| value.elfs_ev),
            qm_eV: Some(table.qm_ev),
            qi_eV: Some(table.qi_ev),
        };
        state.excitation_eV()?;
        Ok(state)
    }

    pub(super) fn qm_minus_qi_eV(self) -> Result<Option<f64>, String> {
        match (self.qm_eV, self.qi_eV) {
            (Some(qm), Some(qi)) => {
                let value = qm - qi;
                if value < -excitation_tolerance(0.0, value) {
                    return Err(format!(
                        "LFS={} has negative QM-QI excitation {value:.17e} eV",
                        self.raw_lfs
                    ));
                }
                Ok(Some(value.max(0.0)))
            }
            (None, None) => Ok(None),
            _ => Err("product state has only one of QM/QI".into()),
        }
    }

    /// P25 Amendment B: when MF=8 ELFS and the QM-QI-derived excitation
    /// disagree beyond the consistency tolerance but by at most
    /// `ELFS_PRECEDENCE_BOUND_EV`, the evaluated ELFS is authoritative; the
    /// conflict is ledgered by the caller as `elfs_qm_qi_conflict_resolved`.
    /// A conflict beyond the bound remains a construction failure.
    pub(super) fn excitation_eV(self) -> Result<Option<f64>, String> {
        let q_excitation = self.qm_minus_qi_eV()?;
        if let Some(delta) = self.elfs_qm_qi_delta_eV() {
            if delta > ELFS_PRECEDENCE_BOUND_EV {
                return Err(format!(
                    "LFS={} MF=8 ELFS={:.17e} eV conflicts with QM-QI={:.17e} eV beyond the {:.0e} eV precedence bound",
                    self.raw_lfs,
                    self.elfs_eV.unwrap_or_default(),
                    q_excitation.unwrap_or_default(),
                    ELFS_PRECEDENCE_BOUND_EV
                ));
            }
        }
        Ok(self.elfs_eV.or(q_excitation))
    }

    /// The absolute |ELFS − (QM−QI)| delta when both exist, or None. A delta
    /// inside `excitation_tolerance` is ordinary rounding and is not a
    /// conflict; anything larger must be resolved or fail.
    pub(super) fn elfs_qm_qi_delta_eV(self) -> Option<f64> {
        let elfs = self.elfs_eV?;
        let derived = self.qm_minus_qi_eV().ok().flatten()?;
        Some((elfs - derived).abs())
    }

    /// Some(delta) only for a genuine conflict — beyond the consistency
    /// tolerance — so callers can ledger `elfs_qm_qi_conflict_resolved`.
    pub(super) fn elfs_qm_qi_conflict_eV(self) -> Option<f64> {
        let elfs = self.elfs_eV?;
        let derived = self.qm_minus_qi_eV().ok().flatten()?;
        let delta = (elfs - derived).abs();
        (delta > excitation_tolerance(elfs, derived)).then_some(delta)
    }
}

pub(super) fn descriptor_for(
    products: &[ProductRef],
    lmf: i32,
    zap: i32,
    lfs: i32,
) -> Option<&ProductRef> {
    products
        .iter()
        .find(|product| product.lmf == lmf && product.zap == zap && product.lfs == lfs)
}

pub(super) type MatchedMf6<'a> = (Vec<(&'a Mf6Product, ProductRef)>, bool);

pub(super) fn match_mf6<'a>(
    products: &[ProductRef],
    yields: &'a [Mf6Product],
) -> Result<MatchedMf6<'a>, String> {
    let declared: Vec<_> = products
        .iter()
        .filter(|product| product.lmf == 6)
        .copied()
        .collect();
    let mut used = vec![false; yields.len()];
    let mut matched = Vec::with_capacity(declared.len());
    let mut omitted_neutron = false;
    for descriptor in declared {
        let index = yields
            .iter()
            .enumerate()
            .position(|(index, product)| !used[index] && product.zap == descriptor.zap)
            .ok_or_else(|| {
                format!(
                    "MF=8 declares ZAP={}/LFS={} with no matching MF=6 yield",
                    descriptor.zap, descriptor.lfs
                )
            })?;
        used[index] = true;
        if descriptor.zap == 1 {
            omitted_neutron = true;
        } else if descriptor.zap != 0 {
            matched.push((&yields[index], descriptor));
        }
    }
    for (used, product) in used.into_iter().zip(yields) {
        if !used && product.zap != 0 {
            return Err(format!(
                "MF=6 ZAP={} yield has no matching MF=8/LMF=6 declaration",
                product.zap
            ));
        }
    }
    Ok((matched, omitted_neutron))
}

pub(super) fn residual_product(
    target_za: i32,
    projectile: Projectile,
    neutron_delta: (i32, i32),
) -> Option<i32> {
    let target = (target_za / 1000, target_za % 1000);
    let incident = projectile.za();
    let z = target.0 + neutron_delta.0 + incident.0;
    let a = target.1 + neutron_delta.1 + incident.1 - 1;
    (z > 0 && a > 0 && a >= z).then_some(z * 1000 + a)
}

/// Ground-state residual delta (P94 missing-MF=8 rule) for gamma MTs whose reaction
/// definition is single-neutron production but that are absent from the vendored
/// `mt_products.json` table: MT=50 (ground state), MT=51-90 (discrete levels) and
/// MT=91 (continuum), plus the MT=4 total when it is the only coverage of that
/// channel. All four share the same neutron-incidence-convention net delta as
/// MT=16's per-neutron encoding for a single neutron removed: charge unchanged,
/// one nucleon lighter under a neutron-equivalent incidence (delta (0, 0), which
/// `residual_product` then generalizes for the actual projectile mass). This
/// deliberately discards excitation-level attribution (ground-state residual only),
/// exactly as the protocol's "ENDF MT reaction definition (ground state)" wording
/// specifies, and is applied only where MF=8 is absent and `mt_products.json` has no
/// entry, so it never overrides a declared product.
pub(super) fn missing_mf8_ground_state_delta(mt: i32) -> Option<(i32, i32)> {
    if mt == 4 || (50..=91).contains(&mt) {
        Some((0, 0))
    } else {
        None
    }
}

pub(super) fn remap_eaf_levels(rows: &mut [BuiltRow], ledger: &mut Vec<String>) {
    let mut levels: BTreeMap<(i32, i32), BTreeSet<i32>> = BTreeMap::new();
    for row in rows.iter().filter(|row| row.lfs > 0) {
        levels.entry((row.mt, row.zap)).or_default().insert(row.lfs);
    }
    for ((mt, zap), values) in levels {
        let original: Vec<i32> = values.into_iter().collect();
        let canonical: Vec<i32> = (1..=original.len() as i32).collect();
        if original == canonical {
            continue;
        }
        let mapping: BTreeMap<i32, i32> = original
            .iter()
            .copied()
            .zip(canonical.iter().copied())
            .collect();
        for row in rows
            .iter_mut()
            .filter(|row| row.mt == mt && row.zap == zap && row.lfs > 0)
        {
            row.lfs = mapping[&row.lfs];
        }
        ledger.push(format!(
            "MT{mt}->{zap}: LFS {original:?} remapped to decay isomers {canonical:?}"
        ));
    }
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct CatalogObservation {
    pub(super) lis: i32,
    pub(super) elis_eV: f64,
    pub(super) file: String,
    pub(super) source_sha256: String,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct CatalogState {
    pub(super) za: i32,
    pub(super) liso: i32,
    pub(super) representative: CatalogObservation,
    pub(super) evaluations: Vec<CatalogObservation>,
    pub(super) decision: &'static str,
}

pub(super) type StateCatalog = BTreeMap<i32, Vec<CatalogState>>;

pub(super) fn build_state_catalog(sources: &[BuiltSource]) -> Result<StateCatalog, String> {
    let mut observations: BTreeMap<(i32, i32), Vec<CatalogObservation>> = BTreeMap::new();
    for source in sources {
        for target in &source.targets {
            let index = &target.index;
            if !index.elis_eV.is_finite() || index.elis_eV < 0.0 || index.lis < 0 || index.liso < 0
            {
                return Err(format!(
                    "target ZA={}/LISO={} has invalid LIS={} or ELIS={} eV",
                    index.za, index.liso, index.lis, index.elis_eV
                ));
            }
            if (index.liso == 0 && index.lis != 0)
                || (index.liso > 0 && (index.lis == 0 || index.liso > index.lis))
            {
                return Err(format!(
                    "target ZA={}/LISO={} has inconsistent physical LIS={}",
                    index.za, index.liso, index.lis
                ));
            }
            if index.liso == 0 && index.elis_eV.abs() > excitation_tolerance(0.0, index.elis_eV) {
                return Err(format!(
                    "ground target ZA={} has nonzero ELIS={:.17e} eV",
                    index.za, index.elis_eV
                ));
            }
            observations
                .entry((index.za, index.liso))
                .or_default()
                .push(CatalogObservation {
                    lis: index.lis,
                    elis_eV: index.elis_eV,
                    file: index.file.clone(),
                    source_sha256: index.source_sha256.clone(),
                });
        }
    }

    let mut catalog: StateCatalog = BTreeMap::new();
    for ((za, liso), mut evaluations) in observations {
        evaluations.sort_by(|left, right| {
            left.elis_eV
                .total_cmp(&right.elis_eV)
                .then_with(|| left.lis.cmp(&right.lis))
                .then_with(|| left.file.cmp(&right.file))
                .then_with(|| left.source_sha256.cmp(&right.source_sha256))
        });
        let low = evaluations
            .first()
            .ok_or("state catalog observation group is empty")?;
        let high = evaluations
            .last()
            .ok_or("state catalog observation group is empty")?;
        if (high.elis_eV - low.elis_eV).abs() > excitation_tolerance(low.elis_eV, high.elis_eV) {
            return Err(format!(
                "duplicate target ZA={za}/LISO={liso} has conflicting ELIS values {:.17e} eV in '{}' and {:.17e} eV in '{}'",
                low.elis_eV, low.file, high.elis_eV, high.file
            ));
        }
        let representative = low.clone();
        let decision = if evaluations.len() == 1 {
            "unique_evaluation"
        } else {
            "duplicate_evaluations_agree"
        };
        catalog.entry(za).or_default().push(CatalogState {
            za,
            liso,
            representative,
            evaluations,
            decision,
        });
    }
    for states in catalog.values_mut() {
        states.sort_by_key(|state| state.liso);
    }
    Ok(catalog)
}

/// Base for synthesized isomer ordinals: a state the decay sublibrary does
/// not know must not alias a decay-occupied LISO, so its emitted identity
/// is offset into a range the chain can never resolve (decay LISOs are
/// single digits).
pub(super) const SYNTHETIC_LISO_BASE: i32 = 10_000;

/// Absolute-plus-relative tolerance for matching a declared excitation
/// against a decay-sublibrary ELIS. TENDL-era product excitation fields
/// carry ~10-100 eV rounding; neighbouring isomer excitations are separated
/// by keV-scale gaps, so a generous floor stays unambiguous.
pub(super) fn decay_elis_tolerance(elis_eV: f64) -> f64 {
    100.0_f64.max(elis_eV.abs() * 1.0e-4)
}

/// Loose excitation window for cross-library state identity. Independent
/// evaluations disagree on an isomer's level energy by up to ~0.5 keV where
/// the level schemes themselves differ (ENDF/B-VIII places Sb-120m at 151
/// keV while TENDL-2017 and JEFF-3.3 agree on 200 keV). The window stays a
/// last-resort tier: it fires only when exactly one decay isomer lies
/// inside it, so neighbouring states can never be confused.
pub(super) fn decay_elis_loose_tolerance(elis_eV: f64) -> f64 {
    250.0_f64.max(elis_eV.abs() * 1.0e-3)
}

/// Decay-sublibrary state tables mirroring the chain's own merge order:
/// the primary evaluation is consulted first and the fallback fills the
/// coverage the primary lacks. The XS file's declared level scheme follows
/// whichever evaluator compiled it, so a state absent from one table is
/// often present in the other (TENDL-2017's Sb-120M at 200 keV / LIS=6 is
/// JEFF-3.3's exact entry while ENDF/B-VIII numbers the same 5.76-day
/// isomer from a different scheme).
pub struct DecayStateTables {
    pub primary: HashMap<i32, Vec<DecayStateEntry>>,
    pub fallback: Option<HashMap<i32, Vec<DecayStateEntry>>>,
}

/// Emit one matched decay isomer, optionally requiring the match be the
/// sole candidate inside its window.
pub(super) fn decay_match_elis(
    states: &[DecayStateEntry],
    elis_eV: f64,
    tolerance: f64,
    unique: bool,
) -> Option<i32> {
    let mut best: Option<(&DecayStateEntry, f64)> = None;
    let mut inside = 0usize;
    let mut tied = 0usize;
    for state in states.iter().filter(|state| state.liso > 0) {
        let delta = (state.elis_eV - elis_eV).abs();
        if delta > tolerance {
            continue;
        }
        inside += 1;
        match best {
            Some((_, d)) if delta > d => {}
            Some((_, d)) if delta == d => tied += 1,
            _ => {
                best = Some((state, delta));
                tied = 1;
            }
        }
    }
    if unique && inside != 1 {
        return None;
    }
    // An exact-distance tie cannot be broken by energy — real tables do
    // carry distinct isomers at identical ELIS (ENDF-B-VIII.0 declares two
    // states at ELIS=0 for Eu-136, Tb-154, Lu-162 and Bi-194), and choosing
    // one would silently attach the wrong isomer's decay. Unresolved rows
    // fall through to the LIS tier or the caller's conservative path.
    if tied > 1 {
        return None;
    }
    best.map(|(state, _)| state.liso)
}

/// Resolve a state's (level-index label, excitation energy) pair onto the
/// decay sublibrary's LISO. Energy is the physical identifier and wins
/// first; the evaluator's LIS label is the fallback. Both identifiers are
/// cross-library stable where a file's own LISO label is not (TENDL-2017's
/// Ta-182M file declares LISO=1 for the state the decay sublibrary numbers
/// LIS=29 / LISO=2). The fallback table is consulted before the loose
/// tiers: an exact fallback match is stronger evidence than a near-energy
/// primary match.
pub(super) fn decay_resolve(
    tables: &DecayStateTables,
    za: i32,
    lis: Option<i32>,
    elis_eV: Option<f64>,
) -> Option<(i32, &'static str)> {
    let lis = lis.filter(|value| *value > 0);
    let elis = elis_eV.filter(|value| *value > 0.0);
    type DecayTier<'a> = (
        &'a HashMap<i32, Vec<DecayStateEntry>>,
        bool,
        &'static str,
        &'static str,
    );
    let mut tiers: Vec<DecayTier<'_>> = Vec::new();
    tiers.push((&tables.primary, false, "elis", "lis"));
    if let Some(fallback) = &tables.fallback {
        tiers.push((fallback, false, "fallback_elis", "fallback_lis"));
    }
    tiers.push((&tables.primary, true, "elis_loose", ""));
    if let Some(fallback) = &tables.fallback {
        tiers.push((fallback, true, "fallback_elis_loose", ""));
    }
    for (table, loose, elis_tag, lis_tag) in &tiers {
        let Some(states) = table.get(&za) else {
            continue;
        };
        if let Some(elis) = elis {
            let (tolerance, unique) = if *loose {
                (decay_elis_loose_tolerance(elis), true)
            } else {
                (decay_elis_tolerance(elis), false)
            };
            if let Some(liso) = decay_match_elis(states, elis, tolerance, unique) {
                return Some((liso, elis_tag));
            }
        }
        if !loose {
            if let Some(lis) = lis {
                let mut matching = states
                    .iter()
                    .filter(|state| state.liso > 0 && state.lis == lis);
                // Each decay material numbers its own level scheme, so the
                // merged per-ZA table can carry the same LIS on two different
                // isomers (68 ZAs in ENDF-B-VIII.0). A shared label cannot
                // resolve identity; guessing would alias the wrong isomer's
                // decay data, so only a unique match resolves.
                if let (Some(state), None) = (matching.next(), matching.next()) {
                    return Some((state.liso, lis_tag));
                }
            }
        }
    }
    None
}

/// Map a `decay_resolve` tier tag onto the emitted product decision string.
/// The tag is preserved in the ledger so an audit can tell an exact-energy
/// primary match apart from a fallback-library or loose-energy resolution.
pub(super) fn decay_product_decision(via: &str) -> &'static str {
    match via {
        "elis" => "decay_elis_match",
        "lis" => "decay_lis_label_match",
        "fallback_elis" => "decay_fallback_elis_match",
        "fallback_lis" => "decay_fallback_lis_match",
        "elis_loose" => "decay_elis_loose_match",
        _ => "decay_fallback_elis_loose_match",
    }
}

pub(super) fn map_product_states(
    target: &mut BuiltTarget,
    catalog: &StateCatalog,
    decay_states: Option<&DecayStateTables>,
) -> Result<(), String> {
    // Isomer target files carry the evaluation's own LISO label, which need
    // not equal the decay sublibrary's numbering (TENDL-2017's Ta-182M file
    // declares LISO=1 for the state ENDF/B-VIII decay numbers LISO=2).
    // Renumber the emitted target identity through the (LIS, ELIS)
    // translation so secondary reactions on the isomer resolve to the
    // physical level. A file whose state the decay sublibrary does not know
    // keeps its file LISO only when that ordinal is decay-free — emitting a
    // decay-occupied ordinal would alias the file's reactions onto a
    // different physical isomer (Tb-156N), so those targets get a
    // synthesized ordinal the chain cannot resolve.
    if let (Some(tables), true) = (decay_states, target.index.liso > 0) {
        let lis = (target.index.lis > 0).then_some(target.index.lis);
        let elis = (target.index.elis_eV > 0.0).then_some(target.index.elis_eV);
        if let Some((resolved, via)) = decay_resolve(tables, target.index.za, lis, elis) {
            if resolved != target.index.liso {
                target.index.ledger.push(format!(
                    "target state renumbered: file LISO {} -> decay LISO {} via {} (LIS={} ELIS={:.3e} eV)",
                    target.index.liso, resolved, via, target.index.lis, target.index.elis_eV
                ));
                target.index.liso = resolved;
            }
        } else {
            let occupied = std::iter::once(&tables.primary)
                .chain(tables.fallback.iter())
                .filter_map(|table| table.get(&target.index.za))
                .any(|states| states.iter().any(|state| state.liso == target.index.liso));
            if occupied {
                target.index.ledger.push(format!(
                    "target state absent from decay sublibrary and file LISO {} aliases a decay-occupied ordinal; emitted as synthesized LISO {}",
                    target.index.liso,
                    SYNTHETIC_LISO_BASE + target.index.liso
                ));
                target.index.liso += SYNTHETIC_LISO_BASE;
            }
        }
    }
    // Distinct positive LFS labels declared for each (MT, product). ENDF
    // level indices are energy-ordered, so when no catalog state exists the
    // rank of a product's label inside its declared set is the isomer
    // ordinal — the same compression that resolves TENDL's level-index LFS
    // numbering (DATA_TRAPS #1) onto decay-sublibrary LISO values.
    let mut declared_lfs: BTreeMap<(i32, i32), BTreeSet<i32>> = BTreeMap::new();
    for row in &target.rows {
        if let Some(raw) = row.raw_state {
            if raw.raw_lfs > 0 && raw.raw_lfs != 98 {
                declared_lfs
                    .entry((row.mt, row.zap))
                    .or_default()
                    .insert(raw.raw_lfs);
            }
        }
    }
    let lfs_rank = |mt: i32, zap: i32, lfs: i32| -> i32 {
        declared_lfs
            .get(&(mt, zap))
            .and_then(|set| set.iter().position(|&value| value == lfs))
            .map_or(lfs, |rank| rank as i32 + 1)
    };
    let mut mappings = Vec::new();
    for row in &mut target.rows {
        let Some(raw) = row.raw_state else {
            continue;
        };
        let original_zap = row.zap;
        let original_lmf = row.lmf;
        let q_excitation = raw.qm_minus_qi_eV()?;
        let excitation = raw.excitation_eV()?;
        let (canonical, catalog_state, decision) = if raw.raw_lfs == 0 {
            // LFS=0 declares the ground state. A physically impossible
            // excitation alongside it (> ~20 MeV, far above every known
            // isomer) is a sentinel value, not a state — the declaration
            // wins. A plausible excitation is a genuine contradiction and
            // still fails closed.
            const ABSURD_EXCITATION_EV: f64 = 2.0e7;
            match excitation {
                Some(value) if value.abs() > ABSURD_EXCITATION_EV => {
                    let ground = catalog
                        .get(&original_zap)
                        .and_then(|states| states.iter().find(|state| state.liso == 0));
                    (Some(0), ground, "ground_lfs0_discard_sentinel_excitation")
                }
                Some(value) if value.abs() > excitation_tolerance(0.0, value) => {
                    return Err(format!(
                        "MT{} product ZAP={} declares ground LFS=0 at excitation {:.17e} eV",
                        row.mt, original_zap, value
                    ));
                }
                _ => {
                    let ground = catalog
                        .get(&original_zap)
                        .and_then(|states| states.iter().find(|state| state.liso == 0));
                    (Some(0), ground, "ground_lfs0")
                }
            }
        } else if raw.raw_lfs == 98 {
            (None, None, "unspecified_lfs98_to_leakage")
        } else if let Some(excitation_eV) = excitation {
            let matches: Vec<&CatalogState> = catalog
                .get(&original_zap)
                .into_iter()
                .flatten()
                .filter(|state| {
                    state.liso > 0
                        && (state.representative.elis_eV - excitation_eV).abs()
                            <= excitation_tolerance(state.representative.elis_eV, excitation_eV)
                })
                .collect();
            match matches.as_slice() {
                [] => {
                    // TENDL-era MF=8 excitation fields carry ~10-100 eV
                    // rounding and sentinel-grade values. When the declared
                    // energy matches nothing, the evaluator's isomer label is
                    // the surviving state identity — the same semantics
                    // FISPACT applies to its collapsed library. A unique
                    // catalog state with physical LIS equal to the raw LFS is
                    // retained; anything else still leaks.
                    let label: Vec<&CatalogState> = catalog
                        .get(&original_zap)
                        .into_iter()
                        .flatten()
                        .filter(|state| state.liso > 0 && state.representative.lis == raw.raw_lfs)
                        .collect();
                    match label.as_slice() {
                        [state] => (Some(state.liso), Some(*state), "catalog_lis_label_match"),
                        // No cross-section catalog state exists, but the
                        // product's identity is still declared. With the
                        // decay sublibrary present the product resolves
                        // against it directly — isomer states need decay
                        // data, not a target file; a declared level with no
                        // decay isomer decays promptly and its ground-state
                        // daughter keeps the strength. Without it the LFS
                        // label's rank inside the declared set stands in
                        // for the isomer ordinal (LFS is a level index;
                        // LISO is the isomer rank — DATA_TRAPS #1).
                        _ => {
                            if let Some(tables) = decay_states {
                                match decay_resolve(
                                    tables,
                                    original_zap,
                                    (raw.raw_lfs > 0).then_some(raw.raw_lfs),
                                    excitation,
                                ) {
                                    Some((liso, via)) => {
                                        (Some(liso), None, decay_product_decision(via))
                                    }
                                    None => (Some(0), None, "decay_no_isomer_match_to_ground"),
                                }
                            } else {
                                (
                                    Some(lfs_rank(row.mt, original_zap, raw.raw_lfs)),
                                    None,
                                    "no_catalog_rank_mapped_lfs",
                                )
                            }
                        }
                    }
                }
                [state] => (Some(state.liso), Some(*state), "catalog_excitation_match"),
                _ => {
                    return Err(format!(
                        "MT{} product ZAP={}/raw LFS={} at {:.17e} eV matches multiple catalog states {:?}",
                        row.mt,
                        original_zap,
                        raw.raw_lfs,
                        excitation_eV,
                        matches
                            .iter()
                            .map(|state| {
                                (
                                    state.liso,
                                    state.representative.lis,
                                    state.representative.elis_eV,
                                )
                            })
                            .collect::<Vec<_>>()
                    ));
                }
            }
        } else {
            // No excitation is declared at all; the isomer label is the only
            // state identity available.
            let label: Vec<&CatalogState> = catalog
                .get(&original_zap)
                .into_iter()
                .flatten()
                .filter(|state| state.liso > 0 && state.representative.lis == raw.raw_lfs)
                .collect();
            match label.as_slice() {
                [state] => (
                    Some(state.liso),
                    Some(*state),
                    "catalog_lis_label_match_no_excitation",
                ),
                _ => {
                    if let Some(tables) = decay_states {
                        match decay_resolve(
                            tables,
                            original_zap,
                            (raw.raw_lfs > 0).then_some(raw.raw_lfs),
                            excitation,
                        ) {
                            Some((liso, via)) => (Some(liso), None, decay_product_decision(via)),
                            None => (Some(0), None, "decay_no_isomer_match_to_ground"),
                        }
                    } else {
                        (
                            Some(lfs_rank(row.mt, original_zap, raw.raw_lfs)),
                            None,
                            "no_catalog_rank_mapped_lfs",
                        )
                    }
                }
            }
        };

        // When the decay sublibrary is supplied the emitted LFS is its LISO
        // — the numbering the chain index resolves. Catalog-matched states
        // translate through their own LIS/ELIS labels (a file LISO such as
        // TENDL-2017 Ta-182M's is file-order bookkeeping, not the physical
        // isomer ordinal). A catalog state absent from the decay library
        // keeps its cross-section LISO only when that ordinal is decay-free;
        // emitting a decay-occupied ordinal would alias the product onto a
        // different physical isomer, so those products get a synthesized
        // ordinal the chain cannot resolve.
        let mut decay_liso = None;
        let canonical = match (decay_states, canonical, catalog_state) {
            (Some(tables), Some(liso), Some(state)) if liso > 0 => {
                let resolved = decay_resolve(
                    tables,
                    original_zap,
                    (state.representative.lis > 0).then_some(state.representative.lis),
                    (state.representative.elis_eV > 0.0).then_some(state.representative.elis_eV),
                );
                decay_liso = resolved.map(|(liso, _)| liso);
                if let Some((renumbered, via)) = resolved {
                    if renumbered != liso {
                        target.index.ledger.push(format!(
                            "MT{}->{}: decay sublibrary renumbers emitted isomer LISO {} -> {} via {} (catalog LIS={} ELIS={:.3e} eV)",
                            row.mt,
                            original_zap,
                            liso,
                            renumbered,
                            via,
                            state.representative.lis,
                            state.representative.elis_eV
                        ));
                    }
                    Some(renumbered)
                } else {
                    let occupied = std::iter::once(&tables.primary)
                        .chain(tables.fallback.iter())
                        .filter_map(|table| table.get(&original_zap))
                        .any(|states| states.iter().any(|state| state.liso == liso));
                    if occupied {
                        target.index.ledger.push(format!(
                            "MT{}->{}: catalog isomer LISO {} absent from decay sublibrary and aliases a decay-occupied ordinal; emitted as synthesized LISO {}",
                            row.mt,
                            original_zap,
                            liso,
                            SYNTHETIC_LISO_BASE + liso
                        ));
                        Some(SYNTHETIC_LISO_BASE + liso)
                    } else {
                        Some(liso)
                    }
                }
            }
            _ => canonical,
        };

        if matches!(
            decision,
            "catalog_lis_label_match" | "catalog_lis_label_match_no_excitation"
        ) {
            target.index.ledger.push(format!(
                "MT{}->{}: raw LFS {} excitation {}; retained catalog LIS={} isomer by label",
                row.mt,
                original_zap,
                raw.raw_lfs,
                excitation.map_or_else(
                    || "missing".into(),
                    |value| format!("{value:.3e} eV unmatched")
                ),
                raw.raw_lfs
            ));
        }
        if decision == "ground_lfs0_discard_sentinel_excitation" {
            target.index.ledger.push(format!(
                "MT{}->{}: LFS=0 declares ground but excitation {:.3e} eV is a sentinel value; excitation discarded, ground retained",
                row.mt,
                original_zap,
                excitation.unwrap_or_default()
            ));
        }
        if decision == "no_catalog_rank_mapped_lfs" {
            target.index.ledger.push(format!(
                "MT{}->{}: no catalog isomer for raw LFS {}; label rank-compressed to isomer ordinal {} for decay-library resolution",
                row.mt,
                original_zap,
                raw.raw_lfs,
                canonical.unwrap_or(raw.raw_lfs)
            ));
        }
        if decision.starts_with("decay_") && decision.ends_with("_match") {
            decay_liso = canonical;
            target.index.ledger.push(format!(
                "MT{}->{}: no catalog isomer for raw LFS {}; decay sublibrary resolves it to LISO {} via {}",
                row.mt,
                original_zap,
                raw.raw_lfs,
                canonical.unwrap_or(raw.raw_lfs),
                decision
            ));
        }
        if decision == "decay_no_isomer_match_to_ground" {
            target.index.ledger.push(format!(
                "MT{}->{}: raw LFS {} excitation {} matches no decay-sublibrary isomer; level decays promptly or is absent — routed to ground state",
                row.mt,
                original_zap,
                raw.raw_lfs,
                excitation.map_or_else(|| "missing".into(), |value| format!("{value:.3e} eV"))
            ));
        }
        if let Some(canonical_liso) = canonical {
            row.lfs = canonical_liso;
            if raw.raw_lfs != canonical_liso
                && decision != "no_catalog_rank_mapped_lfs"
                && !decision.starts_with("decay_")
                && decay_liso.is_none()
            {
                target.index.ledger.push(format!(
                    "MT{}->{}: physical excitation mapped raw LFS {} to LISO {}",
                    row.mt, original_zap, raw.raw_lfs, canonical_liso
                ));
            }
        } else {
            row.zap = 0;
            row.lfs = 0;
            row.lmf = -3;
            target.index.ledger.push(format!(
                "MT{}->{}: raw LFS {} is not an auditable decay isomer ({decision}); production retained as explicit leakage",
                row.mt, original_zap, raw.raw_lfs
            ));
        }
        mappings.push(StateMapping {
            mt: row.mt,
            zap: original_zap,
            lmf: original_lmf,
            raw_lfs: raw.raw_lfs,
            elfs_eV: raw.elfs_eV,
            qm_eV: raw.qm_eV,
            qi_eV: raw.qi_eV,
            qm_minus_qi_eV: q_excitation,
            mapping_excitation_eV: excitation,
            canonical_liso: canonical,
            decay_liso,
            catalog_lis: catalog_state.map(|state| state.representative.lis),
            catalog_elis_eV: catalog_state.map(|state| state.representative.elis_eV),
            catalog_file: catalog_state.map(|state| state.representative.file.clone()),
            catalog_source_sha256: catalog_state
                .map(|state| state.representative.source_sha256.clone()),
            catalog_evaluations: catalog_state.map(|state| state.evaluations.len()),
            tolerance_eV: excitation.map(|value| {
                excitation_tolerance(
                    value,
                    catalog_state.map_or(value, |state| state.representative.elis_eV),
                )
            }),
            excitation_delta_eV: excitation
                .zip(catalog_state.map(|state| state.representative.elis_eV))
                .map(|(value, catalog_value)| value - catalog_value),
            decision: decision.into(),
        });
    }

    // P99: without decay data, step 3 (rank inside the declared (MT, ZAP)
    // LFS set) knows nothing about catalog- or decay-anchored labels on
    // other MTs. A rank ordinal can collide with an anchored LISO that
    // names a different physical state, merging two isomers under one
    // canonical label. Only `no_catalog_rank_mapped_lfs` rows are eligible
    // to move; everything else (catalog/decay/ground rows) keeps its label
    // and bytes. Builds with `--decay` have no rank-mapped rows, so this is
    // a no-op for them.
    let raw_row_indices: Vec<usize> = target
        .rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row.raw_state.is_some())
        .map(|(idx, _)| idx)
        .collect();
    if raw_row_indices.len() != mappings.len() {
        return Err(format!(
            "state mapping produced {} records for {} raw-state rows; isomer collision check cannot align them",
            mappings.len(),
            raw_row_indices.len()
        ));
    }

    let mut collision_groups: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
    for (map_idx, mapping) in mappings.iter().enumerate() {
        if mapping.zap > 0 {
            if let Some(liso) = mapping.canonical_liso {
                if liso > 0 {
                    collision_groups
                        .entry((mapping.zap, liso))
                        .or_default()
                        .push(map_idx);
                }
            }
        }
    }

    let excitations_agree = |a: f64, b: f64| (a - b).abs() <= excitation_tolerance(a, b);

    let mut leaked_map_indices: Vec<usize> = Vec::new();
    for members in collision_groups.into_values() {
        let anchored: Vec<usize> = members
            .iter()
            .copied()
            .filter(|&i| mappings[i].decision != "no_catalog_rank_mapped_lfs")
            .collect();
        let rank_rows: Vec<usize> = members
            .iter()
            .copied()
            .filter(|&i| mappings[i].decision == "no_catalog_rank_mapped_lfs")
            .collect();
        if rank_rows.is_empty() {
            continue;
        }
        if !anchored.is_empty() {
            // A group with at least one anchored row: a rank-mapped row
            // whose excitation agrees with no anchored row's excitation
            // (including one with no excitation at all) becomes leakage.
            for &i in &rank_rows {
                let agrees = mappings[i].mapping_excitation_eV.is_some_and(|e| {
                    anchored.iter().any(|&a| {
                        mappings[a]
                            .mapping_excitation_eV
                            .is_some_and(|anchor_e| excitations_agree(e, anchor_e))
                    })
                });
                if !agrees {
                    leaked_map_indices.push(i);
                }
            }
        } else if rank_rows.len() >= 2 {
            // A group of only rank-mapped rows: kept only if every pair
            // agrees (a row with no excitation can agree with nothing);
            // otherwise the whole group leaks.
            let mut all_agree = true;
            'pairs: for (pos, &i) in rank_rows.iter().enumerate() {
                for &j in &rank_rows[pos + 1..] {
                    let agree = match (
                        mappings[i].mapping_excitation_eV,
                        mappings[j].mapping_excitation_eV,
                    ) {
                        (Some(a), Some(b)) => excitations_agree(a, b),
                        _ => false,
                    };
                    if !agree {
                        all_agree = false;
                        break 'pairs;
                    }
                }
            }
            if !all_agree {
                leaked_map_indices.extend(rank_rows.iter().copied());
            }
        }
        // A lone rank-mapped row with no anchor and no sibling in its group
        // has nothing to collide with; it is kept.
    }
    leaked_map_indices.sort_unstable();

    for map_idx in leaked_map_indices {
        let row_idx = raw_row_indices[map_idx];
        let (mt, zap, raw_lfs, excitation, conflicting_liso) = {
            let mapping = &mappings[map_idx];
            (
                mapping.mt,
                mapping.zap,
                mapping.raw_lfs,
                mapping.mapping_excitation_eV,
                mapping.canonical_liso.unwrap_or_default(),
            )
        };
        target.rows[row_idx].zap = 0;
        target.rows[row_idx].lfs = 0;
        target.rows[row_idx].lmf = -3;
        target.index.ledger.push(format!(
            "MT{mt}->{zap}: raw LFS {raw_lfs} excitation {} collides with canonical LISO {conflicting_liso} rank-mapped without decay data; production retained as explicit leakage (use --decay to resolve the isomer)",
            excitation.map_or_else(|| "missing".into(), |value| format!("{value:.3e} eV")),
        ));
        let mapping = &mut mappings[map_idx];
        mapping.canonical_liso = None;
        mapping.decision = "no_catalog_rank_collision_to_leakage".into();
    }

    target.index.state_mappings = mappings;
    Ok(())
}
