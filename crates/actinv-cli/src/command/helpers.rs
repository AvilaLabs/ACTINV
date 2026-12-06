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

/// The file an output argument names: `None` for `-` (and for no argument), which is standard
/// output, where the commands that print their result already send it.
pub(super) fn output_file(arg: Option<&str>) -> Option<&str> {
    arg.filter(|path| *path != "-")
}

/// Where one text stream goes: the file at `path`, created or truncated, or standard output for
/// `-`.
pub(super) fn open_output(path: &str) -> std::io::Result<Box<dyn std::io::Write>> {
    match output_file(Some(path)) {
        Some(file) => Ok(Box::new(std::io::BufWriter::new(std::fs::File::create(
            file,
        )?))),
        None => Ok(Box::new(std::io::stdout().lock())),
    }
}

/// Write `contents` to the file at `path`, or to standard output for `-`; the error is the
/// message `die` wants.
pub(super) fn write_output(path: &str, contents: impl AsRef<[u8]>) -> Result<(), String> {
    use std::io::Write;
    let mut sink = open_output(path).map_err(|e| format!("cannot write {path}: {e}"))?;
    sink.write_all(contents.as_ref())
        .and_then(|()| sink.flush())
        .map_err(|e| format!("cannot write {path}: {e}"))
}

/// The refusal for `-` where the output cannot be standard output: `what` is the flag or
/// argument, `why` the reason.
pub(super) fn refuse_dash_output(what: &str, path: &str, why: &str) -> Result<(), String> {
    if path == "-" {
        Err(format!(
            "{what} cannot be '-' (standard output): {why}; give a path"
        ))
    } else {
        Ok(())
    }
}

/// Exit with the refusal of `refuse_dash_output`.
pub(super) fn reject_dash_output(what: &str, path: &str, why: &str) {
    if let Err(message) = refuse_dash_output(what, path, why) {
        die(message, 2);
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

/// Lower-case spellings of the unit-bearing options, accepted wherever the canonical one is.
const UNIT_ALIASES: [(&str, &str); 3] = [
    ("--energy-floor-ev", "--energy-floor-eV"),
    ("--temperature-k", "--temperature-K"),
    ("--splice-energy-mev", "--splice-energy-MeV"),
];

/// Option pairs as `--name value` or `--name=value`, each name folded to its canonical spelling
/// (`aliases` beside the unit spellings). The errors are the messages `valued_options` exits with.
fn parse_valued<'a>(
    args: &'a [String],
    aliases: &[(&'static str, &'static str)],
) -> Result<BTreeMap<&'a str, &'a str>, String> {
    let mut pairs: Vec<(&'a str, &'a str)> = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        if let Some(pair) = crate::flags::split_assignment(arg) {
            pairs.push(pair);
            index += 1;
        } else if !arg.starts_with("--") {
            // a word where an option goes: the flag before it already took its value
            return Err(crate::flags::stray_word(
                arg,
                pairs.last().map(|(name, _)| *name),
            ));
        } else if let Some(value) = args.get(index + 1) {
            pairs.push((arg, value.as_str()));
            index += 2;
        } else {
            return Err(crate::flags::missing_value(arg));
        }
    }
    let mut options = BTreeMap::new();
    for (name, value) in pairs {
        let canonical = aliases
            .iter()
            .chain(UNIT_ALIASES.iter())
            .find(|(alias, _)| *alias == name)
            .map_or(name, |(_, canonical)| *canonical);
        if options.insert(canonical, value).is_some() {
            return Err(crate::flags::repeated_flag(name));
        }
    }
    Ok(options)
}

pub(super) fn valued_options(args: &[String]) -> BTreeMap<&str, &str> {
    valued_options_with(args, &[])
}

/// `valued_options` that also folds the given `(alias, canonical)` spellings.
pub(super) fn valued_options_with<'a>(
    args: &'a [String],
    aliases: &[(&'static str, &'static str)],
) -> BTreeMap<&'a str, &'a str> {
    parse_valued(args, aliases).unwrap_or_else(|message| die(message, 2))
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
            .unwrap_or_else(|_| die(format!("invalid value '{value}' for {name}"), 2))
    })
}

pub(super) fn reject_unknown(options: &BTreeMap<&str, &str>, allowed: &[&str]) {
    if let Some(name) = options.keys().find(|name| !allowed.contains(name)) {
        die(crate::flags::unknown_option(name, allowed), 2);
    }
}

/// The message for the first `--` argument that is not in `allowed`, with the command's usage.
/// A lone `-` is no flag: it names stdin or stdout.
fn dashed_error(command: &str, args: &[String], allowed: &[&str]) -> Option<String> {
    args.iter()
        .find(|arg| arg.starts_with("--") && !allowed.contains(&arg.as_str()))
        .map(|arg| {
            format!(
                "{}\n{}",
                crate::flags::unknown_option(arg, allowed),
                crate::help::usage(command)
            )
        })
}

/// Exit with a usage error when `args` hold a `--` argument the command does not accept, so a
/// mistyped flag is never taken for a file name.
pub(super) fn reject_dashed(command: &str, args: &[String], allowed: &[&str]) {
    if let Some(message) = dashed_error(command, args, allowed) {
        die(message, 2);
    }
}

/// The line `actinv --version` prints, when `args` (after the command) ask for it.
pub(super) fn version_request(args: &[String]) -> Option<String> {
    args.iter()
        .any(|arg| matches!(arg.as_str(), "--version" | "-V"))
        .then(|| format!("actinv {}", env!("CARGO_PKG_VERSION")))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn a_dashed_typo_is_an_unknown_option_not_an_output_path() {
        for command in [
            "twin",
            "mesh",
            "maintenance",
            "eval-spread",
            "doctor",
            "waste",
        ] {
            let message = dashed_error(command, &strings(&["spec.json", "--oot"]), &[]).unwrap();
            assert!(message.starts_with("unknown option --oot\n"), "{message}");
            assert!(
                message.contains(&format!("actinv help {command}")),
                "{message}"
            );
        }
        assert_eq!(
            dashed_error("twin", &strings(&["spec.json", "-"]), &[]),
            None
        );
        assert_eq!(
            dashed_error("twin", &strings(&["a.json", "out.json"]), &[]),
            None
        );
    }

    #[test]
    fn reverse_names_the_flag_it_took_for_segments() {
        let allowed = ["--segments"];
        let near = dashed_error("reverse", &strings(&["p", "m", "--segment"]), &allowed).unwrap();
        assert!(
            near.starts_with("unknown option --segment; did you mean --segments?\n"),
            "{near}"
        );
        assert_eq!(
            dashed_error("reverse", &strings(&["p", "m", "--segments"]), &allowed),
            None
        );
        let far = dashed_error("reverse", &strings(&["p", "--zzzzzz"]), &allowed).unwrap();
        assert!(far.starts_with("unknown option --zzzzzz\n"), "{far}");
    }

    #[test]
    fn equals_and_space_are_the_same_option() {
        let spaced = strings(&["--out", "x", "--tally", "3"]);
        let joined = strings(&["--out=x", "--tally=3"]);
        let mixed = strings(&["--out=x", "--tally", "3"]);
        let expected = parse_valued(&spaced, &[]).unwrap();
        assert_eq!(parse_valued(&joined, &[]).unwrap(), expected);
        assert_eq!(parse_valued(&mixed, &[]).unwrap(), expected);
        let nested = strings(&["--spec=a=b"]);
        assert_eq!(parse_valued(&nested, &[]).unwrap()["--spec"], "a=b");
    }

    #[test]
    fn the_old_option_errors_are_unchanged() {
        let error = |items: &[&str]| parse_valued(&strings(items), &[]).unwrap_err();
        assert_eq!(error(&["--a", "1", "--b"]), "--b needs a value");
        assert_eq!(error(&["x", "1"]), "expected an option, got 'x'");
        assert_eq!(
            error(&["--a", "1", "--a", "2"]),
            "--a was given more than once"
        );
        assert_eq!(
            error(&["--a=1", "--a", "2"]),
            "--a was given more than once"
        );
    }

    #[test]
    fn a_dangling_word_is_named_with_the_flag_before_it() {
        let error = |items: &[&str]| parse_valued(&strings(items), &[]).unwrap_err();
        assert_eq!(
            error(&["--out", "a", "b"]),
            "unexpected 'b' after the value of --out"
        );
        assert_eq!(
            error(&["--out=a", "b"]),
            "unexpected 'b' after the value of --out"
        );
        assert_eq!(error(&["b"]), "expected an option, got 'b'");
    }

    #[test]
    fn aliases_resolve_to_the_canonical_option() {
        for (alias, canonical) in UNIT_ALIASES {
            let alias_args = strings(&[alias, "5"]);
            let name_args = strings(&[canonical, "5"]);
            let by_alias = parse_valued(&alias_args, &[]).unwrap();
            assert_eq!(by_alias, parse_valued(&name_args, &[]).unwrap());
            assert_eq!(by_alias[canonical], "5");
        }
        let output = [("--output", "--out")];
        let alias_args = strings(&["--output=r.json"]);
        let name_args = strings(&["--out", "r.json"]);
        let by_alias = parse_valued(&alias_args, &output).unwrap();
        assert_eq!(by_alias, parse_valued(&name_args, &[]).unwrap());
        // the folded spelling is a duplicate of the canonical one
        let both = strings(&["--out", "a", "--output", "b"]);
        assert!(parse_valued(&both, &output).is_err());
        // without the alias the spelling stays unknown
        let plain_args = strings(&["--output", "x"]);
        let plain = parse_valued(&plain_args, &[]).unwrap();
        assert_eq!(plain["--output"], "x");
    }

    #[test]
    fn version_is_asked_for_after_any_command() {
        let line = format!("actinv {}", env!("CARGO_PKG_VERSION"));
        assert_eq!(
            version_request(&strings(&["--version"])),
            Some(line.clone())
        );
        assert_eq!(version_request(&strings(&["p.json", "-V"])), Some(line));
        assert_eq!(version_request(&strings(&["p.json", "out.json"])), None);
    }
}
