//! The commands a job can run, with their names, status-bar labels and run rules.

use serde::{Deserialize, Serialize};

/// A command a job can run; the serialised name is the command-line name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    #[serde(rename = "decide")]
    Decide,
    #[serde(rename = "optimize")]
    Optimize,
    #[serde(rename = "study-run")]
    StudyRun,
    #[serde(rename = "study-validate")]
    StudyValidate,
    #[serde(rename = "waste-package")]
    WastePackage,
    #[serde(rename = "waste-bounds")]
    WasteBounds,
    #[serde(rename = "waste-uncertainty")]
    WasteUncertainty,
    #[serde(rename = "waste-intrusion-screen")]
    WasteIntrusionScreen,
    #[serde(rename = "mesh")]
    Mesh,
    #[serde(rename = "twin")]
    Twin,
    #[serde(rename = "reverse")]
    Reverse,
    #[serde(rename = "reverse-qualified")]
    ReverseQualified,
    #[serde(rename = "eval-spread")]
    EvalSpread,
    #[serde(rename = "import-flux")]
    ImportFlux,
    #[serde(rename = "export-openmc")]
    ExportOpenmc,
    #[serde(rename = "export-mcnp")]
    ExportMcnp,
    #[serde(rename = "export-openmc-mesh")]
    ExportOpenmcMesh,
    #[serde(rename = "export-r2s")]
    ExportR2s,
    #[serde(rename = "export-r2s-joint")]
    ExportR2sJoint,
    #[serde(rename = "export-source")]
    ExportSource,
    #[serde(rename = "data-verify")]
    DataVerify,
    #[serde(rename = "doctor")]
    Doctor,
}

impl Command {
    #[cfg(test)]
    pub const ALL: [Self; 22] = [
        Self::Decide,
        Self::Optimize,
        Self::StudyRun,
        Self::StudyValidate,
        Self::WastePackage,
        Self::WasteBounds,
        Self::WasteUncertainty,
        Self::WasteIntrusionScreen,
        Self::Mesh,
        Self::Twin,
        Self::Reverse,
        Self::ReverseQualified,
        Self::EvalSpread,
        Self::ImportFlux,
        Self::ExportOpenmc,
        Self::ExportMcnp,
        Self::ExportOpenmcMesh,
        Self::ExportR2s,
        Self::ExportR2sJoint,
        Self::ExportSource,
        Self::DataVerify,
        Self::Doctor,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Decide => "decide",
            Self::Optimize => "optimize",
            Self::StudyRun => "study-run",
            Self::StudyValidate => "study-validate",
            Self::WastePackage => "waste-package",
            Self::WasteBounds => "waste-bounds",
            Self::WasteUncertainty => "waste-uncertainty",
            Self::WasteIntrusionScreen => "waste-intrusion-screen",
            Self::Mesh => "mesh",
            Self::Twin => "twin",
            Self::Reverse => "reverse",
            Self::ReverseQualified => "reverse-qualified",
            Self::EvalSpread => "eval-spread",
            Self::ImportFlux => "import-flux",
            Self::ExportOpenmc => "export-openmc",
            Self::ExportMcnp => "export-mcnp",
            Self::ExportOpenmcMesh => "export-openmc-mesh",
            Self::ExportR2s => "export-r2s",
            Self::ExportR2sJoint => "export-r2s-joint",
            Self::ExportSource => "export-source",
            Self::DataVerify => "data-verify",
            Self::Doctor => "doctor",
        }
    }

    /// What the status bar says while the command runs.
    pub fn label(self) -> &'static str {
        match self {
            Self::Decide => "Certifying the design",
            Self::Optimize => "Searching designs",
            Self::StudyRun => "Running the study",
            Self::StudyValidate => "Checking the study",
            Self::WastePackage => "Classifying the container",
            Self::WasteBounds => "Classifying activity ranges",
            Self::WasteUncertainty => "Sampling the waste class",
            Self::WasteIntrusionScreen => "Screening for intrusion",
            Self::Mesh => "Solving the mesh",
            Self::Twin => "Checking the facility",
            Self::Reverse | Self::ReverseQualified => "Fitting the flux to measurements",
            Self::EvalSpread => "Solving with both decay libraries",
            Self::ImportFlux => "Importing the mesh flux",
            Self::ExportOpenmc
            | Self::ExportMcnp
            | Self::ExportOpenmcMesh
            | Self::ExportR2s
            | Self::ExportR2sJoint
            | Self::ExportSource => "Writing the source",
            Self::DataVerify => "Verifying the data",
            Self::Doctor => "Checking the installation",
        }
    }

    /// Whether the command solves problems, so it runs in the isolated worker; the others read
    /// files and run on a thread.
    pub fn solves(self) -> bool {
        matches!(
            self,
            Self::Decide
                | Self::Optimize
                | Self::StudyRun
                | Self::WasteUncertainty
                | Self::Mesh
                | Self::Reverse
                | Self::ReverseQualified
                | Self::EvalSpread
        )
    }

    /// Whether the command reads `Job::document`; `doctor` takes one optionally.
    pub(super) fn needs_document(self) -> bool {
        matches!(
            self,
            Self::Decide
                | Self::Optimize
                | Self::StudyRun
                | Self::StudyValidate
                | Self::WastePackage
                | Self::WasteBounds
                | Self::WasteUncertainty
                | Self::WasteIntrusionScreen
                | Self::Mesh
                | Self::Twin
                | Self::Reverse
                | Self::ReverseQualified
                | Self::EvalSpread
        )
    }

    /// Whether a rerun may continue in a non-empty `out_dir` (with `args.resume` true).
    pub fn resumable(self) -> bool {
        matches!(self, Self::Optimize | Self::StudyRun | Self::Mesh)
    }
}
