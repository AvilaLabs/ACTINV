//! The home page and the helpers every setup page shares: editors, new and example problems, the tutorial.

use super::*;

impl Workbench {
    /// Setup editors pause while raw JSON edits are pending, as on the desktop.
    pub(super) fn editors(
        &mut self,
        ui: &mut egui::Ui,
        body: impl FnOnce(&mut Self, &mut egui::Ui),
    ) {
        if self.raw_dirty {
            ui.label("JSON edits are pending on Advanced JSON. Apply or discard them to use the other editors.");
        }
        ui.add_enabled_ui(!self.raw_dirty, |ui| body(self, ui));
    }

    pub(super) fn load_example(&mut self) {
        if self.replace_problem_allowed() {
            self.problem = model::example();
            self.saved = self.problem.clone();
            self.raw_dirty = false;
            self.raw.clear();
            self.raw_source = Value::Null;
            self.page = Page::CheckRun;
            self.report(Ok("Iron example loaded: 1 g of iron, 5 minutes at the FNS 14 MeV source, then cooling.".into()));
        }
    }

    pub(super) fn new_problem(&mut self) {
        if self.replace_problem_allowed() {
            self.problem = model::blank();
            // nothing to download yet: the first download is the first save
            self.saved = Value::Null;
            self.raw_dirty = false;
            self.raw.clear();
            self.raw_source = Value::Null;
            self.page = Page::Material;
            self.report(Ok("New problem. Fill in the material, the irradiation and the source; each step is ticked when it is complete.".into()));
        }
    }

    pub(super) fn tutorial(&mut self) {
        self.result = Some(model::tutorial_result());
        self.comparison = None;
        self.step = 0;
        self.selected.clear();
        self.page = Page::Summary;
        self.report(Ok(
            "Tutorial: a fictional nuclide with a one-hour half-life. These are teaching values."
                .into(),
        ));
    }

    /// The home page: ways to begin, what is open, and where calculations run.
    pub(super) fn start(&mut self, ui: &mut egui::Ui) {
        let accent = visuals::accent(ui);
        visuals::heading(
            ui,
            "Welcome to ACTINV",
            "What a material becomes under irradiation, and how it cools: activity, decay heat, dose and waste class.",
        );
        ui.group(|ui| {
            ui.set_width(ui.available_width());
            ui.strong(if self.browser_pack.get() == Some(true) {
                "This browser workbench prepares, runs and explores problems"
            } else {
                "This browser workbench prepares problems and explores results"
            });
            if self.browser_pack.get() == Some(true) {
                ui.label("Set up a problem here and run it in this browser on Check & run, or download it and run it with the desktop app or `actinv run` on your computer.");
            } else {
                ui.label("Calculations run in the desktop app or with `actinv run` on your computer. Set up a problem here, download it, run it there, then open the result here or in the app.");
            }
            ui.horizontal_wrapped(|ui| {
                ui.hyperlink_to("Download ACTINV for your computer", "./download/");
                ui.label("·");
                ui.hyperlink_to("Command-line guide", "./docs/cli.html");
            });
            ui.add_space(6.);
            ui.label("See what it computes without installing anything: these results were solved ahead of time.");
            for example in &EXAMPLES {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(example.button).clicked() {
                        self.open_example(example, ui.ctx());
                    }
                    ui.weak(example.text);
                });
            }
        });
        ui.add_space(12.);
        ui.label(RichText::new("START A PROBLEM").small().color(accent));
        let picked = card_grid(
            ui,
            &[
                ("New problem", "Start from nothing: pick a material, an irradiation and a source. Nothing is filled in for you.", "New problem"),
                ("From the iron example", "1 g of iron, 5 minutes at the FNS 14 MeV neutron source, then an hour of cooling.", "Load iron example"),
                ("Open a problem", "An ACTINV problem JSON from your computer, or one written by `actinv new`.", "Open problem…"),
                ("Import a FISPACT-II deck", "Convert an input deck. A report shows what was mapped and what you still need to add.", "Import deck…"),
            ],
            4,
        );
        match picked {
            Some(1) => self.load_example(),
            Some(0) => self.new_problem(),
            Some(2) => self.pick(FileKind::Problem, &["json"], ui.ctx()),
            Some(3) => {
                self.import.get_or_insert_with(ImportState::default);
            }
            _ => {}
        }
        ui.add_space(16.);
        if let Some(page) =
            crate::views::questions::show(ui, |page| browser_pages().any(|p| p == page))
        {
            self.page = page;
        }
        ui.add_space(16.);
        ui.columns(2, |columns| {
            let ui = &mut columns[0];
            ui.label(RichText::new("CURRENT PROBLEM").small().color(accent));
            ui.group(|ui| {
                ui.set_width(ui.available_width());
                ui.strong(self.problem["title"].as_str().unwrap_or("Untitled problem"));
                let lines = check::assess(&self.problem);
                for line in &lines {
                    let text = RichText::new(&line.text);
                    let text = if line.ready {
                        text
                    } else {
                        text.color(ui.visuals().error_fg_color)
                    };
                    visuals::unjustified(ui, text);
                }
                ui.horizontal_wrapped(|ui| {
                    let (label, page) = match lines.iter().find(|line| !line.ready) {
                        Some(line) => ("Fix what is missing >", page_for(line.target)),
                        None => ("Check & download >", Page::CheckRun),
                    };
                    if ui.button(label).clicked() {
                        self.page = page;
                    }
                    if ui.button("Edit from step 1").clicked() {
                        self.page = Page::Material;
                    }
                });
            });
            let ui = &mut columns[1];
            ui.label(RichText::new("RESULTS").small().color(accent));
            ui.group(|ui| {
                ui.set_width(ui.available_width());
                match &self.result {
                    Some(result) => {
                        ui.strong(&result.label);
                        if let Some(title) = result.value["spec_title"].as_str() {
                            ui.label(title);
                        }
                        ui.horizontal(|ui| {
                            if ui.button("View summary >").clicked() {
                                self.page = Page::Summary;
                            }
                        });
                    }
                    None => {
                        visuals::unjustified(
                            ui,
                            "Open a result saved from ACTINV to explore it here.",
                        );
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Open result…").clicked() {
                                self.pick(FileKind::Result, &["json"], ui.ctx());
                            }
                            if ui
                                .button("Try the results tutorial")
                                .on_hover_text("A fictional nuclide with teaching values")
                                .clicked()
                            {
                                self.tutorial();
                            }
                        });
                    }
                }
            });
        });
        ui.add_space(16.);
        ui.group(|ui| {
            ui.set_width(ui.available_width());
            ui.strong("Your files stay on your device");
            ui.label("Drop a problem, result, waste spec or FISPACT-II deck anywhere in this window; files are read locally in the browser and never uploaded. Download any edits before closing the tab; the browser asks first while edits are unsaved.");
        });
    }
}
