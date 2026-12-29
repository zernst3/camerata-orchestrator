//! The questions the agent is given: what was reported, what is open, the code, and what the code's
//! own search already found for the names the file receives something under.

use camerata_api_types::app_server::Place;

use super::judge::Row;
use super::others::Named;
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

/// How many places of a question are asked about. A question with more keeps the rest open.
const MOST_ASKED: usize = 30;

/// One place of a question on a sheet, with its numbers and its row as the judge needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub n: u32,
    /// Its number among the places of the question, from 1.
    pub place: u32,
    /// The question, by its place in the list of questions.
    pub question: usize,
    /// The row, by its place in the question.
    pub at: usize,
    pub row: Row,
}

/// What an agent is given: the questions and the other findings beside them, each by its number.
#[derive(Debug, Default)]
pub struct Asking {
    pub sheet: Sheet<Asked>,
    pub others: Vec<(u32, usize)>,
}

fn number(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The sheet for the questions at `these` places of `questions`.
pub fn sheet(
    these: &[usize],
    questions: &[Question],
    findings: &[Finding],
    named: &Named,
    code: &[RepoCode],
    suppliers: &Suppliers<'_>,
    corpus: Option<&camerata_rules::RuleSet>,
) -> Asking {
    let mut asking = Asking::default();
    let sheet = &mut asking.sheet;
    sheet.line("# Open questions");
    sheet.line("");
    sheet.line("The repositories of the inspection:");
    for repo in code {
        sheet.line(&format!("- `{}/`", repo.folder));
    }
    let words = |text: &str| own_words(&crate::name_links::cut(text, MOST_LETTERS));
    let title_of = |f: &Finding| words(title_and_explanation(f).0);
    for (n, &at) in these.iter().enumerate() {
        let n = number(n + 1);
        let question = &questions[at];
        sheet.line("");
        sheet.line(&format!("## Question {n}"));
        sheet.line("");
        sheet.line(&format!("What is open: {}", words(&question.open)));
        let beside = named.beside(question, findings, code, suppliers);
        let first = asking.others.len() + 1;
        let beside = (first..).map(number).zip(beside).collect::<Vec<_>>();
        let mut paths = Vec::new();
        let mut rules: Vec<(&str, String)> = Vec::new();
        let mut said: Vec<String> = Vec::new();
        for (row_at, &row) in question.rows.iter().enumerate().take(MOST_ASKED) {
            let f = &findings[row];
            let Some(repo) = code.iter().find(|c| c.repo == f.repo) else {
                continue;
            };
            let path = repo.in_room(&f.path);
            let is_lead = super::is_a_lead(f);
            sheet.line("");
            sheet.line(&format!(
                "Place {}: {} line {}, rated {}: {}",
                row_at + 1,
                own_words(&path),
                f.line,
                f.severity,
                title_of(f)
            ));
            if is_lead {
                sheet.line("Nobody reported this place as a problem yet.");
            } else {
                // A place that says the same as one before it says it once.
                let own = words(title_and_explanation(f).1);
                if !own.is_empty() && !said.contains(&own) {
                    sheet.line(&own);
                    said.push(own);
                }
            }
            // The lowest rating can't fall, so what its rule says about ratings changes nothing.
            let rule = if is_lead || super::judge::rank(&f.severity) <= super::judge::rank("low") {
                None
            } else {
                super::rating::text_of_rule(f, corpus)
            };
            if let Some(rule) = &rule {
                let id = crate::rule_fit::grouping_rule_id(f);
                sheet.line(&format!("Its rule: {}", own_words(id)));
                if !rules.iter().any(|(known, _)| *known == id) {
                    rules.push((id, rule.clone()));
                }
            }
            if row_at < MOST_SHOWN && repo.text_of(&f.path).is_some() {
                let line = number(f.line.max(1)) as usize;
                let place = Place {
                    path: f.path.clone(),
                    line,
                    end_line: line,
                };
                sheet.code(repo, &place);
            }
            paths.push(path.clone());
            sheet.questions.push(Asked {
                n,
                place: number(row_at + 1),
                question: at,
                at: row_at,
                row: Row {
                    path,
                    line: f.line.max(1),
                    place: number(row_at + 1),
                    severity: f.severity.clone(),
                    is_lead,
                    others: beside.iter().map(|(n, _)| *n).collect(),
                    said: super::wording::all_of(f),
                    open: question.open.clone(),
                    rule,
                },
            });
        }
        for (id, rule) in &rules {
            sheet.line("");
            sheet.line(&format!("What the rule {} says:", own_words(id)));
            for sentence in rule.lines() {
                sheet.line(&format!("- {sentence}"));
            }
        }
        found_already(sheet, &paths, suppliers);
        if !beside.is_empty() {
            sheet.line("");
            sheet.line("Other findings that may be about the same value:");
        }
        for (n, other) in &beside {
            let f = &findings[*other];
            let repo = code.iter().find(|c| c.repo == f.repo);
            let path = repo.map_or_else(|| f.path.clone(), |repo| repo.in_room(&f.path));
            sheet.line(&format!(
                "- finding {n}: {} line {}, rated {}: {}",
                own_words(&path),
                f.line,
                f.severity,
                title_of(f)
            ));
        }
        asking.others.extend(beside);
    }
    asking
}

/// What the code's own search finds for the names the files of the question receive something
/// under. The agent starts from there and doesn't have to search for them first.
fn found_already(sheet: &mut Sheet<Asked>, paths: &[String], suppliers: &Suppliers<'_>) {
    let mut names = Vec::new();
    for path in paths {
        for hop in suppliers.received_in(path) {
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
