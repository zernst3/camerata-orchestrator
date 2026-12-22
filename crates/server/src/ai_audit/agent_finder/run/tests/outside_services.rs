//! The rules for calls to other services (#1668), one file for each rule so that a rule can be
//! taken out on its own.
//!
//! They use the frame of `more_than_one_server`, and what is proven is the same: the rule is on by
//! default, the finder is sent the words that settle each case and its answer becomes one problem
//! under one rule. No model is called, so how well a real model judges the samples is NOT proven
//! here (that is the test apps' job, #1663).

use camerata_rules::RuleKind;

use super::data_kept_together::{
    answer_problem, armed_by_default, block_of, review, rules_named, shipped, Files,
};
use super::more_than_one_server::Spec;
use super::*;
use crate::ai_audit::agent_finder::checklist;

/// The smoke test of the story: a checkout that calls a payment service with no time limit and
/// saves the order afterwards. Both faults stand at the same call, and each has its own row.
#[tokio::test]
async fn a_checkout_with_both_faults_at_one_call_gives_two_rows() {
    let text = "import axios from \"axios\";\nimport { orders } from \"./orders\";\n\nexport async function checkout(cart: string, card: string) {\n  const { data } = await axios.post(\"https://pay.example.com/v1/charges\", { cart, card });\n  return orders.save({ cart, payment: data.id });\n}\n";
    let files: Files = vec![("src/checkout.ts".to_string(), text.to_string())];
    let code = text.lines().nth(4).unwrap().trim();
    let limit = "ARCH-OUTBOUND-TIMEOUT-1";
    let effect = "ARCH-EXTERNAL-EFFECT-RECORDED-1";
    let corpus = shipped().await;
    let mut second = answer_problem(effect);
    second["problems"] = json!([2]);
    let (rows, _, _, failed, _, _) = review(
        &corpus,
        &rules_named(&corpus, &[limit, effect]),
        &files,
        vec![
            problem(1, "src/checkout.ts", 5, "medium", code),
            problem(2, "src/checkout.ts", 5, "high", code),
        ],
        vec![
            json!({"n": 1, "rule": limit}),
            json!({"n": 2, "rule": effect}),
        ],
        vec![answer_problem(limit), second],
    )
    .await;
    assert!(failed.is_empty(), "{failed:?}");
    let ids: Vec<&str> = rows.iter().map(|r| r.rule_id.as_str()).collect();
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert!(ids.contains(&limit) && ids.contains(&effect), "{ids:?}");
}

/// The eleven rules of #1664, #1667 and #1668 are sent with every part of every repository. This
/// holds their length together, and `--nocapture` shows their share of the whole list.
#[tokio::test]
async fn the_eleven_rules_together_stay_short_enough_to_send_with_every_part() {
    const ELEVEN: [&str; 11] = [
        "ARCH-MULTI-WRITE-ATOMIC-1",
        "ARCH-ATOMIC-UPDATE-1",
        "ARCH-STATUS-TRANSITION-1",
        "ARCH-INSTANCE-STATE-1",
        "ARCH-DB-CONNECTION-REUSE-1",
        "ARCH-JOB-SAFE-RERUN-1",
        "ARCH-MESSAGE-BOTH-ENDS-1",
        "ARCH-OUTBOUND-TIMEOUT-1",
        "ARCH-RETRY-BOUNDED-1",
        "ARCH-EXTERNAL-EFFECT-RECORDED-1",
        "ARCH-OPTIONAL-SERVICE-FAILURE-1",
    ];
    let corpus = shipped().await;
    let node = r#"{"dependencies": {"next": "16.0.0", "react": "19.0.0", "pg": "8.0.0"}}"#;
    let apps: [(&str, Files); 2] = [
        (
            "Next.js",
            vec![
                ("package.json".into(), node.into()),
                ("app/page.tsx".into(), "export {};\n".into()),
            ],
        ),
        (
            "FastAPI",
            vec![
                ("requirements.txt".into(), "fastapi\nsqlalchemy\n".into()),
                ("app/main.py".into(), "import fastapi\n".into()),
            ],
        ),
    ];
    for (name, files) in apps {
        let armed = armed_by_default(&corpus, &files);
        let list = checklist::build(&armed, &corpus, &files, true);
        let ours: usize = ELEVEN.iter().map(|r| block_of(&list, r).len()).sum();
        let whole = list.render().len();
        println!(
            "{name}: the eleven {ours} of {whole} characters, {} rules",
            armed.len()
        );
        assert!(ours <= 26_000, "{name}: {ours} characters");
    }
}

mod call_limits;
mod call_retries;
mod effects_recorded;
mod optional_services;
