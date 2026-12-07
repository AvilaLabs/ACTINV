//! Building a `PreparedRun`: reading and verifying every spec-independent input, the per-step
//! libraries and the covariance data.
use super::*;

impl PreparedRun {
    /// Loads and prepares everything a spec's runs need: libraries, decay data and the optional
    /// photon, fission, uncertainty, radiological, damage, shielding and gas inputs.
    pub fn prepare(spec: &Spec) -> Result<Self, String> {
        let started = crate::clock::Instant::now();
        let mut profiler = RunProfiler::from_environment();
        let physical = spec.physical_inputs()?;
        let prepared = Self::prepare_profiled(spec, &physical, &mut profiler);
        profiler.emit(started.elapsed());
        prepared
    }

    /// P72: resolve an `actinv-unmodeled-table-1` artifact into a declared
    /// `unmodeled_relative` value. Returns the resolved u plus the
    /// provenance record emitted under `certificate.inputs.unmodeled_table`.
    pub(super) fn resolve_unmodeled_table(
        table: &crate::spec::UnmodeledTableRef,
        spec: &Spec,
    ) -> Result<(f64, serde_json::Value), String> {
        let (text, sha256) = read_verified_text(&table.path, Some(&table.sha256))?;
        let doc: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| format!("cannot parse unmodeled table {}: {e}", table.path))?;
        // the artifact may BE the table or carry it nested (d2 calibration)
        let root = if doc["schema"].as_str() == Some("actinv-unmodeled-table-1") {
            &doc
        } else {
            doc.get("unmodeled_table")
                .filter(|t| t["schema"].as_str() == Some("actinv-unmodeled-table-1"))
                .ok_or_else(|| format!("{}: no actinv-unmodeled-table-1 block found", table.path))?
        };
        let per_material = root["per_material"]
            .as_object()
            .ok_or("unmodeled table: per_material must be an object")?;
        let table_default = root["default"].as_f64();
        // key: declared, else dominant composition element (title-cased)
        let (key, key_source) = if let Some(k) = &table.key {
            (k.clone(), "declared")
        } else {
            let mut dominant = spec
                .material
                .composition
                .iter()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map(|(k, _)| k.clone())
                .ok_or("unmodeled_table: material.composition is empty — declare key explicitly")?;
            let alpha: String = dominant
                .chars()
                .take_while(|c| c.is_ascii_alphabetic())
                .collect::<String>()
                .to_lowercase();
            dominant = format!("{}{}", alpha[..1].to_uppercase(), &alpha[1..]);
            (dominant, "inferred")
        };
        let (u, source) = match per_material.get(&key).and_then(|v| v.as_f64()) {
            Some(u) => (u, "per_material"),
            None => match table.fallback.or(table_default) {
                Some(u) => (
                    u,
                    if table.fallback.is_some() {
                        "spec_fallback"
                    } else {
                        "table_default"
                    },
                ),
                None => {
                    return Err(format!(
                    "unmodeled_table: no per_material entry for '{key}' and no default available"
                ))
                }
            },
        };
        Ok((
            u,
            serde_json::json!({
                "path": table.path,
                "sha256_declared": table.sha256,
                "sha256": sha256,
                "key": key,
                "key_source": key_source,
                "resolved_unmodeled_relative": u,
                "source": source,
            }),
        ))
    }

    /// P77: resolve an `actinv-eval-spread-1` artifact (the sha-bound output
    /// of `actinv eval-spread`) into a declared `unmodeled_relative`.
    pub(super) fn resolve_unmodeled_evalspread(
        reference: &crate::spec::HashedFileRef,
    ) -> Result<(f64, serde_json::Value), String> {
        let (text, sha256) = read_verified_text(&reference.path, Some(&reference.sha256))?;
        let doc: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| format!("cannot parse eval-spread artifact {}: {e}", reference.path))?;
        if doc["schema"].as_str() != Some("actinv-eval-spread-1") {
            return Err(format!(
                "{}: schema must be 'actinv-eval-spread-1'",
                reference.path
            ));
        }
        let u = doc["suggested_unmodeled_relative"]
            .as_f64()
            .ok_or_else(|| {
                format!(
                    "{}: no numeric suggested_unmodeled_relative",
                    reference.path
                )
            })?;
        if !(u.is_finite() && u >= 0.0) {
            return Err(format!(
                "{}: suggested_unmodeled_relative must be finite and >= 0",
                reference.path
            ));
        }
        Ok((
            u,
            serde_json::json!({
                "path": reference.path,
                "sha256_declared": reference.sha256,
                "sha256": sha256,
                "resolved_unmodeled_relative": u,
                "source": "eval_spread",
            }),
        ))
    }

    pub(super) fn prepare_profiled(
        spec: &Spec,
        physical: &PhysicalInputs,
        profiler: &mut RunProfiler,
    ) -> Result<Self, String> {
        Self::prepare_profiled_with(spec, physical, profiler, false)
    }

    /// `groupwise` keeps groupwise activation data even for a single spectrum (P85).
    pub(super) fn prepare_profiled_with(
        spec: &Spec,
        physical: &PhysicalInputs,
        profiler: &mut RunProfiler,
        groupwise: bool,
    ) -> Result<Self, String> {
        // A spectrum-collapsed artifact is bound to one spectrum; per-step
        // spectra need the groupwise rows so each step collapses on its own.
        let multi_spectrum = physical
            .schedule
            .iter()
            .any(|step| step.spectrum_flux.is_some());
        // P72: a declared unmodeled table resolves to the unmodeled term
        // once, at prepare — the authored options stay on the prepared
        // run so the fingerprint still compares like-for-like; the band
        // emit injects the resolved value where `spec.uncertainty` is read.
        let mut unmodeled_table = None;
        let mut unmodeled_evalspread = None;
        if let Some(options) = &spec.uncertainty {
            if let Some(table) = &options.unmodeled_table {
                let (_u, provenance) = Self::resolve_unmodeled_table(table, spec)?;
                unmodeled_table = Some(provenance);
            }
            if let Some(spread) = &options.unmodeled_evalspread {
                let (_u, provenance) = Self::resolve_unmodeled_evalspread(spread)?;
                unmodeled_evalspread = Some(provenance);
            }
        }
        let mut prepared = Self::prepare_inputs_with_extensions_profiled(
            &spec.library,
            &spec.decay,
            &spec.photon,
            &spec.fission_yields,
            spec.projectile,
            physical.temperature,
            spec.uncertainty.as_ref(),
            spec.radiological.as_ref(),
            spec.damage.as_ref(),
            spec.self_shielding.as_ref(),
            if multi_spectrum || groupwise || spec.fission_yields.energy == "rate_weighted" {
                None
            } else {
                collapsible_spectrum(physical.flux.values())
            },
            Some(&spec.spectrum.structure),
            spec.options.gas,
            profiler,
        )?;
        prepared.unmodeled_table = unmodeled_table;
        prepared.unmodeled_evalspread = unmodeled_evalspread;
        prepared.step_libraries =
            Self::prepare_step_libraries(&spec.step_libraries()?, physical.temperature)?;
        Ok(prepared)
    }

    /// Prepares the inputs from the library, decay, photon and fission options, with none of the
    /// optional extensions.
    pub fn prepare_inputs(
        library_ref: &LibraryRef,
        decay_ref: &DecayRef,
        photon_options: &PhotonOptions,
        fission_options: &FissionYieldOptions,
        projectile: Projectile,
        temperature_K: f64,
    ) -> Result<Self, String> {
        Self::prepare_inputs_with_uncertainty(
            library_ref,
            decay_ref,
            photon_options,
            fission_options,
            projectile,
            temperature_K,
            None,
        )
    }

    /// Prepares the inputs as `prepare_inputs` does, adding the uncertainty options.
    pub fn prepare_inputs_with_uncertainty(
        library_ref: &LibraryRef,
        decay_ref: &DecayRef,
        photon_options: &PhotonOptions,
        fission_options: &FissionYieldOptions,
        projectile: Projectile,
        temperature_K: f64,
        uncertainty_options: Option<&UncertaintyOptions>,
    ) -> Result<Self, String> {
        Self::prepare_inputs_with_extensions(
            library_ref,
            decay_ref,
            photon_options,
            fission_options,
            projectile,
            temperature_K,
            uncertainty_options,
            None,
            None,
            None,
            false,
        )
    }

    /// Prepares the inputs with every optional extension: uncertainty, radiological, damage,
    /// shielding and gas.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_inputs_with_extensions(
        library_ref: &LibraryRef,
        decay_ref: &DecayRef,
        photon_options: &PhotonOptions,
        fission_options: &FissionYieldOptions,
        projectile: Projectile,
        temperature_K: f64,
        uncertainty_options: Option<&UncertaintyOptions>,
        radiological_options: Option<&RadiologicalOptions>,
        damage_options: Option<&DamageOptions>,
        shielding_options: Option<&SelfShieldingOptions>,
        gas: bool,
    ) -> Result<Self, String> {
        let mut profiler = RunProfiler::disabled();
        let temperature_K = Kelvin::new(temperature_K)
            .map_err(|_| "temperature_K must be finite and nonnegative".to_owned())?;
        Self::prepare_inputs_with_extensions_profiled(
            library_ref,
            decay_ref,
            photon_options,
            fission_options,
            projectile,
            temperature_K,
            uncertainty_options,
            radiological_options,
            damage_options,
            shielding_options,
            None,
            None,
            gas,
            &mut profiler,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepare_inputs_with_extensions_profiled(
        library_ref: &LibraryRef,
        decay_ref: &DecayRef,
        photon_options: &PhotonOptions,
        fission_options: &FissionYieldOptions,
        projectile: Projectile,
        temperature_K: Kelvin,
        uncertainty_options: Option<&UncertaintyOptions>,
        radiological_options: Option<&RadiologicalOptions>,
        damage_options: Option<&DamageOptions>,
        shielding_options: Option<&SelfShieldingOptions>,
        collapse_flux: Option<&[f64]>,
        collapse_group_structure: Option<&str>,
        gas: bool,
        profiler: &mut RunProfiler,
    ) -> Result<Self, String> {
        let validation_started = profiler.start();
        if !projectile.is_neutron() && temperature_K.get() != 0.0 {
            return Err(format!(
                "{} prepared runs require temperature_K: 0",
                projectile.name()
            ));
        }
        if !projectile.is_neutron() && !fission_options.files.is_empty() {
            return Err(format!(
                "fission-yield files are not supported for {} activation",
                projectile.name()
            ));
        }
        // P124 decay-only run: an empty library path reads no activation data at all.
        let decay_only = library_ref.path.is_empty();
        if decay_only
            && (uncertainty_options.is_some()
                || shielding_options.is_some()
                || damage_options.is_some()
                || !fission_options.files.is_empty())
        {
            return Err(
                "a decay-only run (empty library.path) cannot carry uncertainty, self_shielding, \
                 damage or fission-yield files"
                    .into(),
            );
        }
        profiler.finish("prepare_validation", validation_started);

        let hashes_started = profiler.start();
        let (library_sha, idx_path, index_text, index_sha) = if decay_only {
            (
                String::new(),
                String::new(),
                "null".to_owned(),
                String::new(),
            )
        } else {
            let library_sha = verify_hash(&library_ref.path, library_ref.sha256.as_deref())?;
            let idx_path = index_path(&library_ref.path);
            let (index_text, index_sha) = read_verified_text(&idx_path, None)?;
            (library_sha, idx_path, index_text, index_sha)
        };
        profiler.finish("input_hash_verification", hashes_started);

        let extensions_started = profiler.start();
        let (response, response_sha) = match &photon_options.response {
            Some(reference) => {
                let (text, sha) = read_verified_text(&reference.path, Some(&reference.sha256))
                    .map_err(|e| format!("photon response: {e}"))?;
                (Some(PhotonResponse::from_json(&text)?), Some(sha))
            }
            None => (None, None),
        };
        let radiological = match radiological_options {
            Some(options) => {
                let (text, sha256) = match crate::radiological::bundled_name(&options.table.path) {
                    Some(name) => {
                        crate::radiological::read_bundled(name, Some(&options.table.sha256))
                    }
                    None => read_verified_text(&options.table.path, Some(&options.table.sha256)),
                }
                .map_err(|error| format!("radiological table: {error}"))?;
                Some(PreparedRadiological {
                    options: options.clone(),
                    sha256,
                    table: PreparedRadiologicalTable::from_json(&text, &options.responses)?,
                })
            }
            None => None,
        };
        let damage = match damage_options {
            Some(options) => {
                let (text, sha256) =
                    read_verified_text(&options.table.path, Some(&options.table.sha256))
                        .map_err(|error| format!("damage table: {error}"))?;
                Some(PreparedDamage {
                    options: options.clone(),
                    sha256,
                    table: PreparedDamageTable::from_json(&text, projectile.name())?,
                })
            }
            None => None,
        };
        let shielding = match shielding_options {
            Some(options) => {
                if !projectile.is_neutron() {
                    return Err(format!(
                        "self_shielding is neutron-only; {} specs cannot declare it",
                        projectile.name()
                    ));
                }
                let (sha256, table) = match &options.table {
                    Some(reference) => {
                        let (text, sha256) =
                            read_verified_text(&reference.path, Some(&reference.sha256))
                                .map_err(|error| format!("self-shielding table: {error}"))?;
                        (
                            Some(sha256),
                            Some(crate::shielding::PreparedShieldTable::from_json(&text)?),
                        )
                    }
                    None => (None, None),
                };
                let mut resonance_sha256 = Vec::new();
                let geometry = match &options.geometry {
                    Some(geometry) => {
                        let mut files = Vec::with_capacity(geometry.resonance_files.len());
                        for reference in &geometry.resonance_files {
                            let (text, sha) =
                                read_verified_text(&reference.path, Some(&reference.sha256))
                                    .map_err(|error| {
                                        format!("self-shielding resonance file: {error}")
                                    })?;
                            resonance_sha256.push(sha);
                            files.push((reference.path.clone(), text));
                        }
                        Some(crate::shielding::PreparedGeometry::from_evaluations(
                            geometry, &files,
                        )?)
                    }
                    None => None,
                };
                let mut evaluation_sha256 = Vec::new();
                let mixture = match &options.mixture {
                    Some(mixture) => {
                        let kind = mixture.data_kind();
                        let mut files = Vec::with_capacity(mixture.data_files().len());
                        for reference in mixture.data_files() {
                            let (text, sha) =
                                read_verified_text(&reference.path, Some(&reference.sha256))
                                    .map_err(|error| {
                                        format!("self-shielding {kind} file: {error}")
                                    })?;
                            evaluation_sha256.push(sha);
                            files.push((reference.path.clone(), text));
                        }
                        Some(crate::shielding::PreparedMixture::from_files(
                            mixture, &files,
                        )?)
                    }
                    None => None,
                };
                Some(PreparedShielding {
                    options: options.clone(),
                    sha256,
                    table,
                    geometry,
                    resonance_sha256,
                    mixture,
                    evaluation_sha256,
                })
            }
            None => None,
        };
        let mut fission_yields = HashMap::new();
        let mut fission_yield_inputs = Vec::with_capacity(fission_options.files.len());
        let fission_parent_selection = fission_options.parent_selection()?;
        for reference in &fission_options.files {
            let (text, sha) = read_verified_text(&reference.path, Some(&reference.sha256))?;
            let parsed =
                fission::parse_text(&text).map_err(|e| format!("{}: {e}", reference.path))?;
            let parent = parsed.parent;
            if fission_options.yield_kind() == fission::YieldKind::Cumulative
                && parsed.cumulative.is_empty()
                && fission_options.selects(parent)
            {
                return Err(format!(
                    "{}: fission_yields.yields 'cumulative' needs MF=8/MT=459, which this evaluation lacks",
                    reference.path
                ));
            }
            if fission_yields.insert(parent, parsed).is_some() {
                return Err(format!(
                    "duplicate fission-yield parent {}_{}",
                    parent.0, parent.1
                ));
            }
            fission_yield_inputs.push((reference.clone(), sha, parent));
        }
        let spontaneous = fission_options
            .spontaneous
            .as_ref()
            .map(load_spontaneous)
            .transpose()?;
        profiler.finish("extension_input_preparation", extensions_started);

        let index_started = profiler.start();
        let index: serde_json::Value =
            serde_json::from_str(&index_text).map_err(|e| e.to_string())?;
        let library_group_structure = index
            .get("groups")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        if group_structure_mismatch(collapse_group_structure, library_group_structure.as_deref()) {
            return Err(format!(
                "spec group structure '{}' does not match activation-library group structure '{}'",
                collapse_group_structure.unwrap_or_default(),
                library_group_structure.as_deref().unwrap_or_default()
            ));
        }
        profiler.finish("index_read_validation", index_started);

        let activation_started = profiler.start();
        let library = if decay_only {
            ActivationLibrary::Absent
        } else {
            // Self-shielding scales each library row's sigma per group inside
            // the unresolved ranges, which requires the groupwise data; the
            // spectrum-collapsed artifact keeps only one value per row.
            let collapse = collapse_flux
                .filter(|_| shielding.is_none() && fission_options.energy != "rate_weighted");
            load_activation_library(&library_ref.path, &library_sha, &index_sha, collapse)?
        };
        profiler.finish("activation_read_validation", activation_started);

        let actual_group_hash = GroupStructure {
            name: library_group_structure
                .clone()
                .unwrap_or_else(|| "custom".into()),
            boundaries_ev: library.boundaries_ev().to_vec(),
        }
        .hash();
        if !decay_only {
            let index_projectile = match index.get("projectile") {
                None | Some(serde_json::Value::Null) => Projectile::Neutron,
                Some(serde_json::Value::String(value)) => Projectile::parse(value)?,
                Some(_) => {
                    return Err("activation-library index projectile must be a string".into())
                }
            };
            if index_projectile != projectile {
                return Err(format!(
                    "spec projectile '{}' does not match activation-library projectile '{}'",
                    projectile.name(),
                    index_projectile.name()
                ));
            }
            match index.get("sha256_npz") {
                Some(serde_json::Value::String(recorded))
                    if !library_sha.eq_ignore_ascii_case(recorded) =>
                {
                    return Err(format!(
                    "activation-library index hash mismatch: index records {recorded}, computed {library_sha}"
                ));
                }
                Some(serde_json::Value::String(_)) => {}
                Some(_) => {
                    return Err("activation-library index sha256_npz must be a string".into())
                }
                None if !projectile.is_neutron() => {
                    return Err("charged activation-library index has no sha256_npz".into());
                }
                None => {}
            }
            if let Some(recorded) = index.get("group_boundary_sha256") {
                let recorded = recorded
                    .as_str()
                    .ok_or("activation-library group_boundary_sha256 must be a string")?;
                if !actual_group_hash.eq_ignore_ascii_case(recorded) {
                    return Err(format!(
                    "activation-library group-boundary hash mismatch: index records {recorded}, computed {actual_group_hash}"
                ));
                }
            } else if !projectile.is_neutron() {
                return Err("charged activation-library index has no group_boundary_sha256".into());
            }
            if !projectile.is_neutron() && library_group_structure.is_none() {
                return Err("charged activation-library index has no named group structure".into());
            }
            if let Some(name) = library_group_structure.as_deref() {
                let canonical = GroupStructure::resolve_named(name)?;
                if let Some(canonical) = canonical {
                    if canonical.boundaries_ev.len() != library.boundaries_ev().len()
                        || canonical
                            .boundaries_ev
                            .iter()
                            .zip(library.boundaries_ev())
                            .any(|(expected, stored)| expected.to_bits() != stored.to_bits())
                    {
                        return Err(format!(
                        "activation-library boundaries do not match declared group structure '{name}'"
                    ));
                    }
                }
            }
            match index.get("temperature_K") {
                Some(value) => {
                    let temperature = value
                        .as_f64()
                        .ok_or("activation-library temperature_K must be numeric")?;
                    if (temperature - temperature_K.get()).abs() > 1e-9 {
                        return Err(format!(
                        "requested temperature {} K does not match library temperature {temperature} K",
                        temperature_K.get()
                    ));
                    }
                }
                None if !projectile.is_neutron() => {
                    return Err("charged activation-library index has no temperature_K".into());
                }
                None => {}
            }
        }
        let library_targets: Vec<(i32, i32)> = if decay_only {
            Vec::new()
        } else {
            library_index_target_keys(&index, &idx_path)?
        };
        // P153: a named parent must have a yield file and fission in the library; refused here, before any output.
        if let Some((_, named)) = &fission_parent_selection {
            for &parent in named {
                if !fission_yields.contains_key(&parent) {
                    return Err(format!(
                        "fission_yields.parents names {}, which has no fission-yield file",
                        name_of(parent.0, parent.1)
                    ));
                }
                let fissionable = library.rows().iter().any(|row| {
                    row.mt == 18 && row.zap == 0 && library_targets.get(row.target) == Some(&parent)
                });
                if !fissionable {
                    return Err(format!(
                        "fission_yields.parents names {}, which is not fissionable in the activation library",
                        name_of(parent.0, parent.1)
                    ));
                }
            }
        }
        let covariance_started = profiler.start();
        let covariance = match uncertainty_options.and_then(|options| options.covariance.as_ref()) {
            Some(covariance_ref) => Some(Self::load_covariance(
                covariance_ref,
                &library_sha,
                &index_sha,
                &actual_group_hash,
                &index,
                &library_targets,
            )?),
            None => None,
        };
        profiler.finish("covariance_read_validation", covariance_started);

        let primary_decay_started = profiler.start();
        let (decay_text, decay_primary_sha) = read_verified_text(&decay_ref.primary, None)?;
        let mut nuclides = decay::parse_text(&decay_text)
            .map_err(|error| format!("{}: {error}", decay_ref.primary))?;
        drop(decay_text);
        profiler.finish("decay_primary_read_parse", primary_decay_started);

        let fallback_decay_started = profiler.start();
        let mut decay_nuclides_from_fallback = 0usize;
        let mut decay_fallback_keys = std::collections::HashSet::new();
        let mut decay_fallback_sha = None;
        if let Some(fallback) = &decay_ref.fallback {
            if !fallback.is_empty() {
                let (fallback_text, sha) = read_verified_text(fallback, None)?;
                decay_fallback_sha = Some(sha);
                for (key, value) in decay::parse_text(&fallback_text)
                    .map_err(|error| format!("{fallback}: {error}"))?
                {
                    if let std::collections::hash_map::Entry::Vacant(entry) = nuclides.entry(key) {
                        entry.insert(value);
                        decay_nuclides_from_fallback += 1;
                        decay_fallback_keys.insert(key);
                    }
                }
            }
        }
        profiler.finish("decay_fallback_read_parse_merge", fallback_decay_started);

        // Curated decay overrides (D6b): source-attributed per-nuclide
        // corrections applied after the primary+fallback merge, before
        // chain construction, so every downstream quantity — rates,
        // activity, heat, photons — inherits the patched constants.
        let mut decay_overrides_sha = None;
        let mut decay_overrides_applied = Vec::new();
        if let Some(overrides_path) = &decay_ref.overrides {
            if !overrides_path.is_empty() {
                let (text, sha) = read_verified_text(overrides_path, None)?;
                let items =
                    decay::parse_overrides(&text).map_err(|e| format!("{overrides_path}: {e}"))?;
                decay_overrides_applied = decay::apply_overrides(&mut nuclides, &items)
                    .map_err(|e| format!("{overrides_path}: {e}"))?;
                decay_overrides_sha = Some(sha);
            }
        }

        let chain_started = profiler.start();
        // P125: spontaneous-fission branches with supplied yields feed their products; without
        // `fission_yields.spontaneous` this is `chain::build` exactly.
        let mut chain = chain::build_with_spontaneous(
            &nuclides,
            spontaneous.as_ref().map(|prepared| &prepared.yields),
        );
        // P92 gas: ensure the five light ground states exist (a stable stand-in when the decay
        // library itself lacks one), then add the alpha/proton decay-gas edges. Both are no-ops
        // when gas is disabled, so chain::build's own output — and every gas-off byte — is
        // untouched (G3).
        let mut gas_missing_light_states: Vec<(i32, i32)> = Vec::new();
        if gas {
            let (augmented, missing) = chain::ensure_light_states(chain);
            chain = augmented;
            for za in &missing {
                nuclides.entry(*za).or_insert_with(|| decay::Nuclide {
                    mat: 0,
                    za: za.0,
                    awr: f64::from(za.0 % 1000),
                    liso: za.1,
                    nst: 1,
                    half_life: 0.0,
                    d_half_life: 0.0,
                    energies: Vec::new(),
                    modes: Vec::new(),
                    spectra: Vec::new(),
                });
            }
            gas_missing_light_states = missing;
            chain::add_gas_decay_edges(&nuclides, &mut chain);
        }
        if let Some(options) = uncertainty_options {
            let known: std::collections::HashSet<_> =
                nuclides.keys().map(|key| name_of(key.0, key.1)).collect();
            for selector in &options.responses {
                if *selector == "activity.total" {
                    continue;
                }
                if let Some(name) = selector.strip_prefix("activity:") {
                    if name != "*" && !known.contains(name) {
                        return Err(format!(
                            "uncertainty response '{selector}' names a nuclide absent from the decay library"
                        ));
                    }
                }
            }
        }
        profiler.finish("chain_construction", chain_started);
        Ok(Self {
            library_path: library_ref.path.clone(),
            library_sha_declared: library_ref.sha256.clone(),
            library_sha,
            index_path: idx_path,
            index_sha,
            index,
            library,
            library_targets,
            decay_primary: decay_ref.primary.clone(),
            decay_primary_sha,
            decay_fallback: decay_ref
                .fallback
                .as_ref()
                .filter(|path| !path.is_empty())
                .cloned(),
            decay_fallback_sha,
            decay_overrides_sha,
            decay_overrides_applied,
            nuclides,
            decay_fallback_keys,
            chain,
            gas_missing_light_states,
            decay_nuclides_from_fallback,
            photon_options: photon_options.clone(),
            response,
            response_sha,
            fission_options: fission_options.clone(),
            fission_yields,
            fission_yield_inputs,
            spontaneous,
            projectile,
            library_group_structure,
            temperature_K,
            uncertainty_options: uncertainty_options.cloned(),
            covariance,
            unmodeled_table: None,
            unmodeled_evalspread: None,
            radiological,
            damage,
            shielding,
            step_libraries: Vec::new(),
            uncertainty_rows: Mutex::default(),
        })
    }

    /// Load and verify the libraries a schedule's `library` overrides name. Each is held to the same index
    /// contract as the base library (hashes, projectile, group structure, temperature), against the projectile
    /// the step declares. Neutron libraries must match the run's temperature; charged-particle libraries are 0 K.
    pub(super) fn prepare_step_libraries(
        step_libraries: &[StepLibrary],
        temperature_K: Kelvin,
    ) -> Result<Vec<PreparedStepLibrary>, String> {
        step_libraries
            .iter()
            .map(|step_library| {
                Self::prepare_step_library(step_library, temperature_K).map_err(|error| {
                    format!("schedule library '{}': {error}", step_library.library.path)
                })
            })
            .collect()
    }

    pub(super) fn prepare_step_library(
        step_library: &StepLibrary,
        temperature_K: Kelvin,
    ) -> Result<PreparedStepLibrary, String> {
        let reference = &step_library.library;
        let projectile = step_library.projectile;
        let library_sha = verify_hash(&reference.path, reference.sha256.as_deref())?;
        let idx_path = index_path(&reference.path);
        let (index_text, index_sha) = read_verified_text(&idx_path, None)?;
        let index: serde_json::Value =
            serde_json::from_str(&index_text).map_err(|e| e.to_string())?;
        let group_structure = index
            .get("groups")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let library = load_activation_library(&reference.path, &library_sha, &index_sha, None)?;
        let index_projectile = match index.get("projectile") {
            None | Some(serde_json::Value::Null) => Projectile::Neutron,
            Some(serde_json::Value::String(value)) => Projectile::parse(value)?,
            Some(_) => return Err("activation-library index projectile must be a string".into()),
        };
        if index_projectile != projectile {
            return Err(format!(
                "step projectile '{}' does not match activation-library projectile '{}'",
                projectile.name(),
                index_projectile.name()
            ));
        }
        match index.get("sha256_npz") {
            Some(serde_json::Value::String(recorded))
                if !library_sha.eq_ignore_ascii_case(recorded) =>
            {
                return Err(format!(
                    "activation-library index hash mismatch: index records {recorded}, computed {library_sha}"
                ));
            }
            Some(serde_json::Value::String(_)) => {}
            Some(_) => return Err("activation-library index sha256_npz must be a string".into()),
            None if !projectile.is_neutron() => {
                return Err("charged activation-library index has no sha256_npz".into());
            }
            None => {}
        }
        let actual_group_hash = GroupStructure {
            name: group_structure.clone().unwrap_or_else(|| "custom".into()),
            boundaries_ev: library.boundaries_ev().to_vec(),
        }
        .hash();
        if let Some(recorded) = index.get("group_boundary_sha256") {
            let recorded = recorded
                .as_str()
                .ok_or("activation-library group_boundary_sha256 must be a string")?;
            if !actual_group_hash.eq_ignore_ascii_case(recorded) {
                return Err(format!(
                    "activation-library group-boundary hash mismatch: index records {recorded}, computed {actual_group_hash}"
                ));
            }
        } else if !projectile.is_neutron() {
            return Err("charged activation-library index has no group_boundary_sha256".into());
        }
        if !projectile.is_neutron() && group_structure.is_none() {
            return Err("charged activation-library index has no named group structure".into());
        }
        if let Some(name) = group_structure.as_deref() {
            if let Some(canonical) = GroupStructure::resolve_named(name)? {
                if canonical.boundaries_ev.len() != library.boundaries_ev().len()
                    || canonical
                        .boundaries_ev
                        .iter()
                        .zip(library.boundaries_ev())
                        .any(|(expected, stored)| expected.to_bits() != stored.to_bits())
                {
                    return Err(format!(
                        "activation-library boundaries do not match declared group structure '{name}'"
                    ));
                }
            }
        }
        let expected_temperature = if projectile.is_neutron() {
            temperature_K.get()
        } else {
            0.0
        };
        match index.get("temperature_K") {
            Some(value) => {
                let temperature = value
                    .as_f64()
                    .ok_or("activation-library temperature_K must be numeric")?;
                if (temperature - expected_temperature).abs() > 1e-9 {
                    return Err(format!(
                        "requested temperature {expected_temperature} K does not match library temperature {temperature} K"
                    ));
                }
            }
            None if !projectile.is_neutron() => {
                return Err("charged activation-library index has no temperature_K".into());
            }
            None => {}
        }
        let library_targets: Vec<(i32, i32)> = library_index_target_keys(&index, &idx_path)?;
        Ok(PreparedStepLibrary {
            reference: reference.clone(),
            projectile,
            library_sha,
            index_path: idx_path,
            index_sha,
            library,
            library_targets,
            group_structure,
        })
    }

    pub(super) fn load_covariance(
        covariance_ref: &HashedFileRef,
        activation_library_sha256: &str,
        activation_index_sha256: &str,
        group_boundary_sha256: &str,
        activation_index: &serde_json::Value,
        activation_targets: &[(i32, i32)],
    ) -> Result<PreparedCovariance, String> {
        let path = &covariance_ref.path;
        let sha256 = verify_hash(path, Some(&covariance_ref.sha256))?;
        let index_path = covariance::index_path(path)?.display().to_string();
        let (index_text, index_sha256) = read_verified_text(&index_path, None)
            .map_err(|error| format!("covariance index: {error}"))?;
        let index: serde_json::Value = serde_json::from_str(&index_text)
            .map_err(|error| format!("cannot parse covariance index {index_path}: {error}"))?;
        let string = |name: &str| {
            index
                .get(name)
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| format!("covariance index {name} must be a string"))
        };
        if string("schema")? != "actinv-covariance-index-1" {
            return Err("unsupported covariance-index schema".into());
        }
        if string("projectile")? != "neutron" {
            return Err("covariance sidecar is not for neutron activation".into());
        }
        for (field, expected) in [
            ("sha256_npz", sha256.as_str()),
            ("activation_library_sha256", activation_library_sha256),
            ("activation_index_sha256", activation_index_sha256),
            ("group_boundary_sha256", group_boundary_sha256),
        ] {
            let recorded = string(field)?;
            if !recorded.eq_ignore_ascii_case(expected) {
                return Err(format!(
                    "covariance index {field} mismatch: records {recorded}, expected {expected}"
                ));
            }
        }
        let covariance_targets = index
            .get("targets")
            .and_then(serde_json::Value::as_array)
            .ok_or("covariance index targets must be an array")?;
        let activation_target_values = activation_index
            .get("targets")
            .and_then(serde_json::Value::as_array)
            .ok_or("activation index targets must be an array")?;
        if covariance_targets.len() != activation_targets.len()
            || activation_target_values.len() != activation_targets.len()
        {
            return Err("covariance and activation target counts differ".into());
        }
        for (target, ((covariance_target, activation_target), &(za, liso))) in covariance_targets
            .iter()
            .zip(activation_target_values)
            .zip(activation_targets)
            .enumerate()
        {
            let cov_integer = |name: &str| {
                covariance_target
                    .get(name)
                    .and_then(serde_json::Value::as_i64)
                    .ok_or_else(|| format!("covariance target {target} {name} must be an integer"))
            };
            let activation_integer = |name: &str| {
                activation_target
                    .get(name)
                    .and_then(serde_json::Value::as_i64)
                    .ok_or_else(|| format!("activation target {target} {name} must be an integer"))
            };
            if cov_integer("target")? != target as i64
                || cov_integer("za")? != i64::from(za)
                || cov_integer("liso")? != i64::from(liso)
                || cov_integer("za")? != activation_integer("za")?
                || cov_integer("liso")? != activation_integer("liso")?
                || cov_integer("mat")? != activation_integer("mat")?
            {
                return Err(format!(
                    "covariance target {target} identity differs from the activation index"
                ));
            }
            for name in ["file", "source_sha256"] {
                let covariance_value = covariance_target
                    .get(name)
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| format!("covariance target {target} {name} must be a string"))?;
                let activation_value = activation_target
                    .get(name)
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| format!("activation target {target} {name} must be a string"))?;
                if covariance_value != activation_value {
                    return Err(format!(
                        "covariance target {target} {name} differs from the activation index"
                    ));
                }
            }
        }
        if memory_inputs_installed() {
            return Err("covariance-based uncertainty needs the covariance file on disk; it is not available for a run whose inputs are held in memory".into());
        }
        // The inventory below needs only the component table; a run's values are read for its own targets later.
        let components = covariance::read_npz_components(path)?;
        let component_count = index
            .get("components")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or("covariance index components must be a nonnegative integer")?;
        if component_count != components.len() {
            return Err(format!(
                "covariance index records {component_count} components but sidecar contains {}",
                components.len()
            ));
        }
        let mut total_lb_counts: BTreeMap<i32, usize> = BTreeMap::new();
        let mut target_component_counts = vec![0usize; activation_targets.len()];
        let mut target_sections = vec![std::collections::BTreeSet::new(); activation_targets.len()];
        let mut target_lb_counts = vec![BTreeMap::new(); activation_targets.len()];
        for (component, stored) in components.iter().enumerate() {
            if stored.target >= activation_targets.len() {
                return Err(format!(
                    "covariance component {component} has out-of-range target {}",
                    stored.target
                ));
            }
            target_component_counts[stored.target] += 1;
            // `mf33_sections` counts MF=33 sections; an appended MF=32 factor is not one.
            if stored.lb != covariance::RELATIVE_FACTOR_LB {
                target_sections[stored.target].insert(stored.mt);
            }
            *target_lb_counts[stored.target]
                .entry(stored.lb)
                .or_default() += 1;
            *total_lb_counts.entry(stored.lb).or_default() += 1;
        }
        let parse_lb_counts = |value: &serde_json::Value, context: &str| {
            let object = value
                .as_object()
                .ok_or_else(|| format!("{context} lb_counts must be an object"))?;
            object
                .iter()
                .map(|(key, value)| {
                    let lb = key
                        .parse::<i32>()
                        .map_err(|_| format!("{context} has invalid LB key '{key}'"))?;
                    let count = value
                        .as_u64()
                        .and_then(|count| usize::try_from(count).ok())
                        .ok_or_else(|| format!("{context} LB={lb} count is invalid"))?;
                    Ok((lb, count))
                })
                .collect::<Result<BTreeMap<_, _>, String>>()
        };
        let indexed_lb_counts = parse_lb_counts(
            index
                .get("lb_counts")
                .ok_or("covariance index has no lb_counts")?,
            "covariance index",
        )?;
        if indexed_lb_counts != total_lb_counts {
            return Err("covariance index LB inventory differs from the sidecar".into());
        }
        for (target, value) in covariance_targets.iter().enumerate() {
            let recorded_components = value
                .get("components")
                .and_then(serde_json::Value::as_u64)
                .and_then(|count| usize::try_from(count).ok())
                .ok_or_else(|| format!("covariance target {target} components is invalid"))?;
            let recorded_sections = value
                .get("mf33_sections")
                .and_then(serde_json::Value::as_u64)
                .and_then(|count| usize::try_from(count).ok())
                .ok_or_else(|| format!("covariance target {target} mf33_sections is invalid"))?;
            let recorded_lb_counts = parse_lb_counts(
                value
                    .get("lb_counts")
                    .ok_or_else(|| format!("covariance target {target} has no lb_counts"))?,
                &format!("covariance target {target}"),
            )?;
            if recorded_components != target_component_counts[target]
                || recorded_sections != target_sections[target].len()
                || recorded_lb_counts != target_lb_counts[target]
            {
                return Err(format!(
                    "covariance target {target} inventory differs from the sidecar"
                ));
            }
        }
        Ok(PreparedCovariance {
            sha256,
            index_path,
            index_sha256,
            index,
            path: path.clone(),
            subset: Mutex::default(),
        })
    }
}
