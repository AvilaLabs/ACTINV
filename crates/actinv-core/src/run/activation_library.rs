//! The activation library a run reads: its index and target keys, the loaded library and its
//! reaction-rate view, the per-cell collapse and mesh flux origin, and fission rate groups.
use super::*;

pub(super) fn index_path(library_path: &str) -> String {
    match library_path.strip_suffix(".npz") {
        Some(stem) => format!("{stem}_index.json"),
        None => format!("{library_path}_index.json"),
    }
}

/// One `(za, liso)` target key of a library index; a missing, non-integer or out-of-range
/// field is an error naming the index file and entry, never a silent (0, 0).
pub(crate) fn library_index_target_key(
    target: &serde_json::Value,
    index_file: &str,
    position: usize,
) -> Result<(i32, i32), String> {
    let field = |name: &str| -> Result<i32, String> {
        let value = target
            .get(name)
            .and_then(serde_json::Value::as_i64)
            .ok_or_else(|| {
                format!("library index {index_file}: targets[{position}] has no integer \"{name}\"")
            })?;
        i32::try_from(value).map_err(|_| {
            format!(
                "library index {index_file}: targets[{position}] \"{name}\" = {value} is out of range"
            )
        })
    };
    Ok((field("za")?, field("liso")?))
}

/// The `(za, liso)` key of every entry in a library index's `targets` array.
pub(crate) fn library_index_target_keys(
    index: &serde_json::Value,
    index_file: &str,
) -> Result<Vec<(i32, i32)>, String> {
    index["targets"]
        .as_array()
        .ok_or("library index has no targets")?
        .iter()
        .enumerate()
        .map(|(position, target)| library_index_target_key(target, index_file, position))
        .collect()
}

/// The activation library `path` names: from memory while a run's inputs are held there, else
/// through the prepared cache. `dense` keeps every original row as stored (uncertainty
/// propagation); `collapse` is the run's spectrum when the exact one-group collapse applies.
pub(super) fn load_activation_library(
    path: &str,
    library_sha: &str,
    index_sha: &str,
    dense: bool,
    collapse: Option<&[f64]>,
) -> Result<ActivationLibrary, String> {
    if let Some(inputs) = memory_input(path) {
        let inputs = inputs?;
        let bytes = &inputs[path];
        return Ok(if dense {
            ActivationLibrary::Dense(library::read_npz_bytes(bytes)?)
        } else {
            let groupwise = prepared_data::prepare_groupwise_from_npz_bytes(bytes)?;
            match collapse {
                Some(phi) => {
                    ActivationLibrary::Collapsed(prepared_data::collapse_prepared(&groupwise, phi)?)
                }
                None => ActivationLibrary::Groupwise(groupwise),
            }
        });
    }
    Ok(if dense {
        // Covariance propagation still indexes the original dense rows directly. The complete NPZ matched its
        // computed (and, when supplied, declared) SHA-256 above, so member CRC work is redundant.
        ActivationLibrary::Dense(library::read_npz_after_sha256_verification(path)?)
    } else if let Some(phi) = collapse {
        ActivationLibrary::Collapsed(
            prepared_data::load_or_prepare_collapsed_after_sha256_verification(
                path,
                library_sha,
                index_sha,
                phi,
            )?,
        )
    } else {
        ActivationLibrary::Groupwise(
            prepared_data::load_or_prepare_groupwise_after_sha256_verification(
                path,
                library_sha,
                index_sha,
            )?,
        )
    })
}

pub(super) fn fission_average_energy_eV<L: ReactionLibrary + ?Sized>(
    library: &L,
    targets: &[(i32, i32)],
    phi: &[f64],
    parent: (i32, i32),
) -> Result<Option<f64>, String> {
    let row_index = library.rows().iter().position(|row| {
        row.mt == 18 && row.zap == 0 && targets.get(row.target).is_some_and(|key| *key == parent)
    });
    let Some(row_index) = row_index else {
        return Ok(None);
    };
    library
        .fission_average_energy_ev(row_index, phi)
        .map_err(|error| {
            format!(
                "cannot compute spectrum-average fission energy for {}_{}: {error}",
                parent.0, parent.1
            )
        })
}

/// P153: `(E_g, r_g)` for every group where the parent's fission rate `r_g = phi_g sigma_f,g` is nonzero, with
/// `E_g = sqrt(E_lo E_hi)` the group's lethargy midpoint. The row is the MT=18 row `fission_average_energy_eV`
/// reads. Empty when the library has no such row or the spectrum has no fission.
pub(super) fn fission_rate_groups<L: ReactionLibrary + ?Sized>(
    library: &L,
    targets: &[(i32, i32)],
    phi: &[f64],
    parent: (i32, i32),
) -> Result<Vec<(f64, f64)>, String> {
    let row_index = library.rows().iter().position(|row| {
        row.mt == 18 && row.zap == 0 && targets.get(row.target).is_some_and(|key| *key == parent)
    });
    let Some(row_index) = row_index else {
        return Ok(Vec::new());
    };
    let boundaries = library.boundaries_ev();
    let mut groups = Vec::new();
    for (group, &flux) in phi.iter().take(library.group_count()).enumerate() {
        let rate = library.row_cross_section(row_index, group) * flux;
        if rate == 0.0 {
            continue;
        }
        let (low, high) = (boundaries[group], boundaries[group + 1]);
        if !(rate > 0.0
            && rate.is_finite()
            && low.is_finite()
            && high.is_finite()
            && low > 0.0
            && high > low)
        {
            return Err(format!(
                "cannot compute the rate-weighted fission energy mix for {}_{}: group {group} \
                 [{low}, {high}] eV with fission rate {rate}",
                parent.0, parent.1
            ));
        }
        groups.push((fission_mix::group_midpoint_ev(low, high), rate));
    }
    Ok(groups)
}

/// P153: one spectrum's selected fission yields. `weights` holds the rate-weighted mixing record per parent
/// (empty for the other energy modes).
pub(super) struct SelectedFissionYields {
    pub(super) effective: HashMap<(i32, i32), fission::EffectiveYields>,
    pub(super) selection: Vec<serde_json::Value>,
    pub(super) weights: Vec<serde_json::Value>,
}

pub(super) enum ActivationLibrary {
    Dense(library::Library),
    Groupwise(prepared_data::PreparedLibrary),
    Collapsed(prepared_data::CollapsedLibrary),
    /// A decay-only run (P124): no activation library, no rows and no groups.
    Absent,
}

pub(super) fn group_structure_mismatch(requested: Option<&str>, stored: Option<&str>) -> bool {
    matches!((requested, stored), (Some(requested), Some(stored)) if requested != "custom" && requested != stored)
}

impl ActivationLibrary {
    pub(super) fn dense(&self) -> Option<&library::Library> {
        match self {
            Self::Dense(library) => Some(library),
            Self::Groupwise(_) | Self::Collapsed(_) | Self::Absent => None,
        }
    }

    pub(super) fn is_absent(&self) -> bool {
        matches!(self, Self::Absent)
    }

    pub(super) fn validate_flux(&self, phi: &[f64]) -> Result<(), String> {
        match self {
            Self::Collapsed(library) => library.validate_flux(phi),
            Self::Dense(_) | Self::Groupwise(_) | Self::Absent => Ok(()),
        }
    }
}

impl ReactionLibrary for ActivationLibrary {
    fn rows(&self) -> &[library::Row] {
        match self {
            Self::Dense(library) => library.rows(),
            Self::Groupwise(library) => library.rows(),
            Self::Collapsed(library) => library.rows(),
            Self::Absent => &[],
        }
    }

    fn group_count(&self) -> usize {
        match self {
            Self::Dense(library) => ReactionLibrary::group_count(library),
            Self::Groupwise(library) => library.group_count(),
            Self::Collapsed(library) => library.group_count(),
            Self::Absent => 0,
        }
    }

    fn boundaries_ev(&self) -> &[f64] {
        match self {
            Self::Dense(library) => library.boundaries_ev(),
            Self::Groupwise(library) => library.boundaries_ev(),
            Self::Collapsed(library) => library.boundaries_ev(),
            Self::Absent => &[],
        }
    }

    fn collapse_row(
        &self,
        row: usize,
        phi: &[f64],
        flux_denominator: f64,
        first_flux_group: usize,
        last_flux_group: usize,
    ) -> f64 {
        match self {
            Self::Dense(library) => library.collapse_row(
                row,
                phi,
                flux_denominator,
                first_flux_group,
                last_flux_group,
            ),
            Self::Groupwise(library) => library.collapse_row(
                row,
                phi,
                flux_denominator,
                first_flux_group,
                last_flux_group,
            ),
            Self::Collapsed(library) => library.collapse_row(
                row,
                phi,
                flux_denominator,
                first_flux_group,
                last_flux_group,
            ),
            // no rows exist, so no caller can name one
            Self::Absent => 0.0,
        }
    }

    fn row_cross_section(&self, row: usize, group: usize) -> f64 {
        match self {
            Self::Dense(library) => library.row_cross_section(row, group),
            Self::Groupwise(library) => library.row_cross_section(row, group),
            Self::Collapsed(library) => library.row_cross_section(row, group),
            Self::Absent => 0.0,
        }
    }

    fn fission_average_energy_ev(&self, row: usize, phi: &[f64]) -> Result<Option<f64>, String> {
        match self {
            Self::Dense(library) => library.fission_average_energy_ev(row, phi),
            Self::Groupwise(library) => library.fission_average_energy_ev(row, phi),
            Self::Collapsed(library) => library.fission_average_energy_ev(row, phi),
            Self::Absent => Ok(None),
        }
    }
}

/// One mesh cell's row values from [`PreparedRun::collapse_rows_batched`] (P81):
/// `values[row * stride + offset]` is the one-group value of `row` under `phi`.
#[derive(Clone, Copy)]
pub struct CellCollapse<'a> {
    pub phi: &'a [f64],
    pub values: &'a [f64],
    pub stride: usize,
    pub offset: usize,
}

/// P93: a mesh cell's pre-rebin flux-file origin, carried alongside the
/// rebinned `Spec.spectrum` so the flux channel's input-group parameters are
/// the flux file's own source groups (its own boundaries and per-group
/// statistical error), not the activation-library-aligned spectrum the cell
/// actually solves with. `source_flux_per_group` and `source_relative_error`
/// are in ascending-energy order (canonical flux files carry no `descending`
/// concept).
#[derive(Clone, Copy)]
pub struct MeshFluxOrigin<'a> {
    pub source_boundaries_eV: &'a [f64],
    pub source_flux_per_group: &'a [f64],
    pub source_relative_error: Option<&'a [f64]>,
}

/// The groupwise library with one cell's batched row values in place of `collapse_row` for the
/// run's base spectrum `phi` (the same slice, by address). Every other call goes to the library.
pub(super) struct BatchedView<'a> {
    pub(super) base: &'a ActivationLibrary,
    pub(super) phi: &'a [f64],
    pub(super) cell: CellCollapse<'a>,
}

impl ReactionLibrary for BatchedView<'_> {
    fn rows(&self) -> &[library::Row] {
        self.base.rows()
    }

    fn group_count(&self) -> usize {
        self.base.group_count()
    }

    fn boundaries_ev(&self) -> &[f64] {
        self.base.boundaries_ev()
    }

    fn collapse_row(
        &self,
        row: usize,
        phi: &[f64],
        flux_denominator: f64,
        first_flux_group: usize,
        last_flux_group: usize,
    ) -> f64 {
        if std::ptr::eq(phi, self.phi) {
            self.cell.values[row * self.cell.stride + self.cell.offset]
        } else {
            self.base.collapse_row(
                row,
                phi,
                flux_denominator,
                first_flux_group,
                last_flux_group,
            )
        }
    }

    fn collapse_row_scaled(
        &self,
        row: usize,
        phi: &[f64],
        flux_denominator: f64,
        first_flux_group: usize,
        last_flux_group: usize,
        scale: &dyn Fn(usize) -> f64,
    ) -> f64 {
        self.base.collapse_row_scaled(
            row,
            phi,
            flux_denominator,
            first_flux_group,
            last_flux_group,
            scale,
        )
    }

    fn row_cross_section(&self, row: usize, group: usize) -> f64 {
        self.base.row_cross_section(row, group)
    }

    fn fission_average_energy_ev(&self, row: usize, phi: &[f64]) -> Result<Option<f64>, String> {
        self.base.fission_average_energy_ev(row, phi)
    }
}
