//! Impurities: which trace elements drive an endpoint, the worst case over their declared ranges,
//! and how far each may rise before a limit is reached. The view builds an `actinv-impurities-1`
//! screen from the open problem and draws an `actinv-impurities-result-1`; `actinv impurities`
//! computes the result, in the desktop worker or on the command line. The view computes no
//! numbers of its own: every value it shows is a field of the result.
mod endpoints;
mod readout;
mod result;
mod screen;
mod setup;
mod state;
#[cfg(test)]
mod tests;
mod widgets;

pub use self::screen::{check_result, screen_document};
// Only the desktop page strips nulls; the browser build re-exports it unused.
#[cfg_attr(target_arch = "wasm32", allow(unused_imports))]
pub use self::screen::without_nulls;
pub use self::state::ImpuritiesState;

use self::result::result_view;
use self::screen::sync;
use self::setup::setup_view;
use eframe::egui;
use serde_json::Value;

pub const SCREEN_SCHEMA: &str = "actinv-impurities-1";
pub const RESULT_SCHEMA: &str = "actinv-impurities-result-1";

/// What the shell must do after the page was drawn.
#[derive(Debug, PartialEq, Eq)]
pub enum ImpuritiesAction {
    None,
    /// Run the screen (desktop) — the shell builds it with `screen_document`.
    Screen,
    /// Save the screen document for `actinv impurities`.
    SaveScreen,
    OpenResult,
    SaveResult,
    /// Open a setup page.
    GoTo(super::Target),
}

/// What the shell can do; the browser cannot run a screen.
pub struct Context {
    pub can_screen: bool,
    /// A screen is running in the worker.
    pub running: bool,
}

/// Draw the page body. Returns what the shell must do.
pub fn show(
    ui: &mut egui::Ui,
    document: &Value,
    state: &mut ImpuritiesState,
    context: &Context,
) -> ImpuritiesAction {
    sync(state, document);
    let mut action = ImpuritiesAction::None;
    ui.horizontal(|ui| {
        if ui
            .selectable_label(!state.showing_result, "Set up the screen")
            .clicked()
        {
            state.showing_result = false;
        }
        let label = match &state.result {
            Some(_) => "Screen result",
            None => "Screen result (none yet)",
        };
        if ui.selectable_label(state.showing_result, label).clicked() {
            state.showing_result = true;
        }
    });
    ui.add_space(10.);
    if state.showing_result {
        match &state.result {
            Some((label, result)) => {
                let label = label.clone();
                let result = result.clone();
                result_view(ui, &label, &result, state, &mut action);
            }
            None => {
                ui.label("No screen has been run yet. Set one up and press Screen impurities, or open a result saved by the app or by `actinv impurities`.");
                ui.add_space(8.);
                if ui.button("Open result…").clicked() {
                    action = ImpuritiesAction::OpenResult;
                }
            }
        }
    } else {
        setup_view(ui, document, state, context, &mut action);
    }
    action
}
