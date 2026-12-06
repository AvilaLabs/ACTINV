//! Progress of a running command, read from what it has written to `out_dir` so far.

use super::{command::Command, files::MAX_LISTED_FILES};
use actinv_cli::optimize;
use serde_json::Value;
use std::{io::Read, path::Path};

/// The most bytes of a progress file `progress` reads.
const MAX_PROGRESS_BYTES: u64 = 16 * 1024 * 1024;

/// How far a running command has got.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub done: usize,
    /// The planned total; `None` when it is not known.
    pub total: Option<usize>,
    pub note: String,
}

/// What `command` has written to `out_dir` so far, if it writes as it goes: `optimize` ledgers each
/// evaluation (the total is the planned budget; the search may stop sooner), `study-run` records
/// each case. A mesh run writes its result in one step, so it has no progress. Reads are bounded.
pub fn progress(command: &Command, out_dir: &Path) -> Option<Progress> {
    match command {
        Command::Optimize => {
            let ledger = read_bounded(&out_dir.join("optimize_ledger.jsonl"))?;
            let done = ledger.iter().filter(|byte| **byte == b'\n').count();
            let total = read_bounded_json(&out_dir.join("input.json")).and_then(|spec| {
                let init = spec["optimizer"]["init_points"].as_u64()? as usize;
                let refine = spec["optimizer"]["refine_points"].as_u64()? as usize;
                Some((init.min(optimize::MAX_EVALS) + refine).min(optimize::MAX_EVALS))
            });
            Some(Progress {
                done,
                total,
                note: "evaluations ledgered".into(),
            })
        }
        Command::StudyRun => {
            let total = read_bounded_json(&out_dir.join("manifest.json"))
                .and_then(|manifest| manifest["n_cases"].as_u64())
                .map(|n| n as usize);
            let recorded = read_bounded_json(&out_dir.join("study_record.json")).and_then(|r| {
                r["cases_completed"]
                    .as_u64()
                    .or_else(|| r["population"]["declared"].as_u64())
            });
            let done = match recorded {
                Some(n) => n as usize,
                None => count_case_outputs(&out_dir.join("cases")),
            };
            Some(Progress {
                done,
                total,
                note: "cases run".into(),
            })
        }
        _ => None,
    }
}

/// The case directories under `cases` that hold an `out.json`.
fn count_case_outputs(cases: &Path) -> usize {
    std::fs::read_dir(cases).map_or(0, |entries| {
        entries
            .flatten()
            .take(MAX_LISTED_FILES * 100)
            .filter(|entry| entry.path().join("out.json").is_file())
            .count()
    })
}

/// The first `MAX_PROGRESS_BYTES` of a file; `None` when it cannot be read.
fn read_bounded(path: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_PROGRESS_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

/// A JSON file of at most `MAX_PROGRESS_BYTES`; `None` when it is larger, unreadable or not JSON.
pub(super) fn read_bounded_json(path: &Path) -> Option<Value> {
    let bytes = read_bounded(path)?;
    if bytes.len() as u64 >= MAX_PROGRESS_BYTES {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------
