//! Small pure helpers shared by the interpreter: argument readers, simple keyword dispositions,
//! nuclide and group-structure lookups.

use super::*;

pub(super) fn arg_text<'c>(cmd: &'c Command, index: usize, what: &str) -> Result<&'c str, String> {
    cmd.args
        .get(index)
        .map(String::as_str)
        .ok_or_else(|| format!("line {}: {} needs {what}", cmd.line, cmd.keyword))
}

pub(super) fn arg_number(cmd: &Command, index: usize, what: &str) -> Result<f64, String> {
    let raw = arg_text(cmd, index, what)?;
    parse_number(raw).ok_or_else(|| {
        format!(
            "line {}: {} {what} '{raw}' is not a number",
            cmd.line, cmd.keyword
        )
    })
}

pub(super) fn arg_whole(cmd: &Command, index: usize, what: &str) -> Result<i64, String> {
    let value = arg_number(cmd, index, what)?;
    if value.fract() != 0.0 || value.abs() > 1.0e9 {
        return Err(format!(
            "line {}: {} {what} must be a whole number, got {value}",
            cmd.line, cmd.keyword
        ));
    }
    Ok(value as i64)
}

/// Placeholder detail of a deferred keyword's entry until `finish` settles it.
pub(super) const DEFERRED_DETAIL: &str = "resolved when the deck ends";

/// Dispositions of keywords with no dedicated handler.
pub(super) fn simple_disposition(keyword: &str) -> Option<(Status, &'static str)> {
    use Status::{Noted, Unsupported};
    Some(match keyword {
        "*" => (Noted, "text line"),
        "CLOBBER" => (Noted, "output-file overwrite policy; ACTINV writes only the files you name"),
        "MONITOR" | "LOGLEVEL" => (Noted, "run-log verbosity"),
        "JSON" => (Noted, "ACTINV results are always JSON"),
        "PRINTLIB" | "SAVELINES" | "FULLXS" | "COMPRESSXS" | "EXTRACTXS" | "LIBVERSION" => (
            Noted,
            "FISPACT-II library preparation and printing; ACTINV reads its activation library and decay data from the spec",
        ),
        "NOHEAD" | "NOHEADER" => (Noted, "output header suppression; ACTINV's result JSON has no header"),
        "CONV" | "DOMINANT" | "EAFVERSION" | "ENFA" | "LEVEL" | "LINA" | "LOOPS" | "NEWFILE" | "SEQNUMBER"
        | "SEQUENTIAL" | "TAPA" => (
            Noted,
            "legacy FISPACT-II print, format or file-handling switch; no effect on the calculated physics",
        ),
        "HALF" => (Noted, "half-life output column; ACTINV reports nuclide data in every result step"),
        "HAZARDS" | "CLEAR" => (
            Noted,
            "regulatory output columns; ACTINV picks no jurisdiction or dose table for you: name one in the spec radiological section (bundled:NAME tables ship for clearance and transport limits, none for ICRP dose coefficients) or use `actinv clearance`",
        ),
        "GRAPH" | "NUCGRAPH" | "TAB1" | "TAB2" | "TAB3" | "TAB4" | "NOT1" | "NOT2" | "NOT3" | "NOT4" | "CULTAB" | "NOSORT"
        | "NOCOMP" | "SPLIT" => (Noted, "output selector or file format; the result JSON is complete for every step"),
        "TOLERANCE" => (
            Noted,
            "FISPACT-II solver tolerances; ACTINV uses CRAM with the options.bmin_atoms_per_g pruning bound",
        ),
        "INDEXPATH" | "LOOKAHEAD" | "PATHRESET" | "GENERIC" => (
            Noted,
            "pathway-analysis presentation; ACTINV's pathways output is selected with options.outputs",
        ),
        "COVARIANCE" => (
            Noted,
            "FISPACT-II's collapse of the cross-section covariances; ACTINV propagates the full MF=33 covariance of the library's own groups, so there is no collapse step to switch on",
        ),
        "XSTHRESHOLD" => (
            Noted,
            "the smallest cross section FISPACT-II admits to its pathway-based uncertainty estimate, a cost control of that method; ACTINV propagates the full covariance without pathway truncation",
        ),
        "DEPLETION" => (
            Noted,
            "an output request for the depletion of named nuclides; every result step carries the atoms of every nuclide, and the spec's summary.depletion adds the per-step depletion table with its decay and reaction channels",
        ),
        "IRON" => (
            Unsupported,
            "not a keyword of the 2023 FISPACT-II manual (it has no section), so its behaviour is not defined and ACTINV has no equivalent",
        ),
        "READSF" => (
            Unsupported,
            "spontaneous-fission yields read from a library directory; ACTINV takes them from spec fission_yields.spontaneous (hash-pinned ENDF sfy files and a nu-bar source), which the importer has no option to fill: add the section by hand",
        ),
        "USESPALLATION" => (
            Unsupported,
            "splices spallation cross sections above a cutoff energy into the library; ACTINV reads one activation library and has no spallation stream",
        ),
        "USEXSEXTRA" => (
            Unsupported,
            "prefers an extra cross-section stream over the main library; ACTINV reads one activation library, so build the combined library and pass it with --library",
        ),
        _ => return None,
    })
}

/// A nuclide as a deck names it (`Fe56`, `Co58m`, and `n` for a second isomer: `Te129n`) as its
/// canonical ACTINV key with the ZA and isomer number.
pub(super) fn fispact_nuclide(raw: &str) -> Result<(String, i32, i32), String> {
    let name = match raw.strip_suffix(['n', 'N']) {
        Some(stem) if stem.ends_with(|c: char| c.is_ascii_digit()) => format!("{stem}m2"),
        _ => raw.to_string(),
    };
    match material_key(&name) {
        Ok(MaterialKey::Nuclide {
            canonical,
            za,
            liso,
            ..
        }) => Ok((canonical, za, liso)),
        Ok(MaterialKey::Element(_)) => Err(format!("'{raw}' is an element, not a nuclide")),
        Err(error) => Err(format!("'{raw}': {error}")),
    }
}

/// The ENDF reaction number an `ACROSS target daughter` pair names for a neutron, from the change
/// in Z and A. Only changes one reaction produces are accepted: (n,g) 102, (n,2n) 16, (n,3n) 17,
/// (n,p) 103 and (n,a) 107. Others (Z-1, A-1 is both (n,d) and (n,np)) cannot be told apart.
pub(super) fn reaction_mt(target_za: i32, daughter_za: i32) -> Result<i32, String> {
    let dz = daughter_za / 1000 - target_za / 1000;
    let da = daughter_za % 1000 - target_za % 1000;
    match (dz, da) {
        (0, 1) => Ok(102),
        (0, -1) => Ok(16),
        (0, -2) => Ok(17),
        (-1, 0) => Ok(103),
        (-2, -3) => Ok(107),
        _ => Err(format!(
            "the change dZ={dz}, dA={da} is not one reaction that an ENDF number selects unambiguously ((n,g), (n,2n), (n,3n), (n,p), (n,a))"
        )),
    }
}

/// Element/fraction pairs of a PARTITION card (fractions of the element's atoms kept), after an
/// optional leading pair count. A repeated element multiplies its fractions.
pub(super) fn partition_pairs(words: &[String]) -> Result<BTreeMap<String, f64>, String> {
    let declared = words
        .first()
        .and_then(|word| parse_number(word))
        .filter(|value| value.fract() == 0.0 && *value >= 1.0);
    let body = if declared.is_some() {
        &words[1..]
    } else {
        words
    };
    if body.is_empty() || body.len() % 2 != 0 {
        return Err("expected element/fraction pairs".into());
    }
    if let Some(count) = declared {
        if count * 2.0 != body.len() as f64 {
            return Err(format!(
                "declares {count} element(s) but lists {} word(s)",
                body.len()
            ));
        }
    }
    let mut kept = BTreeMap::new();
    for pair in body.chunks(2) {
        let element = match material_key(&pair[0]) {
            Ok(MaterialKey::Element(element)) => element,
            _ => return Err(format!("'{}' is not an element symbol", pair[0])),
        };
        let fraction = parse_number(&pair[1])
            .filter(|value| (0.0..=1.0).contains(value))
            .ok_or_else(|| {
                format!(
                    "the fraction '{}' for {element} is not a number in [0, 1]",
                    pair[1]
                )
            })?;
        *kept.entry(element).or_insert(1.0) *= fraction;
    }
    Ok(kept)
}

/// A nuclide's spec name from its `(ZA, LISO)`: `U235`, `Am242m1`.
pub(super) fn nuclide_label(za: i32, liso: i32) -> String {
    let symbol = actinv_data::composition::symbol_of(za / 1000);
    if liso > 0 {
        format!("{symbol}{}m{liso}", za % 1000)
    } else {
        format!("{symbol}{}", za % 1000)
    }
}

/// `fission_yields.parents` for the yield files supplied (their parents as `(ZA, LISO)`) and the
/// deck's FISYIELD list (`None`: the FISPACT-II default of U-235, U-238 and Pu-239), with the text
/// that says what was chosen. A parent without a yield file does not fission in FISPACT-II, so a
/// named parent that has no supplied file is dropped and reported; an include list left empty
/// excludes every supplied parent instead, since the spec has no empty include.
pub(super) fn fission_parent_selection(
    supplied: &[(i32, i32)],
    list: Option<&NuclideList>,
) -> (Option<Value>, String) {
    let label = |keys: &[(i32, i32)]| -> Vec<String> {
        keys.iter()
            .map(|(za, liso)| nuclide_label(*za, *liso))
            .collect()
    };
    let exclude_all = || json!({"exclude": label(supplied)});
    type Keys = Vec<(i32, i32)>;
    let split = |names: Keys| -> (Keys, Keys) {
        let mut seen = std::collections::BTreeSet::new();
        names
            .into_iter()
            .filter(|key| seen.insert(*key))
            .partition(|key| supplied.contains(key))
    };
    let dropped_text = |dropped: &[(i32, i32)]| -> String {
        if dropped.is_empty() {
            String::new()
        } else {
            format!(
                "; dropped, no yield file supplied for {}",
                label(dropped).join(", ")
            )
        }
    };
    match list {
        Some((0, _)) => (
            Some(exclude_all()),
            "FISYIELD 0: every parent with a yield file is excluded, so no fission products are produced"
                .to_string(),
        ),
        Some((count, nuclides)) => {
            let (kept, dropped) =
                split(nuclides.iter().map(|(_, za, liso)| (*za, *liso)).collect());
            let dropped = dropped_text(&dropped);
            if *count > 0 && kept.is_empty() {
                (
                    Some(exclude_all()),
                    format!("FISYIELD {count}: none of the named parents has a yield file, so no parent produces fission products{dropped}"),
                )
            } else if *count > 0 {
                (
                    Some(json!({"include": label(&kept)})),
                    format!("FISYIELD {count}: parents.include = {}{dropped}", label(&kept).join(", ")),
                )
            } else if kept.is_empty() {
                (
                    None,
                    format!("FISYIELD {count}: none of the excluded parents has a yield file, so every parent with one produces fission products{dropped}"),
                )
            } else {
                (
                    Some(json!({"exclude": label(&kept)})),
                    format!("FISYIELD {count}: parents.exclude = {}{dropped}", label(&kept).join(", ")),
                )
            }
        }
        None => {
            let (kept, dropped) = split(DEFAULT_FISSION_PARENTS.to_vec());
            let dropped = dropped_text(&dropped);
            if kept.is_empty() {
                (
                    Some(exclude_all()),
                    format!("no FISYIELD: the default parents (U235, U238, Pu239) have no yield file, so no parent produces fission products{dropped}"),
                )
            } else {
                (
                    Some(json!({"include": label(&kept)})),
                    format!("no FISYIELD: the default parents, parents.include = {}{dropped}", label(&kept).join(", ")),
                )
            }
        }
    }
}

/// Ascending boundaries of the FISPACT-II standard structure with this many groups (a neutron
/// grid, or the charged-particle 162-group grid).
pub(super) fn standard_boundaries(groups: usize, neutron: bool) -> Option<Vec<f64>> {
    NAMED_STRUCTURES
        .iter()
        .filter_map(|(name, _)| GroupStructure::named(name).ok().flatten())
        .find(|structure| {
            structure.groups() == groups && (structure.name == "fispact-162") != neutron
        })
        .map(|structure| structure.boundaries_ev)
}
/// The `actinv build-damage` command that builds a table with these displacement energies (one
/// `--displacement-energy EL=eV` per element).
pub(super) fn build_damage_command(energies: &BTreeMap<String, f64>) -> String {
    let flags: Vec<String> = energies
        .iter()
        .map(|(symbol, energy)| format!("--displacement-energy {symbol}={energy}"))
        .collect();
    format!(
        "actinv build-damage EVALUATION_DIR OUT.json --method kinematic {}",
        flags.join(" ")
    )
    .trim_end()
    .to_string()
}
