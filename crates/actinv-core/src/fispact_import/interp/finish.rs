//! `finish`: assembles the spec and the import report once the whole deck has been interpreted.

use super::*;

impl<'a> Interp<'a> {
    pub(in crate::fispact_import) fn finish(
        mut self,
        deck_ended: bool,
    ) -> Result<Conversion, String> {
        if !deck_ended && !self.ended {
            self.entries.push(Entry {
                keyword: "END".into(),
                line: 0,
                phase: Phase::Inventory,
                status: Status::Noted,
                detail: "the deck has no END keyword; the whole file was read".into(),
                args: String::new(),
            });
        }
        if let Some(pending) = self.pending.take() {
            let detail = lost_time_detail(&pending, None);
            match pending.entry {
                Some(index) => self.set_entry(Some(index), Status::Unsupported, detail),
                None => self.entries.push(Entry {
                    keyword: "TIME".into(),
                    line: pending.line,
                    phase: Phase::Inventory,
                    status: Status::Unsupported,
                    detail,
                    args: String::new(),
                }),
            }
        }
        let material = self
            .material
            .take()
            .ok_or("the deck defines no material: MASS or FUEL is required")?;
        if self.steps.is_empty() {
            return Err("the deck runs no TIME step (a library-preparation-only deck has no inventory problem)".into());
        }
        let projectile = self.projectile;

        // a PARTITION that no step follows has nothing to attach to
        if !self.pending_partition.is_empty() {
            for index in std::mem::take(&mut self.partition_entries) {
                self.set_entry(
                    Some(index),
                    Status::Unsupported,
                    "no schedule step follows it: ACTINV applies a partition at the start of a step"
                        .into(),
                );
            }
        }

        // spectrum
        let source_groups = self.ctx.flux.as_ref().map(|flux| flux.values.len());
        let (structure, groups) = match &self.ctx.flux {
            Some(flux) => match flux.values.len() {
                709 => ("fispact-709", 709),
                162 => ("fispact-162", 162),
                _ if self.rebin.grpconvert.is_some() && projectile.is_neutron() => {
                    ("fispact-709", 709)
                }
                _ if self.rebin.grpconvert.is_some() => ("fispact-162", 162),
                other => {
                    return Err(format!(
                        "{} has {other} groups; ACTINV reads 709-group (neutron) or 162-group (charged-particle) spectra, so convert the spectrum first (or add GRPCONVERT to the deck for a FISPACT-II standard structure)",
                        flux.path
                    ))
                }
            },
            None if projectile.is_neutron() => ("fispact-709", 709),
            None => ("fispact-162", 162),
        };
        if let Some(ebins) = self.ebins {
            if ebins != groups && Some(ebins) != source_groups {
                return Err(format!(
                    "GETXS declares {ebins} energy groups but the flux has {groups}; supply a matching FLUXES file"
                ));
            }
        }

        // GRPCONVERT and LIMGRP: the supplied spectrum is converted onto the library structure
        // when its groups differ from it or its range is limited
        let converting = self.rebin.limgrp.is_some()
            || (self.rebin.grpconvert.is_some() && source_groups.is_some_and(|n| n != groups));
        let source_boundaries = match source_groups {
            Some(count) if converting => Some(
                standard_boundaries(count, projectile.is_neutron()).ok_or_else(|| {
                    format!(
                        "GRPCONVERT: no FISPACT-II standard group structure has {count} groups, so the boundaries of the supplied spectrum are unknown; give the spectrum in 709 (neutron) or 162 (charged-particle) groups"
                    )
                })?,
            ),
            _ => None,
        };
        let convention = match self.rebin.cnvtype {
            Some((1, _)) => "equal_energy",
            _ => "equal_lethargy",
        };

        // WALL steps scale the spectrum file's own flux by wall / (the file's wall loading)
        let has_wall = self
            .steps
            .iter()
            .any(|step| matches!(step.drive, Drive::Wall(_)));
        let wall_reference = self
            .ctx
            .flux
            .as_ref()
            .map(|flux| flux.wall_loading_mw_m2)
            .filter(|wall| wall.is_finite() && *wall > 0.0);
        let total = if has_wall {
            self.ctx
                .flux
                .as_ref()
                .map(|flux| flux.values.iter().sum::<f64>())
                .filter(|sum| *sum > 0.0)
        } else {
            self.total_flux
        };

        let mut spectrum = Map::new();
        spectrum.insert("structure".into(), json!(structure));
        match &self.ctx.flux {
            Some(flux) => {
                spectrum.insert("flux_per_group".into(), json!(flux.values));
                spectrum.insert("descending".into(), json!(true));
            }
            None => {
                if self.steps.iter().any(|step| step.drive.irradiates()) {
                    return Err(format!(
                        "{IRRADIATES_WITHOUT_FLUXES}: pass --fluxes FILE, or --files FILES with a `fluxes` entry"
                    ));
                }
                spectrum.insert("flux_per_group".into(), json!(vec![0.0; groups]));
            }
        }
        if let Some(total) = total {
            spectrum.insert("total".into(), json!(total));
        }
        if let (true, Some(reference)) = (has_wall, wall_reference) {
            spectrum.insert("wall_loading_MW_m2".into(), json!(reference));
        }
        let mut rebin_report = Value::Null;
        if let Some(boundaries) = &source_boundaries {
            let mut rebin = Map::new();
            rebin.insert("convention".into(), json!(convention));
            if let Some((low, high, _)) = self.rebin.limgrp {
                rebin.insert("emin_eV".into(), json!(low));
                rebin.insert("emax_eV".into(), json!(high));
            }
            spectrum.insert("boundaries_eV".into(), json!(boundaries));
            spectrum.insert("rebin".into(), Value::Object(rebin));
            rebin_report = json!({
                "source_groups": source_groups,
                "destination_structure": structure,
                "convention": convention,
            });
        }
        self.settle_rebin_entries(
            source_boundaries.is_some(),
            source_groups,
            groups,
            convention,
        );
        self.settle_wall_entries(has_wall, wall_reference);

        // schedule
        let schedule: Vec<Value> = self
            .steps
            .iter()
            .map(|step| {
                let mut item = Map::new();
                item.insert("dt".into(), json!(step.dt));
                match step.drive {
                    Drive::Flux(flux) => {
                        let multiplier = match total {
                            Some(total) if flux > 0.0 => flux / total,
                            _ => 0.0,
                        };
                        item.insert("flux".into(), json!(multiplier));
                    }
                    Drive::Power(power) => {
                        item.insert("power_W_cm3".into(), json!(power));
                    }
                    Drive::Wall(wall) => {
                        item.insert("wall_loading_MW_m2".into(), json!(wall));
                    }
                }
                if let Some(partition) = &step.partition {
                    item.insert("partition".into(), json!(partition));
                }
                Value::Object(item)
            })
            .collect();
        let schedule_map: Vec<Value> = self
            .steps
            .iter()
            .enumerate()
            .map(|(index, step)| {
                let kind = if step.drive.irradiates() {
                    "irradiation"
                } else {
                    "cooling"
                };
                let mut item = json!({
                    "step": index + 1,
                    "line": step.line,
                    "dt": step.dt,
                    "kind": kind,
                    "flux_cm2_s": Value::Null,
                    "output": step.flag,
                });
                match step.drive {
                    Drive::Flux(flux) => item["flux_cm2_s"] = json!(flux),
                    Drive::Power(power) => item["power_W_cm3"] = json!(power),
                    Drive::Wall(wall) => item["wall_loading_MW_m2"] = json!(wall),
                }
                item
            })
            .collect();

        // library and decay
        let defaulted_library = self.ctx.library.is_none();
        let library = match (&self.ctx.library, self.default_library()) {
            (Some(path), _) => path.clone(),
            (None, Some(default)) => default.to_string(),
            (None, None) => {
                return Err(format!(
                    "no default activation library exists for projectile '{}': pass --library",
                    projectile.name()
                ))
            }
        };
        let decay = match &self.ctx.decay {
            Some(primary) => json!({"primary": primary}),
            None => json!({
                "primary": "catalog:endfb-viii-0-decay",
                "fallback": "catalog:jeff-3-3-decay",
            }),
        };

        // uncertainty
        let has_power = self
            .steps
            .iter()
            .any(|step| matches!(step.drive, Drive::Power(_)));
        let has_partition = self.steps.iter().any(|step| step.partition.is_some());
        let uncertainty_blocker = if has_power {
            Some("power-driven schedule steps")
        } else if self.overrides.iter().any(|item| {
            item.kind.starts_with("cross_section") && item.kind != "cross_section_uncertainty"
        }) {
            Some("cross-section overrides (the MF=33 collapse is anchored to the library value)")
        } else {
            None
        };
        let mut uncertainty = None;
        let uncert_entry = self.uncert_entry;
        if self.iuncer > 0 {
            if self.noerror {
                self.set_entry(
                    uncert_entry,
                    Status::Noted,
                    "NOERROR switches uncertainty off, so no uncertainty block is emitted".into(),
                );
            } else if !projectile.is_neutron() {
                self.set_entry(
                    uncert_entry,
                    Status::Unsupported,
                    "MF=33 uncertainty is available for neutron activation only".into(),
                );
            } else if self.iuncer == 3 {
                self.set_entry(
                    uncert_entry,
                    Status::Approximated,
                    "pathway output only: no uncertainty band is requested; ACTINV's pathways output is selected with options.outputs".into(),
                );
            } else if let Some(blocker) = uncertainty_blocker {
                self.set_entry(
                    uncert_entry,
                    Status::Unsupported,
                    format!("ACTINV refuses uncertainty beside {blocker}, so no uncertainty block is emitted"),
                );
            } else {
                let covariance = self.covariance_source(defaulted_library)?;
                match covariance {
                    Some((reference, explicit)) => {
                        let pathways = if self.iuncer == 2 {
                            "; the pathway tables of level 2 come from options.outputs, not this block"
                        } else {
                            ""
                        };
                        if explicit {
                            self.set_entry(
                                uncert_entry,
                                Status::Mapped,
                                format!("uncertainty.covariance = --covariance sidecar (MF=33 cross-section channel){pathways}"),
                            );
                        } else {
                            self.set_entry(
                                uncert_entry,
                                Status::Approximated,
                                format!("uncertainty from the default TENDL-2025 MF=33 covariance sidecar, not the deck's TENDL-2017 uncertainty data{pathways}"),
                            );
                        }
                        uncertainty = Some(json!({
                            "covariance": {"path": reference.path, "sha256": reference.sha256},
                        }));
                    }
                    None => self.set_entry(
                        uncert_entry,
                        Status::Unsupported,
                        "uncertainty needs a covariance sidecar paired with the library: pass --covariance FILE".into(),
                    ),
                }
            }
        } else if self.iuncer == 0 && uncert_entry.is_some() {
            self.set_entry(
                uncert_entry,
                Status::Noted,
                "level 0: no uncertainty output".into(),
            );
        }

        let blocker = uncertainty_blocker;
        self.settle_uncertainty_keywords(&mut uncertainty, blocker, defaulted_library)?;
        let (fission_section, fission_choose) = self.settle_fission();
        let (shield_section, shield_needs_density) = self.settle_self_shielding(groups);
        self.settle_photon();

        // the elements the displacement energies are given for
        let deck_elements: BTreeSet<String> = match &material {
            MaterialDef::Mass { elements, .. } => elements.keys().cloned().collect(),
            MaterialDef::Fuel { atoms_per_g, .. } => atoms_per_g
                .keys()
                .filter_map(|name| match material_key(name) {
                    Ok(MaterialKey::Nuclide { za, .. }) => Some(symbol_of(za / 1000).to_string()),
                    Ok(MaterialKey::Element(symbol)) => Some(symbol),
                    Err(_) => None,
                })
                .collect(),
        };
        let damage_section = self.settle_damage(&deck_elements);

        // material
        let (material, material_g) = match material {
            MaterialDef::Mass { total_g, elements } => (
                json!({"mass_g": total_g, "basis": "wt_percent", "composition": elements}),
                total_g,
            ),
            MaterialDef::Fuel {
                total_g,
                atoms_per_g,
            } => (
                json!({"mass_g": total_g, "basis": "atoms_per_g", "composition": atoms_per_g}),
                total_g,
            ),
        };

        let mut spec = Map::new();
        spec.insert("spec".into(), json!("actinv-spec-1"));
        if !self.title.is_empty() {
            spec.insert("title".into(), json!(self.title));
        }
        spec.insert("projectile".into(), json!(projectile.name()));
        spec.insert("library".into(), json!({ "path": library }));
        spec.insert("decay".into(), decay);
        let mut material = material;
        if has_power {
            // power_W_cm3 needs the density; FISPACT-II reads it from DENSITY
            if let Some(density) = self.density {
                material["density_g_cm3"] = json!(density);
            }
        }
        spec.insert("material".into(), material);
        spec.insert("spectrum".into(), Value::Object(spectrum));
        spec.insert("schedule".into(), Value::Array(schedule));
        if !projectile.is_neutron() {
            spec.insert("options".into(), json!({"temperature_K": 0.0}));
        }
        if let Some(uncertainty) = uncertainty {
            spec.insert("uncertainty".into(), uncertainty);
        }
        let fission_used = fission_section.is_some();
        if let Some(section) = fission_section {
            spec.insert("fission_yields".into(), section);
        }
        let shielding_kind = shield_section.as_ref().map(|section| {
            if section.get("geometry").is_some() {
                "geometry"
            } else {
                "table"
            }
        });
        if let Some(section) = shield_section {
            spec.insert("self_shielding".into(), section);
        }
        if let Some(section) = damage_section {
            spec.insert("damage".into(), section);
        }
        let mut photon = Map::new();
        if let Some(name) = self.photon.group_structure {
            photon.insert("group_structure".into(), json!(name));
        }
        if let Some(distance) = self.photon.point_source_m {
            photon.insert("point_source".into(), json!({"distance_m": distance}));
        }
        if let Some(bounds) = &self.photon.boundaries {
            photon.insert("group_boundaries_eV".into(), json!(bounds));
        }
        if !self.photon.bremsstrahlung.is_empty() {
            photon.insert(
                "bremsstrahlung".into(),
                json!({"nuclides": self.photon.bremsstrahlung}),
            );
        }
        if self.photon.estimate_missing {
            photon.insert("missing_spectra".into(), json!("estimate"));
        }
        if self.photon.exclude_xrays {
            photon.insert("exclude_xrays".into(), json!(true));
        }
        if !photon.is_empty() {
            spec.insert("photon".into(), Value::Object(photon));
        }
        if !self.overrides.is_empty() {
            let items: Vec<Value> = self
                .overrides
                .iter()
                .map(|item| {
                    let mut map = Map::new();
                    map.insert("nuclide".into(), json!(item.nuclide));
                    map.insert("kind".into(), json!(item.kind));
                    if let Some(mt) = item.mt {
                        map.insert("mt".into(), json!(mt));
                    }
                    map.insert("value".into(), json!(item.value));
                    if let Some(units) = item.units {
                        map.insert("units".into(), json!(units));
                    }
                    Value::Object(map)
                })
                .collect();
            spec.insert("overrides".into(), Value::Array(items));
        }
        if self.a2_line.is_some() {
            let name = "us-49cfr173-a2";
            let sha256 = crate::radiological::bundled_sha256(name)?;
            spec.insert(
                "radiological".into(),
                json!({"table": {"path": format!("bundled:{name}"), "sha256": sha256}}),
            );
        }
        if !self.pathway_entries.is_empty() {
            let blocker = if has_power {
                Some("power-driven schedule steps")
            } else if has_partition {
                Some("schedule partition")
            } else {
                None
            };
            match blocker {
                Some(blocker) => {
                    for index in std::mem::take(&mut self.pathway_entries) {
                        self.set_entry(
                            Some(index),
                            Status::Unsupported,
                            format!("ACTINV refuses pathways beside {blocker}, so no pathways section is emitted"),
                        );
                    }
                }
                None => {
                    let mut pathways = Map::new();
                    if !self.pathway_targets.is_empty() {
                        pathways.insert("targets".into(), json!(self.pathway_targets));
                    }
                    if let Some((names, _)) = &fission_choose {
                        let mut parents: Vec<&String> = Vec::new();
                        for name in names {
                            if !parents.contains(&name) {
                                parents.push(name);
                            }
                        }
                        if !parents.is_empty() {
                            pathways.insert("fission_parents".into(), json!(parents));
                        }
                    }
                    spec.insert("pathways".into(), Value::Object(pathways));
                }
            }
        }
        if let Some((names, entries)) = &fission_choose {
            let (status, detail) = if names.is_empty() {
                (
                    Status::Noted,
                    "names no actinide, so pathways keep every fission parent".to_string(),
                )
            } else if spec.contains_key("pathways") {
                (
                    Status::Mapped,
                    format!(
                        "pathways.fission_parents = {}: routes through a fission edge may start only from these parents; the inventory is unchanged, as in FISPACT-II",
                        json!(names)
                    ),
                )
            } else {
                (
                    Status::Noted,
                    "restricts the parents of fission pathways, and the deck requests no pathways (PATH or ROUTES), so there is nothing to restrict".to_string(),
                )
            };
            self.settle(entries, status, detail);
        }

        // A power-driven step needs a kerma table that no deck provides. The spec is emitted
        // without one and listed under required_additions; it is validated with a placeholder
        // table so that every other part of the document is still checked.
        let mut required: Vec<Value> = Vec::new();
        let mut validated = spec.clone();
        if has_power {
            validated.insert(
                "kerma".into(),
                json!({"table": {"path": "kerma-table-to-be-supplied", "sha256": "0".repeat(64)}}),
            );
            if self.density.is_none() {
                validated["material"]["density_g_cm3"] = json!(1.0);
                required.push(json!({
                    "field": "material.density_g_cm3",
                    "keyword": "POWER",
                    "line": self.power_line,
                    "reason": "POWER gives a power density (W/cc); the deck has no DENSITY, so add material.density_g_cm3",
                }));
            }
            required.push(json!({
                "field": "kerma",
                "keyword": "POWER",
                "line": self.power_line,
                "reason": "power-driven steps need kerma.table, a hash-pinned actinv-kerma-table-1 file (build one with scripts/build_kerma_table.py); until it is added the spec does not validate",
            }));
        }
        if shield_needs_density {
            // geometry self-shielding turns atoms per gram into number densities with a density
            // that no DENSITY keyword gave
            if validated["material"].get("density_g_cm3").is_none() {
                validated["material"]["density_g_cm3"] = json!(1.0);
            }
            required.push(json!({
                "field": "self_shielding.geometry.density_g_cm3",
                "keyword": "SSFGEOMETRY",
                "line": self.entries.iter().find(|entry| entry.keyword == "SSFGEOMETRY").map(|entry| entry.line),
                "reason": "geometry self-shielding needs the target density; the deck has no DENSITY, so add self_shielding.geometry.density_g_cm3 (or material.density_g_cm3); until it is added the spec does not validate",
            }));
        }

        // Another lane owns the `summary` spec block; it is not part of the validated core spec
        // here, so check the document without it and attach it afterwards.
        let checked = serde_json::to_string(&Value::Object(validated))
            .map_err(|error| format!("cannot encode the converted problem: {error}"))?;
        Spec::from_json(&checked).map_err(|error| {
            format!("the converted problem is not a valid actinv-spec-1: {error}")
        })?;
        let mut summary = Map::new();
        if let Some(min_atoms) = self.min_atoms {
            summary.insert("min_atoms".into(), json!(min_atoms));
        }
        if let Some(include_stable) = self.include_stable {
            summary.insert("include_stable".into(), json!(include_stable));
        }
        if let Some(dominant_top) = self.dominant_top {
            summary.insert("dominant_top".into(), json!(dominant_top));
        }
        if !summary.is_empty() {
            spec.insert("summary".into(), Value::Object(summary));
        }

        // report
        let mut counts = Counts::default();
        let mut unsupported = Vec::new();
        let entries: Vec<Value> = self
            .entries
            .iter()
            .map(|entry| {
                match entry.status {
                    Status::Mapped => counts.mapped += 1,
                    Status::Approximated => counts.approximated += 1,
                    Status::Noted => counts.noted += 1,
                    Status::Unsupported => {
                        counts.unsupported += 1;
                        unsupported.push((entry.keyword.clone(), entry.line));
                    }
                }
                json!({
                    "keyword": entry.keyword,
                    "line": entry.line,
                    "phase": entry.phase.name(),
                    "status": entry.status.as_str(),
                    "detail": entry.detail,
                    "args": entry.args,
                })
            })
            .collect();
        let library_from = if defaulted_library {
            "default"
        } else {
            "--library"
        };
        // options that were supplied and that nothing in the deck used
        let mut unused: Vec<&str> = Vec::new();
        if !self.ctx.fission_yields.is_empty() && !fission_used {
            unused.push("--fission-yields");
        }
        if !self.ctx.resonance.is_empty() && shielding_kind != Some("geometry") {
            unused.push("--resonance");
        }
        if self.ctx.self_shielding_table.is_some() && shielding_kind != Some("table") {
            unused.push("--self-shielding-table");
        }
        let mut report = json!({
            "schema": "actinv-fispact-import-report-1",
            "title": self.title,
            "density_g_cm3": self.density,
            "counts": {
                "mapped": counts.mapped,
                "approximated": counts.approximated,
                "noted": counts.noted,
                "unsupported": counts.unsupported,
            },
            "spectrum": {
                "source": self.ctx.flux.as_ref().map(|flux| flux.path.clone()),
                "groups": groups,
                "structure": structure,
                "total_cm2_s": total,
                "wall_loading_mw_m2": self.ctx.flux.as_ref().map(|flux| flux.wall_loading_mw_m2),
                "title": self.ctx.flux.as_ref().map(|flux| flux.title.clone()),
                "rebin": rebin_report,
            },
            "material_mass_g": material_g,
            "library": {"path": library, "from": library_from},
            "steps": self.steps.len(),
            "schedule_map": schedule_map,
            "required_additions": required,
            "entries": entries,
        });
        if !unused.is_empty() {
            report["options_unused"] = json!(unused);
        }
        Ok(Conversion {
            spec: Value::Object(spec),
            report,
            counts,
            unsupported,
        })
    }
}
