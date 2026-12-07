//! ACT-ROBUST-01 sampling: the perturbation of a spec by drawn factors, the per-case
//! sampling plan, and the public sampler shared with the other uncertainty commands.

use super::canonical::{file_sha256, resolve_path};
use super::document::RobustChannels;
use super::execution::PreparedCache;
use super::numerics::{psd_factor, Rng};
use crate::spec::{LibraryRef, Spec};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Perturb `spec` per the drawn factors: rate_scale entries, decay- and
/// yield-scale entries, total flux normalization, wt_percent composition
/// renormalized to its declared total. Returns the count of clamped
/// composition draws.
#[allow(clippy::too_many_arguments)]
pub(super) fn perturb_spec(
    spec: &mut Spec,
    rate_factors: &[(usize, f64)],
    flux_factor: f64,
    comp_factors: &BTreeMap<String, f64>,
    decay_factors: &BTreeMap<String, f64>,
    yield_factors: &BTreeMap<String, f64>,
) -> usize {
    if !rate_factors.is_empty() {
        spec.options.rate_scale = Some(
            rate_factors
                .iter()
                .map(|(row, f)| (row.to_string(), *f))
                .collect(),
        );
    }
    if let Some(total) = &mut spec.spectrum.total {
        *total *= flux_factor;
    } else {
        for g in &mut spec.spectrum.flux_per_group {
            *g *= flux_factor;
        }
    }
    if !decay_factors.is_empty() {
        spec.options.decay_scale = Some(decay_factors.clone());
    }
    if !yield_factors.is_empty() {
        spec.options.yield_scale = Some(yield_factors.clone());
    }
    let mut clamps = 0;
    if !comp_factors.is_empty() {
        let total: f64 = spec.material.composition.values().sum();
        for (key, value) in &mut spec.material.composition {
            if let Some(f) = comp_factors.get(key) {
                if *f <= 0.0 {
                    clamps += 1;
                }
                *value = (*value * f).max(0.0);
            }
        }
        let perturbed: f64 = spec.material.composition.values().sum();
        if perturbed > 0.0 {
            for value in spec.material.composition.values_mut() {
                *value *= total / perturbed;
            }
        }
    }
    clamps
}

/// Collapsed-covariance context for one case.
pub(super) struct CovCtx {
    pub(super) rows: Vec<usize>,
    pub(super) sigma0: Vec<f64>,
    pub(super) cov: Vec<f64>,
    pub(super) uncovered: Vec<usize>,
    /// library-row names of the uncovered rows, in the naming of `labels`
    pub(super) uncovered_names: Vec<String>,
    /// parameter identity per collapsed row (statistics output only)
    pub(super) labels: Vec<Value>,
}

/// Seed tag of the primary sample population of a robustness case; the isolated attribution populations use
/// their own tags.
pub const SAMPLE_SEED_TAG: u64 = 0x9E37_79B9_7F4A_7C15;

/// Clamp counts a sampling pass accumulates for the channel ledger: nonpositive factors fall back to 1.0,
/// composition draws at or below zero are clamped.
#[derive(Default)]
pub(super) struct DrawCounts {
    pub(super) composition: usize,
    pub(super) xs: usize,
    pub(super) decay: usize,
    pub(super) yields: usize,
}

/// Everything a sample draw needs, resolved once per case: the collapsed MF=33 covariance and its sampling
/// factor, and the decay-constant and fission-yield input sets. `study.robustness` and the waste uncertainty
/// sampler both draw through it, so a sample index gives the same perturbed spec in both.
pub(super) struct SamplingPlan {
    /// channels the draws are taken for (the study-enabled set)
    pub(super) channels: RobustChannels,
    pub(super) seed: u64,
    /// keep the log of every applied factor (statistics output only)
    pub(super) track_inputs: bool,
    pub(super) cov_ctx: Option<CovCtx>,
    pub(super) xs_factor: Option<Vec<f64>>,
    pub(super) xs_clipped: f64,
    pub(super) xs_rel_diag: Vec<f64>,
    pub(super) decay_inputs: Vec<((i32, i32), f64, f64)>,
    pub(super) yield_inputs: crate::run::YieldInputs,
    pub(super) decay_names: Vec<String>,
    pub(super) yield_names: Vec<String>,
}

/// Resolve the covariance collapse, the decay-constant and fission-yield input sets and the cross-section
/// sampling factor for `spec`.
pub(super) fn build_sampling_plan(
    channels: &RobustChannels,
    covariance_ref: Option<&LibraryRef>,
    spec: &Spec,
    base: &Path,
    prep: &mut PreparedCache,
    seed: u64,
    track_inputs: bool,
) -> Result<SamplingPlan, String> {
    use actinv_data::{composition, covariance, decay, library};

    let physical = spec.physical_inputs()?;
    let phi = physical.flux.values();

    // resolve the covariance collapse over rows active for this material
    let mut cov_ctx: Option<CovCtx> = None;
    if channels.cross_section_mf33 {
        let cref = covariance_ref.ok_or("cross_section_mf33 requires robustness.covariance")?;
        let cov_path = resolve_path(base, &cref.path);
        if let Some(want) = &cref.sha256 {
            let got = file_sha256(&cov_path)?;
            if got != *want {
                return Err(format!(
                    "covariance sha256 mismatch: declared {want}, got {got}"
                ));
            }
        }
        let cov_path = cov_path.to_str().ok_or("covariance path not utf-8")?;
        let lib_path = resolve_path(base, &spec.library.path);
        let lib = library::read_npz_after_sha256_verification(
            lib_path.to_str().ok_or("library path not utf-8")?,
        )?;
        let index_path = {
            let p = lib_path.display().to_string();
            let stem = p.strip_suffix(".npz").unwrap_or(&p);
            PathBuf::from(format!("{stem}_index.json"))
        };
        let index: Value = serde_json::from_str(
            &fs::read_to_string(&index_path)
                .map_err(|e| format!("cannot read {index_path:?}: {e}"))?,
        )
        .map_err(|e| format!("cannot parse {index_path:?}: {e}"))?;
        let lib_targets: Vec<(i32, i32)> =
            crate::run::library_index_target_keys(&index, &index_path.display().to_string())?;
        let mut nuclides = decay::parse_file(&spec.decay.primary).map_err(|e| e.to_string())?;
        if let Some(fallback) = &spec.decay.fallback {
            if !fallback.is_empty() {
                for (k, v) in decay::parse_file(fallback).map_err(|e| e.to_string())? {
                    nuclides.entry(k).or_insert(v);
                }
            }
        }
        if let Some(overrides_path) = &spec.decay.overrides {
            if !overrides_path.is_empty() {
                let text = std::fs::read_to_string(overrides_path)
                    .map_err(|e| format!("{overrides_path}: {e}"))?;
                let items =
                    decay::parse_overrides(&text).map_err(|e| format!("{overrides_path}: {e}"))?;
                decay::apply_overrides(&mut nuclides, &items)
                    .map_err(|e| format!("{overrides_path}: {e}"))?;
            }
        }
        let (isotopes, _) = composition::material_atoms_per_gram(
            &spec.material.composition,
            &spec.material.basis,
            &nuclides,
        )?;
        let isotope_set: std::collections::HashSet<(i32, i32)> = isotopes.keys().copied().collect();
        let active_rows: Vec<usize> = lib
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                lib_targets
                    .get(r.target)
                    .map(|t| isotope_set.contains(t))
                    .unwrap_or(false)
            })
            .map(|(i, _)| i)
            .collect();
        // When the spec declares self-shielding the per-sample runs fold the
        // plan's per-group scales into collapsed cross sections — the MF=33
        // collapse must weight each row's flux by the same factors or the
        // sampled parameters would not match the depleted matrix.
        let shield_plan: Option<crate::shielding::ShieldPlan> = match &spec.self_shielding {
            Some(options) => {
                let table = match &options.table {
                    Some(reference) => {
                        let table_path = resolve_path(base, &reference.path);
                        let got = file_sha256(&table_path)?;
                        if got != reference.sha256 {
                            return Err(format!(
                                "self-shielding table sha256 mismatch: declared {}, got {got}",
                                reference.sha256
                            ));
                        }
                        let text = fs::read_to_string(&table_path).map_err(|error| {
                            format!(
                                "cannot read self-shielding table {}: {error}",
                                table_path.display()
                            )
                        })?;
                        Some(crate::shielding::PreparedShieldTable::from_json(&text)?)
                    }
                    None => None,
                };
                let geometry = match &options.geometry {
                    Some(geometry) => {
                        let mut files = Vec::with_capacity(geometry.resonance_files.len());
                        for reference in &geometry.resonance_files {
                            let path = resolve_path(base, &reference.path);
                            let got = file_sha256(&path)?;
                            if got != reference.sha256 {
                                return Err(format!(
                                    "self-shielding resonance file sha256 mismatch: declared {}, got {got}",
                                    reference.sha256
                                ));
                            }
                            let text = fs::read_to_string(&path).map_err(|error| {
                                format!(
                                    "cannot read self-shielding resonance file {}: {error}",
                                    path.display()
                                )
                            })?;
                            files.push((reference.path.clone(), text));
                        }
                        Some(crate::shielding::PreparedGeometry::from_evaluations(
                            geometry, &files,
                        )?)
                    }
                    None => None,
                };
                let mixture = match &options.mixture {
                    Some(mixture) => {
                        let kind = mixture.data_kind();
                        let mut files = Vec::with_capacity(mixture.data_files().len());
                        for reference in mixture.data_files() {
                            let path = resolve_path(base, &reference.path);
                            let got = file_sha256(&path)?;
                            if got != reference.sha256 {
                                return Err(format!(
                                    "self-shielding {kind} file sha256 mismatch: declared {}, got {got}",
                                    reference.sha256
                                ));
                            }
                            let text = fs::read_to_string(&path).map_err(|error| {
                                format!(
                                    "cannot read self-shielding {kind} file {}: {error}",
                                    path.display()
                                )
                            })?;
                            files.push((reference.path.clone(), text));
                        }
                        Some(crate::shielding::PreparedMixture::from_files(
                            mixture, &files,
                        )?)
                    }
                    None => None,
                };
                Some(
                    crate::shielding::ShieldPlan::build(
                        table.as_ref(),
                        geometry.as_ref(),
                        mixture.as_ref(),
                        options,
                        &isotopes,
                        &lib.bounds,
                        spec.material.density_g_cm3,
                        spec.options.temperature_K,
                        spec.options.require_shielding_complete,
                    )
                    .map_err(String::from)?,
                )
            }
            None => None,
        };
        let row_scale = |row: usize, group: usize| -> f64 {
            let Some(plan) = shield_plan.as_ref() else {
                return 1.0;
            };
            let descriptor = lib.rows[row];
            let Some(&(za, liso)) = lib_targets.get(descriptor.target) else {
                return 1.0;
            };
            plan.row_scales(za, liso, descriptor.mt)
                .and_then(|scales| scales.get(&group).copied())
                .unwrap_or(1.0)
        };
        // Only the active rows' targets enter the collapse, so only their blocks are read.
        let covered_targets: std::collections::BTreeSet<usize> = active_rows
            .iter()
            .map(|&row| lib.rows[row].target)
            .collect();
        let cov = covariance::read_npz_targets(cov_path, &covered_targets)?;
        let collapsed = cov.collapse_weighted(&lib, phi, &active_rows, &row_scale)?;
        let labels: Vec<Value> = collapsed
            .row_indices
            .iter()
            .map(|&row| {
                let descriptor = lib.rows[row];
                let target = lib_targets
                    .get(descriptor.target)
                    .map(|&(za, liso)| crate::run::name_of(za, liso))
                    .unwrap_or_default();
                let isomer = if descriptor.lfs > 0 {
                    format!(":lfs{}", descriptor.lfs)
                } else {
                    String::new()
                };
                json!({
                    "channel": "cross_section_mf33",
                    "name": format!("xs:{target}:MT{}{isomer}", descriptor.mt),
                    "target": target,
                    "mt": descriptor.mt,
                    "product_zap": descriptor.zap,
                    "product_lfs": descriptor.lfs,
                    "group": "spectrum-collapsed one-group value",
                })
            })
            .collect();
        // the same naming for the rows the covariance does not cover
        let uncovered_names: Vec<String> = collapsed
            .uncovered_rows
            .iter()
            .map(|&row| {
                let descriptor = lib.rows[row];
                let target = lib_targets
                    .get(descriptor.target)
                    .map(|&(za, liso)| crate::run::name_of(za, liso))
                    .unwrap_or_default();
                let isomer = if descriptor.lfs > 0 {
                    format!(":lfs{}", descriptor.lfs)
                } else {
                    String::new()
                };
                format!("xs:{target}:MT{}{isomer}", descriptor.mt)
            })
            .collect();
        cov_ctx = Some(CovCtx {
            labels,
            rows: collapsed.row_indices,
            sigma0: collapsed.one_group_barns,
            cov: collapsed.covariance_barn2,
            uncovered: collapsed.uncovered_rows,
            uncovered_names,
        });
    }

    // P43 input sets from the prepared run: radioactive chain nuclides
    // with their declared relative sigma, and the effective fission-yield
    // pairs this case's material selects.
    let decay_inputs: Vec<((i32, i32), f64, f64)> = if channels.decay_constants {
        prep.prepared(spec)?.decay_inputs()
    } else {
        Vec::new()
    };
    let yield_inputs: crate::run::YieldInputs = if channels.fission_yields {
        prep.prepared(spec)?.yield_inputs(spec, &physical)?
    } else {
        Vec::new()
    };
    let decay_names: Vec<String> = decay_inputs
        .iter()
        .map(|(key, _, _)| crate::run::name_of(key.0, key.1))
        .collect();
    let yield_names: Vec<String> = yield_inputs
        .iter()
        .map(|(key, _, _)| {
            format!(
                "{}:{}",
                crate::run::name_of(key.0, key.1),
                crate::run::name_of(key.2, key.3)
            )
        })
        .collect();

    // precompute the xs sampling factor once per case: draws are
    // multiplicative lognormal factors exp(F·z − ½·diag(L)) whose log
    // covariance is moment-matched to the relative covariance
    // Σ_rel[i,j] = Σ[i,j]/(σ_i σ_j): L[i,j] = ln(1 + Σ_rel[i,j]), so the
    // factors' covariance is Σ_rel exactly, not exp(Σ_rel) − 1. L is
    // factored with its correlation structure repaired (`psd_factor`), so
    // every evaluated variance is kept. Multiplicative draws preserve the
    // mean and never go nonpositive — no ridge, no independence fallback,
    // no clamps.
    let (xs_factor, xs_clipped, xs_rel_diag) = cov_ctx
        .as_ref()
        .and_then(|c| {
            let m = c.rows.len();
            let mut rel = vec![0.0f64; m * m];
            for i in 0..m {
                for j in 0..m {
                    let denom = c.sigma0[i] * c.sigma0[j];
                    if denom > 0.0 {
                        rel[i * m + j] = c.cov[i * m + j] / denom;
                    }
                }
            }
            let log_var: Vec<f64> = (0..m)
                .map(|i| (1.0 + rel[i * m + i].max(0.0)).ln())
                .collect();
            let mut log_cov = vec![0.0f64; m * m];
            for i in 0..m {
                for j in 0..m {
                    let shifted = 1.0 + 0.5 * (rel[i * m + j] + rel[j * m + i]);
                    log_cov[i * m + j] = if i == j {
                        log_var[i]
                    } else if shifted > 0.0 {
                        shifted.ln()
                    } else {
                        // no lognormal pair reaches this covariance; take the
                        // most negative log covariance the two variances allow
                        -(log_var[i] * log_var[j]).sqrt()
                    };
                }
            }
            let (factor, clipped) = psd_factor(&log_cov, m)?;
            // diag(F F^T) = diag(L) by construction: the −½·diag shift
            // that keeps E[factor] = 1
            Some((factor, clipped, log_var))
        })
        .map(|(factor, clipped, diag)| (Some(factor), clipped, diag))
        .unwrap_or((None, f64::NAN, Vec::new()));

    Ok(SamplingPlan {
        channels: channels.clone(),
        seed,
        track_inputs,
        cov_ctx,
        xs_factor,
        xs_clipped,
        xs_rel_diag,
        decay_inputs,
        yield_inputs,
        decay_names,
        yield_names,
    })
}

impl SamplingPlan {
    pub(super) fn xs_correlated(&self) -> bool {
        self.xs_factor.is_some()
    }

    pub(super) fn decay_partition(&self, covered: bool) -> Vec<String> {
        self.decay_inputs
            .iter()
            .zip(self.decay_names.iter())
            .filter(|((_, _, rel), _)| (*rel > 0.0) == covered)
            .map(|(_, name)| name.clone())
            .collect()
    }

    pub(super) fn yield_partition(&self, covered: bool) -> Vec<String> {
        self.yield_inputs
            .iter()
            .zip(self.yield_names.iter())
            .filter(|((_, _, rel), _)| (*rel > 0.0) == covered)
            .map(|(_, name)| name.clone())
            .collect()
    }

    /// Seed of sample `i` in the population tagged `seed_tag`.
    pub(super) fn sample_seed(&self, seed_tag: u64, i: u32) -> u64 {
        self.seed ^ seed_tag ^ (u64::from(i) + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)
    }

    /// Perturb `sspec` for one sample. Returns (flux factor, applied cross-section rows, log of every applied
    /// factor when `track_inputs`).
    ///
    /// Per-sample streams: sample index i seeds an independent stream, so the same index in every case shares
    /// the drawn z-values (common random numbers for paired comparisons). Each channel consumes its own
    /// sub-stream tagged off the sample seed in a fixed order — flux, composition, decay, yield,
    /// cross-section — so a case-dependent draw count (xs rows, yield pairs) can never shift another
    /// channel's stream position, and a joint run reads the same channel streams as an isolated run on the
    /// same tag.
    pub(super) fn draw(
        &self,
        sample_seed: u64,
        channels: &RobustChannels,
        sspec: &mut Spec,
        counts: &mut DrawCounts,
    ) -> (f64, usize, Vec<f64>) {
        let track_inputs = self.track_inputs;
        // log of every applied factor, in the layout `labels` names (statistics only; empty otherwise)
        let mut ln_factors: Vec<f64> = Vec::new();
        let stream = |tag: u64| Rng(sample_seed ^ tag);
        // draw stage: consume z's for every study-enabled channel, each
        // from its own tagged stream
        let flux_z = if self.channels.flux_rel_std > 0.0 {
            stream(0x1000_0000_0000_0001).normal()
        } else {
            0.0
        };
        let comp_z: Vec<f64> = {
            let mut r = stream(0x2000_0000_0000_0002);
            (0..self.channels.composition_rel_std.len())
                .map(|_| r.normal())
                .collect()
        };
        let decay_z: Vec<f64> = if self.channels.decay_constants {
            let mut r = stream(0x3000_0000_0000_0003);
            (0..self.decay_inputs.len()).map(|_| r.normal()).collect()
        } else {
            Vec::new()
        };
        let yield_z: Vec<f64> = if self.channels.fission_yields {
            let mut r = stream(0x4000_0000_0000_0004);
            (0..self.yield_inputs.len()).map(|_| r.normal()).collect()
        } else {
            Vec::new()
        };
        let xs_z: Vec<f64> = if self.channels.cross_section_mf33 && self.xs_factor.is_some() {
            let mut r = stream(0x5000_0000_0000_0005);
            let m = self.cov_ctx.as_ref().map(|c| c.rows.len()).unwrap_or(0);
            (0..m).map(|_| r.normal()).collect()
        } else {
            Vec::new()
        };

        // apply stage: only this run's channel subset is applied
        let flux_factor = if channels.flux_rel_std > 0.0 {
            let s2 = (1.0 + channels.flux_rel_std * channels.flux_rel_std).ln();
            (-0.5 * s2 + s2.sqrt() * flux_z).exp()
        } else {
            1.0
        };
        if track_inputs && channels.flux_rel_std > 0.0 {
            ln_factors.push(flux_factor.ln());
        }
        let comp_factors: BTreeMap<String, f64> = channels
            .composition_rel_std
            .iter()
            .zip(comp_z.iter())
            .map(|((k, s), z)| {
                let s2 = (1.0 + s * s).ln();
                (k.clone(), (-0.5 * s2 + s2.sqrt() * z).exp())
            })
            .collect();
        if track_inputs {
            ln_factors.extend(comp_factors.values().map(|f| f.ln()));
        }
        let mut decay_factors = BTreeMap::new();
        if channels.decay_constants {
            for (((za, liso), _, rel), z) in self.decay_inputs.iter().zip(decay_z.iter()) {
                if *rel <= 0.0 {
                    continue; // uncovered input: factor 1.0, listed in coverage
                }
                let s2 = (1.0 + rel * rel).ln();
                let f = (-0.5 * s2 + s2.sqrt() * z).exp();
                if !(f.is_finite() && f > 0.0) {
                    counts.decay += 1;
                    if track_inputs {
                        ln_factors.push(0.0);
                    }
                    continue;
                }
                if track_inputs {
                    ln_factors.push(f.ln());
                }
                decay_factors.insert(crate::run::name_of(*za, *liso), f);
            }
        }
        let mut yield_factors = BTreeMap::new();
        if channels.fission_yields {
            for ((key, _, rel), z) in self.yield_inputs.iter().zip(yield_z.iter()) {
                if *rel <= 0.0 {
                    continue;
                }
                let s2 = (1.0 + rel * rel).ln();
                let f = (-0.5 * s2 + s2.sqrt() * z).exp();
                if !(f.is_finite() && f > 0.0) {
                    counts.yields += 1;
                    if track_inputs {
                        ln_factors.push(0.0);
                    }
                    continue;
                }
                if track_inputs {
                    ln_factors.push(f.ln());
                }
                yield_factors.insert(
                    format!(
                        "{}:{}",
                        crate::run::name_of(key.0, key.1),
                        crate::run::name_of(key.2, key.3)
                    ),
                    f,
                );
            }
        }
        let mut rate_factors: Vec<(usize, f64)> = Vec::new();
        if channels.cross_section_mf33 {
            if let (Some(ctx), Some(f)) = (&self.cov_ctx, &self.xs_factor) {
                for (i2, &row) in ctx.rows.iter().enumerate() {
                    if ctx.sigma0[i2] <= 0.0 {
                        continue;
                    }
                    let mut delta = 0.0;
                    for (j, &zv) in xs_z.iter().enumerate() {
                        delta += f[i2 * ctx.rows.len() + j] * zv;
                    }
                    let factor = (delta - 0.5 * self.xs_rel_diag[i2]).exp();
                    if !(factor.is_finite() && factor > 0.0) {
                        counts.xs += 1;
                        if track_inputs {
                            ln_factors.push(0.0);
                        }
                        continue;
                    }
                    if track_inputs {
                        ln_factors.push(factor.ln());
                    }
                    rate_factors.push((row, factor));
                }
            }
        }
        counts.composition += perturb_spec(
            sspec,
            &rate_factors,
            flux_factor,
            &comp_factors,
            &decay_factors,
            &yield_factors,
        );
        (flux_factor, rate_factors.len(), ln_factors)
    }

    /// The inputs the sampled channels did and did not cover, for a pass that applied at most
    /// `n_applied_rows` cross-section rows to a sample.
    pub(super) fn coverage(&self, counts: &DrawCounts, n_applied_rows: usize) -> Value {
        let (covered_rows, uncovered_rows, uncovered_names) = self
            .cov_ctx
            .as_ref()
            .map(|c| (c.rows.len(), c.uncovered.clone(), c.uncovered_names.clone()))
            .unwrap_or_default();
        json!({
            "channels_enabled": self.channels.enabled_names(),
            "cross_section_mf33": {
                "enabled": self.channels.cross_section_mf33,
                "correlated": self.xs_correlated(),
                "negative_eigenvalue_mass_clipped_relative": if self.xs_clipped.is_nan() {
                    Value::Null
                } else {
                    json!(self.xs_clipped)
                },
                "covered_rows": covered_rows,
                "n_applied_rows": n_applied_rows,
                "uncovered_rows": uncovered_rows,
                "uncovered_row_names": uncovered_names,
                "n_clamped_nonpositive_draws": counts.xs,
            },
            "flux_rel_std": self.channels.flux_rel_std,
            "composition_rel_std": self.channels.composition_rel_std,
            "n_composition_clamps": counts.composition,
            "decay_constants": {
                "enabled": self.channels.decay_constants,
                "n_active": self.decay_inputs.len(),
                "covered": self.decay_partition(true),
                "uncovered": self.decay_partition(false),
                "n_clamped_nonpositive_draws": counts.decay,
            },
            "fission_yields": {
                "enabled": self.channels.fission_yields,
                "n_active": self.yield_inputs.len(),
                "covered": self.yield_partition(true),
                "uncovered": self.yield_partition(false),
                "n_clamped_nonpositive_draws": counts.yields,
            },
        })
    }
}

/// Bytes of a sample's perturbed-spec file (`rob_<i>.json`).
pub fn sample_spec_text(spec: &Spec) -> String {
    let text = serde_json::to_string_pretty(&serde_json::to_value(spec).unwrap_or_default())
        .unwrap_or_default();
    format!("{text}\n")
}

/// Bytes of a sample's result file (`rob_<i>.out.json`), from the result serialized with `serde_json::to_value`.
pub fn sample_result_text(result: &Value) -> String {
    let text = serde_json::to_string_pretty(result).unwrap_or_default();
    format!("{text}\n")
}

/// Checks on a robustness channel set shared by `study.robustness.channels` and every other consumer of the
/// sampler. `prefix` names the block in messages; `yield_files_declared` says whether any material declares
/// `fission_yields.files`.
pub fn validate_channels(
    ch: &RobustChannels,
    covariance: Option<&LibraryRef>,
    yield_files_declared: bool,
    prefix: &str,
) -> Result<(), String> {
    if !ch.flux_rel_std.is_finite() || ch.flux_rel_std < 0.0 {
        return Err(format!(
            "{prefix}.channels.flux_rel_std must be finite and nonnegative"
        ));
    }
    for (element, std) in &ch.composition_rel_std {
        if !std.is_finite() || *std < 0.0 {
            return Err(format!(
                "{prefix} composition std for '{element}' must be finite and nonnegative"
            ));
        }
    }
    if ch.cross_section_mf33 && covariance.map(|c| c.sha256.is_none()).unwrap_or(true) {
        return Err(format!(
            "{prefix}.channels.cross_section_mf33 requires {prefix}.covariance {{path, sha256}}"
        ));
    }
    if ch.fission_yields && !yield_files_declared {
        return Err(format!(
            "{prefix}.channels.fission_yields requires at least one material declaring \
             fission_yields.files"
        ));
    }
    if !ch.cross_section_mf33
        && ch.flux_rel_std == 0.0
        && ch.composition_rel_std.is_empty()
        && !ch.decay_constants
        && !ch.fission_yields
    {
        return Err(format!("{prefix} enables no channel"));
    }
    Ok(())
}

/// Draw `samples` perturbed copies of `spec` and solve each, with exactly the perturbation, per-sample seeds
/// and prepared-solve path of `study.robustness` (population tag [`SAMPLE_SEED_TAG`], stream index `i`), but
/// without its channel-attribution re-draws or first-order comparison.
///
/// `visit(i, perturbed_spec, result)` receives every sample in index order, `result` being the
/// `serde_json::to_value` of the solved `RunResult` or that sample's error; it may stop the pass by returning
/// an error. [`sample_spec_text`] and [`sample_result_text`] give the bytes `study.robustness` writes for
/// `rob_<i>.json` and `rob_<i>.out.json`. `base` resolves relative covariance, library and self-shielding
/// paths as it does for a study case. Returns the coverage of the sampled channels (see
/// `SamplingPlan::coverage`).
pub fn run_samples(
    channels: &RobustChannels,
    covariance: Option<&LibraryRef>,
    spec: &Spec,
    base: &Path,
    samples: u32,
    seed: u64,
    mut visit: impl FnMut(usize, &Spec, Result<Value, String>) -> Result<(), String>,
) -> Result<Value, String> {
    let mut prep = PreparedCache::default();
    let plan = build_sampling_plan(channels, covariance, spec, base, &mut prep, seed, false)?;
    let mut counts = DrawCounts::default();
    let mut n_applied_rows = 0usize;
    for i in 0..samples {
        let mut sspec = spec.clone();
        let sample_seed = plan.sample_seed(SAMPLE_SEED_TAG, i);
        let (_, n_rows, _) = plan.draw(sample_seed, channels, &mut sspec, &mut counts);
        n_applied_rows = n_applied_rows.max(n_rows);
        let result = prep
            .run_prepared(&sspec)
            .map(|rr| serde_json::to_value(&rr).unwrap_or_default());
        visit(i as usize, &sspec, result)?;
    }
    Ok(plan.coverage(&counts, n_applied_rows))
}

/// The factors one sample draws, apart from the spec they were drawn for: the flux multiplier and the
/// `options.rate_scale`, `decay_scale` and `yield_scale` maps `perturb_spec` writes (an empty map is an absent
/// option). A block drawn from one spec's plan can be applied to another spec with [`apply_factor_block`], so
/// several solves share one draw of the data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FactorBlock {
    pub flux_factor: f64,
    pub rate_scale: BTreeMap<String, f64>,
    pub decay_scale: BTreeMap<String, f64>,
    pub yield_scale: BTreeMap<String, f64>,
}

impl FactorBlock {
    /// The block a perturbed spec carries: its three option maps, with the flux multiplier it was drawn with.
    pub fn from_spec(spec: &Spec, flux_factor: f64) -> Self {
        Self {
            flux_factor,
            rate_scale: spec.options.rate_scale.clone().unwrap_or_default(),
            decay_scale: spec.options.decay_scale.clone().unwrap_or_default(),
            yield_scale: spec.options.yield_scale.clone().unwrap_or_default(),
        }
    }
}

/// The factor blocks for samples `0..samples` of `spec`, drawn exactly as [`run_samples`] draws them (same
/// plan, same per-sample seed, same draw onto a clone of `spec`), without solving anything, and the coverage of
/// the sampled channels `run_samples` returns for the same arguments. The composition channel does not enter a
/// block: a block carries no composition factors.
pub fn draw_factor_blocks(
    channels: &RobustChannels,
    covariance: Option<&LibraryRef>,
    spec: &Spec,
    base: &Path,
    samples: u32,
    seed: u64,
) -> Result<(Vec<FactorBlock>, Value), String> {
    let mut prep = PreparedCache::default();
    let plan = build_sampling_plan(channels, covariance, spec, base, &mut prep, seed, false)?;
    let mut counts = DrawCounts::default();
    let mut n_applied_rows = 0usize;
    let mut blocks = Vec::with_capacity(samples as usize);
    for i in 0..samples {
        let mut sspec = spec.clone();
        let sample_seed = plan.sample_seed(SAMPLE_SEED_TAG, i);
        let (flux_factor, n_rows, _) = plan.draw(sample_seed, channels, &mut sspec, &mut counts);
        n_applied_rows = n_applied_rows.max(n_rows);
        blocks.push(FactorBlock::from_spec(&sspec, flux_factor));
    }
    Ok((blocks, plan.coverage(&counts, n_applied_rows)))
}

/// Apply a factor block to `spec` as `perturb_spec` applies the factors it draws: the three option maps are set
/// (absent when empty) and the spectrum is multiplied by the flux factor, the declared total when there is one
/// and the group fluxes otherwise.
pub fn apply_factor_block(block: &FactorBlock, spec: &mut Spec) {
    spec.options.rate_scale = (!block.rate_scale.is_empty()).then(|| block.rate_scale.clone());
    spec.options.decay_scale = (!block.decay_scale.is_empty()).then(|| block.decay_scale.clone());
    spec.options.yield_scale = (!block.yield_scale.is_empty()).then(|| block.yield_scale.clone());
    if let Some(total) = &mut spec.spectrum.total {
        *total *= block.flux_factor;
    } else {
        for g in &mut spec.spectrum.flux_per_group {
            *g *= block.flux_factor;
        }
    }
}
