//! Handlers for the inventory definition: MASS, FUEL, TRIGGER, POWER, WALL, PARTITION and the OVER
//! replacements.

use super::*;

impl<'a> Interp<'a> {
    pub(super) fn apply_mass(&mut self, cmd: &Command) -> Result<(), String> {
        if cmd.phase == Phase::Inventory {
            self.log(
                cmd,
                Status::Unsupported,
                "a material defined after the first TIME cannot be represented",
            );
            return Ok(());
        }
        if self.material.is_some() {
            return Err(format!(
                "line {}: MASS and FUEL define the material once; a second definition is ambiguous",
                cmd.line
            ));
        }
        let total_kg = arg_number(cmd, 0, "total mass (kg)")?;
        if total_kg <= 0.0 {
            return Err(format!(
                "line {}: MASS total mass must be positive",
                cmd.line
            ));
        }
        let count = arg_whole(cmd, 1, "element count")? as usize;
        let mut elements: BTreeMap<String, f64> = BTreeMap::new();
        let mut percent_total = 0.0;
        for pair in 0..count {
            let symbol = arg_text(cmd, 2 + 2 * pair, "an element symbol")?;
            let percent = arg_number(cmd, 3 + 2 * pair, "an element percentage")?;
            if percent < 0.0 {
                return Err(format!(
                    "line {}: MASS percentage for {symbol} is negative",
                    cmd.line
                ));
            }
            let element = match material_key(symbol) {
                Ok(MaterialKey::Element(element)) => element,
                Ok(_) => {
                    return Err(format!(
                        "line {}: MASS takes element symbols, got nuclide '{symbol}'; use FUEL for isotopic material",
                        cmd.line
                    ))
                }
                Err(error) => return Err(format!("line {}: MASS element '{symbol}': {error}", cmd.line)),
            };
            *elements.entry(element).or_insert(0.0) += percent;
            percent_total += percent;
        }
        let mut detail = format!(
            "material.mass_g = {} g, basis wt_percent, {} element(s)",
            total_kg * 1000.0,
            elements.len()
        );
        if (percent_total - 100.0).abs() > 1.0e-9 {
            detail.push_str(&format!(
                "; percentages sum to {percent_total}, not 100, so only that fraction of the mass is material (the same reading as FISPACT-II)"
            ));
        }
        self.material = Some(MaterialDef::Mass {
            total_g: total_kg * 1000.0,
            elements,
        });
        self.log(cmd, Status::Mapped, detail);
        Ok(())
    }

    pub(super) fn apply_fuel(&mut self, cmd: &Command) -> Result<(), String> {
        if cmd.phase == Phase::Inventory {
            self.log(
                cmd,
                Status::Unsupported,
                "a material defined after the first TIME cannot be represented",
            );
            return Ok(());
        }
        if self.material.is_some() {
            return Err(format!(
                "line {}: MASS and FUEL define the material once; a second definition is ambiguous",
                cmd.line
            ));
        }
        let count = arg_whole(cmd, 0, "nuclide count")? as usize;
        let mut atoms: BTreeMap<String, (f64, i32)> = BTreeMap::new();
        for pair in 0..count {
            let raw = arg_text(cmd, 1 + 2 * pair, "a nuclide name")?;
            let amount = arg_number(cmd, 2 + 2 * pair, "an atom count")?;
            if amount < 0.0 {
                return Err(format!(
                    "line {}: FUEL atom count for {raw} is negative",
                    cmd.line
                ));
            }
            // FISPACT-II writes a second isomer as `n`: Te129n is ACTINV's Te129m2
            let name = match raw.strip_suffix(['n', 'N']) {
                Some(stem) if stem.ends_with(|c: char| c.is_ascii_digit()) => format!("{stem}m2"),
                _ => raw.to_string(),
            };
            match material_key(&name) {
                Ok(MaterialKey::Nuclide { canonical, za, .. }) => {
                    let entry = atoms.entry(canonical).or_insert((0.0, za % 1000));
                    entry.0 += amount;
                }
                Ok(MaterialKey::Element(_)) => {
                    return Err(format!(
                        "line {}: FUEL takes nuclides such as Li6, got element '{raw}'; use MASS for natural elements",
                        cmd.line
                    ))
                }
                Err(error) => return Err(format!("line {}: FUEL nuclide '{raw}': {error}", cmd.line)),
            }
        }
        // the mass number stands in for the isotopic mass: atoms/g would change by under 0.1% per
        // nuclide, but the atom totals themselves are exact (atoms_per_g x mass_g = atoms)
        let total_g: f64 = atoms.values().map(|(n, a)| n * f64::from(*a)).sum::<f64>() / NA;
        if total_g <= 0.0 {
            return Err(format!("line {}: FUEL lists no atoms", cmd.line));
        }
        let atoms_per_g = atoms
            .into_iter()
            .map(|(name, (n, _))| (name, n / total_g))
            .collect();
        self.material = Some(MaterialDef::Fuel {
            total_g,
            atoms_per_g,
        });
        self.log(
            cmd,
            Status::Approximated,
            format!(
                "material basis atoms_per_g with mass_g = {total_g} g from mass numbers; the atom counts are exact, the stated mass is within about 0.1%"
            ),
        );
        Ok(())
    }

    pub(super) fn apply_trigger(&mut self, cmd: &Command) -> Result<(), String> {
        let flag = match cmd.keyword.as_str() {
            "ATOMS" => "atoms",
            "STEP" => "step",
            _ => "spectrum",
        };
        if cmd.phase != Phase::Inventory {
            self.log(
                cmd,
                Status::Noted,
                "initial-inventory output; ACTINV reports results after each schedule step",
            );
            return Ok(());
        }
        let Some(pending) = self.pending.take() else {
            self.log(
                cmd,
                Status::Noted,
                "no TIME interval is pending, so no step runs (FISPACT-II resets the interval after each output)",
            );
            return Ok(());
        };
        if self.steps.len() >= MAX_STEPS {
            return Err(format!(
                "line {}: the schedule exceeds {MAX_STEPS} steps after PULSE expansion",
                cmd.line
            ));
        }
        let partition = std::mem::take(&mut self.pending_partition);
        self.partition_entries.clear();
        self.steps.push(StepRec {
            dt: format!("{:?} {}", pending.value, pending.unit),
            drive: self.current,
            line: pending.line,
            flag,
            partition: (!partition.is_empty()).then_some(partition),
        });
        let detail = if flag == "atoms" {
            "runs the pending TIME interval as one schedule step".to_string()
        } else {
            format!("runs the pending TIME interval as one schedule step; the {flag} output form is not reproduced (every step carries full results)")
        };
        self.log(cmd, Status::Mapped, detail);
        Ok(())
    }

    /// POWER: the steps that follow are driven by a heating power, not a flux.
    pub(super) fn apply_power(&mut self, cmd: &Command) {
        let Some(power) = cmd.args.first().and_then(|word| parse_number(word)) else {
            self.log(cmd, Status::Unsupported, "POWER needs a power density");
            return;
        };
        if power < 0.0 {
            self.log(cmd, Status::Unsupported, "POWER must not be negative");
            return;
        }
        if power == 0.0 {
            self.current = Drive::Flux(0.0);
            self.log(cmd, Status::Mapped, "zero power: cooling, as FLUX 0");
            return;
        }
        self.current = Drive::Power(power);
        if self.power_line.is_none() {
            self.power_line = Some(cmd.line);
        }
        // POWER p n mt_1 .. mt_n: p in W/cc, normalized on the kerma of the n listed MTs
        let declared = cmd
            .args
            .get(1)
            .and_then(|word| parse_number(word))
            .filter(|value| value.fract() == 0.0 && (0.0..=1.0e6).contains(value))
            .map(|value| value as usize);
        let rest = cmd.args.get(2..).unwrap_or_default();
        let no_words: &[String] = &[];
        let (mts, extra): (&[String], &[String]) = match declared {
            Some(count) => rest.split_at(count.min(rest.len())),
            None => (no_words, cmd.args.get(1..).unwrap_or_default()),
        };
        let mut detail = format!(
            "steps that follow take power_W_cm3 = {power} (FISPACT-II's W/cc) with material.density_g_cm3 from DENSITY; the flux amplitude is solved from kerma heating, which needs a hash-pinned kerma.table that no deck provides (see required_additions)"
        );
        if mts.is_empty() {
            detail.push_str("; the deck names no MT list, and ACTINV normalizes on the table's total kerma (MT=301)");
        } else if mts.len() != 1 || mts[0] != "301" {
            detail.push_str(&format!(
                "; the deck normalizes on MT list '{}', ACTINV on the table's total kerma (MT=301)",
                mts.join(" ")
            ));
        }
        if let Some(count) = declared.filter(|count| *count > mts.len()) {
            detail.push_str(&format!(
                "; the deck declares {count} MT number(s) but lists {}",
                mts.len()
            ));
        }
        if !extra.is_empty() {
            detail.push_str(&format!(
                "; the argument(s) '{}' after the MT list are not interpreted",
                extra.join(" ")
            ));
        }
        self.log(cmd, Status::Approximated, detail);
    }

    /// WALL: the steps that follow are driven by a first-wall loading in MW m^-2.
    pub(super) fn apply_wall(&mut self, cmd: &Command) {
        let Some(wall) = cmd.args.first().and_then(|word| parse_number(word)) else {
            self.log(cmd, Status::Unsupported, "WALL needs a loading in MW/m2");
            return;
        };
        if wall < 0.0 {
            self.log(cmd, Status::Unsupported, "WALL must not be negative");
            return;
        }
        if wall == 0.0 {
            self.current = Drive::Flux(0.0);
            self.log(cmd, Status::Mapped, "zero loading: cooling, as FLUX 0");
            return;
        }
        self.current = Drive::Wall(wall);
        let index = self.log(
            cmd,
            Status::Mapped,
            format!("steps that follow take wall_loading_MW_m2 = {wall}"),
        );
        self.wall_entries.extend(index);
    }

    /// PARTITION: an instantaneous elemental split, applied at the start of the next step.
    pub(super) fn apply_partition(&mut self, cmd: &Command) {
        match partition_pairs(&cmd.args) {
            Ok(kept) => {
                let shown: Vec<String> = kept
                    .iter()
                    .map(|(element, fraction)| format!("{element} {fraction}"))
                    .collect();
                for (element, fraction) in kept {
                    *self.pending_partition.entry(element).or_insert(1.0) *= fraction;
                }
                let index = self.log(
                    cmd,
                    Status::Mapped,
                    format!(
                        "schedule partition (fraction of each element's atoms kept: {}) at the start of the next step; the removed atoms go to the removal sink",
                        shown.join(", ")
                    ),
                );
                self.partition_entries.extend(index);
            }
            Err(reason) => {
                self.log(cmd, Status::Unsupported, format!("PARTITION: {reason}"));
            }
        }
    }

    /// One `overrides` item, refusing a second, different value for the same replacement.
    pub(super) fn add_override(&mut self, record: OverrideRec) -> Result<(), String> {
        let known = self
            .overrides
            .iter()
            .find(|known| {
                known.nuclide == record.nuclide
                    && known.kind == record.kind
                    && known.mt == record.mt
            })
            .cloned();
        match known {
            Some(known) if known == record => Ok(()),
            Some(known) => Err(format!(
                "{} of {} was already set to {}",
                record.kind, record.nuclide, known.value
            )),
            None => {
                self.overrides.push(record);
                Ok(())
            }
        }
    }

    /// `ACROSS daughter value`: the collapsed cross section of one reaction of the OVER target.
    pub(super) fn over_cross_section(
        &mut self,
        target: Option<&(String, i32)>,
        daughter: &str,
        value: f64,
    ) -> (Status, String) {
        let fail = |reason: String| (Status::Unsupported, reason);
        let Some((nuclide, target_za)) = target else {
            return fail("no OVER target nuclide precedes it".into());
        };
        if !self.projectile.is_neutron() {
            return fail(
                "the daughter-to-ENDF-reaction mapping is defined for neutron projectiles only"
                    .into(),
            );
        }
        if value < 0.0 {
            return fail("a cross section must not be negative".into());
        }
        let (daughter_name, daughter_za, daughter_liso) = match fispact_nuclide(daughter) {
            Ok(parsed) => parsed,
            Err(reason) => return fail(format!("daughter {reason}")),
        };
        if daughter_liso > 0 {
            return fail(format!(
                "daughter {daughter_name} is an isomeric state; ACTINV overrides replace a whole ENDF reaction row, so one isomer's branch cannot be set"
            ));
        }
        let mt = match reaction_mt(*target_za, daughter_za) {
            Ok(mt) => mt,
            Err(reason) => return fail(reason),
        };
        let record = OverrideRec {
            nuclide: nuclide.clone(),
            kind: "cross_section",
            mt: Some(mt),
            value,
            units: None,
        };
        match self.add_override(record) {
            Ok(()) => (
                Status::Approximated,
                format!(
                    "overrides: cross_section {nuclide} MT {mt} = {value} b (daughter {daughter_name}); FISPACT-II sets the channel to that daughter, ACTINV sets the collapsed MT row with its product branching kept"
                ),
            ),
            Err(reason) => fail(reason),
        }
    }

    /// `ALAM value [unit]`: the half-life of the OVER target.
    pub(super) fn over_half_life(
        &mut self,
        target: Option<&(String, i32)>,
        value: f64,
        units: Option<&'static str>,
    ) -> (Status, String) {
        let Some((nuclide, _)) = target else {
            return (
                Status::Unsupported,
                "no OVER target nuclide precedes it".into(),
            );
        };
        if value <= 0.0 {
            return (Status::Unsupported, "a half-life must be positive".into());
        }
        let record = OverrideRec {
            nuclide: nuclide.clone(),
            kind: "half_life",
            mt: None,
            value,
            units,
        };
        match self.add_override(record) {
            Ok(()) => (
                Status::Mapped,
                format!(
                    "overrides: half_life {nuclide} = {value} {}",
                    units.unwrap_or("s")
                ),
            ),
            Err(reason) => (Status::Unsupported, reason),
        }
    }

    /// OVER: named per-nuclide replacements. Each sub-keyword is reported under its own name.
    pub(super) fn apply_over(&mut self, cmd: &Command) {
        let words = &cmd.args;
        let block = self.log(cmd, Status::Mapped, "resolved below");
        // overrides are not step-scoped in the spec, FISPACT-II applies OVER from this point on
        let late = cmd.phase == Phase::Inventory && !self.steps.is_empty();
        let mut target: Option<(String, i32)> = None;
        let (mut mapped, mut approximated, mut unsupported) = (0usize, 0usize, 0usize);
        let mut stray: Vec<&str> = Vec::new();
        let mut index = 0;
        while index < words.len() {
            let word = words[index].as_str();
            index += 1;
            let sub = word.to_ascii_uppercase();
            let (shown, outcome): (String, (Status, String)) = match sub.as_str() {
                "ACROSS" | "ADCROSS" => {
                    let daughter = words.get(index).map(String::as_str);
                    let value = words.get(index + 1).and_then(|raw| parse_number(raw));
                    match (daughter, value) {
                        (Some(daughter), Some(value)) => {
                            index += 2;
                            let shown = format!("{daughter} {value}");
                            if sub == "ACROSS" {
                                (
                                    shown,
                                    self.over_cross_section(target.as_ref(), daughter, value),
                                )
                            } else {
                                (shown, (Status::Unsupported, "ACTINV's cross_section_uncertainty takes a relative standard uncertainty, FISPACT-II's value is an error factor, and the conversion is not defined by the spec; set overrides cross_section_uncertainty by hand".into()))
                            }
                        }
                        _ => (
                            String::new(),
                            (
                                Status::Unsupported,
                                "needs a daughter nuclide and a value".into(),
                            ),
                        ),
                    }
                }
                "ALAM" | "ADLAM" => {
                    let Some(value) = words.get(index).and_then(|raw| parse_number(raw)) else {
                        self.sub_entry(
                            cmd,
                            &sub,
                            String::new(),
                            Status::Unsupported,
                            "needs a value".into(),
                        );
                        unsupported += 1;
                        continue;
                    };
                    index += 1;
                    let units = words.get(index).and_then(|raw| time_unit(raw));
                    if units.is_some() {
                        index += 1;
                    }
                    let shown = format!("{value} {}", units.unwrap_or("s"));
                    if sub == "ALAM" {
                        (shown, self.over_half_life(target.as_ref(), value, units))
                    } else {
                        (shown, (Status::Unsupported, "ACTINV's half_life_uncertainty takes a relative standard uncertainty, FISPACT-II's value is an error factor, and the conversion is not defined by the spec; set overrides half_life_uncertainty by hand".into()))
                    }
                }
                _ => {
                    match fispact_nuclide(word) {
                        Ok((canonical, za, _)) => target = Some((canonical, za)),
                        Err(_) => stray.push(word),
                    }
                    continue;
                }
            };
            let (mut status, mut detail) = outcome;
            if late && status != Status::Unsupported {
                status = Status::Approximated;
                detail.push_str("; applies to the whole run, including the steps already scheduled, because ACTINV overrides are not step-scoped (FISPACT-II applies OVER from this point)");
            }
            match status {
                Status::Mapped => mapped += 1,
                Status::Unsupported => unsupported += 1,
                _ => approximated += 1,
            }
            self.sub_entry(cmd, &sub, shown, status, detail);
        }
        let total = mapped + approximated + unsupported;
        let mut detail = format!(
            "{total} sub-keyword(s): {mapped} mapped, {approximated} approximated, {unsupported} unsupported (each is reported under its own name)"
        );
        let mut status = if total == 0 || unsupported == total {
            Status::Unsupported
        } else if approximated + unsupported > 0 {
            Status::Approximated
        } else {
            Status::Mapped
        };
        if total == 0 {
            detail = "no ACROSS, ALAM, ADCROSS or ADLAM sub-keyword was read".into();
        }
        if !stray.is_empty() {
            detail.push_str(&format!("; not interpreted: {}", stray.join(" ")));
            if status == Status::Mapped {
                status = Status::Approximated;
            }
        }
        self.set_entry(block, status, detail);
    }

    /// A report entry for one sub-keyword of a multi-part keyword, on the parent's line.
    pub(super) fn sub_entry(
        &mut self,
        parent: &Command,
        keyword: &str,
        args: String,
        status: Status,
        detail: String,
    ) {
        // not `..parent.clone()`: the parent's argument list can hold thousands of words
        let sub = Command {
            keyword: keyword.to_string(),
            known: parent.known,
            line: parent.line,
            phase: parent.phase,
            args: if args.is_empty() {
                Vec::new()
            } else {
                vec![args]
            },
        };
        self.log(&sub, status, detail);
    }
}
