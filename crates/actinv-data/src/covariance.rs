//! Strict ENDF-6 MF=33 parsing, canonical covariance sidecars and spectrum collapse.
//!
//! The activation library remains the stable P5/P10 wire format. Covariance data live in a separate
//! `actinv-covariance-1` NPZ so an ordinary run neither reads nor allocates uncertainty data.

use crate::endf::{parse_sections, read_cont_checked, read_list_checked, ContRecord};
use crate::library::{
    ensure_eof, read_f64_values, read_i64, read_npy_header, require_payload_size,
    temporary_sibling, write_npy_header, Library, NpyDtype, ReactionLibrary, MAX_ARRAY_BYTES,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsStr;
use std::io::{BufReader, Read, Seek, Write};
use std::path::{Path, PathBuf};

mod cache;
mod collapse;
mod grid;
mod mf32;
mod npz;
mod parse;
mod sparse;
mod store;
#[cfg(test)]
mod tests;

use self::cache::{build_source, ensure_cache};
pub use self::npz::{
    read_npz, read_npz_components, read_npz_targets, write_npz, write_npz_stored_values,
};
pub use self::parse::parse_mf33;
pub use self::sparse::SparseCovariance;

const COMPONENT_COLUMNS: usize = 9;
/// The LB stored for a `ComponentKind::RelativeFactor` block. It is not an ENDF-6 LB value: ENDF's LB runs 0 to 9
/// (8 and 9 here), so 32 cannot collide with a parsed MF=33 block.
pub const RELATIVE_FACTOR_LB: i32 = 32;
// Bump when parsing, target mapping or per-source sidecar storage changes. Aggregation,
// reporting and CLI-only edits deliberately do not invalidate every target checkpoint.
const COVARIANCE_CHECKPOINT_FINGERPRINT: &str =
    "24122d5e4a0de89f31228ae9407f12ac7adaf5ea690217097d362ad945fdcdb6";

/// How a covariance block's values are stored, with the numeric tag written to the sidecar.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[repr(i64)]
pub enum ComponentKind {
    /// Dense absolute covariance matrix (LB=0).
    Absolute = 0,
    /// Dense relative covariance matrix (LB=1 to 6).
    Relative = 1,
    /// Short-range relative covariance with one F value per interval (LB=8).
    ShortRange8 = 8,
    /// Short-range relative covariance with one F value per interval (LB=9).
    ShortRange9 = 9,
    /// Relative covariance stored as a factor F (bins x rank, row-major), with covariance F F^T. Written for MF=32
    /// resonance-parameter covariances processed by NJOY ERRORR. Its stored LB is 32, which is not an ENDF LB value.
    RelativeFactor = 32,
}

impl ComponentKind {
    fn parse(value: i64) -> Result<Self, String> {
        match value {
            0 => Ok(Self::Absolute),
            1 => Ok(Self::Relative),
            8 => Ok(Self::ShortRange8),
            9 => Ok(Self::ShortRange9),
            32 => Ok(Self::RelativeFactor),
            _ => Err(format!("unknown covariance component kind {value}")),
        }
    }
}

/// One MF=33 covariance block parsed from an evaluation, with its energy grids and values.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ParsedComponent {
    pub mat: i32,
    pub mt: i32,
    pub mt1: i32,
    pub lb: i32,
    pub kind: ComponentKind,
    pub row_grid: Vec<f64>,
    pub column_grid: Vec<f64>,
    /// Dense row-major interval matrix for `Absolute`/`Relative`; one F per interval for LB=8/9; the row-major
    /// bins x rank factor for `RelativeFactor`.
    pub values: Vec<f64>,
}

/// A covariance block as stored in a `CovarianceLibrary`: indices into the shared grids and a range of the
/// shared values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredComponent {
    pub target: usize,
    pub mt: i32,
    pub mt1: i32,
    pub lb: i32,
    pub kind: ComponentKind,
    pub row_grid: usize,
    pub column_grid: usize,
    pub value_offset: usize,
    pub value_len: usize,
}

/// The stored covariance sidecar: components, deduplicated energy grids and one flat value array.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CovarianceLibrary {
    pub components: Vec<StoredComponent>,
    pub grids: Vec<Vec<f64>>,
    pub values: Vec<f64>,
}

/// One collapsed covariance block excluded from propagation under the frozen
/// P20 defect rules. `mt == mt1` marks a self block; `mt < mt1` a cross block.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ExcludedBlock {
    pub target: usize,
    pub mt: i32,
    pub mt1: i32,
    pub reason: &'static str,
    /// `max|B_ij - B_ji|` for `asymmetric_block`; symmetric-part minimum
    /// eigenvalue for `non_positive_semidefinite`.
    pub measured_defect: f64,
}

/// A collapsed covariance matrix over the library's reaction parameters, with the blocks excluded from it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CollapsedCovariance {
    /// Activation-library row index for each matrix parameter.
    pub row_indices: Vec<usize>,
    /// Spectrum index for each matrix parameter: 0 is the base spectrum.
    /// The single-spectrum collapse fills this with zeros.
    pub param_spectrum: Vec<usize>,
    pub one_group_barns: Vec<f64>,
    /// Per parameter, the share of its reaction rate under its spectrum that falls in activation groups the
    /// covariance does not reach: the reaction's MF=33 variance is zero there (TENDL puts resonance-range
    /// uncertainty in MF=32, outside the band), or a state-resolved row has no defined share of its reaction total
    /// there (the total is zero, or the row exceeds it by more than rounding).
    pub uncovered_rate_fraction: Vec<f64>,
    /// Dense row-major covariance matrix in barn^2.
    pub covariance_barn2: Vec<f64>,
    pub uncovered_rows: Vec<usize>,
    pub absent_cross_parameter_pairs: usize,
    /// Measured before block exclusions are applied.
    pub maximum_asymmetry_barn2: f64,
    pub excluded_blocks: Vec<ExcludedBlock>,
}

/// `CollapsedCovariance` with the covariance held sparse: the same fields, and every stored entry bit-identical to the
/// dense matrix's, without ever allocating the `n x n` matrix.
#[derive(Clone, Debug, PartialEq)]
pub struct SparseCollapsedCovariance {
    /// Activation-library row index for each matrix parameter.
    pub row_indices: Vec<usize>,
    /// Spectrum index for each matrix parameter: 0 is the base spectrum.
    pub param_spectrum: Vec<usize>,
    pub one_group_barns: Vec<f64>,
    /// As `CollapsedCovariance::uncovered_rate_fraction`.
    pub uncovered_rate_fraction: Vec<f64>,
    /// The covariance matrix in barn^2; positions not stored are zero.
    pub covariance: SparseCovariance,
    pub uncovered_rows: Vec<usize>,
    pub absent_cross_parameter_pairs: usize,
    /// Measured before block exclusions are applied.
    pub maximum_asymmetry_barn2: f64,
    pub excluded_blocks: Vec<ExcludedBlock>,
}

impl SparseCollapsedCovariance {
    /// The same collapse with the covariance as a dense row-major matrix.
    pub fn into_dense(self) -> CollapsedCovariance {
        CollapsedCovariance {
            covariance_barn2: self.covariance.to_dense(),
            row_indices: self.row_indices,
            param_spectrum: self.param_spectrum,
            one_group_barns: self.one_group_barns,
            uncovered_rate_fraction: self.uncovered_rate_fraction,
            uncovered_rows: self.uncovered_rows,
            absent_cross_parameter_pairs: self.absent_cross_parameter_pairs,
            maximum_asymmetry_barn2: self.maximum_asymmetry_barn2,
            excluded_blocks: self.excluded_blocks,
        }
    }
}

/// Settings of a covariance-sidecar build: worker count, cache directory and an optional MF=33 override
/// directory.
#[derive(Clone, Debug)]
pub struct CovarianceBuildOptions {
    pub workers: usize,
    pub cache: Option<PathBuf>,
    /// A directory of evaluations named like inputs: for each, MF=33 is read from it instead of the input, whose
    /// SHA-256 still binds the target to the activation library. The index records the file's SHA-256.
    pub mf33_from: Option<PathBuf>,
    /// A merged MF=32 capture-factor `.npz` (with its `.json` report beside it) whose relative capture covariances are
    /// appended as `RelativeFactor` blocks. The index records the file's SHA-256.
    pub mf32_capture: Option<PathBuf>,
}

/// What a covariance-sidecar build reports: output and index paths, counts and the SHA-256 of the written
/// `.npz`.
#[derive(Clone, Debug)]
pub struct CovarianceBuildSummary {
    pub output: PathBuf,
    pub index: PathBuf,
    pub files: usize,
    pub files_with_mf33: usize,
    pub targets: usize,
    pub sections: usize,
    pub components: usize,
    pub cache_hits: usize,
    /// MF=32 capture blocks appended; zero without `mf32_capture`.
    pub mf32_appended: usize,
    pub sha256_npz: String,
    pub builder_fingerprint: String,
}

#[derive(Clone, Debug, Deserialize)]
struct ActivationTarget {
    file: String,
    source_sha256: String,
    mat: i32,
    za: i32,
    liso: i32,
}

#[derive(Clone, Debug, Deserialize)]
struct ActivationIndex {
    schema: String,
    projectile: String,
    group_boundary_sha256: String,
    targets: Vec<ActivationTarget>,
    sha256_npz: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CovarianceTargetIndex {
    target: usize,
    file: String,
    source_sha256: String,
    mat: i32,
    za: i32,
    liso: i32,
    mf33_sections: usize,
    components: usize,
    lb_counts: BTreeMap<i32, usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mf33_source_sha256: Option<String>,
    /// `appended` or `skipped_irdff` when an MF=32 capture file was given and held this target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mf32_capture: Option<String>,
}

/// What an MF=32 capture file contributed to a sidecar.
#[derive(Clone, Debug, Serialize)]
struct Mf32CaptureIndex {
    file: String,
    sha256: String,
    appended: usize,
    skipped_irdff: usize,
    /// Report records without arrays, by status.
    not_ok: BTreeMap<String, usize>,
}

#[derive(Clone, Debug, Serialize)]
struct CovarianceIndex {
    schema: &'static str,
    projectile: &'static str,
    activation_library: String,
    activation_library_sha256: String,
    activation_index: String,
    activation_index_sha256: String,
    group_boundary_sha256: String,
    builder_fingerprint: String,
    source_manifest_sha256: String,
    targets: Vec<CovarianceTargetIndex>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mf32_capture: Option<Mf32CaptureIndex>,
    files: usize,
    files_with_mf33: usize,
    mf33_sections: usize,
    components: usize,
    lb_counts: BTreeMap<i32, usize>,
    columns: &'static str,
    sha256_npz: String,
}

#[derive(Clone, Debug)]
struct BuiltCovarianceSource {
    library: CovarianceLibrary,
    targets: Vec<CovarianceTargetIndex>,
    sections: usize,
    from_cache: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CacheIndex {
    schema: String,
    key: String,
    source_sha256: String,
    activation_target_identity_sha256: String,
    npz_sha256: String,
    targets: Vec<CovarianceTargetIndex>,
    sections: usize,
}

/// Sparse joint collapse: the assembled joint covariance as nonzero entries
/// over (spectrum, covered-row) parameters, exclusions already removed.
/// `Jᵀ Σ J` over `entries` equals the dense `covariance_barn2` quadratic form.
/// `entries` is ordered so that sums over it are the same on every run.
pub struct SparseJointCollapse {
    pub row_indices: Vec<usize>,
    pub param_spectrum: Vec<usize>,
    pub one_group_barns: Vec<f64>,
    pub entries: BTreeMap<(usize, usize), f64>,
    pub uncovered_rows: Vec<usize>,
    pub absent_cross_parameter_pairs: usize,
    pub maximum_asymmetry_barn2: f64,
    pub excluded_blocks: Vec<ExcludedBlock>,
}

/// Hash of the covariance builder's embedded source, used to key its caches.
pub fn covariance_fingerprint() -> String {
    let mut hash = Sha256::new();
    hash.update(b"ACTINV-COVARIANCE-BUILDER-v1\0");
    hash.update(include_bytes!("covariance.rs"));
    hash.update(include_bytes!("covariance/cache.rs"));
    hash.update(include_bytes!("covariance/collapse.rs"));
    hash.update(include_bytes!("covariance/grid.rs"));
    hash.update(include_bytes!("covariance/mf32.rs"));
    hash.update(include_bytes!("covariance/npz.rs"));
    hash.update(include_bytes!("covariance/parse.rs"));
    hash.update(include_bytes!("covariance/sparse.rs"));
    hash.update(include_bytes!("covariance/store.rs"));
    hash.update(include_bytes!("covariance/tests.rs"));
    hash.update(include_bytes!("endf.rs"));
    hash.update(include_bytes!("activation.rs"));
    hash.update(include_bytes!("library.rs"));
    format!("{:x}", hash.finalize())
}

/// The index file path that goes with a covariance-sidecar output `.npz`; errors when the output does not end
/// in `.npz`.
pub fn index_path(output: impl AsRef<Path>) -> Result<PathBuf, String> {
    let output = output.as_ref();
    if output.extension().and_then(OsStr::to_str) != Some("npz") {
        return Err("covariance-sidecar output must end in .npz".into());
    }
    let stem = output
        .file_stem()
        .and_then(OsStr::to_str)
        .ok_or("covariance-sidecar output needs a UTF-8 filename")?;
    Ok(output.with_file_name(format!("{stem}_index.json")))
}

/// Build and atomically publish a covariance sidecar matched to one activation library.
pub fn build_covariance(
    input: impl AsRef<Path>,
    activation: impl AsRef<Path>,
    output: impl AsRef<Path>,
    options: &CovarianceBuildOptions,
) -> Result<CovarianceBuildSummary, String> {
    if !(1..=256).contains(&options.workers) {
        return Err("covariance workers must be between 1 and 256".into());
    }
    let input = input.as_ref();
    let activation = activation.as_ref();
    let output = output.as_ref();
    if activation == output {
        return Err("covariance output cannot overwrite the activation library".into());
    }
    let output_index = index_path(output)?;
    let activation_index_path = crate::builder::index_path(activation)?;
    let activation_library_sha256 = crate::builder::sha256_file(activation)?;
    let activation_index_sha256 = crate::builder::sha256_file(&activation_index_path)?;
    let activation_index: ActivationIndex = serde_json::from_str(
        &std::fs::read_to_string(&activation_index_path).map_err(|error| {
            format!(
                "cannot read activation index {}: {error}",
                activation_index_path.display()
            )
        })?,
    )
    .map_err(|error| format!("cannot parse activation index: {error}"))?;
    if !matches!(
        activation_index.schema.as_str(),
        "actinv-library-index-1" | "actinv-library-index-2"
    ) || activation_index.projectile != "neutron"
        || activation_index.sha256_npz != activation_library_sha256
    {
        return Err("activation library/index identity is inconsistent or not neutron".into());
    }
    let mut activation_targets: BTreeMap<String, Vec<(usize, ActivationTarget)>> = BTreeMap::new();
    let mut identities = BTreeSet::new();
    for (index, target) in activation_index.targets.iter().cloned().enumerate() {
        if target.source_sha256.len() != 64
            || !target
                .source_sha256
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
            || !identities.insert((target.za, target.liso))
        {
            return Err(format!("invalid or duplicate activation target {index}"));
        }
        activation_targets
            .entry(target.source_sha256.clone())
            .or_default()
            .push((index, target));
    }
    ensure_cache(input, options.cache.as_deref())?;
    let files = crate::builder::discover_inputs(input, Some(output))?;
    if let Some(mf33_from) = options.mf33_from.as_deref() {
        let names: BTreeSet<&OsStr> = files.iter().filter_map(|file| file.file_name()).collect();
        for file in crate::builder::discover_inputs(mf33_from, Some(output))? {
            if !file.file_name().is_some_and(|name| names.contains(name)) {
                return Err(format!(
                    "MF=33 source {} has no input of the same name",
                    file.display()
                ));
            }
        }
    }
    if files.len() != activation_targets.len() {
        return Err(format!(
            "covariance input has {} files but activation index has {} distinct sources",
            files.len(),
            activation_targets.len()
        ));
    }
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(options.workers)
        .build()
        .map_err(|error| format!("cannot create covariance worker pool: {error}"))?;
    let sources: Vec<BuiltCovarianceSource> = pool.install(|| {
        files
            .par_iter()
            .map(|path| {
                build_source(
                    path,
                    &activation_targets,
                    options.cache.as_deref(),
                    options.mf33_from.as_deref(),
                )
            })
            .collect::<Result<_, _>>()
    })?;
    let files_with_mf33 = sources
        .iter()
        .filter(|source| !source.library.components.is_empty())
        .count();
    let cache_hits = sources.iter().filter(|source| source.from_cache).count();
    let sections = sources.iter().map(|source| source.sections).sum();
    let mut library = CovarianceLibrary::default();
    let mut known_grids = BTreeMap::new();
    let mut targets = Vec::with_capacity(activation_index.targets.len());
    for source in sources {
        library.append(source.library, &mut known_grids)?;
        targets.extend(source.targets);
    }
    targets.sort_by_key(|target| target.target);
    if targets.len() != activation_index.targets.len()
        || targets
            .iter()
            .enumerate()
            .any(|(index, target)| target.target != index)
    {
        return Err("covariance sources do not cover each activation target exactly once".into());
    }
    let mf32_capture = options
        .mf32_capture
        .as_deref()
        .map(|path| {
            mf32::append_capture_file(
                path,
                activation,
                &files,
                options.mf33_from.as_deref(),
                &mut library,
                &mut known_grids,
                &mut targets,
            )
        })
        .transpose()?;
    write_npz(output, &library)?;
    let sha256_npz = crate::builder::sha256_file(output)?;
    let mut lb_counts = BTreeMap::new();
    for component in &library.components {
        *lb_counts.entry(component.lb).or_insert(0) += 1;
    }
    let mut source_manifest = Sha256::new();
    let mut unique_sources = BTreeMap::new();
    for target in &targets {
        unique_sources.insert(
            target.file.as_str(),
            (
                target.source_sha256.as_str(),
                target.mf33_source_sha256.as_deref(),
            ),
        );
    }
    for (file, (hash, mf33)) in unique_sources {
        source_manifest.update(file.as_bytes());
        source_manifest.update([0]);
        source_manifest.update(hash.as_bytes());
        source_manifest.update([0]);
        if let Some(mf33) = mf33 {
            source_manifest.update(b"MF33\0");
            source_manifest.update(mf33.as_bytes());
            source_manifest.update([0]);
        }
    }
    if let Some(capture) = &mf32_capture {
        source_manifest.update(b"MF32\0");
        source_manifest.update(capture.sha256.as_bytes());
        source_manifest.update([0]);
    }
    let fingerprint = covariance_fingerprint();
    let index = CovarianceIndex {
        schema: "actinv-covariance-index-1",
        projectile: "neutron",
        activation_library: activation.display().to_string(),
        activation_library_sha256,
        activation_index: activation_index_path.display().to_string(),
        activation_index_sha256,
        group_boundary_sha256: activation_index.group_boundary_sha256,
        builder_fingerprint: fingerprint.clone(),
        source_manifest_sha256: format!("{:x}", source_manifest.finalize()),
        targets,
        mf32_capture,
        files: files.len(),
        files_with_mf33,
        mf33_sections: sections,
        components: library.components.len(),
        lb_counts,
        columns: "components: (target, MT, MT1, LB, kind, row_grid, column_grid, value_offset, value_len)",
        sha256_npz: sha256_npz.clone(),
    };
    if let Err(error) = crate::builder::write_json_atomic(&output_index, &index) {
        let _ = std::fs::remove_file(output);
        return Err(error);
    }
    Ok(CovarianceBuildSummary {
        output: output.to_path_buf(),
        index: output_index,
        files: files.len(),
        files_with_mf33,
        targets: index.targets.len(),
        sections,
        components: library.components.len(),
        cache_hits,
        mf32_appended: index
            .mf32_capture
            .as_ref()
            .map_or(0, |capture| capture.appended),
        sha256_npz,
        builder_fingerprint: fingerprint,
    })
}
