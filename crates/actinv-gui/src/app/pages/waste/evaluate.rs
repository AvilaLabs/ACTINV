//! Building the waste specs from the page inputs and running the CLI evaluators on them.
use super::*;

pub(super) enum Geometry {
    Volume(f64),
    Density(f64),
}

pub(super) struct SpecInputs<'a> {
    pub(super) targets: &'a [u64],
    pub(super) properties: &'a Value,
    pub(super) mass_g: f64,
    pub(super) geometry: Geometry,
    pub(super) activated_metal: bool,
    /// The declared external H-3: its source and the activity of each selected step in Bq.
    pub(super) external_h3: Option<(&'a str, &'a BTreeMap<u64, f64>)>,
}

pub(super) fn external_tritium(inputs: &SpecInputs) -> Result<Value, String> {
    let Some((source, activity)) = inputs.external_h3 else {
        return Ok(json!({"status": "not_applicable"}));
    };
    if source.trim().is_empty() {
        return Err(
            "Describe the source of the external H-3: a retention calculation or a measurement reference."
                .into(),
        );
    }
    let mut per_step = Map::new();
    for step in inputs.targets {
        let bq = activity.get(step).copied().unwrap_or(0.);
        if !bq.is_finite() || bq < 0. {
            return Err(format!(
                "The external H-3 activity at step {step} must be finite and not negative."
            ));
        }
        per_step.insert(step.to_string(), json!(bq));
    }
    Ok(json!({
        "status": "declared",
        "source": source.trim(),
        "excludes_activation": true,
        "activity_bq": per_step,
    }))
}

/// The `actinv-waste-spec-1` document for one component. `input` is the result's file name, so
/// the spec and the result classify the same way wherever they are saved together.
pub(super) fn build_spec(inputs: &SpecInputs) -> Result<Value, String> {
    if inputs.targets.is_empty() {
        return Err("Select at least one step to classify.".into());
    }
    if !(inputs.mass_g.is_finite() && inputs.mass_g > 0.) {
        return Err("The problem's material mass must be positive.".into());
    }
    let (key, value, what) = match inputs.geometry {
        Geometry::Volume(volume) => ("displaced_volume_cm3", volume, "displaced volume"),
        Geometry::Density(density) => ("density_g_cm3", density, "material density"),
    };
    if !(value.is_finite() && value > 0.) {
        return Err(format!("Enter a positive {what}."));
    }
    let mut component = json!({
        "id": COMPONENT_ID,
        "mass_g": inputs.mass_g,
        "waste_type": if inputs.activated_metal { "activated_metal" } else { "general" },
        "external_tritium": external_tritium(inputs)?,
    });
    component[key] = json!(value);
    Ok(json!({
        "schema": "actinv-waste-spec-1",
        "rules": RULES,
        "input": INPUT_FILE,
        "targets": inputs.targets,
        "nuclide_properties": inputs.properties,
        "components": [component],
    }))
}

/// The spec the page's inputs describe for this result and problem.
pub(super) fn classify_request(
    state: &mut WasteState,
    result: &ResultDocument,
    document: &Value,
) -> Result<Value, String> {
    let selected = state.selected(&step_list(result));
    let active = state.nuclides(result.steps(), &selected);
    if !state.properties_ready(&active, document) {
        return Err("Load the nuclide properties for the selected steps first.".into());
    }
    let properties = state.properties.map(&active)?;
    let density = document["material"]["density_g_cm3"]
        .as_f64()
        .filter(|d| *d > 0.);
    let geometry = match state.basis(density) {
        Volume::Density => Geometry::Density(density.unwrap_or_default()),
        Volume::Entered => Geometry::Volume(state.volume_cm3),
    };
    build_spec(&SpecInputs {
        targets: &selected,
        properties: &properties,
        mass_g: document["material"]["mass_g"].as_f64().unwrap_or(1.),
        geometry,
        activated_metal: state.activated_metal,
        external_h3: state
            .external_h3
            .then_some((state.h3_source.as_str(), &state.h3_bq)),
    })
}

/// The draft intrusion screen around a classification spec, as `actinv waste intrusion-screen`
/// reads it.
pub(super) fn intrusion_spec(
    intrusion: &Intrusion,
    activated_metal: bool,
    waste_spec: Value,
) -> Result<Value, String> {
    let reasons: Vec<&str> = intrusion
        .reasons
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if intrusion.incomplete && reasons.is_empty() {
        return Err(
            "Say what the inventory leaves out, one reason per line, for the intrusion screen."
                .into(),
        );
    }
    let form = if activated_metal {
        "metal"
    } else {
        GENERAL_FORMS[intrusion.form.min(GENERAL_FORMS.len() - 1)].0
    };
    Ok(json!({
        "schema": "actinv-waste-intrusion-screen-spec-1",
        "draft_rules": DRAFT_RULES,
        "package_basis": "single_component_container",
        "waste_form": form,
        "inventory_coverage": if intrusion.incomplete { "incomplete" } else { "complete" },
        "unbounded_inventory_reasons": if intrusion.incomplete { reasons } else { Vec::new() },
        "waste_spec": waste_spec,
    }))
}

/// Read Z, half-life and alpha emission from the decay data of the problem.
pub(super) fn derive(spec: Spec, active: BTreeSet<String>, decay: Value) -> Result<Output, String> {
    let prepared = PreparedRun::prepare(&spec)?;
    let derived = actinv_cli::waste_composition_verify::derive_properties(&prepared, &active)?;
    Ok(Output::Properties {
        active,
        decay,
        derived,
    })
}

pub(super) type Runner = fn(&str, Option<&str>) -> Result<Value, String>;

/// Write `spec` (and `result`, when given, as result.json) into a private folder and run a CLI
/// evaluator on them. Returns the folder and the exact text the evaluator wrote.
pub(super) fn run_in_scratch(
    spec_file: &str,
    spec: &Value,
    result: Option<&Value>,
    runner: Runner,
) -> Result<(Scratch, String, Value), String> {
    let scratch = Scratch::create()?;
    if let Some(result) = result {
        model::write_json(&scratch.file(INPUT_FILE), result)?;
    }
    let spec_text = serde_json::to_string_pretty(spec).map_err(|e| e.to_string())? + "\n";
    let spec_path = scratch.file(spec_file);
    fs::write(&spec_path, &spec_text).map_err(|e| format!("cannot write the spec: {e}"))?;
    let out_path = scratch.file(OUTPUT_FILE);
    let as_text = |path: &Path| {
        path.to_str()
            .map(str::to_owned)
            .ok_or_else(|| "the temporary folder is not valid UTF-8".to_owned())
    };
    let (spec_arg, out_arg) = (as_text(&spec_path)?, as_text(&out_path)?);
    runner(&spec_arg, Some(out_arg.as_str()))?;
    let text = fs::read_to_string(&out_path)
        .map_err(|e| format!("cannot read the evaluator's result: {e}"))?;
    let value = serde_json::from_str::<Value>(&text).map_err(|e| e.to_string())?;
    Ok((scratch, text, value))
}

/// Classify the result with the CLI's evaluator, with the draft intrusion screen around it when
/// `intrusion` is given. The result file is what `Export JSON` writes, so the pair reproduces the
/// classification when it is saved together.
pub(super) fn classify(
    result: Value,
    spec: Value,
    intrusion: Option<Value>,
) -> Result<Output, String> {
    let (spec_file, spec, runner): (_, _, Runner) = match intrusion {
        Some(screen) => (INTRUSION_FILE, screen, actinv_cli::waste_intrusion::run),
        None => (SPEC_FILE, spec, actinv_cli::waste::run),
    };
    let (scratch, text, value) = run_in_scratch(spec_file, &spec, Some(&result), runner)?;
    let view = view::parse(&value);
    Ok(Output::Classified(Classified {
        scratch,
        spec_file,
        text,
        value,
        view,
    }))
}

pub(super) fn package(result: Option<Value>, spec: Value) -> Result<Output, String> {
    let (scratch, text, value) = run_in_scratch(
        PACKAGE_FILE,
        &spec,
        result.as_ref(),
        actinv_cli::waste_package::run,
    )?;
    Ok(Output::Finished(
        Question::Container,
        Finished {
            scratch,
            spec_file: PACKAGE_FILE,
            text,
            value,
        },
    ))
}

pub(super) fn bounds(spec: Value) -> Result<Output, String> {
    let (scratch, text, value) =
        run_in_scratch(BOUNDS_FILE, &spec, None, actinv_cli::waste_bounds::run)?;
    Ok(Output::Finished(
        Question::Ranges,
        Finished {
            scratch,
            spec_file: BOUNDS_FILE,
            text,
            value,
        },
    ))
}

/// Run `work` on its own thread and wake the window when it is done.
pub(super) fn start(
    ctx: &egui::Context,
    kind: JobKind,
    work: impl FnOnce() -> Result<Output, String> + Send + 'static,
) -> Result<Job, String> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::Builder::new()
        .name("actinv-waste".into())
        .stack_size(model::SOLVER_STACK_BYTES)
        .spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        })
        .map_err(|e| e.to_string())?;
    Ok(Job { kind, rx })
}

/// Copy a file to a name that must not exist yet.
pub(super) fn copy_new(from: &Path, to: &Path) -> Result<(), String> {
    let mut source =
        fs::File::open(from).map_err(|e| format!("cannot read {}: {e}", from.display()))?;
    let mut target = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)
        .map_err(|e| format!("cannot create {}: {e}", to.display()))?;
    io::copy(&mut source, &mut target)
        .map(|_| ())
        .map_err(|e| format!("cannot write {}: {e}", to.display()))
}

/// Save the spec and the result it reads (when there is one) side by side, refusing to replace
/// either.
pub(super) fn save_pair(
    source: &Path,
    folder: &Path,
    spec_file: &str,
) -> Result<Vec<&'static str>, String> {
    let names: Vec<&str> = [spec_file, INPUT_FILE]
        .into_iter()
        .filter(|name| source.join(name).is_file())
        .collect();
    for name in &names {
        let path = folder.join(name);
        if path.exists() {
            return Err(format!(
                "{} already exists. Choose another folder so nothing is replaced.",
                path.display()
            ));
        }
    }
    for name in &names {
        copy_new(&source.join(name), &folder.join(name))?;
    }
    Ok([
        SPEC_FILE,
        INTRUSION_FILE,
        PACKAGE_FILE,
        BOUNDS_FILE,
        INPUT_FILE,
    ]
    .into_iter()
    .filter(|n| names.contains(n))
    .collect())
}

/// The command a saved spec runs with.
pub(super) fn command_for(spec_file: &str) -> &'static str {
    match spec_file {
        INTRUSION_FILE => "actinv waste intrusion-screen",
        PACKAGE_FILE => "actinv waste package",
        BOUNDS_FILE => "actinv waste bounds",
        _ => "actinv waste",
    }
}

/// The nuclides with positive activity at any step of a saved result.
pub(super) fn file_nuclides(path: &Path) -> Result<BTreeSet<String>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let value: Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let steps = value["steps"]
        .as_array()
        .ok_or_else(|| format!("{} is not an ACTINV run result.", path.display()))?;
    let all: Vec<u64> = (1..=steps.len() as u64).collect();
    Ok(active_nuclides(steps, &all))
}
