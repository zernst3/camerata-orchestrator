//! The sweep over generated check times (#492): at most one claim per slot. Helpers come from
//! `schedule_due_tests.rs`.

use super::tests::{decide, dt, facts, monthly, outcome, record};
use super::*;

// ── The sweep: at most one claim per slot ────────────────────────────────────────────────────

/// A small deterministic generator, so the sweep needs no new dependency and every run is the
/// same run.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// For generated lists of check times (mostly forward, sometimes set back as a clock correction
/// or a daylight saving change does, sometimes after months off), each claimed slot's run ends
/// one of four ways: Nothing changed, Failed then Skipped, Dismissed after review or Released
/// after sign-off. No slot is ever claimed twice and no slot gets two first lines. The sweep has
/// no re-inspection started by hand: `reinspection_unreleased` is always false here, and the
/// Waiting tests cover it.
#[test]
fn for_any_list_of_check_times_each_slot_is_claimed_at_most_once() {
    let mut total_claims = 0;
    let mut total_catch_ups = 0;
    for seed in 0..200u64 {
        let mut rng = Lcg(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let schedule = monthly(
            1 + rng.below(28) as u32,
            rng.below(24) as u32,
            rng.below(60) as u32,
        );
        let start =
            dt(2026, 1, 1, 0, 0) + chrono::Duration::minutes(rng.below(60 * 24 * 60) as i64);
        let facts = facts(start);
        let mut lines: Vec<HistoryLine> = Vec::new();
        let mut now = start;
        let mut run_counter = 0;
        for _ in 0..120 {
            now = match rng.below(10) {
                // Set back up to two hours.
                0 => now - chrono::Duration::minutes(1 + rng.below(120) as i64),
                // A long gap: the machine was off for up to four months.
                1 => now + chrono::Duration::days(1 + rng.below(120) as i64),
                _ => now + chrono::Duration::minutes(1 + rng.below(60 * 24 * 12) as i64),
            };
            let decision = decide(now, &schedule, &lines, &facts);
            if let Decision::Due(d) = &decision {
                for slot in d.missed.iter().chain([&d.slot]) {
                    let slot = Slot::Month(*slot);
                    assert!(
                        lines.iter().all(|l| l.slot != slot),
                        "seed {seed}: {slot} was due but already has a line"
                    );
                }
                total_claims += 1;
                if d.trigger == Trigger::CatchUp {
                    total_catch_ups += 1;
                }
                record(&mut lines, &decision);
                // The run: sometimes it ends cleanly, sometimes it stops and the owner skips it.
                run_counter += 1;
                let run_id = format!("run-{run_counter}");
                let slot = d.slot.to_string();
                lines.push(outcome(&slot, Outcome::Running, Some(&run_id)));
                let ends: &[Outcome] = match rng.below(4) {
                    0 => &[Outcome::NothingChanged],
                    1 => &[Outcome::Failed, Outcome::Skipped],
                    2 => &[Outcome::WaitingForReview, Outcome::Dismissed],
                    _ => &[
                        Outcome::WaitingForReview,
                        Outcome::SignedOff,
                        Outcome::Released,
                    ],
                };
                for end in ends {
                    lines.push(outcome(&slot, *end, Some(&run_id)));
                }
            }
        }
        // A last check well after every other: every month whose slot time came after the
        // schedule began counting now has a line. No month was lost, even when the clock was set
        // back or the machine was off.
        let last = now.max(start) + chrono::Duration::days(400);
        let decision = decide(last, &schedule, &lines, &facts);
        record(&mut lines, &decision);
        let mut m = MonthSlot::of_date(start.date()).unwrap();
        while slot_time(&schedule, m) <= last {
            if slot_time(&schedule, m) > start {
                assert!(
                    lines.iter().any(|l| l.slot == Slot::Month(m)),
                    "seed {seed}: {m} was lost"
                );
            }
            m = next_month(m).unwrap();
        }
        let mut slots: Vec<&Slot> = lines.iter().map(|l| &l.slot).collect();
        slots.sort();
        slots.dedup();
        for slot in slots {
            let first_lines = lines
                .iter()
                .filter(|l| {
                    l.slot == *slot
                        && matches!(l.event, Event::Claimed | Event::Outcome(Outcome::Missed))
                })
                .count();
            assert_eq!(
                first_lines, 1,
                "seed {seed}: {slot} has {first_lines} first lines"
            );
            assert!(
                crate::schedule_history::first_refusal(&lines, slot).is_none(),
                "seed {seed}: {slot} broke the history's transitions"
            );
        }
    }
    // The sweep is not vacuous: it claimed many slots and caught up after gaps.
    assert!(total_claims > 1000, "{total_claims} claims");
    assert!(total_catch_ups > 50, "{total_catch_ups} catch-ups");
}
