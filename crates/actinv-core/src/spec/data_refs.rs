//! Hash-pinned references to the files a spec reads: the activation library and the decay data.
use super::*;

/// The activation library a spec reads: its path and an optional SHA-256 to check it against.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibraryRef {
    pub path: String,
    #[serde(default)]
    pub sha256: Option<String>,
}

/// A file a spec reads, with the SHA-256 it must match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HashedFileRef {
    pub path: String,
    pub sha256: String,
}

/// The decay data a spec reads: the primary library, an optional fallback, and optional overrides.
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
