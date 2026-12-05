use crate::{
    model::{self, ResultDocument},
    nav::{Group, Page},
    views::{
        check::{self, CheckAction},
        import::{self, ImportAction, ImportSlot, ImportState},
        material::{self, MaterialState},
        outputs::{self, OutputsAction, OutputsState},
        pathways::{self, PathwaysAction, PathwaysState},
        photons::{self, PhotonsAction, PhotonsState},
        steps::{self, StepsAction, StepsState},
        summary::{self, SummaryAction},
        tables::{self, TablesAction, TablesState},
        waste::{self, Detected},
        waste_bounds,
        waste_forms::{self, Question},
        waste_package, waste_uncertainty, Marks, Picker, Pinned, Target,
    },
    visuals::{self, BLUE},
    web,
};
use actinv_core::spec::Spec;
use eframe::egui::{self, Color32, RichText};
use egui_plot::{Legend, Line, Plot};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::mpsc::{self, Receiver};

mod files;
mod pins;
mod result_pages;
mod run;
mod setup_pages;
mod shell;
mod start;
mod study_pages;
#[cfg(test)]
mod tests;
mod waste_pages;
mod widgets;

use self::files::*;
use self::pins::*;
use self::run::*;
use self::shell::*;
use self::waste_pages::*;
use self::widgets::*;

const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;
/// The library pack the browser runs from, beside the app: TENDL-2025 in 709 groups with the
/// ENDF/B-VIII.0 and JEFF-3.3 decay data (`actinv_core::pack`).
const BROWSER_PACK: &str = "./data/tendl-2025-neutron-709g";
/// The data a problem must name to run here: its library, then its decay files, each by catalog
/// id or file name.
const BROWSER_LIBRARY: (&str, &str) = ("tendl-2025-neutron-709g", "tendl-2025-neutron-709g.npz");
const BROWSER_DECAY: [(&str, &str); 2] = [
    ("endfb-viii-0-decay", "endf-b-viii-0_decay.dat"),
    ("jeff-3-3-decay", "jeff-3-3_decay.dat"),
];
/// Below this width the sidebar hides behind a Menu button so the page keeps its room.
const NARROW: f32 = 760.;

/// The studies the browser sets up, in the order the studies page lists them: page, card title,
/// what it answers.
const STUDIES: [(Page, &str, &str); 6] = [
    (Page::Waste, "Waste class", "Which class the waste falls in, which package takes it, over which ranges, and how sure."),
    (Page::Impurities, "Impurities", "Which trace elements drive activity, heat, dose or waste class, and how far each may rise."),
    (Page::Compare, "Compare", "How materials, spectra or irradiation lengths compare, every case solved the same way."),
    (Page::Certify, "Certify", "Whether the design meets its limits once the nuclear-data uncertainty is counted."),
    (Page::Optimize, "Optimize", "Which design, within the ranges you give, does best while meeting every limit."),
    (Page::Maintenance, "Maintenance", "When each job may start after shutdown, each crew's dose, and the wait of least cost."),
];

/// What a toolbar click asks for, applied after the bar is drawn.
enum ToolbarAction {
    Open,
    Import,
    Download,
    OpenResult,
}

pub struct Workbench {
    page: Page,
    problem: Value,
    saved: Value,
    raw: String,
    raw_dirty: bool,
    /// The problem `raw` was last rendered from; re-render only when it changes.
    raw_source: Value,
    result: Option<ResultDocument>,
    comparison: Option<ResultDocument>,
    pending_file: Option<Receiver<FileRead>>,
    status: String,
    error: bool,
    step: usize,
    metric: usize,
    selected: String,
    log_time: bool,
    ledger_filter: String,
    spectrum_text: String,
    material_view: MaterialState,
    certify: crate::views::certify::CertifyState,
    optimize: crate::views::optimize::OptimizeState,
    compare: crate::views::compare::CompareState,
    /// folding groups (Tools) the visitor opened
    nav_open: Vec<crate::nav::Group>,
    /// The studies page of cards is shown over `hub_from`; any other page change closes it.
    hub: bool,
    hub_from: Page,
    /// On a narrow window the sidebar hides behind the Menu button.
    menu_open: bool,
    source_view: crate::views::source::SourceState,
    steps: StepsState,
    outputs: OutputsState,
    tables: TablesState,
    photons: PhotonsState,
    pathways: PathwaysState,
    /// The waste result on the Waste class page: its file name and what it parsed to.
    waste_result: Option<(String, waste::WasteView, Value)>,
    /// The waste question open, the forms of the other three, and the results opened for them.
    waste_question: Question,
    waste_properties: waste_forms::Properties,
    waste_package: waste_package::PackageState,
    waste_bounds: waste_bounds::BoundsState,
    waste_sure: waste_uncertainty::SureState,
    waste_answers: Vec<(Question, String, Value)>,
    export: crate::views::export::ExportState,
    /// The waste spec in the editor on the Waste class page.
    waste_spec: String,
    impurities: crate::views::impurities::ImpuritiesState,
    maintenance: crate::views::maintenance::MaintenanceState,
    /// The deck import dialog while it is open.
    import: Option<ImportState>,
    dark: bool,
    suite: avila_account::ui_web::WebSuite,
    /// A calculation running in the browser's engine, its latest event and when it started (ms).
    browser_run: Option<(web::EngineRun, Option<web::EngineEvent>, f64)>,
    /// Whether this site serves the library pack; browser runs are offered only where it does.
    browser_pack: std::rc::Rc<std::cell::Cell<Option<bool>>>,
}

impl Workbench {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_theme(egui::ThemePreference::Light);
        cc.egui_ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = egui::vec2(10., 10.);
            style.spacing.button_padding = egui::vec2(12., 8.);
            style.visuals.selection.bg_fill = BLUE;
            style.visuals.selection.stroke.color = Color32::WHITE;
            style.visuals.hyperlink_color = if style.visuals.dark_mode {
                Color32::from_rgb(165, 178, 255)
            } else {
                BLUE
            };
        });
        let problem = model::example();
        Self {
            page: Page::Start,
            saved: problem.clone(),
            raw: String::new(),
            problem,
            raw_dirty: false,
            raw_source: Value::Null,
            result: None,
            comparison: None,
            pending_file: None,
            status: "Start from the iron example, open a problem or a result, or drop a file anywhere in this window.".into(),
            error: false,
            step: 0,
            metric: 0,
            selected: String::new(),
            log_time: false,
            ledger_filter: String::new(),
            spectrum_text: String::new(),
            material_view: MaterialState::default(),
            certify: Default::default(),
            optimize: Default::default(),
            compare: Default::default(),
            nav_open: Vec::new(),
            hub: false,
            hub_from: Page::Start,
            menu_open: false,
            source_view: Default::default(),
            steps: StepsState::default(),
            outputs: OutputsState::default(),
            tables: TablesState::default(),
            photons: PhotonsState::default(),
            pathways: PathwaysState::default(),
            waste_result: None,
            waste_question: Question::Class,
            waste_properties: waste_forms::Properties::default(),
            waste_package: waste_package::PackageState::default(),
            waste_bounds: waste_bounds::BoundsState::default(),
            waste_sure: waste_uncertainty::SureState::default(),
            waste_answers: Vec::new(),
            export: Default::default(),
            waste_spec: String::new(),
            impurities: Default::default(),
            maintenance: Default::default(),
            import: None,
            dark: false,
            suite: avila_account::ui_web::WebSuite::new(&cc.egui_ctx, "actinv"),
            browser_run: None,
            browser_pack: {
                let ctx = cc.egui_ctx.clone();
                web::reachable(&format!("{BROWSER_PACK}/graph.json"), move || ctx.request_repaint())
            },
        }
    }
}

/// Milliseconds on the page's clock.
fn now_ms() -> f64 {
    web_sys::window()
        .and_then(|window| window.performance())
        .map_or(0.0, |performance| performance.now())
}

impl eframe::App for Workbench {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll_browser_run();
        if let Some(rx) = &self.pending_file {
            match rx.try_recv() {
                Ok(read) => {
                    self.pending_file = None;
                    let result = read.and_then(|(kind, name, bytes)| self.load(kind, name, &bytes));
                    self.report(result);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending_file = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let drops = ctx.input(|input| input.raw.dropped_files.clone());
        let dropped = drops.len();
        if let Some(file) = drops.into_iter().next() {
            if self.pending_file.is_some() {
                return;
            }
            if dropped > 1 {
                // Only one file is read per drop; say so instead of discarding the rest silently.
                self.report(Err(format!(
                    "{dropped} files were dropped; only the first is opened. Drop one file at a time."
                )));
            }
            // With the import dialog open a drop is the deck; the other two files are chosen
            // with the dialog's buttons.
            let kind = if self.import.is_some() {
                FileKind::Import(ImportSlot::Deck)
            } else {
                FileKind::Auto
            };
            let (tx, rx) = mpsc::channel();
            self.pending_file = Some(rx);
            let ctx = ctx.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let name = file.path().to_string_lossy().into_owned();
                let result = if file
                    .web_file()
                    .is_some_and(|file| file.size() > MAX_FILE_BYTES as f64)
                {
                    Err(FILE_TOO_LARGE.into())
                } else {
                    file.bytes_async().await.map(|bytes| (kind, name, bytes))
                };
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let bottom = self.toolbar(ui);
        self.suite.prompt(ui.ctx(), bottom);
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.label(RichText::new(&self.status).color(if self.error {
                ui.visuals().error_fg_color
            } else {
                ui.visuals().text_color()
            }));
        });
        self.sidebar(ui);
        // a page change made anywhere else closes the studies page
        if self.hub && self.page != self.hub_from {
            self.hub = false;
        }
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                // At most 1100 wide, but never wider than the window: `set_max_width` alone widens
                // a narrower window's content past its edge, where it is clipped.
                ui.set_max_width(ui.available_width().min(1100.));
                if self.menu_open && ui.ctx().content_rect().width() < NARROW {
                    self.nav_list(ui, true);
                    return;
                }
                ui.add_space(16.);
                if self.hub {
                    self.studies_hub(ui);
                    return;
                }
                match self.page {
                    Page::Start => self.start(ui),
                    Page::Material => self.material_page(ui),
                    Page::Schedule => self.schedule_page(ui),
                    Page::Spectrum => self.spectrum_page(ui),
                    Page::Outputs => self.outputs_page(ui),
                    Page::CheckRun => self.check_run(ui),
                    Page::Summary => self.summary_page(ui),
                    Page::Charts => self.charts(ui),
                    Page::Tables => self.tables_page(ui),
                    Page::Photons => self.photons_page(ui),
                    Page::Pathways => self.pathways_page(ui),
                    Page::Ledger => self.ledger_page(ui),
                    Page::Export => self.export_page(ui),
                    Page::Waste => self.waste_page(ui),
                    Page::Impurities => self.impurities_page(ui),
                    Page::Certify => self.certify_page(ui),
                    Page::Optimize => self.optimize_page(ui),
                    Page::Compare => self.compare_page(ui),
                    Page::Maintenance => self.maintenance_page(ui),
                    Page::Data => self.data_page(ui),
                    Page::Advanced => self.advanced_page(ui),
                    // the browser never runs the solver
                    Page::Sweep | Page::Mesh | Page::Measurements => self.start(ui),
                }
                if self.page.group() == Group::Setup && self.page != Page::CheckRun {
                    self.step_footer(ui);
                }
            });
        });
        let ctx = ui.ctx().clone();
        self.import_dialog(&ctx);
    }
}
