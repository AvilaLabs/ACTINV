//! Cache locations, publication locking and the load-or-prepare entry points.

use super::*;
use crate::library;
use std::collections::BTreeSet;
#[cfg(unix)]
use std::fs::File;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The cache locations of one entry: its directory and the prepared and collapsed files.
#[derive(Clone, Debug)]
pub struct CacheArtifactPaths {
    pub directory: PathBuf,
    pub prepared: PathBuf,
    pub collapsed: PathBuf,
}

/// The cache root: `ACTINV_CACHE_DIR` if set, else the platform cache directory; errors when none can be
/// found as an absolute path.
pub fn default_cache_root() -> Result<PathBuf, String> {
    if let Some(explicit) = std::env::var_os("ACTINV_CACHE_DIR") {
        if explicit.is_empty() {
            return Err("ACTINV_CACHE_DIR is empty".into());
        }
        let path = PathBuf::from(explicit);
        if !path.is_absolute() {
            return Err("ACTINV_CACHE_DIR must be an absolute path".into());
        }
        return Ok(path);
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let path = PathBuf::from(local);
        if path.is_absolute() {
            return Ok(path.join("ACTINV"));
        }
    }
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME") {
        let path = PathBuf::from(xdg);
        if path.is_absolute() {
            return Ok(path.join("actinv"));
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let path = PathBuf::from(home);
        if path.is_absolute() {
            return Ok(path.join(".cache").join("actinv"));
        }
    }
    Err("cannot determine ACTINV cache directory; set ACTINV_CACHE_DIR to an absolute path".into())
}

/// The cache locations for a library and index SHA-256 pair and a spectrum `phi`, under `cache_root`.
pub fn cache_artifact_paths(
    cache_root: &Path,
    library_sha256: &str,
    index_sha256: &str,
    phi: &[f64],
) -> Result<CacheArtifactPaths, String> {
    let library = decode_sha256(library_sha256, "activation-library SHA-256")?;
    let index = decode_sha256(index_sha256, "activation-index SHA-256")?;
    if !cache_root.is_absolute() {
        return Err("ACTINV cache root must be an absolute path".into());
    }
    let directory = cache_root.join("prepared-v1").join(format!(
        "{}-{}",
        encode_sha256(&library),
        encode_sha256(&index)
    ));
    let flux = encode_sha256(&flux_sha256(phi));
    Ok(CacheArtifactPaths {
        prepared: directory.join("library.actp"),
        collapsed: directory.join(format!("spectrum-{flux}.actc")),
        directory,
    })
}

pub(super) struct ArtifactLock {
    pub(super) path: PathBuf,
}

impl Drop for ArtifactLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub(super) fn lock_path(final_path: &Path) -> Result<PathBuf, String> {
    let name = final_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("cache path {} has no UTF-8 filename", final_path.display()))?;
    Ok(final_path.with_file_name(format!(".{name}.lock")))
}

/// Whether a publication lock's writer is gone. The lock records `pid=`; with `/proc`
/// the process is checked directly, otherwise the lock's age decides. Removing a lock
/// that turns out to be live costs only duplicate work: publication is an atomic,
/// verified rename, never a torn artifact.
pub(super) fn lock_is_stale(lock_path: &Path) -> bool {
    let recorded = std::fs::read_to_string(lock_path).ok().and_then(|text| {
        text.split_whitespace()
            .find_map(|field| field.strip_prefix("pid="))
            .and_then(|pid| pid.parse::<u32>().ok())
    });
    if let Some(pid) = recorded {
        if pid == std::process::id() {
            return false;
        }
        if Path::new("/proc/self").exists() {
            return !Path::new(&format!("/proc/{pid}")).exists();
        }
    }
    std::fs::metadata(lock_path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .is_some_and(|age| age > STALE_LOCK_AGE)
}

pub(super) fn acquire_artifact_lock(final_path: &Path) -> Result<Option<ArtifactLock>, String> {
    let lock_path = lock_path(final_path)?;
    let started = std::time::Instant::now();
    loop {
        if final_path.try_exists().map_err(|error| {
            format!(
                "cannot inspect cache artifact {}: {error}",
                final_path.display()
            )
        })? {
            return Ok(None);
        }
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(mut lock) => {
                writeln!(lock, "pid={} schema={SCHEMA_VERSION}", std::process::id()).map_err(
                    |error| format!("cannot write cache lock {}: {error}", lock_path.display()),
                )?;
                lock.sync_all().map_err(|error| {
                    format!("cannot sync cache lock {}: {error}", lock_path.display())
                })?;
                return Ok(Some(ArtifactLock { path: lock_path }));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if let Ok(metadata) = std::fs::symlink_metadata(&lock_path) {
                    if metadata.file_type().is_symlink() || !metadata.is_file() {
                        return Err(format!(
                            "cache publication lock {} is not a regular file",
                            lock_path.display()
                        ));
                    }
                }
                // A writer killed before its lock guard dropped (OOM kill, SIGKILL) leaves the
                // lock behind; without this every later run would time out on this artifact.
                if lock_is_stale(&lock_path) && std::fs::remove_file(&lock_path).is_ok() {
                    continue;
                }
                if started.elapsed() >= LOCK_WAIT {
                    return Err(format!(
                        "timed out waiting for cache publication lock {}",
                        lock_path.display()
                    ));
                }
                std::thread::sleep(LOCK_POLL);
            }
            Err(error) => {
                return Err(format!(
                    "cannot create cache publication lock {}: {error}",
                    lock_path.display()
                ));
            }
        }
    }
}

#[cfg(unix)]
pub(super) fn sync_directory(path: &Path) -> Result<(), String> {
    File::open(path)
        .and_then(|directory| directory.sync_all())
        .map_err(|error| format!("cannot sync cache directory {}: {error}", path.display()))
}

#[cfg(not(unix))]
pub(super) fn sync_directory(_path: &Path) -> Result<(), String> {
    Ok(())
}

pub(super) fn ensure_artifact(
    final_path: &Path,
    validate: impl Fn(&Path) -> Result<(), String>,
    build: impl Fn(&Path) -> Result<(), String>,
) -> Result<(), String> {
    if final_path.try_exists().map_err(|error| {
        format!(
            "cannot inspect cache artifact {}: {error}",
            final_path.display()
        )
    })? {
        return validate(final_path);
    }
    let parent = final_path
        .parent()
        .ok_or_else(|| format!("cache artifact {} has no parent", final_path.display()))?;
    std::fs::create_dir_all(parent).map_err(|error| {
        format!(
            "cannot create cache directory {}: {error}",
            parent.display()
        )
    })?;
    let Some(lock) = acquire_artifact_lock(final_path)? else {
        return validate(final_path);
    };
    if final_path.try_exists().map_err(|error| {
        format!(
            "cannot inspect cache artifact {}: {error}",
            final_path.display()
        )
    })? {
        validate(final_path)?;
        drop(lock);
        return Ok(());
    }
    let temporary = library::temporary_sibling(final_path)?;
    let result = (|| {
        build(&temporary)?;
        if final_path.try_exists().map_err(|error| {
            format!(
                "cannot inspect cache artifact {}: {error}",
                final_path.display()
            )
        })? {
            return Err(format!(
                "cache artifact {} appeared while its publication lock was held",
                final_path.display()
            ));
        }
        std::fs::rename(&temporary, final_path).map_err(|error| {
            format!(
                "cannot publish cache artifact {} as {}: {error}",
                temporary.display(),
                final_path.display()
            )
        })?;
        sync_directory(parent)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    drop(lock);
    result
}

pub(super) fn ensure_prepared_path(
    source_npz: &str,
    final_path: &Path,
    library_sha256: [u8; 32],
    index_sha256: [u8; 32],
) -> Result<(), String> {
    ensure_artifact(
        final_path,
        |path| open_prepared_archive(path, &library_sha256, &index_sha256).map(|_| ()),
        |path| {
            let source = Path::new(source_npz);
            let before = source_stamp(source)?;
            build_prepared_artifact(source_npz, path, library_sha256, index_sha256)?;
            let after = source_stamp(source)?;
            if before != after {
                return Err(format!(
                    "activation library {} changed during prepared-cache creation",
                    source.display()
                ));
            }
            Ok(())
        },
    )
}

/// Ensure and load the compact groupwise cache using the platform/default cache root.
pub fn load_or_prepare_groupwise(
    source_npz: &str,
    library_sha256: &str,
    index_sha256: &str,
) -> Result<PreparedLibrary, String> {
    load_or_prepare_groupwise_in(
        &default_cache_root()?,
        source_npz,
        library_sha256,
        index_sha256,
    )
}

/// Loads the groupwise prepared library from `cache_root`, preparing it after checking the source `.npz`
/// against `library_sha256` when it is not cached.
pub fn load_or_prepare_groupwise_in(
    cache_root: &Path,
    source_npz: &str,
    library_sha256: &str,
    index_sha256: &str,
) -> Result<PreparedLibrary, String> {
    let library_digest = decode_sha256(library_sha256, "activation-library SHA-256")?;
    verify_source_identity(Path::new(source_npz), &library_digest)?;
    load_or_prepare_groupwise_verified_in(cache_root, source_npz, library_sha256, index_sha256)
}

/// Load groupwise prepared data immediately after the caller has verified the complete source
/// NPZ against `library_sha256`.
pub fn load_or_prepare_groupwise_after_sha256_verification(
    source_npz: &str,
    library_sha256: &str,
    index_sha256: &str,
) -> Result<PreparedLibrary, String> {
    load_or_prepare_groupwise_verified_in(
        &default_cache_root()?,
        source_npz,
        library_sha256,
        index_sha256,
    )
}

pub(super) fn load_or_prepare_groupwise_verified_in(
    cache_root: &Path,
    source_npz: &str,
    library_sha256: &str,
    index_sha256: &str,
) -> Result<PreparedLibrary, String> {
    let empty_flux = [];
    let paths = cache_artifact_paths(cache_root, library_sha256, index_sha256, &empty_flux)?;
    let library_sha256 = decode_sha256(library_sha256, "activation-library SHA-256")?;
    let index_sha256 = decode_sha256(index_sha256, "activation-index SHA-256")?;
    ensure_prepared_path(source_npz, &paths.prepared, library_sha256, index_sha256)?;
    let archive = open_prepared_archive(&paths.prepared, &library_sha256, &index_sha256)?;
    materialize_prepared(archive, None, &paths.prepared)
}

/// Load selected target indices from an existing prepared artifact without allocating unselected
/// cross-section values. The returned rows remain in original source order and expose their
/// original row numbers through [`PreparedSpan::source_row`].
pub fn read_prepared_targets(
    path: &Path,
    library_sha256: &str,
    index_sha256: &str,
    targets: &BTreeSet<usize>,
) -> Result<PreparedLibrary, String> {
    let library_sha256 = decode_sha256(library_sha256, "activation-library SHA-256")?;
    let index_sha256 = decode_sha256(index_sha256, "activation-index SHA-256")?;
    let archive = open_prepared_archive(path, &library_sha256, &index_sha256)?;
    materialize_prepared(archive, Some(targets), path)
}

/// Ensure and load the exact spectrum-collapsed cache using the platform/default cache root.
pub fn load_or_prepare_collapsed(
    source_npz: &str,
    library_sha256: &str,
    index_sha256: &str,
    phi: &[f64],
) -> Result<CollapsedLibrary, String> {
    load_or_prepare_collapsed_in(
        &default_cache_root()?,
        source_npz,
        library_sha256,
        index_sha256,
        phi,
    )
}

/// Loads the library collapsed to the spectrum `phi` from `cache_root`, preparing it after checking the
/// source `.npz` against `library_sha256` when it is not cached.
pub fn load_or_prepare_collapsed_in(
    cache_root: &Path,
    source_npz: &str,
    library_sha256: &str,
    index_sha256: &str,
    phi: &[f64],
) -> Result<CollapsedLibrary, String> {
    let library_digest = decode_sha256(library_sha256, "activation-library SHA-256")?;
    verify_source_identity(Path::new(source_npz), &library_digest)?;
    load_or_prepare_collapsed_verified_in(cache_root, source_npz, library_sha256, index_sha256, phi)
}

/// Load exact collapsed data immediately after the caller has verified the complete source NPZ
/// against `library_sha256`.
pub fn load_or_prepare_collapsed_after_sha256_verification(
    source_npz: &str,
    library_sha256: &str,
    index_sha256: &str,
    phi: &[f64],
) -> Result<CollapsedLibrary, String> {
    load_or_prepare_collapsed_verified_in(
        &default_cache_root()?,
        source_npz,
        library_sha256,
        index_sha256,
        phi,
    )
}

pub(super) fn load_or_prepare_collapsed_verified_in(
    cache_root: &Path,
    source_npz: &str,
    library_sha256: &str,
    index_sha256: &str,
    phi: &[f64],
) -> Result<CollapsedLibrary, String> {
    let paths = cache_artifact_paths(cache_root, library_sha256, index_sha256, phi)?;
    let library_sha256 = decode_sha256(library_sha256, "activation-library SHA-256")?;
    let index_sha256 = decode_sha256(index_sha256, "activation-index SHA-256")?;
    if paths.collapsed.try_exists().map_err(|error| {
        format!(
            "cannot inspect cache artifact {}: {error}",
            paths.collapsed.display()
        )
    })? {
        return read_collapsed_artifact(&paths.collapsed, &library_sha256, &index_sha256, phi);
    }
    ensure_prepared_path(source_npz, &paths.prepared, library_sha256, index_sha256)?;
    ensure_artifact(
        &paths.collapsed,
        |path| read_collapsed_artifact(path, &library_sha256, &index_sha256, phi).map(|_| ()),
        |path| build_collapsed_artifact(&paths.prepared, path, library_sha256, index_sha256, phi),
    )?;
    read_collapsed_artifact(&paths.collapsed, &library_sha256, &index_sha256, phi)
}
