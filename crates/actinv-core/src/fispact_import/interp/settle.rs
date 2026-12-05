//! End-of-deck settling: resolves the report entries of keywords whose meaning depends on the whole
//! deck, the data files and the spectrum.

use super::*;

impl<'a> Interp<'a> {
    pub(super) fn default_library(&self) -> Option<&'static str> {
        match self.projectile {
            Projectile::Neutron => Some("catalog:tendl-2025-neutron-709g"),
            Projectile::Proton => Some("catalog:tendl-2025-proton-162g"),
            Projectile::Deuteron => Some("catalog:tendl-2025-deuteron-162g"),
            Projectile::Alpha => Some("catalog:tendl-2025-alpha-162g"),
            // No catalog library exists for gamma, triton or helion: the caller passes --library.
            Projectile::Gamma | Projectile::Triton | Projectile::Helion => None,
        }
    }

    /// The index a deferred keyword settles at the end of the deck: a new request supersedes the
    /// entry of the one before it. Repetitions of a loop body log nothing and keep the index.
    pub(super) fn replace_index(
        &mut self,
        previous: Option<usize>,
        new: Option<usize>,
        line: usize,
    ) -> Option<usize> {
        if new.is_none() {
            return previous;
        }
        self.set_entry(
            previous,
            Status::Noted,
            format!("superseded by the request on line {line}: the last one applies"),
        );
        new
    }

    pub(super) fn set_entry(&mut self, index: Option<usize>, status: Status, detail: String) {
        if let Some(entry) = index.and_then(|index| self.entries.get_mut(index)) {
            entry.status = status;
            entry.detail = detail;
        }
    }

    /// Final status of GRPCONVERT, CNVTYPE and LIMGRP, once the spectrum is known.
    pub(super) fn settle_rebin_entries(
        &mut self,
        emitted: bool,
        source_groups: Option<usize>,
        groups: usize,
        convention: &str,
    ) {
        if let Some((numbers, index)) = self.rebin.grpconvert.clone() {
            let mut detail = match source_groups {
                Some(count) if emitted && count != groups => format!(
                    "spectrum.rebin: the {count}-group spectrum (a FISPACT-II standard structure, its boundaries taken from the vendored ebins file) is converted to the library's {groups} groups inside the run"
                ),
                Some(count) if count == groups => format!(
                    "the fluxes file is already in the library's {groups}-group structure: nothing to convert"
                ),
                _ => "no fluxes file was read, so there is no spectrum to convert".to_string(),
            };
            if !numbers.is_empty() {
                detail.push_str("; the group counts come from the fluxes file, not from the keyword's arguments");
            }
            let converted = emitted && source_groups.is_some_and(|count| count != groups);
            let status = if converted {
                Status::Mapped
            } else {
                Status::Noted
            };
            self.set_entry(index, status, detail);
        }
        if let Some((_, index)) = self.rebin.cnvtype {
            let (status, detail) = if emitted {
                (
                    Status::Mapped,
                    format!("spectrum.rebin.convention = \"{convention}\""),
                )
            } else {
                (
                    Status::Noted,
                    "no spectrum conversion runs, so the convention has no effect".to_string(),
                )
            };
            self.set_entry(index, status, detail);
        }
        if let Some((low, high, index)) = self.rebin.limgrp {
            let (status, detail) = if emitted {
                (
                    Status::Approximated,
                    format!("spectrum.rebin.emin_eV = {low}, emax_eV = {high}: the two limits are read as energies in eV, lower then upper"),
                )
            } else {
                (
                    Status::Noted,
                    "no fluxes file was read, so there is no spectrum to limit".to_string(),
                )
            };
            self.set_entry(index, status, detail);
        }
    }

    /// Final status of WALL, once the spectrum file's wall loading is known.
    pub(super) fn settle_wall_entries(&mut self, has_wall: bool, reference: Option<f64>) {
        if !has_wall {
            return;
        }
        for index in std::mem::take(&mut self.wall_entries) {
            let (status, detail) = match reference {
                Some(reference) => (
                    Status::Mapped,
                    format!("schedule wall_loading_MW_m2; the step multiplier is wall / {reference}, the first-wall loading of the fluxes file (spectrum.wall_loading_MW_m2), as in FISPACT-II section 4.91"),
                ),
                None => (
                    Status::Approximated,
                    "the fluxes file records no positive first-wall loading, so ACTINV applies its 4.44e13 n/cm2/s per MW/m2 (14 MeV current) equivalence with the spectrum's shape".to_string(),
                ),
            };
            self.set_entry(Some(index), status, detail);
        }
    }

    /// The covariance sidecar an uncertainty block uses, and whether the command line named it: the
    /// `--covariance` file, else the catalog sidecar of the default library, else none.
    pub(super) fn covariance_source(
        &self,
        defaulted_library: bool,
    ) -> Result<Option<(CovarianceRef, bool)>, String> {
        Ok(match &self.ctx.covariance {
            Some(reference) => Some((reference.clone(), true)),
            None if defaulted_library => {
                let catalog = actinv_data::catalog::embedded_catalog()?;
                let artifact = catalog.artifact(DEFAULT_COVARIANCE)?;
                Some((
                    CovarianceRef {
                        path: format!("catalog:{DEFAULT_COVARIANCE}"),
                        sha256: artifact.sha256.clone(),
                    },
                    false,
                ))
            }
            None => None,
        })
    }

    /// The same status and text on every entry of a keyword.
    pub(super) fn settle(&mut self, entries: &[usize], status: Status, detail: impl Into<String>) {
        let detail = detail.into();
        for index in entries {
            self.set_entry(Some(*index), status, detail.clone());
        }
    }

    /// Settle the uncertainty keywords against the uncertainty block (`None` when none is emitted):
    /// SENSITIVITY SIGMA, UNCTYPE, ERROR, MCSAMPLE and MCSEED. An ERROR override joins `overrides`
    /// only beside a block that carries the cross-section channel it rescales.
    pub(super) fn settle_uncertainty_keywords(
        &mut self,
        uncertainty: &mut Option<Value>,
        blocker: Option<&str>,
        defaulted_library: bool,
    ) -> Result<(), String> {
        let mut sensitivity_mapped = false;
        if let Some(entries) = self.unc.sensitivity.take() {
            let mut refusal: Option<String> = None;
            if uncertainty.is_none() {
                refusal = if self.noerror {
                    Some("NOERROR switches uncertainty off".to_string())
                } else if !self.projectile.is_neutron() {
                    Some("MF=33 uncertainty is available for neutron activation only".to_string())
                } else if let Some(blocker) = blocker {
                    Some(format!("ACTINV refuses uncertainty beside {blocker}"))
                } else {
                    match self.covariance_source(defaulted_library)? {
                        Some((reference, _)) => {
                            *uncertainty = Some(json!({
                                "covariance": {"path": reference.path, "sha256": reference.sha256},
                            }));
                            None
                        }
                        None => Some(
                            "it needs a covariance sidecar paired with the library: pass --covariance FILE"
                                .to_string(),
                        ),
                    }
                };
            }
            match (refusal, uncertainty.as_mut()) {
                (None, Some(block)) => {
                    block["voi"] = json!({"top": SENSITIVITY_VOI_TOP});
                    sensitivity_mapped = true;
                    self.settle(
                        &entries,
                        Status::Approximated,
                        format!("uncertainty.voi.top = {SENSITIVITY_VOI_TOP}: ACTINV ranks the cross-section parameters by first-order variance share of each response, in place of FISPACT-II's sampled sensitivity coefficients; the reactions, nuclides and correlation cut-off the deck lists do not restrict the table, and the uncertainty block is added even when no UNCERTAINTY keyword asked for one"),
                    );
                }
                (refusal, _) => self.settle(
                    &entries,
                    Status::Unsupported,
                    format!(
                        "no uncertainty block can be emitted, so there are no variance shares: {}",
                        refusal.unwrap_or_default()
                    ),
                ),
            }
        }
        let sampling = std::mem::take(&mut self.unc.sampling);
        if sensitivity_mapped {
            self.settle(
                &sampling,
                Status::Noted,
                "parameterises the Monte-Carlo sampling of SENSITIVITY (distribution, sample count, cut-offs or random seed); the mapped sensitivity is ACTINV's analytic first-order result, so none of them has an effect",
            );
        } else {
            self.settle(
                &sampling,
                Status::Unsupported,
                "parameterises the Monte-Carlo sampling of SENSITIVITY, and no SENSITIVITY SIGMA was mapped; ACTINV has no sampling to configure",
            );
        }
        let mut channel_two_only = false;
        if let Some((kind, entries)) = self.unc.unctype.take() {
            match uncertainty.as_mut() {
                Some(block) => {
                    let (channels, status, detail) = match kind {
                        1 => (
                            vec!["cross_section_mf33"],
                            Status::Mapped,
                            "uncertainty.channels = [cross_section_mf33]",
                        ),
                        2 => {
                            channel_two_only = true;
                            (
                                vec!["decay_constants"],
                                Status::Approximated,
                                "uncertainty.channels = [decay_constants]; ACTINV propagates the MF=33 covariance whenever a covariance sidecar is given, so the cross-section contribution cannot be switched off and the band is wider than the half-life-only band FISPACT-II reports",
                            )
                        }
                        _ => (
                            vec!["cross_section_mf33", "decay_constants"],
                            Status::Mapped,
                            "uncertainty.channels = [cross_section_mf33, decay_constants]",
                        ),
                    };
                    block["channels"] = json!(channels);
                    self.settle(&entries, status, detail);
                }
                None => self.settle(
                    &entries,
                    Status::Noted,
                    "no uncertainty block is emitted, so the choice of contributions has no effect",
                ),
            }
        }
        let overrides = std::mem::take(&mut self.unc.error_overrides);
        let entries = std::mem::take(&mut self.unc.error_entries);
        if !overrides.is_empty() {
            if uncertainty.is_some() && !channel_two_only {
                let listing: Vec<String> = overrides
                    .iter()
                    .map(|item| {
                        format!(
                            "{} MT {} = {}",
                            item.nuclide,
                            item.mt.unwrap_or_default(),
                            item.value
                        )
                    })
                    .collect();
                self.settle(
                    &entries,
                    Status::Approximated,
                    format!(
                        "overrides cross_section_uncertainty: {}. The fractional error is read as the relative standard uncertainty of that reaction's collapsed cross section, and ACTINV rescales the reaction's covariance to it with the correlations unchanged; FISPACT-II applies it inside a sensitivity run",
                        listing.join(", ")
                    ),
                );
                self.overrides.extend(overrides);
            } else {
                let reason = if channel_two_only {
                    "UNCTYPE 2 leaves the cross-section channel out"
                } else {
                    "no uncertainty block is emitted (it needs a UNCERTAINTY level, a covariance sidecar and none of the blockers), and an override of the cross-section uncertainty needs the cross-section channel"
                };
                let open: Vec<usize> = entries
                    .into_iter()
                    .filter(|index| {
                        self.entries
                            .get(*index)
                            .is_some_and(|entry| entry.status != Status::Unsupported)
                    })
                    .collect();
                self.settle(
                    &open,
                    Status::Unsupported,
                    format!("a per-reaction cross-section uncertainty cannot be applied: {reason}"),
                );
            }
        }
        Ok(())
    }

    /// Settle the fission keywords against the `--fission-yields` files. Returns the
    /// `fission_yields` section (`None` when fission-product yields stay off) and the FISCHOOSE list
    /// with its entries, which the pathways section settles.
    #[allow(clippy::type_complexity)]
    pub(super) fn settle_fission(&mut self) -> (Option<Value>, Option<(Vec<String>, Vec<usize>)>) {
        let rec = std::mem::take(&mut self.fission);
        let files = self.ctx.fission_yields.clone();
        if let Some(entries) = &rec.nofiss {
            self.settle(
                entries,
                Status::Mapped,
                "fission_yields.files stays empty: no fission-product yields enter the rate matrix, as FISPACT-II skips the yield data (the default without USEFISSION; --fission-yields is not applied)",
            );
        }
        let mut refusal: Option<(Status, String)> = None;
        if rec.nofiss.is_some() {
            refusal = Some((
                Status::Noted,
                "NOFISS keeps the yield data out, so no fission products are produced".to_string(),
            ));
        } else if !self.projectile.is_neutron() {
            refusal = Some((
                Status::Unsupported,
                "ACTINV's fission-yield files are for neutron activation only".to_string(),
            ));
        } else if files.is_empty() {
            refusal = Some((
                Status::Unsupported,
                "fission-product yields are spec fission_yields.files, hash-pinned ENDF neutron-induced yield files (one per parent) that the deck does not name: pass --fission-yields FILE..."
                    .to_string(),
            ));
        }
        let mut section = None;
        let mut parents_detail = String::new();
        if let Some(entries) = &rec.use_fission {
            match &refusal {
                Some((status, detail)) => self.settle(entries, *status, detail.clone()),
                None => {
                    let supplied: Vec<(i32, i32)> = files
                        .iter()
                        .map(|file| (file.parent_za, file.parent_liso))
                        .collect();
                    let (parents, detail) = fission_parent_selection(
                        &supplied,
                        rec.yield_parents.as_ref().map(|(list, _)| list),
                    );
                    parents_detail = detail;
                    let mut map = Map::new();
                    map.insert(
                        "files".into(),
                        json!(files
                            .iter()
                            .map(|file| json!({"path": file.file.path, "sha256": file.file.sha256}))
                            .collect::<Vec<_>>()),
                    );
                    if rec.cumulative.is_some() {
                        map.insert("yields".into(), json!("cumulative"));
                    }
                    if let Some(parents) = parents {
                        map.insert("parents".into(), parents);
                    }
                    section = Some(Value::Object(map));
                    self.settle(
                        entries,
                        Status::Mapped,
                        format!(
                            "fission_yields.files = the {} --fission-yields file(s) (parents {}); energy stays at the spec default (spectrum_average); {parents_detail}",
                            files.len(),
                            files
                                .iter()
                                .map(|file| nuclide_label(file.parent_za, file.parent_liso))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    );
                }
            }
        }
        if let Some(entries) = &rec.cumulative {
            if section.is_some() {
                self.settle(
                    entries,
                    Status::Mapped,
                    "fission_yields.yields = \"cumulative\" (the MT=459 yields instead of the MT=454 independent ones)",
                );
            } else {
                self.settle(
                    entries,
                    Status::Noted,
                    "no fission-product yields are in the spec, so the yield set has no effect",
                );
            }
        }
        if let Some((_, entries)) = &rec.yield_parents {
            if section.is_some() {
                self.settle(
                    entries,
                    Status::Mapped,
                    format!("fission_yields.parents: {parents_detail}"),
                );
            } else {
                self.settle(
                    entries,
                    Status::Noted,
                    "no fission-product yields are in the spec (USEFISSION and yield files are both needed), so the parent selection has no effect",
                );
            }
        }
        (section, rec.choose)
    }

    /// Settle the self-shielding keywords against `--resonance` and `--self-shielding-table`.
    /// Returns the `self_shielding` section and whether it needs a density the deck lacks.
    pub(super) fn settle_self_shielding(&mut self, groups: usize) -> (Option<Value>, bool) {
        let rec = std::mem::take(&mut self.shield);
        let table = self.ctx.self_shielding_table.clone();
        let resonance = self.ctx.resonance.clone();
        let geometry_asked = rec.geometry.is_some();
        let table_asked = rec.probtable.is_some() || rec.dilution.is_some();
        let companions: Vec<usize> = [
            rec.choose.as_ref().map(|(_, entries)| entries),
            rec.mass.as_ref(),
            rec.fuel.as_ref(),
        ]
        .into_iter()
        .flatten()
        .flatten()
        .copied()
        .collect();
        let requests: Vec<usize> = rec
            .geometry
            .iter()
            .flat_map(|(_, entries)| entries.iter().copied())
            .chain(rec.probtable.iter().flatten().copied())
            .chain(
                rec.dilution
                    .iter()
                    .flat_map(|(_, entries)| entries.iter().copied()),
            )
            .collect();
        if !geometry_asked && !table_asked {
            // names or a composition with nothing that uses them
            let (status, detail) = if table.is_some() || !resonance.is_empty() {
                (
                    Status::Noted,
                    "no SSFGEOMETRY, PROBTABLE or SSFDILUTION asks for self-shielding, so this selection has no effect",
                )
            } else {
                (
                    Status::Unsupported,
                    "self-shielding needs spec self_shielding, a hash-pinned ENDF resonance evaluation per nuclide (--resonance FILE...) for the geometry model or a Bondarenko table (--self-shielding-table FILE), which the deck does not name",
                )
            };
            self.settle(&companions, status, detail);
            return (None, false);
        }
        let refusal: Option<String> = if !self.projectile.is_neutron() {
            Some("self-shielding is neutron-only in ACTINV".to_string())
        } else if geometry_asked && table_asked {
            Some("FISPACT-II does not allow SSFGEOMETRY beside PROBTABLE, and ACTINV's self-shielding takes a table or a geometry, not both".to_string())
        } else if geometry_asked && resonance.is_empty() {
            Some("geometry self-shielding is spec self_shielding.geometry, which needs hash-pinned ENDF resonance evaluations the deck does not name: pass --resonance FILE...".to_string())
        } else if table_asked && table.is_none() {
            Some("table self-shielding is spec self_shielding.table, a hash-pinned Bondarenko table the deck does not name: pass --self-shielding-table FILE".to_string())
        } else {
            None
        };
        if let Some(reason) = refusal {
            self.settle(&requests, Status::Unsupported, reason.clone());
            self.settle(&companions, Status::Unsupported, reason);
            return (None, false);
        }
        let composition = "ACTINV self-shields the problem's own material (MASS or FUEL, with the density), not a separate self-shielding composition; the two agree only when the deck gives the same material to both";
        if let Some((geometry, entries)) = &rec.geometry {
            let mut map = Map::new();
            map.insert("shape".into(), json!(geometry.shape));
            map.insert("length_cm".into(), json!(geometry.length_cm));
            if let Some(height) = geometry.height_cm {
                map.insert("height_cm".into(), json!(height));
            }
            if let Some(density) = self.density {
                map.insert("density_g_cm3".into(), json!(density));
            }
            map.insert(
                "resonance_files".into(),
                json!(resonance
                    .iter()
                    .map(|file| json!({"path": file.path, "sha256": file.sha256}))
                    .collect::<Vec<_>>()),
            );
            let chosen: Vec<String> = rec
                .choose
                .as_ref()
                .map(|(names, _)| names.clone())
                .unwrap_or_default();
            if !chosen.is_empty() {
                map.insert("choose".into(), json!(chosen));
            }
            let density = match self.density {
                Some(density) => format!("density_g_cm3 = {density} (DENSITY)"),
                None => "the deck has no DENSITY, so add self_shielding.geometry.density_g_cm3 or material.density_g_cm3 (see required_additions)".to_string(),
            };
            let size = match geometry.height_cm {
                Some(height) => format!(
                    "length_cm = {} (radius), height_cm = {height}",
                    geometry.length_cm
                ),
                None => format!("length_cm = {}", geometry.length_cm),
            };
            self.settle(
                entries,
                Status::Mapped,
                format!(
                    "self_shielding.geometry: shape \"{}\", {size}, {density}, {} resonance file(s) from --resonance",
                    geometry.shape,
                    resonance.len()
                ),
            );
            if let Some((names, entries)) = &rec.choose {
                if names.is_empty() {
                    self.settle(
                        entries,
                        Status::Noted,
                        "names no nuclide, so no restriction applies",
                    );
                } else {
                    self.settle(
                        entries,
                        Status::Mapped,
                        format!("self_shielding.geometry.choose = {}", json!(names)),
                    );
                }
            }
            for entries in [&rec.mass, &rec.fuel].into_iter().flatten() {
                self.settle(entries, Status::Approximated, composition);
            }
            return (
                Some(json!({"geometry": Value::Object(map)})),
                self.density.is_none(),
            );
        }
        // table mode
        let table = table.expect("table mode is refused without --self-shielding-table");
        let mut map = Map::new();
        map.insert(
            "table".into(),
            json!({"path": table.path, "sha256": table.sha256}),
        );
        if let Some(entries) = &rec.probtable {
            self.settle(
                entries,
                Status::Approximated,
                "self_shielding.table = --self-shielding-table: Bondarenko self-shielding factors on a dilution x temperature grid are applied in place of FISPACT-II's probability tables (a multiplicative factor on the collapsed cross section, whichever way the deck sets PROBTABLE's switches)",
            );
        }
        if let Some((names, dilution_entries)) = &rec.dilution {
            let mut converted: BTreeMap<String, BTreeMap<usize, f64>> = BTreeMap::new();
            let mut bad: Option<String> = None;
            for (name, rows) in names {
                for (group, value) in rows {
                    // FISPACT-II numbers the groups from the highest energy; ACTINV's index is 0-based
                    // and ascending in energy
                    match usize::try_from(*group)
                        .ok()
                        .filter(|group| *group <= groups)
                    {
                        Some(group) => {
                            converted
                                .entry(name.clone())
                                .or_default()
                                .insert(groups - group, *value);
                        }
                        None => {
                            bad.get_or_insert_with(|| {
                                format!(
                                    "{name} group {group} is outside the library's {groups} groups"
                                )
                            });
                        }
                    }
                }
            }
            match bad {
                Some(reason) => {
                    self.settle(dilution_entries, Status::Unsupported, reason);
                }
                None => {
                    map.insert("dilution_overrides".into(), json!(converted));
                    let pick = if rec.probtable.is_none() {
                        "; SSFDILUTION alone selects the table mode, since there is no PROBTABLE"
                    } else {
                        ""
                    };
                    self.settle(
                        dilution_entries,
                        Status::Mapped,
                        format!(
                            "self_shielding.dilution_overrides: FISPACT-II group g (1 = highest energy) becomes ACTINV index {groups} - g (0-based, ascending energy) of the {groups}-group library, so group 1 is index {} and group {groups} is index 0{pick}",
                            groups - 1
                        ),
                    );
                }
            }
        }
        if let Some((_, entries)) = &rec.choose {
            self.settle(
                entries,
                Status::Approximated,
                "ACTINV shields every material nuclide the table covers; the names do not restrict it",
            );
        }
        for entries in [&rec.mass, &rec.fuel].into_iter().flatten() {
            self.settle(entries, Status::Approximated, composition);
        }
        (Some(Value::Object(map)), false)
    }

    /// NOXRAY, SPEK and READGG against the spec's `photon` section and the `ggbins` file.
    pub(super) fn settle_photon(&mut self) {
        if let Some(entries) = self.photon.noxray.take() {
            self.photon.exclude_xrays = true;
            self.settle(
                &entries,
                Status::Mapped,
                "photon.exclude_xrays = true: the decay records' X-ray lines are dropped from the photon source after each nuclide's spectrum is scaled to its mean electromagnetic energy; the spec writes no options.outputs list, so the default outputs (which include photons) build the photon source",
            );
        }
        if let Some(entries) = self.photon.spek.take() {
            self.photon.estimate_missing = true;
            self.settle(
                &entries,
                Status::Approximated,
                "photon.missing_spectra = \"estimate\": a nuclide whose decay record gives a mean electromagnetic energy but no photon spectrum receives an exponential shape set by its mean energy per decay mode, not FISPACT-II's own approximate spectrum, and the result carries certified lower and upper dose bounds for the estimate; the spec writes no options.outputs list, so the default outputs (which include photons) build the photon source",
            );
        }
        if let Some(entries) = self.photon.readgg.take() {
            let outcome: Result<(String, Vec<f64>), String> = match &self.ctx.gamma_groups {
                None => Err("READGG reads its group bins from the `ggbins` entry of the files file, and none was found: pass --files FILES with a `ggbins PATH` line".to_string()),
                Some(Err(reason)) => Err(format!("the `ggbins` file cannot be read: {reason}")),
                Some(Ok(file)) => parse_gamma_groups(&file.text)
                    .map(|bounds| (file.path.clone(), bounds))
                    .map_err(|reason| format!("the `ggbins` file {} {reason}", file.path)),
            };
            match outcome {
                Ok((path, bounds)) => {
                    let groups = bounds.len() - 1;
                    self.photon.group_structure = Some("custom");
                    self.photon.boundaries = Some(bounds);
                    self.settle(
                        &entries,
                        Status::Mapped,
                        format!("photon.group_structure = \"custom\" with photon.group_boundaries_eV from the `ggbins` file {path}: {groups} groups, ascending eV, as the file lists them"),
                    );
                    let group_entry = self.photon.group_entry.take();
                    self.set_entry(
                        group_entry,
                        Status::Noted,
                        "superseded by READGG: the gamma group file gives the photon structure"
                            .into(),
                    );
                }
                Err(reason) => self.settle(&entries, Status::Unsupported, reason),
            }
        }
    }

    /// ALLDISPEN and ATDISPEN against `--damage` and the deck's elements. Without either keyword
    /// FISPACT-II still computes displacement rates, with its own default energies, so `--damage`
    /// alone also yields a `damage` section. A neutron deck that gives either keyword and no
    /// `--damage` uses the catalog's shipped table.
    pub(super) fn settle_damage(&mut self, elements: &BTreeSet<String>) -> Option<Value> {
        let rec = std::mem::take(&mut self.damage);
        let asked = !rec.entries.is_empty();
        let mut table = self.ctx.damage.clone();
        if !asked && table.is_none() {
            return None;
        }
        let from_catalog = table.is_none() && self.projectile.is_neutron();
        if from_catalog {
            table = actinv_data::catalog::embedded_catalog()
                .ok()
                .and_then(|catalog| {
                    catalog
                        .artifact(DEFAULT_DAMAGE_TABLE)
                        .ok()
                        .map(|artifact| HashedFile {
                            path: format!("catalog:{DEFAULT_DAMAGE_TABLE}"),
                            sha256: artifact.sha256.clone(),
                        })
                });
        }
        // the catalog table is not installed (or not readable) at import time: the deck's
        // energies are written as given and the run compares them with the table's
        let unchecked = from_catalog && self.ctx.damage_energies_ev.is_none();
        let recorded = self.ctx.damage_energies_ev.clone();
        let default_of = |symbol: &str| {
            DEFAULT_DISPLACEMENT_EV
                .iter()
                .find(|(name, _)| *name == symbol)
                .map_or(OTHER_DISPLACEMENT_EV, |(_, energy)| *energy)
        };
        let mut energies: BTreeMap<String, f64> = BTreeMap::new();
        let mut given: BTreeMap<String, f64> = BTreeMap::new();
        let mut filled: Vec<String> = Vec::new();
        let mut deferred: Vec<String> = Vec::new();
        let mut shifted = false;
        for symbol in elements {
            match rec.atoms.get(symbol).copied().or(rec.all) {
                Some(energy) => {
                    energies.insert(symbol.clone(), energy);
                    given.insert(symbol.clone(), energy);
                }
                None if unchecked => deferred.push(symbol.clone()),
                None => {
                    let from_table = recorded.as_ref().and_then(|map| map.get(symbol)).copied();
                    let energy = from_table.unwrap_or_else(|| default_of(symbol));
                    if from_table.is_some_and(|value| value != default_of(symbol)) {
                        shifted = true;
                    }
                    let source = if from_table.is_some() {
                        "the energy the table was built with"
                    } else {
                        "FISPACT-II's default"
                    };
                    filled.push(format!("{symbol} {energy} eV ({source})"));
                    energies.insert(symbol.clone(), energy);
                }
            }
        }
        let command = build_damage_command(&energies);
        let entries: Vec<usize> = if asked {
            rec.entries.clone()
        } else {
            self.entries.push(Entry {
                keyword: "DISPLACEMENT".into(),
                line: 0,
                phase: Phase::Library,
                status: Status::Noted,
                detail: DEFERRED_DETAIL.into(),
                args: String::new(),
            });
            vec![self.entries.len() - 1]
        };
        let Some(table) = table else {
            self.settle(
                &entries,
                Status::Unsupported,
                format!("displacement-damage rates need a damage table in the spec: pass --damage TABLE (an actinv-damage-table-1 or -2 file); to build one for these energies run `{command}`"),
            );
            return None;
        };
        let mismatches: Vec<String> = given
            .iter()
            .filter_map(|(symbol, energy)| {
                let built = *recorded.as_ref()?.get(symbol)?;
                ((built - energy).abs() > 1e-12 * built.abs().max(energy.abs())).then(|| {
                    format!(
                        "{symbol}: the deck gives {energy} eV, the table was built with {built} eV"
                    )
                })
            })
            .collect();
        if !mismatches.is_empty() {
            self.settle(
                &entries,
                Status::Unsupported,
                format!("the deck's displacement energies disagree with the damage table ({}); ACTINV does not mix them, because the table's recoil integrals were computed at its own energies; build a matching table with `{command}`", mismatches.join("; ")),
            );
            return None;
        }
        let mut detail = if from_catalog {
            format!(
                "damage.table = {}, the catalog's shipped neutron damage table; damage.displacement_energy_eV = {}",
                table.path,
                json!(energies)
            )
        } else {
            format!(
                "damage.table = --damage {}; damage.displacement_energy_eV = {}",
                table.path,
                json!(energies)
            )
        };
        if unchecked {
            detail.push_str("; the catalog table is not installed here, so the deck's energies are written as given and compared with the table's at run time, where a mismatch is refused (run `actinv data fetch` first to compare at import)");
            if !deferred.is_empty() {
                detail.push_str(&format!(
                    "; no energy was given for {}, which takes the table's energy at run time",
                    deferred.join(", ")
                ));
            }
        } else if recorded.is_some() {
            if given.is_empty() {
                detail.push_str("; the energies are the ones the table was built with");
            } else {
                detail.push_str(
                    "; every energy the deck gives equals the one the table was built with",
                );
            }
        } else {
            detail.push_str("; the table records no displacement energies (an actinv-damage-table-1 file), so the deck's are used as given");
        }
        if !asked {
            detail.push_str("; the deck has neither ALLDISPEN nor ATDISPEN, and FISPACT-II then computes displacement rates with its default energies (table 8 of its manual, 25 eV for other elements)");
        }
        if !filled.is_empty() {
            detail.push_str(&format!("; no energy was given for {}", filled.join(", ")));
        }
        if shifted {
            detail.push_str("; the table's energy differs from FISPACT-II's default for some of these, so the result is not FISPACT-II's own");
        }
        let unlisted: Vec<&String> = rec
            .atoms
            .keys()
            .filter(|symbol| !elements.contains(*symbol))
            .collect();
        if !unlisted.is_empty() {
            detail.push_str(&format!(
                "; ATDISPEN also names {}, which the material does not contain, so they are not written",
                unlisted
                    .iter()
                    .map(|symbol| symbol.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let status = if shifted || !deferred.is_empty() {
            Status::Approximated
        } else {
            Status::Mapped
        };
        self.settle(&entries, status, detail);
        Some(json!({
            "table": {"path": table.path, "sha256": table.sha256},
            "displacement_energy_eV": energies,
        }))
    }
}
