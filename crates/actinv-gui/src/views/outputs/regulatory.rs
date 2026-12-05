//! Bundled regulatory tables and the regulatory card.
use super::*;

// ---- bundled regulatory tables -------------------------------------------------------------------

pub(super) struct ResponseInfo {
    id: String,
    kind: String,
    basis: String,
}

pub(super) struct TableInfo {
    pub(super) title: String,
    /// Label and text of each source field the table carries (jurisdiction, scope, citation ...).
    pub(super) source: Vec<(&'static str, String)>,
    pub(super) responses: Vec<ResponseInfo>,
}

/// What the picker shows for a bundled table, read from the table itself.
pub(super) fn table_info(name: &str) -> Result<TableInfo, String> {
    let value: Value = serde_json::from_str(radiological::bundled_table(name)?)
        .map_err(|error| format!("bundled table '{name}': {error}"))?;
    let text = |node: &Value, key: &str| node.get(key).and_then(Value::as_str).map(str::to_owned);
    let mut source = Vec::new();
    for (label, key) in [
        ("Jurisdiction", "jurisdiction"),
        ("Scope", "scope"),
        ("Citation", "citation"),
        ("Edition", "edition"),
        ("Retrieved", "retrieved"),
        ("Licence", "licence"),
    ] {
        if let Some(entry) = text(&value["source"], key) {
            source.push((label, entry));
        }
    }
    let responses = value["responses"]
        .as_array()
        .map(|list| {
            list.iter()
                .map(|response| ResponseInfo {
                    id: text(response, "id").unwrap_or_default(),
                    kind: text(response, "kind").unwrap_or_default(),
                    basis: text(response, "basis").unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(TableInfo {
        title: text(&value, "title").unwrap_or_else(|| name.to_owned()),
        source,
        responses,
    })
}

pub(super) const LUNG_CLASSES: [&str; 3] = ["fast", "medium", "slow"];

/// The uranium lung-absorption class a bundled response ID ends in (`...-u-fast`).
pub(super) fn lung_class(id: &str) -> Option<&'static str> {
    LUNG_CLASSES
        .into_iter()
        .find(|class| id.ends_with(&format!("-u-{class}")))
}

pub(super) fn has_lung_classes(info: &TableInfo) -> bool {
    info.responses.iter().any(|r| lung_class(&r.id).is_some())
}

/// The class selected in `radiological.responses`, if any. There is no default.
pub(super) fn chosen_lung(doc: &Value) -> Option<&'static str> {
    strings_at(doc, "radiological.responses")
        .iter()
        .find_map(|id| lung_class(id))
}

/// Select (or with `None` clear) the uranium class; other selected responses are kept.
pub(super) fn choose_lung(doc: &mut Value, info: &TableInfo, class: Option<&str>) {
    let mut list: Vec<String> = strings_at(doc, "radiological.responses")
        .into_iter()
        .filter(|id| lung_class(id).is_none())
        .collect();
    if let Some(class) = class {
        if let Some(response) = info
            .responses
            .iter()
            .find(|r| lung_class(&r.id) == Some(class))
        {
            list.push(response.id.clone());
        }
    }
    set(doc, "radiological.responses", json!(list));
}

/// Pin a bundled table: `radiological.table.{path,sha256}` and a fresh response selection.
pub(super) fn select_bundled(doc: &mut Value, name: &str) {
    let sha256 = radiological::bundled_sha256(name).unwrap_or_default();
    set(
        doc,
        "radiological.table",
        json!({"path": format!("{}{name}", radiological::BUNDLED_PREFIX), "sha256": sha256}),
    );
    set(doc, "radiological.responses", json!([]));
}

/// Leave a bundled table for a file of the user's own.
pub(super) fn select_custom(doc: &mut Value) {
    if radiological::bundled_name(str_at(doc, "radiological.table.path")).is_some() {
        set(doc, "radiological.table", json!({"path": "", "sha256": ""}));
        set(doc, "radiological.responses", json!([]));
    }
}

pub(super) fn regulatory_needs(
    doc: &Value,
    info: Option<&TableInfo>,
    custom: bool,
) -> Option<String> {
    let path = str_at(doc, "radiological.table.path");
    if let Some(name) = radiological::bundled_name(path) {
        return match info {
            Some(info) if has_lung_classes(info) && chosen_lung(doc).is_none() => {
                Some("uranium lung class".into())
            }
            Some(_) => None,
            None => Some(format!("a known table, not '{name}'")),
        };
    }
    if path.is_empty() {
        return Some(if custom { "table file" } else { "a table" }.into());
    }
    if str_at(doc, "radiological.table.sha256").is_empty() {
        return Some("table hash".into());
    }
    None
}

pub(super) fn show_table_info(ui: &mut egui::Ui, info: &TableInfo) {
    ui.strong(&info.title);
    for (label, text) in &info.source {
        if matches!(*label, "Edition" | "Retrieved" | "Licence") {
            continue;
        }
        ui.label(format!("{label}: {text}"));
    }
    ui.collapsing("Edition, retrieval and licence", |ui| {
        for (label, text) in &info.source {
            if matches!(*label, "Edition" | "Retrieved" | "Licence") {
                ui.label(format!("{label}: {text}"));
            }
        }
    });
    if info
        .responses
        .iter()
        .any(|r| r.kind == "a2" || r.kind == "activity_limit")
    {
        ui.label("The limits are activities in Bq: the index is the number of limits per gram of material, so multiply by the mass in grams.");
    }
}

/// Response selection for a bundled table: the uranium lung class is an explicit choice without a
/// default; other responses are ticked when the table offers several.
pub(super) fn bundled_responses(ui: &mut egui::Ui, doc: &mut Value, info: &TableInfo) {
    let others: Vec<&ResponseInfo> = info
        .responses
        .iter()
        .filter(|r| lung_class(&r.id).is_none())
        .collect();
    if others.len() > 1 {
        ui.label("Responses (none ticked evaluates all):");
        let selected = strings_at(doc, "radiological.responses");
        let mut list = selected.clone();
        let mut changed = false;
        for response in &others {
            let mut ticked = selected.contains(&response.id);
            if ui
                .checkbox(&mut ticked, format!("{} ({})", response.id, response.kind))
                .changed()
            {
                changed = true;
                list.retain(|id| id != &response.id);
                if ticked {
                    list.push(response.id.clone());
                }
            }
        }
        if changed {
            set(doc, "radiological.responses", json!(list));
        }
    } else if let Some(response) = others.first() {
        ui.label(format!("Response: {} ({})", response.id, response.kind));
        ui.weak(&response.basis);
    }
    if has_lung_classes(info) {
        let chosen = chosen_lung(doc);
        ui.label("Uranium lung-absorption type. Choose one deliberately; there is no default.");
        let mut pick: Option<Option<&str>> = None;
        ui.horizontal(|ui| {
            for class in LUNG_CLASSES {
                if ui.selectable_label(chosen == Some(class), class).clicked() {
                    pick = Some(if chosen == Some(class) {
                        None
                    } else {
                        Some(class)
                    });
                }
            }
        });
        if let Some(class) = pick {
            choose_lung(doc, info, class);
        }
        if chosen.is_none() {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "No type chosen: with none selected the solver evaluates all three (fast, medium, slow).",
            );
        } else if let Some(response) = info.responses.iter().find(|r| lung_class(&r.id) == chosen) {
            ui.weak(&response.basis);
        }
    }
}

pub(super) fn regulatory_card(
    ui: &mut egui::Ui,
    doc: &mut Value,
    st: &mut OutputsState,
    picker: &mut dyn Picker,
    problem: &Option<String>,
) {
    let enabled = get(doc, "radiological").is_object();
    let mut on = enabled;
    let path = str_at(doc, "radiological.table.path").to_owned();
    let bundled = radiological::bundled_name(&path).map(str::to_owned);
    let info = bundled.as_deref().map(|name| st.table(name));
    let info_ref = info.as_deref().and_then(|result| result.as_ref().ok());
    let custom = bundled.is_none() && (!path.is_empty() || st.custom_table);
    let state = status(
        enabled,
        regulatory_needs(doc, info_ref, custom),
        mentions(problem, &["radiological"]),
    );
    let mut selection: Option<Option<String>> = None;
    card(ui, "Regulatory tables", &mut on, true, &state, |ui| {
        ui.label("Compare the inventory with a published table. ACTINV makes no jurisdiction, scenario or margin choice, and a bundled table is a faithful conversion, not an assessment that a regulation applies to your case.");
        if !enabled {
            return;
        }
        let shown = match (&bundled, custom) {
            (Some(name), _) => name.clone(),
            (None, true) => "Custom file\u{2026}".to_owned(),
            (None, false) => "Choose a table".to_owned(),
        };
        ui.horizontal(|ui| {
            ui.label("Table");
            egui::ComboBox::from_id_salt("regulatory-table")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for name in radiological::bundled_table_names() {
                        if ui
                            .selectable_label(bundled.as_deref() == Some(name), name)
                            .clicked()
                        {
                            selection = Some(Some(name.to_owned()));
                        }
                    }
                    if ui.selectable_label(custom, "Custom file\u{2026}").clicked() {
                        selection = Some(None);
                    }
                });
        });
        match (&bundled, info.as_deref()) {
            (Some(_), Some(Ok(table))) => {
                show_table_info(ui, table);
                bundled_responses(ui, doc, table);
            }
            (Some(name), Some(Err(error))) => {
                ui.colored_label(ui.visuals().error_fg_color, format!("{name}: {error}"));
            }
            _ => {
                if custom {
                    reference(
                        ui,
                        doc,
                        "radiological.table",
                        picker,
                        "Table file",
                        "Radiological response table",
                        &["json"],
                        false,
                    );
                    ui.label("Response IDs from your table, comma separated (empty = all):");
                    ids_editor(ui, doc, "radiological.responses", &mut st.table_ids);
                }
            }
        }
        check_field(
            ui,
            "Require complete coverage (stop if data are missing)",
            doc,
            "radiological.require_complete",
            false,
        );
    });
    match selection {
        Some(Some(name)) => {
            select_bundled(doc, &name);
            st.custom_table = false;
        }
        Some(None) => {
            select_custom(doc);
            st.custom_table = true;
        }
        None => {}
    }
    if on != enabled {
        set_regulatory(doc, on);
        st.custom_table = false;
    }
}
