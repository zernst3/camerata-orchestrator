//! Escalations and patterns JSON, the confidentiality marking, the client-name and
//! run-completeness gates, the disclaimers and the tool-coverage disclosures.

use super::*;

/// A site the group reviewer escalated, as the PDF prints it, with the decision on it. Nothing the
/// group reviewer wrote about the site (its reason, rank or words) is in it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct EscalatedSiteJson {
    /// The row that heads the place, so the export gate holds the text against that row's own fix.
    /// Not serialized: the client's file keeps its fields.
    #[serde(skip)]
    pub site_id: String,
    /// The sub-group the place sits in.
    pub group: String,
    /// The Fix the place is in.
    pub fix_id: String,
    pub headline: String,
    pub severity: String,
    pub repo: String,
    pub path: String,
    pub line: usize,
    pub rule_id: String,
    /// Every rule at the place, by id, the worst first. One entry is one place (one escalation
    /// slot), whatever the number of rules at it.
    pub rules: Vec<String>,
    /// The decision on the place, as its rows state it ("Confirmed by the reviewer ...", "Open ...").
    pub decision: String,
    pub review_level: String,
    /// The place as the PDF prints it: `repo / path, line 12`, or `, whole file` for a problem in
    /// a whole file. Never "line 0".
    pub place: String,
    /// "Compared with: ..." (#1776): the other place of a problem two places make together. Never
    /// a place of its own.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub compared_line: String,
    /// "Rules: A, B": every rule at the place, by id. One entry, however many rules.
    pub rules_line: String,
    /// The Fix's change in at most two sentences.
    pub what_to_do: String,
    /// `what_to_do` as text and code runs, built from the RAW fix text. The PDF sets these and
    /// parses nothing itself. Not serialized: [`render_data_json`] hands it to the template.
    #[serde(skip)]
    pub what_to_do_segments: Vec<fix_text::Seg>,
    /// The Fix's size (`low`, `medium` or `high`); empty when it is not estimated.
    pub effort: String,
    /// The estimate of the Fix, as every surface prints it, under its name.
    pub estimate_line: String,
}

/// The escalations section: the sentence the ledger states and the sites above the line.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct EscalationsJson {
    /// "Escalated 347 of a budget of 300 (47 over, ...)", worked out from the reviewed tree. Empty
    /// when the group review did not run for this report.
    pub sentence: String,
    pub items: Vec<EscalatedSiteJson>,
    /// How many of `items` the PDF prints, worst first ([`PDF_MAX_SERIOUS_PROBLEMS`]).
    pub cap: usize,
    /// "and 4 more in the Fix plan sheet" when the cap leaves some out; empty otherwise.
    pub more_line: String,
    /// The sentence above the entries.
    pub intro: String,
    /// How many places were reviewed in person and the review budget, so a blank "Reviewed in
    /// person" cell is explained. The workbook's Start here prints the same words.
    pub review_line: String,
}

/// The most entries the PDF's "The most serious problems" section prints.
pub const PDF_MAX_SERIOUS_PROBLEMS: usize = 8;
/// The most lines the PDF's Tasks section prints: one for each critical or high Task.
pub const PDF_MAX_TASK_LINES: usize = 150;
/// The most rules the PDF's "What is healthy" section lists.
pub const PDF_MAX_HEALTHY_RULES: usize = 25;
/// The most skipped files the PDF names; the Not checked sheet holds the rest.
pub const PDF_MAX_SKIPPED_FILES: usize = 10;
/// The endings of pictures and fonts. The PDF counts such a file among the skipped ones and doesn't
/// name it: it holds no code. The Not checked sheet names it.
const PICTURES_AND_FONTS: &[&str] = &[
    "avif", "bmp", "eot", "gif", "heic", "icns", "ico", "jpeg", "jpg", "otf", "png", "psd", "svg",
    "tif", "tiff", "ttf", "webp", "woff", "woff2",
];

/// Whether `path` is a picture or a font, by its ending.
pub(crate) fn is_picture_or_font(path: &str) -> bool {
    let ending = path.rsplit('/').next().and_then(|f| f.rsplit_once('.'));
    ending.is_some_and(|(_, e)| PICTURES_AND_FONTS.contains(&e.to_ascii_lowercase().as_str()))
}
/// The most "not run" notes the PDF prints in the summary and in the methodology.
pub const PDF_MAX_FAILED_PASS_NOTES: usize = 5;
/// The most dependency advisories the PDF names; the Dependencies sheet holds the rest.
pub const PDF_MAX_DEPENDENCIES: usize = 5;
/// The most dependency upgrades the PDF lists, one line each; the Fix plan sheet holds the rest.
pub const PDF_MAX_DEPENDENCY_UPGRADES: usize = 150;
/// The most rules the PDF names in the cross-service comparison.
pub const PDF_MAX_CROSS_SERVICE_LINES: usize = 10;
/// The most departures the PDF names in "Your conventions".
pub const PDF_MAX_DEPARTURES: usize = 5;

/// One sub-group as the PDF describes it: what its sites share, the fix once and a worked example.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PatternJson {
    /// The Fix id; the All problems filter is `Fix id = <id>`.
    pub group: String,
    /// Whether the Fix is a dependency upgrade.
    pub is_dependency: bool,
    /// The versions a dependency upgrade moves and the advisories it closes (#1609); none of the
    /// keys is written for any other Fix.
    #[serde(flatten)]
    pub upgrade: Option<crate::dep_upgrade_groups::UpgradeJson>,
    /// What the Fix covers in plain words, as the Fix plan's Covers column states it.
    #[serde(default)]
    pub covers: String,
    pub rule_id: String,
    pub rule_title: String,
    /// The Fix's area (the first when its rules span several).
    pub area: String,
    /// The Fix's name, as the Fix plan sheet states it.
    pub name: String,
    /// Every rule the Fix satisfies, by id, the worst first.
    pub rules: Vec<String>,
    pub label: String,
    pub cause: String,
    /// Why the Fix matters to the client's business. The PDF's data carries no other reason: not
    /// the reviewer's summary and not the technical reason.
    pub why_business: String,
    pub severity: String,
    /// Every site of the sub-group that is not a false positive.
    pub site_count: usize,
    /// Of those, the places still to do (a row no acceptance, baseline record or waiver covers),
    /// and the ones accepted as a risk.
    pub to_do_places: usize,
    pub ignored_sites: usize,
    /// Sites by review level wire name.
    pub review_levels: std::collections::BTreeMap<String, usize>,
    pub escalated: usize,
    pub effort: String,
    /// The fix, written once.
    pub fix: String,
    /// The primary site's own fix for its code.
    pub worked_example: String,
    pub folders: Vec<String>,
    /// The Fix's class ([`crate::review_tree::class_of_fix`]), carried typed (#285: once the word
    /// it prints, under the name of a rule that no longer exists). The PDF data writes it as the
    /// word the Fix plan prints, and as nothing for a Fix whose every place is accepted, which has
    /// no order to print.
    #[serde(serialize_with = "fix_order_word")]
    pub fix_order: crate::review_tree::FixClass,
    /// "N sites, see Sites sheet, filter Group = <id>": the PDF names no individual site here.
    pub pointer: String,
    /// The repository the Fix is in (a Fix is in one repository).
    #[serde(default)]
    pub repo: String,
    /// The id of the Task the Fix belongs to (#690).
    #[serde(default)]
    pub task_id: String,
}

/// A pattern's class as the PDF data writes it: the Fix plan's word, empty for accepted risk.
fn fix_order_word<S: serde::Serializer>(
    class: &crate::review_tree::FixClass,
    out: S,
) -> Result<S::Ok, S::Error> {
    match class {
        crate::review_tree::FixClass::AcceptedRisk => out.serialize_str(""),
        other => out.serialize_str(crate::xlsx_export::vocabulary::fix_class_label(*other)),
    }
}

/// One Task as the PDF lists it (#690): one thing a developer needs to do.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct TaskLineJson {
    /// The Task's id: its row on the Tasks sheet and its ticket.
    pub task_id: String,
    /// The Task's name.
    pub title: String,
    /// The highest severity among its Fixes: the severity the Task counts at.
    pub severity: String,
    /// The area of its first Fix.
    pub area: String,
    /// How many Fixes it covers.
    pub fixes: usize,
    /// The repositories of its Fixes.
    pub repos: Vec<String>,
    /// "14 Fixes, 212 places in 3 repos".
    pub covers: String,
    /// First, Next or Later, the earliest among its Fixes; when none of them has a place for
    /// action, the class (Needs a decision or Information only).
    pub fix_order: String,
}

/// The Tasks of one area, in the order to do them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct TaskGroupJson {
    pub area: String,
    pub lines: Vec<TaskLineJson>,
}

/// The Tasks below high of one area of one repo, counted (#690).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RollupAreaJson {
    pub area: String,
    pub medium: usize,
    pub low: usize,
    /// "Security: 5 medium, 7 low".
    pub line: String,
}

/// The Tasks below high of one repo, counted by area (#690). A Task whose Fixes are in several
/// repos is counted once, under "Several repos".
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RollupRepoJson {
    pub repo: String,
    /// The Tasks counted for the repo: the sum of its areas.
    pub tasks: usize,
    pub areas: Vec<RollupAreaJson>,
}

/// The PDF's Tasks section (#690), the top level of the package: what a Task is and how the Tasks
/// tie to the Fixes, a line for each critical or high Task grouped by area (at most
/// [`PDF_MAX_TASK_LINES`]; the rest are counted) and a roll-up of the medium and low Tasks by
/// repo and area. Every Task is a row of the Tasks sheet and a ticket, and the workbook opens it
/// to its Fixes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct TasksJson {
    /// "The 9 Tasks cover the 14 Fixes of the Fix plan sheet. Each one is one ticket in
    /// csv/tickets.csv." Empty when nothing is to do.
    pub cover_line: String,
    /// The sentence above the lines.
    pub intro: String,
    /// The critical and high Tasks, by area.
    pub groups: Vec<TaskGroupJson>,
    /// How many lines are printed.
    pub shown: usize,
    /// "and 132 more in the Tasks sheet" when the cap leaves some out; empty otherwise.
    pub more_line: String,
    /// The Tasks that are medium or low: counted in the roll-up, never listed.
    pub rolled_up: usize,
    /// The sentence above the roll-up; empty when nothing is rolled up.
    pub rollup_intro: String,
    /// The roll-up: one entry for each repo, its areas in the order the plan first names them.
    pub rollup: Vec<RollupRepoJson>,
}

/// "Your conventions": counts and short lines, never a row for each convention.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ConventionsSummaryJson {
    /// True when the inspection derived any convention or departure.
    pub any: bool,
    /// What the code does consistently: "12 conventions followed consistently, in 5 areas."
    pub followed_line: String,
    /// Where it has no single habit.
    pub none_adopted_line: String,
    /// Where it departs from itself.
    pub departures_line: String,
    /// The worst few departures, one line each.
    pub departures: Vec<String>,
    /// "and 7 more in the Departures sheet"; empty when none are left out.
    pub more_line: String,
}

/// One service's cell of a pattern row as the report prints it: the ledger's cell state plus
/// the finished label ("3 places", "Clean", "Not applicable: ...", "Not reviewed: ...").
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PatternCellJson {
    pub repo: String,
    #[serde(flatten)]
    pub state: crate::scan_ledger::CellState,
    pub label: String,
}

/// One rule the services differ on. Carries no severity and no bucket: it is an observation.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PatternRowJson {
    pub rule_id: String,
    pub title: String,
    /// The fixed sentence that introduces the row ([`crate::onboard::patterns_matrix::
    /// pattern_sentence`]).
    pub statement: String,
    pub cells: Vec<PatternCellJson>,
}

/// The "Patterns across services" section: where the services of one project differ on a rule.
/// Present only for a project of more than one repo. Never part of the findings, the severity
/// totals or any count (the release gate checks that).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PatternsAcrossServicesJson {
    pub repos: Vec<String>,
    /// One plain sentence on what the section is and is not.
    pub note: String,
    pub rows: Vec<PatternRowJson>,
    pub themes: Vec<crate::onboard::patterns_matrix::Theme>,
    /// One line for each rule the services differ on ("Title: repo A 3 places; repo B
    /// clean"), at most [`PDF_MAX_CROSS_SERVICE_LINES`]. The PDF prints these, not the cells.
    pub summary_lines: Vec<String>,
    /// "and 4 more in the Patterns across services sheet"; empty when none are left out.
    pub more_line: String,
}

/// What the section says about itself: an observation, not a finding.
pub const PATTERNS_NOTE: &str = "This section compares the services of this project. It is an \
     observation, not a finding: it carries no severity and is in no total. A service where a \
     rule does not apply, or was not reviewed, is shown as such and is never counted as clean.";

/// The finished label of one cell.
pub fn pattern_cell_label(state: &crate::scan_ledger::CellState) -> String {
    use crate::scan_ledger::CellState;
    use camerata_api_types::not_checked::NO_SINGLE_WAY;
    match state {
        // No place has a problem, and the code has no one way to follow.
        CellState::Violated { sites: 0 } => NO_SINGLE_WAY.to_string(),
        CellState::Violated { sites } => crate::xlsx_export::vocabulary::places_count(*sites),
        CellState::Clean => "Clean".to_string(),
        CellState::NotApplicable { reason } => format!("Not applicable: {reason}"),
        // The whole text, not the reason alone: the words for a tool are found by their start.
        CellState::NotReviewed { reason } => super::tool_not_run::not_reviewed_cell(reason),
    }
}

trait LowercaseFirst {
    fn to_lowercase_first(&self) -> String;
}

impl LowercaseFirst for str {
    fn to_lowercase_first(&self) -> String {
        let mut chars = self.chars();
        match chars.next() {
            Some(first) => first.to_lowercase().collect::<String>() + chars.as_str(),
            None => String::new(),
        }
    }
}

/// Whether the reviewer ruled `f` out (`FalsePositive`). A ruled-out problem is not open.
pub(crate) fn is_ruled_out(
    dispositions: &std::collections::HashMap<String, super::DispositionWire>,
    f: &crate::onboard::Finding,
) -> bool {
    dispositions
        .get(&super::finding_key(f))
        .is_some_and(|d| d.state == "FalsePositive")
}

/// The patterns section for a report, or `None` for a project of one repo. A row for a rule
/// the corpus does not know (an id the model invented) is left out when a corpus is loaded:
/// the section names rules by title and never prints a raw id.
///
/// The matrix is built here from the rows the export reads (the reviewed rows, with the
/// reviewer's restores, additions and edits) and the reviewer's rulings, never taken from the
/// copy stored at the seal: that copy predates the overlay, so a problem the reviewer put back
/// or added would be missing from it and its service could read clean beside it. A problem the
/// reviewer ruled out is not open. The themes a model grouped the stored rows into are kept only
/// while every row they cite still exists.
pub fn patterns_across_services_json(
    report: &crate::onboard::ScanReport,
    corpus: Option<&camerata_rules::RuleSet>,
    dispositions: &std::collections::HashMap<String, super::DispositionWire>,
) -> Option<PatternsAcrossServicesJson> {
    let mut fresh =
        crate::onboard::patterns_matrix::build_with(report, &|f| is_ruled_out(dispositions, f));
    fresh.themes = crate::onboard::patterns_matrix::keep_valid_themes(
        report.patterns_across_services.themes.clone(),
        &fresh,
    );
    let matrix = &fresh;
    if !matrix.is_present() {
        return None;
    }
    let rows = matrix
        .rows
        .iter()
        .filter_map(|row| {
            let title = match corpus {
                Some(c) => c.get_by_id(&row.rule_id)?.title.clone(),
                None => row.rule_id.clone(),
            };
            Some(PatternRowJson {
                rule_id: row.rule_id.clone(),
                statement: crate::onboard::patterns_matrix::pattern_sentence(&title),
                title,
                cells: row
                    .cells
                    .iter()
                    .map(|c| PatternCellJson {
                        repo: c.repo.clone(),
                        label: pattern_cell_label(&c.state),
                        state: c.state.clone(),
                    })
                    .collect(),
            })
        })
        .collect();
    let rows: Vec<PatternRowJson> = rows;
    let summary_lines: Vec<String> = rows
        .iter()
        .take(PDF_MAX_CROSS_SERVICE_LINES)
        .map(|row| {
            let cells: Vec<String> = row
                .cells
                .iter()
                .map(|c| format!("{} {}", c.repo, c.label.to_lowercase_first()))
                .collect();
            format!("{}: {}", row.title, cells.join("; "))
        })
        .collect();
    let more_line = if rows.len() > PDF_MAX_CROSS_SERVICE_LINES {
        crate::xlsx_export::vocabulary::more_in_sheet(
            rows.len() - PDF_MAX_CROSS_SERVICE_LINES,
            crate::xlsx_export::vocabulary::PATTERNS_ACROSS_SERVICES,
        )
    } else {
        String::new()
    };
    Some(PatternsAcrossServicesJson {
        repos: matrix.repos.clone(),
        note: PATTERNS_NOTE.to_string(),
        rows,
        themes: matrix.themes.clone(),
        summary_lines,
        more_line,
    })
}

/// The confidentiality marking a client deliverable carries (2026-10-24 decision, recorded in
/// the private decision log).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ConfidentialityJson {
    /// "Confidential, prepared for <client> on <date>": every PDF page footer and every
    /// workbook sheet footer.
    pub line: String,
    /// The first page's short handling note: who the report is for, and not to forward it
    /// outside that company without consent.
    pub handling_note: String,
}

/// The longest client name the inspection setup accepts. The name is printed in every PDF
/// footer and every workbook sheet footer, so this is the plain length cap; the workbook
/// footer's own limit (which counts each `&` twice) is checked on top of it, see
/// [`validate_client_name`].
pub const CLIENT_NAME_MAX_CHARS: usize = 100;

/// The most characters Excel keeps in one header or footer string, layout codes included.
pub(crate) const EXCEL_FOOTER_MAX_CHARS: usize = 255;

/// The widest date the marking line can carry ("%-d %B %Y": two digits, the longest month
/// name, four digits). The footer bound is measured with it, so a name accepted today still
/// fits whatever day the inspection is dated.
pub(crate) const WORST_MARKING_DATE: &str = "30 September 2026";

/// The confidentiality line for `client` (already cleaned) and `date`: the one place its
/// wording lives, shared by the marking and the footer-length bound.
pub(crate) fn marking_line(client: &str, date: &str) -> String {
    format!("Confidential, prepared for {client} on {date}")
}

/// A client name as every artifact prints it: invisible zero-width characters removed, then
/// trimmed. The one cleaning step, so the PDF, the workbook and the manifest can never print
/// different strings for the same name.
pub(crate) fn clean_client_name(raw: &str) -> String {
    strip_zero_width(raw).trim().to_string()
}

/// Why an export refused to start: the inspection setup has no usable client name. Its
/// `Display` is the plain message the operator sees (HTTP 422 body, CLI stderr).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientNameRequired(pub String);

impl std::fmt::Display for ClientNameRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ClientNameRequired {}

/// Why an export refused to start: the report covers fewer repos than the project holds. Its
/// `Display` is the plain message the operator sees (HTTP 422 body, CLI stderr).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoriesMissing {
    /// The repos the report does not cover.
    pub repos: Vec<String>,
    message: String,
}

impl std::fmt::Display for RepositoriesMissing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RepositoriesMissing {}

/// The refusal for a client export of a run that did not complete.
#[derive(Debug, Clone)]
pub struct RunIncomplete {
    /// The plain-language refusal, with the reasons.
    pub message: String,
    /// Why the run is incomplete (see [`crate::onboard::ScanReport::incomplete_reasons`]).
    pub reasons: Vec<String>,
    /// True when an outage stop is among the reasons (the CLI exits 6 either way; the stop reason
    /// is in run.json).
    pub outage: bool,
    /// True when the spend limit stopped the run (the CLI exits 4 rather than 6, so a script that
    /// raises the limit and runs again keeps working).
    pub cost_capped: bool,
}

impl std::fmt::Display for RunIncomplete {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RunIncomplete {}

/// Refuse a CLIENT export of a run that did not complete: any failed part, any part that did not
/// run (spend limit or outage stop), a fatal AI error, or a repo not inspected. Nothing is built
/// and no zip is written. An internal export is allowed and is marked instead
/// ([`internal_incomplete_marking`]).
pub fn require_complete_run(
    report: &crate::onboard::ScanReport,
    opts: &ReportOptions,
) -> Result<(), RunIncomplete> {
    if opts.internal {
        return Ok(());
    }
    let reasons = report.incomplete_reasons();
    if reasons.is_empty() {
        return Ok(());
    }
    Err(RunIncomplete {
        message: format!(
            "This inspection did not run to completion, so it cannot be exported for a client: \
             {}. Run it again; nothing was written.",
            reasons.join("; ")
        ),
        reasons,
        outage: report.ledger.is_outage_stopped(),
        cost_capped: report.ledger.is_cost_capped(),
    })
}

/// The marking of an internal export of a run that did not complete; `None` for a complete run.
///
/// PO ruling on #582 (2026-12-01): an internal export of an incomplete run is still written for
/// the operator, and it says it is incomplete on its first page (the PDF's cover prints this line)
/// and on every sheet (the workbook's first row of each sheet prints it), and it names the failed
/// parts, so it can never be mistaken for a finished run. Every part that failed or did not run
/// is named by repository and part, none left out.
pub fn internal_incomplete_marking(
    report: &crate::onboard::ScanReport,
    opts: &ReportOptions,
) -> Option<String> {
    if !opts.internal {
        return None;
    }
    let reasons = report.incomplete_reasons();
    if reasons.is_empty() {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    for f in report.failed_passes.iter().filter(|f| !f.scope_note) {
        let part = format!("{}, {}", f.repo, f.pass);
        if !parts.contains(&part) {
            parts.push(part);
        }
    }
    let named = if parts.is_empty() {
        String::new()
    } else {
        format!(" Parts that failed or did not run: {}.", parts.join("; "))
    };
    Some(format!(
        "INTERNAL INCOMPLETE. This inspection did not run to completion and is not for a client: \
         {}.{named}",
        reasons.join("; ")
    ))
}

/// Refuse to package a report that covers fewer repos than the project holds. A deliverable for
/// ten of eleven repos, read as the whole codebase, is worse than no deliverable: so a repo the
/// scan could not inspect ([`crate::onboard::ScanReport::repos_not_inspected`]) and a project
/// repo the report does not list at all both stop the export, naming the repos.
pub fn require_all_repos(
    report: &crate::onboard::ScanReport,
    opts: &ReportOptions,
) -> Result<(), RepositoriesMissing> {
    let mut missing: Vec<String> = report
        .repos_not_inspected
        .iter()
        .map(|(repo, _)| repo.clone())
        .collect();
    for repo in &opts.expected_repos {
        if !report.repos.iter().any(|r| r == repo) && !missing.contains(repo) {
            missing.push(repo.clone());
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    let total = opts
        .expected_repos
        .len()
        .max(report.repos.len() + missing.len());
    let reasons: Vec<String> = missing
        .iter()
        .map(
            |repo| match report.repos_not_inspected.iter().find(|(r, _)| r == repo) {
                Some((_, why)) => format!("{repo} ({why})"),
                None => format!("{repo} (not in this inspection)"),
            },
        )
        .collect();
    Err(RepositoriesMissing {
        message: format!(
            "This report covers {} of {total} repositories, so it cannot be packaged as the \
             inspection of the project. Not inspected: {}. Make each one readable and run the \
             inspection again.",
            total - missing.len(),
            reasons.join("; ")
        ),
        repos: missing,
    })
}

/// Check a client name as the inspection setup saves it: zero-width characters removed and
/// trimmed ([`clean_client_name`]), at most [`CLIENT_NAME_MAX_CHARS`] characters, no line breaks
/// or other control characters (it is one line of a page footer), and short enough that the
/// workbook footer holds the whole confidentiality line (Excel keeps 255 characters, and a
/// literal `&` is written twice). Blank is allowed here (the operator may clear the field);
/// exporting with a blank name is refused by [`require_client_name`].
pub fn validate_client_name(name: &str) -> Result<String, ClientNameRequired> {
    let name = clean_client_name(name);
    if name.chars().count() > CLIENT_NAME_MAX_CHARS {
        return Err(ClientNameRequired(format!(
            "The client name is longer than {CLIENT_NAME_MAX_CHARS} characters. Shorten it in \
             the inspection setup; it is printed in the footer of every page."
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(ClientNameRequired(
            "The client name contains a line break or another control character. Enter it on \
             one line in the inspection setup."
                .to_string(),
        ));
    }
    if !name.is_empty() {
        let footer = crate::xlsx_export::sheet_footer(&marking_line(&name, WORST_MARKING_DATE));
        let used = footer.encode_utf16().count();
        if used > EXCEL_FOOTER_MAX_CHARS {
            return Err(ClientNameRequired(format!(
                "The client name is too long for the workbook footer: Excel keeps \
                 {EXCEL_FOOTER_MAX_CHARS} characters there and this name needs {used} (each \
                 & counts twice). Shorten it in the inspection setup."
            )));
        }
    }
    Ok(name)
}

/// The export-time check: a valid, NON-BLANK client name, or the message that blocks the
/// export. Called by the one package assembly (`release_gate::build_product_package_with_stem`)
/// and the PDF-only route, before anything is compiled, so no deliverable can say
/// "prepared for ." (2026-10-24 decision).
pub fn require_client_name(opts: &ReportOptions) -> Result<String, ClientNameRequired> {
    let name = validate_client_name(&opts.client_name)?;
    if name.is_empty() {
        return Err(ClientNameRequired(
            "Enter the client name in the inspection setup before exporting. It fills the \
             confidentiality line on every page of the report and every sheet of the workbook."
                .to_string(),
        ));
    }
    Ok(name)
}

/// The scan date as the confidentiality line prints it: "21 October 2026". The SAME instant
/// the cover's "Generated" line uses ([`scan_instant`], falling back to now only when the scan
/// recorded no time), so the two can never name different days.
pub(crate) fn marking_date(provenance: &crate::onboard::ScanProvenance) -> String {
    scan_instant(provenance)
        .unwrap_or_else(chrono::Utc::now)
        .format("%-d %B %Y")
        .to_string()
}

use camerata_api_types::package_paths::{who_may_see_it, WHOEVER_IT_WAS_MADE_FOR};

/// THE producer of the confidentiality marking, shared by the PDF data ([`build_report_json`])
/// and the workbook (`xlsx_export::build_workbook`), so the PDF footer and the sheet footers
/// print the same line. A blank client name (reachable only when a caller bypasses
/// [`require_client_name`], as unit tests do) yields "Confidential, prepared on <date>" rather
/// than "prepared for .". Consent is the brand's to give when there is one, else the preparer's.
pub fn confidentiality_marking(
    provenance: &crate::onboard::ScanProvenance,
    opts: &ReportOptions,
) -> ConfidentialityJson {
    let client = clean_client_name(&opts.client_name);
    let date = marking_date(provenance);
    let consent_from = resolve_brand(opts, None).unwrap_or_else(|| resolve_prepared_by(opts, None));
    if client.is_empty() {
        return ConfidentialityJson {
            line: format!("Confidential, prepared on {date}"),
            handling_note: format!(
                "This report is confidential. {} {}",
                who_may_see_it(WHOEVER_IT_WAS_MADE_FOR),
                anybody_else(&consent_from),
            ),
        };
    }
    ConfidentialityJson {
        line: marking_line(&client, &date),
        handling_note: format!(
            "This report is confidential and was prepared for {client}. {} {}",
            who_may_see_it(&client),
            anybody_else(&consent_from),
        ),
    }
}

/// Whose consent it takes to show the report to anybody [`who_may_see_it`] doesn't name.
fn anybody_else(consent_from: &str) -> String {
    format!("Showing it to anybody else needs the written consent of {consent_from}.")
}

/// The disclaimer for a project of several repos: the same paragraph, speaking of the
/// repositories the cover page names rather than one repository state.
pub const AUDIT_REPORT_DISCLAIMER_MULTI: &str = concat!(
    "This report is an advisory architectural and security assessment based on static \
     analysis of the repository states identified on the cover page. It is not ",
    /*
     certification, warranty or guarantee of security. Findings reflect evidence present in \
     the inspected code at the time of the inspection and may not represent the live production \
     systems. All \
     remediation should be validated by the client's engineering team against the live \
    */
    "an assurance, warranty or guarantee of security. Findings reflect evidence present \
     in the inspected code at the time of the inspection and may not represent the live \
     production systems. All remediation should be validated by the client's engineering \
     team against the live environments. The preparing reviewer accepts no liability for \
     actions taken on the basis of this report."
);

/// The disclaimer for a project of `repo_count` repos.
pub fn audit_report_disclaimer(repo_count: usize) -> &'static str {
    if repo_count > 1 {
        AUDIT_REPORT_DISCLAIMER_MULTI
    } else {
        AUDIT_REPORT_DISCLAIMER
    }
}

/// General-audit variant of `ai_audit::DEEP_ADVISORY_DISCLAIMER` / the deep-report export's
/// `DEEP_REPORT_ADVISORY` (`lib.rs`) — same honesty posture, worded for the standard
/// (non-deep-tier) brownfield audit this report covers. M4/S12: the calm, board-appropriate
/// paragraph, not a shouty ALL-CAPS block, and no em/en dashes.
pub const AUDIT_REPORT_DISCLAIMER: &str = concat!(
    "This report is an advisory architectural and security assessment based on static \
     analysis of the repository state identified on the cover page. It is not ",
    /*
     certification, warranty or guarantee of security. Findings reflect evidence present in \
     the inspected code at the time of the inspection and may not represent the live production \
     system. All \
     remediation should be validated by the client's engineering team against the live \
    */
    "an assurance, warranty or guarantee of security. Findings reflect evidence present \
     in the inspected code at the time of the inspection and may not represent the live \
     production system. All remediation should be validated by the client's engineering \
     team against the live environment. The preparing reviewer accepts no liability for \
     actions taken on the basis of this report."
);

/// W6: turn every [`crate::ai_audit::FailedPass`] this scan recorded into ONE explicit,
/// factual disclosure sentence — e.g. "Rule-alternative recommendations for owner/repo: not
/// computed — pass failed (Claude CLI timed out after 300s...)." Shared verbatim between
/// `ExecutiveSummaryJson::failed_passes` and `MethodologyJson::failed_passes` (see
/// [`build_report_json`]) so a reader hits the same honest statement whether they read the
/// summary or the methodology — never a silent gap in either. Empty input yields an empty
/// list, which both sections render as nothing (no fabricated "everything ran cleanly"
/// claim needed — the absence of a disclosure IS the claim, because every real gap here is
/// always disclosed when one exists).
/// W7 (G1/G3): one concise, client-facing disclosure line per NON-dependency tool whose
/// coverage notes record incomplete coverage this scan. Before W7, only `tool ==
/// "osv-scanner"` notes were exported (into the dependency snapshot); semgrep/eslint/ruff/
/// clippy notes reached the UI and the ledger but NO client artifact, so a whole tool tier
/// could fail and the client's PDF/xlsx/JSON said nothing — the ESLint wholesale failure
/// (C11's cost side) was invisible to a client even when disclosed internally.
///
/// G3 is the owner's constraint and this function's shape: coverage IS client-facing, but
/// **concise and useful, not exhaustive** — ONE line per affected tool, written for a client,
/// never the notes' own internal diagnostics (tool exit codes, config paths, per-rule
/// repetition). The full per-note detail stays where it already lives: the UI and the ledger.
/// Rendered via the existing `failed_passes` channel (executive summary + methodology in the
/// PDF/JSON — no template change) and as the Coverage sheet's "Tool coverage notes" section.
///
/// A [`crate::RULE_CORPUS_COVERAGE_TOOL`] note (a rule file that did not load) gets no line: the
/// export refuses an inspection that carries one (#628) and no run starts on a short rule library
/// (#816), so a client never reads a report short of a rule.
/// The sentence a client reads for selected checks no preview tool was wired for and the ledger
/// shows as not run. The release gate looks for it by this text, so the producer and the check
/// cannot drift.
pub(crate) const NO_PREVIEW_TOOL_LINE: &str =
    "Some selected checks were not checked in this inspection: no tool here checks them and the \
     AI review did not run on them.";

/// The notes whose claim the ledger backs. The one filter lives with the note it filters; the
/// report the app receives applies it at the seal, so the two agree.
pub(crate) use crate::scan_tools::notes_the_ledger_backs;

/// What a line about the tools says, so a list of lines can head each one with what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToolNoteKind {
    /// A tool did not run, or did not finish.
    DidNotRun,
    /// The tools ran, and the line counts or names the places they left out.
    LeftPlacesOut,
    /// The tool ran, but a check did not finish on a file, or a file could not be read whole.
    NotFinished,
    /// What a check covers, or what it could not tell. No tool failed.
    Coverage,
}

/// One line about the tools, in the client's words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ToolNote {
    pub kind: ToolNoteKind,
    pub text: String,
}

/// [`tool_coverage_notes`] over the notes of `report` that `ledger` backs and that no line
/// for a tool that did not run already states (#1726).
pub(crate) fn tool_coverage_notes_for(
    report: &crate::onboard::ScanReport,
    ledger: &crate::scan_ledger::ScanLedger,
) -> Vec<ToolNote> {
    let backed = notes_the_ledger_backs(&report.coverage_notes, ledger);
    let tools = super::tool_not_run::ToolLines::of(&report.failed_passes, ledger);
    tool_coverage_notes(&tools.notes_not_stated(&backed), report.repos.len())
}

/// The texts of [`tool_coverage_notes_for`].
pub(crate) fn tool_coverage_disclosures_for(
    report: &crate::onboard::ScanReport,
    ledger: &crate::scan_ledger::ScanLedger,
) -> Vec<String> {
    texts_of(tool_coverage_notes_for(report, ledger))
}

/// The texts of [`tool_coverage_notes`].
#[cfg(test)]
pub(crate) fn tool_coverage_disclosures(
    notes: &[crate::onboard::CoverageNote],
    repo_count: usize,
) -> Vec<String> {
    texts_of(tool_coverage_notes(notes, repo_count))
}

fn texts_of(notes: Vec<ToolNote>) -> Vec<String> {
    notes.into_iter().map(|n| n.text).collect()
}

/// One line per tool with a note, in the client's words. `repo_count` is how many repositories
/// the inspection covers: in a package of several, the private-copy notes name their repository
/// and stay one line per repository ([`lines_by_repo`], #992).
pub(crate) fn tool_coverage_notes(
    notes: &[crate::onboard::CoverageNote],
    repo_count: usize,
) -> Vec<ToolNote> {
    use ToolNoteKind::{Coverage, DidNotRun, LeftPlacesOut, NotFinished};
    let tools: std::collections::BTreeSet<&str> = notes
        .iter()
        .filter(|n| n.tool != "osv-scanner" && n.tool != crate::RULE_CORPUS_COVERAGE_TOOL)
        .map(|n| n.tool.as_str())
        .collect();
    tools
        .into_iter()
        .flat_map(|tool| {
            let written_for_the_reader = [
                (crate::scan_mirror::MIRROR_NOTE_TOOL, LeftPlacesOut),
                (crate::scan_tools::RULE_TEXT_NOTE_TOOL, LeftPlacesOut),
                (crate::scan_tools::UNFINISHED_CHECK_NOTE_TOOL, NotFinished),
            ];
            let written = written_for_the_reader.iter().find(|(t, _)| *t == tool);
            let (kind, texts) = if let Some((_, kind)) = written {
                // Not a tool: the files that could not be copied into the private copy the tools
                // run on, the places left out because the rule texts call them correct, and the
                // files on which a check did not finish. The tools ran. In a package of several
                // repositories one line per repository, each naming it (#992); in a package of
                // one the note can only mean that repository.
                let texts = if repo_count > 1 {
                    lines_by_repo(notes, tool)
                } else {
                    vec![every_note_text(notes, tool)]
                };
                (*kind, texts)
            } else if tool == "unrouted" {
                // Not a tool name a client would recognize: these notes mean "a selected
                // check had no scan-time tool available at all".
                (DidNotRun, vec![NO_PREVIEW_TOOL_LINE.to_string()])
            } else if tool == crate::FIREBASE_SCOPE_COVERAGE_TOOL {
                // Not a tool either: the one written statement of what Firebase coverage is.
                (Coverage, vec![crate::FIREBASE_SCOPE_SENTENCE.to_string()])
            } else if tool == crate::scan_tools::CLIENT_TOOLING_NOTE_TOOL {
                // Not a tool either, and not a failure: the client's own tooling RAN, with the
                // operator's opt-in. The note's own (client-voice) text says so.
                (Coverage, vec![client_tooling_text(notes, tool)])
            } else if notes
                .iter()
                .any(|n| n.tool == tool && crate::scan_tools::is_client_tooling_skip(n))
            {
                // Withheld on purpose (a client engagement with no opt-in), not a tool failure:
                // the note's own text names the step and why.
                (DidNotRun, vec![client_tooling_text(notes, tool)])
            } else if tool == crate::version_defaults::VERSION_DEFAULT_NOTE_TOOL
                || crate::runtime_audit::is_runtime_note_tool(tool)
            {
                // Not a tool either: a setting whose default depends on a version that could not
                // be determined (#1639), and the runtime end-of-life and runtime vulnerability
                // pass. The notes are already written for the reader and name what was not
                // checked.
                (Coverage, vec![every_note_text(notes, tool)])
            } else {
                let text = format!(
                    "The {tool} static-analysis checks did not fully run in this inspection; \
                     anything they would have reported is not reflected in this report."
                );
                (DidNotRun, vec![text])
            };
            texts.into_iter().map(move |text| ToolNote { kind, text })
        })
        .collect()
}

/// The private-copy notes (or the counts of places left out, or the checks that did not finish) of a
/// package of several repositories (#992), one line per repository in the order the notes first name it: that repository's notes, in order and deduplicated, after
/// "In acme/api: " ([`crate::dep_audit::in_repo`]). Notes of different repositories are never
/// merged, even when their words are the same. Notes stored without a repository say "In one of
/// the repos in this inspection: " and are one line, since they cannot be told apart.
fn lines_by_repo(notes: &[crate::onboard::CoverageNote], tool: &str) -> Vec<String> {
    let mut by_repo: Vec<(Option<&str>, Vec<&str>)> = Vec::new();
    for n in notes.iter().filter(|n| n.tool == tool) {
        let repo = n.repo.as_deref().filter(|r| !r.trim().is_empty());
        let at = match by_repo.iter().position(|(r, _)| *r == repo) {
            Some(at) => at,
            None => {
                by_repo.push((repo, Vec::new()));
                by_repo.len() - 1
            }
        };
        let messages = &mut by_repo[at].1;
        if !messages.contains(&n.message.as_str()) {
            messages.push(n.message.as_str());
        }
    }
    by_repo
        .into_iter()
        .map(|(repo, messages)| crate::dep_audit::in_repo(repo, &messages.join(" ")))
        .collect()
}

/// Every note for `tool`, in order and deduplicated, as one disclosure line. For passes whose
/// notes are already client-voice sentences (the runtime end-of-life and vulnerability pass).
pub(crate) fn every_note_text(notes: &[crate::onboard::CoverageNote], tool: &str) -> String {
    let mut seen: Vec<&str> = Vec::new();
    for n in notes.iter().filter(|n| n.tool == tool) {
        if !seen.contains(&n.message.as_str()) {
            seen.push(n.message.as_str());
        }
    }
    seen.join(" ")
}

/// The client-tooling notes for `tool`, in order and deduplicated, as one disclosure line.
pub(crate) fn client_tooling_text(notes: &[crate::onboard::CoverageNote], tool: &str) -> String {
    let mut seen: Vec<&str> = Vec::new();
    for n in notes.iter().filter(|n| n.tool == tool) {
        if (tool == crate::scan_tools::CLIENT_TOOLING_NOTE_TOOL
            || crate::scan_tools::is_client_tooling_skip(n))
            && !seen.contains(&n.message.as_str())
        {
            seen.push(n.message.as_str());
        }
    }
    seen.join(" ")
}

pub(crate) fn failed_pass_disclosures(
    failed_passes: &[crate::ai_audit::FailedPass],
    ledger: &crate::scan_ledger::ScanLedger,
    internal: bool,
) -> Vec<String> {
    // #1726: what a tool left for its rules is one plain line for each tool, repo and reason.
    let tools = super::tool_not_run::ToolLines::of(failed_passes, ledger);
    let others = tools.others.iter().map(|f| {
        let mut pass = f.pass.clone();
        if let Some(first) = pass.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        // A client export is refused for a run with a failed part, so this wording reaches
        // only an internal export; the client-facing form carries no failure wording.
        if f.scope_note {
            // A disclosed limit of the scope (a tool not run), not a failed part.
            return format!("{pass} for {}: not run ({}).", f.repo, f.reason);
        }
        if !internal {
            return format!("{pass} for {}: did not complete.", f.repo);
        }
        format!(
            "{pass} for {}: not computed, pass failed ({}).",
            f.repo, f.reason
        )
    });
    tools.print().into_iter().chain(others).collect()
}

// ── FIX 7 business-impact map (§"If you only do three things this week") ───────────
