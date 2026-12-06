#![allow(non_snake_case)] // field names are the JSON wire format (boundaries_eV, temperature_K)
//! `actinv-spec-1`: the one problem description the CLI, the Python API and the harness all consume.
//! Unknown fields are an error (`deny_unknown_fields`) — a misspelt option must never be silently ignored.
use crate::pathways::PathwayOptions;
use crate::quantity::{
    AtomsPerGram, ElectronVolts, EnergyBoundaries, FluxMultiplier, Grams, GroupFluxes, Kelvin,
    Seconds,
};
pub use actinv_data::activation::Projectile;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod data_refs;
mod fission;
mod material;
mod options;
mod photon;
mod physical;
mod schedule;
mod self_shielding;
mod spectrum;
mod uncertainty;

pub use data_refs::*;
pub use fission::*;
pub use material::*;
pub use options::*;
pub use photon::*;
pub(crate) use physical::*;
pub use schedule::*;
pub use self_shielding::*;
pub use spectrum::*;
pub use uncertainty::*;

/// An `actinv-spec-1` problem document: material, spectrum, schedule, data references and output
/// options.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub spec: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub projectile: Projectile,
    /// Omitted (or an empty `path`) only for a decay-only run: every schedule step must then have
    /// zero flux, and chain building uses the decay data alone.
    #[serde(default)]
    pub library: LibraryRef,
    #[serde(default)]
    pub decay: DecayRef,
    pub material: Material,
    /// May be omitted for a decay-only run; the zero-flux placeholder is never read.
    #[serde(default = "placeholder_spectrum")]
    pub spectrum: Spectrum,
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
    /// Complete per-step inventory report (`steps[].summary`); absent emits nothing and is
    /// byte-identical to pre-P122 output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<SummaryOptions>,
    /// Opt-in full pathways/routes analysis (P127). Absence is byte-identical to pre-P127 output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pathways: Option<PathwayOptions>,
    /// P126: groupwise kerma table; required by power-driven steps and, when present, adds a
    /// per-step `kerma` block to the result. Absent from any spec echo when not declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kerma: Option<KermaOptions>,
    /// FISPACT-II `OVER` parity (P124): named per-nuclide replacements of one-group cross sections
    /// and half-lives, and of their declared uncertainties. Absent = the library data as built.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overrides: Vec<NamedOverride>,
}

/// A hash-pinned file reference needs a path and a 64-hex-digit sha256.
fn check_hashed_ref(reference: &HashedFileRef, what: &str) -> Result<(), String> {
    if reference.path.is_empty()
        || reference.sha256.len() != 64
        || !reference
            .sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(format!("{what} requires a path and a 64-hex-digit sha256"));
    }
    Ok(())
}

/// Parse a scale-map key as an explicit nuclide (an element key like "Fe"
/// is rejected); returns the (za, liso) identity for solver use.
fn scale_nuclide_key(raw: &str, field: &str) -> Result<(i32, i32), String> {
    match actinv_data::composition::material_key(raw)
        .map_err(|error| format!("{field} key '{raw}': {error}"))?
    {
        actinv_data::composition::MaterialKey::Nuclide { za, liso, .. } => Ok((za, liso)),
        _ => Err(format!(
            "{field} key '{raw}' must be an explicit nuclide, e.g. 'Mn56'"
        )),
    }
}

impl Spec {
    /// Parses a spec from JSON and validates it, returning the reason when it fails.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let s: Self = serde_json::from_str(text)
            .map_err(|e| format!("spec: {}", with_suggestion(&e.to_string())))?;
        s.validate()?;
        Ok(s)
    }
    /// Checks the spec's version tag and fields, returning the reason when one is unsupported or
    /// inconsistent.
    pub fn validate(&self) -> Result<(), String> {
        if self.spec != "actinv-spec-1" {
            return Err(format!(
                "unsupported spec version '{}'; this ACTINV reads \"spec\": \"actinv-spec-1\"",
                self.spec
            ));
        }
        if self.material.composition.is_empty() {
            return Err("material.composition is empty".into());
        }
        if !self.material.mass_g.is_finite() || self.material.mass_g <= 0.0 {
            return Err("material.mass_g must be positive".into());
        }
        if let Some(density) = self.material.density_g_cm3 {
            if !density.is_finite() || density <= 0.0 {
                return Err("material.density_g_cm3 must be finite and positive".into());
            }
        }
        if let Some(summary) = &self.summary {
            if !(1..=256).contains(&summary.dominant_top) {
                return Err("summary.dominant_top must be between 1 and 256".into());
            }
            if !summary.min_atoms.is_finite() || summary.min_atoms < 0.0 {
                return Err("summary.min_atoms must be a finite value >= 0".into());
            }
        }
        if self.library.path.is_empty() {
            if self.schedule.iter().any(Step::irradiates) {
                return Err(
                    "library.path is empty: an activation library may be omitted only when \
                     every schedule step has zero flux (a decay-only run)"
                        .into(),
                );
            }
            self.validate_decay_only()?;
        }
        if let Some(hash) = &self.library.sha256 {
            if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err("library.sha256 must contain 64 hexadecimal digits".into());
            }
        }
        if let Some(uncertainty) = &self.uncertainty {
            let flux_only = uncertainty.channels.len() == 1 && uncertainty.channels[0] == "flux";
            match &uncertainty.covariance {
                Some(covariance) => {
                    if covariance.path.is_empty()
                        || covariance.sha256.len() != 64
                        || !covariance
                            .sha256
                            .bytes()
                            .all(|byte| byte.is_ascii_hexdigit())
                    {
                        return Err(
                            "uncertainty.covariance requires a path and a 64-hex-digit sha256"
                                .into(),
                        );
                    }
                }
                None if flux_only => {}
                None => {
                    return Err(
                        "uncertainty.covariance is required unless channels is exactly [\"flux\"]"
                            .into(),
                    );
                }
            }
            if !uncertainty.confidence_level.is_finite()
                || !(0.0..1.0).contains(&uncertainty.confidence_level)
                || uncertainty.confidence_level == 0.0
            {
                return Err(
                    "uncertainty.confidence_level must be strictly between zero and one".into(),
                );
            }
            let mut selectors = std::collections::HashSet::new();
            let mut seen_channels = std::collections::HashSet::new();
            for channel in &uncertainty.channels {
                match channel.as_str() {
                    "cross_section_mf33" | "decay_constants" | "fission_yields" | "flux" => {}
                    "uncovered_remainder" => {
                        return Err(
                            "uncertainty.channels cannot request uncovered_remainder; it is always named, never propagated"
                                .into(),
                        );
                    }
                    other => {
                        return Err(format!("unknown uncertainty channel '{other}'"));
                    }
                }
                if !seen_channels.insert(channel.as_str()) {
                    return Err(format!("duplicate uncertainty channel '{channel}'"));
                }
            }
            for selector in &uncertainty.responses {
                let valid = matches!(
                    selector.as_str(),
                    "heat.total"
                        | "heat.alpha"
                        | "heat.beta"
                        | "heat.gamma"
                        | "activity:*"
                        | "activity.total"
                ) || selector
                    .strip_prefix("activity:")
                    .is_some_and(|nuclide| !nuclide.is_empty() && nuclide != "*");
                if !valid {
                    return Err(format!(
                        "unknown uncertainty response selector '{selector}'"
                    ));
                }
                if !selectors.insert(selector) {
                    return Err(format!(
                        "duplicate uncertainty response selector '{selector}'"
                    ));
                }
            }
            if let Some(voi) = &uncertainty.voi {
                if !(1..=256).contains(&voi.top) {
                    return Err("uncertainty.voi.top must be between 1 and 256".into());
                }
            }
            if let Some(isomer) = &uncertainty.isomer {
                if let Some(top) = isomer.top {
                    if !(1..=256).contains(&top) {
                        return Err("uncertainty.isomer.top must be between 1 and 256".into());
                    }
                }
            }
            if let Some(design) = &uncertainty.design {
                if let Some(top) = design.top {
                    if !(1..=256).contains(&top) {
                        return Err("uncertainty.design.top must be between 1 and 256".into());
                    }
                }
            }
            if let Some(u) = uncertainty.unmodeled_relative {
                if !u.is_finite() || u < 0.0 {
                    return Err("uncertainty.unmodeled_relative must be a finite value >= 0".into());
                }
            }
            if let Some(table) = &uncertainty.unmodeled_table {
                if uncertainty.unmodeled_relative.is_some() {
                    return Err("uncertainty.unmodeled_table and unmodeled_relative are mutually exclusive — declare one source for the unmodeled term".into());
                }
                if table.path.is_empty()
                    || table.sha256.len() != 64
                    || !table.sha256.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    return Err(
                        "uncertainty.unmodeled_table requires a path and a 64-hex-digit sha256"
                            .into(),
                    );
                }
                if table.key.as_deref().is_some_and(|k| k.is_empty()) {
                    return Err(
                        "uncertainty.unmodeled_table.key must be non-empty when present".into(),
                    );
                }
                if let Some(u) = table.fallback {
                    if !u.is_finite() || u < 0.0 {
                        return Err(
                            "uncertainty.unmodeled_table.fallback must be a finite value >= 0"
                                .into(),
                        );
                    }
                }
            }
            if let Some(spread) = &uncertainty.unmodeled_evalspread {
                if uncertainty.unmodeled_relative.is_some() || uncertainty.unmodeled_table.is_some()
                {
                    return Err("uncertainty.unmodeled_evalspread is mutually exclusive with unmodeled_relative and unmodeled_table — declare one source for the unmodeled term".into());
                }
                if spread.path.is_empty()
                    || spread.sha256.len() != 64
                    || !spread.sha256.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    return Err(
                        "uncertainty.unmodeled_evalspread requires a path and a 64-hex-digit sha256"
                            .into(),
                    );
                }
            }
            if !self.projectile.is_neutron() {
                return Err("MF=33 uncertainty is supported only for neutron activation".into());
            }
        }
        if let Some(radiological) = &self.radiological {
            if radiological.table.path.is_empty()
                || radiological.table.sha256.len() != 64
                || !radiological
                    .table
                    .sha256
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit())
            {
                return Err("radiological.table requires a path and a 64-hex-digit sha256".into());
            }
            if let Some(name) = crate::radiological::bundled_name(&radiological.table.path) {
                crate::radiological::bundled_table(name)?;
            }
            let mut selectors = std::collections::HashSet::new();
            for selector in &radiological.responses {
                if selector.trim().is_empty() {
                    return Err("radiological response selectors must be nonempty".into());
                }
                if !selectors.insert(selector) {
                    return Err(format!(
                        "duplicate radiological response selector '{selector}'"
                    ));
                }
            }
            // The bundled table is in memory, so a mistyped selector fails here, not mid-run.
            if let Some(name) = crate::radiological::bundled_name(&radiological.table.path) {
                crate::radiological::validate_bundled_selectors(name, &radiological.responses)?;
            }
        }
        if let Some(damage) = &self.damage {
            if damage.table.path.is_empty()
                || damage.table.sha256.len() != 64
                || !damage
                    .table
                    .sha256
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit())
            {
                return Err("damage.table requires a path and a 64-hex-digit sha256".into());
            }
            for (key, value) in &damage.displacement_energy_eV {
                match actinv_data::composition::material_key(key) {
                    Ok(actinv_data::composition::MaterialKey::Element(symbol))
                        if *key == symbol => {}
                    Ok(_) => {
                        return Err(format!(
                            "damage.displacement_energy_eV key '{key}' is not an element symbol"
                        ));
                    }
                    Err(error) => {
                        return Err(format!(
                            "damage.displacement_energy_eV key '{key}': {error}"
                        ));
                    }
                }
                if !value.is_finite() || *value <= 0.0 {
                    return Err(format!(
                        "damage.displacement_energy_eV for '{key}' must be finite and positive"
                    ));
                }
            }
        }
        if let Some(kerma) = &self.kerma {
            if kerma.table.path.is_empty()
                || kerma.table.sha256.len() != 64
                || !kerma
                    .table
                    .sha256
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit())
            {
                return Err("kerma.table requires a path and a 64-hex-digit sha256".into());
            }
            if !kerma.power_tolerance.is_finite()
                || kerma.power_tolerance <= 0.0
                || kerma.power_tolerance >= 1.0
            {
                return Err("kerma.power_tolerance must be in the open interval (0, 1)".into());
            }
            if !(1..=4096).contains(&kerma.max_substeps) {
                return Err("kerma.max_substeps must be between 1 and 4096".into());
            }
            if kerma.top == 0 {
                return Err("kerma.top must be at least 1".into());
            }
        }
        if self.schedule.iter().any(Step::is_power_driven) {
            if self.kerma.is_none() {
                return Err("a power-driven schedule step requires a kerma section".into());
            }
            if self.uncertainty.is_some() {
                return Err(
                    "power-driven schedule steps cannot be combined with uncertainty".into(),
                );
            }
            if self.options.screen.is_some() {
                return Err(
                    "power-driven schedule steps cannot be combined with options.screen".into(),
                );
            }
            if self.options.fission.is_some() {
                return Err(
                    "power-driven schedule steps cannot be combined with options.fission: the \
                     fission count integrates one flux multiplier per step, not the solved \
                     sub-interval multipliers"
                        .into(),
                );
            }
            if self.pathways.is_some() {
                return Err(
                    "power-driven schedule steps cannot be combined with pathways: the routes \
                     analysis records one matrix per step, not one per solved sub-interval"
                        .into(),
                );
            }
        }
        if self.pathways.is_some() && self.schedule.iter().any(Step::has_partition) {
            return Err(
                "schedule partition cannot be combined with pathways: the routes analysis \
                 integrates the step matrices and does not see the instantaneous split"
                    .into(),
            );
        }
        if self.decay.primary.is_empty() {
            return Err("decay.primary is empty".into());
        }
        if self
            .decay
            .overrides
            .as_deref()
            .map(str::is_empty)
            .unwrap_or(false)
        {
            return Err("decay.overrides is present but empty".into());
        }
        if self
            .material
            .composition
            .values()
            .any(|value| !value.is_finite() || *value < 0.0)
            || self.material.composition.values().sum::<f64>() <= 0.0
        {
            return Err(
                "material.composition values must be finite and nonnegative with a positive total"
                    .into(),
            );
        }
        actinv_data::composition::validate_material_keys(&self.material.composition)?;
        match self.material.basis.as_str() {
            "wt_percent" | "atom_fraction" | "atoms_per_g" => {}
            b => {
                return Err(format!(
                    "unknown material.basis '{b}'; use wt_percent, atom_fraction or atoms_per_g"
                ))
            }
        }
        if self.schedule.is_empty() {
            return Err("schedule is empty".into());
        }
        for (index, st) in self.schedule.iter().enumerate() {
            // Every message below names the step it is about.
            let check_step = || -> Result<(), String> {
                let d = parse_duration(&st.dt).map_err(|e| format!("dt: {e}"))?;
                if !d.is_finite() || d < 0.0 {
                    return Err(format!("dt: negative duration '{}'", st.dt));
                }
                if !st.flux.is_finite() || st.flux < 0.0 {
                    return Err("flux multiplier must be finite and nonnegative".into());
                }
                if st.power_W_cm3.is_some() && st.power_W_per_g.is_some() {
                    return Err(
                    "schedule step declares both power_W_cm3 and power_W_per_g; they are mutually exclusive"
                        .into(),
                );
                }
                if st.is_power_driven() && st.flux != 0.0 {
                    return Err(
                    "schedule step declares both flux and a power target (power_W_cm3 / power_W_per_g); they are mutually exclusive"
                        .into(),
                );
                }
                for (name, power) in [
                    ("power_W_cm3", st.power_W_cm3),
                    ("power_W_per_g", st.power_W_per_g),
                ] {
                    if power.is_some_and(|value| !value.is_finite() || value <= 0.0) {
                        return Err(format!(
                            "schedule step {name} must be finite and positive; cool with flux 0"
                        ));
                    }
                }
                if st.power_W_cm3.is_some() && self.material.density_g_cm3.is_none() {
                    return Err(
                    "schedule step power_W_cm3 requires material.density_g_cm3 (or use power_W_per_g)"
                        .into(),
                );
                }
                if let Some(wall) = st.wall_loading_MW_m2 {
                    if st.is_power_driven() {
                        return Err(
                        "schedule step declares both wall_loading_MW_m2 and a power target (power_W_cm3 / power_W_per_g); they are mutually exclusive"
                            .into(),
                    );
                    }
                    if st.flux != 0.0 {
                        return Err(
                        "a schedule step declares both flux and wall_loading_MW_m2; give exactly one"
                            .into(),
                    );
                    }
                    if !wall.is_finite() || wall < 0.0 {
                        return Err("wall_loading_MW_m2 must be finite and nonnegative".into());
                    }
                }
                if let Some(step_spectrum) = &st.spectrum {
                    step_spectrum.check_rebin("schedule step spectrum")?;
                }
                if let Some(partition) = st
                    .partition
                    .as_ref()
                    .filter(|partition| !partition.is_empty())
                {
                    let mut elements = std::collections::HashSet::new();
                    for (key, kept) in partition {
                        match actinv_data::composition::material_key(key) {
                            Ok(actinv_data::composition::MaterialKey::Element(symbol)) => {
                                if !elements.insert(symbol) {
                                    return Err(format!(
                                        "schedule partition names element '{key}' more than once"
                                    ));
                                }
                            }
                            Ok(actinv_data::composition::MaterialKey::Nuclide { .. }) => {
                                return Err(format!(
                                    "schedule partition key '{key}' must name an element"
                                ));
                            }
                            Err(error) => {
                                return Err(format!("schedule partition key '{key}': {error}"));
                            }
                        }
                        if !kept.is_finite() || !(0.0..=1.0).contains(kept) {
                            return Err(format!(
                                "schedule partition fraction for '{key}' must lie in [0, 1]"
                            ));
                        }
                    }
                    if self.options.mode == "trace" {
                        return Err(
                        "schedule partition is not supported with options.mode 'trace': the trace \
                         formulation holds the bulk material undepleted; use 'coupled' or 'auto'"
                            .into(),
                    );
                    }
                }
                if let Some(feed) = &st.feed {
                    for (key, rate) in feed {
                        match actinv_data::composition::material_key(key) {
                            Ok(actinv_data::composition::MaterialKey::Nuclide { .. }) => {}
                            Ok(actinv_data::composition::MaterialKey::Element(_)) => {
                                return Err(format!(
                                    "schedule feed key '{key}' must name an explicit nuclide"
                                ));
                            }
                            Err(error) => {
                                return Err(format!("schedule feed key '{key}': {error}"));
                            }
                        }
                        if !rate.is_finite() || *rate < 0.0 {
                            return Err(format!(
                                "schedule feed rate for '{key}' must be finite and nonnegative"
                            ));
                        }
                    }
                }
                if let Some(removal) = &st.removal {
                    for (key, rate) in removal {
                        if let Err(error) = actinv_data::composition::material_key(key) {
                            return Err(format!("schedule removal key '{key}': {error}"));
                        }
                        if !rate.is_finite() || *rate < 0.0 {
                            return Err(format!(
                                "schedule removal rate for '{key}' must be finite and nonnegative"
                            ));
                        }
                    }
                }
                Ok(())
            };
            check_step().map_err(|e| format!("schedule[{index}]: {e}"))?;
        }
        self.resolve_step_libraries()?;
        if let Some(feature) = self.step_library_conflict() {
            return Err(format!(
                "schedule step library overrides cannot be combined with {feature}"
            ));
        }
        match self.options.mode.as_str() {
            "auto" | "trace" | "coupled" => {}
            m => return Err(format!("unknown options.mode '{m}'")),
        }
        match self.options.prune.as_str() {
            "rate" | "reach" | "none" => {}
            p => return Err(format!("unknown options.prune '{p}'")),
        }
        if let Some(screen) = &self.options.screen {
            if !screen.bmin_atoms_per_g.is_finite() || screen.bmin_atoms_per_g < 0.0 {
                return Err(
                    "options.screen.bmin_atoms_per_g must be finite and nonnegative".into(),
                );
            }
            if self.options.prune != "rate" {
                return Err(
                    "options.screen requires prune 'rate' — a zero bound from disabled \
                     pruning is not a certificate"
                        .into(),
                );
            }
        }
        if !self.options.bmin_atoms_per_g.is_finite() || self.options.bmin_atoms_per_g < 0.0 {
            return Err("options.bmin_atoms_per_g must be finite and nonnegative".into());
        }
        if self.options.gas {
            if self.uncertainty.is_some() {
                return Err("options.gas cannot be combined with uncertainty".into());
            }
            if !self.projectile.is_neutron() {
                return Err(format!(
                    "options.gas is supported only for neutron activation, not {}",
                    self.projectile.name()
                ));
            }
        }
        if let Some(fission) = &self.options.fission {
            if !fission.energy_per_fission_MeV.is_finite() || fission.energy_per_fission_MeV <= 0.0
            {
                return Err(
                    "options.fission.energy_per_fission_MeV must be finite and positive".into(),
                );
            }
        }
        if !self.options.temperature_K.is_finite() || self.options.temperature_K < 0.0 {
            return Err("options.temperature_K must be finite and nonnegative".into());
        }
        if !matches!(self.options.cram_order, 16 | 48) {
            return Err("options.cram_order must be 16 or 48".into());
        }
        if let Some(scales) = &self.options.rate_scale {
            for (key, factor) in scales {
                if key.parse::<usize>().is_err() {
                    return Err(format!(
                        "options.rate_scale key '{key}' is not a library row index"
                    ));
                }
                if !factor.is_finite() || *factor <= 0.0 {
                    return Err(format!(
                        "options.rate_scale['{key}'] must be finite and positive"
                    ));
                }
            }
        }
        if let Some(scales) = &self.options.decay_scale {
            for (key, factor) in scales {
                scale_nuclide_key(key, "options.decay_scale")?;
                if !factor.is_finite() || *factor <= 0.0 {
                    return Err(format!(
                        "options.decay_scale['{key}'] must be finite and positive"
                    ));
                }
            }
        }
        if let Some(scales) = &self.options.yield_scale {
            for (key, factor) in scales {
                let (parent, product) = key.split_once(':').ok_or_else(|| {
                    format!(
                        "options.yield_scale key '{key}' must be \
                         '<parent>:<product>' nuclide names"
                    )
                })?;
                scale_nuclide_key(parent, "options.yield_scale")?;
                scale_nuclide_key(product, "options.yield_scale")?;
                if !factor.is_finite() || *factor <= 0.0 {
                    return Err(format!(
                        "options.yield_scale['{key}'] must be finite and positive"
                    ));
                }
            }
        }
        if !self.projectile.is_neutron() && self.options.temperature_K != 0.0 {
            return Err(format!(
                "{} specs require options.temperature_K: 0",
                self.projectile.name()
            ));
        }
        if !self.projectile.is_neutron() && !self.fission_yields.files.is_empty() {
            return Err(format!(
                "fission-yield files are not supported for {} activation",
                self.projectile.name()
            ));
        }
        if let Some(outputs) = &self.options.outputs {
            for output in outputs {
                match output.as_str() {
                    "inventory" | "activity" | "heat" | "photons" | "dose" | "pathways"
                    | "radiological" | "damage" | "ledger" | "certificate" | "audit" => {}
                    value => return Err(format!("unknown options.outputs value '{value}'")),
                }
            }
            if outputs.iter().any(|o| o == "damage") && self.damage.is_none() {
                return Err("options.outputs 'damage' requires a damage section".into());
            }
            // The photon source (and with it every photon extra) is built only for these outputs.
            if !outputs.iter().any(|o| o == "photons" || o == "dose") {
                if self.photon.point_source.is_some() {
                    return Err(
                        "photon.point_source needs options.outputs to include 'photons' or 'dose'"
                            .into(),
                    );
                }
                if self.photon.bremsstrahlung.is_some() {
                    return Err("photon.bremsstrahlung needs options.outputs to include 'photons' or 'dose'".into());
                }
                if self.photon.missing_spectra == MissingSpectra::Estimate {
                    return Err("photon.missing_spectra 'estimate' needs options.outputs to include 'photons' or 'dose'".into());
                }
                if self.photon.exclude_xrays {
                    return Err(
                        "photon.exclude_xrays needs options.outputs to include 'photons' or 'dose'"
                            .into(),
                    );
                }
            }
        }
        if let Some(pathways) = &self.pathways {
            pathways.validate()?;
        }
        if let Some(shielding) = &self.self_shielding {
            // Checked here, not only at prepare time, so validate-only tooling agrees.
            if !self.projectile.is_neutron() {
                return Err(format!(
                    "self_shielding is neutron-only; {} specs cannot declare it",
                    self.projectile.name()
                ));
            }
            match (&shielding.table, &shielding.geometry, &shielding.mixture) {
                (Some(_), Some(_), _) => {
                    return Err(
                        "self_shielding takes either a table (Bondarenko) or a geometry (sigmoid curve), not both"
                            .into(),
                    );
                }
                (Some(_), None, Some(_)) => {
                    return Err(
                        "self_shielding takes either a table (Bondarenko) or a mixture (pointwise), not both"
                            .into(),
                    );
                }
                (None, Some(_), Some(_)) => {
                    return Err(
                        "self_shielding takes either a geometry (sigmoid curve) or a mixture (pointwise), not both"
                            .into(),
                    );
                }
                (None, None, None) => {
                    return Err(
                        "self_shielding requires a table or a geometry section, or a mixture section"
                            .into(),
                    );
                }
                _ => {}
            }
            match shielding.dilution.as_str() {
                "composition" => {
                    if shielding.sigma0_b.is_some() {
                        return Err(
                            "self_shielding dilution 'composition' takes sigma0_b: null".into()
                        );
                    }
                }
                "fixed" => match shielding.sigma0_b {
                    Some(value) if value.is_finite() && value > 0.0 => {}
                    _ => {
                        return Err(
                            "self_shielding dilution 'fixed' requires a positive finite sigma0_b"
                                .into(),
                        );
                    }
                },
                value => {
                    return Err(format!("unknown self_shielding.dilution '{value}'"));
                }
            }
            if let Some(geometry) = &shielding.geometry {
                if shielding.dilution != "composition" || !shielding.dilution_overrides.is_empty() {
                    return Err(
                        "self_shielding geometry does not use dilution, sigma0_b or dilution_overrides"
                            .into(),
                    );
                }
                geometry.validate(self.material.density_g_cm3)?;
            }
            if let Some(mixture) = &shielding.mixture {
                if shielding.dilution != "composition" || !shielding.dilution_overrides.is_empty() {
                    return Err(
                        "self_shielding mixture does not use dilution, sigma0_b or dilution_overrides"
                            .into(),
                    );
                }
                mixture.validate()?;
            }
            for (name, groups) in &shielding.dilution_overrides {
                match actinv_data::composition::material_key(name)
                    .map_err(|error| format!("self_shielding.dilution_overrides: {error}"))?
                {
                    actinv_data::composition::MaterialKey::Nuclide { canonical, .. }
                        if canonical == *name => {}
                    actinv_data::composition::MaterialKey::Nuclide { canonical, .. } => {
                        return Err(format!(
                            "self_shielding.dilution_overrides nuclide '{name}' is not canonical; use '{canonical}'"
                        ));
                    }
                    actinv_data::composition::MaterialKey::Element(_) => {
                        return Err(format!(
                            "self_shielding.dilution_overrides key '{name}' is elemental; expected a nuclide"
                        ));
                    }
                }
                if groups.is_empty() {
                    return Err(format!(
                        "self_shielding.dilution_overrides for '{name}' lists no groups"
                    ));
                }
                if groups
                    .values()
                    .any(|value| !value.is_finite() || *value <= 0.0)
                {
                    return Err(format!(
                        "self_shielding.dilution_overrides for '{name}' needs positive finite dilutions"
                    ));
                }
            }
        }
        self.spectrum.check_rebin("spectrum")?;
        if self.spectrum.rebin.is_some() {
            self.named_structure_groups()?;
        } else if self.spectrum.structure == "custom" {
            let b = self
                .spectrum
                .boundaries_eV
                .as_ref()
                .ok_or("custom spectrum needs boundaries_eV")?;
            if b.len() != self.spectrum.flux_per_group.len() + 1 {
                return Err(format!(
                    "boundaries_eV has {} entries; {} groups need {}",
                    b.len(),
                    self.spectrum.flux_per_group.len(),
                    self.spectrum.flux_per_group.len() + 1
                ));
            }
            if b.iter().any(|value| !value.is_finite()) || b.windows(2).any(|w| w[1] <= w[0]) {
                return Err("boundaries_eV must be finite and strictly ascending".into());
            }
        } else {
            let groups = self.named_structure_groups()?;
            if self.spectrum.flux_per_group.len() != groups {
                return Err(format!(
                    "{} requires {groups} flux values, got {}",
                    self.spectrum.structure,
                    self.spectrum.flux_per_group.len()
                ));
            }
        }
        if self
            .spectrum
            .flux_per_group
            .iter()
            .any(|f| !f.is_finite() || *f < 0.0)
        {
            return Err("group fluxes must be finite and nonnegative".into());
        }
        if let Some(errors) = &self.spectrum.relative_error {
            if errors.len() != self.spectrum.flux_per_group.len() {
                return Err(format!(
                    "spectrum.relative_error has {} entries; flux_per_group has {}",
                    errors.len(),
                    self.spectrum.flux_per_group.len()
                ));
            }
            if errors
                .iter()
                .any(|value| !value.is_finite() || *value < 0.0)
            {
                return Err("spectrum.relative_error must be finite and nonnegative".into());
            }
        }
        if self
            .spectrum
            .total
            .is_some_and(|total| !total.is_finite() || total < 0.0)
        {
            return Err("spectrum.total must be finite and nonnegative".into());
        }
        self.spectrum.check_total_has_shape("spectrum")?;
        match self.photon.group_structure.as_str() {
            "fispact-24" | "steiner-22" => {
                if self.photon.group_boundaries_eV.is_some() {
                    return Err(
                        "photon.group_boundaries_eV is only valid with group_structure 'custom'"
                            .into(),
                    );
                }
            }
            "custom" => {
                let b = self
                    .photon
                    .group_boundaries_eV
                    .as_ref()
                    .ok_or("custom photon group structure needs group_boundaries_eV")?;
                if b.len() < 2
                    || b[0] < 0.0
                    || b.iter().any(|v| !v.is_finite())
                    || b.windows(2).any(|w| w[1] <= w[0])
                {
                    return Err("photon.group_boundaries_eV must be finite, nonnegative and strictly increasing".into());
                }
            }
            value => return Err(format!("unknown photon.group_structure '{value}'")),
        }
        if !self.photon.build_up_factor.is_finite() || self.photon.build_up_factor <= 0.0 {
            return Err("photon.build_up_factor must be positive".into());
        }
        if !self.photon.gamma_constant_cutoff_eV.is_finite()
            || self.photon.gamma_constant_cutoff_eV < 0.0
        {
            return Err("photon.gamma_constant_cutoff_eV must be nonnegative".into());
        }
        if let Some(point) = &self.photon.point_source {
            if !point.distance_m.is_finite() || point.distance_m < POINT_SOURCE_MIN_DISTANCE_M {
                return Err(format!(
                    "photon.point_source.distance_m must be finite and at least {POINT_SOURCE_MIN_DISTANCE_M} m"
                ));
            }
            if !point.air_density_g_cm3.is_finite() || point.air_density_g_cm3 <= 0.0 {
                return Err("photon.point_source.air_density_g_cm3 must be positive".into());
            }
        }
        if let Some(brems) = &self.photon.bremsstrahlung {
            if brems.nuclides.is_empty() {
                return Err("photon.bremsstrahlung.nuclides must not be empty".into());
            }
            let mut listed = std::collections::HashSet::new();
            for raw in &brems.nuclides {
                match actinv_data::composition::material_key(raw) {
                    Ok(actinv_data::composition::MaterialKey::Nuclide { canonical, .. })
                        if canonical == *raw => {}
                    Ok(actinv_data::composition::MaterialKey::Nuclide { canonical, .. }) => {
                        return Err(format!(
                            "photon.bremsstrahlung.nuclides entry '{raw}' is not canonical; use '{canonical}'"
                        ));
                    }
                    Ok(_) => {
                        return Err(format!(
                            "photon.bremsstrahlung.nuclides entry '{raw}' is an element, not a nuclide"
                        ));
                    }
                    Err(error) => {
                        return Err(format!(
                            "photon.bremsstrahlung.nuclides entry '{raw}': {error}"
                        ));
                    }
                }
                if !listed.insert(raw.as_str()) {
                    return Err(format!(
                        "photon.bremsstrahlung.nuclides lists '{raw}' more than once"
                    ));
                }
            }
        }
        if let Some(r) = &self.photon.response {
            if r.path.is_empty()
                || r.sha256.len() != 64
                || !r.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err("photon.response requires a path and a 64-hex-digit sha256".into());
            }
        }
        let mut yield_paths = std::collections::HashSet::new();
        for reference in &self.fission_yields.files {
            if reference.path.is_empty()
                || reference.sha256.len() != 64
                || !reference
                    .sha256
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit())
            {
                return Err(
                    "every fission_yields file requires a path and a 64-hex-digit sha256".into(),
                );
            }
            if !yield_paths.insert(&reference.path) {
                return Err(format!(
                    "duplicate fission_yields file path '{}'",
                    reference.path
                ));
            }
        }
        match self.fission_yields.energy.as_str() {
            "spectrum_average" => {
                if self.fission_yields.fixed_energy_eV.is_some() {
                    return Err(
                        "fission_yields.fixed_energy_eV is forbidden with spectrum_average".into(),
                    );
                }
            }
            "fixed" => {
                let energy = self
                    .fission_yields
                    .fixed_energy_eV
                    .ok_or("fission_yields.energy 'fixed' requires fixed_energy_eV")?;
                if !energy.is_finite() || energy < 0.0 {
                    return Err(
                        "fission_yields.fixed_energy_eV must be finite and nonnegative".into(),
                    );
                }
            }
            "rate_weighted" => {
                if self.fission_yields.fixed_energy_eV.is_some() {
                    return Err(
                        "fission_yields.fixed_energy_eV is forbidden with rate_weighted".into(),
                    );
                }
                if self.uncertainty.as_ref().is_some_and(|uncertainty| {
                    uncertainty
                        .channels
                        .iter()
                        .any(|channel| channel == "fission_yields")
                }) {
                    return Err(
                        "fission_yields.energy 'rate_weighted' cannot be combined with the \
                         fission_yields uncertainty channel: the mixed yields differ per spectrum"
                            .into(),
                    );
                }
            }
            value => return Err(format!("unknown fission_yields.energy '{value}'")),
        }
        match self.fission_yields.yields.as_str() {
            "independent" | "cumulative" => {}
            value => return Err(format!("unknown fission_yields.yields '{value}'")),
        }
        self.fission_yields.parent_selection()?;
        if self.fission_yields.files.is_empty()
            && (self.fission_yields.energy != "spectrum_average"
                || self.fission_yields.fixed_energy_eV.is_some()
                || self.fission_yields.yields != "independent"
                || self.fission_yields.parents.is_some())
        {
            return Err("empty fission_yields.files requires the default energy settings".into());
        }
        if let Some(spontaneous) = &self.fission_yields.spontaneous {
            if spontaneous.files.is_empty()
                && spontaneous.nubar_endf.is_none()
                && spontaneous.nubar_table.is_none()
            {
                return Err(
                    "fission_yields.spontaneous declares no files, nubar_endf or nubar_table"
                        .into(),
                );
            }
            let mut sf_paths = std::collections::HashSet::new();
            for reference in &spontaneous.files {
                check_hashed_ref(reference, "every fission_yields.spontaneous file")?;
                if !sf_paths.insert(&reference.path) {
                    return Err(format!(
                        "duplicate fission_yields.spontaneous file path '{}'",
                        reference.path
                    ));
                }
            }
            if let Some(reference) = &spontaneous.nubar_endf {
                check_hashed_ref(reference, "fission_yields.spontaneous.nubar_endf")?;
            }
            if let Some(reference) = &spontaneous.nubar_table {
                check_hashed_ref(reference, "fission_yields.spontaneous.nubar_table")?;
            }
        }
        self.validate_overrides()?;
        Ok(())
    }

    /// Group count of the named `spectrum.structure`, after checking it against the projectile.
    fn named_structure_groups(&self) -> Result<usize, String> {
        let (base_name, refine) = match self.spectrum.structure.rsplit_once('x') {
            Some((b, n)) => match n.parse::<usize>() {
                Ok(n) => (b, Some(n)),
                Err(_) => (self.spectrum.structure.as_str(), None),
            },
            None => (self.spectrum.structure.as_str(), None),
        };
        if let Some(n) = refine {
            if !(2..=64).contains(&n) {
                return Err(format!(
                    "spectrum.structure refinement must be in 2..=64, got {n}"
                ));
            }
        }
        let factor = refine.unwrap_or(1);
        let (groups, expected_projectile) = match base_name {
            "fispact-709" => (709 * factor, Projectile::Neutron),
            "fispact-162" if !self.projectile.is_neutron() => (162 * factor, self.projectile),
            "fispact-162" => {
                return Err("fispact-162 is reserved for charged-particle spectra".into());
            }
            // The remaining FISPACT-II standard structures (66 ... 1102) are neutron grids; the group
            // count comes from the vendored boundary file, never from a hardcoded table.
            value => match actinv_data::groups::GroupStructure::named(value)? {
                Some(base) if actinv_data::groups::GroupStructure::is_neutron_named(value) => {
                    (base.groups() * factor, Projectile::Neutron)
                }
                _ => return Err(format!("unknown spectrum.structure '{value}'")),
            },
        };
        if self.projectile != expected_projectile {
            return Err(format!(
                "{} requires projectile '{}', got '{}'",
                self.spectrum.structure,
                expected_projectile.name(),
                self.projectile.name()
            ));
        }
        Ok(groups)
    }

    /// What a run without an activation library cannot carry: every input that reads library
    /// rows. The caller has already established that no step irradiates.
    fn validate_decay_only(&self) -> Result<(), String> {
        const NOTE: &str = "a decay-only run (no library.path) has no activation library to read";
        if self.library.sha256.is_some() {
            return Err("library.sha256 is declared without a library.path".into());
        }
        if self.uncertainty.is_some() {
            return Err(format!("uncertainty is not available: {NOTE}"));
        }
        if self.schedule.iter().any(|step| step.library.is_some()) {
            return Err(format!(
                "schedule step library overrides are not available: {NOTE}"
            ));
        }
        if self.self_shielding.is_some() {
            return Err(format!("self_shielding is not available: {NOTE}"));
        }
        if self.damage.is_some() {
            return Err(format!("damage is not available: {NOTE}"));
        }
        if !self.fission_yields.files.is_empty() {
            return Err(format!("fission_yields files are not available: {NOTE}"));
        }
        if self.options.rate_scale.is_some() || self.options.yield_scale.is_some() {
            return Err(format!(
                "options.rate_scale and options.yield_scale are not available: {NOTE}"
            ));
        }
        if self.kerma.is_some() {
            return Err(format!("kerma is not available: {NOTE}"));
        }
        if let Some(item) = self.overrides.iter().find(|item| item.kind != "half_life") {
            if item.kind == "half_life_uncertainty" {
                return Err(
                    "override kind 'half_life_uncertainty' needs an uncertainty section, which \
                     a decay-only run does not support"
                        .into(),
                );
            }
            return Err(format!(
                "override kind '{}' is not available: {NOTE}",
                item.kind
            ));
        }
        Ok(())
    }

    /// Structural checks of `overrides`. Which library rows or decay records they name is only
    /// known to a run, where unknown names are errors.
    fn validate_overrides(&self) -> Result<(), String> {
        let mut seen = std::collections::HashSet::new();
        let mut value_targets = std::collections::HashSet::new();
        for item in &self.overrides {
            let (za, liso) = scale_nuclide_key(&item.nuclide, "overrides nuclide")?;
            if !NamedOverride::KINDS.contains(&item.kind.as_str()) {
                return Err(format!(
                    "unknown override kind '{}' for '{}'",
                    item.kind, item.nuclide
                ));
            }
            let label = format!("override {} '{}'", item.kind, item.nuclide);
            if !item.value.is_finite() {
                return Err(format!("{label}: value must be finite"));
            }
            let cross_section = item.kind.starts_with("cross_section");
            match (cross_section, item.mt) {
                (true, None) => return Err(format!("{label}: mt is required")),
                (true, Some(mt)) if mt < 1 => {
                    return Err(format!(
                        "{label}: mt must be a positive ENDF reaction number"
                    ));
                }
                (false, Some(_)) => {
                    return Err(format!(
                        "{label}: mt applies to cross-section overrides only"
                    ));
                }
                _ => {}
            }
            if item.units.is_some() && item.kind != "half_life" {
                return Err(format!("{label}: units apply to half_life only"));
            }
            match item.kind.as_str() {
                "cross_section" if item.value < 0.0 => {
                    return Err(format!("{label}: value must be nonnegative barns"));
                }
                "cross_section_scale" if item.value <= 0.0 => {
                    return Err(format!("{label}: value must be a positive multiplier"));
                }
                "half_life" => {
                    item.half_life_seconds()?;
                }
                "cross_section_uncertainty" | "half_life_uncertainty" if item.value < 0.0 => {
                    return Err(format!(
                        "{label}: value must be a nonnegative relative standard uncertainty"
                    ));
                }
                _ => {}
            }
            if !seen.insert((za, liso, item.kind.clone(), item.mt)) {
                return Err(format!("duplicate {label}"));
            }
            if item.is_cross_section_value() && !value_targets.insert((za, liso, item.mt)) {
                return Err(format!(
                    "{label}: cross_section and cross_section_scale name the same reaction"
                ));
            }
        }
        if self
            .overrides
            .iter()
            .any(NamedOverride::is_cross_section_value)
            && self.uncertainty.is_some()
        {
            return Err(
                "cross-section overrides cannot be combined with uncertainty: the MF=33 \
                 collapse is anchored to the library value"
                    .into(),
            );
        }
        let channel_requested = |channel: &str| {
            self.uncertainty.as_ref().is_some_and(|options| {
                (options.channels.is_empty() && channel == "cross_section_mf33")
                    || options.channels.iter().any(|name| name == channel)
            })
        };
        for item in &self.overrides {
            let (channel, covariance) = match item.kind.as_str() {
                "cross_section_uncertainty" => ("cross_section_mf33", true),
                "half_life_uncertainty" => ("decay_constants", false),
                _ => continue,
            };
            if !channel_requested(channel)
                || (covariance
                    && self
                        .uncertainty
                        .as_ref()
                        .is_some_and(|options| options.covariance.is_none()))
            {
                return Err(format!(
                    "override {} '{}' needs an uncertainty section requesting the {channel} channel",
                    item.kind, item.nuclide
                ));
            }
        }
        Ok(())
    }
}

/// A serde "unknown field `x`, expected one of ..." (or "unknown variant") message with the list
/// replaced by the nearest allowed name when one is a likely typo; other messages pass unchanged.
fn with_suggestion(message: &str) -> String {
    for kind in ["unknown field `", "unknown variant `"] {
        let Some(rest) = message.strip_prefix(kind) else {
            continue;
        };
        let Some((typed, rest)) = rest.split_once('`') else {
            continue;
        };
        let Some(list) = rest.strip_prefix(", expected one of ") else {
            continue;
        };
        let (list, location) = match list.rfind(" at line ") {
            Some(at) => (&list[..at], &list[at..]),
            None => (list, ""),
        };
        let nearest = list
            .split(", ")
            .map(|name| name.trim_matches('`'))
            .map(|name| (edit_distance(typed, name), name))
            .min();
        if let Some((distance, name)) = nearest {
            if distance <= (typed.chars().count() / 3).max(1) {
                return format!("{kind}{typed}`{location}; did you mean `{name}`?");
            }
        }
    }
    message.to_owned()
}

/// Levenshtein distance by characters.
fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (above + 1)
                .min(row[j] + 1)
                .min(diagonal + usize::from(ca != *cb));
            diagonal = above;
        }
    }
    row[b.len()]
}

#[cfg(test)]
#[path = "spec/tests/duration_tests.rs"]
mod duration_tests;
#[cfg(test)]
#[path = "spec/tests/input_parity_tests.rs"]
mod input_parity_tests;
#[cfg(test)]
#[path = "spec/tests/p140_schedule_tests.rs"]
mod p140_schedule_tests;
#[cfg(test)]
#[path = "spec/tests/p140_sg_tests.rs"]
mod p140_sg_tests;
#[cfg(test)]
#[path = "spec/tests/photon_option_tests.rs"]
mod photon_option_tests;
#[cfg(test)]
#[path = "spec/tests/property_tests.rs"]
mod property_tests;
#[cfg(test)]
#[path = "spec/tests/validation_boundary_tests.rs"]
mod validation_boundary_tests;
