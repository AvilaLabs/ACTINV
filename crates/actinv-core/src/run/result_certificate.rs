//! Stage 28 of a run: the run's certificate: the solver, the hash-pinned inputs and the options that shaped the result, assembled with the ledger.
use super::*;

impl PreparedRun {
    /// Stage 28 of a run: the run's certificate: the solver, the hash-pinned inputs and the options that shaped the result, assembled with the ledger.
    pub(super) fn build_certificate(
        &self,
        inputs: &super::result_ledger::ResultInputs<'_>,
        entry_point: &str,
    ) -> serde_json::Value {
        let super::result_ledger::ResultInputs {
            spec,
            mode,
            fission_yield_selection,
            fission_yield_weights,
            photon_model,
            want_depletion,
            depletion_with_covariance,
            decay_only,
            kerma_loaded,
            shield_plan,
            damage_plan,
            uncertainty_runtime,
            has_step_library,
            ..
        } = *inputs;
        let library_sha = &self.library_sha;
        let idx_path = &self.index_path;
        let index_sha = &self.index_sha;
        let decay_primary_sha = &self.decay_primary_sha;
        let decay_fallback_sha = &self.decay_fallback_sha;
        let decay_overrides_sha = &self.decay_overrides_sha;
        let response_sha = &self.response_sha;
        let fission_yield_inputs: Vec<_> = self
            .fission_yield_inputs
            .iter()
            .map(|(reference, computed_sha, parent)| {
                let data = &self.fission_yields[parent];
                serde_json::json!({
                    "path": reference.path,
                    "sha256_declared": reference.sha256,
                    "sha256": computed_sha,
                    "parent": name_of(parent.0, parent.1),
                    "parent_ZA": parent.0,
                    "parent_LISO": parent.1,
                    "awr": data.awr,
                    "independent": data.independent.iter().map(|table| serde_json::json!({
                        "energy_eV": table.energy_ev,
                        "products": table.products.len(),
                        "sum": table.sum,
                    })).collect::<Vec<_>>(),
                    "cumulative_tables": data.cumulative.len(),
                })
            })
            .collect();
        let mut certificate = serde_json::json!({
            "solver": concat!("actinv-core ", env!("CARGO_PKG_VERSION")),
            "entry_point": entry_point,
            "library": spec.library.path, "library_sha256_declared": spec.library.sha256,
            "decay_primary": spec.decay.primary, "decay_fallback": spec.decay.fallback,
            "inputs": {
                "library": {"path": spec.library.path, "sha256": library_sha},
                "library_index": {"path": idx_path, "sha256": index_sha},
                "decay_primary": {"path": spec.decay.primary, "sha256": decay_primary_sha},
                "decay_fallback": spec.decay.fallback.as_ref().filter(|p| !p.is_empty()).zip(decay_fallback_sha.as_ref())
                    .map(|(path, sha)| serde_json::json!({"path": path, "sha256": sha})),
                "decay_overrides": spec.decay.overrides.as_ref().filter(|p| !p.is_empty()).zip(decay_overrides_sha.as_ref())
                    .map(|(path, sha)| serde_json::json!({"path": path, "sha256": sha})),
                "photon_response": spec.photon.response.as_ref().zip(response_sha.as_ref())
                    .map(|(r, sha)| serde_json::json!({"path": r.path, "sha256": sha})),
                "fission_yields": fission_yield_inputs,
            },
            "tables_provenance": composition::provenance(),
            "cram": format!("CRAM-{}, incomplete partial fractions (Pusa, NSE 182:297, 2016)", spec.options.cram_order),
            "mode": mode, "prune": spec.options.prune, "bmin_atoms_per_g": spec.options.bmin_atoms_per_g,
            "material_basis": spec.material.basis,
            "photon": {"group_structure": spec.photon.group_structure, "build_up_factor": spec.photon.build_up_factor,
                       "gamma_constant_cutoff_eV": spec.photon.gamma_constant_cutoff_eV},
            "fission_yields": {
                "energy": spec.fission_yields.energy,
                "fixed_energy_eV": spec.fission_yields.fixed_energy_eV,
                "selection": fission_yield_selection,
            },
        });
        // Opt-in components are recorded only when requested, so default certificates keep their bytes.
        if spec.fission_yields.yields != "independent" {
            certificate["fission_yields"]["yields"] = spec.fission_yields.yields.clone().into();
        }
        if let Some(selection) = &spec.fission_yields.parents {
            certificate["fission_yields"]["parents"] = serde_json::json!(selection);
        }
        if spec.fission_yields.energy == "rate_weighted" {
            certificate["fission_yields"]["weights"] = serde_json::json!(fission_yield_weights);
        }
        if want_depletion {
            certificate["depletion"] = serde_json::json!({
                "formula": "removal per atom = lambda + sum of loss rows (sigma phi multiplier)",
                "uncertainty": if depletion_with_covariance {
                    "sqrt(w^T C w) of the MF=33 covariance, w = sigma_g phi_g / sum(sigma phi)"
                } else {
                    "none (no MF=33 covariance in this run)"
                },
            });
        }
        if let Some(point) = &spec.photon.point_source {
            certificate["photon"]["point_source"] = serde_json::json!({
                "formula": "FISPACT-II manual Eq. 63: D = C sum_i mu_a(E_i) exp(-mu(E_i) r) m_s S(E_i) / (4 pi r^2), group centroids, no build-up",
                "distance_m": point.distance_m,
                "air_attenuation": point.air_attenuation,
                "air_density_g_cm3": point.air_attenuation.then_some(point.air_density_g_cm3),
            });
        }
        if let Some(brems) = &spec.photon.bremsstrahlung {
            certificate["photon"]["bremsstrahlung"] = serde_json::json!({
                "model": "FISPACT-II manual appendix C.7.4, Eqs. 65-68: beta-minus electrons per decay f (summed branching ratio of the beta-minus modes) at the mean energy ER/f of one electron (ER: the STYP=1 average energy per decay of the parent), atom-fraction Z_eff; the Eq. 67 bin-midpoint energy rule, with energy_closure and zero_lower_edge_energy_fraction reported",
                "nuclides": &brems.nuclides,
                "mean_beta_energy": "STYP=1 spectrum average energy per decay of the decay record divided by the beta-minus electrons per decay from its decay modes; never inferred",
            });
        }
        if photon_model.estimate_missing {
            certificate["photon"]["missing_spectra"] = serde_json::json!({
                "request": "estimate",
                "model": photon::ESTIMATE_MODEL_DESCRIPTION,
                "exponent_a": photon::ESTIMATE_EXPONENT,
                "e_max_beta_plus_ec_other_eV": photon::ESTIMATE_DEFAULT_E_MAX_EV,
                "e_max_beta_minus": "2 x mean light-particle energy per decay (MT=457 index 0)",
                "e_max_isomeric_transition": "mean electromagnetic energy per decay (MT=457 index 2)",
                "q_value_cap": "largest Q-value of the decay modes with positive branching, when positive",
                "dose_bounds": "power times the exact smallest and largest dose per unit power over the energy intervals of the groups whose lower edge is below the energy cap (clipped to the cap), valid for any energy-conserving spectrum because the dose model's group centroid lies in its group's interval; energies below the response's lowest give no dose",
            });
        }
        if photon_model.exclude_xrays {
            certificate["photon"]["exclude_xrays"] = serde_json::json!({
                "request": true,
                "rule": "STYP 9 spectra count toward the evaluated total used to scale each nuclide to its mean electromagnetic energy and are then removed from the photon source; the removed power is reported as excluded_xray_power_W_g",
            });
        }
        self.certify_uncertainty(&mut certificate, spec, uncertainty_runtime);
        if decay_only {
            // P124: no activation library was read, so none is certified.
            let certificate_object = certificate
                .as_object_mut()
                .expect("certificate is an object");
            certificate_object.insert("decay_only".into(), serde_json::json!(true));
            let inputs = certificate_object
                .get_mut("inputs")
                .and_then(serde_json::Value::as_object_mut)
                .expect("certificate inputs is an object");
            inputs.insert("library".into(), serde_json::Value::Null);
            inputs.insert("library_index".into(), serde_json::Value::Null);
        }
        if let Some(provenance) = &self.unmodeled_table {
            certificate
                .as_object_mut()
                .expect("certificate is an object")
                .get_mut("inputs")
                .and_then(serde_json::Value::as_object_mut)
                .expect("certificate inputs is an object")
                .insert("unmodeled_table".into(), provenance.clone());
        }
        if let Some(provenance) = &self.unmodeled_evalspread {
            certificate
                .as_object_mut()
                .expect("certificate is an object")
                .get_mut("inputs")
                .and_then(serde_json::Value::as_object_mut)
                .expect("certificate inputs is an object")
                .insert("unmodeled_evalspread".into(), provenance.clone());
        }
        if has_step_library {
            let entries: Vec<serde_json::Value> = self
                .step_libraries
                .iter()
                .map(|step_library| {
                    serde_json::json!({
                        "projectile": step_library.projectile.name(),
                        "library": {"path": step_library.reference.path, "sha256": step_library.library_sha},
                        "library_index": {"path": step_library.index_path, "sha256": step_library.index_sha},
                    })
                })
                .collect();
            certificate
                .as_object_mut()
                .expect("certificate is an object")
                .get_mut("inputs")
                .and_then(serde_json::Value::as_object_mut)
                .expect("certificate inputs is an object")
                .insert("step_libraries".into(), serde_json::Value::Array(entries));
        }
        if let Some(prepared) = &self.radiological {
            let mut metadata = prepared.table.certificate_metadata();
            let metadata_object = metadata
                .as_object_mut()
                .expect("radiological metadata is an object");
            metadata_object.insert(
                "require_complete".into(),
                serde_json::Value::Bool(prepared.options.require_complete),
            );
            metadata_object.insert(
                "scenario_semantics".into(),
                serde_json::Value::String(
                    "the caller selects and hash-pins the regulatory or dose-coefficient table; ACTINV applies no intake mass, occupancy, frequency, retention factor or safety factor".into(),
                ),
            );
            metadata_object.insert(
                "missing_coefficient_semantics".into(),
                serde_json::Value::String(
                    "positive activity without a coefficient is excluded from the value, reported exactly, and never treated as a zero coefficient".into(),
                ),
            );
            let certificate_object = certificate
                .as_object_mut()
                .expect("certificate is an object");
            certificate_object.insert("radiological".into(), metadata);
            certificate_object
                .get_mut("inputs")
                .and_then(serde_json::Value::as_object_mut)
                .expect("certificate inputs is an object")
                .insert(
                    "radiological_table".into(),
                    serde_json::json!({
                        "path": &prepared.options.table.path,
                        "sha256_declared": &prepared.options.table.sha256,
                        "sha256": &prepared.sha256,
                    }),
                );
        }
        if let Some(prepared) = &self.damage {
            let mut metadata = prepared.table.certificate_metadata();
            let metadata_object = metadata
                .as_object_mut()
                .expect("damage metadata is an object");
            metadata_object.insert(
                "require_complete".into(),
                serde_json::Value::Bool(prepared.options.require_complete),
            );
            let spec_energies = &prepared.options.displacement_energy_eV;
            metadata_object.insert(
                "displacement_energy_eV".into(),
                match damage_plan {
                    Some(plan) => serde_json::to_value(plan.effective_energies(spec_energies)),
                    None => serde_json::to_value(spec_energies),
                }
                .expect("displacement energies serialize"),
            );
            let certificate_object = certificate
                .as_object_mut()
                .expect("certificate is an object");
            certificate_object.insert("damage".into(), metadata);
            certificate_object
                .get_mut("inputs")
                .and_then(serde_json::Value::as_object_mut)
                .expect("certificate inputs is an object")
                .insert(
                    "damage_table".into(),
                    serde_json::json!({
                        "path": &prepared.options.table.path,
                        "sha256_declared": &prepared.options.table.sha256,
                        "sha256": &prepared.sha256,
                    }),
                );
        }
        if let Some(loaded) = kerma_loaded {
            let mut metadata = loaded.table.certificate_metadata();
            let metadata_object = metadata
                .as_object_mut()
                .expect("kerma metadata is an object");
            metadata_object.insert(
                "require_complete".into(),
                serde_json::Value::Bool(loaded.options.require_complete),
            );
            let certificate_object = certificate
                .as_object_mut()
                .expect("certificate is an object");
            certificate_object.insert("kerma".into(), metadata);
            certificate_object
                .get_mut("inputs")
                .and_then(serde_json::Value::as_object_mut)
                .expect("certificate inputs is an object")
                .insert(
                    "kerma_table".into(),
                    serde_json::json!({
                        "path": &loaded.options.table.path,
                        "sha256_declared": &loaded.options.table.sha256,
                        "sha256": &loaded.sha256,
                    }),
                );
        }
        self.certify_shielding(&mut certificate, shield_plan);
        if let Some(prepared) = &self.spontaneous {
            certificate
                .as_object_mut()
                .expect("certificate is an object")
                .get_mut("inputs")
                .and_then(serde_json::Value::as_object_mut)
                .expect("certificate inputs is an object")
                .insert(
                    "spontaneous_fission".into(),
                    serde_json::json!({
                        "yield_files": prepared.yield_inputs.iter().map(|(reference, sha, parents)| serde_json::json!({
                            "path": reference.path,
                            "sha256_declared": reference.sha256,
                            "sha256": sha,
                            "parents": parents.iter().map(|parent| name_of(parent.0, parent.1)).collect::<Vec<_>>(),
                        })).collect::<Vec<_>>(),
                        "nubar": prepared.nubar_inputs,
                    }),
                );
        }
        if !spec.projectile.is_neutron() {
            certificate
                .as_object_mut()
                .expect("certificate is an object")
                .insert(
                    "projectile".into(),
                    serde_json::Value::String(spec.projectile.name().into()),
                );
        }
        certificate
    }
}
