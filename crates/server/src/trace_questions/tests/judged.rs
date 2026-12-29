//! What an answer has to show before anything is taken from it.

use serde_json::json;

use super::super::answers::{By, Hop};
use super::super::suppliers::{Suppliers, Unread};
use super::support::*;
use crate::two_ends::RepoCode;

const FILES: Files<'_> = &[(JOB, JOB_CODE), ("web/finish.ts", SAFE_CODE)];

async fn stays_open(answer: serde_json::Value, why: &str) {
    let after = run(FILES, vec![open_row()], says(&[answer])).await;
    assert_eq!(after.findings, [open_row()], "{:?}", after.lines);
    assert!(after.discarded.is_empty());
    assert!(after.failed.is_empty(), "{:?}", after.failed);
    assert!(after.open().contains(why), "{} has no {why}", after.open());
}

#[tokio::test]
async fn an_answer_that_does_not_hold_changes_nothing() {
    let ours = || safe("1-shop/web/finish.ts");
    let invented = supplier("1-shop/web/finish.ts", 3, "path: 'fixed.txt'", "app");
    stays_open(no_fault(&[invented]), "does not stand there").await;
    let elsewhere = supplier("1-shop/web/gone.ts", 3, "path: row.path", "app");
    stays_open(no_fault(&[elsewhere]), "no such file").await;
    let outside = supplier("../secrets.ts", 3, "path: row.path", "app");
    stays_open(no_fault(&[outside]), "no such file").await;
    let far = supplier("1-shop/web/finish.ts", 40, "path: row.path", "app");
    stays_open(no_fault(&[far]), "does not stand there").await;
    let short = supplier("1-shop/web/finish.ts", 3, "}", "app");
    stays_open(no_fault(&[short]), "too short").await;
    for other in ["yes", "unknown"] {
        let answer = with(no_fault(&[ours()]), "others_can_send", json!(other));
        stays_open(answer, "others_can_send").await;
    }
    let mut unsaid = no_fault(&[ours()]);
    unsaid.as_object_mut().unwrap().remove("others_can_send");
    stays_open(unsaid, "others_can_send").await;
    let answer = with(no_fault(&[ours()]), "why", json!(" "));
    stays_open(answer, "`why` is missing").await;
    let answer = with(no_fault(&[ours()]), "reached_by", json!([]));
    stays_open(answer, "reached_by").await;
    let other = json!([{ "kind": "a pipe", "name": "file/uploaded" }]);
    let answer = with(no_fault(&[ours()]), "reached_by", other);
    stays_open(answer, "does not have the name the answer followed").await;
    // Another event, of which every sender is named, is not the one of this row.
    let other = json!([{ "kind": "function", "name": "find" }]);
    let find = supplier("1-shop/web/finish.ts", 2, "db.files.find(id)", "app");
    let answer = with(no_fault(&[find]), "reached_by", other);
    stays_open(answer, "does not have the name the answer followed").await;
    stays_open(fault(&[], "high"), "at least one place").await;
    stays_open(fault(&[ours()], "terrible"), "needs a `severity`").await;
}

#[tokio::test]
async fn a_check_needs_results_that_differ_and_one_as_severe_as_the_rating() {
    let mut one = cannot_tell(&[], "high");
    one["to_check"]["answers"].as_array_mut().unwrap().pop();
    stays_open(one, "two or three results").await;
    let mut same = cannot_tell(&[], "high");
    same["to_check"]["answers"][1]["severity"] = json!("high");
    same["to_check"]["answers"][1]["because"] = json!("so it is");
    stays_open(same, "two or three results").await;
    let mut nowhere = cannot_tell(&[], "high");
    nowhere["to_check"]["where"] = json!("1-shop/src/gone.ts:12");
    stays_open(nowhere, "there is no such file").await;
    // The row is rated medium.
    let lower = cannot_tell(&[], "low");
    let agent = says(std::slice::from_ref(&lower));
    let asked = agent.clone();
    let after = run(FILES, vec![open_row()], agent).await;
    assert_eq!(after.findings, [open_row()], "{:?}", after.lines);
    assert!(asked.messages().join("").contains("is rated medium"));
}

#[test]
fn a_file_that_nobody_was_shown_counts_when_it_may_have_the_name() {
    let code = RepoCode::of_run([(SHOP.to_string(), owned(FILES))]);
    let unread = |shown: &str, text: Option<&str>| Unread {
        shown: shown.to_string(),
        text: text.map(str::to_string),
    };
    let all = vec![
        unread("types.ts", Some("export type Row = {};")),
        unread("bundle.ts", Some("send({ name: 'file/uploaded' })")),
        unread("closed.ts", None),
    ];
    let suppliers = Suppliers::new(&code, all);
    let hop = Hop {
        kind: By::Event,
        name: "file/uploaded".to_string(),
    };
    assert_eq!(suppliers.unread_with(&hop), ["bundle.ts", "closed.ts"]);
}

#[test]
fn a_name_is_found_through_a_constant_and_not_in_comments_or_longer_names() {
    let files: Files<'_> = &[
        ("src/names.ts", "export const UPLOADED = 'file/uploaded';\n"),
        (
            "src/a.ts",
            "import { UPLOADED } from './names';\nqueue.push(UPLOADED, row);\n",
        ),
        (
            "src/keys.ts",
            "export const E = {\n  uploaded: 'file/uploaded',\n};\n",
        ),
        (
            "src/c.ts",
            "const uploaded = 1;\nbus.push(E.uploaded, row);\n",
        ),
        (
            "src/b.ts",
            "// sends file/uploaded\nlog('file/uploaded/again');\n",
        ),
    ];
    let code = RepoCode::of_run([(SHOP.to_string(), owned(files))]);
    let suppliers = Suppliers::new(&code, Vec::new());
    let hop = Hop {
        kind: By::Event,
        name: "file/uploaded".to_string(),
    };
    let found = suppliers.of(&hop).unwrap();
    let found: Vec<_> = found.iter().map(|p| (p.path.as_str(), p.line)).collect();
    assert_eq!(found, [("1-shop/src/a.ts", 2), ("1-shop/src/c.ts", 2)]);
}
