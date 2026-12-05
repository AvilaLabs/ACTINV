//! Scanning an interrupted mesh output for the prefix a resumed run can keep.

use std::fs::File;
use std::io::{BufRead, Seek, SeekFrom};
use std::path::Path;

/// A completed cell record's byte offset inside an existing output prefix.
#[derive(Debug)]
pub(super) struct ResumePrefix {
    /// Byte offset to resume writing at (end of the last complete record).
    pub(super) offset: u64,
    /// Per-completed-cell record offsets, indexed by ordinal.
    pub(super) cell_offsets: Vec<u64>,
    /// Per-completed-cell `result.pruned_states`, indexed by ordinal.
    pub(super) pruned_states: Vec<u64>,
}

/// Scan an existing mesh output for the resumable prefix: byte-identical
/// header, then complete in-order cell records. Returns `None` when the file
/// already carries a footer (the run is complete).
pub(super) fn resume_scan(
    output: &Path,
    expected_header: &[u8],
) -> Result<Option<ResumePrefix>, String> {
    let read_error =
        |error: std::io::Error| format!("cannot read mesh output {}: {error}", output.display());
    // Stream the prefix line by line: a nearly complete large mesh output can be
    // many GB, and this pre-pass runs before any memory guard can see it.
    let mut reader = std::io::BufReader::new(File::open(output).map_err(read_error)?);
    let mut line = Vec::new();
    let header_len = reader.read_until(b'\n', &mut line).map_err(read_error)?;
    if header_len == 0 {
        return Ok(Some(ResumePrefix {
            offset: 0,
            cell_offsets: Vec::new(),
            pruned_states: Vec::new(),
        }));
    }
    if !line.ends_with(b"\n") {
        return Err("mesh output contains no complete header line".into());
    }
    if line != expected_header {
        return Err(
            "mesh output header does not match this spec's fingerprint; refusing to resume".into(),
        );
    }
    let mut position = header_len as u64;
    let mut offset = position;
    let mut cell_offsets: Vec<u64> = Vec::new();
    let mut pruned_states: Vec<u64> = Vec::new();
    loop {
        line.clear();
        let read = reader.read_until(b'\n', &mut line).map_err(read_error)?;
        if read == 0 {
            break;
        }
        let line_start = position;
        position += read as u64;
        if !line.ends_with(b"\n") {
            // Truncated tail from an interrupted write: resume after the
            // last complete record.
            break;
        }
        let at_end = reader.fill_buf().map_err(read_error)?.is_empty();
        let value: serde_json::Value = match serde_json::from_slice(&line[..line.len() - 1]) {
            Ok(value) => value,
            Err(_) if at_end => break,
            Err(_) => {
                return Err(format!(
                    "mesh output contains a corrupt record at completed cell {}",
                    cell_offsets.len()
                ))
            }
        };
        match value.get("record").and_then(serde_json::Value::as_str) {
            Some("cell") => {
                if value.get("ordinal").and_then(serde_json::Value::as_u64)
                    != Some(cell_offsets.len() as u64)
                {
                    return Err(format!(
                        "mesh output cell ordinal out of order at completed cell {}",
                        cell_offsets.len()
                    ));
                }
                let pruned = value
                    .get("result")
                    .and_then(|result| result.get("pruned_states"))
                    .and_then(serde_json::Value::as_u64)
                    .ok_or("mesh output cell record lacks result.pruned_states")?;
                cell_offsets.push(line_start);
                pruned_states.push(pruned);
                offset = position;
            }
            Some("footer") => return Ok(None),
            _ => {
                return Err(format!(
                    "mesh output contains an unrecognized record before completion at cell {}",
                    cell_offsets.len()
                ))
            }
        }
    }
    Ok(Some(ResumePrefix {
        offset,
        cell_offsets,
        pruned_states,
    }))
}

/// Re-read a completed cell's `result` object from a resumable prefix, for
/// seeding the grouping memo so a resumed run's reuse accounting and emitted
/// bytes match an uninterrupted run.
pub(super) fn read_prefix_result(
    file: &mut File,
    cell_offsets: &[u64],
    ordinal: u64,
) -> Result<String, String> {
    let offset = *cell_offsets
        .get(ordinal as usize)
        .ok_or_else(|| format!("completed cell {ordinal} has no recorded offset"))?;
    file.seek(SeekFrom::Start(offset))
        .map_err(|error| error.to_string())?;
    // One buffered read instead of a syscall per byte; every call seeks first.
    let mut line = Vec::new();
    std::io::BufReader::new(&mut *file)
        .read_until(b'\n', &mut line)
        .map_err(|error| error.to_string())?;
    if line.last() == Some(&b'\n') {
        line.pop();
    }
    let value: serde_json::Value =
        serde_json::from_slice(&line).map_err(|error| format!("prefix cell {ordinal}: {error}"))?;
    let result = value
        .get("result")
        .ok_or_else(|| format!("prefix cell {ordinal} has no result field"))?;
    serde_json::to_string(result).map_err(|error| error.to_string())
}
