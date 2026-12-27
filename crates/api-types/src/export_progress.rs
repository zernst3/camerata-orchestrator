//! How far the export of a client package is (#1715), as the server tells the screen that waits
//! for it.

use serde::{Deserialize, Serialize};

/// What an export is doing, in the order it does it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportStep {
    /// Reading the inspection and the reviewer's decisions.
    #[default]
    ReadingInspection,
    /// Holding the evidence of each row against the code.
    CheckingEvidence,
    /// Writing the files of the package.
    WritingFiles,
    /// Every check of the package, before its PDF is made.
    CheckingPackage,
    /// Making the PDF.
    MakingPdf,
    /// Every check again, over the package as it ships.
    CheckingFinishedPackage,
}

/// What the server says of the exports of one inspection.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct InspectionExports {
    /// The saved inspection's own id, also when the question named none and meant the latest.
    /// `None` when the project has no such inspection.
    #[serde(default)]
    pub inspection: Option<String>,
    /// Where the export asked about is, while it runs.
    #[serde(default)]
    pub running: Option<ExportProgress>,
}

/// Where an export is: its step, and how much of the step is done when that can be counted.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct ExportProgress {
    pub step: ExportStep,
    /// How many parts of the step are done.
    #[serde(default)]
    pub done: usize,
    /// How many parts the step has; 0 for a step that is one piece.
    #[serde(default)]
    pub of: usize,
}
