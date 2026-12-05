//! Waste class: the page opens on the waste question being asked. The class of this result builds
//! an ordinary `actinv-waste-spec-1` document from the run (with the draft intrusion screen when
//! asked) and hands it to the CLI's own evaluator, in process; a container and activity ranges do
//! the same with `actinv waste package` and `actinv waste bounds`; how sure the class is runs
//! `actinv waste uncertainty` in the isolated worker, since it solves the problem once per sample.
//! What each shows is read from the result its command writes.
use crate::{
    app::{heading, Desktop, JobKind as AppJobKind},
    jobs::Command,
    model::{self, ResultDocument},
    platform::Dialog,
    views::{
        certify, waste as view,
        waste_bounds::{self, BoundsAction},
        waste_forms::{self as forms, Question},
        waste_package::{self, PackageAction, Source},
        waste_uncertainty,
    },
};
use actinv_core::{
    run::PreparedRun,
    spec::Spec,
    waste::{normalize_nuclide_key, NuclideProperties},
};
use eframe::egui;
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};

mod cards;
mod evaluate;
mod state;
#[cfg(test)]
mod tests;

pub(in crate::app) use self::state::WasteState;
use self::{cards::*, evaluate::*, state::*};

const RULES: &str = forms::RULES;
const COMPONENT_ID: &str = "component";
/// The files one classification leaves behind. The spec names the input by this file name, so
/// the pair classifies the same way wherever the two are saved together.
const SPEC_FILE: &str = "waste-spec.json";
const INTRUSION_FILE: &str = "intrusion-spec.json";
const PACKAGE_FILE: &str = "package-spec.json";
const BOUNDS_FILE: &str = "bounds-spec.json";
const INPUT_FILE: &str = "result.json";
const OUTPUT_FILE: &str = "waste-result.json";
const DRAFT_RULES: &str = "us-nrc-nureg1556-v22-draft-2026-02-v1";

/// The waste forms of the draft intrusion table that are not metal, with the words shown.
const GENERAL_FORMS: [(&str, &str); 8] = [
    ("cement_or_polymer", "Cement or polymer"),
    ("soil", "Soil"),
    ("equipment", "Equipment"),
    ("rubble", "Rubble"),
    ("resin", "Resin"),
    ("ash", "Ash"),
    ("calcined", "Calcined"),
    ("other", "Other"),
];

impl Desktop {
    pub(super) fn waste_page(&mut self, ui: &mut egui::Ui) {
        self.poll_waste();
        self.waste_capture();
        heading(
            ui,
            "Waste class",
            "Which waste question do you have? Each is answered with the 10 CFR 61.55 tables, by the same evaluator the `actinv waste` commands run.",
        );
        forms::question_tiles(ui, &mut self.waste.question);
        if self.waste.job.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
        let action = match self.waste.question {
            Question::Class => self.class_question(ui),
            Question::Container => self.container_question(ui),
            Question::Ranges => self.ranges_question(ui),
            Question::HowSure => self.sure_question(ui),
        };
        match action {
            Action::None => {}
            Action::LoadProperties(active) => self.load_properties(ui.ctx(), active),
            Action::Classify => self.classify_waste(ui.ctx()),
            Action::Package => self.classify_package(ui.ctx()),
            Action::PickFile(i) => self.pick_package_file(i),
            Action::Bounds => self.classify_bounds(ui.ctx()),
            Action::Fill {
                time,
                step,
                spread_pct,
            } => self.fill_bounds(time, step, spread_pct),
            Action::Sure => self.start_sure(),
            Action::SaveSpec(question) => self.save_waste_spec(question),
            Action::SaveResult(question) => self.save_waste_result(question),
        }
        if let Some(error) = &self.waste.error {
            ui.colored_label(ui.visuals().error_fg_color, error.as_str());
        }
        self.waste_answer(ui);
    }

    /// Screenshots: open the question and result the capture names.
    fn waste_capture(&mut self) {
        if self.capture.is_none() {
            return;
        }
        let Some(question) = std::env::var("ACTINV_GUI_CAPTURE_WASTE").ok() else {
            return;
        };
        self.waste.question = match question.as_str() {
            "container" => Question::Container,
            "ranges" => Question::Ranges,
            "sure" => Question::HowSure,
            _ => Question::Class,
        };
        let Some(path) = std::env::var_os("ACTINV_GUI_CAPTURE_WASTE_RESULT") else {
            return;
        };
        if self.waste.package_done.is_some()
            || self.waste.bounds_done.is_some()
            || self.waste.sure_done.is_some()
        {
            return;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            return;
        };
        let Ok(value) = serde_json::from_str::<Value>(&text) else {
            return;
        };
        let Ok(scratch) = Scratch::create() else {
            return;
        };
        match self.waste.question {
            Question::Container => {
                self.waste.package_done = Some(Finished {
                    scratch,
                    spec_file: PACKAGE_FILE,
                    text,
                    value,
                });
            }
            Question::Ranges => {
                self.waste.bounds_done = Some(Finished {
                    scratch,
                    spec_file: BOUNDS_FILE,
                    text,
                    value,
                });
            }
            Question::HowSure => self.waste.sure_done = Some((PathBuf::from(path), value)),
            Question::Class => {}
        }
    }

    fn class_question(&mut self, ui: &mut egui::Ui) -> Action {
        if self.result.is_none() {
            forms::section(ui, "This result", "");
            self.no_result(ui, &[]);
            return Action::None;
        }
        self.result_bar(ui);
        let result = self.result.as_ref().expect("checked");
        controls(ui, result, &self.document, &mut self.waste)
    }

    fn container_question(&mut self, ui: &mut egui::Ui) -> Action {
        let steps = self.result.as_ref().map(labelled_steps).unwrap_or_default();
        let mut action = match waste_package::show_form(ui, &mut self.waste.package, &steps, true) {
            PackageAction::PickFile(i) => Action::PickFile(i),
            _ => Action::None,
        };
        let declared: Vec<(u64, String)> = (1..=self.waste.package.declared_steps)
            .map(|n| (n, String::new()))
            .collect();
        let targets = self
            .waste
            .package
            .targets(if steps.is_empty() { &declared } else { &steps });
        let active = self.waste.package_nuclides(self.result.as_ref(), &targets);
        if let Some(next) = self.properties_section(ui, "package", &active) {
            action = next;
        }
        let ready = !active.is_empty() && self.waste.properties_ready(&active, &self.document);
        if let Some(next) = run_row(
            ui,
            &self.waste,
            "Classify the container",
            ready,
            self.waste.package_done.is_some(),
            Question::Container,
        ) {
            action = match next {
                Action::Classify => Action::Package,
                other => other,
            };
        }
        action
    }

    fn ranges_question(&mut self, ui: &mut egui::Ui) -> Action {
        if self.waste.bounds.mass_g.is_none() {
            self.waste.bounds.mass_g = self.document["material"]["mass_g"].as_f64();
            let density = self.document["material"]["density_g_cm3"].as_f64();
            self.waste.bounds.component.density_g_cm3 = density.unwrap_or(0.);
            self.waste.bounds.component.use_density = density.is_some();
        }
        let steps = self.result.as_ref().map(labelled_steps).unwrap_or_default();
        let mut action = match waste_bounds::show_form(ui, &mut self.waste.bounds, &steps) {
            BoundsAction::Fill {
                time,
                step,
                spread_pct,
            } => Action::Fill {
                time,
                step,
                spread_pct,
            },
            _ => Action::None,
        };
        let active = self.waste.bounds.nuclides();
        if let Some(next) = self.properties_section(ui, "bounds", &active) {
            action = next;
        }
        let ready = !active.is_empty() && self.waste.properties_ready(&active, &self.document);
        if let Some(next) = run_row(
            ui,
            &self.waste,
            "Find the classes",
            ready,
            self.waste.bounds_done.is_some(),
            Question::Ranges,
        ) {
            action = match next {
                Action::Classify => Action::Bounds,
                other => other,
            };
        }
        action
    }

    fn sure_question(&mut self, ui: &mut egui::Ui) -> Action {
        if let Some(why) = waste_uncertainty::unsupported(&self.document) {
            forms::card(ui, |ui| {
                ui.colored_label(ui.visuals().warn_fg_color, why);
            });
            return Action::None;
        }
        if self.waste.sure.component.density_g_cm3 == 0. {
            let density = self.document["material"]["density_g_cm3"].as_f64();
            self.waste.sure.component.density_g_cm3 = density.unwrap_or(0.);
            self.waste.sure.component.use_density = density.is_some();
        }
        let steps: Vec<(u64, String)> = certify::step_times(&self.document)
            .into_iter()
            .enumerate()
            .map(|(i, t)| (i as u64 + 1, t.label))
            .collect();
        let mass = self.document["material"]["mass_g"].as_f64().unwrap_or(1.);
        let covariance = self.catalog_installed(waste_uncertainty::COVARIANCE);
        waste_uncertainty::show_form(ui, &mut self.waste.sure, &steps, mass, Some(covariance));
        if !self.document["uncertainty"].is_null() {
            ui.weak("The problem's own uncertainty block is left out; the sampler draws these inputs instead.");
        }
        let running = self
            .job
            .as_ref()
            .is_some_and(|job| job.kind == AppJobKind::Command(Command::WasteUncertainty));
        let mut action = Action::None;
        ui.add_space(8.);
        ui.horizontal(|ui| {
            let samples = self.waste.sure.samples;
            if forms::primary(ui, self.job.is_none(), "Sample the class")
                .on_hover_text(format!(
                    "{} solves of the problem in the background; cancel from the toolbar",
                    samples + 1
                ))
                .clicked()
            {
                action = Action::Sure;
            }
            if ui
                .add_enabled(
                    self.waste.sure_done.is_some(),
                    egui::Button::new("Save result…"),
                )
                .clicked()
            {
                action = Action::SaveResult(Question::HowSure);
            }
            if running {
                ui.spinner();
                ui.label("Sampling…");
            }
        });
        action
    }

    /// The shared properties card, for the nuclides of one question.
    fn properties_section(
        &mut self,
        ui: &mut egui::Ui,
        salt: &str,
        active: &BTreeSet<String>,
    ) -> Option<Action> {
        forms::section(
            ui,
            "Nuclide properties",
            "Z, half-life and alpha emission of every nuclide with activity, read from the problem's decay data. Enter one by hand where the data has no record.",
        );
        let idle = self.waste.job.is_none();
        forms::properties_card(
            ui,
            salt,
            &mut self.waste.properties,
            active,
            &self.document["decay"],
            Some(idle && !active.is_empty()),
        )
        .then(|| Action::LoadProperties(active.clone()))
    }

    fn waste_started(&mut self, started: Result<Job, String>) {
        match started {
            Ok(job) => {
                let message = match job.kind {
                    JobKind::Properties => "Reading nuclide properties from the decay data…",
                    JobKind::Classify => "Classifying the selected steps…",
                    JobKind::Package => "Classifying the container…",
                    JobKind::Bounds => "Finding the classes the ranges reach…",
                };
                self.waste.job = Some(job);
                self.waste.error = None;
                self.report(Ok(message.into()));
            }
            Err(error) => self.waste_failed(error),
        }
    }

    fn waste_failed(&mut self, error: String) {
        self.waste.error = Some(error.clone());
        self.report(Err(error));
    }

    /// Read the properties of `active` the decay data has not been asked about.
    fn load_properties(&mut self, ctx: &egui::Context, active: BTreeSet<String>) {
        let decay = self.document["decay"].clone();
        let wanted = self.waste.properties.to_look_up(&active, &decay);
        let asked = if wanted.is_empty() { active } else { wanted };
        let started = self
            .validate()
            .and_then(|spec| start(ctx, JobKind::Properties, move || derive(spec, asked, decay)));
        self.waste_started(started);
    }

    fn classify_waste(&mut self, ctx: &egui::Context) {
        let Some(result) = &self.result else {
            return;
        };
        let started = classify_request(&mut self.waste, result, &self.document)
            .and_then(|spec| {
                let screen = if self.waste.intrusion.on {
                    Some(intrusion_spec(
                        &self.waste.intrusion,
                        self.waste.activated_metal,
                        spec.clone(),
                    )?)
                } else {
                    None
                };
                Ok((spec, screen))
            })
            .and_then(|(spec, screen)| {
                let value = result.value.clone();
                start(ctx, JobKind::Classify, move || {
                    classify(value, spec, screen)
                })
            });
        self.waste_started(started);
    }

    fn classify_package(&mut self, ctx: &egui::Context) {
        let steps = self.result.as_ref().map(labelled_steps).unwrap_or_default();
        let declared: Vec<(u64, String)> = (1..=self.waste.package.declared_steps)
            .map(|n| (n, String::new()))
            .collect();
        let targets = self
            .waste
            .package
            .targets(if steps.is_empty() { &declared } else { &steps });
        let active = self.waste.package_nuclides(self.result.as_ref(), &targets);
        let result = self
            .result
            .as_ref()
            .filter(|_| self.waste.package.uses_this_result())
            .map(|r| r.value.clone());
        let started = self
            .waste
            .properties
            .map(&active)
            .and_then(|properties| {
                waste_package::package_spec(&self.waste.package, &targets, INPUT_FILE, properties)
            })
            .and_then(|spec| start(ctx, JobKind::Package, move || package(result, spec)));
        self.waste_started(started);
    }

    fn pick_package_file(&mut self, i: usize) {
        let Some(path) = self.platform.pick_file(
            Dialog::new()
                .title("Choose the saved result this item takes its activity from")
                .filter("ACTINV result", &["json"]),
        ) else {
            return;
        };
        match file_nuclides(&path) {
            Ok(nuclides) => {
                if let Some(item) = self.waste.package.items.get_mut(i) {
                    item.file = path.display().to_string();
                    item.file_nuclides = nuclides;
                }
            }
            Err(error) => self.waste_failed(error),
        }
    }

    fn classify_bounds(&mut self, ctx: &egui::Context) {
        let active = self.waste.bounds.nuclides();
        let started = self
            .waste
            .properties
            .map(&active)
            .and_then(|properties| waste_bounds::bounds_spec(&self.waste.bounds, properties))
            .and_then(|spec| start(ctx, JobKind::Bounds, move || bounds(spec)));
        self.waste_started(started);
    }

    fn fill_bounds(&mut self, time: usize, step: usize, spread_pct: f64) {
        let Some(result) = &self.result else {
            return;
        };
        let activity: Vec<(String, f64)> = result
            .steps()
            .get(step)
            .and_then(|s| s["activity_Bq_per_g"].as_object())
            .into_iter()
            .flatten()
            .filter_map(|(name, a)| a.as_f64().map(|a| (name.clone(), a)))
            .collect();
        self.waste.bounds.fill(time, &activity, spread_pct);
    }

    fn start_sure(&mut self) {
        let started = self.validate().and_then(|spec| {
            let value = serde_json::to_value(spec).map_err(|e| e.to_string())?;
            let scratch = Scratch::create()?;
            let problem = scratch.file("problem.json");
            model::write_json(&problem, &waste_uncertainty::sampled_problem(&value))?;
            let steps = certify::step_times(&self.document).len() as u64;
            let targets: Vec<u64> = (1..=steps)
                .filter(|n| !self.waste.sure.skipped.contains(n))
                .collect();
            let mass = self.document["material"]["mass_g"].as_f64().unwrap_or(1.);
            let path = problem
                .to_str()
                .ok_or("the temporary folder is not valid UTF-8")?
                .to_owned();
            let spec =
                waste_uncertainty::uncertainty_spec(&self.waste.sure, &path, &targets, mass)?;
            self.start_command(
                Command::WasteUncertainty,
                spec,
                json!({}),
                "Sampling the waste class: one solve per sample, in the background.",
            )?;
            self.waste.sure_problem = Some(scratch);
            Ok(())
        });
        if let Err(error) = started {
            self.waste_failed(error);
        }
    }

    /// Install a finished background job.
    fn poll_waste(&mut self) {
        // the how-sure result arrives through the job layer
        if let Some(done) = self.command_result(Command::WasteUncertainty) {
            if let Some(path) = done.primary.clone().filter(|path| {
                done.exit == 0 && self.waste.sure_done.as_ref().is_none_or(|(p, _)| p != path)
            }) {
                let read = fs::read_to_string(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|text| {
                        serde_json::from_str::<Value>(&text).map_err(|e| e.to_string())
                    });
                match read {
                    Ok(value) => self.waste.sure_done = Some((path, value)),
                    Err(error) => {
                        self.waste.sure_done = Some((path, Value::Null));
                        self.waste_failed(format!("Cannot read the sampling result: {error}"));
                    }
                }
                self.waste.sure_problem = None;
            }
        }
        let polled = self.waste.job.as_ref().map(|job| job.rx.try_recv());
        let outcome = match polled {
            None | Some(Err(TryRecvError::Empty)) => return,
            Some(Ok(outcome)) => outcome,
            Some(Err(TryRecvError::Disconnected)) => {
                Err("The waste evaluator stopped unexpectedly.".into())
            }
        };
        self.waste.job = None;
        match outcome {
            Ok(Output::Properties {
                active,
                decay,
                derived,
            }) => {
                let found = active
                    .iter()
                    .filter(|name| derived.keys().any(|key| canonical(key) == canonical(name)))
                    .count();
                let total = active.len();
                self.waste.properties.absorb(&active, decay, &derived);
                self.waste.error = None;
                self.report(Ok(format!(
                    "Nuclide properties read for {found} of {total} nuclides. A nuclide without a decay record leaves its class unknown unless you enter it."
                )));
            }
            Ok(Output::Classified(done)) => {
                let message = match &done.view {
                    Ok(_) => "Classification complete. Save the spec and the result to reproduce it from the command line.",
                    Err(_) => "The evaluator wrote a result this page cannot read.",
                };
                self.waste.done = Some(done);
                self.waste.classified_for = self.result.as_ref().map(fingerprint);
                self.waste.error = None;
                self.report(Ok(message.into()));
            }
            Ok(Output::Finished(question, done)) => {
                match question {
                    Question::Container => self.waste.package_done = Some(done),
                    _ => self.waste.bounds_done = Some(done),
                }
                self.waste.error = None;
                self.report(Ok(
                    "Classified. Save the spec to reproduce it from the command line.".into(),
                ));
            }
            Err(error) => self.waste_failed(error),
        }
    }

    /// The answer to the open question, below its form.
    fn waste_answer(&mut self, ui: &mut egui::Ui) {
        let question = self.waste.question;
        let has = match question {
            Question::Class => self.waste.done.is_some(),
            Question::Container => self.waste.package_done.is_some(),
            Question::Ranges => self.waste.bounds_done.is_some(),
            Question::HowSure => self.waste.sure_done.is_some(),
        };
        if !has {
            return;
        }
        ui.add_space(12.);
        ui.separator();
        forms::section(ui, "Answer", "");
        match question {
            Question::Class => {
                let done = self.waste.done.as_ref().expect("checked");
                match &done.view {
                    Ok(parsed) => view::show(ui, parsed),
                    Err(error) => {
                        ui.colored_label(ui.visuals().error_fg_color, error.as_str());
                    }
                }
                view::show_intrusion(ui, &done.value);
            }
            Question::Container => {
                waste_package::show_result(
                    ui,
                    &self.waste.package_done.as_ref().expect("checked").value,
                );
            }
            Question::Ranges => {
                waste_bounds::show_result(
                    ui,
                    &self.waste.bounds_done.as_ref().expect("checked").value,
                );
            }
            Question::HowSure => {
                waste_uncertainty::show_result(
                    ui,
                    &self.waste.sure_done.as_ref().expect("checked").1,
                );
            }
        }
    }

    fn save_waste_spec(&mut self, question: Question) {
        let source = match question {
            Question::Class => self
                .waste
                .done
                .as_ref()
                .map(|d| (d.scratch.0.clone(), d.spec_file)),
            Question::Container => self
                .waste
                .package_done
                .as_ref()
                .map(|d| (d.scratch.0.clone(), d.spec_file)),
            Question::Ranges => self
                .waste
                .bounds_done
                .as_ref()
                .map(|d| (d.scratch.0.clone(), d.spec_file)),
            Question::HowSure => None,
        };
        let Some((source, spec_file)) = source else {
            return;
        };
        let Some(folder) = self.platform.pick_folder(
            Dialog::new().title("Choose a folder for the spec and the result it reads"),
        ) else {
            return;
        };
        let saved = save_pair(&source, &folder, spec_file);
        self.report(saved.map(|names| {
            format!(
                "Saved {} in {}. Run `{} {spec_file}` there.",
                names.join(" and "),
                folder.display(),
                command_for(spec_file),
            )
        }));
    }

    fn save_waste_result(&mut self, question: Question) {
        let text = match question {
            Question::Class => self.waste.done.as_ref().map(|d| d.text.clone()),
            Question::Container => self.waste.package_done.as_ref().map(|d| d.text.clone()),
            Question::Ranges => self.waste.bounds_done.as_ref().map(|d| d.text.clone()),
            Question::HowSure => self
                .waste
                .sure_done
                .as_ref()
                .and_then(|(path, _)| fs::read_to_string(path).ok()),
        };
        let Some(text) = text else {
            return;
        };
        self.save_text(OUTPUT_FILE, &text);
    }
}
