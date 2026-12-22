//! The rules for calls to other services (#1668), one file for each rule so that a rule can be
//! taken out on its own.
//!
//! They use the frame of `more_than_one_server`, and what is proven is the same: the rule is on by
//! default, the finder is sent the words that settle each case and its answer becomes one problem
//! under one rule. No model is called, so how well a real model judges the samples is NOT proven
//! here (that is the test apps' job, #1663).

use camerata_rules::RuleKind;

use super::data_kept_together::{answer_problem, review, rules_named, shipped, Files};
use super::more_than_one_server::Spec;
use super::*;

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

mod call_limits;
mod call_retries;
mod effects_recorded;
mod optional_services;
