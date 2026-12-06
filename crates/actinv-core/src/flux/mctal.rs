//! MCNP `mctal` tally importer.

use super::*;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug)]
pub(super) struct MctalDimension {
    suffix: Option<char>,
    count: usize,
    values: Vec<f64>,
}

pub(super) fn mctal_dimension_header(line: &str) -> Option<(char, Option<char>, usize)> {
    let mut tokens = line.split_whitespace();
    let keyword = tokens.next()?;
    if keyword.len() > 2 || keyword.is_empty() {
        return None;
    }
    let bytes = keyword.as_bytes();
    let dimension = bytes[0] as char;
    if !matches!(
        dimension,
        'f' | 'd' | 'u' | 's' | 'm' | 'c' | 'r' | 'e' | 't'
    ) {
        return None;
    }
    let suffix = (bytes.len() == 2).then(|| bytes[1] as char);
    if suffix.is_some_and(|value| !matches!(value, 'c' | 't')) {
        return None;
    }
    let count = tokens.next()?.parse().ok()?;
    Some((dimension, suffix, count))
}

#[derive(Debug)]
pub(super) struct MctalParsed {
    pub(super) boundaries_eV: Vec<f64>,
    pub(super) energy_floor: Option<EnergyFloor>,
    pub(super) cells: Vec<FluxCell>,
    pub(super) total_check: Option<f64>,
}

pub(super) fn parse_mctal_block(
    block: &[&str],
    tally_id: u64,
    source_rate: f64,
    energy_floor_eV: Option<f64>,
) -> Result<MctalParsed, String> {
    if tally_id % 10 != 4 {
        return Err(format!(
            "unsupported MCNP tally {tally_id}; expected an F4:N cell-flux tally"
        ));
    }
    let header: Vec<&str> = block
        .first()
        .ok_or("empty MCNP mctal tally block")?
        .split_whitespace()
        .collect();
    if header.len() < 3 || header[0] != "tally" {
        return Err("malformed MCNP mctal tally header".into());
    }
    let particle_type: i64 = header[2]
        .parse()
        .map_err(|_| "invalid MCNP mctal particle type")?;
    let mut cursor = 1usize;
    if particle_type == -1 {
        let particle_line = block
            .get(cursor)
            .ok_or("truncated MCNP mctal particle vector")?;
        let particles: Vec<i64> = particle_line
            .split_whitespace()
            .map(|token| {
                token
                    .parse()
                    .map_err(|_| "invalid MCNP mctal particle vector")
            })
            .collect::<Result<_, _>>()?;
        if particles.first() != Some(&1) || particles.iter().skip(1).any(|value| *value != 0) {
            return Err(
                "unsupported MCNP mctal particle selection; expected neutron-only F4:N".into(),
            );
        }
        cursor += 1;
    } else if particle_type != 1 {
        return Err(format!(
            "unsupported MCNP mctal particle type {particle_type}; expected neutron F4:N"
        ));
    }

    while cursor < block.len() && mctal_dimension_header(block[cursor]).is_none() {
        if block[cursor].trim_start().starts_with("vals") {
            return Err("MCNP mctal tally has no dimension records".into());
        }
        cursor += 1;
    }
    let mut dimensions: BTreeMap<char, MctalDimension> = BTreeMap::new();
    while cursor < block.len() {
        let Some((name, suffix, count)) = mctal_dimension_header(block[cursor]) else {
            break;
        };
        if dimensions.contains_key(&name) {
            return Err(format!("duplicate MCNP mctal {name} dimension"));
        }
        cursor += 1;
        let mut values = Vec::new();
        while cursor < block.len()
            && mctal_dimension_header(block[cursor]).is_none()
            && !block[cursor].trim_start().starts_with("vals")
        {
            for token in block[cursor].split_whitespace() {
                values.push(parse_mcnp_float(token, "dimension")?);
            }
            cursor += 1;
        }
        dimensions.insert(
            name,
            MctalDimension {
                suffix,
                count,
                values,
            },
        );
    }
    if dimensions.contains_key(&'r') {
        return Err("unsupported MCNP mctal radial/mesh dimension; expected cell F4:N".into());
    }
    for required in ['f', 'd', 'u', 's', 'm', 'c', 'e', 't'] {
        if !dimensions.contains_key(&required) {
            return Err(format!(
                "MCNP mctal tally is missing its {required} dimension"
            ));
        }
    }
    for name in ['d', 'u', 's', 'c', 't'] {
        let dimension = &dimensions[&name];
        if dimension.count > 1 || dimension.suffix.is_some() {
            return Err(format!(
                "unsupported MCNP mctal {name} dimension; expected a singleton without total/cumulative bins"
            ));
        }
    }
    let multiplier = &dimensions[&'m'];
    if multiplier.count != 0 || multiplier.suffix.is_some() {
        return Err("unsupported MCNP mctal multiplier dimension; expected m 0".into());
    }
    let spatial = &dimensions[&'f'];
    if spatial.count == 0 || spatial.suffix.is_some() || spatial.values.len() != spatial.count {
        return Err("MCNP mctal F dimension must contain one or more explicit cell IDs".into());
    }
    let mut cell_ids = Vec::with_capacity(spatial.count);
    for value in &spatial.values {
        if *value <= 0.0 || value.fract() != 0.0 || *value > u64::MAX as f64 {
            return Err("MCNP mctal F dimension contains a non-integral cell ID".into());
        }
        cell_ids.push(*value as u64);
    }
    let mut unique_ids = cell_ids.clone();
    unique_ids.sort_unstable();
    unique_ids.dedup();
    if unique_ids.len() != cell_ids.len() {
        return Err("MCNP mctal F dimension contains duplicate cell IDs".into());
    }

    let energy = &dimensions[&'e'];
    if energy.suffix == Some('c') {
        return Err("unsupported MCNP mctal cumulative energy bins".into());
    }
    let has_total = energy.suffix == Some('t');
    let group_count = if has_total {
        energy
            .count
            .checked_sub(1)
            .ok_or("MCNP mctal total-only E dimension has no energy groups")?
    } else {
        energy.count
    };
    if group_count == 0 || energy.values.len() != group_count {
        return Err(format!(
            "MCNP mctal E dimension declares {group_count} groups but provides {} upper boundaries",
            energy.values.len()
        ));
    }
    if energy.values.iter().any(|value| *value <= 0.0)
        || energy.values.windows(2).any(|pair| pair[1] <= pair[0])
    {
        return Err("MCNP mctal energy upper boundaries must be positive and increasing".into());
    }
    let mut boundaries_eV = Vec::with_capacity(group_count + 1);
    boundaries_eV.push(0.0);
    boundaries_eV.extend(energy.values.iter().map(|value| value * 1e6));
    let (boundaries_eV, energy_floor) = apply_energy_floor(boundaries_eV, energy_floor_eV)?;

    let vals_line = block
        .get(cursor)
        .ok_or("truncated MCNP mctal before vals")?
        .trim_start();
    if !vals_line.starts_with("vals") {
        return Err("MCNP mctal tally has no vals record".into());
    }
    if vals_line != "vals" {
        if vals_line.starts_with("vals pert") {
            return Err("unsupported MCNP mctal perturbation values".into());
        }
        return Err(format!("unsupported MCNP mctal vals record '{vals_line}'"));
    }
    cursor += 1;
    let mut values = Vec::new();
    while cursor < block.len() {
        let line = block[cursor].trim_start();
        if line.starts_with("tfc") || line.starts_with("kcode") || line.starts_with("tally") {
            break;
        }
        if line.starts_with("vals") {
            return Err("unsupported MCNP mctal perturbation or duplicate vals record".into());
        }
        for token in line.split_whitespace() {
            values.push(parse_mcnp_float(token, "value/error")?);
        }
        cursor += 1;
    }
    let energy_bins = group_count + usize::from(has_total);
    let expected_values = spatial
        .count
        .checked_mul(energy_bins)
        .and_then(|count| count.checked_mul(2))
        .ok_or("MCNP mctal dimensions overflow")?;
    if values.len() != expected_values {
        return Err(format!(
            "truncated or overlong MCNP mctal vals: {} numbers, expected {expected_values}",
            values.len()
        ));
    }

    let mut cells = Vec::with_capacity(spatial.count);
    let mut total_check: Option<f64> = None;
    for (cell, id) in cell_ids.into_iter().enumerate() {
        let mut flux_per_group = Vec::with_capacity(group_count);
        let mut relative_error = Vec::with_capacity(group_count);
        for group in 0..group_count {
            let pair = (cell * energy_bins + group) * 2;
            let value = values[pair];
            let error = values[pair + 1];
            if value < 0.0 || error < 0.0 {
                return Err(
                    "MCNP mctal flux values and relative errors must be nonnegative".into(),
                );
            }
            flux_per_group.push(value * source_rate);
            relative_error.push(error);
        }
        if has_total {
            let pair = (cell * energy_bins + group_count) * 2;
            let printed = values[pair] * source_rate;
            let printed_error = values[pair + 1];
            if printed < 0.0 || printed_error < 0.0 {
                return Err("MCNP mctal Total and relative error must be nonnegative".into());
            }
            let difference = relative_difference(printed, compensated(&flux_per_group));
            if difference > 1e-12 {
                return Err(format!(
                    "MCNP mctal Total for cell {id} differs from parsed energy-bin sum by {difference}"
                ));
            }
            total_check = Some(total_check.unwrap_or(0.0).max(difference));
        }
        cells.push(FluxCell {
            record: String::new(),
            ordinal: 0,
            id: id.to_string(),
            index: None,
            bounds_cm: None,
            volume_cm3: None,
            flux_per_group,
            relative_error: Some(relative_error),
            flux_total: 0.0,
        });
    }
    Ok(MctalParsed {
        boundaries_eV,
        energy_floor,
        cells,
        total_check,
    })
}

/// Imports one tally of an MCNP MCTAL file into a canonical flux file, returning the import
/// summary.
pub fn import_mctal(
    source_path: impl AsRef<Path>,
    output_path: impl AsRef<Path>,
    tally_id: u64,
    source_rate: f64,
    energy_floor_eV: Option<f64>,
) -> Result<ImportSummary, String> {
    require_source_rate(source_rate)?;
    let source_path = source_path.as_ref();
    let output_path = output_path.as_ref();
    let snapshot = hash_snapshot(source_path)?;
    let text = std::fs::read_to_string(source_path)
        .map_err(|error| format!("cannot read MCNP mctal {}: {error}", source_path.display()))?;
    let lines: Vec<&str> = text.lines().collect();
    let block = selected_mcnp_block(&lines, "tally", tally_id)?;
    let parsed = parse_mctal_block(block, tally_id, source_rate, energy_floor_eV)?;
    ensure_unchanged(source_path, &snapshot)?;

    let groups = parsed.boundaries_eV.len() - 1;
    let cell_count = parsed.cells.len() as u64;
    let header = FluxHeader {
        record: "header".into(),
        schema: FLUX_SCHEMA.into(),
        source: FluxSource {
            format: "mcnp-mctal-f4-n".into(),
            path: source_path.display().to_string(),
            sha256: snapshot.sha256.clone(),
            selector: BTreeMap::from([("tally_id".into(), serde_json::json!(tally_id))]),
            normalization: BTreeMap::from([
                ("source_rate_per_s".into(), serde_json::json!(source_rate)),
                ("source_units".into(), serde_json::json!("particle^-1")),
            ]),
            auxiliary_inputs: Vec::new(),
            metadata: BTreeMap::from([(
                "source_total_bin".into(),
                serde_json::json!(parsed.total_check.is_some()),
            )]),
        },
        energy_boundaries_eV: parsed.boundaries_eV,
        flux_units: FLUX_UNITS.into(),
        cell_count,
        geometry: None,
        energy_floor: parsed.energy_floor,
    };
    let footer = atomic_output(output_path, |output| {
        let mut writer = CanonicalWriter::new(output, header)?;
        for cell in parsed.cells {
            writer.write_cell(cell)?;
        }
        writer.finish(parsed.total_check)
    })?;
    Ok(ImportSummary {
        output: output_path.display().to_string(),
        sha256: sha256_file(output_path)?,
        source_sha256: snapshot.sha256,
        cells: cell_count,
        groups,
        flux_sum_over_cells: footer.flux_sum_over_cells,
    })
}
