//! The unmodeled-error helpers and the uncertainty card.
use super::*;

/// The ways a spec declares the unmodeled error; they exclude each other.
pub(super) const UNMODELED: [&str; 3] = [
    "uncertainty.unmodeled_relative",
    "uncertainty.unmodeled_table",
    "uncertainty.unmodeled_evalspread",
];

/// Declare an unmodeled relative error `u` in place of any other source; 0 declares none.
pub fn set_unmodeled(doc: &mut Value, u: f64) {
    for path in UNMODELED {
        remove(doc, path);
    }
    if u > 0. {
        set(doc, UNMODELED[0], json!(u));
    }
}

/// The unmodeled error an `eval-spread` answer suggests, and what it was, in words. Every band
/// gains the term, so it is the largest spread among the banded responses; the solver's own
/// `suggested_unmodeled_relative` (the largest over every nuclide, which a nuclide with next to no
/// activity can set) stands in only when the answer has no banded responses. The browser never
/// runs the estimate.
#[cfg(not(target_arch = "wasm32"))]
pub fn spread_estimate(doc: &Value) -> Option<(f64, String)> {
    let worst = |key: &str, prefix: &str| {
        doc[key]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(name, v)| {
                Some((v["max_abs_ln_ratio"].as_f64()?, format!("{prefix}{name}")))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
    };
    let (u, what) = match worst("per_response_nominal", "") {
        Some((u, name)) => (u, format!("the banded responses, largest for {name}")),
        None => {
            let u = doc["suggested_unmodeled_relative"].as_f64()?;
            let name = [
                worst("per_nuclide_activity", "the activity of "),
                worst("per_heat_component", "decay heat, "),
            ]
            .into_iter()
            .flatten()
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(String::new(), |(_, name)| format!(", largest for {name}"));
            (u, format!("any nuclide or heat{name}"))
        }
    };
    if u <= 0. {
        return Some((
            0.,
            "The two decay libraries give the same answer, so no unmodeled error was added.".into(),
        ));
    }
    Some((
        u,
        format!(
            "Set to {}: the two decay libraries differ by up to that much over {what}. It bounds \
             how far the choice of library moves the answer; it is not a measured uncertainty.",
            percent_words(u)
        ),
    ))
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn percent_words(u: f64) -> String {
    let percent = u * 100.;
    if percent >= 10. {
        format!("{percent:.0} %")
    } else if percent >= 0.1 {
        format!("{percent:.2} %")
    } else {
        format!("{percent:.2e} %")
    }
}

pub(super) fn unmodeled_row(
    ui: &mut egui::Ui,
    doc: &mut Value,
    spread: &Spread,
    action: &mut OutputsAction,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Unmodeled error");
        let mut percent = f64_at(doc, UNMODELED[0], 0.) * 100.;
        if ui
            .add(
                egui::DragValue::new(&mut percent)
                    .custom_parser(crate::model::parse_finite)
                    .range(0.0..=1000.0)
                    .max_decimals(3)
                    .speed(0.1)
                    .suffix(" %"),
            )
            .on_hover_text(
                "Error the data do not model, as a share of each value, added to every band. \
                 0 adds nothing.",
            )
            .changed()
        {
            set_unmodeled(doc, percent / 100.);
        }
        if spread.can_run {
            let fallback = !str_at(doc, "decay.fallback").is_empty();
            let button = ui
                .add_enabled(
                    fallback && !spread.running,
                    egui::Button::new("Estimate from library disagreement"),
                )
                .on_hover_text(
                    "Solves with the decay library and again with the fallback library, and \
                     uses the largest difference between the two answers",
                )
                .on_disabled_hover_text(if fallback {
                    "Estimating…"
                } else {
                    "Needs a fallback decay library: add one under Nuclear data"
                });
            if button.clicked() {
                *action = OutputsAction::EstimateSpread;
            }
            if spread.running {
                ui.spinner();
            }
        }
    });
    if let Some(source) = UNMODELED[1..].iter().find(|path| !get(doc, path).is_null()) {
        let what = if source.ends_with("table") {
            "a calibrated-error table"
        } else {
            "an eval-spread file"
        };
        ui.weak(format!(
            "The unmodeled error now comes from {what} (Advanced JSON); a value here replaces it."
        ));
    }
    if let Some(note) = &spread.note {
        ui.weak(note);
    }
}

pub(super) fn uncertainty_card(
    ui: &mut egui::Ui,
    doc: &mut Value,
    st: &mut OutputsState,
    picker: &mut dyn Picker,
    problem: &Option<String>,
    action: &mut OutputsAction,
) {
    let enabled = get(doc, "uncertainty").is_object();
    let mut on = enabled;
    let chosen = channels(doc);
    let wants_flux = chosen.iter().any(|c| c == "flux");
    let needs = if str_at(doc, "uncertainty.covariance.path").is_empty() && !flux_only(doc) {
        Some("covariance file".to_owned())
    } else if wants_flux && !get(doc, "spectrum.relative_error").is_array() {
        Some("flux relative errors".to_owned())
    } else {
        None
    };
    let state = status(enabled, needs, mentions(problem, &["uncertainty"]));
    card(ui, "Uncertainty", &mut on, true, &state, |ui| {
        ui.label("Uncertainty bands on the selected responses, from the channels chosen below.");
        if !enabled {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Channels");
            for (id, label) in CHANNELS {
                let mut value = chosen.iter().any(|c| c == id);
                let last = value && chosen.len() == 1;
                // The last channel stays ticked; disabling it instead hid its tick in the dark theme.
                let response = ui.checkbox(&mut value, label);
                let response = if last {
                    response.on_hover_text("At least one channel is needed")
                } else {
                    response
                };
                if response.changed() && !last {
                    set_channel(doc, id, value);
                }
            }
        });
        if flux_only(doc) {
            ui.weak("Flux-only mode: no covariance sidecar is needed and MF=33 is not propagated.");
        } else {
            reference(
                ui,
                doc,
                "uncertainty.covariance",
                picker,
                "Covariance",
                "Covariance sidecar",
                &["json"],
                false,
            );
        }
        if wants_flux {
            relative_errors(ui, doc, &mut st.relative_error);
        }
        ui.label("Responses, comma separated: heat.total, heat.gamma, activity:Mn56, activity:* (empty = all)");
        ids_editor(ui, doc, "uncertainty.responses", &mut st.uncertainty_ids);
        ui.horizontal_wrapped(|ui| {
            float_field(
                ui,
                "Confidence level (0\u{2013}1)",
                doc,
                "uncertainty.confidence_level",
                0.95,
                0.0..=1.0,
                0.01,
            );
        });
        check_field(
            ui,
            "Require complete coverage (stop if data are missing)",
            doc,
            "uncertainty.require_complete",
            false,
        );
        unmodeled_row(ui, doc, &st.spread, action);
    });
    if on != enabled {
        set_uncertainty(doc, on);
    }
}
