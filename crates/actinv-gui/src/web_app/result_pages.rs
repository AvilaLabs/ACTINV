//! The results pages: the result bar, summary, charts, tables, photons, pathways, export and ledger.

use super::*;

impl Workbench {
    /// The bar every results page shows: file actions, the loaded result and the step slider.
    pub(super) fn result_bar(&mut self, ui: &mut egui::Ui) {
        let mut exported = None;
        ui.horizontal_wrapped(|ui| {
            if ui.button("Open result…").clicked() {
                self.pick(FileKind::Result, &["json"], ui.ctx());
            }
            if ui
                .add_enabled(self.result.is_some(), egui::Button::new("Compare with…"))
                .clicked()
            {
                self.pick(FileKind::Compare, &["json"], ui.ctx());
            }
            if self.comparison.is_some() && ui.button("Remove comparison").clicked() {
                self.comparison = None;
            }
            if let Some(result) = &self.result {
                if ui
                    .button("Download result")
                    .on_hover_text(
                        "The complete result JSON: every step, the ledger and the certificate.",
                    )
                    .clicked()
                {
                    exported = Some(
                        serde_json::to_vec_pretty(&result.value)
                            .map_err(|error| error.to_string())
                            .and_then(|bytes| web::download("result.json", &bytes)),
                    );
                }
                if self.page != Page::Export
                    && ui
                        .button("Export…")
                        .on_hover_text("A report, charts and tables in one zip")
                        .clicked()
                {
                    self.page = Page::Export;
                }
            }
        });
        if let Some(exported) = exported {
            self.report(exported.map(|()| "Download started.".into()));
        }
        let Some(result) = &self.result else {
            return;
        };
        let steps = result.steps().len();
        self.step = self.step.min(steps.saturating_sub(1));
        // one line names the result: its title, then the file it came from
        ui.horizontal_wrapped(|ui| match result.value["spec_title"].as_str() {
            Some(title) => {
                ui.label(RichText::new(title).strong());
                ui.label(RichText::new(format!("· {}", result.label)).weak());
            }
            None => {
                ui.label(RichText::new(&result.label).strong());
            }
        });
        if let Some(other) = &self.comparison {
            ui.label(format!(
                "Comparison: {} · absolute physical time; normalization is as recorded in each result",
                other.label
            ));
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Computed step");
            ui.add(
                egui::Slider::new(&mut self.step, 0..=steps.saturating_sub(1))
                    .custom_formatter(|v, _| format!("{}", v as usize + 1)),
            );
            // the time in words; the exact time on hover
            ui.label(format!(
                "of {steps} · {}",
                crate::views::summary::when(result, self.step)
            ))
            .on_hover_text(format!(
                "t = {:.6e} s from the start of the schedule",
                model::number(&result.steps()[self.step]["t_s"])
            ));
        });
        ui.add_space(8.);
    }

    /// Heading, result bar and the empty state of a results page. True when a result is loaded.
    pub(super) fn result_page(&mut self, ui: &mut egui::Ui, title: &str, subtitle: &str) -> bool {
        visuals::heading(ui, title, subtitle);
        self.result_bar(ui);
        if self.result.is_none() {
            ui.group(|ui| {
                ui.add_space(30.);
                ui.heading("Your results will appear here");
                ui.label("Open a result saved from ACTINV to explore activity, decay heat, dose and the nuclide inventory.");
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Open result…").clicked() {
                        self.pick(FileKind::Result, &["json"], ui.ctx());
                    }
                    if ui.button("Try the results tutorial").clicked() {
                        self.tutorial();
                    }
                    if ui.button("Set up a problem >").clicked() {
                        self.page = Page::CheckRun;
                    }
                });
                ui.add_space(30.);
            });
            return false;
        }
        true
    }

    pub(super) fn summary_page(&mut self, ui: &mut egui::Ui) {
        if !self.result_page(
            ui,
            "Summary",
            "The main answers at the selected time, how they change as the material cools, and what dominates them.",
        ) {
            return;
        }
        let Some(result) = &self.result else {
            return;
        };
        match summary::show(ui, result, self.comparison.as_ref(), self.step) {
            SummaryAction::None => {}
            SummaryAction::Step(step) => self.step = step,
            SummaryAction::Open(page) => self.page = page,
            SummaryAction::Follow(nuclide) => {
                self.selected = nuclide;
                self.metric = 0;
                self.page = Page::Charts;
            }
        }
    }

    /// Back and Continue between the numbered setup steps.
    pub(super) fn step_footer(&mut self, ui: &mut egui::Ui) {
        let Some(number) = self.page.step() else {
            return;
        };
        ui.add_space(20.);
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if number > 1 && ui.button("< Back").clicked() {
                self.page = Page::STEPS[number - 2];
            }
            if let Some(next) = self.page.next_step() {
                if ui
                    .button(format!("Continue to {} >", next.label().to_lowercase()))
                    .clicked()
                {
                    self.page = next;
                }
            }
            ui.label(RichText::new(format!("Step {number} of {}", Page::STEPS.len())).weak());
        });
    }

    pub(super) fn charts(&mut self, ui: &mut egui::Ui) {
        if !self.result_page(
            ui,
            "Time history",
            "Follow activity, decay heat and inventory through time, and pick the step to inspect.",
        ) {
            return;
        }
        let accent = visuals::accent(ui);
        let Some(result) = &self.result else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            for (i, label) in METRICS.iter().enumerate() {
                ui.selectable_value(&mut self.metric, i, *label);
            }
            ui.checkbox(&mut self.log_time, "Log time");
        });
        if !self.selected.is_empty() {
            ui.horizontal(|ui| {
                ui.label(format!("Selected: {}", self.selected));
                if ui.small_button("Clear selection").clicked() {
                    self.selected.clear();
                }
            });
        }
        let log_time = self.log_time;
        let metric = self.metric;
        let plot_time = |t: f64| if log_time { t.log10() } else { t };
        let points = |doc: &ResultDocument| -> Vec<[f64; 2]> {
            doc.steps()
                .iter()
                .filter(|step| !log_time || model::number(&step["t_s"]) > 0.)
                .map(|step| {
                    [
                        plot_time(model::number(&step["t_s"])),
                        model::metric(step, metric, &self.selected),
                    ]
                })
                .collect()
        };
        // The recorded MF=33 normal interval of the plotted response, when the result has one.
        let response_key = match metric {
            1 => Some("heat.total".to_owned()),
            0 if !self.selected.is_empty() => Some(format!("activity:{}", self.selected)),
            _ => None,
        };
        let band = response_key.as_ref().and_then(|key| {
            result
                .steps()
                .iter()
                .filter(|step| !log_time || model::number(&step["t_s"]) > 0.)
                .map(|step| {
                    let interval = &step["uncertainty"]["responses"][key]["normal_interval"];
                    Some((
                        plot_time(step["t_s"].as_f64()?),
                        interval[0].as_f64()?,
                        interval[1].as_f64()?,
                    ))
                })
                .collect::<Option<Vec<_>>>()
        });
        if band.is_some() {
            ui.label("Shaded band: recorded MF=33 normal interval. Confidence and coverage are in the uncertainty record on Ledger & certificate.");
        }
        let chart = Plot::new(("history", metric, log_time, &self.selected))
            .height(270.)
            .allow_scroll(false)
            .legend(Legend::default())
            .x_axis_label(if log_time {
                "log10(Time / s)"
            } else {
                "Time (s)"
            })
            .y_axis_label(METRICS[metric])
            .show(ui, |plot| {
                if let Some(band) = &band {
                    let xs: Vec<_> = band.iter().map(|b| b.0).collect();
                    let lower: Vec<_> = band.iter().map(|b| b.1).collect();
                    let upper: Vec<_> = band.iter().map(|b| b.2).collect();
                    plot.add(
                        egui_plot::FilledArea::new("MF=33 normal interval", &xs, &lower, &upper)
                            .fill_color(accent.gamma_multiply(0.2)),
                    );
                }
                plot.line(Line::new(&result.label, points(result)).color(accent));
                if let Some(comparison) = &self.comparison {
                    plot.line(
                        Line::new(&comparison.label, points(comparison))
                            .color(Color32::from_rgb(198, 104, 25)),
                    );
                }
                let selected_t = model::number(&result.steps()[self.step]["t_s"]);
                if !log_time || selected_t > 0. {
                    plot.vline(
                        egui_plot::VLine::new("Selected step", plot_time(selected_t))
                            .color(Color32::GRAY),
                    );
                }
                if plot.response().clicked() {
                    plot.pointer_coordinate().map(|c| c.x)
                } else {
                    None
                }
            });
        if let Some(time) = chart.inner {
            self.step = result
                .steps()
                .iter()
                .enumerate()
                .filter(|(_, step)| !log_time || model::number(&step["t_s"]) > 0.)
                .min_by(|(_, a), (_, b)| {
                    (plot_time(model::number(&a["t_s"])) - time)
                        .abs()
                        .total_cmp(&(plot_time(model::number(&b["t_s"])) - time).abs())
                })
                .map(|(i, _)| i)
                .unwrap_or(0);
        }
        if self.comparison.is_some() {
            ui.label("Comparison uses each file's recorded normalization and absolute time. Check that the material, inputs, and schedules are comparable.");
        }
        if log_time {
            ui.small("Zero-time points are omitted from the logarithmic plot. Exports retain physical time.");
        }
        let step = &result.steps()[self.step];
        ui.collapsing("Which nuclides dominate activity?", |ui| {
            visuals::contributors(ui, step, &mut self.selected);
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("Activity  {:.4e} Bq/g", model::metric(step, 0, "")));
            ui.separator();
            ui.label(format!("Heat  {:.4e} W/g", model::metric(step, 1, "")));
            ui.separator();
            ui.label(format!(
                "Inventory  {:.4e} atoms/g",
                model::metric(step, 2, "")
            ));
        });
    }

    pub(super) fn tables_page(&mut self, ui: &mut egui::Ui) {
        if !self.result_page(
            ui,
            "Nuclides",
            "The inventory, totals, dominant nuclides and the other report tables for the selected step.",
        ) {
            return;
        }
        let Some(result) = &self.result else {
            return;
        };
        match tables::show(ui, result, self.step, &mut self.tables) {
            TablesAction::None => {}
            TablesAction::EnableSummary => {
                if self.raw_dirty {
                    self.report(Err("Apply or discard the JSON edits first.".into()));
                } else {
                    // An empty object takes every summary default.
                    self.problem["summary"] = json!({});
                    self.report(Ok("Added `summary: {}` to the problem. The browser does not run the solver: download the problem and run it with the desktop app or the CLI, then open the new result here.".into()));
                }
            }
            TablesAction::Export {
                file_name,
                contents,
            } => {
                let saved = web::download(&file_name, contents.as_bytes());
                self.report(saved.map(|()| "Download started.".into()));
            }
        }
    }

    pub(super) fn photons_page(&mut self, ui: &mut egui::Ui) {
        if !self.result_page(
            ui,
            "Photons & dose",
            "Decay photon groups and dose rates for the selected step, and dose against cooling time.",
        ) {
            return;
        }
        let Some(result) = &self.result else {
            return;
        };
        match photons::show(ui, result, self.step, &mut self.photons) {
            PhotonsAction::None => {}
            PhotonsAction::Open(target) => self.page = page_for(target),
            PhotonsAction::Export {
                file_name,
                contents,
            } => {
                let saved = web::download(&file_name, contents.as_bytes());
                self.report(saved.map(|()| "Download started.".into()));
            }
        }
    }

    pub(super) fn pathways_page(&mut self, ui: &mut egui::Ui) {
        if !self.result_page(
            ui,
            "Pathways",
            "How the selected nuclides are produced: first products and full routes.",
        ) {
            return;
        }
        let Some(result) = &self.result else {
            return;
        };
        match pathways::show(ui, result, self.step, &mut self.pathways) {
            PathwaysAction::None => {}
            PathwaysAction::Open(target) => self.page = page_for(target),
        }
    }

    pub(super) fn export_page(&mut self, ui: &mut egui::Ui) {
        if !self.result_page(
            ui,
            "Export",
            "Save what this result answers: a report to read and share, charts and tables for your own documents, a photon source for transport, and the files to rerun or reuse it.",
        ) {
            return;
        }
        let Some(result) = &self.result else {
            return;
        };
        let context = crate::views::export::Context {
            // results reach the browser as files, so the problem that produced one is not known
            problem: None,
            waste: None,
            step: self.step,
            save_label: "Download .zip",
        };
        if let crate::views::export::ExportAction::Save { name, files } =
            crate::views::export::show(ui, result, &mut self.export, &context)
        {
            let zip = crate::views::export::zip(&files);
            let saved = web::download(&format!("{name}.zip"), &zip).map(|()| {
                format!(
                    "Downloading {name}.zip with {} files. Open report.html from it to read or print the report.",
                    files.len()
                )
            });
            self.export.message = Some(saved.clone());
            self.report(saved);
        }
    }

    pub(super) fn ledger_page(&mut self, ui: &mut egui::Ui) {
        if !self.result_page(
            ui,
            "Evidence",
            "The ledger of missing data and approximations, and the certificate of inputs and data behind the answer.",
        ) {
            return;
        }
        let Some(result) = &self.result else {
            return;
        };
        ui.add(
            egui::TextEdit::singleline(&mut self.ledger_filter)
                .hint_text("Filter evidence by field or value…")
                .desired_width(360.),
        );
        if self.ledger_filter.is_empty() {
            visuals::json_tree(ui, "Ledger", &result.value["ledger"]);
            visuals::json_tree(ui, "Certificate", &result.value["certificate"]);
        } else {
            let query = self.ledger_filter.to_lowercase();
            let mut found = false;
            for section in ["ledger", "certificate"] {
                ui.heading(section);
                if let Some(entries) = result.value[section].as_object() {
                    for (key, value) in entries {
                        if key.to_lowercase().contains(&query)
                            || value.to_string().to_lowercase().contains(&query)
                        {
                            found = true;
                            visuals::json_tree(ui, key, value);
                        }
                    }
                }
            }
            if !found {
                ui.label("No matching evidence fields. Try a nuclide name, a file hash, or a category such as decay.");
            }
        }
        // The MF=33 record of the selected step; the shaded band on Charts is drawn from it.
        if let Some(step) = result.steps().get(self.step) {
            if !step["uncertainty"].is_null() {
                visuals::json_tree(ui, "Uncertainty record", &step["uncertainty"]);
            }
        }
    }
}
