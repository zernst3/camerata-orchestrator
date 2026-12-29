mod held_rows;
mod models;
mod not_confirmed;
mod second_attempt;
mod settings_in_json;
mod support;

use serde_json::{json, Value};

use self::support::*;
use super::super::note_in_scan;
use super::*;
use crate::ai_audit::agent_finder::{AgentStop, ScriptedAgent};
use crate::ai_audit::FailureClass;
use crate::onboard::{Finding, ScanReport};
use crate::scan_ledger::CellState;

fn known(path: &str, line: usize, text: &str) -> Finding {
    serde_json::from_value(json!({
        "repo": SHOP, "path": path, "line": line, "rule_id": RULE, "severity": "low",
        "title": "A name", "detail": text, "snippet": "x", "source": "ai", "status": "new",
    }))
    .unwrap()
}

/// The finished report of a step, with the notes for the operator.
fn noted(after: &After) -> (ScanReport, Vec<String>) {
    let mut report = ScanReport::gated(&[SHOP.to_string()]);
    report.app_database = Some(after.both.clone());
    report.ledger = after.ledger.clone();
    let lines = note_in_scan(&mut report);
    (report, lines)
}

fn state(report: &ScanReport) -> CellState {
    let rows = report.ledger.rule_in_repo(RULE, SHOP).unwrap();
    report
        .ledger
        .cell_state(RULE, SHOP, rows.findings_emitted == 0)
}

fn reasons_of(after: &After) -> Vec<&str> {
    let look = done(&after.both).second_look.as_ref().unwrap();
    assert_eq!(look.left_open, look.not_confirmed.len());
    look.not_confirmed.iter().map(|n| n.why.as_str()).collect()
}

#[tokio::test]
async fn each_confirmed_fault_is_a_row_that_names_both_places() {
    let after = run(files(), reviewer(&files(), |_| {}).await, Vec::new()).await;
    assert!(after.failed.is_empty(), "{:?}", after.failed);
    let rows: Vec<(usize, Option<(&str, usize)>)> = after
        .findings
        .iter()
        .map(|f| {
            assert_eq!((f.repo.as_str(), f.path.as_str()), (SHOP, APP));
            assert_eq!((f.rule_id.as_str(), f.severity.as_str()), (RULE, "high"));
            assert!(!f.needs_review);
            assert!(
                f.detail.contains("The live database may differ"),
                "{}",
                f.detail
            );
            let fix = f.fix_specific.as_deref().unwrap();
            assert!(fix.contains(APP), "{fix}");
            let to = f.compared_with.as_ref();
            (f.line, to.map(|to| (to.path.as_str(), to.line)))
        })
        .collect();
    let mut rows = rows;
    rows.sort_unstable();
    assert_eq!(
        rows,
        [
            (3, Some((SECOND, 1))),
            (4, Some((SECOND, 2))),
            (5, Some((FIRST, 1))),
            (6, None),
            (7, Some((FIRST, 7))),
            (8, Some((FIRST, 7))),
            (9, Some((FIRST, 3))),
        ]
    );
    let text = |line: usize| {
        let row = after.findings.iter().find(|f| f.line == line).unwrap();
        row.detail.as_str()
    };
    for (line, words) in [
        (3, "The schema files give it the name `shipped_at`."),
        (4, "The schema files take it away."),
        (5, "No schema file of the inspected code makes it."),
        (6, "The app uses the table `invoices`."),
        (7, "the argument `p_sum` of `close_day`"),
        (8, "without the argument `p_total`, which has no default"),
        (
            9,
            "without the column `customer`, which accepts no empty value",
        ),
    ] {
        assert!(text(line).contains(words), "{line}: {}", text(line));
    }
    let look = done(&after.both).second_look.as_ref().unwrap();
    assert_eq!((look.asked, look.left_open), (7, 0));
    let entry = after.ledger.rule_in_repo(RULE, SHOP).unwrap();
    assert_eq!(entry.findings_emitted, 7);
    let stage = after.ledger.stages().last().unwrap();
    assert_eq!((stage.rows_in, stage.rows_out), (0, 7));
}

#[tokio::test]
async fn an_app_whose_names_all_exist_asks_nobody_and_reads_clean() {
    let mut right = files();
    right[0].1 = "import { createClient } from '@supabase/supabase-js';
const db = createClient(process.env.SUPABASE_URL, process.env.SUPABASE_KEY);
export const shipped = () => db.from('orders').select('id, shipped_at');
export const close = (day) => db.rpc('close_day', { p_day: day, p_total: 1 });
export const add = () => db.from('orders').insert({ customer: 'a' });
"
    .to_string();
    let agent = ScriptedAgent::new(Vec::new()).with_stop(AgentStop::Failed("asked".to_string()));
    let after = run(right, agent, Vec::new()).await;
    assert!(after.failed.is_empty() && after.findings.is_empty());
    let (report, lines) = noted(&after);
    assert_eq!(state(&report), CellState::Clean, "{lines:?}");
}

/// The reviewer reads the query and the lines, but not what the code reads there: neither a row
/// nor settled.
#[tokio::test]
async fn an_answer_that_does_not_rest_on_the_code_leaves_the_difference_open() {
    type Change = fn(&mut Value);
    let cases: [(&str, Change, &str); 5] = [
        (
            "no words",
            |a| a["why"] = json!(" "),
            "no answer that can be used",
        ),
        (
            "another name in the query",
            |a| a["query"]["names"] = json!(["id"]),
            "reads other names in the query",
        ),
        (
            "it cannot tell",
            |a| a["answer"] = json!("cannot_tell"),
            "could not tell from the code: the schema files show it",
        ),
        (
            "it has it on lines that do not say so",
            |a| {
                a["answer"] = json!("agree");
                a["schema"] = schema(FIRST, 7, 8);
            },
            "did not say what it read",
        ),
        (
            "lines that are not there",
            |a| a["schema"]["path"] = json!("1-shop/supabase/other.sql"),
            "did not say what it read",
        ),
    ];
    let renamed = changed(APP, "'note'", "'id'");
    for (said, change, reason) in cases {
        let agent = reviewer(&renamed, |all| change(&mut all[0])).await;
        let after = run(renamed.clone(), agent, Vec::new()).await;
        assert_eq!(after.findings.len(), 5, "{said}");
        let open = reasons_of(&after);
        assert_eq!(open.len(), 1, "{said}: {open:?}");
        assert!(open[0].contains(reason), "{said}: {open:?}");
        let look = done(&after.both).second_look.as_ref().unwrap();
        assert_eq!((look.asked, look.left_open), (6, 1), "{said}");
    }
}

#[tokio::test]
async fn without_a_search_of_the_schema_files_a_name_is_not_called_missing() {
    let all = compared(&files()).await;
    let differences = &done(&all).differences;
    let answers = (1..).zip(differences).map(|(n, d)| right_answer(n, d));
    let answers: Vec<Value> = answers.collect();
    let steps = |names: &[&str]| careful(names, &answers);
    let blind = ScriptedAgent::new(steps(&[])).with_again(steps(&[]));
    let told = blind.clone();
    let after = run(files(), blind, Vec::new()).await;
    assert!(after.findings.is_empty());
    let first = &told.messages()[0];
    assert!(
        first.contains("search all schema files for `sent_at`"),
        "{first}"
    );
    let open = reasons_of(&after);
    assert_eq!(open.len(), 7);
    assert!(open
        .iter()
        .all(|r| r.contains("did not search all schema files")));
    // Asked again, it searches and every fault counts.
    let names: Vec<&str> = differences.iter().map(review::name_of).collect();
    let again = ScriptedAgent::new(steps(&[])).with_again(steps(&names));
    let after = run(files(), again, Vec::new()).await;
    assert_eq!(after.findings.len(), 7);
}

/// Two names that only their spelling sets apart are held for a person, whatever the reviewer says.
#[tokio::test]
async fn a_difference_of_spelling_is_held_for_a_decision() {
    let mut camel = changed(APP, "id, sent_at", "id, shippedAt");
    let mapper = "export const toSnakeCase = (o) => o;\n".to_string();
    camel.push(("src/names.ts".to_string(), mapper));
    for (answer, severity) in [
        ("differ", "critical"),
        ("cannot_tell", "high"),
        ("agree", "low"),
    ] {
        let agent = reviewer(&camel, |all| {
            all[0]["answer"] = json!(answer);
            all[0]["severity"] = json!(severity);
            all[0]["schema"] = schema(SECOND, 1, 1);
        });
        let after = run(camel.clone(), agent.await, Vec::new()).await;
        let row = after.findings.iter().find(|f| f.line == 3);
        let row = row.unwrap_or_else(|| panic!("{answer}: {:?}", reasons_of(&after)));
        assert!(row.needs_review, "{answer}");
        assert!(["medium", "low"].contains(&row.severity.as_str()));
        for words in [
            "The schema writes it `shipped_at`.",
            "`src/names.ts` line 1 in acme/shop",
            "in the browser's network view",
        ] {
            assert!(row.detail.contains(words), "{words}: {}", row.detail);
        }
    }
    // The line that the reviewer read and names stands in the row, and the row stays.
    let mut agent = reviewer(&camel, |all| {
        all[0]["answer"] = json!("agree");
        let at = json!({ "path": "1-shop/src/names.ts", "line": 1 });
        all[0]["spelling"] = json!({ "changed_at": at });
    })
    .await;
    agent.first.insert(1, read("1-shop/src/names.ts"));
    let after = run(camel, agent, Vec::new()).await;
    let row = after.findings.iter().find(|f| f.line == 3).unwrap();
    let words = "as the one that changes it: `src/names.ts` line 1 in acme/shop.";
    assert!(
        row.needs_review && row.detail.contains(words),
        "{}",
        row.detail
    );
}

/// One converter would change them all, so one row lists every query.
#[tokio::test]
async fn names_that_only_their_spelling_sets_apart_are_one_row() {
    let camel = changed(APP, "id, sent_at", "id, shippedAt, Customer");
    let again = "\nexport const again = () => db.from('orders').select('shippedAt, customer');\n";
    let mut camel = camel;
    camel[0].1.push_str(again);
    let after = run(camel.clone(), reviewer(&camel, |_| {}).await, Vec::new()).await;
    assert!(after.failed.is_empty(), "{:?}", after.failed);
    let held: Vec<&Finding> = after.findings.iter().filter(|f| f.needs_review).collect();
    let [row] = held.as_slice() else {
        panic!("{held:?}");
    };
    for words in [
        "in 2 places",
        "`src/orders.ts`, line 3",
        "`src/orders.ts`, line 11",
        "`shippedAt`",
        "`Customer`",
        "`shipped_at`",
        "The live database may differ",
        "in the browser's network view",
    ] {
        assert!(row.detail.contains(words), "{words}: {}", row.detail);
    }
    let (_, lines) = noted(&after);
    assert!(
        lines[0].contains("3 of them only in the spelling"),
        "{lines:?}"
    );
}

/// A row of the review that says the same stays, and the two name each other.
#[tokio::test]
async fn a_row_of_the_review_is_linked_and_takes_nothing() {
    let rows = vec![
        known(APP, 3, "The query asks for `sent_at` of `orders`."),
        known("src/other.ts", 9, "Nothing of the kind."),
    ];
    let after = run(files(), reviewer(&files(), |_| {}).await, rows).await;
    assert_eq!(after.findings.len(), 9);
    let own = after.findings[2..].iter().find(|f| f.line == 3).unwrap();
    assert!(
        own.detail.contains("See also \"The query asks"),
        "{}",
        own.detail
    );
    let there = &after.findings[0].detail;
    assert!(there.contains("(`src/orders.ts`, line 3)"), "{there}");
    assert_eq!(after.findings[1].detail, "Nothing of the kind.");
}

/// One missing name asked for in two places is one problem with two places.
#[tokio::test]
async fn one_missing_table_asked_for_twice_is_one_problem() {
    let twice = changed(
        APP,
        "from('orders').select('note')",
        "from('invoices').select('id')",
    );
    let after = run(twice.clone(), reviewer(&twice, |_| {}).await, Vec::new()).await;
    let rows: Vec<&Finding> = after
        .findings
        .iter()
        .filter(|f| f.detail.contains("`invoices`"))
        .collect();
    let mut lines: Vec<usize> = rows.iter().map(|f| f.line).collect();
    lines.sort_unstable();
    assert_eq!(lines, [4, 6]);
}

#[tokio::test]
async fn a_step_that_fails_or_does_not_run_leaves_every_difference_open() {
    let cut = AgentStop::Failed("cut off".to_string());
    let failing = reviewer(&files(), |_| {}).await.with_stop(cut);
    let after = run(files(), failing, Vec::new()).await;
    assert!(after.findings.is_empty());
    assert_eq!(after.failed.len(), 1);
    let failed = &after.failed[0];
    assert_eq!(
        failed.pass,
        "agent finder, the app compared with its database"
    );
    assert_eq!(failed.repo, SHOP);
    let (report, _) = noted(&after);
    let CellState::NotReviewed { reason } = state(&report) else {
        panic!("it is not clean: {:?}", state(&report));
    };
    assert_eq!(
        reason,
        "7 differences between the app and its database are not confirmed"
    );

    // At the spending limit nobody is asked.
    let controls = crate::cost_cap::RunControls {
        max_cost_usd: Some(1.0),
        ..crate::cost_cap::RunControls::default()
    };
    let agent = reviewer(&files(), |_| {}).await;
    let after = run_with(files(), agent, Vec::new(), controls, true, 2.0).await;
    assert_eq!(after.failed[0].class, FailureClass::SpendLimit);
    let why = &after.failed[0].reason;
    assert!(
        why.starts_with("NOT RUN:") && why.contains("compared with its database"),
        "{why}"
    );
    assert_eq!(reasons_of(&after).len(), 7);

    // Without the rule neither.
    let controls = crate::cost_cap::RunControls::default();
    let agent = ScriptedAgent::new(Vec::new()).with_stop(AgentStop::Failed("asked".to_string()));
    let after = run_with(files(), agent, Vec::new(), controls, false, 0.0).await;
    assert!(after.failed.is_empty() && after.findings.is_empty());
    assert_eq!(reasons_of(&after).len(), 7);
}

#[tokio::test]
async fn a_resume_reads_the_stored_answer_and_pays_for_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let at = |agent| {
        let dir = Some(dir.path().to_path_buf());
        crate::checkpoint::with_run_checkpoints(dir, run(files(), agent, Vec::new()))
    };
    let first = at(reviewer(&files(), |_| {}).await).await;
    let agent = ScriptedAgent::new(Vec::new()).with_stop(AgentStop::Failed("asked".to_string()));
    let again = at(agent).await;
    assert!(again.failed.is_empty(), "{:?}", again.failed);
    assert_eq!(again.findings, first.findings);
    assert_eq!(again.findings.len(), 7);
    assert!(dir.path().join("finder_app-database.jsonl").exists());
}

#[tokio::test]
async fn the_sheet_asks_and_says_when_the_live_types_lack_the_name_too() {
    let both = compared(&files()).await;
    let mut differences = done(&both).differences.clone();
    let code = RepoCode::of_run([(SHOP.to_string(), files())]);
    let schema_files = review::schema_files(&both.repos, &code);
    let all: Vec<usize> = (0..differences.len()).collect();
    let of =
        |differences: &[Difference]| Sheet::about(&all, differences, &code, &schema_files, &[]);
    let sheet = of(&differences).text;
    for words in [
        "- 1-shop/supabase/migrations/*.sql",
        "Does `orders` have the column `sent_at` that this query names?",
        "Does the database have the table or view `invoices`?",
        "Does the function `close_day` have the argument `p_sum` that this call gives?",
        "1-shop/supabase/migrations/20260201000000_change.sql, lines 1 to 1",
        "Search the schema files for it: no place is known.",
    ] {
        assert!(sheet.contains(words), "{words}: {sheet}");
    }
    // What code read is not said, so that the reviewer reads for itself.
    for words in ["renamed", "No schema file", "live database"] {
        assert!(!sheet.contains(words), "{words}: {sheet}");
    }
    differences[0].not_in_types = true;
    assert!(of(&differences)
        .text
        .contains("from the live database do not have the name either."));
}

#[tokio::test]
async fn the_notes_count_what_the_reviewer_confirmed_and_left_open() {
    let agent = reviewer(&files(), |all| all[0]["answer"] = json!("cannot_tell")).await;
    let after = run(files(), agent, Vec::new()).await;
    let (_, lines) = noted(&after);
    assert!(
        lines[0].contains(
            "7 differences, 6 confirmed by a reviewer (0 of them only in the spelling of a name, \
             held for a decision) and 1 not confirmed"
        ),
        "{lines:?}"
    );
    assert!(lines
        .iter()
        .all(|l| !l.contains("not checked by a reviewer")));
}
