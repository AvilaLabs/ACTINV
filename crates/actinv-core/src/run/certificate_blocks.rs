//! Certificate entries a run adds after its solve, one method per topic.
use super::*;

impl PreparedRun {
    /// Certificate entries for the self-shielding treatment the run applied.
    pub(super) fn certify_shielding(
        &self,
        certificate: &mut serde_json::Value,
        shield_plan: &Option<crate::shielding::ShieldPlan>,
    ) {
        if let (Some(prepared), Some(plan)) = (&self.shielding, &shield_plan) {
            let certificate_object = certificate
                .as_object_mut()
                .expect("certificate is an object");
            let (format_name, channel_map, method_limits) = if plan.mixture.is_some() {
                (
                    "pointwise-mixture",
                    "mt 2 -> elastic; mt 18/19 -> fission; mt 102 -> capture; all other reactions take the total factor",
                    serde_json::json!([
                        "factors cover the groups that overlap the resolved resonance ranges of the supplied evaluations, each integrated over the whole group; other groups, including the unresolved range, are unshielded (scale 1)",
                        "the weighting spectrum is 1/Sigma_t(E) with the declared mixture's own total: narrow-resonance flux weighting with no resonance-interference or spatial (geometry) effect and no energy-dependent slowing-down source",
                        "pointwise cross sections are the build-library reconstruction (resonance + MF=3 background) Doppler broadened to the run temperature; the total adds each channel's resonance contribution to the MF=3 MT 1 background",
                        "composition nuclides without an evaluation file contribute only the analytic potential-scattering estimate to the mixture total",
                        "damage-energy observables are not shielded",
                        "composition uses the declared material, not evolved inventories",
                    ]),
                )
            } else if plan.geometry.is_some() {
                (
                    "sigmoid-curve-geometry",
                    "reactions = all: every reaction of a shielded nuclide takes the group factor; reactions = capture: only mt 102 does",
                    serde_json::json!([
                        "sigmoid parameters A1, A2, z0, p are the Martinho et al. fit quoted in the FISPACT-II manual (Eqs. 45-48); the peak cross section is the single-level Breit-Wigner value 4*pi/k^2 * g*Gamma_n/Gamma",
                        "Sigma_tot at each resonance counts only the shielded nuclide's own peak; the other mixture components are neglected (resonances are assumed not to overlap)",
                        "Breit-Wigner, Reich-Moore and R-matrix-limited (LRF=7) resolved resonances are used, each as a single level (LRF=7: neutron, capture and all-channel width sums; closed channels contribute nothing; IFG=1 amplitudes become widths 2*P*gamma^2); only levels inside the [EL, EH] of the range that lists them count, and the unresolved range is not shielded",
                        "damage-energy observables are not shielded",
                        "number densities use the declared material and density, not evolved inventories",
                    ]),
                )
            } else {
                (
                    "actinv-shield-table-1",
                    "mt 2 -> elastic; mt 18/19 -> fission; mt 102 -> capture; all other reactions take the total factor",
                    serde_json::json!([
                        "resolved-resonance segments fold a SIGMA1-broadened pointwise quadrature per temperature column; unresolved segments carry PURR-style probability tables",
                        "factors apply to collapsed group rates via the full-group Bondarenko fold: covered segments carry the probability-table weight, the uncovered part is suppressed by sigma0/(sigma0+background total)",
                        "damage-energy observables are not shielded",
                        "composition dilution uses the declared material, not evolved inventories",
                        "sigma_p for composition members absent from the table is the analytic channel-radius estimate",
                    ]),
                )
            };
            let mut shielding_certificate = serde_json::json!({
                "format": format_name,
                "table_sha256": prepared.sha256,
                "dilution": plan.dilution,
                "sigma0_fixed_b": plan.sigma0_fixed_b,
                "temperature_K": self.temperature_K.get(),
                "sigma0_eff_b": plan.sigma0_eff_b,
                "applied_factors": plan.applied,
                "shielding_uncovered": plan.uncovered_targets,
                "sigma_p_estimated": plan.sigma_p_estimated,
                "channel_map": channel_map,
                "method_limits": method_limits,
            });
            let shielding_object = shielding_certificate
                .as_object_mut()
                .expect("shielding certificate is an object");
            if !plan.dilution_overrides.is_empty() {
                shielding_object.insert(
                    "dilution_overrides".into(),
                    serde_json::json!(&plan.dilution_overrides),
                );
            }
            if let Some(geometry) = &plan.geometry {
                shielding_object.insert("geometry".into(), serde_json::json!(geometry));
            }
            if let Some(report) = &plan.mixture {
                shielding_object.insert("mixture".into(), serde_json::json!(report));
            }
            certificate_object.insert("shielding".into(), shielding_certificate);
            let inputs = certificate_object
                .get_mut("inputs")
                .and_then(serde_json::Value::as_object_mut)
                .expect("certificate inputs is an object");
            if let Some(table) = &prepared.options.table {
                inputs.insert(
                    "shielding_table".into(),
                    serde_json::json!({
                        "path": &table.path,
                        "sha256_declared": &table.sha256,
                        "sha256": &prepared.sha256,
                    }),
                );
            }
            if let Some(geometry) = &prepared.options.geometry {
                let files: Vec<serde_json::Value> = geometry
                    .resonance_files
                    .iter()
                    .zip(&prepared.resonance_sha256)
                    .map(|(reference, sha256)| {
                        serde_json::json!({
                            "path": &reference.path,
                            "sha256_declared": &reference.sha256,
                            "sha256": sha256,
                        })
                    })
                    .collect();
                inputs.insert(
                    "shielding_resonance_files".into(),
                    serde_json::Value::Array(files),
                );
            }
            if let Some(mixture) = &prepared.options.mixture {
                let files: Vec<serde_json::Value> = mixture
                    .data_files()
                    .iter()
                    .zip(&prepared.evaluation_sha256)
                    .map(|(reference, sha256)| {
                        serde_json::json!({
                            "path": &reference.path,
                            "sha256_declared": &reference.sha256,
                            "sha256": sha256,
                        })
                    })
                    .collect();
                inputs.insert(
                    format!("shielding_{}_files", mixture.data_kind()),
                    serde_json::Value::Array(files),
                );
            }
        }
    }
}

impl PreparedRun {
    /// Certificate entries for the uncertainty propagation.
    pub(super) fn certify_uncertainty(
        &self,
        certificate: &mut serde_json::Value,
        spec: &Spec,
        uncertainty_runtime: &Option<UncertaintyRuntime>,
    ) {
        if let (Some(options), Some(runtime)) = (&spec.uncertainty, &uncertainty_runtime) {
            let flux_running = runtime.flux_channel_requested;
            let flux_excluded_entry = if flux_running {
                "systematic flux (statistical tally error covered by the flux channel)"
            } else {
                "flux"
            };
            let certificate_object = certificate
                .as_object_mut()
                .expect("certificate is an object");
            certificate_object.insert(
                "uncertainty".into(),
                serde_json::json!({
                    "method": runtime.method,
                    "band_name": runtime.band_name,
                    "confidence_level": options.confidence_level,
                    "selected_cram_order": spec.options.cram_order,
                    "comparison_cram_order": if spec.options.cram_order == 16 { 48 } else { 16 },
                    "collapse_convention": "uniform flux per unit energy inside activation groups, integrated on the union boundary grid",
                    "excluded_sources": ["decay/MF=32 not in the covariance file", "production/MF=40 and yields", flux_excluded_entry, "composition", "response coefficients", "model discrepancy"],
                }),
            );
            if let Some(prepared) = &self.covariance {
                certificate_object
                    .get_mut("inputs")
                    .and_then(serde_json::Value::as_object_mut)
                    .expect("certificate inputs is an object")
                    .insert(
                        "covariance".into(),
                        serde_json::json!({
                            "path": options.covariance.as_ref().map(|c| c.path.as_str()),
                            "sha256_declared": options.covariance.as_ref().map(|c| c.sha256.as_str()),
                            "sha256": prepared.sha256,
                            "index": {"path": prepared.index_path, "sha256": prepared.index_sha256},
                            "source_manifest_sha256": prepared.index.get("source_manifest_sha256"),
                            "builder_fingerprint": prepared.index.get("builder_fingerprint"),
                        }),
                    );
            }
        }
    }
}
