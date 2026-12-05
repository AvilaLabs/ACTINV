//! The `actinv doctor` check and the standard-data status it shares with `actinv new`.
use super::*;

/// Where the standard bundle installs under a data root, and which of its files are absent or
/// the wrong size there. Sizes only: `actinv data verify` checks the hashes.
pub(super) struct StandardData {
    pub(super) dir: std::path::PathBuf,
    files: usize,
    pub(super) missing: Vec<String>,
}

pub(super) fn standard_data(catalog: &crate::DataCatalog, root: &std::path::Path) -> StandardData {
    try_standard_data(catalog, root).unwrap_or_else(|error| die(error, 1))
}

pub(super) fn try_standard_data(
    catalog: &crate::DataCatalog,
    root: &std::path::Path,
) -> Result<StandardData, String> {
    let dir = root.join(format!("v{}", catalog.catalog_version));
    let bundle = catalog.bundle(None).map_err(|error| error.to_string())?;
    let missing = bundle
        .artifacts
        .iter()
        .filter(|id| {
            catalog.artifact(id).map_or(true, |artifact| {
                std::fs::metadata(dir.join(&artifact.path))
                    .map(|m| m.len())
                    .ok()
                    != Some(artifact.bytes)
            })
        })
        .cloned()
        .collect();
    Ok(StandardData {
        dir,
        files: bundle.artifacts.len(),
        missing,
    })
}

/// The fetch command that installs the standard data where a run will look for it.
pub(super) fn fetch_hint(data_dir: Option<&str>) -> String {
    match data_dir {
        Some(dir) => format!("actinv data fetch --output {dir}"),
        None => "actinv data fetch".to_string(),
    }
}

/// What `actinv doctor` found: the text for stdout, and the failure that ended the check, if any.
pub struct DoctorReport {
    pub text: String,
    pub failure: Option<Failure>,
}

/// `actinv doctor`: can ACTINV run here, and if not, the one thing to do next. `problem` reads
/// the problem document whose input files are to be checked; it runs after the header is written,
/// so a failure there still reports the header.
pub fn doctor_report(problem: Option<&dyn Fn() -> Result<String, Failure>>) -> DoctorReport {
    let mut text = String::new();
    let failure = doctor_into(&mut text, problem).err();
    DoctorReport { text, failure }
}

pub(super) fn doctor_into(
    text: &mut String,
    problem: Option<&dyn Fn() -> Result<String, Failure>>,
) -> Result<(), Failure> {
    use std::fmt::Write;
    let _ = writeln!(
        text,
        "ACTINV {}\nWorking directory: {}\nCache override: {}",
        env!("CARGO_PKG_VERSION"),
        std::env::current_dir().unwrap_or_default().display(),
        match std::env::var_os("ACTINV_CACHE_DIR") {
            // Every cache user rejects an empty override; say so here too.
            Some(value) if value.is_empty() => "set but empty (invalid)".to_string(),
            Some(value) => value.to_string_lossy().into_owned(),
            None => "platform default".to_string(),
        }
    );
    match actinv_data::prepared::default_cache_root() {
        Ok(path) => {
            let _ = writeln!(text, "Cache directory: {}", path.display());
        }
        Err(error) => {
            let _ = writeln!(text, "Cache directory: {error}");
        }
    }
    let catalog = embedded_catalog().map_err(|error| (1, error.to_string()))?;
    let root = crate::data_root().map_err(|error| (1, error.to_string()))?;
    let from_env = std::env::var_os("ACTINV_DATA_DIR").is_some_and(|value| !value.is_empty());
    let _ = writeln!(
        text,
        "Data directory: {} ({})\nData catalog: {} (standard bundle {})",
        root.display(),
        if from_env {
            "from ACTINV_DATA_DIR"
        } else {
            "default; set ACTINV_DATA_DIR to use another"
        },
        catalog.catalog_version,
        catalog.default_bundle
    );
    if let Some(read_problem) = problem {
        let spec = Spec::from_json(
            &crate::resolve_catalog_json(&read_problem()?)
                .map_err(|error| (2, error.to_string()))?,
        )
        .map_err(|error| (2, error.to_string()))?;
        crate::workflow::check_files(&spec, false).map_err(|error| (1, error.to_string()))?;
        text.push_str("Input files are readable. Run `actinv validate SPEC.json --hashes` to check declared hashes.\n");
        return Ok(());
    }
    let status = try_standard_data(&catalog, &root).map_err(|error| (1, error))?;
    if status.missing.is_empty() {
        let _ = writeln!(
            text,
            "Standard data: installed ({} files in {}).\nReady. Next: actinv new problem.json",
            status.files,
            status.dir.display()
        );
        Ok(())
    } else {
        Err((
            1,
            format!(
                "Standard data: not installed in {} (missing {}).\nNext: actinv data fetch",
                status.dir.display(),
                status.missing.join(", ")
            ),
        ))
    }
}

pub(super) fn doctor(problem: Option<&str>) {
    let report = match problem {
        Some(path) => doctor_report(Some(&|| Ok(read(path)))),
        None => doctor_report(None),
    };
    print!("{}", report.text);
    if let Some((code, message)) = report.failure {
        die(message, code);
    }
}
