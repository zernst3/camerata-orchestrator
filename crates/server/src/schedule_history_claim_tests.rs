//! Tests for the claim (#492): the slot's first line is written under an exclusive file lock,
//! after a re-read, at most once. Made-up data only; every time is passed in. No test waits on
//! the clock: the races meet at a barrier and the assertions are on outcomes.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};

use camerata_app_core::inspection_schedule::{LocalTime, RunKind, ScheduleRecord};
use camerata_app_core::schedule_due::{due, Decision, DueFacts, NotDue};
use chrono::{NaiveDate, NaiveDateTime, TimeZone, Utc};

use super::*;

// ── Made-up data ─────────────────────────────────────────────────────────────────────────────

fn dt(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(y, mo, d)
        .unwrap()
        .and_hms_opt(h, mi, 0)
        .unwrap()
}

fn written() -> HistoryTime {
    HistoryTime::new(Utc.with_ymd_and_hms(2026, 12, 1, 9, 0, 0).unwrap())
}

fn month(text: &str) -> Slot {
    Slot::Month(MonthSlot::parse(text).unwrap())
}

fn line(slot: &str, event: Event) -> HistoryLine {
    HistoryLine {
        slot: month(slot),
        trigger: Trigger::Monthly,
        at: written(),
        run_id: None,
        event,
        reason: "Made up.".to_string(),
    }
}

fn claim_of(slot: &str) -> HistoryLine {
    line(slot, Event::Claimed)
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

fn store_in(tmp: &tempfile::TempDir) -> ScheduleHistoryStore {
    ScheduleHistoryStore::at(tmp.path().join("camerata").join(DIR_NAME))
}

fn text_of(line: &HistoryLine) -> String {
    let mut text = serde_json::to_string(line).unwrap();
    text.push('\n');
    text
}

fn write_bytes(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

// ── The claim ────────────────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_claim_writes_the_slot_s_first_line_once() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(&tmp);
    let claim = claim_of("2026-12");
    assert_eq!(
        store.claim("acme-shop", &claim).await.unwrap(),
        ClaimOutcome::Claimed
    );
    assert_eq!(
        store.claim("acme-shop", &claim).await.unwrap(),
        ClaimOutcome::AlreadyClaimed(claim.clone())
    );
    // A Missed record for a claimed slot is refused the same way.
    assert_eq!(
        store
            .claim(
                "acme-shop",
                &line("2026-12", Event::Outcome(Outcome::Missed))
            )
            .await
            .unwrap(),
        ClaimOutcome::AlreadyClaimed(claim.clone())
    );
    // The latest line is the one reported.
    let running = line("2026-12", Event::Outcome(Outcome::Running));
    store.append("acme-shop", &running).await.unwrap();
    assert_eq!(
        store.claim("acme-shop", &claim).await.unwrap(),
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
    let Decision::Due(d) = decide(&first, now).await.unwrap() else {
        panic!("December is due on an empty history");
    };
    assert_eq!(
        first
            .claim("acme-shop", &d.claim_line(written()))
            .await
            .unwrap(),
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
    assert_eq!(
        second
            .claim("acme-shop", &d.claim_line(written()))
            .await
            .unwrap(),
        ClaimOutcome::AlreadyClaimed(d.claim_line(written()))
    );
    assert_eq!(second.read("acme-shop").await.unwrap().lines.len(), 1);
}

#[tokio::test]
async fn missed_months_and_the_catch_up_are_each_recorded_once() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(&tmp);
    store
        .append(
            "acme-shop",
            &line("2026-08", Event::Outcome(Outcome::Missed)),
        )
        .await
        .unwrap();
    let Decision::Due(d) = decide(&store, dt(2026, 11, 20, 12, 0)).await.unwrap() else {
        panic!("a catch-up is due");
    };
    assert_eq!(d.trigger, Trigger::CatchUp);
    for _ in 0..2 {
        for missed in d.missed_lines(written()) {
            store.claim("acme-shop", &missed).await.unwrap();
        }
        store
            .claim("acme-shop", &d.claim_line(written()))
            .await
            .unwrap();
    }
    let slots: Vec<(String, Event)> = store
        .read("acme-shop")
        .await
        .unwrap()
        .lines
        .iter()
        .map(|l| (l.slot.to_string(), l.event))
        .collect();
    assert_eq!(
        slots,
        vec![
            ("2026-08".to_string(), Event::Outcome(Outcome::Missed)),
            ("2026-09".to_string(), Event::Outcome(Outcome::Missed)),
            ("2026-10".to_string(), Event::Outcome(Outcome::Missed)),
            ("2026-11".to_string(), Event::Claimed),
        ]
    );
}

#[tokio::test]
async fn only_a_claim_or_a_missed_record_can_open_a_slot() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(&tmp);
    for o in Outcome::ALL.into_iter().filter(|o| *o != Outcome::Missed) {
        let refused = store
            .claim("acme-shop", &line("2026-12", Event::Outcome(o)))
            .await
            .unwrap_err();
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
    assert!(!store.file_for("acme-shop").exists(), "nothing was written");
}

// ── Unreadable and torn lines ────────────────────────────────────────────────────────────────

#[tokio::test]
async fn an_unreadable_line_refuses_the_decision_and_the_claim() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(&tmp);
    let file = store.file_for("acme-shop");
    let mut bytes = text_of(&line("2026-10", Event::Outcome(Outcome::Released)));
    bytes.push_str(
        "{\"slot\":{\"month\":\"2026-11\"},\"trigger\":\"monthly\",\"event\":\"claimd\"}\n",
    );
    bytes.push_str(&text_of(&line("2026-09", Event::Outcome(Outcome::Missed))));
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
        .claim("acme-shop", &claim_of("2026-12"))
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

#[tokio::test]
async fn a_torn_last_line_is_no_claim() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(&tmp);
    let file = store.file_for("acme-shop");
    // A claim for December cut off by a crash, before any run started.
    let mut bytes = text_of(&line("2026-11", Event::Outcome(Outcome::Released)));
    bytes.push_str("{\"slot\":{\"month\":\"2026-12\"},\"trig");
    write_bytes(&file, bytes.as_bytes());

    let read = store.read("acme-shop").await.unwrap();
    assert!(read.torn_last_line.is_some());
    assert_eq!(read.for_due(file.clone()).unreadable, None);
    let Decision::Due(d) = decide(&store, dt(2026, 12, 1, 9, 0)).await.unwrap() else {
        panic!("the torn line is no claim, so December is due");
    };
    assert_eq!(
        store
            .claim("acme-shop", &d.claim_line(written()))
            .await
            .unwrap(),
        ClaimOutcome::Claimed
    );
    let read = store.read("acme-shop").await.unwrap();
    assert_eq!(read.lines.len(), 2, "the claim is on a line of its own");
    assert_eq!(read.lines[1], d.claim_line(written()));
    // The cut line is now before the last line, so it reads as unreadable and the next decision
    // refuses until the operator removes it. Raised on the PR: see docs/TECHNICAL.md 6x.
    assert_eq!(read.unreadable.len(), 1);
    assert_eq!(read.unreadable[0].line_number, 2);
    assert!(decide(&store, dt(2026, 12, 1, 10, 0)).await.is_err());
}

// ── Races ────────────────────────────────────────────────────────────────────────────────────

/// A history with many lines for other slots, so a claim's read takes long enough that two
/// claims without the lock would both read before either wrote.
fn busy_history(path: &Path) {
    let mut bytes = String::new();
    for i in 0..2000 {
        let mut l = line("2020-01", Event::Outcome(Outcome::Released));
        l.reason = format!("Made-up line {i} for another slot.");
        bytes.push_str(&text_of(&l));
    }
    write_bytes(path, bytes.as_bytes());
}

fn race(dir: &Path, path: &Path, contenders: usize) -> Vec<ClaimOutcome> {
    let barrier = Arc::new(Barrier::new(contenders));
    let handles: Vec<_> = (0..contenders)
        .map(|_| {
            let (dir, path, barrier) = (dir.to_path_buf(), path.to_path_buf(), barrier.clone());
            std::thread::spawn(move || {
                let claim = claim_of("2026-12");
                barrier.wait();
                // Each contender opens its own handle on the file, as a second process does.
                claim_text(&dir, &path, &claim, text_of(&claim)).unwrap()
            })
        })
        .collect();
    handles.into_iter().map(|h| h.join().unwrap()).collect()
}

#[test]
fn two_handles_racing_the_claim_give_exactly_one_claim() {
    for round in 0..40 {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(DIR_NAME);
        let path = dir.join("acme-shop.jsonl");
        if round % 2 == 0 {
            busy_history(&path);
        }
        let outcomes = race(&dir, &path, 2);
        let claimed = outcomes
            .iter()
            .filter(|o| **o == ClaimOutcome::Claimed)
            .count();
        assert_eq!(claimed, 1, "round {round}: {outcomes:?}");
        assert!(
            outcomes
                .iter()
                .any(|o| *o == ClaimOutcome::AlreadyClaimed(claim_of("2026-12"))),
            "round {round}: {outcomes:?}"
        );
        let read = parse_history(&std::fs::read(&path).unwrap());
        assert!(read.is_clean(), "round {round}");
        let claims = read
            .lines
            .iter()
            .filter(|l| l.slot == month("2026-12"))
            .count();
        assert_eq!(claims, 1, "round {round}: one line for the slot");
    }
}

#[test]
fn many_handles_racing_the_claim_give_exactly_one_claim() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join(DIR_NAME);
    let path = dir.join("acme-shop.jsonl");
    let outcomes = race(&dir, &path, 8);
    assert_eq!(
        outcomes
            .iter()
            .filter(|o| **o == ClaimOutcome::Claimed)
            .count(),
        1,
        "{outcomes:?}"
    );
}

/// Another handle holds the lock and writes the claim; the contender, started while the lock is
/// held, finds that claim once it gets the lock.
#[test]
fn a_claim_waits_for_a_held_lock_and_reads_again() {
    use std::io::Write;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join(DIR_NAME);
    let path: PathBuf = dir.join("acme-shop.jsonl");
    busy_history(&path);
    let mut holder = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    holder.lock().unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let contender = {
        let (dir, path, barrier) = (dir.clone(), path.clone(), barrier.clone());
        std::thread::spawn(move || {
            let claim = claim_of("2026-12");
            barrier.wait();
            claim_text(&dir, &path, &claim, text_of(&claim)).unwrap()
        })
    };
    barrier.wait();
    holder
        .write_all(text_of(&claim_of("2026-12")).as_bytes())
        .unwrap();
    holder.sync_data().unwrap();
    drop(holder);
    assert_eq!(
        contender.join().unwrap(),
        ClaimOutcome::AlreadyClaimed(claim_of("2026-12"))
    );
}

/// A plain append takes the same lock: a line another handle is writing in two parts under the
/// lock is never split by it.
#[test]
fn an_append_waits_for_a_held_lock() {
    use std::io::Write;
    for round in 0..20 {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(DIR_NAME);
        let path = dir.join("acme-shop.jsonl");
        write_bytes(&path, b"");
        let mut holder = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        holder.lock().unwrap();
        let barrier = Arc::new(Barrier::new(2));
        let appender = {
            let (dir, path, barrier) = (dir.clone(), path.clone(), barrier.clone());
            std::thread::spawn(move || {
                barrier.wait();
                let l = line("2026-11", Event::Outcome(Outcome::Released));
                append_text(&dir, &path, text_of(&l)).unwrap();
            })
        };
        barrier.wait();
        let held = text_of(&claim_of("2026-12"));
        let (first, rest) = held.split_at(held.len() / 2);
        holder.write_all(first.as_bytes()).unwrap();
        std::thread::yield_now();
        holder.write_all(rest.as_bytes()).unwrap();
        drop(holder);
        appender.join().unwrap();
        let read = parse_history(&std::fs::read(&path).unwrap());
        assert!(read.is_clean(), "round {round}: {read:?}");
        assert_eq!(read.lines.len(), 2, "round {round}");
    }
}
