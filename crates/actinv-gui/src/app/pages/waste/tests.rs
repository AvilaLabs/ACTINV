//! Tests of the waste page: spec building, the evaluators, saving and the driven page.
use super::*;

fn properties(z: i32, half_life_s: f64) -> NuclideProperties {
    NuclideProperties {
        z,
        half_life_s,
        alpha_emitting: false,
    }
}

fn series() -> Vec<Value> {
    vec![
        json!({"step": 1, "t_s": 0.0, "activity_Bq_per_g": {"C14": 2.0, "Nb94": 0.0, "Fe55": 1.0}}),
        json!({"step": 2, "t_s": 10.0, "activity_Bq_per_g": {"C14": 1.0, "Co60": 5.0}}),
        json!({"step": 3, "t_s": 20.0, "activity_Bq_per_g": {"Ni63": 3.0}}),
    ]
}

fn inputs<'a>(targets: &'a [u64], props: &'a Value) -> SpecInputs<'a> {
    SpecInputs {
        targets,
        properties: props,
        mass_g: 2.5,
        geometry: Geometry::Volume(1.0),
        activated_metal: true,
        external_h3: None,
    }
}

#[test]
fn declared_external_h3_needs_h3_properties_even_when_the_run_made_none() {
    let mut state = WasteState::default();
    assert!(!state.nuclides(&series(), &[1, 2, 3]).contains("H3"));
    state.external_h3 = true;
    let wanted = state.nuclides(&series(), &[1, 2, 3]);
    assert!(wanted.contains("H3"));
    assert_eq!(
        wanted.len(),
        active_nuclides(&series(), &[1, 2, 3]).len() + 1
    );
    // a run that already made H-3 lists it once, under its own name
    let mut steps = series();
    steps[0]["activity_Bq_per_g"]["H3"] = json!(1.0);
    assert_eq!(
        state
            .nuclides(&steps, &[1])
            .iter()
            .filter(|n| canonical(n) == "H3")
            .count(),
        1
    );
}

#[test]
fn active_nuclides_are_those_with_positive_activity_at_a_selected_step() {
    let all = active_nuclides(&series(), &[1, 2, 3]);
    assert_eq!(
        all.into_iter().collect::<Vec<_>>(),
        ["C14", "Co60", "Fe55", "Ni63"]
    );
    // Nb94 has zero activity; step 3 is not selected
    let some = active_nuclides(&series(), &[1, 2]);
    assert_eq!(
        some.into_iter().collect::<Vec<_>>(),
        ["C14", "Co60", "Fe55"]
    );
    assert!(active_nuclides(&series(), &[]).is_empty());
}

#[test]
fn steps_are_numbered_from_the_result_and_default_to_all_selected() {
    let result = ResultDocument {
        value: json!({"steps": [{"step": 4, "t_s": 1.0}, {"t_s": 2.0}]}),
        label: String::new(),
        id: crate::model::next_result_id(),
    };
    let steps = step_list(&result);
    assert_eq!(steps, [(4, 1.0), (2, 2.0)]);
    let mut state = WasteState::default();
    assert_eq!(state.selected(&steps), [4, 2]);
    state.skipped.insert(4);
    assert_eq!(state.selected(&steps), [2]);
}

#[test]
fn the_spec_has_the_documented_shape() {
    let props = json!({"Nb94": properties(41, 6.3e11)});
    let spec = build_spec(&inputs(&[2, 3], &props)).unwrap();
    assert_eq!(
        spec,
        json!({
            "schema": "actinv-waste-spec-1",
            "rules": "us-nrc-10cfr61.55-v1",
            "input": "result.json",
            "targets": [2, 3],
            "nuclide_properties": {
                "Nb94": {"z": 41, "half_life_s": 6.3e11, "alpha_emitting": false}
            },
            "components": [{
                "id": "component",
                "mass_g": 2.5,
                "displaced_volume_cm3": 1.0,
                "waste_type": "activated_metal",
                "external_tritium": {"status": "not_applicable"}
            }]
        })
    );
}

#[test]
fn a_declared_density_replaces_the_volume_and_general_waste_is_the_default() {
    let props = json!({});
    let mut request = inputs(&[1], &props);
    request.geometry = Geometry::Density(7.874);
    request.activated_metal = false;
    let spec = build_spec(&request).unwrap();
    let component = &spec["components"][0];
    assert_eq!(component["density_g_cm3"], 7.874);
    assert!(component.get("displaced_volume_cm3").is_none());
    assert_eq!(component["waste_type"], "general");
}

#[test]
fn declared_h3_lists_every_selected_step_and_needs_a_source() {
    let props = json!({});
    let activity = BTreeMap::from([(2, 1.2e5), (3, 1.1e5), (9, 7.0)]);
    let mut request = inputs(&[2, 3], &props);
    request.external_h3 = Some(("  retention estimate ", &activity));
    let spec = build_spec(&request).unwrap();
    assert_eq!(
        spec["components"][0]["external_tritium"],
        json!({
            "status": "declared",
            "source": "retention estimate",
            "excludes_activation": true,
            "activity_bq": {"2": 1.2e5, "3": 1.1e5}
        })
    );
    request.external_h3 = Some(("   ", &activity));
    assert!(build_spec(&request).unwrap_err().contains("source"));
    let negative = BTreeMap::from([(2, -1.0), (3, 0.0)]);
    request.external_h3 = Some(("estimate", &negative));
    assert!(build_spec(&request).unwrap_err().contains("step 2"));
    // a step with no entry is declared as zero, the value the page shows for it
    let partial = BTreeMap::from([(2, 5.0)]);
    request.external_h3 = Some(("estimate", &partial));
    let spec = build_spec(&request).unwrap();
    assert_eq!(
        spec["components"][0]["external_tritium"]["activity_bq"]["3"],
        0.0
    );
}

#[test]
fn missing_inputs_are_refused_in_words() {
    let props = json!({});
    assert!(build_spec(&inputs(&[], &props))
        .unwrap_err()
        .contains("at least one step"));
    let mut request = inputs(&[1], &props);
    request.geometry = Geometry::Volume(0.0);
    assert!(build_spec(&request)
        .unwrap_err()
        .contains("displaced volume"));
    request.geometry = Geometry::Density(f64::NAN);
    assert!(build_spec(&request)
        .unwrap_err()
        .contains("material density"));
    request.geometry = Geometry::Volume(1.0);
    request.mass_g = 0.0;
    assert!(build_spec(&request).unwrap_err().contains("mass"));
}

#[test]
fn classifying_waits_for_properties_of_exactly_these_nuclides() {
    let document = json!({"decay": {"primary": "a.dat"}});
    let active = BTreeSet::from(["C14".to_owned()]);
    let mut state = WasteState::default();
    assert!(!state.properties_ready(&active, &document));
    state
        .properties
        .absorb(&active, document["decay"].clone(), &BTreeMap::new());
    assert!(state.properties_ready(&active, &document));
    // another selection, or another decay file, is not covered
    let other = BTreeSet::from(["C14".to_owned(), "Fe55".to_owned()]);
    assert!(!state.properties_ready(&other, &document));
    let moved = json!({"decay": {"primary": "b.dat"}});
    assert!(!state.properties_ready(&active, &moved));
    // entering every nuclide by hand is also enough, and so is nothing to enter
    let mut by_hand = WasteState::default();
    by_hand
        .properties
        .overrides
        .insert(canonical("C14"), properties(6, 1.8e11));
    assert!(by_hand.properties_ready(&active, &document));
    assert!(WasteState::default().properties_ready(&BTreeSet::new(), &document));
}

#[test]
fn density_is_offered_only_when_the_problem_declares_one() {
    let mut state = WasteState::default();
    assert!(state.basis(None) == Volume::Entered);
    let mut state = WasteState::default();
    assert!(state.basis(Some(7.8)) == Volume::Density);
    state.volume = Some(Volume::Entered);
    assert!(state.basis(Some(7.8)) == Volume::Entered);
    assert!(state.basis(None) == Volume::Entered);
}

#[test]
fn a_request_needs_loaded_properties_and_builds_from_the_page_inputs() {
    let result = ResultDocument {
        value: json!({"steps": series()}),
        label: String::new(),
        id: crate::model::next_result_id(),
    };
    let document = json!({
        "decay": {"primary": "d.dat"},
        "material": {"mass_g": 4.0, "density_g_cm3": 8.0, "composition": {"FE": 100.0}}
    });
    let mut state = WasteState::default();
    assert!(classify_request(&mut state, &result, &document)
        .unwrap_err()
        .contains("Load the nuclide properties"));
    state.skipped.insert(3);
    let active = active_nuclides(result.steps(), &[1, 2]);
    let derived = BTreeMap::from([
        ("C14".to_owned(), properties(6, 1.8e11)),
        ("Fe55".to_owned(), properties(26, 8.6e7)),
    ]);
    state
        .properties
        .absorb(&active, document["decay"].clone(), &derived);
    let spec = classify_request(&mut state, &result, &document).unwrap();
    assert_eq!(spec["targets"], json!([1, 2]));
    assert_eq!(spec["components"][0]["mass_g"], 4.0);
    // the density is declared, so the spec carries it and the volume is the CLI's to derive
    assert_eq!(spec["components"][0]["density_g_cm3"], 8.0);
    let names: Vec<_> = spec["nuclide_properties"]
        .as_object()
        .unwrap()
        .keys()
        .collect();
    assert_eq!(names, ["C14", "Fe55"], "Co60 has no decay record");
}

fn native_run() -> Value {
    json!({
        "entry_point": "desktop",
        "mode": "coupled",
        "steps": [
            {"step": 1, "t_s": 0.0, "activity_Bq_per_g": {"C14": 4.0e6}},
            {"step": 2, "t_s": 1.0e9, "activity_Bq_per_g": {"C14": 3.0e6}}
        ]
    })
}

fn c14_spec() -> Value {
    let props = json!({"C14": properties(6, 1.808e11)});
    build_spec(&SpecInputs {
        targets: &[1, 2],
        properties: &props,
        mass_g: 2.0,
        geometry: Geometry::Volume(1.5),
        activated_metal: false,
        external_h3: None,
    })
    .unwrap()
}

fn finished(output: Output) -> Classified {
    match output {
        Output::Classified(done) => done,
        _ => panic!("a classification was expected"),
    }
}

#[test]
fn the_evaluator_result_is_the_exact_text_it_wrote_and_parses_for_display() {
    let done = finished(classify(native_run(), c14_spec(), None).unwrap());
    let on_disk = fs::read_to_string(done.scratch.file(OUTPUT_FILE)).unwrap();
    assert_eq!(done.text, on_disk);
    let value: Value = serde_json::from_str(&done.text).unwrap();
    assert_eq!(value["schema"], "actinv-waste-result-1");
    assert_eq!(value["input"], "result.json");
    assert!(done.view.is_ok(), "{:?}", done.view);
}

#[test]
fn the_saved_pair_reproduces_the_result_byte_for_byte() {
    let done = finished(classify(native_run(), c14_spec(), None).unwrap());
    let folder = Scratch::create().unwrap();
    save_pair(&done.scratch.0, &folder.0, SPEC_FILE).unwrap();
    let again = folder.file("again.json");
    actinv_cli::waste::run(
        folder.file(SPEC_FILE).to_str().unwrap(),
        Some(again.to_str().unwrap()),
    )
    .unwrap();
    assert_eq!(fs::read_to_string(again).unwrap(), done.text);
    // neither saved file may be replaced by a second save
    let error = save_pair(&done.scratch.0, &folder.0, SPEC_FILE).unwrap_err();
    assert!(error.contains("already exists"), "{error}");
}

#[test]
fn dropping_a_classification_removes_its_private_folder() {
    let done = finished(classify(native_run(), c14_spec(), None).unwrap());
    let path = done.scratch.0.clone();
    assert!(path.is_dir());
    drop(done);
    assert!(!path.exists());
}

#[test]
fn evaluator_errors_come_back_as_text() {
    // a result that is not a native run (the teaching example has no entry point)
    let teaching = model::tutorial_result().value;
    let error = classify(teaching, c14_spec(), None).err().expect("refused");
    assert!(error.contains("not an ACTINV RunResult"), "{error}");
    // a target step the result does not have
    let mut spec = c14_spec();
    spec["targets"] = json!([7]);
    let error = classify(native_run(), spec, None).err().expect("refused");
    assert!(error.contains("no selected step 7"), "{error}");
}

#[test]
fn unknown_coverage_is_reported_when_a_nuclide_has_no_properties() {
    let mut spec = c14_spec();
    spec["nuclide_properties"] = json!({});
    let done = finished(classify(native_run(), spec, None).unwrap());
    let value: Value = serde_json::from_str(&done.text).unwrap();
    let target = &value["components"][0]["targets"][0];
    assert_eq!(target["class"], "unknown");
    assert_eq!(target["coverage"], "incomplete");
}

#[test]
fn the_intrusion_screen_wraps_the_classification_and_both_read_back() {
    let screen = intrusion_spec(&Intrusion::default(), false, c14_spec()).unwrap();
    assert_eq!(screen["waste_form"], "cement_or_polymer");
    assert_eq!(screen["waste_spec"], c14_spec());
    let done = finished(classify(native_run(), c14_spec(), Some(screen)).unwrap());
    assert_eq!(done.spec_file, INTRUSION_FILE);
    assert!(done.view.is_ok(), "{:?}", done.view);
    assert!(done.value["draft_intrusion_screen"]["targets"].is_array());
    // metal follows the waste type, and an incomplete inventory needs its reasons
    let metal = Intrusion {
        incomplete: true,
        ..Intrusion::default()
    };
    assert!(intrusion_spec(&metal, true, c14_spec())
        .unwrap_err()
        .contains("leaves out"));
    let metal = Intrusion {
        incomplete: true,
        reasons: "Co60 not modelled\n".into(),
        ..Intrusion::default()
    };
    let screen = intrusion_spec(&metal, true, c14_spec()).unwrap();
    assert_eq!(screen["waste_form"], "metal");
    assert_eq!(
        screen["unbounded_inventory_reasons"],
        json!(["Co60 not modelled"])
    );
}

#[test]
fn a_container_of_declared_items_is_classified_and_saves_its_spec_alone() {
    let mut state = waste_package::PackageState::default();
    let item = |id: &str, bq: f64| {
        let mut item = waste_package::Item {
            id: id.into(),
            waste_type: 0,
            mass_g: 7800.,
            volume_cm3: 1000.,
            section_of: String::new(),
            source: Source::Declared,
            file: String::new(),
            file_nuclides: BTreeSet::new(),
            declared: Vec::new(),
        };
        item.declared = vec![("Nb94".into(), BTreeMap::from([(1, bq)]))];
        item
    };
    state.items = vec![item("plug-1", 2e6), item("plug-2", 1e5)];
    let properties = json!({"Nb94": properties(41, 6.4e11)});
    let spec = waste_package::package_spec(&state, &[1], INPUT_FILE, properties).unwrap();
    let Output::Finished(Question::Container, done) = package(None, spec).unwrap() else {
        panic!("a container result was expected");
    };
    assert_eq!(done.value["schema"], "actinv-waste-package-1");
    assert!(["A", "B", "C"].contains(&done.value["steps"][0]["package_class"].as_str().unwrap()));
    let folder = Scratch::create().unwrap();
    let saved = save_pair(&done.scratch.0, &folder.0, done.spec_file).unwrap();
    assert_eq!(saved, [PACKAGE_FILE]);
}

#[test]
fn activity_ranges_are_classified_by_the_bounds_command() {
    let mut state = waste_bounds::BoundsState {
        mass_g: Some(1000.),
        ..Default::default()
    };
    state.component.use_density = false;
    state.component.volume_cm3 = 128.2;
    state.times[0].ranges = vec![waste_bounds::Range {
        nuclide: "Nb94".into(),
        lower: 5e4,
        upper: 2e5,
    }];
    state.times[0].source = "test".into();
    state.times[0].assumptions = "test".into();
    let properties = json!({"Nb94": properties(41, 6.4e11)});
    let spec = waste_bounds::bounds_spec(&state, properties).unwrap();
    let Output::Finished(Question::Ranges, done) = bounds(spec).unwrap() else {
        panic!("a ranges result was expected");
    };
    let target = &done.value["components"][0]["targets"][0];
    assert!(target["class_envelope"].is_array(), "{target}");
}

/// Answers the platform's dialogs in order from a fixed list.
struct Queued(std::cell::RefCell<std::collections::VecDeque<PathBuf>>);

impl crate::platform::Platform for Queued {
    fn pick_file(&self, _: crate::platform::Dialog<'_>) -> Option<PathBuf> {
        self.0.borrow_mut().pop_front()
    }
    fn pick_folder(&self, _: crate::platform::Dialog<'_>) -> Option<PathBuf> {
        self.0.borrow_mut().pop_front()
    }
    fn save_file(&self, _: crate::platform::Dialog<'_>) -> Option<PathBuf> {
        self.0.borrow_mut().pop_front()
    }
}

fn wait_for_waste_job(app: &mut Desktop) {
    let deadline = std::time::Instant::now() + Duration::from_secs(900);
    while app.waste.job.is_some() {
        assert!(
            std::time::Instant::now() < deadline,
            "the waste job did not finish"
        );
        std::thread::sleep(Duration::from_millis(20));
        app.poll_waste();
    }
    assert!(app.waste.error.is_none(), "{:?}", app.waste.error);
}

/// P144 V1 driver. Opens the case's problem and result through the application's own Open
/// actions, sets the page inputs the case declares, loads the properties, classifies, and saves
/// the spec pair and the result through the page's save actions into the case's folder.
#[test]
#[ignore = "P144 V1 driver; needs ACTINV_P144_V1_CASE and the nuclear data the problem names"]
fn p144_v1_drive_the_waste_page() {
    let case_path = std::env::var("ACTINV_P144_V1_CASE").expect("ACTINV_P144_V1_CASE");
    let case: Value = serde_json::from_str(&fs::read_to_string(case_path).unwrap()).unwrap();
    let path = |key: &str| PathBuf::from(case[key].as_str().expect(key));
    let out = path("out_dir");
    let ctx = egui::Context::default();
    let mut app = Desktop::from_context(&ctx);
    app.platform = Box::new(Queued(std::cell::RefCell::new(
        [
            path("problem"),
            path("result"),
            out.clone(),
            out.join(OUTPUT_FILE),
        ]
        .into(),
    )));
    app.perform(crate::app::Pending::Open);
    assert!(!app.error, "{}", app.status);
    app.open_result(&ctx, false);
    // As `logic` does each frame: install the result the loading thread parsed.
    let (compare, rx) = app.result_load.take().expect("a result load started");
    let loaded = rx
        .recv_timeout(Duration::from_secs(900))
        .expect("the result loaded");
    app.install_result(loaded, compare);
    assert!(app.result.is_some() && !app.error, "{}", app.status);
    // The input base folder a user sets in Overview & data when the data sit elsewhere.
    if let Some(base) = case["base_dir"].as_str() {
        app.base = PathBuf::from(base);
    }
    app.page = crate::nav::Page::Waste;
    app.waste.activated_metal = case["activated_metal"].as_bool().unwrap();
    if let Some(volume) = case["volume_cm3"].as_f64() {
        app.waste.volume = Some(Volume::Entered);
        app.waste.volume_cm3 = volume;
    }
    if let Some(h3) = case["external_h3"].as_object() {
        app.waste.external_h3 = true;
        app.waste.h3_source = h3["source"].as_str().unwrap().to_owned();
        let steps = step_list(app.result.as_ref().unwrap());
        let bq = h3["bq_every_step"].as_f64().unwrap();
        app.waste.h3_bq = steps.iter().map(|(number, _)| (*number, bq)).collect();
    }
    let selected = app.waste.selected(&step_list(app.result.as_ref().unwrap()));
    let active = app
        .waste
        .nuclides(app.result.as_ref().unwrap().steps(), &selected);
    app.load_properties(&ctx, active);
    wait_for_waste_job(&mut app);
    app.classify_waste(&ctx);
    wait_for_waste_job(&mut app);
    assert!(matches!(&app.waste.done, Some(done) if done.view.is_ok()));
    app.save_waste_spec(Question::Class);
    assert!(!app.error, "{}", app.status);
    app.save_waste_result(Question::Class);
    assert!(!app.error, "{}", app.status);
    for name in [SPEC_FILE, INPUT_FILE, OUTPUT_FILE] {
        assert!(out.join(name).is_file(), "{name} was not saved");
    }
}
