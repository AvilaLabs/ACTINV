//! `actinv inspect` — query the data files a run consumes (P131).
//!
//! The FISPACT-II PRINTLIB/EXTRACTXS analog, but query-oriented: each subcommand reads the same
//! loaders the solver uses (decay, activation library, fission yields, group structures) and
//! reports JSON by default, or a fixed-width table with `--table`. Nothing here alters data or
//! re-derives physics; the one-group collapse is the library's own `ReactionLibrary::one_group`.

use actinv_core::report::Table;
use actinv_data::decay;
use actinv_data::fission;
use actinv_data::groups::GroupStructure;
use actinv_data::library;
use serde_json::Value;

mod args;
mod decay_query;
mod format;
mod groups_query;
mod library_query;
#[cfg(test)]
mod tests;
mod xs_query;
mod yields_query;

pub(crate) use self::args::output_and_inputs;
use self::args::{parse_request, Command};
use self::decay_query::{decay_report, estimated_spectrum_report};
use self::format::{parse_nuclide, render_tables};
use self::groups_query::groups_report;
use self::library_query::{library_report, load_index, resolve_target};
use self::xs_query::{load_spectrum, xs_report, XsSelection};
use self::yields_query::yields_report;

/// Usage lines of `actinv inspect`.
pub const USAGE: &str = "usage: actinv inspect decay DECAY_PATH [NUCLIDE...] [--estimated-spectrum [--group-structure NAME | --group-boundaries-eV E0,E1,...]] [--table] [--out OUT]\n\
                         actinv inspect xs LIBRARY.npz [--target NUCLIDE] [--mt MT] [--spectrum SPEC.json] [--table] [--out OUT]\n\
                         actinv inspect yields YIELD_PATH... [--parent NUCLIDE] [--energy EV] [--cumulative] [--table] [--out OUT]\n\
                         actinv inspect library LIBRARY.npz [--table] [--out OUT]\n\
                         actinv inspect groups NAME [--table] [--out OUT]";

/// Detail printed by `actinv inspect --help`.
pub const HELP: &str = "Query decay data, activation libraries, fission yields and group structures.\n\
Output is JSON on standard output (or OUT); --table prints a fixed-width table instead.\n\
decay: half-life, decay modes with branching ratios and daughters, mean beta/gamma/alpha energies, discrete gamma lines;\n\
    with --estimated-spectrum the estimated photon spectrum (photon.missing_spectra=estimate) per decay in the photon\n\
    group structure (--group-structure fispact-24 (default) or steiner-22, or --group-boundaries-eV), beside the evaluated one.\n\
xs: reactions of a library (MT, product, groups, energy structure) and group cross sections for --target;\n\
    with --spectrum (a spectrum object or a run spec) also the collapsed one-group cross section and reaction rate.\n\
yields: independent (or --cumulative MT=459) fission yields, interpolated at --energy EV when given.\n\
library: targets, reactions, group structure, projectile and index provenance fields.\n\
groups: boundaries of a named group structure (fispact-709, fispact-162, an xN refinement, or a group JSON path).";

/// An error from `actinv inspect`: a usage error or a failure.
#[derive(Debug)]
pub enum InspectError {
    /// Malformed command line (exit status 2).
    Usage(String),
    /// A well-formed request that could not be answered (exit status 1).
    Failure(String),
}

pub(super) struct Output {
    pub(super) json: Value,
    pub(super) tables: Vec<Table>,
}

/// Run `actinv inspect` over the arguments that follow the word `inspect`.
pub fn run(args: &[String]) -> Result<(), InspectError> {
    let request =
        parse_request(args).map_err(|error| InspectError::Usage(format!("{error}\n{USAGE}")))?;
    let output = execute(&request.command).map_err(InspectError::Failure)?;
    let text = if request.table {
        render_tables(&output.tables)
    } else {
        serde_json::to_string_pretty(&output.json)
            .map_err(|error| InspectError::Failure(format!("serialise inspect output: {error}")))?
    };
    match &request.out {
        Some(path) if path != "-" => {
            std::fs::write(path, format!("{text}\n"))
                .map_err(|error| InspectError::Failure(format!("cannot write {path}: {error}")))?;
            eprintln!("wrote {path}");
        }
        _ => println!("{text}"),
    }
    Ok(())
}

fn execute(command: &Command) -> Result<Output, String> {
    match command {
        Command::Decay { path, nuclides } => {
            let table = decay::parse_file(path)
                .map_err(|error| format!("cannot read decay data {path}: {error}"))?;
            decay_report(&table, nuclides, path)
        }
        Command::DecayEstimatedSpectrum {
            path,
            nuclides,
            structure,
            boundaries_ev,
        } => {
            let table = decay::parse_file(path)
                .map_err(|error| format!("cannot read decay data {path}: {error}"))?;
            estimated_spectrum_report(&table, nuclides, path, structure, boundaries_ev)
        }
        Command::Xs {
            path,
            target,
            mt,
            spectrum,
        } => {
            let index = load_index(path)?;
            let target_index = match target {
                Some(name) => Some(resolve_target(
                    name,
                    index.as_ref().map(|index| index.targets.as_slice()),
                )?),
                None => None,
            };
            let loaded = match target_index {
                Some(target) => library::read_npz_target(path, target),
                None => library::read_npz(path),
            }
            .map_err(|error| format!("{path}: {error}"))?;
            let spectrum = spectrum.as_deref().map(load_spectrum).transpose()?;
            let selection = XsSelection {
                target: target_index,
                target_label: target.clone(),
                mt: *mt,
            };
            xs_report(&loaded, index.as_ref(), path, &selection, spectrum.as_ref())
        }
        Command::Yields {
            paths,
            parent,
            energy,
            cumulative,
        } => {
            let mut parsed = Vec::with_capacity(paths.len());
            for path in paths {
                parsed.push((path.clone(), fission::parse_file(path)?));
            }
            let parent = parent.as_deref().map(parse_nuclide).transpose()?;
            yields_report(&parsed, parent, *energy, *cumulative)
        }
        Command::Library { path } => {
            let structure =
                library::read_npz_structure(path).map_err(|error| format!("{path}: {error}"))?;
            let index = load_index(path)?;
            Ok(library_report(
                &structure.rows,
                structure.ngroups,
                &structure.bounds,
                index.as_ref(),
                path,
            ))
        }
        Command::Groups { name } => {
            let structure = GroupStructure::resolve(name)?;
            Ok(groups_report(&structure))
        }
    }
}

// ---- formatting ----
