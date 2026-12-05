//! Small egui widgets shared by the cards: numeric and choice fields, pinned file references, name lists and boundary editors.
use super::*;

// ---- small widgets ------------------------------------------------------------------------------

pub(super) fn float_field(
    ui: &mut egui::Ui,
    label: &str,
    doc: &mut Value,
    path: &str,
    default: f64,
    range: RangeInclusive<f64>,
    speed: f64,
) {
    let mut value = f64_at(doc, path, default);
    ui.label(label);
    if ui
        .add(
            egui::DragValue::new(&mut value)
                .custom_parser(crate::model::parse_finite)
                .range(range)
                .max_decimals(10)
                .speed(speed),
        )
        .changed()
    {
        set(doc, path, json!(value));
    }
}

pub(super) fn int_field(
    ui: &mut egui::Ui,
    label: &str,
    doc: &mut Value,
    path: &str,
    default: u64,
    range: RangeInclusive<u64>,
) {
    let mut value = get(doc, path).as_u64().unwrap_or(default);
    ui.label(label);
    if ui
        .add(
            egui::DragValue::new(&mut value)
                .custom_parser(crate::model::parse_finite)
                .range(range)
                .speed(1.),
        )
        .changed()
    {
        set(doc, path, json!(value));
    }
}

pub(super) fn check_field(
    ui: &mut egui::Ui,
    label: &str,
    doc: &mut Value,
    path: &str,
    default: bool,
) {
    let mut value = bool_at(doc, path, default);
    if ui.checkbox(&mut value, label).changed() {
        set(doc, path, json!(value));
    }
}

pub(super) fn choice_field(
    ui: &mut egui::Ui,
    label: &str,
    id: &str,
    doc: &mut Value,
    path: &str,
    default: &str,
    options: &[&str],
) {
    let current = match str_at(doc, path) {
        "" => default.to_owned(),
        text => text.to_owned(),
    };
    let mut chosen = None;
    ui.label(label);
    egui::ComboBox::from_id_salt(id)
        .selected_text(&current)
        .show_ui(ui, |ui| {
            for option in options {
                if ui.selectable_label(current == *option, *option).clicked() {
                    chosen = Some(*option);
                }
            }
        });
    if let Some(option) = chosen {
        if option != current {
            set(doc, path, json!(option));
        }
    }
}

/// A hash-pinned file reference: path, hash and a picker button. Nothing is written until the user
/// edits; a missing reference reads as empty.
#[allow(clippy::too_many_arguments)]
pub(super) fn reference(
    ui: &mut egui::Ui,
    doc: &mut Value,
    path: &str,
    picker: &mut dyn Picker,
    label: &str,
    title: &str,
    extensions: &[&str],
    clearable: bool,
) {
    let file_path = format!("{path}.path");
    let hash_path = format!("{path}.sha256");
    let mut file = str_at(doc, &file_path).to_owned();
    let mut hash = str_at(doc, &hash_path).to_owned();
    let (old_file, old_hash) = (file.clone(), hash.clone());
    let mut pinned = None;
    let mut clear = false;
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(
            egui::TextEdit::singleline(&mut file)
                .desired_width((ui.available_width() - 260.).max(150.)),
        );
        if ui.button("Choose and pin").clicked() {
            pinned = picker.pick(title, extensions);
        }
        if clearable && !old_file.is_empty() && ui.small_button("Clear").clicked() {
            clear = true;
        }
    });
    ui.horizontal(|ui| {
        ui.label("SHA-256");
        ui.add(egui::TextEdit::singleline(&mut hash).desired_width(ui.available_width().min(560.)));
    });
    if let Some(pinned) = pinned {
        apply_pin(doc, path, &pinned);
    } else if clear {
        set(doc, path, Value::Null);
    } else if file != old_file || hash != old_hash {
        if !get(doc, path).is_object() {
            set(doc, path, json!({"path": "", "sha256": ""}));
        }
        if file != old_file {
            set(doc, &file_path, json!(file));
        }
        if hash != old_hash {
            set(doc, &hash_path, json!(hash));
        }
    }
}

/// An explicit nuclide name the way the solver wants it (`Cl36`): not an element, already canonical.
pub(super) fn canonical_nuclide(raw: &str) -> Result<String, String> {
    match composition::material_key(raw) {
        Ok(MaterialKey::Nuclide { canonical, .. }) if canonical == raw => Ok(canonical),
        Ok(MaterialKey::Nuclide { canonical, .. }) => {
            Err(format!("'{raw}' is not canonical; use '{canonical}'"))
        }
        Ok(MaterialKey::Element(_)) => Err(format!("'{raw}' is an element, not a nuclide")),
        Err(error) => Err(error),
    }
}

/// A list of names as removable chips with an add box. `validate` can refuse an entry or rewrite it;
/// Checks one list entry and returns its canonical form.
pub(super) type Validator = fn(&str) -> Result<String, String>;

/// `empty_removes` drops the key instead of writing `[]` when the last entry goes.
pub(super) fn string_list(
    ui: &mut egui::Ui,
    doc: &mut Value,
    path: &str,
    draft: &mut ListDraft,
    validate: Option<Validator>,
    hint: &str,
    empty_removes: bool,
) {
    let items = strings_at(doc, path);
    let mut remove_at = None;
    if !items.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for (index, item) in items.iter().enumerate() {
                if ui.small_button(format!("{item} \u{d7}")).clicked() {
                    remove_at = Some(index);
                }
            }
        });
    }
    let mut add = false;
    ui.horizontal(|ui| {
        let response = ui.add(
            egui::TextEdit::singleline(&mut draft.text)
                .desired_width(140.)
                .hint_text(hint),
        );
        if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            add = true;
        }
        if ui.button("Add").clicked() {
            add = true;
        }
    });
    if let Some(index) = remove_at {
        let mut list = items.clone();
        list.remove(index);
        if list.is_empty() && empty_removes {
            remove(doc, path);
        } else {
            set(doc, path, json!(list));
        }
        draft.note = None;
    } else if add {
        let raw = draft.text.trim().to_owned();
        if !raw.is_empty() {
            let checked = match validate {
                Some(validate) => validate(&raw),
                None => Ok(raw),
            };
            match checked {
                Ok(name) if items.contains(&name) => {
                    draft.note = Some(format!("{name} is already listed"));
                }
                Ok(name) => {
                    let mut list = items.clone();
                    list.push(name);
                    set(doc, path, json!(list));
                    draft.text.clear();
                    draft.note = None;
                }
                Err(error) => draft.note = Some(error),
            }
        }
    }
    if let Some(note) = &draft.note {
        ui.colored_label(ui.visuals().error_fg_color, note);
    }
}

/// Comma-separated response IDs with an explicit Apply, as before: nothing changes while typing.
pub(super) fn ids_editor(ui: &mut egui::Ui, doc: &mut Value, path: &str, draft: &mut IdsDraft) {
    let current = get(doc, path).clone();
    let source = current.to_string();
    if draft.source != source {
        draft.text = current
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        draft.source = source;
    }
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut draft.text).desired_width(320.));
        if ui.button("Apply response IDs").clicked() {
            let ids: Vec<&str> = draft
                .text
                .split(',')
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .collect();
            set(doc, path, json!(ids));
        }
    });
}

/// Editor for ascending boundaries in eV. Returns the new array when the user applies a valid one.
pub fn boundaries_edit(ui: &mut egui::Ui, current: &Value, id: &str) -> Option<Value> {
    ui.label("Ascending boundaries in eV, comma or whitespace separated. Apply explicitly; invalid input keeps the existing boundaries.");
    let key = egui::Id::new((id, current.to_string()));
    let mut text = ui
        .ctx()
        .data_mut(|d| d.get_temp::<String>(key))
        .unwrap_or_else(|| {
            current
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(Value::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default()
        });
    ui.add(egui::TextEdit::multiline(&mut text).desired_rows(3));
    let mut applied = None;
    if ui.button("Apply boundaries").clicked() {
        let parsed: Result<Vec<f64>, _> = text
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .map(str::parse)
            .collect();
        match parsed {
            Ok(v)
                if v.len() > 1
                    && v.iter().all(|v| v.is_finite() && *v >= 0.)
                    && v.windows(2).all(|w| w[0] < w[1]) =>
            {
                applied = Some(json!(v));
            }
            _ => {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    "Use at least two finite, nonnegative, strictly increasing boundaries.",
                );
            }
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(key, text));
    applied
}
