//! The cards of the result view: one scalar endpoint and one waste class.
use super::readout::{
    limit_bound, limit_text, number_or_dash, short, value_bound, value_or_dash, with_bound,
};
use super::state::{percent, scalar_name};
use super::widgets::{card, good, muted};
use crate::{views::check::display_name, visuals::accent};
use eframe::egui::{self, Color32, RichText};
use serde_json::Value;

/// A bar for a contribution: its length is its share of the largest, accent when it adds and grey
/// when it lowers the endpoint (by displacing the balance).
fn bar(ui: &mut egui::Ui, value: f64, largest: f64) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(110., 10.), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 2., ui.visuals().faint_bg_color);
    if largest > 0. && value != 0. {
        let mut fill = rect;
        fill.set_width(rect.width() * (value.abs() / largest).clamp(0.01, 1.) as f32);
        let color = if value > 0. {
            accent(ui)
        } else {
            Color32::from_gray(150)
        };
        painter.rect_filled(fill, 2., color);
    }
}

/// A unit to print after a number; the clearance index is a pure number.
pub(super) fn shown_unit(unit: &str) -> &str {
    if unit.starts_with("1 ") {
        ""
    } else {
        unit
    }
}

pub(super) fn scalar_card(ui: &mut egui::Ui, e: &Value, bands: Option<(f64, u64)>) {
    let id = e["response"].as_str().unwrap_or("");
    let unit = shown_unit(e["unit"].as_str().unwrap_or(""));
    let limit = e["limit"].as_f64();
    let worst = e["worst_case"]["value"].as_f64();
    let u = bands.map(|b| (b, &e["uncertainty"]));
    let at = |confidence: f64| format!("at {}", percent(confidence));
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(scalar_name(id)).strong());
            ui.label(RichText::new(unit).color(muted(ui)));
            if let (Some(limit), Some(worst)) = (limit, worst) {
                let worst_bound = u.and_then(|((c, _), u)| {
                    (u["worst_case"]["status"] == "bounded")
                        .then(|| (c, u["worst_case"]["upper_bound"].as_f64()))
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some((c, bound)) = worst_bound.filter(|_| worst <= limit) {
                        if bound.is_some_and(|b| b <= limit) {
                            ui.colored_label(
                                good(ui),
                                format!(
                                    "worst case within the limit of {} {unit}, also {}",
                                    short(limit),
                                    at(c)
                                ),
                            );
                        } else {
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                format!(
                                    "worst case within the limit of {} {unit}, but not {}",
                                    short(limit),
                                    at(c)
                                ),
                            );
                        }
                    } else if worst <= limit {
                        ui.colored_label(
                            good(ui),
                            format!("worst case within the limit of {} {unit}", short(limit)),
                        );
                    } else {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            format!("worst case over the limit of {} {unit}", short(limit)),
                        );
                    }
                });
            }
        });
        let corner = e["worst_case"]["corner"].as_object().map(|m| {
            m.iter()
                .map(|(el, side)| format!("{} {}", display_name(el), side.as_str().unwrap_or("")))
                .collect::<Vec<_>>()
                .join(", ")
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("Nominal {}", value_or_dash(&e["nominal"])));
            ui.label(RichText::new("·").color(muted(ui)));
            let nominal = e["nominal"].as_f64().unwrap_or(0.).abs();
            let without = match e["matrix_only"].as_f64() {
                Some(m) if m.abs() < 1e-12 * nominal => "≈ 0".to_owned(),
                _ => value_or_dash(&e["matrix_only"]),
            };
            ui.label(format!("without impurities {without}"));
            ui.label(RichText::new("·").color(muted(ui)));
            let w = ui.label(
                RichText::new(format!(
                    "worst case {}",
                    value_or_dash(&e["worst_case"]["value"])
                ))
                .strong(),
            );
            w.on_hover_text(format!(
                "{}{}",
                corner.map_or(String::new(), |c| format!("At {c}.\n")),
                e["worst_case"]["method"].as_str().unwrap_or("")
            ));
        });
        if let Some(((c, _), u)) = u {
            let up = |key: &str| value_bound(&u[key]).unwrap_or_else(|| "—".into());
            ui.label(
                RichText::new(format!(
                    "Upper bounds {}: nominal {} · without impurities {} · worst case {}",
                    at(c),
                    up("nominal"),
                    up("matrix_only"),
                    up("worst_case")
                ))
                .color(muted(ui)),
            );
        }
        if let Some(k) = e.get("joint_k").filter(|k| k.is_object()) {
            let text = match k["status"].as_str() {
                Some("limit") => format!(
                    "All impurities together may rise to {}× their nominal shares before the limit.",
                    value_or_dash(&k["value"])
                ),
                Some("infeasible") => "The limit is exceeded even without the impurities.".into(),
                Some("no response") if k["detail"].as_str().is_some_and(|d| d.contains("exhausted") || d.contains("composition bound")) => {
                    "All impurities together cannot reach the limit before the balance element runs out.".into()
                }
                Some("no response") => "Together, in their nominal proportions, the impurities do not raise this endpoint.".into(),
                Some(other) => other.to_owned(),
                None => String::new(),
            };
            let bound = u
                .and_then(|((c, _), u)| {
                    let b = limit_bound(&u["joint_k"])?;
                    // a bound of 0 because samples are over without impurities is said below
                    (b.0 != "0" || over_without(e, u).is_none()).then_some((c, b))
                })
                .map_or(String::new(), |(c, (b, _))| {
                    format!(" Bound {}: {b}×.", at(c))
                });
            ui.label(RichText::new(format!("{text}{bound}")).color(muted(ui)));
        }
        if let Some(((c, _), u)) = u {
            if let Some((over, n)) = over_without(e, u) {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!(
                        "Without impurities the limit is already exceeded in {over} of the {n} samples, so {} no share of any impurity is assured: the bounds on the limits are 0.",
                        at(c)
                    ),
                );
            }
        }
        ui.add_space(6.);
        let rows: Vec<(&str, &Value)> = e["ranking"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|el| (el, &e["impurities"][el]))
            .collect();
        let largest = rows
            .iter()
            .filter_map(|(_, v)| v["contribution_nominal"].as_f64())
            .fold(0., |a: f64, b| a.max(b.abs()));
        let has_limits = rows.iter().any(|(_, v)| v["limits"].is_object());
        let nuclides_known = rows.iter().any(|(_, v)| v["top_nuclides"].is_array());
        let scale = e["nominal"]
            .as_f64()
            .unwrap_or(0.)
            .abs()
            .max(e["worst_case"]["value"].as_f64().unwrap_or(0.).abs());
        let mut columns = vec!["Impurity", "Range wt%", "Adds at nominal", "", "at max"];
        if nuclides_known {
            columns.push("Mostly through");
        }
        if has_limits {
            columns.extend(["Max alone", "others nominal", "others at worst"]);
        }
        egui::Grid::new(("impurity-ranking", id))
            .num_columns(columns.len())
            .spacing([16., 5.])
            .striped(true)
            .show(ui, |ui| {
                for h in &columns {
                    ui.label(RichText::new(*h).color(muted(ui)));
                }
                ui.end_row();
                for (el, v) in rows {
                    ui.monospace(display_name(el));
                    ui.label(format!(
                        "{} ({}–{})",
                        number_or_dash(&v["nominal_wt_pct"]),
                        number_or_dash(&v["min_wt_pct"]),
                        number_or_dash(&v["max_wt_pct"])
                    ));
                    // a contribution at round-off level of the endpoint reads as zero
                    let signed = |c: f64| {
                        if c.abs() < 1e-12 * scale {
                            "≈ 0".to_owned()
                        } else {
                            format!("{}{}", if c > 0. { "+" } else { "" }, short(c))
                        }
                    };
                    let c = v["contribution_nominal"].as_f64().unwrap_or(0.);
                    let band = u.and_then(|(_, u)| {
                        let b = &u["impurities"][el]["contribution_nominal"];
                        let text = match b["upper_bound"].as_f64() {
                            Some(x) if b["status"] == "bounded" && signed(x) == "≈ 0" => {
                                return None
                            }
                            Some(x) if b["status"] == "bounded" => format!("≤ {}", signed(x)),
                            _ => value_bound(b)?,
                        };
                        Some((text, None))
                    });
                    with_bound(ui, signed(c), None, band);
                    bar(ui, c, largest);
                    ui.label(signed(v["contribution_at_max"].as_f64().unwrap_or(0.)));
                    let nuclides = v["top_nuclides"]
                        .as_array()
                        .map(|n| {
                            n.iter()
                                .filter_map(|p| p[0].as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default();
                    if nuclides_known {
                        ui.label(if nuclides.is_empty() {
                            "—".to_owned()
                        } else {
                            nuclides
                        });
                    }
                    if has_limits {
                        for which in ["alone", "others_at_nominal", "others_at_worst"] {
                            let nominal = &v["limits"][which];
                            let (text, why) = limit_text(nominal);
                            let band = u.and_then(|(_, u)| {
                                let band = &u["impurities"][el]["limits"][which];
                                // the note above the table says why every bound is 0
                                limit_bound(band).filter(|(b, _)| {
                                    *b != text
                                        && !restates(nominal, band)
                                        && !(*b == "0" && over_without(e, u).is_some())
                                })
                            });
                            with_bound(ui, text, why, band);
                        }
                    }
                    ui.end_row();
                }
            });
        if has_limits {
            ui.add_space(4.);
            ui.label(RichText::new("Max: the largest share of that impurity at which this step stays within the limit, with the other impurities absent, at nominal, or at their worst.").color(muted(ui)).small());
        }
        if rows_negative(e) {
            ui.label(RichText::new("A negative change means the impurity lowers the endpoint: it takes the place of balance element that activates more.").color(muted(ui)).small());
        }
    });
}

/// A limit's bound that only restates its nominal limit: 0 where the limit is already exceeded,
/// unbounded where the impurity does not raise the endpoint, or every sample at the balance cap
/// where any share is allowed.
fn restates(nominal: &Value, band: &Value) -> bool {
    let established = band["status"] == "established";
    match nominal["status"].as_str() {
        Some("infeasible") => established && band["bound"].as_f64() == Some(0.),
        Some("no response" | "composition_bound") => {
            band["status"] == "unbounded"
                || (established
                    && band["sample_status"]["capped"].as_u64().is_some_and(|c| {
                        c > 0 && Some(c) == band["by_sample"].as_array().map(|b| b.len() as u64)
                    }))
        }
        _ => false,
    }
}

/// When the endpoint is within its limit without impurities at the nominal data but not in some
/// samples: (samples over the limit, samples).
fn over_without(e: &Value, u: &Value) -> Option<(usize, usize)> {
    let limit = e["limit"].as_f64()?;
    if e["matrix_only"].as_f64()? > limit {
        return None;
    }
    let samples = u["matrix_only"]["by_sample"].as_array()?;
    let over = samples
        .iter()
        .filter(|v| v.as_f64().is_some_and(|v| v > limit))
        .count();
    (over > 0).then_some((over, samples.len()))
}

/// Whether any impurity of a scalar endpoint lowers it.
fn rows_negative(e: &Value) -> bool {
    e["impurities"].as_object().is_some_and(|m| {
        m.values()
            .any(|v| v["contribution_nominal"].as_f64().is_some_and(|c| c < 0.))
    })
}

/// `bands`: the result's (confidence, samples) and this endpoint's class-limit bounds.
pub(super) fn class_card(
    ui: &mut egui::Ui,
    e: &Value,
    summary: &Value,
    bands: Option<((f64, u64), &Value)>,
) {
    let target = e["target_class"].as_str().unwrap_or("?");
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Waste class, target {target}")).strong());
            ui.label(RichText::new("10 CFR 61.55").color(muted(ui)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if e["worst_case"]["meets_target"].as_bool() == Some(true) {
                    ui.colored_label(good(ui), format!("meets class {target} at the worst case"));
                } else {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!("may exceed class {target} at the worst case"),
                    );
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "Nominal class {}",
                e["nominal_class"].as_str().unwrap_or("—")
            ));
            ui.label(RichText::new("·").color(muted(ui)));
            ui.label(format!(
                "without impurities {}",
                e["matrix_only"]["class"].as_str().unwrap_or("—")
            ));
            ui.label(RichText::new("·").color(muted(ui)));
            ui.label(RichText::new(format!(
                "worst case {}",
                e["worst_case"]["class"].as_str().unwrap_or("—")
            )))
            .on_hover_text(e["worst_case"]["method"].as_str().unwrap_or(""));
            if let Some(b) = e["binding_constraint_at_nominal"].as_str() {
                ui.label(RichText::new("·").color(muted(ui)));
                ui.label(format!("binding: {}", b.replace('_', " ")));
            }
        });
        if let Some(((confidence, n), _)) = bands {
            let meets = &e["uncertainty"]["meets_target"];
            let part = |which: &str| {
                let m = &meets[which];
                format!(
                    "in {} of {n} (probability ≥ {}%)",
                    m["count"].as_u64().unwrap_or(0),
                    m["lower"].as_f64().map_or("—".into(), |p| short(p * 100.)),
                )
            };
            ui.label(
                RichText::new(format!(
                    "Over the samples, at {} confidence: class {target} at nominal {} · at the worst case {}",
                    percent(confidence),
                    part("nominal"),
                    part("worst_case"),
                ))
                .color(muted(ui)),
            );
        }
        ui.add_space(6.);
        let rows: Vec<(&str, &Value)> = e["ranking"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|el| (el, &e["impurities"][el]))
            .collect();
        let largest = rows
            .iter()
            .filter_map(|(_, v)| v["contribution_nominal"].as_f64())
            .fold(0., |a: f64, b| a.max(b.abs()));
        let limits = &summary["impurity_class_limits"]["impurities"];
        egui::Grid::new(("impurity-class", target))
            .num_columns(6)
            .spacing([16., 5.])
            .striped(true)
            .show(ui, |ui| {
                for h in [
                    "Impurity",
                    "Adds to the table sum, at nominal",
                    "",
                    "at max",
                    "Max alone",
                    "others nominal",
                ] {
                    ui.label(RichText::new(h).color(muted(ui)));
                }
                ui.end_row();
                for (el, v) in rows {
                    ui.monospace(display_name(el));
                    let c = v["contribution_nominal"].as_f64().unwrap_or(0.);
                    ui.label(short(c));
                    bar(ui, c, largest);
                    ui.label(value_or_dash(&v["contribution_at_max"]));
                    for which in ["alone", "others_at_nominal"] {
                        let l = &limits[el][which];
                        let (text, why) = match l["status"].as_str() {
                            Some("limit") => {
                                (format!("{} wt%", value_or_dash(&l["upper_supremum"])), None)
                            }
                            _ => limit_text(l),
                        };
                        let band =
                            bands.and_then(|(_, b)| limit_bound(&b["impurities"][el][which]));
                        with_bound(ui, text, why, band);
                    }
                    ui.end_row();
                }
            });
        ui.add_space(4.);
        ui.label(RichText::new(format!("Max: the share below which the component stays class {target} at every screened step. Table sums are fractions of the class limit: 1 is the boundary.")).color(muted(ui)).small());
    });
}
