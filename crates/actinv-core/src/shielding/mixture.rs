//! Mixture self-shielding: narrow-resonance weighting with the real mixture total, and its report.

use super::pointwise::{
    interpolate_ascending, interpolate_clamped, resolved_ranges, segment_nodes, PointwiseTable,
    PointwiseWire, PointwiseXs, POINTWISE_TEMPERATURE_TOLERANCE_K,
};
use super::table::analytic_sigma_p_b;
use super::{name_of, GroupScales, PreparedNuclide, ShieldPlan, CHANNELS};
use crate::run::RunError;
use actinv_data::activation::{parse_evaluations, Evaluation, Projectile};
use actinv_data::groups::GroupStructure;
use actinv_data::normalize::{normalize_tape, NormalizeProfile};
use actinv_data::processing::ZeroKClipRecord;
use actinv_data::resonance::{validate_rmatrix_limited, RangeData};
use serde::Serialize;
use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

// ---- Mixture self-shielding: narrow-resonance weighting with the real mixture total -------------------
//
// The group flux is taken as phi(E) = 1/Sigma_t(E) per unit lethargy, Sigma_t being the macroscopic total of the
// declared mixture built from the pointwise cross sections of every supplied evaluation (the analytic
// potential-scattering estimate for a composition nuclide without one). In each group that overlaps a nuclide's
// resolved range, its factor in a channel is the flux-weighted mean of its cross section over the whole group
// divided by the infinite-dilution (plain lethargy) mean; other groups keep scale 1.

/// Count and smallest applied scale of one channel of one nuclide, for the ledger.
#[derive(Debug, Clone, Serialize)]
pub struct MixtureChannelSummary {
    pub groups: usize,
    pub min_scale: f64,
}

/// Negative 0 K values of one reaction that mixture mode set to zero, as NJOY RECONR does (a negative MF=3
/// background under a resonance-interference minimum, e.g. Fe-54 elastic in ENDF/B-VIII.1).
#[derive(Debug, Clone, Serialize)]
pub struct MixtureClip {
    pub mt: i32,
    pub points: usize,
    pub min_barn: f64,
    pub min_energy_ev: f64,
    pub low_ev: f64,
    pub high_ev: f64,
}

impl From<ZeroKClipRecord> for MixtureClip {
    fn from(record: ZeroKClipRecord) -> Self {
        Self {
            mt: record.mt,
            points: record.points,
            min_barn: record.min_barn,
            min_energy_ev: record.min_energy_ev,
            low_ev: record.low_ev,
            high_ev: record.high_ev,
        }
    }
}

/// What mixture mode applied, for the ledger and certificate.
#[derive(Debug, Clone, Serialize)]
pub struct MixtureReport {
    pub mode: String,
    pub profile: String,
    pub temperature_K: f64,
    /// Composition nuclides reconstructed from an evaluation file.
    pub covered: Vec<String>,
    /// Composition nuclides without a file, whose potential-scattering estimate enters the mixture total.
    pub background_estimated: Vec<String>,
    /// Nuclides with an evaluation file that are not in the material.
    pub evaluations_unused: Vec<String>,
    /// nuclide -> channel -> summary of the applied scales.
    pub scales: BTreeMap<String, BTreeMap<String, MixtureChannelSummary>>,
    /// nuclide -> reactions whose negative 0 K values were set to zero (empty when none were).
    pub zero_k_clips: BTreeMap<String, Vec<MixtureClip>>,
    /// Pointwise-file mode only: covered nuclide -> the temperature its table was prepared at.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub pointwise_temperatures_K: BTreeMap<String, f64>,
}

/// Lethargy integrals of one nuclide over one group.
#[derive(Default)]
struct MixtureGroupSums {
    lethargy: f64,
    flux: f64,
    sigma: [f64; 4],
    sigma_flux: [f64; 4],
}

/// Per-nuclide, per-channel, per-group scales of every nuclide in `nuclides` with a positive entry in `atoms`.
/// `background_b` is the summed `N_j * sigma_p,j` of the composition nuclides without pointwise data. For each
/// group that overlaps one of the nuclide's resolved ranges the scale is
/// `f_g = [int sigma phi du / int phi du] / [int sigma du / int du]` over the whole group, `phi = 1/Sigma_t`,
/// `u = ln E`, on the union of the nuclides' grids (trapezoid in `u`); a resonance near a range edge is weighted
/// by its own cross section, not by the share of the group's lethargy inside the range. Groups with no resolved
/// overlap, and channels whose infinite-dilution integral is zero, are absent (scale 1).
#[allow(clippy::needless_range_loop)] // the channel and node indices address several parallel arrays
pub(super) fn mixture_scales<X: Borrow<PointwiseXs>>(
    nuclides: &BTreeMap<(i32, i32), X>,
    atoms: &BTreeMap<(i32, i32), f64>,
    background_b: f64,
    boundaries_ev: &[f64],
) -> Result<BTreeMap<(i32, i32), [GroupScales; 4]>, String> {
    let members: Vec<(&(i32, i32), &PointwiseXs, f64)> = nuclides
        .iter()
        .filter_map(|(key, xs)| {
            let n = atoms.get(key).copied().unwrap_or(0.0);
            (n > 0.0).then_some((key, xs.borrow(), n))
        })
        .collect();
    let mut union: Vec<f64> = members
        .iter()
        .flat_map(|(_, xs, _)| xs.energy.iter().copied())
        .collect();
    union.sort_by(f64::total_cmp);
    union.dedup();
    let mixture_total = |e: f64| -> Result<f64, String> {
        let total = background_b
            + members
                .iter()
                .map(|(_, xs, n)| n * interpolate_clamped(&xs.energy, &xs.sigma[0], e))
                .sum::<f64>();
        if total.is_finite() && total > 0.0 {
            Ok(total)
        } else {
            Err(format!(
                "self_shielding.mixture: the mixture total cross section is not positive at {e} eV"
            ))
        }
    };
    let snap = |value: f64| {
        if (value - 1.0).abs() < 1e-12 {
            1.0
        } else {
            value
        }
    };
    // 1/Sigma_t at each union point, computed when a group first needs it and shared by every member.
    let mut union_flux = vec![f64::NAN; union.len()];
    let mut result = BTreeMap::new();
    for &(key, xs, _) in &members {
        // Every group that overlaps a resolved range, each once even when two ranges share it.
        let mut groups = BTreeSet::new();
        for &(range_low, range_high) in &xs.ranges {
            let first = boundaries_ev
                .partition_point(|&b| b <= range_low)
                .saturating_sub(1);
            for group in first..boundaries_ev.len() - 1 {
                if boundaries_ev[group] >= range_high {
                    break;
                }
                if boundaries_ev[group + 1] > range_low {
                    groups.insert(group);
                }
            }
        }
        let mut scales: [GroupScales; 4] = Default::default();
        for group in groups {
            let (low, high) = (boundaries_ev[group], boundaries_ev[group + 1]);
            let (start, nodes) = segment_nodes(&union, low, high);
            let mut flux = Vec::with_capacity(nodes.len());
            flux.push(1.0 / mixture_total(low)?);
            for i in start..start + nodes.len() - 2 {
                if union_flux[i].is_nan() {
                    union_flux[i] = 1.0 / mixture_total(union[i])?;
                }
                flux.push(union_flux[i]);
            }
            flux.push(1.0 / mixture_total(high)?);
            let sigma = interpolate_ascending(xs, &nodes);
            let mut sums = MixtureGroupSums::default();
            for k in 0..nodes.len() - 1 {
                let du = (nodes[k + 1] / nodes[k]).ln();
                sums.lethargy += du;
                sums.flux += 0.5 * (flux[k] + flux[k + 1]) * du;
                for c in 0..4 {
                    let (s0, s1) = (sigma[k][c], sigma[k + 1][c]);
                    sums.sigma[c] += 0.5 * (s0 + s1) * du;
                    sums.sigma_flux[c] += 0.5 * (s0 * flux[k] + s1 * flux[k + 1]) * du;
                }
            }
            if sums.flux <= 0.0 || sums.lethargy <= 0.0 {
                continue;
            }
            for c in 0..4 {
                if sums.sigma[c] <= 0.0 {
                    continue;
                }
                let weighted = sums.sigma_flux[c] / sums.flux;
                let infinite_dilution = sums.sigma[c] / sums.lethargy;
                scales[c].insert(group, snap(weighted / infinite_dilution));
            }
        }
        result.insert(*key, scales);
    }
    Ok(result)
}

/// Parsed mixture-mode inputs: the declared raw evaluations, keyed by nuclide. The pointwise reconstruction
/// needs the run's temperature and group structure, so it happens when the plan is built.
#[derive(Debug)]
pub struct PreparedMixture {
    profile: NormalizeProfile,
    require_complete: bool,
    pub(super) evaluations: BTreeMap<(i32, i32), Evaluation>,
    /// Pointwise-file mode: each nuclide's table and the temperature it was prepared at (exclusive with
    /// `evaluations`).
    pointwise_tables: BTreeMap<(i32, i32), PointwiseTable>,
    /// Run-local memos. A nuclide's pointwise table depends only on its evaluation, the group boundaries and the
    /// temperature, and a plan only on the composition, boundaries, temperature and completeness flag; a mesh or
    /// study solves many regions of few materials, and the reconstruction is most of a mixture run's time.
    pub(super) pointwise: Mutex<BTreeMap<PointwiseKey, Arc<PointwiseXs>>>,
    pub(super) plans: Mutex<BTreeMap<PlanKey, ShieldPlan>>,
}

/// (nuclide, boundary bits, temperature bits).
type PointwiseKey = ((i32, i32), Vec<u64>, u64);
/// (composition as (nuclide, atom-density bits), boundary bits, temperature bits, require_complete).
type PlanKey = (Vec<((i32, i32), u64)>, Vec<u64>, u64, bool);
/// Distinct compositions memoized per run; further compositions are planned without the memo.
const PLAN_MEMO_CAP: usize = 4096;

/// The memoized value of `key`, else `compute()`, stored while the memo holds fewer than `cap` entries. The lock is
/// never held while computing: a rayon thread waiting inside the reconstruction may be handed another region's
/// solve, which must not block on a value that thread is itself computing. Concurrent first callers may each
/// compute; the computation is deterministic, so whichever value is kept is the same.
fn memoized<K: Ord, T: Clone, E>(
    memo: &Mutex<BTreeMap<K, T>>,
    key: K,
    cap: usize,
    compute: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let lock = || memo.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(value) = lock().get(&key) {
        return Ok(value.clone());
    }
    let value = compute()?;
    let mut map = lock();
    if map.len() < cap {
        map.entry(key).or_insert_with(|| value.clone());
    }
    Ok(value)
}

/// One checked evaluation of a tape: its (ZA, LISO) key, nuclide name, error context and the evaluation.
type CheckedEvaluation = ((i32, i32), String, String, Evaluation);

/// The evaluations of one tape, normalized with `profile` and checked as mixture mode needs: a raw 0 K
/// single-nuclide neutron evaluation with MF=2/MT=151 resonance parameters (resolved ranges are the caller's
/// concern). `scope` names the input in errors, followed by `label`.
fn read_tape(
    scope: &str,
    label: &str,
    text: &str,
    profile: NormalizeProfile,
) -> Result<Vec<CheckedEvaluation>, String> {
    // The same tape normalization as `build-library --profile`; `none` returns the text unchanged.
    let normalized = normalize_tape(text, profile);
    let parsed =
        parse_evaluations(&normalized.text, Some(Projectile::Neutron)).map_err(|error| {
            let hint = if profile == NormalizeProfile::None {
                "; ENDF/B-VIII.1 evaluations may need \"profile\": \"endfb8\""
            } else {
                ""
            };
            format!("{scope} {label}: {error}{hint}")
        })?;
    let mut checked = Vec::with_capacity(parsed.len());
    for evaluation in parsed {
        let key = (evaluation.metadata.za, evaluation.metadata.liso);
        let name = name_of(key.0, key.1);
        let context = format!("{scope} {label}: {name}");
        let Some(resonance) = &evaluation.resonance else {
            return Err(format!(
                "{context} has no MF=2/MT=151 resonance parameters; mixture self-shielding needs resolved resonance data"
            ));
        };
        if evaluation.metadata.evaluation_temperature_k != 0.0 {
            return Err(format!(
                "{context} is evaluated at {} K; mixture self-shielding reconstructs raw 0 K evaluations",
                evaluation.metadata.evaluation_temperature_k
            ));
        }
        if evaluation.mf2_sections != BTreeSet::from([151]) {
            return Err(format!(
                "{context} has unsupported MF=2 sections {:?}; expected only MT=151",
                evaluation.mf2_sections
            ));
        }
        if resonance.isotopes.len() != 1 || resonance.isotopes[0].zai != key.0 {
            return Err(format!(
                "{context} is not a single-nuclide evaluation (MF=2 lists {} isotope(s)); supply one file per nuclide",
                resonance.isotopes.len()
            ));
        }
        for range in &resonance.isotopes[0].ranges {
            if matches!(range.data, RangeData::RMatrixLimited(_)) {
                validate_rmatrix_limited(range)
                    .map_err(|error| format!("{context}: RML validation: {error}"))?;
            }
        }
        checked.push((key, name, context, evaluation));
    }
    Ok(checked)
}

/// How `actinv build-pointwise` writes a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointwiseFormat {
    /// A deflated `.npz` of the arrays and a `meta.json`, about a third of the JSON's size.
    Npz,
    /// Compact JSON with a trailing newline.
    Json,
}

impl PointwiseFormat {
    /// The file extension, without the dot.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Npz => "npz",
            Self::Json => "json",
        }
    }
}

/// One `actinv-pointwise-1` table written by [`build_pointwise_tables`].
pub struct PointwiseTableFile {
    pub nuclide: String,
    /// Energy points of the table.
    pub points: usize,
    /// The table file's bytes, in the requested format.
    pub bytes: Vec<u8>,
}

/// How `build_pointwise_tables` builds and writes its tables.
#[derive(Clone, Copy)]
#[allow(non_snake_case)]
pub struct PointwiseBuild<'a> {
    /// The `build-library --profile` tape normalization.
    pub profile: NormalizeProfile,
    /// The library's group boundaries (eV), the groups the run would use.
    pub boundaries_ev: &'a [f64],
    /// The reconstruction temperature.
    pub temperature_K: f64,
    /// The provenance each table records.
    pub source: &'a serde_json::Value,
    /// The form of each table's bytes.
    pub format: PointwiseFormat,
}

/// The `actinv-pointwise-1` table of every evaluation on one tape, at `temperature_K` on the group structure
/// `boundaries_ev`: exactly what `self_shielding.mixture.evaluation_files` reconstructs at run time, so a run
/// from the tables shields as the run from the tape does. A nuclide with only unresolved ranges gets a table
/// with no resolved ranges. `scope` + `label` name the tape in errors; `settings` say how to build and write
/// the tables.
pub fn build_pointwise_tables(
    scope: &str,
    label: &str,
    text: &str,
    settings: &PointwiseBuild<'_>,
) -> Result<Vec<PointwiseTableFile>, String> {
    let PointwiseBuild {
        profile,
        boundaries_ev,
        temperature_K,
        source,
        format,
    } = *settings;
    if boundaries_ev.len() < 2
        || boundaries_ev
            .iter()
            .any(|boundary| !boundary.is_finite() || *boundary <= 0.0)
        || boundaries_ev.windows(2).any(|w| w[1] <= w[0])
    {
        return Err(
            "the library's group boundaries must be positive and strictly ascending".into(),
        );
    }
    if !temperature_K.is_finite() || temperature_K <= 0.0 {
        return Err("the temperature must be positive".into());
    }
    let groups = GroupStructure {
        name: "self-shielding run groups".into(),
        boundaries_ev: boundaries_ev.to_vec(),
    };
    let mut tables = Vec::new();
    for (_, name, context, evaluation) in read_tape(scope, label, text, profile)? {
        let resonance = evaluation
            .resonance
            .as_ref()
            .expect("a checked evaluation carries resonance parameters");
        let xs = PointwiseXs::from_evaluation(&evaluation, resonance, &groups, temperature_K)
            .map_err(|error| format!("{context}: {error}"))?;
        let wire = xs.to_wire(name.clone(), temperature_K, Some(source.clone()));
        let bytes = match format {
            PointwiseFormat::Npz => wire.to_npz_bytes(),
            PointwiseFormat::Json => serde_json::to_string(&wire)
                .map(|mut json| {
                    json.push('\n');
                    json.into_bytes()
                })
                .map_err(|error| error.to_string()),
        }
        .map_err(|error| format!("{context}: {error}"))?;
        tables.push(PointwiseTableFile {
            nuclide: name,
            points: xs.energy.len(),
            bytes,
        });
    }
    Ok(tables)
}

impl PreparedMixture {
    /// `files` holds (label, ENDF-6 text) per declared evaluation file; the caller has already verified each
    /// file's hash. Every evaluation must be a raw 0 K single-nuclide neutron evaluation (the input of
    /// `build-library`) with resolved resonance parameters.
    pub fn from_evaluations(
        mixture: &crate::spec::SelfShieldingMixture,
        files: &[(String, String)],
    ) -> Result<Self, String> {
        let profile = mixture.normalize_profile()?;
        let mut evaluations = BTreeMap::new();
        for (label, text) in files {
            let scope = "self_shielding.mixture evaluation file";
            for (key, name, context, evaluation) in read_tape(scope, label, text, profile)? {
                let resonance = evaluation
                    .resonance
                    .as_ref()
                    .expect("a checked evaluation carries resonance parameters");
                if resolved_ranges(resonance).is_empty() {
                    return Err(format!("{context} has no usable resolved (LRU=1) range"));
                }
                if evaluations.insert(key, evaluation).is_some() {
                    return Err(format!(
                        "self_shielding.mixture evaluation files supply {name} more than once"
                    ));
                }
            }
        }
        Ok(Self {
            profile,
            require_complete: mixture.require_complete,
            evaluations,
            pointwise_tables: BTreeMap::new(),
            pointwise: Mutex::default(),
            plans: Mutex::default(),
        })
    }

    /// The mixture's data, from (label, text) per declared file: the evaluations, else the pointwise tables.
    pub fn from_files(
        mixture: &crate::spec::SelfShieldingMixture,
        files: &[(String, String)],
    ) -> Result<Self, String> {
        if mixture.pointwise_files.is_empty() {
            Self::from_evaluations(mixture, files)
        } else {
            Self::from_pointwise(mixture, files)
        }
    }

    /// The mixture's data from the bytes of each declared file (the caller has verified their hashes): the
    /// evaluations (UTF-8 ENDF-6 text), else the pointwise tables (each `.npz` or JSON, by content).
    pub fn from_file_bytes(
        mixture: &crate::spec::SelfShieldingMixture,
        files: Vec<(String, Vec<u8>)>,
    ) -> Result<Self, String> {
        if mixture.pointwise_files.is_empty() {
            let mut texts = Vec::with_capacity(files.len());
            for (label, bytes) in files {
                let text = String::from_utf8(bytes).map_err(|_| {
                    format!("self-shielding evaluation file: {label} is not UTF-8 text")
                })?;
                texts.push((label, text));
            }
            Self::from_evaluations(mixture, &texts)
        } else {
            Self::from_pointwise_wires(
                mixture,
                files
                    .into_iter()
                    .map(|(label, bytes)| (label, PointwiseWire::from_bytes(&bytes))),
            )
        }
    }

    /// `files` holds (label, `actinv-pointwise-1` JSON) per declared table; the caller has already verified
    /// each file's hash. A table is used as given, over its whole energy range: it is already at its
    /// temperature, and where its cross sections are smooth the narrow-resonance factor is 1.
    pub fn from_pointwise(
        mixture: &crate::spec::SelfShieldingMixture,
        files: &[(String, String)],
    ) -> Result<Self, String> {
        Self::from_pointwise_wires(
            mixture,
            files
                .iter()
                .map(|(label, text)| (label.clone(), PointwiseWire::from_json(text))),
        )
    }

    fn from_pointwise_wires(
        mixture: &crate::spec::SelfShieldingMixture,
        wires: impl Iterator<Item = (String, Result<PointwiseWire, String>)>,
    ) -> Result<Self, String> {
        let mut pointwise_tables = BTreeMap::new();
        for (label, wire) in wires {
            let context = format!("self_shielding.mixture pointwise file {label}");
            let (key, table) = wire
                .and_then(PointwiseWire::into_table)
                .map_err(|error| format!("{context}: {error}"))?;
            if pointwise_tables.insert(key, table).is_some() {
                return Err(format!(
                    "self_shielding.mixture pointwise files supply {} more than once",
                    name_of(key.0, key.1)
                ));
            }
        }
        Ok(Self {
            profile: mixture.normalize_profile()?,
            require_complete: mixture.require_complete,
            evaluations: BTreeMap::new(),
            pointwise_tables,
            pointwise: Mutex::default(),
            plans: Mutex::default(),
        })
    }

    /// Whether the mixture's data covers `key`.
    fn supplies(&self, key: &(i32, i32)) -> bool {
        self.evaluations.contains_key(key) || self.pointwise_tables.contains_key(key)
    }

    /// Build the per-run plan. `composition_atoms` is atoms per gram of the declared material (only ratios
    /// matter); `boundaries_ev` the activation library's ascending group boundaries; `temperature_K` the run
    /// temperature, which the pointwise cross sections are Doppler broadened to (it must be positive).
    /// Plans are memoized per run by their exact inputs, so a repeated composition returns the same plan.
    pub fn plan(
        &self,
        composition_atoms: &BTreeMap<(i32, i32), f64>,
        boundaries_ev: &[f64],
        temperature_K: f64,
        require_complete: bool,
    ) -> Result<ShieldPlan, String> {
        self.plan_classified(
            composition_atoms,
            boundaries_ev,
            temperature_K,
            require_complete,
        )
        .map_err(String::from)
    }

    /// [`Self::plan`] with the refusal's kind: missing evaluation coverage under `require_complete` is a
    /// [`RunError::ContractGap`], every other error [`RunError::Failed`].
    pub fn plan_classified(
        &self,
        composition_atoms: &BTreeMap<(i32, i32), f64>,
        boundaries_ev: &[f64],
        temperature_K: f64,
        require_complete: bool,
    ) -> Result<ShieldPlan, RunError> {
        let key = (
            composition_atoms
                .iter()
                .map(|(&nuclide, atoms)| (nuclide, atoms.to_bits()))
                .collect(),
            boundaries_ev.iter().map(|b| b.to_bits()).collect(),
            temperature_K.to_bits(),
            require_complete,
        );
        memoized(&self.plans, key, PLAN_MEMO_CAP, || {
            self.plan_uncached(
                composition_atoms,
                boundaries_ev,
                temperature_K,
                require_complete,
            )
        })
    }

    /// The pointwise table of one covered nuclide, reconstructed once per (boundaries, temperature) per run.
    pub(super) fn pointwise(
        &self,
        key: (i32, i32),
        groups: &GroupStructure,
        temperature_K: f64,
    ) -> Result<Arc<PointwiseXs>, String> {
        if let Some((prepared_K, xs)) = self.pointwise_tables.get(&key) {
            if (prepared_K - temperature_K).abs() > POINTWISE_TEMPERATURE_TOLERANCE_K {
                return Err(format!(
                    "self_shielding.mixture {}: the pointwise table is at {prepared_K} K and the run at {temperature_K} K; \
                     supply a table prepared within {POINTWISE_TEMPERATURE_TOLERANCE_K} K of the run temperature",
                    name_of(key.0, key.1)
                ));
            }
            return Ok(Arc::clone(xs));
        }
        let memo_key = (
            key,
            groups.boundaries_ev.iter().map(|b| b.to_bits()).collect(),
            temperature_K.to_bits(),
        );
        // Uncapped: at most one entry per evaluation and temperature.
        memoized(&self.pointwise, memo_key, usize::MAX, || {
            let evaluation = &self.evaluations[&key];
            let resonance = evaluation
                .resonance
                .as_ref()
                .expect("a prepared evaluation carries resonance parameters");
            PointwiseXs::from_evaluation(evaluation, resonance, groups, temperature_K)
                .map(Arc::new)
                .map_err(|error| {
                    format!("self_shielding.mixture {}: {error}", name_of(key.0, key.1))
                })
        })
    }

    fn plan_uncached(
        &self,
        composition_atoms: &BTreeMap<(i32, i32), f64>,
        boundaries_ev: &[f64],
        temperature_K: f64,
        require_complete: bool,
    ) -> Result<ShieldPlan, RunError> {
        if boundaries_ev.len() < 2
            || boundaries_ev
                .iter()
                .any(|boundary| !boundary.is_finite() || *boundary <= 0.0)
            || boundaries_ev.windows(2).any(|w| w[1] <= w[0])
        {
            return Err(
                "self_shielding mixture needs positive, strictly ascending activation-library group boundaries"
                    .into(),
            );
        }
        if !temperature_K.is_finite() || temperature_K <= 0.0 {
            return Err(
                "self_shielding.mixture needs a positive temperature_K (the zero-kelvin reconstruction keeps ultra-narrow lines apart from the pointwise table)"
                    .into(),
            );
        }
        let total_atoms: f64 = composition_atoms.values().filter(|n| **n > 0.0).sum();
        let mut covered_keys = Vec::new();
        let mut uncovered = Vec::new();
        let mut missing_significant = Vec::new();
        let mut background_b = 0.0;
        for (&key, &atoms) in composition_atoms {
            if atoms.is_nan() || atoms <= 0.0 {
                continue;
            }
            if self.supplies(&key) {
                covered_keys.push(key);
                continue;
            }
            let name = name_of(key.0, key.1);
            background_b += atoms * analytic_sigma_p_b(key.0);
            if atoms / total_atoms > 1e-6 {
                missing_significant.push(name.clone());
            }
            uncovered.push(name);
        }
        if covered_keys.is_empty() {
            return Err(
                "self_shielding.mixture: no nuclide of the material is supplied by an evaluation file"
                    .into(),
            );
        }
        if self.require_complete && !missing_significant.is_empty() {
            return Err(RunError::ContractGap(format!(
                "self_shielding.mixture.require_complete: material nuclides above 1e-6 atom fraction lack an evaluation file: {}",
                missing_significant.join(", ")
            )));
        }
        if require_complete && !uncovered.is_empty() {
            return Err(RunError::ContractGap(format!(
                "self_shielding: material nuclides lack evaluation data: {}",
                uncovered.join(", ")
            )));
        }
        let groups = GroupStructure {
            name: "self-shielding run groups".into(),
            boundaries_ev: boundaries_ev.to_vec(),
        };
        let mut pointwise = BTreeMap::new();
        let mut zero_k_clips: BTreeMap<String, Vec<MixtureClip>> = BTreeMap::new();
        for &key in &covered_keys {
            let xs = self.pointwise(key, &groups, temperature_K)?;
            if !xs.clips.is_empty() {
                zero_k_clips.insert(
                    name_of(key.0, key.1),
                    xs.clips.iter().cloned().map(MixtureClip::from).collect(),
                );
            }
            pointwise.insert(key, xs);
        }
        let all_scales =
            mixture_scales(&pointwise, composition_atoms, background_b, boundaries_ev)?;
        let mut covered = BTreeMap::new();
        let mut applied: BTreeMap<String, BTreeMap<usize, [f64; 4]>> = BTreeMap::new();
        let mut summaries: BTreeMap<String, BTreeMap<String, MixtureChannelSummary>> =
            BTreeMap::new();
        for (key, scales) in all_scales {
            let name = name_of(key.0, key.1);
            let groups_hit: BTreeSet<usize> = scales
                .iter()
                .flat_map(|channel| channel.keys().copied())
                .collect();
            let rows = groups_hit
                .into_iter()
                .map(|group| {
                    let mut row = [1.0; 4];
                    for (c, channel) in scales.iter().enumerate() {
                        row[c] = channel.get(&group).copied().unwrap_or(1.0);
                    }
                    (group, row)
                })
                .collect();
            let summary = CHANNELS
                .iter()
                .zip(&scales)
                .map(|(channel, map)| {
                    (
                        (*channel).to_owned(),
                        MixtureChannelSummary {
                            groups: map.len(),
                            min_scale: map.values().copied().fold(1.0, f64::min),
                        },
                    )
                })
                .collect();
            applied.insert(name.clone(), rows);
            summaries.insert(name, summary);
            covered.insert(
                key,
                PreparedNuclide {
                    sigma_p_b: 0.0,
                    sigma0_eff_b: 0.0,
                    scales,
                },
            );
        }
        let unused = self
            .evaluations
            .keys()
            .chain(self.pointwise_tables.keys())
            .filter(|key| !covered_keys.contains(key))
            .map(|&(za, liso)| name_of(za, liso))
            .collect();
        Ok(ShieldPlan {
            covered,
            uncovered_targets: uncovered.clone(),
            sigma_p_estimated: Vec::new(),
            dilution: "mixture".into(),
            sigma0_fixed_b: None,
            sigma0_eff_b: BTreeMap::new(),
            applied,
            dilution_overrides: BTreeMap::new(),
            geometry: None,
            mixture: Some(MixtureReport {
                mode: "mixture".into(),
                profile: self.profile.name().into(),
                temperature_K,
                covered: covered_keys
                    .iter()
                    .map(|&(za, liso)| name_of(za, liso))
                    .collect(),
                background_estimated: uncovered,
                evaluations_unused: unused,
                scales: summaries,
                zero_k_clips,
                pointwise_temperatures_K: covered_keys
                    .iter()
                    .filter_map(|key| {
                        let (prepared_K, _) = self.pointwise_tables.get(key)?;
                        Some((name_of(key.0, key.1), *prepared_K))
                    })
                    .collect(),
            }),
        })
    }
}
