//! What the comparison found is never lost, whatever comes of the second look (#1776).

use camerata_api_types::app_database::{What, Why};

use super::*;

/// A reviewer whose answer to the question about the query that names `name` is changed.
async fn about(
    files: &[(String, String)],
    name: &str,
    change: impl Fn(&mut Value),
) -> ScriptedAgent {
    let names = |answer: &Value| answer["query"].to_string().contains(&format!("{name:?}"));
    reviewer(files, |all| {
        let one = all.iter_mut().find(|answer| names(answer));
        change(one.expect("a question about the name"));
    })
    .await
}

/// A later migration takes the name away, and the reviewer looks at the first one only.
#[tokio::test]
async fn what_the_files_take_away_keeps_its_row_when_the_reviewer_disagrees() {
    for (line, name, first_line, says) in [
        (4, "note", 5, "The schema files take it away."),
        (
            3,
            "sent_at",
            4,
            "The schema files give it the name `shipped_at`.",
        ),
    ] {
        let all = files();
        let agent = about(&all, name, |a| {
            a["answer"] = json!("agree");
            a["severity"] = json!("critical");
            a["schema"] = schema(FIRST, first_line, first_line);
            a["why"] = json!("the first migration makes it");
        });
        let after = run(all.clone(), agent.await, Vec::new()).await;
        assert_eq!(after.findings.len(), 7, "{name}: {:?}", reasons_of(&after));
        let row = after.findings.iter().find(|f| f.line == line).unwrap();
        assert!(row.needs_review, "{name}: a person decides");
        assert_eq!(row.severity, "medium");
        assert_eq!(row.compared_with.as_ref().unwrap().path, SECOND);
        let reviewer = format!(
            "The reviewer reads it the other way and names `{FIRST}`, line {first_line}: the first \
             migration makes it"
        );
        for words in [says, SECOND, &reviewer, "The live database may differ"] {
            assert!(row.detail.contains(words), "{words}: {}", row.detail);
        }
        assert_eq!(reasons_of(&after), Vec::<&str>::new());
        let (_, lines) = noted(&after);
        for words in [
            "7 differences, 6 confirmed by a reviewer",
            "1 that the files prove and the reviewer reads the other way and 0 not confirmed",
        ] {
            assert!(lines[0].contains(words), "{words}: {lines:?}");
        }
    }
}

/// Two queries for one dropped column stay one problem, with what the reviewer said.
#[tokio::test]
async fn a_disagreement_about_one_of_two_places_is_not_lost() {
    let twice = changed(APP, "select('colour')", "select('note')");
    let agent = reviewer(&twice, |all| {
        let note = |a: &&mut Value| a["query"]["names"] == json!(["id", "note"]);
        let second = all.iter_mut().filter(note).nth(1).unwrap();
        second["answer"] = json!("agree");
        second["schema"] = schema(FIRST, 5, 5);
        second["why"] = json!("it is made here");
    });
    let after = run(twice.clone(), agent.await, Vec::new()).await;
    let row = |line| after.findings.iter().find(|f| f.line == line).unwrap();
    assert!(!row(4).needs_review);
    assert!(row(5).needs_review && row(5).detail.contains("it is made here"));
}

/// Every way to stay open keeps the kind, the reason and the place in the schema.
#[tokio::test]
async fn a_difference_that_nobody_confirms_says_what_differs_and_where() {
    type Change = fn(&mut Value);
    let cases: [(&str, Change, &str); 3] = [
        (
            "gate",
            |a| a["answer"] = json!("cannot_tell"),
            "the reviewer could not tell from the code: the schema files show it",
        ),
        (
            "none",
            |a| a["why"] = json!(" "),
            "the reviewer gave no answer that can be used",
        ),
        (
            "place",
            |a| a["schema"]["path"] = json!("1-shop/supabase/other.sql"),
            "the reviewer did not say what it read",
        ),
    ];
    for (said, change, why) in cases {
        let agent = about(&files(), "note", change).await;
        let after = run(files(), agent, Vec::new()).await;
        let done = done(&after.both);
        assert_eq!(done.not_compared, [], "{said}: both sides were compared");
        assert_eq!(done.compared, done.queries, "{said}");
        let look = done.second_look.as_ref().unwrap();
        let [one] = &look.not_confirmed[..] else {
            panic!("{said}: {look:?}");
        };
        let d = &one.difference;
        assert_eq!((d.what, &d.why), (What::Column, &Why::Removed), "{said}");
        let there = d.schema.as_ref().unwrap();
        assert_eq!((there.place.path.as_str(), there.place.line), (SECOND, 2));
        let (report, lines) = noted(&after);
        let line = format!(
            "App and database, differs, not confirmed: acme/shop src/orders.ts line 4: the column \
             `note` of `orders` was removed (acme/shop {SECOND} line 2): {why}"
        );
        let there = lines.iter().any(|l| l.starts_with(&line));
        assert!(there, "{said}: {line}\n{lines:#?}");
        let entry = report.ledger.rule_in_repo(RULE, SHOP).unwrap();
        assert_eq!(
            entry.app_server_open.as_deref(),
            Some("1 difference between the app and its database is not confirmed"),
            "{said}"
        );
    }
}

#[tokio::test]
async fn a_failed_call_says_so_and_keeps_every_difference() {
    let cut = AgentStop::Failed("cut off".to_string());
    let failing = reviewer(&files(), |_| {}).await.with_stop(cut);
    let after = run(files(), failing, Vec::new()).await;
    assert_eq!(done(&after.both).not_compared, []);
    assert_eq!(
        reasons_of(&after),
        ["the check of this difference failed"; 7]
    );
    let (_, lines) = noted(&after);
    let said = lines.iter().filter(|l| l.contains("not confirmed: acme"));
    assert_eq!(said.count(), 7, "{lines:#?}");
}

/// Both measures count what the comparison found, before anybody looked.
#[tokio::test]
async fn the_two_measures_do_not_contradict_each_other() {
    let cut = AgentStop::Failed("cut off".to_string());
    let failing = reviewer(&files(), |_| {}).await.with_stop(cut);
    let after = run(files(), failing, Vec::new()).await;
    let (_, lines) = noted(&after);
    let line = lines.iter().find(|l| l.contains("tables used")).unwrap();
    assert_eq!(
        line.matches("described, 7 differences").count(),
        2,
        "{line}"
    );
}

/// The limit that stops one call stops the ones after it, and that is one failed part.
#[tokio::test]
async fn a_reached_limit_is_said_once() {
    let mut many = files();
    for n in 0..50 {
        let query = format!("export const more{n} = () => db.from('orders').select('more{n}');\n");
        many[0].1.push_str(&query);
    }
    let controls = crate::cost_cap::RunControls {
        max_cost_usd: Some(1.0),
        ..crate::cost_cap::RunControls::default()
    };
    let agent = ScriptedAgent::new(Vec::new());
    let after = run_with(many, agent, Vec::new(), controls, true, 2.0).await;
    assert_eq!(after.failed.len(), 1, "{:?}", after.failed);
    assert_eq!(after.failed[0].class, FailureClass::SpendLimit);
    assert_eq!(
        reasons_of(&after),
        ["the check of this difference did not run"; 57]
    );
}
