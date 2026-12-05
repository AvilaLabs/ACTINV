//! The result view: the overview and the table of endpoints.
use super::endpoints::{class_card, scalar_card, shown_unit};
use super::readout::{bands_of, number_or_dash, short, value_bound, value_or_dash, with_bound};
use super::screen::{schedule, when};
use super::state::{percent, scalar_name, ImpuritiesState};
use super::widgets::{card, good, muted};
use super::ImpuritiesAction;
use crate::{model, views::check::display_name};
use eframe::egui::{self, RichText};
use serde_json::Value;

pub(super) fn result_view(
    ui: &mut egui::Ui,
    label: &str,
    result: &Value,
    state: &mut ImpuritiesState,
    action: &mut ImpuritiesAction,
) {
    let base_steps = if result["base_spec"].is_object() {
        schedule(&result["base_spec"])
    } else {
        Vec::new()
    };
    let times: std::collections::BTreeMap<u64, f64> = result["targets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| Some((t["step"].as_u64()?, t["t_s"].as_f64()?)))
        .collect();
    let step_name = |step: u64| {
        if !base_steps.is_empty() {
            format!("Step {step} · {}", when(&base_steps, step))
        } else if let Some(t) = times.get(&step) {
            format!("Step {step} · t = {}", model::readable_time(*t))
        } else {
            format!("Step {step}")
        }
    };
    let units: std::collections::BTreeMap<&str, &str> = result["targets"][0]["endpoints"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| Some((e["response"].as_str()?, e["unit"].as_str()?)))
        .collect();
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(label).strong());
        if ui.button("Save result…").clicked() {
            *action = ImpuritiesAction::SaveResult;
        }
        if ui.button("Open result…").clicked() {
            *action = ImpuritiesAction::OpenResult;
        }
    });
    let impurities: Vec<String> = result["impurities"]
        .as_object()
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    ui.label(
        RichText::new(format!(
            "Balance {} · {} impurities ({}) · {} element solves{}",
            display_name(result["balance"].as_str().unwrap_or("?")),
            impurities.len(),
            impurities
                .iter()
                .map(|e| display_name(e))
                .collect::<Vec<_>>()
                .join(", "),
            result["element_solves"].as_array().map_or(0, Vec::len),
            result["elapsed_ms"]
                .as_f64()
                .map_or(String::new(), |ms| format!(
                    " · {}",
                    model::readable_time(ms / 1e3)
                )),
        ))
        .color(muted(ui)),
    );
    let verification = &result["verification"];
    // with bounds, the samples behind them are re-solved too; verified covers both
    let sampled = verification["uncertainty"]
        .as_object()
        .filter(|u| u.get("skipped").and_then(Value::as_bool) != Some(true));
    let sampled_points = sampled
        .and_then(|u| u.get("points"))
        .and_then(Value::as_array);
    ui.add_space(4.);
    match verification["verified"].as_bool() {
        Some(true) => {
            ui.horizontal_top(|ui| {
                crate::visuals::tick(ui, good(ui));
                ui.add(egui::Label::new(RichText::new(format!(
                    "Verified: every reported composition ({}) was re-solved as a full alloy; largest difference {} (tolerance {}).{}",
                    verification["points"].as_array().map_or(0, Vec::len),
                    number_or_dash(&verification["max_rel_dev"]),
                    number_or_dash(&verification["tolerance_rel"]),
                    sampled_points.map_or(String::new(), |p| format!(
                        " The samples behind the bounds were re-solved too ({} points); largest difference {}.",
                        p.len(),
                        number_or_dash(&verification["uncertainty"]["max_rel_dev"]),
                    )),
                )).color(good(ui))).wrap());
            });
        }
        Some(false) => {
            let nominal_ok = verification["max_rel_dev"]
                .as_f64()
                .zip(verification["tolerance_rel"].as_f64())
                .is_some_and(|(d, t)| d <= t);
            let message = match sampled {
                Some(u) if nominal_ok => {
                    let missed = sampled_points.map_or(0, |p| {
                        p.iter().filter(|x| x["pass"].as_bool() == Some(false)).count()
                    });
                    format!(
                        "Verification failed: {missed} of the {} checks on the samples behind the bounds differ from the screen (largest difference {}). The nominal figures were confirmed; do not rely on the bounds.",
                        sampled_points.map_or(0, Vec::len),
                        number_or_dash(u.get("max_rel_dev").unwrap_or(&Value::Null)),
                    )
                }
                _ => format!(
                    "Verification failed: a re-solved composition differs from the screen by {} (tolerance {}). Do not rely on these numbers.",
                    number_or_dash(&verification["max_rel_dev"]),
                    number_or_dash(&verification["tolerance_rel"]),
                ),
            };
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        None => {
            ui.colored_label(ui.visuals().warn_fg_color, "Not verified: this screen was run without re-solving its compositions (--no-verify).");
        }
    }
    let bands = bands_of(result);
    if let Some((confidence, n)) = bands {
        let u = &result["uncertainty"];
        let channels: Vec<&str> = u["sampling"]["channels"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, on)| on.as_bool() == Some(true))
            .map(|(c, _)| match c.as_str() {
                "cross_section_mf33" => "cross sections",
                "decay_constants" => "decay constants",
                other => other,
            })
            .collect();
        let failed = u["failed_samples"].as_array().map_or(0, Vec::len);
        ui.label(format!(
            "Nuclear-data bounds at {} confidence from {n} samples of {}{}. Grey figures are these bounds: an upper bound on each value and change, a lower bound on each limit.",
            percent(confidence),
            if channels.is_empty() { "the data".to_owned() } else { channels.join(" and ") },
            if failed > 0 { format!(" ({failed} failed, counted against the bounds)") } else { String::new() },
        ));
    }
    ui.add_space(10.);

    // At a glance: each endpoint over every screened step.
    let summary = &result["summary"];
    card(ui, |ui| {
        ui.label(RichText::new("At a glance, over every screened step").strong());
        ui.add_space(6.);
        egui::Grid::new("impurity-glance")
            .num_columns(4)
            .spacing([22., 6.])
            .striped(true)
            .show(ui, |ui| {
                for h in [
                    "Endpoint",
                    "Worst case",
                    "Largest at nominal",
                    "Tightest limit, others at nominal",
                ] {
                    ui.label(RichText::new(h).color(muted(ui)));
                }
                ui.end_row();
                for id in result["endpoints"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    let s = &summary[id];
                    ui.label(scalar_name(id));
                    let worst = &s["worst"];
                    if let Some(class) = worst["class"].as_str() {
                        ui.label(format!(
                            "class {class} · {}",
                            step_name(worst["step"].as_u64().unwrap_or(0))
                        ));
                    } else {
                        let step = worst["step"].as_u64().unwrap_or(0);
                        let bound = bands.and_then(|(confidence, _)| {
                            let band = &endpoint_at(result, id, step)?["uncertainty"]["worst_case"];
                            Some((
                                format!("≤ {} at {}", value_bound(band)?, percent(confidence)),
                                None,
                            ))
                        });
                        with_bound(
                            ui,
                            format!(
                                "{} {} · {}",
                                value_or_dash(&worst["value"]),
                                shown_unit(units.get(id).copied().unwrap_or("")),
                                step_name(step)
                            ),
                            None,
                            bound,
                        );
                    }
                    let top = &s["ranking"][0];
                    ui.label(top["impurity"].as_str().map_or("—".into(), display_name));
                    let class_limits = &s["impurity_class_limits"]["impurities"];
                    let tightest = if class_limits.is_object() {
                        class_limits.as_object().and_then(|m| {
                            m.iter()
                                .filter(|(_, v)| v["others_at_nominal"]["status"] == "limit")
                                .filter_map(|(e, v)| {
                                    v["others_at_nominal"]["upper_supremum"]
                                        .as_f64()
                                        .map(|w| (e, w))
                                })
                                .min_by(|a, b| a.1.total_cmp(&b.1))
                        })
                    } else {
                        s["tightest_limit"]["others_at_nominal"]
                            .as_object()
                            .and_then(|m| {
                                m.iter()
                                    .filter_map(|(e, v)| v["wt_pct"].as_f64().map(|w| (e, w)))
                                    .min_by(|a, b| a.1.total_cmp(&b.1))
                            })
                    };
                    match tightest {
                        Some((e, w)) => ui.label(format!("{} ≤ {} wt%", display_name(e), short(w))),
                        None if class_limits.is_object() => ui.label("no limit reached"),
                        None if s["tightest_limit"].is_object() => {
                            let infeasible = s["tightest_limit"]["others_at_nominal"]
                                .as_object()
                                .is_some_and(|m| m.values().any(|v| v["status"] == "infeasible"));
                            ui.label(if infeasible {
                                "exceeded even without impurities"
                            } else {
                                "no limit reached"
                            })
                        }
                        None => ui.label(RichText::new("no limit set").color(muted(ui))),
                    };
                    ui.end_row();
                }
            });
    });

    // One step in detail.
    let targets = result["targets"].as_array().map_or(&[][..], Vec::as_slice);
    if targets.is_empty() {
        return;
    }
    state.step = state.step.min(targets.len() - 1);
    ui.add_space(6.);
    ui.horizontal_wrapped(|ui| {
        ui.label("Show");
        for (i, t) in targets.iter().enumerate() {
            let step = t["step"].as_u64().unwrap_or(0);
            if ui
                .selectable_label(state.step == i, step_name(step))
                .clicked()
            {
                state.step = i;
            }
        }
    });
    ui.add_space(6.);
    let target = &targets[state.step];
    for endpoint in target["endpoints"].as_array().into_iter().flatten() {
        if endpoint["response"]
            .as_str()
            .is_some_and(|r| r.starts_with("waste_class:"))
        {
            let id = endpoint["response"].as_str().unwrap_or("");
            class_card(
                ui,
                endpoint,
                &summary[id],
                bands.map(|b| (b, &result["uncertainty"]["impurity_class_limits"][id])),
            );
        } else {
            scalar_card(ui, endpoint, bands);
        }
    }
}

/// One endpoint's entry at one result step.
fn endpoint_at<'a>(result: &'a Value, id: &str, step: u64) -> Option<&'a Value> {
    result["targets"]
        .as_array()?
        .iter()
        .find(|t| t["step"].as_u64() == Some(step))?["endpoints"]
        .as_array()?
        .iter()
        .find(|e| e["response"] == id)
}
