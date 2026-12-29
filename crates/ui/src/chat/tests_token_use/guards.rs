//! What must hold whatever the router names: no piece twice, no piece of another row, no piece
//! left out while the budget has room for it, and the row whole.

use super::*;
use camerata_ui_core::chat_router::estimate_tokens;

/// The app offers the longer form only for the row the last answer was about.
struct Offers(Mutex<Vec<bool>>);

use std::sync::Mutex;

impl ChatCaller for Offers {
    async fn call(&self, ask: ChatAsk<'_>) -> Result<ChatResp, String> {
        let text = if ask.system.starts_with("You route questions") {
            r#"{"pieces":["ruleset:1"]}"#
        } else {
            self.0.lock().unwrap().push(ask.continued.is_some());
            "It is held for a person."
        };
        Ok(ChatResp {
            text: text.into(),
            ..ChatResp::default()
        })
    }
}

/// The same chat, about the row below.
fn next_row(ctx: &ChatContext) -> ChatContext {
    let mut next = ctx.clone();
    let row = next.finding.as_mut().expect("a row");
    row.line = 190;
    row.site_key = "row-b".into();
    row.focused = row.focused.replace("lines 70 to 230", "lines 110 to 270");
    next
}

fn large_picks(ctx: &ChatContext, count: usize) -> Vec<String> {
    let registry = ctx.registry();
    let pieces = registry.sources().iter().flat_map(|s| s.pieces());
    let large = pieces.filter(|p| p.id().starts_with("technical:") && p.tokens() > 2_500);
    let ids: Vec<String> = large.take(count).map(|p| p.id().to_string()).collect();
    assert_eq!(ids.len(), count, "the reference has that many large pieces");
    ids
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_row_the_router_names_each_time_is_sent_once() {
    let rig = Rig::api().await;
    let ctx = rig.context();
    let row = finding_text_of(&ctx);
    let mut history = Vec::new();
    for picks in [
        &["ruleset:1"][..],
        &[FOCUSED_FINDING_PIECE, "ruleset:1"],
        &[FOCUSED_FINDING_PIECE, "user-guide"],
        &[FOCUSED_FINDING_PIECE],
    ] {
        rig.script.picks(picks);
        let sent = rig.ask(&ctx, QUESTIONS[4], &mut history).await;
        let answer = answer_of(&sent);
        assert_each_piece_once(answer);
        assert_eq!(answer.text().matches(&row).count(), 1, "{picks:?}");
    }
}

/// Nothing picked for row A goes out with row B, and what goes out with row B is kept for the
/// next question about it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_piece_picked_for_one_row_does_not_go_out_with_the_next() {
    let rig = Rig::api().await;
    let a = rig.context();
    let b = next_row(&a);
    let large = large_picks(&a, 3);
    let large: Vec<&str> = large.iter().map(String::as_str).collect();
    let mut history = Vec::new();
    rig.script.picks(&["ruleset:1"]);
    let sent = rig.ask(&a, QUESTIONS[0], &mut history).await;
    assert!(pieces_in(answer_of(&sent)).contains(&"ruleset:1".to_string()));
    rig.script.picks(&large);
    let sent = rig.ask(&b, QUESTIONS[0], &mut history).await;
    let answer = answer_of(&sent);
    let mut expected = vec![FOCUSED_FINDING_PIECE];
    expected.extend(&large);
    assert_eq!(pieces_in(answer), expected);
    assert!(answer.text().contains(&finding_text_of(&b)));
    let last = answer.cached_prefix();
    assert!(large.iter().all(|id| last.contains(&format!("=== {id} "))));
}

#[tokio::test]
async fn the_longer_form_is_offered_for_the_same_row_only() {
    let a = rig::context("", "project-1", false, "api");
    let b = next_row(&a);
    let offers = Offers(Mutex::new(Vec::new()));
    let mut history = Vec::new();
    for ctx in [&a, &a, &b, &b, &a] {
        let (settings, choice) = (RouterSettings::default(), ModelChoice::default());
        let q = QUESTIONS[0];
        let turn = routed_turn(&offers, ctx, &settings, &choice, q, history.clone()).await;
        let entry = |role, sent| ChatHistoryTurn {
            role,
            content: q.to_string(),
            summary: None,
            project: ctx.project_id().map(str::to_string),
            sent,
        };
        history.push(entry("user", SentPieces::default()));
        history.push(entry("assistant", turn.expect("an answer").sent));
    }
    assert_eq!(*offers.0.lock().unwrap(), [false, true, false, true, false]);
}

/// The longer form is offered only when every piece fits whole: a cut or missing piece would be
/// another text than the one the cache holds, and less than the short form gives.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_longer_form_is_not_offered_when_a_piece_does_not_fit() {
    let ctx = Rig::api().await.context();
    let picks = large_picks(&ctx, 12);
    let (sent, new) = picks.split_at(2);
    let offer = |new: &[String]| ctx.continued_prompt(sent, new, QUESTIONS[0], BUDGET);
    assert!(offer(&new[..1]).is_some(), "all of it fits");
    assert!(offer(new).is_none(), "the new pieces do not all fit");
    let many = large_picks(&ctx, 14);
    let offer = ctx.continued_prompt(&many, &[], QUESTIONS[0], BUDGET);
    assert!(offer.is_none(), "the old pieces do not all fit");
}

/// Every piece an answer got before it still gets, also when the directory is listed by group and
/// left the pieces more than half of the budget.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_pieces_have_the_room_they_had_beside_the_directory() {
    let rig = Rig::api().await;
    let mut ctx = rig.context();
    let scan = ctx.scan.as_mut().expect("an inspection");
    for i in 0..2_800 {
        scan.push_str(&format!(
            "- ARCH-THIN-HANDLERS-1 low src/views/page{i}.rs:{i} The handler holds the rule ({i})\n"
        ));
    }
    println!("| Budget | Picked | Kept before | Kept now | Tokens now |");
    for (budget, count) in [
        (60_000, 8),
        (60_000, 10),
        (40_000, 4),
        (24_000, 2),
        (100_000, 20),
    ] {
        let picks = large_picks(&ctx, count);
        let before = answer_before(&ctx, &picks, budget);
        let now = ctx.routed_prompt(&picks, QUESTIONS[0], budget);
        let tokens = estimate_tokens(&now.system);
        println!(
            "| {budget} | {count} | {} | {} | {tokens} |",
            before.included.len() - 1,
            now.included.len() - 1,
        );
        for id in &before.included {
            assert!(now.included.contains(id), "{budget}: {id} is left out");
        }
        assert!(tokens <= budget, "{budget}: {tokens}");
    }
}

/// A row larger than the pieces' room is still sent whole while the budget holds it, and what
/// did not fit beside it is named.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_large_row_is_whole_and_the_pieces_give_way() {
    const SMALL: u64 = 24_000;
    let mut ctx = Rig::api().await.context();
    let row = ctx.finding.as_mut().expect("a row");
    while estimate_tokens(&row.focused) < 16_500 {
        row.focused.push_str("    let more = the_code_goes_on();\n");
    }
    row.focused.push_str("THE-LAST-LINE-OF-THE-ROW");
    let picks = large_picks(&ctx, 2);
    let a = ctx.routed_prompt(&picks, QUESTIONS[0], SMALL);
    assert!(a.cut.is_empty(), "the row is cut");
    assert!(a.system.contains(&finding_text_of(&ctx)));
    assert_eq!(a.dropped, picks);
    assert!(a.system[a.shared_end..].contains(&picks[0]), "and named");
    assert!(estimate_tokens(&a.system) <= SMALL);
}
