//! What the export panel says while an export runs (#1715): what it is doing, how far it is, and
//! that nobody has to wait for it.

use camerata_api_types::export_progress::{ExportProgress, ExportStep};

/// How often the panel asks how far the export is.
pub const ASK_EVERY: std::time::Duration = std::time::Duration::from_millis(500);

/// The line under the progress.
pub const MAY_LEAVE: &str = "You can leave this screen. The export goes on, and you are asked \
     where to save the package when it is ready.";

/// What the panel says once the server has answered and the package is on its way to a file.
pub const SAVING: &str = "The package is ready. Choose where to save it.";

/// Where a running export is, for the screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Running {
    /// The server is making the package.
    Making(ExportProgress),
    /// The package is made and is being saved.
    Saving,
}

impl Running {
    /// An export that has just begun.
    pub fn begun() -> Self {
        Self::Making(ExportProgress::default())
    }

    /// After the server was asked: what it says, or what was known when it has nothing to say.
    pub fn told(self, now: Option<ExportProgress>) -> Self {
        now.map_or(self, Self::Making)
    }

    /// What it is doing, in one line.
    pub fn line(self) -> String {
        match self {
            Self::Making(at) => progress_line(at),
            Self::Saving => SAVING.to_string(),
        }
    }
}

/// What an export is doing and how far it is: `Checking the package, 6 of 14`.
pub fn progress_line(at: ExportProgress) -> String {
    let doing = match at.step {
        ExportStep::ReadingInspection => "Reading the inspection and your decisions",
        ExportStep::CheckingEvidence => "Checking the evidence against the code",
        ExportStep::WritingFiles => "Writing the files of the package",
        ExportStep::CheckingPackage => "Checking the package",
        ExportStep::MakingPdf => "Making the PDF",
        ExportStep::CheckingFinishedPackage => "Checking the finished package",
    };
    if at.of == 0 {
        format!("{doing}\u{2026}")
    } else {
        format!("{doing}, {} of {}", at.done, at.of)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(step: ExportStep, done: usize, of: usize) -> ExportProgress {
        ExportProgress { step, done, of }
    }

    #[test]
    fn the_line_says_what_is_done_and_how_far_it_is() {
        for (now, line) in [
            (
                at(ExportStep::ReadingInspection, 0, 0),
                "Reading the inspection and your decisions\u{2026}",
            ),
            (
                at(ExportStep::CheckingEvidence, 0, 0),
                "Checking the evidence against the code\u{2026}",
            ),
            (
                at(ExportStep::WritingFiles, 0, 0),
                "Writing the files of the package\u{2026}",
            ),
            (
                at(ExportStep::CheckingPackage, 6, 14),
                "Checking the package, 6 of 14",
            ),
            (at(ExportStep::MakingPdf, 0, 0), "Making the PDF\u{2026}"),
            (
                at(ExportStep::CheckingFinishedPackage, 0, 14),
                "Checking the finished package, 0 of 14",
            ),
        ] {
            assert_eq!(Running::Making(now).line(), line);
        }
    }

    #[test]
    fn a_question_without_an_answer_keeps_what_was_known() {
        let known = Running::begun().told(Some(at(ExportStep::CheckingPackage, 6, 14)));
        assert_eq!(known.told(None), known);
        assert_eq!(known.line(), "Checking the package, 6 of 14");
        assert_eq!(Running::Saving.line(), SAVING);
    }
}
