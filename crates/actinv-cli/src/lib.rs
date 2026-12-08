//! Command-line support that does not belong to the scientific solver.
#![forbid(unsafe_code)]
// Lints this library passes beyond the workspace set (docs/maintainers/CODE_STYLE.md, "Lint ratchet").
// They are set here rather than in Cargo.toml so they do not reach the protocol probes under src/bin,
// whose sources are sealed by hash. The data crate's set, less single_match_else and
// match_wildcard_for_single_variants: here they flag commented match arms and guarded fallthroughs
// that read better as written. unused_qualifications and redundant_closure_for_method_calls wait
// on a clippy fix that rewrites paths into private modules.
#![warn(
    clippy::cast_lossless,
    clippy::derive_partial_eq_without_eq,
    clippy::elidable_lifetime_names,
    clippy::explicit_iter_loop,
    clippy::if_not_else,
    clippy::iter_on_single_items,
    clippy::manual_let_else,
    clippy::redundant_clone,
    clippy::semicolon_if_nothing_returned,
    clippy::stable_sort_primitive,
    clippy::str_to_string,
    clippy::uninlined_format_args,
    clippy::use_self
)]

pub mod assimilate;
pub mod budget;
pub mod command;
pub mod decide;
pub mod evalspread;
pub mod fispact_import;
mod flags;
pub mod help;
pub mod impurities;
pub mod inspect;
pub mod maintenance;
pub mod optimize;
pub mod output_guard;
mod pointwise;
pub mod report;
pub mod surrogate;
pub mod twin;
pub mod twin_waste;
pub mod waste;
pub mod waste_bounds;
pub mod waste_budget;
pub mod waste_budget_uncertainty;
pub mod waste_composition;
pub mod waste_composition_solve;
pub mod waste_composition_verify;
pub mod waste_intrusion;
pub mod waste_package;
pub mod waste_uncertainty;
pub mod worker;
pub mod workflow;

use actinv_data::catalog::validate_relative_path;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const COPY_BUFFER_BYTES: usize = 64 * 1024;
const PROGRESS_INTERVAL_BYTES: u64 = 16 * 1024 * 1024;
static TEMPORARY_NONCE: AtomicU64 = AtomicU64::new(0);
/// Byte-identical copies of catalog sources whose own site refuses automated downloads (the IAEA
/// decay archives answer with a browser check, HTTP 403), keyed by the source SHA-256. A source is
/// fetched from its catalog URL first and from here only if that fails; the copy is held to the
/// same bytes and SHA-256, so it installs exactly what the catalog names.
const SOURCE_MIRRORS: &[(&str, &str)] = &[
    (
        "9f0254ea1314a233d957e507779eb53e6c7fafd17100fd5da23ce80ee80dd8ae",
        "https://github.com/AvilaLabs/ACTINV/releases/download/decay-sources-v1/endf-b-viii-0_decay.sublib.zip",
    ),
    (
        "73d52f142a284e2f463a8afcac5a9422c00de7bbbdee7e33196d825bea5edd6d",
        "https://github.com/AvilaLabs/ACTINV/releases/download/decay-sources-v1/jeff-3-3_decay.sublib.zip",
    ),
];

pub use actinv_data::catalog::{
    embedded_catalog, embedded_catalog_json, ArtifactRole, DataArtifact, DataBundle, DataCatalog,
    DownloadSource,
};

/// Installed-data root for symbolic references: `$ACTINV_DATA_DIR`, else the
/// `actinv-data` directory under the current working directory.
pub fn data_root() -> Result<std::path::PathBuf, String> {
    let root = match std::env::var_os("ACTINV_DATA_DIR") {
        Some(value) if !value.is_empty() => std::path::PathBuf::from(value),
        _ => std::path::PathBuf::from("actinv-data"),
    };
    if root.is_absolute() {
        Ok(root)
    } else {
        std::env::current_dir()
            .map_err(|error| format!("cannot resolve data root: {error}"))
            .map(|cwd| cwd.join(root))
    }
}

/// Rewrite `"path": "catalog:<artifact-id>"` references inside a problem JSON
/// document into absolute paths under the installed data root. A missing
/// `sha256` is filled from the embedded catalog; a conflicting one is an
/// error. Every other value passes through unchanged. Returns the rewritten
/// JSON text so downstream parsers keep their existing strictness.
pub fn resolve_catalog_json(text: &str) -> Result<String, String> {
    let catalog = embedded_catalog()?;
    let mut value: serde_json::Value =
        serde_json::from_str(text).map_err(|error| format!("invalid problem JSON: {error}"))?;
    let root = data_root()?.join(format!("v{}", catalog.catalog_version));
    pointwise::expand_pointwise_references(&mut value, &catalog, &root)?;
    let mut resolved = 0usize;
    resolve_catalog_value(&mut value, &catalog, &root, &mut resolved)?;
    serde_json::to_string(&value).map_err(|error| format!("cannot re-encode problem JSON: {error}"))
}

fn resolve_catalog_value(
    value: &mut serde_json::Value,
    catalog: &DataCatalog,
    root: &std::path::Path,
    resolved: &mut usize,
) -> Result<(), String> {
    match value {
        serde_json::Value::Object(map) => {
            if let Some(serde_json::Value::String(path)) = map.get("path") {
                if let Some(id) = path.strip_prefix("catalog:") {
                    let artifact = catalog.artifact(id)?;
                    let target = root.join(&artifact.path);
                    if !target.is_file() {
                        return Err(format!(
                            "catalog artifact '{id}' is not installed at {} — run `actinv data fetch` or set ACTINV_DATA_DIR",
                            target.display()
                        ));
                    }
                    match map.get("sha256") {
                        Some(serde_json::Value::String(declared))
                            if *declared != artifact.sha256 =>
                        {
                            return Err(format!(
                                "catalog:{id} declared sha256 conflicts with the embedded catalog"
                            ));
                        }
                        None | Some(serde_json::Value::Null) => {
                            map.insert(
                                "sha256".into(),
                                serde_json::Value::String(artifact.sha256.clone()),
                            );
                        }
                        _ => {}
                    }
                    map.insert(
                        "path".into(),
                        serde_json::Value::String(target.display().to_string()),
                    );
                    *resolved += 1;
                }
            }
            // `bundled:NAME` radiological tables ship inside the binary: the path stays, and a
            // missing sha256 is filled from the table's bytes; a conflicting one is an error.
            if let Some(serde_json::Value::String(path)) = map.get("path") {
                if let Some(name) = actinv_core::radiological::bundled_name(path) {
                    let sha256 = actinv_core::radiological::bundled_sha256(name)?;
                    match map.get("sha256") {
                        Some(serde_json::Value::String(declared))
                            if !declared.eq_ignore_ascii_case(&sha256) =>
                        {
                            return Err(format!(
                                "{} declared sha256 conflicts with the bundled table",
                                map["path"].as_str().unwrap_or_default()
                            ));
                        }
                        None | Some(serde_json::Value::Null) => {
                            map.insert("sha256".into(), serde_json::Value::String(sha256));
                        }
                        _ => {}
                    }
                    *resolved += 1;
                }
            }
            // decay.primary / decay.fallback are bare path strings, not {path} objects
            for key in ["primary", "fallback"] {
                if let Some(serde_json::Value::String(text)) = map.get(key) {
                    if let Some(id) = text.strip_prefix("catalog:") {
                        let artifact = catalog.artifact(id)?;
                        let target = root.join(&artifact.path);
                        if !target.is_file() {
                            return Err(format!(
                                "catalog artifact '{id}' is not installed at {} — run `actinv data fetch` or set ACTINV_DATA_DIR",
                                target.display()
                            ));
                        }
                        map.insert(
                            key.into(),
                            serde_json::Value::String(target.display().to_string()),
                        );
                        *resolved += 1;
                    }
                }
            }
            for child in map.values_mut() {
                resolve_catalog_value(child, catalog, root, resolved)?;
            }
            Ok(())
        }
        serde_json::Value::Array(items) => {
            for item in items {
                resolve_catalog_value(item, catalog, root, resolved)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

struct Download {
    reader: Box<dyn Read>,
    content_length: Option<u64>,
}

trait Downloader {
    fn open(&self, source: &DownloadSource) -> Result<Download, String>;
}

struct NetworkDownloader {
    agent: ureq::Agent,
}

impl NetworkDownloader {
    fn new() -> Self {
        // ureq bounds nothing by default: a stalled mirror would hang `data fetch` forever.
        // Every phase is bounded; the body limit is generous because bundles are tens of
        // MB and may cross slow links (a timed-out download is discarded, never installed).
        let config = ureq::Agent::config_builder()
            .timeout_resolve(Some(std::time::Duration::from_secs(30)))
            .timeout_connect(Some(std::time::Duration::from_secs(30)))
            .timeout_send_request(Some(std::time::Duration::from_secs(60)))
            .timeout_recv_response(Some(std::time::Duration::from_secs(120)))
            .timeout_recv_body(Some(std::time::Duration::from_secs(2 * 60 * 60)))
            .build();
        Self {
            agent: ureq::Agent::new_with_config(config),
        }
    }
}

impl Downloader for NetworkDownloader {
    fn open(&self, source: &DownloadSource) -> Result<Download, String> {
        let response = self
            .agent
            .get(&source.url)
            .header(
                "User-Agent",
                concat!("actinv/", env!("CARGO_PKG_VERSION"), " data-fetch"),
            )
            .header("Accept-Encoding", "identity")
            .call()
            .map_err(|error| format!("download request failed: {error}"))?;
        let content_length = response.body().content_length();
        let (_, body) = response.into_parts();
        Ok(Download {
            reader: Box::new(body.into_reader()),
            content_length,
        })
    }
}

struct TemporaryFile {
    path: PathBuf,
}

impl TemporaryFile {
    fn create(parent: &Path, hint: &str) -> Result<(Self, File), String> {
        for _ in 0..100 {
            let nonce = TEMPORARY_NONCE.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(
                ".actinv-{hint}-{}-{nonce}.part",
                std::process::id()
            ));
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => return Ok((Self { path }, file)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(format!(
                        "cannot create temporary file in {}: {error}",
                        parent.display()
                    ))
                }
            }
        }
        Err(format!(
            "cannot allocate a unique temporary file in {}",
            parent.display()
        ))
    }
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn real_directory(path: &Path, create: bool) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => Err(format!(
            "data destination component {} is not a real directory",
            path.display()
        )),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && create => {
            std::fs::create_dir(path).map_err(|error| {
                format!("cannot create data directory {}: {error}", path.display())
            })?;
            Ok(())
        }
        Err(error) => Err(format!(
            "cannot inspect data directory {}: {error}",
            path.display()
        )),
    }
}

fn real_directory_path(path: &Path, create: bool) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err("data output directory must not be empty".into());
    }
    let mut current = PathBuf::new();
    let mut inspected = false;
    for component in path.components() {
        match component {
            std::path::Component::Prefix(prefix) => current.push(prefix.as_os_str()),
            std::path::Component::RootDir => current.push(component.as_os_str()),
            std::path::Component::CurDir => {
                if current.as_os_str().is_empty() {
                    current.push(".");
                }
            }
            std::path::Component::ParentDir => {
                return Err(format!(
                    "data output directory {} must not contain parent traversal",
                    path.display()
                ))
            }
            std::path::Component::Normal(value) => current.push(value),
        }
        if matches!(
            component,
            std::path::Component::CurDir | std::path::Component::Normal(_)
        ) {
            real_directory(&current, create)?;
            inspected = true;
        }
    }
    if !inspected {
        real_directory(&current, create)?;
    }
    Ok(())
}

fn prepare_root(output: &Path, version: &str) -> Result<PathBuf, String> {
    real_directory_path(output, true)?;
    let root = output.join(format!("v{version}"));
    real_directory(&root, true)?;
    Ok(root)
}

fn destination_for(
    root: &Path,
    artifact: &DataArtifact,
    create_directories: bool,
) -> Result<PathBuf, String> {
    validate_relative_path(&artifact.path, "artifact path")?;
    let mut directory = root.to_path_buf();
    let relative = Path::new(&artifact.path);
    if let Some(parent) = relative.parent() {
        for component in parent.components() {
            directory.push(component.as_os_str());
            real_directory(&directory, create_directories)?;
        }
    }
    Ok(root.join(relative))
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let file = File::open(path)
        .map_err(|error| format!("cannot open {} for hashing: {error}", path.display()))?;
    let mut reader = BufReader::new(file);
    let mut hash = Sha256::new();
    let mut buffer = [0_u8; COPY_BUFFER_BYTES];
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| format!("cannot hash {}: {error}", path.display()))?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

enum ExistingFile {
    Missing,
    Valid,
    Invalid(String),
}

fn existing_file(path: &Path, artifact: &DataArtifact) -> Result<ExistingFile, String> {
    existing_identity(path, artifact.bytes, &artifact.sha256)
}

/// Whether the file at `path` is the file of the given size and SHA-256.
fn existing_identity(path: &Path, bytes: u64, sha256: &str) -> Result<ExistingFile, String> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ExistingFile::Missing)
        }
        Err(error) => return Err(format!("cannot inspect {}: {error}", path.display())),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!(
            "data destination {} is not a real regular file",
            path.display()
        ));
    }
    if metadata.len() != bytes {
        return Ok(ExistingFile::Invalid(format!(
            "has {} bytes, expected {bytes}",
            metadata.len()
        )));
    }
    let hash = sha256_file(path)?;
    if hash != sha256 {
        return Ok(ExistingFile::Invalid(format!(
            "has SHA-256 {hash}, expected {sha256}"
        )));
    }
    Ok(ExistingFile::Valid)
}

fn copy_verified<R: Read>(
    mut reader: R,
    mut output: File,
    expected_bytes: u64,
    expected_sha256: &str,
    label: &str,
    show_progress: bool,
) -> Result<(), String> {
    let mut hash = Sha256::new();
    let mut total = 0_u64;
    let mut next_progress = PROGRESS_INTERVAL_BYTES;
    let mut buffer = [0_u8; COPY_BUFFER_BYTES];
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| format!("cannot read {label}: {error}"))?;
        if count == 0 {
            break;
        }
        total = total
            .checked_add(count as u64)
            .ok_or_else(|| format!("{label} byte count overflows"))?;
        if total > expected_bytes {
            return Err(format!(
                "{label} exceeds its declared {expected_bytes}-byte size"
            ));
        }
        output
            .write_all(&buffer[..count])
            .map_err(|error| format!("cannot write {label}: {error}"))?;
        hash.update(&buffer[..count]);
        if show_progress && total >= next_progress {
            eprintln!(
                "  {label}: {:.1}% ({total}/{expected_bytes} bytes)",
                total as f64 * 100.0 / expected_bytes as f64
            );
            next_progress = next_progress.saturating_add(PROGRESS_INTERVAL_BYTES);
        }
    }
    if total != expected_bytes {
        return Err(format!(
            "{label} ended at {total} bytes, expected {expected_bytes}"
        ));
    }
    let actual_sha256 = format!("{:x}", hash.finalize());
    if actual_sha256 != expected_sha256 {
        return Err(format!(
            "{label} has SHA-256 {actual_sha256}, expected {expected_sha256}"
        ));
    }
    output
        .flush()
        .map_err(|error| format!("cannot flush {label}: {error}"))?;
    output
        .sync_all()
        .map_err(|error| format!("cannot sync {label}: {error}"))?;
    if show_progress {
        eprintln!("  {label}: verified {expected_sha256}");
    }
    Ok(())
}

fn download_source(
    downloader: &dyn Downloader,
    source: &DownloadSource,
    parent: &Path,
    hint: &str,
    show_progress: bool,
) -> Result<TemporaryFile, String> {
    download_source_mirrored(
        downloader,
        source,
        SOURCE_MIRRORS,
        parent,
        hint,
        show_progress,
    )
}

/// `download_one` from the source URL, then, if that fails and `mirrors` holds a copy of the
/// source, from the copy.
fn download_source_mirrored(
    downloader: &dyn Downloader,
    source: &DownloadSource,
    mirrors: &[(&str, &str)],
    parent: &Path,
    hint: &str,
    show_progress: bool,
) -> Result<TemporaryFile, String> {
    let error = match download_one(downloader, source, parent, hint, show_progress) {
        Ok(file) => return Ok(file),
        Err(error) => error,
    };
    let Some((_, url)) = mirrors.iter().find(|(sha256, _)| *sha256 == source.sha256) else {
        return Err(error);
    };
    if show_progress {
        eprintln!("  {hint}: {error}; trying ACTINV's copy {url}");
    }
    let copy = DownloadSource {
        url: (*url).to_owned(),
        ..source.clone()
    };
    download_one(downloader, &copy, parent, hint, show_progress)
        .map_err(|second| format!("{error}; ACTINV's copy {url}: {second}"))
}

fn download_one(
    downloader: &dyn Downloader,
    source: &DownloadSource,
    parent: &Path,
    hint: &str,
    show_progress: bool,
) -> Result<TemporaryFile, String> {
    let download = downloader.open(source)?;
    if let Some(length) = download.content_length {
        if length != source.bytes {
            return Err(format!(
                "{hint} HTTP length is {length} bytes, expected {}",
                source.bytes
            ));
        }
    }
    let (temporary, file) = TemporaryFile::create(parent, hint)?;
    copy_verified(
        download.reader,
        file,
        source.bytes,
        &source.sha256,
        &format!("download {hint}"),
        show_progress,
    )?;
    Ok(temporary)
}

fn extracted_artifact(
    archive: &TemporaryFile,
    artifact: &DataArtifact,
    parent: &Path,
    show_progress: bool,
) -> Result<TemporaryFile, String> {
    let member_name = artifact
        .source
        .archive_member
        .as_deref()
        .ok_or_else(|| format!("artifact '{}' has no archive member", artifact.id))?;
    let archive_file = File::open(&archive.path)
        .map_err(|error| format!("cannot open downloaded archive: {error}"))?;
    let mut archive = zip::ZipArchive::new(archive_file)
        .map_err(|error| format!("cannot parse archive for '{}': {error}", artifact.id))?;
    if archive.len() != 1 {
        return Err(format!(
            "archive for '{}' contains {} members, expected exactly one",
            artifact.id,
            archive.len()
        ));
    }
    let member = archive
        .by_name(member_name)
        .map_err(|error| format!("archive has no declared member '{member_name}': {error}"))?;
    if !member.is_file()
        || member.encrypted()
        || member.enclosed_name().as_deref() != Some(Path::new(member_name))
        || member.size() != artifact.bytes
    {
        return Err(format!(
            "archive member '{member_name}' type, path, encryption, or size is invalid"
        ));
    }
    let (temporary, file) = TemporaryFile::create(parent, &artifact.id)?;
    copy_verified(
        member,
        file,
        artifact.bytes,
        &artifact.sha256,
        &format!("extract {}", artifact.id),
        show_progress,
    )?;
    Ok(temporary)
}

fn publish(temporary: &TemporaryFile, destination: &Path, force: bool) -> Result<(), String> {
    if !force {
        std::fs::hard_link(&temporary.path, destination).map_err(|error| {
            format!(
                "cannot publish {} without replacing an existing path: {error}",
                destination.display()
            )
        })?;
        return Ok(());
    }

    let parent = destination
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", destination.display()))?;
    let (backup, backup_file) = TemporaryFile::create(parent, "backup")?;
    drop(backup_file);
    std::fs::remove_file(&backup.path)
        .map_err(|error| format!("cannot reserve replacement backup path: {error}"))?;
    std::fs::rename(destination, &backup.path).map_err(|error| {
        format!(
            "cannot preserve existing {} before replacement: {error}",
            destination.display()
        )
    })?;
    match std::fs::hard_link(&temporary.path, destination) {
        Ok(()) => {
            std::fs::remove_file(&backup.path).map_err(|error| {
                format!(
                    "replacement succeeded but old {} could not be removed: {error}",
                    destination.display()
                )
            })?;
            Ok(())
        }
        Err(error) => {
            let restore = std::fs::rename(&backup.path, destination);
            match restore {
                Ok(()) => Err(format!(
                    "cannot publish replacement {}: {error}; original restored",
                    destination.display()
                )),
                Err(restore_error) => Err(format!(
                    "cannot publish replacement {}: {error}; cannot restore original: {restore_error}",
                    destination.display()
                )),
            }
        }
    }
}

/// One file installed by a data operation: its id, role, path, size, SHA-256 and status.
#[derive(Debug, Serialize)]
pub struct InstalledFile {
    pub id: String,
    pub role: ArtifactRole,
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
    pub status: String,
}

/// The summary a data fetch or verify reports: catalog version, bundle, root and counts of files downloaded and reused.
#[derive(Debug, Serialize)]
pub struct DataOperationSummary {
    pub schema: String,
    pub operation: String,
    pub catalog_version: String,
    pub bundle: String,
    pub root: String,
    pub downloaded: usize,
    pub reused: usize,
    pub files: Vec<InstalledFile>,
    pub problem_fragment: serde_json::Value,
}

fn problem_fragment(
    catalog: &DataCatalog,
    bundle: &DataBundle,
    root: &Path,
) -> Result<serde_json::Value, String> {
    let mut roles = BTreeMap::new();
    for id in &bundle.artifacts {
        let artifact = catalog.artifact(id)?;
        roles.insert(artifact.role, artifact);
    }
    let path = |role: ArtifactRole| -> Result<String, String> {
        let artifact = roles
            .get(&role)
            .ok_or_else(|| format!("bundle '{}' has no {}", bundle.id, role.name()))?;
        Ok(root.join(&artifact.path).display().to_string())
    };
    let library = roles[&ArtifactRole::ActivationLibrary];
    let mut fragment = serde_json::json!({
        "projectile": bundle.projectile,
        "library": {
            "path": path(ArtifactRole::ActivationLibrary)?,
            "sha256": library.sha256,
        },
        "decay": {
            "primary": path(ArtifactRole::DecayPrimary)?,
            "fallback": path(ArtifactRole::DecayFallback)?,
        },
        "spectrum": {"structure": bundle.groups},
        "options": {"temperature_K": bundle.temperature_k},
    });
    if let Some(covariance) = roles.get(&ArtifactRole::CovarianceSidecar) {
        fragment["uncertainty"] = serde_json::json!({
            "covariance": {
                "path": path(ArtifactRole::CovarianceSidecar)?,
                "sha256": covariance.sha256,
            }
        });
    }
    Ok(fragment)
}

/// A valid copy of `artifact` under another version directory (`<output>/v*/<path>`), if any.
/// Symlinked directories and files are never used.
fn sibling_copy(
    output: &Path,
    root: &Path,
    artifact: &DataArtifact,
) -> Result<Option<PathBuf>, String> {
    let entries = std::fs::read_dir(output)
        .map_err(|error| format!("cannot list {}: {error}", output.display()))?;
    let mut directories = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("cannot list {}: {error}", output.display()))?;
        let name = entry.file_name();
        let is_version = name
            .to_str()
            .is_some_and(|name| name.starts_with('v') && name.len() > 1);
        let real = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if is_version && real && entry.path() != root {
            directories.push(entry.path());
        }
    }
    directories.sort();
    for directory in directories {
        let candidate = directory.join(&artifact.path);
        if let Ok(metadata) = std::fs::symlink_metadata(&candidate) {
            if metadata.is_file()
                && matches!(existing_file(&candidate, artifact), Ok(ExistingFile::Valid))
            {
                return Ok(Some(candidate));
            }
        }
    }
    Ok(None)
}

/// Copy a sibling-version file into a temporary file beside the destination, re-hashing it.
fn copy_sibling(
    source: &Path,
    artifact: &DataArtifact,
    parent: &Path,
    show_progress: bool,
) -> Result<TemporaryFile, String> {
    let reader =
        File::open(source).map_err(|error| format!("cannot open {}: {error}", source.display()))?;
    let (temporary, file) = TemporaryFile::create(parent, &artifact.id)?;
    copy_verified(
        reader,
        file,
        artifact.bytes,
        &artifact.sha256,
        &format!("copy {}", artifact.id),
        show_progress,
    )?;
    Ok(temporary)
}

fn fetch_bundle_with(
    catalog: &DataCatalog,
    bundle_id: Option<&str>,
    output: &Path,
    force: bool,
    downloader: &dyn Downloader,
    show_progress: bool,
) -> Result<DataOperationSummary, String> {
    catalog.validate()?;
    let bundle = catalog.bundle(bundle_id)?;
    let root = prepare_root(output, &catalog.catalog_version)?;
    let mut files = Vec::with_capacity(bundle.artifacts.len());
    let mut downloaded = 0;
    let mut reused = 0;
    for id in &bundle.artifacts {
        let artifact = catalog.artifact(id)?;
        let destination = destination_for(&root, artifact, true)?;
        let existing = existing_file(&destination, artifact)?;
        let sibling = if matches!(existing, ExistingFile::Missing) {
            sibling_copy(output, &root, artifact)?
        } else {
            None
        };
        let status = match (existing, sibling) {
            (ExistingFile::Valid, _) => {
                reused += 1;
                "reused"
            }
            (ExistingFile::Invalid(reason), _) if !force => {
                return Err(format!(
                "existing {} {reason}; rerun with --force to replace it after a verified download",
                destination.display()
            ))
            }
            (_, Some(sibling)) => {
                if show_progress {
                    eprintln!("reusing {} from {}", artifact.id, sibling.display());
                }
                let parent = destination.parent().ok_or_else(|| {
                    format!("data destination {} has no parent", destination.display())
                })?;
                let copy = copy_sibling(&sibling, artifact, parent, show_progress)?;
                publish(&copy, &destination, false)?;
                if !matches!(existing_file(&destination, artifact)?, ExistingFile::Valid) {
                    return Err(format!(
                        "copied data file {} failed post-copy verification",
                        destination.display()
                    ));
                }
                reused += 1;
                "copied"
            }
            (existing, None) => {
                if show_progress {
                    eprintln!("fetching {}", artifact.id);
                }
                let parent = destination.parent().ok_or_else(|| {
                    format!("data destination {} has no parent", destination.display())
                })?;
                let source = download_source(
                    downloader,
                    &artifact.source,
                    parent,
                    &artifact.id,
                    show_progress,
                )?;
                let payload = if artifact.source.archive_member.is_some() {
                    extracted_artifact(&source, artifact, parent, show_progress)?
                } else {
                    source
                };
                let replacing = matches!(existing, ExistingFile::Invalid(_));
                publish(&payload, &destination, replacing)?;
                if !matches!(existing_file(&destination, artifact)?, ExistingFile::Valid) {
                    return Err(format!(
                        "published data file {} failed post-publication verification",
                        destination.display()
                    ));
                }
                downloaded += 1;
                if replacing {
                    "replaced"
                } else {
                    "downloaded"
                }
            }
        };
        files.push(InstalledFile {
            id: artifact.id.clone(),
            role: artifact.role,
            path: destination.display().to_string(),
            bytes: artifact.bytes,
            sha256: artifact.sha256.clone(),
            status: status.into(),
        });
    }
    Ok(DataOperationSummary {
        schema: "actinv-data-operation-1".into(),
        operation: "fetch".into(),
        catalog_version: catalog.catalog_version.clone(),
        bundle: bundle.id.clone(),
        root: root.display().to_string(),
        downloaded,
        reused,
        files,
        problem_fragment: problem_fragment(catalog, bundle, &root)?,
    })
}

/// Fetches the files of a catalog bundle (the default bundle when `bundle_id` is `None`) into `output`; `force` re-downloads existing files.
pub fn fetch_bundle(
    bundle_id: Option<&str>,
    output: impl AsRef<Path>,
    force: bool,
) -> Result<DataOperationSummary, String> {
    let catalog = embedded_catalog()?;
    fetch_bundle_with(
        &catalog,
        bundle_id,
        output.as_ref(),
        force,
        &NetworkDownloader::new(),
        true,
    )
}

/// Verifies the installed files of a catalog bundle (the default bundle when `bundle_id` is `None`) under `output`.
pub fn verify_bundle(
    bundle_id: Option<&str>,
    output: impl AsRef<Path>,
) -> Result<DataOperationSummary, String> {
    let catalog = embedded_catalog()?;
    let bundle = catalog.bundle(bundle_id)?;
    real_directory_path(output.as_ref(), false)?;
    let root = output
        .as_ref()
        .join(format!("v{}", catalog.catalog_version));
    real_directory(&root, false)?;
    let mut files = Vec::with_capacity(bundle.artifacts.len());
    for id in &bundle.artifacts {
        let artifact = catalog.artifact(id)?;
        let destination = destination_for(&root, artifact, false)?;
        match existing_file(&destination, artifact)? {
            ExistingFile::Valid => files.push(InstalledFile {
                id: artifact.id.clone(),
                role: artifact.role,
                path: destination.display().to_string(),
                bytes: artifact.bytes,
                sha256: artifact.sha256.clone(),
                status: "verified".into(),
            }),
            ExistingFile::Missing => {
                return Err(format!("data file {} is missing", destination.display()))
            }
            ExistingFile::Invalid(reason) => {
                return Err(format!("data file {} {reason}", destination.display()))
            }
        }
    }
    Ok(DataOperationSummary {
        schema: "actinv-data-operation-1".into(),
        operation: "verify".into(),
        catalog_version: catalog.catalog_version.clone(),
        bundle: bundle.id.clone(),
        root: root.display().to_string(),
        downloaded: 0,
        reused: files.len(),
        files,
        problem_fragment: problem_fragment(&catalog, bundle, &root)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct FakeDownloader {
        payloads: BTreeMap<String, Vec<u8>>,
    }

    impl Downloader for FakeDownloader {
        fn open(&self, source: &DownloadSource) -> Result<Download, String> {
            let bytes = self
                .payloads
                .get(&source.url)
                .ok_or_else(|| "planted download failure".to_owned())?
                .clone();
            Ok(Download {
                content_length: Some(bytes.len() as u64),
                reader: Box::new(Cursor::new(bytes)),
            })
        }
    }

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new(label: &str) -> Self {
            let nonce = TEMPORARY_NONCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "actinv-data-test-{label}-{}-{nonce}",
                std::process::id()
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn hash_bytes(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    fn direct_artifact(id: &str, role: ArtifactRole, path: &str, bytes: &[u8]) -> DataArtifact {
        let sha256 = hash_bytes(bytes);
        DataArtifact {
            id: id.into(),
            role,
            path: path.into(),
            bytes: bytes.len() as u64,
            sha256: sha256.clone(),
            licence: "test-only".into(),
            source: DownloadSource {
                url: format!("https://fixtures.invalid/{id}"),
                bytes: bytes.len() as u64,
                sha256,
                archive_member: None,
            },
        }
    }

    fn fixture_catalog() -> (DataCatalog, FakeDownloader) {
        let fixtures = [
            (
                "library",
                ArtifactRole::ActivationLibrary,
                "activation/test.npz",
                b"library".as_slice(),
            ),
            (
                "library-index",
                ArtifactRole::ActivationIndex,
                "activation/test_index.json",
                b"index".as_slice(),
            ),
            (
                "primary",
                ArtifactRole::DecayPrimary,
                "decay/primary.dat",
                b"primary".as_slice(),
            ),
            (
                "fallback",
                ArtifactRole::DecayFallback,
                "decay/fallback.dat",
                b"fallback".as_slice(),
            ),
            (
                "notice",
                ArtifactRole::Notice,
                "NOTICE.md",
                b"notice".as_slice(),
            ),
        ];
        let artifacts: Vec<_> = fixtures
            .iter()
            .map(|(id, role, path, bytes)| direct_artifact(id, *role, path, bytes))
            .collect();
        let payloads = artifacts
            .iter()
            .zip(fixtures)
            .map(|(artifact, (_, _, _, bytes))| (artifact.source.url.clone(), bytes.to_vec()))
            .collect();
        let catalog = DataCatalog {
            schema: "actinv-data-catalog-1".into(),
            catalog_version: "1.0.0".into(),
            default_bundle: "test-neutron".into(),
            release_url: "https://fixtures.invalid/release".into(),
            notice: "NOTICE.md".into(),
            artifacts,
            bundles: vec![DataBundle {
                id: "test-neutron".into(),
                description: "Test neutron data".into(),
                projectile: "neutron".into(),
                groups: "fispact-709".into(),
                temperature_k: 293.6,
                artifacts: vec![
                    "library".into(),
                    "library-index".into(),
                    "primary".into(),
                    "fallback".into(),
                    "notice".into(),
                ],
            }],
        };
        (catalog, FakeDownloader { payloads })
    }

    #[test]
    fn embedded_catalog_is_the_release_catalog_file() {
        // The catalog lives in actinv-data (shared with the browser build); the release scripts
        // and controls still read this copy, so the two must never drift.
        assert_eq!(
            embedded_catalog_json(),
            include_str!("../data/actinv-data-catalog-v1.4.0.json")
        );
        assert_eq!(embedded_catalog().unwrap().bundles.len(), 9);
    }

    #[test]
    fn fetch_is_atomic_reuses_valid_files_and_requires_force_for_repair() {
        let (catalog, downloader) = fixture_catalog();
        let output = TestDirectory::new("atomic");
        let first =
            fetch_bundle_with(&catalog, None, &output.0, false, &downloader, false).unwrap();
        assert_eq!(first.downloaded, 5);
        assert_eq!(first.reused, 0);

        let second =
            fetch_bundle_with(&catalog, None, &output.0, false, &downloader, false).unwrap();
        assert_eq!(second.downloaded, 0);
        assert_eq!(second.reused, 5);

        let library = output.0.join("v1.0.0/activation/test.npz");
        std::fs::write(&library, b"damaged").unwrap();
        let before = std::fs::read(&library).unwrap();
        assert!(fetch_bundle_with(&catalog, None, &output.0, false, &downloader, false,).is_err());
        assert_eq!(std::fs::read(&library).unwrap(), before);

        let repaired =
            fetch_bundle_with(&catalog, None, &output.0, true, &downloader, false).unwrap();
        assert_eq!(repaired.downloaded, 1);
        assert_eq!(std::fs::read(&library).unwrap(), b"library");
    }

    #[test]
    fn fetch_copies_a_matching_file_from_an_older_version_directory() {
        let (mut catalog, downloader) = fixture_catalog();
        let output = TestDirectory::new("sibling");
        fetch_bundle_with(&catalog, None, &output.0, false, &downloader, false).unwrap();

        // The next catalog version keeps every artifact id, path and hash.
        catalog.catalog_version = "1.1.0".into();
        let older = output.0.join("v1.0.0");
        std::fs::write(older.join("decay/primary.dat"), b"changed").unwrap();
        // The downloader knows only the damaged primary and the removed notice, so any other
        // download would fail the fetch.
        let wanted: Vec<_> = ["primary", "notice"]
            .iter()
            .map(|id| catalog.artifact(id).unwrap().source.url.clone())
            .collect();
        let only_missing = FakeDownloader {
            payloads: downloader
                .payloads
                .iter()
                .filter(|(url, _)| wanted.contains(url))
                .map(|(url, bytes)| (url.clone(), bytes.clone()))
                .collect(),
        };
        std::fs::remove_file(older.join("NOTICE.md")).unwrap();
        let second =
            fetch_bundle_with(&catalog, None, &output.0, false, &only_missing, false).unwrap();
        // Three valid siblings are copied; the damaged primary and the removed notice are downloaded.
        assert_eq!(second.reused, 3);
        assert_eq!(second.downloaded, 2);
        let statuses: Vec<_> = second
            .files
            .iter()
            .map(|file| file.status.as_str())
            .collect();
        assert_eq!(
            statuses,
            ["copied", "copied", "downloaded", "copied", "downloaded"]
        );
        let new_root = output.0.join("v1.1.0");
        assert_eq!(
            std::fs::read(new_root.join("activation/test.npz")).unwrap(),
            b"library"
        );
        // Copies, not links: the old file is untouched and is a distinct inode.
        assert_eq!(
            std::fs::read(older.join("activation/test.npz")).unwrap(),
            b"library"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let old = std::fs::metadata(older.join("activation/test.npz")).unwrap();
            let new = std::fs::metadata(new_root.join("activation/test.npz")).unwrap();
            assert_ne!(old.ino(), new.ino());
            assert_eq!(new.nlink(), 1);
        }
    }

    #[cfg(unix)]
    #[test]
    fn fetch_rejects_a_symlinked_destination_component() {
        use std::os::unix::fs::symlink;

        let (catalog, downloader) = fixture_catalog();
        let container = TestDirectory::new("symlink");
        let actual = container.0.join("actual");
        std::fs::create_dir(&actual).unwrap();
        let linked = container.0.join("linked");
        symlink(&actual, &linked).unwrap();

        assert!(fetch_bundle_with(&catalog, None, &linked, false, &downloader, false).is_err());
        assert!(!actual.join("v1.0.0").exists());
    }

    #[cfg(unix)]
    #[test]
    fn verification_rejects_a_symlinked_artifact_directory() {
        use std::os::unix::fs::symlink;

        let (catalog, _) = fixture_catalog();
        let container = TestDirectory::new("verify-symlink");
        let root = container.0.join("v1.0.0");
        let actual = container.0.join("actual-activation");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(&actual).unwrap();
        symlink(&actual, root.join("activation")).unwrap();

        assert!(destination_for(&root, catalog.artifact("library").unwrap(), false).is_err());
    }

    #[test]
    fn truncated_excess_bad_hash_and_failed_download_publish_nothing() {
        for (label, payload) in [
            ("truncated", b"librar".to_vec()),
            ("excess", b"library!".to_vec()),
            ("bad-hash", b"LIBRARY".to_vec()),
        ] {
            let (catalog, mut downloader) = fixture_catalog();
            let source = catalog.artifact("library").unwrap().source.url.clone();
            downloader.payloads.insert(source, payload);
            let output = TestDirectory::new(label);
            assert!(
                fetch_bundle_with(&catalog, None, &output.0, false, &downloader, false,).is_err()
            );
            assert!(!output.0.join("v1.0.0/activation/test.npz").exists());
        }

        let (catalog, mut downloader) = fixture_catalog();
        let source = catalog.artifact("library").unwrap().source.url.clone();
        downloader.payloads.remove(&source);
        let output = TestDirectory::new("failure");
        assert!(fetch_bundle_with(&catalog, None, &output.0, false, &downloader, false,).is_err());
        assert!(!output.0.join("v1.0.0/activation/test.npz").exists());
    }

    fn zip_bytes(member_name: &str, payload: &[u8], extra: bool) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut cursor);
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file(member_name, options).unwrap();
            writer.write_all(payload).unwrap();
            if extra {
                writer.start_file("unexpected.dat", options).unwrap();
                writer.write_all(b"extra").unwrap();
            }
            writer.finish().unwrap();
        }
        cursor.into_inner()
    }

    #[test]
    fn archive_and_extracted_identities_are_both_required() {
        let (mut catalog, mut downloader) = fixture_catalog();
        let archive = zip_bytes("primary.dat", b"primary", false);
        let source_url = {
            let primary = catalog
                .artifacts
                .iter_mut()
                .find(|artifact| artifact.id == "primary")
                .unwrap();
            primary.source.bytes = archive.len() as u64;
            primary.source.sha256 = hash_bytes(&archive);
            primary.source.archive_member = Some("primary.dat".into());
            primary.source.url.clone()
        };
        downloader.payloads.insert(source_url.clone(), archive);
        catalog.validate().unwrap();

        let output = TestDirectory::new("archive");
        fetch_bundle_with(&catalog, None, &output.0, false, &downloader, false).unwrap();
        assert_eq!(
            std::fs::read(output.0.join("v1.0.0/decay/primary.dat")).unwrap(),
            b"primary"
        );

        let bad_archive = zip_bytes("primary.dat", b"primary", true);
        {
            let primary = catalog
                .artifacts
                .iter_mut()
                .find(|artifact| artifact.id == "primary")
                .unwrap();
            primary.source.bytes = bad_archive.len() as u64;
            primary.source.sha256 = hash_bytes(&bad_archive);
        }
        downloader.payloads.insert(source_url, bad_archive);
        let second_output = TestDirectory::new("archive-extra");
        assert!(
            fetch_bundle_with(&catalog, None, &second_output.0, false, &downloader, false,)
                .is_err()
        );
        assert!(!second_output.0.join("v1.0.0/decay/primary.dat").exists());
    }

    #[test]
    fn a_failed_source_is_fetched_from_its_copy_with_the_same_identity() {
        let (catalog, mut downloader) = fixture_catalog();
        let source = catalog.artifact("primary").unwrap().source.clone();
        let copy_url = "https://copy.invalid/primary";
        let mirrors = [(source.sha256.as_str(), copy_url)];
        let payload = downloader.payloads.remove(&source.url).unwrap();
        let output = TestDirectory::new("mirror");

        // the source URL fails and nothing is mirrored: the source's error
        let error =
            download_source_mirrored(&downloader, &source, &[], &output.0, "primary", false)
                .err()
                .unwrap();
        assert_eq!(error, "planted download failure");

        // the copy has the same bytes: it is used
        downloader.payloads.insert(copy_url.into(), payload.clone());
        let file =
            download_source_mirrored(&downloader, &source, &mirrors, &output.0, "primary", false)
                .unwrap();
        assert_eq!(std::fs::read(&file.path).unwrap(), payload);

        // a copy with other bytes is refused, and both failures are named
        downloader
            .payloads
            .insert(copy_url.into(), b"PRIMARY".to_vec());
        let error =
            download_source_mirrored(&downloader, &source, &mirrors, &output.0, "primary", false)
                .err()
                .unwrap();
        assert!(
            error.starts_with("planted download failure; ACTINV's copy"),
            "{error}"
        );
        assert!(error.contains("SHA-256"), "{error}");

        // the source URL is tried first
        downloader
            .payloads
            .insert(source.url.clone(), payload.clone());
        let file =
            download_source_mirrored(&downloader, &source, &mirrors, &output.0, "primary", false)
                .unwrap();
        assert_eq!(std::fs::read(&file.path).unwrap(), payload);
    }

    #[test]
    fn every_source_copy_is_of_a_catalog_source() {
        let catalog = embedded_catalog().unwrap();
        for (sha256, url) in SOURCE_MIRRORS {
            let source = catalog
                .artifacts
                .iter()
                .map(|artifact| &artifact.source)
                .find(|source| source.sha256 == *sha256)
                .unwrap_or_else(|| panic!("{url} copies no source of the catalog"));
            let name = |u: &str| u.rsplit('/').next().unwrap().to_owned();
            assert_eq!(name(url), name(&source.url));
            assert!(url.starts_with("https://github.com/AvilaLabs/ACTINV/releases/download/"));
        }
    }

    #[test]
    fn bundled_radiological_table_reference_gets_its_hash_and_keeps_its_path() {
        let name = "us-49cfr173-a2";
        let expected = actinv_core::radiological::bundled_sha256(name).unwrap();
        let text = format!(r#"{{"radiological":{{"table":{{"path":"bundled:{name}"}}}}}}"#);
        let resolved: serde_json::Value =
            serde_json::from_str(&resolve_catalog_json(&text).unwrap()).unwrap();
        assert_eq!(
            resolved["radiological"]["table"]["path"],
            format!("bundled:{name}")
        );
        assert_eq!(resolved["radiological"]["table"]["sha256"], expected);

        let conflicting = format!(
            r#"{{"radiological":{{"table":{{"path":"bundled:{name}","sha256":"{}"}}}}}}"#,
            "0".repeat(64)
        );
        assert!(resolve_catalog_json(&conflicting)
            .unwrap_err()
            .contains("conflicts with the bundled table"));

        let unknown = r#"{"radiological":{"table":{"path":"bundled:no-such-table"}}}"#;
        assert!(resolve_catalog_json(unknown)
            .unwrap_err()
            .contains("unknown bundled radiological table"));
    }
}
