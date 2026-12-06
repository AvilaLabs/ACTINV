//! The page's drawing helpers: step headers, file fields and the cell, banded and facility tables.
use super::{
    state::{CellRow, Limit, MeshRun, MeshState},
    Context,
};
use crate::model;
use eframe::egui::{self, Color32, RichText};
use serde_json::Value;
use std::path::PathBuf;

/// A size such as a volume: plain when it reads well so, else in scientific notation.
pub(super) fn plain(value: f64) -> String {
    if (1e-2..1e5).contains(&value.abs()) {
        let text = format!("{value:.4}");
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        model::sci(value)
    }
}

/// When an absolute time is, in words: the step it is, or the time itself.
pub(super) fn when_at(mesh: Option<&MeshRun>, t: f64) -> String {
    let step = mesh.and_then(|m| {
        let first = m.first.as_ref()?;
        let i = first.steps().iter().position(|s| {
            s["t_s"]
                .as_f64()
                .is_some_and(|ts| (ts - t).abs() <= 1e-9 * t.abs().max(1.))
        })?;
        Some(m.when(i))
    });
    step.unwrap_or_else(|| format!("t = {}", model::readable_time(t)))
}

/// A margin, (limit - band edge) / |limit|, in words: how far the band edge is under or over.
pub(super) fn margin_words(margin: f64) -> String {
    if margin >= 0. {
        format!("{:.0}% under the limit", 100. * margin)
    } else if margin > -9. {
        format!("{:.0}% over the limit", -100. * margin)
    } else {
        format!("{:.0} times the limit", 1. - margin)
    }
}

/// The unit a response is in, for the limit field.
pub(super) fn unit(response: &str) -> &'static str {
    if response.starts_with("heat") {
        "W/g"
    } else if response.starts_with("activity") {
        "Bq/g"
    } else if response.contains("dose") {
        "Sv/h"
    } else {
        ""
    }
}

/// Words for a response: "total activity", "Co60 activity".
pub(super) fn response_words(response: &str) -> String {
    match response {
        "activity.total" => "total activity".into(),
        "heat.total" => "total decay heat".into(),
        other => match other.strip_prefix("activity:") {
            Some(nuclide) => format!("{nuclide} activity"),
            None => other.into(),
        },
    }
}

/// The step header of a card: the step number in a circle, the title and how far it is.
pub(super) fn step_header(
    ui: &mut egui::Ui,
    number: usize,
    title: &str,
    done: Option<&str>,
    open: bool,
) {
    let accent = crate::visuals::accent(ui);
    let weak = ui.visuals().weak_text_color();
    ui.horizontal(|ui| {
        let size = 24.;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
        let painter = ui.painter();
        let colour = if open { accent } else { weak };
        if done.is_some() {
            painter.circle_filled(rect.center(), size / 2., colour);
        } else {
            painter.circle_stroke(
                rect.center(),
                size / 2. - 1.,
                egui::Stroke::new(1.5, colour),
            );
        }
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            number.to_string(),
            egui::FontId::proportional(14.),
            match (done.is_some(), ui.visuals().dark_mode) {
                (false, _) => colour,
                (true, false) => Color32::WHITE,
                (true, true) => ui.visuals().panel_fill,
            },
        );
        ui.add_space(4.);
        ui.label(RichText::new(title).size(17.).color(if open {
            ui.visuals().strong_text_color()
        } else {
            weak
        }));
        if let Some(done) = done {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(done).weak());
            });
        }
    });
    ui.add_space(4.);
}

/// A file field: the button that picks it and the file's name, with the full path on hover.
pub(super) fn file_field(ui: &mut egui::Ui, path: Option<&PathBuf>, button: &str) -> bool {
    ui.horizontal(|ui| {
        let clicked = ui.button(button).clicked();
        match path {
            Some(path) => {
                let name = path.file_name().map_or_else(
                    || path.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                ui.label(RichText::new(name).monospace())
                    .on_hover_text(path.display().to_string());
            }
            None => {
                ui.weak("none chosen");
            }
        }
        clicked
    })
    .inner
}

/// The step picker the table and the source share.
pub(super) fn step_picker(ui: &mut egui::Ui, state: &mut MeshState, mesh: &MeshRun) {
    let count = mesh.steps();
    if count == 0 {
        return;
    }
    state.step = state.step.min(count - 1);
    egui::ComboBox::from_id_salt("mesh-step")
        .width(260.)
        .selected_text(format!(
            "Step {}, {}",
            state.step + 1,
            mesh.when(state.step)
        ))
        .show_ui(ui, |ui| {
            for i in 0..count {
                ui.selectable_value(
                    &mut state.step,
                    i,
                    format!("Step {}, {}", i + 1, mesh.when(i)),
                );
            }
        });
}

/// The cells at the chosen step, highest activity first. Returns the cell whose Open was clicked.
pub(super) fn cell_table(
    ui: &mut egui::Ui,
    state: &mut MeshState,
    context: &Context,
) -> Option<String> {
    let mesh = state.mesh.take()?;
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Cells at").strong());
        step_picker(ui, state, &mesh);
        if mesh.cells as usize > mesh.rows.len() {
            ui.weak(format!(
                "the first {} of {} cells",
                mesh.rows.len(),
                mesh.cells
            ));
        }
    });
    let step = state.step;
    let mut rows: Vec<&CellRow> = mesh.rows.iter().collect();
    let at = |row: &CellRow| row.steps.get(step).copied().unwrap_or((0., 0., None));
    rows.sort_by(|a, b| at(b).0.total_cmp(&at(a).0));
    egui::ScrollArea::vertical()
        .id_salt("mesh-cells")
        .max_height(260.)
        .show(ui, |ui| {
            let dose = rows.iter().any(|r| at(r).2.is_some());
            egui::Grid::new("mesh-cell-rows")
                .num_columns(6)
                .striped(true)
                .spacing([24., 4.])
                .show(ui, |ui| {
                    for title in [
                        "Cell",
                        "Volume, cm³",
                        "Activity, Bq/g",
                        "Heat, W/g",
                        "Contact dose, Gy/h",
                    ] {
                        if dose || !title.starts_with("Contact") {
                            ui.label(RichText::new(title).strong());
                        }
                    }
                    ui.label("");
                    ui.end_row();
                    for row in rows {
                        let (activity, heat, contact) = at(row);
                        ui.label(RichText::new(&row.id).monospace());
                        ui.label(row.volume_cm3.map_or("".into(), plain));
                        ui.label(model::sci(activity));
                        ui.label(model::sci(heat));
                        if dose {
                            ui.label(contact.map_or("".into(), model::sci));
                        }
                        if ui
                            .add_enabled(!context.busy, egui::Button::new("Open").small())
                            .on_hover_text("Read this cell on the result pages")
                            .clicked()
                        {
                            picked = Some(row.id.clone());
                        }
                        ui.end_row();
                    }
                });
        });
    state.mesh = Some(mesh);
    picked
}

/// The banded source per cell, and its totals.
pub(super) fn banded_table(ui: &mut egui::Ui, banded: &Value) {
    let footer = &banded["footer"];
    let total = footer["total_photons_s"].as_f64().unwrap_or(0.);
    let mut sentence = format!(
        "{} photons/s in all; sigma {} if the cells are independent, {} if fully correlated",
        model::sci(total),
        model::sci(footer["sigma_total_independent"].as_f64().unwrap_or(0.)),
        model::sci(footer["sigma_total_conservative"].as_f64().unwrap_or(0.)),
    );
    if let Some(correlated) = footer["sigma_total_correlated"].as_f64() {
        sentence.push_str(&format!(
            ", {} with their correlation",
            model::sci(correlated)
        ));
    }
    ui.add_space(4.);
    ui.label(sentence + ".");
    egui::ScrollArea::vertical()
        .id_salt("mesh-banded")
        .max_height(220.)
        .show(ui, |ui| {
            egui::Grid::new("mesh-banded-rows")
                .num_columns(5)
                .striped(true)
                .spacing([24., 4.])
                .show(ui, |ui| {
                    for title in [
                        "Cell",
                        "Photons/s",
                        "Sigma, independent",
                        "Sigma, fully correlated",
                        "Without a band",
                    ] {
                        ui.label(RichText::new(title).strong());
                    }
                    ui.end_row();
                    for cell in banded["cells"].as_array().into_iter().flatten() {
                        ui.label(RichText::new(cell["id"].as_str().unwrap_or("?")).monospace());
                        ui.label(model::sci(cell["photons_s"].as_f64().unwrap_or(0.)));
                        ui.label(model::sci(cell["independent"].as_f64().unwrap_or(0.)));
                        ui.label(model::sci(cell["conservative"].as_f64().unwrap_or(0.)));
                        ui.label(
                            cell["unbanded"]
                                .as_f64()
                                .map_or("".into(), |s| format!("{:.1}%", 100. * s)),
                        )
                        .on_hover_text(
                            "Share of the cell's photons from nuclides the mesh did not band",
                        );
                        ui.end_row();
                    }
                });
        });
}

/// The facility verdict: the counts, what binds each limit, the components and the cells.
pub(super) fn twin_view(ui: &mut egui::Ui, twin: &Value, mesh: Option<&MeshRun>) {
    let facility = &twin["facility"];
    let cleared = facility["cleared"].as_u64().unwrap_or(0);
    let restricted = facility["restricted"].as_u64().unwrap_or(0);
    let all = restricted == 0;
    let colour = if all {
        crate::visuals::accent(ui)
    } else {
        ui.visuals().warn_fg_color
    };
    ui.label(
        RichText::new(if all {
            format!("Every cell clears: {cleared} of {}.", cleared + restricted)
        } else {
            let verb = if restricted == 1 { "does" } else { "do" };
            format!(
                "{restricted} of {} cells {verb} not clear.",
                cleared + restricted
            )
        })
        .size(17.)
        .color(colour),
    );
    ui.add_space(4.);
    if let Some(binding) = facility["binding_cells"].as_object() {
        ui.label(RichText::new("What binds each limit").strong());
        egui::Grid::new("mesh-binding")
            .num_columns(5)
            .striped(true)
            .spacing([24., 4.])
            .show(ui, |ui| {
                for title in ["Limit", "When", "Cell", "Band", "Margin"] {
                    ui.label(RichText::new(title).strong());
                }
                ui.end_row();
                for (key, entry) in binding {
                    let (name, t) = key.rsplit_once('@').unwrap_or((key.as_str(), ""));
                    ui.label(name);
                    ui.label(t.parse::<f64>().map_or(t.to_owned(), |t| when_at(mesh, t)));
                    ui.label(RichText::new(entry["cell"].as_str().unwrap_or("?")).monospace());
                    let band = |i: usize| entry["band"][i].as_f64().unwrap_or(0.);
                    ui.label(format!(
                        "{} to {}",
                        model::sci(band(0)),
                        model::sci(band(1))
                    ));
                    let margin = entry["margin"].as_f64().unwrap_or(0.);
                    ui.label(margin_words(margin));
                    ui.end_row();
                }
            });
    }
    if let Some(components) = twin["components"].as_object().filter(|c| !c.is_empty()) {
        ui.add_space(6.);
        ui.label(RichText::new("Components").strong());
        for (name, component) in components {
            let verdict = component["verdict"].as_str().unwrap_or("?");
            let missing = component["missing_cells"].as_array().map_or(0, Vec::len);
            let mut text = format!("{name}: {verdict}");
            if missing > 0 {
                text.push_str(&format!(", {missing} cells not in the mesh"));
            }
            ui.label(text);
        }
    }
    let restricted: Vec<&Value> = twin["per_cell"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["verdict"] != "cleared")
        .collect();
    if !restricted.is_empty() {
        ui.add_space(6.);
        ui.label(RichText::new("Cells that do not clear").strong());
        for cell in restricted.iter().take(50) {
            ui.label(format!(
                "{}: at worst {}",
                cell["cell"].as_str().unwrap_or("?"),
                margin_words(cell["worst_margin"].as_f64().unwrap_or(0.))
            ));
        }
        if restricted.len() > 50 {
            ui.weak(format!(
                "and {} more; the file lists them all",
                restricted.len() - 50
            ));
        }
    }
}
