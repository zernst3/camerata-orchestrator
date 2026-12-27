//! What Semgrep says it did not finish: a check that ran out of time on a file, and a file it
//! could not read whole.
//!
//! With `--sarif --quiet` Semgrep writes these only as notifications beside the results. A file
//! that is named there has no row for the check, just as a clean one, so each of them becomes a
//! coverage note that names the check and the file. [`unfinished_check_of`] reads the check back
//! out of the note, for the ledger entry of its rule.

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
/// Ends the note of a check that did not finish.
const MAY_BE_MISSING: &str = " A problem of its kind in there may be missing from this report.";
const OUT_OF_TIME: &str = " ran out of time and did not finish on ";
const STOPPED_WITH: &str = " stopped with ";
const COULD_NOT_READ: &str = "Semgrep could not read every part of ";
const IN_THE_PARTS: &str =
    " A problem in the parts it could not read may be missing from this report.";

/// What stands before the list of files in each of these notes, and the sentence after its full
/// stop.
pub(crate) const FILE_LISTS: [(&str, &str); 3] = [
    (OUT_OF_TIME, MAY_BE_MISSING),
    // The reason stands in quotation marks before the list.
    ("\" on ", MAY_BE_MISSING),
    (COULD_NOT_READ, IN_THE_PARTS),
];
/// The bundled rules stand under this in the ids, and a client reads them without it.
const BUNDLED: &str = "camerata.security.";

/// What went wrong, in the order the notes stand in.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Gap {
    /// This check ran out of time.
    Timeout(String),
    /// This check stopped for another reason, which Semgrep names.
    Stopped(String, String),
    /// A part of the file is no code that Semgrep can read. That holds for all its checks.
    NotRead,
}

/// One note for each check and reason, with the files it names. Empty when Semgrep finished, and
/// for an output without notifications. `is_reported` says whether a row in this file could reach
/// the report: nothing is missing from it for the others.
pub(super) fn unfinished_checks(
    sarif: &str,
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
                if file.as_deref().is_some_and(|file| !is_reported(file)) {
                    continue;
                }
                gaps.entry(gap).or_default().extend(file);
            }
        }
    }
    gaps.iter().map(|(gap, files)| note(gap, files)).collect()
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
        let check = normalize_semgrep_rule_id(check);
        let check = check.trim_start_matches(BUNDLED).to_string();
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
        Gap::NotRead => format!("{COULD_NOT_READ}{list}.{IN_THE_PARTS}"),
    };
    CoverageNote {
        tool: UNFINISHED_CHECK_NOTE_TOOL.to_string(),
        message,
        repo: None,
        tool_failed: false,
    }
}

/// The id of the check that a note says did not finish, and what happened to it, as the reason that
/// its rule gives. `None` for every other note, and for one about files that Semgrep could not
/// read whole: that says nothing of a single rule.
pub(crate) fn unfinished_check_of(note: &CoverageNote) -> Option<(String, String)> {
    if note.tool != UNFINISHED_CHECK_NOTE_TOOL {
        return None;
    }
    let (what, _) = note.message.split_once(&format!(".{MAY_BE_MISSING}"))?;
    let check = what.strip_prefix(THE_CHECK)?.split(' ').next()?;
    let what = what.strip_prefix("The ")?;
    Some((format!("{BUNDLED}{check}"), format!("the {what}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(sarif: &str) -> Vec<CoverageNote> {
        unfinished_checks(sarif, |_| true)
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
        let mut read: Vec<_> = notes.iter().map(unfinished_check_of).collect();
        // The checks are ids of the bundled rules again, so the rule of each is found.
        assert_eq!(
            read.remove(0),
            Some((
                "camerata.security.taint-xss-js".to_string(),
                "the Semgrep check taint-xss-js ran out of time and did not finish on src/a. b.js"
                    .to_string()
            ))
        );
        assert_eq!(
            read.remove(0),
            Some((
                "camerata.security.taint-sql-injection-js".to_string(),
                "the Semgrep check taint-sql-injection-js stopped with \"Out of memory\" on q.js"
                    .to_string()
            ))
        );
        assert_eq!(read, [None], "{notes:#?}");
        let other = CoverageNote {
            tool: "semgrep".to_string(),
            ..notes[0].clone()
        };
        assert_eq!(unfinished_check_of(&other), None);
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
        let notes = unfinished_checks(&sarif, |path| !path.starts_with("dist/"));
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
