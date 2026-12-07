//! Per-source checkpoints and the cached per-target build of the covariance sidecar.

use super::*;

fn activation_target_identity(expected: &[(usize, ActivationTarget)]) -> String {
    let mut hash = Sha256::new();
    hash.update(b"ACTINV-COVARIANCE-TARGET-IDENTITY-v1\0");
    for (index, target) in expected {
        hash.update((*index as u64).to_le_bytes());
        for value in [&target.file, &target.source_sha256] {
            hash.update(value.as_bytes());
            hash.update([0]);
        }
        for value in [target.mat, target.za, target.liso] {
            hash.update(value.to_le_bytes());
        }
    }
    format!("{:x}", hash.finalize())
}

fn cache_key(source_sha256: &str, activation_target_identity_sha256: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(b"ACTINV-COVARIANCE-CHECKPOINT-v1\0");
    hash.update(source_sha256.as_bytes());
    hash.update([0]);
    hash.update(activation_target_identity_sha256.as_bytes());
    hash.update([0]);
    hash.update(COVARIANCE_CHECKPOINT_FINGERPRINT.as_bytes());
    format!("{:x}", hash.finalize())
}

fn cache_paths(directory: &Path, key: &str) -> (PathBuf, PathBuf) {
    (
        directory.join(format!("{key}.cov.npz")),
        directory.join(format!("{key}.cov.json")),
    )
}

fn load_checkpoint(
    directory: &Path,
    key: &str,
    source_sha256: &str,
    activation_target_identity_sha256: &str,
) -> Option<BuiltCovarianceSource> {
    let (npz_path, index_path) = cache_paths(directory, key);
    let index: CacheIndex =
        serde_json::from_str(&std::fs::read_to_string(index_path).ok()?).ok()?;
    if index.schema != "actinv-covariance-checkpoint-1"
        || index.key != key
        || index.source_sha256 != source_sha256
        || index.activation_target_identity_sha256 != activation_target_identity_sha256
        || crate::builder::sha256_file(&npz_path).ok()? != index.npz_sha256
    {
        return None;
    }
    Some(BuiltCovarianceSource {
        library: read_npz(npz_path).ok()?,
        targets: index.targets,
        sections: index.sections,
        from_cache: true,
    })
}

fn store_checkpoint(
    directory: &Path,
    key: &str,
    source_sha256: &str,
    activation_target_identity_sha256: &str,
    source: &BuiltCovarianceSource,
) -> Result<(), String> {
    let (npz_path, index_path) = cache_paths(directory, key);
    write_npz(&npz_path, &source.library)?;
    let npz_sha256 = crate::builder::sha256_file(&npz_path)?;
    let index = CacheIndex {
        schema: "actinv-covariance-checkpoint-1".into(),
        key: key.into(),
        source_sha256: source_sha256.into(),
        activation_target_identity_sha256: activation_target_identity_sha256.into(),
        npz_sha256,
        targets: source.targets.clone(),
        sections: source.sections,
    };
    if let Err(error) = crate::builder::write_json_atomic(&index_path, &index) {
        let _ = std::fs::remove_file(npz_path);
        return Err(error);
    }
    Ok(())
}

pub(super) fn build_source(
    path: &Path,
    activation_targets: &BTreeMap<String, Vec<(usize, ActivationTarget)>>,
    cache: Option<&Path>,
    mf33_from: Option<&Path>,
) -> Result<BuiltCovarianceSource, String> {
    let filename = path
        .file_name()
        .and_then(OsStr::to_str)
        .ok_or_else(|| format!("input filename '{}' is not UTF-8", path.display()))?;
    let before = crate::builder::sha256_file(path)?;
    let expected = activation_targets.get(&before).ok_or_else(|| {
        format!(
            "{} SHA-256 {before} is absent from the activation-library index",
            path.display()
        )
    })?;
    if expected.iter().any(|(_, target)| target.file != filename) {
        return Err(format!(
            "{} filename does not match its activation-library target record",
            path.display()
        ));
    }
    let target_identity_sha256 = activation_target_identity(expected);
    let mf33_path = mf33_from
        .map(|directory| directory.join(filename))
        .filter(|candidate| candidate.is_file());
    let mf33_before = mf33_path
        .as_deref()
        .map(crate::builder::sha256_file)
        .transpose()?;
    let key = match &mf33_before {
        None => cache_key(&before, &target_identity_sha256),
        Some(mf33) => cache_key(&format!("{before}\0MF33\0{mf33}"), &target_identity_sha256),
    };
    if let Some(directory) = cache {
        if let Some(source) = load_checkpoint(directory, &key, &before, &target_identity_sha256) {
            if crate::builder::sha256_file(path)? != before {
                return Err(format!(
                    "source {} changed while its covariance checkpoint was validated",
                    path.display()
                ));
            }
            return Ok(source);
        }
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {} as ENDF text: {error}", path.display()))?;
    let evaluations =
        crate::activation::parse_evaluations(&text, Some(crate::activation::Projectile::Neutron))
            .map_err(|error| format!("{}: {error}", path.display()))?;
    let metadata: BTreeMap<i32, (i32, i32)> = evaluations
        .iter()
        .map(|evaluation| {
            (
                evaluation.metadata.mat,
                (evaluation.metadata.za, evaluation.metadata.liso),
            )
        })
        .collect();
    if metadata.len() != evaluations.len() {
        return Err(format!(
            "{} contains duplicate material numbers",
            path.display()
        ));
    }
    for (_, target) in expected {
        if metadata.get(&target.mat) != Some(&(target.za, target.liso)) {
            return Err(format!(
                "{} MAT={} target identity does not match activation index ZA={}/LISO={}",
                path.display(),
                target.mat,
                target.za,
                target.liso
            ));
        }
    }
    let target_by_mat: BTreeMap<i32, usize> = expected
        .iter()
        .map(|(index, target)| (target.mat, *index))
        .collect();
    let parsed = match &mf33_path {
        None => parse_mf33(&text).map_err(|error| format!("{}: {error}", path.display()))?,
        Some(mf33_path) => {
            let mf33_text = std::fs::read_to_string(mf33_path).map_err(|error| {
                format!("cannot read {} as ENDF text: {error}", mf33_path.display())
            })?;
            let parsed = parse_mf33(&mf33_text)
                .map_err(|error| format!("{}: {error}", mf33_path.display()))?;
            if parsed.is_empty() {
                return Err(format!("{} has no MF=33 covariance", mf33_path.display()));
            }
            parsed
        }
    };
    let sections = parsed
        .iter()
        .map(|component| (component.mat, component.mt))
        .collect::<BTreeSet<_>>()
        .len();
    let mut indexed = Vec::with_capacity(parsed.len());
    let mut sections_by_target: BTreeMap<usize, BTreeSet<i32>> = BTreeMap::new();
    let mut components_by_target: BTreeMap<usize, usize> = BTreeMap::new();
    let mut lb_by_target: BTreeMap<usize, BTreeMap<i32, usize>> = BTreeMap::new();
    for component in &parsed {
        let target = *target_by_mat.get(&component.mat).ok_or_else(|| {
            format!(
                "{} MF=33 MAT={} has no matching activation target",
                mf33_path.as_deref().unwrap_or(path).display(),
                component.mat
            )
        })?;
        sections_by_target
            .entry(target)
            .or_default()
            .insert(component.mt);
        *components_by_target.entry(target).or_default() += 1;
        *lb_by_target
            .entry(target)
            .or_default()
            .entry(component.lb)
            .or_default() += 1;
    }
    for component in parsed {
        let target = target_by_mat[&component.mat];
        indexed.push((target, component));
    }
    let library = CovarianceLibrary::from_parsed(indexed)?;
    let mut targets = Vec::with_capacity(expected.len());
    for (target, activation) in expected {
        targets.push(CovarianceTargetIndex {
            target: *target,
            file: activation.file.clone(),
            source_sha256: activation.source_sha256.clone(),
            mat: activation.mat,
            za: activation.za,
            liso: activation.liso,
            mf33_sections: sections_by_target.get(target).map_or(0, BTreeSet::len),
            components: components_by_target.get(target).copied().unwrap_or(0),
            lb_counts: lb_by_target.remove(target).unwrap_or_default(),
            mf33_source_sha256: mf33_before.clone(),
            mf32_capture: None,
        });
    }
    if crate::builder::sha256_file(path)? != before {
        return Err(format!(
            "source {} changed during the covariance build",
            path.display()
        ));
    }
    if let Some(mf33_path) = &mf33_path {
        if mf33_before.as_deref() != Some(crate::builder::sha256_file(mf33_path)?.as_str()) {
            return Err(format!(
                "MF=33 source {} changed during the covariance build",
                mf33_path.display()
            ));
        }
    }
    let source = BuiltCovarianceSource {
        library,
        targets,
        sections,
        from_cache: false,
    };
    if let Some(directory) = cache {
        store_checkpoint(directory, &key, &before, &target_identity_sha256, &source)?;
    }
    Ok(source)
}

pub(super) fn ensure_cache(input: &Path, cache: Option<&Path>) -> Result<(), String> {
    let Some(cache) = cache else {
        return Ok(());
    };
    if input.is_dir() && cache.starts_with(input) {
        return Err("covariance checkpoint cache must be outside the input directory".into());
    }
    match std::fs::symlink_metadata(cache) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => Err(format!(
            "covariance checkpoint cache {} is not a real directory",
            cache.display()
        )),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(cache).map_err(|error| {
                format!(
                    "cannot create covariance checkpoint cache {}: {error}",
                    cache.display()
                )
            })
        }
        Err(error) => Err(format!(
            "cannot inspect covariance checkpoint cache {}: {error}",
            cache.display()
        )),
    }
}
