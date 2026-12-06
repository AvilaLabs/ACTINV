//! MCNP `meshtal` mesh-tally importer.

use super::*;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug)]
pub(super) struct MeshtalParsed {
    pub(super) boundaries_eV: Vec<f64>,
    pub(super) energy_floor: Option<EnergyFloor>,
    pub(super) geometry: FluxGeometry,
    pub(super) cells: Vec<FluxCell>,
    pub(super) total_check: Option<f64>,
}

pub(super) fn parse_meshtal_block(
    block: &[&str],
    source_rate: f64,
    energy_floor_eV: Option<f64>,
) -> Result<MeshtalParsed, String> {
    let description = block
        .get(1..)
        .and_then(|rest| rest.iter().find(|line| !line.trim().is_empty()))
        .ok_or("MCNP meshtal tally has no particle description")?
        .trim()
        .to_ascii_lowercase();
    if !description.starts_with("neutron  mesh tally")
        && !description.starts_with("neutron mesh tally")
    {
        return Err(format!(
            "unsupported MCNP meshtal particle/type description '{description}'; expected neutron mesh tally"
        ));
    }
    if block.iter().any(|line| {
        let value = line.to_ascii_lowercase();
        value.contains("time bin") || value.contains("collision bin") || value.contains("user bin")
    }) {
        return Err("unsupported MCNP meshtal time/collision/user bin dimension".into());
    }
    if block.iter().any(|line| {
        let trimmed = line.trim_start();
        trimmed.starts_with("R direction:")
            || trimmed.starts_with("Theta direction")
            || trimmed.starts_with("origin at")
    }) {
        return Err(
            "unsupported MCNP meshtal cylindrical or spherical geometry; expected XYZ".into(),
        );
    }
    if block.iter().any(|line| {
        let value = line.to_ascii_lowercase();
        value.contains("dose response")
            || value.contains("response function")
            || value.contains("tally multiplier")
            || value.contains("matrix format")
            || value.contains("cuview")
            || value.contains("xdmf")
    }) {
        return Err("unsupported MCNP meshtal response, multiplier or non-COL format".into());
    }

    let boundary_line = |name: &str| -> Result<&str, String> {
        block
            .iter()
            .copied()
            .find(|line| line.trim_start().starts_with(name))
            .ok_or_else(|| format!("MCNP meshtal has no {name} boundary record"))
    };
    let x = parse_values_after_colon(boundary_line("X direction:")?, "X direction")?;
    let y = parse_values_after_colon(boundary_line("Y direction:")?, "Y direction")?;
    let z = parse_values_after_colon(boundary_line("Z direction:")?, "Z direction")?;
    validate_spatial_boundaries(&x, "X")?;
    validate_spatial_boundaries(&y, "Y")?;
    validate_spatial_boundaries(&z, "Z")?;
    let source_energy =
        parse_values_after_colon(boundary_line("Energy bin boundaries:")?, "energy boundary")?;
    if source_energy.windows(2).any(|pair| pair[1] <= pair[0])
        || source_energy.iter().any(|value| *value < 0.0)
    {
        return Err("MCNP meshtal energy boundaries must be nonnegative and increasing".into());
    }
    let energy_eV: Vec<f64> = source_energy.iter().map(|value| value * 1e6).collect();
    let (boundaries_eV, energy_floor) = apply_energy_floor(energy_eV, energy_floor_eV)?;

    let header_index = block
        .iter()
        .position(|line| line.contains("Result") && line.contains("Rel Error"))
        .ok_or("MCNP meshtal has no traditional column data header")?;
    let header_tokens: Vec<&str> = block[header_index].split_whitespace().collect();
    let valid_header = matches!(
        header_tokens.as_slice(),
        ["Energy", "X", "Y", "Z", "Result", "Rel", "Error"]
            | ["Energy", "X", "Y", "Z", "Result", "Rel", "Error", "Volume", "Rslt", "*", "Vol"]
    );
    if !valid_header {
        return Err(format!(
            "unsupported MCNP meshtal columns '{}'; expected energy-resolved rectangular COL flux",
            block[header_index].trim()
        ));
    }

    let dimension = [x.len() - 1, y.len() - 1, z.len() - 1];
    let cell_count = checked_cell_count(&dimension, "MCNP meshtal")?;
    let group_count = boundaries_eV.len() - 1;
    let data_lines: Vec<&str> = block[header_index + 1..]
        .iter()
        .copied()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let group_rows = cell_count
        .checked_mul(group_count)
        .ok_or("MCNP meshtal dimensions overflow")?;
    if data_lines.len() < group_rows {
        return Err(format!(
            "truncated MCNP meshtal: {} data rows, expected at least {group_rows}",
            data_lines.len()
        ));
    }

    let mut flux = vec![vec![0.0; group_count]; cell_count];
    let mut errors = vec![vec![0.0; group_count]; cell_count];
    for group in 0..group_count {
        for i in 0..dimension[0] {
            for j in 0..dimension[1] {
                for k in 0..dimension[2] {
                    let source_ordinal =
                        group * cell_count + (i * dimension[1] + j) * dimension[2] + k;
                    let tokens: Vec<&str> = data_lines[source_ordinal].split_whitespace().collect();
                    if tokens.len() != 6 && tokens.len() != 8 {
                        return Err(format!(
                            "malformed MCNP meshtal data row '{}'",
                            data_lines[source_ordinal]
                        ));
                    }
                    if tokens[0] == "Total" {
                        return Err(
                            "MCNP meshtal energy rows are truncated before Total rows".into()
                        );
                    }
                    let energy = parse_mcnp_float(tokens[0], "energy")?;
                    let expected_energy = source_energy[group + 1];
                    if relative_difference(energy, expected_energy) > 1e-9 {
                        return Err(format!(
                            "MCNP meshtal energy row {energy} does not match boundary {expected_energy}"
                        ));
                    }
                    let centers = [
                        parse_mcnp_float(tokens[1], "X center")?,
                        parse_mcnp_float(tokens[2], "Y center")?,
                        parse_mcnp_float(tokens[3], "Z center")?,
                    ];
                    let expected = [
                        (x[i] + x[i + 1]) / 2.0,
                        (y[j] + y[j + 1]) / 2.0,
                        (z[k] + z[k + 1]) / 2.0,
                    ];
                    if (0..3).any(|axis| relative_difference(centers[axis], expected[axis]) > 1e-9)
                    {
                        return Err(
                            "MCNP meshtal spatial rows are missing, duplicated or out of order"
                                .into(),
                        );
                    }
                    let value = parse_mcnp_float(tokens[4], "result")?;
                    let error = parse_mcnp_float(tokens[5], "relative error")?;
                    if value < 0.0 || error < 0.0 {
                        return Err(
                            "MCNP meshtal result and relative error must be nonnegative".into()
                        );
                    }
                    let canonical_ordinal = i + dimension[0] * (j + dimension[1] * k);
                    flux[canonical_ordinal][group] = value * source_rate;
                    errors[canonical_ordinal][group] = error;
                }
            }
        }
    }

    let total_lines = &data_lines[group_rows..];
    let mut total_check: Option<f64> = None;
    if !total_lines.is_empty() {
        if total_lines.len() != cell_count {
            return Err(format!(
                "MCNP meshtal has {} Total rows; expected {cell_count}",
                total_lines.len()
            ));
        }
        for i in 0..dimension[0] {
            for j in 0..dimension[1] {
                for k in 0..dimension[2] {
                    let source_ordinal = (i * dimension[1] + j) * dimension[2] + k;
                    let tokens: Vec<&str> =
                        total_lines[source_ordinal].split_whitespace().collect();
                    if (tokens.len() != 6 && tokens.len() != 8) || tokens[0] != "Total" {
                        return Err(format!(
                            "malformed MCNP meshtal Total row '{}'",
                            total_lines[source_ordinal]
                        ));
                    }
                    let centers = [
                        parse_mcnp_float(tokens[1], "X center")?,
                        parse_mcnp_float(tokens[2], "Y center")?,
                        parse_mcnp_float(tokens[3], "Z center")?,
                    ];
                    let expected = [
                        (x[i] + x[i + 1]) / 2.0,
                        (y[j] + y[j + 1]) / 2.0,
                        (z[k] + z[k + 1]) / 2.0,
                    ];
                    if (0..3).any(|axis| relative_difference(centers[axis], expected[axis]) > 1e-9)
                    {
                        return Err(
                            "MCNP meshtal Total rows are missing, duplicated or out of order"
                                .into(),
                        );
                    }
                    let printed = parse_mcnp_float(tokens[4], "Total result")? * source_rate;
                    let canonical_ordinal = i + dimension[0] * (j + dimension[1] * k);
                    let summed = compensated(&flux[canonical_ordinal]);
                    let difference = relative_difference(printed, summed);
                    if difference > 1e-12 {
                        return Err(format!(
                            "MCNP meshtal Total for cell ({},{},{}) differs from parsed energy-bin sum by {difference}",
                            i + 1,
                            j + 1,
                            k + 1
                        ));
                    }
                    total_check = Some(total_check.unwrap_or(0.0).max(difference));
                }
            }
        }
    }

    let mut cells = Vec::with_capacity(cell_count);
    for k in 0..dimension[2] {
        for j in 0..dimension[1] {
            for i in 0..dimension[0] {
                let ordinal = i + dimension[0] * (j + dimension[1] * k);
                let bounds = [[x[i], x[i + 1]], [y[j], y[j + 1]], [z[k], z[k + 1]]];
                let volume = (bounds[0][1] - bounds[0][0])
                    * (bounds[1][1] - bounds[1][0])
                    * (bounds[2][1] - bounds[2][0]);
                cells.push(FluxCell {
                    record: String::new(),
                    ordinal: 0,
                    id: format!("{},{},{}", i + 1, j + 1, k + 1),
                    index: Some([i + 1, j + 1, k + 1]),
                    bounds_cm: Some(bounds),
                    volume_cm3: Some(volume),
                    flux_per_group: std::mem::take(&mut flux[ordinal]),
                    relative_error: Some(std::mem::take(&mut errors[ordinal])),
                    flux_total: 0.0,
                });
            }
        }
    }
    Ok(MeshtalParsed {
        boundaries_eV,
        energy_floor,
        geometry: FluxGeometry {
            kind: "rectilinear".into(),
            dimension,
            axis_boundaries_cm: [x, y, z],
        },
        cells,
        total_check,
    })
}

/// Imports one mesh tally of an MCNP meshtal file into a canonical flux file, returning the import
/// summary.
pub fn import_meshtal(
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
    let text = std::fs::read_to_string(source_path).map_err(|error| {
        format!(
            "cannot read MCNP meshtal {}: {error}",
            source_path.display()
        )
    })?;
    let lines: Vec<&str> = text.lines().collect();
    let block = selected_mcnp_block(&lines, "Mesh Tally Number", tally_id)?;
    let parsed = parse_meshtal_block(block, source_rate, energy_floor_eV)?;
    ensure_unchanged(source_path, &snapshot)?;

    let groups = parsed.boundaries_eV.len() - 1;
    let cell_count = parsed.cells.len() as u64;
    let header = FluxHeader {
        record: "header".into(),
        schema: FLUX_SCHEMA.into(),
        source: FluxSource {
            format: "mcnp-meshtal-col".into(),
            path: source_path.display().to_string(),
            sha256: snapshot.sha256.clone(),
            selector: BTreeMap::from([("tally_id".into(), serde_json::json!(tally_id))]),
            normalization: BTreeMap::from([
                ("source_rate_per_s".into(), serde_json::json!(source_rate)),
                ("source_units".into(), serde_json::json!("particle^-1")),
            ]),
            auxiliary_inputs: Vec::new(),
            metadata: BTreeMap::from([(
                "source_total_rows".into(),
                serde_json::json!(parsed.total_check.is_some()),
            )]),
        },
        energy_boundaries_eV: parsed.boundaries_eV,
        flux_units: FLUX_UNITS.into(),
        cell_count,
        geometry: Some(parsed.geometry),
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
