//! The window chrome: theme, outcome chip, toolbar, sidebar navigation and the step ticks.

use super::*;

impl Desktop {
    pub(super) fn apply_theme(&self, ctx: &egui::Context) {
        ctx.set_theme(match self.theme.as_str() {
            "Dark" => egui::ThemePreference::Dark,
            "System" => egui::ThemePreference::System,
            _ => egui::ThemePreference::Light,
        });
    }

    /// Show a short outcome beside Validate and Run: `ok` or `failed`, with the full message on hover.
    pub(crate) fn flash_outcome(
        &mut self,
        result: &Result<String, String>,
        ok: &str,
        failed: &str,
    ) {
        let (good, word, message) = match result {
            Ok(message) => (true, ok, message),
            Err(message) => (false, failed, message),
        };
        self.flash = Some((Instant::now(), good, word.to_owned(), message.clone()));
    }

    /// The outcome chip: it fades in so a repeated click visibly blinks, stays a few seconds (a
    /// failure longer), then fades out.
    fn flash_chip(&mut self, ui: &mut egui::Ui) {
        let Some((at, good, word, message)) = &self.flash else {
            return;
        };
        let age = at.elapsed().as_secs_f32();
        let life = if *good { 4. } else { 8. };
        if age >= life {
            self.flash = None;
            return;
        }
        let alpha = (age / 0.15).min(1.).min((life - age) / 0.8);
        let colour = if *good {
            crate::visuals::accent(ui)
        } else {
            ui.visuals().error_fg_color
        };
        let galley = ui.painter().layout_no_wrap(
            word.clone(),
            egui::TextStyle::Button.resolve(ui.style()),
            colour.gamma_multiply(alpha),
        );
        let size = egui::vec2(galley.size().x + 22., ui.spacing().interact_size.y + 4.);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, size.y / 2., colour.gamma_multiply(alpha * 0.12));
        painter.rect_stroke(
            rect,
            size.y / 2.,
            egui::Stroke::new(1., colour.gamma_multiply(alpha)),
            egui::StrokeKind::Inside,
        );
        painter.galley(rect.center() - galley.size() / 2., galley, colour);
        if !message.is_empty() {
            response.on_hover_text(message.as_str());
        }
        ui.ctx().request_repaint_after(Duration::from_millis(30));
    }

    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui) {
        let accent = crate::visuals::accent(ui);
        let bar = egui::Panel::top("toolbar").show(ui, |ui| {
            // Below 1100 px the two file buttons shorten and the subtitle goes, so the toolbar fits
            // the minimum window; narrower still, the left side wraps rather than run under the
            // right, whose width is kept from the frame before.
            let compact = ui.ctx().content_rect().width() < 1100.;
            ui.horizontal(|ui| {
                let left = (ui.available_width() - self.toolbar_right - 12.).max(240.);
                ui.allocate_ui_with_layout(
                    egui::vec2(left, 0.),
                    egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true),
                    |ui| {
                        ui.image((self.logo.id(), Vec2::splat(44.)));
                        ui.vertical(|ui| {
                            ui.label(RichText::new("ACTINV").size(24.).strong());
                            if !compact {
                                ui.label(
                                    RichText::new("AVILA LABS  /  ACTIVATION & INVENTORY")
                                        .size(10.)
                                        .color(accent),
                                );
                            }
                        });
                        ui.separator();
                        let open = ui
                            .button(if compact { "Open" } else { "Open problem" })
                            .on_hover_text("Load an ACTINV specification (Ctrl+O)");
                        self.tour.mark("open", open.rect);
                        if open.clicked() {
                            self.request(Pending::Open);
                        }
                        let import = ui
                            .button(if compact { "Import deck…" } else { "Import FISPACT-II deck…" })
                            .on_hover_text("Convert a FISPACT-II input deck into an ACTINV problem (Ctrl+I)");
                        self.tour.mark("import", import.rect);
                        if import.clicked() {
                            self.import.get_or_insert_with(ImportState::default);
                        }
                        if ui
                            .button(if self.dirty() { "Save •" } else { "Save" })
                            .on_hover_text("Save problem (Ctrl+S)")
                            .clicked()
                        {
                            self.save_problem();
                        }
                        let valid = ui.button("Validate");
                        self.tour.mark("validate", valid.rect);
                        if valid.clicked() {
                            let r = self.validate().map(|_| "Specification and input locations are valid. File hashes and evaluated data are checked during the solve.".into());
                            self.flash_outcome(&r, "Valid", "Not valid");
                            self.report(r);
                        }
                        match &self.job {
                            None => {
                                let run = ui.add(
                                    egui::Button::new(RichText::new("▶ Run").color(Color32::WHITE))
                                        .fill(BLUE),
                                );
                                if run.clicked() {
                                    self.run(ui.ctx());
                                }
                            }
                            Some(job) => {
                                let what = if job.kind == JobKind::Calculation {
                                    "Running"
                                } else {
                                    "Working"
                                };
                                ui.add_enabled(
                                    false,
                                    egui::Button::new(format!(
                                        "{what}… {:.0} s",
                                        job.started.elapsed().as_secs_f64()
                                    )),
                                );
                                ui.spinner();
                            }
                        }
                        self.flash_chip(ui);
                    },
                );
                self.toolbar_right = ui
                    .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.suite.controls(ui);
                    if ui.button("? Help").clicked() {
                        self.help = true;
                    }
                    let before = self.theme.clone();
                    egui::ComboBox::from_id_salt("appearance")
                        .selected_text(&self.theme)
                        .width(80.)
                        .show_ui(ui, |ui| {
                            for choice in ["Light", "Dark", "System"] {
                                ui.selectable_value(&mut self.theme, choice.into(), choice);
                            }
                        });
                    if before != self.theme {
                        self.apply_theme(ui.ctx());
                    }
                    ui.min_rect().width()
                })
                .inner;
            });
        });
        self.suite.show(ui.ctx(), bar.response.rect.bottom());
        if let Some(notice) = self.suite.take_notice() {
            self.report(Err(notice));
        }
    }

    pub(super) fn navigation(&mut self, ui: &mut egui::Ui) {
        let accent = crate::visuals::accent(ui);
        egui::Panel::left("navigation")
            .default_size(205.)
            .min_size(165.)
            .resizable(true)
            .show(ui, |ui| {
                // The pages and the foot do not fit the minimum window height; scroll then.
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // the rows and gaps are as small as keep the pages apart, so every page
                        // and the foot fit the default window without scrolling
                        ui.spacing_mut().item_spacing.y = 3.;
                        ui.spacing_mut().button_padding.y = 5.;
                        ui.add_space(8.);
                        let mut group = None;
                        for page in Page::ALL {
                            let g = page.group();
                            if group != Some(g) {
                                if group.is_some() {
                                    ui.add_space(10.);
                                }
                                if let Some(caption) = g.caption() {
                                    if g.folds() {
                                        // the current page keeps its group open
                                        let here = self.page.group() == g;
                                        let open = here || self.nav_open.contains(&g);
                                        let header = ui
                                            .horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 4.;
                                                // a painted triangle: the UI font has no arrow glyphs
                                                let (rect, mark) = ui.allocate_exact_size(
                                                    egui::vec2(8., 8.),
                                                    egui::Sense::click(),
                                                );
                                                let (c, r) = (rect.center(), 3.5);
                                                let points = if open {
                                                    vec![
                                                        c + egui::vec2(-r, -r * 0.6),
                                                        c + egui::vec2(r, -r * 0.6),
                                                        c + egui::vec2(0., r * 0.8),
                                                    ]
                                                } else {
                                                    vec![
                                                        c + egui::vec2(-r * 0.6, -r),
                                                        c + egui::vec2(r * 0.8, 0.),
                                                        c + egui::vec2(-r * 0.6, r),
                                                    ]
                                                };
                                                ui.painter().add(egui::Shape::convex_polygon(
                                                    points,
                                                    accent,
                                                    egui::Stroke::NONE,
                                                ));
                                                let label = ui.add(
                                                    egui::Label::new(
                                                        RichText::new(caption)
                                                            .small()
                                                            .color(accent),
                                                    )
                                                    .sense(egui::Sense::click()),
                                                );
                                                mark | label
                                            })
                                            .inner
                                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                                        if header.clicked() && !here {
                                            if open {
                                                self.nav_open.retain(|o| *o != g);
                                            } else {
                                                self.nav_open.push(g);
                                            }
                                        }
                                    } else {
                                        ui.label(RichText::new(caption).small().color(accent));
                                    }
                                }
                                group = Some(g);
                            }
                            if g.folds() && self.page.group() != g && !self.nav_open.contains(&g) {
                                continue;
                            }
                            // Setup steps are numbered and ticked when ready; result pages dim
                            // until a result is loaded, and stay clickable to explain themselves.
                            let label = match page.step() {
                                Some(n) => format!("{n}  {}", page.label()),
                                None => page.label().to_owned(),
                            };
                            // dimmed only when not selected: weak text on the selection fill
                            // is unreadable
                            let text = if page.needs_result()
                                && self.result.is_none()
                                && self.page != page
                            {
                                RichText::new(label).weak()
                            } else {
                                RichText::new(label)
                            };
                            // the tick sits at the sidebar's right edge so the ticks line up
                            ui.horizontal(|ui| {
                                if ui.selectable_label(self.page == page, text).clicked() {
                                    // a message about the last action goes stale on another
                                    // page; an error stays until it is dealt with
                                    if self.page != page && !self.error && self.job.is_none() {
                                        self.status.clear();
                                    }
                                    self.page = page;
                                }
                                if step_ready(&self.document, page) {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.add_space(8.);
                                            crate::visuals::tick(ui, accent)
                                                .on_hover_text("This step is filled in");
                                        },
                                    );
                                }
                            });
                        }
                        ui.add_space(12.);
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(
                                    !self.undo.is_empty() && !self.raw_dirty,
                                    egui::Button::new("Undo edit"),
                                )
                                .clicked()
                            {
                                if let Some(v) = self.undo.pop() {
                                    self.redo.push(std::mem::replace(&mut self.document, v));
                                }
                            }
                            if ui
                                .add_enabled(
                                    !self.redo.is_empty() && !self.raw_dirty,
                                    egui::Button::new("Redo edit"),
                                )
                                .clicked()
                            {
                                if let Some(v) = self.redo.pop() {
                                    self.undo.push(std::mem::replace(&mut self.document, v));
                                }
                            }
                        });
                        ui.add_space(12.);
                        ui.label(
                            RichText::new(
                                "Same solver. Traceable inputs.\nEvery data gap stays visible.",
                            )
                            .small()
                            .weak(),
                        );
                    });
            });
    }
}

/// Whether the sidebar ticks a setup step: its part of the problem is filled in (see
/// `views::check`); Check & run is ticked when every other step is.
pub(super) fn step_ready(document: &Value, page: Page) -> bool {
    use crate::views::{check, Target};
    match page {
        Page::Material => check::ready(document, Target::Material),
        Page::Schedule => check::ready(document, Target::Schedule),
        Page::Spectrum => check::ready(document, Target::Spectrum),
        Page::Outputs => check::ready(document, Target::Outputs),
        Page::CheckRun => check::assess(document).iter().all(|line| line.ready),
        _ => false,
    }
}
