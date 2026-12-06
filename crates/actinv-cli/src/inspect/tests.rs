use super::decay_query::{mode_daughter, mode_label};
use super::library_query::{structure_name, LibraryIndex};
use super::xs_query::spectrum_flux;
use super::*;
use actinv_core::report::render_table;
use actinv_core::spec::Spectrum;
use actinv_data::decay::Nuclide;
use actinv_data::decay::{DiscreteRadiation, Mode, Spectrum as DecaySpectrum};
use actinv_data::fission::{FissionYields, NuclideKey};
use actinv_data::fission::{YieldTable, YieldValue};
use actinv_data::library::{Library, Row};
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "actinv-inspect-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

fn line(energy: f64, intensity: f64) -> DiscreteRadiation {
    DiscreteRadiation {
        energy,
        d_energy: 0.0,
        rtyp: 0.0,
        transition_type: 0.0,
        intensity,
        d_intensity: 0.0,
        pair_intensity: 0.0,
        d_pair_intensity: 0.0,
        conversion_total: 0.0,
        d_conversion_total: 0.0,
        conversion_k: 0.0,
        d_conversion_k: 0.0,
        conversion_l: 0.0,
        d_conversion_l: 0.0,
    }
}

fn mode(rtyp: f64, rfs: f64, br: f64) -> Mode {
    Mode {
        rtyp,
        rfs,
        q: 2.8e6,
        dq: 0.0,
        br,
        dbr: 0.0,
    }
}

fn co60() -> Nuclide {
    Nuclide {
        mat: 2725,
        za: 27060,
        awr: 59.0,
        liso: 0,
        nst: 0,
        half_life: 1.66e8,
        d_half_life: 1.0e4,
        energies: vec![9.6e4, 0.0, 2.5e6, 0.0, 0.0, 0.0],
        modes: vec![mode(1.0, 0.0, 1.0)],
        spectra: vec![DecaySpectrum {
            styp: 0.0,
            lcon: 0,
            lcov: 0,
            fd: 1.0,
            d_fd: 0.0,
            average_energy: 2.5e6,
            d_average_energy: 0.0,
            fc: 0.0,
            d_fc: 0.0,
            discrete: vec![line(1.1732e6, 0.9985), line(1.3325e6, 0.9998)],
            continuous: None,
        }],
    }
}

fn u238() -> Nuclide {
    Nuclide {
        mat: 9237,
        za: 92238,
        awr: 236.0,
        liso: 0,
        nst: 0,
        half_life: 1.41e17,
        d_half_life: 0.0,
        energies: vec![0.0, 0.0, 1.0e3, 0.0, 4.2e6, 0.0],
        modes: vec![mode(4.0, 0.0, 1.0), mode(6.0, 0.0, 5.0e-7)],
        spectra: Vec::new(),
    }
}

fn fe57_stable() -> Nuclide {
    Nuclide {
        mat: 2631,
        za: 26057,
        awr: 56.0,
        liso: 0,
        nst: 1,
        half_life: 0.0,
        d_half_life: 0.0,
        energies: Vec::new(),
        modes: Vec::new(),
        spectra: Vec::new(),
    }
}

fn decay_table() -> HashMap<(i32, i32), Nuclide> {
    [co60(), u238(), fe57_stable()]
        .into_iter()
        .map(|nuclide| ((nuclide.za, nuclide.liso), nuclide))
        .collect()
}

#[test]
fn request_parsing_accepts_each_subcommand() {
    let request = parse_request(&args(&[
        "decay", "d.endf", "Co60", "U238", "--table", "--out", "o.json",
    ]))
    .unwrap();
    assert_eq!(
        request.command,
        Command::Decay {
            path: "d.endf".into(),
            nuclides: vec!["Co60".into(), "U238".into()],
        }
    );
    assert!(request.table);
    assert_eq!(request.out.as_deref(), Some("o.json"));

    let request = parse_request(&args(&[
        "xs",
        "lib.npz",
        "--target",
        "Fe56",
        "--mt",
        "102",
        "--spectrum",
        "s.json",
    ]))
    .unwrap();
    assert_eq!(
        request.command,
        Command::Xs {
            path: "lib.npz".into(),
            target: Some("Fe56".into()),
            mt: Some(102),
            spectrum: Some("s.json".into()),
        }
    );
    assert!(!request.table);

    let request = parse_request(&args(&[
        "yields",
        "u235.endf",
        "--energy",
        "1.4e7",
        "--cumulative",
    ]))
    .unwrap();
    assert_eq!(
        request.command,
        Command::Yields {
            paths: vec!["u235.endf".into()],
            parent: None,
            energy: Some(1.4e7),
            cumulative: true,
        }
    );
    assert_eq!(
        parse_request(&args(&["groups", "fispact-709"]))
            .unwrap()
            .command,
        Command::Groups {
            name: "fispact-709".into()
        }
    );
    assert_eq!(
        parse_request(&args(&["library", "lib.npz"]))
            .unwrap()
            .command,
        Command::Library {
            path: "lib.npz".into()
        }
    );
}

#[test]
fn request_parsing_rejects_malformed_command_lines() {
    for bad in [
        vec![],
        vec!["bogus"],
        vec!["decay"],
        vec!["decay", "d.endf", "--bogus"],
        vec!["xs"],
        vec!["xs", "a.npz", "b.npz"],
        vec!["xs", "a.npz", "--mt", "x"],
        vec!["xs", "a.npz", "--mt"],
        vec!["xs", "a.npz", "--mt", "1", "--mt", "2"],
        vec!["yields", "y.endf", "--energy", "-1"],
        vec!["yields", "y.endf", "--energy", "nan"],
        vec!["yields"],
        vec!["groups"],
        vec!["library", "a.npz", "b.npz"],
    ] {
        assert!(parse_request(&args(&bad)).is_err(), "{bad:?}");
    }
}

#[test]
fn table_rendering_is_fixed_width() {
    let table = Table {
        title: "T".into(),
        headers: vec!["Name".into(), "Value".into()],
        rows: vec![
            vec!["a".into(), "1".into()],
            vec!["longer".into(), "22".into()],
        ],
    };
    assert_eq!(
        render_table(&table),
        "T\nName    Value\n------  -----\na       1\nlonger  22"
    );
    let two = render_tables(&[table.clone(), table]);
    assert_eq!(two.matches("Name").count(), 2);
    assert!(two.contains("22\n\nT\n"));
}

#[test]
fn decay_report_has_modes_daughters_and_gamma_totals() {
    let output = decay_report(&decay_table(), &args(&["Co60"]), "decay.endf").unwrap();
    let json = &output.json;
    assert_eq!(json["schema"], "actinv-inspect-decay-1");
    assert_eq!(json["count"], 1);
    let co = &json["nuclides"][0];
    assert_eq!(co["nuclide"], "Co60");
    assert_eq!(co["stable"], false);
    assert_eq!(co["half_life_s"], 1.66e8);
    assert_eq!(co["modes"][0]["type"], "beta-");
    assert_eq!(co["modes"][0]["branching_ratio"], 1.0);
    assert_eq!(co["modes"][0]["daughter"], "Ni60");
    assert_eq!(co["modes"][0]["daughter_za"], 28060);
    assert_eq!(co["mean_energy_eV"]["beta"], 9.6e4);
    assert_eq!(co["mean_energy_eV"]["gamma"], 2.5e6);
    assert_eq!(co["gamma"]["discrete_lines"], 2);
    let total = co["gamma"]["total_energy_eV_per_decay"].as_f64().unwrap();
    let expected = 1.1732e6 * 0.9985 + 1.3325e6 * 0.9998;
    assert!((total - expected).abs() < 1e-6 * expected);
    assert_eq!(co["spectra"][0]["type"], "gamma");

    let table = render_tables(&output.tables);
    assert!(table.starts_with("Decay data: decay.endf\nNuclide"));
    assert!(table.contains("Co60"));
    assert!(table.contains("beta- 100.0000%"));
}

#[test]
fn estimated_spectrum_option_parses_with_a_group_structure() {
    let request =
        parse_request(&args(&["decay", "d.endf", "Co60", "--estimated-spectrum"])).unwrap();
    let Command::DecayEstimatedSpectrum {
        structure,
        boundaries_ev,
        ..
    } = request.command
    else {
        panic!("expected the estimated-spectrum command");
    };
    assert_eq!(structure, "fispact-24");
    assert_eq!(boundaries_ev, actinv_core::photon::FISPACT_24_BOUNDARIES_EV);
    let request = parse_request(&args(&[
        "decay",
        "d.endf",
        "--estimated-spectrum",
        "--group-boundaries-eV",
        "0,1e5,1e6",
    ]))
    .unwrap();
    let Command::DecayEstimatedSpectrum {
        structure,
        boundaries_ev,
        ..
    } = request.command
    else {
        panic!("expected the estimated-spectrum command");
    };
    assert_eq!(structure, "custom");
    assert_eq!(boundaries_ev, vec![0.0, 1.0e5, 1.0e6]);
    for bad in [
        vec!["decay", "d.endf", "--group-structure", "steiner-22"],
        vec![
            "decay",
            "d.endf",
            "--estimated-spectrum",
            "--group-structure",
            "custom",
        ],
        vec![
            "decay",
            "d.endf",
            "--estimated-spectrum",
            "--group-structure",
            "nope",
        ],
        vec![
            "decay",
            "d.endf",
            "--estimated-spectrum",
            "--group-boundaries-eV",
            "5,1",
        ],
    ] {
        assert!(parse_request(&args(&bad)).is_err(), "{bad:?}");
    }
}

#[test]
fn estimated_spectrum_report_sits_beside_the_evaluated_spectrum() {
    let boundaries = actinv_core::photon::FISPACT_24_BOUNDARIES_EV;
    let output = estimated_spectrum_report(
        &decay_table(),
        &args(&["Co60", "U238"]),
        "decay.endf",
        "fispact-24",
        &boundaries,
    )
    .unwrap();
    let json = &output.json;
    assert_eq!(json["schema"], "actinv-inspect-decay-estimated-spectrum-1");
    assert_eq!(json["count"], 2);
    let co = &json["nuclides"][0];
    assert_eq!(co["nuclide"], "Co60");
    assert_eq!(co["estimate"]["decay_mode"], "beta-minus");
    assert_eq!(co["estimate"]["e_max_eV"], 1.92e5);
    let intervals = co["estimate"]["allowed_intervals_eV"].as_array().unwrap();
    // one interval per group whose lower edge lies below the cap, each clipped to it
    let e_cap = co["estimate"]["e_cap_eV"].as_f64().unwrap();
    let below_cap = boundaries.windows(2).filter(|w| w[0] < e_cap).count();
    assert_eq!(intervals.len(), below_cap);
    assert!(intervals.iter().all(|i| i[1].as_f64().unwrap() <= e_cap));
    assert_eq!(intervals[0], json!([0.0, 1.0e4]));
    let groups = co["estimate"]["spectrum"]["groups"].as_array().unwrap();
    assert_eq!(groups.len(), boundaries.len() - 1);
    let energy: f64 = groups
        .iter()
        .map(|g| g["energy_eV_per_decay"].as_f64().unwrap())
        .sum();
    assert!((energy - 2.5e6).abs() < 1e-9 * 2.5e6, "{energy}");
    // The evaluated spectrum is scaled to the same mean energy.
    let evaluated = co["evaluated"]["energy_eV_per_decay"].as_f64().unwrap();
    assert!((evaluated - 2.5e6).abs() < 1e-9 * 2.5e6, "{evaluated}");
    // An alpha emitter without a spectrum has an estimate and no evaluated spectrum.
    let u = &json["nuclides"][1];
    assert_eq!(u["estimate"]["decay_mode"], "other");
    assert_eq!(u["estimate"]["e_max_manual_eV"], 5.0e6);
    // the manual 5 MeV is capped by the decay Q-value
    let q_cap = u["estimate"]["q_cap_eV"].as_f64().unwrap();
    assert_eq!(
        u["estimate"]["e_max_eV"].as_f64().unwrap(),
        q_cap.min(5.0e6)
    );
    assert!(u["evaluated"].is_null());
    let table = render_tables(&output.tables);
    assert!(table.contains("Estimated photon spectrum of Co60"));
}

#[test]
fn decay_report_handles_all_nuclides_stable_and_fission_modes() {
    let output = decay_report(&decay_table(), &[], "decay.endf").unwrap();
    assert_eq!(output.json["count"], 3);
    let names: Vec<&str> = output.json["nuclides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["nuclide"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Fe57", "Co60", "U238"]);
    let fe = &output.json["nuclides"][0];
    assert_eq!(fe["stable"], true);
    assert!(fe["half_life_s"].is_null());
    let u = &output.json["nuclides"][2];
    assert_eq!(u["modes"][0]["type"], "alpha");
    assert_eq!(u["modes"][0]["daughter"], "Th234");
    assert_eq!(u["modes"][1]["type"], "SF");
    assert!(u["modes"][1]["daughter"].is_null());
    assert!(render_tables(&output.tables).contains("stable"));
}

#[test]
fn decay_report_rejects_unknown_and_element_names() {
    let table = decay_table();
    let missing = decay_report(&table, &args(&["Mn54"]), "d").err().unwrap();
    assert!(missing.contains("Mn54") && missing.contains("not in d"));
    let element = decay_report(&table, &args(&["Fe"]), "d").err().unwrap();
    assert!(element.contains("explicit nuclide"));
}

#[test]
fn multi_particle_decay_modes_resolve_daughters() {
    // 1.5: beta- then neutron emission.
    assert_eq!(mode_label(1.5), "beta- + n");
    assert_eq!(mode_daughter(36090, 1.5, 0.0), Some((37089, 0)));
    assert_eq!(mode_daughter(73182, 3.0, 1.0), Some((73182, 1)));
    assert_eq!(mode_daughter(98252, 6.0, 0.0), None);
}

fn toy_library() -> Library {
    // Target 0 = Fe56 (n,g) and (n,2n); target 1 = Ni58 (n,p).
    Library {
        rows: vec![
            Row {
                target: 0,
                mt: 102,
                zap: 26057,
                lfs: 0,
                lmf: 3,
            },
            Row {
                target: 0,
                mt: 16,
                zap: 26055,
                lfs: 0,
                lmf: 3,
            },
            Row {
                target: 1,
                mt: 103,
                zap: 27058,
                lfs: 1,
                lmf: 3,
            },
        ],
        sig: vec![2.0, 4.0, 0.0, 1.0, 0.5, 0.0],
        ngroups: 2,
        bounds: vec![1.0, 10.0, 100.0],
    }
}

fn toy_index() -> LibraryIndex {
    LibraryIndex::from_value(json!({
        "schema": "actinv-library-index-1",
        "projectile": "neutron",
        "groups": "toy",
        "temperature_K": 293.6,
        "sha256_npz": "abc",
        "targets": [{"za": 26056, "liso": 0}, {"za": 28058, "liso": 0}],
    }))
}

fn toy_spectrum() -> Spectrum {
    serde_json::from_value(json!({
        "structure": "custom",
        "boundaries_eV": [1.0, 10.0, 100.0],
        "flux_per_group": [1.0, 3.0],
    }))
    .unwrap()
}

#[test]
fn xs_report_lists_reactions_and_collapses_a_spectrum() {
    let library = toy_library();
    let index = toy_index();
    let selection = XsSelection {
        target: Some(0),
        target_label: Some("Fe56".into()),
        mt: Some(102),
    };
    let output = xs_report(
        &library,
        Some(&index),
        "lib.npz",
        &selection,
        Some(&toy_spectrum()),
    )
    .unwrap();
    let json = &output.json;
    assert_eq!(json["schema"], "actinv-inspect-xs-1");
    assert_eq!(json["energy_structure"], "toy");
    assert_eq!(json["projectile"], "neutron");
    assert_eq!(json["reaction_count"], 1);
    assert_eq!(json["group_cross_sections_included"], true);
    assert_eq!(json["group_bounds_eV"], json!([1.0, 10.0, 100.0]));
    let reaction = &json["reactions"][0];
    assert_eq!(reaction["target"], "Fe56");
    assert_eq!(reaction["mt"], 102);
    assert_eq!(reaction["label"], "(x,g)");
    assert_eq!(reaction["product"], "Fe57");
    assert_eq!(reaction["group_count"], 2);
    assert_eq!(reaction["cross_section_b"], json!([2.0, 4.0]));
    // (2*1 + 4*3) / 4 = 3.5 b; total flux 4; rate = 3.5e-24 * 4.
    assert_eq!(reaction["one_group_xs_b"], 3.5);
    let rate = reaction["reaction_rate_per_target_atom_per_s"]
        .as_f64()
        .unwrap();
    assert!((rate - 1.4e-23).abs() < 1e-36);
    assert_eq!(json["spectrum"]["total_flux_cm2_s"], 4.0);

    let table = render_tables(&output.tables);
    assert!(table.starts_with("Group cross sections: Fe56 MT=102 (2 groups, toy)\nGroup"));
    assert!(table.contains("Flux"));
    assert!(table.contains("One-group xs (b)"));
    assert!(table.contains("3.500000e0"));
}

#[test]
fn xs_report_without_target_summarizes_without_group_values() {
    let library = toy_library();
    let index = toy_index();
    let selection = XsSelection {
        target: None,
        target_label: None,
        mt: None,
    };
    let output = xs_report(&library, Some(&index), "lib.npz", &selection, None).unwrap();
    let json = &output.json;
    assert_eq!(json["reaction_count"], 3);
    assert_eq!(json["group_cross_sections_included"], false);
    assert!(json["reactions"][0].get("cross_section_b").is_none());
    assert!(json["reactions"][0].get("one_group_xs_b").is_none());
    assert!(json.get("spectrum").is_none());
    assert_eq!(json["reactions"][2]["target"], "Ni58");
    assert_eq!(json["reactions"][2]["product"], "Co58m1");
    assert_eq!(json["reactions"][1]["nonzero_groups"], 1);
    assert_eq!(json["reactions"][1]["max_cross_section_b"], 1.0);
    let table = render_tables(&output.tables);
    assert!(table.starts_with("Reactions: lib.npz (toy)\nTarget"));
    assert!(table.contains("Ni58"));
    assert!(!table.contains("Rate"));
}

#[test]
fn xs_report_rejects_empty_selection_and_bad_spectra() {
    let library = toy_library();
    let none = XsSelection {
        target: Some(0),
        target_label: Some("Fe56".into()),
        mt: Some(103),
    };
    let error = xs_report(&library, None, "lib.npz", &none, None)
        .err()
        .unwrap();
    assert!(error.contains("no reactions match target Fe56 and MT 103"));

    let any = XsSelection {
        target: None,
        target_label: None,
        mt: None,
    };
    let short: Spectrum = serde_json::from_value(json!({
        "structure": "custom",
        "boundaries_eV": [1.0, 10.0],
        "flux_per_group": [1.0],
    }))
    .unwrap();
    let error = xs_report(&library, None, "lib.npz", &any, Some(&short))
        .err()
        .unwrap();
    assert!(error.contains("1 group fluxes"));
    let moved: Spectrum = serde_json::from_value(json!({
        "structure": "custom",
        "boundaries_eV": [1.0, 10.0, 200.0],
        "flux_per_group": [1.0, 1.0],
    }))
    .unwrap();
    let error = xs_report(&library, None, "lib.npz", &any, Some(&moved))
        .err()
        .unwrap();
    assert!(error.contains("boundaries_eV differ"));
}

#[test]
fn targets_resolve_by_name_or_index() {
    let targets = [(26056, 0), (28058, 0), (73182, 2)];
    assert_eq!(resolve_target("Fe56", Some(&targets)).unwrap(), 0);
    assert_eq!(resolve_target("Ta182m2", Some(&targets)).unwrap(), 2);
    assert_eq!(resolve_target("1", Some(&targets)).unwrap(), 1);
    assert!(resolve_target("3", Some(&targets)).is_err());
    assert!(resolve_target("Co59", Some(&targets))
        .unwrap_err()
        .contains("not in the library"));
    assert!(resolve_target("Fe56", None)
        .unwrap_err()
        .contains("library index"));
    assert!(resolve_target("Fe", Some(&targets)).is_err());
    assert_eq!(resolve_target("7", None).unwrap(), 7);
}

#[test]
fn structure_name_prefers_the_index_then_falls_back() {
    let index = toy_index();
    assert_eq!(structure_name(2, &[1.0, 10.0, 100.0], Some(&index)), "toy");
    assert_eq!(structure_name(2, &[1.0, 10.0, 100.0], None), "custom");
    let named = GroupStructure::fispact_709().unwrap();
    assert_eq!(
        structure_name(709, &named.boundaries_ev, None),
        "fispact-709"
    );
}

#[test]
fn library_report_summarizes_rows_and_index_fields() {
    let library = toy_library();
    let index = toy_index();
    let output = library_report(
        &library.rows,
        library.ngroups,
        &library.bounds,
        Some(&index),
        "lib.npz",
    );
    let json = &output.json;
    assert_eq!(json["schema"], "actinv-inspect-library-1");
    assert_eq!(json["index_file"], "lib_index.json");
    assert_eq!(json["targets"], 2);
    assert_eq!(json["targets_with_reactions"], 2);
    assert_eq!(json["reactions"], 3);
    assert_eq!(json["reactions_by_mt"]["102"], 1);
    assert_eq!(json["group_count"], 2);
    assert_eq!(json["energy_structure"], "toy");
    assert_eq!(json["energy_range_eV"], json!([1.0, 100.0]));
    assert_eq!(json["projectile"], "neutron");
    assert_eq!(json["projectile_declared"], true);
    assert_eq!(json["index"]["sha256_npz"], "abc");
    assert_eq!(json["index"]["temperature_K"], 293.6);
    assert_eq!(json["index_array_lengths"]["targets"], 2);
    assert_eq!(json["target_names"], json!(["Fe56", "Ni58"]));
    let table = render_tables(&output.tables);
    assert!(table.starts_with("Activation library\nField"));
    assert!(table.contains("index.sha256_npz"));
    assert!(table.contains("MT 102 (x,g)"));

    let bare = library_report(&library.rows, 2, &library.bounds, None, "lib.npz");
    assert_eq!(bare.json["targets"], 2);
    assert_eq!(bare.json["projectile_declared"], false);
    assert!(bare.json["index_file"].is_null());
    assert_eq!(bare.json["energy_structure"], "custom");
}

fn yield_table(energy_ev: f64, products: &[(NuclideKey, f64, f64)]) -> YieldTable {
    let products: BTreeMap<_, _> = products
        .iter()
        .map(|&(key, value, uncertainty)| (key, YieldValue { value, uncertainty }))
        .collect();
    YieldTable {
        energy_ev,
        sum: products.values().map(|value| value.value).sum(),
        products,
    }
}

fn toy_yields() -> FissionYields {
    FissionYields {
        parent: (92235, 0),
        awr: 233.0,
        independent: vec![
            yield_table(
                0.0253,
                &[((53135, 0), 0.02, 0.002), ((54135, 0), 0.01, 0.001)],
            ),
            yield_table(2.0e6, &[((53135, 0), 0.04, 0.004)]),
        ],
        cumulative: vec![
            yield_table(0.0253, &[((53135, 0), 0.06, 0.006)]),
            yield_table(2.0e6, &[((53135, 0), 0.08, 0.008)]),
        ],
    }
}

#[test]
fn yields_report_lists_tables_and_interpolates() {
    let parsed = vec![("u235.endf".to_owned(), toy_yields())];
    let all = yields_report(&parsed, None, None, false).unwrap();
    assert_eq!(all.json["schema"], "actinv-inspect-yields-1");
    assert_eq!(all.json["kind"], "independent");
    let parent = &all.json["parents"][0];
    assert_eq!(parent["parent"], "U235");
    assert_eq!(parent["energies"][0]["product_count"], 2);
    assert_eq!(parent["energies"][1]["products"][0]["nuclide"], "I135");
    assert_eq!(parent["energies"][1]["products"][0]["yield"], 0.04);
    let table = render_tables(&all.tables);
    assert!(table.starts_with("U235 independent fission yields\nProduct"));
    assert!(table.contains("Xe135"));
    assert!(table.contains("-"));

    let at = yields_report(&parsed, Some((92235, 0)), Some(1.0e6), false).unwrap();
    let parent = &at.json["parents"][0];
    assert_eq!(parent["clamped"], false);
    assert_eq!(parent["lower_energy_eV"], 0.0253);
    assert_eq!(parent["upper_energy_eV"], 2.0e6);
    assert_eq!(parent["product_count"], 2);
    let iodine = parent["products"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["nuclide"] == "I135")
        .unwrap();
    let weight = (1.0e6 - 0.0253) / (2.0e6 - 0.0253);
    let expected = 0.02 * (1.0 - weight) + 0.04 * weight;
    assert!((iodine["yield"].as_f64().unwrap() - expected).abs() < 1e-15);
    assert!(render_tables(&at.tables).contains("fission yields at 1.000000e6 eV"));
}

#[test]
fn cumulative_yields_use_mt459_and_require_it() {
    let parsed = vec![("u235.endf".to_owned(), toy_yields())];
    let cumulative = yields_report(&parsed, None, Some(2.0e6), true).unwrap();
    assert_eq!(cumulative.json["kind"], "cumulative");
    let parent = &cumulative.json["parents"][0];
    assert_eq!(parent["products"][0]["yield"], 0.08);
    assert_eq!(parent["sum"], 0.08);

    let mut bare = toy_yields();
    bare.cumulative.clear();
    let parsed = vec![("bare.endf".to_owned(), bare)];
    let error = yields_report(&parsed, None, None, true).err().unwrap();
    assert!(error.contains("no cumulative yields (MT=459)"));
    assert!(yields_report(&parsed, None, None, false).is_ok());
}

#[test]
fn yields_parent_filter_names_what_was_found() {
    let parsed = vec![("u235.endf".to_owned(), toy_yields())];
    let error = yields_report(&parsed, Some((94239, 0)), None, false)
        .err()
        .unwrap();
    assert!(error.contains("Pu239") && error.contains("U235"));
}

#[test]
fn groups_report_lists_boundaries() {
    let structure = GroupStructure {
        name: "toy".into(),
        boundaries_ev: vec![1.0, 10.0, 100.0],
    };
    let output = groups_report(&structure);
    assert_eq!(output.json["schema"], "actinv-inspect-groups-1");
    assert_eq!(output.json["name"], "toy");
    assert_eq!(output.json["group_count"], 2);
    assert_eq!(output.json["boundaries_eV"], json!([1.0, 10.0, 100.0]));
    assert_eq!(output.json["boundary_sha256"], structure.hash());
    let table = render_tables(&output.tables);
    assert!(table.starts_with("toy: 2 groups, ascending energy\nGroup"));
    assert_eq!(table.lines().count(), 5);

    let named = execute(&Command::Groups {
        name: "fispact-162".into(),
    })
    .unwrap();
    assert_eq!(named.json["group_count"], 162);
}

#[test]
fn library_files_round_trip_through_execute() {
    let scratch = Scratch::new();
    let npz = scratch.file("toy.npz");
    library::write_npz(&npz, &toy_library()).unwrap();
    std::fs::write(
        scratch.file("toy_index.json"),
        json!({
            "projectile": "neutron",
            "groups": "toy",
            "targets": [{"za": 26056, "liso": 0}, {"za": 28058, "liso": 0}],
        })
        .to_string(),
    )
    .unwrap();
    let spectrum = scratch.file("spectrum.json");
    std::fs::write(
        &spectrum,
        json!({
            "spectrum": {
                "structure": "custom",
                "boundaries_eV": [1.0, 10.0, 100.0],
                "flux_per_group": [1.0, 3.0],
            }
        })
        .to_string(),
    )
    .unwrap();

    let summary = execute(&Command::Library { path: npz.clone() }).unwrap();
    assert_eq!(summary.json["reactions"], 3);
    assert_eq!(summary.json["targets"], 2);
    assert_eq!(summary.json["energy_structure"], "toy");

    let xs = execute(&Command::Xs {
        path: npz.clone(),
        target: Some("Ni58".into()),
        mt: None,
        spectrum: Some(spectrum.clone()),
    })
    .unwrap();
    assert_eq!(xs.json["reaction_count"], 1);
    assert_eq!(xs.json["reactions"][0]["target"], "Ni58");
    assert_eq!(xs.json["reactions"][0]["one_group_xs_b"], 0.125);

    let all = execute(&Command::Xs {
        path: npz.clone(),
        target: None,
        mt: Some(16),
        spectrum: Some(spectrum),
    })
    .unwrap();
    assert_eq!(all.json["reaction_count"], 1);
    assert_eq!(all.json["reactions"][0]["one_group_xs_b"], 0.75);

    let missing = execute(&Command::Xs {
        path: npz,
        target: Some("Co59".into()),
        mt: None,
        spectrum: None,
    })
    .err()
    .unwrap();
    assert!(missing.contains("not in the library"));
}

// ---- P140 regressions (SG-08, SG-10, SC F11): they assert the intended behaviour ----

/// A one-row library on `bounds`, every group 1 b.
fn p140_library(bounds: Vec<f64>) -> Library {
    let ngroups = bounds.len() - 1;
    Library {
        rows: vec![Row {
            target: 0,
            mt: 102,
            zap: 26057,
            lfs: 0,
            lmf: 3,
        }],
        sig: vec![1.0; ngroups],
        ngroups,
        bounds,
    }
}

/// 709 strictly ascending boundaries over the fispact-709 range, none of them its own.
fn p140_log_grid_709() -> Vec<f64> {
    (0..=709)
        .map(|i| 1.0e-5 * 1.0e14_f64.powf(f64::from(i) / 709.0))
        .collect()
}

#[test]
fn p140_sg08_library_report_emits_object_valued_index_fields() {
    let library = toy_library();
    let index = LibraryIndex::from_value(json!({
        "schema": "actinv-library-index-1",
        "projectile": "neutron",
        "groups": "toy",
        "targets": [{"za": 26056, "liso": 0}, {"za": 28058, "liso": 0}],
        "spallation": {"table_sha256": "feed", "effective_splice_eV": 2.0e8},
    }));
    let output = library_report(
        &library.rows,
        library.ngroups,
        &library.bounds,
        Some(&index),
        "lib.npz",
    );
    // Expected: the splice provenance is reported (HELP promises the index provenance fields).
    let spallation = &output.json["index_objects"]["spallation"];
    assert_eq!(spallation["table_sha256"], "feed", "{}", output.json);
    assert_eq!(spallation["effective_splice_eV"], 2.0e8);
    let table = render_tables(&output.tables);
    assert!(table.contains("spallation"), "{table}");
}

#[test]
fn p140_sg08_structure_name_recognises_every_named_structure_without_an_index() {
    for (name, _) in actinv_data::groups::NAMED_STRUCTURES {
        let named = GroupStructure::named(name).unwrap().unwrap();
        assert_eq!(
            structure_name(named.groups(), &named.boundaries_ev, None),
            name,
            "an index-less {name} library is reported as something else"
        );
    }
}

#[test]
fn p140_sg10_named_spectrum_structure_is_compared_with_the_library_boundaries() {
    let spectrum: Spectrum = serde_json::from_value(json!({
        "structure": "fispact-709",
        "flux_per_group": vec![1.0; 709],
    }))
    .unwrap();
    // The genuine fispact-709 grid is accepted.
    let genuine = p140_library(GroupStructure::fispact_709().unwrap().boundaries_ev);
    assert!(spectrum_flux(&spectrum, &genuine).is_ok());
    // A 709-group library on other boundaries must be refused, not collapsed on the wrong energies.
    let other = p140_library(p140_log_grid_709());
    let error = spectrum_flux(&spectrum, &other)
        .expect_err("a fispact-709 spectrum on a different 709-group grid must be refused");
    assert!(error.contains("fispact-709"), "{error}");
}

#[test]
fn p140_sg10_custom_spectrum_boundaries_use_the_solvers_tolerance() {
    // The solver refuses boundaries that differ by more than 1e-12 relative; 1e-10 is such a case.
    let spectrum: Spectrum = serde_json::from_value(json!({
        "structure": "custom",
        "boundaries_eV": [1.0, 10.0, 100.0 * (1.0 + 1.0e-10)],
        "flux_per_group": [1.0, 3.0],
    }))
    .unwrap();
    assert!(spectrum_flux(&spectrum, &toy_library()).is_err());
    assert!(spectrum_flux(&toy_spectrum(), &toy_library()).is_ok());
}

#[test]
fn p140_sg10_za_shaped_integers_are_not_target_indices() {
    // Without an index file `--target 26056` used to be taken as target index 26056.
    let error = resolve_target("26056", None).unwrap_err();
    assert!(error.contains("26056"), "{error}");
    // Small integers stay valid indices.
    assert_eq!(resolve_target("7", None).unwrap(), 7);
}

#[test]
fn p140_sc_f11_inspect_xs_does_not_collapse_a_rebin_spectrum_as_if_on_the_library_grid() {
    let library = p140_library(GroupStructure::fispact_709().unwrap().boundaries_ev);
    // A 709-group transport spectrum on its own boundaries; the run rebins it onto fispact-709.
    let same_count: Spectrum = serde_json::from_value(json!({
        "structure": "fispact-709",
        "boundaries_eV": p140_log_grid_709(),
        "flux_per_group": vec![1.0; 709],
        "rebin": {},
    }))
    .unwrap();
    match spectrum_flux(&same_count, &library) {
        Err(error) => assert!(error.contains("rebin"), "{error}"),
        Ok(flux) => assert_ne!(
            flux,
            same_count.ascending_flux(),
            "the source spectrum was used as if it were already on the library grid"
        ),
    }
    // A different group count is a rebin too, not a count error about "group fluxes".
    let short: Spectrum = serde_json::from_value(json!({
        "structure": "fispact-709",
        "boundaries_eV": [1.0e-3, 1.0, 1.0e3, 1.0e6],
        "flux_per_group": [1.0, 2.0, 3.0],
        "rebin": {},
    }))
    .unwrap();
    match spectrum_flux(&short, &library) {
        Err(error) => assert!(error.contains("rebin"), "{error}"),
        Ok(flux) => assert_eq!(flux.len(), 709),
    }
}

#[test]
fn equals_form_and_aliases_parse_like_the_canonical_options() {
    let canonical = parse_request(&args(&[
        "decay",
        "d.endf",
        "Co60",
        "--estimated-spectrum",
        "--group-structure",
        "custom",
        "--group-boundaries-eV",
        "1,2,3",
        "--table",
        "--out",
        "o.json",
    ]))
    .unwrap();
    for spelled in [
        vec![
            "decay",
            "d.endf",
            "Co60",
            "--estimated-spectrum",
            "--group-structure=custom",
            "--group-boundaries-eV=1,2,3",
            "--table",
            "--out=o.json",
        ],
        vec![
            "decay",
            "d.endf",
            "Co60",
            "--estimated-spectrum",
            "--groups",
            "custom",
            "--group-boundaries-ev",
            "1,2,3",
            "--tables",
            "--output",
            "o.json",
        ],
        vec![
            "decay",
            "d.endf",
            "Co60",
            "--estimated-spectrum",
            "--groups=custom",
            "--group-boundaries-ev=1,2,3",
            "--tables",
            "--output=o.json",
        ],
    ] {
        assert_eq!(
            parse_request(&args(&spelled)).unwrap(),
            canonical,
            "{spelled:?}"
        );
    }
    // an alias only stands where its option does
    let error = parse_request(&args(&["xs", "a.npz", "--groups", "x"])).unwrap_err();
    assert!(
        error.starts_with("unknown inspect option --groups"),
        "{error}"
    );
}

#[test]
fn an_unknown_inspect_option_suggests_the_nearest_one() {
    let near = parse_request(&args(&["library", "a.npz", "--tabel"])).unwrap_err();
    assert_eq!(
        near,
        "unknown inspect option --tabel; did you mean --table?"
    );
    let far = parse_request(&args(&["library", "a.npz", "--zzzzzz"])).unwrap_err();
    assert_eq!(far, "unknown inspect option --zzzzzz");
}

#[test]
fn the_output_guard_sees_every_spelling_of_the_output() {
    for spelled in [
        ["decay", "d.endf", "--out", "o.json"],
        ["decay", "d.endf", "--output", "o.json"],
        ["decay", "d.endf", "--out=o.json", "x"],
        ["decay", "d.endf", "--output=o.json", "x"],
    ] {
        let (out, inputs) = output_and_inputs(&args(&spelled)).unwrap();
        assert_eq!(out, "o.json");
        assert!(inputs.contains(&"d.endf".to_owned()), "{inputs:?}");
        assert!(!inputs.contains(&"o.json".to_owned()), "{inputs:?}");
    }
    assert!(output_and_inputs(&args(&["decay", "d.endf"])).is_none());
}
