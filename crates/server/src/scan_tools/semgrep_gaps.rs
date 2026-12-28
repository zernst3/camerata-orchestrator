//! What Semgrep did not finish: a check that ran out of time on a file, a file it could not read
//! whole, and what [`super::semgrep_reach`] finds in its record.
//!
//! With `--sarif --quiet` Semgrep writes these only as notifications beside the results. A file
//! that is named there has no row for the check, just as a clean one, so each of them becomes a
//! coverage note that names the check and the file. [`unfinished_checks_of`] reads the checks back
//! out of the note, for the ledger entries of their rules.

use std::collections::{BTreeMap, BTreeSet};

use super::parsers::normalize_semgrep_rule_id;
use crate::onboard::CoverageNote;

/// The [`CoverageNote::tool`] of these notes. Not the tool's own name: a note under that name says
/// that the tool did not run, and then every rule of it reads "did not run".
pub const UNFINISHED_CHECK_NOTE_TOOL: &str = "unfinished-checks";

/// How many files one note names. The others are counted.
const NAMED: usize = 10;

/// Around the name of the check in the note of one that did not finish.
const THE_CHECK: &str = "The Semgrep check ";
/// The same for a note on several checks, whose names stand with a comma between them.
const THE_CHECKS: &str = "The Semgrep checks ";
/// Ends the note of a check that did not finish.
const MAY_BE_MISSING: &str = " A problem of its kind in there may be missing from this report.";
/// Ends the note on several checks.
const THEIRS_MAY_BE_MISSING: &str =
    " A problem of their kind in there may be missing from this report.";
const OUT_OF_TIME: &str = " ran out of time and did not finish on ";
const STOPPED_WITH: &str = " stopped with ";
const GAVE_UP: &str = " did not finish on every function in ";
const MAY_HAVE_GIVEN_UP: &str = " may not have finished on every function in ";
const NOT_OPENED: &str = " did not look at ";
/// It ends with [`NOT_OPENED`], which finds its list of files too.
const LEFT_OUT: &str = " ran out of time and did not look at ";
const NOTHING_READ: &str = " could read nothing of ";
const COULD_NOT_READ: &str = "Semgrep could not read every part of ";
const IN_THE_PARTS: &str =
    " A problem in the parts it could not read may be missing from this report.";

/// What stands before the list of files in each of these notes.
pub(crate) const FILE_LISTS: [&str; 7] = [
    OUT_OF_TIME,
    // The reason stands in quotation marks before the list.
    "\" on ",
    GAVE_UP,
    MAY_HAVE_GIVEN_UP,
    NOT_OPENED,
    NOTHING_READ,
    COULD_NOT_READ,
];
/// The sentences after the full stop of such a list. It ends at the first of them: several notes
/// can stand in one text.
pub(crate) const FILE_LIST_ENDS: [&str; 3] = [MAY_BE_MISSING, THEIRS_MAY_BE_MISSING, IN_THE_PARTS];
/// The bundled rules stand under this in the ids, and a client reads them without it.
const BUNDLED: &str = "camerata.security.";

/// What went wrong, in the order the notes stand in.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Gap {
    /// This check ran out of time.
    Timeout(String),
    /// This check stopped for another reason, which Semgrep names.
    Stopped(String, String),
    /// This check stopped to follow a function.
    GaveUp(String),
    /// Some of these checks did, and Semgrep does not say which.
    MayHaveGivenUp(Vec<String>),
    /// Semgrep did not open the file, so none of these checks, which are for its language, did.
    NotOpened(Vec<String>),
    /// The file is one of the large ones that were left out after a run that took too long.
    LeftOut(Vec<String>),
    /// Semgrep opened the file, and nothing in it is code that it can read.
    NothingRead(Vec<String>),
    /// A part of the file is no code that Semgrep can read. That holds for all its checks.
    NotRead,
}

/// One note for each check and reason, with the files it names. Empty when Semgrep finished, and
/// for an output without notifications. `is_reported` says whether a row in this file could reach
/// the report: nothing is missing from it for the others. The files in `unread` could not be read at
/// all, so they are not told as read in part ([`super::semgrep_reach::not_looked_at`] names them).
pub(super) fn unfinished_checks(
    sarif: &str,
    unread: &BTreeSet<String>,
    is_reported: impl Fn(&str) -> bool,
) -> Vec<CoverageNote> {
    let output: serde_json::Value = serde_json::from_str(sarif).unwrap_or_default();
    let mut gaps: BTreeMap<Gap, BTreeSet<String>> = BTreeMap::new();
    for run in each(&output, "runs") {
        for invocation in each(run, "invocations") {
            for notification in each(invocation, "toolExecutionNotifications") {
                let kind = notification["descriptor"]["id"].as_str().unwrap_or("Error");
                let text = notification["message"]["text"].as_str().unwrap_or_default();
                let (gap, file) = read(kind, text);
                let is_told = file.as_deref().is_none_or(|file| {
                    is_reported(file) && !(gap == Gap::NotRead && unread.contains(file))
                });
                if !is_told {
                    continue;
                }
                gaps.entry(gap).or_default().extend(file);
            }
        }
    }
    notes_of(&gaps)
}

pub(super) fn notes_of(gaps: &BTreeMap<Gap, BTreeSet<String>>) -> Vec<CoverageNote> {
    gaps.iter().map(|(gap, files)| note(gap, files)).collect()
}

/// The name of a check as a client reads it, from the id that Semgrep writes, which has the folder
/// of the rules in it.
pub(super) fn checks_without_folder(id: &str) -> String {
    let id = normalize_semgrep_rule_id(id);
    id.strip_prefix(BUNDLED).unwrap_or(&id).to_string()
}

fn each<'v>(
    value: &'v serde_json::Value,
    key: &str,
) -> impl Iterator<Item = &'v serde_json::Value> {
    value[key].as_array().into_iter().flatten()
}

/// The check and the file in `Timeout when running <check> on <file>:` and
/// `Syntax error at line <file>:<line>:`, as `SemgrepCoreError` of Semgrep writes them.
fn read(kind: &str, text: &str) -> (Gap, Option<String>) {
    let line = text.lines().next().unwrap_or_default();
    let line = line.trim().trim_end_matches(':');
    if let Some((_, place)) = line.split_once(" when running ") {
        let (check, file) = match place.split_once(" on ") {
            Some((check, file)) => (check, Some(file.to_string())),
            None => (place, None),
        };
        let check = checks_without_folder(check);
        let gap = if kind == "Timeout" {
            Gap::Timeout(check)
        } else {
            Gap::Stopped(check, kind.to_string())
        };
        return (gap, file);
    }
    let file = line.split_once(" at line ").map(|(_, place)| {
        let path = place.rsplit_once(':').map_or(place, |(path, _)| path);
        path.to_string()
    });
    (Gap::NotRead, file)
}

fn note(gap: &Gap, files: &BTreeSet<String>) -> CoverageNote {
    let mut list = files
        .iter()
        .take(NAMED)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if files.len() > NAMED {
        list.push_str(&format!(" and {} more", files.len() - NAMED));
    }
    if files.is_empty() {
        list.push_str("a file that Semgrep does not name");
    }
    let message = match gap {
        Gap::Timeout(check) => {
            format!("{THE_CHECK}{check}{OUT_OF_TIME}{list}.{MAY_BE_MISSING}")
        }
        Gap::Stopped(check, why) => {
            format!("{THE_CHECK}{check}{STOPPED_WITH}\"{why}\" on {list}.{MAY_BE_MISSING}")
        }
        Gap::GaveUp(check) => format!("{THE_CHECK}{check}{GAVE_UP}{list}.{MAY_BE_MISSING}"),
        Gap::MayHaveGivenUp(checks) => on_checks(checks, &format!("{MAY_HAVE_GIVEN_UP}{list}")),
        Gap::NotOpened(checks) => on_checks(checks, &format!("{NOT_OPENED}{list}")),
        Gap::LeftOut(checks) => on_checks(checks, &format!("{LEFT_OUT}{list}")),
        Gap::NothingRead(checks) => on_checks(checks, &format!("{NOTHING_READ}{list}")),
        Gap::NotRead => format!("{COULD_NOT_READ}{list}.{IN_THE_PARTS}"),
    };
    CoverageNote {
        tool: UNFINISHED_CHECK_NOTE_TOOL.to_string(),
        message,
        repo: None,
        tool_failed: false,
    }
}

/// The sentence that `what` holds for each of `checks`. `what` reads the same for one and for many.
fn on_checks(checks: &[String], what: &str) -> String {
    match checks {
        [check] => format!("{THE_CHECK}{check}{what}.{MAY_BE_MISSING}"),
        _ => format!(
            "{THE_CHECKS}{}{what}.{THEIRS_MAY_BE_MISSING}",
            checks.join(", ")
        ),
    }
}

/// One note of each kind on `files`, for one check and for several.
#[cfg(test)]
pub(crate) fn notes_for_test(files: &[&str]) -> Vec<String> {
    let files: BTreeSet<String> = files.iter().map(ToString::to_string).collect();
    let one = || "eval".to_string();
    let some = || vec!["eval".to_string(), "taint-xss-js".to_string()];
    [
        Gap::Timeout(one()),
        Gap::Stopped(one(), "Out of memory".to_string()),
        Gap::GaveUp(one()),
        Gap::MayHaveGivenUp(vec![one()]),
        Gap::MayHaveGivenUp(some()),
        Gap::NotOpened(vec![one()]),
        Gap::NotOpened(some()),
        Gap::LeftOut(vec![one()]),
        Gap::LeftOut(some()),
        Gap::NothingRead(vec![one()]),
        Gap::NothingRead(some()),
        Gap::NotRead,
    ]
    .iter()
    .map(|gap| note(gap, &files).message)
    .collect()
}

/// The checks that a note says did not finish, by the names that a client reads, and what happened
/// to them. `None` for every other note, and for one about files that Semgrep could not read whole:
/// that says nothing of a single rule.
pub(crate) fn unfinished_checks_of(note: &CoverageNote) -> Option<(Vec<&str>, &str)> {
    if note.tool != UNFINISHED_CHECK_NOTE_TOOL {
        return None;
    }
    let between = |start: &str, end: &str| {
        let what = note.message.strip_suffix(end)?.strip_prefix(start)?;
        what.strip_suffix('.')
    };
    let mut rest = between(THE_CHECK, MAY_BE_MISSING)
        .or_else(|| between(THE_CHECKS, THEIRS_MAY_BE_MISSING))?;
    let mut checks = Vec::new();
    loop {
        let (check, after) = rest.split_once(' ')?;
        rest = after;
        checks.push(check.trim_end_matches(','));
        if !check.ends_with(',') {
            return Some((checks, rest));
        }
    }
}

/// The id of a bundled check from the name that a client reads.
pub(crate) fn id_of_bundled(check: &str) -> String {
    format!("{BUNDLED}{check}")
}

/// What happened to `checks` ([`unfinished_checks_of`]), as the reason that their rule gives.
pub(crate) fn unfinished_reason(checks: &[&str], what: &str) -> String {
    let several = if checks.len() > 1 { "s" } else { "" };
    format!("the Semgrep check{several} {} {what}", checks.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(sarif: &str) -> Vec<CoverageNote> {
        unfinished_checks(sarif, &BTreeSet::new(), |_| true)
    }

    /// As Semgrep 1.185.0 writes it for a run with the bundled rules and a limit of one second.
    fn output(notifications: &[(&str, &str)]) -> String {
        let notifications: Vec<_> = notifications
            .iter()
            .map(|(id, text)| {
                serde_json::json!({
                    "descriptor": { "id": id },
                    "level": "warning",
                    "message": { "text": text },
                })
            })
            .collect();
        serde_json::json!({ "runs": [{
            "invocations": [{
                "executionSuccessful": true,
                "toolExecutionNotifications": notifications,
            }],
            "results": [],
            "tool": {},
        }] })
        .to_string()
    }

    #[test]
    fn a_check_that_ran_out_of_time_names_itself_and_the_file() {
        const CHECK: &str =
            "Users.a.tooling.semgrep-rules.camerata.security.taint-command-injection-js";
        let notes = told(&output(&[
            (
                "Timeout",
                &format!("Timeout when running {CHECK} on src/ajv.js:\n "),
            ),
            (
                "Timeout",
                &format!("Timeout when running {CHECK} on src/a on b.js:\n "),
            ),
            (
                "Timeout",
                "Timeout when running x.camerata.security.taint-xss-js on src/ajv.js:\n ",
            ),
        ]));
        let messages: Vec<_> = notes.iter().map(|n| n.message.as_str()).collect();
        assert_eq!(
            messages,
            [
                "The Semgrep check taint-command-injection-js ran out of time and did not finish \
                 on src/a on b.js, src/ajv.js. A problem of its kind in there may be missing from \
                 this report.",
                "The Semgrep check taint-xss-js ran out of time and did not finish on src/ajv.js. \
                 A problem of its kind in there may be missing from this report.",
            ]
        );
        for note in &notes {
            assert_ne!(
                note.tool, "semgrep",
                "it would read as a tool that did not run"
            );
            assert!(!note.tool_failed);
        }
    }

    #[test]
    fn the_note_gives_its_check_and_reason_back() {
        let notes = told(&output(&[
            (
                "Timeout",
                "Timeout when running x.camerata.security.taint-xss-js on src/a. b.js:\n ",
            ),
            (
                "Out of memory",
                "Out of memory when running camerata.security.taint-sql-injection-js on q.js:\n ",
            ),
            ("Syntax error", "Syntax error at line src/a.py:2:\n x"),
        ]));
        let read: Vec<_> = notes.iter().map(unfinished_checks_of).collect();
        assert_eq!(
            read,
            [
                Some((
                    vec!["taint-xss-js"],
                    "ran out of time and did not finish on src/a. b.js"
                )),
                Some((
                    vec!["taint-sql-injection-js"],
                    "stopped with \"Out of memory\" on q.js"
                )),
                None,
            ],
            "{notes:#?}"
        );
        // The checks are ids of the bundled rules again, so the rule of each is found.
        assert_eq!(
            id_of_bundled("taint-xss-js"),
            "camerata.security.taint-xss-js"
        );
        let other = CoverageNote {
            tool: "semgrep".to_string(),
            ..notes[0].clone()
        };
        assert_eq!(unfinished_checks_of(&other), None);
    }

    #[test]
    fn a_reason_names_the_files_once_for_several_checks() {
        let what = "did not look at src/a.vue";
        let one = "the Semgrep check a-js did not look at src/a.vue";
        assert_eq!(unfinished_reason(&["a-js"], what), one);
        let two = "the Semgrep checks a-js, b-js did not look at src/a.vue";
        assert_eq!(unfinished_reason(&["a-js", "b-js"], what), two);
    }

    /// A file that Semgrep could read nothing of has a note of its own, and is not told as read in
    /// part beside it. A check that stopped on it is.
    #[test]
    fn a_file_that_was_not_read_at_all_is_not_told_as_read_in_part() {
        let sarif = output(&[
            ("Syntax error", "Syntax error at line src/a.rb:1:\n x"),
            ("Syntax error", "Syntax error at line src/b.rb:1:\n x"),
            ("Timeout", "Timeout when running x.one on src/a.rb:\n "),
        ]);
        let unread = BTreeSet::from(["src/a.rb".to_string()]);
        let notes = unfinished_checks(&sarif, &unread, |_| true);
        assert_eq!(notes.len(), 2, "{notes:#?}");
        assert!(notes[0].message.contains("did not finish on src/a.rb."));
        assert!(notes[1]
            .message
            .starts_with("Semgrep could not read every part of src/b.rb."));
    }

    #[test]
    fn a_file_that_is_not_read_whole_is_named_once() {
        let notes = told(&output(&[
            (
                "Syntax error",
                "Syntax error at line src/a:b.py:2:\n `=` was unexpected",
            ),
            (
                "Syntax error",
                "Syntax error at line src/a:b.py:9:\n `=` was unexpected",
            ),
            ("Lexical error", "Lexical error at line src/c.js:1:\n x"),
        ]));
        assert_eq!(notes.len(), 1, "{notes:#?}");
        assert!(
            notes[0]
                .message
                .starts_with("Semgrep could not read every part of src/a:b.py, src/c.js. "),
            "{notes:#?}"
        );
    }

    /// What Semgrep says in another way is told too, and never with a folder of this machine.
    #[test]
    fn every_other_error_is_told() {
        let notes = told(&output(&[
            (
                "Out of memory",
                "Out of memory when running Users.a.camerata.security.eval on src/a.js:\n ",
            ),
            (
                "Fixpoint timeout",
                "Fixpoint timeout when running Users.a.camerata.security.eval:\n ",
            ),
            ("Fatal error", "something new"),
        ]));
        let messages: Vec<_> = notes.iter().map(|n| n.message.as_str()).collect();
        assert_eq!(messages.len(), 3, "{messages:#?}");
        assert!(messages[0].contains("check eval stopped with \"Fixpoint timeout\" on a file that"));
        assert!(messages[1].contains("check eval stopped with \"Out of memory\" on src/a.js."));
        assert!(messages[2].contains("a file that Semgrep does not name"));
        assert!(!messages.concat().contains("Users"));
    }

    #[test]
    fn a_file_whose_rows_are_dropped_is_not_named() {
        let sarif = output(&[
            (
                "Timeout",
                "Timeout when running camerata.security.eval on dist/a.js:\n ",
            ),
            (
                "Timeout",
                "Timeout when running camerata.security.eval on src/a.js:\n ",
            ),
            ("Syntax error", "Syntax error at line dist/a.js:1:\n x"),
        ]);
        let notes = unfinished_checks(&sarif, &BTreeSet::new(), |path| !path.starts_with("dist/"));
        assert_eq!(notes.len(), 1, "{notes:#?}");
        assert!(notes[0].message.contains(" on src/a.js. "), "{notes:#?}");
    }

    #[test]
    fn many_files_are_counted() {
        let texts: Vec<String> = (10..22)
            .map(|n| format!("Timeout when running camerata.security.eval on src/{n}.js:\n "))
            .collect();
        let all: Vec<_> = texts.iter().map(|t| ("Timeout", t.as_str())).collect();
        let notes = told(&output(&all));
        assert!(
            notes[0].message.contains("src/19.js and 2 more."),
            "{notes:#?}"
        );
    }

    #[test]
    fn a_run_that_finished_makes_no_note() {
        assert!(told(&output(&[])).is_empty());
        assert!(told(r#"{"runs":[{"results":[]}]}"#).is_empty());
        assert!(told("no json").is_empty());
    }

    /// The files in each of these notes, however many of the notes stand in one text.
    #[test]
    fn a_note_gives_the_files_back() {
        let odd = "homework (problem 3) solution/a.ts";
        let notes = told(&output(&[
            (
                "Timeout",
                &format!("Timeout when running x.one on {odd}:\n "),
            ),
            (
                "Timeout",
                "Timeout when running x.one on non_github/a.ts:\n ",
            ),
            (
                "Out of memory",
                "Out of memory when running x.two on src/b on c.ts:\n ",
            ),
            ("Syntax error", "Syntax error at line week 3. A/d.ts:7:\n "),
        ]));
        assert_eq!(notes.len(), 3, "{notes:?}");
        let joined: Vec<_> = notes.iter().map(|n| n.message.as_str()).collect();
        let joined = joined.join(" ");
        let named = crate::files_in_notes::files_named_in(&joined);
        assert_eq!(
            named,
            [odd, "non_github/a.ts", "src/b on c.ts", "week 3. A/d.ts"]
        );
    }
}
