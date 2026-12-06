//! OpenMC statepoint mesh-tally importer.

use super::*;
use hdf5_pure::{
    AttrValue, ChunkCacheConfig, File as Hdf5File, FileAccessProperties, MetadataCacheConfig,
};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

pub(super) fn hdf5_context<T>(
    result: Result<T, hdf5_pure::Error>,
    context: &str,
) -> Result<T, String> {
    result.map_err(|error| format!("OpenMC statepoint {context}: {error}"))
}

pub(super) fn hdf5_i64(file: &Hdf5File, path: &str) -> Result<Vec<i64>, String> {
    let dataset = hdf5_context(file.dataset(path), &format!("dataset '{path}'"))?;
    hdf5_context(dataset.read_i64(), &format!("reading '{path}'"))
}

pub(super) fn hdf5_i64_scalar(file: &Hdf5File, path: &str) -> Result<i64, String> {
    let values = hdf5_i64(file, path)?;
    if values.len() != 1 {
        return Err(format!(
            "OpenMC statepoint dataset '{path}' must be scalar, found {} values",
            values.len()
        ));
    }
    Ok(values[0])
}

pub(super) fn hdf5_f64(file: &Hdf5File, path: &str) -> Result<Vec<f64>, String> {
    let dataset = hdf5_context(file.dataset(path), &format!("dataset '{path}'"))?;
    hdf5_context(dataset.read_f64(), &format!("reading '{path}'"))
}

pub(super) fn clean_hdf5_string(value: String) -> String {
    value.trim_matches('\0').trim().to_owned()
}

pub(super) fn hdf5_strings(file: &Hdf5File, path: &str) -> Result<Vec<String>, String> {
    let dataset = hdf5_context(file.dataset(path), &format!("dataset '{path}'"))?;
    let values = hdf5_context(dataset.read_string(), &format!("reading '{path}'"))?;
    Ok(values.into_iter().map(clean_hdf5_string).collect())
}

pub(super) fn hdf5_string(file: &Hdf5File, path: &str) -> Result<String, String> {
    let values = hdf5_strings(file, path)?;
    if values.len() != 1 {
        return Err(format!(
            "OpenMC statepoint dataset '{path}' must contain one string, found {}",
            values.len()
        ));
    }
    Ok(values.into_iter().next().expect("length checked"))
}

pub(super) fn required_attr_string<'a>(
    attrs: &'a std::collections::HashMap<String, AttrValue>,
    name: &str,
) -> Result<&'a str, String> {
    attrs
        .get(name)
        .and_then(AttrValue::as_str)
        .map(|value| value.trim_matches('\0').trim())
        .ok_or_else(|| format!("OpenMC statepoint has no string '{name}' attribute"))
}

pub(super) fn required_attr_i64(
    attrs: &std::collections::HashMap<String, AttrValue>,
    name: &str,
) -> Result<i64, String> {
    attrs
        .get(name)
        .and_then(AttrValue::as_i64)
        .ok_or_else(|| format!("OpenMC statepoint has no integer '{name}' attribute"))
}

pub(super) fn openmc_mesh_geometry(
    file: &Hdf5File,
    mesh_id: i64,
) -> Result<(FluxGeometry, Vec<f64>), String> {
    let base = format!("tallies/meshes/mesh {mesh_id}");
    let group = hdf5_context(file.group(&base), &format!("mesh group '{base}'"))?;
    let attrs = hdf5_context(group.attrs(), &format!("attributes for '{base}'"))?;
    if let Some(id) = attrs.get("id").and_then(AttrValue::as_i64) {
        if id != mesh_id {
            return Err(format!(
                "OpenMC mesh group {mesh_id} declares mismatched ID {id}"
            ));
        }
    }
    let kind = hdf5_string(file, &format!("{base}/type"))?;
    if !matches!(kind.as_str(), "regular" | "rectilinear") {
        return Err(format!(
            "unsupported OpenMC mesh type '{kind}'; expected 3D regular or rectilinear Cartesian mesh"
        ));
    }
    let raw_dimension = hdf5_i64(file, &format!("{base}/dimension"))?;
    if raw_dimension.len() != 3 || raw_dimension.iter().any(|value| *value <= 0) {
        return Err(format!(
            "unsupported OpenMC {kind} mesh dimension {raw_dimension:?}; expected three positive dimensions"
        ));
    }
    let dimension = [
        usize::try_from(raw_dimension[0]).map_err(|_| "OpenMC mesh dimension overflows usize")?,
        usize::try_from(raw_dimension[1]).map_err(|_| "OpenMC mesh dimension overflows usize")?,
        usize::try_from(raw_dimension[2]).map_err(|_| "OpenMC mesh dimension overflows usize")?,
    ];
    // A few bytes of HDF5 declare the dimensions; bound them before anything is sized by them.
    let cell_count = checked_cell_count(&dimension, "OpenMC mesh")?;

    let axis_boundaries_cm = if kind == "rectilinear" {
        let grids = [
            hdf5_f64(file, &format!("{base}/x_grid"))?,
            hdf5_f64(file, &format!("{base}/y_grid"))?,
            hdf5_f64(file, &format!("{base}/z_grid"))?,
        ];
        for axis in 0..3 {
            if grids[axis].len() != dimension[axis] + 1 {
                return Err(format!(
                    "OpenMC rectilinear mesh axis {axis} has {} boundaries; expected {}",
                    grids[axis].len(),
                    dimension[axis] + 1
                ));
            }
            validate_spatial_boundaries(&grids[axis], &format!("mesh axis {axis}"))?;
        }
        grids
    } else {
        let lower = hdf5_f64(file, &format!("{base}/lower_left"))?;
        let upper = hdf5_f64(file, &format!("{base}/upper_right"))?;
        let width = hdf5_f64(file, &format!("{base}/width"))?;
        if lower.len() != 3 || upper.len() != 3 || width.len() != 3 {
            return Err("OpenMC regular mesh coordinates must be three-dimensional".into());
        }
        let mut grids = [Vec::new(), Vec::new(), Vec::new()];
        for axis in 0..3 {
            if !lower[axis].is_finite()
                || !upper[axis].is_finite()
                || !width[axis].is_finite()
                || width[axis] <= 0.0
                || upper[axis] <= lower[axis]
            {
                return Err("OpenMC regular mesh coordinates and widths are invalid".into());
            }
            let calculated_upper = (dimension[axis] as f64).mul_add(width[axis], lower[axis]);
            if relative_difference(calculated_upper, upper[axis]) > 1e-12 {
                return Err(format!(
                    "OpenMC regular mesh axis {axis} width/dimension does not close its upper-right coordinate"
                ));
            }
            grids[axis] = (0..=dimension[axis])
                .map(|index| (index as f64).mul_add(width[axis], lower[axis]))
                .collect();
            grids[axis][dimension[axis]] = upper[axis];
        }
        grids
    };

    let mut volumes = Vec::with_capacity(cell_count.min(1 << 20));
    for k in 0..dimension[2] {
        for j in 0..dimension[1] {
            for i in 0..dimension[0] {
                volumes.push(
                    (axis_boundaries_cm[0][i + 1] - axis_boundaries_cm[0][i])
                        * (axis_boundaries_cm[1][j + 1] - axis_boundaries_cm[1][j])
                        * (axis_boundaries_cm[2][k + 1] - axis_boundaries_cm[2][k]),
                );
            }
        }
    }
    Ok((
        FluxGeometry {
            kind,
            dimension,
            axis_boundaries_cm,
        },
        volumes,
    ))
}

pub(super) fn openmc_result_pair(
    sum: f64,
    sum_sq: f64,
    realizations: u64,
    scale: f64,
) -> Result<(f64, Option<f64>), String> {
    if !sum.is_finite() || !sum_sq.is_finite() || sum < 0.0 || sum_sq < 0.0 {
        return Err("OpenMC tally contains a nonfinite or negative sum/sum-of-squares".into());
    }
    let n = realizations as f64;
    let mean = sum / n;
    let flux = mean * scale;
    if !flux.is_finite() || flux < 0.0 {
        return Err("OpenMC tally normalization produced invalid physical flux".into());
    }
    if realizations < 2 {
        return Ok((flux, None));
    }
    let variance_numerator = sum_sq / n - mean * mean;
    let tolerance = 64.0 * f64::EPSILON * (sum_sq / n).abs().max((mean * mean).abs());
    if variance_numerator < -tolerance {
        return Err(format!(
            "OpenMC tally sum-of-squares gives negative variance {variance_numerator}"
        ));
    }
    let standard_deviation = (variance_numerator.max(0.0) / (n - 1.0)).sqrt();
    let relative_error = if mean == 0.0 {
        0.0
    } else {
        standard_deviation / mean.abs()
    };
    if !relative_error.is_finite() || relative_error < 0.0 {
        return Err("OpenMC tally produced an invalid relative error".into());
    }
    Ok((flux, Some(relative_error)))
}

pub(super) fn openmc_cell(
    ordinal: usize,
    geometry: &FluxGeometry,
    volume: f64,
    flux_per_group: Vec<f64>,
    relative_error: Option<Vec<f64>>,
) -> FluxCell {
    let nx = geometry.dimension[0];
    let ny = geometry.dimension[1];
    let i = ordinal % nx;
    let j = (ordinal / nx) % ny;
    let k = ordinal / (nx * ny);
    FluxCell {
        record: String::new(),
        ordinal: 0,
        id: format!("{},{},{}", i + 1, j + 1, k + 1),
        index: Some([i + 1, j + 1, k + 1]),
        bounds_cm: Some([
            [
                geometry.axis_boundaries_cm[0][i],
                geometry.axis_boundaries_cm[0][i + 1],
            ],
            [
                geometry.axis_boundaries_cm[1][j],
                geometry.axis_boundaries_cm[1][j + 1],
            ],
            [
                geometry.axis_boundaries_cm[2][k],
                geometry.axis_boundaries_cm[2][k + 1],
            ],
        ]),
        volume_cm3: Some(volume),
        flux_per_group,
        relative_error,
        flux_total: 0.0,
    }
}

/// Imports one tally of an OpenMC HDF5 file into a canonical flux file, returning the import
/// summary.
pub fn import_openmc(
    source_path: impl AsRef<Path>,
    output_path: impl AsRef<Path>,
    tally_id: i64,
    source_rate: f64,
    energy_floor_eV: Option<f64>,
    window_rows: usize,
) -> Result<ImportSummary, String> {
    require_source_rate(source_rate)?;
    if tally_id <= 0 {
        return Err("OpenMC tally ID must be positive".into());
    }
    if window_rows == 0 {
        return Err("OpenMC HDF5 row window must be positive".into());
    }
    let source_path = source_path.as_ref();
    let output_path = output_path.as_ref();
    let snapshot = hash_snapshot(source_path)?;
    let access = FileAccessProperties::new()
        .with_metadata_cache(
            MetadataCacheConfig::new(8 * 1024 * 1024).with_max_entry_bytes(64 * 1024),
        )
        .with_chunk_cache(ChunkCacheConfig::from_h5p_cache(32, 2 * 1024 * 1024));
    let file = hdf5_context(
        Hdf5File::open_streaming_with_options(source_path, access),
        &format!("opening '{}'", source_path.display()),
    )?;
    let root_attrs = hdf5_context(file.root().attrs(), "reading root attributes")?;
    let filetype = required_attr_string(&root_attrs, "filetype")?;
    if filetype != "statepoint" {
        return Err(format!(
            "unsupported OpenMC HDF5 filetype '{filetype}'; expected statepoint"
        ));
    }
    let version = root_attrs
        .get("version")
        .and_then(AttrValue::to_i64s)
        .ok_or("OpenMC statepoint has no integer version attribute")?;
    if version.len() != 2 || version[0] != 18 {
        return Err(format!(
            "unsupported OpenMC statepoint format version {version:?}; expected major version 18"
        ));
    }
    if required_attr_i64(&root_attrs, "tallies_present")? != 1 {
        return Err("OpenMC statepoint declares that no tallies are present".into());
    }

    let tally_base = format!("tallies/tally {tally_id}");
    let tally_group = hdf5_context(
        file.group(&tally_base),
        &format!("selected tally group '{tally_base}'"),
    )?;
    let tally_attrs = hdf5_context(
        tally_group.attrs(),
        &format!("attributes for '{tally_base}'"),
    )?;
    if tally_attrs
        .get("internal")
        .and_then(AttrValue::as_i64)
        .is_some_and(|value| value != 0)
    {
        return Err(format!(
            "unsupported OpenMC tally {tally_id}: internal tally has no user flux result"
        ));
    }
    let tally_datasets = hdf5_context(
        tally_group.datasets(),
        &format!("dataset list for '{tally_base}'"),
    )?;
    if tally_datasets.iter().any(|name| name == "derivative") {
        return Err(format!(
            "unsupported OpenMC tally {tally_id}: derivatives are not flux interchange inputs"
        ));
    }
    let scores = hdf5_strings(&file, &format!("{tally_base}/score_bins"))?;
    if scores != ["flux"] {
        return Err(format!(
            "unsupported OpenMC tally {tally_id} scores {scores:?}; expected exactly ['flux']"
        ));
    }
    let nuclides = hdf5_strings(&file, &format!("{tally_base}/nuclides"))?;
    if nuclides != ["total"] {
        return Err(format!(
            "unsupported OpenMC tally {tally_id} nuclides {nuclides:?}; expected exactly ['total']"
        ));
    }
    if hdf5_i64_scalar(&file, &format!("{tally_base}/n_score_bins"))? != 1 {
        return Err(format!(
            "unsupported OpenMC tally {tally_id}: expected one score bin"
        ));
    }
    let estimator = hdf5_string(&file, &format!("{tally_base}/estimator"))?;
    if estimator != "tracklength" {
        return Err(format!(
            "unsupported OpenMC flux estimator '{estimator}'; expected tracklength"
        ));
    }
    let realizations_raw = hdf5_i64_scalar(&file, &format!("{tally_base}/n_realizations"))?;
    let realizations = u64::try_from(realizations_raw)
        .ok()
        .filter(|value| *value > 0)
        .ok_or("OpenMC tally n_realizations must be positive")?;
    let n_filters = hdf5_i64_scalar(&file, &format!("{tally_base}/n_filters"))?;
    if n_filters != 2 && n_filters != 3 {
        return Err(format!(
            "unsupported OpenMC tally {tally_id}: expected MeshFilter and EnergyFilter, optionally with a single-bin ParticleFilter"
        ));
    }
    let filter_ids = hdf5_i64(&file, &format!("{tally_base}/filters"))?;
    let unique_filter_ids: HashSet<i64> = filter_ids.iter().copied().collect();
    if filter_ids.len() != n_filters as usize || unique_filter_ids.len() != filter_ids.len() {
        return Err(format!(
            "unsupported OpenMC tally {tally_id} filter IDs {filter_ids:?}; expected {n_filters} distinct filters"
        ));
    }
    let mut filter_types = Vec::with_capacity(filter_ids.len());
    for id in &filter_ids {
        let base = format!("tallies/filters/filter {id}");
        let filter_group = hdf5_context(file.group(&base), &format!("filter group '{base}'"))?;
        let datasets = hdf5_context(
            filter_group.datasets(),
            &format!("dataset list for '{base}'"),
        )?;
        if datasets
            .iter()
            .any(|name| matches!(name.as_str(), "translation" | "rotation"))
        {
            return Err(format!(
                "unsupported OpenMC filter {id}: translated or rotated mesh filters have no canonical Cartesian bounds"
            ));
        }
        filter_types.push(hdf5_string(&file, &format!("{base}/type"))?);
    }
    let mesh_count = filter_types.iter().filter(|value| *value == "mesh").count();
    let energy_count = filter_types
        .iter()
        .filter(|value| *value == "energy")
        .count();
    let particle_count = filter_types
        .iter()
        .filter(|value| *value == "particle")
        .count();
    if mesh_count != 1
        || energy_count != 1
        || particle_count != filter_types.len() - 2
        || particle_count > 1
    {
        return Err(format!(
            "unsupported OpenMC tally {tally_id} filters {filter_types:?}: expected exactly MeshFilter and EnergyFilter, plus at most one ParticleFilter"
        ));
    }
    let mesh_position = filter_types
        .iter()
        .position(|value| value == "mesh")
        .expect("validated filter types");
    let energy_position = filter_types
        .iter()
        .position(|value| value == "energy")
        .expect("validated filter types");
    let mesh_filter_id = filter_ids[mesh_position];
    let energy_filter_id = filter_ids[energy_position];
    // The ParticleFilter, when present, records which particle type the tally scored.
    // It is required to carry exactly one bin: a multi-particle tally would mix flux
    // from different particle types into one row, which this importer cannot attribute.
    // An absent ParticleFilter is legacy behaviour, accepted only for neutron flux (the
    // solver default), so that pre-existing neutron statepoints import byte-identically.
    let particle_label: Option<String> = match filter_types
        .iter()
        .position(|value| value == "particle")
    {
        Some(position) => {
            let particle_filter_id = filter_ids[position];
            let base = format!("tallies/filters/filter {particle_filter_id}");
            if hdf5_i64_scalar(&file, &format!("{base}/n_bins"))? != 1 {
                return Err(format!(
                    "unsupported OpenMC ParticleFilter {particle_filter_id}: expected exactly one particle bin"
                ));
            }
            let bins = hdf5_strings(&file, &format!("{base}/bins"))?;
            if bins.len() != 1 {
                return Err(format!(
                    "unsupported OpenMC ParticleFilter {particle_filter_id}: expected exactly one particle bin"
                ));
            }
            let particle = bins[0].clone();
            if particle != "neutron" && particle != "photon" {
                return Err(format!(
                    "unsupported OpenMC ParticleFilter {particle_filter_id} particle '{particle}'; expected neutron or photon"
                ));
            }
            Some(particle)
        }
        None => None,
    };
    let mesh_filter_base = format!("tallies/filters/filter {mesh_filter_id}");
    let energy_filter_base = format!("tallies/filters/filter {energy_filter_id}");
    let mesh_ids = hdf5_i64(&file, &format!("{mesh_filter_base}/bins"))?;
    if mesh_ids.len() != 1 || mesh_ids[0] <= 0 {
        return Err(format!(
            "OpenMC MeshFilter {mesh_filter_id} must reference exactly one mesh ID"
        ));
    }
    let mesh_id = mesh_ids[0];
    let (geometry, volumes) = openmc_mesh_geometry(&file, mesh_id)?;
    let cell_count = geometry.dimension.iter().product::<usize>();
    if hdf5_i64_scalar(&file, &format!("{mesh_filter_base}/n_bins"))? != cell_count as i64 {
        return Err(format!(
            "OpenMC MeshFilter {mesh_filter_id} bin count does not match its mesh dimensions"
        ));
    }
    let source_boundaries = hdf5_f64(&file, &format!("{energy_filter_base}/bins"))?;
    let (boundaries_eV, energy_floor) = apply_energy_floor(source_boundaries, energy_floor_eV)?;
    let group_count = boundaries_eV.len() - 1;
    if hdf5_i64_scalar(&file, &format!("{energy_filter_base}/n_bins"))? != group_count as i64 {
        return Err(format!(
            "OpenMC EnergyFilter {energy_filter_id} bin count does not match its boundaries"
        ));
    }
    if mesh_position < energy_position && group_count > window_rows {
        return Err(format!(
            "OpenMC HDF5 row window {window_rows} is smaller than the {group_count}-group cell row; increase --window-rows"
        ));
    }

    let results = hdf5_context(
        file.dataset(&format!("{tally_base}/results")),
        "opening selected tally results",
    )?;
    let shape = hdf5_context(results.shape(), "reading selected tally results shape")?;
    let expected_rows = cell_count
        .checked_mul(group_count)
        .ok_or("OpenMC tally dimensions overflow")?;
    if shape != [expected_rows as u64, 1, 2] {
        return Err(format!(
            "unsupported OpenMC tally results shape {shape:?}; expected [{expected_rows}, 1, 2]"
        ));
    }
    ensure_unchanged(source_path, &snapshot)?;

    let mut metadata = BTreeMap::from([
        (
            "statepoint_format".into(),
            serde_json::json!({"major": version[0], "minor": version[1]}),
        ),
        ("mesh_id".into(), serde_json::json!(mesh_id)),
        (
            "filter_order".into(),
            serde_json::json!(filter_types.clone()),
        ),
        ("hdf5_window_rows".into(), serde_json::json!(window_rows)),
    ]);
    if let Some(openmc_version) = root_attrs
        .get("openmc_version")
        .and_then(AttrValue::to_i64s)
    {
        metadata.insert("openmc_version".into(), serde_json::json!(openmc_version));
    }
    // Only a non-neutron ParticleFilter adds a new metadata key: a neutron tally, whether
    // it carries an explicit ParticleFilter or (the legacy, still-accepted case) none at
    // all, keeps producing the same metadata shape it always has. Neutron-flux output
    // bytes for the unlabelled legacy case are therefore unchanged by this import path.
    let is_photon = particle_label.as_deref() == Some("photon");
    if is_photon {
        metadata.insert("particle".into(), serde_json::json!("photon"));
    }
    let flux_units = if is_photon {
        PARTICLE_FLUX_UNITS
    } else {
        FLUX_UNITS
    };
    let header = FluxHeader {
        record: "header".into(),
        schema: FLUX_SCHEMA.into(),
        source: FluxSource {
            format: "openmc-statepoint-18".into(),
            path: source_path.display().to_string(),
            sha256: snapshot.sha256.clone(),
            selector: BTreeMap::from([
                ("tally_id".into(), serde_json::json!(tally_id)),
                ("mesh_filter_id".into(), serde_json::json!(mesh_filter_id)),
                (
                    "energy_filter_id".into(),
                    serde_json::json!(energy_filter_id),
                ),
            ]),
            normalization: BTreeMap::from([
                ("source_rate_per_s".into(), serde_json::json!(source_rate)),
                (
                    "operation".into(),
                    serde_json::json!("sum / n_realizations * source_rate / cell_volume"),
                ),
            ]),
            auxiliary_inputs: Vec::new(),
            metadata,
        },
        energy_boundaries_eV: boundaries_eV,
        flux_units: flux_units.into(),
        cell_count: cell_count as u64,
        geometry: Some(geometry.clone()),
        energy_floor,
    };

    let footer = atomic_output(output_path, |output| {
        let mut writer = CanonicalWriter::new(output, header)?;
        if mesh_position < energy_position {
            let chunk_cells = (window_rows / group_count).max(1);
            for start_cell in (0..cell_count).step_by(chunk_cells) {
                let count = chunk_cells.min(cell_count - start_cell);
                let start_row = start_cell * group_count;
                let row_count = count * group_count;
                let values = hdf5_context(
                    results.read_f64_rows(start_row as u64, row_count as u64),
                    "reading bounded mesh-major tally result rows",
                )?;
                if values.len() != row_count * 2 {
                    return Err("OpenMC bounded result read returned the wrong value count".into());
                }
                for local_cell in 0..count {
                    let ordinal = start_cell + local_cell;
                    let mut flux_per_group = Vec::with_capacity(group_count);
                    let mut errors = Vec::with_capacity(group_count);
                    for group in 0..group_count {
                        let pair = (local_cell * group_count + group) * 2;
                        let (flux, error) = openmc_result_pair(
                            values[pair],
                            values[pair + 1],
                            realizations,
                            source_rate / volumes[ordinal],
                        )?;
                        flux_per_group.push(flux);
                        if let Some(error) = error {
                            errors.push(error);
                        }
                    }
                    let relative_error = (realizations >= 2).then_some(errors);
                    writer.write_cell(openmc_cell(
                        ordinal,
                        &geometry,
                        volumes[ordinal],
                        flux_per_group,
                        relative_error,
                    ))?;
                }
            }
        } else {
            let chunk_cells = window_rows.min(cell_count);
            for start_cell in (0..cell_count).step_by(chunk_cells) {
                let count = chunk_cells.min(cell_count - start_cell);
                let mut chunk_flux = vec![vec![0.0; group_count]; count];
                let mut chunk_errors =
                    (realizations >= 2).then(|| vec![vec![0.0; group_count]; count]);
                for group in 0..group_count {
                    let start_row = group * cell_count + start_cell;
                    let values = hdf5_context(
                        results.read_f64_rows(start_row as u64, count as u64),
                        "reading bounded energy-major tally result rows",
                    )?;
                    if values.len() != count * 2 {
                        return Err(
                            "OpenMC bounded result read returned the wrong value count".into()
                        );
                    }
                    for local_cell in 0..count {
                        let ordinal = start_cell + local_cell;
                        let pair = local_cell * 2;
                        let (flux, error) = openmc_result_pair(
                            values[pair],
                            values[pair + 1],
                            realizations,
                            source_rate / volumes[ordinal],
                        )?;
                        chunk_flux[local_cell][group] = flux;
                        if let (Some(errors), Some(error)) = (&mut chunk_errors, error) {
                            errors[local_cell][group] = error;
                        }
                    }
                }
                for local_cell in 0..count {
                    let ordinal = start_cell + local_cell;
                    writer.write_cell(openmc_cell(
                        ordinal,
                        &geometry,
                        volumes[ordinal],
                        std::mem::take(&mut chunk_flux[local_cell]),
                        chunk_errors
                            .as_mut()
                            .map(|errors| std::mem::take(&mut errors[local_cell])),
                    ))?;
                }
            }
        }
        writer.finish(None)
    })?;
    ensure_unchanged(source_path, &snapshot)?;
    Ok(ImportSummary {
        output: output_path.display().to_string(),
        sha256: sha256_file(output_path)?,
        source_sha256: snapshot.sha256,
        cells: cell_count as u64,
        groups: group_count,
        flux_sum_over_cells: footer.flux_sum_over_cells,
    })
}
