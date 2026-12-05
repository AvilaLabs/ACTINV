//! Page state: what the page remembers between frames, its jobs and results, and the step helpers.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Volume {
    Entered,
    Density,
}

#[derive(Clone, Copy)]
pub(super) enum JobKind {
    Properties,
    Classify,
    Package,
    Bounds,
}

pub(super) struct Job {
    pub(super) kind: JobKind,
    pub(super) rx: Receiver<Result<Output, String>>,
}

pub(super) enum Output {
    Properties {
        active: BTreeSet<String>,
        decay: Value,
        derived: BTreeMap<String, NuclideProperties>,
    },
    Classified(Classified),
    Finished(Question, Finished),
}

/// A finished classification: the private folder holding the spec and the result it read, the
/// exact text the evaluator wrote, and that text parsed for display.
pub(super) struct Classified {
    pub(super) scratch: Scratch,
    pub(super) spec_file: &'static str,
    pub(super) text: String,
    pub(super) value: Value,
    pub(super) view: Result<view::WasteView, String>,
}

/// A finished container or ranges result: its folder, spec file, text and value.
pub(super) struct Finished {
    pub(super) scratch: Scratch,
    pub(super) spec_file: &'static str,
    pub(super) text: String,
    pub(super) value: Value,
}

/// A private folder for the files of one classification, removed when it is dropped.
pub(super) struct Scratch(pub(super) PathBuf);

impl Scratch {
    pub(super) fn create() -> Result<Self, String> {
        let dir = std::env::temp_dir().join(format!(
            "actinv-gui-waste-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .create(&dir)
            .map_err(|e| format!("could not create a private folder for the waste files: {e}"))?;
        Ok(Self(dir))
    }

    pub(super) fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The draft intrusion screen the class of this result may add.
#[derive(Default)]
pub(super) struct Intrusion {
    pub(super) on: bool,
    pub(super) form: usize,
    pub(super) incomplete: bool,
    pub(super) reasons: String,
}

/// What the page remembers between frames.
#[derive(Default)]
pub(in crate::app) struct WasteState {
    pub(super) question: Question,
    pub(super) activated_metal: bool,
    pub(super) volume: Option<Volume>,
    pub(super) volume_cm3: f64,
    pub(super) external_h3: bool,
    pub(super) h3_source: String,
    pub(super) h3_bq: BTreeMap<u64, f64>,
    /// Steps taken out of the selection; every step is selected until one is listed here.
    pub(super) skipped: BTreeSet<u64>,
    /// Nuclide properties read from the decay data or entered, shared by every question.
    pub(super) properties: forms::Properties,
    pub(super) intrusion: Intrusion,
    pub(super) package: waste_package::PackageState,
    pub(super) bounds: waste_bounds::BoundsState,
    pub(super) sure: waste_uncertainty::SureState,
    pub(super) job: Option<Job>,
    pub(super) done: Option<Classified>,
    /// The result the classification was made for, so a later result does not inherit it.
    pub(super) classified_for: Option<String>,
    pub(super) package_done: Option<Finished>,
    pub(super) bounds_done: Option<Finished>,
    /// The how-sure result: where the command wrote it and what it holds.
    pub(super) sure_done: Option<(PathBuf, Value)>,
    /// The problem file the running how-sure job reads.
    pub(super) sure_problem: Option<Scratch>,
    pub(super) error: Option<String>,
}

/// What a frame asks the page to do once drawing is over.
pub(super) enum Action {
    None,
    LoadProperties(BTreeSet<String>),
    Classify,
    Package,
    PickFile(usize),
    Bounds,
    Fill {
        time: usize,
        step: usize,
        spread_pct: f64,
    },
    Sure,
    SaveSpec(Question),
    SaveResult(Question),
}

/// Which result a classification belongs to: its label, title and step times.
pub(super) fn fingerprint(result: &crate::model::ResultDocument) -> String {
    result.id.to_string()
}

impl WasteState {
    /// The classification of `result`, when one was made for it on this page.
    pub(in crate::app) fn view_for(
        &self,
        result: &crate::model::ResultDocument,
    ) -> Option<&view::WasteView> {
        if self.classified_for.as_deref() != Some(fingerprint(result).as_str()) {
            return None;
        }
        self.done.as_ref().and_then(|done| done.view.as_ref().ok())
    }

    /// The volume basis in force: the material density only when the problem declares one.
    pub(super) fn basis(&mut self, density: Option<f64>) -> Volume {
        let chosen = *self.volume.get_or_insert(if density.is_some() {
            Volume::Density
        } else {
            Volume::Entered
        });
        if density.is_some() {
            chosen
        } else {
            Volume::Entered
        }
    }

    /// The nuclides the classification needs properties for: those active at a selected step,
    /// and H-3 when external H-3 is declared, because the evaluator adds it to the inventory even
    /// where the run made none.
    pub(super) fn nuclides(&self, steps: &[Value], selected: &[u64]) -> BTreeSet<String> {
        let mut nuclides = active_nuclides(steps, selected);
        if self.external_h3
            && !nuclides
                .iter()
                .any(|name| canonical(name) == canonical("H3"))
        {
            nuclides.insert("H3".to_owned());
        }
        nuclides
    }

    pub(super) fn selected(&self, steps: &[(u64, f64)]) -> Vec<u64> {
        steps
            .iter()
            .map(|(number, _)| *number)
            .filter(|number| !self.skipped.contains(number))
            .collect()
    }

    /// True when classifying would not leave a nuclide's properties out by accident: every one
    /// was looked up in the decay data now in the problem, or entered by hand.
    pub(super) fn properties_ready(&self, active: &BTreeSet<String>, document: &Value) -> bool {
        self.properties.ready(active, &document["decay"])
    }

    /// The nuclides a container needs properties for: those active in the open result at the
    /// target steps (when an item reads it), in a saved result an item reads, or declared.
    pub(super) fn package_nuclides(
        &self,
        result: Option<&ResultDocument>,
        targets: &[u64],
    ) -> BTreeSet<String> {
        let mut active = self.package.declared_nuclides(targets);
        if let Some(result) = result.filter(|_| self.package.uses_this_result()) {
            active.extend(active_nuclides(result.steps(), targets));
        }
        for item in &self.package.items {
            if item.source == Source::File {
                active.extend(item.file_nuclides.iter().cloned());
            }
        }
        active
    }
}

pub(super) fn canonical(name: &str) -> String {
    normalize_nuclide_key(name).unwrap_or_else(|_| name.to_owned())
}

pub(super) fn step_number(step: &Value, index: usize) -> u64 {
    step["step"].as_u64().unwrap_or(index as u64 + 1)
}

/// The one-based number and time of every step of the result.
pub(super) fn step_list(result: &ResultDocument) -> Vec<(u64, f64)> {
    result
        .steps()
        .iter()
        .enumerate()
        .map(|(index, step)| (step_number(step, index), model::number(&step["t_s"])))
        .collect()
}

/// The steps of the result labelled by their time, as the forms list them.
pub(super) fn labelled_steps(result: &ResultDocument) -> Vec<(u64, String)> {
    step_list(result)
        .into_iter()
        .map(|(n, t)| (n, model::readable_time(t)))
        .collect()
}

/// Every nuclide with positive activity at one of the selected steps.
pub(super) fn active_nuclides(steps: &[Value], selected: &[u64]) -> BTreeSet<String> {
    steps
        .iter()
        .enumerate()
        .filter(|(index, step)| selected.contains(&step_number(step, *index)))
        .flat_map(|(_, step)| step["activity_Bq_per_g"].as_object().into_iter().flatten())
        .filter(|(_, activity)| activity.as_f64().is_some_and(|a| a > 0.))
        .map(|(name, _)| name.clone())
        .collect()
}
