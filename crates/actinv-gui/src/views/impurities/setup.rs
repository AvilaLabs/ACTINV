//! The setup view: elements, endpoints, steps and bounds.
use super::screen::{
    base_problems, default_targets, element, has_photon_response, problems, schedule, when,
};
use super::state::{minimum_samples, percent, ImpuritiesState, Role, Row, CONFIDENCES, SCALARS};
use super::widgets::{card, limit_field, muted, primary, share};
use super::{Context, ImpuritiesAction};
use crate::{
    model,
    views::check::display_name,
    visuals::{accent, compact_number},
};
use eframe::egui::{self, RichText};
use serde_json::Value;
use std::collections::BTreeSet;

pub(super) fn setup_view(
    ui: &mut egui::Ui,
    document: &Value,
    state: &mut ImpuritiesState,
    context: &Context,
    action: &mut ImpuritiesAction,
) {
    let steps = schedule(document);
    if state.targets.is_none() {
        state.targets = Some(default_targets(&steps));
    }
    let base = base_problems(document);
    if !base.is_empty() {
        card(ui, |ui| {
            ui.label(RichText::new("This problem cannot be screened yet").strong());
            for p in &base {
                ui.colored_label(ui.visuals().warn_fg_color, p);
            }
        });
    }

    // 1. Composition: the balance, the fixed constituents and the impurity ranges.
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("1  Composition").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Edit on Material").clicked() {
                    *action = ImpuritiesAction::GoTo(crate::views::Target::Material);
                }
            });
        });
        ui.label(RichText::new("Each element of the material is the balance, held fixed, or an impurity varied over a range (wt%). The balance takes whatever the others leave. Fixed shares come from Material.").color(muted(ui)));
        ui.add_space(6.);
        let mut remove = None;
        let mut new_balance = None;
        let balance_nominal = 100.
            - state
                .rows
                .iter()
                .map(|r| match r.role {
                    Role::Balance => 0.,
                    Role::Fixed => r.share,
                    Role::Impurity => r.nominal,
                })
                .sum::<f64>();
        egui::Grid::new("impurity-rows")
            .num_columns(6)
            .spacing([18., 6.])
            .striped(true)
            .show(ui, |ui| {
                for h in ["Element", "Role", "Nominal wt%", "Min", "Max", ""] {
                    ui.label(RichText::new(h).color(muted(ui)));
                }
                ui.end_row();
                for (i, row) in state.rows.iter_mut().enumerate() {
                    ui.monospace(display_name(&row.element));
                    let before = row.role;
                    let roles: &[Role] = if row.added {
                        &[Role::Impurity]
                    } else {
                        &[Role::Balance, Role::Fixed, Role::Impurity]
                    };
                    egui::ComboBox::from_id_salt(("impurity-role", i))
                        .selected_text(row.role.label())
                        .width(96.)
                        .show_ui(ui, |ui| {
                            for r in roles {
                                ui.selectable_value(&mut row.role, *r, r.label());
                            }
                        });
                    if row.role != before {
                        match row.role {
                            Role::Balance => new_balance = Some(i),
                            Role::Impurity => {
                                row.nominal = row.share;
                                row.min = 0.;
                                row.max = row.share;
                            }
                            Role::Fixed => {}
                        }
                    }
                    match row.role {
                        Role::Balance => {
                            ui.label(format!("{} (remainder)", compact_number(balance_nominal)));
                            ui.label("");
                            ui.label("");
                        }
                        Role::Fixed => {
                            ui.label(compact_number(row.share));
                            ui.label("");
                            ui.label("");
                        }
                        Role::Impurity => {
                            share(ui, &mut row.nominal);
                            share(ui, &mut row.min);
                            share(ui, &mut row.max);
                        }
                    }
                    if row.added {
                        if ui.small_button("Remove").clicked() {
                            remove = Some(i);
                        }
                    } else {
                        ui.label("");
                    }
                    ui.end_row();
                }
            });
        if let Some(i) = new_balance {
            for (j, r) in state.rows.iter_mut().enumerate() {
                if j != i && r.role == Role::Balance {
                    r.role = Role::Fixed;
                }
            }
        }
        if let Some(i) = remove {
            state.rows.remove(i);
        }
        ui.add_space(6.);
        if !state.rows.iter().any(|r| r.role == Role::Impurity) {
            ui.colored_label(
                accent(ui),
                "No impurities yet. Set the role of a trace element above to Impurity, or add one the material does not list, such as Co, Nb or Ag in steel.",
            );
            ui.add_space(4.);
        }
        ui.horizontal(|ui| {
            ui.label("Add an impurity the material does not list");
            let field = ui.add(
                egui::TextEdit::singleline(&mut state.new_element)
                    .hint_text("e.g. Co")
                    .desired_width(70.),
            );
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Add").clicked() || entered {
                match element(&state.new_element) {
                    Ok(e) if state.rows.iter().any(|r| r.element == e) => {
                        state.message = Some(Err(format!(
                            "{} is already listed; set its role to Impurity.",
                            display_name(&e)
                        )));
                    }
                    Ok(e) => {
                        state.rows.push(Row {
                            element: e,
                            role: Role::Impurity,
                            share: 0.,
                            nominal: 0.,
                            min: 0.,
                            max: 0.,
                            added: true,
                        });
                        state.new_element.clear();
                        state.message = None;
                    }
                    Err(e) => state.message = Some(Err(format!("{e}."))),
                }
            }
        });
    });

    // 2. When: the result steps to screen.
    card(ui, |ui| {
        ui.label(RichText::new("2  When").strong());
        ui.label(RichText::new("The steps of Irradiation & cooling to screen. Limits and worst cases are reported at each, and the tightest over all of them.").color(muted(ui)));
        ui.add_space(6.);
        let targets = state.targets.get_or_insert_with(BTreeSet::new);
        if steps.is_empty() {
            ui.label("The problem has no steps yet; add them on Irradiation & cooling.");
        }
        ui.horizontal_wrapped(|ui| {
            for k in 1..=steps.len() as u64 {
                let mut on = targets.contains(&k);
                if ui
                    .checkbox(&mut on, format!("Step {k} · {}", when(&steps, k)))
                    .changed()
                {
                    if on {
                        targets.insert(k);
                    } else {
                        targets.remove(&k);
                    }
                }
            }
        });
    });

    // 3. What matters: endpoints and their limits.
    card(ui, |ui| {
        ui.label(RichText::new("3  What matters").strong());
        ui.label(RichText::new("What to rank the impurities by. Give a limit to find how far each impurity may rise before it is reached.").color(muted(ui)));
        ui.add_space(6.);
        let photon = has_photon_response(document);
        egui::Grid::new("impurity-endpoints")
            .num_columns(2)
            .spacing([18., 6.])
            .show(ui, |ui| {
                for s in state.scalars.iter_mut() {
                    let (_, name, unit) = SCALARS
                        .iter()
                        .find(|(id, _, _)| *id == s.id)
                        .copied()
                        .expect("offered endpoint");
                    let usable = s.id != "dose.contact_proxy" || photon;
                    let r = ui.add_enabled(usable, egui::Checkbox::new(&mut s.on, name));
                    if !usable {
                        r.on_disabled_hover_text(
                            "Needs a photon response; add one on What to compute.",
                        );
                    }
                    ui.horizontal(|ui| {
                        if !usable {
                            ui.label(
                                RichText::new("needs a photon response (What to compute)")
                                    .color(muted(ui)),
                            );
                        } else if s.on {
                            if s.id == "clearance_index" {
                                ui.label(
                                    RichText::new("limit 1: below it the material may be cleared")
                                        .color(muted(ui)),
                                );
                            } else {
                                limit_field(ui, &mut s.limit, 1.0, unit);
                            }
                        }
                    });
                    ui.end_row();
                }
                let mut remove = None;
                for (i, (nuclide, limit)) in state.nuclides.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.small_button("Remove").clicked() {
                            remove = Some(i);
                        }
                        ui.label(format!("{nuclide} activity"));
                    });
                    ui.horizontal(|ui| limit_field(ui, limit, 1.0, "Bq/g"));
                    ui.end_row();
                }
                if let Some(i) = remove {
                    state.nuclides.remove(i);
                }
            });
        ui.horizontal(|ui| {
            ui.label("Activity of one nuclide");
            let field = ui.add(
                egui::TextEdit::singleline(&mut state.new_nuclide)
                    .hint_text("e.g. Nb94")
                    .desired_width(90.),
            );
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Add").clicked() || entered) && !state.new_nuclide.trim().is_empty() {
                let n = state.new_nuclide.trim().to_owned();
                if !state.nuclides.iter().any(|(m, _)| *m == n) {
                    state.nuclides.push((n, None));
                }
                state.new_nuclide.clear();
            }
        });
        ui.add_space(4.);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut state.waste, "Waste class (10 CFR 61.55)");
            if state.waste {
                ui.label("must meet class");
                egui::ComboBox::from_id_salt("impurity-class")
                    .selected_text(state.target_class)
                    .width(48.)
                    .show_ui(ui, |ui| {
                        for c in ["A", "B", "C"] {
                            ui.selectable_value(&mut state.target_class, c, c);
                        }
                    });
                ui.label("as");
                egui::ComboBox::from_id_salt("impurity-waste-type")
                    .selected_text(if state.activated_metal {
                        "activated metal"
                    } else {
                        "general waste"
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut state.activated_metal, true, "activated metal");
                        ui.selectable_value(&mut state.activated_metal, false, "general waste");
                    });
            }
        });
        if state.waste {
            ui.label(RichText::new(format!(
                "Uses the material's mass ({} g) and density as the component; no retained tritium beyond the calculation.",
                compact_number(model::number(&document["material"]["mass_g"]))
            )).color(muted(ui)));
        }
    });

    // 4. Nuclear-data uncertainty: optional bounds from repeated screens over sampled data.
    let elements = state
        .rows
        .iter()
        .filter(|r| r.role != Role::Balance)
        .count()
        + 1;
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("4  Nuclear-data uncertainty").strong());
            ui.label(RichText::new("optional").color(muted(ui)));
        });
        ui.label(RichText::new("Repeat the screen over samples of the nuclear data to put a bound on every value and limit: an upper bound on each value, a lower bound on each limit.").color(muted(ui)));
        ui.add_space(6.);
        let b = &mut state.bands;
        ui.checkbox(&mut b.on, "Add bounds over the nuclear-data uncertainty");
        if !b.on {
            return;
        }
        ui.add_space(4.);
        egui::Grid::new("impurity-bands")
            .num_columns(2)
            .spacing([18., 6.])
            .show(ui, |ui| {
                ui.label("Confidence");
                ui.horizontal(|ui| {
                    for c in CONFIDENCES {
                        if ui
                            .selectable_label(b.confidence == c, percent(c))
                            .clicked()
                            && b.confidence != c
                        {
                            b.confidence = c;
                            b.samples = b.samples.max(minimum_samples(c));
                        }
                    }
                });
                ui.end_row();
                ui.label("Samples");
                ui.horizontal(|ui| {
                    let least = minimum_samples(b.confidence);
                    ui.add(egui::DragValue::new(&mut b.samples).range(least..=4096));
                    ui.label(
                        RichText::new(format!("at least {least} at {}", percent(b.confidence)))
                            .color(muted(ui)),
                    );
                });
                ui.end_row();
                ui.label("Sample");
                ui.horizontal(|ui| {
                    ui.checkbox(&mut b.cross_sections, "cross sections")
                        .on_hover_text("Correlated draws from the TENDL-2025 covariance in the data catalog (MF=33).");
                    ui.checkbox(&mut b.decay, "decay constants");
                });
                ui.end_row();
                ui.label("Seed");
                ui.add(egui::DragValue::new(&mut b.seed))
                    .on_hover_text("The same seed draws the same samples, so a screen can be repeated exactly.");
                ui.end_row();
            });
        ui.add_space(4.);
        ui.label(RichText::new(format!(
            "Each sample repeats every element calculation: {elements} × {} = {} calculations, plus re-solves of the samples behind the bounds. 72 samples of a 15-element steel take about an hour.",
            b.samples,
            elements as u64 * u64::from(b.samples),
        )).color(muted(ui)));
    });

    let problems = problems(state, document);
    ui.add_space(4.);
    ui.horizontal_wrapped(|ui| {
        if context.running {
            ui.spinner();
            ui.label(if state.bands.on {
                "Screening over the nuclear-data samples… every sample solves each element once, then the samples behind the bounds are re-solved as a check. Cancel from the status bar."
            } else {
                "Screening… each element is solved once, then every reported composition is re-solved as a check. Cancel from the status bar."
            });
        } else if context.can_screen {
            let r = primary(ui, problems.is_empty(), "Screen impurities");
            if r.clicked() {
                *action = ImpuritiesAction::Screen;
            }
        }
        if ui
            .add_enabled(problems.is_empty(), egui::Button::new("Save screen…"))
            .on_hover_text("A screen file for `actinv impurities`, with this problem embedded.")
            .clicked()
        {
            *action = ImpuritiesAction::SaveScreen;
        }
        if ui.button("Open result…").clicked() {
            *action = ImpuritiesAction::OpenResult;
        }
    });
    if !context.can_screen {
        ui.label(RichText::new("The browser cannot run a screen. Save the screen and run it with the desktop app or `actinv impurities screen.json result.json`, then open the result here.").color(muted(ui)));
    }
    if let Some(first) = problems.first() {
        ui.colored_label(ui.visuals().warn_fg_color, first);
    } else if context.can_screen && !context.running && !state.bands.on {
        ui.label(RichText::new(format!("One calculation per element ({elements}), then a full re-solve of each reported composition.")).color(muted(ui)));
    }
    match &state.message {
        Some(Ok(text)) => {
            ui.label(text);
        }
        Some(Err(text)) => {
            ui.colored_label(ui.visuals().error_fg_color, text);
        }
        None => {}
    }
}
