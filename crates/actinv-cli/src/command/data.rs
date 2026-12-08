//! The `actinv data` command and flux import.
use super::*;

pub(super) const DATA_USAGE: &str = "usage: actinv data list\n\
                              actinv data fetch [BUNDLE] [--output DIR] [--force]\n\
                              actinv data fetch [BUNDLE] --pointwise LIST [--output DIR] [--force]\n\
                              actinv data verify [BUNDLE] [--output DIR]\n\
                              actinv data manifest";

pub(super) fn data_command(args: &[String]) {
    if args.is_empty() {
        die(DATA_USAGE, 2);
    }
    match args[0].as_str() {
        "manifest" if args.len() == 1 => print!("{}", embedded_catalog_json()),
        "list" if args.len() == 1 => {
            let catalog = embedded_catalog().unwrap_or_else(|error| die(error, 1));
            println!(
                "ACTINV data catalog v{} (default: {})",
                catalog.catalog_version, catalog.default_bundle
            );
            for bundle in &catalog.bundles {
                let bytes = catalog
                    .source_download_bytes(bundle)
                    .unwrap_or_else(|error| die(error, 1));
                let marker = if bundle.id == catalog.default_bundle {
                    " [default]"
                } else {
                    ""
                };
                println!(
                    "  {}{} — {} download — {}",
                    bundle.id,
                    marker,
                    human_bytes(bytes),
                    bundle.description
                );
            }
            println!("release: {}", catalog.release_url);
        }
        "fetch" | "verify" => {
            let operation = args[0].as_str();
            let mut bundle = None;
            // the same directory a run reads: $ACTINV_DATA_DIR, else ./actinv-data
            let mut output = match std::env::var_os("ACTINV_DATA_DIR") {
                Some(value) if !value.is_empty() => std::path::PathBuf::from(value),
                _ => std::path::PathBuf::from("actinv-data"),
            };
            let mut output_seen = false;
            let mut force = false;
            let mut pointwise: Option<String> = None;
            let args = {
                let mut expanded = vec![args[0].clone()];
                expanded.extend(crate::flags::expand_assignments(
                    &args[1..],
                    &["--output", "--out", "--pointwise"],
                ));
                expanded
            };
            let mut index = 1;
            while index < args.len() {
                match args[index].as_str() {
                    flag @ ("--output" | "--out") => {
                        if output_seen {
                            die(crate::flags::repeated_flag(flag), 2);
                        }
                        let Some(directory) = args.get(index + 1) else {
                            die(crate::flags::missing_value(flag), 2);
                        };
                        reject_dash_output(flag, directory, "it names a directory");
                        output = std::path::PathBuf::from(directory);
                        output_seen = true;
                        index += 2;
                    }
                    "--pointwise" if operation == "fetch" => {
                        if pointwise.is_some() {
                            die(crate::flags::repeated_flag("--pointwise"), 2);
                        }
                        let Some(list) = args.get(index + 1) else {
                            die(crate::flags::missing_value("--pointwise"), 2);
                        };
                        pointwise = Some(list.clone());
                        index += 2;
                    }
                    "--force" if operation == "fetch" => {
                        if force {
                            die(crate::flags::repeated_flag("--force"), 2);
                        }
                        force = true;
                        index += 1;
                    }
                    value if value.starts_with('-') => {
                        let known: &[&str] = if operation == "fetch" {
                            &["--output", "--force", "--pointwise"]
                        } else {
                            &["--output"]
                        };
                        die(
                            format!(
                                "unknown data option {value}{}",
                                crate::flags::did_you_mean(value, known)
                            ),
                            2,
                        )
                    }
                    value => {
                        if bundle.replace(value).is_some() {
                            die("data command accepts at most one BUNDLE", 2);
                        }
                        index += 1;
                    }
                }
            }
            let catalog = embedded_catalog().unwrap_or_else(|error| die(error, 1));
            let chosen = catalog.bundle(bundle).unwrap_or_else(|error| die(error, 2));
            if let Some(list) = &pointwise {
                let summary = crate::pointwise::fetch_pointwise(bundle, &output, list, force)
                    .unwrap_or_else(|error| die(error, 1));
                eprintln!(
                    "Installed and verified {} pointwise tables in {}.",
                    summary.files.len(),
                    summary.root
                );
                println!(
                    "{}",
                    serde_json::to_string_pretty(&summary)
                        .expect("serialise pointwise-fetch summary")
                );
                return;
            }
            if operation == "fetch" {
                let installed: u64 = chosen
                    .artifacts
                    .iter()
                    .filter_map(|id| catalog.artifact(id).ok())
                    .map(|artifact| artifact.bytes)
                    .sum();
                eprintln!(
                    "Installing {}: {} to download, {} on disk, into {}",
                    chosen.id,
                    human_bytes(
                        catalog
                            .source_download_bytes(chosen)
                            .unwrap_or_else(|error| die(error, 1))
                    ),
                    human_bytes(installed),
                    output
                        .join(format!("v{}", catalog.catalog_version))
                        .display()
                );
            }
            let summary = if operation == "fetch" {
                fetch_bundle(bundle, &output, force)
            } else {
                verify_bundle(bundle, &output)
            }
            .unwrap_or_else(|error| die(error, 1));
            if operation == "fetch" {
                eprintln!(
                    "Installed and verified {} files in {}.\nNext: actinv new problem.json",
                    summary.files.len(),
                    summary.root
                );
            } else {
                eprintln!(
                    "Verified {} files in {}.",
                    summary.files.len(),
                    summary.root
                );
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&summary).expect("serialise data-operation summary")
            );
        }
        _ => die(DATA_USAGE, 2),
    }
}

pub(super) fn import_flux(args: &[String]) -> ImportSummary {
    if args.len() < 3 {
        die("import-flux needs FORMAT SOURCE OUT", 2);
    }
    let format = args[0].as_str();
    let source = &args[1];
    let output = &args[2];
    reject_dash_output("OUT", output, "its summary is printed there");
    let options = valued_options(&args[3..]);
    match format {
        "openmc" => {
            reject_unknown(
                &options,
                &[
                    "--tally",
                    "--source-rate",
                    "--energy-floor-eV",
                    "--window-rows",
                ],
            );
            let tally = required_option(&options, "--tally")
                .parse()
                .unwrap_or_else(|_| die("--tally must be a positive integer", 2));
            let source_rate = required_option(&options, "--source-rate")
                .parse()
                .unwrap_or_else(|_| die("--source-rate must be numeric", 2));
            import_openmc(
                source,
                output,
                tally,
                source_rate,
                parsed_option(&options, "--energy-floor-eV"),
                parsed_option(&options, "--window-rows").unwrap_or(16_384),
            )
        }
        "meshtal" | "mctal" => {
            reject_unknown(&options, &["--tally", "--source-rate", "--energy-floor-eV"]);
            let tally = required_option(&options, "--tally")
                .parse()
                .unwrap_or_else(|_| die("--tally must be a positive integer", 2));
            let source_rate = required_option(&options, "--source-rate")
                .parse()
                .unwrap_or_else(|_| die("--source-rate must be numeric", 2));
            let energy_floor = parsed_option(&options, "--energy-floor-eV");
            if format == "meshtal" {
                import_meshtal(source, output, tally, source_rate, energy_floor)
            } else {
                import_mctal(source, output, tally, source_rate, energy_floor)
            }
        }
        "fispact" => {
            reject_unknown(&options, &["--groups"]);
            import_fispact(source, required_option(&options, "--groups"), output)
        }
        _ => Err(format!(
            "unsupported import-flux format '{format}'; expected openmc, meshtal, mctal or fispact"
        )),
    }
    .unwrap_or_else(|error| die(error, 1))
}
