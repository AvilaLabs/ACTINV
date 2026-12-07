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

/// Options for `values.npy` stored uncompressed, so a subset read can seek straight to the blocks it needs.
fn stored_zip_options() -> Result<zip::write::SimpleFileOptions, String> {
    // A stored member takes no compression level.
    Ok(zip_options()?
        .compression_method(zip::CompressionMethod::Stored)
        .compression_level(None))
}

/// Writes a covariance library to an `.npz` file after validating it.
pub fn write_npz(path: impl AsRef<Path>, library: &CovarianceLibrary) -> Result<(), String> {
    write_npz_with(path, library, zip_options()?)
}

/// [`write_npz`] with `values.npy` stored uncompressed and every other member written as `write_npz` writes it. The
/// result reads back identically through every reader; [`read_npz_targets`] then seeks to the blocks it keeps
/// instead of inflating the whole array.
pub fn write_npz_stored_values(
    path: impl AsRef<Path>,
    library: &CovarianceLibrary,
) -> Result<(), String> {
    write_npz_with(path, library, stored_zip_options()?)
}

fn write_npz_with(
    path: impl AsRef<Path>,
    library: &CovarianceLibrary,
    values_options: zip::write::SimpleFileOptions,
) -> Result<(), String> {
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
            .start_file("values.npy", values_options)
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

/// Reads the component table of a validated archive.
fn read_components<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
) -> Result<Vec<StoredComponent>, String> {
    let (raw_components, shape) = read_i64_array(archive, "components.npy", 2)?;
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
    Ok(components)
}

/// Reads the energy grids of a validated archive.
fn read_grids<R: Read + Seek>(archive: &mut zip::ZipArchive<R>) -> Result<Vec<Vec<f64>>, String> {
    let (raw_offsets, offset_shape) = read_i64_array(archive, "grid_offsets.npy", 1)?;
    if offset_shape[0] == 0 {
        return Err("grid_offsets.npy is empty".into());
    }
    let offsets: Vec<usize> = raw_offsets
        .into_iter()
        .map(|value| {
            usize::try_from(value).map_err(|_| format!("negative or oversized grid offset {value}"))
        })
        .collect::<Result<_, _>>()?;
    let grid_values = read_f64_array(archive, "grid_values.npy")?;
    if offsets[0] != 0
        || offsets.windows(2).any(|pair| pair[1] <= pair[0])
        || *offsets.last().expect("nonempty") != grid_values.len()
    {
        return Err("covariance grid offsets are inconsistent".into());
    }
    Ok(offsets
        .windows(2)
        .map(|pair| grid_values[pair[0]..pair[1]].to_vec())
        .collect())
}

/// Reads a covariance library from an `.npz` file, validating its members.
pub fn read_npz(path: impl AsRef<Path>) -> Result<CovarianceLibrary, String> {
    let file = std::fs::File::open(path.as_ref()).map_err(|error| error.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
    validate_members(&mut archive)?;
    let components = read_components(&mut archive)?;
    let grids = read_grids(&mut archive)?;
    let values = read_f64_array(&mut archive, "values.npy")?;
    let library = CovarianceLibrary {
        components,
        grids,
        values,
    };
    library.validate()?;
    Ok(library)
}

/// Reads only the component table of an `.npz` file, validating its members and the table's own fields. The grids
/// and values are not read, so a caller that needs an inventory of the components pays for neither.
pub fn read_npz_components(path: impl AsRef<Path>) -> Result<Vec<StoredComponent>, String> {
    let file = std::fs::File::open(path.as_ref()).map_err(|error| error.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
    validate_members(&mut archive)?;
    read_components(&mut archive)
}

/// Counts the bytes a reader hands out, so the length of an `.npy` header is known after it is parsed.
struct CountingReader<R> {
    inner: R,
    count: u64,
}

impl<R: Read> Read for CountingReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.count += read as u64;
        Ok(read)
    }
}

/// Appends `count` little-endian f64 values from `reader` to `out`.
fn append_f64_values(
    reader: &mut impl Read,
    count: usize,
    out: &mut Vec<f64>,
) -> Result<(), String> {
    const VALUES_PER_CHUNK: usize = 8192;
    let mut bytes = [0u8; VALUES_PER_CHUNK * 8];
    let mut remaining = count;
    while remaining > 0 {
        let chunk_values = remaining.min(VALUES_PER_CHUNK);
        let chunk_bytes = chunk_values * 8;
        reader
            .read_exact(&mut bytes[..chunk_bytes])
            .map_err(|error| format!("truncated f64 array: {error}"))?;
        out.extend(
            bytes[..chunk_bytes]
                .as_chunks::<8>()
                .0
                .iter()
                .map(|bytes| f64::from_le_bytes(*bytes)),
        );
        remaining -= chunk_values;
    }
    Ok(())
}

/// Reads and discards `count` f64 values without holding them.
fn skip_f64_values(reader: &mut impl Read, count: usize) -> Result<(), String> {
    let bytes = (count as u64)
        .checked_mul(8)
        .ok_or("skipped covariance values overflow")?;
    let skipped = std::io::copy(&mut reader.by_ref().take(bytes), &mut std::io::sink())
        .map_err(|error| format!("cannot skip covariance values: {error}"))?;
    if skipped != bytes {
        return Err("truncated f64 array".into());
    }
    Ok(())
}

/// Reads the library's components of `targets` and their values from an `.npz` file, keeping every grid.
///
/// The components, grids and value count are validated as [`read_npz`] validates them, every component's value range
/// against the whole value array, whether or not its target is kept. The kept components follow their file order
/// with their value offsets rebased onto the compact value array, which holds only their ranges. A stored
/// `values.npy` is read by seeking to each kept range; a deflated one is inflated once, stopping after the last kept
/// range, without holding the rest. The ZIP CRC-32 of `values.npy` is not checked, so the caller should have matched
/// the whole file against its declared SHA-256, as the activation library's subset read requires.
pub fn read_npz_targets(
    path: impl AsRef<Path>,
    targets: &BTreeSet<usize>,
) -> Result<CovarianceLibrary, String> {
    let path = path.as_ref();
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
    validate_members(&mut archive)?;
    let components = read_components(&mut archive)?;
    let grids = read_grids(&mut archive)?;
    let index = archive
        .file_names()
        .position(|candidate| matches!(candidate.as_deref(), Ok("values.npy")))
        .ok_or("covariance sidecar has no values.npy")?;
    let mut member = archive
        .by_index_raw(index)
        .map_err(|error| error.to_string())?;
    if member.encrypted() {
        return Err("encrypted covariance-sidecar member values.npy is unsupported".into());
    }
    let member_size = member.size();
    let compression = member.compression();
    let data_start = member.data_start();
    // Every component's range is checked against the whole array before anything is kept.
    let mut whole = CovarianceLibrary {
        components,
        grids,
        values: Vec::new(),
    };
    let check_layout =
        |whole: &CovarianceLibrary, header: &crate::library::NpyHeader, header_length: u64| {
            if header.dtype != NpyDtype::F64 || header.shape.len() != 1 {
                return Err(format!(
                    "values.npy must be a one-dimensional <f8 array, got {header:?}"
                ));
            }
            require_payload_size(header, member_size, "values.npy")?;
            if header_length
                .checked_add(header.elements as u64 * 8)
                .is_none_or(|expected| expected != member_size)
            {
                return Err("values.npy has trailing payload bytes".into());
            }
            whole.validate_grids()?;
            whole.validate_components(header.elements)
        };
    let kept: Vec<usize> = whole
        .components
        .iter()
        .enumerate()
        .filter_map(|(index, component)| targets.contains(&component.target).then_some(index))
        .collect();
    let ranges: Vec<(usize, usize)> = kept
        .iter()
        .map(|&index| {
            (
                whole.components[index].value_offset,
                whole.components[index].value_len,
            )
        })
        .collect();
    let kept_values = ranges.iter().map(|&(_, length)| length).sum::<usize>();
    let mut values: Vec<f64> = Vec::new();
    values
        .try_reserve_exact(kept_values)
        .map_err(|error| format!("cannot allocate {kept_values} f64 values: {error}"))?;
    match compression {
        zip::CompressionMethod::Stored => {
            let mut counted = CountingReader {
                inner: &mut member,
                count: 0,
            };
            let header = read_npy_header(&mut counted)?;
            let header_length = counted.count;
            check_layout(&whole, &header, header_length)?;
            drop(member);
            let data_start = data_start.ok_or("values.npy has no data offset")?;
            let mut file = archive.into_inner();
            // Ranges that follow one another in the file are read in one piece.
            let mut run_start = 0usize;
            while run_start < ranges.len() {
                let (start, mut length) = ranges[run_start];
                let mut run_end = run_start + 1;
                while run_end < ranges.len() && ranges[run_end].0 == start + length {
                    length += ranges[run_end].1;
                    run_end += 1;
                }
                if length > 0 {
                    let position = data_start
                        .checked_add(header_length)
                        .and_then(|base| base.checked_add(start as u64 * 8))
                        .ok_or("covariance value offset overflows")?;
                    file.seek(std::io::SeekFrom::Start(position))
                        .map_err(|error| format!("cannot seek in values.npy: {error}"))?;
                    append_f64_values(
                        &mut BufReader::with_capacity(64 * 1024, &mut file),
                        length,
                        &mut values,
                    )?;
                }
                run_start = run_end;
            }
        }
        zip::CompressionMethod::Deflated => {
            let mut reader = CountingReader {
                inner: flate2::bufread::DeflateDecoder::new(BufReader::with_capacity(
                    256 * 1024,
                    &mut member,
                )),
                count: 0,
            };
            let header = read_npy_header(&mut reader)?;
            check_layout(&whole, &header, reader.count)?;
            let ascending = ranges
                .windows(2)
                .all(|pair| pair[1].0 >= pair[0].0 + pair[0].1);
            if ascending {
                let mut position = 0usize;
                for &(start, length) in &ranges {
                    skip_f64_values(&mut reader, start - position)?;
                    append_f64_values(&mut reader, length, &mut values)?;
                    position = start + length;
                }
            } else {
                // Ranges out of file order cannot be met in one pass; hold the whole array once.
                let all = read_f64_values(&mut reader, header.elements)?;
                for &(start, length) in &ranges {
                    values.extend_from_slice(&all[start..start + length]);
                }
            }
        }
        method => {
            return Err(format!(
                "unsupported covariance-sidecar compression method {method:?} for values.npy"
            ));
        }
    }
    let mut offset = 0usize;
    whole.components = kept
        .iter()
        .zip(&ranges)
        .map(|(&index, &(_, length))| {
            let component = StoredComponent {
                value_offset: offset,
                ..whole.components[index].clone()
            };
            offset += length;
            component
        })
        .collect();
    whole.values = values;
    whole.validate()?;
    Ok(whole)
}
