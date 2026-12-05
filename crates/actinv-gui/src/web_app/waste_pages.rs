//! The Waste class page: the viewer for waste results and the forms for container, ranges and how sure.

use super::*;

/// The question a container, ranges or how-sure waste result answers, from its schema.
pub(super) fn waste_answer_question(value: &Value) -> Option<Question> {
    match value["schema"].as_str()? {
        "actinv-waste-package-1" => Some(Question::Container),
        "actinv-waste-bounds-result-1" => Some(Question::Ranges),
        "actinv-waste-uncertainty-result-1" => Some(Question::HowSure),
        _ => None,
    }
}

impl Workbench {
    pub(super) fn waste_page(&mut self, ui: &mut egui::Ui) {
        visuals::heading(
            ui,
            "Waste class",
            "Which waste question do you have? The browser sets each one up and reads its result; the desktop app and the `actinv waste` commands compute the answer.",
        );
        waste_forms::question_tiles(ui, &mut self.waste_question);
        match self.waste_question {
            Question::Class => self.waste_class(ui),
            Question::Container => self.waste_container(ui),
            Question::Ranges => self.waste_ranges(ui),
            Question::HowSure => self.waste_sure(ui),
        }
        let question = self.waste_question;
        if question != Question::Class {
            if let Some((_, name, value)) = self.waste_answers.iter().find(|(q, ..)| *q == question)
            {
                ui.add_space(12.);
                ui.separator();
                waste_forms::section(ui, "Answer", name);
                match question {
                    Question::Container => waste_package::show_result(ui, value),
                    Question::Ranges => waste_bounds::show_result(ui, value),
                    _ => waste_uncertainty::show_result(ui, value),
                }
            }
        }
    }

    pub(super) fn waste_class(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Open waste result…").clicked() {
                self.pick(FileKind::WasteResult, &["json"], ui.ctx());
            }
            if ui.button("Open waste spec…").clicked() {
                self.pick(FileKind::WasteSpec, &["json"], ui.ctx());
            }
        });
        ui.add_space(8.);
        match &self.waste_result {
            Some((name, parsed, value)) => {
                ui.label(RichText::new(name).strong());
                waste::show(ui, parsed);
                waste::show_intrusion(ui, value);
            }
            None => {
                ui.group(|ui| {
                    ui.add_space(30.);
                    ui.heading("Your waste result will appear here");
                    ui.label("Open an actinv-waste-result-1 file, an intrusion-screen result or a twin result with waste_classification. Dropping the file on the window works too.");
                    ui.add_space(30.);
                });
            }
        }
        ui.add_space(16.);
        self.waste_spec_editor(ui);
    }

    /// The download row under a browser waste form, and the button that opens its result.
    pub(super) fn waste_download_row(&mut self, ui: &mut egui::Ui, label: &str) -> bool {
        let mut download = false;
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui| {
            if waste_forms::primary(ui, true, label).clicked() {
                download = true;
            }
            if ui.button("Open its result…").clicked() {
                self.pick(FileKind::WasteAnswer, &["json"], ui.ctx());
            }
        });
        download
    }

    pub(super) fn waste_container(&mut self, ui: &mut egui::Ui) {
        let steps: Vec<(u64, String)> = self
            .result
            .as_ref()
            .map(|r| {
                r.steps()
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        (
                            s["step"].as_u64().unwrap_or(i as u64 + 1),
                            model::readable_time(model::number(&s["t_s"])),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        waste_package::show_form(ui, &mut self.waste_package, &steps, false);
        let declared: Vec<(u64, String)> = (1..=self.waste_package.declared_steps)
            .map(|n| (n, String::new()))
            .collect();
        let targets = self
            .waste_package
            .targets(if steps.is_empty() { &declared } else { &steps });
        let mut active = self.waste_package.declared_nuclides(&targets);
        if let Some(result) = self
            .result
            .as_ref()
            .filter(|_| self.waste_package.uses_this_result())
        {
            for step in result
                .steps()
                .iter()
                .enumerate()
                .filter(|(i, s)| targets.contains(&s["step"].as_u64().unwrap_or(*i as u64 + 1)))
            {
                for (name, a) in step.1["activity_Bq_per_g"]
                    .as_object()
                    .into_iter()
                    .flatten()
                {
                    if a.as_f64().is_some_and(|a| a > 0.) {
                        active.insert(name.clone());
                    }
                }
            }
        }
        waste_forms::section(ui, "Nuclide properties", "Z, half-life and alpha emission of every nuclide with activity. The browser has no decay data, so enter them here.");
        waste_forms::properties_card(
            ui,
            "package",
            &mut self.waste_properties,
            &active,
            &Value::Null,
            None,
        );
        if self.waste_download_row(ui, "Download the container spec") {
            let uses_result = self.waste_package.uses_this_result();
            let saved = self
                .waste_properties
                .map(&active)
                .and_then(|p| waste_package::package_spec(&self.waste_package, &targets, "result.json", p))
                .and_then(|spec| serde_json::to_string_pretty(&spec).map_err(|e| e.to_string()))
                .and_then(|text| web::download("package-spec.json", text.as_bytes()))
                .map(|()| {
                    if uses_result {
                        "Download started. Put the run result beside it as result.json and run `actinv waste package package-spec.json`.".to_owned()
                    } else {
                        "Download started. Run `actinv waste package package-spec.json`.".to_owned()
                    }
                });
            self.report(saved);
        }
    }

    pub(super) fn waste_ranges(&mut self, ui: &mut egui::Ui) {
        if self.waste_bounds.mass_g.is_none() {
            self.waste_bounds.mass_g = self.problem["material"]["mass_g"].as_f64();
            let density = self.problem["material"]["density_g_cm3"].as_f64();
            self.waste_bounds.component.density_g_cm3 = density.unwrap_or(0.);
            self.waste_bounds.component.use_density = density.is_some();
        }
        let steps: Vec<(u64, String)> = self
            .result
            .as_ref()
            .map(|r| {
                r.steps()
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (i as u64 + 1, model::readable_time(model::number(&s["t_s"]))))
                    .collect()
            })
            .unwrap_or_default();
        if let waste_bounds::BoundsAction::Fill {
            time,
            step,
            spread_pct,
        } = waste_bounds::show_form(ui, &mut self.waste_bounds, &steps)
        {
            if let Some(result) = &self.result {
                let activity: Vec<(String, f64)> = result
                    .steps()
                    .get(step)
                    .and_then(|s| s["activity_Bq_per_g"].as_object())
                    .into_iter()
                    .flatten()
                    .filter_map(|(n, a)| a.as_f64().map(|a| (n.clone(), a)))
                    .collect();
                self.waste_bounds.fill(time, &activity, spread_pct);
            }
        }
        let active = self.waste_bounds.nuclides();
        waste_forms::section(ui, "Nuclide properties", "Z, half-life and alpha emission of every nuclide with a range. The browser has no decay data, so enter them here.");
        waste_forms::properties_card(
            ui,
            "bounds",
            &mut self.waste_properties,
            &active,
            &Value::Null,
            None,
        );
        if self.waste_download_row(ui, "Download the ranges spec") {
            let saved = self
                .waste_properties
                .map(&active)
                .and_then(|p| waste_bounds::bounds_spec(&self.waste_bounds, p))
                .and_then(|spec| serde_json::to_string_pretty(&spec).map_err(|e| e.to_string()))
                .and_then(|text| web::download("bounds-spec.json", text.as_bytes()))
                .map(|()| "Download started. Run `actinv waste bounds bounds-spec.json`; it needs no nuclear data.".to_owned());
            self.report(saved);
        }
    }

    pub(super) fn waste_sure(&mut self, ui: &mut egui::Ui) {
        if let Some(why) = waste_uncertainty::unsupported(&self.problem) {
            waste_forms::card(ui, |ui| {
                ui.colored_label(ui.visuals().warn_fg_color, why);
            });
            return;
        }
        if self.waste_sure.component.density_g_cm3 == 0. {
            let density = self.problem["material"]["density_g_cm3"].as_f64();
            self.waste_sure.component.density_g_cm3 = density.unwrap_or(0.);
            self.waste_sure.component.use_density = density.is_some();
        }
        let steps: Vec<(u64, String)> = crate::views::certify::step_times(&self.problem)
            .into_iter()
            .enumerate()
            .map(|(i, t)| (i as u64 + 1, t.label))
            .collect();
        let mass = self.problem["material"]["mass_g"].as_f64().unwrap_or(1.);
        waste_uncertainty::show_form(ui, &mut self.waste_sure, &steps, mass, None);
        if self.waste_download_row(ui, "Download the sampling spec") {
            let targets: Vec<u64> = steps
                .iter()
                .map(|(n, _)| *n)
                .filter(|n| !self.waste_sure.skipped.contains(n))
                .collect();
            let pretty = |v: &Value| serde_json::to_string_pretty(v).map_err(|e| e.to_string());
            let saved = waste_uncertainty::uncertainty_spec(&self.waste_sure, "problem.json", &targets, mass)
                .and_then(|spec| {
                    web::download("uncertainty.json", pretty(&spec)?.as_bytes())?;
                    web::download("problem.json", pretty(&waste_uncertainty::sampled_problem(&self.problem))?.as_bytes())
                })
                .map(|()| "Two downloads started: uncertainty.json and problem.json. Keep them in one folder and run `actinv waste uncertainty uncertainty.json` where the nuclear data are installed.".to_owned());
            self.report(saved);
        }
    }

    pub(super) fn waste_spec_editor(&mut self, ui: &mut egui::Ui) {
        ui.strong("Waste spec");
        ui.label("An actinv-waste-spec-1 document names the run result it reads in `input`; keep that result next to the spec when you run it.");
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    self.waste_spec.trim().is_empty(),
                    egui::Button::new("Start from a skeleton"),
                )
                .clicked()
            {
                self.waste_spec = waste::SPEC_SKELETON.to_owned();
            }
            if ui.button("Check spec").clicked() {
                let checked = waste::check_spec(&self.waste_spec);
                self.report(checked.map(|()| {
                    "The waste spec has the expected structure. ACTINV checks the rest when it runs the spec.".into()
                }));
            }
            if ui.button("Download spec").clicked() {
                let saved = waste::check_spec(&self.waste_spec)
                    .and_then(|()| web::download("waste-spec.json", self.waste_spec.as_bytes()));
                self.report(saved.map(|()| "Download started.".into()));
            }
        });
        ui.add(
            egui::TextEdit::multiline(&mut self.waste_spec)
                .code_editor()
                .hint_text("Open an actinv-waste-spec-1 file, or start from a skeleton.")
                .desired_rows(18)
                .desired_width(f32::INFINITY),
        );
    }
}
