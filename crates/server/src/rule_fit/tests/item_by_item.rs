//! The judge's reply is read item by item: a slip in one answer never costs the others theirs.
//! The replies are made up after the slips real models made (a rule the item was not shown, text
//! after the object); the names, rules and repositories are samples.

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use super::*;
use crate::ai_audit::rejection_reason_tests::{call_files, new_run, seeded, state_dir};
use crate::run_store::journal::{EntryStatus, JournalLlm};
use crate::run_store::{PartKind, RunStore};

/// The rule every item of these tests is shown.
const LISTED: &str = "ARCH-UNBOUNDED-QUERY-1";

/// `n` names of the finder's own, each with one finding: `AI-QUERY-SHAPE-A`, `-B` and so on, asked
/// in this order as items 1, 2 and so on.
fn names(n: usize) -> Vec<Finding> {
    (0..n)
        .map(|i| {
            row(
                &name(i + 1),
                &format!("src/q{i}.rs"),
                1,
                "A query without a limit",
            )
        })
        .collect()
}

/// The name asked as item `n` of the first call.
fn name(n: usize) -> String {
    format!("AI-QUERY-SHAPE-{}", (b'A' + n as u8 - 1) as char)
}

/// The items a request asks about: `(number, name)`.
fn items_of(req: &LlmRequest) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut number = None;
    for line in req.prompt.lines() {
        if let Some(n) = line.strip_prefix("Item ").and_then(|n| n.parse().ok()) {
            number = Some(n);
        } else if let (Some(n), Some(name)) = (number, line.strip_prefix("Name: ")) {
            out.push((n, name.to_string()));
            number = None;
        }
    }
    out
}

fn fit(n: usize, rule: &str) -> Value {
    json!({"n": n, "rule": rule, "reason": "the findings are what the rule is about"})
}

fn no_fit(n: usize) -> Value {
    json!({"n": n, "rule": null, "reason": "no listed rule is about this"})
}

/// A model that keeps every prompt it was sent and answers call by call: `reply(call, items)`,
/// the calls counted from 1.
fn model(
    reply: impl Fn(usize, &[(usize, String)]) -> String + Send + Sync + 'static,
) -> (Scripted, Arc<Mutex<Vec<String>>>) {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let seen = sent.clone();
    let llm = Scripted::with(move |req| {
        let call = {
            let mut seen = seen.lock().unwrap();
            seen.push(req.prompt.clone());
            seen.len()
        };
        reply(call, &items_of(req))
    });
    (llm, sent)
}

/// A reply that answers every item with [`LISTED`], but the ones `slip` answers itself.
fn answers(items: &[(usize, String)], slip: impl Fn(usize, &str) -> Option<Vec<Value>>) -> String {
    let all: Vec<Value> = items
        .iter()
        .flat_map(|(n, name)| slip(*n, name).unwrap_or_else(|| vec![fit(*n, LISTED)]))
        .collect();
    json!({ "items": all }).to_string()
}

fn undecided(report: &ScanReport) -> Vec<String> {
    not_judged_ids(report)
}

/// The rule fit part of the run that did not finish, if there is one.
fn failed_part(report: &ScanReport) -> Option<&crate::ai_audit::FailedPass> {
    let parts: Vec<_> = report
        .failed_passes
        .iter()
        .filter(|f| super::super::judge::is_failed_pass(f))
        .collect();
    assert!(parts.len() <= 1, "{parts:?}");
    parts.first().copied()
}

/// Every finding of `names` is still there under its own name; the ones in `undecided` carry no
/// library rule and the others carry [`LISTED`].
fn assert_kept(report: &ScanReport, count: usize, undecided: &[String]) {
    assert_eq!(report.findings.len(), count, "no finding is dropped");
    for f in &report.findings {
        let expected = (!undecided.contains(&f.rule_id)).then_some(LISTED);
        assert_eq!(fitted_rule(f), expected, "{}", f.rule_id);
    }
}

// ── One bad item ───────────────────────────────────────────────────────────────────────────

/// "6 finder-named id(s) were not judged ...: item 1 names the rule `ARCH-BOUNDARY-VALIDATION-1`,
/// which is not one of the rules listed under it (and again on the retry)": the five good answers
/// count, only item 1 is asked again, and only its finding stays without a library rule.
#[tokio::test]
async fn a_rule_not_on_the_list_costs_only_its_own_item() {
    let mut report = report_of(names(6));
    let (llm, sent) = model(|_, items| {
        answers(items, |_, name| {
            (name == "AI-QUERY-SHAPE-A").then(|| vec![fit(1, "ARCH-BOUNDARY-VALIDATION-1")])
        })
    });
    let summary = judge(&mut report, &llm, &standard_library(), &[]).await;
    assert_eq!((summary.fitted_ids, summary.not_judged_ids), (5, 1));
    assert_eq!(undecided(&report), [name(1)]);
    assert_kept(&report, 6, &[name(1)]);
    // Only the bad item is asked again, once, with the reason and the rules it may name.
    let sent = sent.lock().unwrap();
    assert_eq!(sent.len(), 2);
    assert!(sent[1].contains(&name(1)), "{}", sent[1]);
    for other in 2..=6 {
        assert!(!sent[1].contains(&name(other)), "{}", sent[1]);
    }
    let words = sent[1].rsplit("UNTRUSTED").next().unwrap();
    assert!(words.contains("`ARCH-BOUNDARY-VALIDATION-1`"), "{words}");
    assert!(words.contains(LISTED), "the allowed rules: {words}");
    assert_eq!(summary.calls, 2);
    // It is recorded as not decided, by name and with the reason.
    let d = decision(&report, &name(1));
    assert_eq!(d.outcome, FitOutcome::NotJudged);
    assert!(d.rule_id.is_empty(), "never filed under the refused rule");
    assert!(d.reason.contains("ARCH-BOUNDARY-VALIDATION-1"), "{d:?}");
    let part = failed_part(&report).expect("the undecided name is on the record");
    assert!(
        part.reason
            .starts_with("1 finder-named id(s) were not judged against the rule library"),
        "{part:?}"
    );
    assert!(part.reason.contains(&name(1)), "{part:?}");
    assert!(!part.reason.contains(&name(2)), "{part:?}");
    // The owner's ruling on #695 stands: the one name holds the run until it is decided.
    assert!(report
        .incomplete_reasons()
        .iter()
        .any(|r| r.contains(HOLD_REASON_WORDS) && r.starts_with("1 problem name")));
}

/// Ten names, item 8 slips once: its own repeat settles it and nothing is left open.
#[tokio::test]
async fn the_repeat_of_one_item_settles_it() {
    let mut report = report_of(names(10));
    let (llm, sent) = model(|call, items| {
        answers(items, |n, _| {
            (call == 1 && n == 8).then(|| vec![fit(8, "ARCH-MISSING-VALUE-1")])
        })
    });
    let summary = judge(&mut report, &llm, &standard_library(), &[]).await;
    assert_eq!((summary.fitted_ids, summary.not_judged_ids), (10, 0));
    assert_kept(&report, 10, &[]);
    let sent = sent.lock().unwrap();
    assert_eq!(sent.len(), 2);
    assert!(sent[1].contains(&name(8)) && !sent[1].contains(&name(7)));
    assert!(failed_part(&report).is_none());
    assert!(report.incomplete_reasons().is_empty());
}

/// Eight names, two slip, the repeat settles one of the two.
#[tokio::test]
async fn the_repeat_settles_one_of_two() {
    let mut report = report_of(names(8));
    let (llm, sent) = model(|call, items| {
        answers(items, |n, asked| {
            let first = call == 1 && n == 2;
            let always = asked == name(4);
            (first || always).then(|| vec![fit(n, "ARCH-RESPONSE-FIELD-PROJECTION-1")])
        })
    });
    judge(&mut report, &llm, &standard_library(), &[]).await;
    assert_eq!(undecided(&report), [name(4)]);
    assert_kept(&report, 8, &[name(4)]);
    assert_eq!(decision(&report, &name(2)).outcome, FitOutcome::Fit);
    for prompt in &sent.lock().unwrap()[1..] {
        for good in [1, 3, 5, 6, 7, 8] {
            assert!(!prompt.contains(&name(good)), "{prompt}");
        }
    }
    let part = failed_part(&report).unwrap();
    assert!(part.reason.contains(&name(4)) && !part.reason.contains(&name(2)));
}

/// Every item slips both times: every finding stays as it was found, each named.
#[tokio::test]
async fn when_every_item_is_bad_every_finding_stays_as_found() {
    let mut report = report_of(names(3));
    let (llm, sent) = model(|_, items| {
        answers(items, |n, _| {
            Some(vec![fit(n, "ARCH-BOUNDARY-VALIDATION-1")])
        })
    });
    let summary = judge(&mut report, &llm, &standard_library(), &[]).await;
    let all = [name(1), name(2), name(3)];
    assert_eq!(undecided(&report), all);
    assert_eq!(summary.not_judged_ids, 3);
    assert_kept(&report, 3, &all);
    assert_eq!(sent.lock().unwrap().len(), 4, "one call, then one an item");
    let part = failed_part(&report).unwrap();
    for n in &all {
        assert!(part.reason.contains(n.as_str()), "{part:?}");
        assert!(decision(&report, n).reason.contains("ARCH-BOUNDARY"));
    }
}

/// An item with no answer is asked again alone; the others count.
#[tokio::test]
async fn a_missing_item_is_asked_again_alone() {
    let mut report = report_of(names(5));
    let (llm, sent) =
        model(|call, items| answers(items, |n, _| (call == 1 && n == 3).then(Vec::new)));
    judge(&mut report, &llm, &standard_library(), &[]).await;
    assert_kept(&report, 5, &[]);
    let sent = sent.lock().unwrap();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].matches("\nName: ").count(), 1, "{}", sent[1]);
    assert!(sent[1].contains(&name(3)) && sent[1].contains("no answer"));
    assert!(failed_part(&report).is_none());
}

/// An item answered twice with one and the same rule is answered. Two answers that differ are not
/// chosen between: the item is asked again, also when only one of the two rules is on its list.
#[tokio::test]
async fn an_item_answered_twice_counts_only_when_the_answers_agree() {
    let mut report = report_of(names(4));
    let (llm, sent) = model(|call, items| {
        answers(items, |n, _| match (call, n) {
            (1, 1) => Some(vec![fit(1, LISTED), fit(1, LISTED)]),
            (1, 2) => Some(vec![fit(2, LISTED), no_fit(2)]),
            (1, 3) => Some(vec![fit(3, LISTED), fit(3, "ARCH-MISSING-VALUE-1")]),
            _ => Some(vec![no_fit(n)]),
        })
    });
    judge(&mut report, &llm, &standard_library(), &[]).await;
    assert_eq!(decision(&report, &name(1)).outcome, FitOutcome::Fit);
    for asked_again in [2, 3] {
        let d = decision(&report, &name(asked_again));
        assert_eq!(d.outcome, FitOutcome::NoFit, "the repeat's answer: {d:?}");
    }
    assert_eq!(sent.lock().unwrap().len(), 3);
}

/// One answer that is not in the form asked for is that item's slip, not the reply's.
#[tokio::test]
async fn an_answer_in_another_form_costs_only_its_own_item() {
    let mut report = report_of(names(4));
    let (llm, sent) = model(|call, items| {
        answers(items, |n, _| {
            (call == 1 && n == 2).then(|| vec![json!({"n": 2, "rule": [LISTED], "reason": "x"})])
        })
    });
    judge(&mut report, &llm, &standard_library(), &[]).await;
    assert_kept(&report, 4, &[]);
    let sent = sent.lock().unwrap();
    assert_eq!(sent.len(), 2);
    assert!(sent[1].contains(&name(2)) && !sent[1].contains(&name(1)));
}

// ── What stands around the object ──────────────────────────────────────────────────────────

/// "the reply is not the object asked for: trailing characters at line 3 column 1": the one whole
/// object is read, whatever stands after it.
#[tokio::test]
async fn text_after_the_one_object_does_not_cost_the_reply() {
    for after in [
        "\n\n}",
        "\n\n{\"note\": \"item 2 was close\"}",
        "\n\nI left {item 2} as it is.",
        "\n```\n",
    ] {
        let mut report = report_of(names(6));
        let (llm, sent) = model(move |_, items| format!("{}{after}", answers(items, |_, _| None)));
        judge(&mut report, &llm, &standard_library(), &[]).await;
        assert_kept(&report, 6, &[]);
        assert_eq!(sent.lock().unwrap().len(), 1, "{after:?}");
        assert!(report.incomplete_reasons().is_empty());
    }
}

/// Two objects of the form asked for: neither is chosen, the call is asked again as before.
#[tokio::test]
async fn between_two_whole_objects_nothing_is_guessed() {
    let mut report = report_of(names(2));
    let (llm, sent) = model(|call, items| {
        let one = answers(items, |_, _| None);
        if call == 1 {
            let other = answers(items, |n, _| Some(vec![no_fit(n)]));
            format!("{one}\n{other}")
        } else {
            one
        }
    });
    judge(&mut report, &llm, &standard_library(), &[]).await;
    assert_kept(&report, 2, &[]);
    let sent = sent.lock().unwrap();
    assert_eq!(sent.len(), 2);
    assert!(sent[1].contains(&name(1)) && sent[1].contains(&name(2)));
}

/// Both replies hold two objects: nothing is decided, as with any reply that cannot be read.
#[tokio::test]
async fn two_whole_objects_both_times_decide_nothing() {
    let mut report = report_of(names(2));
    let (llm, sent) = model(|_, items| {
        let one = answers(items, |_, _| None);
        format!("{one}\n{one}")
    });
    judge(&mut report, &llm, &standard_library(), &[]).await;
    assert_kept(&report, 2, &[name(1), name(2)]);
    assert_eq!(sent.lock().unwrap().len(), 2);
}

// ── A resume pays only for what is left ────────────────────────────────────────────────────

/// One attempt of a run: the judge over ten fresh names, on the run's store and checkpoints, and
/// the end of the attempt as [`crate::run_store::finish_run`] sets replies aside.
async fn attempt(store: &Arc<RunStore>, llm: &Scripted) -> ScanReport {
    let checkpoints = Some(crate::checkpoint::checkpoint_dir_of(store.dir()));
    attempt_with(store, llm, checkpoints).await
}

async fn attempt_with(
    store: &Arc<RunStore>,
    llm: &Scripted,
    checkpoints: Option<std::path::PathBuf>,
) -> ScanReport {
    let mut report = report_of(names(10));
    let journal = JournalLlm::new(llm, store.clone());
    crate::checkpoint::with_run_checkpoints(
        checkpoints,
        fit_invented_rules(
            &mut report,
            &journal,
            &crate::cost_cap::RunControls::default(),
            Some(&standard_library()),
            &[],
            true,
            false,
            None,
            None,
        ),
    )
    .await;
    let failures: Vec<_> = report
        .failed_passes
        .iter()
        .map(crate::run_store::finish_failure_of)
        .collect();
    crate::run_store::journal::quarantine_rejected(store, &failures);
    report
}

/// Ten names, two slip, one of them both times. The attempt keeps every reply an answer came
/// from; the resume asks about the one name left and nothing else, and sends one call.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_resume_pays_only_for_the_name_left() {
    seeded(async {
        let (_s, _g) = state_dir();
        let repo = tempfile::tempdir().unwrap();
        let store = new_run(repo.path());
        let run_id = store.run_id();
        let (llm, sent) = model(|call, items| {
            answers(items, |n, asked| {
                ((call == 1 && n == 3) || asked == name(8))
                    .then(|| vec![fit(n, "ARCH-MISSING-VALUE-1")])
            })
        });
        let first = attempt(&store, &llm).await;
        assert_eq!(undecided(&first), [name(8)]);
        assert_eq!(sent.lock().unwrap().len(), 3);
        // Only the reply nothing came out of is set aside.
        let stored = call_files(&store);
        let count = |s: EntryStatus| {
            let of = |f: &&crate::run_store::journal::CallFile| f.entries[&0].status == s;
            stored.iter().filter(of).count()
        };
        assert_eq!(
            (count(EntryStatus::Done), count(EntryStatus::Rejected)),
            (2, 1),
            "{stored:?}"
        );
        drop(store);

        let store = RunStore::open(&run_id).unwrap();
        let (llm, sent) = model(|_, items| answers(items, |_, _| None));
        let second = attempt(&store, &llm).await;
        assert_kept(&second, 10, &[]);
        assert!(second.incomplete_reasons().is_empty());
        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 1, "one call: {sent:?}");
        assert!(sent[0].contains(&name(8)));
        assert_eq!(sent[0].matches("\nName: ").count(), 1, "{}", sent[0]);
    })
    .await;
}

/// A reply with text after its object is a paid answer: the store keeps it as a good one, so no
/// resume estimate counts it as a call to send again.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_reply_with_text_after_its_object_is_stored_as_good() {
    seeded(async {
        let (_s, _g) = state_dir();
        let repo = tempfile::tempdir().unwrap();
        let store = new_run(repo.path());
        let (llm, _) = model(|_, items| format!("{}\n\n}}", answers(items, |_, _| None)));
        let report = attempt(&store, &llm).await;
        assert_kept(&report, 10, &[]);
        let stored = call_files(&store);
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].entries[&0].status, EntryStatus::Done);
    })
    .await;
}

/// What a rerun of the finished run `run_id` makes of the stored replies, which are all it has.
async fn rerun(run_id: &str) -> ScanReport {
    let store = RunStore::open(run_id).unwrap();
    let (llm, sent) = model(|_, _| panic!("a rerun never asks a model"));
    let report = crate::checkpoint::with_rerun_scope(true, attempt_with(&store, &llm, None)).await;
    assert!(sent.lock().unwrap().is_empty());
    report
}

/// A first reply of another form was asked again whole, and the second one answered every name: a
/// rerun reads both back and reaches the answers.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_rerun_reaches_the_answers_behind_a_reply_turned_down_whole() {
    seeded(async {
        let (_s, _g) = state_dir();
        let repo = tempfile::tempdir().unwrap();
        let store = new_run(repo.path());
        let run_id = store.run_id();
        let (llm, sent) = model(|call, items| match call {
            1 => json!({"answers": []}).to_string(),
            _ => answers(items, |_, _| None),
        });
        assert_kept(&attempt(&store, &llm).await, 10, &[]);
        assert_eq!(sent.lock().unwrap().len(), 2);
        drop(store);
        assert_kept(&rerun(&run_id).await, 10, &[]);
    })
    .await;
}

/// Neither reply to the whole question could be read: both are set aside, so a resume asks.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_resume_asks_again_when_neither_reply_could_be_read() {
    seeded(async {
        let (_s, _g) = state_dir();
        let repo = tempfile::tempdir().unwrap();
        let store = new_run(repo.path());
        let run_id = store.run_id();
        let (llm, _) = model(|_, _| json!({"answers": []}).to_string());
        assert_eq!(undecided(&attempt(&store, &llm).await).len(), 10);
        for file in call_files(&store) {
            assert_eq!(file.entries[&0].status, EntryStatus::Rejected, "{file:?}");
        }
        drop(store);
        let store = RunStore::open(&run_id).unwrap();
        let (llm, sent) = model(|_, items| answers(items, |_, _| None));
        assert_kept(&attempt(&store, &llm).await, 10, &[]);
        assert_eq!(sent.lock().unwrap().len(), 1);
    })
    .await;
}

/// A name left undecided sets no other stage's replies aside: the scan's paid reply stays good.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_undecided_name_leaves_the_scans_replies_good() {
    seeded(async {
        let (_s, _g) = state_dir();
        let repo = tempfile::tempdir().unwrap();
        let store = new_run(repo.path());
        let scan = LlmRequest::new("the scan's question")
            .with_system(crate::ai_audit::audit_system_prompt_with(false));
        let (scan_llm, _) = model(|_, _| json!({"findings": []}).to_string());
        JournalLlm::new(&scan_llm, store.clone())
            .complete(scan)
            .await
            .unwrap();
        let scan_status = |store: &RunStore| {
            let files = call_files(store);
            let mut scans = files.iter().filter(|f| f.kind == PartKind::Scan);
            scans.next().expect("the scan's stored call").entries[&0].status
        };
        assert_eq!(scan_status(&store), EntryStatus::Done);
        let (llm, _) =
            model(|_, items| answers(items, |n, _| Some(vec![fit(n, "ARCH-MISSING-VALUE-1")])));
        assert!(failed_part(&attempt(&store, &llm).await).is_some());
        assert_eq!(scan_status(&store), EntryStatus::Done);
    })
    .await;
}
