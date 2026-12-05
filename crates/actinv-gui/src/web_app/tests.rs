//! Tests of the pin edits, the browser picker, the page list and pasted group values.

use super::*;

#[test]
fn a_pin_replaces_the_object_at_its_path_and_creates_the_parents() {
    let mut doc = json!({"photon": {"point_source": {"distance_m": 1.0}}});
    apply_pin(&mut doc, PinField::Set("photon.response"), "r.json", "ab");
    assert_eq!(
        doc["photon"]["response"],
        json!({"path": "r.json", "sha256": "ab"})
    );
    assert_eq!(doc["photon"]["point_source"]["distance_m"], 1.0);
    let mut empty = json!({});
    apply_pin(&mut empty, PinField::Set("kerma.table"), "k.json", "cd");
    assert_eq!(
        empty["kerma"]["table"],
        json!({"path": "k.json", "sha256": "cd"})
    );
}

#[test]
fn a_resonance_pin_is_appended() {
    let path = "self_shielding.geometry.resonance_files";
    let mut doc = json!({});
    apply_pin(&mut doc, PinField::Push(path), "a.endf", "01");
    apply_pin(&mut doc, PinField::Push(path), "b.endf", "02");
    let files = doc["self_shielding"]["geometry"]["resonance_files"]
        .as_array()
        .unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[1], json!({"path": "b.endf", "sha256": "02"}));
}

#[test]
fn every_picker_title_the_views_use_names_a_field() {
    for title in [
        "Kerma table",
        "Photon response data",
        "Radiological response table",
        "Covariance sidecar",
        "Resonance evaluation (ENDF-6)",
    ] {
        assert!(pin_field_for(title).is_some(), "{title}");
    }
    assert!(pin_field_for("Something else").is_none());
}

#[test]
fn the_browser_picker_records_the_request_and_answers_none() {
    let mut picker = BrowserPicker::default();
    assert!(picker.pick("Kerma table", &["json"]).is_none());
    let request = picker.request.take().unwrap();
    assert_eq!(request.title, "Kerma table");
    assert_eq!(request.extensions, ["json"]);
}

#[test]
fn the_browser_offers_the_desktop_pages_less_the_solver_ones() {
    let pages: Vec<_> = browser_pages().collect();
    assert_eq!(pages.len(), Page::ALL.len() - 2);
    assert!(!pages.contains(&Page::Sweep) && !pages.contains(&Page::Measurements));
    assert!(!pages.contains(&Page::Mesh));
    assert!(pages.contains(&Page::Advanced));
}

#[test]
fn pasted_group_values_follow_the_desktop_rules() {
    assert_eq!(
        crate::model::parse_group_values("flux\n1\n2\n3", 3).unwrap(),
        [1., 2., 3.]
    );
    assert!(crate::model::parse_group_values("1,2", 3).is_err());
    assert!(crate::model::parse_group_values("0,0", 2).is_err());
    assert!(crate::model::parse_group_values("1,x", 2).is_err());
    assert!(crate::model::parse_group_values("1,-1", 2).is_err());
}
