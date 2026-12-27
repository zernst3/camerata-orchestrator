//! Tool rows against the texts of the rules they stand for.
//!
//! ESLint, Ruff and Semgrep report every place of one shape. The rule texts call some of those places
//! correct and some "not determined". [`camerata_checks::text_fit`] answers that for one row;
//! this module applies the answer to a tool's rows. A fault stays as the tool reported it and an
//! undecided place is held for a reviewer (`needs_review`). What a text calls correct depends on
//! the rule: a row about security, access, secrets, injection, money or data loss
//! ([`is_never_left_out`]) is held too and says why the text calls it correct, so a mistake of
//! this reading can't hide a hole. Any other makes no row and is counted ([`LeftOut`]); the counts
//! reach the report as one coverage note for each rule and tool.
//!
//! One kind of security row is no row at all: the shell command rule for JavaScript reports each
//! `x.exec(value)`, and where the file shows that `x` is a regular expression, or that the value is
//! a callback, there is no command. It is left out and counted ([`read_exec_row`]).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use camerata_checks::text_fit::{ExecReceiver, FileText, Fit};
use camerata_rules::rule_names::is_firebase_rule;

use super::parsers::preview_finding;
use super::ScanTool;
use crate::onboard::{CoverageNote, Finding};

/// The [`CoverageNote::tool`] of the counts of places left out. Not a tool's name: a note under a
/// tool's own name says that the tool did not run.
pub const RULE_TEXT_NOTE_TOOL: &str = "rule-texts";

/// Rules on money and on losing data, whose ids carry no word of security
/// ([`crate::ai_audit::rule_id_is_security`]).
const MONEY_AND_DATA_RULES: &[&str] = &[
    "ARCH-ATOMIC-UPDATE-1",
    "ARCH-CURRENCY-CONSISTENCY-1",
    "ARCH-DESTRUCTIVE-MIGRATION-1",
    "ARCH-EXACT-DECIMALS-1",
    "ARCH-EXPAND-CONTRACT-1",
    "ARCH-IDEMPOTENCY-KEYS-1",
    "ARCH-MULTI-WRITE-ATOMIC-1",
    "ARCH-NO-PAN-STORAGE-1",
    "ARCH-NO-STORE-SENSITIVE-RESPONSES-1",
    "ARCH-PAYMENT-RECONCILIATION-1",
    "ARCH-REFUND-AUTHORIZATION-1",
    "ARCH-RESPONSE-FIELD-PROJECTION-1",
    "ARCH-SERVER-COMPUTED-AMOUNT-1",
    "ARCH-WEBHOOK-EVENT-DEDUP-1",
];

/// Whether a row must reach a reader even where the rule text calls its place correct.
/// `corpus_rule` is the rule the tool's check stands for, when it is known.
fn is_never_left_out(row: &Finding, corpus_rule: Option<&str>) -> bool {
    let weighty = |id: &str| {
        crate::ai_audit::rule_id_is_security(id)
            || is_firebase_rule(id)
            || MONEY_AND_DATA_RULES.contains(&id)
    };
    row.preview_tool.as_deref() == Some("semgrep")
        || crate::lint_id_is_security(row)
        || weighty(&row.rule_id)
        || corpus_rule.is_some_and(weighty)
}

/// Why a row about a shell command is left out where a regular expression is searched with.
const SEARCHES_A_TEXT: &str =
    "`exec` of a regular expression searches a text and starts no program";

/// Why a row about a shell command is left out where a query is sent.
const GETS_A_CALLBACK: &str =
    "`exec` that gets only a callback sends a query and starts no program";

/// The check that a value in the SQL text of a JavaScript database client belongs to.
const SQL_CHECK_JS: &str = "camerata.security.taint-sql-injection-js";

/// A row about a shell command whose `exec` starts no program. A regular expression or a callback:
/// the reason why there is nothing to report. A SQLite client: the same value goes into SQL text,
/// so the row stays under the check for that and never disappears.
fn read_exec_row(file: &FileText, row: Finding) -> Result<Finding, &'static str> {
    match file.exec_receiver(&row.rule_id, row.line) {
        None => Ok(row),
        Some(ExecReceiver::RegularExpression) => Err(SEARCHES_A_TEXT),
        Some(ExecReceiver::OnlyACallback) => Err(GETS_A_CALLBACK),
        Some(ExecReceiver::SqlDatabase) => Ok(preview_finding(
            &row.repo,
            ScanTool::Semgrep,
            &row.path,
            row.line,
            SQL_CHECK_JS,
            &row.severity,
            "Possible SQL injection: a value this function did not construct itself flows into the \
             SQL text that `exec` of a SQLite client runs. Use a prepared statement and pass the \
             value to it instead. [Grounded to SEC-NO-RAW-SQL-CONCAT-1.]",
        )),
    }
}

/// How many places were left out, for each tool, check and reason.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct LeftOut(BTreeMap<(String, String), BTreeMap<&'static str, usize>>);

impl LeftOut {
    fn add(&mut self, row: &Finding, why: &'static str) {
        let tool = row.preview_tool.clone().unwrap_or_default();
        *self
            .0
            .entry((tool, row.rule_id.clone()))
            .or_default()
            .entry(why)
            .or_default() += 1;
    }

    /// One note for each check and tool: how many places, and why, the largest group first.
    pub(crate) fn notes(&self, corpus_rules: &HashMap<String, String>) -> Vec<CoverageNote> {
        self.0
            .iter()
            .map(|((tool, check), reasons)| {
                let total: usize = reasons.values().sum();
                let is_no_command = reasons
                    .keys()
                    .all(|why| [SEARCHES_A_TEXT, GETS_A_CALLBACK].contains(why));
                let mut reasons: Vec<(&&str, &usize)> = reasons.iter().collect();
                reasons.sort_by_key(|(_, n)| std::cmp::Reverse(**n));
                let reasons: Vec<String> = reasons
                    .into_iter()
                    .map(|(why, n)| format!("{why} ({n})"))
                    .collect();
                let rule = corpus_rules
                    .get(check)
                    .map(|id| format!(" for {id}"))
                    .unwrap_or_default();
                let places = if total == 1 { "place" } else { "places" };
                // The reasons that are about what the call is, not about a text that allows it.
                let because = if is_no_command {
                    "because"
                } else {
                    "because the rule text calls such code correct:"
                };
                CoverageNote {
                    tool: RULE_TEXT_NOTE_TOOL.to_string(),
                    message: format!(
                        "{total} {places} that {tool} `{check}` reported{rule} left out, \
                         {because} {}.",
                        reasons.join("; ")
                    ),
                    repo: None,
                    tool_failed: false,
                }
            })
            .collect()
    }
}

/// The word [`Finding::confidence`] carries for a row that waits for a reviewer.
const NEEDS_REVIEW: &str = "needs-review";

/// Stands in the detail of a row between what the check says and what is open.
const OPEN_MARK: &str = " To be checked by a reader: ";

/// `source` was folded into `row`, both of one rule at one place. A check that has followed the
/// value (a taint search) and is not in doubt answers what the held row left open.
pub(crate) fn settle_open_question(row: &mut Finding, source: &Finding) {
    if source.needs_review || !row.needs_review {
        return;
    }
    if let Some(at) = row.detail.find(OPEN_MARK) {
        row.detail.truncate(at);
        row.needs_review = false;
        row.confidence = None;
    }
}

/// Hold one row for a reviewer and say what is open.
pub(crate) fn hold_for_review(finding: &mut Finding, open: &str) {
    finding.needs_review = true;
    finding.confidence = Some(NEEDS_REVIEW.to_string());
    finding.detail = format!("{}{OPEN_MARK}{open}.", finding.detail);
}

/// Whether [`fit_of`] has a reader for the rows of this tool.
fn has_reader(finding: &Finding) -> bool {
    matches!(
        finding.preview_tool.as_deref(),
        Some("eslint" | "ruff" | "semgrep")
    )
}

fn fit_of(file: &FileText, row: &Finding) -> Fit {
    if row.preview_tool.as_deref() == Some("semgrep") {
        file.semgrep_row(&row.rule_id, row.line)
    } else {
        file.lint_row(&row.rule_id, row.line, &row.detail)
    }
}

/// Give one row the answer of its rule's text and keep it in every case: a place that the text
/// calls correct is held with the text's reason.
pub(crate) fn apply_fit(mut row: Finding, fit: Fit) -> Finding {
    match fit {
        Fit::Correct(why) => hold_for_review(
            &mut row,
            &format!("the rule text calls this correct because {why}"),
        ),
        Fit::Unclear(open) => hold_for_review(&mut row, open),
        Fit::Low(why) => {
            row.severity = "low".to_string();
            row.detail = format!("{} Low: {why}.", row.detail);
        }
        Fit::Fault => {}
    }
    row
}

/// Apply the rule texts to `rows`, whose paths are relative to `root`. A file that can't be read
/// keeps its rows as they are. `corpus_rules` names the rule each check stands for. Every place
/// that makes no row is counted in the second value.
pub(crate) fn fit_rows_to_rule_texts(
    root: &Path,
    rows: Vec<Finding>,
    corpus_rules: &HashMap<String, String>,
) -> (Vec<Finding>, LeftOut) {
    let mut left_out = LeftOut::default();
    let mut by_file: HashMap<String, Vec<(usize, Finding)>> = HashMap::new();
    let mut kept: Vec<(usize, Finding)> = Vec::new();
    for (at, row) in rows.into_iter().enumerate() {
        if has_reader(&row) {
            by_file.entry(row.path.clone()).or_default().push((at, row));
        } else {
            kept.push((at, row));
        }
    }
    for (path, rows) in by_file {
        let Ok(source) = std::fs::read_to_string(root.join(&path)) else {
            kept.extend(rows);
            continue;
        };
        let file = FileText::new(&path, &source);
        let mut commands = HashSet::new();
        for (at, row) in rows {
            let row = match read_exec_row(&file, row.clone()) {
                Ok(row) => {
                    // Semgrep reports `spawn(command, [folder], { shell: true })` once for each
                    // value from outside. It is one call and one row.
                    let call = file.command_call(&row.rule_id, row.line);
                    if call.is_some_and(|call| !commands.insert(call)) {
                        continue;
                    }
                    row
                }
                Err(why) => {
                    left_out.add(&row, why);
                    continue;
                }
            };
            let rule = corpus_rules.get(&row.rule_id).map(String::as_str);
            match fit_of(&file, &row) {
                Fit::Correct(why) if !is_never_left_out(&row, rule) => left_out.add(&row, why),
                fit => kept.push((at, apply_fit(row, fit))),
            }
        }
    }
    kept.sort_by_key(|(at, _)| *at);
    let kept = kept.into_iter().map(|(_, row)| row).collect();
    (kept, left_out)
}

/// `prefer-const` answers a question of habit: only a codebase that mixes the two habits is
/// reported. Where at least as many bindings that never change stand under `let` as under
/// `const`, `let` is the habit and no row is made.
pub(crate) fn keep_const_rows_of_a_mixed_codebase(
    rows: Vec<Finding>,
    const_declarations: usize,
    left_out: &mut LeftOut,
) -> Vec<Finding> {
    const LINT: &str = "prefer-const";
    const HABIT: &str =
        "the codebase writes `let` at least as often as `const`, so `let` is its habit";
    let under_let = rows.iter().filter(|r| r.rule_id == LINT).count();
    if const_declarations > under_let {
        return rows;
    }
    let (habit, rest): (Vec<_>, Vec<_>) = rows.into_iter().partition(|r| r.rule_id == LINT);
    for row in &habit {
        left_out.add(row, HABIT);
    }
    rest
}

/// How many `const` declarations the files at `paths` hold, counted by line.
pub(crate) fn count_const_declarations(paths: &[String]) -> usize {
    paths
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .map(|source| {
            source
                .lines()
                .filter(|l| {
                    let l = l.trim_start();
                    let l = l.strip_prefix("export ").unwrap_or(l);
                    l.starts_with("const ") && !l.starts_with("const enum ")
                })
                .count()
        })
        .sum()
}
