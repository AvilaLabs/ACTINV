//! Handlers for the keywords that choose data or physics options: displacement energies, fission
//! lists, uncertainty and sensitivity, self-shielding and GETXS/GETDECAY.

use super::*;

impl<'a> Interp<'a> {
    /// ALLDISPEN energy, ATDISPEN count (element energy)...: the displacement energies, settled in
    /// `finish` once the deck's elements and the `--damage` table are known.
    pub(super) fn apply_displacement(&mut self, cmd: &Command) {
        type Parsed = (Option<f64>, Vec<(String, f64)>);
        let parsed = (|| -> Result<Parsed, String> {
            let energy = |word: &str| -> Result<f64, String> {
                parse_number(word)
                    .filter(|value| *value > 0.0)
                    .ok_or_else(|| {
                        format!(
                            "{} energy '{word}' is not a positive displacement energy in eV",
                            cmd.keyword
                        )
                    })
            };
            if cmd.keyword == "ALLDISPEN" {
                return match cmd.args.as_slice() {
                    [word] => Ok((Some(energy(word)?), Vec::new())),
                    _ => Err("ALLDISPEN takes one displacement energy in eV".to_string()),
                };
            }
            let count = arg_whole(cmd, 0, "element count")?;
            let words = &cmd.args[1..];
            if count < 1 || words.len() as i64 != 2 * count {
                return Err(format!(
                    "ATDISPEN declares {count} element(s) but lists {} word(s); each element needs a symbol and an energy",
                    words.len()
                ));
            }
            let mut pairs = Vec::new();
            for pair in words.chunks(2) {
                let symbol = match material_key(&pair[0]) {
                    Ok(MaterialKey::Element(symbol)) => symbol,
                    _ => return Err(format!("ATDISPEN '{}' is not an element symbol", pair[0])),
                };
                pairs.push((symbol, energy(&pair[1])?));
            }
            Ok((None, pairs))
        })();
        match parsed {
            Err(reason) => {
                self.log(cmd, Status::Unsupported, reason);
            }
            Ok((all, pairs)) => {
                let index = self.log(cmd, Status::Noted, DEFERRED_DETAIL);
                if all.is_some() {
                    self.damage.all = all;
                }
                // ATDISPEN overrides ALLDISPEN wherever each stands in the deck, so the two are
                // kept apart and combined per element at the end
                self.damage.atoms.extend(pairs);
                self.damage.entries.extend(index);
            }
        }
    }

    /// FISYIELD and FISCHOOSE: a count and that many nuclide names (FISYIELD's count is signed).
    pub(super) fn apply_fission_list(&mut self, cmd: &Command) {
        let signed = cmd.keyword == "FISYIELD";
        let list = (|| -> Result<NuclideList, String> {
            let count = arg_whole(cmd, 0, "nuclide count")?;
            if count < 0 && !signed {
                return Err(format!(
                    "line {}: {} count must not be negative",
                    cmd.line, cmd.keyword
                ));
            }
            let names = &cmd.args[1..];
            if names.len() as u64 != count.unsigned_abs() {
                return Err(format!(
                    "line {}: {} declares {} nuclide(s) but lists {}",
                    cmd.line,
                    cmd.keyword,
                    count.unsigned_abs(),
                    names.len()
                ));
            }
            let mut nuclides = Vec::new();
            for raw in names {
                nuclides.push(fispact_nuclide(raw).map_err(|reason| {
                    format!("line {}: {} nuclide {reason}", cmd.line, cmd.keyword)
                })?);
            }
            Ok((count, nuclides))
        })();
        let list = match list {
            Ok(list) => list,
            Err(reason) => {
                self.log(cmd, Status::Unsupported, reason);
                return;
            }
        };
        let index = self.log(cmd, Status::Noted, DEFERRED_DETAIL);
        if signed {
            let mut entries = self
                .fission
                .yield_parents
                .take()
                .map(|(_, entries)| entries)
                .unwrap_or_default();
            entries.extend(index);
            self.fission.yield_parents = Some((list, entries));
        } else {
            let names = list.1.into_iter().map(|(name, ..)| name).collect();
            let mut entries = self
                .fission
                .choose
                .take()
                .map(|(_, entries)| entries)
                .unwrap_or_default();
            entries.extend(index);
            self.fission.choose = Some((names, entries));
        }
    }

    /// UNCTYPE: which uncertainty contributions to include (1 cross sections, 2 half-lives, 3 both).
    pub(super) fn apply_unctype(&mut self, cmd: &Command) -> Result<(), String> {
        let kind = if cmd.args.is_empty() {
            1
        } else {
            arg_whole(cmd, 0, "contribution type")?
        };
        if !(1..=3).contains(&kind) {
            self.log(
                cmd,
                Status::Unsupported,
                format!("UNCTYPE {kind}: the contribution type is 1 (cross sections), 2 (half-lives) or 3 (both)"),
            );
            return Ok(());
        }
        let index = self.log(cmd, Status::Noted, DEFERRED_DETAIL);
        let mut entries = self
            .unc
            .unctype
            .take()
            .map(|(_, entries)| entries)
            .unwrap_or_default();
        entries.extend(index);
        self.unc.unctype = Some((kind, entries));
        Ok(())
    }

    /// SENSITIVITY: SIGMA (cross-section sensitivities) maps to the ranked variance shares; LAMBDA
    /// (decay-constant sensitivities) has no equivalent.
    pub(super) fn apply_sensitivity(&mut self, cmd: &Command) {
        let mode = cmd
            .args
            .first()
            .map(|word| word.to_ascii_uppercase())
            .unwrap_or_default();
        match mode.as_str() {
            "SIGMA" | "SIGM" | "SIG" => {
                let index = self.log(cmd, Status::Noted, DEFERRED_DETAIL);
                mark_seen(&mut self.unc.sensitivity, index);
            }
            "LAMBDA" | "LAMB" | "LAM" => {
                self.log(
                    cmd,
                    Status::Unsupported,
                    "SENSITIVITY LAMBDA (sensitivity coefficients with respect to decay constants): ACTINV ranks no decay-constant sensitivities (uncertainty.channels decay_constants propagates the half-life uncertainties but gives no per-parameter ranking), and the FISPACT-II manual marks the option as unavailable in its current version",
                );
            }
            _ => {
                self.log(
                    cmd,
                    Status::Unsupported,
                    "SENSITIVITY takes SIGMA or LAMBDA as its first word",
                );
            }
        }
    }

    /// ERROR: the fractional error of named parent -> daughter reactions. A non-negative value
    /// becomes a `cross_section_uncertainty` override, settled in `finish` with the uncertainty
    /// block it needs; -1 asks for the library's own value.
    pub(super) fn apply_error(&mut self, cmd: &Command) {
        let words = &cmd.args;
        let Some(count) = words
            .first()
            .and_then(|raw| parse_number(raw))
            .filter(|value| *value >= 0.0 && value.fract() == 0.0 && *value <= 1.0e6)
        else {
            self.log(
                cmd,
                Status::Unsupported,
                "ERROR needs the number of reactions first",
            );
            return;
        };
        let count = count as usize;
        if words.len() != 1 + 3 * count {
            self.log(
                cmd,
                Status::Unsupported,
                format!(
                    "ERROR declares {count} reaction(s), which take {} words (parent, daughter, error), but lists {}",
                    3 * count,
                    words.len() - 1
                ),
            );
            return;
        }
        if !self.projectile.is_neutron() {
            self.log(
                cmd,
                Status::Unsupported,
                "the daughter-to-ENDF-reaction mapping is defined for neutron projectiles only",
            );
            return;
        }
        let (mut library, mut asked) = (0usize, 0usize);
        let mut failures: Vec<String> = Vec::new();
        for triple in words[1..].chunks(3) {
            let outcome = (|| -> Result<Option<OverrideRec>, String> {
                let (nuclide, za, _) =
                    fispact_nuclide(&triple[0]).map_err(|reason| format!("parent {reason}"))?;
                let mt = if triple[1].eq_ignore_ascii_case("FISSION") || triple[1] == "0" {
                    18
                } else {
                    let (_, daughter_za, _) = fispact_nuclide(&triple[1])
                        .map_err(|reason| format!("daughter {reason}"))?;
                    reaction_mt(za, daughter_za)?
                };
                let error = parse_number(&triple[2])
                    .ok_or_else(|| format!("the error '{}' is not a number", triple[2]))?;
                if error == -1.0 {
                    return Ok(None);
                }
                if error < 0.0 {
                    return Err(format!(
                        "the error {error} is negative; -1 asks for the library value"
                    ));
                }
                Ok(Some(OverrideRec {
                    nuclide,
                    kind: "cross_section_uncertainty",
                    mt: Some(mt),
                    value: error,
                    units: None,
                }))
            })();
            match outcome {
                Ok(None) => library += 1,
                Ok(Some(record)) => {
                    let known = self
                        .unc
                        .error_overrides
                        .iter()
                        .find(|known| known.nuclide == record.nuclide && known.mt == record.mt)
                        .cloned();
                    match known {
                        Some(known) if known == record => asked += 1,
                        Some(known) => failures.push(format!(
                            "{} MT {} was already set to {}",
                            record.nuclide,
                            record.mt.unwrap_or_default(),
                            known.value
                        )),
                        None => {
                            self.unc.error_overrides.push(record);
                            asked += 1;
                        }
                    }
                }
                Err(reason) => failures.push(format!("{} {}: {reason}", triple[0], triple[1])),
            }
        }
        if !failures.is_empty() {
            self.log(
                cmd,
                Status::Unsupported,
                format!(
                    "{} reaction(s) cannot be read: {}",
                    failures.len(),
                    failures.join("; ")
                ),
            );
        } else if asked == 0 {
            self.log(
                cmd,
                Status::Noted,
                format!("{library} reaction(s) ask for the library's own uncertainty (-1), which is what ACTINV's covariance supplies"),
            );
        } else {
            let index = self.log(cmd, Status::Noted, DEFERRED_DETAIL);
            self.unc.error_entries.extend(index);
        }
    }

    /// SSFGEOMETRY type length1 [length2]: the target shape of the geometry self-shielding.
    pub(super) fn apply_ssf_geometry(&mut self, cmd: &Command) {
        let parsed = (|| -> Result<GeometryRec, String> {
            let kind = arg_whole(cmd, 0, "target type")?;
            let length = arg_number(cmd, 1, "length")?;
            let (shape, wants_height) = match kind {
                1 => ("foil", false),
                2 => ("wire", false),
                3 => ("sphere", false),
                4 => ("cylinder", true),
                other => {
                    return Err(format!(
                        "target type {other} is not one ACTINV has: 1 foil, 2 wire, 3 sphere, 4 cylinder"
                    ))
                }
            };
            let height = if wants_height {
                Some(arg_number(cmd, 2, "cylinder height")?)
            } else {
                None
            };
            let positive = |value: f64| value.is_finite() && value > 0.0;
            if !positive(length) || height.is_some_and(|value| !positive(value)) {
                return Err("the lengths must be positive".into());
            }
            Ok(GeometryRec {
                shape,
                length_cm: length,
                height_cm: height,
            })
        })();
        match parsed {
            Ok(record) => {
                let index = self.log(cmd, Status::Noted, DEFERRED_DETAIL);
                let mut entries = self
                    .shield
                    .geometry
                    .take()
                    .map(|(_, entries)| entries)
                    .unwrap_or_default();
                entries.extend(index);
                self.shield.geometry = Some((record, entries));
            }
            Err(reason) => {
                self.log(cmd, Status::Unsupported, reason);
            }
        }
    }

    /// SSFCHOOSE ncho [nprint], then ncho element or nuclide names. The print switch only changes
    /// FISPACT-II's output and may be left out, so the count of words after `ncho` decides.
    pub(super) fn apply_ssf_choose(&mut self, cmd: &Command) {
        let parsed = (|| -> Result<Vec<String>, String> {
            let count = arg_whole(cmd, 0, "name count")?;
            let rest = &cmd.args[1..];
            let names = match usize::try_from(count) {
                Ok(count) if rest.len() == count => rest,
                Ok(count) if rest.len() == count + 1 => &rest[1..],
                _ => {
                    return Err(format!(
                        "SSFCHOOSE declares {count} name(s) but lists {}",
                        rest.len()
                    ))
                }
            };
            names
                .iter()
                .map(|raw| match material_key(raw) {
                    Ok(MaterialKey::Nuclide { canonical, .. }) => Ok(canonical),
                    Ok(MaterialKey::Element(element)) => Ok(element),
                    Err(error) => Err(format!("'{raw}': {error}")),
                })
                .collect()
        })();
        match parsed {
            Ok(names) => {
                let index = self.log(cmd, Status::Noted, DEFERRED_DETAIL);
                let mut entries = self
                    .shield
                    .choose
                    .take()
                    .map(|(_, entries)| entries)
                    .unwrap_or_default();
                entries.extend(index);
                self.shield.choose = Some((names, entries));
            }
            Err(reason) => {
                self.log(cmd, Status::Unsupported, reason);
            }
        }
    }

    /// SSFDILUTION nnuc, then per nuclide its name, a count and that many group/dilution pairs.
    pub(super) fn apply_ssf_dilution(&mut self, cmd: &Command) {
        let parsed = (|| -> Result<BTreeMap<String, BTreeMap<u64, f64>>, String> {
            let words = &cmd.args;
            let nnuc = arg_whole(cmd, 0, "nuclide count")?;
            let mut table: BTreeMap<String, BTreeMap<u64, f64>> = BTreeMap::new();
            let mut at = 1usize;
            for _ in 0..nnuc.max(0) {
                let name = words
                    .get(at)
                    .ok_or("fewer nuclides than the count declares")?;
                let (canonical, ..) = fispact_nuclide(name)?;
                let pairs = words
                    .get(at + 1)
                    .and_then(|raw| parse_number(raw))
                    .filter(|value| *value >= 1.0 && value.fract() == 0.0 && *value <= 1.0e6)
                    .ok_or_else(|| format!("{name} needs a whole-number count of group entries"))?
                    as usize;
                at += 2;
                let rows = table.entry(canonical).or_default();
                for _ in 0..pairs {
                    let group = words
                        .get(at)
                        .and_then(|raw| parse_number(raw))
                        .filter(|value| *value >= 1.0 && value.fract() == 0.0)
                        .ok_or_else(|| format!("{name}: a group number is a whole number from 1"))?
                        as u64;
                    let dilution = words
                        .get(at + 1)
                        .and_then(|raw| parse_number(raw))
                        .filter(|value| *value > 0.0)
                        .ok_or_else(|| {
                            format!("{name} group {group}: the dilution must be positive barns")
                        })?;
                    rows.insert(group, dilution);
                    at += 2;
                }
            }
            if at != words.len() {
                return Err(format!(
                    "{} word(s) follow the declared entries",
                    words.len() - at
                ));
            }
            Ok(table)
        })();
        match parsed {
            Ok(table) => {
                let index = self.log(cmd, Status::Noted, DEFERRED_DETAIL);
                let (mut merged, mut entries) = self.shield.dilution.take().unwrap_or_default();
                for (name, rows) in table {
                    merged.entry(name).or_default().extend(rows);
                }
                entries.extend(index);
                self.shield.dilution = Some((merged, entries));
            }
            Err(reason) => {
                self.log(cmd, Status::Unsupported, reason);
            }
        }
    }

    /// GETXS (and the deprecated COLLAPSE, AINPUT).
    pub(super) fn apply_getxs(&mut self, cmd: &Command) -> Result<(), String> {
        let mode = arg_whole(cmd, 0, "library mode")?;
        if cmd.phase == Phase::Inventory {
            let next = self.steps.len();
            self.log(
                cmd,
                Status::Unsupported,
                format!("a mid-run cross-section or spectrum change. ACTINV expresses it as a step library override, which needs the second library's path and the spectrum in its group structure; the deck names neither. Add `library` and `spectrum` to schedule[{next}] (the next step to run) by hand; step libraries are refused beside uncertainty, kerma, power, partition, pathways and cross-section overrides"),
            );
        } else {
            if mode != 0 && cmd.args.len() > 1 {
                let groups = arg_whole(cmd, 1, "group count")?;
                if groups > 0 {
                    self.ebins = Some(groups as usize);
                }
            }
            if self.library_is_explicit() {
                self.log(
                    cmd,
                    Status::Mapped,
                    "cross sections come from spec.library (--library); ACTINV collapses them with the spectrum itself",
                );
            } else {
                self.log(
                    cmd,
                    Status::Approximated,
                    "FISPACT-II's own collapsed library is not read; the default ACTINV library for the projectile is used (pass --library to choose)",
                );
            }
        }
        Ok(())
    }

    /// GETDECAY (and the deprecated ARRAY, AINPUT).
    pub(super) fn apply_getdecay(&mut self, cmd: &Command) {
        if cmd.phase == Phase::Inventory {
            self.log(
                cmd,
                Status::Unsupported,
                "decay data cannot change during the run",
            );
        } else if self.ctx.decay.is_some() {
            self.log(
                cmd,
                Status::Mapped,
                "decay data come from spec.decay (--decay)",
            );
        } else {
            self.log(
                cmd,
                Status::Approximated,
                "FISPACT-II's own decay library is not read; ACTINV's default decay bundle is used (pass --decay to choose)",
            );
        }
    }
}
