//! Build options: capture-photon and continuum-recoil treatments.

use crate::activation::Projectile;
use crate::groups::GroupStructure;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// How capture photons are treated in the damage build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapturePhotons {
    /// Evaluated MF=6 photon spectra where the evaluation carries them, else the excitation energy as one photon.
    Evaluated,
    /// Always the excitation energy emitted as one photon (NJOY HEATR `capdam`, used for evaluations without MF=6
    /// photons).
    OnePhoton,
    /// NJOY HEATR's treatment of MF=6 photons (`tabsq6`): each photon's recoil is partitioned separately, with no
    /// incident-neutron momentum; the one-photon treatment where the evaluation has no MF=6 photons.
    PerPhoton,
}

impl CapturePhotons {
    /// Parses a capture-photon mode name (`evaluated` or `one-photon`).
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "evaluated" => Ok(Self::Evaluated),
            "one-photon" => Ok(Self::OnePhoton),
            "per-photon" => Ok(Self::PerPhoton),
            _ => Err(format!(
                "unknown capture photon treatment '{value}'; expected evaluated, one-photon or per-photon"
            )),
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Evaluated => "evaluated",
            Self::OnePhoton => "one-photon",
            Self::PerPhoton => "per-photon",
        }
    }
}

/// Source of the recoil of continuum reactions in the damage build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContinuumRecoil {
    /// Recoil from momentum conservation with the emitted particle's evaluated energy and angular distribution.
    Kinematic,
    /// The evaluation's own residual-nucleus recoil spectrum where the MF=6 section carries one (NJOY HEATR's
    /// treatment), else the kinematic recoil.
    Evaluated,
}

impl ContinuumRecoil {
    /// Parses a continuum-recoil mode name (`kinematic` or `evaluated`).
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "kinematic" => Ok(Self::Kinematic),
            "evaluated" => Ok(Self::Evaluated),
            _ => Err(format!(
                "unknown continuum recoil treatment '{value}'; expected kinematic or evaluated"
            )),
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Kinematic => "kinematic",
            Self::Evaluated => "evaluated",
        }
    }
}

/// Settings of a kinematic damage-table build: projectile, groups, temperature (K), displacement energies
/// (eV), recoil and photon modes, and cache.
#[derive(Clone, Debug)]
pub struct KinematicOptions {
    pub projectile: Option<Projectile>,
    pub groups: GroupStructure,
    pub temperature_K: f64,
    pub cache: Option<PathBuf>,
    /// Element symbol -> `E_d` (eV); elements absent use their standard energy, else `default_displacement_energy_eV`.
    pub displacement_energy_eV: BTreeMap<String, f64>,
    pub default_displacement_energy_eV: f64,
    pub capture_photons: CapturePhotons,
    pub continuum_recoil: ContinuumRecoil,
    pub grid_density: f64,
    /// Record a failing evaluation in the table's `failed` array instead of aborting the build.
    pub continue_on_error: bool,
}
