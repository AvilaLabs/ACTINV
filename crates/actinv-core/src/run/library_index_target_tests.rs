//! Unit tests for library index target parsing.
use super::{library_index_target_key, library_index_target_keys};
use serde_json::json;

#[test]
fn valid_targets_parse_in_order() {
    let index = json!({"targets": [{"za": 260560, "liso": 0}, {"za": 270580, "liso": 1}]});
    assert_eq!(
        library_index_target_keys(&index, "lib_index.json").unwrap(),
        vec![(260560, 0), (270580, 1)]
    );
}

#[test]
fn missing_renamed_or_string_fields_name_file_and_entry() {
    for bad in [
        json!({"Z": 260560, "liso": 0}),
        json!({"za": "260560", "liso": 0}),
        json!({"za": 260560}),
    ] {
        let err = library_index_target_key(&bad, "lib_index.json", 3).unwrap_err();
        assert!(
            err.contains("lib_index.json") && err.contains("targets[3]"),
            "{err}"
        );
    }
}

#[test]
fn out_of_range_integer_is_refused() {
    let bad = json!({"za": 5_000_000_000i64, "liso": 0});
    let err = library_index_target_key(&bad, "lib_index.json", 0).unwrap_err();
    assert!(err.contains("out of range"), "{err}");
}

#[test]
fn missing_targets_array_is_refused() {
    assert!(library_index_target_keys(&json!({}), "x").is_err());
}
