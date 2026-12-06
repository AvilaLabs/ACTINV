//! Fission options: yield selection, spontaneous fission and the fission-count output.
use super::*;

/// The fission-yield section: yield files, energy selection, yield set, parent selection, and
/// spontaneous-fission inputs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FissionYieldOptions {
    #[serde(default)]
    pub files: Vec<HashedFileRef>,
    #[serde(default = "spectrum_average")]
    pub energy: String,
    #[serde(default)]
    pub fixed_energy_eV: Option<f64>,
    /// P153: which yield set the matrix uses, `independent` (MT=454, the default) or `cumulative` (MT=459). The
    /// energy selection applies to either. Absent = `independent`, and the spec echo is unchanged.
    #[serde(
        default = "independent_yields",
        skip_serializing_if = "is_independent_yields"
    )]
    pub yields: String,
    /// P153: restrict which parents' fission feeds products. A parent outside the selection keeps its fission
    /// reaction and sends its whole fission rate to leakage, booked per parent in the ledger. Absent = every
    /// parent with a yield file is selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parents: Option<FissionParentSelection>,
    /// Spontaneous-fission inputs: independent-yield files that route each state's SF branch to
    /// products instead of leakage, and neutron multiplicities for the SF neutron source. Absent =
    /// SF branches stay on leakage and the spec echo is byte-identical to a pre-P125 spec.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spontaneous: Option<SpontaneousFissionOptions>,
}

fn spectrum_average() -> String {
    "spectrum_average".into()
}

fn independent_yields() -> String {
    "independent".into()
}

#[allow(clippy::ptr_arg)] // the signature serde's skip_serializing_if requires
fn is_independent_yields(value: &String) -> bool {
    value == "independent"
}

impl Default for FissionYieldOptions {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            energy: spectrum_average(),
            fixed_energy_eV: None,
            yields: independent_yields(),
            parents: None,
            spontaneous: None,
        }
    }
}

/// P153 `fission_yields.parents`: exactly one of `include` or `exclude`, each a nonempty list of nuclide names.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FissionParentSelection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclude: Option<Vec<String>>,
}

/// `(ZA, LISO)` of an explicit nuclide name, the naming the inventory uses.
pub(crate) fn nuclide_key(raw: &str, field: &str) -> Result<(i32, i32), String> {
    match actinv_data::composition::material_key(raw) {
        Ok(actinv_data::composition::MaterialKey::Nuclide { za, liso, .. }) => Ok((za, liso)),
        Ok(_) => Err(format!(
            "{field} '{raw}' must be an explicit nuclide, e.g. 'U235'"
        )),
        Err(error) => Err(format!("{field} '{raw}': {error}")),
    }
}

/// A fission parent selection: whether the named parents are included (else excluded), and their (ZA, LISO) keys.
pub type ParentSelection = (bool, std::collections::BTreeSet<(i32, i32)>);

impl FissionYieldOptions {
    /// The yield set the matrix reads. Spec validation guarantees `yields` is one of the two names.
    pub fn yield_kind(&self) -> actinv_data::fission::YieldKind {
        if self.yields == "cumulative" {
            actinv_data::fission::YieldKind::Cumulative
        } else {
            actinv_data::fission::YieldKind::Independent
        }
    }

    /// The parent selection as `(is_include, parents)`, or `None` when every parent is selected.
    pub fn parent_selection(&self) -> Result<Option<ParentSelection>, String> {
        let Some(selection) = &self.parents else {
            return Ok(None);
        };
        let (include, names) = match (&selection.include, &selection.exclude) {
            (Some(_), Some(_)) => {
                return Err("fission_yields.parents takes include or exclude, not both".into())
            }
            (None, None) => return Err("fission_yields.parents needs include or exclude".into()),
            (Some(names), None) => (true, names),
            (None, Some(names)) => (false, names),
        };
        let field = if include {
            "fission_yields.parents.include"
        } else {
            "fission_yields.parents.exclude"
        };
        if names.is_empty() {
            return Err(format!("{field} must not be empty"));
        }
        let keys = names
            .iter()
            .map(|raw| nuclide_key(raw, field))
            .collect::<Result<std::collections::BTreeSet<_>, String>>()?;
        Ok(Some((include, keys)))
    }

    /// Whether `parent`'s fission feeds products under the declared selection.
    pub fn selects(&self, parent: (i32, i32)) -> bool {
        match self.parent_selection() {
            Ok(Some((true, keys))) => keys.contains(&parent),
            Ok(Some((false, keys))) => !keys.contains(&parent),
            _ => true,
        }
    }
}

/// P125 spontaneous fission, all hash-pinned. A state with an SF branch and no yield data keeps
/// that branch on leakage and is named in the ledger; a state with an SF branch and no nu-bar adds
/// to the neutron source's uncovered decay rate. Nothing is inferred for either.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpontaneousFissionOptions {
    /// ENDF-6 MF=8/MT=454 spontaneous-fission yield files (the ENDF/B `sfy` sublibrary). A file may
    /// hold one material or the whole sublibrary; the yields are read at the lowest tabulated
    /// incident energy (E = 0 for spontaneous fission).
    #[serde(default)]
    pub files: Vec<HashedFileRef>,
    /// ENDF file whose MF=1/MT=452 (else MT=456) gives each state's spontaneous-fission nu-bar: the
    /// ENDF/B decay sublibrary. Do not name a neutron sublibrary (its MF=1 is the induced value).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nubar_endf: Option<HashedFileRef>,
    /// JSON `{"source": "<citation>", "nubar": {"Cf252": <value>, ...}}`. Entries override
    /// `nubar_endf` for the same state; the citation is required and recorded in the certificate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nubar_table: Option<HashedFileRef>,
}

/// Opt-in cumulative fission count and burn-up per step (P125): neutron-induced fissions from the
/// MT=18 reaction rate plus one per spontaneous-fission decay, as a `fission.count` block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FissionCountOptions {
    /// Energy per fission for burn-up in MWd/kg. The default is a conventional 200 MeV, not a
    /// nuclide-specific value; supply the figure your comparison uses.
    #[serde(default = "fission_energy_mev")]
    pub energy_per_fission_MeV: f64,
}

fn fission_energy_mev() -> f64 {
    crate::fission_count::DEFAULT_ENERGY_PER_FISSION_MEV
}

impl Default for FissionCountOptions {
    fn default() -> Self {
        Self {
            energy_per_fission_MeV: fission_energy_mev(),
        }
    }
}
