//! Files in and out of the workbench: the kinds it opens, the examples it serves, and loading, exporting and importing a file.

use super::*;

pub(super) const FILE_TOO_LARGE: &str =
    "This workbench accepts files up to 32 MiB. Use the desktop app for larger results.";
/// Shown beside the pickers: a browser cannot reveal where a file lives on disk.
pub(super) const PIN_NOTE: &str = "Files chosen here are recorded by file name with their SHA-256. Keep each file where you run ACTINV so that name resolves, or edit the path.";
pub(super) const METRICS: [&str; 3] =
    ["Activity (Bq/g)", "Total heat (W/g)", "Inventory (atoms/g)"];
pub(super) type FileRead = Result<(FileKind, String, Vec<u8>), String>;

#[derive(Clone, Copy)]
pub(super) enum FileKind {
    Auto,
    Problem,
    Result,
    Compare,
    /// A data file whose name and SHA-256 are written into a spec field.
    Pin(PinField),
    /// One of the three files of the deck import dialog.
    Import(ImportSlot),
    /// A one-column spectrum text file for the Spectrum page.
    Spectrum,
    /// A waste result, an intrusion-screen result or a twin result with `waste_classification`.
    WasteResult,
    /// An `actinv-waste-spec-1` document for the editor on the Waste class page.
    WasteSpec,
    /// An `actinv-impurities-result-1` for the Impurities page.
    ScreenResult,
    /// A container, ranges or how-sure result for the Waste class page.
    WasteAnswer,
    /// A run result or dose-rate table for the Maintenance page.
    DoseRates,
}

/// A result computed ahead of time that the Start page can open.
pub(super) struct WebExample {
    pub(super) file: &'static str,
    pub(super) kind: FileKind,
    /// The name the result pages show for it.
    pub(super) label: &'static str,
    pub(super) button: &'static str,
    pub(super) text: &'static str,
}

pub(super) const EXAMPLES: [WebExample; 2] = [
    WebExample {
        file: "iron-result.json",
        kind: FileKind::Result,
        label: "Example result: the iron example",
        button: "Iron example's result",
        text: "1 g of iron after 5 minutes at the FNS 14 MeV source, with an hour of cooling: the iron example, as ACTINV solved it.",
    },
    WebExample {
        file: "impurities-result.json",
        kind: FileKind::ScreenResult,
        label: "Example screen: impurities in a reduced-activation steel",
        button: "Impurity screen of a steel",
        text: "Which trace elements of a fusion steel drive its decay heat and its Nb-94 after two years at the first wall, and how far each may rise.",
    },
];

/// Fetch a file served beside the app.
pub(super) async fn fetch_bytes(url: &str) -> Result<Vec<u8>, String> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;
    let failed = |_: wasm_bindgen::JsValue| {
        format!("Could not fetch {url}; check the connection and try again.")
    };
    let window = web_sys::window().ok_or("No browser window")?;
    let response: web_sys::Response = JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(failed)?
        .dyn_into()
        .map_err(failed)?;
    if !response.ok() {
        return Err(format!(
            "Could not fetch {url}: HTTP {}.",
            response.status()
        ));
    }
    let buffer = JsFuture::from(response.array_buffer().map_err(failed)?)
        .await
        .map_err(failed)?;
    Ok(js_sys::Uint8Array::new(&buffer).to_vec())
}

impl Workbench {
    pub(super) fn report(&mut self, result: Result<String, String>) {
        match result {
            Ok(message) => {
                self.status = message;
                self.error = false;
            }
            Err(message) => {
                self.status = message;
                self.error = true;
            }
        }
    }

    pub(super) fn replace_problem_allowed(&self) -> bool {
        if !self.raw_dirty && self.problem == self.saved {
            return true;
        }
        web_sys::window()
            .and_then(|window| {
                window.confirm_with_message(
            "Replace the current problem? Changes that have not been downloaded will be lost."
        ).ok()
            })
            .unwrap_or(false)
    }

    /// Open the browser's file dialog; the chosen file arrives in `logic` as `kind`. No filter
    /// when `extensions` is empty.
    pub(super) fn pick(&mut self, kind: FileKind, extensions: &[&str], ctx: &egui::Context) {
        if self.pending_file.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending_file = Some(rx);
        let ctx = ctx.clone();
        let extensions: Vec<String> = extensions.iter().map(|e| (*e).to_owned()).collect();
        wasm_bindgen_futures::spawn_local(async move {
            let mut dialog = rfd::AsyncFileDialog::new();
            if !extensions.is_empty() {
                dialog = dialog.add_filter("Files", &extensions);
            }
            if let Some(file) = dialog.pick_file().await {
                let name = file.file_name();
                if file.inner().size() > MAX_FILE_BYTES as f64 {
                    let _ = tx.send(Err(FILE_TOO_LARGE.into()));
                } else {
                    let bytes = file.read().await;
                    let _ = tx.send(Ok((kind, name, bytes)));
                }
            }
            ctx.request_repaint();
        });
    }

    /// Open a result computed ahead of time (`scripts/web_examples.py`) and served beside the app
    /// at `examples/`, as if the visitor had opened the file.
    pub(super) fn open_example(&mut self, example: &WebExample, ctx: &egui::Context) {
        if self.pending_file.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending_file = Some(rx);
        self.report(Ok(format!("Fetching {}…", example.label)));
        let ctx = ctx.clone();
        let (file, kind, label) = (example.file, example.kind, example.label);
        wasm_bindgen_futures::spawn_local(async move {
            let read = fetch_bytes(&format!("./examples/{file}"))
                .await
                .map(|bytes| (kind, label.to_owned(), bytes));
            let _ = tx.send(read);
            ctx.request_repaint();
        });
    }

    /// Start the file dialog a view asked for through the `BrowserPicker`.
    pub(super) fn start_pin(&mut self, request: Option<PinRequest>, ctx: &egui::Context) {
        let Some(request) = request else {
            return;
        };
        match pin_field_for(&request.title) {
            Some(field) => {
                let extensions: Vec<&str> = request.extensions.iter().map(String::as_str).collect();
                self.pick(FileKind::Pin(field), &extensions, ctx);
            }
            None => self.report(Err(format!(
                "{} cannot be chosen in the browser. Type the file name and its SHA-256 instead.",
                request.title
            ))),
        }
    }

    pub(super) fn load(
        &mut self,
        kind: FileKind,
        name: String,
        bytes: &[u8],
    ) -> Result<String, String> {
        if bytes.len() > MAX_FILE_BYTES {
            return Err(FILE_TOO_LARGE.into());
        }
        match kind {
            FileKind::Pin(field) => {
                let sha256 = format!("{:x}", Sha256::digest(bytes));
                apply_pin(&mut self.problem, field, &name, &sha256);
                return Ok(format!(
                    "Pinned {name} (SHA-256 {}…). The problem records the file name only; keep the file where you run ACTINV.",
                    &sha256[..12]
                ));
            }
            FileKind::Import(slot) => {
                // Read leniently: a stray non-UTF-8 byte in a deck must not stop the conversion.
                let text = String::from_utf8_lossy(bytes).into_owned();
                return match &mut self.import {
                    Some(state) => {
                        state.set_file(slot, name.clone(), text);
                        Ok(format!("Read {name}."))
                    }
                    None => Err("The import dialog was closed; the file was not used.".into()),
                };
            }
            FileKind::DoseRates => return self.maintenance.add_file(&name, bytes),
            FileKind::Spectrum => {
                self.spectrum_text = String::from_utf8_lossy(bytes).into_owned();
                return Ok(format!(
                    "Read {name}. Check and apply the group values below."
                ));
            }
            FileKind::Auto
            | FileKind::Problem
            | FileKind::Result
            | FileKind::Compare
            | FileKind::WasteResult
            | FileKind::WasteSpec
            | FileKind::ScreenResult
            | FileKind::WasteAnswer => {}
        }
        let text = std::str::from_utf8(bytes).map_err(|_| "Choose an ACTINV JSON text file")?;
        let kind = if matches!(kind, FileKind::Auto) {
            let value: Value =
                serde_json::from_str(text).map_err(|error| format!("Invalid JSON: {error}"))?;
            match waste::detect(&value) {
                _ if value["schema"] == crate::views::impurities::RESULT_SCHEMA => {
                    FileKind::ScreenResult
                }
                _ if waste_answer_question(&value).is_some() => FileKind::WasteAnswer,
                Some(Detected::Spec) => FileKind::WasteSpec,
                Some(Detected::Result) => FileKind::WasteResult,
                None if value.get("steps").is_some() => FileKind::Result,
                None => FileKind::Problem,
            }
        } else {
            kind
        };
        match kind {
            FileKind::Auto | FileKind::Problem => {
                let problem = model::decode_problem(text)?;
                if !self.replace_problem_allowed() {
                    return Ok("Kept the current problem.".into());
                }
                self.saved = problem.clone();
                self.problem = problem;
                self.raw.clear();
                self.raw_source = Value::Null;
                self.raw_dirty = false;
                self.page = Page::CheckRun;
                Ok(format!(
                    "Opened {name}. Data paths are preserved for the desktop app."
                ))
            }
            FileKind::Result | FileKind::Compare => {
                let value =
                    serde_json::from_str(text).map_err(|error| format!("Invalid JSON: {error}"))?;
                let result = ResultDocument::parse(value, name.clone())?;
                if matches!(kind, FileKind::Compare) {
                    self.comparison = Some(result);
                } else {
                    self.step = summary::shutdown_step(&result).unwrap_or(0);
                    self.result = Some(result);
                    self.comparison = None;
                    self.selected.clear();
                    self.tables = TablesState::default();
                    self.photons = PhotonsState::default();
                    self.pathways = PathwaysState::default();
                }
                self.page = Page::Summary;
                Ok(format!("Opened {name}."))
            }
            FileKind::WasteResult => {
                let value: Value =
                    serde_json::from_str(text).map_err(|error| format!("Invalid JSON: {error}"))?;
                self.waste_result = Some((name.clone(), waste::read_result(text)?, value));
                self.waste_question = Question::Class;
                self.page = Page::Waste;
                Ok(format!("Opened {name}."))
            }
            FileKind::WasteAnswer => {
                let value: Value =
                    serde_json::from_str(text).map_err(|error| format!("Invalid JSON: {error}"))?;
                let question = waste_answer_question(&value)
                    .ok_or("Choose a container, ranges or how-sure waste result")?;
                self.waste_answers.retain(|(q, ..)| *q != question);
                self.waste_answers.push((question, name.clone(), value));
                self.waste_question = question;
                self.page = Page::Waste;
                Ok(format!("Opened {name}."))
            }
            FileKind::ScreenResult => {
                let value: Value =
                    serde_json::from_str(text).map_err(|error| format!("Invalid JSON: {error}"))?;
                crate::views::impurities::check_result(&value)?;
                self.impurities.result = Some((name.clone(), value));
                self.impurities.showing_result = true;
                self.page = Page::Impurities;
                Ok(format!("Opened {name}."))
            }
            FileKind::WasteSpec => {
                waste::check_spec(text)?;
                self.waste_spec = text.to_owned();
                self.page = Page::Waste;
                Ok(format!(
                    "Opened {name}. Edit it below, then download it and run it with `actinv waste`."
                ))
            }
            // handled above
            FileKind::Pin(_) | FileKind::Import(_) | FileKind::Spectrum | FileKind::DoseRates => {
                Ok(String::new())
            }
        }
    }

    pub(super) fn export_problem(&mut self) {
        let result = (|| {
            if self.raw_dirty {
                return Err("Apply or discard the JSON edits before downloading.".into());
            }
            Spec::from_json(&self.problem.to_string())?;
            let text =
                serde_json::to_string_pretty(&self.problem).map_err(|error| error.to_string())?;
            web::download("problem.json", text.as_bytes())?;
            self.saved = self.problem.clone();
            Ok("Problem download started. Run it with ACTINV on your computer.".into())
        })();
        self.report(result);
    }

    /// Replace the problem with a converted deck. It is a new, unsaved problem.
    pub(super) fn use_imported(&mut self, spec: Value) -> bool {
        let problem = match model::decode_problem(&spec.to_string()) {
            Ok(problem) => problem,
            Err(error) => {
                self.report(Err(format!(
                    "The converted deck is not a valid ACTINV problem: {error}"
                )));
                return false;
            }
        };
        if !self.replace_problem_allowed() {
            self.report(Ok("Kept the current problem.".into()));
            return false;
        }
        self.problem = problem;
        // no clean copy: the converted problem has not been downloaded yet
        self.saved = Value::Null;
        self.raw.clear();
        self.raw_source = Value::Null;
        self.raw_dirty = false;
        self.page = Page::CheckRun;
        self.report(Ok("Deck imported as a new problem. Add anything the report listed as required, then download it.".into()));
        true
    }

    /// The import dialog: the shared view in a window, and what its actions need from the browser.
    pub(super) fn import_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.import.take() else {
            return;
        };
        let mut action = ImportAction::None;
        let height = (ctx.content_rect().height() - 140.).max(200.);
        egui::Window::new("Import FISPACT-II deck")
            .collapsible(false)
            .default_width(780.)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .show(ui, |ui| {
                        action = import::show(ui, &mut state);
                    });
            });
        let mut keep = true;
        match action {
            ImportAction::None => {}
            ImportAction::Choose(slot) => self.pick(FileKind::Import(slot), &[], ctx),
            ImportAction::Use(spec) => keep = !self.use_imported(spec),
            ImportAction::SaveReport {
                file_name,
                contents,
            } => {
                let saved = web::download(&file_name, contents.as_bytes());
                self.report(saved.map(|()| "Report download started.".into()));
            }
            ImportAction::Open(target) => self.page = page_for(target),
            ImportAction::Close => keep = false,
        }
        if keep {
            self.import = Some(state);
        }
    }
}
