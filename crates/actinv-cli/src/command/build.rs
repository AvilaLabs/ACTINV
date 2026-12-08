//! The build-library, build-damage, build-shielding and build-covariance commands.
use super::*;

pub(super) fn build_library(args: &[String]) {
    if args.len() < 2 {
        die("build-library needs INPUT OUTPUT.npz", 2);
    }
    let input = &args[0];
    let output = &args[1];
    reject_dash_output("OUTPUT.npz", output, "the library is a binary archive");
    let options = valued_options(&args[2..]);
    reject_unknown(
        &options,
        &[
            "--format",
            "--projectile",
            "--groups",
            "--temperature-K",
            "--workers",
            "--cache",
            "--grid-density",
            "--strict-states",
            "--profile",
            "--decay",
            "--decay-fallback",
            "--continue-on-error",
            "--spallation",
            "--splice-energy-MeV",
        ],
    );
    let format = LibraryFormat::parse(options.get("--format").copied().unwrap_or("auto"))
        .unwrap_or_else(|error| die(error, 2));
    let profile = NormalizeProfile::parse(options.get("--profile").copied().unwrap_or("none"))
        .unwrap_or_else(|error| die(error, 2));
    let projectile_value = options.get("--projectile").copied().unwrap_or("auto");
    let requested_projectile = if projectile_value == "auto" {
        None
    } else {
        Some(Projectile::parse(projectile_value).unwrap_or_else(|error| die(error, 2)))
    };
    let detected_projectile = requested_projectile.unwrap_or_else(|| {
        builder::inspect_projectile(input).unwrap_or_else(|error| die(error, 2))
    });
    let groups = match options.get("--groups").copied() {
        Some(spec) => GroupStructure::resolve(spec),
        None if detected_projectile == Projectile::Neutron => GroupStructure::fispact_709(),
        None => GroupStructure::fispact_162(),
    }
    .unwrap_or_else(|error| die(error, 2));
    let default_temperature = if detected_projectile == Projectile::Neutron {
        293.6
    } else {
        0.0
    };
    if options.contains_key("--splice-energy-MeV") && !options.contains_key("--spallation") {
        die("--splice-energy-MeV needs --spallation TABLE.json", 2);
    }
    let spallation = options.get("--spallation").map(|path| {
        // The splice energy is given in MeV, as FISPACT's USESPALLATION cutoff is.
        let splice_mev: f64 = parsed_option(&options, "--splice-energy-MeV")
            .unwrap_or(actinv_data::spallation::DEFAULT_SPLICE_EV / 1.0e6);
        SpallationSplice::from_file(path, splice_mev * 1.0e6).unwrap_or_else(|error| die(error, 2))
    });
    let build_options = BuildOptions {
        format,
        projectile: requested_projectile,
        groups,
        temperature_K: parsed_option(&options, "--temperature-K").unwrap_or(default_temperature),
        workers: parsed_option(&options, "--workers").unwrap_or(1),
        cache: options.get("--cache").map(std::path::PathBuf::from),
        grid_density: parsed_option(&options, "--grid-density").unwrap_or(1.0),
        strict_states: parsed_option(&options, "--strict-states").unwrap_or(false),
        decay_path: options.get("--decay").map(std::path::PathBuf::from),
        decay_fallback_path: options
            .get("--decay-fallback")
            .map(std::path::PathBuf::from),
        normalize_profile: profile,
        continue_on_error: parsed_option(&options, "--continue-on-error").unwrap_or(false),
        spallation,
    };
    let summary =
        builder::build_library(input, output, &build_options).unwrap_or_else(|error| die(error, 1));
    println!(
        "{} targets, {} rows, {} cache hits, {} {}, sha256 {}",
        summary.targets,
        summary.rows,
        summary.cache_hits,
        summary.projectile.name(),
        summary.output.display(),
        summary.sha256_npz
    );
    eprintln!("index -> {}", summary.index.display());
    if summary.spliced_rows_untouched_nonzero > 0 {
        eprintln!(
            "warning: the spallation splice left {} library row(s) untouched that are nonzero at or above the splice; see the index's spallation.untouched_rows_nonzero_in_spliced_groups",
            summary.spliced_rows_untouched_nonzero
        );
    }
}

pub(super) fn build_damage(args: &[String]) {
    if args.len() < 2 {
        die("build-damage needs EVALUATION_DIR OUT.json", 2);
    }
    let input = &args[0];
    let output = &args[1];
    reject_dash_output("OUT.json", output, "its summary is printed there");
    // --displacement-energy EL=eV may repeat (one per element), so it is peeled off before the
    // single-valued option parser, which rejects duplicates.
    let mut displacement_energies = BTreeMap::new();
    let mut remaining: Vec<String> = Vec::new();
    let mut rest = args[2..].iter();
    while let Some(arg) = rest.next() {
        if arg == "--displacement-energy" {
            let value = rest
                .next()
                .unwrap_or_else(|| die(crate::flags::missing_value("--displacement-energy"), 2));
            let (symbol, energy) = value.split_once('=').unwrap_or_else(|| {
                die(
                    format!("--displacement-energy expects EL=eV, got '{value}'"),
                    2,
                )
            });
            let energy: f64 = energy.parse().unwrap_or_else(|_| {
                die(
                    format!("invalid displacement energy '{energy}' for {symbol}"),
                    2,
                )
            });
            if !(energy.is_finite() && energy > 0.0) {
                die(
                    format!("displacement energy for {symbol} must be positive and finite"),
                    2,
                );
            }
            if displacement_energies
                .insert(symbol.to_owned(), energy)
                .is_some()
            {
                die(format!("duplicate --displacement-energy for {symbol}"), 2);
            }
        } else {
            remaining.push(arg.clone());
        }
    }
    let options = valued_options(&remaining);
    reject_unknown(
        &options,
        &[
            "--projectile",
            "--groups",
            "--temperature-K",
            "--cache",
            "--method",
            "--capture-photons",
            "--continuum-recoil",
            "--grid-density",
            "--continue-on-error",
        ],
    );
    let kinematic = match options.get("--method").copied().unwrap_or("default") {
        "default" => false,
        "kinematic" => true,
        other => die(
            format!("unknown damage method '{other}'; expected default or kinematic"),
            2,
        ),
    };
    if !kinematic
        && (!displacement_energies.is_empty()
            || options.contains_key("--capture-photons")
            || options.contains_key("--continuum-recoil")
            || options.contains_key("--grid-density")
            || options.contains_key("--continue-on-error"))
    {
        die(
            "--displacement-energy, --capture-photons, --continuum-recoil, --grid-density and --continue-on-error need --method kinematic",
            2,
        );
    }
    let projectile_value = options.get("--projectile").copied().unwrap_or("auto");
    let requested_projectile = if projectile_value == "auto" {
        None
    } else {
        Some(Projectile::parse(projectile_value).unwrap_or_else(|error| die(error, 2)))
    };
    let detected_projectile = requested_projectile.unwrap_or_else(|| {
        builder::inspect_projectile(input).unwrap_or_else(|error| die(error, 2))
    });
    let groups = match options.get("--groups").copied() {
        Some(spec) => GroupStructure::resolve(spec),
        None if detected_projectile == Projectile::Neutron => GroupStructure::fispact_709(),
        None => GroupStructure::fispact_162(),
    }
    .unwrap_or_else(|error| die(error, 2));
    if kinematic {
        // The kinematic build reconstructs resonances at 0 K, so 0 K is its default.
        let kinematic_options = actinv_data::damage_kinematic::KinematicOptions {
            projectile: requested_projectile,
            groups,
            temperature_K: parsed_option(&options, "--temperature-K").unwrap_or(0.0),
            cache: options.get("--cache").map(std::path::PathBuf::from),
            displacement_energy_eV: displacement_energies,
            default_displacement_energy_eV:
                actinv_data::damage_kinematic::OTHERWISE_DISPLACEMENT_ENERGY_EV,
            capture_photons: actinv_data::damage_kinematic::CapturePhotons::parse(
                options
                    .get("--capture-photons")
                    .copied()
                    .unwrap_or("evaluated"),
            )
            .unwrap_or_else(|error| die(error, 2)),
            continuum_recoil: actinv_data::damage_kinematic::ContinuumRecoil::parse(
                options
                    .get("--continuum-recoil")
                    .copied()
                    .unwrap_or("kinematic"),
            )
            .unwrap_or_else(|error| die(error, 2)),
            grid_density: parsed_option(&options, "--grid-density").unwrap_or(1.0),
            continue_on_error: parsed_option(&options, "--continue-on-error").unwrap_or(false),
        };
        let summary = actinv_data::damage_kinematic::build_damage_kinematic(
            input,
            output,
            &kinematic_options,
        )
        .unwrap_or_else(|error| die(error, 1));
        // Without --continue-on-error a failure stops the build, so the count is shown only with it and the summary of
        // an ordinary build is unchanged.
        let failed = if kinematic_options.continue_on_error {
            format!("{} failed evaluations, ", summary.failed_evaluations)
        } else {
            String::new()
        };
        println!(
            "{} damage targets, {} evaluations without a covered elastic channel, {}{} cache hits, {} {}, sha256 {}",
            summary.targets,
            summary.uncovered_evaluations,
            failed,
            summary.cache_hits,
            summary.projectile.name(),
            summary.output.display(),
            summary.sha256
        );
        return;
    }
    let default_temperature = if detected_projectile == Projectile::Neutron {
        293.6
    } else {
        0.0
    };
    let build_options = builder::DamageBuildOptions {
        projectile: requested_projectile,
        groups,
        temperature_K: parsed_option(&options, "--temperature-K").unwrap_or(default_temperature),
        cache: options.get("--cache").map(std::path::PathBuf::from),
    };
    let summary =
        builder::build_damage(input, output, &build_options).unwrap_or_else(|error| die(error, 1));
    println!(
        "{} damage targets, {} evaluations without MT=444, {} cache hits, {} {}, sha256 {}",
        summary.targets,
        summary.uncovered_evaluations,
        summary.cache_hits,
        summary.projectile.name(),
        summary.output.display(),
        summary.sha256
    );
}

pub(super) fn build_shielding(args: &[String]) {
    if args.len() < 2 {
        die("build-shielding needs EVALUATION_DIR OUT.json", 2);
    }
    let input = &args[0];
    let output = &args[1];
    reject_dash_output("OUT.json", output, "its summary is printed there");
    let options = valued_options(&args[2..]);
    reject_unknown(
        &options,
        &[
            "--projectile",
            "--groups",
            "--cache",
            "--profile",
            "--workers",
        ],
    );
    let profile = NormalizeProfile::parse(options.get("--profile").copied().unwrap_or("none"))
        .unwrap_or_else(|error| die(error, 2));
    let projectile_value = options.get("--projectile").copied().unwrap_or("auto");
    let requested_projectile = if projectile_value == "auto" {
        None
    } else {
        Some(Projectile::parse(projectile_value).unwrap_or_else(|error| die(error, 2)))
    };
    let detected_projectile = requested_projectile.unwrap_or_else(|| {
        builder::inspect_projectile(input).unwrap_or_else(|error| die(error, 2))
    });
    let groups = match options.get("--groups").copied() {
        Some(spec) => GroupStructure::resolve(spec),
        None if detected_projectile == Projectile::Neutron => GroupStructure::fispact_709(),
        None => GroupStructure::fispact_162(),
    }
    .unwrap_or_else(|error| die(error, 2));
    let build_options = builder::ShieldingBuildOptions {
        projectile: requested_projectile,
        groups,
        cache: options.get("--cache").map(std::path::PathBuf::from),
        normalize_profile: profile,
        workers: parsed_option(&options, "--workers").unwrap_or(1),
    };
    let summary = builder::build_shielding(input, output, &build_options)
        .unwrap_or_else(|error| die(error, 1));
    println!(
        "{} shielding targets, {} evaluations without resonance ranges, {} cache hits, {} {}, sha256 {}",
        summary.targets,
        summary.uncovered_evaluations,
        summary.cache_hits,
        summary.projectile.name(),
        summary.output.display(),
        summary.sha256
    );
}

pub(super) fn build_covariance(args: &[String]) {
    if args.len() < 3 {
        die(
            "build-covariance needs INPUT ACTIVATION.npz OUTPUT.cov.npz",
            2,
        );
    }
    let input = &args[0];
    let activation = &args[1];
    let output = &args[2];
    reject_dash_output("OUTPUT.cov.npz", output, "the sidecar is a binary archive");
    let options = valued_options(&args[3..]);
    reject_unknown(
        &options,
        &["--workers", "--cache", "--mf33-from", "--mf32-capture"],
    );
    let build_options = CovarianceBuildOptions {
        workers: parsed_option(&options, "--workers").unwrap_or(1),
        cache: options.get("--cache").map(std::path::PathBuf::from),
        mf33_from: options.get("--mf33-from").map(std::path::PathBuf::from),
        mf32_capture: options.get("--mf32-capture").map(std::path::PathBuf::from),
    };
    let summary = build_covariance_sidecar(input, activation, output, &build_options)
        .unwrap_or_else(|error| die(error, 1));
    let mf32 = if build_options.mf32_capture.is_some() {
        format!(", {} MF=32 capture blocks", summary.mf32_appended)
    } else {
        String::new()
    };
    println!(
        "{} targets, {} MF=33 sections, {} components, {} cache hits, {} files with MF=33{mf32}, sha256 {}",
        summary.targets,
        summary.sections,
        summary.components,
        summary.cache_hits,
        summary.files_with_mf33,
        summary.sha256_npz
    );
    eprintln!("sidecar -> {}", summary.output.display());
    eprintln!("index -> {}", summary.index.display());
}

/// The leading words of `args` (the tapes) and the options after them.
fn split_tapes(args: &[String]) -> (&[String], &[String]) {
    let end = args
        .iter()
        .position(|arg| arg.starts_with("--"))
        .unwrap_or(args.len());
    args.split_at(end)
}

pub(super) fn build_pointwise(args: &[String]) {
    if args.len() < 3 {
        die(
            "build-pointwise needs LIBRARY.npz OUT_DIR TAPE [TAPE ...]",
            2,
        );
    }
    let library = &args[0];
    let out_dir = &args[1];
    reject_dash_output("OUT_DIR", out_dir, "it names a directory");
    let (tapes, rest) = split_tapes(&args[2..]);
    if tapes.is_empty() {
        die("build-pointwise needs at least one TAPE after OUT_DIR", 2);
    }
    let options = valued_options(rest);
    reject_unknown(&options, &["--profile", "--temperature-K", "--format"]);
    let profile = NormalizeProfile::parse(options.get("--profile").copied().unwrap_or("none"))
        .unwrap_or_else(|error| die(error, 2));
    let format = match options.get("--format").copied().unwrap_or("npz") {
        "npz" => actinv_core::pointwise_build::PointwiseFormat::Npz,
        "json" => actinv_core::pointwise_build::PointwiseFormat::Json,
        other => die(format!("--format must be npz or json, got {other:?}"), 2),
    };
    let temperature_k: f64 = parsed_option(&options, "--temperature-K").unwrap_or(293.6);
    if !temperature_k.is_finite() || temperature_k <= 0.0 {
        die("--temperature-K must be positive", 2);
    }
    let structure = actinv_data::library::read_npz_structure(library)
        .unwrap_or_else(|error| die(format!("cannot read library {library}: {error}"), 1));
    let library_sha =
        crate::sha256_file(std::path::Path::new(library)).unwrap_or_else(|error| die(error, 1));
    let file_name = |path: &str| {
        std::path::Path::new(path).file_name().map_or_else(
            || path.to_owned(),
            |name| name.to_string_lossy().into_owned(),
        )
    };
    let mut built: Vec<(String, Vec<u8>)> = Vec::new();
    for tape in tapes {
        let started = std::time::Instant::now();
        let sha =
            crate::sha256_file(std::path::Path::new(tape)).unwrap_or_else(|error| die(error, 1));
        let text = std::fs::read_to_string(tape).unwrap_or_else(|error| {
            die(format!("cannot read tape {tape}: {}", io_reason(&error)), 1)
        });
        let source = serde_json::json!({
            "tool": "actinv build-pointwise",
            "version": env!("CARGO_PKG_VERSION"),
            "tape": {"file": file_name(tape), "sha256": sha},
            "profile": profile.name(),
            "library": {"file": file_name(library), "sha256": library_sha},
        });
        let tables = actinv_core::pointwise_build::build_pointwise_tables(
            "tape",
            tape,
            &text,
            &actinv_core::pointwise_build::PointwiseBuild {
                profile,
                boundaries_ev: &structure.bounds,
                temperature_K: temperature_k,
                source: &source,
                format,
            },
        )
        .unwrap_or_else(|error| die(error, 1));
        let seconds = started.elapsed().as_secs_f64();
        for table in tables {
            eprintln!(
                "{}: {} points, {seconds:.1} s (tape {tape})",
                table.nuclide, table.points
            );
            if built.iter().any(|(nuclide, _)| *nuclide == table.nuclide) {
                die(
                    format!(
                        "tape {tape}: {} is already built from an earlier tape",
                        table.nuclide
                    ),
                    1,
                );
            }
            built.push((table.nuclide, table.bytes));
        }
    }
    std::fs::create_dir_all(out_dir)
        .unwrap_or_else(|error| die(format!("cannot create {out_dir}: {}", io_reason(&error)), 1));
    for (nuclide, bytes) in &built {
        let path = std::path::Path::new(out_dir).join(format!("{nuclide}.{}", format.extension()));
        std::fs::write(&path, bytes).unwrap_or_else(|error| {
            die(
                format!("cannot write {}: {}", path.display(), io_reason(&error)),
                1,
            )
        });
    }
    eprintln!("{} tables -> {out_dir}", built.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn tapes_are_the_words_before_the_first_option() {
        let args = strings(&["a.endf", "b.endf", "--profile", "endfb8"]);
        let (tapes, rest) = split_tapes(&args);
        assert_eq!(tapes, &args[..2]);
        assert_eq!(rest, &args[2..]);
        let args = strings(&["a.endf"]);
        let (tapes, rest) = split_tapes(&args);
        assert_eq!((tapes.len(), rest.len()), (1, 0));
        let args = strings(&["--profile", "none"]);
        assert!(split_tapes(&args).0.is_empty());
    }

    #[test]
    fn a_mistyped_option_is_suggested() {
        let allowed = ["--profile", "--temperature-K", "--format"];
        assert_eq!(
            crate::flags::unknown_option("--profil", &allowed),
            "unknown option --profil; did you mean --profile?"
        );
    }
}
