#![allow(non_snake_case)] // eV and K suffixes are part of the wire vocabulary.
//! Native damage energy from ENDF-6 neutron evaluations (P154): `actinv build-damage --method kinematic`.
//!
//! The damage-energy production cross section is computed channel by channel on the 0 K pointwise grid the
//! activation-library builder reconstructs (resonances included for MT=2 and MT=102), from the recoil spectrum of
//! each channel:
//!
//! * elastic (MT=2) and discrete two-body levels (MT=51-90, 600-648, 650-698, 700-748, 750-798, 800-848) from
//!   MF=4 or MF=6 `LAW=2` angular distributions and the reaction Q value;
//! * single-particle continuum (MT=91, 649, 699, 749, 799, 849, and the lumped MT=103-107 when no level MTs exist)
//!   from MF=6 `LAW=1` Kalbach-Mann or Legendre distributions: the recoil follows from momentum conservation
//!   for each ejectile energy and angle;
//! * capture (MT=102): the incident-neutron momentum plus the photon recoil, or with `per-photon` each photon's
//!   recoil partitioned separately (NJOY HEATR's treatment of MF=6 photons).
//!
//! Recoil energy `T` becomes damage energy through the Lindhard partition in Robinson's fit
//! ([`crate::displacement::Partition`], NJOY HEATR `df`). Every other non-elastic channel with a cross section is
//! *uncovered*: its cross section and an upper bound on its damage energy are reported, never zero.
//!
//! # Quadrature and refinement
//!
//! At one incident energy the recoil energy is linear in the emission cosine, `T = c0 - c1 mu`, in every channel
//! (centre-of-mass or laboratory ejectile angle at fixed ejectile energy). The cosine integral therefore runs over
//! `[-1, mu_cut]` with `mu_cut` the exact cosine at which `T` falls to the displacement threshold, split at the
//! cosines where the damage energy reaches `E_d` and `2 E_d / 0.8` (the NRT breakpoints) and at tabulated angular
//! points, each piece integrated by Gauss-Legendre of order `max(8, NL/2 + 8)` (at most 40; 8 for Kalbach-Mann).
//! Ejectile-energy bins are integrated by three-point Gauss-Legendre. The incident-energy grid starts from the
//! channel's cross-section points, the group boundaries and the kinematic onset energies; each segment's midpoint
//! is then evaluated and the segment bisected while the lin-lin interpolant misses the midpoint by more than
//! [`REFINE_TOLERANCE`] of its magnitude (plus 1e-9 of the channel maximum), at most [`MAX_REFINE_PASSES`] passes.

use self::row::compute_row;
use crate::activation::{parse_evaluations, Projectile};
use crate::builder::{
    builder_fingerprint, check_fispact_structure, damage_nuclide_name, discover_inputs,
    inspect_projectile, sha256_file, write_json_atomic,
};
use crate::composition;
use crate::displacement::{arc_dpa_entry, standard_displacement_energy, ARC_DPA_CITATION};
use crate::endf_distributions::{parse_damage_endf, DamageEndf};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

mod channel_models;
mod channels;
mod kinematics;
mod numerics;
mod options;
mod row;
mod tabulation;
#[cfg(test)]
mod tests;
mod wire_format;

pub use self::numerics::Resp;
pub use self::options::{CapturePhotons, ContinuumRecoil, KinematicOptions};
pub use self::wire_format::{
    DamageTable2, Table2Arc, Table2ArcParameter, Table2Displacement, Table2Failed, Table2File,
    Table2Row, Table2Source,
};

/// Format tag of the Table-2 damage JSON.
pub const TABLE_FORMAT_2: &str = "actinv-damage-table-2";
/// Units tag of the Table-2 damage JSON: damage energy in barn eV per group.
pub const TABLE_UNITS_2: &str = "damage_energy_barn_eV_per_group";
/// Displacement energy of an element that has neither a `--displacement-energy` entry nor a row in
/// `STANDARD_DISPLACEMENT_ENERGIES` (eV).
pub const OTHERWISE_DISPLACEMENT_ENERGY_EV: f64 = 25.0;
/// Relative midpoint tolerance of the incident-energy grid refinement.
pub const REFINE_TOLERANCE: f64 = 1.0e-3;
/// Maximum number of incident-energy grid refinement passes.
pub const MAX_REFINE_PASSES: usize = 12;
const MAX_GRID_POINTS: usize = 4_000_000;

// ---------------------------------------------------------------------------------------------------------
// Table build
// ---------------------------------------------------------------------------------------------------------

/// What a kinematic damage-table build reports: target, uncovered, failed and cache counts, projectile,
/// output path and SHA-256.
#[derive(Debug)]
pub struct KinematicBuildSummary {
    pub targets: usize,
    pub uncovered_evaluations: usize,
    pub failed_evaluations: usize,
    pub cache_hits: usize,
    pub projectile: Projectile,
    pub output: PathBuf,
    pub sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct KinematicCacheEntry {
    targets: BTreeMap<String, Table2Row>,
    uncovered: Vec<String>,
}

fn kinematic_cache_key(
    source_sha256: &str,
    options: &KinematicOptions,
    projectile: Projectile,
) -> String {
    static CODE: OnceLock<String> = OnceLock::new();
    let code = CODE.get_or_init(|| {
        let mut hash = Sha256::new();
        hash.update(builder_fingerprint().as_bytes());
        hash.update(include_bytes!("damage_kinematic.rs"));
        hash.update(include_bytes!("damage_kinematic/channel_models.rs"));
        hash.update(include_bytes!("damage_kinematic/channels.rs"));
        hash.update(include_bytes!("damage_kinematic/kinematics.rs"));
        hash.update(include_bytes!("damage_kinematic/numerics.rs"));
        hash.update(include_bytes!("damage_kinematic/options.rs"));
        hash.update(include_bytes!("damage_kinematic/row.rs"));
        hash.update(include_bytes!("damage_kinematic/tabulation.rs"));
        hash.update(include_bytes!("damage_kinematic/tests.rs"));
        hash.update(include_bytes!("damage_kinematic/wire_format.rs"));
        hash.update(include_bytes!("displacement.rs"));
        hash.update(include_bytes!("endf_distributions.rs"));
        format!("{:x}", hash.finalize())
    });
    let mut hasher = Sha256::new();
    hasher.update(b"ACTINV-DAMAGE-KINEMATIC-v1\0");
    hasher.update(source_sha256.as_bytes());
    hasher.update(options.temperature_K.to_bits().to_le_bytes());
    hasher.update(options.groups.hash().as_bytes());
    hasher.update(projectile.name().as_bytes());
    hasher.update([0]);
    hasher.update(
        options
            .default_displacement_energy_eV
            .to_bits()
            .to_le_bytes(),
    );
    for (symbol, ed) in &options.displacement_energy_eV {
        hasher.update(symbol.as_bytes());
        hasher.update([0]);
        hasher.update(ed.to_bits().to_le_bytes());
    }
    hasher.update(options.capture_photons.name().as_bytes());
    hasher.update(options.continuum_recoil.name().as_bytes());
    hasher.update(options.grid_density.to_bits().to_le_bytes());
    hasher.update(code.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// The displacement energy of an element: the explicit entry, else the standard value of the element, else the
/// options' `default_displacement_energy_eV` (`OTHERWISE_DISPLACEMENT_ENERGY_EV` on the command line).
pub fn displacement_energy_for(options: &KinematicOptions, symbol: &str) -> f64 {
    options
        .displacement_energy_eV
        .get(symbol)
        .copied()
        .or_else(|| standard_displacement_energy(symbol))
        .unwrap_or(options.default_displacement_energy_eV)
}

fn kinematic_source(
    path: &Path,
    options: &KinematicOptions,
    projectile: Projectile,
) -> Result<(KinematicCacheEntry, Table2File, bool), String> {
    let before = sha256_file(path)?;
    let filename = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("input filename '{}' is not UTF-8", path.display()))?
        .to_owned();
    let provenance = Table2File {
        path: filename,
        sha256: before.clone(),
    };
    let checkpoint = options.cache.as_ref().map(|cache| {
        cache.join(format!(
            "{}.json",
            kinematic_cache_key(&before, options, projectile)
        ))
    });
    if let Some(checkpoint) = &checkpoint {
        if checkpoint.exists() {
            let entry: KinematicCacheEntry =
                serde_json::from_str(&std::fs::read_to_string(checkpoint).map_err(|error| {
                    format!(
                        "cannot read damage checkpoint {}: {error}",
                        checkpoint.display()
                    )
                })?)
                .map_err(|error| {
                    format!(
                        "cannot parse damage checkpoint {}: {error}",
                        checkpoint.display()
                    )
                })?;
            if sha256_file(path)? != before {
                return Err(format!(
                    "source {} changed while its damage checkpoint was validated",
                    path.display()
                ));
            }
            return Ok((entry, provenance, true));
        }
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {} as ENDF text: {error}", path.display()))?;
    let evaluations = parse_evaluations(&text, Some(projectile))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let distributions =
        parse_damage_endf(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut entry = KinematicCacheEntry {
        targets: BTreeMap::new(),
        uncovered: Vec::new(),
    };
    for evaluation in &evaluations {
        let metadata = &evaluation.metadata;
        let name = damage_nuclide_name(metadata.za, metadata.liso);
        let symbol = composition::symbol_of(metadata.za / 1000);
        let ed = displacement_energy_for(options, symbol);
        let arc = arc_dpa_entry(symbol).map(|entry| (entry.ed_eV, entry.b, entry.c));
        let empty = DamageEndf::default();
        let endf = distributions.get(&metadata.mat).unwrap_or(&empty);
        match compute_row(evaluation, endf, options, ed, arc)
            .map_err(|error| format!("{}: {error}", path.display()))?
        {
            Some(row) => {
                if entry.targets.insert(name.clone(), row).is_some() {
                    return Err(format!(
                        "{} declares two evaluations for {name}",
                        path.display()
                    ));
                }
            }
            None => entry.uncovered.push(name),
        }
    }
    if let Some(checkpoint) = &checkpoint {
        write_json_atomic(checkpoint, &entry)?;
    }
    Ok((entry, provenance, false))
}

fn failed_file_identity(path: &Path) -> Result<(String, String), String> {
    let file = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("input filename '{}' is not UTF-8", path.display()))?
        .to_owned();
    Ok((file, sha256_file(path)?))
}

/// Build and atomically publish an `actinv-damage-table-2` from a neutron evaluation directory or file.
pub fn build_damage_kinematic(
    input: impl AsRef<Path>,
    output: impl AsRef<Path>,
    options: &KinematicOptions,
) -> Result<KinematicBuildSummary, String> {
    let input = input.as_ref();
    let output = output.as_ref();
    options.groups.validate()?;
    if !options.temperature_K.is_finite() || options.temperature_K < 0.0 {
        return Err("damage temperature must be finite and nonnegative".into());
    }
    if !options.grid_density.is_finite()
        || options.grid_density <= 0.0
        || options.grid_density > crate::processing::MAX_GRID_DENSITY
    {
        return Err(format!(
            "grid density must be finite, positive and at most {}",
            crate::processing::MAX_GRID_DENSITY
        ));
    }
    let defaults_ok = |ed: f64| ed.is_finite() && ed > 0.0;
    if !defaults_ok(options.default_displacement_energy_eV)
        || options
            .displacement_energy_eV
            .iter()
            .any(|(symbol, ed)| composition::z_of(symbol).is_none() || !defaults_ok(*ed))
    {
        return Err(
            "displacement energies must be positive and keyed by element symbol".to_owned(),
        );
    }
    let files = discover_inputs(input, Some(output))?;
    if let Some(cache) = &options.cache {
        if input.is_dir() && cache.starts_with(input) {
            return Err("damage checkpoint cache must be outside the input directory".into());
        }
        std::fs::create_dir_all(cache).map_err(|error| {
            format!(
                "cannot create damage checkpoint cache {}: {error}",
                cache.display()
            )
        })?;
    }
    let projectile = match options.projectile {
        Some(projectile) => projectile,
        None => inspect_projectile(input)?,
    };
    if !projectile.is_neutron() {
        return Err(format!(
            "--method kinematic is available for neutron evaluations only, not {}",
            projectile.name()
        ));
    }
    check_fispact_structure(&options.groups, projectile, "damage tables")?;
    let mut targets: BTreeMap<String, Table2Row> = BTreeMap::new();
    let mut target_files: BTreeMap<String, String> = BTreeMap::new();
    let mut provenance = Vec::new();
    let mut uncovered = Vec::new();
    let mut cache_hits = 0usize;
    let mut failed = Vec::new();
    for path in &files {
        let (entry, file_provenance, hit) = match kinematic_source(path, options, projectile) {
            Ok(result) => result,
            Err(error) if options.continue_on_error => {
                let (file, sha256) = failed_file_identity(path)?;
                provenance.push(Table2File {
                    path: file.clone(),
                    sha256: sha256.clone(),
                });
                failed.push(Table2Failed {
                    file,
                    sha256,
                    error,
                });
                continue;
            }
            Err(error) => return Err(format!("{}: {error}", path.display())),
        };
        cache_hits += usize::from(hit);
        provenance.push(file_provenance);
        for (name, row) in entry.targets {
            if let Some(previous) = target_files.get(&name) {
                return Err(format!(
                    "duplicate damage target {name} in '{previous}' and '{}'",
                    path.display()
                ));
            }
            target_files.insert(name.clone(), path.display().to_string());
            targets.insert(name, row);
        }
        uncovered.extend(entry.uncovered);
    }
    failed.sort_by(|a, b| a.file.cmp(&b.file));
    let mut displacement_energy_eV = BTreeMap::new();
    let mut parameters = BTreeMap::new();
    for name in targets.keys() {
        let symbol: String = name.chars().take_while(char::is_ascii_alphabetic).collect();
        displacement_energy_eV.insert(symbol.clone(), displacement_energy_for(options, &symbol));
        if let Some(entry) = arc_dpa_entry(&symbol) {
            parameters.insert(
                symbol,
                Table2ArcParameter {
                    b: entry.b,
                    c: entry.c,
                    reference_displacement_energy_eV: entry.ed_eV,
                },
            );
        }
    }
    let input_label = input
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("evaluations")
        .to_owned();
    let table = DamageTable2 {
        format: TABLE_FORMAT_2.into(),
        source: Table2Source {
            citation: "ENDF-6 neutron evaluations: damage energy and displacement cross sections computed channel by channel from the evaluated cross sections, angular and energy-angle distributions by actinv build-damage --method kinematic (Lindhard partition in Robinson's fit; exact NRT; arc-dpa)".into(),
            edition: input_label,
            url: input.display().to_string(),
        },
        projectile: projectile.name().into(),
        group_structure: options.groups.name.clone(),
        boundaries_eV: options.groups.boundaries_ev.clone(),
        units: TABLE_UNITS_2.into(),
        temperature_K: Some(options.temperature_K),
        method: "kinematic".into(),
        files: provenance,
        uncovered,
        failed,
        displacement: Table2Displacement {
            displacement_energy_eV,
            arc_dpa: Table2Arc {
                citation: ARC_DPA_CITATION.into(),
                parameters,
            },
        },
        model: serde_json::json!({
            "partition": "Lindhard partition in Robinson's fit as NJOY HEATR df; zero for recoil energy below E_d",
            "lattice": "the target nuclide (Z, AWR); recoil Z and A are those of the residual nucleus",
            "nrt": "0 below E_d, 1 up to 2 E_d / 0.8, 0.8 T_d / (2 E_d) above",
            "arc_dpa": "N_NRT * xi, xi = (1 - c) / (2 E_d / 0.8)^b * T_d^b + c for T_d >= 2 E_d / 0.8",
            "capture_photons": options.capture_photons.name(),
            "continuum_recoil": options.continuum_recoil.name(),
            "default_displacement_energy_eV": options.default_displacement_energy_eV,
            "refine_tolerance": REFINE_TOLERANCE,
            "max_refine_passes": MAX_REFINE_PASSES,
            "units": {
                "damage_energy_barn_eV": "barn eV per group",
                "displacement_nrt_barn": "displacements times barn per group",
                "uncovered_xs_barn": "barn per group",
            },
        }),
        targets,
    };
    write_json_atomic(output, &table)?;
    let sha256 = sha256_file(output)?;
    Ok(KinematicBuildSummary {
        targets: table.targets.len(),
        uncovered_evaluations: table.uncovered.len(),
        failed_evaluations: table.failed.len(),
        cache_hits,
        projectile,
        output: output.to_path_buf(),
        sha256,
    })
}
