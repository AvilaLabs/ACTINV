#![allow(non_snake_case)] // JSON wire names carry their physical units.
//! Spectrum unfolding (P195): the group fluxes that explain measured foil activities and reaction
//! rates, adjusted from a prior spectrum by generalized least squares on ln φ.
//!
//! A foil activity is modelled by a full ACTINV solve of the foil over the problem's schedule, with
//! the P93 flux channel supplying ∂m/∂ln φ_g for every adjustable group from the same solve. A
//! reaction rate is the library's group cross section of one row folded with the spectrum. When the
//! problem names an MF=33 covariance sidecar, the cross-section covariance of every measurement is
//! carried into the measurement covariance through the P55 sparse collapse.
//!
//! The fit minimises (y − f(x))ᵀ C⁻¹ (y − f(x)) + (x − x⁰)ᵀ P⁰⁻¹ (x − x⁰) over x = ln φ. Each outer
//! iteration solves every foil at the current spectrum and builds the local model
//! f_i(x) = ln(m_i + Σ_g s_ig (exp(x_g − xᵏ_g) − 1)), exact for any measurement linear in φ; the inner
//! solve is damped Newton with that model's exact Hessian, in the whitened coordinates
//! u = L⁻¹ (x − x⁰) (P⁰ = L Lᵀ), so the prior covariance is never inverted. The outer loop stops when
//! the inner solve built at the current point no longer moves it.

use self::input::*;
use self::linalg::*;
use self::measurements::*;
use self::solver::*;
use crate::run;
use crate::spec::Spec;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

mod bands;
mod input;
mod linalg;
mod measurements;
mod solver;

pub use self::bands::{snap_bands, window_index};
pub use self::input::Correlation;
pub use self::linalg::prior_covariance;
pub use self::solver::{inner_solve, InnerSolution, LocalModel, Objective};

/// Format tag of an unfold input file.
pub const INPUT_FORMAT: &str = "actinv-unfold-input-1";
/// Format tag of an unfold result.
pub const RESULT_FORMAT: &str = "actinv-unfold-1";

/// Default report bands (eV); the last edge is replaced by the structure's top.
const DEFAULT_BAND_EDGES_EV: [f64; 5] = [1e-5, 0.5, 1e5, 1e6, 1e7];
/// Response-window levels: the energies below which these fractions of a response lie.
const WINDOW_LEVELS: [f64; 3] = [0.05, 0.5, 0.95];

/// Why an unfold stopped: a refused input (exit 2) or a failed solve (exit 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnfoldError {
    /// The input was refused.
    Input(String),
    /// The solve failed.
    Failed(String),
}

impl std::fmt::Display for UnfoldError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Input(message) | Self::Failed(message) => f.write_str(message),
        }
    }
}

impl From<String> for UnfoldError {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

impl From<&str> for UnfoldError {
    fn from(message: &str) -> Self {
        Self::Failed(message.to_owned())
    }
}

fn refuse<T>(message: impl Into<String>) -> Result<T, UnfoldError> {
    Err(UnfoldError::Input(message.into()))
}

fn sha256_text(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn index_path(library_path: &str) -> String {
    match library_path.strip_suffix(".npz") {
        Some(stem) => format!("{stem}_index.json"),
        None => format!("{library_path}_index.json"),
    }
}

fn finite_or_null(value: f64) -> Value {
    if value.is_finite() {
        json!(value)
    } else {
        Value::Null
    }
}
/// Total measurement covariance (relative): C_xs plus the measurement and model terms.
fn total_covariance(measurements: &[Measurement], c_xs: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let mut c = c_xs.to_vec();
    for (i, measurement) in measurements.iter().enumerate() {
        let u = measurement.sigma / measurement.value;
        c[i][i] += u * u + measurement.model_relative_uncertainty.powi(2);
    }
    c
}

/// J P Jᵀ for a Jacobian over the adjustable groups.
fn quadratic(jac: &[Vec<f64>], p: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let pj: Vec<Vec<f64>> = jac.iter().map(|ji| mat_vec(p, ji)).collect();
    jac.iter()
        .map(|ji| pj.iter().map(|pjj| dot(ji, pjj)).collect())
        .collect()
}

fn sparse_row(values: &[f64], adjustable: &[usize]) -> Value {
    let mut groups = Vec::new();
    let mut entries = Vec::new();
    for (a, &v) in values.iter().enumerate() {
        if v != 0.0 {
            groups.push(adjustable[a]);
            entries.push(v);
        }
    }
    json!({"groups": groups, "values": entries})
}

/// Unfold the spectrum. `problem_json` and `input_json` are hashed into the record.
#[allow(clippy::needless_range_loop)]
pub fn unfold(spec: &Spec, problem_json: &str, input_json: &str) -> Result<Value, UnfoldError> {
    let started = std::time::Instant::now();
    let input: InputFile = serde_json::from_str(input_json).map_err(|e| {
        UnfoldError::Input(format!(
            "unfold: the measurements file is not {INPUT_FORMAT}: {e}"
        ))
    })?;
    if input.format != INPUT_FORMAT {
        return refuse(format!(
            "unfold: measurements format '{}' is not {INPUT_FORMAT}",
            input.format
        ));
    }
    if input.foils.is_empty() && input.reaction_rates.is_empty() {
        return refuse("unfold: the measurements file declares no foils and no reaction rates");
    }
    validate_problem(spec, !input.reaction_rates.is_empty()).map_err(UnfoldError::Input)?;
    let iterations = input.iterations.clone();
    if iterations.max_outer == 0
        || iterations.max_inner == 0
        || iterations.inner_tolerance.is_nan()
        || iterations.inner_tolerance <= 0.0
        || iterations.outer_tolerance.is_nan()
        || iterations.outer_tolerance <= 0.0
    {
        return refuse("unfold: iterations need positive limits and tolerances");
    }
    if let Correlation::LethargyExponential { length } = input.prior.correlation {
        if !length.is_finite() || length <= 0.0 {
            return refuse("unfold: the prior's correlation length must be positive");
        }
    }

    // ---- library structure and prior ----------------------------------------------------------
    let library_path = spec.library.path.clone();
    let library_sha = crate::flux::sha256_file(&library_path)?;
    if let Some(declared) = &spec.library.sha256 {
        if !library_sha.eq_ignore_ascii_case(declared) {
            return refuse(
                "unfold: the activation library does not match the problem's declared hash",
            );
        }
    }
    let structure = actinv_data::library::read_npz_structure(&library_path)?;
    let bounds = structure.bounds.clone();
    if bounds
        .windows(2)
        .any(|pair| pair[1].is_nan() || pair[1] <= pair[0])
        || bounds.first().is_none_or(|&b| b.is_nan() || b <= 0.0)
    {
        return refuse("unfold: the library's group boundaries must be positive and ascending");
    }
    let ngroups = structure.ngroups;
    let index_file = index_path(&library_path);
    let index_text = std::fs::read_to_string(&index_file)
        .map_err(|e| format!("unfold: cannot read the library index {index_file}: {e}"))?;
    let index: Value = serde_json::from_str(&index_text)
        .map_err(|e| format!("unfold: library index {index_file}: {e}"))?;
    let targets = run::library_index_target_keys(&index, &index_file)?;
    let view = LibraryView {
        path: library_path,
        rows: structure.rows,
        targets,
    };

    let phi0 = spec.spectrum.ascending_flux();
    if phi0.len() != ngroups {
        return refuse(format!(
            "unfold: the prior has {} groups; the library has {ngroups}",
            phi0.len()
        ));
    }
    let prior_sd_all: Vec<f64> = match &input.prior.relative_uncertainty {
        UncertaintyIn::Uniform(value) => vec![*value; ngroups],
        UncertaintyIn::PerGroup(values) => {
            if values.len() != ngroups {
                return refuse(format!(
                    "unfold: prior.relative_uncertainty has {} values; the spectrum has {ngroups}",
                    values.len()
                ));
            }
            let mut v = values.clone();
            if spec.spectrum.descending {
                v.reverse();
            }
            v
        }
    };
    if prior_sd_all.iter().any(|v| !v.is_finite() || *v < 0.0) {
        return refuse("unfold: prior.relative_uncertainty must be finite and nonnegative");
    }
    let adjustable: Vec<usize> = (0..ngroups)
        .filter(|&g| phi0[g] > 0.0 && prior_sd_all[g] > 0.0)
        .collect();
    if adjustable.is_empty() {
        return refuse("unfold: every group is held fixed (zero prior flux or zero uncertainty)");
    }
    let na = adjustable.len();
    let lethargy: Vec<f64> = adjustable
        .iter()
        .map(|&g| 0.5 * (bounds[g].ln() + bounds[g + 1].ln()))
        .collect();
    let prior_sd: Vec<f64> = adjustable.iter().map(|&g| prior_sd_all[g]).collect();
    let p0 = prior_covariance(&prior_sd, &lethargy, &input.prior.correlation);
    let x0: Vec<f64> = adjustable.iter().map(|&g| phi0[g].ln()).collect();

    // ---- measurements -------------------------------------------------------------------------
    let mut measurements: Vec<Measurement> = Vec::new();
    let mut foil_specs = Vec::new();
    let mut foil_measurements = Vec::new();
    let mut seen_ids = BTreeSet::new();
    let covariance_ref = spec.uncertainty.as_ref().and_then(|u| u.covariance.clone());
    let confidence_level = spec
        .uncertainty
        .as_ref()
        .map_or(0.95, |u| u.confidence_level);
    for (foil_index, foil) in input.foils.iter().enumerate() {
        if foil.measurements.is_empty() {
            return refuse(format!("unfold: foil {} has no measurements", foil.id));
        }
        let mut responses = Vec::new();
        let mut indices = Vec::new();
        for measurement in &foil.measurements {
            // Results name nuclides canonically (a first isomer is In115m1); In115m and In115m1
            // name the same state, so the given name is resolved before it is looked up.
            let nuclide = canonical_nuclide(&measurement.nuclide).map_err(|error| {
                UnfoldError::Input(format!("unfold: foil {}: {error}", foil.id))
            })?;
            let id = format!("{}:{}@{}", foil.id, nuclide, measurement.step);
            check_measured(
                &id,
                measurement.activity_Bq_per_g,
                measurement.sigma_Bq_per_g,
                measurement.model_relative_uncertainty,
            )
            .map_err(UnfoldError::Input)?;
            if measurement.step == 0 || measurement.step > spec.schedule.len() {
                return refuse(format!(
                    "unfold: measurement {id}: step {} is outside the schedule's {} steps",
                    measurement.step,
                    spec.schedule.len()
                ));
            }
            if !seen_ids.insert(id.clone()) {
                return refuse(format!("unfold: measurement {id} is declared twice"));
            }
            let response = format!("activity:{nuclide}");
            if !responses.contains(&response) {
                responses.push(response);
            }
            indices.push(measurements.len());
            measurements.push(Measurement {
                id,
                kind: Kind::Activity {
                    foil: foil_index,
                    nuclide,
                    step: measurement.step,
                },
                value: measurement.activity_Bq_per_g,
                sigma: measurement.sigma_Bq_per_g,
                model_relative_uncertainty: measurement.model_relative_uncertainty,
            });
        }
        let mut foil_spec = spec.clone();
        if let Some(material) = &foil.material {
            foil_spec.material = material.clone();
        }
        let channels = if covariance_ref.is_some() {
            json!(["cross_section_mf33", "flux"])
        } else {
            json!(["flux"])
        };
        foil_spec.uncertainty = Some(
            serde_json::from_value(json!({
                "covariance": covariance_ref,
                "responses": responses,
                "channels": channels,
                "confidence_level": confidence_level,
            }))
            .map_err(|e| UnfoldError::Input(format!("unfold: {e}")))?,
        );
        foil_spec
            .validate()
            .map_err(|e| UnfoldError::Input(format!("unfold: foil {}: {e}", foil.id)))?;
        foil_specs.push(foil_spec);
        foil_measurements.push(indices);
    }
    let mut rate_rows = Vec::new();
    for rate in &input.reaction_rates {
        check_measured(
            &rate.id,
            rate.rate_per_atom_s,
            rate.sigma_per_atom_s,
            rate.model_relative_uncertainty,
        )
        .map_err(UnfoldError::Input)?;
        if !seen_ids.insert(rate.id.clone()) {
            return refuse(format!("unfold: measurement {} is declared twice", rate.id));
        }
        let row = find_rate_row(&view, rate).map_err(UnfoldError::Input)?;
        rate_rows.push((measurements.len(), row));
        measurements.push(Measurement {
            id: rate.id.clone(),
            kind: Kind::Rate {
                row,
                target: rate.target.clone(),
                mt: rate.mt,
                product: rate.product.clone(),
            },
            value: rate.rate_per_atom_s,
            sigma: rate.sigma_per_atom_s,
            model_relative_uncertainty: rate.model_relative_uncertainty,
        });
    }
    let rate_sigma: BTreeMap<usize, Vec<f64>> = {
        let rows: Vec<usize> = rate_rows.iter().map(|&(_, row)| row).collect();
        let sigma = if rows.is_empty() {
            Vec::new()
        } else {
            view.sigma_of(&rows)?
        };
        rate_rows.iter().map(|&(i, _)| i).zip(sigma).collect()
    };
    let covariance_sha = match &covariance_ref {
        Some(reference) => {
            let sha = crate::flux::sha256_file(&reference.path)?;
            if !sha.eq_ignore_ascii_case(&reference.sha256) {
                return refuse(
                    "unfold: the covariance sidecar does not match the problem's declared hash",
                );
            }
            Some(sha)
        }
        None => None,
    };
    let covariance = covariance_ref
        .as_ref()
        .zip(covariance_sha.as_ref())
        .map(|(reference, sha)| (reference.path.clone(), sha.clone()));
    let y: Vec<f64> = measurements.iter().map(|m| m.value.ln()).collect();
    let n_meas = measurements.len();

    let mut context = Context {
        foil_specs,
        foil_measurements,
        measurements,
        adjustable: adjustable.clone(),
        phi0: phi0.clone(),
        view: &view,
        rate_sigma,
        covariance,
        subset: None,
        solves: 0,
    };

    // ---- outer loop ---------------------------------------------------------------------------
    let mut x = x0.clone();
    let mut point = context.evaluate(&phi0)?;
    let prior_point_m = point.m.clone();
    let prior_excluded = point.excluded.clone();
    let prior_jac: Vec<Vec<f64>> = point
        .s
        .iter()
        .zip(&point.m)
        .map(|(si, mi)| si.iter().map(|v| v / mi).collect())
        .collect();
    let prior_c = total_covariance(&context.measurements, &point.c_xs);
    let mut inner_log = Vec::new();
    let mut converged = None;
    let mut last_step = f64::NAN;
    for outer in 1..=iterations.max_outer {
        let c = total_covariance(&context.measurements, &point.c_xs);
        let model = LocalModel {
            m: &point.m,
            s: &point.s,
            xk: &x,
        };
        let objective = Objective {
            x0: &x0,
            p0: &p0,
            y: &y,
            c: &c,
        };
        let solution = inner_solve(
            &model,
            &objective,
            &x,
            iterations.max_inner,
            iterations.inner_tolerance,
        )?;
        let step = solution
            .x
            .iter()
            .zip(&x)
            .fold(0.0f64, |acc, (a, b)| acc.max((a - b).abs()));
        last_step = step;
        inner_log.push(json!({
            "outer": outer,
            "inner_iterations": solution.iterations,
            "damped_steps": solution.damped,
            "step_ln": step,
        }));
        if step <= iterations.outer_tolerance {
            converged = Some(outer);
            break;
        }
        x = solution.x;
        let phi = context.phi_of(&x, &x0);
        point = context.evaluate(&phi)?;
    }
    let Some(outer_iterations) = converged else {
        return Err(UnfoldError::Failed(format!(
            "unfold: did not converge in {} outer iterations (last step {last_step:e} in ln φ)",
            iterations.max_outer
        )));
    };

    // ---- posterior ----------------------------------------------------------------------------
    let phi = context.phi_of(&x, &x0);
    let measurements = &context.measurements;
    let c = total_covariance(measurements, &point.c_xs);
    let f: Vec<f64> = point.m.iter().map(|v| v.ln()).collect();
    let jac: Vec<Vec<f64>> = point
        .s
        .iter()
        .zip(&point.m)
        .map(|(si, mi)| si.iter().map(|v| v / mi).collect())
        .collect();
    let p_jt: Vec<Vec<f64>> = jac.iter().map(|ji| mat_vec(&p0, ji)).collect();
    let k_prior = quadratic(&jac, &p0);
    let mut a = c.clone();
    for i in 0..n_meas {
        for j in 0..n_meas {
            a[i][j] += k_prior[i][j];
        }
    }
    let a_factor = cholesky(&a).ok_or("unfold: J P⁰ Jᵀ + C is not positive definite")?;
    // B = A⁻¹ (P⁰ Jᵀ)ᵀ, one column per adjustable group.
    let mut b = vec![vec![0.0; na]; n_meas];
    for k in 0..na {
        let column: Vec<f64> = (0..n_meas).map(|i| p_jt[i][k]).collect();
        let solved = cholesky_solve(&a_factor, &column);
        for i in 0..n_meas {
            b[i][k] = solved[i];
        }
    }
    let mut p = p0.clone();
    for u in 0..na {
        for v in 0..na {
            let mut acc = 0.0;
            for i in 0..n_meas {
                acc += p_jt[i][u] * b[i][v];
            }
            p[u][v] -= acc;
        }
    }
    let k_post = quadratic(&jac, &p);
    let c_factor =
        cholesky(&c).ok_or("unfold: the measurement covariance is not positive definite")?;
    let residual: Vec<f64> = y.iter().zip(&f).map(|(a, b)| a - b).collect();
    let data_term = dot(&residual, &cholesky_solve(&c_factor, &residual));
    let prior_term = prior_quadratic(&p0, &x, &x0)
        .ok_or("unfold: the prior covariance is not positive definite")?;
    let chi_square = data_term + prior_term;
    let k_prior0 = quadratic(&prior_jac, &p0);

    // ---- report -------------------------------------------------------------------------------
    let multiplier = crate::uncertainty::normal_multiplier(confidence_level);
    let mut prior_sd_ln = vec![0.0; ngroups];
    let mut posterior_sd_ln = vec![0.0; ngroups];
    let mut resolution = vec![Value::Null; ngroups];
    let mut adjustable_flag = vec![false; ngroups];
    for (a, &g) in adjustable.iter().enumerate() {
        prior_sd_ln[g] = p0[a][a].sqrt();
        posterior_sd_ln[g] = p[a][a].max(0.0).sqrt();
        resolution[g] = finite_or_null(1.0 - p[a][a] / p0[a][a]);
        adjustable_flag[g] = true;
    }
    let mut band_edges: Vec<f64> = input
        .report_bands_eV
        .clone()
        .unwrap_or_else(|| DEFAULT_BAND_EDGES_EV.to_vec());
    if input.report_bands_eV.is_none() {
        band_edges.push(*bounds.last().expect("library bounds"));
    }
    let snapped = snap_bands(&bounds, &band_edges).map_err(UnfoldError::Input)?;
    let mut position = vec![usize::MAX; ngroups];
    for (a, &g) in adjustable.iter().enumerate() {
        position[g] = a;
    }
    let band_members: Vec<(usize, usize)> = snapped
        .windows(2)
        .map(|pair| (pair[0].1, pair[1].1))
        .collect();
    let band_variance = |cov: &[Vec<f64>], flux: &[f64], first: usize, end: usize| -> f64 {
        let members: Vec<usize> = (first..end)
            .filter(|&g| position[g] != usize::MAX)
            .collect();
        let mut acc = 0.0;
        for &g in &members {
            for &h in &members {
                acc += flux[g] * flux[h] * cov[position[g]][position[h]];
            }
        }
        acc
    };
    let mut bands = Vec::new();
    for (index, &(first, end)) in band_members.iter().enumerate() {
        let prior_flux: f64 = phi0[first..end].iter().sum();
        let posterior_flux: f64 = phi[first..end].iter().sum();
        let prior_sd = band_variance(&p0, &phi0, first, end).max(0.0).sqrt();
        let posterior_sd = band_variance(&p, &phi, first, end).max(0.0).sqrt();
        bands.push(json!({
            "requested_lower_eV": snapped[index].0,
            "requested_upper_eV": snapped[index + 1].0,
            "lower_eV": bounds[first],
            "upper_eV": bounds[end],
            "first_group": first,
            "end_group": end,
            "prior_flux": prior_flux,
            "prior_sd": prior_sd,
            "posterior_flux": posterior_flux,
            "posterior_sd": posterior_sd,
            "interval": [posterior_flux - multiplier * posterior_sd, posterior_flux + multiplier * posterior_sd],
        }));
    }
    let nb = band_members.len();
    let mut band_correlation = vec![vec![Value::Null; nb]; nb];
    for u in 0..nb {
        for v in 0..nb {
            let (fu, eu) = band_members[u];
            let (fv, ev) = band_members[v];
            let mut acc = 0.0;
            for g in (fu..eu).filter(|&g| position[g] != usize::MAX) {
                for h in (fv..ev).filter(|&h| position[h] != usize::MAX) {
                    acc += phi[g] * phi[h] * p[position[g]][position[h]];
                }
            }
            let su = band_variance(&p, &phi, fu, eu).sqrt();
            let sv = band_variance(&p, &phi, fv, ev).sqrt();
            band_correlation[u][v] = finite_or_null(acc / (su * sv));
        }
    }
    let mut measurement_records = Vec::new();
    for (i, measurement) in measurements.iter().enumerate() {
        let window: Vec<Value> = WINDOW_LEVELS
            .iter()
            .map(|&level| {
                window_index(&point.s[i], level)
                    .map(|a| json!(bounds[adjustable[a] + 1]))
                    .unwrap_or(Value::Null)
            })
            .collect();
        let prior_variance = prior_c[i][i] + k_prior0[i][i];
        let posterior_residual_variance = c[i][i] - k_post[i][i];
        let mut record = json!({
            "id": measurement.id,
            "measured": measurement.value,
            "sigma": measurement.sigma,
            "model_relative_uncertainty": measurement.model_relative_uncertainty,
            "prior_prediction": prior_point_m[i],
            "posterior_prediction": point.m[i],
            "prior_pull": finite_or_null((y[i] - prior_point_m[i].ln()) / prior_variance.sqrt()),
            "posterior_pull": if posterior_residual_variance > 0.0 {
                finite_or_null(residual[i] / posterior_residual_variance.sqrt())
            } else {
                Value::Null
            },
            "prior_measurement_variance_ln": prior_c[i][i],
            "cross_section_relative_sd": point.c_xs[i][i].max(0.0).sqrt(),
            "covered_rows": point.covered[i],
            "uncovered_rows": point.uncovered[i],
            "response_window_eV": {"e05": window[0], "e50": window[1], "e95": window[2]},
            "jacobian": sparse_row(&jac[i], &adjustable),
            "prior_jacobian": sparse_row(&prior_jac[i], &adjustable),
        });
        match &measurement.kind {
            Kind::Activity {
                foil,
                nuclide,
                step,
            } => {
                record["kind"] = json!("activity");
                record["foil"] = json!(input.foils[*foil].id);
                record["nuclide"] = json!(nuclide);
                record["step"] = json!(step);
                record["unit"] = json!("Bq/g");
            }
            Kind::Rate {
                row,
                target,
                mt,
                product,
            } => {
                let descriptor = view.rows[*row];
                record["kind"] = json!("reaction_rate");
                record["target"] = json!(target);
                record["mt"] = json!(mt);
                record["product"] = json!(product);
                record["library_row"] = json!({
                    "index": row,
                    "target": descriptor.target,
                    "MT": descriptor.mt,
                    "ZAP": descriptor.zap,
                    "LFS": descriptor.lfs,
                    "LMF": descriptor.lmf,
                });
                record["unit"] = json!("per atom per s");
            }
        }
        measurement_records.push(record);
    }
    let correlation = match &input.prior.correlation {
        Correlation::Diagonal => json!({"kind": "diagonal"}),
        Correlation::LethargyExponential { length } => {
            json!({"kind": "lethargy_exponential", "length": length})
        }
    };
    let mut document = json!({
        "format": RESULT_FORMAT,
        "inputs": {
            "problem_sha256": sha256_text(problem_json),
            "measurements_sha256": sha256_text(input_json),
            "library_sha256": library_sha,
            "covariance_sha256": covariance_sha,
        },
        "method": {
            "estimate": "generalized least squares on ln φ (damped Newton with the local model's exact Hessian, in whitened coordinates)",
            "model": "ACTINV solve per foil with P93 flux derivatives; library group cross section per reaction rate",
            "cross_section_covariance": if covariance_ref.is_some() { "MF=33 sidecar, P55 sparse collapse at the accepted spectrum" } else { "not propagated" },
            "confidence_level": confidence_level,
            "normal_multiplier": multiplier,
            "prior": {
                "correlation": correlation,
                "adjustable_groups": na,
                "fixed_groups": ngroups - na,
            },
            "iterations": {
                "max_outer": iterations.max_outer,
                "max_inner": iterations.max_inner,
                "inner_tolerance": iterations.inner_tolerance,
                "outer_tolerance": iterations.outer_tolerance,
            },
        },
        "groups": {
            "lower_eV": &bounds[..ngroups],
            "upper_eV": &bounds[1..],
            "adjustable": adjustable_flag,
            "prior_flux": phi0,
            "posterior_flux": phi,
            "prior_sd_ln": prior_sd_ln,
            "posterior_sd_ln": posterior_sd_ln,
            "resolution": resolution,
        },
        "bands": bands,
        "band_correlation": band_correlation,
        "measurements": measurement_records,
        "measurement_covariance_ln": c,
        "cross_section_excluded_blocks": {
            "prior": prior_excluded,
            "posterior": point.excluded,
        },
        "consistency": {
            "chi_square": chi_square,
            "data_term": data_term,
            "prior_term": prior_term,
            "degrees_of_freedom": n_meas,
            "chi_square_per_degree_of_freedom": chi_square / n_meas as f64,
        },
        "convergence": {
            "outer_iterations": outer_iterations,
            "inner": inner_log,
            "forward_solves": context.solves,
            "modes": point.modes,
        },
    });
    if input.emit_covariance {
        document["posterior_covariance_ln"] = json!({"groups": adjustable, "matrix": p});
    }
    document["wall_time_s"] = json!(started.elapsed().as_secs_f64());
    Ok(document)
}

#[cfg(test)]
#[allow(clippy::needless_range_loop)]
mod tests;
