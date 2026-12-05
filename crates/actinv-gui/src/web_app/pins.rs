//! Pinning a chosen file into the spec: the picker the shared views call, the field each title writes, and the edit.

use super::*;

/// The spec field a chosen file is pinned into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum PinField {
    /// `{path, sha256}` replaces the object at this dotted path.
    Set(&'static str),
    /// `{path, sha256}` is appended to the array at this dotted path.
    Push(&'static str),
}

/// A file choice a shared view asked for while it was drawn.
pub(super) struct PinRequest {
    pub(super) title: String,
    pub(super) extensions: Vec<String>,
}

/// The browser's `Picker`. The views call it synchronously, but a browser file dialog answers
/// later, so it only records the request and answers `None`; the workbench then opens the
/// asynchronous dialog and writes the result into the field the request names.
#[derive(Default)]
pub(super) struct BrowserPicker {
    pub(super) request: Option<PinRequest>,
}

impl Picker for BrowserPicker {
    fn pick(&mut self, title: &str, extensions: &[&str]) -> Option<Pinned> {
        self.request = Some(PinRequest {
            title: title.to_owned(),
            extensions: extensions.iter().map(|e| (*e).to_owned()).collect(),
        });
        None
    }
}

/// The field each picker title writes. The shared views name the dialog, not the field, so this
/// list follows the `picker.pick(...)` calls in `views/outputs.rs` and `views/steps.rs`.
pub(super) fn pin_field_for(title: &str) -> Option<PinField> {
    Some(match title {
        "Kerma table" => PinField::Set("kerma.table"),
        "Photon response data" => PinField::Set("photon.response"),
        "Radiological response table" => PinField::Set("radiological.table"),
        "Covariance sidecar" => PinField::Set("uncertainty.covariance"),
        "Resonance evaluation (ENDF-6)" => {
            PinField::Push("self_shielding.geometry.resonance_files")
        }
        _ => return None,
    })
}

/// Write `value` at a dotted path, creating the objects on the way.
fn set_dotted(doc: &mut Value, path: &str, value: Value) {
    let mut node = doc;
    for key in path.split('.') {
        if !node.is_object() {
            *node = json!({});
        }
        node = node
            .as_object_mut()
            .expect("made an object above")
            .entry(key.to_owned())
            .or_insert(Value::Null);
    }
    *node = value;
}

/// Record a chosen file in the document: its name (the browser has no folder) and SHA-256.
pub(super) fn apply_pin(doc: &mut Value, field: PinField, name: &str, sha256: &str) {
    let pinned = json!({"path": name, "sha256": sha256});
    match field {
        PinField::Set(path) => set_dotted(doc, path, pinned),
        PinField::Push(path) => {
            let pointer = format!("/{}", path.replace('.', "/"));
            let mut list = doc
                .pointer(&pointer)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            list.push(pinned);
            set_dotted(doc, path, Value::Array(list));
        }
    }
}
