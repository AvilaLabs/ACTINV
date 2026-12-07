//! Mesh & transport: activate every cell of a transport flux mesh, give the transport code its
//! shutdown-dose source back, and check which cells clear their limits. Four steps on one page,
//! each open once the one before it is done: the flux (`actinv import-flux`), the mesh run
//! (`actinv mesh`), the source (`actinv export-openmc-mesh`, `export-r2s`, `export-r2s-joint`,
//! `export-source`) and the facility check (`actinv twin`). This module holds the state, builds
//! the documents the commands read, reads what they write and draws the forms; the desktop page
//! runs the commands.
mod files;
mod state;
#[cfg(test)]
mod tests;
mod widgets;

use self::{
    state::FluxFormat,
    widgets::{
        banded_table, cell_table, file_field, response_words, step_header, step_picker, twin_view,
        unit,
    },
};
use crate::views::waste_forms;
use eframe::egui::{self, RichText};

pub use self::{
    files::{
        cell_result, import_args, mesh_notes, mesh_spec, photon_nuclides, read_banded, read_flux,
        read_mesh, twin_spec,
    },
    state::{Code, Component, Flux, Limit, MeshAction, MeshRun, MeshState, SourceKind, Written},
};

/// The covariance a banded mesh reads; the same one the waste and certify pages use.
pub const COVARIANCE: &str = "catalog:tendl-2025-irdff-ii-mf32-neutron-709g-covariance";

/// What the form needs from the page.
pub struct Context<'a> {
    /// Notes on the problem as a mesh run sees it, and the reason it cannot run, if any.
    pub notes: &'a [String],
    pub refused: Option<&'a str>,
    /// The nuclides that carry the photons in the open result, which a banded mesh bands.
    pub photon_nuclides: usize,
    pub covariance: bool,
    /// The command running now, if one of this page's.
    pub running: Option<&'static str>,
    pub busy: bool,
}

/// Draw the page body and return what the page must do.
pub fn show(ui: &mut egui::Ui, state: &mut MeshState, context: &Context) -> MeshAction {
    let mut action = MeshAction::None;
    let warn = ui.visuals().warn_fg_color;
    let error = ui.visuals().error_fg_color;
    let idle = !context.busy;

    // 1. The flux
    let flux_done = state
        .flux
        .as_ref()
        .map(|f| format!("{} cells, {} groups", f.cells, f.groups));
    waste_forms::card(ui, |ui| {
        step_header(ui, 1, "The flux on the mesh", flux_done.as_deref(), true);
        ui.label("The flux tally of your transport run, per mesh cell and energy group.");
        ui.add_space(6.);
        if let Some(flux) = state.flux.as_ref().filter(|_| !state.change_flux) {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(flux.path.file_name().unwrap_or_default().to_string_lossy())
                        .monospace(),
                )
                .on_hover_text(flux.path.display().to_string());
                ui.label(format!(
                    "{} cells, {} energy groups, {}",
                    flux.cells, flux.groups, flux.units
                ));
                ui.weak(format!(
                    "SHA-256 {}…",
                    &flux.sha256[..12.min(flux.sha256.len())]
                ))
                .on_hover_text(&flux.sha256);
            });
            ui.add_space(4.);
            if ui
                .add_enabled(idle, egui::Button::new("Use another flux…"))
                .clicked()
            {
                state.change_flux = true;
            }
            return;
        }
        egui::Grid::new("mesh-flux")
            .num_columns(2)
            .spacing([12., 8.])
            .show(ui, |ui| {
                ui.label("From");
                ui.horizontal_wrapped(|ui| {
                    for format in FluxFormat::ALL {
                        if ui
                            .selectable_value(&mut state.format, format, format.label())
                            .changed()
                        {
                            state.source = None;
                        }
                    }
                });
                ui.end_row();
                ui.label("File");
                if file_field(ui, state.source.as_ref(), "Choose…") {
                    action = MeshAction::PickSource;
                }
                ui.end_row();
                if state.format.tally() {
                    ui.label("Tally");
                    ui.add(egui::DragValue::new(&mut state.tally).range(1..=u64::from(u32::MAX)));
                    ui.end_row();
                    ui.label("Source rate");
                    ui.horizontal(|ui| {
                        waste_forms::amount(ui, &mut state.source_rate, 120.);
                        ui.weak("source particles per second; makes the per-particle tally a flux");
                    });
                    ui.end_row();
                }
                if state.format == FluxFormat::Fispact {
                    ui.label("Groups");
                    if file_field(ui, state.groups.as_ref(), "Choose…") {
                        action = MeshAction::PickGroups;
                    }
                    ui.end_row();
                }
            });
        ui.add_space(6.);
        if state.format != FluxFormat::Actinv {
            ui.horizontal(|ui| {
                let ready = idle && import_args(state).is_ok();
                if waste_forms::primary(ui, ready, "Import flux").clicked() {
                    action = MeshAction::Import;
                }
                if context.running == Some("import-flux") {
                    ui.spinner();
                    ui.weak("Importing…");
                } else if let Err(why) = import_args(state) {
                    ui.weak(why);
                }
            });
        }
        if state.flux.is_some() && ui.button("Keep the current flux").clicked() {
            state.change_flux = false;
        }
    });

    // 2. The mesh run
    let mesh_done = state.mesh.as_ref().map(|m| {
        if m.complete {
            format!("{} cells solved", m.cells)
        } else {
            format!("{} cells so far", m.cells)
        }
    });
    let can_run = state.flux.is_some();
    waste_forms::card(ui, |ui| {
        step_header(
            ui,
            2,
            "Activate every cell",
            mesh_done.as_deref(),
            can_run || state.mesh.is_some(),
        );
        ui.label("Solves the problem as it is set up now in every cell: the material, the irradiation and cooling, the library and what to compute. Each cell's flux takes the place of the spectrum; the schedule's flux multipliers scale it.");
        ui.add_space(6.);
        for note in context.notes {
            ui.colored_label(warn, note);
        }
        if let Some(refused) = context.refused {
            ui.colored_label(error, refused);
        }
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(context.covariance, |ui| {
                ui.checkbox(&mut state.bands, "Uncertainty bands");
            });
            if context.covariance {
                ui.weak(if context.photon_nuclides > 0 {
                    format!(
                        "Bands the activity, the heat and the {} nuclides that carry the photons in the open result: the banded source and the facility check need them.",
                        context.photon_nuclides
                    )
                } else {
                    "Bands the activity and the heat. Run the problem once first so the bands also cover the nuclides that carry the photons.".to_owned()
                });
            } else {
                ui.weak("Needs the TENDL-2025 covariance.");
                if ui.link("Install it on Data").clicked() {
                    action = MeshAction::OpenData;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Threads");
            ui.add(egui::DragValue::new(&mut state.threads).range(1..=16));
            ui.weak("cells solved at once");
        });
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            let cells = state.flux.as_ref().map_or(0, |f| f.cells);
            let ready = idle && can_run && context.refused.is_none();
            let label = match cells {
                0 => "Activate the cells".to_owned(),
                1 => "Activate 1 cell".to_owned(),
                n => format!("Activate {n} cells"),
            };
            if waste_forms::primary(ui, ready, &label).clicked() {
                action = MeshAction::Activate;
            }
            if state.unfinished.is_some()
                && ui
                    .add_enabled(idle, egui::Button::new("Resume"))
                    .on_hover_text("Solve only the cells the stopped run did not reach")
                    .clicked()
            {
                action = MeshAction::Resume;
            }
            if ui
                .add_enabled(idle, egui::Button::new("Open a mesh result…"))
                .clicked()
            {
                action = MeshAction::OpenMesh;
            }
            if context.running == Some("mesh") {
                ui.spinner();
                ui.weak("Solving the cells; cancel from the toolbar. A stopped run can resume.");
            } else if !can_run {
                ui.weak("Bring in the flux first.");
            }
        });
        if let Some(mesh) = &state.mesh {
            ui.add_space(8.);
            if !mesh.complete {
                ui.colored_label(
                    warn,
                    "This run stopped before its last cell; Resume solves the rest.",
                );
            }
            let pick = cell_table(ui, state, context);
            if let Some(id) = pick {
                action = MeshAction::OpenCell(id);
            }
        }
    });

    // 3. The source
    let mesh_ready = state.mesh.as_ref().is_some_and(|m| m.complete);
    let source_done = state
        .written
        .as_ref()
        .map(|w| format!("{} files written", w.files.len()));
    waste_forms::card(ui, |ui| {
        step_header(
            ui,
            3,
            "The shutdown-dose source",
            source_done.as_deref(),
            mesh_ready,
        );
        ui.label("The decay photons of every cell at one step, as the source of the photon transport run that gives the shutdown dose.");
        let Some(mesh) = state.mesh.as_ref().filter(|m| m.complete) else {
            ui.weak("Activate the cells first.");
            return;
        };
        if !mesh.photons {
            ui.colored_label(warn, "This mesh has no decay photons: ask for photons or dose under What to compute and activate again.");
            return;
        }
        let banded = !mesh.banded.is_empty();
        let joint = mesh.spec.is_some();
        let geometry = mesh.geometry;
        ui.add_space(6.);
        egui::Grid::new("mesh-source")
            .num_columns(2)
            .spacing([12., 8.])
            .show(ui, |ui| {
                ui.label("Step");
                // the picker borrows the state; the mesh is read again inside it
                let mesh = state.mesh.take();
                if let Some(mesh) = &mesh {
                    step_picker(ui, state, mesh);
                }
                state.mesh = mesh;
                ui.end_row();
                ui.label("Source");
                ui.vertical(|ui| {
                    ui.add_enabled_ui(banded, |ui| {
                        ui.radio_value(&mut state.kind, SourceKind::Banded, "Banded source, with each cell's uncertainty")
                    }).response.on_disabled_hover_text("Needs a mesh activated with Uncertainty bands.");
                    ui.add_enabled_ui(geometry, |ui| {
                        ui.radio_value(&mut state.kind, SourceKind::PerCell, "One OpenMC source per cell, without bands")
                    }).response.on_disabled_hover_text("Needs a flux mesh with cell bounds.");
                });
                ui.end_row();
                if state.kind == SourceKind::Banded {
                    ui.label("For");
                    ui.horizontal_wrapped(|ui| {
                        for code in Code::ALL {
                            ui.selectable_value(&mut state.code, code, code.label());
                        }
                    });
                    ui.end_row();
                    ui.label("");
                    ui.add_enabled_ui(joint, |ui| {
                        ui.checkbox(&mut state.joint, "Correlate the bands between cells")
                            .on_hover_text("Adds the cell-to-cell correlated sigma; takes about as long as activating the mesh.")
                            .on_disabled_hover_text("Needs a mesh this page activated: the correlation reads its spec.");
                    });
                    ui.end_row();
                }
            });
        if !banded && state.kind == SourceKind::Banded && geometry {
            state.kind = SourceKind::PerCell;
        }
        let possible = match state.kind {
            SourceKind::Banded => banded,
            SourceKind::PerCell => geometry,
        };
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            if waste_forms::primary(ui, idle && possible, "Write the source").clicked() {
                action = MeshAction::WriteSource;
            }
            if state.written.is_some()
                && ui
                    .add_enabled(idle, egui::Button::new("Save to folder…"))
                    .clicked()
            {
                action = MeshAction::SaveSource;
            }
            if let Some(running) = context.running.filter(|r| r.starts_with("export")) {
                ui.spinner();
                ui.weak(if running == "export-r2s-joint" {
                    "Correlating the bands; this takes about as long as the mesh run."
                } else {
                    "Writing the source…"
                });
            }
        });
        if let Some(written) = &state.written {
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                for file in &written.files {
                    let name = file.file_name().unwrap_or_default().to_string_lossy();
                    ui.label(RichText::new(name).monospace())
                        .on_hover_text(file.display().to_string());
                }
            });
            if let Some(banded) = &written.banded {
                banded_table(ui, banded);
            }
        }
    });

    // 4. The facility check
    let twin_done = state.twin.as_ref().map(|t| {
        format!(
            "{} cleared, {} restricted",
            t["facility"]["cleared"].as_u64().unwrap_or(0),
            t["facility"]["restricted"].as_u64().unwrap_or(0)
        )
    });
    let banded = state
        .mesh
        .as_ref()
        .is_some_and(|m| m.complete && !m.banded.is_empty());
    waste_forms::card(ui, |ui| {
        step_header(ui, 4, "Facility check", twin_done.as_deref(), banded);
        ui.label("Which cells clear their limits once the data uncertainty is counted: a cell clears only when its whole band does.");
        let Some(mesh) = state.mesh.as_ref().filter(|_| banded) else {
            ui.weak("Activate the cells with Uncertainty bands first.");
            return;
        };
        let responses = mesh.banded.clone();
        let ids = mesh.ids().join(", ");
        if state.limits.is_empty() {
            state.limits.push(Limit {
                name: "activity".into(),
                response: if responses.iter().any(|r| r == "activity.total") {
                    "activity.total".into()
                } else {
                    responses[0].clone()
                },
                value: 0.,
                at_most: true,
            });
        }
        ui.add_space(6.);
        ui.label(RichText::new("Limits").strong());
        let mut remove = None;
        egui::Grid::new("mesh-limits")
            .num_columns(5)
            .spacing([10., 6.])
            .show(ui, |ui| {
                for (i, limit) in state.limits.iter_mut().enumerate() {
                    ui.add_sized(
                        [150., ui.spacing().interact_size.y],
                        egui::TextEdit::singleline(&mut limit.name).hint_text("name"),
                    );
                    egui::ComboBox::from_id_salt(("mesh-limit-response", i))
                        .width(200.)
                        .selected_text(response_words(&limit.response))
                        .show_ui(ui, |ui| {
                            for response in &responses {
                                ui.selectable_value(
                                    &mut limit.response,
                                    response.clone(),
                                    response_words(response),
                                );
                            }
                        });
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut limit.at_most, true, "at most");
                        ui.selectable_value(&mut limit.at_most, false, "at least");
                    });
                    ui.horizontal(|ui| {
                        waste_forms::amount(ui, &mut limit.value, 110.);
                        ui.weak(unit(&limit.response));
                    });
                    if ui
                        .small_button("×")
                        .on_hover_text("Remove this limit")
                        .clicked()
                    {
                        remove = Some(i);
                    }
                    ui.end_row();
                }
            });
        if let Some(i) = remove {
            state.limits.remove(i);
        }
        if ui.button("Add a limit").clicked() {
            state.limits.push(Limit {
                name: String::new(),
                response: "heat.total".into(),
                value: 0.,
                at_most: true,
            });
        }
        ui.add_space(4.);
        ui.horizontal(|ui| {
            ui.label("When");
            let words = |step: Option<usize>| match step {
                None => "At every step".to_owned(),
                Some(i) => format!("Step {}, {}", i + 1, mesh.when(i)),
            };
            egui::ComboBox::from_id_salt("mesh-twin-step")
                .width(260.)
                .selected_text(words(state.twin_step))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut state.twin_step, None, words(None));
                    for i in 0..mesh.steps() {
                        ui.selectable_value(&mut state.twin_step, Some(i), words(Some(i)));
                    }
                });
            ui.weak("a clearance limit usually applies after a set cooling time");
        });
        ui.add_space(8.);
        ui.label(RichText::new("Components").strong());
        ui.weak(
            "Optional: name groups of cells, such as a plate or a flange, to get one verdict each.",
        );
        let mut remove = None;
        egui::Grid::new("mesh-components")
            .num_columns(3)
            .spacing([10., 6.])
            .show(ui, |ui| {
                for (i, component) in state.components.iter_mut().enumerate() {
                    ui.add_sized(
                        [150., ui.spacing().interact_size.y],
                        egui::TextEdit::singleline(&mut component.name).hint_text("name"),
                    );
                    ui.add_sized(
                        [380., ui.spacing().interact_size.y],
                        egui::TextEdit::singleline(&mut component.cells).hint_text(&ids),
                    );
                    if ui
                        .small_button("×")
                        .on_hover_text("Remove this component")
                        .clicked()
                    {
                        remove = Some(i);
                    }
                    ui.end_row();
                }
            });
        if let Some(i) = remove {
            state.components.remove(i);
        }
        if ui.button("Add a component").clicked() {
            state.components.push(Component::default());
        }
        ui.add_space(8.);
        let spec = state.mesh.as_ref().map(|m| twin_spec(state, m));
        ui.horizontal_wrapped(|ui| {
            let ready = idle && spec.as_ref().is_some_and(Result::is_ok);
            if waste_forms::primary(ui, ready, "Check the facility").clicked() {
                action = MeshAction::Check;
            }
            if let Some(Err(why)) = &spec {
                ui.weak(why);
            }
        });
        if let Some(twin) = &state.twin {
            ui.add_space(8.);
            twin_view(ui, twin, state.mesh.as_ref());
        }
    });
    action
}
