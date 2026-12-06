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
    pub const ALL: [Command; 22] = [
        Command::Decide,
        Command::Optimize,
        Command::StudyRun,
        Command::StudyValidate,
        Command::WastePackage,
        Command::WasteBounds,
        Command::WasteUncertainty,
        Command::WasteIntrusionScreen,
        Command::Mesh,
        Command::Twin,
        Command::Reverse,
        Command::ReverseQualified,
        Command::EvalSpread,
        Command::ImportFlux,
        Command::ExportOpenmc,
        Command::ExportMcnp,
        Command::ExportOpenmcMesh,
        Command::ExportR2s,
        Command::ExportR2sJoint,
        Command::ExportSource,
        Command::DataVerify,
        Command::Doctor,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Command::Decide => "decide",
            Command::Optimize => "optimize",
            Command::StudyRun => "study-run",
            Command::StudyValidate => "study-validate",
            Command::WastePackage => "waste-package",
            Command::WasteBounds => "waste-bounds",
            Command::WasteUncertainty => "waste-uncertainty",
            Command::WasteIntrusionScreen => "waste-intrusion-screen",
            Command::Mesh => "mesh",
            Command::Twin => "twin",
            Command::Reverse => "reverse",
            Command::ReverseQualified => "reverse-qualified",
            Command::EvalSpread => "eval-spread",
            Command::ImportFlux => "import-flux",
            Command::ExportOpenmc => "export-openmc",
            Command::ExportMcnp => "export-mcnp",
            Command::ExportOpenmcMesh => "export-openmc-mesh",
            Command::ExportR2s => "export-r2s",
            Command::ExportR2sJoint => "export-r2s-joint",
            Command::ExportSource => "export-source",
            Command::DataVerify => "data-verify",
            Command::Doctor => "doctor",
        }
    }

    /// What the status bar says while the command runs.
    pub fn label(self) -> &'static str {
        match self {
            Command::Decide => "Certifying the design",
            Command::Optimize => "Searching designs",
            Command::StudyRun => "Running the study",
            Command::StudyValidate => "Checking the study",
            Command::WastePackage => "Classifying the container",
            Command::WasteBounds => "Classifying activity ranges",
            Command::WasteUncertainty => "Sampling the waste class",
            Command::WasteIntrusionScreen => "Screening for intrusion",
            Command::Mesh => "Solving the mesh",
            Command::Twin => "Checking the facility",
            Command::Reverse | Command::ReverseQualified => "Fitting the flux to measurements",
            Command::EvalSpread => "Solving with both decay libraries",
            Command::ImportFlux => "Importing the mesh flux",
            Command::ExportOpenmc
            | Command::ExportMcnp
            | Command::ExportOpenmcMesh
            | Command::ExportR2s
            | Command::ExportR2sJoint
            | Command::ExportSource => "Writing the source",
            Command::DataVerify => "Verifying the data",
            Command::Doctor => "Checking the installation",
        }
    }

    /// Whether the command solves problems, so it runs in the isolated worker; the others read
    /// files and run on a thread.
    pub fn solves(self) -> bool {
        matches!(
            self,
            Command::Decide
                | Command::Optimize
                | Command::StudyRun
                | Command::WasteUncertainty
                | Command::Mesh
                | Command::Reverse
                | Command::ReverseQualified
                | Command::EvalSpread
        )
    }

    /// Whether the command reads `Job::document`; `doctor` takes one optionally.
    pub(super) fn needs_document(self) -> bool {
        matches!(
            self,
            Command::Decide
                | Command::Optimize
                | Command::StudyRun
                | Command::StudyValidate
                | Command::WastePackage
                | Command::WasteBounds
                | Command::WasteUncertainty
                | Command::WasteIntrusionScreen
                | Command::Mesh
                | Command::Twin
                | Command::Reverse
                | Command::ReverseQualified
                | Command::EvalSpread
        )
    }

    /// Whether a rerun may continue in a non-empty `out_dir` (with `args.resume` true).
    pub fn resumable(self) -> bool {
        matches!(self, Command::Optimize | Command::StudyRun | Command::Mesh)
    }
}
