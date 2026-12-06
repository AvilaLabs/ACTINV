//! Canonical `actinv-covariance-1` NPZ writer and strict reader.

use super::*;

fn zip_options() -> Result<zip::write::SimpleFileOptions, String> {
    use zip::{CompressionMethod, DateTime};
    let timestamp =
        DateTime::from_date_and_time(1980, 1, 1, 0, 0, 0).map_err(|error| error.to_string())?;
    Ok(zip::write::SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(6))
        .last_modified_time(timestamp)
        .unix_permissions(0o600))
}

/// Writes a covariance library to an `.npz` file after validating it.
pub fn write_npz(path: impl AsRef<Path>, library: &CovarianceLibrary) -> Result<(), String> {
    use zip::ZipWriter;
    library.validate()?;
    let path = path.as_ref();
    let temporary = temporary_sibling(path)?;
    let result = (|| {
        let file = std::fs::File::create(&temporary)
            .map_err(|error| format!("cannot create {}: {error}", temporary.display()))?;
        let mut archive = ZipWriter::new(file);
        let options = zip_options()?;
        archive
            .start_file("components.npy", options)
            .map_err(|error| error.to_string())?;
        write_npy_header(
            &mut archive,
            "<i8",
            &[library.components.len(), COMPONENT_COLUMNS],
        )?;
        for component in &library.components {
            let fields = [
                i64::try_from(component.target).map_err(|_| "target exceeds i64")?,
                i64::from(component.mt),
                i64::from(component.mt1),
                i64::from(component.lb),
                component.kind as i64,
                i64::try_from(component.row_grid).map_err(|_| "row grid exceeds i64")?,
                i64::try_from(component.column_grid).map_err(|_| "column grid exceeds i64")?,
                i64::try_from(component.value_offset).map_err(|_| "value offset exceeds i64")?,
                i64::try_from(component.value_len).map_err(|_| "value length exceeds i64")?,
            ];
            for value in fields {
                archive
                    .write_all(&value.to_le_bytes())
                    .map_err(|error| error.to_string())?;
            }
        }
        let mut offsets = Vec::with_capacity(library.grids.len() + 1);
        let mut grid_values: Vec<f64> = Vec::new();
        offsets.push(0usize);
        for grid in &library.grids {
            grid_values.extend(grid);
            offsets.push(grid_values.len());
        }
        archive
            .start_file("grid_offsets.npy", options)
            .map_err(|error| error.to_string())?;
        write_npy_header(&mut archive, "<i8", &[offsets.len()])?;
        for offset in offsets {
            archive
                .write_all(
                    &i64::try_from(offset)
                        .map_err(|_| "grid offset exceeds i64")?
                        .to_le_bytes(),
                )
                .map_err(|error| error.to_string())?;
        }
        archive
            .start_file("grid_values.npy", options)
            .map_err(|error| error.to_string())?;
        write_npy_header(&mut archive, "<f8", &[grid_values.len()])?;
        for value in grid_values {
            archive
                .write_all(&value.to_le_bytes())
                .map_err(|error| error.to_string())?;
        }
        archive
            .start_file("values.npy", options)
            .map_err(|error| error.to_string())?;
        write_npy_header(&mut archive, "<f8", &[library.values.len()])?;
        for value in &library.values {
            archive
                .write_all(&value.to_le_bytes())
                .map_err(|error| error.to_string())?;
        }
        let file = archive.finish().map_err(|error| error.to_string())?;
        file.sync_all()
            .map_err(|error| format!("cannot sync {}: {error}", temporary.display()))?;
        std::fs::rename(&temporary, path).map_err(|error| {
            format!(
                "cannot publish {} as {}: {error}",
                temporary.display(),
                path.display()
            )
        })
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

pub(super) fn validate_members<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
) -> Result<(), String> {
    let required = [
        "components.npy",
        "grid_offsets.npy",
        "grid_values.npy",
        "values.npy",
    ];
    let mut names = BTreeSet::new();
    for index in 0..archive.len() {
        let member = archive.by_index(index).map_err(|error| error.to_string())?;
        let name = member
            .name()
            .map_err(|error| format!("invalid covariance-sidecar member name: {error}"))?
            .into_owned();
        if member.size() >= MAX_ARRAY_BYTES {
            return Err(format!(
                "{} is {} bytes; one covariance array must be below {MAX_ARRAY_BYTES} bytes",
                name,
                member.size()
            ));
        }
        if !required.contains(&name.as_str()) {
            return Err(format!("unexpected covariance-sidecar member '{name}'"));
        }
        if !names.insert(name.clone()) {
            return Err(format!("duplicate covariance-sidecar member '{name}'"));
        }
    }
    for name in required {
        if !names.contains(name) {
            return Err(format!("covariance sidecar has no {name}"));
        }
    }
    Ok(())
}

fn read_i64_array<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    name: &str,
    dimensions: usize,
) -> Result<(Vec<i64>, Vec<usize>), String> {
    let member = archive.by_name(name).map_err(|error| error.to_string())?;
    let member_size = member.size();
    let mut reader = BufReader::with_capacity(64 * 1024, member);
    let header = read_npy_header(&mut reader)?;
    if header.dtype != NpyDtype::I64 || header.shape.len() != dimensions {
        return Err(format!(
            "{name} must have dtype <i8 and {dimensions} dimension(s), got {header:?}"
        ));
    }
    require_payload_size(&header, member_size, name)?;
    let mut values = Vec::new();
    values
        .try_reserve_exact(header.elements)
        .map_err(|error| format!("cannot allocate {} i64 values: {error}", header.elements))?;
    for _ in 0..header.elements {
        values.push(read_i64(&mut reader)?);
    }
    ensure_eof(&mut reader, name)?;
    Ok((values, header.shape))
}

fn read_f64_array<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    name: &str,
) -> Result<Vec<f64>, String> {
    let member = archive.by_name(name).map_err(|error| error.to_string())?;
    let mut reader = BufReader::with_capacity(64 * 1024, member);
    let header = read_npy_header(&mut reader)?;
    if header.dtype != NpyDtype::F64 || header.shape.len() != 1 {
        return Err(format!(
            "{name} must be a one-dimensional <f8 array, got {header:?}"
        ));
    }
    let values = read_f64_values(&mut reader, header.elements)?;
    ensure_eof(&mut reader, name)?;
    Ok(values)
}

/// Reads a covariance library from an `.npz` file, validating its members.
pub fn read_npz(path: impl AsRef<Path>) -> Result<CovarianceLibrary, String> {
    let file = std::fs::File::open(path.as_ref()).map_err(|error| error.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
    validate_members(&mut archive)?;
    let (raw_components, shape) = read_i64_array(&mut archive, "components.npy", 2)?;
    if shape[1] != COMPONENT_COLUMNS {
        return Err(format!(
            "components.npy must have {COMPONENT_COLUMNS} columns, got {}",
            shape[1]
        ));
    }
    let as_usize = |value: i64, label: &str| {
        usize::try_from(value).map_err(|_| format!("negative or oversized {label} {value}"))
    };
    let as_i32 = |value: i64, label: &str| {
        i32::try_from(value).map_err(|_| format!("oversized {label} {value}"))
    };
    let mut components = Vec::with_capacity(shape[0]);
    for fields in raw_components.as_chunks::<COMPONENT_COLUMNS>().0 {
        components.push(StoredComponent {
            target: as_usize(fields[0], "target")?,
            mt: as_i32(fields[1], "MT")?,
            mt1: as_i32(fields[2], "MT1")?,
            lb: as_i32(fields[3], "LB")?,
            kind: ComponentKind::parse(fields[4])?,
            row_grid: as_usize(fields[5], "row-grid index")?,
            column_grid: as_usize(fields[6], "column-grid index")?,
            value_offset: as_usize(fields[7], "value offset")?,
            value_len: as_usize(fields[8], "value length")?,
        });
    }
    let (raw_offsets, offset_shape) = read_i64_array(&mut archive, "grid_offsets.npy", 1)?;
    if offset_shape[0] == 0 {
        return Err("grid_offsets.npy is empty".into());
    }
    let offsets: Vec<usize> = raw_offsets
        .into_iter()
        .map(|value| as_usize(value, "grid offset"))
        .collect::<Result<_, _>>()?;
    let grid_values = read_f64_array(&mut archive, "grid_values.npy")?;
    if offsets[0] != 0
        || offsets.windows(2).any(|pair| pair[1] <= pair[0])
        || *offsets.last().expect("nonempty") != grid_values.len()
    {
        return Err("covariance grid offsets are inconsistent".into());
    }
    let grids = offsets
        .windows(2)
        .map(|pair| grid_values[pair[0]..pair[1]].to_vec())
        .collect();
    let values = read_f64_array(&mut archive, "values.npy")?;
    let library = CovarianceLibrary {
        components,
        grids,
        values,
    };
    library.validate()?;
    Ok(library)
}
