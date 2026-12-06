//! Opening, saving and importing problems and results, and the guard that asks before discarding edits.

use super::*;

impl Desktop {
    pub(super) fn dirty(&self) -> bool {
        self.raw_dirty || self.document != self.saved || self.base != self.saved_base
    }

    pub(super) fn report(&mut self, result: Result<String, String>) {
        match result {
            Ok(s) => {
                self.status = s;
                self.error = false;
            }
            Err(e) => {
                self.status = e;
                self.error = true;
            }
        }
    }

    pub(super) fn request(&mut self, p: Pending) {
        if self.dirty() {
            self.pending = Some(p);
        } else {
            self.perform(p);
        }
    }

    pub(super) fn perform(&mut self, p: Pending) {
        if !matches!(p, Pending::Close) && self.job.is_some() {
            self.report(Err(
                "A calculation is running. Wait for it or cancel it before opening another problem."
                    .into(),
            ));
            return;
        }
        match p {
            Pending::Open => {
                if let Some(path) = self
                    .platform
                    .pick_file(Dialog::new().filter("ACTINV problem", &["json"]))
                {
                    let result = std::fs::read_to_string(&path)
                        .map_err(|e| e.to_string())
                        .and_then(|s| model::decode_problem(&s));
                    match result {
                        Ok(doc) => {
                            self.document = doc;
                            self.forget_problem_outputs();
                            self.saved = self.document.clone();
                            self.saved_base = self.base.clone();
                            self.base = path.parent().unwrap_or(std::path::Path::new(".")).into();
                            self.saved_base = self.base.clone();
                            self.path = Some(path);
                            self.raw_dirty = false;
                            self.undo.clear();
                            self.redo.clear();
                            self.page = Page::CheckRun;
                            self.report(Ok("Problem opened. Check & run summarizes it; relative input paths use the problem's folder.".into()));
                        }
                        Err(e) => self.report(Err(e)),
                    }
                }
            }
            Pending::ImportDeck => {
                let Some(spec) = self.import_spec.take() else {
                    return;
                };
                match model::decode_problem(&spec.to_string()) {
                    Ok(doc) => {
                        self.document = doc;
                        self.forget_problem_outputs();
                        // A converted deck is a new, unsaved problem: no file, no clean copy.
                        self.saved = Value::Null;
                        self.path = None;
                        self.base = self
                            .import_base
                            .take()
                            .unwrap_or_else(model::working_directory);
                        self.saved_base = self.base.clone();
                        self.raw_dirty = false;
                        self.undo.clear();
                        self.redo.clear();
                        self.import = None;
                        self.page = Page::CheckRun;
                        self.report(Ok("Deck imported as a new problem. Add anything the report listed as required, then save it.".into()));
                    }
                    Err(e) => self.report(Err(format!(
                        "The converted deck is not a valid ACTINV problem: {e}"
                    ))),
                }
            }
            Pending::New => {
                self.document = model::blank();
                self.forget_problem_outputs();
                // a new problem has no file and no clean copy until it is saved
                self.saved = Value::Null;
                self.path = None;
                self.base = model::working_directory();
                self.saved_base = self.base.clone();
                self.raw_dirty = false;
                self.undo.clear();
                self.redo.clear();
                self.page = Page::Material;
                self.report(Ok("New problem. Fill in the material, the irradiation and the source; each step is ticked when it is complete.".into()));
            }
            Pending::Example => {
                self.document = model::example();
                self.forget_problem_outputs();
                self.saved = self.document.clone();
                self.saved_base = self.base.clone();
                self.path = None;
                self.base = model::working_directory();
                self.saved_base = self.base.clone();
                self.raw_dirty = false;
                self.undo.clear();
                self.redo.clear();
                self.page = Page::CheckRun;
                self.report(Ok("Iron example loaded: 1 g of iron, 5 minutes at the FNS 14 MeV source, then cooling. Run it as it is, or change any step.".into()));
            }
            Pending::Close => {}
        }
    }

    /// Another problem replaces the open one: drop what was computed from the old one (sweeps,
    /// screens, searches, decisions, command results). The result stays, with the problem that
    /// produced it, so Export still pairs them.
    fn forget_problem_outputs(&mut self) {
        // Dropping a sweep handle waits for its point in progress; let that happen off the UI thread.
        let handles = (self.sweep.handle.take(), self.sweep.live_handle.take());
        if handles.0.is_some() || handles.1.is_some() {
            std::thread::spawn(move || drop(handles));
        }
        self.sweep = SweepUi {
            generation: self.sweep.generation + 1,
            ..SweepUi::default()
        };
        self.impurities = Default::default();
        self.certify = Default::default();
        self.optimize = Default::default();
        self.command_results.clear();
    }

    pub(super) fn save_problem(&mut self) -> bool {
        if self.raw_dirty {
            self.report(Err("Apply or discard your JSON edits before saving.".into()));
            return false;
        }
        let path = self.path.clone().or_else(|| {
            self.platform.save_file(
                Dialog::new()
                    .filter("JSON", &["json"])
                    .file_name("problem.json"),
            )
        });
        if let Some(path) = path {
            // Save resolved paths so Save As cannot silently change input meaning.
            let value = if path.parent() != Some(self.base.as_path()) {
                match model::resolve_inputs(&self.document, &self.base)
                    .and_then(|s| serde_json::to_value(s).map_err(|e| e.to_string()))
                {
                    Ok(v) => v,
                    Err(e) => {
                        self.report(Err(e));
                        return false;
                    }
                }
            } else {
                self.document.clone()
            };
            match model::write_json(&path, &value) {
                Ok(()) => {
                    self.document = value;
                    self.saved = self.document.clone();
                    self.saved_base = self.base.clone();
                    self.path = Some(path);
                    self.report(Ok("Problem saved.".into()));
                    return true;
                }
                Err(e) => self.report(Err(e)),
            }
        }
        false
    }

    pub(super) fn validate(&self) -> Result<Spec, String> {
        if self.raw_dirty {
            return Err("Apply or discard your JSON edits before validating or running.".into());
        }
        let spec = model::resolve_inputs(&self.document, &self.base)?;
        model::check_files(&spec)?;
        Ok(spec)
    }

    pub(super) fn open_result(&mut self, ctx: &egui::Context, compare: bool) {
        if !compare && self.result_unsaved {
            self.result_guard = Some(ResultAction::Open);
            return;
        }
        if let Some(path) = self
            .platform
            .pick_file(Dialog::new().filter("ACTINV result", &["json"]))
        {
            // Results can be hundreds of MB: read, parse and validate them off the UI
            // thread so the window keeps repainting; `logic` installs the outcome.
            let (tx, rx) = mpsc::channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let loaded = std::fs::read_to_string(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
                    .and_then(|v| {
                        ResultDocument::parse(
                            v,
                            path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into(),
                        )
                    });
                let _ = tx.send(loaded);
                ctx.request_repaint();
            });
            self.result_load = Some((compare, rx));
            self.report(Ok("Loading result…".into()));
        }
    }

    pub(super) fn install_result(&mut self, loaded: Result<ResultDocument, String>, compare: bool) {
        match loaded {
            Ok(r) => {
                if compare {
                    self.comparison = Some(r);
                } else {
                    self.step = crate::views::summary::shutdown_step(&r).unwrap_or(0);
                    self.result = Some(r);
                    self.result_problem = None;
                    self.result_unsaved = false;
                    self.selected.clear();
                }
                self.reset_plot = true;
                self.page = Page::Summary;
                self.report(Ok("Result loaded.".into()));
            }
            Err(e) => self.report(Err(e)),
        }
    }

    /// Save the complete result JSON to a file the user picks.
    pub(super) fn save_result(&mut self) {
        let Some(result) = &self.result else {
            return;
        };
        if let Some(path) = self
            .platform
            .save_file(Dialog::new().file_name("result.json"))
        {
            let saved = model::write_json(&path, &result.value);
            if saved.is_ok() {
                self.result_unsaved = false;
            }
            self.report(saved.map(|()| "Result saved.".into()));
        }
    }

    /// Write text a view produced (a table, a report) to a file the user picks.
    pub(super) fn save_text(&mut self, file_name: &str, contents: &str) {
        if let Some(path) = self.platform.save_file(Dialog::new().file_name(file_name)) {
            let saved = std::fs::write(&path, contents).map_err(|e| e.to_string());
            self.report(saved.map(|()| "Export saved.".into()));
        }
    }

    /// Ask for one of the import dialog's files and hand its text to the dialog. Files are read
    /// leniently: a stray non-UTF-8 byte in a deck must not stop the conversion.
    fn choose_import_file(&mut self, slot: ImportSlot, state: &mut ImportState) {
        let dialog = match slot {
            ImportSlot::Deck => Dialog::new().title("Choose a FISPACT-II input deck"),
            ImportSlot::Fluxes => Dialog::new().title("Choose a FISPACT-II fluxes file"),
            ImportSlot::Files => Dialog::new().title("Choose a FISPACT-II files file"),
        };
        let Some(path) = self.platform.pick_file(dialog) else {
            return;
        };
        match std::fs::read(&path) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                state.set_file(slot, name, text);
                if matches!(slot, ImportSlot::Deck) {
                    self.import_base = path.parent().map(PathBuf::from);
                }
            }
            Err(e) => self.report(Err(format!("cannot read {}: {e}", path.display()))),
        }
    }

    /// The import dialog: the shared view in a window, and what its actions need from the shell.
    pub(super) fn import_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.import.take() else {
            return;
        };
        let mut action = ImportAction::None;
        let height = (ctx.content_rect().height() - 140.).max(200.);
        egui::Window::new("Import FISPACT-II deck")
            .collapsible(false)
            .default_width(780.)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .show(ui, |ui| {
                        action = crate::views::import::show(ui, &mut state);
                    });
            });
        let mut use_deck = false;
        let mut keep = true;
        match action {
            ImportAction::None => {}
            ImportAction::Choose(slot) => self.choose_import_file(slot, &mut state),
            ImportAction::Use(spec) => {
                self.import_spec = Some(spec);
                use_deck = true;
            }
            ImportAction::SaveReport {
                file_name,
                contents,
            } => self.save_text(&file_name, &contents),
            ImportAction::Open(target) => self.page = pages::page_for(target),
            ImportAction::Close => keep = false,
        }
        if keep {
            self.import = Some(state);
        } else {
            self.import_spec = None;
            self.import_base = None;
        }
        if use_deck {
            self.request(Pending::ImportDeck);
        }
    }
}
