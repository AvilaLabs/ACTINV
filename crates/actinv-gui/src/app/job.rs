//! The background job a run, screen, download or command starts, and how it is started and stopped.

use super::*;

pub(super) enum JobOutput {
    Calculation(Value),
    Screen(Value),
    Data(Value),
    Spectrum(crate::transport::Preview),
    /// A CLI command run through the job layer, in the worker or on a thread.
    Command(crate::jobs::JobResult),
}
pub(super) type JobResult = Result<JobOutput, String>;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum JobKind {
    Calculation,
    /// An impurity screen in the worker; it answers an `actinv-impurities-result-1`.
    Screen,
    Data,
    Transport,
    /// A CLI command run through the job layer.
    Command(crate::jobs::Command),
}
pub(super) struct Job {
    pub(super) rx: Option<Receiver<JobResult>>,
    pub(super) handle: Option<crate::worker::Handle>,
    pub(super) started: Instant,
    pub(super) kind: JobKind,
    pub(super) cancelled: bool,
}

/// A folder of its own for each command job, under the system temporary folder; pages offer to
/// save what they need from it.
pub(crate) fn job_folder(command: crate::jobs::Command) -> std::path::PathBuf {
    std::env::temp_dir().join("actinv-gui-jobs").join(format!(
        "{}-{}-{}",
        command.name(),
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ))
}
impl Drop for Job {
    fn drop(&mut self) {
        if let Some(handle) = &self.handle {
            handle.request_cancel();
        }
    }
}

impl Desktop {
    /// Run `command` on `document` through the job layer: a solving command in the isolated
    /// worker, a file command on a thread. Its files go to a fresh job folder.
    pub(crate) fn start_command(
        &mut self,
        command: crate::jobs::Command,
        document: Value,
        args: Value,
        message: &str,
    ) -> Result<(), String> {
        self.start_command_in(command, document, args, message, job_folder(command))
    }

    /// `start_command` writing into `out_dir`: a new folder, or one a stopped run resumes in.
    pub(crate) fn start_command_in(
        &mut self,
        command: crate::jobs::Command,
        document: Value,
        args: Value,
        message: &str,
        out_dir: std::path::PathBuf,
    ) -> Result<(), String> {
        if self.job.is_some() {
            return Err("Another calculation is running; wait for it or cancel it first.".into());
        }
        let job = crate::jobs::Job {
            command,
            document,
            out_dir,
            args,
        };
        job.check()?;
        self.command_progress = (Some(job.out_dir.clone()), None, None);
        let started = Instant::now();
        self.job = Some(if command.solves() {
            let cache = std::env::temp_dir().join(format!(
                "actinv-gui-job-cache-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            ));
            Job {
                rx: None,
                handle: Some(crate::worker::spawn_job(&job, cache)?),
                started,
                kind: JobKind::Command(command),
                cancelled: false,
            }
        } else {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(crate::jobs::run(&job).map(JobOutput::Command));
            });
            Job {
                rx: Some(rx),
                handle: None,
                started,
                kind: JobKind::Command(command),
                cancelled: false,
            }
        });
        self.report(Ok(message.into()));
        Ok(())
    }

    /// Keep a finished command's result for the page that asked for it, and say how it ended.
    pub(super) fn command_finished(&mut self, done: crate::jobs::JobResult) {
        let message = if done.message.is_empty() {
            format!("{} finished.", done.command.label())
        } else {
            done.message.clone()
        };
        self.report(if done.exit == 0 {
            Ok(message)
        } else {
            Err(message)
        });
        self.command_results
            .retain(|kept| kept.command != done.command);
        self.command_results.push(done);
    }

    /// The latest result of `command`, if it has run.
    pub(crate) fn command_result(
        &self,
        command: crate::jobs::Command,
    ) -> Option<&crate::jobs::JobResult> {
        self.command_results.iter().find(|r| r.command == command)
    }

    pub(super) fn stop_calculation_for_close(&mut self) {
        if let Some(job) = &self.job {
            if let Some(handle) = &job.handle {
                handle.request_cancel();
            }
        }
    }

    pub(super) fn run(&mut self, _ctx: &egui::Context) {
        if self.result_unsaved {
            self.result_guard = Some(ResultAction::Run);
            return;
        }
        match self.validate() {
            Err(e) => {
                let e = Err(e);
                self.flash_outcome(&e, "", "Not valid");
                self.report(e);
            }
            Ok(spec) => {
                let cache = std::env::temp_dir().join(format!(
                    "actinv-gui-calc-{}-{}",
                    std::process::id(),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_nanos()
                ));
                let handle = match crate::worker::spawn(spec, cache.clone()) {
                    Ok(h) => h,
                    Err(error) => {
                        self.report(Err(error));
                        return;
                    }
                };
                self.job = Some(Job {
                    rx: None,
                    handle: Some(handle),
                    started: Instant::now(),
                    kind: JobKind::Calculation,
                    cancelled: false,
                });
                self.run_problem = Some(self.document.clone());
                self.report(Ok(
                    "Preparing isolated calculation workspace, then solving… Every run prepares a private cache and may take longer.".into(),
                ));
            }
        }
    }
}
