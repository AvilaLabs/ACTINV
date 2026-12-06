//! FISPACT-II flux and group-structure readers.

use super::*;
use std::collections::BTreeMap;
use std::path::Path;

pub(super) fn group_boundaries_json(path: &Path) -> Result<Vec<f64>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read group structure {}: {error}", path.display()))?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| format!("group structure {}: {error}", path.display()))?;
    let array = value
        .as_array()
        .or_else(|| {
            value
                .get("boundaries_eV")
                .and_then(serde_json::Value::as_array)
        })
        .ok_or("group structure needs an array or boundaries_eV array")?;
    let boundaries: Vec<f64> = array
        .iter()
        .map(|item| item.as_f64().ok_or("group boundary is not numeric"))
        .collect::<Result<_, _>>()?;
    if boundaries.len() < 2
        || boundaries
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0)
        || boundaries.windows(2).any(|pair| pair[1] >= pair[0])
    {
        return Err(
            "FISPACT group boundaries must be finite, positive and strictly descending".into(),
        );
    }
    Ok(boundaries)
}

pub(super) fn parse_fispact_fluxes(
    path: &Path,
    groups: usize,
) -> Result<(Vec<f64>, f64, String), String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read FISPACT fluxes {}: {error}", path.display()))?;
    parse_fispact_fluxes_text(&text, groups)
}

/// Parse the text of a FISPACT-II fluxes file of `groups` values (highest energy first) with its
/// first-wall loading and identifying title. No file access, so the browser can pass picker bytes.
pub fn parse_fispact_fluxes_text(
    text: &str,
    groups: usize,
) -> Result<(Vec<f64>, f64, String), String> {
    let mut lines = text.lines();
    let mut flux = Vec::with_capacity(groups);
    while flux.len() < groups {
        let line = lines
            .next()
            .ok_or("FISPACT fluxes ended before all group values")?;
        if line.trim().is_empty() {
            return Err("FISPACT fluxes contains a blank line before wall loading".into());
        }
        let before = flux.len();
        for token in line.split_whitespace() {
            let value: f64 = token
                .replace(['D', 'd'], "E")
                .parse()
                .map_err(|_| format!("non-numeric FISPACT group value '{token}'"))?;
            if !value.is_finite() || value < 0.0 {
                return Err("FISPACT group values must be finite and nonnegative".into());
            }
            flux.push(value);
            if flux.len() > groups {
                return Err("FISPACT group-value record also contains wall/title data".into());
            }
        }
        if flux.len() == before {
            return Err("empty FISPACT group-value line".into());
        }
    }
    let wall_line = lines
        .next()
        .ok_or("FISPACT fluxes has no first-wall loading")?;
    let wall_tokens: Vec<&str> = wall_line.split_whitespace().collect();
    if wall_tokens.len() != 1 {
        return Err("FISPACT first-wall loading must occupy its own line".into());
    }
    let wall_loading: f64 = wall_tokens[0]
        .replace(['D', 'd'], "E")
        .parse()
        .map_err(|_| "invalid FISPACT first-wall loading")?;
    if !wall_loading.is_finite() || wall_loading < 0.0 {
        return Err("FISPACT first-wall loading must be finite and nonnegative".into());
    }
    let title = lines
        .next()
        .ok_or("FISPACT fluxes has no identifying title")?;
    if title.trim().is_empty() {
        return Err("FISPACT fluxes identifying title is blank".into());
    }
    if title.len() > 100 {
        return Err("FISPACT spectrum title exceeds 100 characters".into());
    }
    for line in lines {
        if !line.trim().is_empty() {
            return Err("FISPACT fluxes contains data after its title".into());
        }
    }
    Ok((flux, wall_loading, title.to_owned()))
}

/// Read a FISPACT-II fluxes file of `groups` values (highest energy first) with its first-wall
/// loading and identifying title, under the same strict layout rules as `import_fispact`.
pub fn read_fispact_fluxes(
    path: impl AsRef<Path>,
    groups: usize,
) -> Result<(Vec<f64>, f64, String), String> {
    parse_fispact_fluxes(path.as_ref(), groups)
}

/// Imports a FISPACT-II group-flux file with its group-boundary file into a canonical flux file,
/// returning the import summary.
pub fn import_fispact(
    source_path: impl AsRef<Path>,
    group_path: impl AsRef<Path>,
    output_path: impl AsRef<Path>,
) -> Result<ImportSummary, String> {
    let source_path = source_path.as_ref();
    let group_path = group_path.as_ref();
    let output_path = output_path.as_ref();
    let source_snapshot = hash_snapshot(source_path)?;
    let group_snapshot = hash_snapshot(group_path)?;
    let mut descending_boundaries = group_boundaries_json(group_path)?;
    let groups = descending_boundaries.len() - 1;
    let (mut descending_flux, wall_loading, title) = parse_fispact_fluxes(source_path, groups)?;
    descending_boundaries.reverse();
    descending_flux.reverse();
    validate_boundaries(&descending_boundaries)?;
    ensure_unchanged(source_path, &source_snapshot)?;
    ensure_unchanged(group_path, &group_snapshot)?;

    let mut metadata = BTreeMap::new();
    metadata.insert(
        "first_wall_loading_MW_m2".into(),
        serde_json::json!(wall_loading),
    );
    metadata.insert("title".into(), serde_json::json!(title));
    let header = FluxHeader {
        record: "header".into(),
        schema: FLUX_SCHEMA.into(),
        source: FluxSource {
            format: "fispact-fluxes".into(),
            path: source_path.display().to_string(),
            sha256: source_snapshot.sha256.clone(),
            selector: BTreeMap::new(),
            normalization: BTreeMap::from([(
                "mode".into(),
                serde_json::json!("absolute-values-from-file"),
            )]),
            auxiliary_inputs: vec![FileProvenance {
                path: group_path.display().to_string(),
                sha256: group_snapshot.sha256,
            }],
            metadata,
        },
        energy_boundaries_eV: descending_boundaries,
        flux_units: FLUX_UNITS.into(),
        cell_count: 1,
        geometry: None,
        energy_floor: None,
    };
    let footer = atomic_output(output_path, |output| {
        let mut writer = CanonicalWriter::new(output, header)?;
        writer.write_cell(FluxCell {
            record: String::new(),
            ordinal: 0,
            id: "0".into(),
            index: None,
            bounds_cm: None,
            volume_cm3: None,
            flux_per_group: descending_flux,
            relative_error: None,
            flux_total: 0.0,
        })?;
        writer.finish(Some(0.0))
    })?;
    let output_sha = sha256_file(output_path)?;
    Ok(ImportSummary {
        output: output_path.display().to_string(),
        sha256: output_sha,
        source_sha256: source_snapshot.sha256,
        cells: 1,
        groups,
        flux_sum_over_cells: footer.flux_sum_over_cells,
    })
}
