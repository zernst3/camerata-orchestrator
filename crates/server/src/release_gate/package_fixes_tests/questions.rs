//! An open question that nobody settled is no work to do: it is on no Fix, Task or ticket, it
//! stands under "Needs a decision" and it is counted there. A question the reviewer confirmed is a
//! Fix of its own with its own words.

use super::*;

const QUESTION: &str = "AI-OPEN-QUESTION";

/// Three unrelated questions about whole files and one ordinary problem.
fn asked() -> ScanReport {
    let question = |path: &str, words: &str| Finding {
        needs_review: true,
        ..row(
            QUESTION,
            path,
            0,
            "medium",
            &format!("{words} \u{2014} No later step settled it, so it needs a decision."),
        )
    };
    report_of(vec![
        question("src/billing.ts", "The refund job may run twice"),
        question("src/login.ts", "The reset link may never expire"),
        question("src/mail.ts", "The sender address may be free to choose"),
        row(
            "SYN-B-1",
            "src/cart.ts",
            7,
            "medium",
            "The total is not checked",
        ),
    ])
}

/// The note of a rescan on whether the place of a question is known is for the next rescan alone: no
/// file of the package holds it, nor a part of the workbook, and all are the same without it.
#[test]
fn no_file_holds_the_note_on_the_place_of_a_question() {
    let note = crate::app_server::earlier::PLACE_CAPTURE;
    let files = |place: Option<&str>| {
        let mut report = asked();
        for f in report.findings.iter_mut().filter(|f| f.rule_id == QUESTION) {
            let place = place.map(|place| (note.to_string(), place.to_string()));
            f.captures.extend(place);
        }
        let (mut entries, _) = written(report, &HashMap::new());
        let books = entries.keys().filter(|name| name.ends_with(".xlsx"));
        for book in books.cloned().collect::<Vec<_>>() {
            let parts = read_zip_entries(&entries[&book]).expect("a workbook");
            assert!(parts.len() > 5, "{book}: {:?}", parts.keys());
            entries.remove(&book);
            entries.extend(
                parts
                    .into_iter()
                    .map(|(part, b)| (format!("{book}/{part}"), b)),
            );
        }
        entries
    };
    let without = files(None);
    for place in ["guess", "known"] {
        let with = files(Some(place));
        assert_eq!(
            with.keys().collect::<Vec<_>>(),
            without.keys().collect::<Vec<_>>()
        );
        for (name, bytes) in &with {
            assert!(!String::from_utf8_lossy(bytes).contains(note), "{name}");
            // The core properties hold the time of writing.
            let same = *bytes == without[name] || name.ends_with("docProps/core.xml");
            assert!(same, "{name} differs");
        }
    }
}

fn questions_in(rows: &[Value]) -> Vec<&Value> {
    rows.iter().filter(|r| r["rule_id"] == QUESTION).collect()
}

#[test]
fn a_question_nobody_settled_is_on_no_fix_task_or_ticket() {
    let (entries, json) = written(asked(), &HashMap::new());

    let all = tickets(&entries);
    assert_eq!(all.len(), 1, "only the ordinary problem is work: {all:?}");
    assert!(all[0]["Title"].contains("total"), "{all:?}");
    assert_eq!(column(&sheet(&entries, v::FIX_PLAN), v::H_FIX_ID).len(), 1);
    assert_eq!(json.counts.fixes.to_do, 1);
    assert_eq!(json.counts.tasks.total, 1);
    agrees(&entries, &json);
    // None of them is work, and none of them reads as an accepted risk either.
    assert_eq!(json.counts.fixes.accepted, 0);

    // Nothing disappears: each is a place that needs a decision, in the counts and by name.
    assert_eq!(json.counts.problems.needs_decision, 3);
    let waiting = sheet(&entries, v::NEEDS_A_DECISION);
    assert_eq!(waiting.len(), 1 + 3, "{waiting:?}");
    let inspected = inspection(&entries);
    let rows = inspected["findings"].as_array().unwrap();
    assert_eq!(questions_in(rows).len(), 3);
}

#[test]
fn two_questions_are_never_one_fix() {
    let (entries, _) = written(asked(), &HashMap::new());
    let inspected = inspection(&entries);
    let ids: std::collections::BTreeSet<&str> =
        questions_in(inspected["findings"].as_array().unwrap())
            .iter()
            .map(|r| r["fix_id"].as_str().unwrap())
            .collect();
    assert_eq!(ids.len(), 3, "one id for each question: {ids:?}");
}

#[test]
fn a_confirmed_question_is_a_fix_of_its_own_with_its_own_words() {
    let report = asked();
    let confirmed = decided(
        &report,
        |f| f.path != "src/mail.ts" && f.rule_id == QUESTION,
        &wire("Confirmed", "read it in person"),
    );
    let (entries, json) = written(report, &confirmed);
    let all = tickets(&entries);
    let of = |words: &str| {
        let found: Vec<_> = all.iter().filter(|t| t["Title"].contains(words)).collect();
        assert_eq!(found.len(), 1, "one ticket on {words:?}: {all:?}");
        found[0]
    };
    assert_eq!(all.len(), 3, "{all:?}");
    for (words, path) in [
        ("The refund job may run twice", "src/billing.ts"),
        ("The reset link may never expire", "src/login.ts"),
    ] {
        let t = of(words);
        assert_eq!(t["Places"], "1", "{t:?}");
        assert_eq!(t["Place list"], path, "{t:?}");
        // It says what to do, if only that nothing is written yet.
        assert!(t["Description"].contains("What to do: "), "{t:?}");
        assert!(!t["Description"].contains("no later step"), "{t:?}");
    }
    assert_eq!(json.counts.fixes.to_do, 3);
    agrees(&entries, &json);
    assert_eq!(json.counts.problems.needs_decision, 1);
}

/// The merge folds a group of lines into a whole-file group. A question is about its file and
/// not about the other problems in it, so it takes none of them in.
#[test]
fn a_question_about_a_file_does_not_swallow_the_problems_in_it() {
    let mut report = asked();
    report.findings[0].severity = "high".to_string();
    report.findings.push(row(
        "SYN-C-1",
        "src/billing.ts",
        12,
        "medium",
        "The amount is a float",
    ));
    let (entries, _) = written(report, &HashMap::new());
    let all = tickets(&entries);
    let titles: Vec<&String> = all.iter().map(|t| &t["Title"]).collect();
    assert_eq!(all.len(), 2, "{titles:?}");
    assert!(titles.iter().any(|t| t.contains("float")), "{titles:?}");
    assert!(!titles.iter().any(|t| t.contains("refund")), "{titles:?}");
}
