#![allow(non_snake_case)] // field names are the JSON wire format (Z, A, LISO, heat_W_per_g)
//! spec -> result. The CLI, the Python API and the test harness all call this one path.
use crate::chain::{self, RateLedger};
use crate::cram::{step as cram_step, step_with_tangents, Cram};
use crate::cram_adjoint::step_adjoint;
use crate::damage::{DamageStepOut, PreparedDamageTable, RecoilCumulative};
use crate::depletion::{DepletionTracker, LossCovariance, Tracked};
use crate::fission_count::{self, FissionStepOut};
use crate::fission_mix;
use crate::gas;
use crate::photon::{self, PhotonDiagnostics, PhotonResponse, PhotonSourceOut};
use crate::power::{self, summarize_kerma, KermaStepOut, PowerStepOut};
use crate::quantity::{AtomsPerGram, FluxMultiplier, Kelvin, Seconds};
use crate::radiological::{PreparedRadiologicalTable, RadiologicalStepOut};
use crate::sparse::Csc;
use crate::spec::{
    DamageOptions, DecayRef, FissionYieldOptions, HashedFileRef, KermaOptions, LibraryRef,
    MissingSpectra, PhotonOptions, PhysicalInputs, PhysicalStep, Projectile, RadiologicalOptions,
    SelfShieldingOptions, SensitivityLists, SensitivityMethod, Spec, Spectrum,
    SpontaneousFissionOptions, StepLibrary, UncertaintyOptions,
};
use crate::summary::{self, StateAtoms, StepSummary};
use crate::uncertainty::{
    self as uncertainty_report, BandInput, ChannelData, DecayParameter, DecaySensitivityOut,
    DesignParameterEntry, DesignReactionEntry, DesignReport, FluxParameter, FluxSensitivityOut,
    IsomerChannelEntry, IsomerPathwayProduct, IsomerPathwayShare, IsomerReport,
    IsomerVarianceShares, SensitivityOut, SensitivityParameter, StepUncertainty, VoiEntry,
    VoiReport, VoiUnranked, YieldParameter, YieldSensitivityOut,
};
use actinv_data::{
    composition, covariance, decay, fission,
    groups::GroupStructure,
    kerma::KermaTable,
    library::{self, ReactionLibrary},
    prepared as prepared_data,
};
use num_complex::Complex64 as C64;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Read;
use std::sync::{Mutex, OnceLock};

mod activation_library;
mod adjoint;
mod cache;
mod certificate_blocks;
mod collapse_context;
mod collapse_inputs;
mod completeness_audit;
mod covariance_subset;
mod cross_section_overrides;
mod damage_setup;
mod data_files;
mod decay_setup;
mod depletion_table;
mod design_report;
mod execute;
mod extra_spectra_collapse;
mod feed_removal;
mod fission_count_setup;
mod flux_basis;
mod formulation;
mod initial_vector;
mod kerma_setup;
mod ledger_blocks;
mod material_setup;
mod mode_decision;
mod optical_depth;
mod pathway_decomposition;
mod pathway_outputs;
mod pathway_routes;
mod power_schedule;
mod prepare;
mod prepared_run;
mod prune;
mod prune_bounds;
mod reaction_assembly;
mod restrict;
mod result_certificate;
mod result_ledger;
mod route_setup;
mod row_subset;
mod run_result;
mod screening;
mod sensitivity_reports;
mod solve;
mod step_outputs;
mod step_spectra;
mod step_uncertainty;
mod uncertainty_setup;

pub(crate) use self::activation_library::library_index_target_keys;
pub use self::activation_library::{CellCollapse, MeshFluxOrigin};
pub use self::cache::{run_with_cache, PreparedCache};
pub use self::prepared_run::PreparedRun;
pub(crate) use self::prepared_run::YieldInputs;
pub(crate) use self::run_result::name_of;
pub use self::run_result::{GasOut, GasSpecies, Heat, NuclideOut, Pathway, RunResult, StepOut};

use self::activation_library::*;
use self::adjoint::*;
use self::data_files::*;
use self::design_report::*;
use self::prepared_run::*;
use self::run_result::*;
use self::sensitivity_reports::*;
use self::step_outputs::*;
use self::step_uncertainty::*;

/// Joules per electronvolt.
pub const EV: f64 = 1.602176634e-19;

/// Why a run was refused, by kind. A study files a case whose run ends in `ContractGap` as outside the data
/// coverage, not as failed; the kind is set where the refusal is raised, never read back from the message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunError {
    /// The declared data does not cover the case and the spec asked for complete coverage
    /// (`require_complete`, `require_shielding_complete`): a nuclide with no table row, a response
    /// with a partially covered channel.
    ContractGap(String),
    /// Everything else: an unreadable or malformed input, an invalid option, an internal error.
    Failed(String),
}

impl RunError {
    /// The message, the same text whatever the kind.
    pub fn message(&self) -> &str {
        match self {
            Self::ContractGap(message) | Self::Failed(message) => message,
        }
    }

    /// True for a refusal that says the case lies outside the declared data coverage.
    pub fn is_contract_gap(&self) -> bool {
        matches!(self, Self::ContractGap(_))
    }
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl From<String> for RunError {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

impl From<&str> for RunError {
    fn from(message: &str) -> Self {
        Self::Failed(message.to_owned())
    }
}

impl From<RunError> for String {
    fn from(error: RunError) -> Self {
        match error {
            RunError::ContractGap(message) | RunError::Failed(message) => message,
        }
    }
}

/// Stage timing for the speed controls; not a user feature and never part of the result. When disabled it doesn't
/// read the clock. It also notes whether the run's refusal was a contract gap, so the run's `String` error can
/// be given its kind at the edge ([`PreparedRun::run_classified`]) without the stages changing their types.
#[derive(Default)]
struct RunProfiler {
    enabled: bool,
    stages_ms: BTreeMap<&'static str, f64>,
    contract_gap: bool,
}

impl RunProfiler {
    fn from_environment() -> Self {
        Self {
            enabled: std::env::var_os("ACTINV_P14_PROFILE").is_some(),
            stages_ms: BTreeMap::new(),
            contract_gap: false,
        }
    }

    /// Notes the kind of a refusal on its way up as a plain message.
    fn refuse(&mut self, error: RunError) -> String {
        self.contract_gap |= error.is_contract_gap();
        error.into()
    }

    fn disabled() -> Self {
        Self::default()
    }

    fn start(&self) -> Option<crate::clock::Instant> {
        self.enabled.then(crate::clock::Instant::now)
    }

    fn finish(&mut self, name: &'static str, started: Option<crate::clock::Instant>) {
        if let Some(started) = started {
            self.stages_ms
                .insert(name, started.elapsed().as_secs_f64() * 1e3);
        }
    }

    fn emit(&self, total: std::time::Duration) {
        if !self.enabled {
            return;
        }
        let total_ms = total.as_secs_f64() * 1e3;
        let accounted_ms: f64 = self.stages_ms.values().sum();
        eprintln!(
            "ACTINV_P14_CORE_PROFILE {}",
            serde_json::json!({
                "schema": "actinv-p14-core-profile-1",
                "stages_ms": self.stages_ms,
                "accounted_ms": accounted_ms,
                "total_core_ms": total_ms,
                "uninstrumented_core_ms": (total_ms - accounted_ms).max(0.0),
            })
        );
    }
}

/// Run `spec` reading every input it names from `inputs` (path → bytes) instead of the file
/// system, for hosts that have none (the browser). A path the spec names but `inputs` lacks is an
/// error. The result is the one [`run`] gives for the same bytes on disk, apart from wall times,
/// which are zero where there is no clock. Covariance-based uncertainty is not available here.
pub fn run_with_inputs(
    spec: &Spec,
    entry_point: &str,
    inputs: HashMap<String, Vec<u8>>,
) -> Result<RunResult, String> {
    let _inputs = MemoryInputsGuard::install(inputs);
    run(spec, entry_point)
}

/// Runs a spec from the given entry point with a fresh cache, reading its inputs from the file
/// system.
pub fn run(spec: &Spec, entry_point: &str) -> Result<RunResult, String> {
    run_with_cache(spec, entry_point, &mut PreparedCache::new())
}

#[cfg(test)]
mod adjoint_tests;
#[cfg(test)]
mod depletion_prepared_tests;
#[cfg(test)]
mod fission_prepared_tests;
#[cfg(test)]
mod flux_channel_tests;
#[cfg(test)]
mod gas_prepared_tests;
#[cfg(test)]
mod library_index_target_tests;
#[cfg(test)]
mod p164_design_order_tests;
#[cfg(test)]
mod projectile_output_tests;
#[cfg(test)]
mod step_library_tests;
#[cfg(test)]
mod step_outputs_tests;
