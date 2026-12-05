//! Running the problem: the Check & run page, the browser engine panel, and why the browser may refuse a problem.

use super::*;

/// The setup page a view asked to open.
/// Why the browser cannot run `problem`, or None when it can: the pack holds one library and its
/// decay data, and no fission products. The engine checks again against the pack itself.
pub(super) fn browser_refusal(problem: &Value) -> Option<String> {
    let named = |path: &str, (id, file): (&str, &str)| {
        path.strip_prefix("catalog:") == Some(id)
            || std::path::Path::new(path)
                .file_name()
                .is_some_and(|name| name == file)
    };
    let spec = match Spec::from_json(&problem.to_string()) {
        Ok(spec) => spec,
        Err(error) => return Some(format!("The problem is not valid yet: {error}")),
    };
    if !named(&spec.library.path, BROWSER_LIBRARY) {
        return Some(format!(
            "The browser holds the standard TENDL-2025 library only; this problem names {}.",
            spec.library.path
        ));
    }
    let mut decay = vec![spec.decay.primary.as_str()];
    decay.extend(
        spec.decay
            .fallback
            .as_deref()
            .filter(|path| !path.is_empty()),
    );
    if decay.len() != BROWSER_DECAY.len()
        || decay
            .iter()
            .zip(BROWSER_DECAY)
            .any(|(path, name)| !named(path, name))
    {
        return Some(
            "The browser holds the standard decay data only (ENDF/B-VIII.0, then JEFF-3.3).".into(),
        );
    }
    if !spec.fission_yields.files.is_empty() || spec.fission_yields.spontaneous.is_some() {
        return Some("Problems with fission yields run on your computer: the browser does not follow fission products.".into());
    }
    if spec.schedule.iter().any(|step| step.library.is_some()) {
        return Some("Problems whose steps change library run on your computer.".into());
    }
    if spec.damage.is_some() {
        return Some("Displacement damage (dpa) runs on your computer: the browser holds no damage table yet.".into());
    }
    if spec.self_shielding.is_some() {
        return Some(
            "Self-shielding runs on your computer: the browser holds no shielding table.".into(),
        );
    }
    if spec
        .uncertainty
        .as_ref()
        .is_some_and(|options| options.covariance.is_some())
    {
        return Some("Uncertainty from the covariance file runs on your computer.".into());
    }
    None
}

impl Workbench {
    /// The last setup step: run the problem here from the library pack, or hand it to the desktop
    /// app or the command line.
    pub(super) fn check_run(&mut self, ui: &mut egui::Ui) {
        visuals::heading(
            ui,
            "Check & run",
            if self.browser_pack.get() == Some(true) {
                "Read the problem back, fix anything marked, then run it here or on your computer."
            } else {
                "Read the problem back, fix anything marked, then download it and run it on your computer."
            },
        );
        ui.label("Calculation title");
        ui.add_enabled_ui(!self.raw_dirty, |ui| {
            visuals::wide_text_field(ui, &mut self.problem["title"]);
        });
        ui.add_space(12.);
        let action = egui::Frame::group(ui.style())
            .inner_margin(16.)
            .show(ui, |ui| {
                ui.heading("The problem");
                check::show(ui, &self.problem)
            })
            .inner;
        if let CheckAction::Open(target) = action {
            self.page = page_for(target);
        }
        ui.add_space(12.);
        let review = egui::Frame::group(ui.style())
            .inner_margin(16.)
            .show(ui, |ui| crate::views::review::show(ui, &self.problem))
            .inner;
        if let Some(target) = review {
            self.page = page_for(target);
        }
        ui.add_space(16.);
        if self.browser_pack.get() == Some(true) {
            ui.group(|ui| {
                ui.set_width(ui.available_width());
                ui.strong("Run it here");
                self.browser_panel(ui);
            });
            ui.add_space(12.);
        }
        ui.group(|ui| {
            ui.set_width(ui.available_width());
            ui.strong("Run it on your computer");
            ui.label("1. Download the problem.");
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(egui::Button::new(RichText::new("Download problem").color(Color32::WHITE)).fill(BLUE))
                    .clicked()
                {
                    self.export_problem();
                }
                if ui.button("Validate only").clicked() {
                    let result = if self.raw_dirty {
                        Err("Apply the JSON edits first.".into())
                    } else {
                        Spec::from_json(&self.problem.to_string()).map(|_| "Problem specification is valid. Nuclear-data files are checked when it runs.".into())
                    };
                    self.report(result);
                }
            });
            ui.label("2. Run it with the desktop app (Open problem, then Run), or in a terminal:");
            ui.code("actinv data fetch\nactinv run problem.json result.json");
            ui.label("3. Open result.json here, or drop it into this window, to explore it.");
            ui.horizontal_wrapped(|ui| {
                ui.hyperlink_to("Download ACTINV", "./download/");
                if ui.button("Open result…").clicked() {
                    self.pick(FileKind::Result, &["json"], ui.ctx());
                }
            });
        });
    }

    /// Run in this browser: the button, or the running calculation's progress and Cancel.
    pub(super) fn browser_panel(&mut self, ui: &mut egui::Ui) {
        if let Some((_, event, started)) = &self.browser_run {
            let (event, elapsed) = (event.clone(), (now_ms() - started) / 1e3);
            let mut cancel = false;
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                match &event {
                    Some(web::EngineEvent::Fetching { round, done, total }) if done < total => {
                        ui.label(if *round == 0 {
                            format!("Fetching nuclear data: {done} of {total} files")
                        } else {
                            format!("Checking with more reactions: {done} of {total} files")
                        });
                        ui.add(
                            egui::ProgressBar::new(*done as f32 / (*total).max(1) as f32)
                                .desired_width(180.),
                        );
                    }
                    Some(web::EngineEvent::Solving { round })
                    | Some(web::EngineEvent::Fetching { round, .. }) => {
                        ui.label(if *round == 0 {
                            format!("Solving… {elapsed:.0} s")
                        } else {
                            format!("Checking the result with more reactions… {elapsed:.0} s")
                        });
                    }
                    _ => {
                        ui.label(format!("Starting… {elapsed:.0} s"));
                    }
                }
                cancel = ui.button("Cancel").clicked();
            });
            if cancel {
                self.browser_run = None;
                self.report(Ok("Calculation cancelled.".into()));
            }
            return;
        }
        let refusal = if self.raw_dirty {
            Some("Apply or discard the JSON edits first.".to_owned())
        } else {
            browser_refusal(&self.problem)
        };
        ui.label("ACTINV solves the problem in this browser with the standard TENDL-2025 library, fetching only the data the material can reach. Nothing leaves your computer.");
        ui.horizontal_wrapped(|ui| {
            let run = ui.add_enabled(
                refusal.is_none(),
                egui::Button::new(RichText::new("Run in browser").color(Color32::WHITE)).fill(BLUE),
            );
            if run.clicked() {
                let ctx = ui.ctx().clone();
                let started = web::EngineRun::start(
                    &self.problem.to_string(),
                    BROWSER_PACK,
                    None,
                    move || ctx.request_repaint(),
                );
                match started {
                    Ok(run) => {
                        self.browser_run = Some((run, None, now_ms()));
                        self.report(Ok("Running in this browser.".into()));
                    }
                    Err(error) => self.report(Err(error)),
                }
            }
            if let Some(reason) = &refusal {
                ui.label(RichText::new(reason).weak());
            }
        });
    }

    /// Take the browser calculation's events: progress, or its result opened like a result file.
    pub(super) fn poll_browser_run(&mut self) {
        let Some((run, last, started)) = &mut self.browser_run else {
            return;
        };
        let started = *started;
        for event in run.take_events() {
            match event {
                web::EngineEvent::Done(text) => {
                    self.browser_run = None;
                    let seconds = (now_ms() - started) / 1e3;
                    let opened = self
                        .load(FileKind::Result, "result.json".into(), text.as_bytes())
                        .map(|_| {
                            format!(
                                "Ran in this browser in {seconds:.0} s. Download result keeps it."
                            )
                        });
                    self.report(opened);
                    return;
                }
                web::EngineEvent::Failed(message) => {
                    self.browser_run = None;
                    self.report(Err(message));
                    return;
                }
                event => *last = Some(event),
            }
        }
    }
}
