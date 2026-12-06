//! Fixed-size artifact headers: layouts, parsing, serialisation and archive opening.

use super::*;
use crate::library::{self, Row};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Clone, Copy, Debug)]
pub(super) struct PreparedDescriptor {
    pub(super) row: Row,
    pub(super) first_group: usize,
    pub(super) value_count: usize,
    pub(super) value_index: usize,
}

#[derive(Clone, Debug)]
pub(super) struct PreparedHeader {
    pub(super) row_count: usize,
    pub(super) group_count: usize,
    pub(super) bounds_count: usize,
    pub(super) rows_offset: u64,
    pub(super) values_offset: u64,
    pub(super) bounds_offset: u64,
    pub(super) value_count: usize,
    pub(super) dense_value_count: usize,
    pub(super) payload_end: u64,
    pub(super) artifact_len: u64,
    pub(super) library_sha256: [u8; 32],
    pub(super) index_sha256: [u8; 32],
}

#[derive(Clone, Debug)]
pub(super) struct CollapsedHeader {
    pub(super) row_count: usize,
    pub(super) group_count: usize,
    pub(super) bounds_count: usize,
    pub(super) bounds_offset: u64,
    pub(super) flux_offset: u64,
    pub(super) rows_offset: u64,
    pub(super) collapsed_offset: u64,
    pub(super) fission_offset: u64,
    pub(super) presence_offset: u64,
    pub(super) payload_end: u64,
    pub(super) artifact_len: u64,
    pub(super) library_sha256: [u8; 32],
    pub(super) index_sha256: [u8; 32],
    pub(super) flux_sha256: [u8; 32],
    pub(super) prepared_sha256: [u8; 32],
}

pub(super) struct PreparedArchive {
    pub(super) file: File,
    pub(super) header: PreparedHeader,
    pub(super) descriptors: Vec<PreparedDescriptor>,
    pub(super) boundaries_ev: Vec<f64>,
    pub(super) integrity_sha256: [u8; 32],
}

pub(super) struct HeaderReader<'a> {
    pub(super) bytes: &'a [u8],
    pub(super) position: usize,
}

impl<'a> HeaderReader<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    pub(super) fn take<const N: usize>(&mut self, field: &str) -> Result<[u8; N], String> {
        let end = self
            .position
            .checked_add(N)
            .ok_or_else(|| format!("prepared artifact {field} position overflows"))?;
        let slice = self
            .bytes
            .get(self.position..end)
            .ok_or_else(|| format!("prepared artifact header truncates {field}"))?;
        self.position = end;
        let mut output = [0u8; N];
        output.copy_from_slice(slice);
        Ok(output)
    }

    pub(super) fn u32(&mut self, field: &str) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(field)?))
    }

    pub(super) fn i32(&mut self, field: &str) -> Result<i32, String> {
        Ok(i32::from_le_bytes(self.take(field)?))
    }

    pub(super) fn u64(&mut self, field: &str) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.take(field)?))
    }

    pub(super) fn zero_tail(&mut self) -> Result<(), String> {
        if self.bytes[self.position..].iter().any(|byte| *byte != 0) {
            return Err("prepared artifact reserved header bytes are nonzero".into());
        }
        self.position = self.bytes.len();
        Ok(())
    }
}

pub(super) fn push_u32(output: &mut Vec<u8>, value: u32) {
    output.extend_from_slice(&value.to_le_bytes());
}

pub(super) fn push_u64(output: &mut Vec<u8>, value: u64) {
    output.extend_from_slice(&value.to_le_bytes());
}

pub(super) fn finish_header(output: &mut Vec<u8>, expected: usize) {
    assert!(output.len() <= expected);
    output.resize(expected, 0);
}

pub(super) fn read_fixed_header(
    file: &mut File,
    bytes: usize,
    path: &Path,
) -> Result<Vec<u8>, String> {
    file.seek(SeekFrom::Start(0))
        .map_err(|error| format!("cannot seek {}: {error}", path.display()))?;
    let mut header = vec![0u8; bytes];
    file.read_exact(&mut header)
        .map_err(|error| format!("cannot read {} header: {error}", path.display()))?;
    Ok(header)
}

pub(super) fn validate_boundaries(boundaries: &[f64]) -> Result<(), String> {
    if boundaries.len() < 2
        || boundaries
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0)
        || boundaries.windows(2).any(|pair| pair[1] <= pair[0])
    {
        return Err(
            "prepared activation boundaries must be finite, positive and increasing".into(),
        );
    }
    Ok(())
}

pub(super) fn parse_prepared_header(bytes: &[u8], path: &Path) -> Result<PreparedHeader, String> {
    let mut reader = HeaderReader::new(bytes);
    if &reader.take::<8>("magic")? != PREPARED_MAGIC {
        return Err(format!(
            "prepared cache artifact {} has the wrong prepared-library magic",
            path.display()
        ));
    }
    let version = reader.u32("schema version")?;
    if version != SCHEMA_VERSION {
        return Err(format!(
            "prepared cache artifact {} has prepared-library schema version {version}, expected {SCHEMA_VERSION}",
            path.display()
        ));
    }
    let header_bytes = reader.u32("header length")? as usize;
    if header_bytes != PREPARED_HEADER_BYTES {
        return Err(format!(
            "prepared cache artifact {} declares a {header_bytes}-byte prepared header, expected {PREPARED_HEADER_BYTES}",
            path.display()
        ));
    }
    let row_count = usize_from_u64(reader.u64("row count")?, "row count")?;
    let group_count = usize_from_u64(reader.u64("group count")?, "group count")?;
    let bounds_count = usize_from_u64(reader.u64("boundary count")?, "boundary count")?;
    let descriptor_bytes = reader.u32("row descriptor size")? as usize;
    if descriptor_bytes != PREPARED_ROW_BYTES {
        return Err(format!(
            "prepared cache artifact {} has {descriptor_bytes}-byte prepared row descriptors, expected {PREPARED_ROW_BYTES}",
            path.display()
        ));
    }
    if reader.u32("flags")? != 0 {
        return Err(format!(
            "prepared cache artifact {} has unsupported prepared flags",
            path.display()
        ));
    }
    let rows_offset = reader.u64("row offset")?;
    let values_offset = reader.u64("value offset")?;
    let bounds_offset = reader.u64("boundary offset")?;
    let value_count = usize_from_u64(reader.u64("value count")?, "value count")?;
    let dense_value_count = usize_from_u64(reader.u64("dense value count")?, "dense value count")?;
    let payload_end = reader.u64("payload end")?;
    let artifact_len = reader.u64("artifact length")?;
    let library_sha256 = reader.take("source-library SHA-256")?;
    let index_sha256 = reader.take("source-index SHA-256")?;
    let algorithm = reader.take::<32>("prepared algorithm SHA-256")?;
    if algorithm != algorithm_sha256(PREPARED_ALGORITHM) {
        return Err(format!(
            "prepared cache artifact {} was created by an incompatible prepared-library algorithm",
            path.display()
        ));
    }
    reader.zero_tail()?;
    if row_count == 0 || group_count == 0 || bounds_count != group_count + 1 {
        return Err(format!(
            "prepared cache artifact {} has invalid row/group/boundary counts",
            path.display()
        ));
    }
    let expected_dense = row_count
        .checked_mul(group_count)
        .ok_or("prepared dense dimensions overflow")?;
    if dense_value_count != expected_dense {
        return Err(format!(
            "prepared cache artifact {} dense value count is {dense_value_count}, expected {expected_dense}",
            path.display()
        ));
    }
    let expected_rows_offset = PREPARED_HEADER_BYTES as u64;
    let expected_values_offset = checked_add(
        expected_rows_offset,
        checked_mul(row_count as u64, PREPARED_ROW_BYTES as u64, "row payload")?,
        "value offset",
    )?;
    let expected_bounds_offset = checked_add(
        expected_values_offset,
        checked_mul(value_count as u64, 8, "value payload")?,
        "boundary offset",
    )?;
    let expected_payload_end = checked_add(
        expected_bounds_offset,
        checked_mul(bounds_count as u64, 8, "boundary payload")?,
        "payload end",
    )?;
    if rows_offset != expected_rows_offset
        || values_offset != expected_values_offset
        || bounds_offset != expected_bounds_offset
        || payload_end != expected_payload_end
        || artifact_len != checked_add(payload_end, TRAILER_BYTES as u64, "artifact length")?
    {
        return Err(format!(
            "prepared cache artifact {} has inconsistent prepared-library offsets or lengths",
            path.display()
        ));
    }
    Ok(PreparedHeader {
        row_count,
        group_count,
        bounds_count,
        rows_offset,
        values_offset,
        bounds_offset,
        value_count,
        dense_value_count,
        payload_end,
        artifact_len,
        library_sha256,
        index_sha256,
    })
}

pub(super) fn read_prepared_descriptors(
    file: &mut File,
    header: &PreparedHeader,
    path: &Path,
) -> Result<Vec<PreparedDescriptor>, String> {
    file.seek(SeekFrom::Start(header.rows_offset))
        .map_err(|error| format!("cannot seek {} rows: {error}", path.display()))?;
    let mut descriptors = Vec::new();
    descriptors
        .try_reserve_exact(header.row_count)
        .map_err(|error| format!("cannot allocate prepared row descriptors: {error}"))?;
    let mut expected_value_index = 0usize;
    let mut raw = [0u8; PREPARED_ROW_BYTES];
    for source_row in 0..header.row_count {
        file.read_exact(&mut raw).map_err(|error| {
            format!(
                "cannot read {} row descriptor {source_row}: {error}",
                path.display()
            )
        })?;
        let mut reader = HeaderReader::new(&raw);
        let target = usize_from_u64(reader.u64("target index")?, "target index")?;
        let row = Row {
            target,
            mt: reader.i32("MT")?,
            zap: reader.i32("ZAP")?,
            lfs: reader.i32("LFS")?,
            lmf: reader.i32("LMF")?,
        };
        let first_group = reader.u32("first group")? as usize;
        let value_count = reader.u32("span value count")? as usize;
        let value_index = usize_from_u64(reader.u64("span value index")?, "span value index")?;
        if value_index != expected_value_index {
            return Err(format!(
                "prepared cache artifact {} row {source_row} has a gap or overlap in its value spans",
                path.display()
            ));
        }
        if value_count == 0 {
            if first_group != 0 {
                return Err(format!(
                    "prepared cache artifact {} empty row {source_row} has nonzero first group",
                    path.display()
                ));
            }
        } else if first_group
            .checked_add(value_count)
            .is_none_or(|end| end > header.group_count)
        {
            return Err(format!(
                "prepared cache artifact {} row {source_row} span exceeds its group count",
                path.display()
            ));
        }
        expected_value_index = expected_value_index
            .checked_add(value_count)
            .ok_or("prepared value span count overflows")?;
        descriptors.push(PreparedDescriptor {
            row,
            first_group,
            value_count,
            value_index,
        });
    }
    if expected_value_index != header.value_count {
        return Err(format!(
            "prepared cache artifact {} row spans account for {expected_value_index} values, declared {}",
            path.display(),
            header.value_count
        ));
    }
    Ok(descriptors)
}

pub(super) fn read_f64_at(
    file: &mut File,
    offset: u64,
    count: usize,
    path: &Path,
    field: &str,
) -> Result<Vec<f64>, String> {
    file.seek(SeekFrom::Start(offset))
        .map_err(|error| format!("cannot seek {} {field}: {error}", path.display()))?;
    let values = library::read_f64_values(file, count)
        .map_err(|error| format!("cannot read {} {field}: {error}", path.display()))?;
    if values.iter().any(|value| !value.is_finite()) {
        return Err(format!(
            "prepared cache artifact {} {field} contains a nonfinite value",
            path.display()
        ));
    }
    Ok(values)
}

pub(super) fn open_prepared_archive(
    path: &Path,
    expected_library_sha256: &[u8; 32],
    expected_index_sha256: &[u8; 32],
) -> Result<PreparedArchive, String> {
    let mut file = verify_regular_file(path)?;
    let header_bytes = read_fixed_header(&mut file, PREPARED_HEADER_BYTES, path)?;
    let header = parse_prepared_header(&header_bytes, path)?;
    if &header.library_sha256 != expected_library_sha256 {
        return Err(format!(
            "prepared cache artifact {} belongs to source library {}, expected {}",
            path.display(),
            encode_sha256(&header.library_sha256),
            encode_sha256(expected_library_sha256)
        ));
    }
    if &header.index_sha256 != expected_index_sha256 {
        return Err(format!(
            "prepared cache artifact {} belongs to source index {}, expected {}",
            path.display(),
            encode_sha256(&header.index_sha256),
            encode_sha256(expected_index_sha256)
        ));
    }
    let integrity_sha256 =
        verify_integrity(&mut file, path, header.payload_end, header.artifact_len)?;
    let descriptors = read_prepared_descriptors(&mut file, &header, path)?;
    let boundaries_ev = read_f64_at(
        &mut file,
        header.bounds_offset,
        header.bounds_count,
        path,
        "boundaries",
    )?;
    validate_boundaries(&boundaries_ev)?;
    Ok(PreparedArchive {
        file,
        header,
        descriptors,
        boundaries_ev,
        integrity_sha256,
    })
}

pub(super) fn parse_collapsed_header(bytes: &[u8], path: &Path) -> Result<CollapsedHeader, String> {
    let mut reader = HeaderReader::new(bytes);
    if &reader.take::<8>("magic")? != COLLAPSED_MAGIC {
        return Err(format!(
            "prepared cache artifact {} has the wrong collapsed-spectrum magic",
            path.display()
        ));
    }
    let version = reader.u32("schema version")?;
    if version != SCHEMA_VERSION {
        return Err(format!(
            "prepared cache artifact {} has collapsed schema version {version}, expected {SCHEMA_VERSION}",
            path.display()
        ));
    }
    let header_bytes = reader.u32("header length")? as usize;
    if header_bytes != COLLAPSED_HEADER_BYTES {
        return Err(format!(
            "prepared cache artifact {} declares a {header_bytes}-byte collapsed header, expected {COLLAPSED_HEADER_BYTES}",
            path.display()
        ));
    }
    let row_count = usize_from_u64(reader.u64("row count")?, "row count")?;
    let group_count = usize_from_u64(reader.u64("group count")?, "group count")?;
    let bounds_count = usize_from_u64(reader.u64("boundary count")?, "boundary count")?;
    if reader.u32("row descriptor size")? as usize != COLLAPSED_ROW_BYTES {
        return Err(format!(
            "prepared cache artifact {} has an invalid collapsed row descriptor size",
            path.display()
        ));
    }
    if reader.u32("flags")? != 0 {
        return Err(format!(
            "prepared cache artifact {} has unsupported collapsed flags",
            path.display()
        ));
    }
    let bounds_offset = reader.u64("boundary offset")?;
    let flux_offset = reader.u64("flux offset")?;
    let rows_offset = reader.u64("row offset")?;
    let collapsed_offset = reader.u64("collapsed-value offset")?;
    let fission_offset = reader.u64("fission-energy offset")?;
    let presence_offset = reader.u64("fission-presence offset")?;
    let payload_end = reader.u64("payload end")?;
    let artifact_len = reader.u64("artifact length")?;
    let library_sha256 = reader.take("source-library SHA-256")?;
    let index_sha256 = reader.take("source-index SHA-256")?;
    let flux_sha256 = reader.take("flux SHA-256")?;
    let prepared_sha256 = reader.take("prepared-library SHA-256")?;
    let algorithm = reader.take::<32>("collapsed algorithm SHA-256")?;
    if algorithm != algorithm_sha256(COLLAPSED_ALGORITHM) {
        return Err(format!(
            "prepared cache artifact {} was created by an incompatible collapsed-spectrum algorithm",
            path.display()
        ));
    }
    reader.zero_tail()?;
    if row_count == 0 || group_count == 0 || bounds_count != group_count + 1 {
        return Err(format!(
            "prepared cache artifact {} has invalid collapsed row/group/boundary counts",
            path.display()
        ));
    }
    let expected_bounds = COLLAPSED_HEADER_BYTES as u64;
    let expected_flux = checked_add(
        expected_bounds,
        checked_mul(bounds_count as u64, 8, "collapsed boundary payload")?,
        "collapsed flux offset",
    )?;
    let expected_rows = checked_add(
        expected_flux,
        checked_mul(group_count as u64, 8, "collapsed flux payload")?,
        "collapsed row offset",
    )?;
    let expected_collapsed = checked_add(
        expected_rows,
        checked_mul(
            row_count as u64,
            COLLAPSED_ROW_BYTES as u64,
            "collapsed rows",
        )?,
        "collapsed values offset",
    )?;
    let expected_fission = checked_add(
        expected_collapsed,
        checked_mul(row_count as u64, 8, "collapsed values")?,
        "fission-energy offset",
    )?;
    let expected_presence = checked_add(
        expected_fission,
        checked_mul(row_count as u64, 8, "fission-energy values")?,
        "fission-presence offset",
    )?;
    let expected_end = checked_add(expected_presence, row_count as u64, "collapsed payload end")?;
    if bounds_offset != expected_bounds
        || flux_offset != expected_flux
        || rows_offset != expected_rows
        || collapsed_offset != expected_collapsed
        || fission_offset != expected_fission
        || presence_offset != expected_presence
        || payload_end != expected_end
        || artifact_len != checked_add(payload_end, TRAILER_BYTES as u64, "artifact length")?
    {
        return Err(format!(
            "prepared cache artifact {} has inconsistent collapsed-spectrum offsets or lengths",
            path.display()
        ));
    }
    Ok(CollapsedHeader {
        row_count,
        group_count,
        bounds_count,
        bounds_offset,
        flux_offset,
        rows_offset,
        collapsed_offset,
        fission_offset,
        presence_offset,
        payload_end,
        artifact_len,
        library_sha256,
        index_sha256,
        flux_sha256,
        prepared_sha256,
    })
}

pub(super) fn prepared_header_bytes(header: &PreparedHeader) -> Result<Vec<u8>, String> {
    let mut output = Vec::with_capacity(PREPARED_HEADER_BYTES);
    output.extend_from_slice(PREPARED_MAGIC);
    push_u32(&mut output, SCHEMA_VERSION);
    push_u32(&mut output, PREPARED_HEADER_BYTES as u32);
    push_u64(&mut output, u64_from_usize(header.row_count, "row count")?);
    push_u64(
        &mut output,
        u64_from_usize(header.group_count, "group count")?,
    );
    push_u64(
        &mut output,
        u64_from_usize(header.bounds_count, "boundary count")?,
    );
    push_u32(&mut output, PREPARED_ROW_BYTES as u32);
    push_u32(&mut output, 0);
    push_u64(&mut output, header.rows_offset);
    push_u64(&mut output, header.values_offset);
    push_u64(&mut output, header.bounds_offset);
    push_u64(
        &mut output,
        u64_from_usize(header.value_count, "value count")?,
    );
    push_u64(
        &mut output,
        u64_from_usize(header.dense_value_count, "dense value count")?,
    );
    push_u64(&mut output, header.payload_end);
    push_u64(&mut output, header.artifact_len);
    output.extend_from_slice(&header.library_sha256);
    output.extend_from_slice(&header.index_sha256);
    output.extend_from_slice(&algorithm_sha256(PREPARED_ALGORITHM));
    finish_header(&mut output, PREPARED_HEADER_BYTES);
    Ok(output)
}

pub(super) fn collapsed_header_bytes(header: &CollapsedHeader) -> Result<Vec<u8>, String> {
    let mut output = Vec::with_capacity(COLLAPSED_HEADER_BYTES);
    output.extend_from_slice(COLLAPSED_MAGIC);
    push_u32(&mut output, SCHEMA_VERSION);
    push_u32(&mut output, COLLAPSED_HEADER_BYTES as u32);
    push_u64(&mut output, u64_from_usize(header.row_count, "row count")?);
    push_u64(
        &mut output,
        u64_from_usize(header.group_count, "group count")?,
    );
    push_u64(
        &mut output,
        u64_from_usize(header.bounds_count, "boundary count")?,
    );
    push_u32(&mut output, COLLAPSED_ROW_BYTES as u32);
    push_u32(&mut output, 0);
    push_u64(&mut output, header.bounds_offset);
    push_u64(&mut output, header.flux_offset);
    push_u64(&mut output, header.rows_offset);
    push_u64(&mut output, header.collapsed_offset);
    push_u64(&mut output, header.fission_offset);
    push_u64(&mut output, header.presence_offset);
    push_u64(&mut output, header.payload_end);
    push_u64(&mut output, header.artifact_len);
    output.extend_from_slice(&header.library_sha256);
    output.extend_from_slice(&header.index_sha256);
    output.extend_from_slice(&header.flux_sha256);
    output.extend_from_slice(&header.prepared_sha256);
    output.extend_from_slice(&algorithm_sha256(COLLAPSED_ALGORITHM));
    finish_header(&mut output, COLLAPSED_HEADER_BYTES);
    Ok(output)
}
