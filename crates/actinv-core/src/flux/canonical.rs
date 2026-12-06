//! Canonical `actinv-flux-1` stream: validation, writer, reader, file hashing and atomic output.

use super::*;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Neumaier {
    sum: f64,
    correction: f64,
}

impl Neumaier {
    pub(super) fn add(&mut self, value: f64) {
        let next = self.sum + value;
        if self.sum.abs() >= value.abs() {
            self.correction += (self.sum - next) + value;
        } else {
            self.correction += (value - next) + self.sum;
        }
        self.sum = next;
    }

    pub(super) fn total(self) -> f64 {
        self.sum + self.correction
    }
}

pub(super) fn compensated(values: &[f64]) -> f64 {
    let mut sum = Neumaier::default();
    for &value in values {
        sum.add(value);
    }
    sum.total()
}

pub(super) fn relative_difference(a: f64, b: f64) -> f64 {
    (a - b).abs() / a.abs().max(b.abs()).max(f64::MIN_POSITIVE)
}

pub(super) fn valid_hash(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(super) fn validate_boundaries(boundaries: &[f64]) -> Result<(), String> {
    if boundaries.len() < 2
        || boundaries
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0)
        || boundaries.windows(2).any(|pair| pair[1] <= pair[0])
    {
        return Err("energy boundaries must be finite, positive and strictly increasing".into());
    }
    Ok(())
}

/// Imported structured meshes above this many cells are refused: the executed scale
/// evidence is 20,000 cells, and a corrupt or hostile header must not size allocations.
pub const MAX_IMPORTED_MESH_CELLS: usize = 100_000_000;

/// Overflow-checked cell count of an imported mesh, bounded by `MAX_IMPORTED_MESH_CELLS`.
pub(super) fn checked_cell_count(dimension: &[usize; 3], source: &str) -> Result<usize, String> {
    dimension
        .iter()
        .try_fold(1usize, |cells, &axis| cells.checked_mul(axis))
        .filter(|&cells| cells <= MAX_IMPORTED_MESH_CELLS)
        .ok_or_else(|| {
            format!(
                "{source} dimensions {dimension:?} exceed the {MAX_IMPORTED_MESH_CELLS}-cell import cap"
            )
        })
}

pub(super) fn validate_geometry(geometry: &FluxGeometry) -> Result<(), String> {
    if !matches!(geometry.kind.as_str(), "regular" | "rectilinear") {
        return Err(format!(
            "unsupported canonical geometry kind '{}'",
            geometry.kind
        ));
    }
    for axis in 0..3 {
        let values = &geometry.axis_boundaries_cm[axis];
        if geometry.dimension[axis] == 0 || values.len() != geometry.dimension[axis] + 1 {
            return Err(format!(
                "geometry axis {axis} has {} boundaries for dimension {}",
                values.len(),
                geometry.dimension[axis]
            ));
        }
        if values.iter().any(|value| !value.is_finite())
            || values.windows(2).any(|pair| pair[1] <= pair[0])
        {
            return Err(format!(
                "geometry axis {axis} boundaries are not finite and increasing"
            ));
        }
    }
    let cells = geometry
        .dimension
        .iter()
        .try_fold(1u64, |n, value| n.checked_mul(*value as u64))
        .ok_or("geometry cell count overflows u64")?;
    if cells == 0 {
        return Err("geometry has no cells".into());
    }
    Ok(())
}

impl FluxHeader {
    /// Checks the header's record, schema, units, cell count, energy boundaries and source hashes,
    /// returning the reason when one fails.
    pub fn validate(&self) -> Result<(), String> {
        if self.record != "header" || self.schema != FLUX_SCHEMA {
            return Err("canonical flux must begin with an actinv-flux-1 header".into());
        }
        if self.flux_units != FLUX_UNITS && self.flux_units != PARTICLE_FLUX_UNITS {
            return Err(format!(
                "unsupported canonical flux units '{}'",
                self.flux_units
            ));
        }
        if self.cell_count == 0 {
            return Err("canonical flux declares zero cells".into());
        }
        validate_boundaries(&self.energy_boundaries_eV)?;
        if self.source.format.is_empty()
            || self.source.path.is_empty()
            || !valid_hash(&self.source.sha256)
        {
            return Err("canonical source needs format, path and a 64-digit SHA-256".into());
        }
        if self
            .source
            .auxiliary_inputs
            .iter()
            .any(|item| item.path.is_empty() || !valid_hash(&item.sha256))
        {
            return Err("canonical auxiliary input needs path and a 64-digit SHA-256".into());
        }
        if let Some(geometry) = &self.geometry {
            validate_geometry(geometry)?;
            let count = geometry.dimension.iter().product::<usize>() as u64;
            if count != self.cell_count {
                return Err(format!(
                    "geometry contains {count} cells but header declares {}",
                    self.cell_count
                ));
            }
        }
        if let Some(floor) = &self.energy_floor {
            if floor.original_lower_eV != 0.0
                || !floor.substituted_lower_eV.is_finite()
                || floor.substituted_lower_eV <= 0.0
                || floor.substituted_lower_eV != self.energy_boundaries_eV[0]
            {
                return Err("invalid canonical zero-energy floor record".into());
            }
        }
        Ok(())
    }
}

pub(super) fn validate_cell(
    header: &FluxHeader,
    cell: &FluxCell,
    ordinal: u64,
) -> Result<(), String> {
    if cell.record != "cell" || cell.ordinal != ordinal || cell.id.is_empty() {
        return Err(format!(
            "invalid or out-of-order canonical cell at ordinal {ordinal}"
        ));
    }
    let groups = header.energy_boundaries_eV.len() - 1;
    if cell.flux_per_group.len() != groups {
        return Err(format!(
            "cell {} has {} flux values; header requires {groups}",
            cell.id,
            cell.flux_per_group.len()
        ));
    }
    if cell
        .flux_per_group
        .iter()
        .any(|value| !value.is_finite() || *value < 0.0)
    {
        return Err(format!("cell {} has nonfinite or negative flux", cell.id));
    }
    if let Some(errors) = &cell.relative_error {
        if errors.len() != groups
            || errors
                .iter()
                .any(|value| !value.is_finite() || *value < 0.0)
        {
            return Err(format!("cell {} has invalid relative errors", cell.id));
        }
    }
    if cell
        .volume_cm3
        .is_some_and(|value| !value.is_finite() || value <= 0.0)
    {
        return Err(format!("cell {} has invalid volume", cell.id));
    }
    if let Some(index) = cell.index {
        if index.contains(&0) {
            return Err(format!("cell {} has a zero spatial index", cell.id));
        }
        if let Some(geometry) = &header.geometry {
            if (0..3).any(|axis| index[axis] > geometry.dimension[axis]) {
                return Err(format!("cell {} index lies outside the geometry", cell.id));
            }
        }
    }
    if let Some(bounds) = cell.bounds_cm {
        if bounds.iter().flatten().any(|value| !value.is_finite())
            || bounds.iter().any(|pair| pair[1] <= pair[0])
        {
            return Err(format!("cell {} has invalid spatial bounds", cell.id));
        }
    }
    let total = compensated(&cell.flux_per_group);
    if !cell.flux_total.is_finite() || relative_difference(total, cell.flux_total) > 1e-12 {
        return Err(format!(
            "cell {} flux_total does not equal its group sum: {} vs {}",
            cell.id, cell.flux_total, total
        ));
    }
    Ok(())
}

pub(super) struct CanonicalWriter<W: Write> {
    output: W,
    header: FluxHeader,
    next_ordinal: u64,
    sum: Neumaier,
    volume_sum: Neumaier,
    all_volumes: bool,
    seen_ids: HashSet<String>,
}

impl<W: Write> CanonicalWriter<W> {
    pub(super) fn new(mut output: W, header: FluxHeader) -> Result<Self, String> {
        header.validate()?;
        serde_json::to_writer(&mut output, &header).map_err(|error| error.to_string())?;
        output.write_all(b"\n").map_err(|error| error.to_string())?;
        Ok(Self {
            output,
            header,
            next_ordinal: 0,
            sum: Neumaier::default(),
            volume_sum: Neumaier::default(),
            all_volumes: true,
            seen_ids: HashSet::new(),
        })
    }

    pub(super) fn write_cell(&mut self, mut cell: FluxCell) -> Result<(), String> {
        cell.record = "cell".into();
        cell.ordinal = self.next_ordinal;
        cell.flux_total = compensated(&cell.flux_per_group);
        validate_cell(&self.header, &cell, self.next_ordinal)?;
        if !self.seen_ids.insert(cell.id.clone()) {
            return Err(format!("duplicate canonical cell ID '{}'", cell.id));
        }
        self.sum.add(cell.flux_total);
        match cell.volume_cm3 {
            Some(volume) => self.volume_sum.add(cell.flux_total * volume),
            None => self.all_volumes = false,
        }
        serde_json::to_writer(&mut self.output, &cell).map_err(|error| error.to_string())?;
        self.output
            .write_all(b"\n")
            .map_err(|error| error.to_string())?;
        self.next_ordinal += 1;
        Ok(())
    }

    pub(super) fn finish(
        mut self,
        source_total_checks_max_relative_error: Option<f64>,
    ) -> Result<FluxFooter, String> {
        if self.next_ordinal != self.header.cell_count {
            return Err(format!(
                "wrote {} canonical cells; header declares {}",
                self.next_ordinal, self.header.cell_count
            ));
        }
        if source_total_checks_max_relative_error
            .is_some_and(|value| !value.is_finite() || value < 0.0)
        {
            return Err("invalid source total check".into());
        }
        let footer = FluxFooter {
            record: "footer".into(),
            cell_count: self.next_ordinal,
            flux_sum_over_cells: self.sum.total(),
            volume_integrated_flux: self.all_volumes.then(|| self.volume_sum.total()),
            source_total_checks_max_relative_error,
        };
        serde_json::to_writer(&mut self.output, &footer).map_err(|error| error.to_string())?;
        self.output
            .write_all(b"\n")
            .map_err(|error| error.to_string())?;
        self.output.flush().map_err(|error| error.to_string())?;
        Ok(footer)
    }
}

#[derive(Debug, Clone)]
pub(super) struct FileSnapshot {
    length: u64,
    modified_ns: u128,
    pub(super) sha256: String,
}

pub(super) fn metadata_signature(path: &Path) -> Result<(u64, u128), String> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| format!("cannot stat {}: {error}", path.display()))?;
    let modified_ns = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_nanos());
    Ok((metadata.len(), modified_ns))
}

pub(super) fn hash_snapshot(path: &Path) -> Result<FileSnapshot, String> {
    let (length, modified_ns) = metadata_signature(path)?;
    let mut file =
        File::open(path).map_err(|error| format!("cannot hash {}: {error}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 1024 * 1024];
    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|error| format!("cannot hash {}: {error}", path.display()))?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    let snapshot = FileSnapshot {
        length,
        modified_ns,
        sha256: format!("{:x}", hasher.finalize()),
    };
    ensure_unchanged(path, &snapshot)?;
    Ok(snapshot)
}

pub(super) fn ensure_unchanged(path: &Path, snapshot: &FileSnapshot) -> Result<(), String> {
    let (length, modified_ns) = metadata_signature(path)?;
    if length != snapshot.length || modified_ns != snapshot.modified_ns {
        return Err(format!("input changed while importing: {}", path.display()));
    }
    Ok(())
}

/// The SHA-256 of a file's contents as a hex string.
pub fn sha256_file(path: impl AsRef<Path>) -> Result<String, String> {
    Ok(hash_snapshot(path.as_ref())?.sha256)
}

pub(super) fn temporary_sibling(output: &Path) -> Result<PathBuf, String> {
    let name = output
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| format!("invalid output path {}", output.display()))?;
    let parent = output.parent().unwrap_or_else(|| Path::new("."));
    for sequence in 0..1000u32 {
        let candidate = parent.join(format!(
            ".{name}.actinv-{}-{sequence}.tmp",
            std::process::id()
        ));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err(format!(
        "cannot allocate a temporary sibling for {}",
        output.display()
    ))
}

pub(crate) fn atomic_output<T>(
    output: &Path,
    operation: impl FnOnce(BufWriter<File>) -> Result<T, String>,
) -> Result<T, String> {
    let temporary = temporary_sibling(output)?;
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| format!("cannot create {}: {error}", temporary.display()))?;
    let result = operation(BufWriter::new(file));
    match result {
        Ok(value) => {
            std::fs::rename(&temporary, output).map_err(|error| {
                let _ = std::fs::remove_file(&temporary);
                format!("cannot publish {}: {error}", output.display())
            })?;
            Ok(value)
        }
        Err(error) => {
            let _ = std::fs::remove_file(&temporary);
            Err(error)
        }
    }
}

/// A reader over a canonical flux file: the parsed header, then cells in chunks, then the footer.
pub struct FluxStream {
    reader: BufReader<File>,
    pub header: FluxHeader,
    next_ordinal: u64,
    sum: Neumaier,
    volume_sum: Neumaier,
    all_volumes: bool,
    footer: Option<FluxFooter>,
    line_number: usize,
    seen_ids: HashSet<String>,
}

impl FluxStream {
    /// Opens a canonical flux file and reads its header.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let file = File::open(path)
            .map_err(|error| format!("cannot open canonical flux {}: {error}", path.display()))?;
        let mut reader = BufReader::new(file);
        let mut line = String::new();
        if reader
            .read_line(&mut line)
            .map_err(|error| error.to_string())?
            == 0
        {
            return Err("canonical flux is empty".into());
        }
        let header: FluxHeader = serde_json::from_str(line.trim_end())
            .map_err(|error| format!("canonical header: {error}"))?;
        header.validate()?;
        Ok(Self {
            reader,
            header,
            next_ordinal: 0,
            sum: Neumaier::default(),
            volume_sum: Neumaier::default(),
            all_volumes: true,
            footer: None,
            line_number: 1,
            seen_ids: HashSet::new(),
        })
    }

    /// Reads up to `limit` cells; an empty chunk means the footer has been reached.
    pub fn read_chunk(&mut self, limit: usize) -> Result<Vec<FluxCell>, String> {
        if limit == 0 {
            return Err("canonical chunk size must be positive".into());
        }
        if self.footer.is_some() {
            return Ok(Vec::new());
        }
        let mut cells = Vec::with_capacity(limit);
        while cells.len() < limit {
            let mut line = String::new();
            let bytes = self
                .reader
                .read_line(&mut line)
                .map_err(|error| error.to_string())?;
            if bytes == 0 {
                return Err("canonical flux ended before its footer".into());
            }
            self.line_number += 1;
            if line.trim().is_empty() {
                return Err(format!(
                    "blank canonical record at line {}",
                    self.line_number
                ));
            }
            let value: serde_json::Value = serde_json::from_str(line.trim_end())
                .map_err(|error| format!("canonical line {}: {error}", self.line_number))?;
            match value.get("record").and_then(serde_json::Value::as_str) {
                Some("cell") => {
                    let cell: FluxCell = serde_json::from_value(value).map_err(|error| {
                        format!("canonical cell line {}: {error}", self.line_number)
                    })?;
                    validate_cell(&self.header, &cell, self.next_ordinal)?;
                    if !self.seen_ids.insert(cell.id.clone()) {
                        return Err(format!("duplicate canonical cell ID '{}'", cell.id));
                    }
                    self.sum.add(cell.flux_total);
                    match cell.volume_cm3 {
                        Some(volume) => self.volume_sum.add(cell.flux_total * volume),
                        None => self.all_volumes = false,
                    }
                    self.next_ordinal += 1;
                    if self.next_ordinal > self.header.cell_count {
                        return Err("canonical flux contains more cells than declared".into());
                    }
                    cells.push(cell);
                }
                Some("footer") => {
                    let footer: FluxFooter = serde_json::from_value(value)
                        .map_err(|error| format!("canonical footer: {error}"))?;
                    self.validate_footer(&footer)?;
                    self.footer = Some(footer);
                    break;
                }
                Some(record) => return Err(format!("unknown canonical record '{record}'")),
                None => {
                    return Err(format!(
                        "canonical line {} has no record type",
                        self.line_number
                    ))
                }
            }
        }
        Ok(cells)
    }

    fn validate_footer(&mut self, footer: &FluxFooter) -> Result<(), String> {
        if footer.record != "footer"
            || footer.cell_count != self.next_ordinal
            || footer.cell_count != self.header.cell_count
        {
            return Err("canonical footer cell count does not close the header and records".into());
        }
        if relative_difference(footer.flux_sum_over_cells, self.sum.total()) > 1e-12 {
            return Err("canonical footer flux sum does not close the cell records".into());
        }
        match (footer.volume_integrated_flux, self.all_volumes) {
            (Some(value), true) if relative_difference(value, self.volume_sum.total()) <= 1e-12 => {
            }
            (None, false) => {}
            _ => return Err("canonical footer volume-integrated total is inconsistent".into()),
        }
        if footer
            .source_total_checks_max_relative_error
            .is_some_and(|value| !value.is_finite() || value < 0.0)
        {
            return Err("canonical footer contains an invalid source total check".into());
        }
        Ok(())
    }

    /// The footer, once the stream has read it.
    pub fn footer(&self) -> Option<&FluxFooter> {
        self.footer.as_ref()
    }

    /// Reads the remaining cells and checks the footer and the end of file, returning the footer.
    pub fn finish(mut self) -> Result<FluxFooter, String> {
        while self.footer.is_none() {
            let cells = self.read_chunk(1024)?;
            if cells.is_empty() && self.footer.is_none() {
                return Err("canonical flux did not produce a footer".into());
            }
        }
        let mut trailing = String::new();
        loop {
            trailing.clear();
            if self
                .reader
                .read_line(&mut trailing)
                .map_err(|error| error.to_string())?
                == 0
            {
                break;
            }
            if !trailing.trim().is_empty() {
                return Err("canonical flux has records after its footer".into());
            }
        }
        self.footer.ok_or_else(|| "canonical footer missing".into())
    }
}
