//! The FISPACT-II keyword table: each keyword's argument shape and the rule for resolving a
//! deck word (leading-character matching) to its canonical name.

use super::*;

/// What follows a keyword on the deck.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Arity {
    /// nothing
    Zero,
    /// numeric words only, as many as present
    Numbers,
    /// every word up to the next keyword (nuclide names, sub-keywords, counted lists)
    Words,
    /// parsed by a dedicated routine (TIME, MASS, FUEL, FISPACT, END, PULSE)
    Special,
}

pub(super) const KEYWORDS: &[(&str, Arity)] = &[
    ("AINPUT", Arity::Zero),
    ("ALLDISPEN", Arity::Numbers),
    ("ARRAY", Arity::Zero),
    ("ATDISPEN", Arity::Words),
    ("ATOMS", Arity::Zero),
    ("ATWO", Arity::Zero),
    ("BREMSSTRAHLUNG", Arity::Words),
    ("CLEAR", Arity::Zero),
    ("CLOBBER", Arity::Zero),
    ("CNVTYPE", Arity::Numbers),
    ("COLLAPSE", Arity::Zero),
    ("COMPRESSXS", Arity::Numbers),
    ("CONV", Arity::Numbers),
    ("COVARIANCE", Arity::Zero),
    ("CULTAB", Arity::Zero),
    ("CUMFYLD", Arity::Zero),
    ("DENSITY", Arity::Numbers),
    ("DEPLETION", Arity::Words),
    ("DOMINANT", Arity::Numbers),
    ("DOSE", Arity::Numbers),
    ("EAFVERSION", Arity::Numbers),
    ("END", Arity::Special),
    ("ENDPULSE", Arity::Zero),
    ("ENFA", Arity::Numbers),
    ("ERROR", Arity::Words),
    ("EXTRACTXS", Arity::Words),
    ("FISCHOOSE", Arity::Words),
    ("FISPACT", Arity::Special),
    ("FISYIELD", Arity::Words),
    ("FLUX", Arity::Numbers),
    ("FUEL", Arity::Special),
    ("FULLXS", Arity::Zero),
    ("GENERIC", Arity::Numbers),
    ("GETDECAY", Arity::Numbers),
    ("GETXS", Arity::Numbers),
    ("GRAPH", Arity::Numbers),
    ("GROUP", Arity::Numbers),
    ("GRPCONVERT", Arity::Numbers),
    ("HALF", Arity::Zero),
    ("HAZARDS", Arity::Zero),
    ("INDEXPATH", Arity::Zero),
    ("IRON", Arity::Zero),
    ("JSON", Arity::Zero),
    ("LEVEL", Arity::Numbers),
    ("LIBVERSION", Arity::Numbers),
    ("LIMGRP", Arity::Numbers),
    ("LINA", Arity::Numbers),
    ("LOGLEVEL", Arity::Numbers),
    ("LOOKAHEAD", Arity::Zero),
    ("LOOPS", Arity::Numbers),
    ("MASS", Arity::Special),
    ("MCSAMPLE", Arity::Numbers),
    ("MCSEED", Arity::Numbers),
    ("MIND", Arity::Numbers),
    ("MONITOR", Arity::Numbers),
    ("NEWFILE", Arity::Numbers),
    ("NOCOMP", Arity::Zero),
    ("NOERROR", Arity::Zero),
    ("NOFISS", Arity::Zero),
    ("NOHEAD", Arity::Zero),
    ("NOHEADER", Arity::Zero),
    ("NOSORT", Arity::Zero),
    ("NOSTABLE", Arity::Zero),
    ("NOT1", Arity::Zero),
    ("NOT2", Arity::Zero),
    ("NOT3", Arity::Zero),
    ("NOT4", Arity::Zero),
    ("NOXRAY", Arity::Zero),
    ("NUCGRAPH", Arity::Numbers),
    ("OVER", Arity::Words),
    ("PARTITION", Arity::Words),
    ("PATH", Arity::Words),
    ("PATHRESET", Arity::Numbers),
    ("POWER", Arity::Words),
    ("PRINTLIB", Arity::Numbers),
    ("PROBTABLE", Arity::Numbers),
    ("PROJECTILE", Arity::Numbers),
    ("PULSE", Arity::Special),
    ("READGG", Arity::Zero),
    ("READSF", Arity::Zero),
    ("RESULT", Arity::Words),
    ("ROUTES", Arity::Words),
    ("SAVELINES", Arity::Zero),
    ("SENSITIVITY", Arity::Words),
    ("SEQNUMBER", Arity::Numbers),
    ("SEQUENTIAL", Arity::Numbers),
    ("SORTDOMINANT", Arity::Numbers),
    ("SPECTRUM", Arity::Zero),
    ("SPEK", Arity::Zero),
    ("SPLIT", Arity::Numbers),
    ("SSFCHOOSE", Arity::Words),
    ("SSFDILUTION", Arity::Words),
    ("SSFFUEL", Arity::Words),
    ("SSFGEOMETRY", Arity::Numbers),
    ("SSFMASS", Arity::Words),
    ("STEP", Arity::Zero),
    ("TAB1", Arity::Numbers),
    ("TAB2", Arity::Numbers),
    ("TAB3", Arity::Numbers),
    ("TAB4", Arity::Numbers),
    ("TAPA", Arity::Numbers),
    ("TIME", Arity::Special),
    ("TOLERANCE", Arity::Numbers),
    ("UNCERTAINTY", Arity::Numbers),
    ("UNCTYPE", Arity::Numbers),
    ("USEFISSION", Arity::Zero),
    ("USESPALLATION", Arity::Words),
    ("USEXSEXTRA", Arity::Zero),
    ("WALL", Arity::Numbers),
    ("XSTHRESHOLD", Arity::Numbers),
    ("ZERO", Arity::Zero),
];

/// Keywords the interpreter handles itself; every other table entry has a [`simple_disposition`].
#[cfg(test)]
pub(super) const HANDLED: &[&str] = &[
    "AINPUT",
    "ALLDISPEN",
    "ARRAY",
    "ATDISPEN",
    "ATOMS",
    "ATWO",
    "BREMSSTRAHLUNG",
    "CNVTYPE",
    "COLLAPSE",
    "CUMFYLD",
    "DENSITY",
    "DOSE",
    "END",
    "ENDPULSE",
    "ERROR",
    "FISCHOOSE",
    "FISPACT",
    "FISYIELD",
    "FLUX",
    "FUEL",
    "GETDECAY",
    "GETXS",
    "GRPCONVERT",
    "GROUP",
    "LIMGRP",
    "MASS",
    "MCSAMPLE",
    "MCSEED",
    "MIND",
    "NOERROR",
    "NOFISS",
    "NOSTABLE",
    "NOXRAY",
    "OVER",
    "PARTITION",
    "PATH",
    "POWER",
    "PROBTABLE",
    "PROJECTILE",
    "PULSE",
    "READGG",
    "RESULT",
    "ROUTES",
    "SENSITIVITY",
    "SORTDOMINANT",
    "SPECTRUM",
    "SPEK",
    "SSFCHOOSE",
    "SSFDILUTION",
    "SSFFUEL",
    "SSFGEOMETRY",
    "SSFMASS",
    "STEP",
    "TIME",
    "UNCERTAINTY",
    "UNCTYPE",
    "USEFISSION",
    "WALL",
    "ZERO",
];

/// A word of four or more letters that is not an element, a unit or an `OVER` sub-keyword: in a
/// list of nuclides and numbers it can only be a keyword.
pub(super) fn looks_like_unknown_keyword(word: &str) -> bool {
    word.len() >= 4
        && word
            .chars()
            .all(|character| character.is_ascii_alphabetic())
        && !matches!(
            word.to_ascii_uppercase().as_str(),
            "ACROSS" | "ADCROSS" | "ALAM" | "ADLAM"
        )
        && time_unit(word).is_none()
        && material_key(word).is_err()
}

/// Resolve a deck word to a keyword. FISPACT-II reads the leading characters of a keyword, so
/// `HAZA`, `UNCERT` and `TOL` are the usual spellings: an exact name wins, then a unique name
/// the word is a prefix of (three or more characters), then a unique name sharing the first four
/// characters. `MIN` stays a time unit, not an abbreviation of `MIND`.
pub(super) fn resolve_keyword(token: &str) -> Option<(&'static str, Arity)> {
    let upper = token.to_ascii_uppercase();
    if let Some(entry) = KEYWORDS.iter().find(|(name, _)| *name == upper) {
        return Some(*entry);
    }
    let length = upper.chars().count();
    if length < 3 || (length == 3 && time_unit(&upper).is_some()) {
        return None;
    }
    let prefixed: Vec<_> = KEYWORDS
        .iter()
        .filter(|(name, _)| name.starts_with(upper.as_str()))
        .collect();
    if prefixed.len() == 1 {
        return Some(*prefixed[0]);
    }
    let head: String = upper.chars().take(4).collect();
    let sharing: Vec<_> = KEYWORDS
        .iter()
        .filter(|(name, _)| name.len() >= 4 && name.starts_with(head.as_str()))
        .collect();
    (sharing.len() == 1).then(|| *sharing[0])
}
