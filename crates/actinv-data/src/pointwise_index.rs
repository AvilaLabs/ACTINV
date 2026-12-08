//! The index of per-nuclide pointwise self-shielding tables a data bundle may carry. Pure parse and
//! validation (no file or network access): each entry names a table file, its size and SHA-256 and
//! where to download it, so a run fetches only the nuclides of its material.
use crate::catalog::{valid_sha256, validate_relative_path, MAX_ARTIFACT_BYTES};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const INDEX_FORMAT: &str = "actinv-pointwise-index-1";

/// One table of the index: its file name, size, SHA-256 and download URL.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PointwiseIndexEntry {
    /// Plain file name, installed beside the index.
    pub file: String,
    pub bytes: u64,
    pub sha256: String,
    pub url: String,
}

/// The `actinv-pointwise-index-1` document: the group structure and temperature the tables serve, the
/// activation library they were built on, and one entry per nuclide.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PointwiseIndex {
    pub format: String,
    pub groups: String,
    #[serde(rename = "temperature_K")]
    pub temperature_k: f64,
    /// SHA-256 of the activation library the tables were built on.
    pub library_sha256: String,
    /// Entries keyed by the nuclide name the table itself carries (`Fe56`, `Ta180m1`).
    pub tables: BTreeMap<String, PointwiseIndexEntry>,
}

impl PointwiseIndex {
    /// Parses index JSON and validates it.
    pub fn parse(json: &str) -> Result<Self, String> {
        let index: Self = serde_json::from_str(json)
            .map_err(|error| format!("invalid pointwise index: {error}"))?;
        index.validate()?;
        Ok(index)
    }

    fn validate(&self) -> Result<(), String> {
        if self.format != INDEX_FORMAT {
            return Err(format!(
                "unsupported pointwise index format '{}'",
                self.format
            ));
        }
        if self.groups.trim().is_empty() || self.groups.len() > 64 {
            return Err("pointwise index needs a bounded group-structure name".into());
        }
        if !self.temperature_k.is_finite() || self.temperature_k <= 0.0 {
            return Err("pointwise index temperature_K must be positive and finite".into());
        }
        if !valid_sha256(&self.library_sha256) {
            return Err(
                "pointwise index library_sha256 must be 64 lowercase hexadecimal digits".into(),
            );
        }
        if self.tables.is_empty() {
            return Err("pointwise index lists no tables".into());
        }
        let mut files = std::collections::BTreeSet::new();
        for (nuclide, entry) in &self.tables {
            if nuclide.is_empty()
                || nuclide.len() > 16
                || !nuclide.bytes().all(|byte| byte.is_ascii_alphanumeric())
            {
                return Err(format!("pointwise index nuclide '{nuclide}' is malformed"));
            }
            validate_relative_path(&entry.file, "pointwise table file")?;
            if entry.file.contains('/') {
                return Err(format!(
                    "pointwise table file '{}' must be a plain file name",
                    entry.file
                ));
            }
            if !files.insert(entry.file.as_str()) {
                return Err(format!(
                    "pointwise index names the file '{}' twice",
                    entry.file
                ));
            }
            if entry.bytes == 0 || entry.bytes > MAX_ARTIFACT_BYTES {
                return Err(format!(
                    "pointwise table {nuclide} byte count is outside 1..={MAX_ARTIFACT_BYTES}"
                ));
            }
            if !valid_sha256(&entry.sha256) {
                return Err(format!(
                    "pointwise table {nuclide} SHA-256 must be 64 lowercase hexadecimal digits"
                ));
            }
            if !entry.url.starts_with("https://")
                || entry.url.len() > 2048
                || entry.url.bytes().any(|byte| byte.is_ascii_whitespace())
            {
                return Err(format!(
                    "pointwise table {nuclide} URL must be a bounded HTTPS URL"
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha(digit: char) -> String {
        std::iter::repeat_n(digit, 64).collect()
    }

    fn document() -> serde_json::Value {
        serde_json::json!({
            "format": "actinv-pointwise-index-1",
            "groups": "fispact-709",
            "temperature_K": 293.6,
            "library_sha256": sha('a'),
            "tables": {
                "Fe56": {"file": "Fe56.npz", "bytes": 100, "sha256": sha('b'),
                         "url": "https://fixtures.invalid/Fe56.npz"},
                "Ta180m1": {"file": "Ta180m1.npz", "bytes": 50, "sha256": sha('c'),
                            "url": "https://fixtures.invalid/Ta180m1.npz"}
            }
        })
    }

    fn parse(value: &serde_json::Value) -> Result<PointwiseIndex, String> {
        PointwiseIndex::parse(&value.to_string())
    }

    #[test]
    fn a_valid_index_parses_with_isomer_names_as_written() {
        let index = parse(&document()).unwrap();
        assert_eq!(index.groups, "fispact-709");
        assert_eq!(
            index.tables.keys().map(String::as_str).collect::<Vec<_>>(),
            ["Fe56", "Ta180m1"]
        );
    }

    #[test]
    fn every_malformed_field_is_refused() {
        let cases: [(&str, serde_json::Value); 11] = [
            ("/format", "actinv-pointwise-index-2".into()),
            ("/temperature_K", 0.0.into()),
            ("/temperature_K", (-1.0).into()),
            ("/library_sha256", "ABC".into()),
            ("/tables/Fe56/sha256", sha('B').into()),
            ("/tables/Fe56/bytes", 0.into()),
            ("/tables/Fe56/file", "../Fe56.npz".into()),
            ("/tables/Fe56/file", "sub/Fe56.npz".into()),
            ("/tables/Fe56/file", "".into()),
            (
                "/tables/Fe56/url",
                "http://fixtures.invalid/Fe56.npz".into(),
            ),
            ("/tables/Fe56/file", "Ta180m1.npz".into()),
        ];
        for (pointer, replacement) in cases {
            let mut value = document();
            *value.pointer_mut(pointer).unwrap() = replacement;
            assert!(parse(&value).is_err(), "{pointer} should be refused");
        }
    }

    #[test]
    fn an_empty_table_set_and_unknown_fields_are_refused() {
        let mut value = document();
        value["tables"] = serde_json::json!({});
        assert!(parse(&value).is_err());
        let mut value = document();
        value["extra"] = 1.into();
        assert!(parse(&value).is_err());
        let mut value = document();
        value["tables"]["Fe56"]["extra"] = 1.into();
        assert!(parse(&value).is_err());
    }
}
