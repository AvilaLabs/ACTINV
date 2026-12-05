//! The geometry card and its pasted flux relative errors.
use super::*;

pub(super) fn geometry_card(
    ui: &mut egui::Ui,
    doc: &mut Value,
    st: &mut OutputsState,
    picker: &mut dyn Picker,
    problem: &Option<String>,
    action: &mut OutputsAction,
) {
    let enabled = geometry_on(doc);
    let table_mode = bondarenko(doc);
    let mut on = enabled;
    let needs = if get(doc, "self_shielding.geometry.resonance_files")
        .as_array()
        .is_none_or(|files| files.is_empty())
    {
        Some("resonance files".to_owned())
    } else if get(doc, "self_shielding.geometry.density_g_cm3").is_null()
        && get(doc, "material.density_g_cm3").is_null()
    {
        Some("a density".to_owned())
    } else {
        None
    };
    let state = status(
        enabled,
        needs,
        mentions(problem, &["self_shielding", "shielding"]),
    );
    card(
        ui,
        "Geometry self-shielding",
        &mut on,
        enabled || !table_mode,
        &state,
        |ui| {
            ui.label("Resolved-resonance self-shielding of a foil, wire, sphere or cylinder target (FISPACT-II SSFGEOMETRY).");
            if table_mode && !enabled {
                ui.label("A Bondarenko table is set. Geometry is exclusive with it; edit the table in Advanced JSON.");
                return;
            }
            if !enabled {
                return;
            }
            ui.horizontal_wrapped(|ui| {
                let shape = str_at(doc, "self_shielding.geometry.shape").to_owned();
                let mut chosen = None;
                ui.label("Shape");
                egui::ComboBox::from_id_salt("geometry-shape")
                    .selected_text(&shape)
                    .show_ui(ui, |ui| {
                        for option in ["foil", "wire", "sphere", "cylinder"] {
                            if ui.selectable_label(shape == option, option).clicked() {
                                chosen = Some(option);
                            }
                        }
                    });
                if let Some(option) = chosen.filter(|option| *option != shape) {
                    set(doc, "self_shielding.geometry.shape", json!(option));
                    if option == "cylinder" {
                        let length = f64_at(doc, "self_shielding.geometry.length_cm", 0.01);
                        set(doc, "self_shielding.geometry.height_cm", json!(length));
                    } else {
                        remove(doc, "self_shielding.geometry.height_cm");
                    }
                }
                let cylinder = str_at(doc, "self_shielding.geometry.shape") == "cylinder";
                let foil = str_at(doc, "self_shielding.geometry.shape") == "foil";
                float_field(
                    ui,
                    if foil {
                        "Thickness (cm)"
                    } else {
                        "Radius (cm)"
                    },
                    doc,
                    "self_shielding.geometry.length_cm",
                    0.01,
                    f64::MIN_POSITIVE..=f64::MAX,
                    0.001,
                );
                if cylinder {
                    float_field(
                        ui,
                        "Height (cm)",
                        doc,
                        "self_shielding.geometry.height_cm",
                        0.01,
                        f64::MIN_POSITIVE..=f64::MAX,
                        0.001,
                    );
                }
            });
            let own = get(doc, "self_shielding.geometry.density_g_cm3").as_f64();
            let material = get(doc, "material.density_g_cm3").as_f64();
            ui.horizontal_wrapped(|ui| match (own, material) {
                (Some(_), material) => {
                    float_field(
                        ui,
                        "Density (g/cm3)",
                        doc,
                        "self_shielding.geometry.density_g_cm3",
                        1.,
                        f64::MIN_POSITIVE..=f64::MAX,
                        0.01,
                    );
                    if material.is_some() && ui.button("Use material density").clicked() {
                        remove(doc, "self_shielding.geometry.density_g_cm3");
                    }
                }
                (None, Some(material)) => {
                    ui.label(format!("Density from Material: {material} g/cm3"));
                    if ui.button("Set a density here").clicked() {
                        set(
                            doc,
                            "self_shielding.geometry.density_g_cm3",
                            json!(material),
                        );
                    }
                }
                (None, None) => {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "A density is required, here or on Material.",
                    );
                    if ui.button("Set density on Material").clicked() {
                        *action = OutputsAction::Open(Target::Material);
                    }
                }
            });
            ui.label("Resonance files (ENDF-6 evaluations, one nuclide each):");
            let files = get(doc, "self_shielding.geometry.resonance_files")
                .as_array()
                .cloned()
                .unwrap_or_default();
            let mut drop_at = None;
            for (index, file) in files.iter().enumerate() {
                ui.push_id(index, |ui| {
                    ui.horizontal(|ui| {
                        ui.monospace(file["path"].as_str().unwrap_or(""));
                        if ui.small_button("Remove").clicked() {
                            drop_at = Some(index);
                        }
                    });
                });
            }
            let mut added = None;
            if ui.button("Add resonance file").clicked() {
                added = picker.pick("Resonance evaluation (ENDF-6)", &[]);
            }
            if drop_at.is_some() || added.is_some() {
                let mut list = files.clone();
                if let Some(index) = drop_at {
                    list.remove(index);
                }
                if let Some(pinned) = added {
                    list.push(json!({"path": pinned.path, "sha256": pinned.sha256}));
                }
                set(doc, "self_shielding.geometry.resonance_files", json!(list));
            }
            ui.horizontal(|ui| {
                choice_field(
                    ui,
                    "Profile",
                    "geometry-profile",
                    doc,
                    "self_shielding.geometry.profile",
                    "none",
                    &["none", "endfb8", "tendl"],
                );
                ui.weak("endfb8 for ENDF/B-VIII.1 files, tendl for TENDL");
            });
            ui.label("Restrict to nuclides or elements, empty for every nuclide a file supplies:");
            string_list(
                ui,
                doc,
                "self_shielding.geometry.choose",
                &mut st.choose,
                None,
                "e.g. W",
                true,
            );
            ui.horizontal(|ui| {
                choice_field(
                    ui,
                    "Reactions",
                    "geometry-reactions",
                    doc,
                    "self_shielding.geometry.reactions",
                    "all",
                    &["all", "capture"],
                );
            });
        },
    );
    if on != enabled {
        set_geometry(doc, on);
    }
}

/// `spectrum.relative_error`: each group's tally relative standard uncertainty, in the order of
/// `flux_per_group`. Pasted and applied as a whole, never partly written.
pub(super) fn relative_errors(ui: &mut egui::Ui, doc: &mut Value, draft: &mut ListDraft) {
    let count = get(doc, "spectrum.flux_per_group")
        .as_array()
        .map_or(0, Vec::len);
    match get(doc, "spectrum.relative_error").as_array() {
        Some(values) => ui.label(format!(
            "Relative errors: {} of {count} groups given.",
            values.len()
        )),
        None => ui.label(format!(
            "Relative errors: none given. Paste one fraction per flux group ({count}), in the order of the flux values."
        )),
    };
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::multiline(&mut draft.text)
                .desired_rows(2)
                .desired_width(320.)
                .hint_text("0.02 0.03 0.05 \u{2026}"),
        );
        ui.vertical(|ui| {
            if ui.button("Apply").clicked() {
                match parse_relative_errors(&draft.text, count) {
                    Ok(values) => {
                        set(doc, "spectrum.relative_error", json!(values));
                        draft.text.clear();
                        draft.note = None;
                    }
                    Err(error) => draft.note = Some(error),
                }
            }
            if get(doc, "spectrum.relative_error").is_array() && ui.button("Clear").clicked() {
                remove(doc, "spectrum.relative_error");
            }
        });
    });
    if let Some(note) = &draft.note {
        ui.colored_label(ui.visuals().error_fg_color, note);
    }
}
