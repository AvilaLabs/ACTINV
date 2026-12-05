//! Tests for the importer: lexer, keyword table, per-keyword handlers and whole-deck conversions.

use super::*;
use crate::spec::parse_duration;

fn flux709() -> LoadedFlux {
    LoadedFlux {
        path: "fluxes".into(),
        values: (0..709)
            .map(|group| if group >= 400 { 1.0e6 } else { 0.0 })
            .collect(),
        wall_loading_mw_m2: 1.0,
        title: "test spectrum".into(),
    }
}

fn context() -> ImportContext {
    ImportContext {
        flux: Some(flux709()),
        library: Some("library.npz".into()),
        decay: Some("decay.endf".into()),
        covariance: None,
        ..ImportContext::default()
    }
}

fn entries(conversion: &Conversion) -> &Vec<Value> {
    conversion.report["entries"].as_array().unwrap()
}

fn entry_status(conversion: &Conversion, keyword: &str) -> Vec<String> {
    entries(conversion)
        .iter()
        .filter(|entry| entry["keyword"] == keyword)
        .map(|entry| entry["status"].as_str().unwrap().to_string())
        .collect()
}

fn seconds(step: &Value) -> f64 {
    parse_duration(step["dt"].as_str().unwrap()).unwrap()
}

const FNS_FE: &str = "CLOBBER
GETXS 0
GETDECAY 0
FISPACT
* FNS 5 Min Fe
DENSITY 7.875
TOLER 0 1e1 2e-8
MASS 1.0E-3 1
FE 100.0
MIND 1.E3
HALF
HAZA
GRAPH 5 2 1 1 2 3 4 5
NUCGRAPH 1 0.01 1 2
FLUX 1.116E+10
ATOMS
TIME 5.0 MINS
ATOMS
FLUX 0.
NOSTABLE
ZERO
TIME 66  ATOMS
TIME 16  ATOMS
END
* END
/*
";

#[test]
fn lexer_strips_comments_and_keeps_star_lines() {
    let lexed = lex("FLUX 1 << inline >> ATOMS\n<< multi\nline * >> TIME 5 MINS\n* a title << not a comment\nEND\n");
    assert!(lexed.error.is_none());
    let words: Vec<(&str, bool)> = lexed
        .tokens
        .iter()
        .map(|token| (token.text.as_str(), token.star))
        .collect();
    assert_eq!(
        words,
        vec![
            ("FLUX", false),
            ("1", false),
            ("ATOMS", false),
            ("TIME", false),
            ("5", false),
            ("MINS", false),
            ("a title << not a comment", true),
            ("END", false),
        ]
    );
    assert_eq!(lexed.tokens[3].line, 3);
}

#[test]
fn lexer_reports_an_unterminated_comment() {
    let lexed = lex("FLUX 1\n<< never closed\nTIME 5");
    assert_eq!(lexed.tokens.len(), 2);
    assert!(lexed.error.unwrap().contains("line 2"));
}

#[test]
fn numbers_follow_fortran_conventions() {
    assert_eq!(parse_number("1.0E-3"), Some(1.0e-3));
    assert_eq!(parse_number("1.E3"), Some(1000.0));
    assert_eq!(parse_number("2D5"), Some(2.0e5));
    assert_eq!(parse_number("0."), Some(0.0));
    assert_eq!(parse_number("1.0+10"), Some(1.0e10));
    assert_eq!(parse_number("ATOMS"), None);
    assert_eq!(parse_number("inf"), None);
    assert_eq!(parse_number("Fe56"), None);
}

#[test]
fn keywords_resolve_by_leading_characters() {
    assert_eq!(resolve_keyword("haza").unwrap().0, "HAZARDS");
    assert_eq!(resolve_keyword("UNCERT").unwrap().0, "UNCERTAINTY");
    assert_eq!(resolve_keyword("TOLER").unwrap().0, "TOLERANCE");
    assert_eq!(resolve_keyword("PATH").unwrap().0, "PATH");
    assert_eq!(resolve_keyword("PATHRESET").unwrap().0, "PATHRESET");
    assert_eq!(resolve_keyword("END").unwrap().0, "END");
    assert!(resolve_keyword("FROBNICATE").is_none());
    assert!(resolve_keyword("FE").is_none());
    assert!(resolve_keyword("Ti46").is_none());
    assert_eq!(time_unit("HOURS"), Some("h"));
    assert_eq!(time_unit("mins"), Some("min"));
    assert_eq!(time_unit("MIND"), None);
}

#[test]
fn every_keyword_has_a_handler_or_a_disposition() {
    for (name, _) in KEYWORDS {
        assert!(
            HANDLED.contains(name) || simple_disposition(name).is_some(),
            "{name} has no disposition"
        );
    }
}

#[test]
fn fns_deck_converts_to_a_valid_spec() {
    let conversion = convert(FNS_FE, &context()).unwrap();
    let spec = &conversion.spec;
    assert_eq!(spec["spec"], "actinv-spec-1");
    assert_eq!(spec["title"], "FNS 5 Min Fe");
    assert_eq!(spec["material"]["mass_g"], 1.0);
    assert_eq!(spec["material"]["basis"], "wt_percent");
    assert_eq!(spec["material"]["composition"]["Fe"], 100.0);
    assert_eq!(spec["spectrum"]["structure"], "fispact-709");
    assert_eq!(spec["spectrum"]["descending"], true);
    assert_eq!(spec["spectrum"]["total"], 1.116e10);
    let schedule = spec["schedule"].as_array().unwrap();
    assert_eq!(schedule.len(), 3);
    assert_eq!(seconds(&schedule[0]), 300.0);
    assert_eq!(schedule[0]["flux"], 1.0);
    assert_eq!(seconds(&schedule[1]), 66.0);
    assert_eq!(schedule[1]["flux"], 0.0);
    assert_eq!(spec["summary"]["min_atoms"], 1000.0);
    assert_eq!(spec["summary"]["include_stable"], false);
    assert!(spec["summary"].get("dominant_top").is_none());
    assert_eq!(conversion.counts.unsupported, 0);
    assert_eq!(entry_status(&conversion, "HAZARDS"), vec!["noted"]);
    assert_eq!(entry_status(&conversion, "MASS"), vec!["mapped"]);
    assert_eq!(entry_status(&conversion, "NOSTABLE"), vec!["approximated"]);
    assert_eq!(conversion.report["steps"], 3);
    assert_eq!(conversion.report["schedule_map"][0]["kind"], "irradiation");
    assert_eq!(conversion.report["schedule_map"][1]["kind"], "cooling");
}

#[test]
fn comments_may_sit_anywhere_in_a_deck() {
    let deck = "<< -----initial----- >>
FISPACT
* title << kept as text
MASS 1E-3 << one element >> 1 FE 100 << iron >>
<< multi-line
   comment with FLUX 9e99 inside >>
FLUX 1E10 TIME 10 SECS ATOMS
END
";
    let conversion = convert(deck, &context()).unwrap();
    assert_eq!(conversion.spec["title"], "title << kept as text");
    assert_eq!(conversion.spec["spectrum"]["total"], 1.0e10);
    assert_eq!(conversion.spec["schedule"].as_array().unwrap().len(), 1);
}

#[test]
fn mass_percentages_become_a_weight_percent_composition() {
    let deck = "FISPACT
* inconel
MASS 2.0E-3 4
 NI 70.00
 MN  0.39
 fe  7.82
 CR 15.97
FLUX 1E10
TIME 1 HOURS ATOMS
END
";
    let conversion = convert(deck, &context()).unwrap();
    let material = &conversion.spec["material"];
    assert_eq!(material["mass_g"], 2.0);
    let composition = material["composition"].as_object().unwrap();
    assert_eq!(composition["Ni"], 70.0);
    assert_eq!(composition["Mn"], 0.39);
    assert_eq!(composition["Fe"], 7.82);
    assert_eq!(composition["Cr"], 15.97);
    // percentages that do not total 100 are said so, not rescaled
    let mass_entry = entries(&conversion)
        .iter()
        .find(|entry| entry["keyword"] == "MASS")
        .unwrap();
    assert!(mass_entry["detail"].as_str().unwrap().contains("not 100"));
}

#[test]
fn mass_rejects_a_nuclide_and_an_unknown_element() {
    let nuclide = "FISPACT\n* t\nMASS 1E-3 1\n Fe56 100\nFLUX 1E10\nTIME 1 ATOMS\nEND\n";
    assert!(convert(nuclide, &context())
        .err()
        .unwrap()
        .contains("use FUEL"));
    let unknown = "FISPACT\n* t\nMASS 1E-3 1\n Qq 100\nFLUX 1E10\nTIME 1 ATOMS\nEND\n";
    assert!(convert(unknown, &context()).is_err());
    let short = "FISPACT\n* t\nMASS 1E-3 2\n Fe 100\n";
    assert!(convert(short, &context()).is_err());
}

#[test]
fn time_units_convert_to_seconds() {
    let deck = "FISPACT
* units
MASS 1E-3 1
 FE 100
FLUX 1E10
TIME 90 ATOMS
TIME 2 MINS ATOMS
TIME 3 HOURS ATOMS
TIME 4 DAYS ATOMS
TIME 5 YEARS ATOMS
TIME 1.5 SECS ATOMS
END
";
    let conversion = convert(deck, &context()).unwrap();
    let schedule = conversion.spec["schedule"].as_array().unwrap();
    let expected = [
        90.0,
        120.0,
        10_800.0,
        345_600.0,
        5.0 * 365.25 * 86_400.0,
        1.5,
    ];
    assert_eq!(schedule.len(), expected.len());
    for (step, want) in schedule.iter().zip(expected) {
        assert!((seconds(step) - want).abs() < 1e-9 * want, "{step}");
    }
}

#[test]
fn flux_zero_and_zero_keyword_make_cooling_steps() {
    let deck = "FISPACT
* cooling
MASS 1E-3 1
 FE 100
FLUX 2E10
TIME 1 HOURS ATOMS
FLUX 1E10
TIME 1 HOURS ATOMS
FLUX 0
TIME 1 DAYS ATOMS
FLUX 2E10
TIME 1 HOURS ATOMS
ZERO
TIME 1 DAYS ATOMS
END
";
    let conversion = convert(deck, &context()).unwrap();
    let schedule = conversion.spec["schedule"].as_array().unwrap();
    let multipliers: Vec<f64> = schedule
        .iter()
        .map(|step| step["flux"].as_f64().unwrap())
        .collect();
    // total = first positive FLUX (2E10); later fluxes are multipliers on it
    assert_eq!(multipliers, vec![1.0, 0.5, 0.0, 1.0, 0.0]);
    let kinds: Vec<&str> = conversion.report["schedule_map"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| step["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        vec![
            "irradiation",
            "irradiation",
            "cooling",
            "irradiation",
            "cooling"
        ]
    );
}

#[test]
fn pulse_loops_expand_and_report_once() {
    let deck = "FISPACT
* pulses
MASS 1E-3 1
 FE 100
PULSE 3
 FLUX 0.0
 TIME 1.0 HOURS SPECTRUM
 FLUX 1.0E15
 TIME 1.0 HOURS SPECTRUM
ENDPULSE
FLUX 0.0
TIME 1.0 HOURS SPECTRUM
FLUX 1.0E15
TIME 1.0 HOURS ATOMS
END
";
    let conversion = convert(deck, &context()).unwrap();
    let schedule = conversion.spec["schedule"].as_array().unwrap();
    let multipliers: Vec<f64> = schedule
        .iter()
        .map(|step| step["flux"].as_f64().unwrap())
        .collect();
    assert_eq!(multipliers, vec![0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0]);
    // the loop body is reported once, not three times
    assert_eq!(entry_status(&conversion, "FLUX").len(), 4);
    assert_eq!(entry_status(&conversion, "PULSE"), vec!["mapped"]);
    let outputs: Vec<&str> = conversion.report["schedule_map"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| step["output"].as_str().unwrap())
        .collect();
    assert_eq!(outputs[0], "spectrum");
    assert_eq!(outputs[7], "atoms");
}

#[test]
fn nested_pulses_multiply_and_unclosed_ones_fail() {
    let nested = "FISPACT
* nested
MASS 1E-3 1
 FE 100
FLUX 1E10
PULSE 2
 PULSE 3
  TIME 1 SECS STEP
 ENDPULSE
 TIME 1 HOURS STEP
ENDPULSE
END
";
    let conversion = convert(nested, &context()).unwrap();
    assert_eq!(conversion.spec["schedule"].as_array().unwrap().len(), 8);
    let open = "FISPACT\n* t\nMASS 1E-3 1\n FE 100\nPULSE 2\n FLUX 1E10\n TIME 1 ATOMS\nEND\n";
    assert!(convert(open, &context())
        .err()
        .unwrap()
        .contains("ENDPULSE"));
    let stray = "FISPACT\n* t\nENDPULSE\nEND\n";
    assert!(convert(stray, &context())
        .err()
        .unwrap()
        .contains("without"));
}

#[test]
fn unknown_and_unsupported_keywords_appear_in_the_report() {
    let deck = "FISPACT
* odd
MASS 1E-3 1
 FE 100
FROBNICATE 1 2 3
SSFGEOMETRY 1 0.5
IRON
FLUX 1E10
TIME 1 HOURS ATOMS
END
";
    let conversion = convert(deck, &context()).unwrap();
    assert_eq!(entry_status(&conversion, "FROBNICATE"), vec!["unsupported"]);
    assert_eq!(
        entry_status(&conversion, "SSFGEOMETRY"),
        vec!["unsupported"]
    );
    assert_eq!(entry_status(&conversion, "IRON"), vec!["unsupported"]);
    assert_eq!(conversion.counts.unsupported, 3);
    assert_eq!(
        conversion.unsupported,
        vec![
            ("FROBNICATE".to_string(), 5),
            ("SSFGEOMETRY".to_string(), 6),
            ("IRON".to_string(), 7)
        ]
    );
    // the numbers were arguments of SSFGEOMETRY, not keywords of their own
    assert!(entry_status(&conversion, "1").is_empty());
    let frob = entries(&conversion)
        .iter()
        .find(|entry| entry["keyword"] == "FROBNICATE")
        .unwrap();
    assert_eq!(frob["line"], 5);
    assert_eq!(frob["args"], "1 2 3");
}

#[test]
fn fuel_becomes_atoms_per_gram() {
    let deck = "FISPACT
* lithium
DENSITY 0.5
FUEL 2
 Li6 8.5E24
 TE129N 0.0
FLUX 1E10
TIME 1 HOURS ATOMS
END
";
    // TE129N is the second isomer; mixing elements is fine as these are distinct elements
    let conversion = convert(deck, &context()).unwrap();
    let material = &conversion.spec["material"];
    assert_eq!(material["basis"], "atoms_per_g");
    let composition = material["composition"].as_object().unwrap();
    assert!(composition.contains_key("Te129m2"));
    let mass_g = material["mass_g"].as_f64().unwrap();
    assert!((mass_g - 8.5e24 * 6.0 / NA).abs() < 1e-9 * mass_g);
    let atoms = composition["Li6"].as_f64().unwrap() * mass_g;
    assert!((atoms - 8.5e24).abs() < 1e-9 * 8.5e24);
    assert_eq!(entry_status(&conversion, "FUEL"), vec!["approximated"]);
}

#[test]
fn material_is_required_and_defined_once() {
    let none = "FISPACT\n* t\nFLUX 1E10\nTIME 1 ATOMS\nEND\n";
    assert!(convert(none, &context())
        .err()
        .unwrap()
        .contains("MASS or FUEL"));
    let twice =
        "FISPACT\n* t\nMASS 1E-3 1\n FE 100\nFUEL 1\n Li6 1E20\nFLUX 1E10\nTIME 1 ATOMS\nEND\n";
    assert!(convert(twice, &context()).err().unwrap().contains("once"));
}

#[test]
fn an_irradiating_deck_without_a_flux_file_is_refused() {
    let deck = "FISPACT\n* t\nMASS 1E-3 1\n FE 100\nFLUX 1E10\nTIME 1 HOURS ATOMS\nEND\n";
    let ctx = ImportContext {
        flux: None,
        ..context()
    };
    let error = convert(deck, &ctx).err().unwrap();
    assert!(error.contains("--fluxes"), "{error}");
}

#[test]
fn getxs_group_count_must_match_the_flux_file() {
    let deck =
        "GETXS 1 162\nFISPACT\n* t\nMASS 1E-3 1\n FE 100\nFLUX 1E10\nTIME 1 HOURS ATOMS\nEND\n";
    let error = convert(deck, &context()).err().unwrap();
    assert!(error.contains("162"), "{error}");
}

#[test]
fn uncertainty_follows_the_covariance_source() {
    let deck = "FISPACT
* u
MASS 1E-3 1
 FE 100
UNCERT 2
FLUX 1E10
TIME 1 HOURS ATOMS
END
";
    // a custom library with no covariance cannot carry an uncertainty block
    let conversion = convert(deck, &context()).unwrap();
    assert!(conversion.spec.get("uncertainty").is_none());
    assert_eq!(
        entry_status(&conversion, "UNCERTAINTY"),
        vec!["unsupported"]
    );
    // an explicit sidecar maps it
    let mut ctx = context();
    ctx.covariance = Some(CovarianceRef {
        path: "cov.npz".into(),
        sha256: "ab".repeat(32),
    });
    let conversion = convert(deck, &ctx).unwrap();
    assert_eq!(
        conversion.spec["uncertainty"]["covariance"]["path"],
        "cov.npz"
    );
    assert_eq!(entry_status(&conversion, "UNCERTAINTY"), vec!["mapped"]);
    // NOERROR wins
    let silenced = deck.replace("FISPACT", "NOERROR\nFISPACT");
    let conversion = convert(&silenced, &ctx).unwrap();
    assert!(conversion.spec.get("uncertainty").is_none());
    assert_eq!(entry_status(&conversion, "UNCERTAINTY"), vec!["noted"]);
}

#[test]
fn default_library_uses_catalog_references_and_the_catalog_covariance() {
    let deck = "FISPACT\n* d\nMASS 1E-3 1\n FE 100\nUNCERT 1\nFLUX 1E10\nTIME 1 HOURS ATOMS\nEND\n";
    let ctx = ImportContext {
        library: None,
        decay: None,
        ..context()
    };
    let conversion = convert(deck, &ctx).unwrap();
    assert_eq!(
        conversion.spec["library"]["path"],
        "catalog:tendl-2025-neutron-709g"
    );
    assert_eq!(
        conversion.spec["decay"]["primary"],
        "catalog:endfb-viii-0-decay"
    );
    assert_eq!(
        conversion.spec["decay"]["fallback"],
        "catalog:jeff-3-3-decay"
    );
    assert_eq!(
        conversion.spec["uncertainty"]["covariance"]["path"],
        "catalog:tendl-2025-irdff-ii-neutron-709g-covariance"
    );
    assert_eq!(
        entry_status(&conversion, "UNCERTAINTY"),
        vec!["approximated"]
    );
}

#[test]
fn charged_particle_projectiles_select_the_162_group_structure() {
    let deck =
        "PROJECTILE 3\nFISPACT\n* p\nMASS 1E-3 1\n FE 100\nFLUX 1E10\nTIME 1 HOURS ATOMS\nEND\n";
    let ctx = ImportContext {
        flux: Some(LoadedFlux {
            values: vec![1.0; 162],
            ..flux709()
        }),
        ..context()
    };
    let conversion = convert(deck, &ctx).unwrap();
    assert_eq!(conversion.spec["projectile"], "proton");
    assert_eq!(conversion.spec["spectrum"]["structure"], "fispact-162");
    assert_eq!(conversion.spec["options"]["temperature_K"], 0.0);
    // PROJECTILE 6 and 7 map to triton and helion (P128) on the same 162-group grid.
    for (code, name) in [("6", "triton"), ("7", "helion")] {
        let charged = deck.replace("PROJECTILE 3", &format!("PROJECTILE {code}"));
        let conversion = convert(&charged, &ctx).ok().unwrap();
        assert_eq!(conversion.spec["projectile"], name);
        assert_eq!(conversion.spec["spectrum"]["structure"], "fispact-162");
    }
    let unknown = deck.replace("PROJECTILE 3", "PROJECTILE 8");
    let error = convert(&unknown, &ctx).err().unwrap();
    assert!(error.contains("PROJECTILE 8"), "{error}");
}

#[test]
fn summary_block_carries_mind_nostable_and_sortdominant() {
    let deck = "FISPACT
* s
MIND 1E5
NOSTABLE
SORTDOMINANT 30 10
MASS 1E-3 1
 FE 100
FLUX 1E10
TIME 1 HOURS ATOMS
END
";
    let conversion = convert(deck, &context()).unwrap();
    assert_eq!(conversion.spec["summary"]["min_atoms"], 1.0e5);
    assert_eq!(conversion.spec["summary"]["include_stable"], false);
    assert_eq!(conversion.spec["summary"]["dominant_top"], 10);
    assert_eq!(entry_status(&conversion, "NOSTABLE"), vec!["mapped"]);
    assert_eq!(
        entry_status(&conversion, "SORTDOMINANT"),
        vec!["approximated"]
    );
    let plain = "FISPACT\n* s\nMASS 1E-3 1\n FE 100\nFLUX 1E10\nTIME 1 HOURS ATOMS\nEND\n";
    assert!(convert(plain, &context())
        .unwrap()
        .spec
        .get("summary")
        .is_none());
}

#[test]
fn a_time_without_an_output_keyword_never_runs() {
    let deck = "FISPACT
* t
MASS 1E-3 1
 FE 100
FLUX 1E10
TIME 1 HOURS
TIME 2 HOURS ATOMS
TIME 3 HOURS
END
";
    let conversion = convert(deck, &context()).unwrap();
    let schedule = conversion.spec["schedule"].as_array().unwrap();
    assert_eq!(schedule.len(), 1);
    assert_eq!(seconds(&schedule[0]), 7200.0);
    let time = entries(&conversion)
        .iter()
        .find(|entry| entry["keyword"] == "TIME" && entry["line"] == 7)
        .unwrap();
    assert!(time["detail"].as_str().unwrap().contains("replaces"));
}

#[test]
fn files_file_and_flux_file_parsing() {
    let files = "# comment\nxs_endf  /data/gxs-709\n\nFLUXES my_fluxes\narb_flux spectra\n";
    assert_eq!(
        parse_files_file(files),
        vec![
            ("xs_endf".to_string(), "/data/gxs-709".to_string()),
            ("fluxes".to_string(), "my_fluxes".to_string()),
            ("arb_flux".to_string(), "spectra".to_string()),
        ]
    );
    // 7 values, a wall loading and a title: the last group-value line holds a single word
    let fluxes =
        " 1.0 2.0 3.0\n 4.0 5.0 6.0\n 7.0\n 1.000\nPosition #2 Normalization Factor 5.634e+11\n";
    assert_eq!(infer_group_count(fluxes).unwrap(), 7);
    assert!(infer_group_count("1.0 x\ntitle\n").is_err());
    assert!(infer_group_count("title only\n").is_err());
}

#[test]
fn flux_text_loads_without_a_file() {
    let fluxes = " 1.0 2.0 3.0\n 0.5\nPosition #2\n";
    let loaded = load_flux_text("picked.fluxes", fluxes).unwrap();
    assert_eq!(loaded.path, "picked.fluxes");
    assert_eq!(loaded.values, vec![1.0, 2.0, 3.0]);
    assert_eq!(loaded.wall_loading_mw_m2, 0.5);
    assert_eq!(loaded.title, "Position #2");
    let error = load_flux_text("picked.fluxes", "1.0 x\ntitle\n").unwrap_err();
    assert!(
        error.starts_with("picked.fluxes: non-numeric word 'x'"),
        "{error}"
    );
    // the loaded spectrum reaches the conversion with no file access
    let ctx = ImportContext {
        flux: Some(loaded),
        library: Some("library.npz".into()),
        decay: Some("decay.endf".into()),
        covariance: None,
        ..ImportContext::default()
    };
    let error = convert(&deck_with("FLUX 1E10\nTIME 1 HOURS ATOMS"), &ctx)
        .err()
        .unwrap();
    assert!(error.starts_with("picked.fluxes has 3 groups"), "{error}");
}

/// A one-element deck around `body`: the keywords between the material and `END`. `body`
/// starts on line 5.
fn deck_with(body: &str) -> String {
    format!("FISPACT\n* t\nMASS 1E-3 1\n FE 100\n{body}\nEND\n")
}

fn entry_detail(conversion: &Conversion, keyword: &str) -> String {
    entries(conversion)
        .iter()
        .find(|entry| entry["keyword"] == keyword)
        .map(|entry| entry["detail"].as_str().unwrap().to_string())
        .unwrap_or_default()
}

fn context_with_covariance() -> ImportContext {
    ImportContext {
        covariance: Some(CovarianceRef {
            path: "cov.npz".into(),
            sha256: "ab".repeat(32),
        }),
        ..context()
    }
}

#[test]
fn power_steps_emit_the_target_and_list_the_missing_kerma_table() {
    // POWER p n mt..: p is a power density in W/cc; DENSITY supplies the g/cm3 it needs
    let deck = deck_with(
        "DENSITY 7.874\nPOWER 150.0 1 301\nTIME 1 HOURS ATOMS\nFLUX 0\nTIME 1 DAYS ATOMS",
    );
    let conversion = convert(&deck, &context()).unwrap();
    let schedule = conversion.spec["schedule"].as_array().unwrap();
    assert_eq!(schedule[0]["power_W_cm3"], 150.0);
    assert!(schedule[0].get("flux").is_none() && schedule[0].get("power_W_per_g").is_none());
    assert_eq!(schedule[1]["flux"], 0.0);
    assert_eq!(conversion.spec["material"]["density_g_cm3"], 7.874);
    assert!(conversion.spec.get("kerma").is_none());
    assert!(conversion.spec["spectrum"].get("total").is_none());
    assert_eq!(entry_status(&conversion, "POWER"), vec!["approximated"]);
    assert!(!entry_detail(&conversion, "POWER").contains("MT list"));
    let required = conversion.report["required_additions"].as_array().unwrap();
    assert_eq!(required.len(), 1);
    assert_eq!(required[0]["field"], "kerma");
    assert_eq!(required[0]["line"], 6);
    let map = &conversion.report["schedule_map"];
    assert_eq!(map[0]["kind"], "irradiation");
    assert_eq!(map[0]["power_W_cm3"], 150.0);
    assert_eq!(map[1]["kind"], "cooling");
    // adding the table makes the converted problem valid
    let mut spec = conversion.spec.clone();
    spec["kerma"] = json!({"table": {"path": "k.json", "sha256": "ab".repeat(32)}});
    Spec::from_json(&spec.to_string()).unwrap();
    // without DENSITY the density is a required addition too; an MT list other than 301
    // is named, since ACTINV heats from the table's total kerma
    let bare = convert(
        &deck_with("POWER 150.0 2 301 444\nTIME 1 HOURS ATOMS"),
        &context(),
    )
    .unwrap();
    let required = bare.report["required_additions"].as_array().unwrap();
    let fields: Vec<&str> = required
        .iter()
        .map(|r| r["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, vec!["material.density_g_cm3", "kerma"]);
    assert!(bare.spec["material"].get("density_g_cm3").is_none());
    assert!(entry_detail(&bare, "POWER").contains("301 444"));
    // a deck with no POWER lists nothing
    let plain = convert(&deck_with("FLUX 1E10\nTIME 1 HOURS ATOMS"), &context()).unwrap();
    assert!(plain.report["required_additions"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn power_steps_drop_the_features_the_spec_refuses_beside_them() {
    let deck = deck_with("UNCERT 2\nPATH 1 MN54\nPOWER 150.0\nTIME 1 HOURS ATOMS");
    let conversion = convert(&deck, &context_with_covariance()).unwrap();
    assert!(conversion.spec.get("uncertainty").is_none());
    assert!(conversion.spec.get("pathways").is_none());
    assert_eq!(
        entry_status(&conversion, "UNCERTAINTY"),
        vec!["unsupported"]
    );
    assert_eq!(entry_status(&conversion, "PATH"), vec!["unsupported"]);
    assert!(entry_detail(&conversion, "UNCERTAINTY").contains("power-driven"));
    assert!(entry_detail(&conversion, "PATH").contains("power-driven"));
    // a missing or negative power is reported, not guessed
    let missing = convert(
        &deck_with("POWER\nFLUX 1E10\nTIME 1 HOURS ATOMS"),
        &context(),
    )
    .unwrap();
    assert_eq!(entry_status(&missing, "POWER"), vec!["unsupported"]);
    assert!(missing.report["required_additions"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn wall_steps_scale_the_spectrum_files_own_flux() {
    let deck = deck_with(
        "FLUX 1E10\nTIME 1 HOURS ATOMS\nWALL 2.0\nTIME 1 HOURS ATOMS\nZERO\nTIME 1 DAYS ATOMS",
    );
    let conversion = convert(&deck, &context()).unwrap();
    let sum: f64 = flux709().values.iter().sum();
    let spectrum = &conversion.spec["spectrum"];
    assert_eq!(spectrum["wall_loading_MW_m2"], 1.0);
    // FLUX multipliers are taken against the file's own flux, as WALL's are
    assert_eq!(spectrum["total"], sum);
    let schedule = conversion.spec["schedule"].as_array().unwrap();
    assert_eq!(schedule[0]["flux"], 1.0e10 / sum);
    assert_eq!(schedule[1]["wall_loading_MW_m2"], 2.0);
    assert!(schedule[1].get("flux").is_none());
    assert_eq!(schedule[2]["flux"], 0.0);
    assert_eq!(entry_status(&conversion, "WALL"), vec!["mapped"]);
    assert_eq!(
        conversion.report["schedule_map"][1]["wall_loading_MW_m2"],
        2.0
    );
    // a file with no first-wall loading falls back to the 14 MeV current equivalence
    let ctx = ImportContext {
        flux: Some(LoadedFlux {
            wall_loading_mw_m2: 0.0,
            ..flux709()
        }),
        ..context()
    };
    let fallback = convert(&deck_with("WALL 2.0\nTIME 1 HOURS ATOMS"), &ctx).unwrap();
    assert!(fallback.spec["spectrum"]
        .get("wall_loading_MW_m2")
        .is_none());
    assert_eq!(entry_status(&fallback, "WALL"), vec!["approximated"]);
    assert!(entry_detail(&fallback, "WALL").contains("4.44e13"));
    // WALL 0 is cooling
    let cooling = convert(
        &deck_with("FLUX 1E10\nTIME 1 HOURS ATOMS\nWALL 0\nTIME 1 DAYS ATOMS"),
        &context(),
    )
    .unwrap();
    assert_eq!(cooling.spec["schedule"][1]["flux"], 0.0);
}

#[test]
fn partition_attaches_to_the_next_step_and_repeats_multiply() {
    let deck = deck_with(
            "FLUX 1E10\nTIME 1 HOURS ATOMS\nFLUX 0\nPARTITION 2\n MN 0.25\n CR 0.5\nPARTITION MN 0.5\nTIME 1 DAYS ATOMS",
        );
    let conversion = convert(&deck, &context()).unwrap();
    let schedule = conversion.spec["schedule"].as_array().unwrap();
    assert!(schedule[0].get("partition").is_none());
    assert_eq!(schedule[1]["partition"], json!({"Cr": 0.5, "Mn": 0.125}));
    assert_eq!(
        entry_status(&conversion, "PARTITION"),
        vec!["mapped", "mapped"]
    );
    // a partition no step follows, an unknown element and a fraction above one are reported
    let trailing = convert(
        &deck_with("FLUX 1E10\nTIME 1 HOURS ATOMS\nPARTITION AR 0.01"),
        &context(),
    )
    .unwrap();
    assert_eq!(entry_status(&trailing, "PARTITION"), vec!["unsupported"]);
    assert!(trailing.spec["schedule"][0].get("partition").is_none());
    for bad in [
        "PARTITION QQ 0.5",
        "PARTITION FE 1.5",
        "PARTITION FE",
        "PARTITION 2 FE 0.5",
    ] {
        let deck = deck_with(&format!("FLUX 1E10\n{bad}\nTIME 1 HOURS ATOMS"));
        let conversion = convert(&deck, &context()).unwrap();
        assert_eq!(
            entry_status(&conversion, "PARTITION"),
            vec!["unsupported"],
            "{bad}"
        );
        assert!(conversion.spec["schedule"][0].get("partition").is_none());
    }
}

#[test]
fn over_blocks_become_named_overrides() {
    let deck = deck_with(
            "OVER FE56\n ACROSS MN56 1.0E-2\n ACROSS FE55 0.5\nOVER MN56\n ALAM 100.0 MINS\n ADLAM 0.1\nFLUX 1E10\nTIME 1 HOURS ATOMS",
        );
    let conversion = convert(&deck, &context()).unwrap();
    let overrides = conversion.spec["overrides"].as_array().unwrap();
    assert_eq!(overrides.len(), 3);
    // Fe56 -> Mn56 is (n,p), Fe56 -> Fe55 is (n,2n)
    assert_eq!(
        overrides[0],
        json!({"nuclide": "Fe56", "kind": "cross_section", "mt": 103, "value": 0.01})
    );
    assert_eq!(
        overrides[1],
        json!({"nuclide": "Fe56", "kind": "cross_section", "mt": 16, "value": 0.5})
    );
    assert_eq!(
        overrides[2],
        json!({"nuclide": "Mn56", "kind": "half_life", "value": 100.0, "units": "min"})
    );
    assert_eq!(
        entry_status(&conversion, "OVER"),
        vec!["approximated", "approximated"]
    );
    assert_eq!(
        entry_status(&conversion, "ACROSS"),
        vec!["approximated", "approximated"]
    );
    assert_eq!(entry_status(&conversion, "ALAM"), vec!["mapped"]);
    // the error-factor sub-keywords are reported, not converted
    assert_eq!(entry_status(&conversion, "ADLAM"), vec!["unsupported"]);
    assert_eq!(conversion.counts.unsupported, 1);
}

#[test]
fn over_reads_the_conderc_fission_deck_form() {
    let deck = "FISPACT\n* t\nFUEL 1\n U235 1.0E+24\nOVER U235\n  ACROSS U236 0.0\nFLUX 1E10\nTIME 1 HOURS ATOMS\nEND\n";
    let conversion = convert(deck, &context()).unwrap();
    assert_eq!(
        conversion.spec["overrides"][0],
        json!({"nuclide": "U235", "kind": "cross_section", "mt": 102, "value": 0.0})
    );
}

#[test]
fn over_reports_what_it_cannot_select() {
    // Mn54 is (n,t) or (n,nd), Mn56m is an isomer, a negative cross section is not one
    let deck = deck_with(
            "OVER FE56\n ACROSS MN54 1.0\n ACROSS MN56M 1.0\n ACROSS FE57 -1.0\n ADCROSS FE57 0.1\n ALAM\nOVER\nFLUX 1E10\nTIME 1 HOURS ATOMS",
        );
    let conversion = convert(&deck, &context()).unwrap();
    assert!(conversion.spec.get("overrides").is_none());
    assert_eq!(
        entry_status(&conversion, "ACROSS"),
        vec!["unsupported", "unsupported", "unsupported"]
    );
    assert_eq!(entry_status(&conversion, "ADCROSS"), vec!["unsupported"]);
    assert_eq!(entry_status(&conversion, "ALAM"), vec!["unsupported"]);
    assert_eq!(
        entry_status(&conversion, "OVER"),
        vec!["unsupported", "unsupported"]
    );
    // a second, different value for one reaction is refused rather than overwritten
    let twice =
        deck_with("OVER FE56\n ACROSS MN56 1.0\n ACROSS MN56 2.0\nFLUX 1E10\nTIME 1 HOURS ATOMS");
    let conversion = convert(&twice, &context()).unwrap();
    assert_eq!(conversion.spec["overrides"].as_array().unwrap().len(), 1);
    assert_eq!(
        entry_status(&conversion, "ACROSS"),
        vec!["approximated", "unsupported"]
    );
    // charged-particle reactions are not selected by this neutron mapping
    let ctx = ImportContext {
        flux: Some(LoadedFlux {
            values: vec![1.0; 162],
            ..flux709()
        }),
        ..context()
    };
    let proton = format!(
        "PROJECTILE 3\n{}",
        deck_with("OVER FE56\n ACROSS CO57 1.0\nFLUX 1E10\nTIME 1 HOURS ATOMS")
    );
    let conversion = convert(&proton, &ctx).unwrap();
    assert!(conversion.spec.get("overrides").is_none());
    assert_eq!(entry_status(&conversion, "ACROSS"), vec!["unsupported"]);
}

#[test]
fn cross_section_overrides_drop_the_uncertainty_block() {
    let deck = deck_with("OVER FE56\n ACROSS MN56 1.0E-2\nUNCERT 2\nFLUX 1E10\nTIME 1 HOURS ATOMS");
    let conversion = convert(&deck, &context_with_covariance()).unwrap();
    assert_eq!(conversion.spec["overrides"].as_array().unwrap().len(), 1);
    assert!(conversion.spec.get("uncertainty").is_none());
    assert_eq!(
        entry_status(&conversion, "UNCERTAINTY"),
        vec!["unsupported"]
    );
    // a half-life override leaves uncertainty alone
    let half_life =
        deck_with("OVER MN56\n ALAM 2.5 HOURS\nUNCERT 2\nFLUX 1E10\nTIME 1 HOURS ATOMS");
    let conversion = convert(&half_life, &context_with_covariance()).unwrap();
    assert!(conversion.spec.get("uncertainty").is_some());
    assert_eq!(
        conversion.spec["overrides"][0],
        json!({"nuclide": "Mn56", "kind": "half_life", "value": 2.5, "units": "h"})
    );
}

fn ctx_with_groups(groups: usize) -> ImportContext {
    ImportContext {
        flux: Some(LoadedFlux {
            values: vec![1.0; groups],
            ..flux709()
        }),
        ..context()
    }
}

#[test]
fn grpconvert_converts_a_standard_structure_spectrum() {
    let deck = "GRPCONVERT 175 709\nCNVTYPE 1\nLIMGRP 1.0E-3 2.0E7\nFISPACT\n* g\nMASS 1E-3 1\n FE 100\nFLUX 1E10\nTIME 1 HOURS ATOMS\nEND\n";
    let conversion = convert(deck, &ctx_with_groups(175)).unwrap();
    let spectrum = &conversion.spec["spectrum"];
    assert_eq!(spectrum["structure"], "fispact-709");
    assert_eq!(spectrum["boundaries_eV"].as_array().unwrap().len(), 176);
    assert_eq!(spectrum["flux_per_group"].as_array().unwrap().len(), 175);
    assert_eq!(spectrum["descending"], true);
    assert_eq!(spectrum["rebin"]["convention"], "equal_energy");
    assert_eq!(spectrum["rebin"]["emin_eV"], 1.0e-3);
    assert_eq!(spectrum["rebin"]["emax_eV"], 2.0e7);
    assert_eq!(conversion.report["spectrum"]["rebin"]["source_groups"], 175);
    assert_eq!(entry_status(&conversion, "GRPCONVERT"), vec!["mapped"]);
    assert_eq!(entry_status(&conversion, "CNVTYPE"), vec!["mapped"]);
    assert_eq!(entry_status(&conversion, "LIMGRP"), vec!["approximated"]);
    // the default convention is equal lethargy, and no LIMGRP leaves the limits out
    let plain = "GRPCONVERT 175 709\nFISPACT\n* g\nMASS 1E-3 1\n FE 100\nFLUX 1E10\nTIME 1 HOURS ATOMS\nEND\n";
    let conversion = convert(plain, &ctx_with_groups(175)).unwrap();
    let rebin = &conversion.spec["spectrum"]["rebin"];
    assert_eq!(rebin["convention"], "equal_lethargy");
    assert!(rebin.get("emin_eV").is_none());
    assert!(rebin.get("emax_eV").is_none());
}

#[test]
fn grpconvert_needs_a_known_source_structure() {
    let body = "FISPACT\n* g\nMASS 1E-3 1\n FE 100\nFLUX 1E10\nTIME 1 HOURS ATOMS\nEND\n";
    // a 175-group file without GRPCONVERT still stops the import, and names the keyword
    let error = convert(body, &ctx_with_groups(175)).err().unwrap();
    assert!(error.contains("GRPCONVERT"), "{error}");
    // 173 groups match no FISPACT-II standard structure
    let error = convert(
        &format!("GRPCONVERT 173 709\n{body}"),
        &ctx_with_groups(173),
    )
    .err()
    .unwrap();
    assert!(error.contains("no FISPACT-II standard"), "{error}");
    // a file already in the library structure needs no conversion
    let conversion = convert(&format!("GRPCONVERT 709 709\n{body}"), &context()).unwrap();
    assert!(conversion.spec["spectrum"].get("rebin").is_none());
    assert_eq!(entry_status(&conversion, "GRPCONVERT"), vec!["noted"]);
    // CNVTYPE alone converts nothing; LIMGRP alone limits the library-structure spectrum
    let conversion = convert(&format!("CNVTYPE 1\n{body}"), &context()).unwrap();
    assert!(conversion.spec["spectrum"].get("rebin").is_none());
    assert_eq!(entry_status(&conversion, "CNVTYPE"), vec!["noted"]);
    let conversion = convert(&format!("LIMGRP 1.0 1.0E6\n{body}"), &context()).unwrap();
    assert_eq!(conversion.spec["spectrum"]["rebin"]["emax_eV"], 1.0e6);
    assert_eq!(
        conversion.spec["spectrum"]["boundaries_eV"]
            .as_array()
            .unwrap()
            .len(),
        710
    );
    // malformed arguments are reported
    let conversion = convert(&format!("CNVTYPE 2\nLIMGRP 5.0 1.0\n{body}"), &context()).unwrap();
    assert_eq!(entry_status(&conversion, "CNVTYPE"), vec!["unsupported"]);
    assert_eq!(entry_status(&conversion, "LIMGRP"), vec!["unsupported"]);
    assert!(conversion.spec["spectrum"].get("rebin").is_none());
}

#[test]
fn dose_group_and_bremsstrahlung_fill_the_photon_section() {
    let deck =
        deck_with("DOSE 2 0.5\nGROUP 1\nBREMSSTRAHLUNG 2 CL36 K42\nFLUX 1E10\nTIME 1 HOURS ATOMS");
    let conversion = convert(&deck, &context()).unwrap();
    let photon = &conversion.spec["photon"];
    assert_eq!(photon["point_source"]["distance_m"], 0.5);
    assert_eq!(photon["group_structure"], "steiner-22");
    assert_eq!(photon["bremsstrahlung"]["nuclides"], json!(["Cl36", "K42"]));
    assert_eq!(entry_status(&conversion, "DOSE"), vec!["mapped"]);
    assert_eq!(entry_status(&conversion, "GROUP"), vec!["mapped"]);
    assert_eq!(
        entry_status(&conversion, "BREMSSTRAHLUNG"),
        vec!["approximated"]
    );
    assert!(entry_detail(&conversion, "BREMSSTRAHLUNG").contains("separate"));
    // FISPACT-II raises a distance below 0.3 m to 0.3 m
    let close = convert(
        &deck_with("DOSE 2 0.1\nFLUX 1E10\nTIME 1 HOURS ATOMS"),
        &context(),
    )
    .unwrap();
    assert_eq!(close.spec["photon"]["point_source"]["distance_m"], 0.3);
    assert_eq!(entry_status(&close, "DOSE"), vec!["approximated"]);
    // DOSE 1 is the default contact dose and, before any step, undoes DOSE 2 (whose entry
    // then says it was superseded)
    let contact = convert(
        &deck_with("DOSE 2 0.5\nDOSE 1\nFLUX 1E10\nTIME 1 HOURS ATOMS"),
        &context(),
    )
    .unwrap();
    assert!(contact.spec.get("photon").is_none());
    assert_eq!(entry_status(&contact, "DOSE"), vec!["noted", "noted"]);
    // GROUP 0 is the 24-group default
    let default_groups = convert(
        &deck_with("GROUP 0\nFLUX 1E10\nTIME 1 HOURS ATOMS"),
        &context(),
    )
    .unwrap();
    assert_eq!(
        default_groups.spec["photon"]["group_structure"],
        "fispact-24"
    );
}

#[test]
fn photon_keywords_report_what_they_cannot_map() {
    let run = "FLUX 1E10\nTIME 1 HOURS ATOMS";
    let no_distance = convert(&deck_with(&format!("DOSE 2\n{run}")), &context()).unwrap();
    assert_eq!(entry_status(&no_distance, "DOSE"), vec!["unsupported"]);
    assert!(no_distance.spec.get("photon").is_none());
    let other_geometry = convert(&deck_with(&format!("DOSE 3 1.0\n{run}")), &context()).unwrap();
    assert_eq!(entry_status(&other_geometry, "DOSE"), vec!["unsupported"]);
    let group = convert(&deck_with(&format!("GROUP 7\n{run}")), &context()).unwrap();
    assert_eq!(entry_status(&group, "GROUP"), vec!["unsupported"]);
    assert!(group.spec.get("photon").is_none());
    for bad in [
        "BREMSSTRAHLUNG FE",
        "BREMSSTRAHLUNG 3 CL36",
        "BREMSSTRAHLUNG",
        "BREMSSTRAHLUNG QQ99",
    ] {
        let conversion = convert(&deck_with(&format!("{bad}\n{run}")), &context()).unwrap();
        assert_eq!(
            entry_status(&conversion, "BREMSSTRAHLUNG"),
            vec!["unsupported"],
            "{bad}"
        );
        assert!(conversion.spec.get("photon").is_none(), "{bad}");
    }
}

#[test]
fn path_and_routes_name_the_pathway_targets() {
    let deck = deck_with("PATH 2 MN54 CO60\nROUTES MN54 FE55 0.5\nFLUX 1E10\nTIME 1 HOURS ATOMS");
    let conversion = convert(&deck, &context()).unwrap();
    assert_eq!(
        conversion.spec["pathways"],
        json!({"targets": ["Mn54", "Co60", "Fe55"]})
    );
    assert_eq!(entry_status(&conversion, "PATH"), vec!["approximated"]);
    assert_eq!(entry_status(&conversion, "ROUTES"), vec!["approximated"]);
    // the leading count is the count; the 0.5 is a setting the importer does not read
    assert!(!entry_detail(&conversion, "PATH").contains("not interpreted"));
    assert!(entry_detail(&conversion, "ROUTES").contains("0.5"));
    // no nuclide named: the dominant targets are chosen automatically
    let bare = convert(
        &deck_with("PATH\nFLUX 1E10\nTIME 1 HOURS ATOMS"),
        &context(),
    )
    .unwrap();
    assert_eq!(bare.spec["pathways"], json!({}));
    // partition cannot be combined with pathways
    let split = convert(
        &deck_with(
            "PATH 1 MN54\nFLUX 1E10\nTIME 1 HOURS ATOMS\nPARTITION MN 0.5\nTIME 1 HOURS ATOMS",
        ),
        &context(),
    )
    .unwrap();
    assert!(split.spec.get("pathways").is_none());
    assert!(split.spec["schedule"][1].get("partition").is_some());
    assert_eq!(entry_status(&split, "PATH"), vec!["unsupported"]);
    assert!(entry_detail(&split, "PATH").contains("partition"));
}

#[test]
fn atwo_maps_to_the_bundled_a2_table() {
    let deck = deck_with("ATWO\nCLEAR\nHAZA\nFLUX 1E10\nTIME 1 HOURS ATOMS");
    let conversion = convert(&deck, &context()).unwrap();
    let table = &conversion.spec["radiological"]["table"];
    assert_eq!(table["path"], "bundled:us-49cfr173-a2");
    assert_eq!(
        table["sha256"],
        crate::radiological::bundled_sha256("us-49cfr173-a2")
            .unwrap()
            .as_str()
    );
    assert_eq!(entry_status(&conversion, "ATWO"), vec!["approximated"]);
    // no jurisdiction or dose table is chosen for CLEAR and HAZARDS
    assert_eq!(entry_status(&conversion, "CLEAR"), vec!["noted"]);
    assert_eq!(entry_status(&conversion, "HAZARDS"), vec!["noted"]);
    assert!(entry_detail(&conversion, "CLEAR").contains("jurisdiction"));
    let none = convert(&deck_with("FLUX 1E10\nTIME 1 HOURS ATOMS"), &context()).unwrap();
    assert!(none.spec.get("radiological").is_none());
}

#[test]
fn a_mid_run_getxs_names_the_step_to_edit() {
    let deck = deck_with("FLUX 1E10\nTIME 1 HOURS ATOMS\nGETXS 1 709\nTIME 1 HOURS ATOMS");
    let conversion = convert(&deck, &context()).unwrap();
    assert_eq!(entry_status(&conversion, "GETXS"), vec!["unsupported"]);
    assert!(entry_detail(&conversion, "GETXS").contains("schedule[1]"));
    assert_eq!(conversion.spec["schedule"].as_array().unwrap().len(), 2);
    assert!(conversion.spec["schedule"][1].get("library").is_none());
}

#[test]
fn triton_and_helion_need_an_explicit_library() {
    let deck =
        "PROJECTILE 6\nFISPACT\n* t\nMASS 1E-3 1\n FE 100\nFLUX 1E10\nTIME 1 HOURS ATOMS\nEND\n";
    let ctx = ImportContext {
        library: None,
        ..ctx_with_groups(162)
    };
    let error = convert(deck, &ctx).err().unwrap();
    assert!(error.contains("pass --library"), "{error}");
    let conversion = convert(deck, &ctx_with_groups(162)).unwrap();
    assert_eq!(conversion.spec["projectile"], "triton");
    assert!(!entry_detail(&conversion, "PROJECTILE").contains("required"));
}

// -----------------------------------------------------------------------------------------
// P140 phase 1: regression tests for the hardening review. Each asserts the correct
// behaviour and fails on the importer as it stood when they were written.
// -----------------------------------------------------------------------------------------

/// The shipped conderc-fission deck `U235pulse.i`, verbatim (`NOHEAD` and `TOL`).
const U235_PULSE: &str = "CLOBBER
NOHEAD
GETXS 0
GETDECAY 0
FISPACT
*Uranium 235 fission pulse
USEFISSION
FISYIELD 1 U235
FUEL 1
  U235 1.0E+24
MIND 1.0
DENSITY 19.0
HAZA
HALF
OVER U235
  ACROSS U236 0.0
GRAPH 5 2 1 1 2 3 4 5
UNCERT 2
SORTDOMINANT 100 100
TOL 0 1E-2 1E-6
FISCHOOSE 1 U235
ATOMS
FLUX 1.0E+22
TIME 1.0E-06
ATOMS
FLUX 0.
ZERO
";

fn entries_on_line(conversion: &Conversion, line: usize) -> Vec<&Value> {
    entries(conversion)
        .iter()
        .filter(|entry| entry["line"] == line)
        .collect()
}

/// The entry text the importer uses for a word it did not recognise.
fn reads_as_unrecognised(entry: &Value) -> bool {
    let detail = entry["detail"].as_str().unwrap_or_default().to_lowercase();
    detail.contains("cannot tell")
        || detail.contains("not a fispact-ii keyword")
        || detail.contains("unknown to this importer")
}

fn mentions_any(text: &str, needles: &[&str]) -> bool {
    let text = text.to_lowercase();
    needles
        .iter()
        .any(|needle| text.contains(&needle.to_lowercase()))
}

/// Convert a deck whose only keyword of interest sits on line 5, followed by one irradiation.
fn convert_line_five(keyword_line: &str) -> Conversion {
    let deck = deck_with(&format!("{keyword_line}\nFLUX 1E10\nTIME 1 HOURS ATOMS"));
    convert(&deck, &context()).unwrap()
}

/// Convert on a worker thread with a large stack; `None` when it did not finish in time. A
/// runaway conversion keeps spinning on its detached thread until the test process exits, which
/// is why only decks the correct importer refuses at once may be passed here.
fn convert_bounded(deck: String, seconds: u64) -> Option<Result<Conversion, String>> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || {
            let _ = sender.send(convert(&deck, &context()));
        })
        .unwrap();
    receiver
        .recv_timeout(std::time::Duration::from_secs(seconds))
        .ok()
}

// ---- F1: abbreviations and keywords missing from the table ----

#[test]
fn p140_if_f1_three_letter_abbreviations_resolve() {
    assert_eq!(
        resolve_keyword("TOL").map(|keyword| keyword.0),
        Some("TOLERANCE")
    );
    assert_eq!(
        resolve_keyword("tol").map(|keyword| keyword.0),
        Some("TOLERANCE")
    );
    assert_eq!(
        resolve_keyword("HAZ").map(|keyword| keyword.0),
        Some("HAZARDS")
    );
}

#[test]
fn p140_if_f1_shipped_fission_deck_tol_and_nohead_are_noted() {
    let conversion = convert(U235_PULSE, &context()).unwrap();
    // NOHEAD is on line 2 of the shipped deck
    let nohead = entries_on_line(&conversion, 2);
    assert_eq!(nohead.len(), 1, "{nohead:?}");
    assert_eq!(nohead[0]["status"], "noted", "{nohead:?}");
    assert!(!reads_as_unrecognised(nohead[0]), "{nohead:?}");
    // TOL carries the arguments `0 1E-2 1E-6`
    let tol: Vec<&Value> = entries(&conversion)
        .iter()
        .filter(|entry| entry["args"] == "0 1E-2 1E-6")
        .collect();
    assert_eq!(tol.len(), 1, "{tol:?}");
    assert_eq!(tol[0]["status"], "noted", "{tol:?}");
    assert!(!reads_as_unrecognised(tol[0]), "{tol:?}");
    // nothing in the deck is reported as a misspelled keyword
    assert!(
        !entries(&conversion).iter().any(reads_as_unrecognised),
        "{:?}",
        entries(&conversion)
    );
}

#[test]
fn p140_if_f1_noheader_and_mcseed_are_recognised() {
    for keyword_line in ["NOHEAD", "NOHEADER", "TOL 0 1E-2 1E-6", "TOLER 0 1E-2 1E-6"] {
        let conversion = convert_line_five(keyword_line);
        let on_line = entries_on_line(&conversion, 5);
        assert_eq!(on_line.len(), 1, "{keyword_line}: {on_line:?}");
        assert_eq!(on_line[0]["status"], "noted", "{keyword_line}: {on_line:?}");
        assert_eq!(conversion.counts.unsupported, 0, "{keyword_line}");
    }
    // MCSEED seeds MCSAMPLE: whatever its status, it is a known keyword
    let conversion = convert_line_five("MCSEED 12345");
    let on_line = entries_on_line(&conversion, 5);
    assert!(!on_line.is_empty());
    assert!(!on_line.iter().any(|entry| reads_as_unrecognised(entry)));
}

#[test]
fn p140_if_f1_deprecated_keywords_are_recognised() {
    // COLLAPSE = GETXS 1, ARRAY = GETDECAY 0, AINPUT = GETXS 0 GETDECAY 0: library selection
    // that is mapped, approximated or noted, never "not a keyword" and never unsupported
    for keyword in ["COLLAPSE", "ARRAY", "AINPUT"] {
        let conversion = convert_line_five(keyword);
        let on_line = entries_on_line(&conversion, 5);
        assert!(!on_line.is_empty(), "{keyword} has no entry");
        for entry in &on_line {
            assert!(!reads_as_unrecognised(entry), "{keyword}: {entry}");
            assert_ne!(entry["status"], "unsupported", "{keyword}: {entry}");
        }
    }
    // the print and no-op switches of the same FISPACT-II inventory
    for keyword in [
        "CONV",
        "DOMINANT",
        "EAFVERSION",
        "ENFA",
        "LEVEL",
        "LINA",
        "LOOPS",
        "NEWFILE",
        "SEQNUMBER",
        "SEQUENTIAL",
        "TAPA",
    ] {
        let conversion = convert_line_five(keyword);
        let on_line = entries_on_line(&conversion, 5);
        assert!(!on_line.is_empty(), "{keyword} has no entry");
        assert!(
            !on_line.iter().any(|entry| reads_as_unrecognised(entry)),
            "{keyword}: {on_line:?}"
        );
    }
}

// ---- F2: an unknown keyword after a Words-arity keyword is not an argument ----

#[test]
fn p140_if_f2_unknown_keyword_after_a_words_keyword_gets_its_own_entry() {
    for head in [
        "PATH Co58",
        "ROUTES Co58",
        "OVER Co58 ALAM 5 DAYS",
        "PARTITION 1 Fe 0.5",
        "POWER 1.0 1 301",
        "BREMSSTRAHLUNG 1 Co60",
    ] {
        let conversion = convert_line_five(&format!("{head}\nFROBNICATE"));
        assert_eq!(
            entry_status(&conversion, "FROBNICATE"),
            vec!["unsupported"],
            "after '{head}': {:?}",
            entries(&conversion)
        );
        assert!(
            conversion
                .unsupported
                .iter()
                .any(|(keyword, line)| keyword == "FROBNICATE" && *line == 6),
            "after '{head}': {:?}",
            conversion.unsupported
        );
    }
}

#[test]
fn p140_if_f2_a_valid_partition_stays_mapped_beside_an_unknown_keyword() {
    let conversion = convert_line_five("PARTITION 1 Fe 0.5\nFROBNICATE");
    assert_eq!(entry_status(&conversion, "PARTITION"), vec!["mapped"]);
    assert_eq!(entry_status(&conversion, "FROBNICATE"), vec!["unsupported"]);
    assert_eq!(
        conversion.spec["schedule"][0]["partition"],
        json!({"Fe": 0.5})
    );
    // the keyword is not folded into PATH's prose either
    let path = convert_line_five("PATH Co58\nFROBNICATE");
    assert!(!entry_detail(&path, "PATH").contains("FROBNICATE"));
}

// ---- F3: a superseded or trailing TIME is unsupported, deferral semantics kept ----

#[test]
fn p140_if_f3_a_superseded_time_is_unsupported_with_its_duration_and_flux() {
    let deck = deck_with("FLUX 1E14\nTIME 1 HOURS\nFLUX 0\nTIME 1 DAYS ATOMS");
    let conversion = convert(&deck, &context()).unwrap();
    // the documented deferral is kept: one step, the later interval
    let schedule = conversion.spec["schedule"].as_array().unwrap();
    assert_eq!(schedule.len(), 1);
    assert_eq!(seconds(&schedule[0]), 86_400.0);
    // the interval that no output keyword ran is strict-visible and says what was lost
    let lost: Vec<&Value> = entries(&conversion)
        .iter()
        .filter(|entry| entry["keyword"] == "TIME" && entry["status"] == "unsupported")
        .collect();
    assert!(
        !lost.is_empty(),
        "no unsupported TIME entry: {:?}",
        entries(&conversion)
    );
    assert!(conversion.counts.unsupported >= 1);
    let detail = lost
        .iter()
        .map(|entry| entry["detail"].as_str().unwrap())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(mentions_any(&detail, &["3600", "1 h"]), "{detail}");
    assert!(
        mentions_any(&detail, &["1e14", "1e+14", "100000000000000"]),
        "{detail}"
    );
}

#[test]
fn p140_if_f3_a_trailing_time_is_unsupported_with_its_duration_and_flux() {
    let deck = deck_with("FLUX 1E10\nTIME 1 HOURS ATOMS\nTIME 3 HOURS");
    let conversion = convert(&deck, &context()).unwrap();
    assert_eq!(conversion.spec["schedule"].as_array().unwrap().len(), 1);
    let lost: Vec<&Value> = entries(&conversion)
        .iter()
        .filter(|entry| entry["keyword"] == "TIME" && entry["status"] == "unsupported")
        .collect();
    assert_eq!(lost.len(), 1, "{:?}", entries(&conversion));
    assert!(conversion.counts.unsupported >= 1);
    let detail = lost[0]["detail"].as_str().unwrap();
    assert!(mentions_any(detail, &["10800", "3 h"]), "{detail}");
    assert!(
        mentions_any(detail, &["1e10", "1e+10", "10000000000"]),
        "{detail}"
    );
}

// ---- F4: OVER after the first TIME is not mapped from t = 0 ----

#[test]
fn p140_if_f4_over_after_the_first_step_is_not_reported_as_mapped() {
    let deck = deck_with(
        "FLUX 1E10\nTIME 1 YEARS ATOMS\nOVER Co58\n ALAM 100 DAYS\nFLUX 0\nTIME 1 DAYS ATOMS",
    );
    let conversion = convert(&deck, &context()).unwrap();
    for keyword in ["ALAM", "OVER"] {
        let status = entry_status(&conversion, keyword);
        assert_eq!(status.len(), 1, "{keyword}");
        assert!(
            status[0] == "approximated" || status[0] == "unsupported",
            "{keyword} after a step is '{}', not a from-t=0 mapping: {:?}",
            status[0],
            entries(&conversion)
        );
    }
    // an OVER before the first TIME is still a plain mapping
    let early = deck_with("OVER Co58\n ALAM 100 DAYS\nFLUX 1E10\nTIME 1 YEARS ATOMS");
    let early = convert(&early, &context()).unwrap();
    assert_eq!(entry_status(&early, "ALAM"), vec!["mapped"]);
}

// ---- F5: bounded work for nested and deep PULSE ----

#[test]
fn p140_if_f5_nested_huge_pulse_counts_are_refused_not_run() {
    let deck = deck_with(
            "PULSE 1000000000\n PULSE 1000000000\n  FLUX 1E10\n ENDPULSE\nENDPULSE\nFLUX 1E10\nTIME 1 HOURS ATOMS",
        );
    let result = convert_bounded(deck, 10).expect(
            "no answer within 10 s: 1e9 x 1e9 repetitions of a step-free PULSE body were run instead of refused",
        );
    let error = result.err().expect("1e18 loop iterations were accepted");
    assert!(error.to_lowercase().contains("pulse"), "{error}");
}

#[test]
fn p140_if_f5_deeply_nested_pulses_are_refused() {
    // 4000 levels recurse fine on the 64 MiB worker stack of the current code, so a failure
    // here is the missing depth limit, not a crash; ~10^5 levels overflow the default stack
    // (see target/p140/repro/if/deep_pulse.i)
    let depth = 4000;
    let mut deck = String::from("FISPACT\n* t\nMASS 1E-3 1\n FE 100\n");
    deck.push_str(&"PULSE 1\n".repeat(depth));
    deck.push_str("FLUX 1E10\nTIME 1 SECS ATOMS\n");
    deck.push_str(&"ENDPULSE\n".repeat(depth));
    deck.push_str("END\n");
    let result = convert_bounded(deck, 30).expect("no answer within 30 s");
    let error = result
        .err()
        .expect("a 4000-deep PULSE nest was accepted: there is no nesting limit");
    assert!(error.to_lowercase().contains("pulse"), "{error}");
}

// ---- F6: keywords inside PULSE 0 are still reported ----

#[test]
fn p140_if_f6_keywords_inside_a_zero_count_pulse_are_reported() {
    let deck = deck_with(
            "PULSE 0\n SSFGEOMETRY 1 0.5\n FROBNICATE\n FLUX 7E7\nENDPULSE\nFLUX 1E10\nTIME 1 HOURS ATOMS",
        );
    let conversion = convert(&deck, &context()).unwrap();
    // SSFGEOMETRY is deferred to the deck's end, which the skipped body never reaches
    assert_eq!(entry_status(&conversion, "SSFGEOMETRY"), vec!["noted"]);
    assert_eq!(entry_status(&conversion, "FROBNICATE"), vec!["unsupported"]);
    assert!(conversion.counts.unsupported >= 1);
    // the skipped body has no effect on the problem: its FLUX is not the spectrum total
    assert_eq!(conversion.spec["spectrum"]["total"], 1.0e10);
    assert_eq!(conversion.spec["schedule"].as_array().unwrap().len(), 1);
}

// ---- F7: repeated deferred keywords and loop bodies ----

#[test]
fn p140_if_f7_a_repeated_uncertainty_leaves_no_unsettled_entry() {
    let deck = deck_with("UNCERT 2\nUNCERT 0\nFLUX 1E10\nTIME 1 HOURS ATOMS");
    let conversion = convert(&deck, &context()).unwrap();
    assert_eq!(entry_status(&conversion, "UNCERTAINTY").len(), 2);
    for entry in entries(&conversion)
        .iter()
        .filter(|entry| entry["keyword"] == "UNCERTAINTY")
    {
        assert!(
            !entry["detail"].as_str().unwrap().contains(DEFERRED_DETAIL),
            "stale placeholder: {entry}"
        );
    }
    // the first request is said to be superseded, not left claiming a status of its own
    let first = entries_on_line(&conversion, 5)[0];
    assert!(
        mentions_any(
            first["detail"].as_str().unwrap(),
            &["supersed", "replaced", "overridden", "later", "last"]
        ),
        "{first}"
    );
    // the last request is the one that applies
    let deck = deck_with("UNCERT 0\nUNCERT 2\nFLUX 1E10\nTIME 1 HOURS ATOMS");
    let conversion = convert(&deck, &context_with_covariance()).unwrap();
    assert!(conversion.spec.get("uncertainty").is_some());
    let statuses = entry_status(&conversion, "UNCERTAINTY");
    assert_eq!(statuses.last().unwrap(), "mapped");
    assert!(!entries(&conversion)
        .iter()
        .any(|entry| entry["detail"].as_str().unwrap().contains(DEFERRED_DETAIL)));
}

#[test]
fn p140_if_f7_a_repeated_spectrum_conversion_leaves_no_unsettled_entry() {
    let deck = deck_with(
        "GRPCONVERT 709 1\nGRPCONVERT 709 2\nCNVTYPE 0\nCNVTYPE 1\nFLUX 1E10\nTIME 1 HOURS ATOMS",
    );
    let conversion = convert(&deck, &context()).unwrap();
    assert_eq!(entry_status(&conversion, "GRPCONVERT").len(), 2);
    assert_eq!(entry_status(&conversion, "CNVTYPE").len(), 2);
    for entry in entries(&conversion) {
        assert!(
            !entry["detail"].as_str().unwrap().contains(DEFERRED_DETAIL),
            "stale placeholder: {entry}"
        );
    }
}

#[test]
fn p140_if_f7_uncertainty_inside_a_pulse_body_is_settled() {
    let deck = deck_with("PULSE 2\n UNCERT 2\n FLUX 1E10\n TIME 1 SECS ATOMS\nENDPULSE");
    let conversion = convert(&deck, &context_with_covariance()).unwrap();
    assert_eq!(conversion.spec["schedule"].as_array().unwrap().len(), 2);
    assert!(conversion.spec.get("uncertainty").is_some());
    // the second repetition (not recorded) must not erase the entry to settle
    assert_eq!(entry_status(&conversion, "UNCERTAINTY"), vec!["mapped"]);
}

// ---- F8: DOSE 1 after DOSE 2 ----

#[test]
fn p140_if_f8_the_spec_and_the_dose_entries_agree() {
    let deck =
        deck_with("DOSE 2 1.0\nFLUX 1E10\nTIME 1 HOURS ATOMS\nDOSE 1\nFLUX 0\nTIME 1 DAYS ATOMS");
    let conversion = convert(&deck, &context()).unwrap();
    let has_point_source = conversion
        .spec
        .get("photon")
        .and_then(|photon| photon.get("point_source"))
        .is_some();
    let statuses = entry_status(&conversion, "DOSE");
    assert_eq!(statuses.len(), 2);
    // a mapped DOSE 2 must be in the spec; if DOSE 1 erased it, the entry must say so
    assert!(
        (has_point_source && statuses[0] == "mapped") || statuses[0] != "mapped",
        "spec has no photon.point_source yet DOSE 2 is '{}' and DOSE 1 is '{}': {:?}",
        statuses[0],
        statuses[1],
        entries(&conversion)
    );
}

// ---- F9: encodings and line ends ----

#[test]
fn p140_if_f9_a_utf8_bom_is_not_part_of_the_first_keyword() {
    let deck = format!("\u{feff}{}", deck_with("FLUX 1E10\nTIME 1 HOURS ATOMS"));
    let conversion = convert(&deck, &context()).unwrap();
    assert_eq!(
        conversion.counts.unsupported, 0,
        "{:?}",
        conversion.unsupported
    );
    assert_eq!(conversion.spec["title"], "t");
    // and before a `*` title line
    let lexed = lex("\u{feff}* a title\nFLUX 1");
    assert!(lexed.tokens[0].star, "{:?}", lexed.tokens);
    assert_eq!(lexed.tokens[0].text, "a title");
}

#[test]
fn p140_if_f9_bare_cr_line_ends_split_lines() {
    let deck = deck_with("FLUX 1E10\nTIME 1 HOURS ATOMS").replace('\n', "\r");
    let conversion = convert(&deck, &context()).unwrap();
    assert_eq!(conversion.spec["title"], "t");
    assert_eq!(
        conversion.counts.unsupported, 0,
        "{:?}",
        conversion.unsupported
    );
    assert_eq!(conversion.spec["schedule"].as_array().unwrap().len(), 1);
    let lexed = lex("FLUX 1\rTIME 5\rATOMS\r");
    let lines: Vec<usize> = lexed.tokens.iter().map(|token| token.line).collect();
    assert_eq!(lines, vec![1, 1, 2, 2, 3]);
}

// ---- F14: POWER detail and arguments ----

#[test]
fn p140_if_f14_power_without_an_mt_list_does_not_claim_an_empty_list() {
    let conversion = convert(
        &deck_with("DENSITY 7.874\nPOWER 150.0\nTIME 1 HOURS ATOMS"),
        &context(),
    )
    .unwrap();
    let detail = entry_detail(&conversion, "POWER");
    assert!(!detail.contains("MT list ''"), "{detail}");
}

#[test]
fn p140_if_f14_power_reads_its_declared_count_of_mt_numbers() {
    let conversion = convert(
        &deck_with("DENSITY 7.874\nPOWER 150.0 2 301 444\nTIME 1 HOURS ATOMS"),
        &context(),
    )
    .unwrap();
    let detail = entry_detail(&conversion, "POWER");
    // the count `2` is not an MT number
    assert!(!detail.contains("'2 301 444'"), "{detail}");
    assert!(mentions_any(&detail, &["301 444", "301, 444"]), "{detail}");
    // a list that is exactly MT 301 stays silent about the MT list
    let plain = convert(
        &deck_with("DENSITY 7.874\nPOWER 150.0 1 301\nTIME 1 HOURS ATOMS"),
        &context(),
    )
    .unwrap();
    assert!(!entry_detail(&plain, "POWER").contains("MT list"));
}

#[test]
fn p140_if_f14_power_flags_words_after_its_mt_list() {
    let conversion = convert(
        &deck_with("DENSITY 7.874\nPOWER 150.0 1 301 999\nTIME 1 HOURS ATOMS"),
        &context(),
    )
    .unwrap();
    let detail = entry_detail(&conversion, "POWER");
    assert!(
        mentions_any(
            &detail,
            &[
                "ignored",
                "not interpreted",
                "extra",
                "unread",
                "trailing",
                "beyond"
            ]
        ),
        "{detail}"
    );
}

// ---- H3: sub-keyword entries must not copy the parent's argument list ----

#[test]
fn p140_if_h3_over_many_subkeywords_is_linear() {
    // 20000 sub-keyword lines under one OVER: each used to clone the 20000-word argument list
    let mut body = String::from("OVER FE56\n");
    for _ in 0..10_000 {
        body.push_str(" ACROSS FE57 0.5\n ALAM 10 DAYS\n");
    }
    body.push_str("FLUX 1E10\nTIME 1 HOURS ATOMS");
    let result = convert_bounded(deck_with(&body), 10)
        .expect("no answer within 10 s: OVER sub-keyword handling is not linear");
    // a clean refusal would also do; success must report every sub-keyword
    if let Ok(conversion) = result {
        assert_eq!(entry_status(&conversion, "ACROSS").len(), 10_000);
        assert_eq!(entry_status(&conversion, "ALAM").len(), 10_000);
        assert_eq!(conversion.spec["overrides"].as_array().unwrap().len(), 2);
    }
}

// ---- P155: fission, uncertainty and self-shielding keywords ----

const RUN: &str = "FLUX 1E10\nTIME 1 HOURS ATOMS";

fn hashed(path: &str, digit: &str) -> HashedFile {
    HashedFile {
        path: path.into(),
        sha256: digit.repeat(64),
    }
}

fn yield_file(path: &str, za: i32, liso: i32) -> FissionYieldFile {
    FissionYieldFile {
        file: hashed(path, "c"),
        parent_za: za,
        parent_liso: liso,
    }
}

/// Yield files for U-235, U-238 and Pu-241.
fn ctx_fission() -> ImportContext {
    ImportContext {
        fission_yields: vec![
            yield_file("u235.endf", 92235, 0),
            yield_file("u238.endf", 92238, 0),
            yield_file("pu241.endf", 94241, 0),
        ],
        ..context()
    }
}

fn fission_deck(keywords: &str) -> String {
    deck_with(&format!("USEFISSION\n{keywords}\n{RUN}"))
}

#[test]
fn p155_usefission_without_yield_files_names_the_option() {
    let conversion = convert(&fission_deck(""), &context()).unwrap();
    assert_eq!(entry_status(&conversion, "USEFISSION"), vec!["unsupported"]);
    assert!(entry_detail(&conversion, "USEFISSION").contains("--fission-yields"));
    assert!(conversion.spec.get("fission_yields").is_none());
    assert_eq!(conversion.unsupported, vec![("USEFISSION".to_string(), 5)]);
}

#[test]
fn p155_usefission_with_files_maps_them_and_the_default_parents() {
    let conversion = convert(&fission_deck(""), &ctx_fission()).unwrap();
    let section = &conversion.spec["fission_yields"];
    assert_eq!(
        section["files"],
        json!([
            {"path": "u235.endf", "sha256": "c".repeat(64)},
            {"path": "u238.endf", "sha256": "c".repeat(64)},
            {"path": "pu241.endf", "sha256": "c".repeat(64)},
        ])
    );
    // U-235 and U-238 are default parents with a file; Pu-239 has none and is reported
    assert_eq!(section["parents"], json!({"include": ["U235", "U238"]}));
    assert!(section.get("yields").is_none());
    assert_eq!(entry_status(&conversion, "USEFISSION"), vec!["mapped"]);
    assert!(entry_detail(&conversion, "USEFISSION").contains("Pu239"));
    assert!(conversion.report.get("options_unused").is_none());
    // no default parent has a file: every supplied parent is excluded
    let only = ImportContext {
        fission_yields: vec![yield_file("pu241.endf", 94241, 0)],
        ..context()
    };
    let none = convert(&fission_deck(""), &only).unwrap();
    assert_eq!(
        none.spec["fission_yields"]["parents"],
        json!({"exclude": ["Pu241"]})
    );
}

#[test]
fn p155_nofiss_and_cumfyld_set_the_yield_files_and_the_yield_set() {
    // NOFISS forces no yield files, whatever else the deck and the options say
    let off = convert(&fission_deck("NOFISS"), &ctx_fission()).unwrap();
    assert!(off.spec.get("fission_yields").is_none());
    assert_eq!(entry_status(&off, "NOFISS"), vec!["mapped"]);
    assert_eq!(entry_status(&off, "USEFISSION"), vec!["noted"]);
    assert_eq!(off.report["options_unused"], json!(["--fission-yields"]));
    // CUMFYLD selects the cumulative yields
    let cumulative = convert(&fission_deck("CUMFYLD"), &ctx_fission()).unwrap();
    assert_eq!(cumulative.spec["fission_yields"]["yields"], "cumulative");
    assert_eq!(entry_status(&cumulative, "CUMFYLD"), vec!["mapped"]);
    // without yield files it has nothing to select
    let bare = convert(&deck_with(&format!("CUMFYLD\n{RUN}")), &ctx_fission()).unwrap();
    assert!(bare.spec.get("fission_yields").is_none());
    assert_eq!(entry_status(&bare, "CUMFYLD"), vec!["noted"]);
    // a deck without USEFISSION leaves the supplied files unused and says so
    let unused = convert(&deck_with(RUN), &ctx_fission()).unwrap();
    assert!(unused.spec.get("fission_yields").is_none());
    assert_eq!(unused.report["options_unused"], json!(["--fission-yields"]));
}

#[test]
fn p155_fisyield_counts_select_the_parents() {
    let parents = |keywords: &str| {
        let conversion = convert(&fission_deck(keywords), &ctx_fission()).unwrap();
        assert_eq!(entry_status(&conversion, "FISYIELD"), vec!["mapped"]);
        conversion.spec["fission_yields"]
            .get("parents")
            .cloned()
            .unwrap_or(Value::Null)
    };
    assert_eq!(parents("FISYIELD 1 PU241"), json!({"include": ["Pu241"]}));
    assert_eq!(
        parents("FISYIELD 2 U235 PU241"),
        json!({"include": ["U235", "Pu241"]})
    );
    assert_eq!(parents("FISYIELD -1 U238"), json!({"exclude": ["U238"]}));
    // zero: every parent with a yield file is excluded
    assert_eq!(
        parents("FISYIELD 0"),
        json!({"exclude": ["U235", "U238", "Pu241"]})
    );
    // named parents with no yield file are dropped and reported
    let dropped = convert(&fission_deck("FISYIELD 2 U235 PU239"), &ctx_fission()).unwrap();
    assert_eq!(
        dropped.spec["fission_yields"]["parents"],
        json!({"include": ["U235"]})
    );
    assert!(entry_detail(&dropped, "FISYIELD").contains("Pu239"));
    // an include list left empty excludes every parent; an exclude list left empty excludes none
    assert_eq!(
        parents("FISYIELD 1 AM242M"),
        json!({"exclude": ["U235", "U238", "Pu241"]})
    );
    assert_eq!(parents("FISYIELD -1 PU239"), Value::Null);
    // a count that disagrees with the list is refused
    let bad = convert(&fission_deck("FISYIELD 2 U235"), &ctx_fission()).unwrap();
    assert_eq!(entry_status(&bad, "FISYIELD"), vec!["unsupported"]);
    // without USEFISSION the selection has no effect
    let idle = convert(&deck_with(&format!("FISYIELD 0\n{RUN}")), &ctx_fission()).unwrap();
    assert_eq!(entry_status(&idle, "FISYIELD"), vec!["noted"]);
    assert!(idle.spec.get("fission_yields").is_none());
}

#[test]
fn p155_fischoose_restricts_the_pathway_fission_parents() {
    let deck = deck_with(&format!("PATH 1 MN54\nFISCHOOSE 2 U235 PU239\n{RUN}"));
    let conversion = convert(&deck, &context()).unwrap();
    assert_eq!(
        conversion.spec["pathways"],
        json!({"targets": ["Mn54"], "fission_parents": ["U235", "Pu239"]})
    );
    assert_eq!(entry_status(&conversion, "FISCHOOSE"), vec!["mapped"]);
    // no pathways requested: nothing to restrict
    let bare = convert(&deck_with(&format!("FISCHOOSE 1 U235\n{RUN}")), &context()).unwrap();
    assert!(bare.spec.get("pathways").is_none());
    assert_eq!(entry_status(&bare, "FISCHOOSE"), vec!["noted"]);
    // the count must match the list
    let bad = convert(
        &deck_with(&format!("PATH\nFISCHOOSE 3 U235\n{RUN}")),
        &context(),
    )
    .unwrap();
    assert_eq!(entry_status(&bad, "FISCHOOSE"), vec!["unsupported"]);
    assert!(bad.spec["pathways"].get("fission_parents").is_none());
}

fn uncertain(keywords: &str) -> String {
    deck_with(&format!("UNCERT 2\n{keywords}\n{RUN}"))
}

#[test]
fn p155_unctype_sets_the_uncertainty_channels() {
    for (kind, channels, status) in [
        ("1", json!(["cross_section_mf33"]), "mapped"),
        ("2", json!(["decay_constants"]), "approximated"),
        (
            "3",
            json!(["cross_section_mf33", "decay_constants"]),
            "mapped",
        ),
    ] {
        let conversion = convert(
            &uncertain(&format!("UNCTYPE {kind}")),
            &context_with_covariance(),
        )
        .unwrap();
        assert_eq!(
            conversion.spec["uncertainty"]["channels"], channels,
            "UNCTYPE {kind}"
        );
        assert_eq!(entry_status(&conversion, "UNCTYPE"), vec![status]);
    }
    // the default channel set stays implicit
    let plain = convert(&uncertain(""), &context_with_covariance()).unwrap();
    assert!(plain.spec["uncertainty"].get("channels").is_none());
    // no uncertainty block: the choice has no effect
    let none = convert(&uncertain("UNCTYPE 3"), &context()).unwrap();
    assert!(none.spec.get("uncertainty").is_none());
    assert_eq!(entry_status(&none, "UNCTYPE"), vec!["noted"]);
    let bad = convert(&uncertain("UNCTYPE 4"), &context_with_covariance()).unwrap();
    assert_eq!(entry_status(&bad, "UNCTYPE"), vec!["unsupported"]);
    // COVARIANCE is a library-phase collapse that ACTINV does not need
    let covariance = convert(&uncertain("COVARIANCE"), &context_with_covariance()).unwrap();
    assert_eq!(entry_status(&covariance, "COVARIANCE"), vec!["noted"]);
}

#[test]
fn p155_sensitivity_sigma_asks_for_the_ranked_variance_shares() {
    let deck = uncertain("SENSITIVITY SIGMA 0.8 1 1\nFE56 FE57\nFE57\nMCSAMPLE 1 100\nMCSEED 7");
    let conversion = convert(&deck, &context_with_covariance()).unwrap();
    assert_eq!(conversion.spec["uncertainty"]["voi"], json!({"top": 10}));
    assert_eq!(
        entry_status(&conversion, "SENSITIVITY"),
        vec!["approximated"]
    );
    assert_eq!(entry_status(&conversion, "MCSAMPLE"), vec!["noted"]);
    assert_eq!(entry_status(&conversion, "MCSEED"), vec!["noted"]);
    // SENSITIVITY alone brings its own uncertainty block
    let alone = convert(
        &deck_with(&format!("SENSITIVITY SIGMA 0.8 0 0\n{RUN}")),
        &context_with_covariance(),
    )
    .unwrap();
    assert_eq!(alone.spec["uncertainty"]["voi"], json!({"top": 10}));
    assert_eq!(alone.spec["uncertainty"]["covariance"]["path"], "cov.npz");
    // without a covariance sidecar there is nothing to rank: the sampling keywords go with it
    let refused = convert(&deck, &context()).unwrap();
    assert!(refused.spec.get("uncertainty").is_none());
    assert_eq!(entry_status(&refused, "SENSITIVITY"), vec!["unsupported"]);
    assert_eq!(entry_status(&refused, "MCSAMPLE"), vec!["unsupported"]);
    assert_eq!(entry_status(&refused, "MCSEED"), vec!["unsupported"]);
    // decay-constant sensitivities are not available
    let lambda = convert(
        &uncertain("SENSITIVITY LAMBDA 0.8 1 1\nFE56 FE57\nFE57\nMCSAMPLE 1 100"),
        &context_with_covariance(),
    )
    .unwrap();
    assert!(lambda.spec["uncertainty"].get("voi").is_none());
    assert_eq!(entry_status(&lambda, "SENSITIVITY"), vec!["unsupported"]);
    assert_eq!(entry_status(&lambda, "MCSAMPLE"), vec!["unsupported"]);
    // sampling settings with no SENSITIVITY configure nothing
    let seed = convert(&uncertain("MCSEED 12345"), &context_with_covariance()).unwrap();
    assert_eq!(entry_status(&seed, "MCSEED"), vec!["unsupported"]);
}

#[test]
fn p155_error_becomes_a_cross_section_uncertainty_override() {
    let deck = uncertain("ERROR 2\nFE56 FE57 0.1\nFE56 FISSION -1");
    let conversion = convert(&deck, &context_with_covariance()).unwrap();
    assert_eq!(
        conversion.spec["overrides"],
        json!([{"nuclide": "Fe56", "kind": "cross_section_uncertainty", "mt": 102, "value": 0.1}])
    );
    assert_eq!(entry_status(&conversion, "ERROR"), vec!["approximated"]);
    assert!(entry_detail(&conversion, "ERROR").contains("relative standard uncertainty"));
    assert!(conversion.spec["uncertainty"].get("covariance").is_some());
    // -1 asks for the library value, which the covariance already is
    let library = convert(
        &uncertain("ERROR 1\nFE56 FE57 -1.0"),
        &context_with_covariance(),
    )
    .unwrap();
    assert!(library.spec.get("overrides").is_none());
    assert_eq!(entry_status(&library, "ERROR"), vec!["noted"]);
    // a fission reaction is MT 18
    let fission = convert(
        &uncertain("ERROR 1\nU235 0 0.05"),
        &context_with_covariance(),
    )
    .unwrap();
    assert_eq!(fission.spec["overrides"][0]["mt"], 18);
    // no uncertainty block, or one without the cross-section channel: refused, nothing emitted
    let without = convert(&uncertain("ERROR 1\nFE56 FE57 0.1"), &context()).unwrap();
    assert!(without.spec.get("overrides").is_none());
    assert_eq!(entry_status(&without, "ERROR"), vec!["unsupported"]);
    let decay_only = convert(
        &uncertain("UNCTYPE 2\nERROR 1\nFE56 FE57 0.1"),
        &context_with_covariance(),
    )
    .unwrap();
    assert!(decay_only.spec.get("overrides").is_none());
    assert_eq!(entry_status(&decay_only, "ERROR"), vec!["unsupported"]);
    // a reaction ACTINV cannot name, or a malformed card
    for bad in [
        "ERROR 1\nFE56 NI56 0.1",
        "ERROR 2\nFE56 FE57 0.1",
        "ERROR 1\nFE56 FE57 -0.5",
    ] {
        let conversion = convert(&uncertain(bad), &context_with_covariance()).unwrap();
        assert_eq!(
            entry_status(&conversion, "ERROR"),
            vec!["unsupported"],
            "{bad}"
        );
    }
}

fn shielded(keywords: &str) -> String {
    deck_with(&format!("DENSITY 7.874\n{keywords}\n{RUN}"))
}

fn ctx_resonance() -> ImportContext {
    ImportContext {
        resonance: vec![hashed("fe56.endf", "d"), hashed("fe57.endf", "e")],
        ..context()
    }
}

fn ctx_table() -> ImportContext {
    ImportContext {
        self_shielding_table: Some(hashed("shield.json", "f")),
        ..context()
    }
}

#[test]
fn p155_ssfgeometry_with_resonance_files_maps_the_geometry() {
    let foil = convert(&shielded("SSFGEOMETRY 1 0.01"), &ctx_resonance()).unwrap();
    assert_eq!(
        foil.spec["self_shielding"],
        json!({"geometry": {
            "shape": "foil",
            "length_cm": 0.01,
            "density_g_cm3": 7.874,
            "resonance_files": [
                {"path": "fe56.endf", "sha256": "d".repeat(64)},
                {"path": "fe57.endf", "sha256": "e".repeat(64)},
            ],
        }})
    );
    assert_eq!(entry_status(&foil, "SSFGEOMETRY"), vec!["mapped"]);
    assert!(foil.report["required_additions"]
        .as_array()
        .unwrap()
        .is_empty());
    // wire and sphere; the cylinder also takes a height
    for (kind, shape) in [("2", "wire"), ("3", "sphere")] {
        let conversion = convert(
            &shielded(&format!("SSFGEOMETRY {kind} 0.5")),
            &ctx_resonance(),
        )
        .unwrap();
        assert_eq!(
            conversion.spec["self_shielding"]["geometry"]["shape"],
            shape
        );
    }
    let cylinder = convert(&shielded("SSFGEOMETRY 4 0.5 2.0"), &ctx_resonance()).unwrap();
    let geometry = &cylinder.spec["self_shielding"]["geometry"];
    assert_eq!(geometry["shape"], "cylinder");
    assert_eq!(geometry["height_cm"], 2.0);
    // SSFCHOOSE restricts it; SSFMASS and SSFFUEL give a composition ACTINV does not read
    let chosen = convert(
        &shielded("SSFCHOOSE 2 0 FE56 FE\nSSFMASS 1.0 1\n FE 100\nSSFGEOMETRY 1 0.01"),
        &ctx_resonance(),
    )
    .unwrap();
    assert_eq!(
        chosen.spec["self_shielding"]["geometry"]["choose"],
        json!(["Fe56", "Fe"])
    );
    assert_eq!(entry_status(&chosen, "SSFCHOOSE"), vec!["mapped"]);
    assert_eq!(entry_status(&chosen, "SSFMASS"), vec!["approximated"]);
    let fuel = convert(
        &shielded("SSFFUEL 1\nFE56 1.0E22\nSSFGEOMETRY 1 0.01"),
        &ctx_resonance(),
    )
    .unwrap();
    assert_eq!(entry_status(&fuel, "SSFFUEL"), vec!["approximated"]);
    // no DENSITY: the section is emitted and the density is listed as missing
    let bare = convert(
        &deck_with(&format!("SSFGEOMETRY 1 0.01\n{RUN}")),
        &ctx_resonance(),
    )
    .unwrap();
    let geometry = &bare.spec["self_shielding"]["geometry"];
    assert!(geometry.get("density_g_cm3").is_none());
    assert_eq!(
        bare.report["required_additions"][0]["field"],
        "self_shielding.geometry.density_g_cm3"
    );
}

#[test]
fn p155_self_shielding_without_its_option_names_it() {
    let geometry = convert(
        &shielded("SSFGEOMETRY 1 0.01\nSSFCHOOSE 1 0 FE\nSSFFUEL 1\nFE56 1.0E22"),
        &context(),
    )
    .unwrap();
    assert!(geometry.spec.get("self_shielding").is_none());
    for keyword in ["SSFGEOMETRY", "SSFCHOOSE", "SSFFUEL"] {
        assert_eq!(
            entry_status(&geometry, keyword),
            vec!["unsupported"],
            "{keyword}"
        );
        assert!(
            entry_detail(&geometry, keyword).contains("--resonance"),
            "{keyword}"
        );
    }
    let table = convert(
        &shielded("PROBTABLE 1 0\nSSFDILUTION 1\nFE56 1\n300 100.0"),
        &context(),
    )
    .unwrap();
    assert!(table.spec.get("self_shielding").is_none());
    for keyword in ["PROBTABLE", "SSFDILUTION"] {
        assert_eq!(
            entry_status(&table, keyword),
            vec!["unsupported"],
            "{keyword}"
        );
        assert!(
            entry_detail(&table, keyword).contains("--self-shielding-table"),
            "{keyword}"
        );
    }
    // a selection with no request and no option behind it
    let stray = convert(&shielded("SSFCHOOSE 1 0 FE"), &context()).unwrap();
    assert_eq!(entry_status(&stray, "SSFCHOOSE"), vec!["unsupported"]);
    // an option the deck never uses is reported as unused
    let idle = convert(&shielded("SSFCHOOSE 1 0 FE"), &ctx_resonance()).unwrap();
    assert_eq!(entry_status(&idle, "SSFCHOOSE"), vec!["noted"]);
    assert_eq!(idle.report["options_unused"], json!(["--resonance"]));
}

#[test]
fn p155_ssfgeometry_refuses_what_actinv_cannot_shield() {
    // a target type the manual does not define
    let kind = convert(&shielded("SSFGEOMETRY 7 0.01"), &ctx_resonance()).unwrap();
    assert_eq!(entry_status(&kind, "SSFGEOMETRY"), vec!["unsupported"]);
    assert!(kind.spec.get("self_shielding").is_none());
    // a cylinder without its height, a nonpositive length
    for bad in ["SSFGEOMETRY 4 0.5", "SSFGEOMETRY 1 0.0"] {
        let conversion = convert(&shielded(bad), &ctx_resonance()).unwrap();
        assert_eq!(
            entry_status(&conversion, "SSFGEOMETRY"),
            vec!["unsupported"],
            "{bad}"
        );
    }
    // FISPACT-II does not allow both models, and ACTINV takes one
    let both = ImportContext {
        self_shielding_table: Some(hashed("shield.json", "f")),
        ..ctx_resonance()
    };
    let conversion = convert(&shielded("SSFGEOMETRY 1 0.01\nPROBTABLE 1 0"), &both).unwrap();
    assert!(conversion.spec.get("self_shielding").is_none());
    assert_eq!(
        entry_status(&conversion, "SSFGEOMETRY"),
        vec!["unsupported"]
    );
    assert_eq!(entry_status(&conversion, "PROBTABLE"), vec!["unsupported"]);
    // a charged-particle problem has no self-shielding
    let proton = ImportContext {
        flux: Some(LoadedFlux {
            values: vec![1.0; 162],
            ..flux709()
        }),
        ..ctx_resonance()
    };
    let deck = format!("PROJECTILE 3\n{}", shielded("SSFGEOMETRY 1 0.01"));
    let conversion = convert(&deck, &proton).unwrap();
    assert!(conversion.spec.get("self_shielding").is_none());
    assert_eq!(
        entry_status(&conversion, "SSFGEOMETRY"),
        vec!["unsupported"]
    );
}

#[test]
fn p155_probtable_and_ssfdilution_with_a_table_map_the_table() {
    let conversion = convert(&shielded("PROBTABLE 1 0"), &ctx_table()).unwrap();
    assert_eq!(
        conversion.spec["self_shielding"],
        json!({"table": {"path": "shield.json", "sha256": "f".repeat(64)}})
    );
    assert_eq!(entry_status(&conversion, "PROBTABLE"), vec!["approximated"]);
    // FISPACT-II lists the highest-energy group first (group 1); ACTINV's index is 0-based and
    // ascending in energy, so group g of the 709 is index 709 - g
    let dilution = convert(
        &shielded("PROBTABLE 1 0\nSSFDILUTION 2\nFE56 2\n300 100.0 301 80.0\nFE57 1\n709 2.5"),
        &ctx_table(),
    )
    .unwrap();
    assert_eq!(
        dilution.spec["self_shielding"]["dilution_overrides"],
        json!({"Fe56": {"409": 100.0, "408": 80.0}, "Fe57": {"0": 2.5}})
    );
    assert_eq!(entry_status(&dilution, "SSFDILUTION"), vec!["mapped"]);
    assert!(entry_detail(&dilution, "SSFDILUTION").contains("709 - g"));
    // group 1 is the top group
    let top = convert(
        &shielded("PROBTABLE 1 0\nSSFDILUTION 1\nFE56 1\n1 10.0"),
        &ctx_table(),
    )
    .unwrap();
    assert_eq!(
        top.spec["self_shielding"]["dilution_overrides"],
        json!({"Fe56": {"708": 10.0}})
    );
    // SSFDILUTION alone selects the table mode
    let alone = convert(&shielded("SSFDILUTION 1\nFE56 1\n300 100.0"), &ctx_table()).unwrap();
    assert!(alone.spec["self_shielding"].get("table").is_some());
    // a group outside the library, a malformed card
    for bad in [
        "SSFDILUTION 1\nFE56 1\n710 10.0",
        "SSFDILUTION 2\nFE56 1\n300 10.0",
    ] {
        let conversion =
            convert(&shielded(&format!("PROBTABLE 1 0\n{bad}")), &ctx_table()).unwrap();
        assert_eq!(
            entry_status(&conversion, "SSFDILUTION"),
            vec!["unsupported"],
            "{bad}"
        );
        assert!(conversion.spec["self_shielding"]
            .get("dilution_overrides")
            .is_none());
    }
    // SSFCHOOSE names do not restrict a table
    let chosen = convert(&shielded("PROBTABLE 1 0\nSSFCHOOSE 1 0 FE56"), &ctx_table()).unwrap();
    assert_eq!(entry_status(&chosen, "SSFCHOOSE"), vec!["approximated"]);
}

#[test]
fn p155_misc_keywords_are_noted_or_refused_with_their_reasons() {
    for keyword in ["XSTHRESHOLD 1.0E-12", "DEPLETION 1 FE56", "COVARIANCE"] {
        let conversion = convert(&deck_with(&format!("{keyword}\n{RUN}")), &context()).unwrap();
        let name = keyword.split(' ').next().unwrap();
        assert_eq!(entry_status(&conversion, name), vec!["noted"], "{name}");
    }
    for keyword in [
        "READSF",
        "USESPALLATION 100.0 1\nPB204",
        "USEXSEXTRA",
        "IRON",
    ] {
        let conversion = convert(&deck_with(&format!("{keyword}\n{RUN}")), &context()).unwrap();
        let name = keyword.split(['\n', ' ']).next().unwrap();
        assert_eq!(
            entry_status(&conversion, name),
            vec!["unsupported"],
            "{name}"
        );
    }
    let iron = convert(&deck_with(&format!("IRON\n{RUN}")), &context()).unwrap();
    assert!(entry_detail(&iron, "IRON").contains("2023"));
    assert!(!entry_detail(&iron, "IRON").contains("background removal"));
    // RESULT is noted wherever it stands: a converted deck always runs its own inventory
    let own = convert(
        &deck_with(&format!("{RUN}\nPATH 1 MN54\nRESULT 1\nFE56 1.0E10")),
        &context(),
    )
    .unwrap();
    assert_eq!(entry_status(&own, "RESULT"), vec!["noted"]);
    let first = convert(
        &deck_with(&format!("RESULT 1\nFE56 1.0E10\n{RUN}")),
        &context(),
    )
    .unwrap();
    assert_eq!(entry_status(&first, "RESULT"), vec!["noted"]);
}

#[test]
fn p155_a_deck_without_the_new_keywords_converts_as_before() {
    // the options change nothing for a deck that does not use them
    let plain = convert(&deck_with(RUN), &context()).unwrap();
    let supplied = ImportContext {
        fission_yields: ctx_fission().fission_yields,
        self_shielding_table: ctx_table().self_shielding_table,
        resonance: ctx_resonance().resonance,
        ..context()
    };
    let with_options = convert(&deck_with(RUN), &supplied).unwrap();
    assert_eq!(plain.spec, with_options.spec);
    assert!(plain.report.get("options_unused").is_none());
    assert_eq!(
        with_options.report["options_unused"],
        json!(["--fission-yields", "--resonance", "--self-shielding-table"])
    );
}

// ---- P155 part 2: photon and damage keywords ----

fn photon_deck(keywords: &str) -> String {
    deck_with(&format!("{keywords}\n{RUN}"))
}

fn ctx_ggbins(text: &str) -> ImportContext {
    ImportContext {
        gamma_groups: Some(Ok(GammaGroupFile {
            path: "gg.txt".into(),
            text: text.into(),
        })),
        ..context()
    }
}

#[test]
fn p155_noxray_and_spek_set_the_photon_options() {
    let conversion = convert(&photon_deck("NOXRAY\nSPEK"), &context()).unwrap();
    assert_eq!(entry_status(&conversion, "NOXRAY"), vec!["mapped"]);
    assert_eq!(entry_status(&conversion, "SPEK"), vec!["approximated"]);
    assert_eq!(conversion.spec["photon"]["exclude_xrays"], json!(true));
    assert_eq!(
        conversion.spec["photon"]["missing_spectra"],
        json!("estimate")
    );
    let spek = entry_detail(&conversion, "SPEK");
    assert!(
        spek.contains("mean energy per decay mode") && spek.contains("lower and upper dose bounds"),
        "{spek}"
    );
    // no outputs list is written, so the default outputs carry the photon source
    assert!(conversion.spec.get("options").is_none());
    assert!(entry_detail(&conversion, "NOXRAY").contains("default outputs"));
    // the spec the importer builds validates (convert checks it) and a lone keyword stands alone
    let only = convert(&photon_deck("SPEK"), &context()).unwrap();
    assert!(only.spec["photon"].get("exclude_xrays").is_none());
    assert_eq!(only.counts.unsupported, 0);
    // neither keyword: no photon section at all
    let none = convert(&photon_deck(""), &context()).unwrap();
    assert!(none.spec.get("photon").is_none());
}

#[test]
fn p155_readgg_reads_the_ggbins_boundaries() {
    let text = "5\n1.0\n1.0E+05\n5.0E+05\n1.0E+06\n2.0E+06\n1.0E+07\n";
    let conversion = convert(&photon_deck("READGG"), &ctx_ggbins(text)).unwrap();
    assert_eq!(entry_status(&conversion, "READGG"), vec!["mapped"]);
    assert_eq!(
        conversion.spec["photon"]["group_structure"],
        json!("custom")
    );
    assert_eq!(
        conversion.spec["photon"]["group_boundaries_eV"],
        json!([1.0, 1.0e5, 5.0e5, 1.0e6, 2.0e6, 1.0e7])
    );
    // it replaces a GROUP selection, which says so
    let grouped = convert(&photon_deck("GROUP 1\nREADGG"), &ctx_ggbins(text)).unwrap();
    assert_eq!(grouped.spec["photon"]["group_structure"], json!("custom"));
    assert_eq!(entry_status(&grouped, "GROUP"), vec!["noted"]);
    // Fortran exponents and any whitespace layout read the same
    let fortran = convert(&photon_deck("READGG"), &ctx_ggbins("2 1.0D3 1.0D4 1.0D5")).unwrap();
    assert_eq!(
        fortran.spec["photon"]["group_boundaries_eV"],
        json!([1.0e3, 1.0e4, 1.0e5])
    );
}

#[test]
fn p155_readgg_refuses_a_missing_or_malformed_ggbins_file() {
    let cases: [(&str, &str); 7] = [
        ("", "is empty"),
        ("x 1 2", "group count"),
        ("2 1.0 abc 3.0", "non-numeric"),
        ("3 1.0 2.0 3.0", "declares 3 group"),
        ("2 1.0 3.0 2.0", "ascending"),
        ("2 0.0 1.0 2.0", "not positive"),
        ("2 -1.0 1.0 2.0", "not positive"),
    ];
    for (text, reason) in cases {
        let conversion = convert(&photon_deck("READGG"), &ctx_ggbins(text)).unwrap();
        assert_eq!(
            entry_status(&conversion, "READGG"),
            vec!["unsupported"],
            "{text}"
        );
        let detail = entry_detail(&conversion, "READGG");
        assert!(
            detail.contains("ggbins") && detail.contains(reason),
            "{text}: {detail}"
        );
        assert!(conversion.spec.get("photon").is_none(), "{text}");
    }
    // no entry in the files file, or a path that would not read
    let absent = convert(&photon_deck("READGG"), &context()).unwrap();
    let detail = entry_detail(&absent, "READGG");
    assert_eq!(entry_status(&absent, "READGG"), vec!["unsupported"]);
    assert!(
        detail.contains("ggbins") && detail.contains("--files"),
        "{detail}"
    );
    let unreadable = ImportContext {
        gamma_groups: Some(Err(
            "the ggbins file 'gg.txt' named by the files file was not found".into(),
        )),
        ..context()
    };
    let conversion = convert(&photon_deck("READGG"), &unreadable).unwrap();
    assert_eq!(entry_status(&conversion, "READGG"), vec!["unsupported"]);
    assert!(entry_detail(&conversion, "READGG").contains("not found"));
    // a ggbins entry no deck keyword uses changes nothing
    let idle = convert(&photon_deck(""), &ctx_ggbins("2 1 2 3")).unwrap();
    assert!(idle.spec.get("photon").is_none());
}

/// A damage table 2 built at these energies (element -> eV).
fn ctx_damage(energies: Option<&[(&str, f64)]>) -> ImportContext {
    ImportContext {
        damage: Some(hashed("damage.json", "a")),
        damage_energies_ev: energies.map(|list| {
            list.iter()
                .map(|(symbol, energy)| (symbol.to_string(), *energy))
                .collect()
        }),
        ..context()
    }
}

/// A two-element deck (iron and chromium) with the keywords in the initial section.
fn steel_deck(keywords: &str) -> String {
    format!("FISPACT\n* t\nMASS 1E-3 2\n FE 90 CR 10\n{keywords}\n{RUN}\nEND\n")
}

#[test]
fn p155_alldispen_and_atdispen_map_against_a_table_2() {
    let table = ctx_damage(Some(&[("Fe", 40.0), ("Cr", 30.0)]));
    // the per-element value overrides the all-element value, in either order
    for keywords in [
        "ALLDISPEN 30\nATDISPEN 1 FE 40.0",
        "ATDISPEN 1 FE 40.0\nALLDISPEN 30",
    ] {
        let conversion = convert(&steel_deck(keywords), &table).unwrap();
        assert_eq!(
            entry_status(&conversion, "ALLDISPEN"),
            vec!["mapped"],
            "{keywords}"
        );
        assert_eq!(
            entry_status(&conversion, "ATDISPEN"),
            vec!["mapped"],
            "{keywords}"
        );
        assert_eq!(
            conversion.spec["damage"],
            json!({
                "table": {"path": "damage.json", "sha256": "a".repeat(64)},
                "displacement_energy_eV": {"Cr": 30.0, "Fe": 40.0},
            }),
            "{keywords}"
        );
    }
    // an element the deck gives no energy for takes the table's value, and the report says so
    let partial = convert(&steel_deck("ATDISPEN 1 Fe 40"), &table).unwrap();
    assert_eq!(
        partial.spec["damage"]["displacement_energy_eV"]["Cr"],
        json!(30.0)
    );
    assert_eq!(entry_status(&partial, "ATDISPEN"), vec!["approximated"]);
    assert!(entry_detail(&partial, "ATDISPEN")
        .contains("Cr 30 eV (the energy the table was built with)"));
    // the same table with the default energy it matches is mapped
    let matching = ctx_damage(Some(&[("Fe", 40.0), ("Cr", 40.0)]));
    let defaulted = convert(&steel_deck("ATDISPEN 1 Fe 40"), &matching).unwrap();
    assert_eq!(entry_status(&defaulted, "ATDISPEN"), vec!["mapped"]);
    // an element the material lacks is not written
    let extra = convert(&steel_deck("ALLDISPEN 40\nATDISPEN 1 W 55"), &matching).unwrap();
    assert_eq!(
        extra.spec["damage"]["displacement_energy_eV"]
            .as_object()
            .unwrap()
            .len(),
        2
    );
    assert!(entry_detail(&extra, "ATDISPEN").contains("not written"));
}

#[test]
fn p155_a_table_1_records_no_energy_so_the_deck_value_applies() {
    let conversion = convert(
        &deck_with(&format!("ALLDISPEN 35\n{RUN}")),
        &ctx_damage(None),
    )
    .unwrap();
    assert_eq!(entry_status(&conversion, "ALLDISPEN"), vec!["mapped"]);
    assert_eq!(
        conversion.spec["damage"]["displacement_energy_eV"],
        json!({"Fe": 35.0})
    );
    assert!(entry_detail(&conversion, "ALLDISPEN").contains("table-1"));
    // an element the deck does not give takes FISPACT-II's own default (table 8, else 25 eV)
    let steel = convert(&steel_deck("ATDISPEN 1 Cr 41"), &ctx_damage(None)).unwrap();
    assert_eq!(
        steel.spec["damage"]["displacement_energy_eV"],
        json!({"Cr": 41.0, "Fe": 40.0})
    );
    assert_eq!(entry_status(&steel, "ATDISPEN"), vec!["mapped"]);
}

#[test]
fn p155_a_mismatched_displacement_energy_names_the_build_command() {
    let table = ctx_damage(Some(&[("Fe", 40.0), ("Cr", 40.0)]));
    let conversion = convert(&steel_deck("ALLDISPEN 30\nATDISPEN 1 Fe 45"), &table).unwrap();
    for keyword in ["ALLDISPEN", "ATDISPEN"] {
        assert_eq!(entry_status(&conversion, keyword), vec!["unsupported"]);
        let detail = entry_detail(&conversion, keyword);
        for word in ["build-damage", "kinematic", "displacement-energy"] {
            assert!(detail.contains(word), "{keyword}: {detail}");
        }
        assert!(
            detail.contains(
                "--method kinematic --displacement-energy Cr=30 --displacement-energy Fe=45"
            ),
            "{detail}"
        );
    }
    assert!(conversion.spec.get("damage").is_none());
    assert_eq!(conversion.counts.unsupported, 2);
}

#[test]
fn p156_displacement_energies_without_a_table_use_the_catalog_table() {
    let catalog = actinv_data::catalog::embedded_catalog().unwrap();
    let sha256 = catalog
        .artifact("tendl-2025-neutron-damage")
        .unwrap()
        .sha256
        .clone();
    // not installed: the deck's energies are written and the run compares them
    let conversion = convert(&steel_deck("ALLDISPEN 40"), &context()).unwrap();
    assert_eq!(entry_status(&conversion, "ALLDISPEN"), vec!["mapped"]);
    let detail = entry_detail(&conversion, "ALLDISPEN");
    assert!(
        detail.contains("catalog:tendl-2025-neutron-damage") && detail.contains("at run time"),
        "{detail}"
    );
    assert_eq!(
        conversion.spec["damage"],
        json!({
            "table": {"path": "catalog:tendl-2025-neutron-damage", "sha256": sha256},
            "displacement_energy_eV": {"Cr": 40.0, "Fe": 40.0},
        })
    );
    // an element the deck omits is left to the table, and the entry says so
    let partial = convert(&steel_deck("ATDISPEN 1 Fe 40"), &context()).unwrap();
    assert_eq!(entry_status(&partial, "ATDISPEN"), vec!["approximated"]);
    assert!(entry_detail(&partial, "ATDISPEN").contains("Cr, which takes the table's energy"));
    assert_eq!(
        partial.spec["damage"]["displacement_energy_eV"],
        json!({"Fe": 40.0})
    );
    // installed: the energies are compared at import, as for --damage
    let installed = ImportContext {
        damage_energies_ev: Some(
            [("Fe".to_string(), 40.0), ("Cr".to_string(), 40.0)]
                .into_iter()
                .collect(),
        ),
        ..context()
    };
    let matching = convert(&steel_deck("ALLDISPEN 40"), &installed).unwrap();
    assert_eq!(entry_status(&matching, "ALLDISPEN"), vec!["mapped"]);
    assert_eq!(
        matching.spec["damage"]["table"]["path"],
        "catalog:tendl-2025-neutron-damage"
    );
    let mismatched = convert(&steel_deck("ALLDISPEN 30"), &installed).unwrap();
    assert_eq!(entry_status(&mismatched, "ALLDISPEN"), vec!["unsupported"]);
    assert!(mismatched.spec.get("damage").is_none());
    // no keyword and no table: nothing is added
    let plain = convert(&steel_deck(""), &context()).unwrap();
    assert!(plain.spec.get("damage").is_none());
}

#[test]
fn p156_a_charged_particle_deck_without_a_table_still_needs_one() {
    let deck = "PROJECTILE 3\nFISPACT\n* t\nMASS 1E-3 1\n FE 100\nALLDISPEN 40\nFLUX 1E10\nTIME 1 HOURS ATOMS\nEND\n";
    let ctx = ImportContext {
        flux: Some(LoadedFlux {
            values: vec![1.0; 162],
            ..flux709()
        }),
        ..context()
    };
    let conversion = convert(deck, &ctx).unwrap();
    assert_eq!(entry_status(&conversion, "ALLDISPEN"), vec!["unsupported"]);
    assert!(entry_detail(&conversion, "ALLDISPEN").contains("--damage"));
    assert!(conversion.spec.get("damage").is_none());
}

#[test]
fn p155_a_damage_table_without_the_keywords_uses_the_default_energies() {
    // FISPACT-II computes displacement rates with its table 8 energies when no keyword gives any
    let table1 = convert(&steel_deck(""), &ctx_damage(None)).unwrap();
    assert_eq!(
        table1.spec["damage"]["displacement_energy_eV"],
        json!({"Cr": 40.0, "Fe": 40.0})
    );
    assert_eq!(entry_status(&table1, "DISPLACEMENT"), vec!["mapped"]);
    assert!(entry_detail(&table1, "DISPLACEMENT").contains("neither ALLDISPEN nor ATDISPEN"));
    // a table 2 built at other energies keeps its own, reported as approximated
    let table2 = convert(
        &steel_deck(""),
        &ctx_damage(Some(&[("Fe", 40.0), ("Cr", 35.0)])),
    )
    .unwrap();
    assert_eq!(
        table2.spec["damage"]["displacement_energy_eV"],
        json!({"Cr": 35.0, "Fe": 40.0})
    );
    assert_eq!(entry_status(&table2, "DISPLACEMENT"), vec!["approximated"]);
    // an element outside table 8 gets 25 eV
    let other = convert(
        "FISPACT\n* t\nMASS 1E-3 1\n NA 100\nFLUX 1E10\nTIME 1 HOURS ATOMS\nEND\n",
        &ctx_damage(None),
    )
    .unwrap();
    assert_eq!(
        other.spec["damage"]["displacement_energy_eV"],
        json!({"Na": 25.0})
    );
}

#[test]
fn p155_a_fuel_deck_takes_its_elements_from_the_nuclides() {
    let deck = "FISPACT\n* t\nFUEL 2\n FE56 1E20 CR52 1E19\nFLUX 1E10\nTIME 1 HOURS ATOMS\nEND\n";
    let conversion = convert(deck, &ctx_damage(Some(&[("Fe", 40.0), ("Cr", 40.0)]))).unwrap();
    assert_eq!(
        conversion.spec["damage"]["displacement_energy_eV"],
        json!({"Cr": 40.0, "Fe": 40.0})
    );
}

#[test]
fn p155_malformed_displacement_keywords_are_unsupported() {
    for bad in [
        "ALLDISPEN",
        "ALLDISPEN -3",
        "ALLDISPEN 20 30",
        "ATDISPEN 2 FE 40",
        "ATDISPEN 1 FE12 40",
        "ATDISPEN 1 FE zero",
        "ATDISPEN 0",
    ] {
        let conversion = convert(&steel_deck(bad), &ctx_damage(None)).unwrap();
        let keyword = bad.split_whitespace().next().unwrap();
        assert_eq!(
            entry_status(&conversion, keyword),
            vec!["unsupported"],
            "{bad}"
        );
    }
}

#[test]
fn p155_parse_gamma_groups_checks_the_format() {
    assert_eq!(parse_gamma_groups("1\n1.0\n2.0\n").unwrap(), vec![1.0, 2.0]);
    assert!(parse_gamma_groups("1\n1.0\n2.0\n3.0\n").is_err());
    assert!(parse_gamma_groups("0\n1.0\n").is_err());
    assert!(parse_gamma_groups("1 2.0 2.0").is_err());
}
