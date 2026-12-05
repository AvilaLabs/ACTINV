//! Outputs: choose what the solver computes. One card per feature, each with an enable box, the
//! fields that feature owns and a status. Every control writes one documented spec field, and the
//! conflict text is the solver's own validation message (`Spec::from_json`); no rule is repeated here.
mod cards;
mod geometry;
mod regulatory;
mod settings;
mod spec_edit;
mod uncertainty;
mod widgets;

use self::cards::*;
use self::geometry::*;
use self::regulatory::*;
use self::settings::*;
pub use self::spec_edit::*;
pub use self::uncertainty::*;
pub use self::widgets::*;

use crate::views::{Marks, Picker, Pinned, Target};
use actinv_core::{
    radiological,
    spec::{Spec, POINT_SOURCE_MIN_DISTANCE_M},
};
use actinv_data::composition::{self, MaterialKey};
use eframe::egui::{self, RichText};
use serde_json::{json, Value};
use std::{collections::BTreeSet, ops::RangeInclusive, sync::Arc};

/// What the solver computes when `options.outputs` is absent: `run.rs` builds the photon source
/// (photons or dose) and the first-product pathways unless a list names the outputs, and
/// inventory, activity and heat are in every result step. The first edit writes this list out.
pub const DEFAULT_OUTPUTS: [&str; 5] = ["inventory", "activity", "heat", "photons", "pathways"];

/// Page the shell must open next, if any.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OutputsAction {
    None,
    Open(Target),
    /// Run `eval-spread` and put its suggestion into `uncertainty.unmodeled_relative`.
    EstimateSpread,
}

/// What the shell lets the uncertainty card do about the unmodeled error.
#[derive(Default)]
pub struct Spread {
    /// The shell can run `eval-spread` (the desktop app can, the browser cannot).
    pub can_run: bool,
    /// An estimate is running.
    pub running: bool,
    /// What the last estimate found.
    pub note: Option<String>,
}

/// A name list being edited: the text box and the reason the last entry was refused.
#[derive(Default)]
struct ListDraft {
    text: String,
    note: Option<String>,
}

/// Comma-separated response IDs being edited, and the document value they were read from.
#[derive(Default)]
struct IdsDraft {
    text: String,
    source: String,
}

/// Transient state of the page: drafts, the cached validation message and the cached table text.
#[derive(Default)]
pub struct OutputsState {
    document_text: String,
    problem: Option<String>,
    table: Option<(String, Arc<Result<TableInfo, String>>)>,
    custom_table: bool,
    nuclides: ListDraft,
    targets: ListDraft,
    sources: ListDraft,
    choose: ListDraft,
    uncertainty_ids: IdsDraft,
    table_ids: IdsDraft,
    relative_error: ListDraft,
    pub spread: Spread,
}

impl OutputsState {
    /// Re-validate with the solver's own rules when the document changed.
    fn refresh(&mut self, document: &Value) {
        let text = document.to_string();
        if text != self.document_text {
            self.problem = Spec::from_json(&text).err();
            self.document_text = text;
        }
    }

    fn table(&mut self, name: &str) -> Arc<Result<TableInfo, String>> {
        if let Some((cached, info)) = &self.table {
            if cached == name {
                return Arc::clone(info);
            }
        }
        let info = Arc::new(table_info(name));
        self.table = Some((name.to_owned(), Arc::clone(&info)));
        info
    }
}

/// The Outputs page body. The shell renders the page title; this renders everything below it and
/// marks the first card as the tour anchor `outputs`.
pub fn show(
    ui: &mut egui::Ui,
    document: &mut Value,
    state: &mut OutputsState,
    picker: &mut dyn Picker,
    marks: &mut Marks,
) -> OutputsAction {
    state.refresh(document);
    let problem = state.problem.clone();
    let mut action = OutputsAction::None;

    ui.horizontal_wrapped(|ui| {
        ui.label("Always included");
        for chip in ["Inventory", "Activity", "Decay heat"] {
            ui.group(|ui| {
                ui.label(chip);
            });
        }
    });
    ui.weak("These are in every result step and cannot be switched off.");
    ui.add_space(8.);

    let rect = summary_card(ui, document, &problem);
    marks.mark("outputs", rect.intersect(ui.clip_rect()));
    photons_card(ui, document, state, picker, &problem);
    pathways_card(ui, document, state, &problem);
    regulatory_card(ui, document, state, picker, &problem);
    geometry_card(ui, document, state, picker, &problem, &mut action);
    uncertainty_card(ui, document, state, picker, &problem, &mut action);
    gas_card(ui, document, &problem);
    solver_card(ui, document);

    match &state.problem {
        Some(message) => {
            ui.colored_label(ui.visuals().error_fg_color, format!("Conflicts: {message}"));
        }
        None => {
            ui.weak("Conflicts: the solver's validation reports none.");
        }
    }
    action
}

#[cfg(test)]
mod tests;
