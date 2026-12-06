//! The handler of each command: what it reads from the job and writes to `out_dir`.

use super::{
    args::*, command::Command, files::*, progress::read_bounded_json, verification_exit, Job,
    Outcome,
};
use actinv_cli::{
    command::{doctor_report, mesh_photon_cells, photon_source_at, write_alara_export},
    decide, evalspread, optimize, resolve_catalog_json, twin, verify_bundle, waste_bounds,
    waste_intrusion, waste_package, waste_uncertainty,
};
use actinv_core::{
    flux::{import_fispact, import_mctal, import_meshtal, import_openmc},
    mesh::{run_mesh, MeshSpec},
    photon::{export_mcnp, export_openmc, export_openmc_mesh},
    spec::Spec,
    study::{self, Study},
};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// The default `--window-rows` of `actinv import-flux openmc`.
const DEFAULT_WINDOW_ROWS: usize = 16_384;

pub(super) fn decide_job(job: &Job) -> Result<Outcome, String> {
    let input = job.write_document("input.json")?;
    let out = job.path("decision.json");
    let doc = decide::run_decide(utf8(&input)?, Some(utf8(&out)?))?;
    let certified = doc["verdict"]["certified"].as_bool().unwrap_or(false);
    let constraints = doc["constraints"].as_array().map_or(0, Vec::len);
    let binding = doc["verdict"]["binding"].as_array().map_or(0, Vec::len);
    // "not certified" is an answer, not a failed check: exit 0
    Ok(Outcome::new(
        "decision.json",
        json!({"certified": certified, "constraints": constraints, "binding": binding}),
        format!(
            "decide: {} — {constraints} constraints, {binding} binding -> {}",
            if certified {
                "certified"
            } else {
                "not certified"
            },
            out.display()
        ),
    ))
}

pub(super) fn optimize_job(job: &Job) -> Result<Outcome, String> {
    let mut document = job.document.clone();
    // a base spec sent inline is written beside the optimizer spec and named relative to it
    if let Some(base) = job.args.get("base_spec").filter(|base| base.is_object()) {
        write_json(&job.path("base_spec.json"), base)?;
        document["base_spec"] = json!("base_spec.json");
    }
    let input = job.path("input.json");
    write_json(&input, &document)?;
    let summary = optimize::run_optimize(utf8(&input)?, Some(utf8(&job.out_dir)?), job.resume())?;
    let result = summary.out_dir.join("optimize_result.json");
    Ok(Outcome::new(
        "optimize_result.json",
        json!({
            "n_evals": summary.n_evals,
            "best_feasible": summary.best_feasible,
            "infeasible": summary.infeasible,
            "wall_s": summary.wall_s,
        }),
        format!(
            "optimize: {} evals, best {} ({}), {:.1} s -> {}",
            summary.n_evals,
            if summary.infeasible {
                "none (infeasible box)".to_string()
            } else {
                format!("eval {}", summary.best_feasible.unwrap_or(0))
            },
            result.display(),
            summary.wall_s,
            summary.out_dir.display(),
        ),
    ))
}

/// `study run` (executed) or `study validate` (schema and scope checks only).
pub(super) fn study_job(job: &Job, execute: bool) -> Result<Outcome, String> {
    let input = job.write_document("input.json")?;
    let text = read_text(&input)?;
    if !execute {
        let study = Study::from_json(&text)?;
        let cases = study.case_ids().len();
        let responses = study.responses.len();
        let summary = json!({"study_id": study.study_id, "cases": cases, "responses": responses});
        write_json(&job.path("study_validate.json"), &summary)?;
        return Ok(Outcome::new(
            "study_validate.json",
            summary,
            format!(
                "ok: {} — {cases} cases, {responses} responses",
                study.study_id
            ),
        ));
    }
    let study = Study::from_json(&resolve_catalog_json(&text)?)?;
    let revocations = arg_str(&job.args, "revocations").map(PathBuf::from);
    let record = study::execute(&study, &input, &job.out_dir, revocations.as_deref())?;
    let cases = record["cases"].as_array().map_or(0, Vec::len);
    Ok(Outcome::new(
        "study_record.json",
        json!({
            "study_id": study.study_id,
            "cases": cases,
            "verdict": record["verdict"],
            "population": record["population"],
        }),
        format!(
            "ok: {} — {cases} cases -> {}",
            study.study_id,
            job.out_dir.display()
        ),
    ))
}

pub(super) fn waste_job(job: &Job) -> Result<Outcome, String> {
    let primary = match job.command {
        Command::WastePackage => "waste_package.json",
        Command::WasteBounds => "waste_bounds.json",
        Command::WasteUncertainty => "waste_uncertainty.json",
        _ => "waste_intrusion_screen.json",
    };
    let input = job.write_document("input.json")?;
    let out = job.path(primary);
    let (input, output) = (utf8(&input)?, Some(utf8(&out)?));
    let doc = match job.command {
        Command::WastePackage => waste_package::run(input, output),
        Command::WasteBounds => waste_bounds::run(input, output),
        Command::WasteUncertainty => waste_uncertainty::run(input, output),
        _ => waste_intrusion::run(input, output),
    }?;
    Ok(Outcome {
        exit: verification_exit(&doc),
        ..Outcome::new(
            primary,
            headline(&doc),
            format!("{}: wrote {}", job.command.name(), out.display()),
        )
    })
}

pub(super) fn mesh_job(job: &Job) -> Result<Outcome, String> {
    let input = job.write_document("input.json")?;
    let spec = MeshSpec::from_json(&resolve_catalog_json(&read_text(&input)?)?)?;
    let out = job.path("mesh.ndjson");
    let summary = run_mesh(&spec, &out)?;
    let message = format!(
        "mesh: {} cells, {} bytes -> {}",
        summary.cells, summary.output_bytes, summary.output
    );
    Ok(Outcome::new(
        "mesh.ndjson",
        serde_json::to_value(&summary).map_err(|e| e.to_string())?,
        message,
    ))
}

pub(super) fn twin_job(job: &Job) -> Result<Outcome, String> {
    let input = job.write_document("input.json")?;
    let out = job.path("twin.json");
    let doc = twin::run(utf8(&input)?, Some(utf8(&out)?))?;
    let cleared = doc["facility"]["cleared"].as_u64().unwrap_or(0);
    let restricted = doc["facility"]["restricted"].as_u64().unwrap_or(0);
    // one binding cell per (response, time) limit, keyed by the limit
    let binding = doc["facility"]["binding_cells"]
        .as_object()
        .map_or(0, Map::len);
    Ok(Outcome {
        exit: verification_exit(&doc),
        ..Outcome::new(
            "twin.json",
            json!({
                "schema": doc["schema"],
                "cells": doc["cells"],
                "cleared": cleared,
                "restricted": restricted,
                "binding_cells": binding,
            }),
            format!(
                "twin: {cleared} of {} cells clear -> {}",
                cleared + restricted,
                out.display()
            ),
        )
    })
}

/// `reverse` (the inverse solution) or `reverse-qualified` (its qualified NDJSON form). The
/// document is the problem; `args.measurements` is the measurements JSON.
pub(super) fn reverse_job(job: &Job, qualified: bool) -> Result<Outcome, String> {
    let problem = job.write_document("input.json")?;
    let problem_text = resolve_catalog_json(&read_text(&problem)?)?;
    let spec = Spec::from_json(&problem_text)?;
    let measurements = match job.args.get("measurements") {
        Some(Value::String(text)) => text.clone(),
        Some(value) if !value.is_null() => value.to_string(),
        _ => return Err("args.measurements is required".into()),
    };
    write_file(&job.path("measurements.json"), &measurements)?;
    if qualified {
        let (doc, summary) =
            actinv_core::reverse::solve_qualified(&spec, &problem_text, &measurements)?;
        let out = job.path("reverse_qualified.ndjson");
        write_file(&out, &doc)?;
        let message = format!(
            "qualified inverse: {} segments, {} measurements, {} forward runs -> {}",
            summary["segments"],
            summary["measurements"],
            summary["forward_runs"],
            out.display()
        );
        return Ok(Outcome::new("reverse_qualified.ndjson", summary, message));
    }
    let result = actinv_core::reverse::solve(
        &spec,
        &problem_text,
        &measurements,
        arg_bool(&job.args, "segments"),
    )?;
    let out = job.path("reverse.json");
    write_json(&out, &result)?;
    Ok(Outcome::new(
        "reverse.json",
        headline(&result),
        format!("wrote {}", out.display()),
    ))
}

pub(super) fn eval_spread_job(job: &Job) -> Result<Outcome, String> {
    let input = job.write_document("input.json")?;
    let out = job.path("eval_spread.json");
    let doc = evalspread::run(utf8(&input)?, Some(utf8(&out)?))?;
    let spread = doc["max_abs_ln_ratio"].as_f64().unwrap_or(0.0);
    Ok(Outcome::new(
        "eval_spread.json",
        json!({
            "n_steps": doc["n_steps"],
            "max_abs_ln_ratio": doc["max_abs_ln_ratio"],
            "suggested_unmodeled_relative": doc["suggested_unmodeled_relative"],
            "skipped_nonpositive_pairs": doc["skipped_nonpositive_pairs"],
            "comparison": doc["comparison"],
        }),
        format!(
            "eval-spread: max |ln ratio| {spread:.3e} over {} steps -> {}",
            doc["n_steps"],
            out.display()
        ),
    ))
}

/// `import-flux FORMAT SOURCE OUT`: no document; `args` hold the format, the source file and the
/// format's options.
pub(super) fn import_flux_job(job: &Job) -> Result<Outcome, String> {
    let args = &job.args;
    let format = required_str(args, "format")?;
    let source = required_str(args, "source")?;
    let out = job.path("flux.ndjson");
    let floor = arg_opt_f64(args, "energy_floor_eV")?;
    let summary = match format {
        "openmc" => import_openmc(
            source,
            &out,
            required_i64(args, "tally")?,
            required_f64(args, "source_rate")?,
            floor,
            arg_opt_u64(args, "window_rows")?.map_or(DEFAULT_WINDOW_ROWS, |rows| rows as usize),
        ),
        "meshtal" => import_meshtal(
            source,
            &out,
            required_u64(args, "tally")?,
            required_f64(args, "source_rate")?,
            floor,
        ),
        "mctal" => import_mctal(
            source,
            &out,
            required_u64(args, "tally")?,
            required_f64(args, "source_rate")?,
            floor,
        ),
        "fispact" => import_fispact(source, required_str(args, "groups")?, &out),
        _ => Err(format!(
            "unsupported import-flux format '{format}'; expected openmc, meshtal, mctal or fispact"
        )),
    }?;
    let message = format!(
        "import-flux {format}: {} cells, {} groups -> {}",
        summary.cells, summary.groups, summary.output
    );
    Ok(Outcome::new(
        "flux.ndjson",
        serde_json::to_value(&summary).map_err(|e| e.to_string())?,
        message,
    ))
}

/// `export-openmc` and `export-mcnp`: the step's photon source from a result file.
pub(super) fn export_photon_job(job: &Job) -> Result<Outcome, String> {
    let input = required_str(&job.args, "input")?;
    let step = step_arg(&job.args)?;
    let text = std::fs::read_to_string(input).map_err(|e| format!("cannot read {input}: {e}"))?;
    let source = photon_source_at(&text, input, step)?;
    let (fragment, name) = if job.command == Command::ExportOpenmc {
        (export_openmc(&source)?, "photon_source_openmc.py")
    } else {
        (export_mcnp(&source)?, "photon_source_mcnp.txt")
    };
    let out = job.path(name);
    write_file(&out, &fragment)?;
    Ok(Outcome::new(
        name,
        json!({"step": step, "total_photons_s": source.total_photons_s}),
        format!("step {step} photon source -> {}", out.display()),
    ))
}

/// `export-openmc-mesh`: the step's photon source of every cell of a mesh result.
pub(super) fn export_mesh_job(job: &Job) -> Result<Outcome, String> {
    let input = required_str(&job.args, "input")?;
    let step = step_arg(&job.args)?;
    let cells = mesh_photon_cells(input, step).map_err(|(_, message)| message)?;
    let fragment = export_openmc_mesh(&cells)?;
    let out = job.path("photon_source_mesh_openmc.py");
    write_file(&out, &fragment)?;
    Ok(Outcome::new(
        "photon_source_mesh_openmc.py",
        json!({"step": step, "cells": cells.len()}),
        format!(
            "step {step} spatial photon source: {} cells -> {}",
            cells.len(),
            out.display()
        ),
    ))
}

/// `export-r2s` and `export-r2s-joint`: the banded or the joint R2S source of a mesh result.
/// `args.input` is the mesh result, and for the joint source `args.mesh_spec` is the mesh spec.
pub(super) fn export_r2s_job(job: &Job) -> Result<Outcome, String> {
    let input = required_str(&job.args, "input")?;
    let step = step_arg(&job.args)?;
    let mesh = std::fs::read(input).map_err(|e| format!("cannot read {input}: {e}"))?;
    let (doc, summary, name, message) = if job.command == Command::ExportR2s {
        let (doc, summary) = actinv_core::r2s::emit_r2s_source(&mesh, step)?;
        let message = format!(
            "step {step} banded r2s source: {} cells, {} partially unbanded",
            summary["cells"], summary["cells_partially_unbanded"]
        );
        (doc, summary, "r2s_source.ndjson", message)
    } else {
        let spec_path = required_str(&job.args, "mesh_spec")?;
        let spec = resolve_catalog_json(&read_text(Path::new(spec_path))?)?;
        let (doc, summary) = actinv_core::r2s::emit_r2s_joint(&mesh, spec.as_bytes(), step)?;
        let message = format!(
            "step {step} joint r2s source: {} cells, sigma_correlated {}",
            summary["cells"], summary["sigma_total_correlated"]
        );
        (doc, summary, "r2s_joint.ndjson", message)
    };
    let out = job.path(name);
    write_file(&out, &doc)?;
    Ok(Outcome::new(
        name,
        summary,
        format!("{message} -> {}", out.display()),
    ))
}

/// `export-source FORMAT R2S_SOURCE`: `args.format` is openmc, mcnp, serpent or alara, `args.input`
/// the R2S source file, and for alara `args.shutdown_t_s` the shutdown time. ALARA writes one file
/// per cell, so it takes the whole of `out_dir`.
pub(super) fn export_source_job(job: &Job) -> Result<Outcome, String> {
    let format = required_str(&job.args, "format")?;
    let input = required_str(&job.args, "input")?;
    let bytes = std::fs::read(input).map_err(|e| format!("cannot read {input}: {e}"))?;
    if format == "alara" {
        let shutdown_t_s = required_f64(&job.args, "shutdown_t_s")?;
        let message =
            write_alara_export(&bytes, shutdown_t_s, &job.out_dir).map_err(failure_message)?;
        let index =
            read_bounded_json(&job.path("actinv-alara-index.json")).unwrap_or_else(|| json!({}));
        return Ok(Outcome::new(
            "actinv-alara-index.json",
            json!({"format": "alara", "step": index["step"], "cooling_s": index["cooling_s"]}),
            message,
        ));
    }
    let (doc, summary) = actinv_core::source_adapter::export_source(format, &bytes)?;
    let name = match format {
        "openmc" => "source_openmc.xml",
        "mcnp" => "source_mcnp.txt",
        _ => "source_serpent.txt",
    };
    let out = job.path(name);
    write_file(&out, &doc)?;
    let message = format!(
        "step {} {} source: {} cells, {} photons/s -> {}",
        summary["step"],
        summary["format"],
        summary["cells"],
        summary["total_photons_s"],
        out.display()
    );
    Ok(Outcome::new(name, summary, message))
}

/// `data verify [BUNDLE] [--output DIR]`: `args.bundle` and `args.output` are optional; the data
/// directory defaults to `$ACTINV_DATA_DIR`, else `./actinv-data`. A bundle that does not verify
/// is a failed check (exit 3) with the reason written.
pub(super) fn data_verify_job(job: &Job) -> Result<Outcome, String> {
    let output = match arg_str(&job.args, "output") {
        Some(dir) => PathBuf::from(dir),
        None => match std::env::var_os("ACTINV_DATA_DIR") {
            Some(value) if !value.is_empty() => PathBuf::from(value),
            _ => PathBuf::from("actinv-data"),
        },
    };
    let out = job.path("data_verify.json");
    match verify_bundle(arg_str(&job.args, "bundle"), &output) {
        Ok(summary) => {
            let doc = serde_json::to_value(&summary).map_err(|e| e.to_string())?;
            write_json(&out, &doc)?;
            Ok(Outcome::new(
                "data_verify.json",
                json!({
                    "verified": true,
                    "bundle": summary.bundle,
                    "catalog_version": summary.catalog_version,
                    "root": summary.root,
                    "files": summary.files.len(),
                }),
                format!(
                    "Verified {} files in {}.",
                    summary.files.len(),
                    summary.root
                ),
            ))
        }
        Err(error) => {
            let summary = json!({"verified": false, "error": error});
            write_json(&out, &summary)?;
            Ok(Outcome {
                exit: 3,
                ..Outcome::new("data_verify.json", summary, error)
            })
        }
    }
}

/// `doctor [PROBLEM]`: the document, when given, is the problem whose input files are checked. A
/// problem found is a failed check (exit 3) with the report written; a problem document that does
/// not parse is an error.
pub(super) fn doctor_job(job: &Job) -> Result<Outcome, String> {
    let problem = if job.document.is_null() {
        None
    } else {
        Some(read_text(&job.write_document("input.json")?)?)
    };
    let report = match &problem {
        Some(text) => doctor_report(Some(&|| Ok(text.clone()))),
        None => doctor_report(None),
    };
    let mut text = report.text;
    let (exit, message) = match report.failure {
        None => (0, text.lines().last().unwrap_or_default().to_string()),
        Some((2, message)) => return Err(message),
        Some((_, message)) => {
            text.push_str(&message);
            text.push('\n');
            (3, message.lines().next().unwrap_or_default().to_string())
        }
    };
    write_file(&job.path("doctor.txt"), &text)?;
    Ok(Outcome {
        exit,
        ..Outcome::new(
            "doctor.txt",
            json!({"ready": exit == 0, "report": text}),
            message,
        )
    })
}

// ---------------------------------------------------------------------------
// Progress
// ---------------------------------------------------------------------------
