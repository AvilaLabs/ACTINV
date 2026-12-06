//! The class question's forms: the button row, controls and the four cards.
use super::*;

/// The button row under a form: the calculation, then saving its spec and result.
pub(super) fn run_row(
    ui: &mut egui::Ui,
    state: &WasteState,
    label: &str,
    ready: bool,
    finished: bool,
    question: Question,
) -> Option<Action> {
    let mut action = None;
    ui.add_space(8.);
    ui.horizontal(|ui| {
        let idle = state.job.is_none();
        if forms::primary(ui, idle && ready, label).clicked() {
            action = Some(Action::Classify);
        }
        if ui
            .add_enabled(finished, egui::Button::new("Save spec…"))
            .on_hover_text(
                "Save the spec and the result it reads, so the command line reproduces this answer",
            )
            .clicked()
        {
            action = Some(Action::SaveSpec(question));
        }
        if ui
            .add_enabled(finished, egui::Button::new("Save result…"))
            .on_hover_text("Save the evaluator's result exactly as the command writes it")
            .clicked()
        {
            action = Some(Action::SaveResult(question));
        }
        if let Some(job) = &state.job {
            ui.spinner();
            ui.label(match job.kind {
                JobKind::Properties => "Reading decay data…",
                _ => "Classifying…",
            });
        }
    });
    if !ready {
        ui.weak("Load or enter the nuclide properties first.");
    }
    action
}

/// The class-of-this-result form. Returns what its buttons asked for.
pub(super) fn controls(
    ui: &mut egui::Ui,
    result: &ResultDocument,
    document: &Value,
    state: &mut WasteState,
) -> Action {
    let steps = step_list(result);
    let selected = state.selected(&steps);
    let active = state.nuclides(result.steps(), &selected);
    let ready = !selected.is_empty() && state.properties_ready(&active, document);
    let mass_g = document["material"]["mass_g"].as_f64().unwrap_or(1.);
    let density = document["material"]["density_g_cm3"]
        .as_f64()
        .filter(|d| *d > 0.);
    let mut action = Action::None;
    forms::section(
        ui,
        "Component",
        &format!("One homogeneous component, the irradiated material: {mass_g} g, the material mass of the problem."),
    );
    component_card(ui, state, mass_g, density);
    forms::section(ui, "Steps to classify", "");
    steps_card(ui, state, &steps);
    forms::section(ui, "Retained H-3", "");
    external_card(ui, state, &selected);
    forms::section(
        ui,
        "Nuclide properties",
        "Z, half-life and alpha emission of every nuclide with activity at a selected step, read from the problem's decay data. Enter one by hand where the data has no record.",
    );
    let idle = state.job.is_none();
    if forms::properties_card(
        ui,
        "class",
        &mut state.properties,
        &active,
        &document["decay"],
        Some(idle && !active.is_empty()),
    ) {
        action = Action::LoadProperties(active.clone());
    }
    forms::section(ui, "Draft intrusion screen", "");
    intrusion_card(ui, state);
    if let Some(next) = run_row(
        ui,
        state,
        if state.intrusion.on {
            "Classify and screen"
        } else {
            "Classify"
        },
        ready,
        state.done.is_some(),
        Question::Class,
    ) {
        action = next;
    }
    action
}

pub(super) fn component_card(
    ui: &mut egui::Ui,
    state: &mut WasteState,
    mass_g: f64,
    density: Option<f64>,
) {
    let basis = state.basis(density);
    forms::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label("Waste type");
            ui.selectable_value(&mut state.activated_metal, true, "Activated metal");
            ui.selectable_value(&mut state.activated_metal, false, "General");
        });
        if let Some(density) = density {
            ui.horizontal(|ui| {
                ui.label("Volume from");
                ui.selectable_value(
                    &mut state.volume,
                    Some(Volume::Density),
                    format!("the material density ({density} g/cm³)"),
                );
                ui.selectable_value(
                    &mut state.volume,
                    Some(Volume::Entered),
                    "a displaced volume",
                );
            });
        }
        match (basis, density) {
            (Volume::Density, Some(density)) => {
                ui.weak(format!(
                    "Volume = mass / density = {} cm³, the solid volume with no voids.",
                    forms::three(mass_g / density)
                ));
            }
            _ => {
                ui.horizontal(|ui| {
                    ui.label("Displaced volume");
                    forms::amount(ui, &mut state.volume_cm3, 90.);
                    ui.label("cm³");
                    ui.weak("the envelope with major voids removed");
                });
            }
        }
    });
}

pub(super) fn steps_card(ui: &mut egui::Ui, state: &mut WasteState, steps: &[(u64, f64)]) {
    let labelled: Vec<(u64, String)> = steps
        .iter()
        .map(|(n, t)| (*n, model::readable_time(*t)))
        .collect();
    forms::card(ui, |ui| {
        forms::step_choice(ui, "class", &labelled, &mut state.skipped);
    });
}

pub(super) fn external_card(ui: &mut egui::Ui, state: &mut WasteState, selected: &[u64]) {
    forms::card(ui, |ui| {
        ui.checkbox(
            &mut state.external_h3,
            "Declare retained H-3 that the activation calculation does not model",
        );
        if !state.external_h3 {
            ui.weak("Not applicable: the inventory holds the only H-3.");
            return;
        }
        ui.horizontal(|ui| {
            ui.label("Source");
            ui.add(
                egui::TextEdit::singleline(&mut state.h3_source)
                    .hint_text("retention calculation or measurement reference")
                    .desired_width(320.),
            );
        });
        ui.label("Whole-component activity in Bq at each selected step, excluding the H-3 already in the inventory.");
        egui::ScrollArea::vertical()
            .id_salt("waste-h3-steps")
            .max_height(140.)
            .show(ui, |ui| {
                for step in selected {
                    ui.horizontal(|ui| {
                        ui.label(format!("Step {step}"));
                        forms::amount(ui, state.h3_bq.entry(*step).or_insert(0.), 100.);
                    });
                }
            });
    });
}

pub(super) fn intrusion_card(ui: &mut egui::Ui, state: &mut WasteState) {
    forms::card(ui, |ui| {
        ui.checkbox(
            &mut state.intrusion.on,
            "Also screen the whole container against the draft intrusion table (NUREG-1556 Vol. 22, February 2026 draft)",
        );
        if !state.intrusion.on {
            ui.weak("A screen of the draft table, not an intrusion dose. Site acceptance limits and reportable quantities are added from the command line.");
            return;
        }
        ui.horizontal(|ui| {
            ui.label("Waste form");
            if state.activated_metal {
                ui.label("Metal, as the waste type is activated metal");
            } else {
                egui::ComboBox::from_id_salt("intrusion-form")
                    .selected_text(
                        GENERAL_FORMS[state.intrusion.form.min(GENERAL_FORMS.len() - 1)].1,
                    )
                    .show_ui(ui, |ui| {
                        for (k, (_, label)) in GENERAL_FORMS.iter().enumerate() {
                            ui.selectable_value(&mut state.intrusion.form, k, *label);
                        }
                    });
            }
        });
        let mut complete = !state.intrusion.incomplete;
        ui.checkbox(
            &mut complete,
            "The run's nuclides are the container's whole inventory",
        );
        state.intrusion.incomplete = !complete;
        if state.intrusion.incomplete {
            ui.label("What the inventory leaves out, one reason per line:");
            ui.add(
                egui::TextEdit::multiline(&mut state.intrusion.reasons)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY),
            );
        }
    });
}
