//! Command-line parsing: the subcommands, their options and the parsed request.

use super::decay_query::photon_group_selection;
use crate::flags::{did_you_mean, expand_assignments};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, PartialEq)]
pub(super) enum Command {
    Decay {
        path: String,
        nuclides: Vec<String>,
    },
    /// `decay --estimated-spectrum`: the estimated beside the evaluated grouped photon spectrum.
    DecayEstimatedSpectrum {
        path: String,
        nuclides: Vec<String>,
        structure: String,
        boundaries_ev: Vec<f64>,
    },
    Xs {
        path: String,
        target: Option<String>,
        mt: Option<i32>,
        spectrum: Option<String>,
    },
    Yields {
        paths: Vec<String>,
        parent: Option<String>,
        energy: Option<f64>,
        cumulative: bool,
    },
    Library {
        path: String,
    },
    Groups {
        name: String,
    },
}

#[derive(Debug, PartialEq)]
pub(super) struct Request {
    pub(super) command: Command,
    pub(super) table: bool,
    pub(super) out: Option<String>,
}

#[derive(Default)]
pub(super) struct Options {
    pub(super) positional: Vec<String>,
    pub(super) values: BTreeMap<String, String>,
    pub(super) flags: BTreeSet<String>,
}

/// Other spellings of an option, accepted where the option itself is.
const ALIASES: [(&str, &str); 4] = [
    ("--output", "--out"),
    ("--tables", "--table"),
    ("--groups", "--group-structure"),
    ("--group-boundaries-ev", "--group-boundaries-eV"),
];

/// Every option of any subcommand that takes a value, under each of its spellings.
const ANY_VALUED: [&str; 11] = [
    "--out",
    "--output",
    "--group-structure",
    "--groups",
    "--group-boundaries-eV",
    "--group-boundaries-ev",
    "--target",
    "--mt",
    "--spectrum",
    "--parent",
    "--energy",
];

/// The option an argument spells, when the subcommand takes that option under another name.
fn canonical<'a>(arg: &'a str, valued: &[&str], boolean: &[&str]) -> &'a str {
    ALIASES
        .iter()
        .find(|(alias, name)| *alias == arg && (valued.contains(name) || boolean.contains(name)))
        .map_or(arg, |(_, name)| *name)
}

/// The output path a command line names (`--out PATH` or `--output PATH`, also with `=`) and
/// every other plain argument, which may be an input the output must not replace.
pub(crate) fn output_and_inputs(args: &[String]) -> Option<(String, Vec<String>)> {
    let args = expand_assignments(args, &ANY_VALUED);
    let at = args
        .iter()
        .position(|arg| arg == "--out" || arg == "--output")?;
    let out = args.get(at + 1)?.clone();
    let inputs = args
        .iter()
        .enumerate()
        .filter(|(i, arg)| *i != at + 1 && !arg.starts_with("--"))
        .map(|(_, arg)| arg.clone())
        .collect();
    Some((out, inputs))
}

pub(super) fn parse_options(
    args: &[String],
    valued: &[&str],
    boolean: &[&str],
) -> Result<Options, String> {
    let spellings: Vec<&str> = valued
        .iter()
        .copied()
        .chain(
            ALIASES
                .iter()
                .filter(|(_, name)| valued.contains(name))
                .map(|(alias, _)| *alias),
        )
        .collect();
    let args = expand_assignments(args, &spellings);
    let mut options = Options::default();
    let mut index = 0;
    while index < args.len() {
        let arg = canonical(args[index].as_str(), valued, boolean);
        if arg.starts_with("--") {
            if boolean.contains(&arg) {
                if !options.flags.insert(arg.to_owned()) {
                    return Err(format!("{arg} given more than once"));
                }
            } else if valued.contains(&arg) {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| format!("{arg} needs a value"))?;
                if options
                    .values
                    .insert(arg.to_owned(), value.clone())
                    .is_some()
                {
                    return Err(format!("{arg} given more than once"));
                }
            } else {
                let known: Vec<&str> = valued.iter().chain(boolean).copied().collect();
                return Err(format!(
                    "unknown inspect option {arg}{}",
                    did_you_mean(arg, &known)
                ));
            }
        } else {
            options.positional.push(arg.to_owned());
        }
        index += 1;
    }
    Ok(options)
}

pub(super) fn one_positional(options: &mut Options, what: &str) -> Result<String, String> {
    if options.positional.len() != 1 {
        return Err(format!(
            "expected exactly one {what}, got {}",
            options.positional.len()
        ));
    }
    Ok(options.positional.remove(0))
}

pub(super) fn parse_request(args: &[String]) -> Result<Request, String> {
    let Some(subcommand) = args.first() else {
        return Err("inspect needs a subcommand".into());
    };
    let rest = &args[1..];
    let (options, command) = match subcommand.as_str() {
        "decay" => {
            let mut options = parse_options(
                rest,
                &["--out", "--group-structure", "--group-boundaries-eV"],
                &["--table", "--estimated-spectrum"],
            )?;
            if options.positional.is_empty() {
                return Err("inspect decay needs DECAY_PATH".into());
            }
            let path = options.positional.remove(0);
            let nuclides = std::mem::take(&mut options.positional);
            let estimated = options.flags.contains("--estimated-spectrum");
            if !estimated
                && (options.values.contains_key("--group-structure")
                    || options.values.contains_key("--group-boundaries-eV"))
            {
                return Err(
                    "--group-structure and --group-boundaries-eV need --estimated-spectrum".into(),
                );
            }
            let command = if estimated {
                let (structure, boundaries_ev) = photon_group_selection(
                    options.values.get("--group-structure").map(String::as_str),
                    options
                        .values
                        .get("--group-boundaries-eV")
                        .map(String::as_str),
                )?;
                Command::DecayEstimatedSpectrum {
                    path,
                    nuclides,
                    structure,
                    boundaries_ev,
                }
            } else {
                Command::Decay { path, nuclides }
            };
            (options, command)
        }
        "xs" => {
            let mut options = parse_options(
                rest,
                &["--target", "--mt", "--spectrum", "--out"],
                &["--table"],
            )?;
            let path = one_positional(&mut options, "LIBRARY.npz")?;
            let mt = match options.values.get("--mt") {
                Some(text) => Some(
                    text.parse::<i32>()
                        .map_err(|_| format!("--mt must be an integer, got '{text}'"))?,
                ),
                None => None,
            };
            let command = Command::Xs {
                path,
                target: options.values.get("--target").cloned(),
                mt,
                spectrum: options.values.get("--spectrum").cloned(),
            };
            (options, command)
        }
        "yields" => {
            let mut options = parse_options(
                rest,
                &["--parent", "--energy", "--out"],
                &["--table", "--cumulative"],
            )?;
            if options.positional.is_empty() {
                return Err("inspect yields needs YIELD_PATH".into());
            }
            let energy = match options.values.get("--energy") {
                Some(text) => {
                    let value = text
                        .parse::<f64>()
                        .map_err(|_| format!("--energy must be a number in eV, got '{text}'"))?;
                    if !value.is_finite() || value < 0.0 {
                        return Err(format!(
                            "--energy must be finite and nonnegative, got '{text}'"
                        ));
                    }
                    Some(value)
                }
                None => None,
            };
            let command = Command::Yields {
                paths: std::mem::take(&mut options.positional),
                parent: options.values.get("--parent").cloned(),
                energy,
                cumulative: options.flags.contains("--cumulative"),
            };
            (options, command)
        }
        "library" => {
            let mut options = parse_options(rest, &["--out"], &["--table"])?;
            let path = one_positional(&mut options, "LIBRARY.npz")?;
            (options, Command::Library { path })
        }
        "groups" => {
            let mut options = parse_options(rest, &["--out"], &["--table"])?;
            let name = one_positional(&mut options, "group-structure NAME")?;
            (options, Command::Groups { name })
        }
        other => return Err(format!("unknown inspect subcommand '{other}'")),
    };
    Ok(Request {
        command,
        table: options.flags.contains("--table"),
        out: options.values.get("--out").cloned(),
    })
}
