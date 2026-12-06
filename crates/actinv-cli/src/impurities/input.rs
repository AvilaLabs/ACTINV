//! Input: the impurities spec, its ranges and endpoints, and parsing of the document.

use super::*;

/// An impurities spec: a base run spec, a balance element, fixed matrix constituents and the impurity ranges to screen against the declared endpoints.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImpuritiesSpec {
    pub schema: String,
    /// Path (relative to this file) to an actinv run spec, or an embedded spec object. Its
    /// material is replaced; everything else is used.
    pub base_spec: Value,
    /// Element that takes up the remainder to 100 wt%.
    pub balance: String,
    /// Fixed constituents, wt%.
    #[serde(default)]
    pub matrix: BTreeMap<String, f64>,
    /// Element -> `{"nominal", "min", "max"}` in wt%, or one number for all three.
    pub impurities: BTreeMap<String, Value>,
    /// One-based result step numbers.
    pub targets: Vec<u64>,
    /// Endpoint names, or objects `{"endpoint": name, "limit": x, "class": "C"}`.
    pub endpoints: Vec<Value>,
    /// Optional `actinv-clearance-limits-1` file (relative to this file) for `clearance_index`.
    #[serde(default)]
    pub limits: Option<String>,
    /// Component geometry and rules, required by a `waste_class` endpoint.
    #[serde(default)]
    pub waste: Option<WasteInput>,
    /// Nuclear-data sampling (P158), the block of `actinv waste budget uncertainty`.
    #[serde(default)]
    pub sampling: Option<Value>,
    /// Confidence of the bands, from 0.5 to 0.999 (default 0.95); needs `sampling`.
    #[serde(default)]
    pub confidence_level: Option<f64>,
}

pub(super) fn default_rules() -> String {
    "us-nrc-10cfr61.55-v1".to_owned()
}

/// The waste-form block of an impurities spec: the rule pack, mass, optional volume and density, waste type and external tritium.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WasteInput {
    #[serde(default = "default_rules")]
    pub rules: String,
    pub mass_g: f64,
    #[serde(default)]
    pub displaced_volume_cm3: Option<f64>,
    #[serde(default)]
    pub density_g_cm3: Option<f64>,
    pub waste_type: WasteType,
    pub external_tritium: Value,
}

/// An impurity's declared range in wt%.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub nominal: f64,
    pub min: f64,
    pub max: f64,
}

/// The quantity an impurities endpoint measures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EndpointKind {
    /// Total activity, Bq/g.
    ActivityTotal,
    /// Total decay heat, W/g.
    HeatTotal,
    /// The activity of one named nuclide, Bq/g.
    Nuclide(String),
    /// The contact dose-rate proxy, Gy/h.
    ContactProxy,
    /// The IAEA clearance index.
    Clearance,
    /// The Part 61 waste class.
    WasteClass(WasteClass),
}

/// One endpoint of an impurities screen: its id, kind and optional limit.
#[derive(Clone, Debug, PartialEq)]
pub struct Endpoint {
    pub id: String,
    pub kind: EndpointKind,
    pub limit: Option<f64>,
}

impl Endpoint {
    pub(super) fn unit(&self) -> &'static str {
        match self.kind {
            EndpointKind::ActivityTotal | EndpointKind::Nuclide(_) => "Bq/g",
            EndpointKind::HeatTotal => "W/g",
            EndpointKind::ContactProxy => "Gy/h",
            EndpointKind::Clearance => "1 (IAEA clearance index)",
            EndpointKind::WasteClass(_) => "class",
        }
    }

    pub(super) fn is_linear_scalar(&self) -> bool {
        matches!(
            self.kind,
            EndpointKind::ActivityTotal
                | EndpointKind::HeatTotal
                | EndpointKind::Nuclide(_)
                | EndpointKind::Clearance
        )
    }
}

pub(super) fn canonical_element(raw: &str) -> Result<String, String> {
    match actinv_data::composition::material_key(raw)? {
        actinv_data::composition::MaterialKey::Element(symbol) => Ok(symbol),
        actinv_data::composition::MaterialKey::Nuclide { .. } => Err(format!(
            "constituent '{raw}' must be a natural-element symbol"
        )),
    }
}

pub(super) fn canonical_weights<T>(
    raw: BTreeMap<String, T>,
    label: &str,
) -> Result<BTreeMap<String, T>, String> {
    let mut out = BTreeMap::new();
    for (name, value) in raw {
        let element = canonical_element(&name).map_err(|e| format!("{label}: {e}"))?;
        if out.insert(element.clone(), value).is_some() {
            return Err(format!("{label} lists element {element} twice"));
        }
    }
    Ok(out)
}

pub(super) fn parse_range(element: &str, value: &Value) -> Result<Range, String> {
    let range = match value {
        Value::Number(n) => {
            let x = n
                .as_f64()
                .ok_or_else(|| format!("impurity {element}: wt% must be a number"))?;
            Range {
                nominal: x,
                min: x,
                max: x,
            }
        }
        Value::Object(o) => {
            if let Some(k) = o
                .keys()
                .find(|k| !matches!(k.as_str(), "nominal" | "min" | "max"))
            {
                return Err(format!(
                    "impurity {element}: unknown key '{k}' (expected nominal, min, max)"
                ));
            }
            let get = |k: &str| -> Result<f64, String> {
                o.get(k)
                    .and_then(Value::as_f64)
                    .ok_or_else(|| format!("impurity {element}: '{k}' must be a number (wt%)"))
            };
            Range {
                nominal: get("nominal")?,
                min: get("min")?,
                max: get("max")?,
            }
        }
        _ => {
            return Err(format!(
                "impurity {element}: give a number or an object with nominal, min and max"
            ))
        }
    };
    for x in [range.nominal, range.min, range.max] {
        if !(x.is_finite() && x >= 0.0) {
            return Err(format!(
                "impurity {element}: wt% must be finite and nonnegative"
            ));
        }
    }
    if range.min > range.nominal {
        return Err(format!(
            "impurity {element}: min ({}) exceeds nominal ({})",
            range.min, range.nominal
        ));
    }
    if range.nominal > range.max {
        return Err(format!(
            "impurity {element}: nominal ({}) exceeds max ({})",
            range.nominal, range.max
        ));
    }
    Ok(range)
}

pub(super) fn parse_class(name: &str, text: &str) -> Result<WasteClass, String> {
    match text {
        "A" => Ok(WasteClass::A),
        "B" => Ok(WasteClass::B),
        "C" => Ok(WasteClass::C),
        other => Err(format!(
            "endpoint {name}: class must be A, B or C, got '{other}'"
        )),
    }
}

/// Parses one endpoint entry, a name string or an object with `endpoint` or `name`, `limit` and `class`, into an `Endpoint`.
pub fn parse_endpoint(value: &Value) -> Result<Endpoint, String> {
    let (name, limit, class) = match value {
        Value::String(s) => (s.clone(), None, None),
        Value::Object(o) => {
            if let Some(k) = o
                .keys()
                .find(|k| !matches!(k.as_str(), "endpoint" | "name" | "limit" | "class"))
            {
                return Err(format!(
                    "endpoint: unknown key '{k}' (expected endpoint, limit, class)"
                ));
            }
            let name = o
                .get("endpoint")
                .or_else(|| o.get("name"))
                .and_then(Value::as_str)
                .ok_or("each endpoint object needs an 'endpoint' name")?
                .to_owned();
            let limit = match o.get("limit") {
                None | Some(Value::Null) => None,
                Some(x) => Some(
                    x.as_f64()
                        .filter(|l| l.is_finite() && *l > 0.0)
                        .ok_or_else(|| {
                            format!("endpoint {name}: limit must be a positive number")
                        })?,
                ),
            };
            let class = match o.get("class") {
                None | Some(Value::Null) => None,
                Some(x) => Some(
                    x.as_str()
                        .ok_or_else(|| format!("endpoint {name}: class must be A, B or C"))?
                        .to_owned(),
                ),
            };
            (name, limit, class)
        }
        _ => return Err("each endpoint must be a name or an object".into()),
    };
    if class.is_some() && name != "waste_class" {
        return Err(format!("endpoint {name}: only waste_class takes a class"));
    }
    let (id, kind, limit) = match name.as_str() {
        "activity.total" => (name.clone(), EndpointKind::ActivityTotal, limit),
        "heat.total" => (name.clone(), EndpointKind::HeatTotal, limit),
        "dose.contact_proxy" => (name.clone(), EndpointKind::ContactProxy, limit),
        "clearance_index" => (
            name.clone(),
            EndpointKind::Clearance,
            Some(limit.unwrap_or(1.0)),
        ),
        "waste_class" => {
            if limit.is_some() {
                return Err(
                    "endpoint waste_class takes no limit: the class limits are the Part 61 table sums; \
                     set class to the class you require"
                        .into(),
                );
            }
            let text =
                class.ok_or("endpoint waste_class needs \"class\": \"A\", \"B\" or \"C\"")?;
            let target = parse_class("waste_class", &text)?;
            (
                format!("waste_class:{text}"),
                EndpointKind::WasteClass(target),
                None,
            )
        }
        other => match other.strip_prefix("activity:") {
            Some(nuclide) if !nuclide.is_empty() => (
                other.to_owned(),
                EndpointKind::Nuclide(nuclide.to_owned()),
                limit,
            ),
            _ => {
                return Err(format!(
                    "unknown endpoint '{other}' (activity.total, heat.total, activity:<nuclide>, \
                     dose.contact_proxy, clearance_index, waste_class)"
                ))
            }
        },
    };
    Ok(Endpoint { id, kind, limit })
}

/// Everything a document needs before any solve.
pub(super) struct Parsed {
    pub(super) spec: ImpuritiesSpec,
    pub(super) frame: Frame,
    pub(super) endpoints: Vec<Endpoint>,
    pub(super) base: Value,
    pub(super) base_text: String,
    pub(super) base_label: String,
    pub(super) sampling: Option<SamplingConfig>,
}

/// The validated `sampling` block (P158).
pub(super) struct SamplingConfig {
    pub(super) block: crate::waste_budget_uncertainty::SamplingSpec,
    pub(super) samples: u32,
    pub(super) confidence: f64,
    /// index of the reported order statistic
    pub(super) k: usize,
    /// fewest samples for which any bound exists at the confidence level
    pub(super) minimum_samples: u64,
    /// the covariance sidecar with its path resolved against the document's folder
    pub(super) covariance: Option<LibraryRef>,
}

pub(super) const DEFAULT_CONFIDENCE: f64 = 0.95;

/// Every refusal of the `sampling` block that needs no solve. The base spec is checked as JSON, so the
/// refusals come before any spec is built.
pub(super) fn parse_sampling(
    spec: &ImpuritiesSpec,
    base: &Value,
    dir: &Path,
) -> Result<Option<SamplingConfig>, String> {
    let Some(raw) = spec.sampling.as_ref().filter(|v| !v.is_null()) else {
        if spec.confidence_level.is_some() {
            return Err("confidence_level needs a sampling block".into());
        }
        return Ok(None);
    };
    let mut value = raw.clone();
    if let Value::Object(map) = &mut value {
        map.retain(|key, _| !key.starts_with('_'));
    }
    let block: crate::waste_budget_uncertainty::SamplingSpec = serde_json::from_value(value)
        .map_err(|e| format!("cannot parse impurities sampling: {e}"))?;
    let confidence = spec.confidence_level.unwrap_or(DEFAULT_CONFIDENCE);
    if !(0.5..=0.999).contains(&confidence) {
        return Err("confidence_level must be from 0.5 to 0.999".into());
    }
    if !block.channels.composition_rel_std.is_empty() {
        return Err(
            "composition channel is refused: composition is what the impurity screen varies".into(),
        );
    }
    let min_samples = crate::waste_budget_uncertainty::MIN_SAMPLES;
    let max_samples = u64::from(actinv_core::study::MAX_ROBUSTNESS_SAMPLES);
    if !(min_samples..=max_samples).contains(&block.samples) {
        return Err(format!(
            "sampling.samples must be between {min_samples} and {max_samples}"
        ));
    }
    let minimum_samples = actinv_core::sample_stats::min_trials_all_successes(confidence);
    let Some(k) = actinv_core::sample_stats::order_index(block.samples, confidence) else {
        return Err(format!(
            "{} samples cannot establish any bound at confidence {confidence}; at least {minimum_samples} are needed",
            block.samples
        ));
    };
    let covariance =
        crate::waste_budget_uncertainty::resolve_covariance(block.covariance.as_ref(), dir)?;
    let yields_declared = base
        .pointer("/fission_yields/files")
        .and_then(Value::as_array)
        .is_some_and(|files| !files.is_empty());
    actinv_core::study::validate_channels(
        &block.channels,
        covariance.as_ref(),
        yields_declared,
        "sampling",
    )?;

    let set = |pointer: &str| base.pointer(pointer).is_some_and(|v| !v.is_null());
    if base.pointer("/options/gas").and_then(Value::as_bool) == Some(true) {
        return Err(
            "the base spec enables options.gas, which impurities sampling does not support".into(),
        );
    }
    if set("/options/rate_scale") || set("/options/decay_scale") || set("/options/yield_scale") {
        return Err("the base spec declares options.rate_scale, decay_scale or yield_scale, which the sampler writes itself".into());
    }
    if let Some(steps) = base.get("schedule").and_then(Value::as_array) {
        for (index, step) in steps.iter().enumerate() {
            let number = index + 1;
            let has = |key: &str| step.get(key).is_some_and(|v| !v.is_null());
            if has("library") || has("projectile") {
                return Err(format!(
                    "schedule step {number} switches library or projectile, which impurities sampling does not support"
                ));
            }
            if has("wall_loading_MW_m2") || has("partition") {
                return Err(format!(
                    "schedule step {number} declares wall_loading_MW_m2 or partition, which impurities sampling does not support"
                ));
            }
            if has("spectrum") {
                return Err(format!(
                    "schedule step {number} declares its own spectrum; the sampler perturbs only the base spectrum"
                ));
            }
        }
    }
    Ok(Some(SamplingConfig {
        samples: block.samples as u32,
        block,
        confidence,
        k: k as usize,
        minimum_samples,
        covariance,
    }))
}

pub(super) fn parse_doc(text: &str, dir: &Path) -> Result<Parsed, String> {
    let raw: Value =
        serde_json::from_str(text).map_err(|e| format!("cannot parse impurities spec: {e}"))?;
    if raw.get("uncertainty").is_some_and(|v| !v.is_null()) {
        return Err(
            "impurities refuses an uncertainty section: first-order bands do not compose linearly across element runs; use sampling for nuclear-data bands"
                .into(),
        );
    }
    let mut spec: ImpuritiesSpec =
        serde_json::from_value(raw).map_err(|e| format!("cannot parse impurities spec: {e}"))?;
    if spec.schema != "actinv-impurities-1" {
        return Err(format!(
            "impurities schema must be actinv-impurities-1, got '{}'",
            spec.schema
        ));
    }
    if spec.impurities.is_empty() {
        return Err("impurities must name at least one element".into());
    }
    if spec.targets.is_empty() || spec.targets.contains(&0) {
        return Err("targets must list one-based result step numbers".into());
    }
    if spec.targets.iter().collect::<BTreeSet<_>>().len() != spec.targets.len() {
        return Err("targets must not repeat a step".into());
    }
    if spec.endpoints.is_empty() {
        return Err("endpoints must name at least one endpoint".into());
    }

    let balance = canonical_element(&spec.balance).map_err(|e| format!("balance: {e}"))?;
    let matrix = canonical_weights(std::mem::take(&mut spec.matrix), "matrix")?;
    let raw_imps = canonical_weights(std::mem::take(&mut spec.impurities), "impurities")?;
    let mut imps = BTreeMap::new();
    for (e, v) in &raw_imps {
        imps.insert(e.clone(), parse_range(e, v)?);
    }
    for (e, w) in &matrix {
        if !(w.is_finite() && *w >= 0.0) {
            return Err(format!("{e}: wt% must be finite and nonnegative"));
        }
    }
    let mut seen = BTreeSet::from([balance.clone()]);
    for e in matrix.keys().chain(imps.keys()) {
        if e == &balance {
            return Err(format!(
                "the balance element {balance} cannot also be listed in matrix or impurities"
            ));
        }
        if !seen.insert(e.clone()) {
            return Err(format!("{e} is listed in both matrix and impurities"));
        }
    }
    let frame = Frame {
        balance,
        matrix,
        imps,
    };
    let max_total: f64 = frame.matrix_total() + frame.imps.values().map(|r| r.max).sum::<f64>();
    if max_total >= 100.0 {
        return Err(format!(
            "matrix and impurity maxima sum to {max_total} wt%; the balance element {} needs a positive remainder",
            frame.balance
        ));
    }

    let mut endpoints = Vec::new();
    for v in &spec.endpoints {
        let ep = parse_endpoint(v)?;
        if endpoints.iter().any(|e: &Endpoint| e.id == ep.id) {
            return Err(format!("endpoint {} is listed twice", ep.id));
        }
        endpoints.push(ep);
    }

    let (base_text, base_label) = match &spec.base_spec {
        Value::String(rel) => {
            let p = dir.join(rel);
            let t = std::fs::read_to_string(&p)
                .map_err(|e| format!("cannot read base spec {}: {e}", p.display()))?;
            (t, rel.clone())
        }
        v @ Value::Object(_) => (
            serde_json::to_string(v).map_err(|e| e.to_string())?,
            "<embedded>".to_owned(),
        ),
        _ => return Err("base_spec must be a path string or an embedded object".into()),
    };
    let base: Value =
        serde_json::from_str(&base_text).map_err(|e| format!("cannot parse base spec: {e}"))?;
    budget::check_linear_base(&base).map_err(|e| e.replacen("budget", "impurities", 1))?;

    if endpoints
        .iter()
        .any(|e| e.kind == EndpointKind::ContactProxy)
    {
        if base.get("photon").is_none_or(Value::is_null) {
            return Err(
                "dose.contact_proxy needs the base spec's photon section (with a photon response)"
                    .into(),
            );
        }
        if base
            .pointer("/photon/missing_spectra")
            .and_then(Value::as_str)
            == Some("estimate")
        {
            return Err("dose.contact_proxy refuses photon.missing_spectra \"estimate\": estimated spectra are not part of the grouped source this command sums".into());
        }
        let varying = frame.imps.values().filter(|r| r.min < r.max).count();
        if varying > MAX_DOSE_VARYING {
            return Err(format!(
                "dose.contact_proxy takes a corner maximum over at most {MAX_DOSE_VARYING} impurities with a range; {varying} have one"
            ));
        }
    }
    if endpoints
        .iter()
        .any(|e| matches!(e.kind, EndpointKind::WasteClass(_)))
        && spec.waste.is_none()
    {
        return Err("a waste_class endpoint needs a waste section (rules, mass_g, displaced_volume_cm3 or density_g_cm3, waste_type, external_tritium)".into());
    }
    let sampling = parse_sampling(&spec, &base, dir)?;
    Ok(Parsed {
        spec,
        frame,
        endpoints,
        base,
        base_text,
        base_label,
        sampling,
    })
}
