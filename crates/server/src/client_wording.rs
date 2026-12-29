//! The AI's texts in the words a client file may use (the framework wording contract, #487).
//!
//! No client file should sound like a certificate. The fixed texts, the templates and the rules
//! are held to that by the tests of this repository. The AI writes such words by itself, mostly
//! about a rule of the library ("conformance note"), in texts no test can see, so an export deals
//! with them here. It never blocks on one, and never rewords one by itself (Zach, 2026-12-25): each
//! is listed for the reviewer ([`words_to_change`]), who changes the text or accepts it. The choice is
//! kept with the project's edits ([`ClientTexts`]) and holds wherever the same text stands.
//!
//! A finding's text that speaks of another problem by the number the AI gave it ("problem 9") names
//! that problem's place instead ([`put_problem_places`]): no client file has those numbers.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

use camerata_api_types::decisions::{Decision, DecisionState};
use camerata_api_types::edits::EditField;
use camerata_api_types::review_view::{WordToChange, WordToChangeField};

use crate::ai_audit::agent_finder::reply::{
    FINDER_BUSINESS_CAPTURE, FINDER_PIECE_CAPTURE, FINDER_PROBLEM_CAPTURE, FINDER_WHY_CAPTURE,
};
use crate::client_text::ClientPaths;
use crate::edits::ClientText;
use crate::onboard::{Finding, ScanReport, SealedReport};
use crate::release_gate::framework_claims::ClaimContext;
use crate::report_export::overlay::{
    reviewer_edited_field, REVIEWER_DETAIL_CAPTURE, REVIEWER_HEADLINE_CAPTURE,
    REVIEWER_SEVERITY_REASON_CAPTURE,
};
use crate::report_export::{ReviewedReport, CARRIED_FROM_CAPTURE};
use crate::review_tree::NodeLevel;

/// What every prompt that writes text for the client says about these words.
pub(crate) const CLIENT_WORDS_LINE: &str = "Never use the words compliant, compliance, conform, \
    conformance, certified, certification or accredited, in any form: a client's file must not \
    read like a certificate. Of code that does what the rule asks, say that it follows the rule.";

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
    /// The texts the reviewer wrote, each with every text it stands for: the same words may have
    /// been written in place of several.
    written: HashMap<String, Vec<String>>,
}

impl ClientTexts {
    /// A text the reviewer wrote goes in with the punctuation a client file may have, as their
    /// edits do: a long dash in it would refuse the whole package ([`crate::client_text::plain`]).
    pub(crate) fn of(records: &[ClientText]) -> Self {
        let mut by_shown: HashMap<String, ClientText> = HashMap::new();
        for r in records {
            let mut r = r.clone();
            r.new = r.new.map(|t| crate::client_text::plain(&t).into_owned());
            by_shown.insert(r.shown.clone(), r);
        }
        let mut written: HashMap<String, Vec<String>> = HashMap::new();
        for r in by_shown.values() {
            if let Some(new) = &r.new {
                written
                    .entry(new.clone())
                    .or_default()
                    .push(r.shown.clone());
            }
        }
        written.values_mut().for_each(|shown| shown.sort());
        Self { by_shown, written }
    }

    /// Whether the reviewer wrote any text of their own.
    pub(crate) fn wrote_any(&self) -> bool {
        !self.written.is_empty()
    }

    /// The records whose text `text` is: the reviewer wrote it in place of another, or of several.
    pub(crate) fn written(&self, text: &str) -> impl Iterator<Item = &ClientText> {
        let shown = self.written.get(text).into_iter().flatten();
        shown.filter_map(|shown| self.by_shown.get(shown))
    }

    /// The text the reviewer wrote in place of `shown`.
    fn instead_of(&self, shown: &str) -> Option<&str> {
        self.by_shown.get(shown)?.new.as_deref()
    }

    /// Whether the reviewer accepted `text` as it stands. Once is enough: they accept the words, and
    /// those stand in every place.
    fn is_accepted(&self, text: &str) -> bool {
        let mut of = self.written(text).chain(self.by_shown.get(text));
        of.any(|r| r.accepted && r.new.as_deref().unwrap_or(&r.shown) == text)
    }

    /// Every text the reviewer accepted, as the client's files print it: the gate looks for a word
    /// in those, and a reason typed with a long dash is printed with a comma.
    pub(crate) fn accepted(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .by_shown
            .values()
            .filter(|r| r.accepted)
            .map(|r| crate::report_export::client_prose(r.new.as_deref().unwrap_or(&r.shown)))
            .collect();
        out.sort();
        out.dedup();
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
    texts: &ClientTexts,
) -> SealedReport {
    if texts.written.is_empty() {
        return report.clone();
    }
    // Both hold the same texts in the same order: only words differ.
    let mut new: Vec<Option<String>> = Vec::new();
    let mut printed: ScanReport = printed.as_scan_report().clone();
    each_text(&mut printed, &mut |_, text, _| {
        new.push(texts.instead_of(text).map(str::to_string));
    });
    let mut new = new.into_iter();
    report.overlaid(|r| {
        each_text(r, &mut |_, text, _| {
            if let Some(Some(new)) = new.next() {
                *text = new;
            }
        });
    })
}

/// What [`each_text`] hands over: which text it is, the text, and where it is (asked for only when
/// wanted: a report holds many texts).
type Visit<'v> = dyn FnMut(WordToChangeField, &mut String, &dyn Fn() -> WordToChange) + 'v;

/// Every text of `report` the AI or the reviewer wrote and a client's file prints: the rule groups
/// in the order of the tree, then the rows. The one list, so a text that is listed is also one that
/// can be changed.
fn each_text(report: &mut ScanReport, visit: &mut Visit<'_>) {
    use WordToChangeField as Field;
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
        visit(Field::GroupName, &mut node.label, &at);
        for (field, text) in [
            (Field::GroupCause, &mut node.cause),
            (Field::GroupSummary, &mut node.summary),
            (Field::WhyBusiness, &mut node.why_business),
            (Field::WhyTechnical, &mut node.why_technical),
        ] {
            if let Some(text) = text {
                visit(field, text, &at);
            }
        }
        for outlier in &mut node.outliers {
            visit(Field::GroupDifference, &mut outlier.why, &at);
        }
    }
    for f in &mut report.findings {
        let place = at_row(f);
        let at = || place.clone();
        each_part_of_detail(f, &mut |field, text| visit(field, text, &at));
        if let Some(text) = f.fix_specific.as_mut() {
            visit(Field::Fix, text, &at);
        }
        for (field, name) in [
            (Field::Business, FINDER_BUSINESS_CAPTURE),
            (Field::WhyTechnical, FINDER_WHY_CAPTURE),
        ] {
            if let Some(text) = f.captures.get_mut(name) {
                visit(field, text, &at);
            }
        }
        let notes = f
            .captures
            .get_mut(crate::severity_bounds::SEVERITY_ADJUSTMENTS_CAPTURE);
        for text in notes.into_iter().chain(f.calibration_rationale.as_mut()) {
            visit(Field::SeverityReason, text, &at);
        }
        // The reviewer's own reason, which a client reads too.
        if let Some(text) = f
            .captures
            .get_mut(REVIEWER_SEVERITY_REASON_CAPTURE)
            .filter(|text| !text.is_empty())
        {
            visit(Field::SeverityReason, text, &at);
        }
        // The title of a finding merged into this one: "Also flagged here as ...".
        for site in &mut f.also_locations {
            visit(Field::Headline, &mut site.headline, &at);
        }
        visit(Field::GroupName, &mut f.review.subgroup_label, &at);
        visit(Field::GroupCause, &mut f.review.subgroup_cause, &at);
        visit(Field::GroupDifference, &mut f.review.outlier_why, &at);
    }
}

/// The title and the explanation of a row, each as a text of its own, written back together. Where
/// the reviewer edited one, the files print the copy the edit keeps, so that copy is the text, and a
/// change goes into both.
fn each_part_of_detail(f: &mut Finding, visit: &mut dyn FnMut(WordToChangeField, &mut String)) {
    let sep = crate::ai_audit::HEADLINE_SEP;
    let captures = &mut f.captures;
    let mut part = |field, copy: &str, text: &mut String| {
        let shown = captures.get(copy).unwrap_or(&*text).clone();
        let mut new = shown.clone();
        visit(field, &mut new);
        if new != shown {
            if let Some(copy) = captures.get_mut(copy) {
                copy.clone_from(&new);
            }
            *text = new;
        }
    };
    match f.detail.split_once(sep) {
        Some((title, body)) => {
            let (mut title, mut body) = (title.to_string(), body.to_string());
            part(
                WordToChangeField::Headline,
                REVIEWER_HEADLINE_CAPTURE,
                &mut title,
            );
            part(
                WordToChangeField::Detail,
                REVIEWER_DETAIL_CAPTURE,
                &mut body,
            );
            // A title with the separator in it would be read as two texts.
            f.detail = format!("{}{sep}{body}", title.replace(sep, " - "));
        }
        None => part(
            WordToChangeField::Detail,
            REVIEWER_DETAIL_CAPTURE,
            &mut f.detail,
        ),
    }
}

/// Whether the reviewer wrote `field` of the row: an edit, or the whole row.
fn reviewers_own(f: &Finding, field: EditField) -> bool {
    reviewer_edited_field(f, field) || crate::possible_false_positive::is_reviewer_added(f)
}

/// A problem the AI speaks of by its own number.
static PROBLEM_NUMBER: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?P<open>\s*\((?P<see>see\s+)?)?\bproblem\s+(?P<n>\d+)\b(?P<close>\))?")
        .expect("a fixed pattern")
});

/// The names of the client's files that `report` prints and that read like a word of ours: the
/// files of its rows, its dependency files, the files that were not read and the files its notes
/// name. The release gate takes the same files from the finished package
/// (`release_gate::text_style::client_paths`).
pub(crate) fn names_of_files(report: &ScanReport) -> ClientPaths {
    let rows = report.findings.iter().flat_map(|f| {
        std::iter::once(f.path.as_str()).chain(f.also_locations.iter().map(|l| l.path.as_str()))
    });
    let places = report.conventions.iter().flat_map(|c| {
        let options = c.options.iter().flat_map(|o| &o.places);
        options
            .map(|p| p.path.as_str())
            .chain(c.finder_rows.iter().map(|r| r.path.as_str()))
    });
    let checked = report.ledger.audited_dependency_files().iter();
    let left_out = report.ledger.left_out_for_time().iter();
    let not_read = report.ledger.input().skipped_files.iter();
    let in_notes = report
        .coverage_notes
        .iter()
        .flat_map(|n| crate::files_in_notes::files_named_in(&n.message));
    ClientPaths::of(
        rows.chain(places)
            .chain(checked.map(|f| f.path.as_str()))
            .chain(left_out.map(|f| f.path.as_str()))
            .chain(not_read.map(|f| f.path.as_str()))
            .chain(in_notes),
    )
}

/// `text` with every problem number replaced by the place `place_of` gives for it. A number with no
/// place goes: with its brackets, or as "another problem" in a sentence. A number inside one of the
/// client's own `names` is part of the name, and one inside quotation marks is part of the text the
/// row quotes.
fn with_problem_places(
    text: &str,
    names: &ClientPaths,
    place_of: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    let new = PROBLEM_NUMBER.replace_all(text, |c: &regex::Captures<'_>| {
        let whole = c.get(0).expect("a match");
        let from = whole.end() - whole.as_str().trim_start().len();
        let at = from..whole.end();
        if names.hold(text, &at) || crate::client_text::is_quoted(text, &at) {
            return whole.as_str().to_string();
        }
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
/// part of the inspection, so it is looked up among the rows of the same part of the same
/// repository and the same run: a part has the same name in every repository and every run, and a
/// rescan keeps rows of an earlier one. A place that was read again since names no place: its
/// number is gone with the row. Called on the copy an export reads, never on the stored run, and never
/// on a text the reviewer wrote.
pub(crate) fn put_problem_places(report: &mut ScanReport, texts: &ClientTexts) {
    let names = names_of_files(report);
    type Part = (String, String, Option<String>);
    let part_of = |f: &Finding| -> Option<Part> {
        let of = |name| f.captures.get(name).cloned();
        let repo = f.repo.to_ascii_lowercase();
        Some((repo, of(FINDER_PIECE_CAPTURE)?, of(CARRIED_FROM_CAPTURE)))
    };
    let mut places: HashMap<Part, HashMap<String, String>> = HashMap::new();
    for f in &report.findings {
        if let (Some(part), Some(n)) = (part_of(f), f.captures.get(FINDER_PROBLEM_CAPTURE)) {
            let of_the_part = places.entry(part).or_default();
            of_the_part
                .entry(n.clone())
                .or_insert_with(|| place_of_row(f));
        }
    }
    for f in &mut report.findings {
        let Some(part) = part_of(f) else {
            continue;
        };
        let place_of = |n: &str| places.get(&part)?.get(n).cloned();
        let put = |text: &mut String| {
            if texts.written(text).next().is_none() {
                if let Some(new) = with_problem_places(text, &names, place_of) {
                    *text = new;
                }
            }
        };
        for site in &mut f.also_locations {
            put(&mut site.headline);
        }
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
        f.captures
            .get_mut(FINDER_WHY_CAPTURE)
            .into_iter()
            .for_each(put);
        if !own[3] {
            let business = f.captures.get_mut(FINDER_BUSINESS_CAPTURE);
            business.into_iter().for_each(put);
        }
    }
}

/// Every text of `report` a client's file prints, without the engine's own notes
/// ([`crate::client_text::without_engine_words`]). Called on the copy an export reads, so an
/// inspection saved before those notes were gone reads the same way.
///
/// A word inside the name of one of the client's files stays: a text that quotes the file names it
/// in full.
pub(crate) fn drop_engine_words(report: &mut ScanReport) {
    let names = names_of_files(report);
    each_text(report, &mut |_, text, _| {
        if let Cow::Owned(new) = crate::client_text::without_engine_words_but(text, &names) {
            *text = new;
        }
    });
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
    // The export prints the rule's guidance as it is now, never the copy a row carries.
    for f in &mut printed.findings {
        if crate::report_export::heading_fix::is_copied_guidance(f) {
            f.fix_specific = None;
        }
    }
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
    each_text(&mut printed, &mut |field, text, at| check(field, text, at));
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

#[cfg(test)]
#[path = "client_wording_files_tests.rs"]
mod files_tests;
