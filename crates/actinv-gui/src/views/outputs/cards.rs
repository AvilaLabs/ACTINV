//! Card chrome and the summary, photon and pathway cards.
use super::*;

// ---- cards --------------------------------------------------------------------------------------

pub(super) enum Status {
    Off,
    Ready,
    Needs(String),
    Conflict,
}

pub(super) fn status(on: bool, needs: Option<String>, conflict: bool) -> Status {
    if conflict {
        Status::Conflict
    } else if !on {
        Status::Off
    } else if let Some(needs) = needs {
        Status::Needs(needs)
    } else {
        Status::Ready
    }
}

/// Whether the solver's message names one of this card's spec sections.
pub(super) fn mentions(problem: &Option<String>, words: &[&str]) -> bool {
    problem
        .as_deref()
        .is_some_and(|text| words.iter().any(|word| text.contains(word)))
}

pub(super) fn show_status(ui: &mut egui::Ui, status: &Status) {
    match status {
        Status::Off => {
            ui.weak("off");
        }
        Status::Ready => {
            ui.label("ready");
        }
        Status::Needs(what) => {
            ui.colored_label(ui.visuals().warn_fg_color, format!("needs {what}"));
        }
        Status::Conflict => {
            ui.colored_label(ui.visuals().error_fg_color, "conflict: see below");
        }
    }
}

/// A card: enable box and status on the header row, then the body. Returns the card's rectangle.
pub(super) fn card(
    ui: &mut egui::Ui,
    title: &str,
    on: &mut bool,
    interactive: bool,
    status: &Status,
    body: impl FnOnce(&mut egui::Ui),
) -> egui::Rect {
    let response = egui::Frame::group(ui.style())
        .inner_margin(16.)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.add_enabled(
                    interactive,
                    egui::Checkbox::new(on, RichText::new(title).strong()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    show_status(ui, status);
                });
            });
            body(ui);
        });
    ui.add_space(8.);
    response.response.rect
}

pub(super) fn summary_card(
    ui: &mut egui::Ui,
    doc: &mut Value,
    problem: &Option<String>,
) -> egui::Rect {
    let enabled = summary_on(doc);
    let mut on = enabled;
    let state = status(enabled, None, mentions(problem, &["summary"]));
    let rect = card(ui, "Step summary", &mut on, true, &state, |ui| {
        ui.label(
            "Feeds the Tables page: step totals, elements and dominant nuclides in every step.",
        );
        if enabled {
            ui.horizontal_wrapped(|ui| {
                int_field(
                    ui,
                    "Dominant list size",
                    doc,
                    "summary.dominant_top",
                    10,
                    1..=256,
                );
                float_field(
                    ui,
                    "Min atoms",
                    doc,
                    "summary.min_atoms",
                    0.,
                    0.0..=f64::MAX,
                    1.,
                );
            });
            ui.horizontal_wrapped(|ui| {
                check_field(
                    ui,
                    "Include stable nuclides",
                    doc,
                    "summary.include_stable",
                    true,
                );
                check_field(ui, "Nuclide table", doc, "summary.nuclides", true);
                check_field(ui, "Element table", doc, "summary.elements", true);
            });
        }
        let mut depletion = bool_at(doc, "summary.depletion", false);
        if ui
            .checkbox(
                &mut depletion,
                "Depletion table (per-step removal of each initial nuclide, by channel)",
            )
            .changed()
        {
            set_depletion(doc, depletion);
        }
    });
    if on != enabled {
        set_summary(doc, on);
    }
    rect
}

pub(super) fn photon_needs(doc: &Value) -> Option<String> {
    if get(doc, "photon.bremsstrahlung").is_object()
        && strings_at(doc, "photon.bremsstrahlung.nuclides").is_empty()
    {
        return Some("bremsstrahlung nuclides".into());
    }
    if str_at(doc, "photon.response.path").is_empty() {
        return Some("response file".into());
    }
    None
}

pub(super) fn photons_card(
    ui: &mut egui::Ui,
    doc: &mut Value,
    st: &mut OutputsState,
    picker: &mut dyn Picker,
    problem: &Option<String>,
) {
    let enabled = output_enabled(doc, "photons");
    let mut on = enabled;
    let state = status(
        enabled,
        photon_needs(doc),
        mentions(problem, &["photon", "options.outputs"]),
    );
    card(ui, "Decay photons and dose", &mut on, true, &state, |ui| {
        ui.label("Photon source of every step; with a response file also the contact dose proxy.");
        if !enabled {
            if get(doc, "photon.point_source").is_object()
                || get(doc, "photon.bremsstrahlung").is_object()
            {
                ui.label("Point-source dose and bremsstrahlung in this document need this output.");
            }
            return;
        }
        let structure = match str_at(doc, "photon.group_structure") {
            "" => "fispact-24".to_owned(),
            text => text.to_owned(),
        };
        let mut chosen = None;
        ui.horizontal(|ui| {
            ui.label("Group structure");
            egui::ComboBox::from_id_salt("photon-group-structure")
                .selected_text(&structure)
                .show_ui(ui, |ui| {
                    for option in ["fispact-24", "steiner-22", "custom"] {
                        if ui.selectable_label(structure == option, option).clicked() {
                            chosen = Some(option);
                        }
                    }
                });
        });
        if let Some(option) = chosen.filter(|option| *option != structure) {
            set(doc, "photon.group_structure", json!(option));
            if option != "custom" {
                set(doc, "photon.group_boundaries_eV", Value::Null);
            }
        }
        if structure == "custom" {
            if let Some(applied) = boundaries_edit(
                ui,
                get(doc, "photon.group_boundaries_eV"),
                "photon-boundaries",
            ) {
                set(doc, "photon.group_boundaries_eV", applied);
            }
        }
        ui.horizontal_wrapped(|ui| {
            float_field(
                ui,
                "Build-up factor",
                doc,
                "photon.build_up_factor",
                2.,
                f64::MIN_POSITIVE..=f64::MAX,
                0.1,
            );
            float_field(
                ui,
                "Gamma cutoff (eV)",
                doc,
                "photon.gamma_constant_cutoff_eV",
                20000.,
                0.0..=f64::MAX,
                100.,
            );
        });
        reference(
            ui,
            doc,
            "photon.response",
            picker,
            "Dose response",
            "Photon response data",
            &["json"],
            true,
        );
        ui.add_space(4.);
        let point = get(doc, "photon.point_source").is_object();
        let mut point_on = point;
        if ui.checkbox(&mut point_on, "Dose at distance").changed() {
            set_point_source(doc, point_on);
        }
        if point {
            ui.horizontal_wrapped(|ui| {
                float_field(
                    ui,
                    "Distance (m)",
                    doc,
                    "photon.point_source.distance_m",
                    1.,
                    POINT_SOURCE_MIN_DISTANCE_M..=f64::MAX,
                    0.1,
                );
                check_field(
                    ui,
                    "Air attenuation",
                    doc,
                    "photon.point_source.air_attenuation",
                    true,
                );
                if bool_at(doc, "photon.point_source.air_attenuation", true) {
                    float_field(
                        ui,
                        "Air density (g/cm3)",
                        doc,
                        "photon.point_source.air_density_g_cm3",
                        1.20479e-3,
                        f64::MIN_POSITIVE..=f64::MAX,
                        1e-5,
                    );
                }
            });
            ui.weak("The distance is at least 0.3 m. Air attenuation needs an air mass attenuation curve in the response file; without one the dose is null.");
        }
        let brems = get(doc, "photon.bremsstrahlung").is_object();
        let mut brems_on = brems;
        if ui.checkbox(&mut brems_on, "Bremsstrahlung").changed() {
            set_bremsstrahlung(doc, brems_on);
        }
        if brems {
            ui.label("Nuclides, canonical names such as Cl36, Ar42 or K42:");
            string_list(
                ui,
                doc,
                "photon.bremsstrahlung.nuclides",
                &mut st.nuclides,
                Some(canonical_nuclide),
                "e.g. Cl36",
                false,
            );
        }
    });
    if on != enabled {
        set_output(doc, "photons", on);
    }
}

pub(super) fn pathways_card(
    ui: &mut egui::Ui,
    doc: &mut Value,
    st: &mut OutputsState,
    problem: &Option<String>,
) {
    let first = output_enabled(doc, "pathways");
    let routes = routes_on(doc);
    let enabled = first || routes;
    let mut on = enabled;
    let state = status(enabled, None, mentions(problem, &["pathways"]));
    card(ui, "Production pathways", &mut on, true, &state, |ui| {
        ui.label("Which reactions and decays made the nuclides in the result.");
        let mut first_on = first;
        if ui
            .checkbox(&mut first_on, "Ranked first products (trace mode)")
            .changed()
        {
            set_output(doc, "pathways", first_on);
        }
        let mut routes_checked = routes;
        if ui
            .checkbox(&mut routes_checked, "Full routes with closure")
            .changed()
        {
            set_routes(doc, routes_checked);
        }
        if !routes {
            return;
        }
        ui.label("Targets, empty for the dominant nuclides of the final step:");
        string_list(
            ui,
            doc,
            "pathways.targets",
            &mut st.targets,
            None,
            "e.g. Co60",
            false,
        );
        ui.horizontal_wrapped(|ui| {
            choice_field(
                ui,
                "Rank by",
                "pathways-rank-by",
                doc,
                "pathways.rank_by",
                "activity",
                &["activity", "heat"],
            );
            int_field(ui, "Top targets", doc, "pathways.top_targets", 10, 1..=1000);
            int_field(ui, "Max depth", doc, "pathways.max_depth", 10, 1..=64);
        });
        ui.horizontal_wrapped(|ui| {
            float_field(
                ui,
                "Route floor",
                doc,
                "pathways.path_floor",
                0.005,
                f64::MIN_POSITIVE..=1.0,
                0.001,
            );
            float_field(
                ui,
                "Loop floor",
                doc,
                "pathways.loop_floor",
                0.01,
                0.0..=1.0,
                0.001,
            );
            int_field(
                ui,
                "Max routes",
                doc,
                "pathways.max_paths",
                100,
                1..=100_000,
            );
        });
        check_field(
            ui,
            "Also report each route by schedule step",
            doc,
            "pathways.by_step",
            false,
        );
        ui.collapsing("More: sources", |ui| {
            ui.label("Source nuclides, empty for every initial nuclide:");
            string_list(
                ui,
                doc,
                "pathways.sources",
                &mut st.sources,
                None,
                "e.g. Fe56",
                false,
            );
        });
    });
    if on != enabled {
        if on {
            set_output(doc, "pathways", true);
        } else {
            set_output(doc, "pathways", false);
            set_routes(doc, false);
        }
    }
}
