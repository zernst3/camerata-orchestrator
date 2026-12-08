//! Tests for the claim (#492): every line of one due decision is written all or nothing, under an
//! exclusive file lock and after a re-read, so a slot's first line is written at most once. Made-up data
//! only; every time is passed in. No test waits on the clock. The races and the two-process test
//! are in `schedule_history_claim_race_tests.rs`.

use std::path::Path;

use camerata_app_core::inspection_schedule::{LocalTime, RunKind, ScheduleRecord};
use camerata_app_core::schedule_due::{due, Decision, Due, DueFacts, NotDue};
use chrono::{NaiveDate, NaiveDateTime, TimeZone, Utc};

use super::*;

// ── Made-up data ─────────────────────────────────────────────────────────────────────────────

pub(super) fn dt(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(y, mo, d)
        .unwrap()
        .and_hms_opt(h, mi, 0)
        .unwrap()
}

pub(super) fn written() -> HistoryTime {
    HistoryTime::new(Utc.with_ymd_and_hms(2026, 12, 1, 9, 0, 0).unwrap())
}

pub(super) fn month(text: &str) -> Slot {
    Slot::Month(MonthSlot::parse(text).unwrap())
}

pub(super) fn line(slot: &str, event: Event) -> HistoryLine {
    HistoryLine {
        slot: month(slot),
        trigger: Trigger::Monthly,
        at: written(),
        run_id: None,
        event,
        reason: "Made up.".to_string(),
    }
}

pub(super) fn claim_of(slot: &str) -> HistoryLine {
    line(slot, Event::Claimed)
}

pub(super) fn missed_of(slot: &str) -> HistoryLine {
    line(slot, Event::Outcome(Outcome::Missed))
}

fn monthly_on_the_first() -> ScheduleRecord {
    ScheduleRecord {
        kind: RunKind::Monthly,
        day: 1,
        time: LocalTime::new(9, 0).unwrap(),
        release_tag_pattern: None,
        paused: false,
    }
}

fn not_live(_: &RunId) -> RunLiveness {
    RunLiveness::NotLive
}

fn facts() -> DueFacts<'static> {
    DueFacts {
        counting_from: dt(2026, 7, 15, 0, 0),
        reinspection_unreleased: false,
        run_liveness: &not_live,
    }
}

/// The decision for acme-shop at `now`, read from `store`'s file.
async fn decide(store: &ScheduleHistoryStore, now: NaiveDateTime) -> Result<Decision, DueRefused> {
    let read = store.read("acme-shop").await.unwrap();
    let history = read.for_due(store.file_for("acme-shop"));
    due(now, &monthly_on_the_first(), &history, &facts())
}

/// The due decision for acme-shop at `now`, which the test expects to be due.
async fn decide_due(store: &ScheduleHistoryStore, now: NaiveDateTime) -> Due {
    match decide(store, now).await.unwrap() {
        Decision::Due(d) => d,
        other => panic!("expected a due decision at {now}, got {other:?}"),
    }
}

fn store_in(tmp: &tempfile::TempDir) -> ScheduleHistoryStore {
    ScheduleHistoryStore::at(tmp.path().join("camerata").join(DIR_NAME))
}

pub(super) fn text_of(lines: &[HistoryLine]) -> String {
    let mut text = String::new();
    for line in lines {
        text.push_str(&serde_json::to_string(line).unwrap());
        text.push('\n');
    }
    text
}

pub(super) fn write_bytes(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// Each line's slot and event, in file order.
async fn slots_and_events(store: &ScheduleHistoryStore) -> Vec<(String, Event)> {
    store
        .read("acme-shop")
        .await
        .unwrap()
        .lines
        .iter()
        .map(|l| (l.slot.to_string(), l.event))
        .collect()
}

// ── The claim ────────────────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_claim_writes_the_slot_s_first_line_once() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(&tmp);
    let claim = claim_of("2026-12");
    assert_eq!(
        store
            .claim("acme-shop", std::slice::from_ref(&claim))
            .await
            .unwrap(),
        ClaimOutcome::Claimed
    );
    assert_eq!(
        store
            .claim("acme-shop", std::slice::from_ref(&claim))
            .await
            .unwrap(),
        ClaimOutcome::AlreadyClaimed(claim.clone())
    );
    // A Missed record for a claimed slot is refused the same way.
    assert_eq!(
        store
            .claim("acme-shop", &[missed_of("2026-12")])
            .await
            .unwrap(),
        ClaimOutcome::AlreadyClaimed(claim.clone())
    );
    // The latest line is the one reported.
    let running = line("2026-12", Event::Outcome(Outcome::Running));
    store.append("acme-shop", &running).await.unwrap();
    assert_eq!(
        store
            .claim("acme-shop", std::slice::from_ref(&claim))
            .await
            .unwrap(),
        ClaimOutcome::AlreadyClaimed(running.clone())
    );
    let read = store.read("acme-shop").await.unwrap();
    assert!(read.is_clean());
    assert_eq!(read.lines, vec![claim, running]);
}

#[tokio::test]
async fn a_claimed_slot_is_not_due_again_after_a_new_store_on_the_same_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let first = store_in(&tmp);
    let now = dt(2026, 12, 1, 9, 0);
    let d = decide_due(&first, now).await;
    assert_eq!(
        first.claim("acme-shop", &d.lines(written())).await.unwrap(),
        ClaimOutcome::Claimed
    );
    // A restart: a new store on the same folder, nothing kept in memory.
    let second = store_in(&tmp);
    let again = decide(&second, now).await.unwrap();
    assert!(
        matches!(
            again,
            Decision::NotDue(NotDue::AlreadyClaimed { slot, .. }) if Slot::Month(slot) == month("2026-12")
        ),
        "{again:?}"
    );
    // The decision is a catch-up (the schedule began counting in July): its first line's slot
    // is the one reported, and the file keeps the first claim's lines only.
    let lines = d.lines(written());
    assert_eq!(
        second.claim("acme-shop", &lines).await.unwrap(),
        ClaimOutcome::AlreadyClaimed(lines[0].clone())
    );
    assert_eq!(second.read("acme-shop").await.unwrap().lines, lines);
}

#[tokio::test]
async fn missed_months_and_the_catch_up_are_recorded_once_in_one_claim() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(&tmp);
    store
        .claim("acme-shop", &[missed_of("2026-08")])
        .await
        .unwrap();
    let d = decide_due(&store, dt(2026, 11, 20, 12, 0)).await;
    assert_eq!(d.trigger, Trigger::CatchUp);
    assert_eq!(
        store.claim("acme-shop", &d.lines(written())).await.unwrap(),
        ClaimOutcome::Claimed
    );
    // The same decision again finds its first line's slot taken and writes nothing.
    assert_eq!(
        store.claim("acme-shop", &d.lines(written())).await.unwrap(),
        ClaimOutcome::AlreadyClaimed(d.missed_lines(written())[0].clone())
    );
    assert_eq!(
        slots_and_events(&store).await,
        vec![
            ("2026-08".to_string(), Event::Outcome(Outcome::Missed)),
            ("2026-09".to_string(), Event::Outcome(Outcome::Missed)),
            ("2026-10".to_string(), Event::Outcome(Outcome::Missed)),
            ("2026-11".to_string(), Event::Claimed),
        ]
    );
}

#[tokio::test]
async fn a_month_older_than_the_newest_in_the_history_is_superseded() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(&tmp);
    assert_eq!(
        store
            .claim("acme-shop", &[claim_of("2026-12")])
            .await
            .unwrap(),
        ClaimOutcome::Claimed
    );
    let december = MonthSlot::parse("2026-12").unwrap();
    // A stale decision for November, and Missed lines written after their catch-up.
    for late in [claim_of("2026-11"), missed_of("2026-10")] {
        assert_eq!(
            store.claim("acme-shop", &[late]).await.unwrap(),
            ClaimOutcome::Superseded(december)
        );
    }
    // A later month and a release slot are claimed as usual.
    assert_eq!(
        store
            .claim("acme-shop", &[claim_of("2027-01")])
            .await
            .unwrap(),
        ClaimOutcome::Claimed
    );
    let release = HistoryLine {
        slot: Slot::Release(ReleaseTag::new("v1.4.0").unwrap()),
        trigger: Trigger::Release,
        ..claim_of("2026-12")
    };
    assert_eq!(
        store.claim("acme-shop", &[release]).await.unwrap(),
        ClaimOutcome::Claimed
    );
    let slots: Vec<String> = slots_and_events(&store)
        .await
        .into_iter()
        .map(|(slot, _)| slot)
        .collect();
    assert_eq!(slots, vec!["2026-12", "2027-01", "v1.4.0"]);
}

#[tokio::test]
async fn only_a_claim_or_a_missed_record_can_open_a_slot() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(&tmp);
    for o in Outcome::ALL.into_iter().filter(|o| *o != Outcome::Missed) {
        // On its own, and as a line before the claim of a decision: the whole decision is
        // refused before the file is touched.
        for lines in [
            vec![line("2026-12", Event::Outcome(o))],
            vec![line("2026-11", Event::Outcome(o)), claim_of("2026-12")],
        ] {
            let refused = store.claim("acme-shop", &lines).await.unwrap_err();
            assert!(
                matches!(refused, ClaimError::NotAFirstLine(Event::Outcome(got)) if got == o),
                "{refused:?}"
            );
            assert_eq!(
                refused.to_string(),
                format!(
                    "{} cannot be the first line of a slot; only the claim or Missed can.",
                    o.label()
                )
            );
        }
    }
    assert!(!store.file_for("acme-shop").exists(), "nothing was written");
}

// ── One decision, all or nothing ─────────────────────────────────────────────────────────────

/// The round 1 review's interleaving. A decides December due and pauses. B decides the January
/// catch-up with December missed. A claims December. B must then claim nothing: its Missed line
/// for December finds A's claim, so neither that line nor January's claim is written, and only
/// one paid run can start.
#[tokio::test]
async fn a_catch_up_decided_beside_a_december_claim_claims_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(&tmp);
    store
        .claim("acme-shop", &[claim_of("2026-11")])
        .await
        .unwrap();
    store
        .append(
            "acme-shop",
            &line("2026-11", Event::Outcome(Outcome::Released)),
        )
        .await
        .unwrap();

    // A decides December due, and pauses before its claim.
    let a = decide_due(&store, dt(2026, 12, 1, 9, 0)).await;
    assert_eq!(
        (a.slot.to_string(), a.trigger),
        ("2026-12".to_string(), Trigger::Monthly)
    );
    // B reads the same history after January's slot time: one catch-up, December missed.
    let b = decide_due(&store, dt(2027, 1, 1, 9, 0)).await;
    assert_eq!(
        (b.slot.to_string(), b.trigger),
        ("2027-01".to_string(), Trigger::CatchUp)
    );
    assert_eq!(b.missed, vec![MonthSlot::parse("2026-12").unwrap()]);

    // A claims December.
    assert_eq!(
        store.claim("acme-shop", &a.lines(written())).await.unwrap(),
        ClaimOutcome::Claimed
    );
    // B claims nothing.
    assert_eq!(
        store.claim("acme-shop", &b.lines(written())).await.unwrap(),
        ClaimOutcome::AlreadyClaimed(a.claim_line(written()))
    );
    assert_eq!(
        slots_and_events(&store).await,
        vec![
            ("2026-11".to_string(), Event::Claimed),
            ("2026-11".to_string(), Event::Outcome(Outcome::Released)),
            ("2026-12".to_string(), Event::Claimed),
        ],
        "January has no line, so no second run starts"
    );
}

/// The same two decisions the other way round: B's catch-up claims first, then A's December
/// claim finds the Missed line and writes nothing.
#[tokio::test]
async fn a_december_claim_after_the_catch_up_claims_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(&tmp);
    store
        .claim("acme-shop", &[missed_of("2026-11")])
        .await
        .unwrap();
    let a = decide_due(&store, dt(2026, 12, 1, 9, 0)).await;
    let b = decide_due(&store, dt(2027, 1, 1, 9, 0)).await;
    assert_eq!(
        store.claim("acme-shop", &b.lines(written())).await.unwrap(),
        ClaimOutcome::Claimed
    );
    assert_eq!(
        store.claim("acme-shop", &a.lines(written())).await.unwrap(),
        ClaimOutcome::AlreadyClaimed(b.missed_lines(written())[0].clone())
    );
    assert_eq!(
        slots_and_events(&store).await,
        vec![
            ("2026-11".to_string(), Event::Outcome(Outcome::Missed)),
            ("2026-12".to_string(), Event::Outcome(Outcome::Missed)),
            ("2027-01".to_string(), Event::Claimed),
        ]
    );
}

/// Any line of the decision that cannot be written refuses the whole decision, wherever it sits.
/// The first, a middle or the last line may find its slot already claimed; a newer month in the
/// history supersedes them all. The file is left byte for byte as it was.
#[tokio::test]
async fn any_line_already_claimed_or_superseded_refuses_the_whole_decision() {
    let decision = [
        missed_of("2026-09"),
        missed_of("2026-10"),
        missed_of("2026-11"),
        claim_of("2026-12"),
    ];
    let cases: [(&str, HistoryLine, ClaimOutcome); 4] = [
        (
            "the first line's slot",
            claim_of("2026-09"),
            ClaimOutcome::AlreadyClaimed(claim_of("2026-09")),
        ),
        (
            "a middle line's slot",
            claim_of("2026-10"),
            ClaimOutcome::AlreadyClaimed(claim_of("2026-10")),
        ),
        (
            "the claim's slot",
            missed_of("2026-12"),
            ClaimOutcome::AlreadyClaimed(missed_of("2026-12")),
        ),
        (
            "a newer month",
            claim_of("2027-01"),
            ClaimOutcome::Superseded(MonthSlot::parse("2027-01").unwrap()),
        ),
    ];
    for (what, there, expected) in cases {
        let tmp = tempfile::tempdir().unwrap();
        let store = store_in(&tmp);
        let file = store.file_for("acme-shop");
        let before = text_of(&[there]);
        write_bytes(&file, before.as_bytes());
        assert_eq!(
            store.claim("acme-shop", &decision).await.unwrap(),
            expected,
            "{what}"
        );
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            before,
            "{what}: nothing was written"
        );
    }
}

/// A claimed decision's lines are in the file in their order, written together.
#[tokio::test]
async fn a_claimed_decision_writes_every_line_in_its_order() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(&tmp);
    let decision = [
        missed_of("2026-10"),
        missed_of("2026-11"),
        claim_of("2026-12"),
    ];
    assert_eq!(
        store.claim("acme-shop", &decision).await.unwrap(),
        ClaimOutcome::Claimed
    );
    assert_eq!(
        std::fs::read_to_string(store.file_for("acme-shop")).unwrap(),
        text_of(&decision)
    );
}

/// The lines must be one decision in the order `Due::lines` gives: at least one line, each slot
/// once, the months oldest first and the claim last. Anything else is refused before the file is
/// touched.
#[tokio::test]
async fn lines_that_are_not_one_decision_in_write_order_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(&tmp);
    let cases: [(&str, Vec<HistoryLine>); 5] = [
        ("no line", vec![]),
        (
            "a slot twice",
            vec![missed_of("2026-11"), missed_of("2026-11")],
        ),
        (
            "the months newest first",
            vec![
                missed_of("2026-11"),
                missed_of("2026-10"),
                claim_of("2026-12"),
            ],
        ),
        (
            "the claim before a Missed line",
            vec![claim_of("2026-11"), missed_of("2026-12")],
        ),
        ("two claims", vec![claim_of("2026-11"), claim_of("2026-12")]),
    ];
    for (what, lines) in cases {
        let refused = store.claim("acme-shop", &lines).await.unwrap_err();
        assert!(
            matches!(refused, ClaimError::NotInWriteOrder),
            "{what}: {refused:?}"
        );
        assert_eq!(
            refused.to_string(),
            "The lines to claim are not one decision in write order: at least one line, each slot once, the months oldest first and the claim last.",
            "{what}"
        );
    }
    assert!(!store.file_for("acme-shop").exists(), "nothing was written");
}

// ── The plain append ─────────────────────────────────────────────────────────────────────────

/// A line that opens a slot (the claim or Missed) goes only through the claim, under the lock and
/// after the re-read. The plain append refuses it and writes nothing; every other line it writes.
#[tokio::test]
async fn the_plain_append_refuses_the_lines_that_open_a_slot() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(&tmp);
    for opening in [claim_of("2026-12"), missed_of("2026-12")] {
        let refused = store.append("acme-shop", &opening).await.unwrap_err();
        assert!(
            matches!(refused, HistoryError::OpensASlot(event) if event == opening.event),
            "{refused:?}"
        );
        assert_eq!(
            refused.to_string(),
            format!(
                "{} opens a slot, so it is written only through the claim.",
                opening.event.label()
            )
        );
    }
    assert!(!store.file_for("acme-shop").exists(), "nothing was written");
    store
        .claim("acme-shop", &[claim_of("2026-12")])
        .await
        .unwrap();
    store
        .append(
            "acme-shop",
            &line("2026-12", Event::Outcome(Outcome::Running)),
        )
        .await
        .unwrap();
    assert_eq!(store.read("acme-shop").await.unwrap().lines.len(), 2);
}

// ── Unreadable and torn lines ────────────────────────────────────────────────────────────────

#[tokio::test]
async fn an_unreadable_line_refuses_the_decision_and_the_claim() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(&tmp);
    let file = store.file_for("acme-shop");
    let mut bytes = text_of(&[line("2026-10", Event::Outcome(Outcome::Released))]);
    bytes.push_str(
        "{\"slot\":{\"month\":\"2026-11\"},\"trigger\":\"monthly\",\"event\":\"claimd\"}\n",
    );
    bytes.push_str(&text_of(&[missed_of("2026-09")]));
    write_bytes(&file, bytes.as_bytes());

    let refused = decide(&store, dt(2026, 12, 1, 9, 0)).await.unwrap_err();
    let expected = DueRefused::UnreadableHistory(UnreadableHistory {
        file: file.clone(),
        line_number: 2,
    });
    assert_eq!(refused, expected);
    assert_eq!(
        refused.to_string(),
        format!(
            "Not decided: line 2 of the schedule history {} cannot be read. It may have been a claim, so nothing is claimed for this project until that line is fixed.",
            file.display()
        )
    );

    let claim = store
        .claim("acme-shop", &[claim_of("2026-12")])
        .await
        .unwrap_err();
    assert!(
        matches!(&claim, ClaimError::Refused(r) if *r == expected),
        "{claim:?}"
    );
    assert_eq!(claim.to_string(), expected.to_string());
    assert_eq!(
        std::fs::read(&file).unwrap(),
        bytes.as_bytes(),
        "nothing was claimed"
    );
}

/// A claim cut off by a crash started no run. It is no claim when it is the last line, and it
/// stays no claim once a later line is written after it (the round 1 open question, ruled: a line
/// cut off part way is torn wherever it sits). The decisions after it go on.
#[tokio::test]
async fn a_torn_line_is_no_claim_wherever_it_sits() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(&tmp);
    let file = store.file_for("acme-shop");
    // A claim for December cut off by a crash, before any run started.
    let mut bytes = text_of(&[line("2026-11", Event::Outcome(Outcome::Released))]);
    bytes.push_str("{\"slot\":{\"month\":\"2026-12\"},\"trig");
    write_bytes(&file, bytes.as_bytes());

    let read = store.read("acme-shop").await.unwrap();
    assert_eq!(read.torn.len(), 1);
    assert_eq!(read.for_due(file.clone()).unreadable, None);
    let d = decide_due(&store, dt(2026, 12, 1, 9, 0)).await;
    assert_eq!(
        store.claim("acme-shop", &d.lines(written())).await.unwrap(),
        ClaimOutcome::Claimed
    );
    let read = store.read("acme-shop").await.unwrap();
    assert_eq!(read.lines.len(), 2, "the claim is on a line of its own");
    assert_eq!(read.lines[1], d.claim_line(written()));
    // The cut line is now before the last line. It is still torn, never unreadable, so the
    // next decision is made: December is claimed.
    assert_eq!(
        read.torn.iter().map(|t| t.line_number).collect::<Vec<_>>(),
        vec![2]
    );
    assert!(read.unreadable.is_empty(), "{read:?}");
    assert_eq!(read.for_due(file.clone()).unreadable, None);
    let next = decide(&store, dt(2026, 12, 1, 10, 0)).await.unwrap();
    assert!(
        matches!(next, Decision::NotDue(NotDue::AlreadyClaimed { slot, .. }) if Slot::Month(slot) == month("2026-12")),
        "{next:?}"
    );
    // And a claim after it is written too.
    assert_eq!(
        store
            .claim("acme-shop", &[claim_of("2027-01")])
            .await
            .unwrap(),
        ClaimOutcome::Claimed
    );
}
