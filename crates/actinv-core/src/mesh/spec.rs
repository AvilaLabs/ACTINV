//! The mesh spec: its wire format, validation, limits, and the per-cell ordinary spec it expands to.

use super::peak_rss_bytes;
use super::selection::{validate_step_path, RESULT_FIELDS};
use crate::spec::{
    DamageOptions, DecayRef, FissionYieldOptions, HashedFileRef, LibraryRef, Material, Options,
    PhotonOptions, Projectile, RadiologicalOptions, SelfShieldingOptions, Spec, Spectrum, Step,
    SummaryOptions, UncertaintyOptions,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

pub(super) const MESH_SPEC_SCHEMA: &str = "actinv-mesh-spec-1";
pub(super) const MAX_CHUNK_CELLS: usize = 65_536;
pub(super) const MAX_THREADS: usize = 256;

pub(super) fn default_chunk_cells() -> usize {
    64
}

pub(super) fn default_threads() -> usize {
    1
}

pub(super) fn default_true() -> bool {
    true
}

/// A mesh spec document: its schema tag, title, projectile, library and decay references, and
/// materials.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeshSpec {
    pub spec: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub projectile: Projectile,
    pub library: LibraryRef,
    #[serde(default)]
    pub decay: DecayRef,
    pub material: Material,
    pub flux: HashedFileRef,
    pub schedule: Vec<Step>,
    #[serde(default)]
    pub options: Options,
    #[serde(default)]
    pub photon: PhotonOptions,
    #[serde(default)]
    pub fission_yields: FissionYieldOptions,
    #[serde(default)]
    pub uncertainty: Option<UncertaintyOptions>,
    #[serde(default)]
    pub radiological: Option<RadiologicalOptions>,
    #[serde(default)]
    pub damage: Option<DamageOptions>,
    #[serde(default)]
    pub self_shielding: Option<SelfShieldingOptions>,
    /// Per-cell step summary (P122); absent emits nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<SummaryOptions>,
    #[serde(default = "default_chunk_cells")]
    pub chunk_cells: usize,
    #[serde(default = "default_threads")]
    pub threads: usize,
    /// Group cells whose rebinned activation-group flux is byte-identical:
    /// the first solve's serialized result is memoized (capacity
    /// `GROUPING_CACHE_CAP` distinct signatures) and re-emitted verbatim.
    #[serde(default = "default_true")]
    pub group_workloads: bool,
    /// Optional keep-only selection of `RunResult` top-level keys per cell.
    #[serde(default)]
    pub cell_result_fields: Option<Vec<String>>,
    /// Optional peak-RSS guard in bytes; checked after each completed chunk.
    #[serde(default)]
    pub memory_limit_bytes: Option<u64>,
    /// Resume mode: the output file is its own checkpoint. When set, output
    /// is written directly (not via a temporary rename); an existing output
    /// is validated against this spec's fingerprint and completed cells are
    /// not re-solved.
    #[serde(default)]
    pub resume: bool,
    /// Per-cell material overrides: cell id -> material. Cells not listed
    /// solve with the default `material`. The signature that memoizes
    /// identical-flux cells mixes the resolved material bytes in, so an
    /// override can never inherit another material's result.
    #[serde(default)]
    pub materials: Option<HashMap<String, Material>>,
}

impl MeshSpec {
    /// Parses a mesh spec from JSON and validates it, returning the reason when it fails.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let spec: Self =
            serde_json::from_str(text).map_err(|error| format!("mesh spec: {error}"))?;
        spec.validate()?;
        Ok(spec)
    }

    /// Checks the spec's schema tag and fields, returning the reason when one is unsupported or
    /// inconsistent.
    pub fn validate(&self) -> Result<(), String> {
        if self.spec != MESH_SPEC_SCHEMA {
            return Err(format!("unsupported mesh spec version '{}'", self.spec));
        }
        if self.flux.path.is_empty()
            || self.flux.sha256.len() != 64
            || !self
                .flux
                .sha256
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
        {
            return Err("flux requires a path and a 64-hex-digit sha256".into());
        }
        if self.library.path.is_empty() {
            return Err("a mesh spec requires library.path: a decay-only run has no flux".into());
        }
        // Cells carry their own flux: a wall loading has no spectrum reference to scale against,
        // and a partition would force every cell onto the coupled solve.
        if self
            .schedule
            .iter()
            .any(|step| step.wall_loading_MW_m2.is_some() || step.partition.is_some())
        {
            return Err(
                "schedule wall_loading_MW_m2 and partition are not part of actinv-mesh-spec-1"
                    .into(),
            );
        }
        if !(1..=MAX_CHUNK_CELLS).contains(&self.chunk_cells) {
            return Err(format!(
                "chunk_cells must be between 1 and {MAX_CHUNK_CELLS}"
            ));
        }
        if !(1..=MAX_THREADS).contains(&self.threads) {
            return Err(format!("threads must be between 1 and {MAX_THREADS}"));
        }
        if let Some(fields) = &self.cell_result_fields {
            let mut has_plain_steps = false;
            let mut has_dotted_steps = false;
            for field in fields {
                if field == "steps" {
                    has_plain_steps = true;
                    continue;
                }
                if let Some(rest) = field.strip_prefix("steps.") {
                    has_dotted_steps = true;
                    validate_step_path(rest)?;
                    continue;
                }
                if !RESULT_FIELDS.contains(&field.as_str()) {
                    return Err(format!(
                        "cell_result_fields entry '{field}' is not a run-result field"
                    ));
                }
            }
            if has_plain_steps && has_dotted_steps {
                return Err(
                    "cell_result_fields cannot combine 'steps' with a 'steps.<field>' entry".into(),
                );
            }
        }
        if self.memory_limit_bytes.is_some_and(|limit| limit == 0) {
            return Err("memory_limit_bytes must be positive".into());
        }
        // The guard reads Linux peak-RSS accounting; elsewhere it could never fire, so
        // refuse it rather than let a declared safety limit silently do nothing.
        if self.memory_limit_bytes.is_some() && peak_rss_bytes().is_none() {
            return Err(
                "memory_limit_bytes needs peak-RSS accounting (/proc/self/status, Linux), \
                 which this platform does not provide"
                    .into(),
            );
        }

        // A mesh cell's flux is the base projectile's; a step on another library has no cell flux to run against.
        if self
            .schedule
            .iter()
            .any(|step| step.library.is_some() || step.projectile.is_some())
        {
            return Err("mesh schedule steps cannot declare a library override".into());
        }
        if self.schedule.iter().any(|step| step.is_power_driven()) {
            return Err("mesh specs do not support power-driven schedule steps".into());
        }

        // Reuse the ordinary-spec validator for every shared field. The placeholder spectrum
        // is valid by construction and is replaced with each rebinned cell before execution.
        self.cell_spec(vec![1.0, 2.0], vec![0.0], &self.material)
            .validate()?;
        if let Some(overrides) = &self.materials {
            for (cell_id, material) in overrides {
                self.cell_spec(vec![1.0, 2.0], vec![0.0], material)
                    .validate()
                    .map_err(|error| format!("materials['{cell_id}']: {error}"))?;
            }
        }
        Ok(())
    }

    /// Canonical SHA-256 of the spec content that determines output bytes.
    /// Scheduling (`threads`, `chunk_cells`), the resume flag and the memory
    /// guard do not change emitted records, so they are excluded: a resumed
    /// run may legitimately carry different values for them.
    pub fn fingerprint_sha256(&self) -> Result<String, String> {
        let mut value = serde_json::to_value(self).map_err(|error| error.to_string())?;
        let object = value
            .as_object_mut()
            .ok_or("mesh spec did not serialize as an object")?;
        for key in ["resume", "threads", "chunk_cells", "memory_limit_bytes"] {
            object.remove(key);
        }
        let canonical = serde_json::to_string(&value).map_err(|error| error.to_string())?;
        let digest = Sha256::digest(canonical.as_bytes());
        Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
    }

    pub(super) fn cell_spec(
        &self,
        boundaries_eV: Vec<f64>,
        flux_per_group: Vec<f64>,
        material: &Material,
    ) -> Spec {
        Spec {
            spec: "actinv-spec-1".into(),
            title: self.title.clone(),
            projectile: self.projectile,
            library: self.library.clone(),
            decay: self.decay.clone(),
            material: material.clone(),
            spectrum: Spectrum {
                structure: "custom".into(),
                flux_per_group,
                total: None,
                boundaries_eV: Some(boundaries_eV),
                descending: false,
                // P93: the flux channel's mesh input is the flux file's own
                // (pre-rebin) source groups, carried separately via
                // `MeshFluxOrigin`; this rebinned spectrum never carries it.
                relative_error: None,
                rebin: None,
                wall_loading_MW_m2: None,
            },
            schedule: self.schedule.clone(),
            options: self.options.clone(),
            photon: self.photon.clone(),
            fission_yields: self.fission_yields.clone(),
            uncertainty: self.uncertainty.clone(),
            radiological: self.radiological.clone(),
            damage: self.damage.clone(),
            self_shielding: self.self_shielding.clone(),
            summary: self.summary.clone(),
            pathways: None,
            kerma: None,
            overrides: Vec::new(),
        }
    }
}
