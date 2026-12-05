#![allow(non_snake_case)] // JSON wire names carry their physical units.
//! Deterministic, bounded-memory independent-cell activation runner.

mod records;
mod resume;
mod selection;
mod solve;
mod spec;
#[cfg(test)]
mod tests;

pub use self::records::{MeshSummary, RebinLedger};
pub use self::spec::MeshSpec;

use self::records::{
    write_record, CanonicalFluxCertificate, MeshCertificate, MeshFooter, MeshHeader, MeshTotals,
};
use self::resume::{read_prefix_result, resume_scan};
use self::solve::{cell_record, flux_signature, hex32, material_sha256, solve_cells};
use crate::flux::{atomic_output, rebin_equal_lethargy, sha256_file, FluxStream, RebinResult};
use crate::run::{PreparedRun, RunResult};
use crate::spec::{Material, Projectile};
use rayon::prelude::*;
use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const MESH_RESULT_SCHEMA: &str = "actinv-mesh-result-1";
const GROUPING_CACHE_CAP: usize = 256;
/// The memo is bounded by payload bytes as well as entry count so its
/// footprint stays bounded independently of cell count and record size.
const GROUPING_CACHE_BYTES: usize = 512 << 20;

fn relative_difference(left: f64, right: f64) -> f64 {
    (left - right).abs() / left.abs().max(right.abs()).max(f64::MIN_POSITIVE)
}

fn result_without_timing(result: RunResult) -> Result<serde_json::Value, String> {
    let mut value = serde_json::to_value(result).map_err(|error| error.to_string())?;
    value
        .as_object_mut()
        .ok_or("ordinary solver result did not serialize as an object")?
        .remove("ms");
    Ok(value)
}

fn resolved_path(path: &Path) -> Result<PathBuf, String> {
    if path.exists() {
        return std::fs::canonicalize(path)
            .map_err(|error| format!("cannot resolve {}: {error}", path.display()));
    }
    let name = path
        .file_name()
        .ok_or_else(|| format!("output path {} has no file name", path.display()))?;
    let parent = path
        .parent()
        .filter(|value| !value.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let resolved_parent = std::fs::canonicalize(parent).map_err(|error| {
        format!(
            "cannot resolve output directory {}: {error}",
            parent.display()
        )
    })?;
    Ok(resolved_parent.join(name))
}

/// Process peak RSS on Linux, in bytes. `None` on platforms without
/// `/proc/self/status` — the memory guard then simply never fires.
fn peak_rss_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            let text = rest.trim().strip_suffix("kB")?.trim();
            return text.parse::<u64>().ok().map(|kib| kib * 1024);
        }
    }
    None
}

/// How a first-occurrence signature in this chunk resolves.
enum Pending {
    /// Solved in this chunk; value is the index into `input_cells`.
    Solve(usize),
    /// Solved by an earlier interrupted run; value is the cell ordinal whose
    /// result can be re-read from the resumable prefix.
    Prefix(u64),
}

#[allow(clippy::too_many_arguments)]
fn write_mesh_body(
    spec: &MeshSpec,
    prepared: &PreparedRun,
    pool: &rayon::ThreadPool,
    mut stream: FluxStream,
    source_groups: &[f64],
    activation_boundaries: &[f64],
    canonical_hash: &str,
    resume_skip: u64,
    expected_cells: u64,
    prefix_pruned: &[u64],
    mut prefix_reader: Option<(&mut File, &[u64])>,
    output: &mut BufWriter<File>,
    started: &std::time::Instant,
) -> Result<(f64, f64), String> {
    let mut totals = MeshTotals::default();
    let mut cells_reused = 0u64;
    // Signature memo: at most GROUPING_CACHE_CAP distinct results and
    // GROUPING_CACHE_BYTES of payload, so memory stays bounded independently
    // of cell count and per-record size.
    let mut memo: HashMap<[u8; 32], (String, usize)> = HashMap::new();
    let mut memo_bytes = 0usize;
    let flux_channel = spec
        .uncertainty
        .as_ref()
        .is_some_and(|options| options.channels.iter().any(|channel| channel == "flux"));
    loop {
        let input_cells = stream.read_chunk(spec.chunk_cells)?;
        if input_cells.is_empty() {
            break;
        }
        let rebinned: Vec<RebinResult> = pool.install(|| {
            input_cells
                .par_iter()
                .map(|cell| {
                    rebin_equal_lethargy(source_groups, &cell.flux_per_group, activation_boundaries)
                        .map_err(|error| format!("cell '{}': {error}", cell.id))
                })
                .collect::<Result<_, String>>()
        })?;
        let cell_materials: Vec<&Material> = input_cells
            .iter()
            .map(|cell| {
                spec.materials
                    .as_ref()
                    .and_then(|m| m.get(&cell.id))
                    .unwrap_or(&spec.material)
            })
            .collect();
        let cell_material_sha: Vec<[u8; 32]> =
            cell_materials.iter().map(|m| material_sha256(m)).collect();
        let signatures: Vec<[u8; 32]> = rebinned
            .iter()
            .zip(input_cells.iter())
            .zip(cell_material_sha.iter())
            .map(|((value, cell), sha)| {
                // Errors join the signature only when the flux channel consumes them, so
                // memoization without the channel is exactly the pre-P93 behavior.
                let errors = cell.relative_error.as_deref().filter(|_| flux_channel);
                flux_signature(&value.flux_per_group, errors, sha)
            })
            .collect();
        let mut pending: HashMap<[u8; 32], Pending> = HashMap::new();
        let mut to_solve: Vec<usize> = Vec::new();
        let mut resolved: Vec<Option<(String, usize)>> =
            (0..input_cells.len()).map(|_| None).collect();
        // In-chunk repeats: cell index -> first-occurrence chunk index.
        let mut deferred: Vec<(usize, usize)> = Vec::new();
        for (index, cell) in input_cells.iter().enumerate() {
            let signature = signatures[index];
            let skipped = cell.ordinal < resume_skip;
            if spec.group_workloads {
                if let Some(entry) = pending.get(&signature) {
                    match *entry {
                        Pending::Solve(first) => {
                            if !skipped {
                                deferred.push((index, first));
                            }
                        }
                        Pending::Prefix(ordinal) => {
                            if !skipped {
                                let (file, offsets) = prefix_reader
                                    .as_mut()
                                    .map(|(file, offsets)| (&mut **file, *offsets))
                                    .ok_or("resumable prefix reader unavailable")?;
                                let pruned = *prefix_pruned
                                    .get(ordinal as usize)
                                    .ok_or("resumable prefix lacks a pruned-state record")?
                                    as usize;
                                resolved[index] =
                                    Some((read_prefix_result(file, offsets, ordinal)?, pruned));
                            }
                        }
                    }
                    cells_reused += 1;
                    continue;
                }
                if let Some(stored) = memo.get(&signature) {
                    if !skipped {
                        resolved[index] = Some(stored.clone());
                    }
                    cells_reused += 1;
                    continue;
                }
            }
            // First occurrence of this signature in the stream.
            if skipped {
                if spec.group_workloads && memo.len() < GROUPING_CACHE_CAP {
                    let (file, offsets) = prefix_reader
                        .as_mut()
                        .map(|(file, offsets)| (&mut **file, *offsets))
                        .ok_or("resumable prefix reader unavailable")?;
                    let text = read_prefix_result(file, offsets, cell.ordinal)?;
                    let pruned = *prefix_pruned
                        .get(cell.ordinal as usize)
                        .ok_or("resumable prefix lacks a pruned-state record")?
                        as usize;
                    if memo_bytes + text.len() <= GROUPING_CACHE_BYTES {
                        memo_bytes += text.len();
                        memo.insert(signature, (text, pruned));
                    }
                }
                pending.insert(signature, Pending::Prefix(cell.ordinal));
                continue;
            }
            pending.insert(signature, Pending::Solve(index));
            to_solve.push(index);
        }
        // Mixture self-shielding: plan each distinct material once before its cells solve in parallel.
        let mut warmed = BTreeSet::new();
        for &index in &to_solve {
            if warmed.insert(cell_material_sha[index]) {
                pool.install(|| {
                    prepared.warm_mixture_plan(
                        cell_materials[index],
                        spec.options.require_shielding_complete,
                    )
                });
            }
        }
        let solved = solve_cells(
            spec,
            prepared,
            pool,
            source_groups,
            activation_boundaries,
            &rebinned,
            &cell_materials,
            &input_cells,
            &to_solve,
        );
        for (result, &index) in solved.into_iter().zip(to_solve.iter()) {
            let (text, pruned) = result?;
            if spec.group_workloads
                && memo.len() < GROUPING_CACHE_CAP
                && memo_bytes + text.len() <= GROUPING_CACHE_BYTES
            {
                memo_bytes += text.len();
                memo.insert(signatures[index], (text.clone(), pruned));
            }
            resolved[index] = Some((text, pruned));
        }
        for (index, first) in deferred {
            resolved[index] = resolved[first].clone();
        }
        for (index, cell) in input_cells.iter().enumerate() {
            let ledger = RebinLedger::from_result(&rebinned[index]);
            if cell.ordinal < resume_skip {
                // Completed in an earlier partial run: still feeds the
                // footer's flux and pruned-state closure.
                let pruned = *prefix_pruned
                    .get(cell.ordinal as usize)
                    .ok_or("resumable prefix lacks a pruned-state record")?;
                totals.add(&ledger, pruned as usize);
                continue;
            }
            let (text, pruned) = resolved[index]
                .take()
                .expect("every unsolved cell resolves to a result string");
            let result = serde_json::value::RawValue::from_string(text)
                .map_err(|error| format!("cell '{}': {error}", cell.id))?;
            let record = cell_record(
                cell,
                &rebinned[index],
                result,
                hex32(&cell_material_sha[index]),
            );
            totals.add(&ledger, pruned);
            write_record(output, &record)?;
        }
        output.flush().map_err(|error| error.to_string())?;
        if let Some(limit) = spec.memory_limit_bytes {
            if let Some(peak) = peak_rss_bytes() {
                if peak > limit {
                    return Err(format!(
                        "memory_limit_bytes exceeded: peak RSS {peak} bytes > limit {limit} bytes{}",
                        if spec.resume {
                            ""
                        } else {
                            "; completed cells are kept only with \"resume\": true"
                        }
                    ));
                }
            }
        }
    }
    let source_footer = stream.finish()?;
    if totals.cells != expected_cells {
        return Err(format!(
            "mesh processed {} cells; canonical header declares {}",
            totals.cells, expected_cells
        ));
    }
    if relative_difference(totals.source.total(), source_footer.flux_sum_over_cells) > 1e-12 {
        return Err("mesh source totals do not close the canonical footer".into());
    }
    let final_hash = sha256_file(&spec.flux.path)?;
    if final_hash != canonical_hash {
        return Err(format!(
            "canonical flux changed during mesh execution: {}",
            spec.flux.path
        ));
    }
    let wall_time_s = started.elapsed().as_secs_f64();
    let cells_per_s = totals.cells as f64 / wall_time_s.max(f64::MIN_POSITIVE);
    let footer = MeshFooter {
        record: "footer",
        cell_count: totals.cells,
        source_flux_sum_over_cells: totals.source.total(),
        destination_flux_sum_over_cells: totals.destination.total(),
        underflow_sum_over_cells: totals.underflow.total(),
        overflow_sum_over_cells: totals.overflow.total(),
        max_rebin_relative_closure: totals.max_closure,
        min_pruned_states: totals.min_pruned.unwrap_or(0),
        max_pruned_states: totals.max_pruned,
        cells_served_from_reuse: cells_reused,
        wall_time_s,
        cells_per_s,
    };
    write_record(output, &footer)?;
    output.flush().map_err(|error| error.to_string())?;
    Ok((wall_time_s, cells_per_s))
}

/// Execute independent activation solves for every cell in a completed canonical flux file.
pub fn run_mesh(spec: &MeshSpec, output: impl AsRef<Path>) -> Result<MeshSummary, String> {
    spec.validate()?;
    let started = std::time::Instant::now();
    let output = output.as_ref();
    if resolved_path(Path::new(&spec.flux.path))? == resolved_path(output)? {
        return Err("mesh output must not overwrite its canonical flux input".into());
    }

    let canonical_hash = sha256_file(&spec.flux.path)?;
    if !canonical_hash.eq_ignore_ascii_case(&spec.flux.sha256) {
        return Err(format!(
            "SHA-256 mismatch for {}: declared {}, computed {}",
            spec.flux.path, spec.flux.sha256, canonical_hash
        ));
    }

    let stream = FluxStream::open(&spec.flux.path)?;
    let source_header = stream.header.clone();
    let expected_flux_units = if spec.projectile.is_neutron() {
        "n cm^-2 s^-1"
    } else {
        "particles cm^-2 s^-1"
    };
    if source_header.flux_units != expected_flux_units {
        return Err(format!(
            "canonical flux units '{}' do not match {} projectile; expected '{expected_flux_units}'",
            source_header.flux_units,
            spec.projectile.name()
        ));
    }
    // P94: the unit string only separates neutron from every other projectile, so the particle
    // label decides between them. `import-flux openmc` writes `source.metadata.particle` only
    // for a photon tally. A gamma run needs that label; a file carrying it serves only gamma.
    // Unlabelled `particles` files keep their pre-P94 meaning for proton, deuteron and alpha.
    let particle_label = source_header
        .source
        .metadata
        .get("particle")
        .and_then(serde_json::Value::as_str);
    let label_matches = match spec.projectile {
        Projectile::Gamma => particle_label == Some("photon"),
        _ => particle_label.is_none(),
    };
    if !label_matches {
        return Err(format!(
            "canonical flux particle label {} does not match {} projectile",
            particle_label.map_or_else(|| "(none)".to_string(), |label| format!("'{label}'")),
            spec.projectile.name()
        ));
    }
    let prepared = PreparedRun::prepare_inputs_with_extensions(
        &spec.library,
        &spec.decay,
        &spec.photon,
        &spec.fission_yields,
        spec.projectile,
        spec.options.temperature_K,
        spec.uncertainty.as_ref(),
        spec.radiological.as_ref(),
        spec.damage.as_ref(),
        spec.self_shielding.as_ref(),
        spec.options.gas,
    )?;
    let activation_boundaries = prepared.library_boundaries_eV().to_vec();
    if activation_boundaries.len() != prepared.library_groups() + 1 {
        return Err("activation library group boundaries are inconsistent".into());
    }
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(spec.threads)
        .build()
        .map_err(|error| format!("cannot create mesh worker pool: {error}"))?;

    let header = MeshHeader {
        record: "header",
        schema: MESH_RESULT_SCHEMA,
        spec_title: spec.title.clone(),
        cell_count: source_header.cell_count,
        spec_fingerprint_sha256: spec.fingerprint_sha256()?,
        projectile: (!spec.projectile.is_neutron()).then(|| spec.projectile.name().to_owned()),
        flux_units: expected_flux_units,
        source_energy_boundaries_eV: source_header.energy_boundaries_eV.clone(),
        activation_energy_boundaries_eV: activation_boundaries.clone(),
        geometry: source_header.geometry.clone(),
        certificate: MeshCertificate {
            solver: format!("actinv-core {}", env!("CARGO_PKG_VERSION")),
            projectile: (!spec.projectile.is_neutron()).then(|| spec.projectile.name().to_owned()),
            canonical_flux: CanonicalFluxCertificate {
                path: spec.flux.path.clone(),
                sha256_declared: spec.flux.sha256.clone(),
                sha256_computed: canonical_hash.clone(),
            },
            upstream_source: source_header.source.clone(),
        },
    };

    // The header's serialized bytes double as the resume identity: a resumed
    // run must reproduce them exactly (same spec fingerprint, flux hash and
    // grids).
    let mut header_bytes = serde_json::to_vec(&header).map_err(|error| error.to_string())?;
    header_bytes.push(b'\n');

    // In resume mode the output file is the checkpoint: existing complete
    // records stand, a truncated tail is dropped, and only unfinished cells
    // are re-solved. Otherwise output is written atomically as before.
    let mut resume_skip = 0u64;
    let mut resume_offset = 0u64;
    let mut prefix_pruned: Vec<u64> = Vec::new();
    let mut cell_offsets: Vec<u64> = Vec::new();
    if spec.resume && output.exists() {
        match resume_scan(output, &header_bytes)? {
            None => {
                return Ok(MeshSummary {
                    output: output.display().to_string(),
                    canonical_flux_sha256: canonical_hash,
                    cells: source_header.cell_count,
                    source_groups: source_header.energy_boundaries_eV.len() - 1,
                    activation_groups: activation_boundaries.len() - 1,
                    output_bytes: std::fs::metadata(output)
                        .map_err(|error| error.to_string())?
                        .len(),
                    wall_time_s: started.elapsed().as_secs_f64(),
                    cells_per_s: 0.0,
                });
            }
            Some(prefix) => {
                resume_offset = prefix.offset;
                resume_skip = prefix.cell_offsets.len() as u64;
                cell_offsets = prefix.cell_offsets;
                prefix_pruned = prefix.pruned_states;
            }
        }
    }

    let mut final_wall_time = 0.0;
    let mut final_rate = 0.0;
    if spec.resume {
        // Direct write: the output file itself is the checkpoint. The
        // validated prefix (header plus complete cell records) stands; a
        // truncated tail is cut at resume_offset and only the remaining
        // cells are solved and appended.
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(output)
            .map_err(|error| format!("cannot open {}: {error}", output.display()))?;
        // A separate open (not try_clone) is required: cloned handles share
        // one file offset, so prefix reads would move the writer's cursor.
        let mut prefix_file = File::open(output)
            .map_err(|error| format!("cannot re-open {}: {error}", output.display()))?;
        file.set_len(resume_offset)
            .map_err(|error| format!("cannot truncate {}: {error}", output.display()))?;
        let mut writer = BufWriter::new(file);
        writer
            .seek(SeekFrom::Start(resume_offset))
            .map_err(|error| error.to_string())?;
        if resume_offset == 0 {
            writer
                .write_all(&header_bytes)
                .map_err(|error| error.to_string())?;
        }
        let (wall, rate) = write_mesh_body(
            spec,
            &prepared,
            &pool,
            stream,
            &source_header.energy_boundaries_eV,
            &activation_boundaries,
            &canonical_hash,
            resume_skip,
            source_header.cell_count,
            &prefix_pruned,
            Some((&mut prefix_file, &cell_offsets)),
            &mut writer,
            &started,
        )?;
        writer.flush().map_err(|error| error.to_string())?;
        final_wall_time = wall;
        final_rate = rate;
    } else {
        atomic_output(output, |mut writer| {
            writer
                .write_all(&header_bytes)
                .map_err(|error| error.to_string())?;
            write_mesh_body(
                spec,
                &prepared,
                &pool,
                stream,
                &source_header.energy_boundaries_eV,
                &activation_boundaries,
                &canonical_hash,
                0,
                source_header.cell_count,
                &[],
                None,
                &mut writer,
                &started,
            )
            .map(|(wall, rate)| {
                final_wall_time = wall;
                final_rate = rate;
            })
        })?;
    }

    let output_bytes = std::fs::metadata(output)
        .map_err(|error| format!("cannot stat mesh result {}: {error}", output.display()))?
        .len();
    Ok(MeshSummary {
        output: output.display().to_string(),
        canonical_flux_sha256: canonical_hash,
        cells: source_header.cell_count,
        source_groups: source_header.energy_boundaries_eV.len() - 1,
        activation_groups: activation_boundaries.len() - 1,
        output_bytes,
        wall_time_s: final_wall_time,
        cells_per_s: final_rate,
    })
}
