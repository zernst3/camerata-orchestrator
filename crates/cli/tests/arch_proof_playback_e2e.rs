//! The proof apps played through the whole inspection with saved finder answers (#1663): the
//! apps are built into git repositories, inspected as one client with no model (the finder
//! answers from `fixtures/arch-proof/answers`, every other model call is a stand-in), up to the
//! client package and its release gate, and `camerata arch-proof compare` reads the run against
//! the key. Every planted case is found and nothing is wrongly reported, and no text of a key
//! reaches any model call.
//!
//! A planted case rated high has no reviewer decision on the command line, so the gate holds the
//! run for decisions, as it holds a real run: the test checks that this is the gate's only
//! refusal (every other check of the client package passed) and compares the saved run, which
//! is what the real runs are compared from.
#![allow(clippy::unwrap_used)]

mod arch_proof_kit;
mod rehearsal;

use std::path::Path;
use std::time::Duration;

use camerata::arch_proof::build::built_commits;
use camerata::arch_proof::cli::{compare, compare_built};
use camerata::arch_proof::key::load_keys;
use camerata::arch_proof::{apps_root, fixtures_root, keys_root, DEFAULT_SLACK};

/// Every piece of the keys' own text that a model call must never see: case ids and notes.
fn key_only_texts() -> Vec<String> {
    let mut texts = Vec::new();
    for path in std::fs::read_dir(keys_root()).unwrap().flatten() {
        let raw: toml::Value =
            toml::from_str(&std::fs::read_to_string(path.path()).unwrap()).unwrap();
        for case in raw["case"].as_array().unwrap() {
            texts.push(case["id"].as_str().unwrap().to_string());
            texts.push(case["note"].as_str().unwrap().to_string());
        }
    }
    texts
}

async fn corpus() -> camerata_rules::RuleSet {
    camerata_rules::load_corpus(Path::new(camerata_rules::DEFAULT_CORPUS_PATH))
        .await
        .unwrap()
}

fn play_and_compare(app: &'static str, twin: &'static str) {
    rehearsal::on_a_big_stack(async move {
        if !rehearsal::typst_available(app) {
            return;
        }
        let state = tempfile::tempdir().unwrap();
        let _guards = rehearsal::zero_token_env(state.path());
        let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);

        let answers = arch_proof_kit::load_answers(&fixtures_root().join("answers"));
        let answers: Vec<_> = answers.into_iter().filter(|a| a.app == app).collect();
        assert!(!answers.is_empty(), "{app} has saved answers");
        let played = arch_proof_kit::play(&apps_root(), app, twin, answers).await;
        if let Some(outcome) = &played.outcome {
            assert!(
                outcome.incomplete_reasons.is_empty(),
                "the inspection finished: {:?}",
                outcome.incomplete_reasons
            );
        }
        if let Some(held) = &played.held {
            assert!(held.contains("reviewer decision"), "{held}");
        }
        let mut forms = vec![played.run.clone()];
        forms.extend(played.export.clone());

        // One run judged at a bar of one: every planted case found, nothing wrongly reported.
        let keys = load_keys(&keys_root(), &apps_root()).unwrap();
        let key = keys.iter().find(|k| k.app == app).unwrap();
        let corpus = corpus().await;
        // The commits this checkout's apps build to: the saved run read exactly these, so the
        // compare the command line makes holds.
        let built = built_commits(&apps_root()).await.unwrap();
        // Each form the run left (its saved run, and its package when the gate let it out) is
        // compared on its own: together they are one run, which the compare refuses.
        if forms.len() > 1 {
            let refused = compare(
                &forms,
                &keys_root(),
                &apps_root(),
                &corpus,
                1,
                DEFAULT_SLACK,
            )
            .map(|c| c.text)
            .unwrap_err()
            .to_string();
            assert!(refused.contains("is run-1 again"), "{refused}");
        }
        for form in &forms {
            let compared = compare_built(
                std::slice::from_ref(form),
                &keys_root(),
                &apps_root(),
                &corpus,
                1,
                DEFAULT_SLACK,
                &built,
            )
            .unwrap();
            let verdicts = &compared.json["rules"];
            for rule in &key.rules {
                assert_eq!(
                    verdicts[&rule.id]["verdict"], "passes",
                    "{}: {}\n{}",
                    rule.id, verdicts[&rule.id], compared.text
                );
            }
            assert!(compared.all_pass, "{}", compared.text);
            assert_eq!(
                compared.json["passing"].as_u64(),
                Some(key.rules.len() as u64),
                "{}",
                compared.text
            );
            eprintln!("{}", compared.text);
            for never in [
                "wrongly reported",
                "did not inspect",
                "not proven",
                "not assessed",
            ] {
                assert!(!compared.text.contains(never), "{never}: {}", compared.text);
            }
        }

        // No text of a key went to any model call: not the finder, not a stand-in, not a batch.
        let mut sent: Vec<String> = played.seen.bodies.lock().unwrap().clone();
        sent.extend(played.batch_prompts.iter().cloned());
        assert!(!sent.is_empty(), "the model calls were recorded");
        for text in key_only_texts() {
            for body in &sent {
                assert!(
                    !body.contains(&text),
                    "a model call was sent key text `{text}`"
                );
            }
        }
    });
}

#[test]
#[serial_test::serial(process_env)]
fn the_shop_played_back_finds_every_planted_case_and_no_wrong_report() {
    play_and_compare("acme-arch-shop", "acme-arch-shop-right");
}
