//! ACTINV command-line entry point. Run and export commands consume the same result schema
//! used by the Python binding and validation harness.
use crate::{embedded_catalog, embedded_catalog_json, fetch_bundle, verify_bundle};
use actinv_core::{
    flux::{import_fispact, import_mctal, import_meshtal, import_openmc, ImportSummary},
    mesh::{run_mesh, MeshSpec},
    photon::{
        export_mcnp, export_openmc, export_openmc_mesh, mesh_cell_from_source, MeshPhotonCell,
        PhotonSourceOut,
    },
    run::run,
    spec::Spec,
    study::{self, Study},
};
use actinv_data::{
    activation::Projectile,
    builder::{self, BuildOptions, LibraryFormat},
    covariance::{build_covariance as build_covariance_sidecar, CovarianceBuildOptions},
    groups::GroupStructure,
    normalize::NormalizeProfile,
    spallation::SpallationSplice,
};
use std::collections::BTreeMap;

mod build;
mod data;
mod doctor;
mod helpers;
mod photon_export;

pub use self::doctor::{doctor_report, DoctorReport};
pub use self::helpers::Failure;
pub use self::photon_export::{mesh_photon_cells, photon_source_at, write_alara_export};

use self::build::*;
use self::data::*;
use self::doctor::*;
use self::helpers::*;
use self::photon_export::*;

fn study_command(args: &[String]) {
    const STUDY_USAGE: &str = "usage: actinv study validate STUDY.json\n\
                              actinv study build STUDY.json [OUTDIR] [--revocations FILE]\n\
                              actinv study run STUDY.json [OUTDIR] [--revocations FILE]";
    if args.is_empty() {
        die(STUDY_USAGE, 2);
    }
    let sub = args[0].as_str();
    if !matches!(sub, "validate" | "build" | "run") || args.len() < 2 {
        die(STUDY_USAGE, 2);
    }
    let outdir_arg = args
        .get(2)
        .filter(|s| !s.starts_with("--"))
        .map(String::as_str);
    if let Some(outdir) = outdir_arg {
        reject_dash_output("OUTDIR", outdir, "it names a directory");
    }
    let opt_start = if outdir_arg.is_some() { 3 } else { 2 };
    let options = valued_options(&args[opt_start..]);
    reject_unknown(&options, &["--revocations"]);
    let study_path = std::path::Path::new(&args[1]);
    let revocations = options.get("--revocations").map(std::path::PathBuf::from);
    // schema/scope validation never touches the filesystem; catalog
    // resolution (which requires installed artifacts) applies to build/run
    let text = &read(&args[1]);
    let study = if sub == "validate" {
        Study::from_json(text)
    } else {
        Study::from_json(&crate::resolve_catalog_json(text).unwrap_or_else(|e| die(e, 2)))
    }
    .unwrap_or_else(|e| die(e, 2));
    match sub {
        "validate" => println!(
            "ok: {} — {} cases, {} responses",
            study.study_id,
            study.case_ids().len(),
            study.responses.len()
        ),
        "build" | "run" => {
            let outdir = study::outdir_for(study_path, outdir_arg);
            let result = if sub == "build" {
                study::build(&study, study_path, &outdir, revocations.as_deref())
            } else {
                study::execute(&study, study_path, &outdir, revocations.as_deref())
            }
            .unwrap_or_else(|e| die(e, 1));
            let n = result["cases"]
                .as_array()
                .map(Vec::len)
                .or_else(|| result["n_cases"].as_u64().map(|n| n as usize))
                .or_else(|| {
                    result["population"]["declared"]
                        .as_u64()
                        .map(|n| n as usize)
                })
                .unwrap_or(0);
            println!(
                "ok: {} — {} cases -> {}",
                study.study_id,
                n,
                outdir.display()
            );
        }
        _ => die(STUDY_USAGE, 2),
    }
}

/// Run the command-line interface with an explicit argv vector.
///
/// The standalone binary supplies `std::env::args()`. Python console scripts must instead supply `sys.argv`, because
/// Python's process argv also contains the interpreter and wrapper path.
pub fn main_from(a: Vec<String>) {
    if a.len() < 2 {
        die(crate::help::LANDING, 2);
    }
    if a[1] == "help" {
        if a.len() > 3 {
            die(crate::help::usage("help"), 2);
        }
        match a.get(2) {
            None => println!("{}", crate::help::LANDING),
            Some(name) => match crate::help::page(name) {
                Some(text) => println!("{text}"),
                None => die(crate::help::unknown(name), 2),
            },
        }
        return;
    }
    // --help anywhere after the command shows that command's page; it is never a file name
    if a[2..]
        .iter()
        .any(|arg| matches!(arg.as_str(), "--help" | "-h"))
    {
        match crate::help::page(&a[1]) {
            Some(text) => println!("{text}"),
            None => die(crate::help::unknown(&a[1]), 2),
        }
        return;
    }
    if let Some(line) = version_request(&a[2..]) {
        println!("{line}");
        return;
    }
    match a[1].as_str() {
        "waste" => {
            // no waste command takes a flag: a mistyped one must not become a file name
            reject_dashed("waste", &a[2..], &[]);
            if a.get(2).is_some_and(|arg| arg == "composition") {
                if a.get(3).is_some_and(|arg| arg == "solve") {
                    if a.len() < 5 || a.len() > 6 {
                        die(
                            "usage: actinv waste composition solve SPEC.json [OUT.json]",
                            2,
                        );
                    }
                    guard_out(output_file(a.get(5).map(String::as_str)), &[a[4].as_str()]);
                    crate::waste_composition_solve::run(
                        &a[4],
                        output_file(a.get(5).map(String::as_str)),
                    )
                    .unwrap_or_else(|e| die(e, 1));
                } else {
                    if a.len() < 4 || a.len() > 5 {
                        die(
                            "usage: actinv waste composition COMPOSITION.json [OUT.json]",
                            2,
                        );
                    }
                    guard_out(output_file(a.get(4).map(String::as_str)), &[a[3].as_str()]);
                    crate::waste_composition::run(&a[3], output_file(a.get(4).map(String::as_str)))
                        .unwrap_or_else(|e| die(e, 1));
                }
            } else if a.get(2).is_some_and(|arg| arg == "intrusion-screen") {
                if a.len() < 4 || a.len() > 5 {
                    die(
                        "usage: actinv waste intrusion-screen SPEC.json [OUT.json]",
                        2,
                    );
                }
                guard_out(output_file(a.get(4).map(String::as_str)), &[a[3].as_str()]);
                crate::waste_intrusion::run(&a[3], output_file(a.get(4).map(String::as_str)))
                    .unwrap_or_else(|e| die(e, 1));
            } else if a.get(2).is_some_and(|arg| arg == "uncertainty") {
                if a.len() < 4 || a.len() > 5 {
                    die("usage: actinv waste uncertainty SPEC.json [OUT.json]", 2);
                }
                guard_out(output_file(a.get(4).map(String::as_str)), &[a[3].as_str()]);
                crate::waste_uncertainty::run(&a[3], output_file(a.get(4).map(String::as_str)))
                    .unwrap_or_else(|e| die(e, 1));
            } else if a.get(2).is_some_and(|arg| arg == "package") {
                if a.len() < 4 || a.len() > 5 {
                    die("usage: actinv waste package SPEC.json [OUT.json]", 2);
                }
                guard_out(output_file(a.get(4).map(String::as_str)), &[a[3].as_str()]);
                crate::waste_package::run(&a[3], output_file(a.get(4).map(String::as_str)))
                    .unwrap_or_else(|e| die(e, 1));
            } else if a.get(2).is_some_and(|arg| arg == "bounds") {
                if a.len() < 4 || a.len() > 5 {
                    die("usage: actinv waste bounds BOUNDS.json [OUT.json]", 2);
                }
                guard_out(output_file(a.get(4).map(String::as_str)), &[a[3].as_str()]);
                crate::waste_bounds::run(&a[3], output_file(a.get(4).map(String::as_str)))
                    .unwrap_or_else(|e| die(e, 1));
            } else if a.get(2).is_some_and(|arg| arg == "budget")
                && a.get(3).is_some_and(|arg| arg == "uncertainty")
            {
                if a.len() < 5 || a.len() > 6 {
                    die(
                        "usage: actinv waste budget uncertainty SPEC.json [OUT.json]",
                        2,
                    );
                }
                guard_out(output_file(a.get(5).map(String::as_str)), &[a[4].as_str()]);
                let doc = crate::waste_budget_uncertainty::run(
                    &a[4],
                    output_file(a.get(5).map(String::as_str)),
                )
                .unwrap_or_else(|e| die(e, 1));
                let code = crate::waste_budget_uncertainty::exit_code(&doc);
                if code != 0 {
                    eprintln!("waste budget uncertainty: verification failed");
                    std::process::exit(code);
                }
            } else if a.get(2).is_some_and(|arg| arg == "budget") {
                if a.len() < 4 || a.len() > 5 {
                    die("usage: actinv waste budget BUDGET.json [OUT.json]", 2);
                }
                guard_out(output_file(a.get(4).map(String::as_str)), &[a[3].as_str()]);
                let doc =
                    crate::waste_budget::run(&a[3], output_file(a.get(4).map(String::as_str)))
                        .unwrap_or_else(|e| die(e, 1));
                let code = crate::waste_budget::exit_code(&doc);
                if code != 0 {
                    eprintln!("waste budget: verification failed");
                    std::process::exit(code);
                }
            } else {
                if a.len() < 3 || a.len() > 4 {
                    die("usage: actinv waste WASTE.json [OUT.json]", 2);
                }
                guard_out(output_file(a.get(3).map(String::as_str)), &[a[2].as_str()]);
                crate::waste::run(&a[2], output_file(a.get(3).map(String::as_str)))
                    .unwrap_or_else(|e| die(e, 1));
            }
        }
        "inspect" => {
            // every other argument is a candidate input; the one after --out is the output
            if let Some((out, inputs)) = crate::inspect::output_and_inputs(&a[2..]) {
                let inputs: Vec<&str> = inputs.iter().map(String::as_str).collect();
                guard_out(Some(out.as_str()), &inputs);
            }
            match crate::inspect::run(&a[2..]) {
                Ok(()) => {}
                Err(crate::inspect::InspectError::Usage(message)) => die(message, 2),
                Err(crate::inspect::InspectError::Failure(message)) => die(message, 1),
            }
        }
        "report" => match crate::report::run(&a[2..]) {
            Ok(()) => {}
            Err(crate::report::ReportError::Usage(message)) => die(message, 2),
            Err(crate::report::ReportError::Failure(message)) => die(message, 1),
        },
        "new" => {
            let (out, data_dir, library) =
                match crate::workflow::parse_new_args(&a[2..]).unwrap_or_else(|e| die(e, 2)) {
                    crate::workflow::NewRequest::List => {
                        println!(
                            "{}",
                            crate::workflow::new_list().unwrap_or_else(|e| die(e, 1))
                        );
                        return;
                    }
                    crate::workflow::NewRequest::Problem {
                        out,
                        data_dir,
                        library,
                    } => (out, data_dir, library),
                };
            let root = data_dir.as_deref().unwrap_or("actinv-data");
            let spec = match &library {
                None => crate::workflow::new_example(std::path::Path::new(root)),
                Some(l) => crate::workflow::new_problem(
                    std::path::Path::new(root),
                    &l.material,
                    &l.source,
                    l.flux,
                    &l.irradiate,
                ),
            }
            .unwrap_or_else(|e| die(e, 2));
            if out == "-" {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&spec).expect("example serialization")
                );
                return;
            }
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&out)
                .unwrap_or_else(|e| {
                    die(
                        format!("Cannot create {out}: {e}; choose a new filename"),
                        2,
                    )
                });
            use std::io::Write;
            writeln!(
                file,
                "{}",
                serde_json::to_string_pretty(&spec).expect("example serialization")
            )
            .unwrap_or_else(|e| die(e, 1));
            match &library {
                None => eprintln!(
                    "Wrote {out}: iron, 5 minutes at the FNS 14 MeV neutron source, then 20 cooling steps."
                ),
                Some(l) => {
                    let material = actinv_core::presets::material(&l.material)
                        .map(|m| m.name)
                        .unwrap_or_else(|_| l.material.clone());
                    let shape = actinv_core::presets::SpectrumShape::from_id(&l.source)
                        .map(|s| s.label())
                        .unwrap_or("");
                    eprintln!(
                        "Wrote {out}: {material}, {shape} at {:e} /cm\u{b2}/s for {}, then cooling to 10 y. Edit the schedule before running if it is not yours.",
                        l.flux,
                        l.irradiate.trim()
                    );
                }
            }
            let data = match data_dir.as_deref() {
                Some(dir) => Ok(std::path::PathBuf::from(dir)),
                None => crate::data_root(),
            };
            let catalog = embedded_catalog().unwrap_or_else(|e| die(e, 1));
            match data.map(|root| standard_data(&catalog, &root)) {
                Ok(status) if status.missing.is_empty() => eprintln!(
                    "Data: installed in {}.\nNext: actinv run {out} result.json",
                    status.dir.display(),
                ),
                Ok(status) => eprintln!(
                    "Data: not installed in {}.\nNext: {}, then actinv run {out} result.json",
                    status.dir.display(),
                    fetch_hint(data_dir.as_deref()),
                ),
                Err(e) => eprintln!("Data: {e}"),
            }
        }
        "doctor" => {
            reject_dashed("doctor", &a[2..], &[]);
            if a.len() > 3 {
                die(crate::help::usage("doctor"), 2);
            }
            doctor(a.get(2).map(String::as_str));
        }
        "--version" | "-V" if a.len() == 2 => println!("actinv {}", env!("CARGO_PKG_VERSION")),
        "--help" | "-h" if a.len() == 2 => println!("{}", crate::help::LANDING),
        "build-covariance" => build_covariance(&a[2..]),
        "build-damage" => build_damage(&a[2..]),
        "build-library" => build_library(&a[2..]),
        "build-pointwise" => build_pointwise(&a[2..]),
        "build-shielding" => build_shielding(&a[2..]),
        "data" => data_command(&a[2..]),
        "import-fispact" => {
            let cli = crate::fispact_import::parse_cli(&a[2..]).unwrap_or_else(|e| die(e, 2));
            println!(
                "{}",
                crate::fispact_import::run(&cli).unwrap_or_else(|e| die(e, 1))
            );
        }
        "import-flux" => {
            let summary = import_flux(&a[2..]);
            println!(
                "{}",
                serde_json::to_string_pretty(&summary).expect("serialise import summary")
            );
        }
        "reverse" => {
            reject_dashed("reverse", &a[2..], &["--segments"]);
            let mut args = a[2..].iter().filter(|arg| arg.as_str() != "--segments");
            let (Some(problem), Some(measurements)) = (args.next(), args.next()) else {
                die(
                    "usage: actinv reverse PROBLEM.json MEASUREMENTS.json [OUT.json] [--segments]",
                    2,
                );
            };
            let out = output_file(args.next().map(String::as_str));
            if args.next().is_some() {
                die(
                    "usage: actinv reverse PROBLEM.json MEASUREMENTS.json [OUT.json] [--segments]",
                    2,
                );
            }
            let segments = a[2..].iter().any(|arg| arg == "--segments");
            guard_out(out, &[problem.as_str(), measurements.as_str()]);
            let problem_text =
                crate::resolve_catalog_json(&read(problem)).unwrap_or_else(|e| die(e, 2));
            let spec = Spec::from_json(&problem_text).unwrap_or_else(|e| die(e, 2));
            let measurements_text = read(measurements);
            let result =
                actinv_core::reverse::solve(&spec, &problem_text, &measurements_text, segments)
                    .unwrap_or_else(|e| die(e, 1));
            let text = serde_json::to_string_pretty(&result).expect("serialise reverse result");
            match out {
                Some(path) => {
                    std::fs::write(path, format!("{text}\n"))
                        .unwrap_or_else(|e| die(format!("Cannot write {path}: {e}"), 1));
                    println!("wrote {path}");
                }
                None => println!("{text}"),
            }
        }
        "reverse-qualified" => {
            reject_dashed("reverse-qualified", &a[2..], &[]);
            const RQ_USAGE: &str =
                "usage: actinv reverse-qualified PROBLEM.json MEASUREMENTS.json OUT.ndjson";
            let positional: Vec<&String> = a[2..].iter().filter(|x| !x.starts_with("--")).collect();
            if positional.len() != 3 || a.len() - 2 != positional.len() {
                die(RQ_USAGE, 2);
            }
            guard_out(
                Some(positional[2].as_str()),
                &[positional[0].as_str(), positional[1].as_str()],
            );
            let problem_text =
                crate::resolve_catalog_json(&read(positional[0])).unwrap_or_else(|e| die(e, 2));
            let spec = Spec::from_json(&problem_text).unwrap_or_else(|e| die(e, 2));
            let measurements_text = read(positional[1]);
            let (doc, summary) =
                actinv_core::reverse::solve_qualified(&spec, &problem_text, &measurements_text)
                    .unwrap_or_else(|e| die(e, 1));
            write_output(positional[2], doc).unwrap_or_else(|e| die(e, 1));
            eprintln!(
                "qualified inverse: {} segments, {} measurements, {} forward runs -> {}",
                summary["segments"],
                summary["measurements"],
                summary["forward_runs"],
                positional[2]
            );
        }
        "unfold" => {
            reject_dashed("unfold", &a[2..], &[]);
            const UNFOLD_USAGE: &str =
                "usage: actinv unfold PROBLEM.json MEASUREMENTS.json [OUT.json]";
            let positional: Vec<&String> = a[2..].iter().filter(|x| !x.starts_with("--")).collect();
            if !(2..=3).contains(&positional.len()) || a.len() - 2 != positional.len() {
                die(UNFOLD_USAGE, 2);
            }
            let out = positional.get(2).map(|s| s.as_str()).filter(|s| *s != "-");
            guard_out(out, &[positional[0].as_str(), positional[1].as_str()]);
            let problem_text =
                crate::resolve_catalog_json(&read(positional[0])).unwrap_or_else(|e| die(e, 2));
            let spec = Spec::from_json(&problem_text).unwrap_or_else(|e| die(e, 2));
            let measurements_text = read(positional[1]);
            let document = actinv_core::unfold::unfold(&spec, &problem_text, &measurements_text)
                .unwrap_or_else(|e| match e {
                    actinv_core::unfold::UnfoldError::Input(message) => die(message, 2),
                    actinv_core::unfold::UnfoldError::Failed(message) => die(message, 1),
                });
            let text = serde_json::to_string_pretty(&document).expect("serialise unfold result");
            match out {
                Some(path) => {
                    std::fs::write(path, format!("{text}\n"))
                        .unwrap_or_else(|e| die(format!("Cannot write {path}: {e}"), 1));
                    eprintln!(
                        "unfold: {} measurements, {} forward solves, chi-square {:.3} on {} -> {path}",
                        document["consistency"]["degrees_of_freedom"],
                        document["convergence"]["forward_solves"],
                        document["consistency"]["chi_square"].as_f64().unwrap_or(f64::NAN),
                        document["consistency"]["degrees_of_freedom"],
                    );
                }
                None => println!("{text}"),
            }
        }
        "optimize" => {
            reject_dashed("optimize", &a[2..], &["--resume"]);
            const OPT_USAGE: &str = "usage: actinv optimize OPTSPEC.json [OUTDIR] [--resume]";
            let resume = a.iter().any(|x| x == "--resume");
            let positional: Vec<&String> =
                a[2..].iter().filter(|x| x.as_str() != "--resume").collect();
            if positional.iter().any(|x| x.starts_with("--"))
                || positional.is_empty()
                || positional.len() > 2
            {
                die(OPT_USAGE, 2);
            }
            if let Some(outdir) = positional.get(1) {
                reject_dash_output("OUTDIR", outdir, "it names a directory");
            }
            let summary = crate::optimize::run_optimize(
                positional[0],
                positional.get(1).map(|s| s.as_str()),
                resume,
            )
            .unwrap_or_else(|e| die(e, 1));
            println!(
                "optimize: {} evals, best {} ({}), {:.1} s -> {}",
                summary.n_evals,
                if summary.infeasible {
                    "none (infeasible box)".to_owned()
                } else {
                    format!("eval {}", summary.best_feasible.unwrap_or(0))
                },
                summary.out_dir.join("optimize_result.json").display(),
                summary.wall_s,
                summary.out_dir.display(),
            );
        }
        "assimilate" => {
            if a.len() < 3 {
                die(
                    "usage: actinv assimilate --result RUN.json --assay ASSAY.json [--out OUT.json] [--emit-result UPDATED.json]\nFold an assay into certified response bands (log-Gaussian update with an emitted Kalman gain and a consistency verdict). The assay may carry scalar fields (response/value/standard_uncertainty), `entries: [{response,value,standard_uncertainty}]` — a multi-nuclide count fusing every line at its shared time_s — or `mixture: [{response,coefficient}]` with a scalar `value` — a linear-combination measurement (dose-rate, gross activity) fused jointly via a Kalman H-row update with the induced correlation matrix emitted.\n--emit-result writes the full run result with the fused bands replaced by posteriors — chainable into decide/clearance/another assimilate.",
                    2,
                );
            }
            let options = valued_options_with(&a[2..], &[("--output", "--out")]);
            reject_unknown(&options, &["--result", "--assay", "--out", "--emit-result"]);
            let result = required_option(&options, "--result");
            let assay = required_option(&options, "--assay");
            let out = options.get("--out").copied();
            let emit = options.get("--emit-result").copied();
            // standard output holds one stream: the summary moves to standard error when it is the
            // updated result that goes there
            if out == Some("-") && emit == Some("-") {
                die(
                    "--out and --emit-result cannot both be '-' (standard output)",
                    2,
                );
            }
            let emit_to_stdout = emit == Some("-");
            let out = output_file(out);
            guard_out(out, &[result, assay]);
            guard_out(emit, &[result, assay]);
            if let (Some(o), Some(e)) = (out, emit) {
                guard_out(Some(e), &[o]);
            }
            let summary = crate::assimilate::run(result, assay, out, emit)
                .unwrap_or_else(|error| die(error, 1));
            let text = if out.is_none() {
                serde_json::to_string_pretty(&summary).expect("serialise assimilate summary")
            } else {
                serde_json::to_string(&summary).unwrap()
            };
            if emit_to_stdout {
                eprintln!("{text}");
            } else {
                println!("{text}");
            }
        }
        "eval-spread" => {
            reject_dashed("eval-spread", &a[2..], &[]);
            if a.len() < 3 || a.len() > 4 {
                die(
                    "usage: actinv eval-spread SPEC.json [OUT.json]\nSolve the spec under both decay primacies and report the per-quantity spread in log space.\nRequires decay.fallback naming the alternate evaluation; emits actinv-eval-spread-1.",
                    2,
                );
            }
            let summary = crate::evalspread::run(&a[2], output_file(a.get(3).map(String::as_str)))
                .unwrap_or_else(|e| die(e, 1));
            println!("{}", serde_json::to_string(&summary).unwrap());
        }
        "surrogate" => {
            reject_dashed("surrogate", &a[2..], &[]);
            const SUR_USAGE: &str = "usage: actinv surrogate fit SURSPEC.json [OUTDIR]\n       \
                 actinv surrogate eval ARTIFACT.json X.json [OUT.json]";
            let positional: Vec<&String> = a[2..].iter().filter(|x| !x.starts_with("--")).collect();
            if positional.is_empty() || positional.len() != a.len() - 2 {
                die(SUR_USAGE, 2);
            }
            match positional[0].as_str() {
                "fit" if positional.len() == 2 || positional.len() == 3 => {
                    if let Some(outdir) = positional.get(2) {
                        reject_dash_output("OUTDIR", outdir, "it names a directory");
                    }
                    // fit writes OUTDIR/surrogate.json (OUTDIR defaults to the cwd)
                    let artifact =
                        std::path::Path::new(positional.get(2).map_or(".", |s| s.as_str()))
                            .join("surrogate.json");
                    guard_out(artifact.to_str(), &[positional[1].as_str()]);
                    let summary = crate::surrogate::run_fit(
                        positional[1],
                        positional.get(2).map(|s| s.as_str()),
                    )
                    .unwrap_or_else(|e| die(e, 1));
                    println!(
                        "surrogate fit: {} nodes, r_max [{}] -> {}",
                        summary["n_nodes"],
                        summary["r_max"]
                            .as_array()
                            .map(|a| a
                                .iter()
                                .map(|v| format!("{:.3e}", v.as_f64().unwrap_or(0.0)))
                                .collect::<Vec<_>>()
                                .join(", "))
                            .unwrap_or_default(),
                        summary["out"].as_str().unwrap_or("?"),
                    );
                }
                "eval" if positional.len() == 3 || positional.len() == 4 => {
                    let target = output_file(positional.get(3).map(|s| s.as_str()));
                    guard_out(target, &[positional[1].as_str(), positional[2].as_str()]);
                    let out = crate::surrogate::run_eval(positional[1], positional[2], target)
                        .unwrap_or_else(|e| die(e, 1));
                    match target {
                        None => println!("{}", serde_json::to_string_pretty(&out).unwrap()),
                        Some(path) => println!("surrogate eval -> {path}"),
                    }
                }
                _ => die(SUR_USAGE, 2),
            }
        }
        "budget" => {
            const BUDGET_USAGE: &str = "usage: actinv budget BUDGET.json [OUT.json] [--no-verify]";
            let mut verify = true;
            let mut positional = Vec::new();
            for x in &a[2..] {
                match x.as_str() {
                    "--no-verify" => verify = false,
                    f if f.starts_with("--") => die(
                        format!(
                            "unknown budget flag {f}{}",
                            crate::flags::did_you_mean(f, &["--no-verify"])
                        ),
                        2,
                    ),
                    p => positional.push(p),
                }
            }
            if positional.is_empty() || positional.len() > 2 {
                die(BUDGET_USAGE, 2);
            }
            let target = output_file(positional.get(1).copied());
            guard_out(target, &[positional[0]]);
            let doc = crate::budget::run_budget(positional[0], target, verify)
                .unwrap_or_else(|e| die(e, 1));
            if let Some(out) = target {
                eprintln!(
                    "budget: {} element solves, {} targets, verification {} (max rel dev {}) -> {}",
                    doc["element_solves"].as_array().map_or(0, Vec::len),
                    doc["targets"].as_array().map_or(0, Vec::len),
                    if doc["verification"]["skipped"] == true {
                        "skipped"
                    } else if doc["verification"]["verified"] == true {
                        "passed"
                    } else {
                        "FAILED"
                    },
                    doc["verification"]["max_rel_dev"],
                    out
                );
            }
            if doc["verification"]["skipped"] != true && doc["verification"]["verified"] != true {
                std::process::exit(3);
            }
        }
        "impurities" => {
            const IMPURITIES_USAGE: &str =
                "usage: actinv impurities SPEC.json [OUT.json] [--no-verify]";
            let mut verify = true;
            let mut positional = Vec::new();
            for x in &a[2..] {
                match x.as_str() {
                    "--no-verify" => verify = false,
                    f if f.starts_with("--") => die(
                        format!(
                            "unknown impurities flag {f}{}",
                            crate::flags::did_you_mean(f, &["--no-verify"])
                        ),
                        2,
                    ),
                    p => positional.push(p),
                }
            }
            if positional.is_empty() || positional.len() > 2 {
                die(IMPURITIES_USAGE, 2);
            }
            let target = output_file(positional.get(1).copied());
            guard_out(target, &[positional[0]]);
            let doc = crate::impurities::run_impurities(positional[0], target, verify)
                .unwrap_or_else(|e| die(e, 1));
            if let Some(out) = target {
                eprintln!("{}", crate::impurities::summary_line(&doc, out));
            }
            if doc["verification"]["skipped"] != true && doc["verification"]["verified"] != true {
                std::process::exit(3);
            }
        }
        "decide" => {
            reject_dashed("decide", &a[2..], &[]);
            const DECIDE_USAGE: &str = "usage: actinv decide DECISION.json [OUT.json]";
            let positional: Vec<&String> = a[2..].iter().filter(|x| !x.starts_with("--")).collect();
            if positional.is_empty() || positional.len() > 2 || positional.len() != a.len() - 2 {
                die(DECIDE_USAGE, 2);
            }
            let target = output_file(positional.get(1).map(|s| s.as_str()));
            guard_out(target, &[positional[0].as_str()]);
            let doc =
                crate::decide::run_decide(positional[0], target).unwrap_or_else(|e| die(e, 1));
            if let Some(out) = target {
                let certified = doc["verdict"]["certified"].as_bool().unwrap_or(false);
                eprintln!(
                    "decide: {} — {} constraints, {} binding -> {}",
                    if certified {
                        "certified"
                    } else {
                        "not certified"
                    },
                    doc["constraints"].as_array().map_or(0, Vec::len),
                    doc["verdict"]["binding"].as_array().map_or(0, Vec::len),
                    out
                );
            }
        }
        "mesh" => {
            reject_dashed("mesh", &a[2..], &[]);
            if a.len() != 4 {
                die(crate::help::usage(&a[1]), 2);
            }
            let spec = MeshSpec::from_json(
                &crate::resolve_catalog_json(&read(&a[2])).unwrap_or_else(|e| die(e, 2)),
            )
            .unwrap_or_else(|error| die(error, 2));
            reject_dash_output(
                "OUT",
                &a[3],
                "the mesh result is a file and its summary is printed",
            );
            let summary = run_mesh(&spec, &a[3]).unwrap_or_else(|error| die(error, 1));
            println!(
                "{}",
                serde_json::to_string_pretty(&summary).expect("serialise mesh summary")
            );
        }
        "twin" => {
            reject_dashed("twin", &a[2..], &[]);
            if a.len() < 3 || a.len() > 4 {
                die(
                    "usage: actinv twin TWINSPEC.json [OUT.json]\nEvaluate declared clearance limits against per-cell certified bands from an `actinv mesh` output.",
                    2,
                );
            }
            let target = output_file(a.get(3).map(String::as_str));
            let summary = crate::twin::run(&a[2], target).unwrap_or_else(|error| die(error, 1));
            if target.is_none() {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&summary).expect("serialise twin summary")
                );
            } else {
                println!("{}", serde_json::to_string(&summary).unwrap());
            }
        }
        "maintenance" => {
            reject_dashed("maintenance", &a[2..], &[]);
            if a.len() < 3 || a.len() > 4 {
                die(crate::help::usage(&a[1]), 2);
            }
            // An invalid plan or dose rate is bad input (2); only a failed write is 1.
            let result =
                crate::maintenance::evaluate_file(&a[2]).unwrap_or_else(|error| die(error, 2));
            if let Some(path) = output_file(a.get(3).map(String::as_str)) {
                crate::maintenance::write(&result, path).unwrap_or_else(|error| die(error, 1));
            } else {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&result).expect("serialise maintenance result")
                );
            }
        }
        "study" => {
            study_command(&a[2..]);
        }
        "worker" => {
            if a.len() > 2 {
                die(
                    "usage: actinv worker\nServe actinv-worker-request-1 JSON lines on stdin; one actinv-worker-response-1 line per request on stdout.",
                    2,
                );
            }
            std::process::exit(crate::worker::serve());
        }
        "validate" | "run" => {
            if a.len() < 3 {
                die(crate::help::usage(&a[1]), 2);
            }
            if let Some(option) = a
                .get(3)
                .filter(|arg| a[1] == "run" && arg.starts_with('-') && arg.as_str() != "-")
            {
                die(
                    format!("unknown run option {option}\n{}", crate::help::usage("run")),
                    2,
                );
            }
            let profile = std::env::var_os("ACTINV_P14_PROFILE").is_some();
            let command_started = profile.then(std::time::Instant::now);
            let spec_started = profile.then(std::time::Instant::now);
            // Problem-file errors name the file, so the user knows where to look.
            let source = if a[2] == "-" {
                "<stdin>"
            } else {
                a[2].as_str()
            };
            let in_problem =
                |e: String| format!("{source}: {}", e.strip_prefix("spec: ").unwrap_or(&e));
            let spec = Spec::from_json(
                &crate::resolve_catalog_json(&read(&a[2]))
                    .unwrap_or_else(|e| die(in_problem(e), 2)),
            )
            .unwrap_or_else(|e| die(in_problem(e), 2));
            let spec_read_parse_ms = spec_started
                .map(|started| started.elapsed().as_secs_f64() * 1e3)
                .unwrap_or(0.0);
            if a[1] == "validate" {
                let level = a.get(3).map(String::as_str).unwrap_or("--schema");
                if a.len() > 4 || !matches!(level, "--schema" | "--files" | "--hashes") {
                    die(crate::help::usage("validate"), 2);
                }
                if level != "--schema" {
                    crate::workflow::check_files(&spec, level == "--hashes")
                        .unwrap_or_else(|e| die(e, 1));
                }
                println!(
                    "ok ({level}): {} — {} groups, {} steps",
                    spec.spec,
                    spec.spectrum.flux_per_group.len(),
                    spec.schedule.len()
                );
                return;
            }
            if a.len() > 4 {
                die(crate::help::usage("run"), 2);
            }
            guard_out(a.get(3).map(String::as_str), &[a[2].as_str()]);
            // a person at a terminal is told what the silence is; scripts and pipes are not
            let attended = {
                use std::io::IsTerminal;
                std::io::stderr().is_terminal()
            };
            if attended {
                eprintln!(
                    "Solving {} steps. A first run with new data also prepares a cache, so it takes longer.",
                    spec.schedule.len()
                );
            }
            let r = run(&spec, "cli").unwrap_or_else(|e| die(e, 1));
            // the result stays as computed; an unconverged power step is flagged on stderr only
            for step in &r.steps {
                if let Some(power) = step.power.as_ref().filter(|power| !power.converged) {
                    eprintln!(
                        "warning: power-driven step {} did not converge: power drift {:.3e} \
                         exceeds the tolerance {:.3e} at the cap of {} sub-intervals; raise \
                         kerma.max_substeps or loosen kerma.power_tolerance (power.converged is \
                         false in the result)",
                        step.step, power.max_power_drift, power.tolerance, power.max_substeps
                    );
                }
            }
            // Profiled runs keep serialization and writing apart, as P14 measures them. Otherwise
            // the result streams to its destination: a result with many bands can run to
            // gigabytes, and one string of it would double the run's peak memory.
            let serialization_started = profile.then(std::time::Instant::now);
            let js = profile.then(|| serde_json::to_string_pretty(&r).expect("serialise result"));
            let serialization_ms = serialization_started
                .map(|started| started.elapsed().as_secs_f64() * 1e3)
                .unwrap_or(0.0);
            let output_started = profile.then(std::time::Instant::now);
            if a.len() > 3 && a[3] != "-" {
                let written = match &js {
                    Some(js) => std::fs::write(&a[3], js),
                    None => write_json_pretty(&a[3], &r),
                };
                written.unwrap_or_else(|e| die(format!("cannot write {}: {e}", a[3]), 1));
                eprintln!(
                    "{} steps, {} of {} states, {:.1} ms -> {}",
                    r.steps.len(),
                    r.pruned_states,
                    r.total_states,
                    r.ms,
                    a[3]
                );
                if attended {
                    eprintln!("Next: actinv report {}", a[3]);
                }
            } else {
                match &js {
                    Some(js) => println!("{js}"),
                    None => {
                        let stdout = std::io::stdout();
                        let mut out = std::io::BufWriter::new(stdout.lock());
                        serde_json::to_writer_pretty(&mut out, &r)
                            .map_err(std::io::Error::from)
                            .and_then(|()| std::io::Write::write_all(&mut out, b"\n"))
                            .and_then(|()| std::io::Write::flush(&mut out))
                            .unwrap_or_else(|e| die(format!("cannot write the result: {e}"), 1));
                    }
                }
            }
            if profile {
                let output_write_ms = output_started
                    .expect("profiled output has a start time")
                    .elapsed()
                    .as_secs_f64()
                    * 1e3;
                let total_cli_ms = command_started
                    .expect("profiled command has a start time")
                    .elapsed()
                    .as_secs_f64()
                    * 1e3;
                eprintln!(
                    "ACTINV_P14_CLI_PROFILE {}",
                    serde_json::json!({
                        "schema": "actinv-p14-cli-profile-1",
                        "spec_read_parse_ms": spec_read_parse_ms,
                        "serialization_ms": serialization_ms,
                        "output_write_ms": output_write_ms,
                        "total_cli_ms": total_cli_ms,
                    })
                );
            }
        }
        "export-openmc" | "export-mcnp" => {
            if a.len() != 5 {
                die(crate::help::usage(&a[1]), 2);
            }
            let source = selected_source(&a[2], &a[3]);
            let fragment = if a[1] == "export-openmc" {
                export_openmc(&source)
            } else {
                export_mcnp(&source)
            }
            .unwrap_or_else(|e| die(e, 1));
            write_output(&a[4], fragment).unwrap_or_else(|e| die(e, 1));
            eprintln!("step {} photon source -> {}", a[3], a[4]);
        }
        "export-openmc-mesh" => {
            if a.len() != 5 {
                die(crate::help::usage(&a[1]), 2);
            }
            let step: usize = a[3]
                .parse()
                .unwrap_or_else(|_| die("export-openmc-mesh STEP must be a positive integer", 2));
            if step == 0 {
                die("STEP is one-based and must be positive", 2);
            }
            let cells = collect_mesh_photon_cells(&a[2], step);
            let fragment = export_openmc_mesh(&cells).unwrap_or_else(|e| die(e, 1));
            write_output(&a[4], fragment).unwrap_or_else(|e| die(e, 1));
            eprintln!(
                "step {} spatial photon source: {} cells -> {}",
                step,
                cells.len(),
                a[4]
            );
        }
        "export-r2s" => {
            if a.len() != 5 {
                die(crate::help::usage(&a[1]), 2);
            }
            let step: usize = a[3]
                .parse()
                .unwrap_or_else(|_| die("export-r2s STEP must be a positive integer", 2));
            if step == 0 {
                die("STEP is one-based and must be positive", 2);
            }
            let bytes = std::fs::read(&a[2])
                .unwrap_or_else(|e| die(format!("cannot read {}: {}", a[2], io_reason(&e)), 2));
            let (doc, summary) =
                actinv_core::r2s::emit_r2s_source(&bytes, step).unwrap_or_else(|e| die(e, 1));
            write_output(&a[4], doc).unwrap_or_else(|e| die(e, 1));
            eprintln!(
                "step {} banded r2s source: {} cells, {} partially unbanded -> {}",
                step, summary["cells"], summary["cells_partially_unbanded"], a[4]
            );
        }
        "export-r2s-joint" => {
            if a.len() != 6 {
                die(crate::help::usage(&a[1]), 2);
            }
            let step: usize = a[4]
                .parse()
                .unwrap_or_else(|_| die("export-r2s-joint STEP must be a positive integer", 2));
            if step == 0 {
                die("STEP is one-based and must be positive", 2);
            }
            let mesh_bytes = std::fs::read(&a[2])
                .unwrap_or_else(|e| die(format!("cannot read {}: {}", a[2], io_reason(&e)), 2));
            let spec_bytes =
                crate::resolve_catalog_json(&read(&a[3])).unwrap_or_else(|e| die(e, 2));
            let (doc, summary) =
                actinv_core::r2s::emit_r2s_joint(&mesh_bytes, spec_bytes.as_bytes(), step)
                    .unwrap_or_else(|e| die(e, 1));
            write_output(&a[5], doc).unwrap_or_else(|e| die(e, 1));
            eprintln!(
                "step {} joint r2s source: {} cells, sigma_correlated {} -> {}",
                step, summary["cells"], summary["sigma_total_correlated"], a[5]
            );
        }
        "export-r2s-cov" => {
            if a.len() != 6 {
                die(crate::help::usage(&a[1]), 2);
            }
            let step: usize = a[4]
                .parse()
                .unwrap_or_else(|_| die("export-r2s-cov STEP must be a positive integer", 2));
            if step == 0 {
                die("STEP is one-based and must be positive", 2);
            }
            let mesh_bytes = std::fs::read(&a[2])
                .unwrap_or_else(|e| die(format!("cannot read {}: {}", a[2], io_reason(&e)), 2));
            let spec_bytes =
                crate::resolve_catalog_json(&read(&a[3])).unwrap_or_else(|e| die(e, 2));
            let (doc, summary) =
                actinv_core::r2s::emit_r2s_cov(&mesh_bytes, spec_bytes.as_bytes(), step)
                    .unwrap_or_else(|e| die(e, 1));
            write_output(&a[5], doc).unwrap_or_else(|e| die(e, 1));
            eprintln!(
                "step {} source covariance: {} regions x {} groups, {} shared columns -> {}",
                step, summary["regions"], summary["groups"], summary["shared_columns"], a[5]
            );
        }
        "export-source" if a.len() >= 3 && a[2] == "alara" => {
            // actinv export-source alara R2S_SOURCE.ndjson OUT_DIR --shutdown-t-s T
            if a.len() < 5 {
                die(crate::help::usage(&a[1]), 2);
            }
            reject_dash_output("OUT_DIR", &a[4], "it names a directory");
            let out_dir = a[4].clone();
            let mut shutdown_t_s: Option<f64> = None;
            let mut i = 5;
            while i < a.len() {
                match a[i].as_str() {
                    "--shutdown-t-s" => {
                        let value = a
                            .get(i + 1)
                            .unwrap_or_else(|| die(crate::flags::missing_value(&a[i]), 2));
                        shutdown_t_s = Some(
                            value
                                .parse()
                                .unwrap_or_else(|_| die("--shutdown-t-s requires a number", 2)),
                        );
                        i += 2;
                    }
                    flag => die(
                        format!(
                            "unknown export-source alara argument '{flag}'{}",
                            crate::flags::did_you_mean(flag, &["--shutdown-t-s"])
                        ),
                        2,
                    ),
                }
            }
            let shutdown_t_s = shutdown_t_s
                .unwrap_or_else(|| die("export-source alara requires --shutdown-t-s T", 2));
            let out_path = std::path::Path::new(&out_dir);
            if out_path.exists() {
                let empty = out_path.is_dir()
                    && std::fs::read_dir(out_path)
                        .map(|mut rd| rd.next().is_none())
                        .unwrap_or(false);
                if !empty {
                    die(
                        format!("export-source alara: {out_dir} exists and is not empty"),
                        1,
                    );
                }
            }
            let bytes = std::fs::read(&a[3])
                .unwrap_or_else(|e| die(format!("cannot read {}: {}", a[3], io_reason(&e)), 2));
            let line = write_alara_export(&bytes, shutdown_t_s, out_path)
                .unwrap_or_else(|(code, message)| die(message, code));
            eprintln!("{line}");
        }
        "export-source" => {
            if a.len() != 5 {
                die(crate::help::usage(&a[1]), 2);
            }
            let bytes = std::fs::read(&a[3])
                .unwrap_or_else(|e| die(format!("cannot read {}: {}", a[3], io_reason(&e)), 2));
            let (doc, summary) = actinv_core::source_adapter::export_source(&a[2], &bytes)
                .unwrap_or_else(|e| die(e, 1));
            write_output(&a[4], doc).unwrap_or_else(|e| die(e, 1));
            eprintln!(
                "step {} {} source: {} cells, {} photons/s -> {}",
                summary["step"],
                summary["format"],
                summary["cells"],
                summary["total_photons_s"],
                a[4]
            );
        }
        "clearance" => {
            // actinv clearance INPUT STEP [--limits PATH | --jurisdiction J [--route R]] [--negligible Q]
            //                  [--confidence T] OUT.ndjson
            if a.len() < 4 {
                die(crate::help::usage(&a[1]), 2);
            }
            let step: u64 = a[3]
                .parse()
                .unwrap_or_else(|_| die("clearance STEP must be a positive integer", 2));
            if step == 0 {
                die("STEP is one-based and must be positive", 2);
            }
            let mut limits_path: Option<String> = None;
            let mut jurisdiction: Option<String> = None;
            let mut route: Option<String> = None;
            let mut negligible = actinv_core::clearance::DEFAULT_NEGLIGIBLE_BQ_G;
            let mut confidence = 0.95f64;
            let mut out_path: Option<String> = None;
            const CLEARANCE_FLAGS: [&str; 5] = [
                "--jurisdiction",
                "--route",
                "--negligible",
                "--limits",
                "--confidence",
            ];
            let a = {
                let mut expanded = a[..4].to_vec();
                expanded.extend(crate::flags::expand_assignments(&a[4..], &CLEARANCE_FLAGS));
                expanded
            };
            let mut i = 4;
            while i < a.len() {
                match a[i].as_str() {
                    "--jurisdiction" => {
                        jurisdiction = Some(
                            a.get(i + 1)
                                .cloned()
                                .unwrap_or_else(|| die(crate::flags::missing_value(&a[i]), 2)),
                        );
                        i += 2;
                    }
                    "--route" => {
                        route = Some(
                            a.get(i + 1)
                                .cloned()
                                .unwrap_or_else(|| die(crate::flags::missing_value(&a[i]), 2)),
                        );
                        i += 2;
                    }
                    "--negligible" => {
                        let value = a
                            .get(i + 1)
                            .unwrap_or_else(|| die(crate::flags::missing_value(&a[i]), 2));
                        negligible = value
                            .parse()
                            .unwrap_or_else(|_| die("--negligible requires a number of Bq/g", 2));
                        i += 2;
                    }
                    "--limits" => {
                        limits_path = Some(
                            a.get(i + 1)
                                .cloned()
                                .unwrap_or_else(|| die(crate::flags::missing_value(&a[i]), 2)),
                        );
                        i += 2;
                    }
                    "--confidence" => {
                        let value = a
                            .get(i + 1)
                            .unwrap_or_else(|| die(crate::flags::missing_value(&a[i]), 2));
                        confidence = value.parse().unwrap_or_else(|_| {
                            die(
                                "--confidence requires a number in the open interval (0.5, 1)",
                                2,
                            )
                        });
                        i += 2;
                    }
                    flag if flag.starts_with("--") => die(
                        format!(
                            "unknown clearance flag {flag}{}",
                            crate::flags::did_you_mean(flag, &CLEARANCE_FLAGS)
                        ),
                        2,
                    ),
                    positional => {
                        if out_path.is_some() {
                            die("clearance takes exactly one output path", 2);
                        }
                        out_path = Some(positional.to_owned());
                        i += 1;
                    }
                }
            }
            let out = out_path.unwrap_or_else(|| die(crate::help::usage(&a[1]), 2));
            let bytes = std::fs::read(&a[2])
                .unwrap_or_else(|e| die(format!("cannot read {}: {}", a[2], io_reason(&e)), 2));
            // "iaea" is the default table, as without the flag.
            let national = match jurisdiction.as_deref() {
                None | Some("iaea") => {
                    if route.is_some() {
                        die("--route needs --jurisdiction de, uk or ca", 2);
                    }
                    None
                }
                Some(code) => Some(actinv_core::clearance::NationalSelect {
                    jurisdiction: code.to_owned(),
                    route,
                    negligible_bq_g: negligible,
                }),
            };
            let doc = actinv_core::clearance::emit_clearance_for(
                &bytes,
                step,
                limits_path.as_deref(),
                confidence,
                national.as_ref(),
            )
            .unwrap_or_else(|e| die(e, 1));
            write_output(&out, doc).unwrap_or_else(|e| die(e, 1));
            eprintln!("step {step} clearance evaluation -> {out}");
        }
        _ => die(crate::help::unknown(&a[1]), 2),
    }
}

/// Writes `value` as pretty JSON to `path` without holding the whole text in memory: the same
/// bytes as `std::fs::write(path, serde_json::to_string_pretty(value))`.
fn write_json_pretty<T: serde::Serialize>(path: &str, value: &T) -> std::io::Result<()> {
    let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
    serde_json::to_writer_pretty(&mut out, value)?;
    std::io::Write::flush(&mut out)
}
