//! Drawing helpers shared by the workbench pages: the card grid, the toolbar file buttons and the sidebar fold header.

use super::*;

/// Cards of the same width, `most` to a row when they fit at 200 and two otherwise, each with a
/// title, up to three lines of text and one button. Returns the index of the card clicked.
pub(super) fn card_grid(
    ui: &mut egui::Ui,
    cards: &[(&str, &str, &str)],
    most: usize,
) -> Option<usize> {
    // each card adds its frame's margins and stroke (14) and the gap to the next (8), and egui
    // wraps single widgets, not groups
    let available = ui.available_width();
    let per_row = if available >= most as f32 * (200. + 14.) + (most - 1) as f32 * 8. {
        most
    } else {
        2
    };
    let width = ((available - (per_row as f32) * 14. - (per_row - 1) as f32 * 8.) / per_row as f32)
        .clamp(160., 300.);
    let mut picked = None;
    for (row, chunk) in cards.chunks(per_row).enumerate() {
        ui.horizontal(|ui| {
            for (i, (title, text, button)) in chunk.iter().enumerate() {
                let clicked = ui
                    .group(|ui| {
                        ui.set_width(width);
                        ui.set_min_height(140.);
                        ui.vertical(|ui| {
                            ui.strong(*title);
                            // three lines of room for every description, so the buttons line up
                            let lines = 3.2 * ui.text_style_height(&egui::TextStyle::Body);
                            ui.scope(|ui| {
                                ui.set_min_height(lines);
                                ui.label(*text);
                            });
                            ui.add_space(4.);
                            ui.button(*button).clicked()
                        })
                        .inner
                    })
                    .inner;
                if clicked {
                    picked = Some(row * per_row + i);
                }
            }
        });
    }
    picked
}

/// The four file actions of the toolbar, shortened on a mid-width window.
pub(super) fn file_buttons(
    ui: &mut egui::Ui,
    compact: bool,
    unsaved: bool,
) -> Option<ToolbarAction> {
    let mut action = None;
    if ui
        .button(if compact { "Open" } else { "Open problem…" })
        .on_hover_text("Open an ACTINV problem from your computer")
        .clicked()
    {
        action = Some(ToolbarAction::Open);
    }
    if ui
        .button(if compact {
            "Import deck…"
        } else {
            "Import FISPACT-II deck…"
        })
        .on_hover_text("Convert a FISPACT-II input deck into an ACTINV problem")
        .clicked()
    {
        action = Some(ToolbarAction::Import);
    }
    let download = if compact {
        "Download"
    } else {
        "Download problem"
    };
    if ui
        .button(if unsaved {
            format!("{download} •")
        } else {
            download.into()
        })
        .on_hover_text(if unsaved {
            "The problem has changes you have not downloaded"
        } else {
            "Save the problem to your computer"
        })
        .clicked()
    {
        action = Some(ToolbarAction::Download);
    }
    ui.separator();
    if ui
        .button(if compact {
            "Open result"
        } else {
            "Open result…"
        })
        .on_hover_text("Open a result saved from ACTINV to explore it")
        .clicked()
    {
        action = Some(ToolbarAction::OpenResult);
    }
    action
}

/// A folding sidebar caption with a painted triangle: the UI font has no arrow glyphs.
pub(super) fn fold_header(
    ui: &mut egui::Ui,
    caption: &str,
    open: bool,
    accent: Color32,
) -> egui::Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let (rect, mark) = ui.allocate_exact_size(egui::vec2(8., 8.), egui::Sense::click());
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
            egui::Label::new(RichText::new(caption).small().color(accent))
                .sense(egui::Sense::click()),
        );
        mark | label
    })
    .inner
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}
