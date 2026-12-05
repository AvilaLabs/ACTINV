//! Per-element run extraction, the dose-proxy model and the summary line.

use super::*;

pub(super) struct ElemPhoton {
    pub(super) nuclides: BTreeMap<String, NuclideGroupSource>,
    /// Power (W/g) outside the group structure.
    pub(super) ungrouped_power: f64,
    /// The run's own contact proxy (Gy/h), when it reports one.
    pub(super) contact_proxy: Option<f64>,
}

pub(super) struct ElemTarget {
    pub(super) t_s: f64,
    pub(super) activity: BTreeMap<String, f64>,
    pub(super) heat_total: f64,
    pub(super) photon: Option<ElemPhoton>,
}

/// element -> one-based step -> the quantities read from that element's run.
pub(super) type ElemRuns = BTreeMap<String, BTreeMap<u64, ElemTarget>>;
/// Per step: the waste class at nominal, the worst class over the ranges, and each impurity's contribution.
pub(super) type ClassSpan = (WasteClass, WasteClass, Comp);

pub(super) fn extract_target(
    result: &Value,
    step: u64,
    photons: bool,
) -> Result<ElemTarget, String> {
    let st = budget::step_of(result, step)?;
    let act = st
        .get("activity_Bq_per_g")
        .and_then(Value::as_object)
        .ok_or("result step carries no activity_Bq_per_g")?;
    let mut activity = BTreeMap::new();
    for (n, v) in act {
        let a = v.as_f64().unwrap_or(0.0);
        if a.is_finite() && a > 0.0 {
            activity.insert(n.clone(), a);
        }
    }
    let heat_total = st
        .pointer("/heat_W_per_g/total")
        .and_then(Value::as_f64)
        .ok_or("result step carries no heat_W_per_g.total")?;
    let photon = if photons {
        let ps = st
            .get("photon_source")
            .filter(|v| v.is_object())
            .ok_or("result step carries no photon_source")?;
        let mut nuclides = BTreeMap::new();
        for n in ps
            .get("by_nuclide")
            .and_then(Value::as_array)
            .ok_or("photon_source carries no by_nuclide")?
        {
            let name = n
                .get("nuclide")
                .and_then(Value::as_str)
                .ok_or("photon_source nuclide carries no name")?;
            let groups = n
                .get("groups")
                .and_then(Value::as_array)
                .ok_or("photon_source nuclide carries no groups")?;
            let num = |g: &Value, k: &str| g.get(k).and_then(Value::as_f64).unwrap_or(0.0);
            nuclides.insert(
                name.to_string(),
                NuclideGroupSource {
                    photons_s_g: groups.iter().map(|g| num(g, "photons_s_g")).collect(),
                    power_W_g: groups.iter().map(|g| num(g, "power_W_g")).collect(),
                    source_power_W_g: num(n, "source_power_W_g"),
                },
            );
        }
        Some(ElemPhoton {
            nuclides,
            ungrouped_power: ps
                .get("ungrouped_power_W_g")
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
            contact_proxy: ps
                .get("contact_gamma_air_dose_proxy_Gy_h")
                .and_then(Value::as_f64),
        })
    } else {
        None
    };
    Ok(ElemTarget {
        t_s: st.get("t_s").and_then(Value::as_f64).unwrap_or(f64::NAN),
        activity,
        heat_total,
        photon,
    })
}

/// The line `actinv impurities` writes to stderr after writing `out`: the solves, the targets and the
/// verification, with the re-solves of the samples behind the bounds when the screen has them.
pub fn summary_line(doc: &Value, out: &str) -> String {
    let v = &doc["verification"];
    let samples = doc["uncertainty"]["order_statistic"]["n"].as_u64();
    let status = if v["skipped"] == true {
        "skipped"
    } else if v["verified"] == true {
        "passed"
    } else {
        "FAILED"
    };
    let mut detail = format!("max rel dev {}", v["max_rel_dev"]);
    if let Some(points) = v["uncertainty"]["points"].as_array() {
        let missed = points.iter().filter(|p| p["pass"] == false).count();
        detail += &if missed > 0 {
            format!(
                "; samples behind the bounds: {missed} of {} points missed, max rel dev {}",
                points.len(),
                v["uncertainty"]["max_rel_dev"]
            )
        } else {
            format!(
                "; samples behind the bounds: {} points, max rel dev {}",
                points.len(),
                v["uncertainty"]["max_rel_dev"]
            )
        };
    }
    format!(
        "impurities: {} element solves{}, {} targets, verification {status} ({detail}) -> {out}",
        doc["element_solves"].as_array().map_or(0, Vec::len),
        samples.map_or(String::new(), |n| format!(" × {n} samples")),
        doc["targets"].as_array().map_or(0, Vec::len),
    )
}

/// A value check's deviation. Past the tolerance, a difference within `floor` is numerical noise far
/// below the endpoint's scale (a nuclide populated far below the solver's numerical floor, which one
/// solve keeps and another zeroes as a negative round-off population), so the deviation is what is
/// left after it; the raw deviation is returned beside it.
pub(super) fn value_dev(predicted: f64, solved: f64, floor: f64) -> (f64, Option<f64>) {
    let raw = rel_dev(predicted, solved);
    if raw <= VERIFY_TOL || floor <= 0.0 {
        return (raw, None);
    }
    let scale = predicted.abs().max(solved.abs());
    let left = ((solved - predicted).abs() - floor).max(0.0) / scale;
    (left, Some(raw))
}

/// A linear endpoint's value for a run at one step.
pub(super) fn linear_value(
    kind: &EndpointKind,
    t: &ElemTarget,
    limits: &BTreeMap<String, f64>,
) -> f64 {
    match kind {
        EndpointKind::ActivityTotal => t.activity.values().sum(),
        EndpointKind::HeatTotal => t.heat_total,
        EndpointKind::Nuclide(n) => t.activity.get(n).copied().unwrap_or(0.0),
        EndpointKind::Clearance => clearance_parts(t, limits).values().sum(),
        EndpointKind::ContactProxy | EndpointKind::WasteClass(_) => 0.0,
    }
}

/// Per-nuclide shares of a linear endpoint, where the run resolves them.
pub(super) fn linear_parts(
    kind: &EndpointKind,
    t: &ElemTarget,
    limits: &BTreeMap<String, f64>,
) -> BTreeMap<String, f64> {
    match kind {
        EndpointKind::ActivityTotal => t.activity.clone(),
        EndpointKind::Nuclide(n) => t
            .activity
            .get(n)
            .map(|a| BTreeMap::from([(n.clone(), *a)]))
            .unwrap_or_default(),
        EndpointKind::Clearance => clearance_parts(t, limits),
        _ => BTreeMap::new(),
    }
}

pub(super) fn clearance_parts(
    t: &ElemTarget,
    limits: &BTreeMap<String, f64>,
) -> BTreeMap<String, f64> {
    t.activity
        .iter()
        .filter_map(|(n, a)| {
            table_key(n)
                .and_then(|k| limits.get(&k).copied())
                .map(|l| (n.clone(), a / l))
        })
        .collect()
}

/// The contact-proxy evaluation of compositions at one step.
pub(super) struct DoseModel<'a> {
    pub(super) response: Option<&'a PhotonResponse>,
    pub(super) build_up: f64,
    pub(super) runs: &'a ElemRuns,
    pub(super) step: u64,
}

impl DoseModel<'_> {
    pub(super) fn proxy(&self, comp: &Comp) -> GroupedContactProxy {
        let Some(response) = self.response else {
            return GroupedContactProxy {
                unavailable_reason: Some(
                    "the base spec's photon section names no response file".into(),
                ),
                ..GroupedContactProxy::default()
            };
        };
        let total: f64 = comp.values().sum();
        let mut fractions = BTreeMap::new();
        let mut nuclides: BTreeMap<String, NuclideGroupSource> = BTreeMap::new();
        let mut ungrouped = 0.0;
        for (e, w) in comp {
            if *w <= 0.0 {
                continue;
            }
            fractions.insert(e.clone(), w / total);
            let Some(p) = self
                .runs
                .get(e)
                .and_then(|m| m.get(&self.step))
                .and_then(|t| t.photon.as_ref())
            else {
                continue;
            };
            let f = w / 100.0;
            ungrouped += f * p.ungrouped_power;
            for (n, src) in &p.nuclides {
                let acc = nuclides
                    .entry(n.clone())
                    .or_insert_with(|| NuclideGroupSource {
                        photons_s_g: vec![0.0; src.photons_s_g.len()],
                        power_W_g: vec![0.0; src.power_W_g.len()],
                        source_power_W_g: 0.0,
                    });
                for (a, x) in acc.photons_s_g.iter_mut().zip(&src.photons_s_g) {
                    *a += f * x;
                }
                for (a, x) in acc.power_W_g.iter_mut().zip(&src.power_W_g) {
                    *a += f * x;
                }
                acc.source_power_W_g += f * src.source_power_W_g;
            }
        }
        contact_proxy_of_groups(response, &fractions, self.build_up, &nuclides, ungrouped)
    }

    pub(super) fn value(&self, comp: &Comp) -> Option<f64> {
        self.proxy(comp).proxy_Gy_h
    }

    /// Per-nuclide contribution of an impurity to the proxy: the nominal composition's nuclide
    /// proxies minus those with the impurity removed.
    pub(super) fn top_nuclides(
        &self,
        frame: &Frame,
        element: &str,
        negative: bool,
    ) -> Option<Vec<(String, f64)>> {
        let nominal = frame.nominal();
        let with = self.proxy(&frame.comp(&nominal).ok()?).by_nuclide_Gy_h;
        let without = self
            .proxy(&frame.comp(&with_weight(&nominal, element, 0.0)).ok()?)
            .by_nuclide_Gy_h;
        let diff: BTreeMap<String, f64> = with
            .iter()
            .map(|(n, v)| (n.clone(), v - without.get(n).copied().unwrap_or(0.0)))
            .collect();
        Some(top_of(diff, negative))
    }
}
