//! The AI's texts in the words a client file may use (the framework wording contract, #487).
//!
//! No client file should sound like a certificate. The fixed texts, the templates and the rules
//! are held to that by the tests of this repository. The AI writes such words by itself, mostly
//! about a rule of the library ("conformance note"), in texts no test can see, so an export deals
//! with them here. It never blocks on one (Zach, 2026-12-25):
//!
//! 1. A sentence about one of our rules is said in plain words
//!    ([`camerata_rules::rule_talk_in_plain_words`]), when a reply is read and again on the copy an
//!    export reads ([`put_report`]), so an inspection saved before this build reads well too.
//! 2. What is left is listed for the reviewer ([`words_to_change`]), who changes the text or
//!    accepts it. The choice is kept with the project's edits ([`ClientTexts`]) and holds wherever
//!    the same text stands.
//!
//! A finding's text that speaks of another problem by the number the AI gave it ("problem 9") names
//! that problem's place instead ([`put_problem_places`]): no client file has those numbers.
//!
//! A text the reviewer wrote is never reworded: what sounds like a certificate in it is listed
//! like the rest.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use camerata_api_types::decisions::{Decision, DecisionState};
use camerata_api_types::edits::EditField;
use camerata_api_types::review_view::{WordToChange, WordToChangeField};
use camerata_rules::FrameworkRegistry;

use crate::ai_audit::agent_finder::reply::{
    FINDER_BUSINESS_CAPTURE, FINDER_PIECE_CAPTURE, FINDER_PROBLEM_CAPTURE,
};
use crate::edits::ClientText;
use crate::onboard::{Finding, ScanReport, SealedReport};
use crate::release_gate::framework_claims::ClaimContext;
use crate::report_export::{overlay::reviewer_edited_field, AppliedEdit, ReviewedReport};
use crate::review_tree::{NodeLevel, TreeNode};

/// The registry the contract reads. `None` when the compiled-in file does not parse: nothing is
/// rewritten then, and the release gate reports that it could not check the package.
static REGISTRY: LazyLock<Option<FrameworkRegistry>> =
    LazyLock::new(|| FrameworkRegistry::bundled().ok());

/// What every prompt that writes text for the client says about these words.
pub(crate) const CLIENT_WORDS_LINE: &str = "Never use the words compliant, compliance, conform, \
    conformance, certified, certification or accredited, in any form: a client's file must not \
    read like a certificate. Of code that does what the rule asks, say that it follows the rule.";

/// `text` with its sentences about a rule of ours in plain words.
pub(crate) fn rule_talk(text: &str) -> Cow<'_, str> {
    match REGISTRY.as_ref() {
        Some(registry) => camerata_rules::rule_talk_in_plain_words(text, registry),
        None => Cow::Borrowed(text),
    }
}

fn put(text: &mut String) {
    if let Cow::Owned(plain) = rule_talk(text) {
        *text = plain;
    }
}

/// The client's own names in `report`, which excuse a word they hold: the same names the gate reads
/// from the package.
fn context_of(report: &ScanReport) -> ClaimContext {
    let mut names: Vec<String> = report.repos.clone();
    for f in &report.findings {
        names.push(f.repo.clone());
        names.push(f.path.clone());
        names.extend(crate::release_gate::framework_claims::folders_of(&f.path));
    }
    names.sort();
    names.dedup();
    ClaimContext::new(&names)
}

/// What the reviewer decided about texts a client reads: the last record on each text.
#[derive(Debug, Clone, Default)]
pub struct ClientTexts {
    by_shown: HashMap<String, ClientText>,
    /// The texts the reviewer wrote, each with the text it stands for.
    written: HashMap<String, String>,
}

impl ClientTexts {
    pub(crate) fn of(records: &[ClientText]) -> Self {
        let mut by_shown: HashMap<String, ClientText> = HashMap::new();
        for r in records {
            by_shown.insert(r.shown.clone(), r.clone());
        }
        let written = by_shown
            .values()
            .filter_map(|r| Some((r.new.clone()?, r.shown.clone())))
            .collect();
        Self { by_shown, written }
    }

    /// The record whose text `text` is, when the reviewer wrote it in place of another.
    pub(crate) fn written(&self, text: &str) -> Option<&ClientText> {
        self.by_shown.get(self.written.get(text)?)
    }

    /// The text the reviewer wrote in place of `shown`.
    fn instead_of(&self, shown: &str) -> Option<&str> {
        self.by_shown.get(shown)?.new.as_deref()
    }

    /// Whether the reviewer accepted `text` as it stands.
    fn is_accepted(&self, text: &str) -> bool {
        let of = self.written(text).or_else(|| self.by_shown.get(text));
        of.is_some_and(|r| r.accepted && r.new.as_deref().unwrap_or(&r.shown) == text)
    }

    /// Every text the reviewer accepted as it stands.
    pub(crate) fn accepted(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .by_shown
            .values()
            .filter(|r| r.accepted)
            .map(|r| r.new.clone().unwrap_or_else(|| r.shown.clone()))
            .collect();
        out.sort();
        out
    }
}

/// `decisions` with the reasons the reviewer changed for the client. Only a reason a client reads
/// is changed ([`is_reason_printed`]); the store keeps the reason as it was given.
pub(crate) fn with_client_reasons(
    mut decisions: Vec<Decision>,
    records: &[ClientText],
) -> Vec<Decision> {
    if records.is_empty() {
        return decisions;
    }
    let texts = ClientTexts::of(records);
    for d in decisions.iter_mut().filter(|d| is_reason_printed(d)) {
        if let Some(new) = texts.instead_of(d.reason.trim()) {
            d.reason = new.to_string();
        }
    }
    decisions
}

/// Whether the package prints the reason of `d`: a live false positive's, and an accepted risk's
/// once the client confirmed it (`report_export::decisions_file`).
fn is_reason_printed(d: &Decision) -> bool {
    d.is_active()
        && match d.state {
            DecisionState::FalsePositive => true,
            DecisionState::Ignored => d.confirmed_by_client.is_some(),
            _ => false,
        }
}

/// `report` with every text the reviewer wrote for the client in the place of the one it stands
/// for. `printed` is the same report as an export prints it, which is what the reviewer read.
pub(crate) fn with_written_texts(
    report: &SealedReport,
    printed: &SealedReport,
    edits: &[AppliedEdit],
    texts: &ClientTexts,
) -> SealedReport {
    if texts.written.is_empty() {
        return report.clone();
    }
    // Both hold the same texts in the same order: only words differ.
    let mut new: Vec<Option<String>> = Vec::new();
    let mut printed: ScanReport = printed.as_scan_report().clone();
    each_text(&mut printed, edits, &mut |_, text, _, _| {
        new.push(texts.instead_of(text).map(str::to_string));
    });
    let mut new = new.into_iter();
    report.overlaid(|r| {
        each_text(r, edits, &mut |_, text, _, _| {
            if let Some(Some(new)) = new.next() {
                *text = new;
            }
        });
    })
}

/// The AI's texts of `report` as a client file prints them, in plain words. Called on the copy an
/// export reads, never on the stored run, with the edits applied to it. No row, key, count or
/// decision changes, and no text of the reviewer's.
pub(crate) fn put_report(report: &mut ScanReport, edits: &[AppliedEdit], texts: &ClientTexts) {
    put_problem_places(report, texts);
    each_text(report, edits, &mut |_, text, reviewers, _| {
        if !reviewers && texts.written(text).is_none() {
            put(text);
        }
    });
}

/// What [`each_text`] hands over: which text it is, the text, whether the reviewer wrote it in an
/// edit, and where it is (asked for only when wanted: a report holds many texts).
type Visit<'v> = dyn FnMut(WordToChangeField, &mut String, bool, &dyn Fn() -> WordToChange) + 'v;

/// Every text of `report` the AI or the reviewer wrote and a client's file prints: the rule groups
/// in the order of the tree, then the rows. The one list, so a text that is listed is also one that
/// can be changed.
fn each_text(report: &mut ScanReport, edits: &[AppliedEdit], visit: &mut Visit<'_>) {
    use WordToChangeField as Field;
    // The groups the reviewer named: those that hold a row the reviewer moved.
    let moved: HashSet<&str> = edits
        .iter()
        .filter(|e| e.field == EditField::Subgroup)
        .map(|e| e.key.as_str())
        .collect();
    let named: HashSet<String> = report
        .findings
        .iter()
        .filter(|f| moved.contains(f.site_key.as_str()))
        .filter_map(|f| f.group_path.get(2).cloned())
        .collect();
    let nodes = report.tree.iter_mut().flat_map(|t| &mut t.nodes);
    for node in nodes.filter(|n| n.level == NodeLevel::Subgroup) {
        let name = node.label.clone();
        let (id, rule_id) = (node.id.clone(), node.rule_ids.first().cloned());
        let at = || WordToChange {
            node_id: id.clone(),
            rule_id: rule_id.clone().unwrap_or_default(),
            place: name.clone(),
            ..WordToChange::default()
        };
        visit(Field::GroupName, &mut node.label, named.contains(&id), &at);
        for (field, edit, text) in [
            (Field::GroupCause, None, &mut node.cause),
            (
                Field::GroupSummary,
                Some(EditField::Summary),
                &mut node.summary,
            ),
            (
                Field::WhyBusiness,
                Some(EditField::WhyBusiness),
                &mut node.why_business,
            ),
            (
                Field::WhyTechnical,
                Some(EditField::WhyTechnical),
                &mut node.why_technical,
            ),
        ] {
            let edited = edit.is_some_and(|e| edits.iter().any(|a| a.key == id && a.field == e));
            if let Some(text) = text {
                visit(field, text, edited, &at);
            }
        }
        for outlier in &mut node.outliers {
            visit(Field::GroupDifference, &mut outlier.why, false, &at);
        }
    }
    for f in &mut report.findings {
        let place = at_row(f);
        let at = || place.clone();
        let own = |f: &Finding, field| reviewers_own(f, field);
        let (headline, detail) = (own(f, EditField::Headline), own(f, EditField::Detail));
        each_part_of_detail(f, &mut |field, text| {
            let edited = if field == Field::Headline {
                headline
            } else {
                detail
            };
            visit(field, text, edited, &at);
        });
        let (fix, business) = (own(f, EditField::Fix), own(f, EditField::Business));
        let group = f.group_path.get(2).is_some_and(|id| named.contains(id));
        if let Some(text) = f.fix_specific.as_mut() {
            visit(Field::Fix, text, fix, &at);
        }
        if let Some(text) = f.captures.get_mut(FINDER_BUSINESS_CAPTURE) {
            visit(Field::Business, text, business, &at);
        }
        let notes = f
            .captures
            .get_mut(crate::severity_bounds::SEVERITY_ADJUSTMENTS_CAPTURE);
        for text in notes.into_iter().chain(f.calibration_rationale.as_mut()) {
            visit(Field::SeverityReason, text, false, &at);
        }
        visit(Field::GroupName, &mut f.review.subgroup_label, group, &at);
        visit(Field::GroupCause, &mut f.review.subgroup_cause, false, &at);
        visit(
            Field::GroupDifference,
            &mut f.review.outlier_why,
            false,
            &at,
        );
    }
}

/// The title and the explanation of a row, each as a text of its own, written back together.
fn each_part_of_detail(f: &mut Finding, visit: &mut dyn FnMut(WordToChangeField, &mut String)) {
    let sep = crate::ai_audit::HEADLINE_SEP;
    match f.detail.split_once(sep) {
        Some((title, body)) => {
            let (mut title, mut body) = (title.to_string(), body.to_string());
            visit(WordToChangeField::Headline, &mut title);
            visit(WordToChangeField::Detail, &mut body);
            // A title with the separator in it would be read as two texts.
            f.detail = format!("{}{sep}{body}", title.replace(sep, " - "));
        }
        None => visit(WordToChangeField::Detail, &mut f.detail),
    }
}

/// Whether the reviewer wrote `field` of the row: an edit, or the whole row.
fn reviewers_own(f: &Finding, field: EditField) -> bool {
    reviewer_edited_field(f, field) || crate::possible_false_positive::is_reviewer_added(f)
}

/// A problem the AI speaks of by its own number.
static PROBLEM_NUMBER: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?P<open> ?\((?P<see>see )?)?\bproblem (?P<n>\d+)\b(?P<close>\))?")
        .expect("a fixed pattern")
});

/// `text` with every problem number replaced by the place `place_of` gives for it. A number with no
/// place goes: with its brackets, or as "another problem" in a sentence.
fn with_problem_places(text: &str, place_of: impl Fn(&str) -> Option<String>) -> Option<String> {
    let new = PROBLEM_NUMBER.replace_all(text, |c: &regex::Captures<'_>| {
        let open = c.name("open").map_or("", |m| m.as_str());
        let close = c.name("close").map_or("", |m| m.as_str());
        match (place_of(&c["n"]), !open.is_empty() && !close.is_empty()) {
            (Some(place), true) => format!("{open}{place}{close}"),
            (None, true) => String::new(),
            (Some(place), false) => format!("{open}the problem at {place}{close}"),
            (None, false) => format!("{open}another problem{close}"),
        }
    });
    match new {
        Cow::Owned(new) => Some(new),
        Cow::Borrowed(_) => None,
    }
}

/// Every finding's text without the numbers the AI gave its problems. A number counts within one
/// part of the inspection, so it is looked up among the rows of the same part.
fn put_problem_places(report: &mut ScanReport, texts: &ClientTexts) {
    let mut places: HashMap<(String, String), String> = HashMap::new();
    for f in &report.findings {
        let of = |name| f.captures.get(name).cloned();
        if let (Some(piece), Some(n)) = (of(FINDER_PIECE_CAPTURE), of(FINDER_PROBLEM_CAPTURE)) {
            places.entry((piece, n)).or_insert_with(|| place_of_row(f));
        }
    }
    for f in &mut report.findings {
        let Some(piece) = f.captures.get(FINDER_PIECE_CAPTURE).cloned() else {
            continue;
        };
        let place_of = |n: &str| places.get(&(piece.clone(), n.to_string())).cloned();
        let put = |text: &mut String| {
            if texts.written(text).is_none() {
                if let Some(new) = with_problem_places(text, place_of) {
                    *text = new;
                }
            }
        };
        let own = [
            EditField::Headline,
            EditField::Detail,
            EditField::Fix,
            EditField::Business,
        ]
        .map(|field| reviewers_own(f, field));
        each_part_of_detail(f, &mut |field, text| {
            if !own[usize::from(field == WordToChangeField::Detail)] {
                put(text);
            }
        });
        if !own[2] {
            f.fix_specific.iter_mut().for_each(put);
        }
        if !own[3] {
            let business = f.captures.get_mut(FINDER_BUSINESS_CAPTURE);
            business.into_iter().for_each(put);
        }
    }
}

/// `src/a.ts:12`, or the path alone for a whole file.
fn place_of_row(f: &Finding) -> String {
    if f.line == 0 {
        f.path.clone()
    } else {
        format!("{}:{}", f.path, f.line)
    }
}

/// The texts of `reviewed` that would make a client's file sound like a certificate and that the
/// reviewer has not accepted, as the export prints them. The same text in several places is one
/// entry, at the first of them.
pub(crate) fn words_to_change(reviewed: &ReviewedReport) -> Vec<WordToChange> {
    let mut printed: ScanReport = reviewed.printed().as_scan_report().clone();
    let texts = reviewed.client_texts();
    let ctx = context_of(&printed);
    let mut out: Vec<WordToChange> = Vec::new();
    let mut listed: HashMap<String, usize> = HashMap::new();
    let mut check = |field, text: &str, at: &dyn Fn() -> WordToChange| {
        if let Some(&i) = listed.get(text) {
            // A row repeats the texts of its group: that is no other place.
            let repeats = matches!(
                field,
                WordToChangeField::GroupName
                    | WordToChangeField::GroupCause
                    | WordToChangeField::GroupDifference
            ) && !at().key.is_empty();
            out[i].more_places += usize::from(!repeats);
            return;
        }
        let Some(word) = ctx.first_word(text) else {
            return;
        };
        if texts.is_accepted(text) {
            return;
        }
        listed.insert(text.to_string(), out.len());
        out.push(WordToChange {
            field,
            word,
            text: text.to_string(),
            ..at()
        });
    };
    each_text(
        &mut printed,
        reviewed.applied_edits(),
        &mut |field, text, _, at| check(field, text, at),
    );
    for d in reviewed.records().iter().filter(|d| is_reason_printed(d)) {
        let at = || WordToChange {
            place: "Reviewer decisions".to_string(),
            ..WordToChange::default()
        };
        check(WordToChangeField::DecisionReason, d.reason.trim(), &at);
    }
    out
}

/// The places of a finished package with such a word that nobody changed or accepted, as the export
/// answers them; `None` when there is none.
pub(crate) fn words_left(
    report: &crate::release_gate::GateReport,
) -> Option<camerata_api_types::review_view::WordsLeft> {
    const NAMED: usize = 10;
    let total = report.warnings().count();
    (total > 0).then(|| camerata_api_types::review_view::WordsLeft {
        total,
        first: report
            .warnings()
            .take(NAMED)
            .map(|p| camerata_api_types::review_view::WordLeft {
                file: p.file.clone(),
                location: p.location.clone(),
                around: p.evidence.clone().unwrap_or_default(),
            })
            .collect(),
    })
}

/// `json` with every character outside ASCII escaped, as a response header takes it.
pub(crate) fn ascii(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            let mut units = [0; 2];
            for unit in c.encode_utf16(&mut units) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    out
}

fn at_row(f: &Finding) -> WordToChange {
    WordToChange {
        key: f.site_key.clone(),
        node_id: f.group_path.get(2).cloned().unwrap_or_default(),
        rule_id: f.rule_id.clone(),
        place: place_of_row(f),
        ..WordToChange::default()
    }
}

#[cfg(test)]
#[path = "client_wording_tests.rs"]
mod tests;
