//! The claim's races (#492): threads with their own handles, and two processes (the test binary
//! started twice), meet at a barrier or a lock gate and race the claim of one slot or of two
//! decisions. The assertions are on outcomes, never on timing: no test sleeps or waits on the
//! clock. Helpers come from `schedule_history_claim_tests.rs`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};

use super::claim_tests::{claim_of, line, missed_of, month, text_of, write_bytes};
use super::*;

// ── Races ────────────────────────────────────────────────────────────────────────────────────

/// A history with many lines for another slot, so a claim's read takes long enough that two
/// claims without the lock would both read before either wrote.
fn busy_history(path: &Path) {
    let mut bytes = String::new();
    for i in 0..2000 {
        let mut l = line("2020-01", Event::Outcome(Outcome::Released));
        l.reason = format!("Made-up line {i} for another slot.");
        bytes.push_str(&text_of(&[l]));
    }
    write_bytes(path, bytes.as_bytes());
}

/// Claim `lines` through the blocking part of the claim, on this call's own handle.
fn claim_lines(dir: &Path, path: &Path, lines: &[HistoryLine]) -> ClaimOutcome {
    claim_text(dir, path, lines, text_of(lines)).unwrap()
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
                claim_lines(&dir, &path, &[claim])
            })
        })
        .collect();
    handles.into_iter().map(|h| h.join().unwrap()).collect()
}

/// Exactly one `Claimed` among `outcomes` and the rest already claimed, with one line for the slot.
fn assert_one_claim(path: &Path, outcomes: &[ClaimOutcome], what: &str) {
    let claimed = outcomes
        .iter()
        .filter(|o| **o == ClaimOutcome::Claimed)
        .count();
    assert_eq!(claimed, 1, "{what}: {outcomes:?}");
    assert!(
        outcomes
            .iter()
            .filter(|o| **o != ClaimOutcome::Claimed)
            .all(|o| *o == ClaimOutcome::AlreadyClaimed(claim_of("2026-12"))),
        "{what}: {outcomes:?}"
    );
    let read = parse_history(&std::fs::read(path).unwrap());
    assert!(read.is_clean(), "{what}");
    let lines = read
        .lines
        .iter()
        .filter(|l| l.slot == month("2026-12"))
        .count();
    assert_eq!(lines, 1, "{what}: one line for the slot");
}

#[test]
fn two_handles_racing_the_claim_give_exactly_one_claim() {
    for round in 0..40 {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(DIR_NAME);
        let path = dir.join("acme-shop.jsonl");
        busy_history(&path);
        let outcomes = race(&dir, &path, 2);
        assert_one_claim(&path, &outcomes, &format!("round {round}"));
    }
}

#[test]
fn many_handles_racing_the_claim_give_exactly_one_claim() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join(DIR_NAME);
    let path = dir.join("acme-shop.jsonl");
    busy_history(&path);
    let outcomes = race(&dir, &path, 8);
    assert_one_claim(&path, &outcomes, "eight handles");
}

/// The round 1 interleaving raced for real: one handle claims December alone while another
/// claims the January catch-up with December missed. Whichever takes the lock first writes its
/// whole decision; the other writes nothing. Never both: two paid runs would start.
#[test]
fn racing_decisions_for_two_months_never_both_claim() {
    let december = vec![claim_of("2026-12")];
    let catch_up = vec![
        missed_of("2026-12"),
        HistoryLine {
            trigger: Trigger::CatchUp,
            ..claim_of("2027-01")
        },
    ];
    let mut wins = [0usize; 2];
    for round in 0..40 {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(DIR_NAME);
        let path = dir.join("acme-shop.jsonl");
        busy_history(&path);
        let barrier = Arc::new(Barrier::new(2));
        let handles: Vec<_> = [december.clone(), catch_up.clone()]
            .into_iter()
            .map(|lines| {
                let (dir, path, barrier) = (dir.clone(), path.clone(), barrier.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    claim_lines(&dir, &path, &lines)
                })
            })
            .collect();
        let outcomes: Vec<ClaimOutcome> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let claimed: Vec<usize> = (0..2)
            .filter(|i| outcomes[*i] == ClaimOutcome::Claimed)
            .collect();
        assert_eq!(claimed.len(), 1, "round {round}: {outcomes:?}");
        let winner = claimed[0];
        wins[winner] += 1;
        let read = parse_history(&std::fs::read(&path).unwrap());
        assert!(read.is_clean(), "round {round}");
        let written: Vec<HistoryLine> = read
            .lines
            .into_iter()
            .filter(|l| l.slot != month("2020-01"))
            .collect();
        let expected = if winner == 0 { &december } else { &catch_up };
        assert_eq!(&written, expected, "round {round}: only the winner's lines");
    }
    assert_eq!(wins.iter().sum::<usize>(), 40);
}

/// Spin, yielding, while `worker` runs, and say whether it finished. With the lock held by the
/// test the worker cannot finish, so this always says no; without the lock it finishes long
/// before the spin ends. No sleep: the answer in the passing case does not depend on timing.
fn finishes_while_held(worker: &std::thread::JoinHandle<impl Sized>) -> bool {
    for _ in 0..200_000 {
        if worker.is_finished() {
            return true;
        }
        std::thread::yield_now();
    }
    false
}

fn held_lock(path: &Path) -> std::fs::File {
    let holder = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    holder.lock().unwrap();
    holder
}

/// Another handle holds the lock. The claim waits for it, then reads again and finds the
/// holder's claim.
#[test]
fn a_claim_waits_for_a_held_lock_and_reads_again() {
    use std::io::Write;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join(DIR_NAME);
    let path: PathBuf = dir.join("acme-shop.jsonl");
    busy_history(&path);
    let mut holder = held_lock(&path);
    let contender = {
        let (dir, path) = (dir.clone(), path.clone());
        std::thread::spawn(move || claim_lines(&dir, &path, &[claim_of("2026-12")]))
    };
    assert!(
        !finishes_while_held(&contender),
        "the claim finished while another handle held the lock"
    );
    holder
        .write_all(text_of(&[claim_of("2026-12")]).as_bytes())
        .unwrap();
    holder.sync_data().unwrap();
    drop(holder);
    let outcome = contender.join().unwrap();
    assert_eq!(outcome, ClaimOutcome::AlreadyClaimed(claim_of("2026-12")));
    assert_one_claim(&path, &[ClaimOutcome::Claimed, outcome], "held lock");
}

/// A plain append takes the same lock: it waits while another handle holds it, so a line that
/// handle writes in two parts is never split.
#[test]
fn an_append_waits_for_a_held_lock() {
    use std::io::Write;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join(DIR_NAME);
    let path = dir.join("acme-shop.jsonl");
    write_bytes(&path, b"");
    let mut holder = held_lock(&path);
    let held = text_of(&[claim_of("2026-12")]);
    let (first, rest) = held.split_at(held.len() / 2);
    holder.write_all(first.as_bytes()).unwrap();
    let appender = {
        let (dir, path) = (dir.clone(), path.clone());
        std::thread::spawn(move || {
            let l = line("2026-11", Event::Outcome(Outcome::Released));
            append_text(&dir, &path, text_of(&[l])).unwrap();
        })
    };
    assert!(
        !finishes_while_held(&appender),
        "the append finished while another handle held the lock"
    );
    holder.write_all(rest.as_bytes()).unwrap();
    drop(holder);
    appender.join().unwrap();
    let read = parse_history(&std::fs::read(&path).unwrap());
    assert!(read.is_clean(), "{read:?}");
    assert_eq!(read.lines.len(), 2);
}

// ── Two processes ────────────────────────────────────────────────────────────────────────────

/// Set in a child process: the folder whose history the child claims in.
const CHILD_DIR: &str = "CAMERATA_TEST_CLAIM_CHILD_DIR";

/// The child side of the two-process test. In a normal run the variable is unset and it does
/// nothing. In a child it waits on a shared lock of the gate file (the parent holds it
/// exclusively until both children are started), then claims and prints the outcome.
#[test]
fn claim_child_process() {
    let Some(dir) = std::env::var_os(CHILD_DIR).map(PathBuf::from) else {
        return;
    };
    let gate = std::fs::File::open(dir.join("gate")).unwrap();
    gate.lock_shared().unwrap();
    let path = dir.join("acme-shop.jsonl");
    let outcome = claim_lines(&dir, &path, &[claim_of("2026-12")]);
    println!("CLAIM-OUTCOME {outcome:?}");
}

/// Two processes, each with its own handle on the same history file, race the claim. Exactly
/// one claims; the other finds the claim.
#[test]
fn two_processes_racing_the_claim_give_exactly_one_claim() {
    let exe = std::env::current_exe().unwrap();
    for round in 0..5 {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let path = dir.join("acme-shop.jsonl");
        busy_history(&path);
        let gate_path = dir.join("gate");
        write_bytes(&gate_path, b"");
        let gate = std::fs::File::open(&gate_path).unwrap();
        gate.lock().unwrap();
        let children: Vec<_> = (0..2)
            .map(|_| {
                camerata_test_env::offline_command(&exe)
                    .args([
                        "--exact",
                        "schedule_history::claim_race_tests::claim_child_process",
                        "--nocapture",
                        "--test-threads=1",
                    ])
                    .env(CHILD_DIR, &dir)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped())
                    .spawn()
                    .unwrap()
            })
            .collect();
        drop(gate);
        let outcomes: Vec<String> = children
            .into_iter()
            .map(|child| {
                let out = child.wait_with_output().unwrap();
                assert!(out.status.success(), "round {round}: {out:?}");
                let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
                stdout
                    .lines()
                    .find_map(|l| l.split_once("CLAIM-OUTCOME ").map(|(_, o)| o))
                    .unwrap_or_else(|| panic!("round {round}: no outcome in {stdout}"))
                    .to_string()
            })
            .collect();
        assert_eq!(
            outcomes.iter().filter(|o| *o == "Claimed").count(),
            1,
            "round {round}: {outcomes:?}"
        );
        assert_eq!(
            outcomes
                .iter()
                .filter(|o| o.starts_with("AlreadyClaimed("))
                .count(),
            1,
            "round {round}: {outcomes:?}"
        );
        assert_one_claim(
            &path,
            &[
                ClaimOutcome::Claimed,
                ClaimOutcome::AlreadyClaimed(claim_of("2026-12")),
            ],
            &format!("round {round}"),
        );
    }
}
