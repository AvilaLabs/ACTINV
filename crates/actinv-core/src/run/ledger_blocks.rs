//! Ledger entries a run adds after its solve, one method per topic.
use super::*;

impl PreparedRun {
    /// Ledger entries for the uncertainty propagation: what was sampled or linearised, and what was covered.
    pub(super) fn ledger_uncertainty(
        &self,
        ledger: &mut serde_json::Value,
        spec: &Spec,
        uncertainty_runtime: &Option<UncertaintyRuntime>,
    ) {
        if let (Some(options), Some(runtime)) = (&spec.uncertainty, &uncertainty_runtime) {
            let flux_running = runtime.flux_channel_requested;
            let flux_excluded_entry = if flux_running {
                "systematic flux uncertainty (transport model, geometry, transport nuclear data); statistical tally error is propagated as the flux channel"
            } else {
                "incident-flux uncertainty"
            };
            let mut record = serde_json::json!({
                "method": runtime.method,
                "band_name": runtime.band_name,
                "confidence_level": options.confidence_level,
                "normal_multiplier": runtime.normal_multiplier,
                "collapse_convention": "group-integrated flux is uniform in energy within each activation group; activation cross sections are groupwise constant; the union of activation and covariance boundaries is integrated",
                "active_parameters": runtime.parameters.len(),
                "covered_parameters": runtime.covered_parameter_positions.len(),
                "uncovered_library_rows": runtime.uncovered_library_rows,
                "absent_cross_parameter_pairs": runtime.absent_cross_parameter_pairs,
                "maximum_covariance_asymmetry_barn2": runtime.maximum_covariance_asymmetry_barn2,
                "excluded_blocks": runtime.excluded_blocks,
                "selected_cram_order": spec.options.cram_order,
                "comparison_cram_order": if spec.options.cram_order == 16 { 48 } else { 16 },
                "excluded_sources": [
                    "decay data, and MF=32 resonance-parameter covariance the covariance file does not carry",
                    "MF=40 radionuclide-production and yield covariance",
                    "fission/product-yield covariance",
                    flux_excluded_entry,
                    "material-composition uncertainty",
                    "response-coefficient uncertainty",
                    "model discrepancy"
                ],
            });
            if flux_running {
                let object = record.as_object_mut().expect("record is an object");
                object.insert("flux_channel_requested".into(), serde_json::json!(true));
                object.insert(
                    "flux_parameters".into(),
                    serde_json::json!(runtime.flux_parameters.len()),
                );
                object.insert(
                    "flux_held_at_nominal".into(),
                    serde_json::json!("energy-dependent fission-yield selection, pruning and mode selection are held at the nominal run's choices while the flux channel is propagated"),
                );
            }
            if let Some(prepared) = &self.covariance {
                let object = record.as_object_mut().expect("record is an object");
                object.insert(
                    "covariance_builder_fingerprint".into(),
                    prepared
                        .index
                        .get("builder_fingerprint")
                        .cloned()
                        .unwrap_or(serde_json::Value::Null),
                );
                object.insert(
                    "covariance_source_manifest_sha256".into(),
                    prepared
                        .index
                        .get("source_manifest_sha256")
                        .cloned()
                        .unwrap_or(serde_json::Value::Null),
                );
            }
            ledger
                .as_object_mut()
                .expect("ledger is an object")
                .insert("uncertainty".into(), record);
            if options.restrict_tangents_to_covered {
                // Only emitted under restriction — byte-identical ledger for
                // the dense path (sealed result hashes must not move).
                ledger["uncertainty"]["tangents_integrated"] = runtime.tangents.len().into();
                ledger["uncertainty"]["per_parameter_sensitivities"] = "covered_rows_only".into();
            }
            if runtime.adjoint {
                // Only emitted when the reverse sweep ran — forward ledgers keep their bytes.
                ledger["uncertainty"]["sensitivity_method"] = "adjoint".into();
            }
            if options.sensitivity_lists == SensitivityLists::Counted {
                // Only emitted when the lists hold just the counted parameters — `full` ledgers keep their bytes.
                ledger["uncertainty"]["sensitivity_lists"] = "counted".into();
            }
        }
    }
}

impl PreparedRun {
    /// Ledger entries for the self-shielding plan.
    pub(super) fn ledger_shielding(
        &self,
        ledger: &mut serde_json::Value,
        spec: &Spec,
        shield_plan: &Option<crate::shielding::ShieldPlan>,
    ) {
        if let (Some(prepared), Some(plan)) = (&self.shielding, &shield_plan) {
            let (model, channel_map) = if plan.mixture.is_some() {
                (
                    "narrow-resonance flux weighting with the actual mixture: in every group that overlaps a supplied nuclide's resolved range, phi(E) = 1/Sigma_t(E) per unit lethargy with Sigma_t the sum of N_i * sigma_t,i from the Doppler-broadened pointwise cross sections (analytic potential scattering for nuclides without a file), and the applied factor is the phi-weighted mean of the cross section over the whole group divided by its infinite-dilution mean",
                    "mt 2 -> elastic; mt 18/19 -> fission; mt 102 -> capture; all other reactions take the total factor",
                )
            } else if plan.geometry.is_some() {
                (
                    "universal sigmoid curve (Martinho, Goncalves and Salgado): per resolved resonance z = N * sigma_peak * y * sqrt(Gamma_gamma / Gamma), G(z) = (A1 - A2) / (1 + (z/z0)^p) + A2; the per-group applied factor is the Gamma_gamma/E^2 * g*Gamma_n/Gamma weighted mean of G over resonances peaking in the group",
                    "reactions = all: every reaction of a shielded nuclide takes the group factor; reactions = capture: only mt 102 does",
                )
            } else {
                (
                    "Bondarenko: sigma_eff_g = sigma_g * ((1 - c_g) + c_g * f(sigma0_eff, T)); factors interpolate in ln(sigma0) and sqrt(T); outside unresolved ranges f = 1",
                    "mt 2 -> elastic; mt 18/19 -> fission; mt 102 -> capture; all other reactions take the total factor",
                )
            };
            let mut shielding_ledger = serde_json::json!({
                "table_sha256": &prepared.sha256,
                "dilution": plan.dilution,
                "sigma0_fixed_b": plan.sigma0_fixed_b,
                "require_complete": spec.options.require_shielding_complete,
                "sigma0_eff_b": plan.sigma0_eff_b,
                "applied_factors": plan.applied,
                "shielding_uncovered": &plan.uncovered_targets,
                "sigma_p_estimated": &plan.sigma_p_estimated,
                "channels": crate::shielding::CHANNELS,
                "model": model,
                "channel_map": channel_map,
            });
            let shielding_object = shielding_ledger
                .as_object_mut()
                .expect("shielding ledger is an object");
            if !plan.dilution_overrides.is_empty() {
                shielding_object.insert(
                    "dilution_overrides".into(),
                    serde_json::json!(&plan.dilution_overrides),
                );
            }
            if let Some(geometry) = &plan.geometry {
                shielding_object.insert("geometry".into(), serde_json::json!(geometry));
                shielding_object.insert(
                    "resonance_files_sha256".into(),
                    serde_json::json!(&prepared.resonance_sha256),
                );
            }
            if let (Some(report), Some(mixture)) = (&plan.mixture, &prepared.options.mixture) {
                let files: Vec<serde_json::Value> = mixture
                    .data_files()
                    .iter()
                    .zip(&prepared.evaluation_sha256)
                    .map(|(reference, sha256)| {
                        serde_json::json!({"path": &reference.path, "sha256": sha256})
                    })
                    .collect();
                let mut block = serde_json::json!(report);
                block["files"] = serde_json::Value::Array(files);
                shielding_object.insert("mixture".into(), block);
            }
            ledger
                .as_object_mut()
                .expect("ledger is an object")
                .insert("shielding".into(), shielding_ledger);
        }
    }
}

impl PreparedRun {
    /// Ledger entries for radiological coverage per step.
    pub(super) fn ledger_radiological(&self, ledger: &mut serde_json::Value, steps: &[StepOut]) {
        if let Some(prepared) = &self.radiological {
            let coverage_per_step = steps
                .iter()
                .filter_map(|step| {
                    step.radiological.as_ref().map(|radiological| {
                        serde_json::json!({
                            "step": step.step,
                            "responses": radiological.responses.iter().map(|response| {
                                let mut entry = serde_json::json!({
                                    "id": &response.id,
                                    "covered_activity_Bq_per_g": response.covered_activity_Bq_per_g,
                                    "missing_activity_Bq_per_g": response.missing_activity_Bq_per_g,
                                    "activity_coverage_fraction": response.activity_coverage_fraction,
                                    "contributing_nuclide_count": response.contributing_nuclide_count,
                                    "missing_active_nuclides": &response.missing_active_nuclides,
                                });
                                // Present only when a table lists unlimited nuclides or covered
                                // progeny and one is active, so other ledgers keep their bytes.
                                let object = entry.as_object_mut().expect("entry is an object");
                                if !response.unlimited_active_nuclides.is_empty() {
                                    object.insert(
                                        "unlimited_active_nuclides".into(),
                                        serde_json::json!(&response.unlimited_active_nuclides),
                                    );
                                }
                                if !response.covered_by_parent.is_empty() {
                                    object.insert(
                                        "covered_by_parent".into(),
                                        serde_json::json!(&response.covered_by_parent),
                                    );
                                }
                                entry
                            }).collect::<Vec<_>>(),
                        })
                    })
                })
                .collect::<Vec<_>>();
            ledger.as_object_mut().expect("ledger is an object").insert(
                "radiological".into(),
                serde_json::json!({
                    "table_sha256": &prepared.sha256,
                    "require_complete": prepared.options.require_complete,
                    "formula": {
                        "clearance_index_and_waste_index": "sum(1000 * activity_Bq_per_g / limit_Bq_per_kg)",
                        "ingestion_dose_and_inhalation_dose": "sum(activity_Bq_per_g * dose_coefficient_Sv_per_Bq)",
                    },
                    "scenario_semantics": "the caller selects and hash-pins the regulatory or dose-coefficient table; ACTINV applies no intake mass, occupancy, frequency, retention factor or safety factor",
                    "missing_coefficient_semantics": "positive activity without a coefficient is excluded from the value, reported exactly, and never treated as a zero coefficient",
                    "coverage_per_step": coverage_per_step,
                }),
            );
            if prepared.table.has_exemptions() {
                ledger["radiological"]["exemption_semantics"] = "a nuclide the table lists as unlimited, or a progeny whose listed parent has positive activity, is counted as covered activity with zero contribution and is reported separately; it is never in missing_active_nuclides".into();
            }
            if prepared.table.has_a2() {
                ledger["radiological"]["formula"]["a2"] = "sum(activity_Bq_per_g / A2_Bq)".into();
            }
            if prepared.table.has_activity_limit() {
                ledger["radiological"]["formula"]["activity_limit"] =
                    "sum(activity_Bq_per_g / limit_Bq)".into();
            }
        }
    }
}

impl PreparedRun {
    /// Ledger entries for schedule steps that switch library.
    #[allow(
        clippy::too_many_arguments,
        reason = "the block reads that many of the run's values; each is one argument"
    )]
    pub(super) fn ledger_step_libraries(
        &self,
        ledger: &mut serde_json::Value,
        sched: &[PhysicalStep],
        step_spectrum_id: &[Option<usize>],
        extra_spectra: &[&[f64]],
        step_library_ledgers: &[Option<RateLedger>],
        bulk_inv: &composition::IsotopeInventory,
        base_flux_total: crate::quantity::ParticleFlux,
        has_step_library: bool,
        pathways_suppressed: bool,
    ) {
        if has_step_library {
            let libraries: Vec<serde_json::Value> = self
                .step_libraries
                .iter()
                .enumerate()
                .map(|(slot, step_library)| {
                    let steps_on: Vec<usize> = sched
                        .iter()
                        .enumerate()
                        .filter(|(_, step)| step.library == Some(slot))
                        .map(|(si, _)| si + 1)
                        .collect();
                    let fluence: f64 = sched
                        .iter()
                        .enumerate()
                        .filter(|(_, step)| step.library == Some(slot))
                        .map(|(si, step)| {
                            let total: f64 = step_spectrum_id[si].map_or_else(
                                || base_flux_total.get(),
                                |id| extra_spectra[id].iter().sum(),
                            );
                            (step.duration() * step.multiplier()).get() * total
                        })
                        .sum();
                    let rates = step_library_ledgers[slot].as_ref();
                    // Initial-material nuclides this library has no row for: they do not react on its steps.
                    let targets_with_rows: BTreeSet<(i32, i32)> = step_library
                        .library
                        .rows()
                        .iter()
                        .filter_map(|row| step_library.library_targets.get(row.target).copied())
                        .collect();
                    let material_nuclides_without_rows: Vec<String> = bulk_inv
                        .keys()
                        .filter(|key| !targets_with_rows.contains(key))
                        .map(|&(za, liso)| name_of(za, liso))
                        .collect();
                    serde_json::json!({
                        "library": step_library.reference.path,
                        "library_sha256": step_library.library_sha,
                        "projectile": step_library.projectile.name(),
                        "group_structure": step_library.group_structure,
                        "steps": steps_on,
                        "fluence_particles_cm2": fluence,
                        "material_nuclides_without_rows": material_nuclides_without_rows,
                        "products_no_evaluated_decay_data": rates.map(|ledger| &ledger.products_no_decay_data),
                        "products_unmapped_to_leakage": rates.map(|ledger| &ledger.products_unmapped),
                        "isomer_state_absent_from_decay_library_used_ground": rates.map(|ledger| &ledger.isomer_fell_back_to_ground),
                        "targets_absent_from_decay_library": rates.map(|ledger| {
                            ledger
                                .targets_absent_from_decay_lib
                                .iter()
                                .map(|(z, l)| format!("{z}_{l}"))
                                .collect::<Vec<_>>()
                        }),
                    })
                })
                .collect();
            ledger.as_object_mut().expect("ledger is an object").insert(
                "step_libraries".into(),
                serde_json::json!({
                    "libraries": libraries,
                    "fluence_note": "schedule.fluence_* and steps[].fluence_* accumulate every step's own spectrum total whatever its projectile; the per-library fluence is listed above",
                    "pathways_suppressed": pathways_suppressed.then_some(
                        "schedule library overrides declared; pathway attribution covers the base library only"
                    ),
                }),
            );
        }
    }
}

impl PreparedRun {
    /// Ledger entries for spontaneous-fission coverage: states with and without yield and nu-bar data.
    pub(super) fn ledger_spontaneous(
        &self,
        ledger: &mut serde_json::Value,
        ch: &chain::Chain,
        active_fission_parents: &std::collections::HashSet<String>,
    ) {
        if let Some(prepared) = &self.spontaneous {
            // Coverage is reported for states that are present in this solve, not for every state
            // in the decay library with an SF branch.
            let active =
                |key: &(i32, i32)| active_fission_parents.contains(&format!("{}_{}", key.0, key.1));
            let active_names = |keys: &[(i32, i32)]| -> Vec<String> {
                let mut keys: Vec<(i32, i32)> =
                    keys.iter().copied().filter(|key| active(key)).collect();
                keys.sort_unstable();
                keys.dedup();
                keys.into_iter().map(|key| name_of(key.0, key.1)).collect()
            };
            let sf_states: Vec<(i32, i32)> = ch
                .ledger
                .sf_decay
                .iter()
                .map(|&(column, _)| ch.keys[column])
                .collect();
            let (with_nubar, without_nubar): (Vec<_>, Vec<_>) = sf_states
                .iter()
                .copied()
                .partition(|key| prepared.nubar.contains_key(key));
            ledger.as_object_mut().expect("ledger is an object").insert(
                "spontaneous_fission".into(),
                serde_json::json!({
                    "yield_files": prepared.yield_inputs.iter().map(|(reference, sha, parents)| serde_json::json!({
                        "path": reference.path,
                        "sha256": sha,
                        "parents": parents.iter().map(|parent| name_of(parent.0, parent.1)).collect::<Vec<_>>(),
                    })).collect::<Vec<_>>(),
                    "yield_selection": "independent yields at the lowest tabulated incident energy (E = 0 for spontaneous fission)",
                    "yield_sum_per_parent": prepared
                        .yields
                        .iter()
                        .filter(|(parent, _)| active(parent))
                        .map(|(parent, products)| (name_of(parent.0, parent.1), products.values().sum::<f64>()))
                        .collect::<BTreeMap<_, _>>(),
                    "routed_to_products": active_names(&ch.ledger.sf_routed),
                    "uncovered_to_leakage": active_names(&ch.ledger.sf_uncovered),
                    "products_to_leakage": ch
                        .ledger
                        .sf_product_leakage
                        .iter()
                        .filter(|entry| active_fission_parents.contains(&entry.parent))
                        .collect::<Vec<_>>(),
                    "nubar_covered": active_names(&with_nubar),
                    "nubar_uncovered": active_names(&without_nubar),
                    "nubar_inputs": prepared.nubar_inputs,
                    "scope": "coverage lists name states present in this solve; states with an SF branch and no yield data keep the branch on leakage, and states with no nu-bar add to uncovered_sf_decays_per_s_per_g, never an estimate",
                }),
            );
        }
    }
}

impl PreparedRun {
    /// Ledger entries for power-driven steps and the KERMA table's coverage.
    pub(super) fn ledger_power(
        &self,
        ledger: &mut serde_json::Value,
        steps: &[StepOut],
        has_power: bool,
        kerma_loaded: &Option<LoadedKerma>,
        kerma_uncovered: &[String],
        kerma_damage_uncovered: &Option<Vec<String>>,
    ) {
        if let Some(loaded) = &kerma_loaded {
            let powered: Vec<(usize, &PowerStepOut)> = steps
                .iter()
                .filter_map(|step| step.power.as_ref().map(|power| (step.step, power)))
                .collect();
            ledger.as_object_mut().expect("ledger is an object").insert(
                "kerma".into(),
                serde_json::json!({
                    "table_sha256": &loaded.sha256,
                    "require_complete": loaded.options.require_complete,
                    "uncovered_composition_targets": &kerma_uncovered,
                    "model": "heating = flux_multiplier * sum_i N_i * sum_g K_ig * phi_g * 10^-24 cm^2/b * 1.602176634e-19 W; N_i are the tracked or reservoir inventories at the step end, so transmutation products with a table row contribute and products without one contribute nothing",
                    "units": {
                        "heating_W_per_g": "watts per gram of material",
                        "heating_W_cm3": "watts per cubic centimetre; present only with material.density_g_cm3",
                        "damage_energy_eV_per_g_s": "eV per gram per second from MT=444 rows",
                    },
                    "power": if has_power {
                        Some(serde_json::json!({
                            "steps": powered.len(),
                            "power_tolerance": loaded.options.power_tolerance,
                            "max_substeps": loaded.options.max_substeps,
                            "substeps_total": powered.iter().map(|(_, power)| power.substeps).sum::<usize>(),
                            "max_power_drift": powered
                                .iter()
                                .map(|(_, power)| power.max_power_drift)
                                .fold(0.0f64, f64::max),
                            "steps_not_converged": powered
                                .iter()
                                .filter(|(_, power)| !power.converged)
                                .map(|(step, _)| *step)
                                .collect::<Vec<_>>(),
                            "model": "power = flux_multiplier * sum_i N_i * k_i; each step is split into equal sub-intervals, the multiplier is set at the start of each from the composition then reached, and the split doubles up to max_substeps until every sub-interval's end power is within power_tolerance of the request (relative); the reported drift is that end-of-interval departure",
                            "estimate": "the start-of-run composition sizes the flux used for rate pruning and the burnup-mode decision before the schedule is solved; achieved multipliers are reported per step",
                        }))
                    } else {
                        None
                    },
                }),
            );
            if let Some(uncovered) = &kerma_damage_uncovered {
                ledger["kerma"]["damage_energy_uncovered_composition_targets"] =
                    serde_json::json!(uncovered);
            }
        }
    }
}

impl PreparedRun {
    /// Ledger entries for feed and removal: atoms fed and removed per nuclide.
    #[allow(
        clippy::too_many_arguments,
        reason = "the block reads that many of the run's values; each is one argument"
    )]
    pub(super) fn ledger_feed_removal(
        &self,
        ledger: &mut serde_json::Value,
        ch: &chain::Chain,
        sched: &[PhysicalStep],
        steps: &[StepOut],
        has_feed: bool,
        has_removal: bool,
        pathways_suppressed: bool,
        removal_reservoir_exempt: &[String],
    ) {
        if has_feed || has_removal {
            let mut fed_atoms_per_g: BTreeMap<String, f64> = BTreeMap::new();
            for step in sched {
                for ((za, liso), rate) in &step.feed {
                    *fed_atoms_per_g.entry(name_of(*za, *liso)).or_insert(0.0) +=
                        rate * step.duration().get();
                }
            }
            let removal_declared: Vec<_> = sched
                .iter()
                .enumerate()
                .flat_map(|(si, step)| {
                    step.removal.iter().map(move |(selector, rate)| {
                        let selected = match selector {
                            crate::spec::RemovalSelector::Nuclide(za, liso) => {
                                vec![name_of(*za, *liso)]
                            }
                            crate::spec::RemovalSelector::Element(z) => ch
                                .keys
                                .iter()
                                .filter(|key| key.0 / 1000 == *z)
                                .map(|key| name_of(key.0, key.1))
                                .collect(),
                        };
                        serde_json::json!({
                            "step": si + 1,
                            "rate_per_s": rate,
                            "selected_states": selected,
                        })
                    })
                })
                .collect();
            ledger.as_object_mut().expect("ledger is an object").insert(
                "feed_removal".into(),
                serde_json::json!({
                    "feed_atoms_per_g_total": fed_atoms_per_g,
                    "removal_declared": removal_declared,
                    "removal_reservoir_exempt": removal_reservoir_exempt,
                    "removed_atoms_per_g_final": steps
                        .last()
                        .and_then(|step| step.removed_atoms_per_g),
                    "pathways_suppressed": pathways_suppressed.then_some(
                        "feed/removal declared; pathway attribution covers production chains only"
                    ),
                }),
            );
        }
    }
}
