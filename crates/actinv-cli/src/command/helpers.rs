//! Shared helpers for the command handlers: exit with a message, guarded output, input reading and option parsing.
use super::*;

pub(super) fn die(message: impl std::fmt::Display, code: i32) -> ! {
    eprintln!("{message}");
    std::process::exit(code);
}

/// Exit when `out` is one of the command's input files: the result would
/// replace the input.
pub(super) fn guard_out(out: Option<&str>, inputs: &[&str]) {
    if let Err(e) = crate::output_guard::refuse_optional(out, inputs) {
        die(e, 1);
    }
}

/// The text of an input file, or of stdin when the path is `-`.
/// An I/O error as a reader wants it: the system's sentence without the "(os error 2)" code.
pub(super) fn io_reason(e: &std::io::Error) -> String {
    let text = e.to_string();
    match text.rfind(" (os error ") {
        Some(at) if text.ends_with(')') => text[..at].to_string(),
        _ => text,
    }
}

pub(super) fn read(path: &str) -> String {
    if path == "-" {
        let mut text = String::new();
        use std::io::Read;
        std::io::stdin()
            .read_to_string(&mut text)
            .unwrap_or_else(|e| die(format!("cannot read stdin: {}", io_reason(&e)), 2));
        return text;
    }
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| die(format!("cannot read {path}: {}", io_reason(&e)), 2))
}

/// A command failure: the message for stderr and the process exit status.
pub type Failure = (i32, String);

pub(super) fn valued_options(args: &[String]) -> BTreeMap<&str, &str> {
    if !args.len().is_multiple_of(2) {
        die(format!("option '{}' has no value", args.last().unwrap()), 2);
    }
    let mut options = BTreeMap::new();
    for pair in args.chunks(2) {
        if !pair[0].starts_with("--") {
            die(format!("expected an option, got '{}'", pair[0]), 2);
        }
        if options.insert(pair[0].as_str(), pair[1].as_str()).is_some() {
            die(format!("duplicate option '{}'", pair[0]), 2);
        }
    }
    options
}

pub(super) fn required_option<'a>(options: &'a BTreeMap<&str, &str>, name: &str) -> &'a str {
    options
        .get(name)
        .copied()
        .unwrap_or_else(|| die(format!("missing required option {name}"), 2))
}

pub(super) fn parsed_option<T: std::str::FromStr>(
    options: &BTreeMap<&str, &str>,
    name: &str,
) -> Option<T> {
    options.get(name).map(|value| {
        value
            .parse()
            .unwrap_or_else(|_| die(format!("invalid value '{}' for {name}", value), 2))
    })
}

pub(super) fn reject_unknown(options: &BTreeMap<&str, &str>, allowed: &[&str]) {
    if let Some(name) = options.keys().find(|name| !allowed.contains(name)) {
        die(format!("unknown option {name}"), 2);
    }
}

pub(super) fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
