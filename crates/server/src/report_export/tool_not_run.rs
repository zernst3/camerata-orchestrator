//! What the client reads when a tool did not run (#1726).
//!
//! The run keeps the tool's own words ("the clippy preview pass did not run: Could not preview 2
//! rule(s) ... It enforces once wired into CI."): the app shows them, and the integrity gate, the
//! run store and the reconciliation read them back by their text. A client gets the same fact in
//! plain words. Everything here is applied where a client file is written, never to the run, so a
//! report saved before reads the same way.

use std::collections::BTreeSet;

use crate::ai_audit::FailedPass;
use crate::onboard::CoverageNote;
use crate::scan_ledger::ScanLedger;
use camerata_api_types::not_checked::{is_not_reviewed_row, NOT_REVIEWED_PREFIX};

/// A tool's name, the label its pass is stored under (`pass_label_for_tool`) and the name a
/// client reads.
const TOOLS: [(&str, &str, &str); 4] = [
    ("semgrep", "commodity taint pass", "Semgrep"),
    ("clippy", "the clippy preview pass", "Clippy"),
    ("eslint", "the eslint preview pass", "ESLint"),
    ("ruff", "the ruff preview pass", "Ruff"),
];

const DID_NOT_RUN: &str = " did not run: ";

/// Where a stored reason that stands inside a longer text ends: the ledger goes on with other
/// repos of the rule.
fn next_repo(text: &str) -> Option<usize> {
    [
        crate::scan_ledger::NOT_RUN_FOR,
        crate::scan_ledger::IN_PART_ON,
    ]
    .iter()
    .filter_map(|opening| text.find(&format!("; {opening}")))
    .min()
}

/// The most rules one line names. The Not checked sheet lists every one.
const MAX_RULES_NAMED: usize = 8;

/// Why the tool did not run, in plain words, from its stored reason. An unknown reason never
/// reaches the client: it reads as the last line.
fn why(stored: &str) -> &'static str {
    let s = stored.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| s.contains(w));
    if has(&["no cargo.toml at its root"]) {
        "the repo has no Cargo.toml at its root, so there was nothing to build"
    } else if has(&["without an explicit opt-in"]) {
        "it runs the repo's own build code, which this inspection does only with your permission"
    } else if has(&["did not finish building"]) {
        "the code could not be built in the inspection"
    } else if has(&["disabled via"]) {
        "it was turned off for this inspection"
    } else if s.starts_with("the inspection stopped") {
        "the inspection stopped before it ran"
    } else if has(&["was never invoked"]) {
        "it was not started for this repo"
    } else if has(&["derived from the selection"]) {
        "it has no check for the selected rules"
    } else if has(&["plugin package"]) {
        "it needs a plugin that was not available for this inspection"
    } else if has(&["symbolic links"]) {
        "the repo holds too many links to other files"
    } else if has(&["could not parse any of the"]) {
        "it could not read the repo's files"
    } else if has(&[
        "was stopped before it finished",
        "produced no output",
        "output (",
    ]) {
        "it stopped before it finished"
    } else if has(&["provisioning", "eslint workspace:", "no such file"]) {
        "it was not available for this inspection"
    } else {
        "it could not run on this repo"
    }
}

/// Whether the stored reason is about single rules of a tool that did run the others.
fn is_about_some_rules_only(stored: &str) -> bool {
    stored.starts_with("Could not preview the eslint rule `")
}

/// A stored reason or cell text as a client reads it: every "<pass> did not run: <the tool's own
/// words>" in it becomes "the <Tool> check did not run: <why>", and a Not reviewed row names the
/// tool. Any other text is returned as it is.
pub(crate) fn client_reason(stored: &str) -> String {
    let mut out = stored.to_string();
    for (_, label, name) in TOOLS {
        let marker = format!("{label}{DID_NOT_RUN}");
        let mut from = 0;
        while let Some(at) = out[from..].find(&marker).map(|i| from + i) {
            let raw_at = at + marker.len();
            let end = next_repo(&out[raw_at..]).map(|i| raw_at + i);
            let raw = &out[raw_at..end.unwrap_or(out.len())];
            let ran = if is_about_some_rules_only(raw) {
                " did not run this rule: "
            } else {
                DID_NOT_RUN
            };
            let the = if at == 0 { "The" } else { "the" };
            // A sentence ends with a point; a part of a longer text goes on with its own.
            let stop = if end.is_some() { "" } else { "." };
            let plain = format!("{the} {name} check{ran}{}{stop}", why(raw));
            out.replace_range(at..end.unwrap_or(out.len()), &plain);
            from = at + plain.len();
        }
        out = out.replace(
            &format!("{NOT_REVIEWED_PREFIX}{label} did not run"),
            &format!("{NOT_REVIEWED_PREFIX}the {name} check did not run"),
        );
    }
    out
}

/// `text` with its first letter a capital.
fn as_a_sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().collect::<String>() + chars.as_str()
    })
}

/// Why the tool of a rule did not run, as the sentence after one that says that a model read the
/// code for the rule (#1772): it never begins with "Not reviewed".
fn after_a_model_read_it(stored: &str) -> String {
    let stored = stored.strip_prefix(NOT_REVIEWED_PREFIX).unwrap_or(stored);
    // With the prefix the words for the tool are found by their start.
    let text = client_reason(&format!("{NOT_REVIEWED_PREFIX}{stored}"));
    as_a_sentence(text.strip_prefix(NOT_REVIEWED_PREFIX).unwrap_or(&text))
}

/// The gap of a rule whose tool ran nowhere and whose code a model read: on `repos`, or wherever
/// the rule applies when none is named.
pub(crate) fn read_by_a_model_only(repos: &[&str], stored: &str) -> String {
    let on = match repos {
        [] => String::new(),
        repos => format!(" on {}", repos.join(", ")),
    };
    format!(
        "A model read the code for this rule{on}. {}",
        after_a_model_read_it(stored)
    )
}

/// Opens the label of a repo where a model did work on the rule.
pub(crate) use camerata_api_types::not_checked::NOT_FULLY_CHECKED_LABEL as IN_PART_LABEL;

/// The label of a cell that is not reviewed in full, from the reason the ledger gives.
pub(crate) fn not_reviewed_cell(reason: &str) -> String {
    use crate::scan_ledger::{A_MODEL_READ_IT, NOT_FULLY_CHECKED};
    let Some(rest) = reason.strip_prefix(NOT_FULLY_CHECKED) else {
        return client_reason(&format!("{NOT_REVIEWED_PREFIX}{reason}"));
    };
    let rest = match rest.strip_prefix(A_MODEL_READ_IT) {
        Some(stored) => format!("{A_MODEL_READ_IT}{}", after_a_model_read_it(stored)),
        None => client_reason(rest),
    };
    format!("{IN_PART_LABEL}{rest}")
}

/// One line of the "Not checked in full" list: a tool and a repo, one reason, its rules.
struct Line<'a> {
    tool: &'static str,
    name: &'static str,
    repo: &'a str,
    text: Text,
    rules: BTreeSet<&'a str>,
    /// Those of `rules` whose code a model read in the repo (#1772): the line never calls them
    /// "not reviewed" or "not run".
    read_by_model: BTreeSet<&'a str>,
}

#[derive(PartialEq, Eq, Clone)]
enum Text {
    /// The tool did not run: why, and whether that is about single rules only.
    DidNotRun(&'static str, bool),
    /// The rules have findings from another check, or had some (#911, #937, #999): the shared
    /// row text, which says it.
    Row(String),
}

/// The disclosure `pass` as a line, when it is one a tool left for one rule.
fn line_of<'a>(pass: &'a FailedPass, ledger: &ScanLedger) -> Option<Line<'a>> {
    let (tool, label, name) = TOOLS
        .into_iter()
        .find(|(_, label, _)| *label == pass.pass)?;
    if !pass.scope_note {
        return None;
    }
    let (rule, stored) = pass.reason.split_once(": ")?;
    let read = ledger
        .rule_for_repo(rule, &pass.repo)
        .or_else(|| ledger.rule_for_repo(rule, ""))
        .is_some_and(|e| e.only_a_model_read_it());
    let text = if is_not_reviewed_row(stored) {
        Text::Row(if read {
            read_by_a_model_only(&[], stored)
        } else {
            client_reason(stored)
        })
    } else {
        let raw = stored.strip_prefix(label)?.strip_prefix(DID_NOT_RUN)?;
        Text::DidNotRun(why(raw), is_about_some_rules_only(raw))
    };
    Some(Line {
        tool,
        name,
        repo: &pass.repo,
        text,
        rules: BTreeSet::from([rule]),
        read_by_model: read.then_some(rule).into_iter().collect(),
    })
}

/// "A", "A and B", "A, B and C", or the first [`MAX_RULES_NAMED`] and how many more there are.
fn named(rules: &BTreeSet<&str>) -> String {
    let mut names: Vec<String> = rules
        .iter()
        .take(MAX_RULES_NAMED)
        .map(|r| (*r).to_string())
        .collect();
    let more = rules.len() - names.len();
    if more > 0 {
        names.push(format!(
            "{more} more, listed on the {} sheet",
            crate::xlsx_export::vocabulary::NOT_CHECKED
        ));
    }
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

impl Line<'_> {
    fn print(&self) -> String {
        let Self { name, repo, .. } = self;
        let n = self.rules.len();
        let rules = named(&self.rules);
        let count = format!("{n} {}", if n == 1 { "rule" } else { "rules" });
        let read = if self.read_by_model.is_empty() {
            String::new()
        } else {
            format!(" A model read the code for {}.", named(&self.read_by_model))
        };
        match &self.text {
            Text::DidNotRun(why, false) => {
                format!(
                    "The {name} check did not run on {repo}: {why}. It covers {count}: \
                     {rules}.{read}"
                )
            }
            Text::DidNotRun(why, true) => {
                let left_out = if read.is_empty() {
                    "Not run"
                } else {
                    "It left out"
                };
                format!(
                    "The {name} check did not run {count} on {repo}: {why}. {left_out}: \
                     {rules}.{read}"
                )
            }
            Text::Row(text) => format!("The {name} check on {repo}, {rules}: {text}"),
        }
    }
}

/// The lines of the disclosures a tool left, one for each tool, repo and reason, and the other
/// disclosures, both in the order of the run.
pub(crate) struct ToolLines<'a> {
    lines: Vec<Line<'a>>,
    pub(crate) others: Vec<&'a FailedPass>,
}

impl<'a> ToolLines<'a> {
    /// `ledger` says for which of the rules a model read the code all the same.
    pub(crate) fn of(passes: &'a [FailedPass], ledger: &ScanLedger) -> Self {
        let mut out = Self {
            lines: Vec::new(),
            others: Vec::new(),
        };
        for pass in passes {
            let Some(line) = line_of(pass, ledger) else {
                out.others.push(pass);
                continue;
            };
            let same = out
                .lines
                .iter_mut()
                .find(|l| l.tool == line.tool && l.repo == line.repo && l.text == line.text);
            match same {
                Some(l) => {
                    l.rules.extend(line.rules);
                    l.read_by_model.extend(line.read_by_model);
                }
                None => out.lines.push(line),
            }
        }
        out
    }

    pub(crate) fn print(&self) -> Vec<String> {
        self.lines.iter().map(Line::print).collect()
    }

    /// The notes these lines do not already state: a note about a tool and a repo with a line
    /// would say the same thing twice.
    pub(crate) fn notes_not_stated(&self, notes: &[CoverageNote]) -> Vec<CoverageNote> {
        notes
            .iter()
            .filter(|n| {
                !self.lines.iter().any(|l| {
                    l.tool == n.tool && n.repo.as_deref().is_none_or(|repo| repo == l.repo)
                })
            })
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_no_tool_wrote_is_left_as_it_is() {
        for text in [
            "",
            "the language is not in this repo",
            "checked on acme/web only; not run for acme/core: the file limit",
        ] {
            assert_eq!(client_reason(text), text);
        }
    }

    #[test]
    fn two_repos_that_missed_a_rule_for_two_reasons_keep_both() {
        assert_eq!(
            client_reason(
                "checked on acme/web only; not run for acme/a: the ruff preview pass did not run: \
                 ruff provisioning: x; y; not run for acme/b: the ruff preview pass did not run: z"
            ),
            "checked on acme/web only; not run for acme/a: the Ruff check did not run: it was not \
             available for this inspection; not run for acme/b: the Ruff check did not run: it \
             could not run on this repo."
        );
    }

    #[test]
    fn a_rule_whose_plugin_is_missing_does_not_say_that_eslint_did_not_run() {
        let note = crate::scan_tools::eslint_unresolvable_note("react/no-danger", "react-plugin");
        let pass = |rule: &str| FailedPass {
            repo: "acme/web".into(),
            pass: "the eslint preview pass".into(),
            reason: format!(
                "{rule}: the eslint preview pass did not run: {}",
                note.message
            ),
            files_not_reviewed: 0,
            class: crate::ai_audit::FailureClass::Content,
            files: Vec::new(),
            attempts: Vec::new(),
            scope_note: true,
        };
        let passes = [pass("B-1"), pass("A-1")];
        assert_eq!(
            ToolLines::of(&passes, &ScanLedger::default()).print(),
            vec![
                "The ESLint check did not run 2 rules on acme/web: it needs a plugin that was \
                 not available for this inspection. Not run: A-1 and B-1."
            ]
        );
        // A model read the code for one of them: neither is listed as "not run" then.
        let mut ledger = ScanLedger::default();
        let tier = crate::scan_ledger::RuleTier::Semantic;
        ledger.record_rule("acme/web", "A-1", tier, true, None, 3, 0);
        ledger.correct_rule_after_external_pass("acme/web", "A-1", false, None, 0);
        assert_eq!(
            ToolLines::of(&passes, &ledger).print(),
            vec![
                "The ESLint check did not run 2 rules on acme/web: it needs a plugin that was \
                 not available for this inspection. It left out: A-1 and B-1. A model read the \
                 code for A-1."
            ]
        );
        assert_eq!(
            client_reason("the eslint preview pass did not run: ").as_str(),
            "The ESLint check did not run: it could not run on this repo."
        );
    }

    #[test]
    fn a_long_list_of_rules_points_to_the_sheet() {
        let ids: Vec<String> = (10..21).map(|n| format!("R-{n}")).collect();
        let named = named(&ids.iter().map(String::as_str).collect());
        assert!(named.starts_with("R-10, R-11, "), "{named}");
        assert!(
            named.ends_with("R-17 and 3 more, listed on the Not checked sheet"),
            "{named}"
        );
    }
}
