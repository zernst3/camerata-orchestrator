//! The questions the agent is given: what was reported, what is open, the code, and what the code's
//! own search already found for the names the file receives something under.

use camerata_api_types::app_server::Place;

use super::judge::Row;
use super::suppliers::Suppliers;
use super::Question;
use crate::ai_audit::title_and_explanation;
use crate::onboard::Finding;
use crate::two_ends::{own_words, sheet::Sheet, RepoCode};

/// Where the agent finds the questions.
pub const SHEET_PATH: &str = "_camerata/trace/questions.md";

/// How many rows of a question are shown with their code. The rest is named.
const MOST_SHOWN: usize = 3;
/// How many names of a file, and places of a name, the sheet lists.
const MOST_NAMES: usize = 6;
const MOST_PLACES: usize = 12;
/// How much of a text an earlier agent wrote is repeated.
const MOST_LETTERS: usize = 700;

/// One question of a sheet: its number and its rows as the judge needs them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub n: u32,
    /// Its place in the list of questions.
    pub question: usize,
    pub rows: Vec<Row>,
}

/// The sheet for the questions at `these` places of `questions`.
pub fn sheet(
    these: &[usize],
    questions: &[Question],
    findings: &[Finding],
    code: &[RepoCode],
    suppliers: &Suppliers<'_>,
) -> Sheet<Asked> {
    let mut sheet = Sheet::default();
    sheet.line("# Open questions");
    sheet.line("");
    sheet.line("The repositories of the inspection:");
    for repo in code {
        sheet.line(&format!("- `{}/`", repo.folder));
    }
    let words = |text: &str| own_words(&crate::name_links::cut(text, MOST_LETTERS));
    for (n, &at) in these.iter().enumerate() {
        let n = u32::try_from(n + 1).unwrap_or(u32::MAX);
        let question = &questions[at];
        let mut rows = Vec::new();
        sheet.line("");
        sheet.line(&format!("## Question {n}"));
        sheet.line("");
        sheet.line(&format!("What is open: {}", words(&question.open)));
        for (shown, f) in question.rows.iter().map(|&row| &findings[row]).enumerate() {
            let Some(repo) = code.iter().find(|c| c.repo == f.repo) else {
                continue;
            };
            let path = repo.in_room(&f.path);
            let (title, explanation) = title_and_explanation(f);
            sheet.line("");
            sheet.line(&format!(
                "Reported at {} line {}, rated {}: {}",
                own_words(&path),
                f.line,
                f.severity,
                words(title)
            ));
            if shown == 0 {
                sheet.line(&words(explanation));
            }
            if shown < MOST_SHOWN && repo.text_of(&f.path).is_some() {
                let line = u32::try_from(f.line.max(1)).unwrap_or(u32::MAX) as usize;
                let place = Place {
                    path: f.path.clone(),
                    line,
                    end_line: line,
                };
                sheet.code(repo, &place);
            }
            rows.push(Row {
                path,
                severity: f.severity.clone(),
            });
        }
        found_already(&mut sheet, &rows, suppliers);
        sheet.questions.push(Asked {
            n,
            question: at,
            rows,
        });
    }
    sheet
}

/// What the code's own search finds for the names the files of the question receive something
/// under. The agent starts from there and doesn't have to search for them first.
fn found_already(sheet: &mut Sheet<Asked>, rows: &[Row], suppliers: &Suppliers<'_>) {
    let mut names = Vec::new();
    for row in rows {
        for hop in suppliers.received_in(&row.path) {
            if !names.contains(&hop) {
                names.push(hop);
            }
        }
    }
    for hop in names.iter().take(MOST_NAMES) {
        let name = own_words(&crate::name_links::cut(&hop.name, 100));
        let kind = hop.kind.word();
        sheet.line("");
        match suppliers.of(hop) {
            Err(_) => {}
            Ok(places) if places.is_empty() => {
                sheet.line(&format!(
                    "The code's own search finds nothing that supplies the {kind} `{name}`."
                ));
            }
            Ok(places) => {
                sheet.line(&format!(
                    "The code's own search finds the {kind} `{name}` at:"
                ));
                for place in places.iter().take(MOST_PLACES) {
                    sheet.line(&format!("- {} line {}", own_words(&place.path), place.line));
                }
                if places.len() > MOST_PLACES {
                    let more = places.len() - MOST_PLACES;
                    sheet.line(&format!("- and {more} more places"));
                }
            }
        }
    }
}
