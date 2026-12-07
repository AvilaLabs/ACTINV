//! The spec-independent preparation (`PreparedRun`) and the data it holds, with its accessors,
//! compatibility check, yield and decay inputs, and run entry points.
use super::*;

/// Fission-yield sampling input: (parent nuclide key, yield, rel_sigma).
pub(crate) type YieldInputs = Vec<((i32, i32, i32, i32), f64, f64)>;

/// CRAM coefficients from the generated table (controls/gen_cram.py); never transcribed by hand.
pub(super) fn cram(order: u8) -> Cram {
    use crate::cram_coeffs::{
        CRAM16_ALPHA, CRAM16_ALPHA0, CRAM16_THETA, CRAM48_ALPHA, CRAM48_ALPHA0, CRAM48_THETA,
    };
    fn from_pairs(alpha0: f64, theta: &[(f64, f64)], alpha: &[(f64, f64)]) -> Cram {
        Cram {
            alpha0,
            theta: theta.iter().map(|(r, i)| C64::new(*r, *i)).collect(),
            alpha: alpha.iter().map(|(r, i)| C64::new(*r, *i)).collect(),
        }
    }
    match order {
        16 => from_pairs(CRAM16_ALPHA0, &CRAM16_THETA, &CRAM16_ALPHA),
        48 => from_pairs(CRAM48_ALPHA0, &CRAM48_THETA, &CRAM48_ALPHA),
        _ => unreachable!("spec validation accepts only CRAM-16/48"),
    }
}

/// A library a schedule step switches to (`Step.library`), verified and loaded beside the base one. It shares the
/// run's decay chain: only its collapsed reaction rates differ, so the state vector needs no remapping.
pub(super) struct PreparedStepLibrary {
    pub(super) reference: LibraryRef,
    pub(super) projectile: Projectile,
    pub(super) library_sha: String,
    pub(super) index_path: String,
    pub(super) index_sha: String,
    pub(super) library: ActivationLibrary,
    pub(super) library_targets: Vec<(i32, i32)>,
    pub(super) group_structure: Option<String>,
}

/// Immutable, verified nuclear data shared by ordinary and mesh solves.
///
/// A prepared value owns the decompressed activation library, parsed decay records, decay
/// chain, index and optional photon response. It is `Send + Sync` by construction, so mesh
/// workers borrow it without cloning or re-reading source files.
pub struct PreparedRun {
    pub(super) library_path: String,
    pub(super) library_sha_declared: Option<String>,
    pub(super) library_sha: String,
    pub(super) index_path: String,
    pub(super) index_sha: String,
    pub(super) index: serde_json::Value,
    pub(super) library: ActivationLibrary,
    pub(super) library_targets: Vec<(i32, i32)>,
    pub(super) decay_primary: String,
    pub(super) decay_primary_sha: String,
    pub(super) decay_fallback: Option<String>,
    pub(super) decay_fallback_sha: Option<String>,
    pub(super) decay_overrides_sha: Option<String>,
    pub(super) decay_overrides_applied: Vec<String>,
    pub(super) nuclides: HashMap<(i32, i32), decay::Nuclide>,
    pub(super) decay_fallback_keys: std::collections::HashSet<(i32, i32)>,
    pub(super) chain: chain::Chain,
    /// P92 gas: ZA of light ground states absent from the decay library and given a stable
    /// stand-in. Always empty when `options.gas` is false.
    pub(super) gas_missing_light_states: Vec<(i32, i32)>,
    pub(super) decay_nuclides_from_fallback: usize,
    pub(super) photon_options: PhotonOptions,
    pub(super) response: Option<PhotonResponse>,
    pub(super) response_sha: Option<String>,
    pub(super) fission_options: FissionYieldOptions,
    pub(super) fission_yields: HashMap<(i32, i32), fission::FissionYields>,
    pub(super) fission_yield_inputs: Vec<(HashedFileRef, String, (i32, i32))>,
    /// P125: present only when `fission_yields.spontaneous` is declared.
    pub(super) spontaneous: Option<PreparedSpontaneous>,
    pub(super) projectile: Projectile,
    pub(super) library_group_structure: Option<String>,
    pub(super) temperature_K: Kelvin,
    pub(super) uncertainty_options: Option<UncertaintyOptions>,
    pub(super) covariance: Option<PreparedCovariance>,
    /// P72 provenance record when `uncertainty.unmodeled_table` resolved
    /// the declared unmodeled term; emitted under `certificate.inputs`.
    pub(super) unmodeled_table: Option<serde_json::Value>,
    /// P77 provenance record when `uncertainty.unmodeled_evalspread`
    /// resolved the unmodeled term from an `actinv-eval-spread-1` artifact.
    pub(super) unmodeled_evalspread: Option<serde_json::Value>,
    pub(super) radiological: Option<PreparedRadiological>,
    pub(super) damage: Option<PreparedDamage>,
    pub(super) shielding: Option<PreparedShielding>,
    /// Libraries named by schedule-step overrides, in order of first use (empty without overrides).
    pub(super) step_libraries: Vec<PreparedStepLibrary>,
    /// The activation-library rows an uncertainty setup last read (see `uncertainty_rows`); empty until one runs.
    pub(super) uncertainty_rows: Mutex<Option<std::sync::Arc<super::row_subset::RowSubset>>>,
}

/// P125 spontaneous-fission inputs, resolved at preparation. The yields are already routed in
/// `PreparedRun::chain`; they are kept here for the ledger.
/// (reference, computed sha256, parent states read) for one spontaneous-fission yield file.
pub(super) type SpontaneousYieldInput = (HashedFileRef, String, Vec<(i32, i32)>);

pub(super) struct PreparedSpontaneous {
    /// One entry per yield file.
    pub(super) yield_inputs: Vec<SpontaneousYieldInput>,
    pub(super) yields: chain::SpontaneousYields,
    /// State -> (nu-bar, where it came from). Empty when no nu-bar input was declared.
    pub(super) nubar: BTreeMap<(i32, i32), (f64, String)>,
    /// Provenance of each nu-bar input, for the certificate.
    pub(super) nubar_inputs: Vec<serde_json::Value>,
}

/// Read and verify the spontaneous-fission inputs. Yields are taken at the lowest tabulated
/// incident energy (E = 0 for spontaneous fission); a table entry overrides an ENDF multiplicity
/// for the same state.
pub(super) fn load_spontaneous(
    options: &SpontaneousFissionOptions,
) -> Result<PreparedSpontaneous, String> {
    let mut yields = chain::SpontaneousYields::new();
    let mut yield_inputs = Vec::with_capacity(options.files.len());
    for reference in &options.files {
        let (text, sha) = read_verified_text(&reference.path, Some(&reference.sha256))?;
        let evaluations = fission::parse_tape_text(&text)
            .map_err(|error| format!("{}: {error}", reference.path))?;
        let mut parents = Vec::with_capacity(evaluations.len());
        for evaluation in evaluations {
            let parent = evaluation.parent;
            let effective = evaluation
                .effective(0.0)
                .map_err(|error| format!("{}: {error}", reference.path))?;
            if yields.insert(parent, effective.products).is_some() {
                return Err(format!(
                    "duplicate spontaneous-fission yield parent {}_{}",
                    parent.0, parent.1
                ));
            }
            parents.push(parent);
        }
        yield_inputs.push((reference.clone(), sha, parents));
    }
    let mut nubar: BTreeMap<(i32, i32), (f64, String)> = BTreeMap::new();
    let mut nubar_inputs = Vec::new();
    if let Some(reference) = &options.nubar_endf {
        let (text, sha) = read_verified_text(&reference.path, Some(&reference.sha256))?;
        let parsed = fission::parse_spontaneous_nubar_text(&text)
            .map_err(|error| format!("{}: {error}", reference.path))?;
        for (key, value) in &parsed {
            nubar.insert(
                *key,
                (
                    value.nubar,
                    format!("ENDF MF=1/MT={} ({})", value.mt, value.basis),
                ),
            );
        }
        nubar_inputs.push(serde_json::json!({
            "kind": "endf",
            "path": reference.path,
            "sha256_declared": reference.sha256,
            "sha256": sha,
            "nuclides": parsed.len(),
        }));
    }
    if let Some(reference) = &options.nubar_table {
        let (text, sha) = read_verified_text(&reference.path, Some(&reference.sha256))?;
        let (source, table) = fission_count::parse_nubar_table(&text)
            .map_err(|error| format!("{}: {error}", reference.path))?;
        for (key, value) in &table {
            nubar.insert(*key, (*value, format!("table: {source}")));
        }
        nubar_inputs.push(serde_json::json!({
            "kind": "table",
            "path": reference.path,
            "sha256_declared": reference.sha256,
            "sha256": sha,
            "source": source,
            "nuclides": table.len(),
        }));
    }
    Ok(PreparedSpontaneous {
        yield_inputs,
        yields,
        nubar,
        nubar_inputs,
    })
}

pub(super) struct PreparedDamage {
    pub(super) options: crate::spec::DamageOptions,
    pub(super) sha256: String,
    pub(super) table: crate::damage::PreparedDamageTable,
}

pub(super) struct PreparedShielding {
    pub(super) options: crate::spec::SelfShieldingOptions,
    /// Bondarenko-table hash; `None` in geometry and mixture mode.
    pub(super) sha256: Option<String>,
    pub(super) table: Option<crate::shielding::PreparedShieldTable>,
    /// Sigmoid-curve geometry (P129); exclusive with `table`.
    pub(super) geometry: Option<crate::shielding::PreparedGeometry>,
    /// Computed hash of each `geometry.resonance_files` entry, in order.
    pub(super) resonance_sha256: Vec<String>,
    /// Pointwise mixture model; exclusive with `table` and `geometry`.
    pub(super) mixture: Option<crate::shielding::PreparedMixture>,
    /// Computed hash of each `mixture.data_files()` entry, in order.
    pub(super) evaluation_sha256: Vec<String>,
}

/// P126: the verified kerma table of one run. It is read per run rather than prepared with the
/// activation data: it depends on neither the library nor the decay chain, only on the spec.
pub(super) struct LoadedKerma {
    pub(super) options: KermaOptions,
    pub(super) sha256: String,
    pub(super) table: KermaTable,
}

impl LoadedKerma {
    pub(super) fn load(
        options: &KermaOptions,
        projectile: &str,
        library_boundaries_ev: &[f64],
    ) -> Result<Self, String> {
        let (text, sha256) = read_verified_text(&options.table.path, Some(&options.table.sha256))
            .map_err(|error| format!("kerma table: {error}"))?;
        let table = KermaTable::from_json(&text, projectile)?;
        if table.boundaries_eV() != library_boundaries_ev {
            return Err(
                "kerma table boundaries_eV do not match the activation library boundaries".into(),
            );
        }
        Ok(Self {
            options: options.clone(),
            sha256,
            table,
        })
    }
}

/// Heating of one atom of chain state `state` at unit flux multiplier under one spectrum.
pub(super) struct KermaTerm {
    pub(super) state: usize,
    pub(super) key: (i32, i32),
    pub(super) watts_per_atom: f64,
    pub(super) damage_eV_per_s_per_atom: Option<f64>,
}

/// Every chain nuclide with a kerma row, folded with `flux_ascending` (one entry per spectrum).
pub(super) fn kerma_terms_for(
    table: &KermaTable,
    keys: &[(i32, i32)],
    flux_ascending: &[f64],
) -> Vec<KermaTerm> {
    let rates = power::rate_per_barn_s(flux_ascending);
    keys.iter()
        .enumerate()
        .filter_map(|(state, &(za, liso))| {
            power::per_atom_rates(table, za, liso, &rates).map(|(watts_per_atom, damage)| {
                KermaTerm {
                    state,
                    key: (za, liso),
                    watts_per_atom,
                    damage_eV_per_s_per_atom: damage,
                }
            })
        })
        .collect()
}

pub(super) struct PreparedCovariance {
    pub(super) sha256: String,
    pub(super) index_path: String,
    pub(super) index_sha256: String,
    pub(super) index: serde_json::Value,
    /// The sidecar's path; its values are read for the targets a run needs, not held from preparation.
    pub(super) path: String,
    /// The blocks of the targets an uncertainty setup last read (see `subset`); empty until one runs.
    pub(super) subset: Mutex<Option<std::sync::Arc<super::covariance_subset::CovarianceSubset>>>,
}

pub(super) struct PreparedRadiological {
    pub(super) options: RadiologicalOptions,
    pub(super) sha256: String,
    pub(super) table: PreparedRadiologicalTable,
}

pub(super) struct UncertaintyRuntime {
    pub(super) parameters: Vec<SensitivityParameter>,
    /// Decay-constant channel parameters; their tangents follow `parameters`.
    pub(super) decay_parameters: Vec<DecayParameter>,
    /// Fission-yield channel parameters; their tangents follow the decay block.
    pub(super) yield_parameters: Vec<YieldParameter>,
    /// P93 flux-channel parameters; their tangents follow the yield block.
    pub(super) flux_parameters: Vec<FluxParameter>,
    /// Whether `uncertainty.channels` requested `"flux"`.
    pub(super) flux_channel_requested: bool,
    /// `StepUncertainty.method`, chosen once per run: the P93 flux-only
    /// wording when no MF=33 covariance is propagated, else unchanged.
    pub(super) method: &'static str,
    /// The band's name, following `method`.
    pub(super) band_name: &'static str,
    pub(super) directions: Vec<Csc>,
    /// Per-direction applicability: `Some(s)` tags a direction to spectrum
    /// index s (0 = base) so it only acts on steps using that spectrum and
    /// carries the flux multiplier; `None` (decay constants) acts unscaled on
    /// every step.
    pub(super) parameter_spectrum: Vec<Option<usize>>,
    /// Whether the spec's `uncertainty.channels` requested each channel —
    /// needed to emit a `propagated` channel report even with zero parameters.
    pub(super) decay_channel_requested: bool,
    pub(super) yield_channel_requested: bool,
    /// Tangent states, indexed by *propagation* order — dense under the
    /// default path (one per declared parameter), covered-restricted under
    /// `restrict_tangents_to_covered`.
    pub(super) tangents: Vec<Vec<f64>>,
    /// compact tangent index -> dense parameter position (parameters, then
    /// decay_parameters, then yield_parameters). Identity in the default
    /// path; under restriction, uncovered cross-section parameters keep
    /// their dense positions for reporting but have no tangent row.
    pub(super) propagated_parameter_positions: Vec<usize>,
    pub(super) covered_parameter_positions: Vec<usize>,
    /// The collapsed covariance in barn^2, sparse row-major: MF=33 couples parameters only inside declared
    /// component blocks. Contractions traverse the stored entries in ascending column order, bitwise identical to a
    /// dense loop whose skipped terms are exact zeros. Empty (order 0) in flux-only mode.
    pub(super) covariance: covariance::SparseCovariance,
    pub(super) uncovered_library_rows: Vec<usize>,
    pub(super) absent_cross_parameter_pairs: usize,
    pub(super) maximum_covariance_asymmetry_barn2: f64,
    pub(super) excluded_blocks: Vec<covariance::ExcludedBlock>,
    pub(super) normal_multiplier: f64,
    pub(super) alternate_y: Vec<f64>,
    /// Set by the schedule solve when the band is propagated by the reverse sweep; the tangent
    /// vectors are then emptied (their count stays in `tangents.len()`).
    pub(super) adjoint: bool,
}

impl PreparedRun {
    /// Immutable activation-library index loaded and validated during preparation.
    ///
    /// Callers that need target-specific builder limitations should use this exact
    /// index rather than reopening a potentially different file from disk.
    pub fn activation_index(&self) -> &serde_json::Value {
        &self.index
    }

    /// Effective decay records after primary/fallback merge and curated overrides.
    ///
    /// This map is the same data used to construct the prepared decay chain.
    pub fn decay_nuclides(&self) -> &HashMap<(i32, i32), decay::Nuclide> {
        &self.nuclides
    }

    /// The photon response loaded for the spec's `photon.response`, when it names one.
    pub fn photon_response(&self) -> Option<&PhotonResponse> {
        self.response.as_ref()
    }

    /// The library's group boundaries in eV.
    pub fn library_boundaries_eV(&self) -> &[f64] {
        self.library.boundaries_ev()
    }

    /// Builds and memoizes the mixture self-shielding plan of `material`, so regions of one material that then
    /// solve in parallel share one reconstruction instead of each starting its own. Outside mixture mode, or if
    /// the plan cannot be built, it does nothing: the solve builds the plan itself and reports any error.
    pub fn warm_mixture_plan(&self, material: &crate::spec::Material, require_complete: bool) {
        let Some(mixture) = self.shielding.as_ref().and_then(|s| s.mixture.as_ref()) else {
            return;
        };
        let Ok((atoms, _)) = composition::material_atoms_per_gram(
            &material.composition,
            &material.basis,
            &self.nuclides,
        ) else {
            return;
        };
        let _ = mixture.plan(
            &atoms,
            self.library.boundaries_ev(),
            self.temperature_K.get(),
            require_complete,
        );
    }

    /// The library's group count.
    pub fn library_groups(&self) -> usize {
        self.library.group_count()
    }

    pub(super) fn ensure_compatible(
        &self,
        spec: &Spec,
        physical: &PhysicalInputs,
    ) -> Result<(), String> {
        if spec.library.path != self.library_path
            || spec.library.sha256 != self.library_sha_declared
            || spec.decay.primary != self.decay_primary
            || spec.decay.fallback.as_ref().filter(|path| !path.is_empty())
                != self.decay_fallback.as_ref()
            || spec
                .photon
                .response
                .as_ref()
                .map(|value| (&value.path, &value.sha256))
                != self
                    .photon_options
                    .response
                    .as_ref()
                    .map(|value| (&value.path, &value.sha256))
            || spec.fission_yields != self.fission_options
            || spec.projectile != self.projectile
            || (physical.temperature.get() - self.temperature_K.get()).abs() > 1e-9
            || spec.uncertainty != self.uncertainty_options
            || spec.radiological.as_ref()
                != self.radiological.as_ref().map(|prepared| &prepared.options)
            || spec.damage.as_ref() != self.damage.as_ref().map(|prepared| &prepared.options)
            || spec.self_shielding.as_ref()
                != self.shielding.as_ref().map(|prepared| &prepared.options)
        {
            return Err("run spec nuclear-data inputs do not match the prepared data".into());
        }
        let step_libraries = spec.step_libraries()?;
        if step_libraries.len() != self.step_libraries.len()
            || step_libraries
                .iter()
                .zip(&self.step_libraries)
                .any(|(wanted, prepared)| {
                    wanted.library != prepared.reference || wanted.projectile != prepared.projectile
                })
        {
            return Err("run spec schedule libraries do not match the prepared data".into());
        }
        if group_structure_mismatch(
            Some(&spec.spectrum.structure),
            self.library_group_structure.as_deref(),
        ) {
            return Err(format!(
                "spec group structure '{}' does not match activation-library group structure '{}'",
                spec.spectrum.structure,
                self.library_group_structure.as_deref().unwrap_or_default()
            ));
        }
        Ok(())
    }

    /// Radioactive nuclides in the decay chain as (key, lambda, rel_sigma)
    /// tuples; `rel_sigma` is `d_half_life / half_life`, so a zero marks a
    /// radioactive nuclide with no declared uncertainty. This is the input
    /// set the P43 `decay_constants` sampling channel perturbs.
    pub(crate) fn decay_inputs(&self) -> Vec<((i32, i32), f64, f64)> {
        self.chain
            .keys
            .iter()
            .zip(self.chain.lambda.iter())
            // The channel's input set is radioactive *nuclides* — Z >= 1.
            // Pseudo-particle entries (the free neutron ZA=1, photons)
            // carry decay data but have no material-key name and are not
            // sampled or listed in coverage.
            .filter(|((za, _), lambda)| *za >= 1000 && **lambda > 0.0)
            .map(|(key, lambda)| {
                let rel = self
                    .nuclides
                    .get(key)
                    .filter(|nuclide| nuclide.half_life > 0.0)
                    .map_or(0.0, |nuclide| nuclide.d_half_life / nuclide.half_life);
                (*key, *lambda, rel)
            })
            .collect()
    }

    /// Select the effective fission yields of one spectrum: the spec's energy rule (`fixed`, `spectrum_average` or
    /// `rate_weighted`) applied to each selected parent's independent or cumulative tables, then `yield_scale`.
    /// A parent outside `fission_yields.parents` is skipped (the caller books its fission to leakage); so is a
    /// parent whose spectrum has no fission under `fixed` or `spectrum_average`.
    pub(super) fn select_fission_yields<L: ReactionLibrary + ?Sized>(
        &self,
        spec: &Spec,
        fixed_energy_ev: Option<f64>,
        lib: &L,
        lib_targets: &[(i32, i32)],
        phi: &[f64],
        yield_factors: &BTreeMap<(i32, i32, i32, i32), f64>,
    ) -> Result<SelectedFissionYields, String> {
        let kind = spec.fission_yields.yield_kind();
        let rate_weighted = spec.fission_yields.energy == "rate_weighted";
        let mut out = SelectedFissionYields {
            effective: HashMap::new(),
            selection: Vec::new(),
            weights: Vec::new(),
        };
        let mut parents: Vec<_> = self.fission_yields.keys().copied().collect();
        parents.sort_unstable();
        for parent in parents {
            if !spec.fission_yields.selects(parent) {
                continue;
            }
            let data = &self.fission_yields[&parent];
            let mut effective = if rate_weighted {
                let groups = fission_rate_groups(lib, lib_targets, phi, parent)?;
                let grid = data.energy_grid();
                let mut record = serde_json::json!({
                    "parent": name_of(parent.0, parent.1),
                    "parent_ZA": parent.0,
                    "parent_LISO": parent.1,
                    "yields": kind.name(),
                    "energies_eV": grid,
                });
                if let Some(weights) = fission_mix::rate_weights(&grid, &groups) {
                    let pairs: Vec<(f64, f64)> =
                        grid.iter().copied().zip(weights.iter().copied()).collect();
                    record["weights"] = serde_json::json!(weights);
                    out.weights.push(record);
                    data.mixed(kind, &pairs)?
                } else {
                    // no fission in this spectrum: the parent's rate is zero, so the existing
                    // spectrum_average rule (which also finds no fission energy) applies and the
                    // parent keeps no yields here
                    record["weights"] = serde_json::Value::Null;
                    record["fallback"] = "spectrum_average".into();
                    out.weights.push(record);
                    match fission_average_energy_eV(lib, lib_targets, phi, parent)? {
                        Some(energy) => data.effective_kind(kind, energy)?,
                        None => continue,
                    }
                }
            } else {
                let requested_energy = match spec.fission_yields.energy.as_str() {
                    "fixed" => fixed_energy_ev,
                    "spectrum_average" => fission_average_energy_eV(lib, lib_targets, phi, parent)?,
                    _ => None, // validated before preparation
                };
                let Some(requested_energy) = requested_energy else {
                    continue;
                };
                data.effective_kind(kind, requested_energy)?
            };
            for (&(pza, pliso, dza, dliso), factor) in yield_factors
                .iter()
                .filter(|(k, _)| k.0 == parent.0 && k.1 == parent.1)
            {
                match effective.products.get_mut(&(dza, dliso)) {
                    Some(value) => *value *= factor,
                    None => {
                        return Err(format!(
                            "yield_scale pair '{}:{}' is absent from the effective yields",
                            name_of(pza, pliso),
                            name_of(dza, dliso)
                        ))
                    }
                }
                // The declared uncertainty scales with the yield so the
                // relative uncertainty is preserved.
                if let Some(sigma) = effective.uncertainties.get_mut(&(dza, dliso)) {
                    *sigma *= factor;
                }
            }
            if yield_factors
                .keys()
                .any(|k| k.0 == parent.0 && k.1 == parent.1)
            {
                effective.sum = effective.products.values().sum();
            }
            let mut entry = serde_json::json!({
                "parent": name_of(parent.0, parent.1),
                "parent_ZA": parent.0,
                "parent_LISO": parent.1,
                "mode": spec.fission_yields.energy,
                "requested_energy_eV": effective.requested_energy_ev,
                "lower_energy_eV": effective.lower_energy_ev,
                "upper_energy_eV": effective.upper_energy_ev,
                "upper_weight": effective.upper_weight,
                "clamped": effective.clamped,
                "effective_yield_sum": effective.sum,
                "products": effective.products.len(),
            });
            if kind == fission::YieldKind::Cumulative {
                entry["yields"] = kind.name().into();
            }
            out.selection.push(entry);
            out.effective.insert(parent, effective);
        }
        Ok(out)
    }

    /// Effective fission yields for a spec as
    /// ((parent_za, parent_liso, product_za, product_liso), yield, rel_sigma)
    /// tuples, using the spec's fission-energy selection on the nominal
    /// (unperturbed) data. `rel_sigma` is `sigma_yield / yield`; a zero
    /// marks a pair with no declared uncertainty — or a zero yield, where
    /// a relative uncertainty is undefined. This is the input set the P43
    /// `fission_yields` sampling channel perturbs.
    pub(crate) fn yield_inputs(
        &self,
        spec: &Spec,
        physical: &PhysicalInputs,
    ) -> Result<YieldInputs, String> {
        if spec.fission_yields.energy == "rate_weighted" {
            return Err(
                "the fission_yields sampling channel is not available with fission_yields.energy \
                 'rate_weighted': the mixed yields differ per spectrum"
                    .into(),
            );
        }
        let phi = physical.flux.values();
        let selected = self.select_fission_yields(
            spec,
            physical.fixed_fission_energy.map(|energy| energy.get()),
            &self.library,
            &self.library_targets,
            phi,
            &BTreeMap::new(),
        )?;
        let mut out = Vec::new();
        let mut parents: Vec<_> = selected.effective.keys().copied().collect();
        parents.sort_unstable();
        for parent in parents {
            let effective = &selected.effective[&parent];
            for (&(dza, dliso), &y) in &effective.products {
                let sigma = effective
                    .uncertainties
                    .get(&(dza, dliso))
                    .copied()
                    .unwrap_or(0.0);
                let rel = if y > 0.0 { sigma / y } else { 0.0 };
                out.push(((parent.0, parent.1, dza, dliso), y, rel));
            }
        }
        Ok(out)
    }

    /// Runs the spec from the given entry point on the prepared inputs.
    pub fn run(&self, spec: &Spec, entry_point: &str) -> Result<RunResult, String> {
        self.run_with_collapse(spec, entry_point, None)
    }

    /// [`Self::run`] with the kind of a refusal kept: `ContractGap` when a coverage check the spec asked
    /// for found the data short, `Failed` for any other error. The message is the one `run` returns.
    pub fn run_classified(&self, spec: &Spec, entry_point: &str) -> Result<RunResult, RunError> {
        let started = crate::clock::Instant::now();
        let mut profiler = RunProfiler::from_environment();
        let physical = spec.physical_inputs().map_err(RunError::from)?;
        let result = self.run_started_profiled(
            spec,
            &physical,
            entry_point,
            started,
            &mut profiler,
            None,
            None,
        );
        profiler.emit(started.elapsed());
        result.map_err(|message| {
            if profiler.contract_gap {
                RunError::ContractGap(message)
            } else {
                RunError::Failed(message)
            }
        })
    }

    /// [`Self::run`] taking the base-spectrum row values from a batched collapse. They are used
    /// only if `cell.phi` is bitwise the run's base spectrum; the result is the same either way.
    pub fn run_with_collapse(
        &self,
        spec: &Spec,
        entry_point: &str,
        cell: Option<CellCollapse<'_>>,
    ) -> Result<RunResult, String> {
        self.run_with_collapse_and_flux_origin(spec, entry_point, cell, None)
    }

    /// [`Self::run_with_collapse`] additionally taking the P93 mesh flux
    /// channel's pre-rebin source-group origin, when the flux channel is
    /// requested for a mesh cell.
    pub fn run_with_collapse_and_flux_origin(
        &self,
        spec: &Spec,
        entry_point: &str,
        cell: Option<CellCollapse<'_>>,
        flux_origin: Option<MeshFluxOrigin<'_>>,
    ) -> Result<RunResult, String> {
        let started = crate::clock::Instant::now();
        let mut profiler = RunProfiler::from_environment();
        let physical = spec.physical_inputs()?;
        let result = self.run_started_profiled(
            spec,
            &physical,
            entry_point,
            started,
            &mut profiler,
            cell,
            flux_origin,
        );
        profiler.emit(started.elapsed());
        result
    }

    /// Number of activation-library rows (the row range of [`Self::collapse_rows_batched`]).
    pub fn library_row_count(&self) -> usize {
        self.library.rows().len()
    }

    /// Batched one-group values for several spectra (see
    /// `PreparedLibrary::collapse_rows_batched`). Returns false, leaving `out` untouched, unless
    /// the library is groupwise.
    pub fn collapse_rows_batched(
        &self,
        phis: &[&[f64]],
        rows: std::ops::Range<usize>,
        out: &mut [f64],
    ) -> bool {
        let group_count = self.library.group_count();
        if phis.iter().any(|phi| phi.len() < group_count) {
            return false;
        }
        match &self.library {
            ActivationLibrary::Groupwise(library) => {
                library.collapse_rows_batched(phis, rows, out);
                true
            }
            _ => false,
        }
    }
}
