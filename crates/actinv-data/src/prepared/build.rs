//! Building prepared and collapsed artifacts from source libraries, and reading them back.

use super::*;
use crate::library::{
    self, ensure_eof, read_bounds, read_npy_header, read_rows, require_payload_size,
    sha256_verified_member, NpyDtype, Row,
};
use std::collections::BTreeSet;
use std::fs::{File, OpenOptions};
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

pub(super) fn write_prepared_descriptor(
    writer: &mut impl Write,
    descriptor: &PreparedDescriptor,
) -> Result<(), String> {
    writer
        .write_all(&u64_from_usize(descriptor.row.target, "target index")?.to_le_bytes())
        .map_err(|error| error.to_string())?;
    for value in [
        descriptor.row.mt,
        descriptor.row.zap,
        descriptor.row.lfs,
        descriptor.row.lmf,
    ] {
        writer
            .write_all(&value.to_le_bytes())
            .map_err(|error| error.to_string())?;
    }
    writer
        .write_all(
            &u32::try_from(descriptor.first_group)
                .map_err(|_| "prepared first group exceeds u32")?
                .to_le_bytes(),
        )
        .map_err(|error| error.to_string())?;
    writer
        .write_all(
            &u32::try_from(descriptor.value_count)
                .map_err(|_| "prepared span value count exceeds u32")?
                .to_le_bytes(),
        )
        .map_err(|error| error.to_string())?;
    writer
        .write_all(&u64_from_usize(descriptor.value_index, "value index")?.to_le_bytes())
        .map_err(|error| error.to_string())
}

pub(super) fn write_collapsed_row(writer: &mut impl Write, row: &Row) -> Result<(), String> {
    writer
        .write_all(&u64_from_usize(row.target, "target index")?.to_le_bytes())
        .map_err(|error| error.to_string())?;
    for value in [row.mt, row.zap, row.lfs, row.lmf] {
        writer
            .write_all(&value.to_le_bytes())
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// The first group and length of the span a prepared row stores: from the first to the last group
/// whose value is not positive zero. Negative zero and every other bit pattern inside it are kept.
pub(super) fn stored_span(raw_row: &[u8], source_row: usize) -> Result<(usize, usize), String> {
    let mut first = None;
    let mut last = None;
    for (group, encoded) in raw_row.as_chunks::<8>().0.iter().enumerate() {
        let value = f64::from_le_bytes(*encoded);
        if !value.is_finite() || value < 0.0 {
            return Err(format!(
                "sig.npy contains a nonfinite or negative cross section at row {source_row}, group {group}"
            ));
        }
        // Preserve negative zero and every other non-positive-zero bit pattern exactly.
        if value.to_bits() != 0 {
            first.get_or_insert(group);
            last = Some(group + 1);
        }
    }
    Ok(match (first, last) {
        (Some(first_group), Some(last_group)) => (first_group, last_group - first_group),
        (None, None) => (0, 0),
        _ => unreachable!("first and last nonzero groups are recorded together"),
    })
}

/// Groupwise prepared data built in memory from an NPZ's bytes, for hosts without a file system or
/// cache (the browser). Row for row and bit for bit it is what [`load_or_prepare_groupwise`]
/// materializes from the cache artifact it writes for the same NPZ. The caller verifies the bytes'
/// SHA-256 first, as for the file path.
pub fn prepare_groupwise_from_npz_bytes(bytes: &[u8]) -> Result<PreparedLibrary, String> {
    let mut archive = library::open_npz_reader(std::io::Cursor::new(bytes))?;
    let rows = read_rows(&mut archive)?;
    if rows.is_empty() {
        return Err("activation library has no rows".into());
    }
    let (sig_reader, member_size) = sha256_verified_member(&mut archive, "sig.npy")?;
    let mut sig_reader = BufReader::with_capacity(256 * 1024, sig_reader);
    let sig_header = read_npy_header(&mut sig_reader)?;
    if sig_header.dtype != NpyDtype::F64
        || sig_header.shape.len() != 2
        || sig_header.shape[0] != rows.len()
    {
        return Err(format!(
            "sig must have dtype <f8 and shape ({}, G), got {sig_header:?}",
            rows.len()
        ));
    }
    require_payload_size(&sig_header, member_size, "sig.npy")?;
    let group_count = sig_header.shape[1];
    if group_count == 0 {
        return Err("activation library has zero energy groups".into());
    }
    let row_bytes = group_count
        .checked_mul(8)
        .ok_or("prepared source row size overflows")?;
    let mut raw_row = vec![0u8; row_bytes];
    let mut spans = Vec::new();
    spans
        .try_reserve_exact(rows.len())
        .map_err(|error| format!("cannot allocate prepared spans: {error}"))?;
    let mut values = Vec::new();
    for source_row in 0..rows.len() {
        sig_reader
            .read_exact(&mut raw_row)
            .map_err(|error| format!("truncated sig.npy row {source_row}: {error}"))?;
        let (first_group, value_count) = stored_span(&raw_row, source_row)?;
        spans.push(PreparedSpan {
            source_row,
            first_group,
            value_count,
            value_offset: values.len(),
        });
        let stored = &raw_row[first_group * 8..(first_group + value_count) * 8];
        values.extend(
            stored
                .as_chunks::<8>()
                .0
                .iter()
                .map(|encoded| f64::from_le_bytes(*encoded)),
        );
    }
    ensure_eof(&mut sig_reader, "sig.npy")?;
    drop(sig_reader);
    let boundaries_ev = read_bounds(&mut archive, group_count)?;
    validate_boundaries(&boundaries_ev)?;
    let source_row_count = rows.len();
    Ok(PreparedLibrary {
        rows,
        spans,
        values,
        group_count,
        boundaries_ev,
        source_row_count,
    })
}

/// The flux window an exact collapse adds over: the sum of every flux (in group order) and the
/// first and one-past-last groups with nonzero flux.
pub(super) fn collapse_window(phi: &[f64]) -> (f64, usize, usize) {
    let mut flux_denominator = 0.0;
    for flux in phi {
        flux_denominator += *flux;
    }
    let first_flux_group = phi
        .iter()
        .position(|flux| *flux != 0.0)
        .unwrap_or(phi.len());
    let last_flux_group = phi
        .iter()
        .rposition(|flux| *flux != 0.0)
        .map_or(first_flux_group, |group| group + 1);
    (flux_denominator, first_flux_group, last_flux_group)
}

/// One row of an exact collapse: its one-group cross section and, for a total-fission row, the
/// fission-averaged energy (`None` when the library cannot give one).
pub(super) fn collapse_one_row(
    row: &Row,
    group_count: usize,
    boundaries_ev: &[f64],
    phi: &[f64],
    window: (f64, usize, usize),
    cross_section: impl Fn(usize) -> f64,
) -> Result<(f64, Option<f64>), String> {
    let (flux_denominator, first_flux_group, last_flux_group) = window;
    let mut numerator = 0.0;
    for (group, flux) in phi
        .iter()
        .enumerate()
        .take(last_flux_group)
        .skip(first_flux_group)
    {
        numerator += cross_section(group) * flux;
    }
    let one_group = if flux_denominator > 0.0 {
        numerator / flux_denominator
    } else {
        0.0
    };
    let fission_average = if row.mt == 18 && row.zap == 0 {
        library::fission_average_energy_ev(group_count, boundaries_ev, phi, cross_section)?
    } else {
        None
    };
    Ok((one_group, fission_average))
}

/// The exact one-spectrum collapse of in-memory groupwise data, value for value what
/// [`load_or_prepare_collapsed`] reads from the artifact it builds for the same library and
/// spectrum. `prepared` must hold every row of its source library.
pub fn collapse_prepared(
    prepared: &PreparedLibrary,
    phi: &[f64],
) -> Result<CollapsedLibrary, String> {
    if prepared.rows.len() != prepared.source_row_count {
        return Err("an exact collapse needs every row of the activation library".into());
    }
    if phi.len() != prepared.group_count {
        return Err(format!(
            "spectrum has {} groups but prepared activation library has {}",
            phi.len(),
            prepared.group_count
        ));
    }
    if phi.iter().any(|value| !value.is_finite() || *value < 0.0) {
        return Err("prepared spectrum fluxes must be finite and nonnegative".into());
    }
    let window = collapse_window(phi);
    let mut one_group_barns = Vec::with_capacity(prepared.rows.len());
    let mut fission_average_energy_ev = Vec::with_capacity(prepared.rows.len());
    let mut fission_average_present = Vec::with_capacity(prepared.rows.len());
    for (index, row) in prepared.rows.iter().enumerate() {
        let (one_group, fission_average) = collapse_one_row(
            row,
            prepared.group_count,
            &prepared.boundaries_ev,
            phi,
            window,
            |group| prepared.cross_section(index, group),
        )?;
        one_group_barns.push(one_group);
        fission_average_energy_ev.push(fission_average.unwrap_or(0.0));
        fission_average_present.push(fission_average.is_some());
    }
    let library = CollapsedLibrary {
        rows: prepared.rows.clone(),
        group_count: prepared.group_count,
        boundaries_ev: prepared.boundaries_ev.clone(),
        flux: phi.to_vec(),
        one_group_barns,
        fission_average_energy_ev,
        fission_average_present,
    };
    library.validate_flux(phi)?;
    Ok(library)
}

pub(super) fn build_prepared_artifact(
    source_npz: &str,
    output: &Path,
    library_sha256: [u8; 32],
    index_sha256: [u8; 32],
) -> Result<(), String> {
    let mut archive = library::open_npz(source_npz)?;
    let rows = read_rows(&mut archive)?;
    if rows.is_empty() {
        return Err("activation library has no rows".into());
    }
    let (sig_reader, member_size) = sha256_verified_member(&mut archive, "sig.npy")?;
    let mut sig_reader = BufReader::with_capacity(256 * 1024, sig_reader);
    let sig_header = read_npy_header(&mut sig_reader)?;
    if sig_header.dtype != NpyDtype::F64
        || sig_header.shape.len() != 2
        || sig_header.shape[0] != rows.len()
    {
        return Err(format!(
            "sig must have dtype <f8 and shape ({}, G), got {sig_header:?}",
            rows.len()
        ));
    }
    require_payload_size(&sig_header, member_size, "sig.npy")?;
    let group_count = sig_header.shape[1];
    if group_count == 0 {
        return Err("activation library has zero energy groups".into());
    }
    let rows_offset = PREPARED_HEADER_BYTES as u64;
    let values_offset = checked_add(
        rows_offset,
        checked_mul(rows.len() as u64, PREPARED_ROW_BYTES as u64, "row payload")?,
        "value offset",
    )?;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|error| format!("cannot create {}: {error}", output.display()))?;
    write_zeros(&mut file, values_offset)?;
    let row_bytes = group_count
        .checked_mul(8)
        .ok_or("prepared source row size overflows")?;
    let mut raw_row = vec![0u8; row_bytes];
    let mut descriptors = Vec::new();
    descriptors
        .try_reserve_exact(rows.len())
        .map_err(|error| format!("cannot allocate prepared row descriptors: {error}"))?;
    let mut value_count = 0usize;
    for (source_row, row) in rows.iter().copied().enumerate() {
        sig_reader
            .read_exact(&mut raw_row)
            .map_err(|error| format!("truncated sig.npy row {source_row}: {error}"))?;
        let (first_group, span_count) = stored_span(&raw_row, source_row)?;
        descriptors.push(PreparedDescriptor {
            row,
            first_group,
            value_count: span_count,
            value_index: value_count,
        });
        if span_count > 0 {
            file.write_all(&raw_row[first_group * 8..(first_group + span_count) * 8])
                .map_err(|error| format!("cannot write {} values: {error}", output.display()))?;
            value_count = value_count
                .checked_add(span_count)
                .ok_or("prepared value count overflows")?;
        }
    }
    ensure_eof(&mut sig_reader, "sig.npy")?;
    drop(sig_reader);
    let boundaries_ev = read_bounds(&mut archive, group_count)?;
    validate_boundaries(&boundaries_ev)?;
    let bounds_offset = checked_add(
        values_offset,
        checked_mul(value_count as u64, 8, "value payload")?,
        "boundary offset",
    )?;
    file.seek(SeekFrom::Start(bounds_offset))
        .map_err(|error| format!("cannot seek {} boundaries: {error}", output.display()))?;
    for boundary in &boundaries_ev {
        file.write_all(&boundary.to_le_bytes())
            .map_err(|error| format!("cannot write {} boundaries: {error}", output.display()))?;
    }
    let payload_end = checked_add(
        bounds_offset,
        checked_mul(boundaries_ev.len() as u64, 8, "boundary payload")?,
        "payload end",
    )?;
    let header = PreparedHeader {
        row_count: rows.len(),
        group_count,
        bounds_count: boundaries_ev.len(),
        rows_offset,
        values_offset,
        bounds_offset,
        value_count,
        dense_value_count: sig_header.elements,
        payload_end,
        artifact_len: checked_add(payload_end, TRAILER_BYTES as u64, "artifact length")?,
        library_sha256,
        index_sha256,
    };
    file.seek(SeekFrom::Start(0))
        .map_err(|error| format!("cannot seek {} header: {error}", output.display()))?;
    file.write_all(&prepared_header_bytes(&header)?)
        .map_err(|error| format!("cannot write {} header: {error}", output.display()))?;
    file.seek(SeekFrom::Start(rows_offset))
        .map_err(|error| format!("cannot seek {} rows: {error}", output.display()))?;
    for descriptor in &descriptors {
        write_prepared_descriptor(&mut file, descriptor).map_err(|error| {
            format!("cannot write {} row descriptor: {error}", output.display())
        })?;
    }
    append_integrity_trailer(&mut file, output, payload_end)?;
    Ok(())
}

pub(super) fn build_collapsed_artifact(
    prepared_path: &Path,
    output: &Path,
    library_sha256: [u8; 32],
    index_sha256: [u8; 32],
    phi: &[f64],
) -> Result<(), String> {
    let mut prepared = open_prepared_archive(prepared_path, &library_sha256, &index_sha256)?;
    if phi.len() != prepared.header.group_count {
        return Err(format!(
            "spectrum has {} groups but prepared activation library has {}",
            phi.len(),
            prepared.header.group_count
        ));
    }
    if phi.iter().any(|value| !value.is_finite() || *value < 0.0) {
        return Err("prepared spectrum fluxes must be finite and nonnegative".into());
    }
    let window = collapse_window(phi);

    prepared
        .file
        .seek(SeekFrom::Start(prepared.header.values_offset))
        .map_err(|error| format!("cannot seek {} values: {error}", prepared_path.display()))?;
    let mut raw_values = Vec::new();
    let mut one_group_barns = Vec::new();
    let mut fission_average_energy_ev = Vec::new();
    let mut fission_average_present = Vec::new();
    for values in [&mut one_group_barns, &mut fission_average_energy_ev] {
        values
            .try_reserve_exact(prepared.header.row_count)
            .map_err(|error| format!("cannot allocate collapsed activation values: {error}"))?;
    }
    fission_average_present
        .try_reserve_exact(prepared.header.row_count)
        .map_err(|error| format!("cannot allocate fission-energy presence values: {error}"))?;
    for (source_row, descriptor) in prepared.descriptors.iter().enumerate() {
        let value_bytes = descriptor
            .value_count
            .checked_mul(8)
            .ok_or("prepared row value bytes overflow")?;
        raw_values.resize(value_bytes, 0);
        prepared.file.read_exact(&mut raw_values).map_err(|error| {
            format!(
                "cannot read {} span values for row {source_row}: {error}",
                prepared_path.display()
            )
        })?;
        for (local, encoded) in raw_values.as_chunks::<8>().0.iter().enumerate() {
            let value = f64::from_le_bytes(*encoded);
            if !value.is_finite() || value < 0.0 {
                return Err(format!(
                    "prepared cache artifact {} has a nonfinite or negative value at row {source_row}, span index {local}",
                    prepared_path.display()
                ));
            }
        }
        let cross_section = |group: usize| {
            if group < descriptor.first_group
                || group >= descriptor.first_group + descriptor.value_count
            {
                return 0.0;
            }
            let local = group - descriptor.first_group;
            let mut encoded = [0u8; 8];
            encoded.copy_from_slice(&raw_values[local * 8..local * 8 + 8]);
            f64::from_le_bytes(encoded)
        };
        let (one_group, fission_average) = collapse_one_row(
            &descriptor.row,
            prepared.header.group_count,
            &prepared.boundaries_ev,
            phi,
            window,
            cross_section,
        )?;
        one_group_barns.push(one_group);
        fission_average_energy_ev.push(fission_average.unwrap_or(0.0));
        fission_average_present.push(fission_average.is_some());
    }

    let row_count = prepared.header.row_count;
    let group_count = prepared.header.group_count;
    let bounds_count = prepared.header.bounds_count;
    let bounds_offset = COLLAPSED_HEADER_BYTES as u64;
    let flux_offset = checked_add(
        bounds_offset,
        checked_mul(bounds_count as u64, 8, "collapsed boundaries")?,
        "collapsed flux offset",
    )?;
    let rows_offset = checked_add(
        flux_offset,
        checked_mul(group_count as u64, 8, "collapsed flux")?,
        "collapsed row offset",
    )?;
    let collapsed_offset = checked_add(
        rows_offset,
        checked_mul(
            row_count as u64,
            COLLAPSED_ROW_BYTES as u64,
            "collapsed rows",
        )?,
        "collapsed value offset",
    )?;
    let fission_offset = checked_add(
        collapsed_offset,
        checked_mul(row_count as u64, 8, "collapsed values")?,
        "fission-energy offset",
    )?;
    let presence_offset = checked_add(
        fission_offset,
        checked_mul(row_count as u64, 8, "fission-energy values")?,
        "fission-presence offset",
    )?;
    let payload_end = checked_add(presence_offset, row_count as u64, "collapsed payload end")?;
    let header = CollapsedHeader {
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
        artifact_len: checked_add(payload_end, TRAILER_BYTES as u64, "artifact length")?,
        library_sha256,
        index_sha256,
        flux_sha256: flux_sha256(phi),
        prepared_sha256: prepared.integrity_sha256,
    };
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|error| format!("cannot create {}: {error}", output.display()))?;
    file.write_all(&collapsed_header_bytes(&header)?)
        .map_err(|error| format!("cannot write {} header: {error}", output.display()))?;
    for value in &prepared.boundaries_ev {
        file.write_all(&value.to_le_bytes())
            .map_err(|error| format!("cannot write {} boundaries: {error}", output.display()))?;
    }
    for value in phi {
        file.write_all(&value.to_le_bytes())
            .map_err(|error| format!("cannot write {} flux: {error}", output.display()))?;
    }
    for descriptor in &prepared.descriptors {
        write_collapsed_row(&mut file, &descriptor.row)
            .map_err(|error| format!("cannot write {} rows: {error}", output.display()))?;
    }
    for value in &one_group_barns {
        file.write_all(&value.to_le_bytes()).map_err(|error| {
            format!(
                "cannot write {} collapsed values: {error}",
                output.display()
            )
        })?;
    }
    for value in &fission_average_energy_ev {
        file.write_all(&value.to_le_bytes()).map_err(|error| {
            format!(
                "cannot write {} fission energies: {error}",
                output.display()
            )
        })?;
    }
    for present in &fission_average_present {
        file.write_all(&[u8::from(*present)]).map_err(|error| {
            format!(
                "cannot write {} fission presence: {error}",
                output.display()
            )
        })?;
    }
    append_integrity_trailer(&mut file, output, payload_end)?;
    Ok(())
}

pub(super) fn read_collapsed_rows(
    file: &mut File,
    header: &CollapsedHeader,
    path: &Path,
) -> Result<Vec<Row>, String> {
    file.seek(SeekFrom::Start(header.rows_offset))
        .map_err(|error| format!("cannot seek {} rows: {error}", path.display()))?;
    let mut rows = Vec::new();
    rows.try_reserve_exact(header.row_count)
        .map_err(|error| format!("cannot allocate collapsed rows: {error}"))?;
    let mut raw = [0u8; COLLAPSED_ROW_BYTES];
    for source_row in 0..header.row_count {
        file.read_exact(&mut raw).map_err(|error| {
            format!(
                "cannot read {} collapsed row {source_row}: {error}",
                path.display()
            )
        })?;
        let mut reader = HeaderReader::new(&raw);
        rows.push(Row {
            target: usize_from_u64(reader.u64("target index")?, "target index")?,
            mt: reader.i32("MT")?,
            zap: reader.i32("ZAP")?,
            lfs: reader.i32("LFS")?,
            lmf: reader.i32("LMF")?,
        });
    }
    Ok(rows)
}

pub(super) fn read_collapsed_artifact(
    path: &Path,
    expected_library_sha256: &[u8; 32],
    expected_index_sha256: &[u8; 32],
    expected_phi: &[f64],
) -> Result<CollapsedLibrary, String> {
    let mut file = verify_regular_file(path)?;
    let header_bytes = read_fixed_header(&mut file, COLLAPSED_HEADER_BYTES, path)?;
    let header = parse_collapsed_header(&header_bytes, path)?;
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
    let expected_flux_sha256 = flux_sha256(expected_phi);
    if header.flux_sha256 != expected_flux_sha256 {
        return Err(format!(
            "prepared cache artifact {} belongs to a different flux spectrum",
            path.display()
        ));
    }
    verify_integrity(&mut file, path, header.payload_end, header.artifact_len)?;
    let boundaries_ev = read_f64_at(
        &mut file,
        header.bounds_offset,
        header.bounds_count,
        path,
        "boundaries",
    )?;
    validate_boundaries(&boundaries_ev)?;
    let flux = read_f64_at(
        &mut file,
        header.flux_offset,
        header.group_count,
        path,
        "flux",
    )?;
    if flux.len() != expected_phi.len()
        || flux
            .iter()
            .zip(expected_phi)
            .any(|(stored, expected)| stored.to_bits() != expected.to_bits())
    {
        return Err(format!(
            "prepared cache artifact {} flux bits do not match its requested spectrum",
            path.display()
        ));
    }
    if flux.iter().any(|value| *value < 0.0) {
        return Err(format!(
            "prepared cache artifact {} contains a negative flux",
            path.display()
        ));
    }
    let rows = read_collapsed_rows(&mut file, &header, path)?;
    let one_group_barns = read_f64_at(
        &mut file,
        header.collapsed_offset,
        header.row_count,
        path,
        "collapsed cross sections",
    )?;
    if one_group_barns.iter().any(|value| *value < 0.0) {
        return Err(format!(
            "prepared cache artifact {} contains a negative collapsed cross section",
            path.display()
        ));
    }
    let fission_average_energy_ev = read_f64_at(
        &mut file,
        header.fission_offset,
        header.row_count,
        path,
        "fission-average energies",
    )?;
    file.seek(SeekFrom::Start(header.presence_offset))
        .map_err(|error| format!("cannot seek {} fission presence: {error}", path.display()))?;
    let mut presence = vec![0u8; header.row_count];
    file.read_exact(&mut presence)
        .map_err(|error| format!("cannot read {} fission presence: {error}", path.display()))?;
    if presence.iter().any(|value| !matches!(value, 0 | 1)) {
        return Err(format!(
            "prepared cache artifact {} has an invalid fission-presence value",
            path.display()
        ));
    }
    for (source_row, ((row, energy), present)) in rows
        .iter()
        .zip(&fission_average_energy_ev)
        .zip(&presence)
        .enumerate()
    {
        if *present == 1 {
            if row.mt != 18 || row.zap != 0 || *energy <= 0.0 {
                return Err(format!(
                    "prepared cache artifact {} has an invalid fission-energy record at row {source_row}",
                    path.display()
                ));
            }
        } else if energy.to_bits() != 0 {
            return Err(format!(
                "prepared cache artifact {} has an unmarked fission energy at row {source_row}",
                path.display()
            ));
        }
    }
    let library = CollapsedLibrary {
        rows,
        group_count: header.group_count,
        boundaries_ev,
        flux,
        one_group_barns,
        fission_average_energy_ev,
        fission_average_present: presence.into_iter().map(|value| value == 1).collect(),
    };
    library.validate_flux(expected_phi)?;
    Ok(library)
}

pub(super) fn materialize_prepared(
    mut archive: PreparedArchive,
    targets: Option<&BTreeSet<usize>>,
    path: &Path,
) -> Result<PreparedLibrary, String> {
    let selected_count = archive
        .descriptors
        .iter()
        .filter(|descriptor| targets.is_none_or(|targets| targets.contains(&descriptor.row.target)))
        .count();
    let selected_values = archive
        .descriptors
        .iter()
        .filter(|descriptor| targets.is_none_or(|targets| targets.contains(&descriptor.row.target)))
        .try_fold(0usize, |total, descriptor| {
            total
                .checked_add(descriptor.value_count)
                .ok_or("selected prepared value count overflows")
        })?;
    let mut rows = Vec::new();
    let mut spans = Vec::new();
    rows.try_reserve_exact(selected_count)
        .map_err(|error| format!("cannot allocate selected prepared rows: {error}"))?;
    spans
        .try_reserve_exact(selected_count)
        .map_err(|error| format!("cannot allocate selected prepared spans: {error}"))?;
    let mut values = Vec::new();
    values
        .try_reserve_exact(selected_values)
        .map_err(|error| format!("cannot allocate selected prepared values: {error}"))?;

    if let Some(targets) = targets {
        for (source_row, descriptor) in archive.descriptors.iter().enumerate() {
            if !targets.contains(&descriptor.row.target) {
                continue;
            }
            let local_offset = values.len();
            if descriptor.value_count > 0 {
                let byte_offset = checked_add(
                    archive.header.values_offset,
                    checked_mul(descriptor.value_index as u64, 8, "selected value offset")?,
                    "selected value offset",
                )?;
                archive
                    .file
                    .seek(SeekFrom::Start(byte_offset))
                    .map_err(|error| {
                        format!(
                            "cannot seek {} selected row {source_row}: {error}",
                            path.display()
                        )
                    })?;
                let selected = library::read_f64_values(&mut archive.file, descriptor.value_count)
                    .map_err(|error| {
                        format!(
                            "cannot read {} selected row {source_row}: {error}",
                            path.display()
                        )
                    })?;
                if selected
                    .iter()
                    .any(|value| !value.is_finite() || *value < 0.0)
                {
                    return Err(format!(
                        "prepared cache artifact {} selected row {source_row} contains a nonfinite or negative cross section",
                        path.display()
                    ));
                }
                values.extend(selected);
            }
            rows.push(descriptor.row);
            spans.push(PreparedSpan {
                source_row,
                first_group: descriptor.first_group,
                value_count: descriptor.value_count,
                value_offset: local_offset,
            });
        }
    } else {
        archive
            .file
            .seek(SeekFrom::Start(archive.header.values_offset))
            .map_err(|error| format!("cannot seek {} values: {error}", path.display()))?;
        values = library::read_f64_values(&mut archive.file, archive.header.value_count)
            .map_err(|error| format!("cannot read {} values: {error}", path.display()))?;
        if values
            .iter()
            .any(|value| !value.is_finite() || *value < 0.0)
        {
            return Err(format!(
                "prepared cache artifact {} contains a nonfinite or negative cross section",
                path.display()
            ));
        }
        for (source_row, descriptor) in archive.descriptors.iter().enumerate() {
            rows.push(descriptor.row);
            spans.push(PreparedSpan {
                source_row,
                first_group: descriptor.first_group,
                value_count: descriptor.value_count,
                value_offset: descriptor.value_index,
            });
        }
    }
    Ok(PreparedLibrary {
        rows,
        spans,
        values,
        group_count: archive.header.group_count,
        boundaries_ev: archive.boundaries_ev,
        source_row_count: archive.header.row_count,
    })
}
