//! The frame around the pages: the toolbar, the sidebar, the page list, the studies hub, and which pages and steps the browser offers.

use super::*;

pub(super) fn page_for(target: Target) -> Page {
    match target {
        Target::Material => Page::Material,
        Target::Schedule => Page::Schedule,
        Target::Spectrum => Page::Spectrum,
        Target::Outputs => Page::Outputs,
        Target::CheckRun => Page::CheckRun,
        Target::Data => Page::Data,
        Target::Advanced => Page::Advanced,
    }
}

/// The pages the browser offers: the desktop's, less the two that run the solver.
/// Whether the top bar ticks a setup step (see `views::check`); Check & run is ticked when every
/// other step is.
pub(super) fn step_ready(problem: &Value, page: Page) -> bool {
    match page {
        Page::Material => check::ready(problem, Target::Material),
        Page::Schedule => check::ready(problem, Target::Schedule),
        Page::Spectrum => check::ready(problem, Target::Spectrum),
        Page::Outputs => check::ready(problem, Target::Outputs),
        Page::CheckRun => check::assess(problem).iter().all(|line| line.ready),
        _ => false,
    }
}

pub(super) fn browser_pages() -> impl Iterator<Item = Page> {
    Page::ALL
        .into_iter()
        .filter(|page| !matches!(page, Page::Sweep | Page::Mesh | Page::Measurements))
}

impl Workbench {
    /// Global actions, the same on every page: the problem and result files on the left, the
    /// appearance and the account on the right. On a narrow window the files move into the menu.
    /// Returns the bar's bottom edge.
    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui) -> f32 {
        let width = ui.ctx().content_rect().width();
        let (narrow, compact) = (width < NARROW, width < 1100.);
        let unsaved = self.raw_dirty || self.problem != self.saved;
        crate::web::mark_unsaved(unsaved);
        let mut action = None;
        let bar = egui::Panel::top("toolbar").show(ui, |ui| {
            egui::containers::Sides::new().shrink_left().show(
                ui,
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if narrow {
                            let text = if self.menu_open { "Close menu" } else { "Menu" };
                            if ui.selectable_label(self.menu_open, text).clicked() {
                                self.menu_open = !self.menu_open;
                            }
                        } else {
                            action = file_buttons(ui, compact, unsaved);
                        }
                        if self.pending_file.is_some() {
                            ui.spinner();
                        }
                    });
                },
                |ui| {
                    self.suite.controls(ui);
                    let text = if self.dark {
                        "Light theme"
                    } else {
                        "Dark theme"
                    };
                    if ui.button(text).clicked() {
                        self.dark = !self.dark;
                        ui.ctx().set_theme(if self.dark {
                            egui::ThemePreference::Dark
                        } else {
                            egui::ThemePreference::Light
                        });
                    }
                },
            );
        });
        if let Some(action) = action {
            self.file_action(action, &ui.ctx().clone());
        }
        bar.response.rect.bottom()
    }

    pub(super) fn file_action(&mut self, action: ToolbarAction, ctx: &egui::Context) {
        match action {
            ToolbarAction::Open => self.pick(FileKind::Problem, &["json"], ctx),
            ToolbarAction::Import => {
                self.import.get_or_insert_with(ImportState::default);
            }
            ToolbarAction::Download => self.export_problem(),
            ToolbarAction::OpenResult => self.pick(FileKind::Result, &["json"], ctx),
        }
    }

    /// The sidebar of a wide window. A narrow window shows the same list full width, from the
    /// Menu button.
    pub(super) fn sidebar(&mut self, ui: &mut egui::Ui) {
        if ui.ctx().content_rect().width() < NARROW {
            return;
        }
        // A fixed width: the ticks are laid out right to left, so a panel sized to its content
        // would widen to whatever it is allowed and cover the page.
        egui::Panel::left("navigation")
            .exact_size(215.)
            .resizable(false)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.nav_list(ui, false));
            });
    }

    /// The pages in the order a calculation is set up and read. Results are listed once there is
    /// one to read, and the studies open from one page of cards. In the narrow menu the file
    /// actions come first.
    pub(super) fn nav_list(&mut self, ui: &mut egui::Ui, narrow: bool) {
        let accent = visuals::accent(ui);
        ui.spacing_mut().item_spacing.y = 3.;
        ui.spacing_mut().button_padding.y = 5.;
        ui.add_space(8.);
        if narrow {
            let unsaved = self.raw_dirty || self.problem != self.saved;
            let action = ui
                .horizontal_wrapped(|ui| file_buttons(ui, false, unsaved))
                .inner;
            if let Some(action) = action {
                self.menu_open = false;
                self.file_action(action, &ui.ctx().clone());
            }
            ui.add_space(10.);
        }
        let mut go = None;
        let mut hub = false;
        let item = |ui: &mut egui::Ui, selected: bool, text: String, ready: bool| {
            ui.horizontal(|ui| {
                let clicked = ui.selectable_label(selected, text).clicked();
                // the tick sits at the list's right edge so the ticks line up
                if ready {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(8.);
                        visuals::tick(ui, accent).on_hover_text("This step is filled in");
                    });
                }
                clicked
            })
            .inner
        };
        let current = if self.hub { None } else { Some(self.page) };
        if item(ui, current == Some(Page::Start), "Start".into(), false) {
            go = Some(Page::Start);
        }
        ui.add_space(10.);
        ui.label(
            RichText::new(Group::Setup.caption().unwrap_or_default())
                .small()
                .color(accent),
        );
        for page in Page::STEPS {
            let n = page.step().unwrap_or_default();
            let ready = step_ready(&self.problem, page);
            if item(
                ui,
                current == Some(page),
                format!("{n}  {}", page.label()),
                ready,
            ) {
                go = Some(page);
            }
        }
        ui.add_space(10.);
        ui.label(
            RichText::new(Group::Results.caption().unwrap_or_default())
                .small()
                .color(accent),
        );
        let results = browser_pages().filter(|p| p.needs_result() && *p != Page::Waste);
        let mut listed = false;
        for page in results {
            // a result page without a result is listed only while it is shown
            if self.result.is_some() || current == Some(page) {
                listed = true;
                if item(ui, current == Some(page), page.label().into(), false) {
                    go = Some(page);
                }
            }
        }
        if !listed {
            ui.label(RichText::new("Open a result to explore it here.").weak());
        }
        ui.add_space(10.);
        ui.label(
            RichText::new(Group::Studies.caption().unwrap_or_default())
                .small()
                .color(accent),
        );
        let in_study = current.is_some_and(|p| STUDIES.iter().any(|s| s.0 == p));
        if item(ui, self.hub, "All studies".into(), false) {
            hub = true;
        }
        // inside a study, its neighbours are one click away
        if in_study {
            for (page, title, _) in STUDIES {
                ui.horizontal(|ui| {
                    ui.add_space(12.);
                    if ui.selectable_label(current == Some(page), title).clicked() {
                        go = Some(page);
                    }
                });
            }
        }
        ui.add_space(10.);
        let here = current.is_some_and(|p| p.group() == Group::Tools);
        let open = here || !Group::Tools.folds() || self.nav_open.contains(&Group::Tools);
        if fold_header(ui, Group::Tools.caption().unwrap_or_default(), open, accent).clicked()
            && !here
        {
            if open {
                self.nav_open.retain(|g| *g != Group::Tools);
            } else {
                self.nav_open.push(Group::Tools);
            }
        }
        if open {
            for page in [Page::Data, Page::Advanced] {
                if item(ui, current == Some(page), page.label().into(), false) {
                    go = Some(page);
                }
            }
        }
        if let Some(page) = go {
            self.page = page;
            self.hub = false;
            self.menu_open = false;
        } else if hub {
            self.hub = true;
            self.hub_from = self.page;
            self.menu_open = false;
        }
    }

    /// The studies, one card each. The browser sets a study up and reads its result; the desktop
    /// app or the command line runs it.
    pub(super) fn studies_hub(&mut self, ui: &mut egui::Ui) {
        visuals::heading(
            ui,
            "Studies",
            "Questions that take many calculations. Set one up here and download it; the desktop app or the command line runs it, and its result opens here.",
        );
        let cards: Vec<_> = STUDIES
            .iter()
            .map(|(_, title, text)| (*title, *text, "Open"))
            .collect();
        // five cards sit three and two; four to a row would leave one alone
        if let Some(i) = card_grid(ui, &cards, 3) {
            self.page = STUDIES[i].0;
            self.hub = false;
        }
    }

    pub(super) fn advanced_page(&mut self, ui: &mut egui::Ui) {
        visuals::heading(
            ui,
            "Advanced specification",
            "Edit every ACTINV option. Apply checks the schema; Validate checks the scientific inputs.",
        );
        if !self.raw_dirty && self.raw_source != self.problem {
            self.raw = serde_json::to_string_pretty(&self.problem).unwrap_or_default();
            self.raw_source = self.problem.clone();
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.raw_dirty, egui::Button::new("Apply JSON edits"))
                .clicked()
            {
                let result = model::decode_problem(&self.raw).map(|value| {
                    self.problem = value;
                    self.raw_dirty = false;
                    "JSON edits applied. Validate the problem before downloading.".into()
                });
                self.report(result);
            }
            if ui
                .add_enabled(self.raw_dirty, egui::Button::new("Discard JSON edits"))
                .clicked()
            {
                self.raw_dirty = false;
            }
            ui.label("Other editors pause while JSON edits are pending.");
        });
        if ui
            .add(
                egui::TextEdit::multiline(&mut self.raw)
                    .code_editor()
                    .desired_rows(28)
                    .desired_width(f32::INFINITY),
            )
            .changed()
        {
            self.raw_dirty = true;
        }
    }
}
