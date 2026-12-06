//! Hashing, checked arithmetic and integrity verification shared by the artifact readers and writers.

use super::*;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

pub(super) fn algorithm_sha256(label: &str) -> [u8; 32] {
    let digest = Sha256::digest(label.as_bytes());
    let mut output = [0u8; 32];
    output.copy_from_slice(&digest);
    output
}

pub(super) fn decode_sha256(value: &str, name: &str) -> Result<[u8; 32], String> {
    if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!("{name} must be exactly 64 hexadecimal digits"));
    }
    let mut output = [0u8; 32];
    for (position, slot) in output.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&value[position * 2..position * 2 + 2], 16)
            .map_err(|_| format!("{name} is not hexadecimal"))?;
    }
    Ok(output)
}

pub(super) fn encode_sha256(value: &[u8; 32]) -> String {
    value.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(super) fn file_sha256(path: &Path) -> Result<[u8; 32], String> {
    let mut file = File::open(path)
        .map_err(|error| format!("cannot open source {}: {error}", path.display()))?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|error| format!("cannot hash source {}: {error}", path.display()))?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    let mut output = [0u8; 32];
    output.copy_from_slice(&hash.finalize());
    Ok(output)
}

pub(super) fn verify_source_identity(path: &Path, expected: &[u8; 32]) -> Result<(), String> {
    let actual = file_sha256(path)?;
    if &actual != expected {
        return Err(format!(
            "activation library {} changed before or during prepared-cache creation: expected {}, computed {}",
            path.display(),
            encode_sha256(expected),
            encode_sha256(&actual)
        ));
    }
    Ok(())
}

#[derive(PartialEq, Eq)]
pub(super) struct SourceStamp {
    pub(super) bytes: u64,
    pub(super) modified_ns: Option<u128>,
}

pub(super) fn source_stamp(path: &Path) -> Result<SourceStamp, String> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| format!("cannot inspect source {}: {error}", path.display()))?;
    if !metadata.is_file() {
        return Err(format!(
            "activation library {} is not a regular file",
            path.display()
        ));
    }
    Ok(SourceStamp {
        bytes: metadata.len(),
        modified_ns: metadata
            .modified()
            .ok()
            .and_then(|value| value.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|value| value.as_nanos()),
    })
}

pub(super) fn flux_sha256(phi: &[f64]) -> [u8; 32] {
    let mut hash = Sha256::new();
    for value in phi {
        hash.update(value.to_le_bytes());
    }
    let mut output = [0u8; 32];
    output.copy_from_slice(&hash.finalize());
    output
}

pub(super) fn usize_from_u64(value: u64, field: &str) -> Result<usize, String> {
    usize::try_from(value).map_err(|_| format!("prepared artifact {field} exceeds usize"))
}

pub(super) fn u64_from_usize(value: usize, field: &str) -> Result<u64, String> {
    u64::try_from(value).map_err(|_| format!("prepared artifact {field} exceeds u64"))
}

pub(super) fn checked_add(left: u64, right: u64, field: &str) -> Result<u64, String> {
    left.checked_add(right)
        .ok_or_else(|| format!("prepared artifact {field} overflows"))
}

pub(super) fn checked_mul(left: u64, right: u64, field: &str) -> Result<u64, String> {
    left.checked_mul(right)
        .ok_or_else(|| format!("prepared artifact {field} overflows"))
}

pub(super) fn verify_regular_file(path: &Path) -> Result<File, String> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("cannot inspect {}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!(
            "prepared cache artifact {} is not a regular file",
            path.display()
        ));
    }
    File::open(path).map_err(|error| format!("cannot open {}: {error}", path.display()))
}

pub(super) fn verify_integrity(
    file: &mut File,
    path: &Path,
    payload_end: u64,
    artifact_len: u64,
) -> Result<[u8; 32], String> {
    let actual_len = file
        .metadata()
        .map_err(|error| format!("cannot stat {}: {error}", path.display()))?
        .len();
    if actual_len != artifact_len {
        return Err(format!(
            "prepared cache artifact {} length is {actual_len}, declared {artifact_len}",
            path.display()
        ));
    }
    if checked_add(payload_end, TRAILER_BYTES as u64, "integrity trailer")? != artifact_len {
        return Err(format!(
            "prepared cache artifact {} has an invalid integrity-trailer offset",
            path.display()
        ));
    }
    file.seek(SeekFrom::Start(payload_end))
        .map_err(|error| format!("cannot seek {} trailer: {error}", path.display()))?;
    let mut recorded = [0u8; 32];
    file.read_exact(&mut recorded)
        .map_err(|error| format!("cannot read {} integrity trailer: {error}", path.display()))?;
    file.seek(SeekFrom::Start(0))
        .map_err(|error| format!("cannot seek {}: {error}", path.display()))?;
    let mut remaining = payload_end;
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut hash = Sha256::new();
    while remaining > 0 {
        let count = usize::try_from(remaining.min(buffer.len() as u64))
            .map_err(|_| "integrity chunk exceeds usize")?;
        file.read_exact(&mut buffer[..count])
            .map_err(|error| format!("cannot hash {}: {error}", path.display()))?;
        hash.update(&buffer[..count]);
        remaining -= count as u64;
    }
    let computed = hash.finalize();
    if computed.as_slice() != recorded {
        return Err(format!(
            "prepared cache artifact {} failed its SHA-256 integrity trailer",
            path.display()
        ));
    }
    Ok(recorded)
}

pub(super) fn write_zeros(writer: &mut impl Write, bytes: u64) -> Result<(), String> {
    let buffer = [0u8; 64 * 1024];
    let mut remaining = bytes;
    while remaining > 0 {
        let count = usize::try_from(remaining.min(buffer.len() as u64))
            .map_err(|_| "zero-fill chunk exceeds usize")?;
        writer
            .write_all(&buffer[..count])
            .map_err(|error| format!("cannot write prepared placeholder: {error}"))?;
        remaining -= count as u64;
    }
    Ok(())
}

pub(super) fn append_integrity_trailer(
    file: &mut File,
    path: &Path,
    payload_end: u64,
) -> Result<[u8; 32], String> {
    file.flush()
        .map_err(|error| format!("cannot flush {}: {error}", path.display()))?;
    file.set_len(payload_end)
        .map_err(|error| format!("cannot size {}: {error}", path.display()))?;
    file.seek(SeekFrom::Start(0))
        .map_err(|error| format!("cannot seek {}: {error}", path.display()))?;
    let mut remaining = payload_end;
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut hash = Sha256::new();
    while remaining > 0 {
        let count = usize::try_from(remaining.min(buffer.len() as u64))
            .map_err(|_| "integrity chunk exceeds usize")?;
        file.read_exact(&mut buffer[..count])
            .map_err(|error| format!("cannot hash {}: {error}", path.display()))?;
        hash.update(&buffer[..count]);
        remaining -= count as u64;
    }
    let digest = hash.finalize();
    let mut output = [0u8; 32];
    output.copy_from_slice(&digest);
    file.seek(SeekFrom::Start(payload_end))
        .map_err(|error| format!("cannot seek {} trailer: {error}", path.display()))?;
    file.write_all(&output)
        .map_err(|error| format!("cannot write {} integrity trailer: {error}", path.display()))?;
    file.sync_all()
        .map_err(|error| format!("cannot sync {}: {error}", path.display()))?;
    Ok(output)
}
