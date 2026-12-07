//! The setup of the screen: its elements, endpoints, bounds and the state the page keeps.
use crate::visuals::compact_number;
use serde_json::Value;
use std::collections::BTreeSet;

/// What an element is in the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Takes up the remainder to 100 wt%.
    Balance,
    /// Held at its share of the material.
    Fixed,
    /// Varied over a declared range.
    Impurity,
}

impl Role {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Balance => "Balance",
            Self::Fixed => "Fixed",
            Self::Impurity => "Impurity",
        }
    }
}

/// One element of the screen. Shares are wt%.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub(super) element: String,
    pub(super) role: Role,
    /// The material's share, rescaled so the material sums to 100; zero for an added element.
    pub(super) share: f64,
    pub(super) nominal: f64,
    pub(super) min: f64,
    pub(super) max: f64,
    /// Added on this page rather than taken from the material.
    pub(super) added: bool,
}

/// A scalar endpoint the screen can report.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Scalar {
    pub(super) id: &'static str,
    pub(super) on: bool,
    pub(super) limit: Option<f64>,
}

/// The scalar endpoints offered, in display order: (id, name, unit, what a limit means).
pub(super) const SCALARS: [(&str, &str, &str); 4] = [
    ("activity.total", "Total activity", "Bq/g"),
    ("heat.total", "Decay heat", "W/g"),
    ("dose.contact_proxy", "Contact dose rate (proxy)", "Gy/h"),
    ("clearance_index", "Clearance index", "sum of A/CL"),
];

pub(super) fn scalar_name(id: &str) -> String {
    if let Some(nuclide) = id.strip_prefix("activity:") {
        return format!("{nuclide} activity");
    }
    if let Some(class) = id.strip_prefix("waste_class:") {
        return format!("Waste class (target {class})");
    }
    SCALARS
        .iter()
        .find(|(i, _, _)| *i == id)
        .map_or_else(|| id.to_owned(), |(_, name, _)| (*name).to_owned())
}

/// The setup and the last result of the page.
pub struct ImpuritiesState {
    pub(super) rows: Vec<Row>,
    /// The material the rows were last built from: (basis, composition).
    pub(super) synced: Option<(Value, Value)>,
    /// One-based result steps; `None` until first chosen from the schedule.
    pub(super) targets: Option<BTreeSet<u64>>,
    pub(super) scalars: Vec<Scalar>,
    /// `activity:<nuclide>` endpoints and their limits (Bq/g).
    pub(super) nuclides: Vec<(String, Option<f64>)>,
    pub(super) new_nuclide: String,
    pub(super) new_element: String,
    pub(super) waste: bool,
    pub(super) target_class: &'static str,
    pub(super) activated_metal: bool,
    /// Bounds over the nuclear-data uncertainty: off unless asked for, since every sample repeats
    /// every element calculation.
    pub(super) bands: Bands,
    pub result: Option<(String, Value)>,
    /// The result step on show, as an index into `targets`.
    pub(super) step: usize,
    pub showing_result: bool,
    pub message: Option<Result<String, String>>,
}

impl Default for ImpuritiesState {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            synced: None,
            targets: None,
            scalars: SCALARS
                .iter()
                .map(|(id, _, _)| Scalar {
                    id,
                    on: matches!(*id, "activity.total" | "heat.total"),
                    limit: None,
                })
                .collect(),
            nuclides: Vec::new(),
            new_nuclide: String::new(),
            new_element: String::new(),
            waste: false,
            target_class: "C",
            activated_metal: true,
            bands: Bands::default(),
            result: None,
            step: 0,
            showing_result: false,
            message: None,
        }
    }
}

/// The `sampling` block and `confidence_level` of a screen with nuclear-data bounds.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Bands {
    pub(super) on: bool,
    pub(super) confidence: f64,
    pub(super) samples: u32,
    pub(super) seed: u64,
    pub(super) cross_sections: bool,
    pub(super) decay: bool,
}

impl Default for Bands {
    fn default() -> Self {
        Self {
            on: false,
            confidence: 0.95,
            samples: minimum_samples(0.95),
            seed: 1,
            cross_sections: true,
            decay: true,
        }
    }
}

/// The confidence levels offered.
pub(super) const CONFIDENCES: [f64; 3] = [0.9, 0.95, 0.99];
/// The covariance the cross-section channel samples.
pub(super) const COVARIANCE: &str = "catalog:tendl-2025-irdff-ii-mf32-neutron-709g-covariance";

/// Fewest samples whose largest value is an upper bound at `confidence`: (1 − c)/2 ≥ cⁿ, so 72 at
/// 0.95. `actinv impurities` refuses fewer.
pub(super) fn minimum_samples(confidence: f64) -> u32 {
    (((1. - confidence) / 2.).ln() / confidence.ln()).ceil() as u32
}

pub(super) fn percent(confidence: f64) -> String {
    format!("{}%", compact_number(confidence * 100.))
}
