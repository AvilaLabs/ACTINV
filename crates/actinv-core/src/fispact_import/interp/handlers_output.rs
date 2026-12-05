//! Handlers for the output-side keywords: REBIN, PATHWAYS, DOSE, GROUP and BREMSSTRAHLUNG.

use super::*;

impl<'a> Interp<'a> {
    /// GRPCONVERT, CNVTYPE and LIMGRP are settled together in `finish`, once the spectrum is known.
    pub(super) fn apply_rebin(&mut self, cmd: &Command) {
        if cmd.phase == Phase::Inventory {
            self.log(
                cmd,
                Status::Unsupported,
                "a spectrum conversion after the first TIME cannot be represented",
            );
            return;
        }
        let numbers: Vec<f64> = cmd
            .args
            .iter()
            .filter_map(|word| parse_number(word))
            .collect();
        match cmd.keyword.as_str() {
            "GRPCONVERT" => {
                let index = self.log(cmd, Status::Noted, DEFERRED_DETAIL);
                let previous = self.rebin.grpconvert.as_ref().and_then(|(_, index)| *index);
                let index = self.replace_index(previous, index, cmd.line);
                self.rebin.grpconvert = Some((numbers, index));
            }
            "CNVTYPE" => match numbers.first() {
                Some(code) if *code == 0.0 || *code == 1.0 => {
                    let index = self.log(cmd, Status::Noted, DEFERRED_DETAIL);
                    let previous = self.rebin.cnvtype.and_then(|(_, index)| index);
                    let index = self.replace_index(previous, index, cmd.line);
                    self.rebin.cnvtype = Some((*code as u8, index));
                }
                _ => {
                    self.log(
                        cmd,
                        Status::Unsupported,
                        "CNVTYPE is 0 (equal lethargy) or 1 (equal energy)",
                    );
                }
            },
            _ => match numbers.as_slice() {
                [low, high, ..] if *low > 0.0 && low < high => {
                    let index = self.log(cmd, Status::Noted, DEFERRED_DETAIL);
                    let previous = self.rebin.limgrp.and_then(|(_, _, index)| index);
                    let index = self.replace_index(previous, index, cmd.line);
                    self.rebin.limgrp = Some((*low, *high, index));
                }
                _ => {
                    self.log(
                        cmd,
                        Status::Unsupported,
                        "LIMGRP needs a lower and an upper energy limit, 0 < low < high",
                    );
                }
            },
        }
    }

    /// PATH and ROUTES: nuclides named become `pathways.targets`.
    pub(super) fn apply_pathways(&mut self, cmd: &Command) {
        let mut targets: Vec<String> = Vec::new();
        let mut unread: Vec<&str> = Vec::new();
        for word in &cmd.args {
            match fispact_nuclide(word) {
                Ok((canonical, ..)) => {
                    if !targets.contains(&canonical) {
                        targets.push(canonical);
                    }
                }
                Err(_) => unread.push(word),
            }
        }
        // a leading whole number that matches the nuclide count is the count, not a setting
        if let Some(first) = unread.first() {
            if parse_number(first).is_some_and(|count| count == targets.len() as f64) {
                unread.remove(0);
            }
        }
        for target in targets {
            if !self.pathway_targets.contains(&target) {
                self.pathway_targets.push(target);
            }
        }
        let mut detail = String::from(
            "pathways section with the nuclides named as targets (none named selects the dominant ones); ACTINV's route search thresholds keep their defaults",
        );
        if !unread.is_empty() {
            detail.push_str(&format!(
                "; the numeric or other argument(s) '{}' are not interpreted",
                unread.join(" ")
            ));
        }
        let index = self.log(cmd, Status::Approximated, detail);
        self.pathway_entries.extend(index);
    }

    /// DOSE 1 (the default contact dose) or DOSE 2 distance (point-source dose).
    pub(super) fn apply_dose(&mut self, cmd: &Command) -> Result<(), String> {
        let mode = if cmd.args.is_empty() {
            1
        } else {
            arg_whole(cmd, 0, "geometry")?
        };
        let late = cmd.phase == Phase::Inventory && !self.steps.is_empty();
        match mode {
            1 if late && self.photon.point_source_m.is_some() => {
                self.log(
                    cmd,
                    Status::Approximated,
                    "back to the semi-infinite slab contact dose after steps were scheduled: the spec carries one dose geometry for the whole run, so the earlier DOSE 2 point source stays",
                );
            }
            1 => {
                if self.photon.point_source_m.take().is_some() {
                    let previous = self.dose_entry.take();
                    self.set_entry(
                        previous,
                        Status::Noted,
                        format!(
                            "superseded by the DOSE 1 on line {} before any step ran: the contact dose applies",
                            cmd.line
                        ),
                    );
                }
                self.log(
                    cmd,
                    Status::Noted,
                    "semi-infinite slab contact dose is the default",
                );
            }
            2 => match cmd.args.get(1).and_then(|word| parse_number(word)) {
                Some(distance) if distance > 0.0 => {
                    let used = distance.max(POINT_SOURCE_MIN_DISTANCE_M);
                    self.photon.point_source_m = Some(used);
                    let (status, detail) = if used > distance {
                        (
                            Status::Approximated,
                            format!("photon.point_source.distance_m = {used}: FISPACT-II raises a distance below {POINT_SOURCE_MIN_DISTANCE_M} m to that minimum, and so does this importer (ACTINV itself rejects it)"),
                        )
                    } else if late {
                        (
                            Status::Approximated,
                            format!("photon.point_source.distance_m = {used} applies to the whole run; FISPACT-II applied it from this point"),
                        )
                    } else {
                        (
                            Status::Mapped,
                            format!("photon.point_source.distance_m = {used}; the dose values are null unless photon.response (with an air_mass_attenuation curve) is added"),
                        )
                    };
                    let index = self.log(cmd, status, detail);
                    if let Some(index) = index {
                        // a later DOSE 2 replaces the distance of the earlier one
                        let previous = self.dose_entry.replace(index);
                        self.set_entry(
                            previous,
                            if late {
                                Status::Approximated
                            } else {
                                Status::Noted
                            },
                            format!(
                                "superseded by the DOSE 2 on line {}: the last distance applies to the whole run",
                                cmd.line
                            ),
                        );
                    }
                }
                _ => {
                    self.log(
                        cmd,
                        Status::Unsupported,
                        "DOSE 2 needs a positive source-to-detector distance in metres",
                    );
                }
            },
            other => {
                self.log(
                    cmd,
                    Status::Unsupported,
                    format!("dose geometry {other} has no ACTINV equivalent"),
                );
            }
        }
        Ok(())
    }

    /// GROUP 0 (24 groups, the default) or GROUP 1 (the Steiner 22-group structure).
    pub(super) fn apply_group(&mut self, cmd: &Command) {
        let structure = match cmd.args.first().and_then(|word| parse_number(word)) {
            Some(0.0) => Some("fispact-24"),
            Some(1.0) => Some("steiner-22"),
            _ => None,
        };
        match structure {
            Some(name) => {
                self.photon.group_structure = Some(name);
                let index = self.log(
                    cmd,
                    Status::Mapped,
                    format!("photon.group_structure = \"{name}\""),
                );
                if index.is_some() {
                    self.photon.group_entry = index;
                }
            }
            None => {
                self.log(
                    cmd,
                    Status::Unsupported,
                    "only GROUP 0 (24 groups) and GROUP 1 (Steiner 22 groups) have a photon.group_structure; set group_boundaries_eV for another structure",
                );
            }
        }
    }

    /// BREMSSTRAHLUNG [count] nuclide...: `photon.bremsstrahlung.nuclides`.
    pub(super) fn apply_bremsstrahlung(&mut self, cmd: &Command) {
        let declared = cmd
            .args
            .first()
            .and_then(|word| parse_number(word))
            .filter(|value| value.fract() == 0.0 && *value >= 1.0);
        let words = if declared.is_some() {
            &cmd.args[1..]
        } else {
            &cmd.args[..]
        };
        let mut nuclides: Vec<String> = Vec::new();
        for word in words {
            match fispact_nuclide(word) {
                Ok((canonical, ..)) => {
                    if !nuclides.contains(&canonical) {
                        nuclides.push(canonical);
                    }
                }
                Err(reason) => {
                    self.log(
                        cmd,
                        Status::Unsupported,
                        format!("BREMSSTRAHLUNG lists a non-nuclide: {reason}"),
                    );
                    return;
                }
            }
        }
        if nuclides.is_empty() {
            self.log(
                cmd,
                Status::Unsupported,
                "BREMSSTRAHLUNG names no nuclides; ACTINV evaluates exactly the nuclides listed and has no default candidate list",
            );
            return;
        }
        if declared.is_some_and(|count| count != words.len() as f64) {
            self.log(
                cmd,
                Status::Unsupported,
                format!(
                    "BREMSSTRAHLUNG declares {} nuclide(s) but lists {}",
                    declared.unwrap_or(0.0),
                    words.len()
                ),
            );
            return;
        }
        for nuclide in &nuclides {
            if !self.photon.bremsstrahlung.contains(nuclide) {
                self.photon.bremsstrahlung.push(nuclide.clone());
            }
        }
        self.log(
            cmd,
            Status::Approximated,
            format!(
                "photon.bremsstrahlung.nuclides = [{}]; ACTINV reports the bremsstrahlung photons and their dose in a separate photon_source.bremsstrahlung block and does not add them to the decay-photon dose",
                nuclides.join(", ")
            ),
        );
    }
}
