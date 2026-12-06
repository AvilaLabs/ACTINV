//! The validated spec lowered to physical (unit-carrying) inputs for the solver.
use super::*;

/// Which tracked states a schedule removal key selects: one nuclide or every state of an element.
#[derive(Debug, Clone, Copy)]
pub(crate) enum RemovalSelector {
    Nuclide(i32, i32),
    Element(i32),
}

#[derive(Debug, Clone)]
pub(crate) struct PhysicalStep {
    duration: Seconds,
    multiplier: FluxMultiplier,
    /// per-step spectrum (ascending group fluxes); None = base spectrum
    pub(crate) spectrum_flux: Option<GroupFluxes>,
    /// index into [`Spec::step_libraries`] of the library this step collapses against; None = base library
    pub(crate) library: Option<usize>,
    /// ((ZA, LISO), atoms s^-1 g^-1) constant feed during this step
    pub(crate) feed: Vec<((i32, i32), f64)>,
    /// (selector, s^-1) first-order removal during this step
    pub(crate) removal: Vec<(RemovalSelector, f64)>,
    /// P126: requested kerma heating power in W per gram of material. When set, `multiplier` is
    /// only a placeholder until the run solves the flux amplitude.
    pub(crate) power_w_per_g: Option<f64>,
    /// (atomic number Z, fraction of the element's atoms kept) instantaneous partition applied
    /// before this step evolves
    pub(crate) partition: Vec<(i32, f64)>,
}

impl PhysicalStep {
    /// This step with a different flux multiplier (the run's estimate or achieved value for a
    /// power-driven step).
    pub(crate) fn with_multiplier(&self, multiplier: FluxMultiplier) -> Self {
        Self {
            multiplier,
            ..self.clone()
        }
    }

    pub(crate) const fn duration(&self) -> Seconds {
        self.duration
    }

    pub(crate) const fn multiplier(&self) -> FluxMultiplier {
        self.multiplier
    }
}

#[derive(Debug, Clone)]
pub(crate) struct PhysicalInputs {
    pub(crate) mass: Grams,
    pub(crate) temperature: Kelvin,
    pub(crate) bmin: AtomsPerGram,
    pub(crate) flux: GroupFluxes,
    pub(crate) schedule: Vec<PhysicalStep>,
    pub(crate) photon_boundaries: EnergyBoundaries,
    pub(crate) gamma_cutoff: ElectronVolts,
    pub(crate) fixed_fission_energy: Option<ElectronVolts>,
    /// One ledger record per `spectrum.rebin` conversion (the base spectrum, then any step's)
    pub(crate) spectrum_conversions: Vec<serde_json::Value>,
    /// One ledger record per `wall_loading_MW_m2` step
    pub(crate) wall_conversions: Vec<serde_json::Value>,
}

impl Spec {
    pub(crate) fn physical_inputs(&self) -> Result<PhysicalInputs, String> {
        let mass = Grams::new(self.material.mass_g)
            .map_err(|_| "material.mass_g must be positive".to_owned())?;
        let temperature = Kelvin::new(self.options.temperature_K)
            .map_err(|_| "options.temperature_K must be finite and nonnegative".to_owned())?;
        let bmin = AtomsPerGram::new(self.options.bmin_atoms_per_g)
            .map_err(|_| "options.bmin_atoms_per_g must be finite and nonnegative".to_owned())?;
        let (base_flux, base_conversion) = self.spectrum.resolved_flux("spectrum")?;
        let flux = GroupFluxes::new(base_flux)
            .map_err(|_| "group fluxes must be finite and nonnegative".to_owned())?;
        let (step_libraries, contexts) = self.resolve_step_libraries()?;
        let mut spectrum_conversions: Vec<serde_json::Value> =
            base_conversion.into_iter().collect();
        let mut wall_conversions: Vec<serde_json::Value> = Vec::new();
        let schedule = self
            .schedule
            .iter()
            .zip(&contexts)
            .enumerate()
            .map(|(index, (step, context))| {
                let parsed = parse_duration(&step.dt)?;
                let duration =
                    Seconds::new(parsed).map_err(|_| format!("negative duration '{}'", step.dt))?;
                let power_w_per_g = match (step.power_W_per_g, step.power_W_cm3) {
                    (Some(power), None) => Some(power),
                    (None, Some(power)) => {
                        let density = self.material.density_g_cm3.ok_or_else(|| {
                            "schedule step power_W_cm3 requires material.density_g_cm3".to_owned()
                        })?;
                        Some(power / density)
                    }
                    (None, None) => None,
                    (Some(_), Some(_)) => {
                        return Err(
                            "schedule step declares both power_W_cm3 and power_W_per_g".to_owned()
                        );
                    }
                };
                let feed = step
                    .feed
                    .iter()
                    .flatten()
                    .map(
                        |(key, rate)| match actinv_data::composition::material_key(key) {
                            Ok(actinv_data::composition::MaterialKey::Nuclide {
                                za, liso, ..
                            }) => Ok(((za, liso), *rate)),
                            Ok(actinv_data::composition::MaterialKey::Element(_)) => Err(format!(
                                "schedule feed key '{key}' must name an explicit nuclide"
                            )),
                            Err(error) => Err(format!("schedule feed key '{key}': {error}")),
                        },
                    )
                    .collect::<Result<Vec<_>, String>>()?;
                let removal = step
                    .removal
                    .iter()
                    .flatten()
                    .map(
                        |(key, rate)| match actinv_data::composition::material_key(key) {
                            Ok(actinv_data::composition::MaterialKey::Nuclide {
                                za, liso, ..
                            }) => Ok((RemovalSelector::Nuclide(za, liso), *rate)),
                            Ok(actinv_data::composition::MaterialKey::Element(symbol)) => {
                                let z =
                                    actinv_data::composition::z_of(&symbol).ok_or_else(|| {
                                        format!("unknown element symbol in removal key '{key}'")
                                    })?;
                                Ok((RemovalSelector::Element(z), *rate))
                            }
                            Err(error) => Err(format!("schedule removal key '{key}': {error}")),
                        },
                    )
                    .collect::<Result<Vec<_>, String>>()?;
                let spectrum_flux = context
                    .spectrum
                    .map(|s| {
                        s.check_total_has_shape("schedule step spectrum")?;
                        match context.library {
                            // A step on an overriding library carries a spectrum in that library's own
                            // group structure, not the base spectrum's.
                            Some(slot) => s.check_structure_for(
                                step_libraries[slot].projectile,
                                "schedule step spectrum",
                            )?,
                            None => {
                                if self.spectrum.is_placeholder() {
                                    return Err(format!(
                                        "schedule step {} declares a spectrum but the spec has no \
                                         base spectrum: declare spectrum with structure '{}'",
                                        index + 1,
                                        s.structure
                                    ));
                                }
                                if s.structure != self.spectrum.structure {
                                    return Err(format!(
                                        "schedule step spectrum.structure '{}' must match the base spectrum's '{}'",
                                        s.structure, self.spectrum.structure
                                    ));
                                }
                            }
                        }
                        // the group count is compared after any `rebin` conversion
                        let (f, conversion) =
                            s.resolved_flux(&format!("schedule[{index}].spectrum"))?;
                        if step.spectrum.is_some() {
                            spectrum_conversions.extend(conversion);
                        }
                        if context.library.is_none() && f.len() != flux.values().len() {
                            return Err(format!(
                                "schedule step spectrum has {} groups; the base spectrum declares {}",
                                f.len(),
                                flux.values().len()
                            ));
                        }
                        GroupFluxes::new(f)
                            .map_err(|_| "schedule step spectrum group fluxes must be finite and nonnegative".to_owned())
                    })
                    .transpose()?;
                let multiplier = match step.wall_loading_MW_m2 {
                    None => step.flux,
                    Some(wall) => {
                        let total = spectrum_flux.as_ref().unwrap_or(&flux).total().get();
                        let reference = context
                            .spectrum
                            .unwrap_or(&self.spectrum)
                            .wall_loading_MW_m2;
                        let projectile = match context.library {
                            Some(slot) => step_libraries[slot].projectile,
                            None => self.projectile,
                        };
                        // the 4.44e13 cm^-2 s^-1 per MW m^-2 stand-in is a 14 MeV neutron current
                        if wall > 0.0 && reference.is_none() && !projectile.is_neutron() {
                            return Err(format!(
                                "schedule step {}: wall_loading_MW_m2 without a reference \
                                 spectrum.wall_loading_MW_m2 assumes a 14 MeV neutron current, \
                                 which does not describe a {} projectile; declare \
                                 spectrum.wall_loading_MW_m2",
                                index + 1,
                                projectile.name()
                            ));
                        }
                        let (multiplier, basis) = wall_flux_multiplier(wall, reference, total)?;
                        wall_conversions.push(serde_json::json!({
                            "step": index + 1,
                            "wall_loading_MW_m2": wall,
                            "basis": basis,
                            "reference_wall_loading_MW_m2": reference,
                            "current_per_MW_m2_cm2_s": reference
                                .is_none()
                                .then_some(WALL_CURRENT_PER_MW_M2),
                            "flux_multiplier": multiplier,
                            "step_total_flux_cm2_s": multiplier * total,
                        }));
                        multiplier
                    }
                };
                let multiplier = FluxMultiplier::new(multiplier)
                    .map_err(|_| "flux multiplier must be finite and nonnegative".to_owned())?;
                let partition = step
                    .partition
                    .iter()
                    .flatten()
                    .map(
                        |(key, kept)| match actinv_data::composition::material_key(key) {
                            Ok(actinv_data::composition::MaterialKey::Element(symbol)) => {
                                let z =
                                    actinv_data::composition::z_of(&symbol).ok_or_else(|| {
                                        format!("unknown element symbol in partition key '{key}'")
                                    })?;
                                Ok((z, *kept))
                            }
                            Ok(actinv_data::composition::MaterialKey::Nuclide { .. }) => Err(
                                format!("schedule partition key '{key}' must name an element"),
                            ),
                            Err(error) => Err(format!("schedule partition key '{key}': {error}")),
                        },
                    )
                    .collect::<Result<Vec<_>, String>>()?;
                Ok(PhysicalStep {
                    duration,
                    multiplier,
                    spectrum_flux,
                    library: context.library,
                    feed,
                    removal,
                    power_w_per_g,
                    partition,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let photon_boundaries = EnergyBoundaries::new(self.photon_boundaries()).map_err(|_| {
            "photon.group_boundaries_eV must be finite, nonnegative and strictly increasing"
                .to_owned()
        })?;
        let gamma_cutoff = ElectronVolts::new(self.photon.gamma_constant_cutoff_eV)
            .map_err(|_| "photon.gamma_constant_cutoff_eV must be nonnegative".to_owned())?;
        let fixed_fission_energy = self
            .fission_yields
            .fixed_energy_eV
            .map(ElectronVolts::new)
            .transpose()
            .map_err(|_| {
                "fission_yields.fixed_energy_eV must be finite and nonnegative".to_owned()
            })?;
        Ok(PhysicalInputs {
            mass,
            temperature,
            bmin,
            flux,
            schedule,
            photon_boundaries,
            gamma_cutoff,
            fixed_fission_energy,
            spectrum_conversions,
            wall_conversions,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn spec_with(projectile: &str, schedule: Value) -> Spec {
        serde_json::from_value(json!({
            "spec": "actinv-spec-1",
            "projectile": projectile,
            "library": {"path": "activation.npz"},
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

    #[test]
    fn with_multiplier_replaces_only_the_multiplier() {
        let spec = spec_with("neutron", json!([{"dt": "2 s", "flux": 1.0}]));
        let step = spec.physical_inputs().unwrap().schedule.remove(0);
        assert_eq!(step.multiplier().get(), 1.0);
        let replaced = step.with_multiplier(FluxMultiplier::new(7.0).unwrap());
        assert_eq!(replaced.multiplier().get(), 7.0);
        assert_eq!(replaced.duration().get(), 2.0);
        // the original is untouched
        assert_eq!(step.multiplier().get(), 1.0);
    }

    #[test]
    fn zero_wall_loading_is_a_cooling_step_for_any_projectile() {
        let zero = spec_with("proton", json!([{"dt": "1 s", "wall_loading_MW_m2": 0.0}]));
        let inputs = zero.physical_inputs().unwrap();
        assert_eq!(inputs.schedule[0].multiplier().get(), 0.0);
        assert_eq!(inputs.wall_conversions.len(), 1);
        assert_eq!(
            inputs.wall_conversions[0]["basis"],
            "14_MeV_current_equivalence"
        );
        assert_eq!(inputs.wall_conversions[0]["flux_multiplier"], 0.0);
    }

    #[test]
    fn positive_wall_loading_needs_a_reference_for_a_charged_projectile() {
        let proton = spec_with("proton", json!([{"dt": "1 s", "wall_loading_MW_m2": 1.0}]));
        let error = proton.physical_inputs().unwrap_err();
        assert!(
            error.contains("schedule step 1: wall_loading_MW_m2"),
            "{error}"
        );
        assert!(error.contains("14 MeV neutron current"), "{error}");
        assert!(error.contains("proton projectile"), "{error}");
        // the same step on a neutron library takes the 14 MeV stand-in
        let neutron = spec_with("neutron", json!([{"dt": "1 s", "wall_loading_MW_m2": 1.0}]));
        let inputs = neutron.physical_inputs().unwrap();
        // multiplier = wall * 4.44e13 / total flux (1.0)
        assert_eq!(inputs.schedule[0].multiplier().get(), 4.44e13);
    }
}
