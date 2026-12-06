#![allow(non_snake_case)] // temperature_K is part of the public/canonical wire vocabulary.
//! Deterministic activation-library assembly from strict ENDF evaluations.

use crate::activation::{
    parse_evaluations, parse_state_audit_evaluations, Evaluation, Mf6Product, ProductRef,
    ProductTable, Projectile,
};
use crate::decay::{self, DecayStateEntry};
use crate::groups::{GroupStructure, Tabulated};
use crate::library::{write_npz, Library, Row};
use crate::normalize::{normalize_tape, NormalizeProfile};
use crate::processing::{has_resonance_contribution, process_reaction, ProcessedReaction};
use crate::resonance::{
    omitted_fission_total_width_count, undeclared_competitive_width_count,
    validate_rmatrix_limited, RangeData,
};
use crate::spallation::SpallationSplice;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

mod damage_tables;
mod evaluation;
mod inputs;
mod partial_audit;
mod shielding_tables;
mod source;
mod state_mapping;

pub use self::damage_tables::*;
use self::evaluation::*;
pub use self::inputs::*;
use self::partial_audit::*;
pub use self::shielding_tables::*;
use self::source::*;
pub use self::state_mapping::*;

#[cfg(test)]
mod tests;

/// The input evaluation format of a library build.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LibraryFormat {
    /// Detect the format automatically.
    Auto,
    /// TENDL evaluations.
    Tendl,
    /// EAF evaluations.
    Eaf,
}

impl LibraryFormat {
    /// Parses a format name (`auto`, `tendl` or `eaf`).
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "auto" => Ok(Self::Auto),
            "tendl" => Ok(Self::Tendl),
            "eaf" => Ok(Self::Eaf),
            _ => Err(format!(
                "unknown library format '{value}'; expected auto, tendl or eaf"
            )),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Tendl => "tendl",
            Self::Eaf => "eaf",
        }
    }
}

/// Settings of an activation-library build: format, projectile, groups, temperature, workers, cache and
/// normalization options.
#[derive(Clone, Debug)]
pub struct BuildOptions {
    pub format: LibraryFormat,
    pub projectile: Option<Projectile>,
    pub groups: GroupStructure,
    pub temperature_K: f64,
    pub workers: usize,
    pub cache: Option<PathBuf>,
    pub grid_density: f64,
    /// Reject every emitted state sum above the runtime total instead of
    /// reconciling sums inside the frozen standard envelope.
    pub strict_states: bool,
    /// Decay sublibrary whose MF=1/MT=451 state records resolve product and
    /// target state labels onto decay LISO ordinals. When absent the emitted
    /// LFS keeps cross-section-side numbering.
    pub decay_path: Option<PathBuf>,
    /// Second decay sublibrary consulted in the chain's own fallback order.
    /// XS evaluations follow different level schemes; a state the primary
    /// table cannot identify may be an exact entry in the fallback
    /// (TENDL-2017's Sb-120M is JEFF-3.3's 200 keV / LIS=6 record while
    /// ENDF/B-VIII describes the same 5.76-day isomer from another scheme).
    /// Requires `decay_path`.
    pub decay_fallback_path: Option<PathBuf>,
    /// Tape-level normalization applied before strict parsing, plus the
    /// collapse-level emitted-state normalization in
    /// `reconcile_emitted_states`. `NormalizeProfile::None` keeps every
    /// defect fail-closed (historical default).
    pub normalize_profile: NormalizeProfile,
    /// Skip inputs that fail instead of aborting the whole build. Each
    /// skipped file is logged and recorded in `build_failures` in the index —
    /// intended for mixed target/catalog input sets where auxiliary isomer
    /// evaluations carry defects that cannot be normalized.
    pub continue_on_error: bool,
    /// Opt-in high-energy splice (USESPALLATION parity): a user-supplied residual-production table that
    /// replaces or extends the rows in every group at and above the splice energy. `None` leaves the library
    /// and its index byte-identical to a build without the option.
    pub spallation: Option<SpallationSplice>,
}

/// One target's entry in the activation-library index: its source file, source SHA-256 and ENDF MAT.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TargetIndex {
    pub file: String,
    pub source_sha256: String,
    pub mat: i32,
    pub za: i32,
    pub liso: i32,
    #[serde(default)]
    pub lis: i32,
    #[serde(default)]
    pub elis_eV: f64,
    pub awr: f64,
    pub evaluation_temperature_K: f64,
    pub n_mf2: usize,
    pub n_mf3: usize,
    pub n_mf6: usize,
    pub n_mf8: usize,
    pub n_mf9: usize,
    pub n_mf10: usize,
    pub n_rows: usize,
    #[serde(default)]
    pub state_mappings: Vec<StateMapping>,
    pub ledger: Vec<String>,
}

/// How one reaction product's ENDF state label (`LFS`) maps onto a decay `LISO` ordinal, with the Q values
/// and excitation energies (eV) behind the mapping.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StateMapping {
    pub mt: i32,
    pub zap: i32,
    pub lmf: i32,
    pub raw_lfs: i32,
    pub elfs_eV: Option<f64>,
    pub qm_eV: Option<f64>,
    pub qi_eV: Option<f64>,
    pub qm_minus_qi_eV: Option<f64>,
    pub mapping_excitation_eV: Option<f64>,
    pub canonical_liso: Option<i32>,
    #[serde(default)]
    pub decay_liso: Option<i32>,
    pub catalog_lis: Option<i32>,
    pub catalog_elis_eV: Option<f64>,
    pub catalog_file: Option<String>,
    pub catalog_source_sha256: Option<String>,
    pub catalog_evaluations: Option<usize>,
    pub tolerance_eV: Option<f64>,
    pub excitation_delta_eV: Option<f64>,
    pub decision: String,
}

#[derive(Clone, Debug, Serialize)]
struct CanonicalOptions {
    grid_density: f64,
    normalize_profile: &'static str,
}

#[derive(Clone, Debug, Serialize)]
struct BuildIndex {
    schema: &'static str,
    format: String,
    projectile: String,
    temperature_K: f64,
    groups: String,
    group_boundary_sha256: String,
    weighting: &'static str,
    builder_fingerprint: String,
    /// P25: declares which emission rules produced the rows. Absent in
    /// pre-repair artifacts; the scorer uses it to select the matching
    /// inelastic reconstruction.
    emission_model: &'static str,
    decay_state_table_sha256: Option<String>,
    decay_fallback_state_table_sha256: Option<String>,
    options: CanonicalOptions,
    state_catalog: Vec<CatalogState>,
    targets: Vec<TargetIndex>,
    /// Inputs skipped under `--continue-on-error`, each carrying its error.
    #[serde(default)]
    build_failures: Vec<String>,
    /// D6c: emitted product states versus the built target set — the
    /// population-leak surface for secondary activation.
    product_coverage: serde_json::Value,
    /// Present only when a spallation table was spliced in: table identity, effective splice energy and the
    /// rows replaced or added per target.
    #[serde(skip_serializing_if = "Option::is_none")]
    spallation: Option<serde_json::Value>,
    n_rows: usize,
    columns: &'static str,
    sha256_npz: String,
}

/// What a library build reports: output and index paths, projectile, counts and the SHA-256 of the written
/// `.npz`.
#[derive(Clone, Debug)]
pub struct BuildSummary {
    pub output: PathBuf,
    pub index: PathBuf,
    pub projectile: Projectile,
    pub targets: usize,
    pub rows: usize,
    pub cache_hits: usize,
    pub sha256_npz: String,
    pub builder_fingerprint: String,
    /// Library rows a spallation splice left untouched although they are nonzero at or above the
    /// splice energy (zero without a splice).
    pub spliced_rows_untouched_nonzero: usize,
}

#[derive(Clone, Debug)]
struct BuiltRow {
    mt: i32,
    zap: i32,
    lfs: i32,
    lmf: i32,
    sigma: Vec<f64>,
    raw_state: Option<RawProductState>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
struct RawProductState {
    raw_lfs: i32,
    elfs_eV: Option<f64>,
    qm_eV: Option<f64>,
    qi_eV: Option<f64>,
}

#[derive(Clone, Debug)]
struct BuiltTarget {
    index: TargetIndex,
    rows: Vec<BuiltRow>,
}

#[derive(Clone, Copy)]
struct EvaluationBuildSettings<'a> {
    groups: &'a GroupStructure,
    temperature_K: f64,
    grid_density: f64,
    strict_states: bool,
    /// Emitted-state sums exceeding the runtime total are scaled to it
    /// per group and ledgered (`state_sum_normalized`), regardless of
    /// envelope. Off unless a normalization profile opts in; strict
    /// states still overrides.
    normalize_state_sums: bool,
    /// TENDL orphan tolerance: product sections (MF=6/8/9) or MF=8 product
    /// descriptors whose MT carries no cross-section or emitted-state data
    /// cannot produce rows — ledgered rather than fatal.
    drop_orphan_sections: bool,
}

#[derive(Clone, Debug)]
struct BuiltSource {
    format: LibraryFormat,
    projectile: Projectile,
    targets: Vec<BuiltTarget>,
    from_cache: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CacheIndex {
    schema: String,
    key: String,
    source_sha256: String,
    format: String,
    projectile: String,
    npz_sha256: String,
    targets: Vec<TargetIndex>,
    target_float_bits: Vec<[u64; 3]>,
    raw_product_states: Vec<Option<RawProductState>>,
}

#[derive(Deserialize)]
struct MtProductJson {
    table: BTreeMap<String, [i32; 2]>,
}

fn mt_products() -> Result<BTreeMap<i32, (i32, i32)>, String> {
    let raw: MtProductJson = serde_json::from_str(include_str!("../data/mt_products.json"))
        .map_err(|error| format!("invalid vendored MT product table: {error}"))?;
    raw.table
        .into_iter()
        .map(|(mt, delta)| {
            Ok((
                mt.parse::<i32>()
                    .map_err(|_| format!("invalid MT product key '{mt}'"))?,
                (delta[0], delta[1]),
            ))
        })
        .collect()
}

/// Hash of the builder's embedded source, computed once per process; it keys the build caches.
pub fn builder_fingerprint() -> String {
    // ~0.5 MB of embedded source: hash it once per process, not once per input file.
    static FINGERPRINT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    FINGERPRINT
        .get_or_init(|| {
            let mut hash = Sha256::new();
            hash.update(b"ACTINV-RUST-BUILDER-v1\0");
            hash.update(include_bytes!("builder.rs"));
            hash.update(include_bytes!("builder/damage_tables.rs"));
            hash.update(include_bytes!("builder/evaluation.rs"));
            hash.update(include_bytes!("builder/inputs.rs"));
            hash.update(include_bytes!("builder/partial_audit.rs"));
            hash.update(include_bytes!("builder/shielding_tables.rs"));
            hash.update(include_bytes!("builder/source.rs"));
            hash.update(include_bytes!("builder/state_mapping.rs"));
            hash.update(include_bytes!("builder/tests.rs"));
            hash.update(include_bytes!("activation.rs"));
            hash.update(include_bytes!("endf.rs"));
            hash.update(include_bytes!("groups.rs"));
            hash.update(include_bytes!("doppler.rs"));
            hash.update(include_bytes!("resonance.rs"));
            hash.update(include_bytes!("resonance/legacy.rs"));
            hash.update(include_bytes!("resonance/model.rs"));
            hash.update(include_bytes!("resonance/parse.rs"));
            hash.update(include_bytes!("resonance/rml.rs"));
            hash.update(include_bytes!("resonance/special_functions.rs"));
            hash.update(include_bytes!("resonance/tests.rs"));
            hash.update(include_bytes!("resonance/unresolved.rs"));
            hash.update(include_bytes!("processing.rs"));
            hash.update(include_bytes!("processing/grids.rs"));
            hash.update(include_bytes!("processing/linearization.rs"));
            hash.update(include_bytes!("processing/lines.rs"));
            hash.update(include_bytes!("processing/tests.rs"));
            hash.update(include_bytes!("library.rs"));
            hash.update(include_bytes!("normalize.rs"));
            hash.update(include_bytes!("spallation.rs"));
            hash.update(include_bytes!("../data/mt_products.json"));
            format!("{:x}", hash.finalize())
        })
        .clone()
}

/// The SHA-256 of a file's bytes as a hex string.
pub fn sha256_file(path: impl AsRef<Path>) -> Result<String, String> {
    let path = path.as_ref();
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("cannot open {} for hashing: {error}", path.display()))?;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 1024 * 1024];
    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|error| format!("cannot hash {}: {error}", path.display()))?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

/// The index file path that goes with an activation-library output `.npz`; errors when the output does not
/// end in `.npz`.
pub fn index_path(output: impl AsRef<Path>) -> Result<PathBuf, String> {
    let output = output.as_ref();
    if output.extension().and_then(OsStr::to_str) != Some("npz") {
        return Err("activation-library output must end in .npz".into());
    }
    let stem = output
        .file_stem()
        .and_then(OsStr::to_str)
        .ok_or("activation-library output needs a UTF-8 filename")?;
    Ok(output.with_file_name(format!("{stem}_index.json")))
}

fn duplicate_target_error(previous: &TargetIndex, current: &TargetIndex) -> String {
    format!(
        "duplicate target ZA={}/LISO={} in files '{}' and '{}'",
        current.za, current.liso, previous.file, current.file
    )
}

pub(crate) fn write_json_atomic(path: &Path, value: &impl Serialize) -> Result<(), String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT_JSON_TEMPORARY: AtomicU64 = AtomicU64::new(0);
    let text = serde_json::to_string_pretty(value)
        .map_err(|error| format!("cannot serialize library index: {error}"))?;
    let nonce = NEXT_JSON_TEMPORARY.fetch_add(1, Ordering::Relaxed);
    let temporary = path.with_file_name(format!(
        ".{}.{}.{nonce}.tmp",
        path.file_name().and_then(OsStr::to_str).unwrap_or("index"),
        std::process::id()
    ));
    let result = (|| {
        {
            // Scoped so the file is closed before the rename.
            let mut file = std::fs::File::create(&temporary)
                .map_err(|error| format!("cannot write {}: {error}", temporary.display()))?;
            file.write_all(format!("{text}\n").as_bytes())
                .and_then(|()| file.sync_all())
                .map_err(|error| format!("cannot write {}: {error}", temporary.display()))?;
        }
        std::fs::rename(&temporary, path)
            .map_err(|error| format!("cannot publish {}: {error}", path.display()))?;
        // Persist the rename itself, as write_npz does.
        crate::library::sync_parent_directory(path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

/// Build and atomically publish a deterministic activation-library NPZ and canonical index.
pub fn build_library(
    input: impl AsRef<Path>,
    output: impl AsRef<Path>,
    options: &BuildOptions,
) -> Result<BuildSummary, String> {
    validate_options(options)?;
    let input = input.as_ref();
    let output = output.as_ref();
    let index_path = index_path(output)?;
    let files = discover_inputs(input, Some(output))?;
    if let Some(cache) = &options.cache {
        if input.is_dir() && cache.starts_with(input) {
            return Err("checkpoint cache must be outside the input directory".into());
        }
        match std::fs::symlink_metadata(cache) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(format!(
                    "checkpoint cache {} is not a real directory",
                    cache.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir_all(cache).map_err(|error| {
                    format!(
                        "cannot create checkpoint cache {}: {error}",
                        cache.display()
                    )
                })?;
            }
            Err(error) => {
                return Err(format!(
                    "cannot inspect checkpoint cache {}: {error}",
                    cache.display()
                ));
            }
        }
    }
    let products_by_mt = mt_products()?;
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(options.workers)
        .build()
        .map_err(|error| format!("cannot create builder worker pool: {error}"))?;
    let mut build_failures: Vec<String> = Vec::new();
    let mut sources: Vec<BuiltSource> = {
        let results: Vec<Result<BuiltSource, String>> = pool.install(|| {
            files
                .par_iter()
                .map(|path| {
                    build_source(path, options, &products_by_mt)
                        .map_err(|error| format!("{}: {error}", path.display()))
                })
                .collect()
        });
        let mut ok = Vec::new();
        for result in results {
            match result {
                Ok(source) => ok.push(source),
                Err(error) if options.continue_on_error => {
                    eprintln!("skipping failed input: {error}");
                    build_failures.push(error);
                }
                Err(error) => return Err(error),
            }
        }
        ok
    };
    let projectile = sources
        .first()
        .ok_or("activation-library build produced no sources")?
        .projectile;
    let format = sources[0].format;
    if sources.iter().any(|source| source.projectile != projectile) {
        return Err("input directory contains mixed projectile evaluations".into());
    }
    if sources.iter().any(|source| source.format != format) {
        return Err("input directory contains mixed TENDL/EAF evaluations".into());
    }
    if options.decay_fallback_path.is_some() && options.decay_path.is_none() {
        return Err("decay_fallback requires --decay to name the primary sublibrary".into());
    }
    let decay_states = options
        .decay_path
        .as_ref()
        .map(|path| -> Result<_, String> {
            let text = std::fs::read_to_string(path).map_err(|error| {
                format!("cannot read decay sublibrary {}: {error}", path.display())
            })?;
            let fallback = options
                .decay_fallback_path
                .as_ref()
                .map(|fallback_path| -> Result<_, String> {
                    let text = std::fs::read_to_string(fallback_path).map_err(|error| {
                        format!(
                            "cannot read fallback decay sublibrary {}: {error}",
                            fallback_path.display()
                        )
                    })?;
                    decay::state_table(&text)
                })
                .transpose()?;
            Ok(DecayStateTables {
                primary: decay::state_table(&text)?,
                fallback,
            })
        })
        .transpose()?;
    let state_catalog = if format == LibraryFormat::Tendl {
        let catalog = build_state_catalog(&sources)?;
        for source in &mut sources {
            for target in &mut source.targets {
                map_product_states(target, &catalog, decay_states.as_ref())?;
            }
        }
        Some(catalog)
    } else {
        None
    };
    let cache_hits = sources.iter().filter(|source| source.from_cache).count();
    if projectile != Projectile::Neutron && options.temperature_K != 0.0 {
        return Err(format!("{} libraries require 0 K", projectile.name()));
    }
    check_fispact_structure(&options.groups, projectile, "libraries")?;

    let mut targets = Vec::new();
    let mut seen_targets = BTreeMap::new();
    let mut rows = Vec::new();
    let mut sig = Vec::new();
    for source in sources {
        for target in source.targets {
            let identity = (target.index.za, target.index.liso);
            if let Some(previous) = seen_targets.insert(identity, targets.len()) {
                return Err(duplicate_target_error(&targets[previous], &target.index));
            }
            let target_number = targets.len();
            for row in target.rows {
                rows.push(Row {
                    target: target_number,
                    mt: row.mt,
                    zap: row.zap,
                    lfs: row.lfs,
                    lmf: row.lmf,
                });
                sig.extend(row.sigma);
            }
            targets.push(target.index);
        }
    }
    let mut library = Library {
        rows,
        sig,
        ngroups: options.groups.groups(),
        bounds: options.groups.boundaries_ev.clone(),
    };
    let mut spliced_untouched = 0;
    let spallation = match &options.spallation {
        Some(splice) => {
            let keys: Vec<(i32, i32)> = targets.iter().map(|t| (t.za, t.liso)).collect();
            let report = splice
                .table
                .apply(&mut library, &keys, projectile, splice.splice_ev)?;
            for spliced in &report.targets {
                let target = &mut targets[spliced.target];
                target.n_rows += spliced.rows_added;
                target.ledger.push(format!(
                    "spallation splice at {:.6e} eV: {} row(s) replaced, {} row(s) added from {}",
                    report.effective_splice_eV,
                    spliced.rows_replaced,
                    spliced.rows_added,
                    splice.source_sha256
                ));
                let untouched = report
                    .untouched_nonzero_rows
                    .iter()
                    .filter(|row| (row.za, row.liso) == (spliced.za, spliced.liso))
                    .count();
                if untouched > 0 {
                    target.ledger.push(format!(
                        "spallation splice left {untouched} row(s) untouched that are nonzero at or above the splice; a production row of a channel the table also supplies is counted twice"
                    ));
                }
            }
            spliced_untouched = report.untouched_nonzero_rows.len();
            Some(report.provenance(splice))
        }
        None => None,
    };
    library.validate()?;
    write_npz(output, &library)?;
    let npz_hash = sha256_file(output)?;
    let fingerprint = builder_fingerprint();
    // D6c coverage audit: every emitted product state (zap, emitted-lfs)
    // is checked against the built target set. A product without a
    // matching target decays inside the chain but cannot feed secondary
    // activation — the missing-target set is the inventory-leak surface.
    let product_coverage = product_coverage_audit(&library.rows, &targets);
    let index = BuildIndex {
        schema: if format == LibraryFormat::Tendl {
            "actinv-library-index-2"
        } else {
            "actinv-library-index-1"
        },
        format: format.name().into(),
        projectile: projectile.name().into(),
        temperature_K: options.temperature_K,
        groups: options.groups.name.clone(),
        group_boundary_sha256: options.groups.hash(),
        weighting: "flat-lethargy",
        builder_fingerprint: fingerprint.clone(),
        emission_model: "p25-amendment-b",
        decay_state_table_sha256: options.decay_path.as_ref().map(sha256_file).transpose()?,
        decay_fallback_state_table_sha256: options
            .decay_fallback_path
            .as_ref()
            .map(sha256_file)
            .transpose()?,
        options: CanonicalOptions {
            grid_density: options.grid_density,
            normalize_profile: options.normalize_profile.name(),
        },
        state_catalog: state_catalog
            .into_iter()
            .flat_map(BTreeMap::into_values)
            .flatten()
            .collect(),
        targets,
        build_failures,
        product_coverage,
        spallation,
        n_rows: library.rows.len(),
        columns: "rows: (target, MT, ZAP, LFS, LMF)",
        sha256_npz: npz_hash.clone(),
    };
    if let Err(error) = write_json_atomic(&index_path, &index) {
        let _ = std::fs::remove_file(output);
        return Err(error);
    }
    Ok(BuildSummary {
        output: output.to_path_buf(),
        index: index_path,
        projectile,
        targets: index.targets.len(),
        rows: library.rows.len(),
        cache_hits,
        sha256_npz: npz_hash,
        builder_fingerprint: fingerprint,
        spliced_rows_untouched_nonzero: spliced_untouched,
    })
}
