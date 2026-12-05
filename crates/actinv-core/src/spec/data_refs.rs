//! Hash-pinned references to the files a spec reads: the activation library and the decay data.
use super::*;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibraryRef {
    pub path: String,
    #[serde(default)]
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HashedFileRef {
    pub path: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecayRef {
    pub primary: String,
    #[serde(default)]
    pub fallback: Option<String>,
    /// Path to an `actinv-decay-overrides-1` document: curated,
    /// source-attributed per-nuclide corrections applied after the
    /// primary+fallback merge, recorded in the ledger.
    #[serde(default)]
    pub overrides: Option<String>,
}
