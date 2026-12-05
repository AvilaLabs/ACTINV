//! Constants, the declared package spec and its parsed enums.

use std::collections::BTreeMap;

use crate::waste::ComponentCell;
use actinv_core::waste::{NuclideProperties, WasteClass, WasteType};
use serde::Deserialize;

pub(super) const SPEC_SCHEMA: &str = "actinv-waste-package-spec-1";
pub(super) const RESULT_SCHEMA: &str = "actinv-waste-package-1";
pub(super) const BUNDLED_BTP_ID: &str = "us-nrc-ca-btp-2015-rev1-v1";
/// Candidate mixture classes in the order the loop walks them.
pub(super) const CANDIDATES: [WasteClass; 3] = [WasteClass::A, WasteClass::B, WasteClass::C];

pub(super) const READINGS: [&str; 9] = [
    "Encapsulation volume: 331 ft3 = 9.373 m3 (the BTP text says 9.5 m3, Figure 5 and Volume 2 say 9.4 m3); the loading threshold is at least 14 %.",
    "Class limit in the Factors of 2 and 10: the limit of the class being tested for the mixture; for a CFR Table 1 nuclide 0.1 times the Table 1 value for Class A and B and the Table 1 value for Class C, for a CFR Table 2 nuclide that class's column; where the column has no limit the factor test does not apply to that nuclide in that class, and the BTP is not cited for it.",
    "Radionuclides of concern: a nuclide whose concentration in the item exceeds 1 % of its class limit for the class being tested.",
    "37 MBq screen: the total activity of the item, strictly less than 37 MBq.",
    "280 cc: items of 280 cm3 or more are individual for BTP Table 2, smaller items are pooled.",
    "Inequalities: a Factor test passes when the concentration is strictly less than the factor times the limit; a BTP Table 2 sum of fractions passes at 1 or less and a BTP Table 3 activity at the table value or less; the class determination keeps the evaluator's CFR conventions.",
    "BTP Table 3 transuranic row: the per-item sum of the alpha-emitting transuranics with half-life above 5 years, excluding Pu-241 and Cm-242.",
    "Waste loading: the sum of the encapsulated items' displaced (or envelope) volumes over the total encapsulated volume, unless the waste volume is declared.",
    "0.2 m3 applies to volume-based limits and 500 kg to mass-based limits, each capped at the actual encapsulated volume or credited mass; the encapsulant density credit is capped at 2.5 g/cm3.",
];

pub(super) const NOT_CLAIMED: [&str; 7] = [
    "blending of homogeneous wastes (BTP 3.2)",
    "alternative approaches (BTP 3.8)",
    "10 CFR 61.58 authorizations",
    "site licence conditions, which override the BTP (BTP 3.9)",
    "10 CFR 61.56 structural stability",
    "centring procedures, compatibility documentation and encapsulation topical reports",
    "not a shipment classification or a disposal acceptance",
];

pub(super) const CHOICES: [&str; 9] = [
    "Sectioned pieces are merged or split out for each candidate class, using the BTP Table 2 and Table 3 columns of that class; under a screen they use the class of the whole group's average.",
    "All three candidate classes are evaluated and reported; the mixture class is the lowest candidate whose remainder class does not exceed it, and a candidate whose items all fail qualifies with an empty remainder.",
    "The alpha transuranic group is one entry per item: its concern level and Factor of 10 use the members' summed concentration against the CFR Table 1 transuranic row, and BTP Table 3 the summed activity.",
    "A nuclide with two evaluator rows (Cm-242) is tested against every row that has a limit, and passes only if every row passes.",
    "An encapsulated package is one waste form over all its items. When its items carry both rule-row sets (activated metal and general), it is evaluated, item tests included, under each set and the higher class is kept; screens are not available with encapsulation.",
    "Items that fail their tests are classified alone, without encapsulation credit, and enter the package class.",
    "An item of a sectioned component that is alone in the package is refused: every piece of a component must be in the package.",
    "Declared activity is total Bq per nuclide and step; result-based activity is the per-gram activity of the target step times the item mass.",
    "A step without a stored timestamp (all activity declared) reports t_s as null.",
];

// ---------------------------------------------------------------------------------------------------------------
// spec

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PackageSpec {
    pub(super) schema: String,
    pub(super) rules: String,
    #[serde(default)]
    pub(super) btp: Option<String>,
    pub(super) targets: Vec<u64>,
    pub(super) nuclide_properties: BTreeMap<String, NuclideProperties>,
    #[serde(default)]
    pub(super) screen: Option<String>,
    #[serde(default)]
    pub(super) encapsulation: Option<EncapsulationSpec>,
    pub(super) items: Vec<ItemSpec>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ItemSpec {
    pub(super) id: String,
    pub(super) waste_type: String,
    #[serde(default)]
    pub(super) mass_g: Option<f64>,
    #[serde(default)]
    pub(super) displaced_volume_cm3: Option<f64>,
    #[serde(default)]
    pub(super) envelope_volume_cm3: Option<f64>,
    #[serde(default)]
    pub(super) section_of: Option<String>,
    /// Defaults to true when the package has an encapsulation block.
    #[serde(default)]
    pub(super) encapsulated: Option<bool>,
    pub(super) activity: ActivitySpec,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ActivitySpec {
    #[serde(default)]
    pub(super) result: Option<String>,
    #[serde(default)]
    pub(super) cells: Vec<ComponentCell>,
    #[serde(default)]
    pub(super) declared_bq: Option<BTreeMap<String, BTreeMap<String, f64>>>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EncapsulationSpec {
    pub(super) total_volume_cm3: f64,
    pub(super) encapsulant_mass_g: f64,
    pub(super) encapsulant_density_g_cm3: f64,
    #[serde(default)]
    pub(super) waste_volume_cm3: Option<f64>,
}

/// The five BTP waste types, in the order groups are reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum BtpType {
    ActivatedMetal,
    ContaminatedMaterial,
    DesignRadioactivityComponent,
    SealedSource,
    CartridgeFilter,
}

impl BtpType {
    pub(super) fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "activated_metal" => Self::ActivatedMetal,
            "contaminated_material" => Self::ContaminatedMaterial,
            "design_radioactivity_component" => Self::DesignRadioactivityComponent,
            "sealed_source" => Self::SealedSource,
            "cartridge_filter" => Self::CartridgeFilter,
            _ => return None,
        })
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::ActivatedMetal => "activated_metal",
            Self::ContaminatedMaterial => "contaminated_material",
            Self::DesignRadioactivityComponent => "design_radioactivity_component",
            Self::SealedSource => "sealed_source",
            Self::CartridgeFilter => "cartridge_filter",
        }
    }

    /// The rule-pack applicability of the type: only activated metal has its own Part 61 rows.
    pub(super) fn rules(self) -> WasteType {
        match self {
            Self::ActivatedMetal => WasteType::ActivatedMetal,
            _ => WasteType::General,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Screen {
    None,
    Activity37Mbq,
    HighestItem,
}

impl Screen {
    pub(super) fn parse(value: Option<&str>) -> Result<Self, String> {
        match value {
            None | Some("none") => Ok(Self::None),
            Some("activity_37mbq") => Ok(Self::Activity37Mbq),
            Some("highest_item") => Ok(Self::HighestItem),
            Some(other) => Err(format!(
                "unknown screen '{other}' (expected none, activity_37mbq or highest_item)"
            )),
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Activity37Mbq => "activity_37mbq",
            Self::HighestItem => "highest_item",
        }
    }
}
