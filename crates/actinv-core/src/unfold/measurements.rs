//! Measurements, the library view, problem validation and the per-spectrum evaluation context.

use super::*;
use crate::quantity::{CrossSectionBarns, ParticleFlux, RatePerBarnSecond};
use crate::run;
use crate::spec::{Spec, UncertaintyOptions};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Relative tolerance of the internal anchor: a foil's MF=33 variance assembled here must equal the
/// variance its own solve reports.
pub(super) const MF33_ANCHOR_TOLERANCE: f64 = 1e-6;

pub(super) enum Kind {
    Activity {
        foil: usize,
        nuclide: String,
        step: usize,
    },
    Rate {
        /// Global library row.
        row: usize,
        target: String,
        mt: i32,
        product: Option<String>,
    },
}

pub(super) struct Measurement {
    pub(super) id: String,
    pub(super) kind: Kind,
    pub(super) value: f64,
    pub(super) sigma: f64,
    pub(super) model_relative_uncertainty: f64,
}

/// The model evaluated at one spectrum.
pub(super) struct Point {
    /// Model value of every measurement.
    pub(super) m: Vec<f64>,
    /// ∂m_i/∂ln φ over the adjustable groups.
    pub(super) s: Vec<Vec<f64>>,
    /// Relative cross-section covariance between measurements (zero without a sidecar).
    pub(super) c_xs: Vec<Vec<f64>>,
    /// Covered and uncovered library rows behind each measurement's cross-section term.
    pub(super) covered: Vec<usize>,
    pub(super) uncovered: Vec<usize>,
    /// The collapse's excluded (target, MT, MT1, reason) blocks at this point.
    pub(super) excluded: Vec<Value>,
    pub(super) modes: Vec<String>,
}

/// The library pieces a reaction rate and the covariance collapse need.
pub(super) struct LibraryView {
    pub(super) path: String,
    /// Every global row, in file order.
    pub(super) rows: Vec<actinv_data::library::Row>,
    /// `(za, liso)` of each target index.
    pub(super) targets: Vec<(i32, i32)>,
}

impl LibraryView {
    /// The group cross sections of the given global rows, read by streaming only their targets.
    pub(super) fn sigma_of(&self, global_rows: &[usize]) -> Result<Vec<Vec<f64>>, String> {
        let targets: BTreeSet<usize> = global_rows.iter().map(|&r| self.rows[r].target).collect();
        let subset = actinv_data::library::read_npz_targets(&self.path, &targets)?;
        let local = self.local_index(&targets);
        global_rows
            .iter()
            .map(|r| Ok(subset.sigma(local[r]).to_vec()))
            .collect()
    }

    /// Global row → row index inside a subset library holding exactly `targets`.
    pub(super) fn local_index(&self, targets: &BTreeSet<usize>) -> BTreeMap<usize, usize> {
        let mut map = BTreeMap::new();
        let mut next = 0usize;
        for (global, row) in self.rows.iter().enumerate() {
            if targets.contains(&row.target) {
                map.insert(global, next);
                next += 1;
            }
        }
        map
    }
}

pub(super) fn validate_problem(spec: &Spec, has_rates: bool) -> Result<(), String> {
    if !spec.projectile.is_neutron() {
        return Err("unfold: the problem must be a neutron problem".into());
    }
    if spec.spectrum.rebin.is_some() {
        return Err(
            "unfold: spectrum.rebin is not supported; give the prior on the library's groups"
                .into(),
        );
    }
    if spec.spectrum.relative_error.is_some() {
        return Err(
            "unfold: spectrum.relative_error is not used; declare the prior's uncertainty in the measurements file"
                .into(),
        );
    }
    for (index, step) in spec.schedule.iter().enumerate() {
        let n = index + 1;
        if step.spectrum.is_some() || step.library.is_some() {
            return Err(format!(
                "unfold: schedule step {n} declares its own spectrum or library; the unfolded spectrum is the problem's"
            ));
        }
        if step.feed.is_some() || step.removal.is_some() {
            return Err(format!(
                "unfold: schedule step {n} declares feed or removal"
            ));
        }
        if step.is_power_driven() || step.wall_loading_MW_m2.is_some() || step.partition.is_some() {
            return Err(format!(
                "unfold: schedule step {n} is power-driven, wall-loading or partitioned; its flux would not be the spectrum's"
            ));
        }
    }
    if let Some(options) = &spec.uncertainty {
        let allowed: UncertaintyOptions = serde_json::from_value(json!({
            "covariance": options.covariance,
            "confidence_level": options.confidence_level,
        }))
        .map_err(|e| format!("unfold: {e}"))?;
        if *options != allowed {
            return Err(
                "unfold: the problem's uncertainty block may hold only covariance and confidence_level; unfold sets the responses and channels itself"
                    .into(),
            );
        }
    }
    if has_rates && spec.self_shielding.is_some() {
        return Err(
            "unfold: reaction-rate measurements use the infinitely dilute group cross section and cannot accompany self_shielding"
                .into(),
        );
    }
    Ok(())
}

/// Reactions per atom per second from a group cross section (barns) and its group flux, through
/// the typed barn boundary.
pub(super) fn rate_per_atom(sigma_barns: f64, flux: f64) -> Result<f64, UnfoldError> {
    let sigma = CrossSectionBarns::new(sigma_barns)
        .map_err(|error| UnfoldError::Failed(format!("unfold: library {error}")))?;
    Ok((sigma * RatePerBarnSecond::from_particle_flux(particle_flux(flux)?)).get())
}

/// A flux expressed per barn: the derivative of a rate per atom with respect to a cross section.
pub(super) fn per_barn(flux: f64) -> Result<f64, UnfoldError> {
    Ok(RatePerBarnSecond::from_particle_flux(particle_flux(flux)?).get())
}

pub(super) fn particle_flux(flux: f64) -> Result<ParticleFlux, UnfoldError> {
    ParticleFlux::new(flux).map_err(|error| UnfoldError::Failed(format!("unfold: {error}")))
}

/// The canonical name of an explicit nuclide (Co58, In115m1), as results key it.
pub(super) fn canonical_nuclide(name: &str) -> Result<String, String> {
    match actinv_data::composition::material_key(name) {
        Ok(actinv_data::composition::MaterialKey::Nuclide { canonical, .. }) => Ok(canonical),
        Ok(_) => Err(format!(
            "measured nuclide '{name}' must be an explicit nuclide, e.g. 'Co58' or 'In115m'"
        )),
        Err(error) => Err(format!("measured nuclide '{name}': {error}")),
    }
}

pub(super) fn find_target(view: &LibraryView, name: &str) -> Result<usize, String> {
    let (za, liso) = match actinv_data::composition::material_key(name) {
        Ok(actinv_data::composition::MaterialKey::Nuclide { za, liso, .. }) => (za, liso),
        Ok(_) => {
            return Err(format!(
                "unfold: target '{name}' must be an explicit nuclide, e.g. 'Ni58'"
            ))
        }
        Err(error) => return Err(format!("unfold: target '{name}': {error}")),
    };
    view.targets
        .iter()
        .position(|&key| key == (za, liso))
        .ok_or_else(|| format!("unfold: target '{name}' is not in the activation library"))
}

pub(super) fn find_rate_row(view: &LibraryView, rate: &RateIn) -> Result<usize, String> {
    let target = find_target(view, &rate.target)?;
    let (zap, lfs) = match &rate.product {
        None => (-1, None),
        Some(name) => match actinv_data::composition::material_key(name) {
            Ok(actinv_data::composition::MaterialKey::Nuclide { za, liso, .. }) => (za, Some(liso)),
            _ => {
                return Err(format!(
                    "unfold: reaction rate {}: product '{name}' must be an explicit nuclide",
                    rate.id
                ))
            }
        },
    };
    let matches: Vec<usize> = view
        .rows
        .iter()
        .enumerate()
        .filter(|(_, row)| {
            row.target == target
                && row.mt == rate.mt
                && row.zap == zap
                && lfs.is_none_or(|state| row.lfs == state)
        })
        .map(|(index, _)| index)
        .collect();
    match matches.as_slice() {
        [row] => Ok(*row),
        [] => Err(match &rate.product {
            None => format!(
                "unfold: reaction rate {}: the library has no total row for {} MT {}",
                rate.id, rate.target, rate.mt
            ),
            Some(product) => format!(
                "unfold: reaction rate {}: the library has no production row of {product} from {} MT {}",
                rate.id, rate.target, rate.mt
            ),
        }),
        _ => Err(format!(
            "unfold: reaction rate {}: {} library rows match {} MT {}{}; the reaction is ambiguous",
            rate.id,
            matches.len(),
            rate.target,
            rate.mt,
            rate.product
                .as_ref()
                .map(|p| format!(" to {p}"))
                .unwrap_or_default()
        )),
    }
}

pub(super) fn check_measured(id: &str, value: f64, sigma: f64, model_u: f64) -> Result<(), String> {
    if !value.is_finite() || value <= 0.0 {
        return Err(format!(
            "unfold: measurement {id}: the value must be positive"
        ));
    }
    if !sigma.is_finite() || sigma <= 0.0 {
        return Err(format!("unfold: measurement {id}: sigma must be positive"));
    }
    if !model_u.is_finite() || model_u < 0.0 {
        return Err(format!(
            "unfold: measurement {id}: model_relative_uncertainty must be finite and nonnegative"
        ));
    }
    Ok(())
}

/// The activation-library and covariance-sidecar rows of one set of targets.
pub(super) struct CollapseSubset {
    targets: BTreeSet<usize>,
    library: actinv_data::library::Library,
    covariance: actinv_data::covariance::CovarianceLibrary,
}

pub(super) struct Context<'a> {
    pub(super) foil_specs: Vec<Spec>,
    pub(super) foil_measurements: Vec<Vec<usize>>,
    pub(super) measurements: Vec<Measurement>,
    pub(super) adjustable: Vec<usize>,
    pub(super) phi0: Vec<f64>,
    pub(super) view: &'a LibraryView,
    /// Group cross sections of each reaction-rate measurement (indexed like `measurements`).
    pub(super) rate_sigma: BTreeMap<usize, Vec<f64>>,
    /// The covariance sidecar's path and its SHA-256, verified when the problem was read.
    pub(super) covariance: Option<(String, String)>,
    /// The library and covariance subsets of the targets the covariance collapse last needed; reading
    /// them streams the whole cross-section and covariance members, so they are kept while the target
    /// set stays the same.
    pub(super) subset: Option<CollapseSubset>,
    pub(super) solves: usize,
}

impl Context<'_> {
    pub(super) fn phi_of(&self, x: &[f64], x0: &[f64]) -> Vec<f64> {
        let mut phi = self.phi0.clone();
        for (a, &g) in self.adjustable.iter().enumerate() {
            phi[g] = self.phi0[g] * (x[a] - x0[a]).exp();
        }
        phi
    }

    #[allow(clippy::needless_range_loop)]
    pub(super) fn evaluate(&mut self, phi: &[f64]) -> Result<Point, UnfoldError> {
        let n_meas = self.measurements.len();
        let na = self.adjustable.len();
        let ngroups = phi.len();
        let mut position = vec![usize::MAX; ngroups];
        for (a, &g) in self.adjustable.iter().enumerate() {
            position[g] = a;
        }
        let mut m = vec![0.0; n_meas];
        let mut s = vec![vec![0.0; na]; n_meas];
        // Per measurement: (global row, ∂m/∂σ̄_row) of each covered row, and the solve's own
        // MF=33 standard deviation where it reports one.
        let mut gradients: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n_meas];
        let mut anchor: Vec<Option<f64>> = vec![None; n_meas];
        let mut modes = Vec::new();
        let relative_error: Vec<f64> = (0..ngroups)
            .map(|g| if position[g] == usize::MAX { 0.0 } else { 1.0 })
            .collect();
        for (foil, base) in self.foil_specs.iter().enumerate() {
            let mut spec = base.clone();
            spec.spectrum.flux_per_group = phi.to_vec();
            spec.spectrum.total = None;
            spec.spectrum.descending = false;
            spec.spectrum.relative_error = Some(relative_error.clone());
            let result = run::run(&spec, "unfold")?;
            self.solves += 1;
            modes.push(result.mode.clone());
            for &i in &self.foil_measurements[foil] {
                let Kind::Activity { nuclide, step, .. } = &self.measurements[i].kind else {
                    unreachable!("foil measurements are activities");
                };
                let id = &self.measurements[i].id;
                let out = &result.steps[step - 1];
                let value = out.activity_Bq_per_g.get(nuclide).copied().unwrap_or(0.0);
                if !value.is_finite() || value <= 0.0 {
                    return refuse(format!(
                        "unfold: measurement {id}: the spectrum does not produce {nuclide} at step {step}"
                    ));
                }
                let response = out
                    .uncertainty
                    .as_ref()
                    .and_then(|u| u.responses.get(&format!("activity:{nuclide}")))
                    .ok_or_else(|| {
                        format!("unfold: measurement {id}: the solve reports no derivatives for {nuclide}")
                    })?;
                m[i] = value;
                for sensitivity in &response.flux_sensitivities {
                    if sensitivity.parameter.spectrum != 0 {
                        return Err(
                            "unfold: multi-spectrum flux derivatives are unsupported".into()
                        );
                    }
                    let g = sensitivity.parameter.group;
                    if g >= ngroups || position[g] == usize::MAX {
                        return Err(UnfoldError::Failed(format!(
                            "unfold: measurement {id}: a derivative names group {g}, which is held fixed"
                        )));
                    }
                    s[i][position[g]] = sensitivity.value;
                }
                if self.covariance.is_some() {
                    for sensitivity in &response.sensitivities {
                        if sensitivity.parameter.spectrum != 0 {
                            return Err(
                                "unfold: multi-spectrum cross-section sensitivities are unsupported".into(),
                            );
                        }
                        if sensitivity.parameter.covariance_covered && sensitivity.value != 0.0 {
                            gradients[i]
                                .push((sensitivity.parameter.library_row, sensitivity.value));
                        }
                    }
                    anchor[i] = Some(response.mf33_standard_uncertainty);
                }
            }
        }
        let total_flux: f64 = phi.iter().sum();
        for (&i, sigma) in &self.rate_sigma {
            let mut value = 0.0;
            for g in 0..ngroups {
                let term = rate_per_atom(sigma[g], phi[g])?;
                value += term;
                if position[g] != usize::MAX {
                    s[i][position[g]] = term;
                }
            }
            if !value.is_finite() || value <= 0.0 {
                return refuse(format!(
                    "unfold: measurement {}: the spectrum gives this reaction no rate",
                    self.measurements[i].id
                ));
            }
            m[i] = value;
            if self.covariance.is_some() {
                let Kind::Rate { row, .. } = self.measurements[i].kind else {
                    unreachable!("rate measurements carry a row");
                };
                // R = σ̄ Φ with σ̄ collapsed under φ, so ∂R/∂σ̄ = Φ, per barn.
                gradients[i].push((row, per_barn(total_flux)?));
            }
        }
        let mut c_xs = vec![vec![0.0; n_meas]; n_meas];
        let mut covered = vec![0usize; n_meas];
        let mut uncovered = vec![0usize; n_meas];
        let mut excluded = Vec::new();
        if let Some((covariance_path, covariance_sha)) = &self.covariance {
            let global: BTreeSet<usize> = gradients
                .iter()
                .flat_map(|list| list.iter().map(|&(row, _)| row))
                .collect();
            if !global.is_empty() {
                let targets: BTreeSet<usize> =
                    global.iter().map(|&r| self.view.rows[r].target).collect();
                if self.subset.as_ref().map(|held| &held.targets) != Some(&targets) {
                    let library =
                        actinv_data::library::read_npz_targets(&self.view.path, &targets)?;
                    // The sidecar was verified when the problem was read; it must still be that file.
                    let sha = crate::flux::sha256_file(covariance_path)?;
                    if !sha.eq_ignore_ascii_case(covariance_sha) {
                        return Err(UnfoldError::Failed(format!(
                            "unfold: the covariance sidecar {covariance_path} changed since it was verified"
                        )));
                    }
                    let covariance =
                        actinv_data::covariance::read_npz_targets(covariance_path, &targets)?;
                    self.subset = Some(CollapseSubset {
                        targets: targets.clone(),
                        library,
                        covariance,
                    });
                }
                let held = self.subset.as_ref().expect("subset just read");
                let (subset, covariance) = (&held.library, &held.covariance);
                let local = self.view.local_index(&targets);
                let selected: Vec<usize> = global.iter().map(|r| local[r]).collect();
                let sparse = covariance.collapse_sparse_weighted_multi(
                    subset,
                    &[phi],
                    &selected,
                    &|_, _| 1.0,
                )?;
                excluded = sparse
                    .excluded_blocks
                    .iter()
                    .map(|block| {
                        json!({
                            "target": block.target,
                            "MT": block.mt,
                            "MT1": block.mt1,
                            "reason": block.reason,
                        })
                    })
                    .collect();
                let mut position_of_local: BTreeMap<usize, usize> = BTreeMap::new();
                for (p, &row) in sparse.row_indices.iter().enumerate() {
                    position_of_local.insert(row, p);
                }
                let uncovered_local: BTreeSet<usize> =
                    sparse.uncovered_rows.iter().copied().collect();
                let dense: Vec<BTreeMap<usize, f64>> = gradients
                    .iter()
                    .enumerate()
                    .map(|(i, list)| {
                        let mut map = BTreeMap::new();
                        for &(row, value) in list {
                            let l = local[&row];
                            match position_of_local.get(&l) {
                                Some(&p) => {
                                    *map.entry(p).or_insert(0.0) += value;
                                    covered[i] += 1;
                                }
                                None => {
                                    if uncovered_local.contains(&l) {
                                        uncovered[i] += 1;
                                    }
                                }
                            }
                        }
                        map
                    })
                    .collect();
                // The collapse stores both directions of every pair; summing in key order keeps the
                // result independent of the map's iteration order.
                let mut entries: Vec<((usize, usize), f64)> =
                    sparse.entries.iter().map(|(&k, &v)| (k, v)).collect();
                entries.sort_by_key(|entry| entry.0);
                let mut at_position: BTreeMap<usize, Vec<(usize, f64)>> = BTreeMap::new();
                for (i, map) in dense.iter().enumerate() {
                    for (&p, &g) in map {
                        at_position.entry(p).or_default().push((i, g));
                    }
                }
                let mut absolute = vec![vec![0.0; n_meas]; n_meas];
                for &((l, r), v) in &entries {
                    if let (Some(left), Some(right)) = (at_position.get(&l), at_position.get(&r)) {
                        for &(i, gi) in left {
                            for &(j, gj) in right {
                                absolute[i][j] += gi * v * gj;
                            }
                        }
                    }
                }
                for i in 0..n_meas {
                    for j in 0..n_meas {
                        c_xs[i][j] = 0.5 * (absolute[i][j] + absolute[j][i]) / (m[i] * m[j]);
                    }
                }
                for i in 0..n_meas {
                    if let Some(sd) = anchor[i] {
                        let assembled = c_xs[i][i] * m[i] * m[i];
                        let reported = sd * sd;
                        let scale = assembled.abs().max(reported.abs());
                        if scale > 0.0
                            && (assembled - reported).abs() > MF33_ANCHOR_TOLERANCE * scale
                        {
                            return Err(UnfoldError::Failed(format!(
                                "unfold: measurement {}: the assembled MF=33 variance {assembled:e} differs from the solve's {reported:e}",
                                self.measurements[i].id
                            )));
                        }
                    }
                }
            }
        }
        Ok(Point {
            m,
            s,
            c_xs,
            covered,
            uncovered,
            excluded,
            modes,
        })
    }
}
