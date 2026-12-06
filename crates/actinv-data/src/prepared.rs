//! Deterministic prepared activation-library artifacts.
//!
//! The source NPZ remains the provenance input. These files are disposable, content-bound
//! performance caches: a compact groupwise representation for arbitrary spectra and an exact
//! spectrum-collapsed representation for ordinary single-spectrum runs.

mod build;
mod cache;
mod header;
mod integrity;
mod libraries;
#[cfg(test)]
mod tests;

pub use self::build::*;
pub use self::cache::*;
use self::header::*;
use self::integrity::*;
pub use self::libraries::*;

const PREPARED_MAGIC: &[u8; 8] = b"ACTPLB01";
const COLLAPSED_MAGIC: &[u8; 8] = b"ACTCOL01";
const SCHEMA_VERSION: u32 = 1;
const PREPARED_HEADER_BYTES: usize = 224;
const COLLAPSED_HEADER_BYTES: usize = 288;
const PREPARED_ROW_BYTES: usize = 40;
const COLLAPSED_ROW_BYTES: usize = 24;
const TRAILER_BYTES: usize = 32;
const PREPARED_ALGORITHM: &str =
    "actinv-prepared-library-1\nnpz-f64-spans-v1\nsource-row-order-v1\n";
const COLLAPSED_ALGORITHM: &str =
    "actinv-collapsed-spectrum-1\nopening-collapse-order-v1\nfission-spectrum-average-v1\n";
const LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(30);
const LOCK_POLL: std::time::Duration = std::time::Duration::from_millis(25);
/// Where the lock owner cannot be checked (no `/proc`), an older lock is treated as abandoned.
const STALE_LOCK_AGE: std::time::Duration = std::time::Duration::from_secs(60 * 60);
