//! Input discovery, option validation, and small checked helpers shared by the build.

use super::*;

pub(crate) fn discover_inputs(input: &Path, output: Option<&Path>) -> Result<Vec<PathBuf>, String> {
    let metadata = std::fs::symlink_metadata(input)
        .map_err(|error| format!("cannot inspect input {}: {error}", input.display()))?;
    if metadata.file_type().is_symlink() {
        return Err(format!("input {} is a symlink", input.display()));
    }
    if metadata.is_file() {
        if output.is_some_and(|output| input == output) {
            return Err("activation-library output cannot overwrite its ENDF input".into());
        }
        return Ok(vec![input.to_path_buf()]);
    }
    if !metadata.is_dir() {
        return Err(format!(
            "input {} is not a regular file or directory",
            input.display()
        ));
    }
    let input_directory = input
        .canonicalize()
        .map_err(|error| format!("cannot resolve input {}: {error}", input.display()))?;
    if let Some(parent) = output
        .and_then(Path::parent)
        .filter(|parent| parent.exists())
    {
        if parent.canonicalize().ok().as_ref() == Some(&input_directory) {
            return Err("activation-library output must be outside its input directory".into());
        }
    }
    let mut files = Vec::new();
    for entry in std::fs::read_dir(input)
        .map_err(|error| format!("cannot read input directory {}: {error}", input.display()))?
    {
        let entry = entry.map_err(|error| format!("cannot read directory entry: {error}"))?;
        let path = entry.path();
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|error| format!("cannot inspect {}: {error}", path.display()))?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(format!(
                "input directory contains non-regular entry {}",
                path.display()
            ));
        }
        files.push(path);
    }
    files.sort_by(|left, right| os_bytes(left.file_name()).cmp(os_bytes(right.file_name())));
    if files.is_empty() {
        return Err(format!("input directory {} is empty", input.display()));
    }
    Ok(files)
}

/// Inspect the first bytewise-ordered evaluation to select projectile-dependent CLI defaults. The full build still
/// validates every file and rejects a mixed directory. MF=2/6 payloads are
/// skipped: this probe only needs MF=1 metadata, and strict MF=2 validation
/// belongs to `build_source` after the normalization profile is applied.
pub fn inspect_projectile(input: impl AsRef<Path>) -> Result<Projectile, String> {
    let files = discover_inputs(input.as_ref(), None)?;
    let first = &files[0];
    let text = std::fs::read_to_string(first)
        .map_err(|error| format!("cannot read {} as ENDF text: {error}", first.display()))?;
    parse_state_audit_evaluations(&text, None)
        .map_err(|error| format!("{}: {error}", first.display()))?
        .first()
        .map(|evaluation| evaluation.metadata.projectile)
        .ok_or_else(|| format!("{} contains no evaluation", first.display()))
}

pub(super) fn os_bytes(value: Option<&OsStr>) -> &[u8] {
    value.map(OsStr::as_encoded_bytes).unwrap_or_default()
}

/// A `fispact-*` structure must suit the projectile: the CCFE-162 grid for charged-particle and photon
/// products, any vendored FISPACT-II neutron grid (`fispact-66` ... `fispact-1102`) for neutrons. Custom
/// structures with other names carry their own boundaries and are not constrained.
pub(crate) fn check_fispact_structure(
    groups: &GroupStructure,
    projectile: Projectile,
    what: &str,
) -> Result<(), String> {
    if !groups.name.starts_with("fispact-") {
        return Ok(());
    }
    let (fits, expected) = if projectile.is_neutron() {
        let canonical = GroupStructure::named(&groups.name)?;
        (
            GroupStructure::is_neutron_named(&groups.name)
                && canonical.is_some_and(|canonical| canonical.groups() == groups.groups()),
            "a FISPACT neutron structure (fispact-66 ... fispact-1102)",
        )
    } else {
        (groups.groups() == 162, "fispact-162")
    };
    if fits {
        Ok(())
    } else {
        Err(format!(
            "{} {what} require {expected}, got {} ({} groups)",
            projectile.name(),
            groups.name,
            groups.groups()
        ))
    }
}

pub(super) fn validate_options(options: &BuildOptions) -> Result<(), String> {
    options.groups.validate()?;
    if !options.temperature_K.is_finite() || options.temperature_K < 0.0 {
        return Err("library temperature must be finite and nonnegative".into());
    }
    if !(1..=256).contains(&options.workers) {
        return Err("workers must be between 1 and 256".into());
    }
    if !options.grid_density.is_finite()
        || options.grid_density <= 0.0
        || options.grid_density > crate::processing::MAX_GRID_DENSITY
    {
        return Err(format!(
            "grid density must be finite, positive and at most {}",
            crate::processing::MAX_GRID_DENSITY
        ));
    }
    if let Some(projectile) = options.projectile {
        if projectile != Projectile::Neutron && options.temperature_K != 0.0 {
            return Err(format!(
                "{} activation libraries require exactly 0 K",
                projectile.name()
            ));
        }
        check_fispact_structure(&options.groups, projectile, "libraries")?;
    }
    Ok(())
}

pub(super) fn detected_format(
    text: &str,
    evaluation: &Evaluation,
) -> Result<LibraryFormat, String> {
    // Structural evidence wins: an ENDF-6 XS evaluation carrying MF=2
    // resonance or MF=6 product data is TENDL-family even when its MF=1
    // comment text cites EAF-2010 (ENDF/B-VIII.1's O-18 and Zn-68 do
    // exactly that). The marker only names EAF when no such sections
    // exist — real EAF-2010 files have no MF=2/MF=6.
    if text.contains("TENDL-") || !evaluation.mf2_sections.is_empty() || !evaluation.mf6.is_empty()
    {
        Ok(LibraryFormat::Tendl)
    } else if text.contains("EAF-2010") || text.contains("EAF-20100") {
        Ok(LibraryFormat::Eaf)
    } else {
        Err("cannot auto-detect ENDF library format; pass --format tendl or --format eaf".into())
    }
}

pub(super) fn checked_collapse(
    groups: &GroupStructure,
    table: &Tabulated,
    label: &str,
) -> Result<Vec<f64>, String> {
    if table.y.iter().any(|value| *value < 0.0) {
        return Err(format!("{label} contains a negative cross section"));
    }
    checked_groups(groups.collapse(table)?, label)
}

pub(super) fn checked_product(
    groups: &GroupStructure,
    tables: &[&Tabulated],
    label: &str,
) -> Result<Vec<f64>, String> {
    if tables
        .iter()
        .any(|table| table.y.iter().any(|value| *value < 0.0))
    {
        return Err(format!(
            "{label} contains a negative cross section or yield"
        ));
    }
    checked_groups(groups.collapse_product(tables)?, label)
}

pub(super) fn checked_groups(values: Vec<f64>, label: &str) -> Result<Vec<f64>, String> {
    if values
        .iter()
        .any(|value| !value.is_finite() || *value < 0.0)
    {
        Err(format!(
            "{label} collapsed to a nonfinite or negative group value"
        ))
    } else {
        Ok(values)
    }
}

pub(super) fn sum_groups(total: &mut [f64], addend: &[f64]) -> Result<(), String> {
    if total.len() != addend.len() {
        return Err("cannot sum mismatched group arrays".into());
    }
    for (left, right) in total.iter_mut().zip(addend) {
        *left += *right;
    }
    Ok(())
}

pub(super) fn skip_mt(mt: i32, projectile: Projectile, has_mf6: bool) -> bool {
    matches!(mt, 1 | 2 | 3 | 27 | 101 | 444 | 19 | 20 | 21 | 38)
        || (mt == 5 && !(projectile != Projectile::Neutron && has_mf6))
        || (201..=207).contains(&mt)
        || (600..=849).contains(&mt)
        || mt >= 1000
}

/// Inelastic excitation semantics (MT=4 and discrete levels 51–91) apply only
/// to neutron evaluations: there the residual is the target nuclide itself.
/// For charged-particle evaluations these MTs are neutron-emission channels
/// whose residual is a different nuclide (corpus-wide MF=8 evidence: every
/// charged-particle declaration names a different-residual ZAP, every neutron
/// declaration the same residual). Charged files therefore take the normal
/// product path, which emits and reconciles every declared state.
pub(super) fn inelastic(mt: i32, projectile: Projectile) -> bool {
    projectile == Projectile::Neutron && (mt == 4 || (51..=91).contains(&mt))
}

pub(super) fn descriptor_set(
    products: &[ProductRef],
    lmf: i32,
) -> Result<BTreeSet<(i32, i32)>, String> {
    let mut declarations = BTreeMap::new();
    for product in products
        .iter()
        .filter(|product| product.lmf == lmf && product.zap >= 0)
    {
        let identity = (product.zap, product.lfs);
        if let Some(previous) = declarations.get(&identity) {
            if *previous != product {
                return Err(format!(
                    "conflicting duplicate MF=8 product ZAP={}/LFS={}/LMF={lmf}",
                    product.zap, product.lfs
                ));
            }
        } else {
            declarations.insert(identity, product);
        }
    }
    Ok(declarations.into_keys().collect())
}

pub(super) fn unique_product_tables<'a>(
    products: &'a [ProductTable],
    label: &str,
) -> Result<Vec<&'a ProductTable>, String> {
    let mut positions = BTreeMap::new();
    let mut unique = Vec::new();
    for product in products {
        let identity = (product.zap, product.lfs);
        if let Some(position) = positions.get(&identity).copied() {
            if unique[position] != product {
                return Err(format!(
                    "{label} contains conflicting duplicate product ZAP={}/LFS={}",
                    product.zap, product.lfs
                ));
            }
        } else {
            positions.insert(identity, unique.len());
            unique.push(product);
        }
    }
    Ok(unique)
}
