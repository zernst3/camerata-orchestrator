//! Many names that only their spelling sets apart have one cause, so they are one row (#1776).

use super::*;

const CALLS: usize = 10;

/// Ten calls that each read three names in another spelling than the server sends them.
fn many_calls() -> Vec<(String, Vec<(String, String)>)> {
    let web: String = (0..CALLS)
        .map(|n| {
            format!("export const g{n} = () => http.get('/things{n}').then((t) => [t.due_on, t.paid_on, t.sent_on]);\n")
        })
        .collect();
    let api: String = (0..CALLS)
        .map(|n| {
            format!("app.get('/things{n}', (q, res) => res.json({{ dueOn: 1, paidOn: 2, sentOn: 3 }}));\n")
        })
        .collect();
    let mut code = code("");
    more_files(
        &mut code,
        &[("src/things.ts", &web)],
        &[("things.js", &api)],
    );
    code
}

fn listed(web: &mut Vec<Value>, api: &mut Vec<Value>) {
    for n in 0..CALLS {
        let mut call = web[1].clone();
        call["address"] = json!(format!("/things{n}"));
        call["path"] = json!("src/things.ts");
        (call["line"], call["end_line"]) = (json!(n + 1), json!(n + 1));
        call["reads"] = names(&["due_on", "paid_on", "sent_on"]);
        web.push(call);
        let mut route = api[1].clone();
        route["address"] = json!(format!("/things{n}"));
        route["path"] = json!("things.js");
        (route["line"], route["end_line"]) = (json!(n + 1), json!(n + 1));
        route["gives"] = names(&["dueOn", "paidOn", "sentOn"]);
        api.push(route);
    }
}

/// The right answers, with `change` for the ones about the ten calls.
fn answers(change: impl Fn(usize, &mut Value)) -> Vec<Value> {
    let mut all = right_answers();
    for n in 0..CALLS {
        let mut one = all[3].clone();
        one["n"] = json!(5 + n);
        one["severity"] = json!("low");
        one["call"]["address"] = json!(format!("/things{n}"));
        one["call"]["reads"] = names(&["due_on", "paid_on", "sent_on"]);
        let there = &mut one["server"];
        there["path"] = json!("1-api/things.js");
        there["address"] = json!(format!("/things{n}"));
        (there["line"], there["end_line"]) = (json!(n + 1), json!(n + 1));
        there["gives"] = names(&["dueOn", "paidOn", "sentOn"]);
        change(n, &mut one);
        all.push(one);
    }
    all
}

async fn rows(answers: &[Value], known: Vec<Finding>) -> After {
    let mut steps = careful(answers);
    steps.insert(1, read("2-web/src/things.ts"));
    let agent = Arc::new(ScriptedAgent::new(steps));
    let controls = crate::cost_cap::RunControls::default();
    run_over(
        many_calls(),
        agent,
        known,
        listed,
        &[WEB, API],
        controls,
        0.0,
    )
    .await
}

#[tokio::test]
async fn ten_calls_with_three_names_each_are_one_row_that_lists_them() {
    let all = answers(|n, one| {
        if n == 4 {
            one["severity"] = json!("critical");
        }
        if n == 7 {
            one["answer"] = json!("agree");
            let at = json!({ "path": "2-web/src/things.ts", "line": 2 });
            one["spelling"] = json!({ "changed_at": at });
        }
    });
    let after = rows(&all, Vec::new()).await;
    assert!(after.failed.is_empty(), "{:?}", after.failed);
    let done = after.done();
    let look = done.second_look.as_ref().unwrap();
    assert_eq!(
        (look.asked, look.left_open, look.agree.len()),
        (4 + CALLS, 0, 0)
    );
    assert_eq!(done.differences.len(), 4 + CALLS, "each stays in the block");
    assert_eq!(look.already_reported, []);
    assert_eq!(after.findings.len(), 4 + 1);
    let row = after.findings.iter().find(|f| f.needs_review).unwrap();
    assert_eq!((row.path.as_str(), row.line), ("src/things.ts", 1));
    assert_eq!(row.severity, "medium", "the highest, with its doubt");
    assert_eq!(row.compared_with.as_ref().unwrap().path, "things.js");
    for n in 0..CALLS {
        let call = format!(
            "\n- `GET /things{n}` in `src/things.ts`, line {}: `due_on` and `dueOn`, `paid_on` and \
             `paidOn`, `sent_on` and `sentOn` (`things.js`, line {})\n",
            n + 1,
            n + 1
        );
        assert!(row.detail.contains(&call), "{call}: {}", row.detail);
    }
    for words in [
        "in 10 places",
        "as the one that changes it: `src/things.ts` line 2 in acme/web.",
        "Look at one real answer of `GET /things0` in the browser's network view",
    ] {
        assert!(row.detail.contains(words), "{words}: {}", row.detail);
    }
    let fix = row.fix_specific.as_deref().unwrap();
    assert!(fix.starts_with("When the check shows"), "{fix}");
}

/// A row of the review at one of the calls is linked with the one row.
#[tokio::test]
async fn a_reported_row_at_any_of_the_calls_is_linked() {
    let there = known(
        WEB,
        "src/things.ts",
        6,
        "low",
        "The page reads `paid_on` of things.",
    );
    let after = rows(&answers(|_, _| {}), vec![there]).await;
    assert_eq!(after.findings.len(), 1 + 4 + 1);
    let row = after.findings.iter().find(|f| f.needs_review).unwrap();
    assert!(row.detail.contains("See also"), "{}", row.detail);
    let there = &after.findings[0].detail;
    assert!(there.contains("(`src/things.ts`, line 1)"), "{there}");
}
