//! Unresolved-resonance shielding-table builder.

use super::*;

// ---------------------------------------------------------------------------
// P19 shielding-table builder: ENDF-6 MF=2 LRU=2 unresolved-resonance
// statistics -> deterministic Bondarenko factor table (actinv-shield-table-1).
// The pipeline is a deterministic port of NJOY2016 PURR (stratified quantiles
// instead of RNG); see crates/actinv-data/src/shielding.rs.
// ---------------------------------------------------------------------------

/// Settings of a shielding-table build: projectile, group structure, cache directory, tape normalization and
/// worker count.
#[derive(Clone, Debug)]
pub struct ShieldingBuildOptions {
    pub projectile: Option<Projectile>,
    pub groups: GroupStructure,
    pub cache: Option<PathBuf>,
    /// The tape normalization `build-library --profile` applies; `None` reads the text as written.
    pub normalize_profile: NormalizeProfile,
    /// Evaluation files processed in parallel; the table does not depend on it.
    pub workers: usize,
}

/// What a shielding-table build reports: target and cache counts, projectile, output path and SHA-256.
#[derive(Debug)]
pub struct ShieldingBuildSummary {
    pub targets: usize,
    pub uncovered_evaluations: usize,
    pub cache_hits: usize,
    pub projectile: Projectile,
    pub output: PathBuf,
    pub sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct ShieldingCacheEntry {
    pub(super) nuclides: BTreeMap<String, serde_json::Value>,
    pub(super) uncovered: Vec<String>,
}

/// The source bytes before a trailing `#[cfg(test)] mod tests` block, so editing a unit test
/// does not invalidate the checkpoints; the whole input when there is no such block.
pub(super) fn source_without_tests(src: &[u8]) -> &[u8] {
    const MARKER: &[u8] = b"\n#[cfg(test)]\nmod tests";
    match src
        .windows(MARKER.len())
        .position(|window| window == MARKER)
    {
        Some(index) => &src[..index],
        None => src,
    }
}

/// Like the damage key: source bytes, options, validated projectile and code identity
/// (the builder plus the PURR port in `shielding.rs`), so an upgrade never reuses stale
/// factors without a manual version bump.
pub(super) fn shielding_cache_key(
    source_sha256: &str,
    options: &ShieldingBuildOptions,
    projectile: Projectile,
) -> String {
    static SHIELDING_CODE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let code = SHIELDING_CODE.get_or_init(|| {
        let mut hash = Sha256::new();
        hash.update(builder_fingerprint().as_bytes());
        hash.update(source_without_tests(include_bytes!("../shielding.rs")));
        hash.update(include_bytes!("../shielding/constants.rs"));
        hash.update(include_bytes!("../shielding/voigt.rs"));
        hash.update(include_bytes!("../shielding/unresolved.rs"));
        hash.update(include_bytes!("../shielding/ladder.rs"));
        hash.update(include_bytes!("../shielding/nodes.rs"));
        hash.update(include_bytes!("../shielding/collapse_kernels.rs"));
        format!("{:x}", hash.finalize())
    });
    let mut hasher = Sha256::new();
    hasher.update(b"ACTINV-SHIELDING-BUILD-v5\0");
    hasher.update(source_sha256.as_bytes());
    hasher.update(options.groups.hash().as_bytes());
    hasher.update(projectile.name().as_bytes());
    hasher.update([0]);
    // only a non-default profile enters the key, so checkpoints of profile-less builds stay valid
    if options.normalize_profile != NormalizeProfile::None {
        hasher.update(options.normalize_profile.name().as_bytes());
        hasher.update([0]);
    }
    hasher.update(code.as_bytes());
    format!("{:x}", hasher.finalize())
}

pub(super) fn shielding_nuclide_entry(
    evaluation: &Evaluation,
    groups: &GroupStructure,
) -> Result<Option<serde_json::Value>, String> {
    let Some(resonance) = &evaluation.resonance else {
        return Ok(None);
    };
    let mut ranges: Vec<(f64, f64)> = Vec::new();
    let mut resolved: Vec<&crate::resonance::ResonanceRange> = Vec::new();
    for isotope in &resonance.isotopes {
        for range in &isotope.ranges {
            match &range.data {
                RangeData::Unresolved(_) => {
                    ranges.push((range.energy_min, range.energy_max));
                }
                RangeData::BreitWigner(_)
                | RangeData::ReichMoore(_)
                | RangeData::RMatrixLimited(_) => {
                    resolved.push(range);
                }
                RangeData::ScatteringOnly { .. } => {}
            }
        }
    }
    if ranges.is_empty() && resolved.is_empty() {
        return Ok(None);
    }
    let nodes = crate::shielding::shield_evaluation(
        evaluation,
        &crate::shielding::SIGMA0_B,
        &crate::shielding::TEMPERATURES_K,
        crate::shielding::NLADR,
    )?;
    if nodes.is_empty() && resolved.is_empty() {
        return Ok(None);
    }
    let collapsed = crate::shielding::collapse_to_groups(
        &nodes,
        &ranges,
        &resolved,
        groups,
        &crate::shielding::SIGMA0_B,
        &crate::shielding::TEMPERATURES_K,
        evaluation,
    )?;
    let channel_names = ["total", "elastic", "fission", "capture"];
    let node_rows: Vec<serde_json::Value> = nodes
        .iter()
        .map(|node| {
            let bondarenko = node.sigf.as_ref().map(|sigf| {
                serde_json::Value::Object(
                    channel_names
                        .iter()
                        .enumerate()
                        .map(|(c, name)| (name.to_string(), serde_json::json!(sigf[c])))
                        .collect(),
                )
            });
            let ptable = node.ptable.as_ref().map(|pt| {
                pt.iter()
                    .map(|(bounds, vals)| {
                        serde_json::json!({
                            "bounds_b": bounds,
                            "prob": vals[0],
                            "total_b": vals[1],
                            "elastic_b": vals[2],
                            "fission_b": vals[3],
                            "capture_b": vals[4],
                        })
                    })
                    .collect::<Vec<_>>()
            });
            serde_json::json!({
                "energy_ev": node.energy_ev,
                "ptable": ptable,
                "covered": node.covered,
                "sigma_p_b": node.sigma_p_b,
                "infinite_dilution_b": node.infinite_dilution_b,
                "bondarenko_b": bondarenko,
                "direct_b": node.sigf_direct.as_ref().map(|sigf| {
                    serde_json::Value::Object(
                        channel_names
                            .iter()
                            .enumerate()
                            .map(|(c, name)| (name.to_string(), serde_json::json!(sigf[c])))
                            .collect(),
                    )
                }),
                "ladder_sigma_percent": node.ladder_sigma_percent,
                "mean_unshielded_b": node.mean_unshielded,
                "ladders": node.ladder_count,
                "resonances_per_ladder": node.resonances_per_ladder,
            })
        })
        .collect();
    let group_rows: Vec<serde_json::Value> = collapsed
        .iter()
        .map(|row| {
            serde_json::json!({
                "group": row.group,
                "overlap_fraction": row.overlap_fraction,
                "resolved_overlap_fraction": row.resolved_overlap_fraction,
                "sigma_p_b": row.sigma_p_b,
                "infinite_dilution_b": row.infinite_dilution_b,
                "factors": serde_json::Value::Object(
                    channel_names
                        .iter()
                        .enumerate()
                        .map(|(c, name)| (name.to_string(), serde_json::json!(row.factors[c])))
                        .collect(),
                ),
                "shielded_b": serde_json::Value::Object(
                    channel_names
                        .iter()
                        .enumerate()
                        .map(|(c, name)| (name.to_string(), serde_json::json!(row.shielded_b[c])))
                        .collect(),
                ),
                "background_b": row.background_b,
                "weight_mean": row.weight_mean,
                "group_unshielded_b": row.group_unshielded_b,
                "group_shielded_b": serde_json::Value::Object(
                    channel_names
                        .iter()
                        .enumerate()
                        .map(|(c, name)| {
                            (name.to_string(), serde_json::json!(row.group_shielded_b[c]))
                        })
                        .collect(),
                ),
                "group_factors": serde_json::Value::Object(
                    channel_names
                        .iter()
                        .enumerate()
                        .map(|(c, name)| {
                            (name.to_string(), serde_json::json!(row.group_factors[c]))
                        })
                        .collect(),
                ),
            })
        })
        .collect();
    Ok(Some(serde_json::json!({
        "za": evaluation.metadata.za,
        "liso": evaluation.metadata.liso,
        "unresolved_ranges_ev": ranges,
        "resolved_ranges_ev": resolved
            .iter()
            .map(|r| [r.energy_min, r.energy_max])
            .collect::<Vec<_>>(),
        "nodes": node_rows,
        "groups": group_rows,
    })))
}

/// One input file's shielding result, ready to merge in file order.
pub(super) struct ShieldingFileResult {
    pub(super) filename: String,
    pub(super) sha256: String,
    pub(super) entry: ShieldingCacheEntry,
    pub(super) cache_hit: bool,
}

/// Cache lookup, or parse and process, then checkpoint write, for one evaluation file.
/// Duplicates across files are detected by the caller's ordered merge.
pub(super) fn shielding_file_entry(
    path: &Path,
    options: &ShieldingBuildOptions,
    projectile: Projectile,
) -> Result<ShieldingFileResult, String> {
    let before = sha256_file(path)?;
    let filename = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("input filename '{}' is not UTF-8", path.display()))?
        .to_owned();
    if let Some(cache) = &options.cache {
        let key = shielding_cache_key(&before, options, projectile);
        let checkpoint = cache.join(format!("{key}.json"));
        if checkpoint.exists() {
            let entry: ShieldingCacheEntry =
                serde_json::from_str(&std::fs::read_to_string(&checkpoint).map_err(|error| {
                    format!(
                        "cannot read shielding checkpoint {}: {error}",
                        checkpoint.display()
                    )
                })?)
                .map_err(|error| {
                    format!(
                        "cannot parse shielding checkpoint {}: {error}",
                        checkpoint.display()
                    )
                })?;
            if sha256_file(path)? != before {
                return Err(format!(
                    "source {} changed while its shielding checkpoint was validated",
                    path.display()
                ));
            }
            return Ok(ShieldingFileResult {
                filename,
                sha256: before,
                entry,
                cache_hit: true,
            });
        }
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {} as ENDF text: {error}", path.display()))?;
    let normalized = normalize_tape(&text, options.normalize_profile);
    let evaluations = parse_evaluations(&normalized.text, Some(projectile))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let mut entry = ShieldingCacheEntry {
        nuclides: BTreeMap::new(),
        uncovered: Vec::new(),
    };
    for evaluation in &evaluations {
        if evaluation.metadata.projectile != projectile {
            return Err(format!(
                "{} contains a {} evaluation inside a {} directory",
                path.display(),
                evaluation.metadata.projectile.name(),
                projectile.name()
            ));
        }
        let name = damage_nuclide_name(evaluation.metadata.za, evaluation.metadata.liso);
        match shielding_nuclide_entry(evaluation, &options.groups)
            .map_err(|error| format!("{} ({name}): {error}", path.display()))?
        {
            Some(row) => {
                if entry.nuclides.contains_key(&name) {
                    return Err(format!(
                        "duplicate shielding target {name} in '{}'",
                        path.display()
                    ));
                }
                entry.nuclides.insert(name, row);
            }
            None => entry.uncovered.push(name),
        }
    }
    if let Some(cache) = &options.cache {
        let key = shielding_cache_key(&before, options, projectile);
        let checkpoint = cache.join(format!("{key}.json"));
        write_json_atomic(&checkpoint, &entry)?;
    }
    Ok(ShieldingFileResult {
        filename,
        sha256: before,
        entry,
        cache_hit: false,
    })
}

/// Build and atomically publish an `actinv-shield-table-1` from an evaluation
/// directory. Evaluations without resolved or unresolved resonance ranges are named in
/// `uncovered` — never fabricated.
pub fn build_shielding(
    input: impl AsRef<Path>,
    output: impl AsRef<Path>,
    options: &ShieldingBuildOptions,
) -> Result<ShieldingBuildSummary, String> {
    let input = input.as_ref();
    let output = output.as_ref();
    let files = discover_inputs(input, Some(output))?;
    if let Some(cache) = &options.cache {
        if input.is_dir() && cache.starts_with(input) {
            return Err("shielding checkpoint cache must be outside the input directory".into());
        }
        std::fs::create_dir_all(cache).map_err(|error| {
            format!(
                "cannot create shielding checkpoint cache {}: {error}",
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
            "{} shielding tables require neutron evaluations",
            projectile.name()
        ));
    }
    if !(1..=256).contains(&options.workers) {
        return Err("workers must be between 1 and 256".into());
    }
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(options.workers)
        .build()
        .map_err(|error| format!("cannot create builder worker pool: {error}"))?;
    // Each file is independent (its checkpoint is per-file and atomic), so the entries are
    // computed in parallel and merged below in file order: the table is byte-identical to the
    // serial build and the first failing file in file order is the one reported.
    let results: Vec<Result<ShieldingFileResult, String>> = pool.install(|| {
        files
            .par_iter()
            .map(|path| shielding_file_entry(path, options, projectile))
            .collect()
    });
    let mut nuclides: BTreeMap<String, serde_json::Value> = BTreeMap::new();
    let mut provenance = Vec::new();
    let mut uncovered = Vec::new();
    let mut cache_hits = 0usize;
    for (path, result) in files.iter().zip(results) {
        let file = result?;
        if file.cache_hit {
            cache_hits += 1;
        } else {
            for name in file.entry.nuclides.keys() {
                if nuclides.contains_key(name) {
                    return Err(format!(
                        "duplicate shielding target {name} in '{}'",
                        path.display()
                    ));
                }
            }
        }
        provenance.push((file.filename, file.sha256));
        nuclides.extend(file.entry.nuclides);
        uncovered.extend(file.entry.uncovered);
    }
    let mut table = serde_json::json!({
        "format": "actinv-shield-table-1",
        "generator": "actinv build-shielding (deterministic PURR-equivalent)",
        "source": {
            "citation": "ENDF-6 MF=2 LRU=2 unresolved-resonance statistics processed by actinv build-shielding",
            // fixed text: the table is independent of where the input directory lives; the
            // inputs are identified by `files` (name and SHA-256)
            "edition": "local evaluation files",
            "url": "local evaluation files (see files[])",
        },
        "method": {
            "pipeline": "ENDF-6 MF=2 LRU=2 -> unresx ladder parameters -> deterministic stratified-quantile ladders -> zoned Voigt accumulation -> probability-table Bondarenko moments -> infinite-dilution renorm (PURR MT=152 convention)",
            "sampling": "stratified quantile grid, deterministic permutation, no RNG",
            "nladr": crate::shielding::NLADR,
            "nstrat": crate::shielding::NSTRAT,
            "strat_step": crate::shielding::STRAT_STEP,
            "ngrid": crate::shielding::NGRID,
            "nbin": crate::shielding::NBIN,
            "nermax": crate::shielding::NERMAX,
            "tref_K": crate::shielding::TREF_K,
            "reference": "NJOY2016.79 purr.f90: rdf2un/rdf3un/unresx/unfac2/gnrx/ladr2/unrest/uw2/uwtab2",
        },
        "sigma0_b": crate::shielding::SIGMA0_B,
        "temperatures_K": crate::shielding::TEMPERATURES_K,
        "group_structure": {
            "name": options.groups.name,
            "boundaries_eV": options.groups.boundaries_ev,
        },
        "files": provenance
            .iter()
            .map(|(path, sha256)| serde_json::json!({"path": path, "sha256": sha256}))
            .collect::<Vec<_>>(),
        "uncovered": uncovered,
        "nuclides": nuclides,
    });
    // recorded only when used, so a profile-less build keeps its bytes
    if options.normalize_profile != NormalizeProfile::None {
        table["source"]["normalize_profile"] = options.normalize_profile.name().into();
    }
    write_json_atomic(output, &table)?;
    let sha256 = sha256_file(output)?;
    Ok(ShieldingBuildSummary {
        targets: table["nuclides"]
            .as_object()
            .map_or(0, serde_json::Map::len),
        uncovered_evaluations: table["uncovered"].as_array().map_or(0, Vec::len),
        cache_hits,
        projectile,
        output: output.to_path_buf(),
        sha256,
    })
}
