//! Jobs: `actinv` commands run for an app page. A job is one JSON document,
//!
//! ```text
//! {"schema":"actinv-gui-job-1","command":"decide","document":{...},"out_dir":"/abs/dir","args":{...}}
//! ```
//!
//! `document` is the command's main input (a problem, a decision, a study ...), `args` carries
//! the rest of its command line, and every file the command writes goes into `out_dir`, which must
//! be absolute and empty or absent. A resumable command (`optimize`, `study-run`, `mesh`) accepts
//! a non-empty `out_dir` when `args.resume` is true. Where the command line takes a path the job
//! writes the document to `out_dir/input.json` first; file references inside a document are not
//! rewritten, so the page sends them absolute or embedded.
//!
//! `run` executes the job in the calling thread, prints nothing and changes no process state, so
//! the worker child and an ordinary background thread can both call it. It returns
//!
//! ```text
//! {"schema":"actinv-gui-job-result-1","command":...,"exit":0,"primary":"/abs/dir/main.json",
//!  "summary":{...},"files":["main.json",...],"message":"one line"}
//! ```
//!
//! `exit` is 0, or 3 when the check ran and failed with its output written (a verification that
//! did not pass; a doctor that found a problem). A command that cannot produce output returns an
//! error instead. `summary` is a small headline for the page, never a whole result: read the
//! output files for that. `progress` reads what a long command has written so far.
//!
//! Every message and exit status follows the command line; the `actinv` handlers in
//! `actinv_cli::command` and the library functions behind them do the work.

mod args;
mod command;
mod commands;
mod files;
mod progress;
#[cfg(test)]
mod tests;

pub use self::command::Command;
pub use self::progress::{progress, Progress};

use self::{
    args::arg_bool,
    commands::*,
    files::{bounded, list_files, write_json},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{path::PathBuf, sync::mpsc, thread};

pub const JOB_SCHEMA: &str = "actinv-gui-job-1";
pub const RESULT_SCHEMA: &str = "actinv-gui-job-result-1";

/// One job: the command, its main input document, where its files go, and its other arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub command: Command,
    pub document: Value,
    pub out_dir: PathBuf,
    pub args: Value,
}

#[derive(Deserialize)]
struct Envelope {
    schema: String,
    command: Command,
    #[serde(default)]
    document: Value,
    out_dir: PathBuf,
    #[serde(default)]
    args: Value,
}

impl Job {
    /// Parse and check an `actinv-gui-job-1` envelope. Nothing on disk is touched.
    pub fn from_json(text: &str) -> Result<Job, String> {
        let envelope: Envelope =
            serde_json::from_str(text).map_err(|e| format!("job envelope: {e}"))?;
        if envelope.schema != JOB_SCHEMA {
            return Err(format!(
                "job schema must be {JOB_SCHEMA}, got '{}'",
                envelope.schema
            ));
        }
        let job = Job {
            command: envelope.command,
            document: envelope.document,
            out_dir: envelope.out_dir,
            args: match envelope.args {
                Value::Null => json!({}),
                args => args,
            },
        };
        job.check()?;
        Ok(job)
    }

    /// The envelope as JSON, as `worker::spawn_job` sends it.
    pub fn to_value(&self) -> Value {
        json!({
            "schema": JOB_SCHEMA,
            "command": self.command.name(),
            "document": self.document,
            "out_dir": self.out_dir,
            "args": self.args,
        })
    }

    /// The refusals that need no filesystem: a relative `out_dir`, `args` that are not an
    /// object, a missing document.
    pub fn check(&self) -> Result<(), String> {
        if !self.out_dir.is_absolute() {
            return Err(format!(
                "job out_dir must be an absolute path, got '{}'",
                self.out_dir.display()
            ));
        }
        if !self.args.is_object() {
            return Err("job args must be a JSON object".into());
        }
        if self.command.needs_document() && !self.document.is_object() {
            return Err(format!(
                "{} needs a document (a JSON object)",
                self.command.name()
            ));
        }
        Ok(())
    }

    fn resume(&self) -> bool {
        arg_bool(&self.args, "resume")
    }

    /// Create `out_dir`, or accept it when it is empty or the job resumes in it.
    fn prepare_out_dir(&self) -> Result<(), String> {
        let dir = &self.out_dir;
        match std::fs::metadata(dir) {
            Ok(meta) if !meta.is_dir() => Err(format!("{} is not a directory", dir.display())),
            Ok(_) => {
                let empty = std::fs::read_dir(dir)
                    .map_err(|e| format!("cannot read {}: {e}", dir.display()))?
                    .next()
                    .is_none();
                if empty || (self.command.resumable() && self.resume()) {
                    Ok(())
                } else {
                    Err(format!(
                        "{} is not empty; choose an empty folder{}",
                        dir.display(),
                        if self.command.resumable() {
                            " or resume the earlier run"
                        } else {
                            ""
                        }
                    ))
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => std::fs::create_dir_all(dir)
                .map_err(|e| format!("cannot create {}: {e}", dir.display())),
            Err(e) => Err(format!("cannot inspect {}: {e}", dir.display())),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.out_dir.join(name)
    }

    /// The document as `out_dir/name`, for a function that takes a path.
    fn write_document(&self, name: &str) -> Result<PathBuf, String> {
        let path = self.path(name);
        write_json(&path, &self.document)?;
        Ok(path)
    }
}

/// What a job produced.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JobResult {
    pub command: Command,
    /// 0, or 3 when the check ran and failed and its output is written.
    pub exit: i32,
    /// The main output file, absolute.
    pub primary: Option<PathBuf>,
    /// A small headline for the page.
    pub summary: Value,
    /// Every file in `out_dir`, relative to it.
    pub files: Vec<PathBuf>,
    /// The one-line summary the command line writes to stderr.
    pub message: String,
}

impl JobResult {
    pub fn to_value(&self) -> Value {
        let mut value = serde_json::to_value(self).expect("serialise job result");
        value["schema"] = json!(RESULT_SCHEMA);
        value
    }

    /// Read a result the worker returned.
    pub fn from_value(value: &Value) -> Result<JobResult, String> {
        if value["schema"] != RESULT_SCHEMA {
            return Err(format!("not a {RESULT_SCHEMA} document"));
        }
        serde_json::from_value(value.clone()).map_err(|e| format!("job result: {e}"))
    }
}

/// What a command produced before the files are listed.
struct Outcome {
    /// The main output, relative to `out_dir`.
    primary: Option<&'static str>,
    summary: Value,
    message: String,
    exit: i32,
}

impl Outcome {
    fn new(primary: &'static str, summary: Value, message: String) -> Outcome {
        Outcome {
            primary: Some(primary),
            summary: bounded(summary),
            message,
            exit: 0,
        }
    }
}

/// Run a job in this thread. See the module documentation.
pub fn run(job: &Job) -> Result<JobResult, String> {
    job.check()?;
    job.prepare_out_dir()?;
    let outcome = match job.command {
        Command::Decide => decide_job(job),
        Command::Optimize => optimize_job(job),
        Command::StudyRun => study_job(job, true),
        Command::StudyValidate => study_job(job, false),
        Command::WastePackage => waste_job(job),
        Command::WasteBounds => waste_job(job),
        Command::WasteUncertainty => waste_job(job),
        Command::WasteIntrusionScreen => waste_job(job),
        Command::Mesh => mesh_job(job),
        Command::Twin => twin_job(job),
        Command::Reverse => reverse_job(job, false),
        Command::ReverseQualified => reverse_job(job, true),
        Command::EvalSpread => eval_spread_job(job),
        Command::ImportFlux => import_flux_job(job),
        Command::ExportOpenmc | Command::ExportMcnp => export_photon_job(job),
        Command::ExportOpenmcMesh => export_mesh_job(job),
        Command::ExportR2s | Command::ExportR2sJoint => export_r2s_job(job),
        Command::ExportSource => export_source_job(job),
        Command::DataVerify => data_verify_job(job),
        Command::Doctor => doctor_job(job),
    }?;
    Ok(JobResult {
        command: job.command,
        exit: outcome.exit,
        primary: outcome.primary.map(|name| job.path(name)),
        summary: outcome.summary,
        files: list_files(&job.out_dir),
        message: outcome.message,
    })
}

/// Run a job on a thread with the solver's stack, as the worker child does.
pub fn run_on_solver_stack(job: Job) -> Result<JobResult, String> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .stack_size(crate::model::SOLVER_STACK_BYTES)
        .spawn(move || {
            let _ = tx.send(run(&job));
        })
        .map_err(|e| e.to_string())?
        .join()
        .map_err(|_| "job thread panicked".to_owned())?;
    rx.recv().map_err(|e| e.to_string())?
}

/// Exit 3 when the output carries a verification that neither passed nor was skipped, as
/// `actinv budget` and `actinv impurities` exit; 0 otherwise.
pub fn verification_exit(doc: &Value) -> i32 {
    let verification = &doc["verification"];
    if verification.is_object()
        && verification["skipped"] != true
        && verification["verified"] != true
    {
        3
    } else {
        0
    }
}
