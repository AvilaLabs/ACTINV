//! The binary form of an `actinv-pointwise-1` table: an `.npz` (deflated `.npy` members) of the cross-section
//! arrays and a `meta.json` member. This module only moves arrays and metadata; the table's validation lives
//! with the reader of the table in `actinv-core`.
use crate::library::{
    ensure_eof, read_f64_values, read_npy_header, require_payload_size, write_npy_header, NpyDtype,
    MAX_ARRAY_BYTES,
};
use std::collections::HashSet;
use std::io::{BufReader, Cursor, Read, Write};

/// The magic bytes of a ZIP archive's first local file header.
const ZIP_MAGIC: &[u8] = b"PK\x03\x04";

/// `meta.json` is a few hundred bytes; the bound only stops a hostile member from filling memory.
const MAX_META_BYTES: u64 = 16 * 1024 * 1024;

const META: &str = "meta.json";
const ENERGY: &str = "energy_eV.npy";
const TOTAL: &str = "total_b.npy";
const ELASTIC: &str = "elastic_b.npy";
const CAPTURE: &str = "capture_b.npy";
const FISSION: &str = "fission_b.npy";
const RANGES: &str = "resolved_ranges_eV.npy";

/// The arrays of a pointwise table (energies in eV, cross sections in barns).
#[derive(Clone, Debug, PartialEq)]
pub struct PointwiseArrays {
    pub energy_ev: Vec<f64>,
    pub total_b: Vec<f64>,
    pub elastic_b: Vec<f64>,
    pub capture_b: Vec<f64>,
    /// Absent for a nuclide without fission.
    pub fission_b: Option<Vec<f64>>,
    /// `[low, high]` pairs; absent is different from empty (see the table specification).
    pub resolved_ranges_ev: Option<Vec<[f64; 2]>>,
}

/// Whether `bytes` start like a ZIP archive, as an `.npz` table does (a JSON table starts with `{` or space).
#[must_use]
pub fn is_npz(bytes: &[u8]) -> bool {
    bytes.starts_with(ZIP_MAGIC)
}

fn npy_f64_bytes(shape: &[usize], values: impl Iterator<Item = f64>) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    write_npy_header(&mut bytes, "<f8", shape)?;
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    Ok(bytes)
}

/// The bytes of the `.npz` table of `meta` and `arrays`. The output is a function of the inputs alone: members
/// in a fixed order, a fixed timestamp and permissions, deterministic deflate.
pub fn pointwise_npz_bytes(
    meta: &serde_json::Value,
    arrays: &PointwiseArrays,
) -> Result<Vec<u8>, String> {
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, DateTime, ZipWriter};

    let mut members: Vec<(&str, Vec<u8>)> = vec![(
        META,
        serde_json::to_vec(meta).map_err(|error| error.to_string())?,
    )];
    let column = |values: &[f64]| npy_f64_bytes(&[values.len()], values.iter().copied());
    members.push((ENERGY, column(&arrays.energy_ev)?));
    members.push((TOTAL, column(&arrays.total_b)?));
    members.push((ELASTIC, column(&arrays.elastic_b)?));
    members.push((CAPTURE, column(&arrays.capture_b)?));
    if let Some(fission) = &arrays.fission_b {
        members.push((FISSION, column(fission)?));
    }
    if let Some(ranges) = &arrays.resolved_ranges_ev {
        members.push((
            RANGES,
            npy_f64_bytes(&[ranges.len(), 2], ranges.iter().flatten().copied())?,
        ));
    }
    for (name, bytes) in &members {
        if bytes.len() as u64 >= MAX_ARRAY_BYTES {
            return Err(format!(
                "{name} would be {} bytes; a pointwise table member must be below {MAX_ARRAY_BYTES} bytes to be readable",
                bytes.len()
            ));
        }
    }
    let timestamp =
        DateTime::from_date_and_time(1980, 1, 1, 0, 0, 0).map_err(|error| error.to_string())?;
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(6))
        .last_modified_time(timestamp)
        .unix_permissions(0o600);
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in &members {
        archive
            .start_file(*name, options)
            .map_err(|error| error.to_string())?;
        archive
            .write_all(bytes)
            .map_err(|error| error.to_string())?;
    }
    Ok(archive
        .finish()
        .map_err(|error| error.to_string())?
        .into_inner())
}

/// One `.npy` member of `archive` as f64 values with its shape; `dims` is the number of dimensions required.
fn read_array(
    archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    name: &str,
    dims: usize,
) -> Result<(Vec<f64>, Vec<usize>), String> {
    let member = archive.by_name(name).map_err(|error| error.to_string())?;
    let member_size = member.size();
    let mut reader = BufReader::with_capacity(64 * 1024, member);
    let header = read_npy_header(&mut reader).map_err(|error| format!("{name}: {error}"))?;
    if header.dtype != NpyDtype::F64 {
        return Err(format!("{name} must have dtype <f8"));
    }
    if header.shape.len() != dims || (dims == 2 && header.shape[1] != 2) {
        return Err(format!(
            "{name} must have shape {}, got {:?}",
            if dims == 1 { "(N,)" } else { "(N, 2)" },
            header.shape
        ));
    }
    require_payload_size(&header, member_size, name)?;
    let values = read_f64_values(&mut reader, header.elements)
        .map_err(|error| format!("{name}: {error}"))?;
    ensure_eof(&mut reader, name)?;
    Ok((values, header.shape))
}

/// The metadata and arrays of an `.npz` pointwise table. Only the table's member names are accepted, each once.
pub fn read_pointwise_npz(bytes: &[u8]) -> Result<(serde_json::Value, PointwiseArrays), String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| format!("not a readable .npz archive: {error}"))?;
    let mut names = HashSet::new();
    for index in 0..archive.len() {
        let member = archive.by_index(index).map_err(|error| error.to_string())?;
        let name = member
            .name()
            .map_err(|error| format!("invalid pointwise-table member name: {error}"))?
            .into_owned();
        if member.size() >= MAX_ARRAY_BYTES {
            return Err(format!(
                "{name} is {} bytes; a pointwise table member must be below {MAX_ARRAY_BYTES} bytes",
                member.size()
            ));
        }
        if ![META, ENERGY, TOTAL, ELASTIC, CAPTURE, FISSION, RANGES].contains(&name.as_str()) {
            return Err(format!("unexpected pointwise-table member '{name}'"));
        }
        if !names.insert(name.clone()) {
            return Err(format!("duplicate pointwise-table member '{name}'"));
        }
    }
    for required in [META, ENERGY, TOTAL, ELASTIC, CAPTURE] {
        if !names.contains(required) {
            return Err(format!("pointwise table has no {required}"));
        }
    }
    let meta = {
        let member = archive.by_name(META).map_err(|error| error.to_string())?;
        let mut text = String::new();
        member
            .take(MAX_META_BYTES)
            .read_to_string(&mut text)
            .map_err(|error| format!("{META}: {error}"))?;
        serde_json::from_str(&text).map_err(|error| format!("{META}: {error}"))?
    };
    let mut column = |name: &str| read_array(&mut archive, name, 1).map(|(values, _)| values);
    let energy_ev = column(ENERGY)?;
    let total_b = column(TOTAL)?;
    let elastic_b = column(ELASTIC)?;
    let capture_b = column(CAPTURE)?;
    let fission_b = if names.contains(FISSION) {
        Some(column(FISSION)?)
    } else {
        None
    };
    let resolved_ranges_ev = if names.contains(RANGES) {
        let (values, _) = read_array(&mut archive, RANGES, 2)?;
        Some(values.as_chunks::<2>().0.to_vec())
    } else {
        None
    };
    Ok((
        meta,
        PointwiseArrays {
            energy_ev,
            total_b,
            elastic_b,
            capture_b,
            fission_b,
            resolved_ranges_ev,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrays() -> PointwiseArrays {
        PointwiseArrays {
            energy_ev: vec![1.0, 10.0, 100.0],
            total_b: vec![3.0, 2.0, 1.0],
            elastic_b: vec![1.0, 1.0, 1.0],
            capture_b: vec![0.5, 0.25, 0.125],
            fission_b: None,
            resolved_ranges_ev: Some(vec![[2.0, 3.0], [5.0, 50.0]]),
        }
    }

    fn meta() -> serde_json::Value {
        serde_json::json!({"format": "actinv-pointwise-1", "nuclide": "W186", "temperature_K": 293.6})
    }

    /// An archive of the given (name, bytes) members, uncompressed.
    fn archive_of(members: &[(&str, Vec<u8>)]) -> Vec<u8> {
        use zip::write::SimpleFileOptions;
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, bytes) in members {
            archive.start_file(*name, options).unwrap();
            archive.write_all(bytes).unwrap();
        }
        archive.finish().unwrap().into_inner()
    }

    fn npy(dtype: &str, shape: &[usize], payload: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        write_npy_header(&mut bytes, dtype, shape).unwrap();
        bytes.extend_from_slice(payload);
        bytes
    }

    fn column(values: &[f64]) -> Vec<u8> {
        npy_f64_bytes(&[values.len()], values.iter().copied()).unwrap()
    }

    fn good_members() -> Vec<(&'static str, Vec<u8>)> {
        vec![
            (META, serde_json::to_vec(&meta()).unwrap()),
            (ENERGY, column(&[1.0, 10.0])),
            (TOTAL, column(&[1.0, 1.0])),
            (ELASTIC, column(&[1.0, 1.0])),
            (CAPTURE, column(&[0.0, 0.0])),
        ]
    }

    #[test]
    fn arrays_round_trip_exactly_and_the_bytes_are_deterministic() {
        let mut full = arrays();
        full.energy_ev[1] = 0.1 + 0.2;
        full.total_b[0] = -0.0;
        full.fission_b = Some(vec![0.0, 1e-300, 7.0]);
        for arrays in [arrays(), full] {
            let bytes = pointwise_npz_bytes(&meta(), &arrays).unwrap();
            assert!(is_npz(&bytes));
            assert_eq!(bytes, pointwise_npz_bytes(&meta(), &arrays).unwrap());
            let (read_meta, read) = read_pointwise_npz(&bytes).unwrap();
            assert_eq!(read_meta, meta());
            let bits = |v: &PointwiseArrays| {
                [&v.energy_ev, &v.total_b, &v.elastic_b, &v.capture_b]
                    .iter()
                    .flat_map(|column| column.iter().map(|value| value.to_bits()))
                    .collect::<Vec<_>>()
            };
            assert_eq!(bits(&read), bits(&arrays));
            assert_eq!(read, arrays);
        }
    }

    #[test]
    fn empty_ranges_differ_from_absent_ranges() {
        let mut table = arrays();
        table.resolved_ranges_ev = Some(Vec::new());
        let (_, read) = read_pointwise_npz(&pointwise_npz_bytes(&meta(), &table).unwrap()).unwrap();
        assert_eq!(read.resolved_ranges_ev, Some(Vec::new()));
        table.resolved_ranges_ev = None;
        let (_, read) = read_pointwise_npz(&pointwise_npz_bytes(&meta(), &table).unwrap()).unwrap();
        assert_eq!(read.resolved_ranges_ev, None);
    }

    #[test]
    fn json_is_not_an_npz() {
        assert!(!is_npz(b"{\"format\": \"actinv-pointwise-1\"}"));
        assert!(!is_npz(b""));
        assert!(read_pointwise_npz(b"{}").is_err());
    }

    #[test]
    fn malformed_archives_are_refused_with_the_member_named() {
        assert!(read_pointwise_npz(&archive_of(&good_members())).is_ok());

        let mut missing = good_members();
        missing.retain(|(name, _)| *name != CAPTURE);
        let error = read_pointwise_npz(&archive_of(&missing)).unwrap_err();
        assert!(error.contains("no capture_b.npy"), "{error}");

        let mut extra = good_members();
        extra.push(("other.npy", column(&[1.0])));
        let error = read_pointwise_npz(&archive_of(&extra)).unwrap_err();
        assert!(
            error.contains("unexpected") && error.contains("other.npy"),
            "{error}"
        );

        let mut wrong_dtype = good_members();
        wrong_dtype[2].1 = npy("<i8", &[2], &[0; 16]);
        let error = read_pointwise_npz(&archive_of(&wrong_dtype)).unwrap_err();
        assert!(error.contains("total_b.npy"), "{error}");
        let mut wrong_dtype = good_members();
        wrong_dtype[2].1 = npy("<f4", &[2], &[0; 8]);
        let error = read_pointwise_npz(&archive_of(&wrong_dtype)).unwrap_err();
        assert!(error.contains("total_b.npy"), "{error}");

        let mut two_dimensional = good_members();
        two_dimensional[1].1 = npy("<f8", &[1, 2], &[0; 16]);
        let error = read_pointwise_npz(&archive_of(&two_dimensional)).unwrap_err();
        assert!(
            error.contains("energy_eV.npy must have shape (N,)"),
            "{error}"
        );

        let mut bad_ranges = good_members();
        bad_ranges.push((RANGES, npy("<f8", &[2, 3], &[0; 48])));
        let error = read_pointwise_npz(&archive_of(&bad_ranges)).unwrap_err();
        assert!(
            error.contains("resolved_ranges_eV.npy must have shape (N, 2)"),
            "{error}"
        );
        let mut flat_ranges = good_members();
        flat_ranges.push((RANGES, column(&[1.0, 2.0])));
        assert!(read_pointwise_npz(&archive_of(&flat_ranges)).is_err());

        let mut truncated = good_members();
        let cut = truncated[1].1.len() - 4;
        truncated[1].1.truncate(cut);
        let error = read_pointwise_npz(&archive_of(&truncated)).unwrap_err();
        assert!(error.contains("energy_eV.npy"), "{error}");

        let mut trailing = good_members();
        trailing[1].1.extend_from_slice(&[0; 8]);
        let error = read_pointwise_npz(&archive_of(&trailing)).unwrap_err();
        assert!(error.contains("trailing"), "{error}");

        let mut bad_meta = good_members();
        bad_meta[0].1 = b"not json".to_vec();
        let error = read_pointwise_npz(&archive_of(&bad_meta)).unwrap_err();
        assert!(error.contains("meta.json"), "{error}");
    }
}
