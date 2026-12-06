use crate::{
    model::{self, ResultDocument},
    nav::{Group, Page},
    platform::{self, Dialog, Platform},
    tour::Tour,
    views::{
        import::{ImportAction, ImportSlot, ImportState},
        outputs::OutputsState,
        pathways::PathwaysState,
        photons::PhotonsState,
        tables::TablesState,
    },
};
use actinv_core::spec::Spec;
use eframe::egui::{self, Color32, RichText, Vec2};
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

mod chrome;
mod job;
mod pages;
mod problem;
mod state;
#[cfg(test)]
mod ui_tests;

use crate::visuals::{heading, json_tree, numeric, text_field, BLUE};

use self::job::{job_folder, Job, JobKind, JobOutput};
use self::state::{Pending, ResultAction, SweepUi};

pub struct Desktop {
    document: Value,
    saved: Value,
    saved_base: PathBuf,
    path: Option<PathBuf>,
    base: PathBuf,
    page: Page,
    status: String,
    error: bool,
    logo: egui::TextureHandle,
    result: Option<ResultDocument>,
    /// The problem that produced `result` when this session ran it; `None` for a result opened
    /// from a file. Export describes this problem, never the one being edited.
    result_problem: Option<Value>,
    /// The problem the running calculation was started from.
    run_problem: Option<Value>,
    comparison: Option<ResultDocument>,
    job: Option<Job>,
    step: usize,
    metric: usize,
    selected: String,
    ledger_filter: String,
    reset_plot: bool,
    raw: String,
    raw_dirty: bool,
    /// The document `raw` was last rendered from; re-render only when it changes.
    raw_source: Value,
    tour: Tour,
    help: bool,
    pending: Option<Pending>,
    undo: Vec<Value>,
    redo: Vec<Value>,
    allow_close: bool,
    downloaded: Option<Value>,
    capture: Option<crate::capture::Capture>,
    /// File dialogs; native `rfd` in the application, scripted in tests.
    platform: Box<dyn Platform>,
    suite: avila_account::ui_desktop::DesktopSuite,
    /// The width of the toolbar's right-hand group last frame, which the left-hand group leaves free.
    toolbar_right: f32,
    result_unsaved: bool,
    result_guard: Option<ResultAction>,
    /// A result file being read and validated off the UI thread: (is comparison, outcome).
    result_load: Option<(bool, Receiver<Result<ResultDocument, String>>)>,
    spectrum_text: String,
    log_time: bool,
    theme: String,
    transport: crate::transport::Import,
    imported: Option<crate::transport::Preview>,
    /// Interactive parameter sweep (P48): the current sweep generation,
    /// its handle, and only the completed points admitted for display.
    sweep: SweepUi,
    /// The Measurements page, and the flux fit it started: (command, folder), read once it stops.
    measurements: crate::views::measurements::MeasurementsState,
    maintenance: crate::views::maintenance::MaintenanceState,
    measure_pending: Option<(crate::jobs::Command, std::path::PathBuf)>,
    /// The folder of a running library-disagreement estimate for the uncertainty card.
    spread_pending: Option<std::path::PathBuf>,
    /// Per-page state of the shared views.
    tables: TablesState,
    photons: PhotonsState,
    pathways: PathwaysState,
    outputs: OutputsState,
    material_view: crate::views::material::MaterialState,
    source_view: crate::views::source::SourceState,
    steps: crate::views::steps::StepsState,
    /// Folding sidebar groups the user opened.
    nav_open: Vec<crate::nav::Group>,
    /// Screenshot mode's replacement problem, once read (`ACTINV_GUI_CAPTURE_PROBLEM`).
    capture_problem: Option<Option<Value>>,
    /// The latest result of each command the pages ran, for the page that asked to show it.
    command_results: Vec<crate::jobs::JobResult>,
    /// The Waste class page: its inputs, loaded properties, overrides and last classification.
    waste: pages::waste::WasteState,
    export: crate::views::export::ExportState,
    impurities: crate::views::impurities::ImpuritiesState,
    certify: crate::views::certify::CertifyState,
    optimize: crate::views::optimize::OptimizeState,
    compare: crate::views::compare::CompareState,
    mesh: crate::views::mesh::MeshState,
    /// The command the Mesh & transport page started, read once it stops.
    mesh_pending: Option<pages::mesh::Pending>,
    /// the outcome of the last Validate or run, shown briefly beside the buttons: when, whether it
    /// went well, the short word, and the full message on hover
    flash: Option<(Instant, bool, String, String)>,
    /// where the running command writes, when it was last read, and how far it had got
    command_progress: (
        Option<std::path::PathBuf>,
        Option<Instant>,
        Option<crate::jobs::Progress>,
    ),
    /// The import dialog; `Some` while it is open.
    import: Option<ImportState>,
    /// A converted deck waiting for the unsaved-changes guard, and the folder its deck came from.
    import_spec: Option<Value>,
    import_base: Option<PathBuf>,
}

impl Desktop {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut app = Self::from_context(&cc.egui_ctx);
        if let Some(storage) = cc.storage {
            app.theme =
                eframe::get_value(storage, "actinv-theme").unwrap_or_else(|| "Light".into());
        }
        if std::env::var_os("ACTINV_GUI_CAPTURE_DIR").is_some() {
            if let Ok(theme) = std::env::var("ACTINV_GUI_CAPTURE_THEME") {
                app.theme = theme;
            }
        }
        app.apply_theme(&cc.egui_ctx);
        app
    }

    fn from_context(ctx: &egui::Context) -> Self {
        let mut visuals = egui::Visuals::light();
        visuals.selection.bg_fill = BLUE;
        visuals.selection.stroke = egui::Stroke::new(1., Color32::WHITE);
        visuals.hyperlink_color = BLUE;
        visuals.panel_fill = Color32::from_rgb(247, 248, 252);
        ctx.set_visuals_of(egui::Theme::Light, visuals);
        ctx.style_mut_of(egui::Theme::Dark, |s| {
            s.visuals = egui::Visuals::dark();
            s.visuals.selection.bg_fill = BLUE;
            s.visuals.selection.stroke = egui::Stroke::new(1., Color32::WHITE);
            s.visuals.hyperlink_color = Color32::from_rgb(165, 178, 255);
            s.spacing.item_spacing = Vec2::new(10., 9.);
            s.spacing.button_padding = Vec2::new(12., 7.);
        });
        ctx.style_mut_of(egui::Theme::Light, |s| {
            s.spacing.item_spacing = Vec2::new(10., 9.);
            s.spacing.button_padding = Vec2::new(12., 7.);
        });
        let decoded = image::load_from_memory(include_bytes!("../assets/actinv-mark.png"))
            .expect("embedded logo")
            .into_rgba8();
        let logo = ctx.load_texture(
            "avila-labs",
            egui::ColorImage::from_rgba_unmultiplied(
                [decoded.width() as usize, decoded.height() as usize],
                decoded.as_raw(),
            ),
            Default::default(),
        );
        let document = model::example();
        let saved = document.clone();
        Self {
            document,
            saved,
            saved_base: model::working_directory(),
            path: None,
            base: model::working_directory(),
            page: Page::Start,
            status:
                "Start from the iron example, open your own problem, or import a FISPACT-II deck."
                    .into(),
            error: false,
            logo,
            result: None,
            result_problem: None,
            run_problem: None,
            comparison: None,
            job: None,
            step: 0,
            metric: 0,
            selected: String::new(),
            ledger_filter: String::new(),
            reset_plot: false,
            raw: String::new(),
            raw_dirty: false,
            raw_source: Value::Null,
            tour: Tour::default(),
            help: false,
            pending: None,
            undo: vec![],
            redo: vec![],
            allow_close: false,
            downloaded: None,
            capture: crate::capture::Capture::from_env(),
            platform: Box::new(platform::Native),
            suite: avila_account::ui_desktop::DesktopSuite::new(ctx, "actinv"),
            toolbar_right: 300.,
            result_unsaved: false,
            result_guard: None,
            result_load: None,
            spectrum_text: String::new(),
            log_time: false,
            theme: "Light".into(),
            transport: crate::transport::Import::default(),
            imported: None,
            sweep: SweepUi::default(),
            measurements: Default::default(),
            maintenance: Default::default(),
            measure_pending: None,
            spread_pending: None,
            tables: TablesState::default(),
            photons: PhotonsState::default(),
            pathways: PathwaysState::default(),
            outputs: OutputsState::default(),
            material_view: Default::default(),
            source_view: Default::default(),
            steps: Default::default(),
            nav_open: Vec::new(),
            capture_problem: None,
            command_results: Vec::new(),
            waste: Default::default(),
            export: Default::default(),
            impurities: Default::default(),
            certify: Default::default(),
            optimize: Default::default(),
            compare: Default::default(),
            mesh: Default::default(),
            mesh_pending: None,
            flash: None,
            command_progress: (None, None, None),
            import: None,
            import_spec: None,
            import_base: None,
        }
    }
}
impl eframe::App for Desktop {
    fn persist_egui_memory(&self) -> bool {
        self.capture.is_none()
    }
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if self.capture.is_none() {
            eframe::set_value(storage, "actinv-theme", &self.theme);
        }
    }
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        // eframe restores its own context memory after app construction.
        // Our explicit appearance preference remains authoritative after restoration.
        self.apply_theme(ctx);
        let polled = self
            .result_load
            .as_ref()
            .map(|(compare, rx)| (*compare, rx.try_recv()));
        match polled {
            Some((compare, Ok(loaded))) => {
                self.result_load = None;
                self.install_result(loaded, compare);
            }
            Some((_, Err(mpsc::TryRecvError::Disconnected))) => {
                self.result_load = None;
                self.report(Err("result loading stopped unexpectedly".into()));
            }
            Some((_, Err(mpsc::TryRecvError::Empty))) | None => {}
        }
        let result = self.job.as_ref().and_then(|job| {
            let received = if let Some(handle) = &job.handle {
                let kind = job.kind;
                handle.rx.try_recv().map(|v| {
                    v.and_then(|value| match kind {
                        JobKind::Screen => Ok(JobOutput::Screen(value)),
                        JobKind::Command(_) => {
                            crate::jobs::JobResult::from_value(&value).map(JobOutput::Command)
                        }
                        _ => Ok(JobOutput::Calculation(value)),
                    })
                })
            } else {
                job.rx
                    .as_ref()
                    .expect("non-calculation job receiver")
                    .try_recv()
            };
            match received {
                Ok(v) => Some(v),
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(
                    "The calculation worker stopped unexpectedly. Check the terminal output."
                        .into(),
                )),
                Err(mpsc::TryRecvError::Empty) => None,
            }
        });
        // Drain admitted sweep points — only the current generation's
        // points may render; a superseded sweep's late results are dropped.
        let mut sweep_done = false;
        if let Some(handle) = &self.sweep.handle {
            loop {
                match handle.rx.try_recv() {
                    Ok(p) => {
                        if crate::sweep::admissible(self.sweep.generation, &p) {
                            self.sweep.points.push(p);
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        sweep_done = true;
                        break;
                    }
                }
            }
        }
        if sweep_done {
            self.sweep.handle = None;
            self.sweep.running = false;
            self.report(Ok("Parameter sweep finished.".into()));
        }
        // Live probe (P69): a persistent worker; each landed point is a
        // certified screened solve admitted under the live generation.
        if let Some(handle) = &self.sweep.live_handle {
            while let Ok(p) = handle.rx.try_recv() {
                if crate::sweep::admissible(self.sweep.generation, &p) {
                    self.sweep.points.push(p);
                }
            }
        }
        if let Some(result) = result {
            let cancelled = self.job.as_ref().is_some_and(|job| job.cancelled);
            let took = self
                .job
                .as_ref()
                .map_or(0., |job| job.started.elapsed().as_secs_f64());
            if !cancelled {
                let outcome = match &result {
                    Ok(JobOutput::Command(done)) if done.exit != 0 => Err(done.message.clone()),
                    Ok(_) => Ok(format!(
                        "Finished in {}.",
                        crate::model::readable_time(took)
                    )),
                    Err(error) => Err(error.clone()),
                };
                let done = format!("Finished in {}", crate::model::readable_time(took));
                self.flash_outcome(&outcome, &done, "Failed");
            }
            self.job = None;
            let run_problem = self.run_problem.take();
            if cancelled {
                self.flash = Some((Instant::now(), true, "Cancelled".into(), String::new()));
                self.report(Ok(
                    "Calculation cancelled; the previous result and current problem were kept."
                        .into(),
                ));
            } else {
                match result {
                    Ok(JobOutput::Spectrum(preview)) => {
                        self.imported = Some(preview);
                        self.page = Page::Spectrum;
                        self.report(Ok(
                            "Transport spectrum ready. Review the preview and apply explicitly."
                                .into(),
                        ));
                    }
                    Ok(JobOutput::Data(fragment)) => {
                        self.downloaded = Some(fragment);
                        self.page = Page::Data;
                        self.report(Ok(
                            "Data downloaded and verified. Use them for this problem on this page."
                                .into(),
                        ));
                    }
                    Ok(JobOutput::Command(done)) => self.command_finished(done),
                    Ok(JobOutput::Screen(v)) => {
                        self.screen_finished("Completed screen".into(), v);
                    }
                    Ok(JobOutput::Calculation(v)) => {
                        match ResultDocument::parse(v, "Completed calculation".into()) {
                            Ok(r) => {
                                self.step = crate::views::summary::shutdown_step(&r).unwrap_or(0);
                                self.result = Some(r);
                                self.result_problem = run_problem;
                                self.result_unsaved = true;
                                self.selected.clear();
                                self.reset_plot = true;
                                self.page = Page::Summary;
                                self.report(Ok(
                                "Calculation complete. Save result… keeps it; Export saves a report, charts and tables."
                                    .into(),
                            ));
                            }
                            Err(e) => self.report(Err(e)),
                        }
                    }
                    Err(e) => self.report(Err(e)),
                }
            }
        }
        if self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.render(ui);
    }
}
impl Desktop {
    fn render(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && self.capture.is_none()
            && (self.dirty() || self.job.is_some() || self.result_unsaved)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.result_unsaved {
                self.result_guard = Some(ResultAction::Close);
            } else {
                self.pending = Some(Pending::Close);
            }
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S)) {
            self.save_problem();
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::O)) {
            self.request(Pending::Open);
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::I)) {
            self.import.get_or_insert_with(ImportState::default);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F1)) {
            self.help = true;
        }
        if let Some(capture) = &mut self.capture {
            if self.capture_problem.is_none() {
                // a problem to show instead of the example, for screenshots of setup states
                self.capture_problem = Some(
                    std::env::var_os("ACTINV_GUI_CAPTURE_PROBLEM")
                        .and_then(|path| std::fs::read_to_string(path).ok())
                        .and_then(|text| model::decode_problem(&text).ok()),
                );
                if let Some(Some(problem)) = &self.capture_problem {
                    self.document = problem.clone();
                }
            }
            capture.prepare(&ctx, &mut self.page, &mut self.tour, &mut self.result);
            // a small window, `ACTINV_GUI_CAPTURE_WIDTH` points wide, by zooming in: the window
            // manager decides the window's own size
            if let Some(width) = std::env::var("ACTINV_GUI_CAPTURE_WIDTH")
                .ok()
                .and_then(|w| w.parse::<f32>().ok())
            {
                let natural = ctx.content_rect().width() * ctx.zoom_factor();
                if (natural / width - ctx.zoom_factor()).abs() > 0.01 {
                    ctx.set_zoom_factor(natural / width);
                }
            }
            // a screenshot of the outcome chip, held one second into its life
            if let Some(word) = std::env::var_os("ACTINV_GUI_CAPTURE_FLASH") {
                let word = word.to_string_lossy().into_owned();
                let good = !word.starts_with("Not") && !word.starts_with("Failed");
                let at = Instant::now() - Duration::from_secs(1);
                self.flash = Some((at, good, word, String::new()));
            }
        }
        self.tour.anchors.clear();
        if let Some(step) = self.tour.step() {
            self.page = step.page;
        }
        self.toolbar(ui);
        // a long command writes as it goes; read how far it has got once a second
        if let Some(Job {
            kind: JobKind::Command(command),
            ..
        }) = &self.job
        {
            let (dir, polled, last) = &mut self.command_progress;
            if let Some(dir) = dir {
                if polled.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
                    *last = crate::jobs::progress(command, dir);
                    *polled = Some(Instant::now());
                }
            }
        }
        egui::Panel::bottom("status")
            .resizable(true)
            .default_size(76.)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if let Some(job) = &self.job {
                            ui.spinner();
                            let stage = match job.kind {
                                JobKind::Calculation => "Preparing / solving",
                                JobKind::Screen => "Screening impurities",
                                JobKind::Data => "Downloading / verifying",
                                JobKind::Transport => "Reading / checking transport",
                                JobKind::Command(command) => command.label(),
                            };
                            let progress = match (job.kind, &self.command_progress.2) {
                                (JobKind::Command(_), Some(p)) => match p.total {
                                    Some(total) => {
                                        format!(" · {} of at most {total} {}", p.done, p.note)
                                    }
                                    None => format!(" · {} {}", p.done, p.note),
                                },
                                _ => String::new(),
                            };
                            ui.label(format!(
                                "{stage}{progress} · {:.0}s",
                                job.started.elapsed().as_secs_f64()
                            ));
                            if matches!(
                                job.kind,
                                JobKind::Calculation | JobKind::Screen | JobKind::Command(_)
                            ) && ui.button("Cancel calculation").clicked()
                            {
                                if let Some(handle) = &job.handle {
                                    handle.request_cancel();
                                }
                                if let Some(job) = &mut self.job {
                                    job.cancelled = true;
                                }
                                self.status =
                                    "Cancellation requested; stopping the isolated worker…".into();
                                self.error = false;
                            }
                        }
                        ui.colored_label(
                            if self.error {
                                if ui.visuals().dark_mode {
                                    Color32::from_rgb(255, 145, 135)
                                } else {
                                    Color32::from_rgb(160, 40, 35)
                                }
                            } else {
                                ui.visuals().text_color()
                            },
                            &self.status,
                        );
                    });
                });
            });
        self.navigation(ui);
        let before = self.document.clone();
        egui::CentralPanel::default().show(ui,|ui|{
            let mut area=egui::ScrollArea::vertical().id_salt(("page",self.page));
            // a capture can show the lower part of a long page: ACTINV_GUI_CAPTURE_SCROLL pixels down
            if let Some(offset)=self.capture.as_ref().and(std::env::var("ACTINV_GUI_CAPTURE_SCROLL").ok()).and_then(|v|v.parse::<f32>().ok()){area=area.vertical_scroll_offset(offset);}
            area.show(ui,|ui|{
                ui.add_space(12.);
                if self.raw_dirty && self.page.group()==Group::Setup{ui.colored_label(BLUE,"Apply or discard your pending edits in Advanced JSON to resume editing here.");}
                ui.add_enabled_ui(!self.raw_dirty||self.page.group()!=Group::Setup,|ui|{self.page_body(ui);});
            });
        });
        if before != self.document {
            self.undo.push(before);
            if self.undo.len() > 100 {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
        if self.help {
            egui::Window::new("Help & walkthroughs")
                .collapsible(false)
                .resizable(false)
                .default_width(430.)
                .show(&ctx, |ui| {
                    ui.heading("Let’s walk through ACTINV");
                    ui.label("Each tour highlights one control at a time. Use it, or press Next; Esc leaves the tour.");
                    ui.horizontal(|ui| {
                        ui.label("Interface size");
                        let mut zoom = ctx.zoom_factor();
                        if ui.add(egui::Slider::new(&mut zoom, 0.8..=2.).text("Scale")).changed() {
                            ctx.set_zoom_factor(zoom);
                        }
                    });
                    if ui.button("Start: create and run a calculation").clicked() {
                        self.help = false;
                        self.tour.start(false);
                    }
                    if ui.button("Start: understand and export results").clicked() {
                        self.help = false;
                        self.tour.start(true);
                    }
                    ui.separator();
                    ui.label("Shortcuts: Ctrl/Cmd+O opens a problem; Ctrl/Cmd+I imports a FISPACT-II deck; Ctrl/Cmd+S saves; F1 opens Help.");
                    ui.hyperlink_to("Learn ACTINV (course)", "https://actinv.avilalabs.org/learn/");
                    ui.hyperlink_to("Handbook", "https://actinv.avilalabs.org/docs/");
                    ui.hyperlink_to("Problem specification", "https://actinv.avilalabs.org/docs/specification.html");
                    ui.hyperlink_to("Nuclear data", "https://actinv.avilalabs.org/docs/data.html");
                    ui.hyperlink_to("Scope and qualification", "https://actinv.avilalabs.org/docs/qualification.html");
                    if ui.button("Close help").clicked() {
                        self.help = false;
                    }
        });
        }
        if let Some(pending) = self.pending {
            egui::Modal::new(egui::Id::new("unsaved")).show(&ctx,|ui|{ui.heading("Keep your work?");ui.label(if self.job.is_some(){"Background work is still running. Closing the application will interrupt it."}else{"Your problem has unsaved changes. Save them before continuing, or explicitly discard them."});ui.horizontal(|ui|{
            if ui.button("Cancel").clicked(){self.pending=None;}
            if ui.button("Discard and continue").clicked(){self.pending=None;if matches!(pending,Pending::Close){self.stop_calculation_for_close();self.allow_close=true;ctx.send_viewport_cmd(egui::ViewportCommand::Close);}else{self.perform(pending);}}
            if ui.button("Save and continue").clicked()&&self.save_problem(){self.pending=None;if matches!(pending,Pending::Close){self.stop_calculation_for_close();self.allow_close=true;ctx.send_viewport_cmd(egui::ViewportCommand::Close);}else{self.perform(pending);}}
        });});
        }
        self.import_dialog(&ctx);
        self.tour.show(&ctx);
        if let Some(action) = self.result_guard {
            egui::Modal::new(egui::Id::new("unsaved-result")).show(&ctx, |ui| {
                ui.heading("Keep your calculation result?");
                ui.label("Save the complete result before replacing it or closing ACTINV. Saving the problem does not save the result.");
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() { self.result_guard = None; }
                    if ui.button("Save result…").clicked() { self.save_result(); }
                    if ui.button(if self.result_unsaved { "Discard result and continue" } else { "Continue" }).clicked() {
                        self.result_unsaved = false;
                        self.result_guard = None;
                        match action {
                            ResultAction::Run => self.run(&ctx),
                            ResultAction::Open => self.open_result(&ctx, false),
                            ResultAction::Tutorial => { self.result = Some(model::tutorial_result()); self.result_problem = None; self.step=0; self.selected.clear(); self.comparison=None; self.page=Page::Summary; self.reset_plot=true; self.tour.start(true); },
                            ResultAction::Close => { if self.dirty() || self.job.is_some() { self.pending = Some(Pending::Close); } else { self.allow_close=true; ctx.send_viewport_cmd(egui::ViewportCommand::Close); } },
                        }
                    }
                });
            });
        }
        if let Some(capture) = &mut self.capture {
            capture.finish(&ctx);
        }
    }
}

fn path_field(ui: &mut egui::Ui, label: &str, value: &mut Value, platform: &dyn Platform) {
    ui.label(label);
    ui.horizontal(|ui| {
        let mut s = value.as_str().unwrap_or("").to_owned();
        if ui
            .add(
                egui::TextEdit::singleline(&mut s)
                    .desired_width((ui.available_width() - 100.).max(160.)),
            )
            .changed()
        {
            *value = s.into();
        }
        if ui.button("Browse…").clicked() {
            if let Some(p) = platform.pick_file(Dialog::new()) {
                *value = p.to_string_lossy().into_owned().into();
            }
        }
    });
}
