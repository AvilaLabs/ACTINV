//! The irradiation schedule: steps (flux, wall loading or power), per-step libraries and spectra,
//! and duration parsing.
use super::*;

/// 14 MeV neutron current, in n cm^-2 s^-1, that FISPACT-II documents as equivalent to a first-wall
/// loading of 1 MW m^-2: "a current C, of 4.44 x 10^13 n cm^-2 s^-1 is equivalent to 1 MW m^-2"
/// (FISPACT-II User Manual UKAEA-R(18)001, section 4.91 WALL, closing paragraph). FISPACT-II's own
/// `WALL` conversion scales the flux of the supplied spectrum by wall / (the file's wall loading)
/// instead; this constant is only the stand-in when the spectrum declares no wall loading.
pub const WALL_CURRENT_PER_MW_M2: f64 = 4.44e13;

/// The flux multiplier a `wall_loading_MW_m2` step stands for, with the basis it was derived on.
///
/// With the spectrum's own `reference` loading, FISPACT-II section 4.91 applies: the step flux is
/// `(wall / reference)` times the sum of the spectrum's group fluxes, so the multiplier on the
/// spectrum is `wall / reference` ("If a wall loading of 2.0 MW m-2 was input then a flux value of
/// (2.0/4.15) x 1.80 x 10^15 n cm-2 s-1 would be used"). Without one, the step flux is
/// `wall * WALL_CURRENT_PER_MW_M2` and the multiplier is that over the spectrum's group sum, so the
/// step flux no longer depends on the spectrum's `total` (only its shape matters), and flux the
/// `rebin` places outside the destination structure is renormalised away.
pub(crate) fn wall_flux_multiplier(
    wall: f64,
    reference: Option<f64>,
    total: f64,
) -> Result<(f64, &'static str), String> {
    // a zero loading is a cooling step whatever the spectrum
    if wall == 0.0 {
        return Ok((
            0.0,
            if reference.is_some() {
                "spectrum_reference_wall_loading"
            } else {
                "14_MeV_current_equivalence"
            },
        ));
    }
    match reference {
        Some(reference) => Ok((wall / reference, "spectrum_reference_wall_loading")),
        None if total > 0.0 => Ok((
            wall * WALL_CURRENT_PER_MW_M2 / total,
            "14_MeV_current_equivalence",
        )),
        None => Err(
            "a wall-loading step needs a spectrum with positive total flux or a declared \
             wall_loading_MW_m2 reference"
                .into(),
        ),
    }
}

/// One schedule segment. Exactly one irradiation driver is given on the wire: `flux`,
/// `wall_loading_MW_m2` or a power target (`power_W_cm3` / `power_W_per_g`; an explicit `flux: 0`
/// beside the target is accepted). A wall-loading step carries `flux: 0.0` here and its multiplier
/// is derived against the step's spectrum by `Spec::physical_inputs`; a power-driven step's
/// multipliers are solved at run time.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "StepWire", into = "StepWire")]
pub struct Step {
    /// duration with a unit: "300 s", "5 min", "7 h", "1 d", "100 y"
    pub dt: String,
    /// multiplier on the spectrum's total during this step; 0 is cooling. A power-driven step
    /// (`power_W_cm3` / `power_W_per_g`) or a wall-loading step carries 0 here: its multipliers are
    /// derived at run time.
    pub flux: f64,
    /// optional per-step spectrum replacing the base `spectrum` for this step's duration;
    /// the `flux` multiplier scales this spectrum's total. Must share the base spectrum's
    /// structure and group count.
    pub spectrum: Option<Spectrum>,
    /// optional constant feed during this step: explicit nuclide key -> atoms s^-1 g^-1 of material
    pub feed: Option<BTreeMap<String, f64>>,
    /// optional first-order removal during this step: nuclide or element key -> s^-1
    pub removal: Option<BTreeMap<String, f64>>,
    /// optional activation-library override from this step onward (until a later step names another
    /// library, or names the base `library` again to return to it). The step must also declare its own
    /// `spectrum`, in the new library's group structure; later steps keep using that spectrum unless they
    /// declare theirs. The inventory carries across the switch; only the collapsed reaction rates change.
    pub library: Option<LibraryRef>,
    /// the projectile of the overriding `library`; required when it differs from the spec's `projectile`
    /// and rejected without a `library`
    pub projectile: Option<Projectile>,
    /// P126: irradiate at the flux amplitude that makes the material's kerma heating equal this
    /// power density (W cm^-3, needs `material.density_g_cm3`). Alternative to `flux`.
    pub power_W_cm3: Option<f64>,
    /// P126: as `power_W_cm3`, in W per gram of material. Alternative to `flux`.
    pub power_W_per_g: Option<f64>,
    /// alternative to `flux` (FISPACT-II `WALL`): first-wall loading in MW m^-2 for this step
    pub wall_loading_MW_m2: Option<f64>,
    /// optional instantaneous partition (FISPACT-II `PARTITION`) at the start of this step:
    /// element symbol -> fraction of that element's atoms kept (0 removes it all, 1 keeps it all)
    pub partition: Option<BTreeMap<String, f64>>,
}

/// The wire form of [`Step`]: `flux` is optional so that "exactly one irradiation driver" (flux,
/// `wall_loading_MW_m2`, or a power target) is decidable. An explicit `flux: 0` beside a power
/// target is accepted, because a power-driven step serializes that zero.
#[doc(hidden)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepWire {
    dt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    flux: Option<f64>,
    #[serde(default)]
    spectrum: Option<Spectrum>,
    #[serde(default)]
    feed: Option<BTreeMap<String, f64>>,
    #[serde(default)]
    removal: Option<BTreeMap<String, f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    library: Option<LibraryRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    projectile: Option<Projectile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    power_W_cm3: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    power_W_per_g: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wall_loading_MW_m2: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    partition: Option<BTreeMap<String, f64>>,
}

impl TryFrom<StepWire> for Step {
    type Error = String;

    fn try_from(wire: StepWire) -> Result<Self, String> {
        let power_driven = wire.power_W_cm3.is_some() || wire.power_W_per_g.is_some();
        if wire.power_W_cm3.is_some() && wire.power_W_per_g.is_some() {
            return Err(
                "schedule step declares both power_W_cm3 and power_W_per_g; they are mutually exclusive"
                    .into(),
            );
        }
        if power_driven && wire.wall_loading_MW_m2.is_some() {
            return Err(
                "schedule step declares both wall_loading_MW_m2 and a power target (power_W_cm3 / power_W_per_g); they are mutually exclusive"
                    .into(),
            );
        }
        // A power-driven step serializes `flux: 0`, so an explicit zero beside a power target is
        // accepted; any other flux contradicts it.
        let flux = match (wire.flux, wire.wall_loading_MW_m2) {
            (Some(_), Some(_)) => {
                return Err(
                    "a schedule step declares both flux and wall_loading_MW_m2; give exactly one"
                        .into(),
                );
            }
            (Some(flux), None) if power_driven && flux != 0.0 => {
                return Err(
                    "schedule step declares both flux and a power target (power_W_cm3 / power_W_per_g); they are mutually exclusive"
                        .into(),
                );
            }
            (Some(flux), None) => flux,
            (None, Some(_)) => 0.0,
            (None, None) if power_driven => 0.0,
            (None, None) => {
                return Err(
                    "a schedule step needs one of flux and wall_loading_MW_m2, or a power target (power_W_cm3 / power_W_per_g)"
                        .into(),
                );
            }
        };
        Ok(Self {
            dt: wire.dt,
            flux,
            spectrum: wire.spectrum,
            feed: wire.feed,
            removal: wire.removal,
            library: wire.library,
            projectile: wire.projectile,
            power_W_cm3: wire.power_W_cm3,
            power_W_per_g: wire.power_W_per_g,
            wall_loading_MW_m2: wire.wall_loading_MW_m2,
            // an empty map names no element: the step has no partition
            partition: wire.partition.filter(|partition| !partition.is_empty()),
        })
    }
}

impl From<Step> for StepWire {
    fn from(step: Step) -> Self {
        Self {
            dt: step.dt,
            flux: step.wall_loading_MW_m2.is_none().then_some(step.flux),
            spectrum: step.spectrum,
            feed: step.feed,
            removal: step.removal,
            library: step.library,
            projectile: step.projectile,
            power_W_cm3: step.power_W_cm3,
            power_W_per_g: step.power_W_per_g,
            wall_loading_MW_m2: step.wall_loading_MW_m2,
            partition: step.partition,
        }
    }
}

impl Step {
    /// True when the step's flux amplitude is solved from a power target rather than given.
    pub fn is_power_driven(&self) -> bool {
        self.power_W_cm3.is_some() || self.power_W_per_g.is_some()
    }

    /// Whether the step irradiates: a positive flux multiplier, a positive wall loading or a power
    /// target (validated positive).
    pub fn irradiates(&self) -> bool {
        self.flux > 0.0
            || self.wall_loading_MW_m2.is_some_and(|wall| wall > 0.0)
            || self.is_power_driven()
    }

    /// Whether the step splits any element off: an empty `partition` map is no partition.
    pub fn has_partition(&self) -> bool {
        self.partition
            .as_ref()
            .is_some_and(|partition| !partition.is_empty())
    }
}

/// An activation library a schedule step switches to, with the projectile its index must declare.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepLibrary {
    pub library: LibraryRef,
    pub projectile: Projectile,
}

/// What one schedule step runs against: `library` is an index into [`Spec::step_libraries`] (`None` is the
/// base library), `spectrum` is the spectrum replacing the base one for this step (`None` is the base spectrum).
#[derive(Debug, Clone, Copy)]
pub(crate) struct StepContext<'a> {
    pub(crate) library: Option<usize>,
    pub(crate) spectrum: Option<&'a Spectrum>,
}

/// Parse a duration like "5 min" (also "5min", "300", "1 y"). Seconds when no unit is given.
fn bad_duration(s: &str) -> String {
    format!("bad duration '{s}': expected a number and a time unit, such as '30 d' or '1.5 y'")
}

/// Parses a duration such as "30 d" or "1.5 y" into seconds, returning the reason when it is
/// malformed.
pub fn parse_duration(s: &str) -> Result<f64, String> {
    let t = s.trim();
    // The split search below is quadratic in the length; no real duration is long.
    if t.len() > 64 {
        return Err(format!(
            "duration '{}...' is longer than 64 characters",
            t.chars().take(24).collect::<String>()
        ));
    }
    let split = (0..=t.len())
        .rev()
        .find(|index| {
            t.is_char_boundary(*index)
                && t[..*index].trim().parse::<f64>().is_ok()
                && t[*index..]
                    .trim()
                    .chars()
                    .all(|character| character.is_ascii_alphabetic())
        })
        .ok_or_else(|| bad_duration(s))?;
    let (num, unit) = t.split_at(split);
    let v: f64 = num.trim().parse().map_err(|_| bad_duration(s))?;
    let f = match unit.trim().to_lowercase().as_str() {
        "" | "s" | "sec" | "secs" | "second" | "seconds" => 1.0,
        "m" | "min" | "mins" | "minute" | "minutes" => 60.0,
        "h" | "hr" | "hrs" | "hour" | "hours" => 3600.0,
        "d" | "day" | "days" => 86400.0,
        "y" | "yr" | "yrs" | "year" | "years" => 365.25 * 86400.0,
        u => {
            return Err(format!(
                "unknown time unit '{u}' in '{s}'; use s, min, h, d or y (for example '30 d')"
            ))
        }
    };
    Ok(v * f)
}

impl Spec {
    /// The distinct libraries the schedule's `library` overrides switch to, in order of first use. Empty for
    /// every spec without an override. A step that names the base library and projectile again is a return to
    /// the base, not an entry.
    pub fn step_libraries(&self) -> Result<Vec<StepLibrary>, String> {
        Ok(self.resolve_step_libraries()?.0)
    }

    /// The first feature a schedule with library overrides cannot be combined with (None for a schedule without
    /// overrides). The switch is a rate-set change on one shared decay chain; these features are built on a single
    /// library's rows, flux basis or parameter set, so they are refused rather than half-applied.
    pub(crate) fn step_library_conflict(&self) -> Option<&'static str> {
        if self.schedule.iter().all(|step| step.library.is_none()) {
            None
        } else if self.uncertainty.is_some() {
            Some("uncertainty")
        } else if self.options.gas {
            Some("options.gas")
        } else if self.self_shielding.is_some() {
            Some("self_shielding")
        } else if self.damage.is_some() {
            Some("damage")
        } else if !self.fission_yields.files.is_empty() {
            Some("fission_yields")
        } else if self.options.rate_scale.is_some() {
            Some("options.rate_scale")
        } else if self.schedule.iter().any(Step::is_power_driven) {
            // the flux amplitude is solved from the base library's kerma and rates
            Some("power-driven schedule steps")
        } else if self.kerma.is_some() {
            // the kerma table is on the base spectrum's group structure
            Some("kerma")
        } else if self.schedule.iter().any(Step::has_partition) {
            Some("schedule partition")
        } else if self.options.fission.is_some() {
            // the fission count integrates the base library's MT=18 rates
            Some("options.fission")
        } else if self
            .overrides
            .iter()
            .any(|item| item.kind.starts_with("cross_section"))
        {
            // the named rows belong to the base library
            Some("cross-section overrides")
        } else if self.pathways.is_some() {
            Some("pathways")
        } else {
            None
        }
    }

    /// Resolve the schedule's library overrides. A step's `library` is sticky: later steps keep it until another
    /// step names a library. Its spectrum is sticky in the same way, but only as the default: a step that
    /// declares its own spectrum uses it for that step alone (the base-spectrum rule of `Step.spectrum`).
    pub(crate) fn resolve_step_libraries(
        &self,
    ) -> Result<(Vec<StepLibrary>, Vec<StepContext<'_>>), String> {
        let mut libraries: Vec<StepLibrary> = Vec::new();
        let mut contexts = Vec::with_capacity(self.schedule.len());
        let mut active: Option<usize> = None;
        let mut active_spectrum: Option<&Spectrum> = None;
        for (index, step) in self.schedule.iter().enumerate() {
            let number = index + 1;
            match (&step.library, step.projectile) {
                (None, Some(_)) => {
                    return Err(format!(
                        "schedule step {number}: projectile is only valid together with a library override"
                    ));
                }
                (Some(library), projectile) => {
                    if library.path.is_empty() {
                        return Err(format!("schedule step {number}: library.path is empty"));
                    }
                    if let Some(hash) = &library.sha256 {
                        if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                            return Err(format!(
                                "schedule step {number}: library.sha256 must contain 64 hexadecimal digits"
                            ));
                        }
                    }
                    let projectile = projectile.unwrap_or(self.projectile);
                    if *library == self.library && projectile == self.projectile {
                        active = None;
                        active_spectrum = None;
                    } else {
                        let candidate = StepLibrary {
                            library: library.clone(),
                            projectile,
                        };
                        let slot = if let Some(slot) =
                            libraries.iter().position(|known| *known == candidate)
                        {
                            slot
                        } else {
                            libraries.push(candidate);
                            libraries.len() - 1
                        };
                        let spectrum = step.spectrum.as_ref().ok_or_else(|| {
                            format!(
                                "schedule step {number} switches to library '{}' and must declare a spectrum in its group structure",
                                library.path
                            )
                        })?;
                        active = Some(slot);
                        active_spectrum = Some(spectrum);
                    }
                }
                (None, None) => {}
            }
            if active.is_some() && step.spectrum.as_ref().is_some_and(|s| s.rebin.is_some()) {
                return Err(format!(
                    "schedule step {number}: spectrum.rebin cannot accompany a step library override; \
                     give the spectrum in the new library's own groups"
                ));
            }
            contexts.push(StepContext {
                library: active,
                spectrum: step.spectrum.as_ref().or(active_spectrum),
            });
        }
        Ok((libraries, contexts))
    }

    /// Each step's duration in seconds and flux, with an unparsable duration read as zero.
    pub fn schedule_seconds(&self) -> Vec<(f64, f64)> {
        self.schedule
            .iter()
            .map(|s| (parse_duration(&s.dt).unwrap_or(0.0), s.flux))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const HEX64: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn spec_with_schedule(schedule: Value) -> Spec {
        serde_json::from_value(json!({
            "spec": "actinv-spec-1",
            "library": {"path": "base.npz"},
            "decay": {"primary": "decay.endf"},
            "material": {"composition": {"FE": 100.0}},
            "spectrum": {
                "structure": "custom",
                "boundaries_eV": [1.0, 2.0],
                "flux_per_group": [1.0],
            },
            "schedule": schedule,
        }))
        .unwrap()
    }

    fn own_spectrum() -> Value {
        json!({
            "structure": "custom",
            "boundaries_eV": [1.0, 2.0],
            "flux_per_group": [1.0],
        })
    }

    #[test]
    fn schedule_seconds_lists_each_step_duration_and_flux() {
        let spec = spec_with_schedule(json!([
            {"dt": "2 h", "flux": 3.0},
            {"dt": "1 d", "flux": 0.0},
            {"dt": "not a duration", "flux": 0.5},
        ]));
        // an unparsable duration reads as zero seconds here (validation rejects it elsewhere)
        assert_eq!(
            spec.schedule_seconds(),
            vec![(7200.0, 3.0), (86400.0, 0.0), (0.0, 0.5)]
        );
    }

    #[test]
    fn power_target_beside_a_nonzero_flux_is_refused_but_beside_zero_flux_is_accepted() {
        let error =
            serde_json::from_value::<Step>(json!({"dt": "1 s", "flux": 2.0, "power_W_per_g": 1.0}))
                .unwrap_err()
                .to_string();
        assert!(error.contains("both flux and a power target"), "{error}");
        let step =
            serde_json::from_value::<Step>(json!({"dt": "1 s", "flux": 0.0, "power_W_per_g": 1.0}))
                .unwrap();
        assert!(step.is_power_driven());
        assert_eq!(step.flux, 0.0);
        let step =
            serde_json::from_value::<Step>(json!({"dt": "1 s", "power_W_cm3": 1.0})).unwrap();
        assert!(step.is_power_driven());
        assert_eq!(step.flux, 0.0);
    }

    #[test]
    fn duration_length_limit_is_64_characters_inclusive() {
        // exactly 64 characters: "1", sixty-two spaces, "s"
        let at_limit = format!("1{}s", " ".repeat(62));
        assert_eq!(at_limit.len(), 64);
        assert_eq!(parse_duration(&at_limit), Ok(1.0));
        let over_limit = format!("1{}s", " ".repeat(63));
        assert!(parse_duration(&over_limit)
            .unwrap_err()
            .contains("longer than 64 characters"));
    }

    #[test]
    fn step_library_errors_name_the_one_based_step() {
        let spec = spec_with_schedule(json!([
            {"dt": "1 s", "flux": 1.0},
            {"dt": "1 s", "flux": 1.0, "projectile": "proton"},
        ]));
        let error = spec.resolve_step_libraries().unwrap_err();
        assert!(
            error.contains("schedule step 2: projectile is only valid"),
            "{error}"
        );
        let spec = spec_with_schedule(json!([
            {"dt": "1 s", "flux": 1.0, "library": {"path": ""}},
        ]));
        let error = spec.resolve_step_libraries().unwrap_err();
        assert!(
            error.contains("schedule step 1: library.path is empty"),
            "{error}"
        );
    }

    #[test]
    fn step_library_hash_must_be_64_hexadecimal_digits() {
        let step = |sha: &str| {
            json!([{
                "dt": "1 s",
                "flux": 1.0,
                "library": {"path": "other.npz", "sha256": sha},
                "spectrum": own_spectrum(),
            }])
        };
        let spec = spec_with_schedule(step(HEX64));
        let (libraries, contexts) = spec.resolve_step_libraries().unwrap();
        assert_eq!(libraries.len(), 1);
        assert_eq!(libraries[0].library.path, "other.npz");
        assert_eq!(contexts[0].library, Some(0));
        // wrong length, all hexadecimal
        let too_long = format!("{HEX64}0");
        for bad in ["abcd", &HEX64[..63], too_long.as_str()] {
            let error = spec_with_schedule(step(bad))
                .resolve_step_libraries()
                .unwrap_err();
            assert!(
                error
                    .contains("schedule step 1: library.sha256 must contain 64 hexadecimal digits"),
                "{bad}: {error}"
            );
        }
        // right length, one non-hexadecimal character
        let bad = format!("g{}", &HEX64[1..]);
        assert_eq!(bad.len(), 64);
        let error = spec_with_schedule(step(&bad))
            .resolve_step_libraries()
            .unwrap_err();
        assert!(error.contains("64 hexadecimal digits"), "{error}");
    }
}
