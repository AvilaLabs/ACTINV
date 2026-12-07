//! A plain-language reading of a problem and its result: what the problem sets up, when each
//! step is, which steps are worth reading, and which nuclides dominate. The desktop app, the
//! browser and `actinv report --format html` share it, so they say the same thing in the same
//! words. Nothing here computes physics; it reads the JSON the solver wrote.
use crate::spec::parse_duration;
use serde_json::Value;

/// The outputs a problem without `options.outputs` asks for.
pub(crate) const DEFAULT_OUTPUTS: [&str; 5] =
    ["inventory", "activity", "heat", "photons", "pathways"];

const HOUR: f64 = 3600.;
const DAY: f64 = 86400.;
const YEAR: f64 = 365.25 * DAY;

fn number_of(value: &Value) -> f64 {
    value.as_f64().unwrap_or(0.)
}

/// A duration for reading: the largest unit that keeps the number at least 1, three significant
/// figures. Exact seconds stay available beside it wherever precision matters.
pub(crate) fn readable_time(seconds: f64) -> String {
    const UNITS: [(f64, &str); 6] = [
        (YEAR, "y"),
        (DAY, "d"),
        (HOUR, "h"),
        (60., "min"),
        (1., "s"),
        (1e-3, "ms"),
    ];
    if !seconds.is_finite() || seconds <= 0. {
        return "0 s".into();
    }
    let (size, unit) = UNITS
        .iter()
        .find(|(size, _)| seconds >= *size)
        .copied()
        .unwrap_or((1e-3, "ms"));
    let value = seconds / size;
    let digits = if value >= 100. {
        0
    } else if value >= 10. {
        1
    } else {
        2
    };
    let text = format!("{value:.digits$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    };
    format!("{text} {unit}")
}

/// A quantity with three significant figures in scientific notation, e.g. `1.23e9`.
pub(crate) fn sci(value: f64) -> String {
    if value == 0. {
        "0".into()
    } else {
        format!("{value:.2e}")
    }
}

/// At least four significant figures (four decimals from 0.1 up), without trailing zeros; scientific when very large
/// or small.
pub(crate) fn number(value: f64) -> String {
    if value != 0. && !(1e-3..1e5).contains(&value.abs()) {
        return sci(value);
    }
    // Below 0.1 a fixed four decimals would keep as few as one significant figure (0.00105 read 0.0011).
    let decimals = if value != 0. && value.abs() < 0.1 {
        (3 - value.abs().log10().floor() as i32).clamp(4, 6) as usize
    } else {
        4
    };
    let text = format!("{value:.decimals$}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// `FE` reads as `Fe`; isotope names keep their spelling.
pub(crate) fn display_name(name: &str) -> String {
    if name.len() <= 2 && name.chars().all(|c| c.is_ascii_alphabetic()) {
        let mut chars = name.chars();
        let first = chars.next().map(|c| c.to_ascii_uppercase());
        first
            .into_iter()
            .chain(chars.map(|c| c.to_ascii_lowercase()))
            .collect()
    } else {
        name.to_owned()
    }
}

fn capital(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn declares(step: &Value, key: &str) -> bool {
    step.get(key).is_some_and(|v| !v.is_null())
}

/// A problem's schedule step is cooling when it irradiates nothing: a flux multiplier or a wall
/// loading of zero. A power target is validated positive, so a power step always irradiates.
pub(crate) fn is_cooling(step: &Value) -> bool {
    if declares(step, "power_W_cm3") || declares(step, "power_W_per_g") {
        false
    } else if declares(step, "wall_loading_MW_m2") {
        number_of(&step["wall_loading_MW_m2"]) == 0.
    } else {
        number_of(&step["flux"]) == 0.
    }
}

/// The material in one line: the three largest components and the mass, e.g.
/// `Fe 70 wt%, Cr 18 wt%, Ni 10 wt% and 2 more · 1 g`. `Err` says what is missing.
pub(crate) fn material(document: &Value) -> Result<String, String> {
    let material = &document["material"];
    let mut parts: Vec<(&str, f64)> = material["composition"]
        .as_object()
        .map(|map| {
            map.iter()
                .map(|(k, v)| (k.as_str(), number_of(v)))
                .filter(|(_, v)| *v > 0.)
                .collect()
        })
        .unwrap_or_default();
    if parts.is_empty() {
        return Err("Add at least one element or isotope.".into());
    }
    parts.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let unit = match material["basis"].as_str() {
        Some("wt_percent") => " wt%",
        Some("atom_fraction") => " atom fraction",
        Some("atoms_per_g") => " atoms/g",
        _ => "",
    };
    let mut text = parts
        .iter()
        .take(3)
        .map(|(name, value)| format!("{} {}{unit}", display_name(name), number(*value)))
        .collect::<Vec<_>>()
        .join(", ");
    if parts.len() > 3 {
        text.push_str(&format!(" and {} more", parts.len() - 3));
    }
    if let Some(mass) = material["mass_g"].as_f64() {
        text.push_str(&format!(" · {} g", number(mass)));
    }
    Ok(text)
}

/// The schedule in one line, e.g. `5 min irradiation, then 20 cooling steps to 57 min after
/// shutdown`. `Err` says what is missing.
pub(crate) fn schedule(document: &Value) -> Result<String, String> {
    let steps = document["schedule"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    if steps.is_empty() {
        return Err("Add an irradiation step.".into());
    }
    let mut irradiation = 0.;
    let mut cooling = 0.;
    let mut cooling_steps = 0;
    let mut irradiating_steps = 0;
    for step in steps {
        let dt = step["dt"]
            .as_str()
            .and_then(|text| parse_duration(text).ok())
            .or_else(|| step["dt"].as_f64())
            .unwrap_or(0.);
        if is_cooling(step) {
            cooling += dt;
            cooling_steps += 1;
        } else {
            irradiation += dt;
            irradiating_steps += 1;
        }
    }
    if irradiating_steps == 0 {
        return Err(
            "Every step is cooling. Give one step a flux, wall loading or power to irradiate."
                .into(),
        );
    }
    let mut text = format!("{} irradiation", readable_time(irradiation));
    if irradiating_steps > 1 {
        text.push_str(&format!(" in {irradiating_steps} steps"));
    }
    match cooling_steps {
        0 => text.push_str(", no cooling"),
        1 => text.push_str(&format!(", then cooling for {}", readable_time(cooling))),
        n => text.push_str(&format!(
            ", then {n} cooling steps to {} after shutdown",
            readable_time(cooling)
        )),
    }
    Ok(text)
}

/// The source in one line, e.g. `Neutron, 709 groups (fispact-709), normalized to 1.12e10
/// /cm²/s`. `Err` says what is missing.
pub(crate) fn source(document: &Value) -> Result<String, String> {
    let projectile = document["projectile"].as_str().unwrap_or("neutron");
    let spectrum = &document["spectrum"];
    let groups = spectrum["flux_per_group"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    if !groups.iter().any(|v| number_of(v) > 0.) {
        return Err(format!(
            "The {projectile} spectrum has no positive group value. Paste or import one."
        ));
    }
    let structure = spectrum["structure"].as_str().unwrap_or("custom");
    let flux = if let Some(total) = spectrum["total"].as_f64() {
        format!("normalized to {} /cm²/s", sci(total))
    } else {
        let sum: f64 = groups.iter().map(number_of).sum();
        format!("{} /cm²/s in total", sci(sum))
    };
    Ok(format!(
        "{}, {} groups ({structure}), {flux}",
        capital(projectile),
        groups.len()
    ))
}

/// What the run reports, in one line. Inventory, activity and heat are in every result.
pub(crate) fn outputs(document: &Value) -> Result<String, String> {
    let listed: Vec<&str> = document["options"]["outputs"]
        .as_array()
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_else(|| DEFAULT_OUTPUTS.to_vec());
    let mut parts = vec!["activity", "decay heat", "inventory"];
    if listed.contains(&"photons") {
        parts.push("photons and dose");
    }
    if listed.contains(&"pathways") {
        parts.push("pathways");
    }
    if document["damage"].is_object() {
        parts.push("dpa");
    }
    if document["uncertainty"].is_object() {
        parts.push("uncertainty");
    }
    if document["summary"].is_object() {
        parts.push("step summary");
    }
    let last = parts.pop().unwrap_or_default();
    Ok(format!("{} and {last}", parts.join(", ")))
}

/// Whether a result step irradiated: a positive flux or a power target.
fn irradiating(step: &Value) -> bool {
    number_of(&step["flux"]) > 0. || step["power"].is_object()
}

/// The last result step that ends an irradiation, if any: the state at shutdown.
pub(crate) fn shutdown_step(steps: &[Value]) -> Option<usize> {
    steps.iter().rposition(irradiating)
}

/// When a result step is, in words: during irradiation, at shutdown, or how long after
/// shutdown.
pub(crate) fn when(steps: &[Value], index: usize) -> String {
    let Some(step) = steps.get(index) else {
        return String::new();
    };
    let t = number_of(&step["t_s"]);
    match steps[..=index].iter().rposition(irradiating) {
        Some(i) if i == index => {
            if steps[index + 1..].iter().any(irradiating) {
                format!("during irradiation, {} after start", readable_time(t))
            } else {
                "at shutdown".into()
            }
        }
        Some(i) => format!(
            "{} after shutdown",
            readable_time(t - number_of(&steps[i]["t_s"]))
        ),
        None => format!("{} after start", readable_time(t)),
    }
}

/// Steps nearest to round cooling times: (label, step index), shutdown first and the last step
/// last. Only times the result reaches are offered, each step once.
pub(crate) fn landmarks(steps: &[Value]) -> Vec<(String, usize)> {
    let mut marks = Vec::new();
    let Some(shut) = shutdown_step(steps) else {
        return marks;
    };
    marks.push(("At shutdown".to_owned(), shut));
    let t0 = number_of(&steps[shut]["t_s"]);
    let last = number_of(&steps[steps.len() - 1]["t_s"]) - t0;
    for (label, after) in [
        ("1 h", HOUR),
        ("1 d", DAY),
        ("1 week", 7. * DAY),
        ("1 y", YEAR),
        ("10 y", 10. * YEAR),
        ("100 y", 100. * YEAR),
    ] {
        if after > last * 1.5 {
            break;
        }
        let nearest = (shut..steps.len())
            .min_by(|a, b| {
                let da = (number_of(&steps[*a]["t_s"]) - t0 - after).abs();
                let db = (number_of(&steps[*b]["t_s"]) - t0 - after).abs();
                da.total_cmp(&db)
            })
            .unwrap_or(shut);
        if marks.iter().all(|(_, i)| *i != nearest) {
            marks.push((format!("~{label}"), nearest));
        }
    }
    if marks.iter().all(|(_, i)| *i != steps.len() - 1) {
        marks.push(("Last step".to_owned(), steps.len() - 1));
    }
    marks
}

/// Total activity of a result step, Bq/g.
pub(crate) fn total_activity(step: &Value) -> f64 {
    step["activity_Bq_per_g"]
        .as_object()
        .map(|a| a.values().map(number_of).sum())
        .unwrap_or(0.)
}

/// The nuclides that make up most of a step's activity, largest first, with their percentage.
pub(crate) fn top_activity(step: &Value, count: usize) -> Vec<(String, f64)> {
    let total = total_activity(step);
    let mut entries: Vec<(String, f64)> = step["activity_Bq_per_g"]
        .as_object()
        .map(|map| {
            map.iter()
                .filter_map(|(k, v)| v.as_f64().filter(|v| *v > 0.).map(|v| (k.clone(), v)))
                .collect()
        })
        .unwrap_or_default();
    entries.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    entries.truncate(count);
    if total > 0. {
        entries.iter_mut().for_each(|e| e.1 = 100. * e.1 / total);
    }
    entries
}

/// Decay heat by nuclide from the step summary when present, else the photon power by nuclide
/// (gamma heat only), with a caption saying which.
pub(crate) fn top_heat(step: &Value, count: usize) -> Option<(&'static str, Vec<(String, f64)>)> {
    if let Some(top) = step["summary"]["dominant"]["heat"]["top"].as_array() {
        let list = top
            .iter()
            .take(count)
            .filter_map(|e| Some((e["nuclide"].as_str()?.to_owned(), e["percent"].as_f64()?)))
            .collect();
        return Some(("Decay heat", list));
    }
    let rows = step["photon_source"]["by_nuclide"].as_array()?;
    let total: f64 = rows.iter().map(|r| number_of(&r["source_power_W_g"])).sum();
    if total <= 0. {
        return None;
    }
    let mut list: Vec<(String, f64)> = rows
        .iter()
        .filter_map(|r| {
            let power = number_of(&r["source_power_W_g"]);
            let nuclide = r["nuclide"].as_str().filter(|_| power > 0.)?;
            Some((nuclide.to_owned(), 100. * power / total))
        })
        .collect();
    list.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    list.truncate(count);
    Some(("Photon power", list))
}

/// A headline quantity of a result step.
pub(crate) struct Headline {
    pub title: &'static str,
    pub unit: &'static str,
    pub value: fn(&Value) -> Option<f64>,
    /// Said instead of a value when the result does not carry it.
    pub absent: &'static str,
}

/// Activity, decay heat, contact dose and damage: what people open a result to read.
pub(crate) const HEADLINES: [Headline; 4] = [
    Headline {
        title: "Activity",
        unit: "Bq/g",
        value: |s| Some(total_activity(s)),
        absent: "",
    },
    Headline {
        title: "Decay heat",
        unit: "W/g",
        value: |s| s["heat_W_per_g"]["total"].as_f64(),
        absent: "",
    },
    Headline {
        title: "Contact dose (screening)",
        unit: "Gy/h",
        value: |s| s["photon_source"]["contact_gamma_air_dose_proxy_Gy_h"].as_f64(),
        absent: "Not computed: the problem did not ask for decay photons.",
    },
    Headline {
        title: "Damage",
        unit: "dpa",
        value: |s| s["damage"]["dpa"].as_f64(),
        absent: "Not computed: the problem names no damage table.",
    },
];

/// Why a headline has no value at a step. A photon source without a contact dose means the
/// problem names no photon response, not that photons were left off.
pub(crate) fn absent(headline: &Headline, step: &Value) -> &'static str {
    if headline.title.starts_with("Contact dose") && step["photon_source"].is_object() {
        "Not reported: the contact dose needs a photon response for the material."
    } else {
        headline.absent
    }
}

/// The caveats of a result worth stating to a reader, in plain words, from its ledger and
/// photon source. The full ledger stays in the result JSON.
pub(crate) fn caveats(result: &Value) -> Vec<String> {
    let ledger = &result["ledger"];
    let mut notes = Vec::new();
    let fallback = number_of(&ledger["decay_nuclides_from_fallback"]);
    if fallback > 0. {
        notes.push(format!(
            "{} nuclides took their decay data from the fallback library, not the primary one.",
            number(fallback)
        ));
    }
    let missing = number_of(&ledger["decay_daughters_missing"]);
    if missing > 0. {
        notes.push(format!(
            "{} decay daughters are missing from the decay data (decay_daughters_missing).",
            number(missing)
        ));
    }
    if ledger["composition_not_summing_to_100"].as_bool() == Some(true) {
        notes.push(format!(
            "The weight percentages total {} %, not 100; they were used as entered.",
            number(number_of(&ledger["composition_weight_percent_total"]))
        ));
    }
    if let Some(unknown) = ledger["composition_elements_unknown"].as_array() {
        if !unknown.is_empty() {
            let names: Vec<_> = unknown.iter().filter_map(Value::as_str).collect();
            notes.push(format!(
                "Elements the natural-abundance table does not know: {}.",
                names.join(", ")
            ));
        }
    }
    if let Some(last) = result["steps"].as_array().and_then(|s| s.last()) {
        if let Some(fraction) = last["photon_source"]["represented_gamma_power_fraction"].as_f64() {
            if fraction < 0.99 {
                notes.push(format!(
                    "The photon groups represent {:.1}% of the gamma power at the last step.",
                    100. * fraction
                ));
            }
        }
        if let Some(covered) = last["damage"]["covered_atom_fraction"].as_f64() {
            if covered < 0.999 {
                notes.push(format!(
                    "The damage table covers {:.1}% of the atoms; the rest add nothing to dpa.",
                    100. * covered
                ));
            }
        }
    }
    if let Some(closure) = result["pathway_closure"].as_f64() {
        if closure > 0.01 {
            notes.push(format!(
                "Over the whole result, production chains differ from a population above noise level by up to {:.1}% (pathway_closure).",
                100. * closure
            ));
        }
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn readable_times_pick_the_unit_a_person_would() {
        for (seconds, text) in [
            (0., "0 s"),
            (0.25, "250 ms"),
            (66., "1.1 min"),
            (300., "5 min"),
            (5400., "1.5 h"),
            (1234. * YEAR, "1234 y"),
        ] {
            assert_eq!(readable_time(seconds), text, "{seconds}");
        }
    }

    #[test]
    fn a_long_composition_names_the_largest_three() {
        let doc = json!({"material": {"basis": "wt_percent", "mass_g": 1.0, "composition":
            {"FE": 70.0, "CR": 18.0, "NI": 10.0, "MN": 1.5, "SI": 0.5}}});
        let line = material(&doc).unwrap();
        for part in ["Fe 70 wt%", "Cr 18 wt%", "Ni 10 wt%", "2 more", "1 g"] {
            assert!(line.contains(part), "{part}: {line}");
        }
        assert!(!line.contains("Mn") && !line.contains("Si"), "{line}");
        assert!(material(&json!({})).is_err());
    }

    #[test]
    fn a_schedule_reads_as_irradiation_then_cooling() {
        let doc = json!({"schedule": [
            {"dt": "5 min", "flux": 1.0},
            {"dt": "1 h", "flux": 0.0},
            {"dt": "1 d", "flux": 0.0},
        ]});
        let line = schedule(&doc).unwrap();
        for part in ["5 min", "2 cooling steps", "1.04 d"] {
            assert!(line.contains(part), "{part}: {line}");
        }
        assert!(line.find("5 min") < line.find("1.04 d"), "{line}");
        assert!(schedule(&json!({"schedule": [{"dt": "1 h", "flux": 0.0}]})).is_err());
    }

    fn steps() -> Vec<Value> {
        vec![
            json!({"t_s": 300.0, "flux": 1.0}),
            json!({"t_s": 3900.0, "flux": 0.0}),
            json!({"t_s": 300.0 + DAY, "flux": 0.0}),
        ]
    }

    #[test]
    fn steps_are_named_from_shutdown() {
        let steps = steps();
        assert_eq!(shutdown_step(&steps), Some(0));
        assert_eq!(when(&steps, 0), "at shutdown");
        assert_eq!(when(&steps, 1), "1 h after shutdown");
        let marks: Vec<_> = landmarks(&steps).into_iter().map(|m| m.0).collect();
        assert_eq!(marks, ["At shutdown", "~1 h", "~1 d"]);
    }

    #[test]
    fn a_closure_gap_is_a_whole_result_caveat() {
        let result = json!({"pathway_closure": 0.05, "steps": []});
        let found = caveats(&result);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("5.0%"), "{found:?}");
        assert!(found[0].contains("pathway_closure"), "{found:?}");
    }

    #[test]
    fn caveats_speak_plainly_and_skip_what_is_fine() {
        let result = json!({
            "ledger": {"decay_nuclides_from_fallback": 50, "decay_daughters_missing": 0,
                       "composition_not_summing_to_100": false},
            "pathway_closure": 1e-12,
            "steps": [{"photon_source": {"represented_gamma_power_fraction": 1.0}}]
        });
        let found = caveats(&result);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("50 nuclides"), "{found:?}");
        assert!(found[0].contains("fallback"), "{found:?}");
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-12 * b.abs().max(1e-300)
    }

    #[test]
    fn a_step_is_cooling_only_when_nothing_irradiates() {
        // A power target always irradiates, whatever the flux says.
        assert!(!is_cooling(&json!({"flux": 0.0, "power_W_cm3": 5.0})));
        assert!(!is_cooling(&json!({"flux": 0.0, "power_W_per_g": 2.0})));
        // A null power is not declared.
        assert!(is_cooling(&json!({"flux": 0.0, "power_W_cm3": null})));
        // A wall loading replaces the flux.
        assert!(is_cooling(&json!({"flux": 1.0, "wall_loading_MW_m2": 0.0})));
        assert!(!is_cooling(
            &json!({"flux": 0.0, "wall_loading_MW_m2": 1.5})
        ));
        // A plain flux multiplier.
        assert!(is_cooling(&json!({"flux": 0.0})));
        assert!(!is_cooling(&json!({"flux": 1.0})));
    }

    #[test]
    fn numbers_and_names_read_plainly() {
        assert_eq!(number(0.0), "0");
        assert_eq!(number(2.5), "2.5");
        assert_eq!(number(0.00105), "0.00105");
        assert_eq!(number(0.012346), "0.01235");
        assert_eq!(number(0.123456), "0.1235");
        assert_eq!(number(69.53), "69.53");
        assert_eq!(number(1e7), "1.00e7");
        assert_eq!(number(1e-5), "1.00e-5");
        assert_eq!(display_name("FE"), "Fe");
        assert_eq!(display_name("Fe55"), "Fe55");
        // Longer than two letters, or not all letters: left alone.
        assert_eq!(display_name("FEE"), "FEE");
        assert_eq!(display_name("1H"), "1H");
    }

    #[test]
    fn a_material_line_names_units_drops_zeros_and_counts_the_rest() {
        let atoms = json!({"material": {"basis": "atom_fraction",
            "composition": {"FE": 70.0, "CR": 0.0}}});
        assert_eq!(material(&atoms).unwrap(), "Fe 70 atom fraction");
        let per_g = json!({"material": {"basis": "atoms_per_g", "composition": {"FE": 2.5}}});
        assert_eq!(material(&per_g).unwrap(), "Fe 2.5 atoms/g");
        let none = json!({"material": {"basis": "wt_percent", "composition": {"FE": 0.0}}});
        assert!(material(&none).is_err());
        // Exactly three components: no "and 0 more".
        let three = json!({"material": {"basis": "wt_percent",
            "composition": {"FE": 70.0, "CR": 20.0, "NI": 10.0}}});
        assert_eq!(material(&three).unwrap(), "Fe 70 wt%, Cr 20 wt%, Ni 10 wt%");
    }

    #[test]
    fn a_schedule_counts_irradiating_steps_and_single_cooling() {
        let doc = json!({"schedule": [
            {"dt": "1 h", "flux": 1.0},
            {"dt": "1 h", "flux": 1.0},
            {"dt": "1 d", "flux": 0.0},
        ]});
        let line = schedule(&doc).unwrap();
        for part in ["2 h", "2 steps", "cooling for 1 d"] {
            assert!(line.contains(part), "{part}: {line}");
        }
        let one = json!({"schedule": [{"dt": "1 h", "flux": 1.0}]});
        let line = schedule(&one).unwrap();
        assert!(
            line.contains("1 h") && line.contains("no cooling"),
            "{line}"
        );
    }

    #[test]
    fn a_source_line_names_projectile_groups_and_flux() {
        let doc = json!({"projectile": "deuteron", "spectrum": {"structure": "fispact-709",
            "total": 1.12e10, "flux_per_group": [1.0, 2.0]}});
        let line = source(&doc).unwrap();
        for part in ["Deuteron", "2 groups", "fispact-709", "1.12e10", "/cm²/s"] {
            assert!(line.contains(part), "{part}: {line}");
        }
        let summed = json!({"spectrum": {"flux_per_group": [1.0, 2.0, 0.0]}});
        let line = source(&summed).unwrap();
        for part in ["Neutron", "3 groups", "custom", "3.00e0", "/cm²/s"] {
            assert!(line.contains(part), "{part}: {line}");
        }
        for groups in [json!([0.0, 0.0]), json!([0.0]), json!([-1.0]), json!([])] {
            let error = source(&json!({"spectrum": {"flux_per_group": groups}})).unwrap_err();
            assert!(error.contains("no positive group value"), "{error}");
            assert!(error.starts_with("The neutron spectrum"), "{error}");
        }
    }

    #[test]
    fn the_outputs_line_lists_what_the_problem_asks_for() {
        let default = outputs(&json!({})).unwrap();
        let order = ["activity", "decay heat", "inventory", "photons", "pathways"];
        let at: Vec<_> = order.iter().map(|w| default.find(w)).collect();
        assert!(at.iter().all(Option::is_some), "{default}");
        assert!(at.windows(2).all(|w| w[0] < w[1]), "{default}");
        assert!(!default.contains("dpa"), "{default}");
        let doc = json!({"options": {"outputs": []}, "damage": {}, "uncertainty": {},
            "summary": {}});
        let line = outputs(&doc).unwrap();
        for part in ["activity", "dpa", "uncertainty", "step summary"] {
            assert!(line.contains(part), "{part}: {line}");
        }
        assert!(
            !line.contains("photons") && !line.contains("pathways"),
            "{line}"
        );
    }

    #[test]
    fn the_shutdown_step_is_the_last_irradiating_one() {
        let steps = vec![
            json!({"t_s": 1.0, "flux": 0.0}),
            json!({"t_s": 2.0, "flux": 1.0}),
            json!({"t_s": 3.0, "flux": 0.0}),
        ];
        assert_eq!(shutdown_step(&steps), Some(1));
        let powered = vec![
            json!({"t_s": 1.0, "flux": 0.0, "power": {}}),
            json!({"t_s": 2.0}),
        ];
        assert_eq!(shutdown_step(&powered), Some(0));
        assert_eq!(shutdown_step(&[json!({"t_s": 1.0, "flux": 0.0})]), None);
        assert!(landmarks(&[json!({"t_s": 1.0, "flux": 0.0})]).is_empty());
    }

    fn cooled(t0: f64, offsets: &[f64]) -> Vec<Value> {
        let mut steps = vec![json!({"t_s": t0, "flux": 1.0})];
        steps.extend(offsets.iter().map(|o| json!({"t_s": t0 + o, "flux": 0.0})));
        steps
    }

    #[test]
    fn landmarks_reach_each_round_time_the_result_covers() {
        let steps = cooled(300., &[HOUR, DAY, 7. * DAY, YEAR, 10. * YEAR, 100. * YEAR]);
        let marks = landmarks(&steps);
        let expected = [
            ("At shutdown", 0),
            ("~1 h", 1),
            ("~1 d", 2),
            ("~1 week", 3),
            ("~1 y", 4),
            ("~10 y", 5),
            ("~100 y", 6),
        ];
        assert_eq!(marks.len(), expected.len(), "{marks:?}");
        for (mark, (label, index)) in marks.iter().zip(expected) {
            assert_eq!((mark.0.as_str(), mark.1), (label, index));
        }
    }

    #[test]
    fn landmarks_pick_the_nearest_step_and_close_with_the_last() {
        // Offsets 3000, 3600 and 4200 s after shutdown at t = 300 s: 3600 is the nearest to 1 h.
        let steps = cooled(300., &[3000., 3600., 4200.]);
        assert_eq!(
            landmarks(&steps),
            [
                ("At shutdown".to_owned(), 0),
                ("~1 h".to_owned(), 2),
                ("Last step".to_owned(), 3)
            ]
        );
        // A result 100 s long never reaches 1 h, however late shutdown is.
        let short = cooled(1e6, &[100.]);
        assert_eq!(
            landmarks(&short),
            [("At shutdown".to_owned(), 0), ("Last step".to_owned(), 1)]
        );
        // A result 2400 s long reaches 1 h exactly at the 1.5-times allowance.
        let edge = cooled(300., &[2400.]);
        assert_eq!(
            landmarks(&edge),
            [("At shutdown".to_owned(), 0), ("~1 h".to_owned(), 1)]
        );
    }

    #[test]
    fn top_activity_gives_shares_of_the_total_largest_first() {
        let step = json!({"activity_Bq_per_g": {"A": 3.0, "B": 1.0, "Z": 0.0}});
        let top = top_activity(&step, 5);
        assert_eq!(top.len(), 2, "{top:?}");
        assert_eq!(top[0].0, "A");
        assert!(near(top[0].1, 75.0), "{top:?}");
        assert_eq!(top[1].0, "B");
        assert!(near(top[1].1, 25.0), "{top:?}");
        assert_eq!(top_activity(&step, 1).len(), 1);
        // A zero total (cancelling entries) is not divided by.
        let cancel = json!({"activity_Bq_per_g": {"A": 1.0, "B": -1.0}});
        assert_eq!(top_activity(&cancel, 5), [("A".to_owned(), 1.0)]);
    }

    #[test]
    fn top_heat_prefers_the_summary_then_photon_power() {
        let summary = json!({"summary": {"dominant": {"heat": {"top": [
            {"nuclide": "Co60", "percent": 60.0},
            {"nuclide": "Mn54", "percent": 30.0},
            {"nuclide": "Fe55"},
        ]}}}});
        let (caption, list) = top_heat(&summary, 2).unwrap();
        assert_eq!(caption, "Decay heat");
        assert_eq!(list, [("Co60".to_owned(), 60.0), ("Mn54".to_owned(), 30.0)]);

        let photons = json!({"photon_source": {"by_nuclide": [
            {"nuclide": "B", "source_power_W_g": 1.0},
            {"nuclide": "A", "source_power_W_g": 3.0},
            {"nuclide": "C", "source_power_W_g": 0.0},
        ]}});
        let (caption, list) = top_heat(&photons, 5).unwrap();
        assert_eq!(caption, "Photon power");
        assert_eq!(list.len(), 2, "{list:?}");
        assert_eq!(list[0].0, "A");
        assert!(near(list[0].1, 75.0), "{list:?}");
        assert_eq!(list[1].0, "B");
        assert!(near(list[1].1, 25.0), "{list:?}");
        assert_eq!(top_heat(&photons, 1).unwrap().1.len(), 1);

        let zero = json!({"photon_source": {"by_nuclide": [
            {"nuclide": "A", "source_power_W_g": 0.0}]}});
        assert!(top_heat(&zero, 5).is_none());
        assert!(top_heat(&json!({}), 5).is_none());
    }

    #[test]
    fn caveats_name_missing_daughters_composition_and_unknown_elements() {
        let result = json!({"ledger": {
            "decay_daughters_missing": 3,
            "composition_not_summing_to_100": true,
            "composition_weight_percent_total": 105.0,
            "composition_elements_unknown": ["Xx", "Yy"],
        }});
        let found = caveats(&result);
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(found[0].contains('3') && found[0].contains("decay_daughters_missing"));
        assert!(found[1].contains("105"), "{found:?}");
        assert!(found[2].contains("Xx, Yy"), "{found:?}");
        let empty = json!({"ledger": {"composition_elements_unknown": []}});
        assert!(caveats(&empty).is_empty());
    }

    #[test]
    fn caveats_state_coverage_only_below_their_thresholds() {
        let low = json!({"steps": [{"photon_source": {"represented_gamma_power_fraction": 0.5},
            "damage": {"covered_atom_fraction": 0.5}}]});
        let found = caveats(&low);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(
            found[0].contains("photon") && found[0].contains("50.0%"),
            "{found:?}"
        );
        assert!(
            found[1].contains("damage") && found[1].contains("50.0%"),
            "{found:?}"
        );
        // Exactly at a threshold is fine, as is a closure gap exactly at 1 %.
        let edge = json!({"pathway_closure": 0.01, "steps": [
            {"photon_source": {"represented_gamma_power_fraction": 0.99},
             "damage": {"covered_atom_fraction": 0.999}}]});
        assert!(caveats(&edge).is_empty(), "{:?}", caveats(&edge));
    }
}

#[cfg(test)]
mod property_tests;
