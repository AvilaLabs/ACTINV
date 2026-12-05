//! Checkpoint cache for built sources, and the per-evaluation source build that uses it.

use super::*;

pub(super) fn checkpoint_key(source_sha256: &str, options: &BuildOptions) -> String {
    let mut hash = Sha256::new();
    hash.update(b"ACTINV-TARGET-CHECKPOINT-v1\0");
    hash.update(source_sha256.as_bytes());
    hash.update([0]);
    hash.update(options.format.name().as_bytes());
    hash.update([0]);
    hash.update(
        options
            .projectile
            .map_or("auto", Projectile::name)
            .as_bytes(),
    );
    hash.update(options.temperature_K.to_bits().to_le_bytes());
    hash.update(options.grid_density.to_bits().to_le_bytes());
    hash.update([u8::from(options.strict_states)]);
    hash.update(options.normalize_profile.name().as_bytes());
    hash.update(options.groups.hash().as_bytes());
    hash.update(builder_fingerprint().as_bytes());
    format!("{:x}", hash.finalize())
}

pub(super) fn cache_paths(directory: &Path, key: &str) -> (PathBuf, PathBuf) {
    (
        directory.join(format!("{key}.npz")),
        directory.join(format!("{key}.json")),
    )
}

pub(super) fn restore_target_float_bits(target: &mut TargetIndex, bits: [u64; 3]) {
    target.awr = f64::from_bits(bits[0]);
    target.evaluation_temperature_K = f64::from_bits(bits[1]);
    target.elis_eV = f64::from_bits(bits[2]);
}

pub(super) fn source_library(source: &BuiltSource, groups: &GroupStructure) -> Library {
    let mut rows = Vec::new();
    let mut sig = Vec::new();
    for (target_index, target) in source.targets.iter().enumerate() {
        for row in &target.rows {
            rows.push(Row {
                target: target_index,
                mt: row.mt,
                zap: row.zap,
                lfs: row.lfs,
                lmf: row.lmf,
            });
            sig.extend_from_slice(&row.sigma);
        }
    }
    Library {
        rows,
        sig,
        ngroups: groups.groups(),
        bounds: groups.boundaries_ev.clone(),
    }
}

pub(super) fn load_checkpoint(
    directory: &Path,
    key: &str,
    source_sha256: &str,
    groups: &GroupStructure,
) -> Option<BuiltSource> {
    let (npz_path, index_path) = cache_paths(directory, key);
    let index: CacheIndex =
        serde_json::from_str(&std::fs::read_to_string(index_path).ok()?).ok()?;
    if index.schema != "actinv-target-checkpoint-3"
        || index.key != key
        || index.source_sha256 != source_sha256
        || sha256_file(&npz_path).ok()? != index.npz_sha256
        || index.target_float_bits.len() != index.targets.len()
    {
        return None;
    }
    let format = match index.format.as_str() {
        "tendl" => LibraryFormat::Tendl,
        "eaf" => LibraryFormat::Eaf,
        _ => return None,
    };
    let projectile = Projectile::parse(&index.projectile).ok()?;
    let library = crate::library::read_npz(npz_path.to_str()?).ok()?;
    if library.ngroups != groups.groups()
        || index.raw_product_states.len() != library.rows.len()
        || library
            .bounds
            .iter()
            .zip(&groups.boundaries_ev)
            .any(|(left, right)| left.to_bits() != right.to_bits())
    {
        return None;
    }
    let mut row_offset = 0usize;
    let mut targets = Vec::with_capacity(index.targets.len());
    for (target_number, (mut target_index, float_bits)) in index
        .targets
        .into_iter()
        .zip(index.target_float_bits)
        .enumerate()
    {
        restore_target_float_bits(&mut target_index, float_bits);
        let end = row_offset.checked_add(target_index.n_rows)?;
        let source_rows = library.rows.get(row_offset..end)?;
        if source_rows.iter().any(|row| row.target != target_number) {
            return None;
        }
        let raw_states = index.raw_product_states.get(row_offset..end)?;
        let rows = source_rows
            .iter()
            .zip(raw_states)
            .enumerate()
            .map(|(local, (row, raw_state))| BuiltRow {
                mt: row.mt,
                zap: row.zap,
                lfs: row.lfs,
                lmf: row.lmf,
                sigma: library.sigma(row_offset + local).to_vec(),
                raw_state: *raw_state,
            })
            .collect();
        targets.push(BuiltTarget {
            index: target_index,
            rows,
        });
        row_offset = end;
    }
    if row_offset != library.rows.len() {
        return None;
    }
    Some(BuiltSource {
        format,
        projectile,
        targets,
        from_cache: true,
    })
}

pub(super) fn store_checkpoint(
    directory: &Path,
    key: &str,
    source_sha256: &str,
    source: &BuiltSource,
    groups: &GroupStructure,
) -> Result<(), String> {
    let (npz_path, index_path) = cache_paths(directory, key);
    let library = source_library(source, groups);
    write_npz(&npz_path, &library)?;
    let index = CacheIndex {
        schema: "actinv-target-checkpoint-3".into(),
        key: key.into(),
        source_sha256: source_sha256.into(),
        format: source.format.name().into(),
        projectile: source.projectile.name().into(),
        npz_sha256: sha256_file(&npz_path)?,
        targets: source
            .targets
            .iter()
            .map(|target| target.index.clone())
            .collect(),
        target_float_bits: source
            .targets
            .iter()
            .map(|target| {
                [
                    target.index.awr.to_bits(),
                    target.index.evaluation_temperature_K.to_bits(),
                    target.index.elis_eV.to_bits(),
                ]
            })
            .collect(),
        raw_product_states: source
            .targets
            .iter()
            .flat_map(|target| target.rows.iter().map(|row| row.raw_state))
            .collect(),
    };
    write_json_atomic(&index_path, &index)
}

pub(super) fn build_source(
    path: &Path,
    options: &BuildOptions,
    products_by_mt: &BTreeMap<i32, (i32, i32)>,
) -> Result<BuiltSource, String> {
    let filename = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("input filename '{}' is not UTF-8", path.display()))?;
    let before = sha256_file(path)?;
    let key = checkpoint_key(&before, options);
    if let Some(cache) = &options.cache {
        if let Some(source) = load_checkpoint(cache, &key, &before, &options.groups) {
            if sha256_file(path)? != before {
                return Err(format!(
                    "source {} changed while its checkpoint was validated",
                    path.display()
                ));
            }
            return Ok(source);
        }
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {} as ENDF text: {error}", path.display()))?;
    let normalized = normalize_tape(&text, options.normalize_profile);
    let evaluations = parse_evaluations(&normalized.text, options.projectile)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let first = evaluations
        .first()
        .ok_or_else(|| format!("{} contains no evaluations", path.display()))?;
    let detected = detected_format(&text, first);
    let format = match options.format {
        LibraryFormat::Auto => detected?,
        explicit => {
            if let Ok(detected) = detected {
                if detected != explicit {
                    return Err(format!(
                        "{} identifies as {}, not requested {} format",
                        path.display(),
                        detected.name(),
                        explicit.name()
                    ));
                }
            }
            explicit
        }
    };
    let projectile = first.metadata.projectile;
    if format == LibraryFormat::Eaf && projectile != Projectile::Neutron {
        return Err(format!(
            "{}: EAF format requires neutron data",
            path.display()
        ));
    }
    let mut targets = Vec::with_capacity(evaluations.len());
    for evaluation in evaluations {
        if evaluation.metadata.projectile != projectile {
            return Err(format!(
                "{} contains mixed {} and {} evaluations",
                path.display(),
                projectile.name(),
                evaluation.metadata.projectile.name()
            ));
        }
        let mut target = build_evaluation(
            evaluation,
            format,
            filename,
            &before,
            EvaluationBuildSettings {
                groups: &options.groups,
                temperature_K: options.temperature_K,
                grid_density: options.grid_density,
                strict_states: options.strict_states,
                normalize_state_sums: options.normalize_profile != NormalizeProfile::None,
                drop_orphan_sections: options.normalize_profile == NormalizeProfile::Tendl,
            },
            products_by_mt,
        )
        .map_err(|error| format!("{}: {error}", path.display()))?;
        // Tape-level fixes ran before every downstream check; they head
        // the ledger so an audit reads interventions in pipeline order.
        target
            .index
            .ledger
            .splice(0..0, normalized.entries.iter().cloned());
        targets.push(target);
    }
    let after = sha256_file(path)?;
    if before != after {
        return Err(format!(
            "source {} changed during the library build",
            path.display()
        ));
    }
    let source = BuiltSource {
        format,
        projectile,
        targets,
        from_cache: false,
    };
    if let Some(cache) = &options.cache {
        store_checkpoint(cache, &key, &before, &source, &options.groups)?;
    }
    Ok(source)
}
