//! The study pages: certify, optimize, compare, maintenance and impurities.

use super::*;

impl Workbench {
    /// The waste class page: a viewer for waste results and an editor for waste specs. The
    /// browser never classifies; the evaluator runs in the desktop app and the CLI.
    pub(super) fn certify_page(&mut self, ui: &mut egui::Ui) {
        use crate::views::certify::{self, CertifyAction};
        visuals::heading(
            ui,
            "Certify",
            "Does the design meet its limits once the nuclear-data uncertainty is counted, and which measurement would narrow the answer most?",
        );
        match certify::show(ui, &self.problem, &mut self.certify, false, false) {
            CertifyAction::None => {}
            CertifyAction::Open(target) => self.page = page_for(target),
            CertifyAction::Certify => {
                let times = certify::step_times(&self.problem);
                let saved = certify::decide_spec(self.problem.clone(), &self.certify.limits, &times, self.certify.top)
                    .and_then(|decision| serde_json::to_string_pretty(&decision).map_err(|e| e.to_string()))
                    .and_then(|text| web::download("decision.json", text.as_bytes()))
                    .map(|()| "Download started. Run `actinv decide decision.json verdict.json` where the nuclear data and the covariance file are installed.".to_owned());
                self.report(saved);
            }
        }
    }

    /// Optimize: the browser sets up the search and downloads it with the problem beside it.
    pub(super) fn optimize_page(&mut self, ui: &mut egui::Ui) {
        use crate::views::optimize::{self, OptimizeAction};
        visuals::heading(ui, "Optimize", optimize::QUESTION);
        match optimize::show(ui, &self.problem, &mut self.optimize, false, false) {
            OptimizeAction::None | OptimizeAction::UseDesign(..) => {}
            OptimizeAction::Open(target) => self.page = page_for(target),
            OptimizeAction::Search => {
                let times = crate::views::certify::step_times(&self.problem);
                let saved = optimize::optimize_spec(self.problem.clone(), &self.problem, &self.optimize, &times)
                    .and_then(|(search, args)| {
                        let pretty = |v: &serde_json::Value| serde_json::to_string_pretty(v).map_err(|e| e.to_string());
                        web::download("search.json", pretty(&search)?.as_bytes())?;
                        web::download("base_spec.json", pretty(&args["base_spec"])?.as_bytes())
                    })
                    .map(|()| "Two downloads started: search.json and base_spec.json. Keep them in one folder and run `actinv optimize search.json out` where the nuclear data are installed.".to_owned());
                self.report(saved);
            }
        }
    }

    /// Compare: the browser sets up the study and downloads it.
    pub(super) fn compare_page(&mut self, ui: &mut egui::Ui) {
        use crate::views::compare::{self, CompareAction};
        visuals::heading(ui, "Compare", compare::QUESTION);
        match compare::show(ui, &self.problem, &mut self.compare, false, false) {
            CompareAction::None => {}
            CompareAction::Open(target) => self.page = page_for(target),
            CompareAction::Compare => {
                let saved = compare::study_spec(&self.problem, &self.problem, &self.compare)
                    .and_then(|study| serde_json::to_string_pretty(&study).map_err(|e| e.to_string()))
                    .and_then(|text| web::download("compare.json", text.as_bytes()))
                    .map(|()| "Download started. Run `actinv study run compare.json out` where the nuclear data are installed.".to_owned());
                self.report(saved);
            }
        }
    }

    pub(super) fn maintenance_page(&mut self, ui: &mut egui::Ui) {
        use crate::views::maintenance::{self, MaintenanceAction};
        visuals::heading(ui, "Maintenance", maintenance::QUESTION);
        ui.label("Files you add are read here in the browser and never uploaded.");
        match maintenance::show(ui, &mut self.maintenance, self.result.as_ref()) {
            MaintenanceAction::None => {}
            MaintenanceAction::OpenResult => self.pick(FileKind::Result, &["json"], ui.ctx()),
            MaintenanceAction::AddFile => self.pick(FileKind::DoseRates, &["json"], ui.ctx()),
            MaintenanceAction::GoTo(target) => self.page = page_for(target),
            MaintenanceAction::SaveResult => {
                if let Some(result) = maintenance::result_document(&self.maintenance) {
                    let saved = serde_json::to_string_pretty(&result)
                        .map_err(|e| e.to_string())
                        .and_then(|text| web::download("maintenance-result.json", text.as_bytes()))
                        .map(|()| "Download started.".to_owned());
                    self.report(saved);
                }
            }
        }
    }

    pub(super) fn impurities_page(&mut self, ui: &mut egui::Ui) {
        use crate::views::impurities::{self, Context, ImpuritiesAction};
        visuals::heading(
            ui,
            "Impurities",
            "Which trace elements drive activity, heat, dose or waste class, the worst case over their specified ranges, and how far each may rise before a limit is reached.",
        );
        let context = Context {
            can_screen: false,
            running: false,
        };
        match impurities::show(ui, &self.problem, &mut self.impurities, &context) {
            ImpuritiesAction::None | ImpuritiesAction::Screen => {}
            ImpuritiesAction::SaveScreen => {
                let saved = impurities::screen_document(
                    &self.impurities,
                    &self.problem,
                    self.problem.clone(),
                )
                .and_then(|screen| {
                    serde_json::to_string_pretty(&screen).map_err(|e| e.to_string())
                })
                .and_then(|text| web::download("impurities.json", text.as_bytes()))
                .map(|()| {
                    "Download started. Keep impurities.json beside the nuclear data the problem names, and run `actinv impurities impurities.json result.json`.".to_owned()
                });
                self.impurities.message = Some(saved.clone());
                self.report(saved);
            }
            ImpuritiesAction::OpenResult => {
                self.pick(FileKind::ScreenResult, &["json"], ui.ctx());
            }
            ImpuritiesAction::SaveResult => {
                if let Some((name, value)) = &self.impurities.result {
                    let saved = serde_json::to_string_pretty(value)
                        .map_err(|e| e.to_string())
                        .and_then(|text| web::download(name, text.as_bytes()))
                        .map(|()| "Download started.".to_owned());
                    self.report(saved);
                }
            }
            ImpuritiesAction::GoTo(target) => self.page = page_for(target),
        }
    }
}
