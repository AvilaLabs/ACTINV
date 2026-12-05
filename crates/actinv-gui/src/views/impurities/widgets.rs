//! Small drawing helpers shared by the setup and result views.
use crate::{
    model,
    visuals::{compact_number, BLUE},
};
use eframe::egui::{self, Color32, RichText};

pub(super) fn muted(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(175, 184, 205)
    } else {
        Color32::from_rgb(85, 93, 112)
    }
}

pub(super) fn good(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(120, 200, 140)
    } else {
        Color32::from_rgb(20, 110, 50)
    }
}

pub(super) fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style())
        .inner_margin(16.)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
    ui.add_space(8.);
}

pub(super) fn primary(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).color(Color32::WHITE)).fill(BLUE),
    )
}

/// A wt% field. Shares are small, so the drag is fine and the text shows them in full.
pub(super) fn share(ui: &mut egui::Ui, value: &mut f64) -> bool {
    ui.add(
        egui::DragValue::new(value)
            .custom_parser(model::parse_finite)
            .custom_formatter(|n, _| compact_number(n))
            .speed(0.001)
            .range(0.0..=100.0),
    )
    .changed()
}

/// An optional positive limit: a checkbox, then its value.
pub(super) fn limit_field(ui: &mut egui::Ui, limit: &mut Option<f64>, default: f64, unit: &str) {
    let mut on = limit.is_some();
    if ui.checkbox(&mut on, "with a limit").changed() {
        *limit = on.then_some(default);
    }
    if let Some(value) = limit {
        let speed = value.abs() * 0.01 + 1e-12;
        ui.add(
            egui::DragValue::new(value)
                .custom_parser(model::parse_finite)
                .custom_formatter(|n, _| compact_number(n))
                .speed(speed)
                .range(f64::MIN_POSITIVE..=f64::MAX),
        );
        ui.label(RichText::new(unit).color(muted(ui)));
    }
}
