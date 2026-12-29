//! The checks of the report (#446) and the only way to a finished one.
//!
//! [`release`] builds the page from the reviewed statuses, checks its data, compiles it and checks
//! the text of the finished PDF. Any problem refuses the report, and nothing is handed out. The
//! compile itself needs the release module's proof, so no other code can make the PDF.
//!
//! These checks are not part of [`crate::release_gate::CheckId`]: that list is printed into every
//! package's manifest, and a normal inspection's package must stay as it is.

use std::collections::BTreeMap;

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::claim::{banned_in, claim};
use super::facts::{Facts, SeverityCounts};
use super::page::{build, commit_name, Names, Page, MAIN_ROWS};
use super::review::Reviewed;
use crate::client_text::ClientPaths;
use crate::reinspection::delivered::{DeliveredList, DeliveredRows, Severity};
use crate::release_gate::text_style::{pdf_text, PdfText};

/// The pages the claim and the counts may take. The annex comes after them.
const MAIN_PAGES: usize = 2;

/// The heading the annex starts with, as the template prints it.
pub const ANNEX: &str = "Annex: more critical and high problems";

/// One check of the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    /// The owner confirmed every critical and high status.
    Confirmed,
    /// No unsettled status disagrees with the fix record.
    FixRecord,
    /// The statuses are about the rows the client holds, each once.
    Rows,
    /// The page's counts are the counts of the reviewed statuses.
    Facts,
    /// The page's claim is what the counts allow, word for word, and the PDF prints it.
    Claim,
    /// Nothing on the pages says more than the owner's rule allows.
    Wording,
    /// The half about the changed code stands only when every changed file was read in full.
    ChangedCode,
    /// The page says so when the rules were not the original's.
    Rules,
    /// The finished pages: readable, complete and not too many.
    Pages,
    /// No dash, secret or folder of the operator.
    Text,
}

/// One problem that refuses the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Refused {
    pub check: Check,
    /// What the owner reads.
    pub message: String,
}

/// The refusal of a report: every problem found.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReleaseError {
    #[error("The report was not made: {}", sentences(.0))]
    Refused(Vec<Refused>),
    #[error("The report's PDF could not be made: {0}")]
    Compile(String),
}

fn sentences(refused: &[Refused]) -> String {
    refused
        .iter()
        .map(|r| r.message.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A finished report. Only [`release`] makes one: the private field keeps the rest of this crate
/// from building one, which `#[non_exhaustive]` would not.
#[derive(Debug, Clone)]
#[allow(clippy::manual_non_exhaustive)]
pub struct AfterFixesReport {
    pub pdf: Vec<u8>,
    /// The page's data as JSON: the machine-readable copy of the report.
    pub json: Vec<u8>,
    _checked: (),
}

/// What passed the checks before the compile. Only this module makes one, and the release module
/// compiles nothing else for this report.
pub struct CheckedPage {
    data: String,
}

impl CheckedPage {
    pub(crate) fn data(&self) -> &str {
        &self.data
    }
}

/// `n` with the singular or the plural after it.
fn n_of(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// Every check that needs no PDF.
#[must_use]
pub fn check_page(reviewed: &Reviewed, delivered: &DeliveredRows, page: &Page) -> Vec<Refused> {
    let mut out = Vec::new();
    let mut refuse = |check: Check, message: String| out.push(Refused { check, message });

    let waiting = reviewed.waiting();
    let major = waiting
        .iter()
        .filter(|p| p.found.severity.is_major())
        .count();
    if major > 0 {
        refuse(
            Check::Confirmed,
            n_of(
                major,
                "critical or high status is not confirmed.",
                "critical or high statuses are not confirmed.",
            ),
        );
    }
    if waiting.len() > major {
        refuse(
            Check::Confirmed,
            n_of(
                waiting.len() - major,
                "medium or low status was decided on other evidence and is not confirmed.",
                "medium and low statuses were decided on other evidence and are not confirmed.",
            ),
        );
    }
    let disagree = waiting
        .iter()
        .filter(|p| p.disagreement().is_some())
        .count();
    if disagree > 0 {
        refuse(
            Check::FixRecord,
            n_of(
                disagree,
                "status disagrees with the fix record.",
                "statuses disagree with the fix record.",
            ),
        );
    }
    if let Some(why) = rows_differ(reviewed, delivered, page) {
        refuse(Check::Rows, why);
    }

    let facts = Facts::of(reviewed);
    if page.facts != facts {
        refuse(
            Check::Facts,
            "The counts on the page are not the counts of the reviewed statuses.".to_string(),
        );
    }
    let fresh = build(
        reviewed,
        &Names::default(),
        chrono::DateTime::UNIX_EPOCH,
        page.example,
        page.main_rows,
    );
    let same = |a: &[super::page::Count], b: &[super::page::Count]| a == b;
    if !same(&page.original_counts, &fresh.original_counts)
        || !same(&page.major_counts, &fresh.major_counts)
        || page.remaining != fresh.remaining
        || page.checked != fresh.checked
    {
        refuse(
            Check::Facts,
            "A number or a sentence on the page is not the one the statuses give.".to_string(),
        );
    }
    if page.claim != claim(&facts, &commit_name(reviewed)) {
        refuse(
            Check::Claim,
            "The claim on the page is not the one the statuses allow.".to_string(),
        );
    }
    let says_no_new = page.claim.iter().any(|s| s.contains(super::claim::NO_NEW));
    if says_no_new && !facts.no_new_major() {
        refuse(
            Check::ChangedCode,
            "The page says that the changed code shows no new problems, and the inspection does \
             not carry that."
                .to_string(),
        );
    }
    let says_same_rules = page
        .checked
        .iter()
        .any(|s| s.contains("the same as in the original inspection"));
    if facts.same_rules != says_same_rules {
        refuse(
            Check::Rules,
            "What the page says about the rules of the original inspection is not what was used."
                .to_string(),
        );
    }
    out.extend(wording(&page_text(page), page));
    let named = [
        page.prepared
            .trim()
            .starts_with("Prepared and reviewed by  on"),
        page.original_date.is_empty(),
        page.final_date.is_empty(),
    ];
    if named.contains(&true) {
        out.push(Refused {
            check: Check::Pages,
            message: "The page does not say who prepared it, or a date is missing.".to_string(),
        });
    }
    out
}

/// Where the statuses and the frozen rows differ, or the list misses or repeats a problem.
fn rows_differ(reviewed: &Reviewed, delivered: &DeliveredRows, page: &Page) -> Option<String> {
    if reviewed.verification.original.package != delivered.package {
        return Some("The statuses belong to another package than the one delivered.".to_string());
    }
    let rows: Vec<(&str, Severity, DeliveredList)> = delivered
        .problems()
        .iter()
        .map(|(head, _)| (head.id.0.as_str(), head.severity.counted(), head.list))
        .collect();
    let given: Vec<(&str, Severity, DeliveredList)> = reviewed
        .problems
        .iter()
        .map(|p| (p.found.row.0.as_str(), p.found.severity, p.found.list))
        .collect();
    if rows != given {
        return Some("The statuses are not about the rows that were delivered.".to_string());
    }
    let mut wanted: Vec<&str> = rows
        .iter()
        .filter(|(_, severity, _)| severity.is_major())
        .map(|(id, _, _)| *id)
        .collect();
    let mut on_page: Vec<&str> = page.problems.iter().map(|p| p.id.as_str()).collect();
    wanted.sort_unstable();
    on_page.sort_unstable();
    if wanted != on_page {
        return Some(
            "The page does not list every critical and high problem of the original report once."
                .to_string(),
        );
    }
    let right = |shown: &super::page::ListedProblem| {
        reviewed.problems.iter().any(|p| {
            p.found.row.0 == shown.id
                && p.status.word() == shown.status
                && p.found.severity.word() == shown.severity
                && p.found.headline == shown.headline
        })
    };
    if !page.problems.iter().all(right) {
        return Some("A problem on the page has another status than the reviewed one.".to_string());
    }
    let majors = SeverityCounts {
        critical: page
            .new_problems
            .iter()
            .filter(|n| n.severity == Severity::Critical.word())
            .count(),
        high: page
            .new_problems
            .iter()
            .filter(|n| n.severity == Severity::High.word())
            .count(),
        ..SeverityCounts::default()
    };
    let new = Facts::of(reviewed).new;
    ((majors.critical, majors.high) != (new.critical, new.high))
        .then(|| "The page does not list every new critical and high problem.".to_string())
}

/// Every text on the page, one per line.
fn page_text(page: &Page) -> String {
    fn walk(value: &serde_json::Value, out: &mut Vec<String>) {
        match value {
            serde_json::Value::String(s) => out.push(s.clone()),
            serde_json::Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
            serde_json::Value::Object(map) => map.values().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(&serde_json::json!(page), &mut out);
    out.join("\n")
}

/// Text without its spaces, in lower case: a PDF breaks lines wherever it needs to.
fn squeezed(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// The words on the pages that say too much.
///
/// The original headlines, the names and the paths are quoted, not claimed: a headline such as
/// "The session cookie is not marked secure" is the client's own report. They are taken out before
/// the search. A headline still can't say that there are no problems.
fn wording(text: &str, page: &Page) -> Vec<Refused> {
    let headlines: Vec<&str> = page
        .problems
        .iter()
        .map(|p| p.headline.as_str())
        .chain(page.new_problems.iter().map(|p| p.headline.as_str()))
        .collect();
    let mut quoted: Vec<String> = headlines
        .iter()
        .copied()
        .chain(page.problems.iter().flat_map(|p| {
            [
                p.place.as_str(),
                p.detail.as_str(),
                p.decision.as_str(),
                p.id.as_str(),
            ]
        }))
        .chain(page.new_problems.iter().map(|p| p.place.as_str()))
        .chain(page.repos.iter().map(|r| r.name.as_str()))
        .chain([
            page.cover.client_name.as_str(),
            page.cover.brand.as_deref().unwrap_or_default(),
            page.prepared.as_str(),
        ])
        .map(squeezed)
        .filter(|q| !q.is_empty())
        .collect();
    quoted.sort_by_key(|q| std::cmp::Reverse(q.len()));
    quoted.dedup();
    let mut own = squeezed(text);
    for quote in &quoted {
        // A mark no phrase contains, so that what stands around a quote never joins.
        own = own.replace(quote.as_str(), "|");
    }
    let mut found: Vec<&str> = super::claim::BANNED
        .into_iter()
        .filter(|phrase| own.contains(&squeezed(phrase)))
        .collect();
    for headline in headlines {
        found.extend(
            banned_in(headline)
                .into_iter()
                .filter(|p| p.starts_with("no ")),
        );
    }
    found.sort_unstable();
    found.dedup();
    found
        .into_iter()
        .map(|phrase| Refused {
            check: Check::Wording,
            message: format!("The report may not say \"{phrase}\"."),
        })
        .collect()
}

/// The checks of the finished PDF.
fn check_pdf(page: &Page, names: &ClientPaths, pdf: &[u8]) -> Vec<Refused> {
    let pages = match pdf_text(pdf) {
        PdfText::Pages(pages) => pages,
        PdfText::NotJudged => return vec![unreadable("it is not a finished PDF")],
        PdfText::Unreadable(why) => return vec![unreadable(&why)],
    };
    let mut out = Vec::new();
    let whole = squeezed(&pages.join("\n"));
    for sentence in &page.claim {
        if !whole.contains(&squeezed(sentence)) {
            out.push(Refused {
                check: Check::Claim,
                message: format!("The finished PDF does not print: {sentence}"),
            });
        }
    }
    let listed = page
        .problems
        .iter()
        .map(|p| &p.headline)
        .chain(page.new_problems.iter().map(|p| &p.headline));
    let missing = listed.filter(|h| !whole.contains(&squeezed(h))).count();
    if missing > 0 {
        out.push(Refused {
            check: Check::Pages,
            message: format!(
                "{} missing in the finished PDF.",
                n_of(missing, "problem is", "problems are")
            ),
        });
    }
    if main_pages(&pages) > MAIN_PAGES {
        out.push(Refused {
            check: Check::Pages,
            message: format!("The report is longer than {MAIN_PAGES} pages before its annex."),
        });
    }
    out.extend(wording(&pages.join("\n"), page));
    out.extend(text_problems("the PDF", &pages.join("\n"), names));
    out
}

fn unreadable(why: &str) -> Refused {
    Refused {
        check: Check::Pages,
        message: format!("The finished PDF could not be read back: {why}."),
    }
}

/// The pages before the annex.
fn main_pages(pages: &[String]) -> usize {
    let annex = squeezed(ANNEX);
    pages
        .iter()
        .position(|p| squeezed(p).contains(&annex))
        .unwrap_or(pages.len())
}

/// The client's own paths in the two inspections. A word in one of them is the client's.
fn client_paths(reviewed: &Reviewed, delivered: &DeliveredRows) -> ClientPaths {
    let documents = [
        serde_json::to_vec(&reviewed.problems),
        serde_json::to_vec(&reviewed.verification.new_problems),
        serde_json::to_vec(delivered),
    ]
    .map(Result::unwrap_or_default);
    crate::release_gate::text_style::client_paths(&documents.each_ref().map(Vec::as_slice))
}

/// Dashes, secrets and the operator's folders in `text`.
fn text_problems(place: &str, text: &str, names: &ClientPaths) -> Vec<Refused> {
    use crate::release_gate::{operator_paths, secrets, text_style};
    let mut found = text_style::text_problems(place, text, names);
    found.extend(secrets::text_problems(place, text));
    found.extend(operator_paths::text_problems(
        place,
        "text",
        text,
        &operator_paths::roots(&[]),
    ));
    let kinds: BTreeMap<String, usize> = super::facts::tally(found.into_iter().map(|p| p.message));
    kinds
        .into_keys()
        .map(|message| Refused {
            check: Check::Text,
            message: format!("In {place}: {message}"),
        })
        .collect()
}

/// Check the data of `page` for the compile.
///
/// # Errors
/// Every problem of the page.
fn checked(
    reviewed: &Reviewed,
    delivered: &DeliveredRows,
    page: &Page,
    paths: &ClientPaths,
) -> Result<CheckedPage, Vec<Refused>> {
    let mut problems = check_page(reviewed, delivered, page);
    problems.extend(text_problems("the page", &page_text(page), paths));
    if !problems.is_empty() {
        return Err(problems);
    }
    let json = serde_json::to_vec_pretty(page).unwrap_or_default();
    let mut data = serde_json::json!(page);
    data["annex_title"] = ANNEX.into();
    data["data_hash"] = format!("{:x}", Sha256::digest(&json)).into();
    Ok(CheckedPage {
        data: data.to_string(),
    })
}

/// The report of `reviewed`, checked before and after the compile.
///
/// Long headlines can push the list past two pages. Then fewer rows stay on them and the others go
/// on the annex page.
///
/// # Errors
/// [`ReleaseError`] when a check refuses it or the PDF can't be made.
pub async fn release(
    reviewed: &Reviewed,
    delivered: &DeliveredRows,
    names: &Names,
    now: chrono::DateTime<chrono::Utc>,
    example: bool,
) -> Result<AfterFixesReport, ReleaseError> {
    let mut refused = Vec::new();
    let paths = client_paths(reviewed, delivered);
    for main_rows in [MAIN_ROWS, 18, 12, 6, 0] {
        let page = build(reviewed, names, now, example, main_rows);
        let checked = checked(reviewed, delivered, &page, &paths).map_err(ReleaseError::Refused)?;
        let pdf = crate::release_gate::compile_after_fixes(&checked)
            .await
            .map_err(|e| ReleaseError::Compile(format!("{e:#}")))?;
        refused = check_pdf(&page, &paths, &pdf);
        if refused.is_empty() {
            return Ok(AfterFixesReport {
                pdf,
                json: serde_json::to_vec_pretty(&page)
                    .map_err(|e| ReleaseError::Compile(e.to_string()))?,
                _checked: (),
            });
        }
        if refused.iter().any(|r| r.check != Check::Pages) {
            break;
        }
    }
    Err(ReleaseError::Refused(refused))
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
