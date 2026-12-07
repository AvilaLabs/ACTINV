//! MF=32 resonance-parameter capture covariances, appended to a covariance sidecar as `RelativeFactor` blocks.
//!
//! TENDL-2025 puts resonance-range capture uncertainty in MF=32, which the MF=33 sidecar never held.
//! `scripts/mf32/errorr.py` processes it with NJOY ERRORR into, per nuclide, a relative capture (MT=102) covariance
//! on the CCFE-709 groups stored as a factor F (groups x rank). The merged file is an `.npz` with `group_bounds.npy`
//! and, per nuclide key `{za}_{liso}`, `first_group.npy` (int64 scalar) and `factor.npy` (float64, C order, one row per
//! group from `first_group`), with a `.json` report of the same stem beside it.

use super::*;

const CAPTURE_MT: i32 = 102;
/// Relative tolerance between the capture file's group boundaries and the activation library's.
const BOUNDS_TOLERANCE: f64 = 1e-12;

#[derive(Debug, Deserialize)]
struct CaptureReport {
    npz_sha256: String,
    records: Vec<CaptureRecord>,
}

#[derive(Debug, Deserialize)]
struct CaptureRecord {
    file: String,
    za: i32,
    liso: i32,
    status: String,
    #[serde(default)]
    first_group: Option<usize>,
    #[serde(default)]
    source_sha256: Option<String>,
}

/// One nuclide's capture factor with the identity of the evaluation it was processed from.
#[derive(Clone, Debug)]
pub(super) struct CaptureBlock {
    pub(super) file: String,
    pub(super) za: i32,
    pub(super) liso: i32,
    pub(super) source_sha256: String,
    pub(super) first_group: usize,
    pub(super) rows: usize,
    pub(super) rank: usize,
    /// Row-major `rows` x `rank`; row `i` is activation group `first_group + i`. Relative covariance is F F^T.
    pub(super) values: Vec<f64>,
}

impl CaptureBlock {
    fn label(&self) -> String {
        format!("{}_{} ({})", self.za, self.liso, self.file)
    }
}

/// How many blocks `append_blocks` appended and how many it skipped for IRDFF-II.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct CaptureCounts {
    pub(super) appended: usize,
    pub(super) skipped_irdff: usize,
}

/// Appends each block as a (target, MT=102, MT1=102) `RelativeFactor` component on the CCFE group boundaries it
/// spans, and updates that target's index entry.
///
/// A target in `replaced_capture`, whose MT=102 MF=33 section `--mf33-from` replaced (with IRDFF-II's dosimetry
/// covariance, which covers the resonance range), is skipped. Every block's `file` and `source_sha256` must equal its target's,
/// because the factor has to come from the evaluation the activation library was built from.
pub(super) fn append_blocks(
    library: &mut CovarianceLibrary,
    known_grids: &mut BTreeMap<Vec<u64>, usize>,
    targets: &mut [CovarianceTargetIndex],
    bounds: &[f64],
    replaced_capture: &BTreeSet<usize>,
    mut blocks: Vec<CaptureBlock>,
) -> Result<CaptureCounts, String> {
    let ngroups = bounds.len().saturating_sub(1);
    blocks.sort_by_key(|block| (block.za, block.liso));
    if let Some(pair) = blocks
        .windows(2)
        .find(|pair| (pair[0].za, pair[0].liso) == (pair[1].za, pair[1].liso))
    {
        return Err(format!("MF=32 capture lists {} twice", pair[0].label()));
    }
    let position_of: BTreeMap<(i32, i32), usize> = targets
        .iter()
        .enumerate()
        .map(|(position, target)| ((target.za, target.liso), position))
        .collect();
    let mut counts = CaptureCounts::default();
    for block in blocks {
        let label = block.label();
        if block.rows == 0
            || block.rank == 0
            || block
                .first_group
                .checked_add(block.rows)
                .is_none_or(|end| end > ngroups)
            || block.values.len() != block.rows * block.rank
            || block.values.iter().any(|value| !value.is_finite())
        {
            return Err(format!(
                "MF=32 capture factor for {label} is empty, outside the {ngroups} activation groups (first group {}, {} rows), or not finite",
                block.first_group, block.rows
            ));
        }
        let position = *position_of.get(&(block.za, block.liso)).ok_or_else(|| {
            format!("MF=32 capture nuclide {label} has no target in the activation library")
        })?;
        let target = &mut targets[position];
        if target.file != block.file || target.source_sha256 != block.source_sha256 {
            return Err(format!(
                "MF=32 capture for {label} was processed from {} (sha256 {}), but the activation library's target is {} (sha256 {})",
                block.file, block.source_sha256, target.file, target.source_sha256
            ));
        }
        if replaced_capture.contains(&target.target) {
            target.mf32_capture = Some("skipped_irdff".into());
            counts.skipped_irdff += 1;
            continue;
        }
        let grid = bounds[block.first_group..=block.first_group + block.rows].to_vec();
        let key: Vec<u64> = grid.iter().map(|value| value.to_bits()).collect();
        let grid_index = *known_grids.entry(key).or_insert_with(|| {
            library.grids.push(grid);
            library.grids.len() - 1
        });
        let value_offset = library.values.len();
        let value_len = block.values.len();
        library.values.extend(block.values);
        library.components.push(StoredComponent {
            target: target.target,
            mt: CAPTURE_MT,
            mt1: CAPTURE_MT,
            lb: RELATIVE_FACTOR_LB,
            kind: ComponentKind::RelativeFactor,
            row_grid: grid_index,
            column_grid: grid_index,
            value_offset,
            value_len,
        });
        target.components += 1;
        *target.lb_counts.entry(RELATIVE_FACTOR_LB).or_default() += 1;
        target.mf32_capture = Some("appended".into());
        counts.appended += 1;
    }
    Ok(counts)
}

/// Reads an MF=32 capture file and its report, checks them against the activation library at `activation`, and
/// appends its blocks to `library`. Reads the activation library's row table and group boundaries but not its cross
/// sections.
pub(super) fn append_capture_file(
    path: &Path,
    activation: &Path,
    inputs: &[PathBuf],
    mf33_from: Option<&Path>,
    library: &mut CovarianceLibrary,
    known_grids: &mut BTreeMap<Vec<u64>, usize>,
    targets: &mut [CovarianceTargetIndex],
) -> Result<Mf32CaptureIndex, String> {
    let context = |error: String| format!("MF=32 capture {}: {error}", path.display());
    let sha256 = crate::builder::sha256_file(path)?;
    let capture = read_capture(path, &sha256).map_err(context)?;
    let activation_text = activation.to_str().ok_or_else(|| {
        format!(
            "activation library path {} is not UTF-8",
            activation.display()
        )
    })?;
    let structure = crate::library::read_npz_structure(activation_text)?;
    check_bounds(&capture.bounds, &structure.bounds).map_err(context)?;
    let replaced_capture = replaced_capture_targets(targets, inputs, mf33_from)?;
    let counts = append_blocks(
        library,
        known_grids,
        targets,
        &structure.bounds,
        &replaced_capture,
        capture.blocks,
    )
    .map_err(context)?;
    Ok(Mf32CaptureIndex {
        file: path.display().to_string(),
        sha256,
        appended: counts.appended,
        skipped_irdff: counts.skipped_irdff,
        not_ok: capture.not_ok,
    })
}

/// The targets whose capture self-covariance `--mf33-from` replaced: the (MT=102, MT1=102) components parsed from
/// their override file differ from those of their input. A target can take some reactions' covariances from the
/// override and keep TENDL's for capture; replacing another reaction can still rewrite the MT=102 section (P184 drops
/// the capture's cross-covariances with a replaced reaction), so the section's text is not the test.
fn replaced_capture_targets(
    targets: &[CovarianceTargetIndex],
    inputs: &[PathBuf],
    mf33_from: Option<&Path>,
) -> Result<BTreeSet<usize>, String> {
    let Some(mf33_from) = mf33_from else {
        return Ok(BTreeSet::new());
    };
    let by_name: BTreeMap<&OsStr, &PathBuf> = inputs
        .iter()
        .filter_map(|path| path.file_name().map(|name| (name, path)))
        .collect();
    let mut replaced = BTreeSet::new();
    for target in targets
        .iter()
        .filter(|target| target.mf33_source_sha256.is_some())
    {
        let input = by_name.get(OsStr::new(&target.file)).ok_or_else(|| {
            format!(
                "target {} names input {}, which is not among the inputs",
                target.target, target.file
            )
        })?;
        if capture_self_covariance(input)?
            != capture_self_covariance(&mf33_from.join(&target.file))?
        {
            replaced.insert(target.target);
        }
    }
    Ok(replaced)
}

/// The (MT=102, MT1=102) MF=33 components of an ENDF-6 file.
pub(super) fn capture_self_covariance(path: &Path) -> Result<Vec<ParsedComponent>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    Ok(parse_mf33(&text)
        .map_err(|error| format!("{}: {error}", path.display()))?
        .into_iter()
        .filter(|component| component.mt == CAPTURE_MT && component.mt1 == CAPTURE_MT)
        .collect())
}

struct CaptureFile {
    bounds: Vec<f64>,
    blocks: Vec<CaptureBlock>,
    /// Report records without arrays, by status.
    not_ok: BTreeMap<String, usize>,
}

fn read_capture(path: &Path, sha256: &str) -> Result<CaptureFile, String> {
    let report_path = path.with_extension("json");
    let report: CaptureReport =
        serde_json::from_str(&std::fs::read_to_string(&report_path).map_err(|error| {
            format!(
                "cannot read the report {} that the merge step writes beside the .npz: {error}",
                report_path.display()
            )
        })?)
        .map_err(|error| format!("cannot parse the report {}: {error}", report_path.display()))?;
    if !report.npz_sha256.eq_ignore_ascii_case(sha256) {
        return Err(format!(
            "the report {} records sha256 {}, but the file is {sha256}",
            report_path.display(),
            report.npz_sha256
        ));
    }
    let file = std::fs::File::open(path).map_err(|error| format!("cannot open: {error}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
    let (bounds, _) = read_f64_member(&mut archive, "group_bounds.npy", 1)?;
    let mut blocks = Vec::new();
    let mut not_ok: BTreeMap<String, usize> = BTreeMap::new();
    for record in report.records {
        if record.status != "ok" {
            *not_ok.entry(record.status).or_default() += 1;
            continue;
        }
        let label = format!("{}_{} ({})", record.za, record.liso, record.file);
        let source_sha256 = record
            .source_sha256
            .ok_or_else(|| format!("the report's record for {label} has no source_sha256"))?;
        let key = format!("{}_{}", record.za, record.liso);
        let first_group = read_i64_scalar(&mut archive, &format!("{key}/first_group.npy"))?;
        let first_group = usize::try_from(first_group)
            .map_err(|_| format!("{label} has negative first group {first_group}"))?;
        if record
            .first_group
            .is_some_and(|recorded| recorded != first_group)
        {
            return Err(format!(
                "{label} has first group {first_group} in the arrays but {} in the report",
                record.first_group.unwrap_or_default()
            ));
        }
        let (values, shape) = read_f64_member(&mut archive, &format!("{key}/factor.npy"), 2)?;
        blocks.push(CaptureBlock {
            file: record.file,
            za: record.za,
            liso: record.liso,
            source_sha256,
            first_group,
            rows: shape[0],
            rank: shape[1],
            values,
        });
    }
    Ok(CaptureFile {
        bounds,
        blocks,
        not_ok,
    })
}

fn check_bounds(capture: &[f64], activation: &[f64]) -> Result<(), String> {
    if capture.len() != activation.len() {
        return Err(format!(
            "group_bounds.npy has {} boundaries but the activation library has {}",
            capture.len(),
            activation.len()
        ));
    }
    if let Some(index) = capture
        .iter()
        .zip(activation)
        .position(|(left, right)| (left - right).abs() > BOUNDS_TOLERANCE * right.abs())
    {
        return Err(format!(
            "group_bounds.npy differs from the activation library's groups at boundary {index} ({} eV against {} eV)",
            capture[index], activation[index]
        ));
    }
    Ok(())
}

/// A float64 C-order array member with `dimensions` dimensions, and its shape.
fn read_f64_member<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    name: &str,
    dimensions: usize,
) -> Result<(Vec<f64>, Vec<usize>), String> {
    let member = archive
        .by_name(name)
        .map_err(|error| format!("no member {name}: {error}"))?;
    let member_size = member.size();
    if member_size >= MAX_ARRAY_BYTES {
        return Err(format!(
            "{name} is {member_size} bytes; one array must be below {MAX_ARRAY_BYTES} bytes"
        ));
    }
    let mut reader = BufReader::with_capacity(64 * 1024, member);
    let header = read_npy_header(&mut reader).map_err(|error| format!("{name}: {error}"))?;
    if header.dtype != NpyDtype::F64 || header.shape.len() != dimensions {
        return Err(format!(
            "{name} must be a C-order <f8 array with {dimensions} dimension(s), got {header:?}"
        ));
    }
    require_payload_size(&header, member_size, name)?;
    let values = read_f64_values(&mut reader, header.elements)?;
    ensure_eof(&mut reader, name)?;
    Ok((values, header.shape))
}

/// A `<i8` scalar (shape `()`) member, which the library's array reader does not take.
fn read_i64_scalar<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    name: &str,
) -> Result<i64, String> {
    let mut member = archive
        .by_name(name)
        .map_err(|error| format!("no member {name}: {error}"))?;
    if member.size() > 4096 {
        return Err(format!("{name} is too large for an int64 scalar"));
    }
    let mut bytes = Vec::new();
    member
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read {name}: {error}"))?;
    if bytes.len() < 10 || &bytes[..6] != b"\x93NUMPY" || bytes[6] != 1 {
        return Err(format!("{name} is not a version 1 .npy file"));
    }
    let header_end = 10 + usize::from(u16::from_le_bytes([bytes[8], bytes[9]]));
    let header = bytes
        .get(10..header_end)
        .and_then(|header| std::str::from_utf8(header).ok())
        .ok_or_else(|| format!("{name} has a malformed .npy header"))?;
    if !header.contains("'descr': '<i8'")
        || !header.contains("'fortran_order': False")
        || !header.contains("'shape': ()")
        || bytes.len() != header_end + 8
    {
        return Err(format!("{name} must be a scalar <i8 .npy array"));
    }
    let payload: [u8; 8] = bytes[header_end..]
        .try_into()
        .expect("the length was checked to be the header plus 8 bytes");
    Ok(i64::from_le_bytes(payload))
}
