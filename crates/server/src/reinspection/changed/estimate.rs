//! What an inspection of the chosen files is expected to cost, beside the full inspection of the
//! same code (#264). The planner and the rates are the ones a full inspection is estimated with;
//! only the files differ. It covers the reviewer's own calls, as `preflight::agent_finder_estimate`
//! does; the steps after it have estimates of their own.
//!
//! The rates were fitted on full inspections. A run over chosen files may open any other file for
//! context, and what that costs is not in them.

use std::collections::{BTreeSet, HashMap};

use camerata_ui_core::scan::{
    estimate_agent_finder, sum_agent_finder, AgentFinderEstimate, AgentFinderPieceSize,
};

use super::Chosen;
use crate::ai_audit::agent_finder::run::scoped::{Question, QUESTIONS_PER_SHEET};
use crate::onboard::count::counted_lines;
use crate::preflight::{agent_finder_pieces_of, agent_finder_pricing};

/// The two estimates side by side.
#[derive(Debug, Clone, PartialEq)]
pub struct Estimate {
    /// The parts of the chosen files.
    pub chosen: AgentFinderEstimate,
    pub questions: QuestionsEstimate,
    /// The full inspection of the same repositories.
    pub full: AgentFinderEstimate,
}

/// The step that asks about earlier problems. No run was measured yet, so it is priced like a part
/// that holds the files the questions are about.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct QuestionsEstimate {
    pub questions: usize,
    pub calls: usize,
    pub expected_usd: f64,
}

impl Estimate {
    /// The parts and the questions together.
    pub fn expected_usd(&self) -> f64 {
        self.chosen.expected_usd + self.questions.expected_usd
    }
}

/// The estimate for `repos`, each with the questions about it, on the finder model `model`
/// (`None` when the caller does not know it). `force_pieces` is the run's own setting.
pub fn estimate(
    repos: &[(&Chosen, &[Question])],
    force_pieces: Option<usize>,
    model: Option<&str>,
) -> Estimate {
    let pricing = agent_finder_pricing(model);
    let of = |repo: &str, files: &[(String, String)]| {
        let sizes: Vec<AgentFinderPieceSize> = agent_finder_pieces_of(repo, files, force_pieces)
            .into_iter()
            .map(|(piece, lines)| AgentFinderPieceSize {
                unit: piece.unit,
                files: piece.files.len(),
                lines,
            })
            .collect();
        estimate_agent_finder(&sizes, &pricing)
    };
    let (mut chosen, mut full) = (Vec::new(), Vec::new());
    let mut asked = QuestionsEstimate::default();
    for (repo, questions) in repos {
        let choice = &repo.choice;
        let paths: BTreeSet<&str> = choice.files.iter().map(|f| f.path.as_str()).collect();
        let files: Vec<(String, String)> = repo
            .files
            .iter()
            .filter(|(path, _)| paths.contains(path.as_str()))
            .cloned()
            .collect();
        chosen.push(of(&choice.commits.repo, &files));
        full.push(of(&choice.commits.repo, &repo.files));

        let lines: HashMap<&str, usize> = repo
            .files
            .iter()
            .map(|(path, text)| (path.as_str(), counted_lines(text)))
            .collect();
        asked.questions += questions.len();
        // A question about a file that is not there is not asked.
        let there: Vec<&str> = questions
            .iter()
            .map(|q| q.path.as_str())
            .filter(|path| lines.contains_key(path))
            .collect();
        for sheet in there.chunks(QUESTIONS_PER_SHEET) {
            let files: BTreeSet<&str> = sheet.iter().copied().collect();
            asked.calls += 1;
            asked.expected_usd += pricing.piece_usd(files.iter().map(|path| lines[path]).sum());
        }
    }
    Estimate {
        chosen: sum_agent_finder(&chosen),
        questions: asked,
        full: sum_agent_finder(&full),
    }
}
