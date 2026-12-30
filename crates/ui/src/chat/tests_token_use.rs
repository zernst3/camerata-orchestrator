//! What one question of the chat sends and what that costs: the whole path, from the turn over the
//! real server route to the request a model would get. The figures are in
//! `docs/design/2026-12-28_chat-token-use.md`.

use super::*;

mod cost;
mod guards;
pub(super) mod rig_tests;
use cost::*;
use rig_tests::{self as rig, *};

fn router_of(sent: &[Sent]) -> &Sent {
    sent.iter().find(|s| s.is_router()).expect("a router call")
}

fn answer_of(sent: &[Sent]) -> &Sent {
    sent.iter().find(|s| s.is_answer()).expect("an answer")
}

/// The ten questions a reviewer asks, in one chat about one row. Each time the router picks what
/// it picked before the change, the answer gets every piece it got before and the whole row, and
/// from the second question on the two requests cost less than a third of what they did.
/// `--nocapture` prints the table.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn ten_questions_get_the_pieces_they_got_and_cost_under_a_third() {
    let rig = Rig::api().await;
    let ctx = rig.context();
    let row = finding_text_of(&ctx);
    let mut history = Vec::new();
    let mut cache = Cache::default();
    println!("| Question | Router before | Router now | Answer before | Answer now | Summary |");
    for (i, q) in QUESTIONS.into_iter().enumerate() {
        let (old_router, old_answer, old) = before(&ctx, q);
        let sent = rig.ask(&ctx, q, &mut history).await;
        let (router, answer) = (router_of(&sent), answer_of(&sent));
        assert_eq!(
            scripted_pick(&router.text()),
            scripted_pick(&old_router.text()),
            "{q}: the router is shown the same directory"
        );
        let now = pieces_in(answer);
        for id in &old.included {
            assert!(now.contains(id), "{q}: {id} is missing from {now:?}");
        }
        assert!(answer.text().contains(&row), "{q}: the row is sent whole");
        assert_each_piece_once(answer);

        let mut none = Cache::default();
        let was = (none.price(&old_router), none.price(&old_answer));
        let is = (cache.price(router), cache.price(answer));
        let summary = sent.iter().find(|s| s.is_summary()).expect("a summary");
        println!(
            "| {q} | ${:.5} | ${:.5} | ${:.5} | ${:.5} | ${:.5} | {} {}",
            was.0,
            is.0,
            was.1,
            is.1,
            none.price(summary),
            old_answer.text().len(),
            answer.text().len(),
        );
        if i > 0 {
            assert!(
                (is.0 + is.1) * 3.0 < was.0 + was.1,
                "{q}: {is:?} against {was:?}"
            );
        }
    }
}

/// No piece stands twice in a request.
fn assert_each_piece_once(sent: &Sent) {
    let all = pieces_in(sent);
    let each: std::collections::HashSet<&String> = all.iter().collect();
    assert_eq!(all.len(), each.len(), "a piece is sent twice: {all:?}");
}

pub(super) fn finding_text_of(ctx: &ChatContext) -> String {
    ctx.registry()
        .fetch(&[FOCUSED_FINDING_PIECE.to_string()], true)
        .pieces()[0]
        .text()
        .to_string()
}

/// Two questions in a row start with the same marked text, byte for byte: the router's up to the
/// question, the answer's up to the end of the row with its pieces.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn two_questions_in_a_row_share_the_cached_block() {
    let rig = Rig::api().await;
    let ctx = rig.context();
    let mut history = Vec::new();
    let first = rig.ask(&ctx, QUESTIONS[0], &mut history).await;
    let second = rig.ask(&ctx, QUESTIONS[4], &mut history).await;
    for (a, b) in [
        (router_of(&first), router_of(&second)),
        (answer_of(&first), answer_of(&second)),
    ] {
        assert!(!a.cached_prefix().is_empty(), "nothing is marked: {a:?}");
        assert_eq!(a.cached_prefix(), b.cached_prefix());
        assert!(!a.cached_prefix().contains(QUESTIONS[0]));
        assert!(!b.blocks.last().unwrap().marked, "the question is not kept");
        assert!(b.text().contains(QUESTIONS[4]));
    }
    assert!(router_of(&first).cached_prefix().contains("DIRECTORY (id"));
    assert!(answer_of(&first)
        .cached_prefix()
        .contains(&finding_text_of(&ctx)));
    // The summary is asked once, so nothing of it is written.
    let summary = first.iter().find(|s| s.is_summary()).unwrap();
    assert!(summary.blocks.iter().all(|b| !b.marked), "{summary:?}");
}

/// The answering model gets the names of the sources, not the directory, and a name is enough
/// to ask for one more piece.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_answer_gets_names_only_and_can_still_fetch_by_name() {
    use camerata_ui_core::chat_router::{estimate_tokens, ANSWER_DIRECTORY_TOKENS};
    let rig = Rig::api().await;
    let ctx = rig.context();
    let directory = ctx.registry().directory_for_budget(true, BUDGET);
    let names = ctx.registry().names_directory(true);
    assert!(estimate_tokens(&names) <= ANSWER_DIRECTORY_TOKENS);
    rig.script.answers(&["[[fetch: user-guide]]", "Done."]);
    let mut history = Vec::new();
    let sent = rig
        .ask(&ctx, "Where do I change the severity?", &mut history)
        .await;
    let answers: Vec<&Sent> = sent.iter().filter(|s| s.is_answer()).collect();
    assert_eq!(answers.len(), 2, "the answer and one follow-up");
    for a in &answers {
        assert!(!a.text().contains(&directory));
        assert!(a.text().contains(&names));
    }
    let (had, got) = (pieces_in(answers[0]), pieces_in(answers[1]));
    let new: Vec<&String> = got.iter().filter(|id| !had.contains(id)).collect();
    assert!(
        !new.is_empty() && new.len() <= 3 && new.iter().all(|id| id.starts_with("user-guide:")),
        "{new:?}"
    );
    // The follow-up builds on the first answer's context instead of paying for it twice.
    assert_eq!(answers[0].cached_prefix(), answers[1].cached_prefix());
}

/// Another inspection or another project is another text: nothing of the old one is reused.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_changed_inspection_or_project_changes_the_cached_block() {
    let rig = Rig::api().await;
    let ctx = rig.context();
    let first = rig.ask(&ctx, QUESTIONS[0], &mut Vec::new()).await;
    let mut rescanned = ctx.clone();
    rescanned.scan = rescanned
        .scan
        .map(|s| format!("{s}- SEC-NO-RAW-SQL-CONCAT-1 high src/new.rs:1 A new row\n"));
    let mut renamed = ctx.clone();
    if let Some(p) = renamed.project.as_mut() {
        p.name = "Other Portal".into();
    }
    for (what, changed) in [("inspection", rescanned), ("project", renamed)] {
        let sent = rig.ask(&changed, QUESTIONS[0], &mut Vec::new()).await;
        assert_ne!(
            router_of(&first).cached_prefix(),
            router_of(&sent).cached_prefix(),
            "{what}"
        );
        assert_ne!(
            answer_of(&first).cached_prefix(),
            answer_of(&sent).cached_prefix(),
            "{what}"
        );
    }
}

/// The row as it is now is what is sent, never the one an earlier answer was given.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_row_that_changed_is_sent_as_it_is_now() {
    let rig = Rig::api().await;
    let mut ctx = rig.context();
    let mut history = Vec::new();
    rig.ask(&ctx, QUESTIONS[0], &mut history).await;
    if let Some(f) = ctx.finding.as_mut() {
        f.severity = "low".into();
    }
    let sent = rig.ask(&ctx, QUESTIONS[2], &mut history).await;
    let text = answer_of(&sent).text();
    assert!(text.contains("Severity: low"));
    assert!(!text.contains("Severity: high"));
}

/// On the subscription every call is a new session of the `claude` program. The system prompt is
/// the one block it marks that can repeat, so the directory, and the row with its pieces, are the
/// whole of it, and what changes is in the prompt. The same ten questions, with the same pieces
/// picked, cost less than a third from the second on.
#[cfg(unix)]
#[tokio::test]
#[serial_test::serial(process_env)]
async fn on_the_command_line_the_system_prompt_is_the_block_that_repeats() {
    let rig = CliRig::start().await;
    let ctx = rig.context();
    let row = finding_text_of(&ctx);
    let mut history = Vec::new();
    let mut cache = CliCache::default();
    let mut earlier: Vec<CliCall> = Vec::new();
    println!("| Question | Router before | Router now | Answer before | Answer now | Summary |");
    for (i, q) in QUESTIONS.into_iter().enumerate() {
        let (old_router, old_answer, _) = before(&ctx, q);
        rig.pick(&scripted_pick(&old_router.text()));
        ask_turn(&ctx, q, &mut history).await;
        let calls = rig.calls().split_off(i * 3);
        assert_eq!(calls.len(), 3, "router, answer and summary");
        let (router, answer, summary) = (&calls[0], &calls[1], &calls[2]);
        for call in [router, answer] {
            assert!(!call.system.contains(q));
            assert!(call.prompt.contains(q));
        }
        assert!(answer.system.contains(&row), "{q}: the row is sent whole");
        assert_eq!(router.cache, "off= ttl=5m");
        assert_eq!(summary.cache, "off=1 ttl=", "nobody reads it again");
        if i == 1 {
            assert_eq!(router.system, earlier[0].system);
            assert_eq!(answer.system, earlier[1].system);
        }
        // The old requests changed from the first block on, so all of each was written, for an
        // hour.
        let old = |sent: &Sent| {
            let call = CliCall {
                system: sent.text(),
                prompt: String::new(),
                cache: String::new(),
            };
            CliCache::default().price(&sent.model, &call)
        };
        let was = (old(&old_router), old(&old_answer));
        let is = (
            cache.price(ROUTER_MODEL, router),
            cache.price(ANSWER_MODEL, answer),
        );
        println!(
            "| {q} | ${:.5} | ${:.5} | ${:.5} | ${:.5} | ${:.5} | {} {}",
            was.0,
            is.0,
            was.1,
            is.1,
            cache.price(ROUTER_MODEL, summary),
            answer.cache,
            answer.prompt.len(),
        );
        if i > 0 {
            assert!(
                (is.0 + is.1) * 3.0 < was.0 + was.1,
                "{q}: {is:?} against {was:?}"
            );
        }
        earlier = calls;
    }
}
