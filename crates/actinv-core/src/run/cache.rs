//! The single-slot prepared-input cache and the fingerprint that decides a hit.
use super::*;

/// P51: single-slot prepared-input cache. A `PreparedRun` gathers every
/// data-file-derived input a solve needs (activation library, covariance,
/// decay tables, photon/fission/radiological/damage/shielding preparations,
/// chain); none of it depends on the spec's material or schedule. The slot is
/// keyed by a fingerprint of every input that determines it — spec-side
/// references/options plus the resolved content sha256 of each referenced
/// file — so a hit reuses preparation only when every file is unchanged, and
/// a changed file is a miss that revalidates. One slot bounds worker memory.
///
/// P85: the slot also records a base fingerprint that leaves out the spectrum's flux values. When a
/// miss differs from the slot only in the spectrum, the slot is re-prepared with groupwise activation
/// data and then serves every spectrum with that base fingerprint, collapsing each run's own flux in
/// memory instead of building and writing a spectrum-collapsed artifact per spectrum.
#[derive(Default)]
pub struct PreparedCache {
    slot: Option<(String, PreparedRun)>,
    base: Option<String>,
    groupwise: bool,
    last_hit: bool,
    last_fingerprint_ms: f64,
}

impl PreparedCache {
    /// An empty cache.
    pub fn new() -> Self {
        Self::default()
    }
    /// Whether the most recent `run_with_cache` reused the slot.
    pub fn last_hit(&self) -> bool {
        self.last_hit
    }
    /// Time spent fingerprinting inputs on the most recent call — the only
    /// preparation a warm request pays.
    pub fn last_fingerprint_ms(&self) -> f64 {
        self.last_fingerprint_ms
    }
    /// The preparation the most recent `run_with_cache` used.
    pub fn prepared(&self) -> Option<&PreparedRun> {
        self.slot.as_ref().map(|(_, prepared)| prepared)
    }
}

fn fingerprint_file(path: &str) -> Result<serde_json::Value, String> {
    Ok(serde_json::json!({"path": path, "sha256": file_sha256(path)?}))
}

/// The full fingerprint, and the base fingerprint without the spectrum's flux values and total and
/// without the collapse flux (P85).
fn prepared_fingerprint(
    spec: &Spec,
    physical: &PhysicalInputs,
) -> Result<(String, String), String> {
    let multi_spectrum = physical
        .schedule
        .iter()
        .any(|step| step.spectrum_flux.is_some());
    let collapse = if multi_spectrum || spec.fission_yields.energy == "rate_weighted" {
        None
    } else {
        collapsible_spectrum(physical.flux.values())
    };
    let mut files = Vec::new();
    // A decay-only spec (P124) has no library file to fingerprint.
    if !spec.library.path.is_empty() {
        files.push(fingerprint_file(&spec.library.path)?);
    }
    files.push(fingerprint_file(&spec.decay.primary)?);
    if let Some(path) = spec.decay.fallback.as_ref().filter(|p| !p.is_empty()) {
        files.push(fingerprint_file(path)?);
    }
    if let Some(covariance) = spec
        .uncertainty
        .as_ref()
        .and_then(|options| options.covariance.as_ref())
    {
        files.push(fingerprint_file(&covariance.path)?);
    }
    if let Some(response) = spec.photon.response.as_ref() {
        files.push(fingerprint_file(&response.path)?);
    }
    for file in &spec.fission_yields.files {
        files.push(fingerprint_file(&file.path)?);
    }
    let step_libraries = spec.step_libraries()?;
    for step_library in &step_libraries {
        files.push(fingerprint_file(&step_library.library.path)?);
    }
    if let Some(spontaneous) = spec.fission_yields.spontaneous.as_ref() {
        for file in spontaneous
            .files
            .iter()
            .chain(&spontaneous.nubar_endf)
            .chain(&spontaneous.nubar_table)
        {
            files.push(fingerprint_file(&file.path)?);
        }
    }
    if let Some(options) = spec.radiological.as_ref() {
        match crate::radiological::bundled_name(&options.table.path) {
            Some(name) => files.push(serde_json::json!({
                "path": options.table.path,
                "sha256": crate::radiological::bundled_sha256(name)?,
            })),
            None => files.push(fingerprint_file(&options.table.path)?),
        }
    }
    if let Some(options) = spec.damage.as_ref() {
        files.push(fingerprint_file(&options.table.path)?);
    }
    if let Some(options) = spec.self_shielding.as_ref() {
        if let Some(table) = &options.table {
            files.push(fingerprint_file(&table.path)?);
        }
        if let Some(geometry) = &options.geometry {
            for reference in &geometry.resonance_files {
                files.push(fingerprint_file(&reference.path)?);
            }
        }
        if let Some(mixture) = &options.mixture {
            for reference in mixture.data_files() {
                files.push(fingerprint_file(&reference.path)?);
            }
        }
    }
    let mut canonical = serde_json::json!({
        "library": spec.library,
        "decay": spec.decay,
        "photon": spec.photon,
        "fission_yields": spec.fission_yields,
        "projectile": spec.projectile.name(),
        "temperature_K": physical.temperature.get(),
        "uncertainty": spec.uncertainty,
        "radiological": spec.radiological,
        "damage": spec.damage,
        "self_shielding": spec.self_shielding,
        "spectrum": spec.spectrum,
        // options.gas changes what PreparedRun.chain contains (light-state stand-ins and their
        // decay edges), unlike every other options.* field, which only affects how a prepared
        // chain is solved. It must be part of the cache key or a worker session could reuse a
        // gas-off PreparedRun for a gas-on spec sharing the same library/decay/etc (or the
        // reverse), silently omitting or fabricating gas output.
        "gas": spec.options.gas,
        "multi_spectrum": multi_spectrum,
        "collapse_flux": collapse
            .map(|flux| flux.iter().map(|v| v.to_bits()).collect::<Vec<u64>>()),
        "files": files,
    });
    // Present only for a schedule that switches library, so every other fingerprint is unchanged.
    if !step_libraries.is_empty() {
        canonical["step_libraries"] = serde_json::Value::Array(
            step_libraries
                .iter()
                .map(|step_library| {
                    serde_json::json!({
                        "library": step_library.library.path,
                        "sha256": step_library.library.sha256,
                        "projectile": step_library.projectile.name(),
                    })
                })
                .collect(),
        );
    }
    let full = format!("{:x}", Sha256::digest(canonical.to_string().as_bytes()));
    let object = canonical
        .as_object_mut()
        .ok_or("prepared fingerprint is not an object")?;
    object.remove("multi_spectrum");
    object.remove("collapse_flux");
    if let Some(spectrum) = object
        .get_mut("spectrum")
        .and_then(serde_json::Value::as_object_mut)
    {
        spectrum.remove("flux_per_group");
        spectrum.remove("total");
    }
    let base = format!("{:x}", Sha256::digest(canonical.to_string().as_bytes()));
    Ok((full, base))
}

/// Runs a spec from the given entry point, reusing the cache's prepared inputs when the spec's
/// fingerprint matches.
pub fn run_with_cache(
    spec: &Spec,
    entry_point: &str,
    cache: &mut PreparedCache,
) -> Result<RunResult, String> {
    let started = crate::clock::Instant::now();
    let mut profiler = RunProfiler::from_environment();
    let physical = spec.physical_inputs()?;
    let fingerprint_started = crate::clock::Instant::now();
    let (fingerprint, base) = prepared_fingerprint(spec, &physical)?;
    cache.last_fingerprint_ms = fingerprint_started.elapsed().as_secs_f64() * 1e3;
    let same_base = cache.slot.is_some() && cache.base.as_deref() == Some(base.as_str());
    let hit = if cache.groupwise {
        same_base
    } else {
        matches!(cache.slot.as_ref(), Some((stored, _)) if *stored == fingerprint)
    };
    cache.last_hit = hit;
    if !hit {
        // Only the spectrum changed: prepare groupwise data that serve every spectrum (P85).
        let groupwise = same_base;
        let prepared =
            PreparedRun::prepare_profiled_with(spec, &physical, &mut profiler, groupwise)?;
        cache.slot = Some((fingerprint, prepared));
        cache.base = Some(base);
        cache.groupwise = groupwise;
    }
    let prepared = &cache.slot.as_ref().expect("cache slot populated").1;
    let result = prepared.run_started_profiled(
        spec,
        &physical,
        entry_point,
        started,
        &mut profiler,
        None,
        None,
    )?;
    profiler.emit(started.elapsed());
    Ok(result)
}
