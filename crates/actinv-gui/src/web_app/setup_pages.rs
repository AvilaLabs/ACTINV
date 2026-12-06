//! The setup pages: data, material, schedule, projectile, spectrum and outputs.

use super::*;

impl Workbench {
    /// Data: the paths the problem records. The browser cannot read the files; the program that
    /// runs the problem does.
    pub(super) fn data_page(&mut self, ui: &mut egui::Ui) {
        visuals::heading(
            ui,
            "Data",
            "The nuclear data this problem uses: the standard data ACTINV installs, or files of your own.",
        );
        self.editors(ui, |this, ui| {
            egui::Frame::group(ui.style())
                .inner_margin(16.)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.heading("This problem's data");
                    ui.label("The program that runs the problem reads these files; the browser records the paths but does not read them. `catalog:` names point into the standard data that `actinv data fetch` installs.");
                    ui.horizontal(|ui| {
                        ui.label("Activation library (.npz)");
                        visuals::text_field(ui, &mut this.problem["library"]["path"]);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Primary decay data");
                        visuals::text_field(ui, &mut this.problem["decay"]["primary"]);
                    });
                });
        });
        ui.add_space(12.);
        egui::Frame::group(ui.style()).inner_margin(16.).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.heading("Build your own data");
            ui.label("Libraries are built from evaluated nuclear data files with the command line (`actinv build-library`, `build-damage`, `build-shielding`, `build-covariance`). Point the problem at what you built above.");
            ui.hyperlink_to("Download ACTINV", "./download/");
        });
    }

    pub(super) fn material_page(&mut self, ui: &mut egui::Ui) {
        visuals::heading(
            ui,
            "Define the material",
            "Use element symbols for natural composition, or individual isotope names for enrichment.",
        );
        self.editors(ui, |this, ui| {
            let mut marks = Marks::default();
            material::show(ui, &mut this.problem, &mut this.material_view, &mut marks);
        });
    }

    pub(super) fn schedule_page(&mut self, ui: &mut egui::Ui) {
        visuals::heading(
            ui,
            "Irradiation & cooling",
            "Durations accept units such as 5 min, 2 h, or 10 y. Each step is driven by a flux multiplier, a wall loading or a power; a zero flux multiplier is cooling.",
        );
        self.editors(ui, |this, ui| {
            let mut marks = Marks::default();
            let mut picker = BrowserPicker::default();
            let action = steps::show(
                ui,
                &mut this.problem,
                &mut this.steps,
                &mut picker,
                &mut marks,
            );
            if picker.request.is_some() {
                // the view reports a cancelled choice for any answer of `None`; the dialog is
                // still to come, so drop that note
                this.steps = StepsState::default();
            }
            this.start_pin(picker.request.take(), ui.ctx());
            if let StepsAction::Open(target) = action {
                this.page = page_for(target);
            }
            ui.small(PIN_NOTE);
        });
    }

    pub(super) fn projectile(&mut self, ui: &mut egui::Ui) {
        // Projectiles the picker offers; triton, helion and alpha stay in the JSON.
        const PROJECTILES: [&str; 4] = ["neutron", "proton", "deuteron", "gamma"];
        ui.horizontal(|ui| {
            ui.label("Projectile");
            let projectile = self.problem["projectile"]
                .as_str()
                .unwrap_or("neutron")
                .to_owned();
            if PROJECTILES.contains(&projectile.as_str()) {
                egui::ComboBox::from_id_salt("projectile")
                    .selected_text(&projectile)
                    .show_ui(ui, |ui| {
                        for choice in PROJECTILES {
                            if ui.selectable_label(projectile == choice, choice).clicked() {
                                self.problem["projectile"] = choice.into();
                            }
                        }
                    });
            } else {
                ui.label(format!("{projectile} (set in Advanced JSON)"));
            }
        });
        if self.problem["projectile"].as_str().unwrap_or("neutron") != "neutron" {
            ui.label("Charged-particle and photonuclear problems need a library for that projectile (named on Check & run) and a temperature of 0 K. The standard spectra are neutron shapes, so import this projectile's group values from transport below.");
        }
        ui.add_space(8.);
    }

    pub(super) fn spectrum_page(&mut self, ui: &mut egui::Ui) {
        visuals::heading(
            ui,
            "Source & spectrum",
            "The particle that irradiates the material and its energy spectrum. Normalization is always explicit.",
        );
        self.editors(ui, |this, ui| {
            this.projectile(ui);
            let source = crate::views::source::applies(&this.problem);
            let started_empty = !crate::views::source::has_flux(&this.problem);
            if source && started_empty {
                crate::views::source::starting_card(ui, &mut this.problem, &mut this.source_view);
            }
            let accent = visuals::accent(ui);
            ui.horizontal(|ui| {
                ui.label("Group structure");
                visuals::text_field(ui, &mut this.problem["spectrum"]["structure"]);
            });
            let mut normalized = this.problem["spectrum"]["total"].is_number();
            if ui
                .checkbox(
                    &mut normalized,
                    "Normalize group values to a total flux (particles/cm²/s)",
                )
                .changed()
            {
                if normalized {
                    this.problem["spectrum"]["total"] = json!(1e12);
                } else if let Some(spectrum) = this.problem["spectrum"].as_object_mut() {
                    spectrum.remove("total");
                }
            }
            if normalized {
                visuals::numeric(ui, &mut this.problem["spectrum"]["total"], 1e10);
            } else {
                ui.label("Group values are absolute group fluxes (particles/cm²/s).");
            }
            let mut descending = this.problem["spectrum"]["descending"]
                .as_bool()
                .unwrap_or(false);
            if ui
                .checkbox(&mut descending, "Input groups are highest-energy first")
                .changed()
            {
                this.problem["spectrum"]["descending"] = descending.into();
            }
            let points: Vec<[f64; 2]> = this.problem["spectrum"]["flux_per_group"]
                .as_array()
                .map(|values| {
                    values
                        .iter()
                        .enumerate()
                        .map(|(i, v)| [i as f64 + 1., model::number(v)])
                        .collect()
                })
                .unwrap_or_default();
            if !started_empty {
                Plot::new("incident")
                    .height(260.)
                    .allow_scroll(false)
                    .x_axis_label("Input group index")
                    .y_axis_label(if normalized {
                        "Relative group weight"
                    } else {
                        "Group flux (particles/cm²/s)"
                    })
                    .y_axis_formatter(|mark, _| crate::visuals::compact_number(mark.value))
                    .show(ui, |plot| {
                        plot.line(Line::new("Incident spectrum", points).color(accent));
                    });
            }
            ui.collapsing("Edit group values", |ui| {
                if let Some(values) = this.problem["spectrum"]["flux_per_group"].as_array_mut() {
                    egui::ScrollArea::vertical().max_height(200.).show_rows(
                        ui,
                        28.,
                        values.len(),
                        |ui, range| {
                            for i in range {
                                ui.horizontal(|ui| {
                                    ui.label(format!("Group {}", i + 1));
                                    visuals::numeric(ui, &mut values[i], 1.);
                                });
                            }
                        },
                    );
                }
            });
            if this.problem["spectrum"]["structure"].as_str() == Some("custom") {
                if let Some(boundaries) = outputs::boundaries_edit(
                    ui,
                    &this.problem["spectrum"]["boundaries_eV"],
                    "incident-boundaries",
                ) {
                    this.problem["spectrum"]["boundaries_eV"] = boundaries;
                }
            }
            if !started_empty {
                ui.collapsing("Spectrum by physical energy", |ui| {
                    visuals::spectrum(ui, &this.problem);
                });
            }
            ui.collapsing("Import or paste group values", |ui| {
                ui.label("Paste one flux column from a spreadsheet, or open a one-column CSV/text file. Optional header: flux. Set normalization and energy order above explicitly.");
                if ui.button("Open CSV / text").clicked() {
                    this.pick(FileKind::Spectrum, &["csv", "txt"], ui.ctx());
                }
                ui.add(
                    egui::TextEdit::multiline(&mut this.spectrum_text)
                        .desired_rows(5)
                        .hint_text("flux\n1.2e10\n3.4e9\n…"),
                );
                if ui.button("Check and apply group values").clicked() {
                    let named = this.problem["spectrum"]["structure"]
                        .as_str()
                        .map(actinv_data::groups::GroupStructure::named);
                    let count = match named {
                        Some(Ok(Some(group))) => group.groups(),
                        _ => this.problem["spectrum"]["boundaries_eV"]
                            .as_array()
                            .map_or(0, |v| v.len().saturating_sub(1)),
                    };
                    match crate::model::parse_group_values(&this.spectrum_text, count) {
                        Ok(values) => {
                            this.problem["spectrum"]["flux_per_group"] = json!(values);
                            this.report(Ok(format!("Imported {count} group values. Review normalization and energy order before downloading.")));
                        }
                        Err(error) => this.report(Err(error)),
                    }
                }
            });
            ui.label("Custom boundaries and optional photon, uncertainty, or response settings are available in Advanced JSON.");
            if source && !started_empty {
                ui.add_space(8.);
                crate::views::source::starting_card(ui, &mut this.problem, &mut this.source_view);
            }
        });
    }

    pub(super) fn outputs_page(&mut self, ui: &mut egui::Ui) {
        visuals::heading(
            ui,
            "What to compute",
            "Activity, decay heat and inventory are always computed. Add what else this problem should answer.",
        );
        self.editors(ui, |this, ui| {
            let mut marks = Marks::default();
            let mut picker = BrowserPicker::default();
            let action = outputs::show(
                ui,
                &mut this.problem,
                &mut this.outputs,
                &mut picker,
                &mut marks,
            );
            this.start_pin(picker.request.take(), ui.ctx());
            match action {
                OutputsAction::None => {}
                OutputsAction::Open(target) => this.page = page_for(target),
                // The browser leaves `spread.can_run` off, so the card never asks for this.
                OutputsAction::EstimateSpread => {}
            }
            ui.small(PIN_NOTE);
        });
    }
}
