//! Reading and formatting values of a screen result.
use super::widgets::muted;
use crate::visuals::compact_number;
use eframe::egui::{self, RichText};
use serde_json::Value;

pub(super) fn number_or_dash(v: &Value) -> String {
    v.as_f64().map_or_else(|| "—".into(), compact_number)
}

/// A computed value for reading: three significant figures, scientific outside 0.001 to 1e5.
pub(super) fn short(n: f64) -> String {
    let a = n.abs();
    if a == 0. || !a.is_finite() {
        return compact_number(n);
    }
    if (1e-3..1e5).contains(&a) {
        let digits = (2 - a.log10().floor() as i32).max(0) as usize;
        let text = format!("{n:.digits$}");
        if text.contains('.') {
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            text
        }
    } else {
        let text = format!("{n:.2e}");
        match text.split_once('e') {
            Some((m, e)) => format!("{}e{e}", m.trim_end_matches('0').trim_end_matches('.')),
            None => text,
        }
    }
}

pub(super) fn value_or_dash(v: &Value) -> String {
    v.as_f64().map_or_else(|| "—".into(), short)
}

/// A limit entry `{status, wt_pct}` in words.
pub(super) fn limit_text(v: &Value) -> (String, Option<&'static str>) {
    match v["status"].as_str() {
        Some("limit") => (format!("{} wt%", value_or_dash(&v["wt_pct"])), None),
        Some("no response")
            if v["detail"]
                .as_str()
                .is_some_and(|d| d.contains("exhausted") || d.contains("composition bound")) =>
        {
            (
                "any share".into(),
                Some("The limit is not reached before the balance element runs out."),
            )
        }
        Some("no response") => (
            "not raised".into(),
            Some("This impurity does not raise the endpoint, so it has no limit."),
        ),
        Some("infeasible") => (
            "over already".into(),
            Some("The limit is exceeded even with none of this impurity."),
        ),
        Some("composition_bound") => (
            "any share".into(),
            Some("The limit is not reached before the balance runs out."),
        ),
        Some(other) => (other.to_owned(), None),
        None => ("—".into(), None),
    }
}

/// A result's nuclear-data bounds: (confidence, samples), when it has them.
pub(super) fn bands_of(result: &Value) -> Option<(f64, u64)> {
    let u = &result["uncertainty"];
    Some((
        u["confidence_level"].as_f64()?,
        u["order_statistic"]["n"].as_u64()?,
    ))
}

/// The upper bound on a value over the samples, as read.
pub(super) fn value_bound(v: &Value) -> Option<String> {
    match v["status"].as_str()? {
        "bounded" => v["upper_bound"].as_f64().map(short),
        other => Some(other.replace('_', " ")),
    }
}

/// The lower bound on a limit over the samples, and why when it is not simply a share.
pub(super) fn limit_bound(l: &Value) -> Option<(String, Option<String>)> {
    let n = l["by_sample"].as_array().map_or(0, Vec::len);
    let count = |s: &str| l["sample_status"][s].as_u64().unwrap_or(0);
    Some(match l["status"].as_str()? {
        "established" => {
            let bound = l["bound"].as_f64()?;
            let over = count("infeasible") + count("failed");
            if bound == 0. && over > 0 {
                (
                    "0".into(),
                    Some(format!("In {over} of {n} samples the limit is exceeded even without this impurity (or the sample failed), so the bound is 0.")),
                )
            } else {
                (format!("≥ {}", short(bound)), None)
            }
        }
        "not_established" => (
            "not established".into(),
            Some(l["reason"].as_str().map_or_else(
                || "Some samples need a positive share of this impurity to meet the limit, so no lower bound applies.".to_owned(),
                str::to_owned,
            )),
        ),
        "unbounded" => (
            "any share".into(),
            Some("The limit is not reached in enough samples to bound it.".into()),
        ),
        other => (other.replace('_', " "), l["reason"].as_str().map(str::to_owned)),
    })
}

/// A figure with its bound beside it, the bound muted, in one grid cell; each with an optional
/// explanation on hover.
pub(super) fn with_bound(
    ui: &mut egui::Ui,
    text: String,
    why: Option<&str>,
    bound: Option<(String, Option<String>)>,
) {
    ui.horizontal(|ui| {
        let r = ui.label(text);
        if let Some(why) = why {
            r.on_hover_text(why);
        }
        if let Some((b, why)) = bound {
            let r = ui.label(RichText::new(b).color(muted(ui)));
            if let Some(why) = why {
                r.on_hover_text(why);
            }
        }
    });
}
