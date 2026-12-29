//! Issue 576: what a resume says it will cost, and what it counts as already spent. The figures
//! are read from a saved run's folder the way a resume reads them; the command line's own resume
//! is covered end to end in `crates/cli/tests/inspect_resume_estimate_e2e.rs`.

use super::journal::{request_key, CallEntry, CallFile, EntryStatus, StoredResponse};
use super::*;
use crate::ai_audit::agent_finder::run::StoredPiece;
use crate::checkpoint::{checkpoint_dir_of, AbsorbedLine, StageCheckpoint};
use crate::cost_checkpoint::{CheckpointPlan, ReportCheck, ReportCheckFigure};
use crate::llm::LlmRequest;

/// A model with a list price, so a reply's tokens can be priced.
fn priced_model() -> String {
    crate::llm::models()
        .into_iter()
        .find(|m| m.price_in > 0.0 && m.price_out > 0.0)
        .expect("the registry prices a model")
        .id
        .to_string()
}

/// A model with no list price.
const UNPRICED: &str = "vendor/unpriced";

/// Store one call entry under `prompt` for the run `store`.
fn store_call(store: &RunStore, prompt: &str, kind: PartKind, entry: CallEntry) {
    let key = request_key(&ask(prompt));
    let file = CallFile {
        key: key.clone(),
        kind,
        repo: "acme/api".to_string(),
        files: Vec::new(),
        owner: None,
        check: None,
        entries: [(0usize, entry)].into_iter().collect(),
    };
    let dir = store.dir().join("calls");
    std::fs::create_dir_all(&dir).unwrap();
    write_atomic(
        &dir.join(format!("{key}.json")),
        &serde_json::to_vec(&file).unwrap(),
    )
    .unwrap();
}

fn reply(model: &str, cost_usd: Option<f64>) -> StoredResponse {
    StoredResponse {
        text: r#"{"findings":[]}"#.to_string(),
        model: model.to_string(),
        backend: "api".to_string(),
        cost_usd,
        input_tokens: Some(1_000_000),
        output_tokens: Some(0),
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated: false,
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
        ended_unix_ms: None,
    }
}

/// A call the provider refused: no reply, nothing billed. A resume sends it again.
fn failed_call() -> CallEntry {
    CallEntry {
        attempt: 1,
        status: EntryStatus::Failed,
        at: "2026-12-07T10:00:00Z".to_string(),
        response: None,
        error: Some("Anthropic API HTTP 529: overloaded".to_string()),
        class: Some("transport".to_string()),
        cost_usd: 0.0,
        reason: None,
        output_path: None,
    }
}

/// A good stored reply that cost `cost_usd` (recorded as the journal records it).
fn good_call(model: &str, cost_usd: Option<f64>) -> CallEntry {
    CallEntry {
        attempt: 1,
        status: EntryStatus::Done,
        at: "2026-12-07T10:00:00Z".to_string(),
        response: Some(reply(model, cost_usd)),
        error: None,
        class: None,
        cost_usd: cost_usd.unwrap_or(0.0),
        reason: None,
        output_path: None,
    }
}

/// Keep a finder line for `acme/api` in the run's checkpoint, as the agent finder keeps one.
fn store_finder_line(store: &RunStore, key: &str, model: &str, cost_usd: Option<f64>) {
    StageCheckpoint::new(&checkpoint_dir_of(store.dir()), "finder_acme/api")
        .record_absorbed(&AbsorbedLine {
            key: key.to_string(),
            model: model.to_string(),
            backend: "api".to_string(),
            cost_usd,
            input_tokens: Some(5_000),
            output_tokens: Some(500),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            text: String::new(),
            members: Vec::new(),
            batch_id: None,
        })
        .unwrap();
}

/// Keep a finder piece line that records how many problems the piece found.
fn store_finder_piece_with_problems(
    store: &RunStore,
    key: &str,
    model: &str,
    cost_usd: f64,
    problems: usize,
) {
    StageCheckpoint::new(&checkpoint_dir_of(store.dir()), "finder_acme/api")
        .record_absorbed(&AbsorbedLine {
            key: key.to_string(),
            model: model.to_string(),
            backend: "api".to_string(),
            cost_usd: Some(cost_usd),
            input_tokens: Some(5_000),
            output_tokens: Some(500),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            text: serde_json::json!({ "runs": [], "problems": problems }).to_string(),
            members: Vec::new(),
            batch_id: None,
        })
        .unwrap();
}

/// Set every part of the plan with `status`, the export to `export`.
fn set_all(store: &RunStore, status: PartStatus, export: PartStatus) {
    {
        let mut state = store.lock_state();
        for part in &mut state.record.plan {
            part.status = if part.kind == PartKind::Export {
                export
            } else {
                status
            };
        }
    }
    store.persist().unwrap();
}

/// The run's finder is the agent finder.
fn agent_finder(store: &RunStore) {
    store.lock_state().record.models.finder = "agent".to_string();
    store.persist().unwrap();
}

fn estimate_of(store: &RunStore) -> ResumeEstimate {
    super::journal::estimate_remaining(store.dir(), &store.record())
}

/// The estimate's own line of `text`.
fn estimate_line(text: &str) -> &str {
    text.lines()
        .find(|l| l.contains("estimated cost of the remaining work:"))
        .unwrap_or_else(|| panic!("no estimate line in:\n{text}"))
}

#[test]
#[serial_test::serial(process_env)]
fn a_run_that_stored_nothing_is_priced_from_its_own_preflight_estimate() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let store = new_run(&repo);
    // The first attempt: every call refused, every part failed.
    store_call(&store, "scan one", PartKind::Scan, failed_call());
    store_call(&store, "scan two", PartKind::Scan, failed_call());
    set_all(&store, PartStatus::Failed, PartStatus::Failed);

    let estimate = estimate_of(&store);
    assert_eq!(estimate.calls_stored, 0);
    assert_eq!(estimate.calls_to_send_again, 2);
    assert!((estimate.usd - 10.0).abs() < 1e-9, "{estimate:?}");
    assert!(estimate.not_priced.is_empty(), "{estimate:?}");
    let text = estimate.render();
    let line = estimate_line(&text);
    assert!(line.contains("about $10.00"), "{text}");
    assert!(line.contains("projected at API prices"), "{text}");
    assert!(!text.contains('\u{2014}'), "{text}");
}

#[test]
#[serial_test::serial(process_env)]
fn a_run_with_no_figure_and_nothing_stored_says_not_known_never_zero() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let store = new_run(&repo);
    store.lock_state().record.estimate_usd = None;
    store_call(&store, "scan one", PartKind::Scan, failed_call());
    set_all(&store, PartStatus::Failed, PartStatus::Pending);

    let estimate = estimate_of(&store);
    assert!(!estimate.not_priced.is_empty(), "{estimate:?}");
    let text = estimate.render();
    let line = estimate_line(&text);
    assert!(line.contains("not known"), "{text}");
    assert!(!line.contains("$0.00"), "{text}");
}

#[test]
#[serial_test::serial(process_env)]
fn a_resume_with_only_the_export_left_is_priced_at_nothing() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let store = new_run(&repo);
    store_call(&store, "scan one", PartKind::Scan, failed_call());
    set_all(&store, PartStatus::Done, PartStatus::Failed);

    let estimate = estimate_of(&store);
    assert_eq!(estimate.calls_to_send_again, 0, "the scan finished");
    assert!(estimate.not_priced.is_empty(), "{estimate:?}");
    assert!(
        estimate_line(&estimate.render()).contains("work: $0.00"),
        "{}",
        estimate.render()
    );
}

/// "Already spent" is the whole stored figure: the pre-flight estimate is reduced by every
/// stored dollar, the finder's pieces included, not only by the stored calls.
#[test]
#[serial_test::serial(process_env)]
fn already_spent_takes_off_every_stored_dollar_the_finders_pieces_included() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let store = new_run(&repo);
    store_finder_line(&store, "piece-1", "claude-a", Some(1.5));
    store_call(&store, "scan one", PartKind::Scan, failed_call());
    set_all(&store, PartStatus::Failed, PartStatus::Pending);

    let estimate = estimate_of(&store);
    assert!((estimate.stored_usd - 1.5).abs() < 1e-9, "{estimate:?}");
    assert!((estimate.usd - 8.5).abs() < 1e-9, "{estimate:?}");
    assert!(
        estimate.basis.contains("less the $1.50 already spent"),
        "{}",
        estimate.basis
    );
}

#[test]
#[serial_test::serial(process_env)]
fn the_stored_figure_holds_the_finders_pieces_and_its_joints_call() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let store = new_run(&repo);
    agent_finder(&store);
    store_finder_line(&store, "piece-1", "claude-a", Some(0.05));
    store_finder_line(&store, "piece-2", "claude-a", Some(0.05));
    store_finder_line(&store, "joints", "claude-a", Some(0.01));
    // Tracing open questions is a call beside the pieces, too.
    store_finder_line(&store, "trace:ab12", "claude-a", Some(0.01));

    assert!((store.stored_usd() - 0.12).abs() < 1e-9);
    assert_eq!(
        store.stored_usd_for_limit(Some(5.0)),
        Ok(store.stored_usd())
    );
    let estimate = estimate_of(&store);
    assert_eq!(
        estimate.finder_pieces_stored, 2.0,
        "the joints call is not a piece"
    );
    assert_eq!(estimate.calls_stored, 0, "a piece is not a stored call");
    let text = estimate.render();
    assert!(
        text.contains("finder: 2 piece(s) stored and not run again"),
        "{text}"
    );
}

/// The agent finder's pre-flight plan, kept when the run starts, counts and prices the pieces a
/// resume still has to run.
#[test]
#[serial_test::serial(process_env)]
fn the_finders_pieces_still_to_run_are_counted_and_priced_from_its_plan() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let store = new_run(&repo);
    agent_finder(&store);
    let mut controls = crate::cost_cap::RunControls::default();
    controls.checkpoint.plan = Some(CheckpointPlan {
        pieces: 5,
        per_piece_usd: 0.4,
        joints_usd: 0.1,
        ..CheckpointPlan::default()
    });
    store.arm_checkpoint(&mut controls);
    set_all(&store, PartStatus::Pending, PartStatus::Pending);

    // Nothing stored yet: the pre-flight's cost of one piece.
    let estimate = estimate_of(&store);
    assert_eq!(estimate.finder_pieces_to_run, Some(5.0));
    assert!(
        (estimate.usd - (5.0 * 0.4 + 0.1)).abs() < 1e-9,
        "{estimate:?}"
    );
    let text = estimate.render();
    assert!(
        text.contains("finder: 0 piece(s) stored and not run again; 5 to run"),
        "{text}"
    );
    assert!(
        text.contains("projected at API prices by the pre-flight"),
        "{text}"
    );
    assert!(!estimate_line(&text).contains("$0.00"), "{text}");

    // Two pieces stored: three to run, at the cost of the stored ones.
    store_finder_line(&store, "piece-1", "claude-a", Some(0.3));
    store_finder_line(&store, "piece-2", "claude-a", Some(0.3));
    let estimate = estimate_of(&store);
    assert_eq!(estimate.finder_pieces_to_run, Some(3.0));
    assert!(
        (estimate.usd - (3.0 * 0.3 + 0.1)).abs() < 1e-9,
        "{estimate:?}"
    );
    // The scan is done: no piece is left to run.
    set_all(&store, PartStatus::Done, PartStatus::Pending);
    assert_eq!(estimate_of(&store).finder_pieces_to_run, Some(0.0));
}

/// A resume keeps the plan its run started with: arming it again never replaces it.
#[test]
#[serial_test::serial(process_env)]
fn the_preflight_plan_is_kept_once_and_never_replaced() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let store = new_run(&repo);
    let plan = CheckpointPlan {
        pieces: 4,
        per_piece_usd: 0.25,
        ..CheckpointPlan::default()
    };
    let mut controls = crate::cost_cap::RunControls::default();
    controls.checkpoint.plan = Some(plan.clone());
    store.arm_checkpoint(&mut controls);
    let mut other = crate::cost_cap::RunControls::default();
    other.checkpoint.plan = Some(CheckpointPlan {
        pieces: 9,
        ..CheckpointPlan::default()
    });
    store.arm_checkpoint(&mut other);
    assert_eq!(CheckpointPlan::preflight_of(store.dir()), Some(plan));
}

#[test]
#[serial_test::serial(process_env)]
fn a_stored_reply_with_tokens_and_no_dollar_figure_is_priced_from_its_tokens() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let store = new_run(&repo);
    let model = priced_model();
    store_call(&store, "scan one", PartKind::Scan, good_call(&model, None));
    let expected = crate::llm::usage_cost_usd(
        &model,
        &crate::llm::CallUsage {
            input: Some(1_000_000),
            output: Some(0),
            cache_read: 0,
            cache_creation: 0,
            cache_creation_1h: None,
        },
        crate::llm::PriceBasis::realtime(),
    )
    .unwrap();
    assert!(expected > 0.0);
    assert!((store.stored_usd() - expected).abs() < 1e-9);
}

/// A stored reply that recorded no cost and whose model has no list price cannot be counted. A
/// resume under a spend limit is refused in plain words rather than count it as nothing; with no
/// limit the resume says what the figure leaves out.
#[test]
#[serial_test::serial(process_env)]
fn a_stored_cost_that_cannot_be_priced_refuses_a_resume_under_a_limit() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let store = new_run(&repo);
    store_finder_line(&store, "piece-1", "claude-a", Some(0.5));
    store_finder_line(&store, "piece-2", UNPRICED, None);
    store_call(
        &store,
        "scan one",
        PartKind::Scan,
        good_call(UNPRICED, None),
    );

    let why = store
        .stored_usd_for_limit(Some(5.0))
        .expect_err("the limit cannot count the whole run");
    assert!(
        why.contains("cannot be resumed under its spend limit"),
        "{why}"
    );
    assert!(why.contains("2 stored replies recorded no cost"), "{why}");
    assert!(why.contains(UNPRICED), "{why}");
    assert!(why.contains("Nothing was sent"), "{why}");
    assert!(!why.contains('\u{2014}'), "{why}");
    // With no limit the figure only informs.
    assert_eq!(store.stored_usd_for_limit(None), Ok(0.5));
    let text = estimate_of(&store).render();
    assert!(
        text.contains("the stored calls cost $0.50 when they were made, leaving out what 2 stored replies recorded no cost"),
        "{text}"
    );

    // The cockpit's preview refuses it too, under the limit the run saved.
    store.save_spend_limit(Some(5.0)).unwrap();
    let id = store.run_id();
    drop(store);
    let preview = preview_resume(&id).unwrap();
    assert!(
        preview
            .refusal
            .as_deref()
            .is_some_and(|r| r.contains("cannot be resumed under its spend limit of $5.00")),
        "{:?}",
        preview.refusal
    );
}

/// The finder also keeps marker lines: `<key>#refused` for a piece the model refused and
/// `<key>#split` for one that ended on a stop that repeats. Neither is a finished piece: a resume
/// runs that piece again as two halves (`<key>/a`, `<key>/b`), and a finished half is half a
/// piece, as the cost checkpoint counts it. Every line was paid for, so its cost is still in the
/// stored figure, but a marker's cost stays out of the cost of one piece. The joints call, kept
/// under `joints:<digest>`, is not a piece either.
#[test]
#[serial_test::serial(process_env)]
fn refused_and_split_markers_are_not_finished_pieces_and_a_half_counts_half() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let store = new_run(&repo);
    agent_finder(&store);
    let mut controls = crate::cost_cap::RunControls::default();
    controls.checkpoint.plan = Some(CheckpointPlan {
        pieces: 4,
        per_piece_usd: 0.4,
        joints_usd: 0.1,
        ..CheckpointPlan::default()
    });
    store.arm_checkpoint(&mut controls);
    set_all(&store, PartStatus::Failed, PartStatus::Pending);
    // Attempt 1: p1 came back refused and p3 ended on a stop that repeats; a later attempt
    // finished p1's first half; p2 finished whole.
    store_finder_line(&store, "acme/api#1:0000aaaa#refused", "claude-a", Some(0.1));
    store_finder_line(&store, "acme/api#3:0000cccc#split", "claude-a", Some(0.05));
    store_finder_line(&store, "acme/api#1:0000aaaa/a", "claude-a", Some(0.1));
    store_finder_line(&store, "acme/api#2:0000bbbb", "claude-a", Some(0.2));
    store_finder_line(&store, "joints:0123abcd", "claude-a", Some(0.02));

    let estimate = estimate_of(&store);
    // Every line was paid for.
    assert!((estimate.stored_usd - 0.47).abs() < 1e-9, "{estimate:?}");
    // 1.5 pieces finished (p2 and half of p1), so 2.5 of the plan's 4 are left, priced at the
    // cost of the finished ones ($0.30 for 1.5 pieces, $0.20 each) plus the joints call.
    let text = estimate.render();
    assert!(
        text.contains("finder: 1.5 piece(s) stored and not run again; 2.5 to run"),
        "{text}"
    );
    assert!(
        (estimate.usd - (2.5 * 0.2 + 0.1)).abs() < 1e-9,
        "{estimate:?}"
    );
    assert!(estimate_line(&text).contains("$0.2000 each"), "{text}");
}

/// The product owner's ruling on #576: an estimate nothing can price does not refuse the resume,
/// but under a spend limit the pre-flight says in plain words that the limit is what holds the
/// spend. With no limit it says nothing of a limit.
#[test]
#[serial_test::serial(process_env)]
fn under_a_spend_limit_an_estimate_not_known_says_the_run_stops_at_the_limit() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let store = new_run(&repo);
    store.lock_state().record.estimate_usd = None;
    store_call(&store, "scan one", PartKind::Scan, failed_call());
    set_all(&store, PartStatus::Failed, PartStatus::Pending);

    let text = estimate_of(&store).render();
    assert!(estimate_line(&text).contains("not known"), "{text}");
    assert!(
        !text.contains("The run stops if it reaches your spend limit"),
        "no limit was set:\n{text}"
    );

    // The cockpit's preview, under the limit the run saved.
    store.save_spend_limit(Some(5.0)).unwrap();
    let id = store.run_id();
    drop(store);
    let preview = preview_resume(&id).unwrap();
    assert!(
        preview
            .text
            .contains("Estimate not known. The run stops if it reaches your spend limit."),
        "{}",
        preview.text
    );
    assert_eq!(
        preview.refusal, None,
        "an estimate that is not known does not refuse the resume"
    );
}

/// A stored reply whose cost cannot be worked out is left out of the average the calls owed again
/// are priced at, not counted in it as $0: the "up to" figure stays an upper bound of what the
/// priced replies cost.
#[test]
#[serial_test::serial(process_env)]
fn an_unpriceable_stored_reply_is_left_out_of_the_average_not_counted_as_nothing() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let store = new_run(&repo);
    store.lock_state().record.estimate_usd = None;
    store_call(
        &store,
        "scan one",
        PartKind::Scan,
        good_call("claude-a", Some(1.0)),
    );
    store_call(
        &store,
        "scan two",
        PartKind::Scan,
        good_call(UNPRICED, None),
    );
    store_call(&store, "scan three", PartKind::Scan, failed_call());
    set_all(&store, PartStatus::Failed, PartStatus::Pending);

    let estimate = estimate_of(&store);
    assert_eq!(estimate.calls_stored, 2);
    assert_eq!(estimate.calls_to_send_again, 1);
    assert!(
        estimate
            .basis
            .contains("at the $1.0000 average of the stored ones"),
        "{}",
        estimate.basis
    );
}

/// The plan an agent finder run keeps when its pre-flight priced the stages after the finder
/// (#891): five pieces at $0.40, the joints at $0.10, the group review at $0.30 and the fix stage
/// of `acme/api` at $0.50.
fn plan_with_later_stages() -> CheckpointPlan {
    use crate::cost_checkpoint::LaterStageFigure;
    CheckpointPlan {
        report_checks: Vec::new(),
        pieces: 5,
        per_piece_usd: 0.4,
        joints_usd: 0.1,
        later_stages_usd: 0.8,
        assumed_problems: Some(12),
        later_stages: vec![
            LaterStageFigure {
                kind: PartKind::GroupReview,
                repo: String::new(),
                model: "claude-sonnet-5-5".to_string(),
                usd: Some(0.3),
            },
            LaterStageFigure {
                kind: PartKind::Fix,
                repo: "acme/api".to_string(),
                model: "claude-haiku-5-5".to_string(),
                usd: Some(0.5),
            },
        ],
    }
}

/// An agent finder run under `plan`, every part at `status`.
fn agent_run_under(plan: CheckpointPlan, status: PartStatus) -> (tempfile::TempDir, Arc<RunStore>) {
    let repo = git_repo();
    let store = new_run(&repo);
    agent_finder(&store);
    let mut controls = crate::cost_cap::RunControls::default();
    controls.checkpoint.plan = Some(plan);
    store.arm_checkpoint(&mut controls);
    set_all(&store, status, PartStatus::Pending);
    (repo, store)
}

/// #891: an agent finder run that stored nothing is priced in full from its plan: the finder's
/// pieces, the joints, the group review and the fix stage. Calibration, the alternatives and the
/// detail cost an agent finder run nothing (the finder does that work itself), so the figure is
/// "up to", never "at least", and it names what no figure before the run can count.
#[test]
#[serial_test::serial(process_env)]
fn an_agent_finder_run_that_stored_nothing_is_priced_in_full_from_its_plan() {
    let (_s, _g) = state_dir();
    let (_repo, store) = agent_run_under(plan_with_later_stages(), PartStatus::Pending);
    let estimate = estimate_of(&store);
    assert!(estimate.not_priced.is_empty(), "{estimate:?}");
    assert!(
        (estimate.usd - (5.0 * 0.4 + 0.1 + 0.3 + 0.5)).abs() < 1e-9,
        "{estimate:?}"
    );
    let text = estimate.render();
    let line = estimate_line(&text);
    assert!(line.contains("about $2.90"), "{text}");
    assert!(!line.contains("at least"), "{text}");
    assert!(
        line.contains("acme/api: fix text and group review at $0.80, projected at API prices by the pre-flight"),
        "{text}"
    );
    assert!(
        text.contains(
            "not in this figure: the rule fit judge and the duplicate check (their calls are known \
             only once the finder has named its findings)"
        ),
        "{text}"
    );
    // What remains still lists every part.
    assert!(
        text.contains("acme/api: calibration and estimates (not started)"),
        "{text}"
    );
    assert!(!text.contains('\u{2014}'), "{text}");
}

/// #891: a partly finished agent finder run. The finder is done and so is the fix stage; the
/// group review stored one call before it stopped, so the rest of its figure is what remains.
#[test]
#[serial_test::serial(process_env)]
fn a_partly_finished_agent_finder_run_prices_only_the_stages_left() {
    let (_s, _g) = state_dir();
    let (_repo, store) = agent_run_under(plan_with_later_stages(), PartStatus::Done);
    store.set_part("", PartKind::GroupReview, PartStatus::Failed, None);
    let model = priced_model();
    store_call(
        &store,
        "a group review call",
        PartKind::GroupReview,
        good_call(&model, Some(0.1)),
    );
    let estimate = estimate_of(&store);
    assert_eq!(estimate.finder_pieces_to_run, Some(0.0));
    assert!(estimate.not_priced.is_empty(), "{estimate:?}");
    assert!((estimate.usd - 0.2).abs() < 1e-9, "{estimate:?}");
    let text = estimate.render();
    assert!(estimate_line(&text).contains("about $0.20"), "{text}");
    assert!(
        !text.contains("not in this figure"),
        "the finder is done, so the judge and the duplicate check have run: {text}"
    );

    // A failed fix call is owed again: it is in the fix stage's figure, not priced twice.
    store.set_part("acme/api", PartKind::Fix, PartStatus::Failed, None);
    store_call(&store, "a fix call", PartKind::Fix, failed_call());
    let estimate = estimate_of(&store);
    assert_eq!(estimate.calls_to_send_again, 1);
    assert!((estimate.usd - (0.2 + 0.5)).abs() < 1e-9, "{estimate:?}");
}

/// #891, fail closed: a later stage the pre-flight could not price (no list price for its model)
/// is named as not priced, and a plan kept before the later stages were priced prices none of them:
/// neither reads as free.
#[test]
#[serial_test::serial(process_env)]
fn a_later_stage_with_no_figure_is_named_not_priced() {
    let (_s, _g) = state_dir();
    let mut plan = plan_with_later_stages();
    plan.later_stages[0].usd = None;
    plan.later_stages[0].model = "vendor/unpriced".to_string();
    let (_repo, store) = agent_run_under(plan, PartStatus::Pending);
    let estimate = estimate_of(&store);
    assert_eq!(
        estimate.not_priced,
        ["group review (its model vendor/unpriced has no list price)"]
    );
    assert!(
        (estimate.usd - (5.0 * 0.4 + 0.1 + 0.5)).abs() < 1e-9,
        "{estimate:?}"
    );
    assert!(estimate_line(&estimate.render()).contains("at least $2.60"));

    let (_s2, _g2) = state_dir();
    let older = CheckpointPlan {
        later_stages: Vec::new(),
        later_stages_usd: 0.0,
        assumed_problems: None,
        ..plan_with_later_stages()
    };
    let (_repo, store) = agent_run_under(older, PartStatus::Pending);
    let estimate = estimate_of(&store);
    assert_eq!(estimate.not_priced.len(), 1, "{estimate:?}");
    assert!(
        estimate.not_priced[0].contains("group review")
            && estimate.not_priced[0].contains("acme/api: fix text"),
        "{estimate:?}"
    );
    assert!(
        !estimate.not_priced[0].contains("calibration"),
        "an agent finder run calls no model for calibration: {estimate:?}"
    );
}

/// Review round 1 on #891: a later stage whose stored calls already cost its whole pre-flight
/// figure (the pre-flight under-guessed) still has work left. What is left is not known, so it is
/// named as not priced, never priced at $0.00 under "up to".
#[test]
#[serial_test::serial(process_env)]
fn a_later_stage_that_already_cost_its_figure_is_named_not_priced_never_free() {
    let (_s, _g) = state_dir();
    let (_repo, store) = agent_run_under(plan_with_later_stages(), PartStatus::Done);
    store.set_part("", PartKind::GroupReview, PartStatus::Failed, None);
    let model = priced_model();
    store_call(
        &store,
        "a group review call",
        PartKind::GroupReview,
        good_call(&model, Some(0.4)),
    );
    let estimate = estimate_of(&store);
    assert_eq!(estimate.not_priced.len(), 1, "{estimate:?}");
    assert!(
        estimate.not_priced[0].starts_with("group review ("),
        "{estimate:?}"
    );
    let text = estimate.render();
    let line = estimate_line(&text);
    assert!(!line.contains("up to"), "{text}");
    assert!(
        line.contains("not known") || line.contains("at least"),
        "{text}"
    );
}

/// #1104: a resume scales the stages after the finder by the problems the finder really found,
/// against the problems the pre-flight assumed, as the live cost checkpoint does. The finder
/// finished all five pieces and found 6 of the 12 assumed problems, so the open group review and
/// fix stage are priced at half their pre-flight figures: $0.80 x 6 / 12 = $0.40.
#[test]
#[serial_test::serial(process_env)]
fn resume_scales_later_stages_by_problems_found() {
    let (_s, _g) = state_dir();
    let (_repo, store) = agent_run_under(plan_with_later_stages(), PartStatus::Done);
    store.set_part("", PartKind::GroupReview, PartStatus::Failed, None);
    store.set_part("acme/api", PartKind::Fix, PartStatus::Failed, None);
    for (i, problems) in [2usize, 1, 1, 1, 1].into_iter().enumerate() {
        store_finder_piece_with_problems(
            &store,
            &format!("piece-{}", i + 1),
            "claude-a",
            0.4,
            problems,
        );
    }
    let estimate = estimate_of(&store);
    assert!(estimate.not_priced.is_empty(), "{estimate:?}");
    assert!(
        (estimate.usd - 0.4).abs() < 1e-9,
        "scaled by the 6 problems found against 12 assumed: {estimate:?}"
    );
    assert!(
        estimate.basis.contains("6") && estimate.basis.contains("12"),
        "the basis names the problems found and assumed: {}",
        estimate.basis
    );
    assert!(estimate_line(&estimate.render()).contains("about $0.40"));
}

/// #1104: when the finder finds more problems than the pre-flight assumed, the resume scales the
/// later stages up. It never caps them at the pre-flight figure, which would under-count.
#[test]
#[serial_test::serial(process_env)]
fn resume_with_more_problems_than_assumed_never_under_counts() {
    let (_s, _g) = state_dir();
    let (_repo, store) = agent_run_under(plan_with_later_stages(), PartStatus::Done);
    store.set_part("", PartKind::GroupReview, PartStatus::Failed, None);
    store.set_part("acme/api", PartKind::Fix, PartStatus::Failed, None);
    // 24 problems found against 12 assumed: the $0.80 later stages become $1.60.
    for (i, problems) in [5usize, 5, 5, 5, 4].into_iter().enumerate() {
        store_finder_piece_with_problems(
            &store,
            &format!("piece-{}", i + 1),
            "claude-a",
            0.4,
            problems,
        );
    }
    let estimate = estimate_of(&store);
    assert!(estimate.not_priced.is_empty(), "{estimate:?}");
    assert!(
        (estimate.usd - 1.6).abs() < 1e-9,
        "more problems than assumed scales the later stages up: {estimate:?}"
    );
    assert!(estimate.usd > 0.8, "{estimate:?}");
    assert!(estimate_line(&estimate.render()).contains("about $1.60"));
}

/// #1104, fail closed: a stored finder piece written before the problem count was recorded does
/// not scale the later stages to nothing. The pre-flight figure stands.
#[test]
#[serial_test::serial(process_env)]
fn resume_without_a_stored_problem_count_keeps_the_preflight_figure() {
    let (_s, _g) = state_dir();
    let (_repo, store) = agent_run_under(plan_with_later_stages(), PartStatus::Done);
    store.set_part("", PartKind::GroupReview, PartStatus::Failed, None);
    store_finder_line(&store, "piece-1", "claude-a", Some(0.4));
    let estimate = estimate_of(&store);
    assert!(estimate.not_priced.is_empty(), "{estimate:?}");
    assert!(
        (estimate.usd - 0.3).abs() < 1e-9,
        "the pre-flight group review figure stands: {estimate:?}"
    );
    assert!(
        !estimate.basis.contains("scaled"),
        "no problem count was recorded: {}",
        estimate.basis
    );
}

/// #1104: the resume estimate and the live cost checkpoint give the same later stage figure for
/// the same problems found, planned pieces and done pieces. Here the finder is open with 3 of 5
/// pieces finished and 9 problems found, scaled to 15 over the 5 planned pieces against 12
/// assumed: $0.80 x 15 / 12 = $1.00.
#[test]
#[serial_test::serial(process_env)]
fn resume_and_live_checkpoint_give_the_same_later_stage_figure() {
    let (_s, _g) = state_dir();
    let mut plan = plan_with_later_stages();
    plan.per_piece_usd = 0.25;
    plan.joints_usd = 0.0;
    let (_repo, store) = agent_run_under(plan, PartStatus::Pending);
    for i in 0..3 {
        store_finder_piece_with_problems(&store, &format!("piece-{}", i + 1), "claude-a", 0.25, 3);
    }
    let estimate = estimate_of(&store);
    let live_later =
        crate::cost_checkpoint::projected_total(&crate::cost_checkpoint::ProjectionInput {
            later_stages_usd: 0.8,
            assumed_problems: Some(12),
            problems_found: 9,
            pieces_done: 3.0,
            pieces_planned: 5.0,
            ..Default::default()
        });
    let finder_left = 2.0 * 0.25;
    assert!(
        (live_later - 1.0).abs() < 1e-9,
        "the live checkpoint scales to $1.00: {live_later}"
    );
    assert!(
        (estimate.usd - finder_left - live_later).abs() < 1e-9,
        "resume later figure {} matches live {live_later}: {estimate:?}",
        estimate.usd - finder_left
    );
}

/// #1104 round 2: while the finder is open, the basis states the real count and the projection
/// separately, in whole numbers.
#[test]
#[serial_test::serial(process_env)]
fn resume_basis_names_the_real_count_and_the_projection_while_the_finder_is_open() {
    let (_s, _g) = state_dir();
    let (_repo, store) = agent_run_under(plan_with_later_stages(), PartStatus::Pending);
    for i in 0..3 {
        store_finder_piece_with_problems(&store, &format!("piece-{}", i + 1), "claude-a", 0.4, 3);
    }
    let estimate = estimate_of(&store);
    assert!(
        estimate
            .basis
            .contains("9 problems found in 3 of 5 pieces, about 15 expected, against 12 assumed"),
        "the basis states the real count and the projection separately: {}",
        estimate.basis
    );
}

/// #1104 round 2: a later stage whose stored calls already cost at or above its scaled figure
/// reads "not priced" with the true reason, never a $0 remaining figure.
#[test]
#[serial_test::serial(process_env)]
fn a_later_stage_paid_more_than_its_scaled_figure_is_named_not_priced() {
    let (_s, _g) = state_dir();
    let (_repo, store) = agent_run_under(plan_with_later_stages(), PartStatus::Done);
    store.set_part("", PartKind::GroupReview, PartStatus::Failed, None);
    for (i, problems) in [2usize, 1, 1, 1, 1].into_iter().enumerate() {
        store_finder_piece_with_problems(
            &store,
            &format!("piece-{}", i + 1),
            "claude-a",
            0.4,
            problems,
        );
    }
    let model = priced_model();
    // The group review's $0.30 scales to $0.15 with 6 problems against 12 assumed. Stored calls
    // of $0.20 already cost more than the scaled figure.
    store_call(
        &store,
        "a group review call",
        PartKind::GroupReview,
        good_call(&model, Some(0.2)),
    );
    let reason = "group review (it has already cost more than the scaled figure, so what is left \
                  cannot be estimated)";
    let estimate = estimate_of(&store);
    assert_eq!(estimate.not_priced, [reason], "{estimate:?}");
    let text = estimate.render();
    assert!(text.contains(reason), "{text}");
    assert!(!estimate_line(&text).contains("$0.00"), "{text}");

    // At the scaled figure exactly ($0.15) it is still not priced.
    let (_s2, _g2) = state_dir();
    let (_repo2, store2) = agent_run_under(plan_with_later_stages(), PartStatus::Done);
    store2.set_part("", PartKind::GroupReview, PartStatus::Failed, None);
    for (i, problems) in [2usize, 1, 1, 1, 1].into_iter().enumerate() {
        store_finder_piece_with_problems(
            &store2,
            &format!("piece-{}", i + 1),
            "claude-a",
            0.4,
            problems,
        );
    }
    store_call(
        &store2,
        "a group review call",
        PartKind::GroupReview,
        good_call(&model, Some(0.15)),
    );
    let estimate = estimate_of(&store2);
    assert_eq!(estimate.not_priced, [reason], "{estimate:?}");
}

/// #1104 round 2: while the finder is open and has found no problem yet, the later stages keep
/// the pre-flight assumption; there is no data to scale from yet.
#[test]
#[serial_test::serial(process_env)]
fn a_finder_open_with_no_problems_found_keeps_the_preflight_later_stage_figure() {
    let (_s, _g) = state_dir();
    let (_repo, store) = agent_run_under(plan_with_later_stages(), PartStatus::Pending);
    for i in 0..3 {
        store_finder_piece_with_problems(&store, &format!("piece-{}", i + 1), "claude-a", 0.4, 0);
    }
    let estimate = estimate_of(&store);
    assert!(estimate.not_priced.is_empty(), "{estimate:?}");
    assert!(
        (estimate.usd - (2.0 * 0.4 + 0.1 + 0.8)).abs() < 1e-9,
        "later stages stay at the pre-flight $0.80: {estimate:?}"
    );
    assert!(
        estimate
            .basis
            .contains("0 problems found in 3 of 5 pieces so far"),
        "{}",
        estimate.basis
    );
    let live_later =
        crate::cost_checkpoint::projected_total(&crate::cost_checkpoint::ProjectionInput {
            later_stages_usd: 0.8,
            assumed_problems: Some(12),
            problems_found: 0,
            pieces_done: 3.0,
            pieces_planned: 5.0,
            ..Default::default()
        });
    assert!(
        (live_later - 0.8).abs() < 1e-9,
        "the live checkpoint also keeps the pre-flight figure: {live_later}"
    );
}

/// #1104 round 2: once the finder is finished and found no problems, a later stage with no
/// stored calls is not needed and shows no dollar figure.
#[test]
#[serial_test::serial(process_env)]
fn a_finished_finder_with_no_problems_makes_a_later_stage_not_needed() {
    let (_s, _g) = state_dir();
    let (_repo, store) = agent_run_under(plan_with_later_stages(), PartStatus::Done);
    store.set_part("", PartKind::GroupReview, PartStatus::Failed, None);
    for i in 0..5 {
        store_finder_piece_with_problems(&store, &format!("piece-{}", i + 1), "claude-a", 0.4, 0);
    }
    let estimate = estimate_of(&store);
    assert_eq!(
        estimate.not_priced,
        ["group review (not needed: the finder found no problems)"],
        "{estimate:?}"
    );
    let text = estimate.render();
    assert!(
        text.contains("not needed: the finder found no problems"),
        "{text}"
    );
    assert!(!text.contains("$0.00"), "{text}");
}

/// #1104 round 2: fractional finished pieces scale as the fraction they are, with no rounding up
/// to a whole piece. 4.5 of 5 pieces finished with 9 problems found projects 10 problems over the
/// 5 planned pieces, against 12 assumed: $0.80 x 10 / 12 = $0.6667.
#[test]
#[serial_test::serial(process_env)]
fn resume_scales_fractional_pieces_without_rounding_up() {
    let (_s, _g) = state_dir();
    let mut plan = plan_with_later_stages();
    plan.joints_usd = 0.0;
    let (_repo, store) = agent_run_under(plan, PartStatus::Pending);
    for i in 0..4 {
        store_finder_piece_with_problems(&store, &format!("piece-{}", i + 1), "claude-a", 0.4, 2);
    }
    store_finder_piece_with_problems(&store, "piece-5/a", "claude-a", 0.2, 1);
    let estimate = estimate_of(&store);
    assert_eq!(estimate.finder_pieces_stored, 4.5, "{estimate:?}");
    // Half a piece left at $0.40 plus the later stages at $0.80 x 10 / 12.
    let expected = 0.5 * 0.4 + 0.8 * 10.0 / 12.0;
    assert!(
        (estimate.usd - expected).abs() < 1e-9,
        "4.5 of 5 pieces scales to 10 expected problems: {estimate:?}"
    );
}

/// #1104 round 2: the writer's [`StoredPiece`] and the reader's `line_problems` share one type,
/// so a real stored piece's problem count reads back. A line without the count reads as unknown,
/// never zero.
#[test]
fn a_stored_piece_problem_count_reads_back_through_line_problems() {
    let stored = StoredPiece {
        runs: Vec::new(),
        problems: Some(7),
        discarded: None,
        unused: None,
    };
    let text = serde_json::to_string(&stored).unwrap();
    assert_eq!(crate::run_store::resume_cost::line_problems(&text), Some(7));
    let old = StoredPiece {
        runs: Vec::new(),
        problems: None,
        discarded: None,
        unused: None,
    };
    let text = serde_json::to_string(&old).unwrap();
    assert_eq!(crate::run_store::resume_cost::line_problems(&text), None);
}

/// #1104 round 3: the finder is finished only when its Scan part is done, not when the stored
/// pieces merely reach the plan. Stored pieces at or above the plan with the Scan part still open
/// must not scale the later stages to zero or call them "not needed".
#[test]
#[serial_test::serial(process_env)]
fn a_finder_with_pieces_at_the_plan_while_scan_is_open_is_not_finished() {
    let (_s, _g) = state_dir();
    let (_repo, store) = agent_run_under(plan_with_later_stages(), PartStatus::Pending);
    for i in 0..7 {
        store_finder_piece_with_problems(&store, &format!("piece-{}", i + 1), "claude-a", 0.4, 0);
    }
    let estimate = estimate_of(&store);
    assert!(estimate.not_priced.is_empty(), "{estimate:?}");
    assert!(
        !estimate.not_priced.iter().any(|n| n.contains("not needed")),
        "the Scan part is still open: {estimate:?}"
    );
    assert!(
        (estimate.usd - (0.1 + 0.8)).abs() < 1e-9,
        "the later stages keep the pre-flight $0.80 and the joints $0.10: {estimate:?}"
    );
    assert!(
        estimate.basis.contains(
            "0 problems found in 7 of 5 pieces so far, so the pre-flight assumption of 12 stands"
        ),
        "the basis keeps the pre-flight assumption while the Scan part is open: {}",
        estimate.basis
    );
    assert!(
        !estimate.render().contains("not needed"),
        "{}",
        estimate.render()
    );
}

/// #1104 round 3: a later stage whose scaled figure leaves less than a cent with nothing paid on
/// it still has work left, so it reads "not priced" with the true reason, never $0.00. Assumed
/// 1000 problems and 1 found in 1 of 5 pieces projects 5 problems: the group review's $0.30
/// scales to $0.0015.
#[test]
#[serial_test::serial(process_env)]
fn a_scaled_later_stage_below_a_cent_with_nothing_paid_is_named_not_priced() {
    let (_s, _g) = state_dir();
    let mut plan = plan_with_later_stages();
    plan.assumed_problems = Some(1000);
    let (_repo, store) = agent_run_under(plan, PartStatus::Done);
    store.set_part("", PartKind::GroupReview, PartStatus::Failed, None);
    store_finder_piece_with_problems(&store, "piece-1", "claude-a", 0.02, 1);
    let reason = "group review (the scaled figure leaves less than a cent, so what is left cannot \
                  be estimated)";
    let estimate = estimate_of(&store);
    assert_eq!(estimate.not_priced, [reason], "{estimate:?}");
    let text = estimate.render();
    assert!(text.contains(reason), "{text}");
    assert!(!estimate_line(&text).contains("$0.00"), "{text}");
}

/// #926: the batch gate on an agent finder resume counts the finder's pieces still to run at the
/// cost of the stored ones, not the joints estimate or the later stages' pre-flight figures. The
/// full-size rehearsal's resume under a limit just above what is spent keeps its fix batches and
/// pauses at the group review's own stage check.
#[test]
#[serial_test::serial(process_env)]
fn the_batch_hint_on_an_agent_finder_resume_counts_only_the_pieces_still_to_run() {
    let (_s, _g) = state_dir();
    let (_repo, store) = agent_run_under(plan_with_later_stages(), PartStatus::Pending);
    let model = priced_model();
    store_finder_line(&store, "piece-a", &model, Some(0.25));
    store_finder_line(&store, "piece-b", &model, Some(0.25));
    let estimate = estimate_of(&store);
    assert_eq!(estimate.finder_pieces_to_run, Some(3.0));
    assert!(
        (estimate.usd - (0.75 + 0.10 + 0.80)).abs() < 1e-9,
        "the shown estimate still prices the joints and the later stages: {estimate:?}"
    );
    let hint = store
        .resume_batch_hint(Some(5.0), true)
        .unwrap()
        .expect("a saved estimate gives a hint");
    // Stored 0.50 plus 3 pieces at 0.25 each: no joints and no later stages.
    assert!((hint - 1.25).abs() < 1e-9, "{hint}");
}

/// #926: with no stored piece the finder's pieces still to run are priced at the plan's
/// per-piece figure.
#[test]
#[serial_test::serial(process_env)]
fn the_batch_hint_on_an_agent_finder_resume_with_no_stored_piece_uses_the_plan() {
    let (_s, _g) = state_dir();
    let (_repo, store) = agent_run_under(plan_with_later_stages(), PartStatus::Pending);
    let estimate = estimate_of(&store);
    assert_eq!(estimate.finder_pieces_to_run, Some(5.0));
    assert!(
        (estimate.usd - (2.0 + 0.10 + 0.80)).abs() < 1e-9,
        "{estimate:?}"
    );
    let hint = store
        .resume_batch_hint(Some(5.0), true)
        .unwrap()
        .expect("a saved estimate gives a hint");
    assert!((hint - 2.0).abs() < 1e-9, "{hint}");
}

/// #926: once the finder is done, no finder piece remains for the gate to count, so the later
/// stages' batches are left to their own stage checks.
#[test]
#[serial_test::serial(process_env)]
fn the_batch_hint_on_an_agent_finder_resume_with_the_finder_done_counts_no_piece() {
    let (_s, _g) = state_dir();
    let (_repo, store) = agent_run_under(plan_with_later_stages(), PartStatus::Done);
    store.set_part("", PartKind::GroupReview, PartStatus::Failed, None);
    store.set_part("acme/api", PartKind::Fix, PartStatus::Failed, None);
    let estimate = estimate_of(&store);
    assert_eq!(estimate.finder_pieces_to_run, Some(0.0));
    assert!((estimate.usd - 0.80).abs() < 1e-9, "{estimate:?}");
    let hint = store
        .resume_batch_hint(Some(5.0), true)
        .unwrap()
        .expect("a saved estimate gives a hint");
    assert!(hint.abs() < 1e-9, "{hint}");
}

/// The four estimate changes on one made-up project: the pre-flight prices every stage, the
/// saved plan carries those figures and a resume of a run that stored nothing, which is what the
/// saved inspection offer shows, reads the same number.
#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn a_saved_inspection_that_stored_nothing_offers_the_preflight_number() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    for i in 0..40 {
        std::fs::write(
            repo.path().join(format!("module_{i}.rs")),
            "pub fn handler(input: &str) -> String { input.to_string() }\n".repeat(40),
        )
        .unwrap();
    }
    let sources = vec![("acme/api".to_string(), repo.path().to_path_buf())];
    let selected = vec![crate::onboard::SelectedRule {
        id: "unchecked-input".to_string(),
        directive: "Every input must be checked before it is used.".to_string(),
        repos: Vec::new(),
    }];
    let mut controls = crate::cost_cap::RunControls {
        finder: crate::ai_audit::agent_finder::FinderChoice::Agent,
        ..Default::default()
    };
    let preflight = crate::preflight::new_run_preflight(
        &controls,
        &sources,
        &selected,
        None,
        &crate::preflight::NewRunCalls {
            backend: crate::llm::ProjectBackend::Api,
            batch: false,
            model: None,
            calibration_model: None,
            incremental: false,
            stage_efforts: Default::default(),
        },
    )
    .await
    .unwrap();
    let shown = preflight.estimate_usd.expect("every model is priced");

    let store = new_run(&repo);
    agent_finder(&store);
    controls.checkpoint.plan = preflight.plan;
    store.arm_checkpoint(&mut controls);
    set_all(&store, PartStatus::Pending, PartStatus::Pending);

    let estimate = estimate_of(&store);
    assert!(estimate.not_priced.is_empty(), "{estimate:?}");
    assert!(
        (estimate.usd - shown).abs() < 1e-9,
        "the resume reads {} and the pre-flight showed {shown}: {estimate:?}",
        estimate.usd
    );
    let (id, root) = (
        store.run_id(),
        store.dir().parent().expect("the runs folder").to_path_buf(),
    );
    drop(store);
    let listed = super::list_inspections_in(&root, |_| true)
        .into_iter()
        .find(|i| i.id == id)
        .expect("the saved inspection is listed")
        .estimate_usd;
    assert!(
        (listed - shown).abs() < 1e-9,
        "the saved offer reads {listed} and the pre-flight showed {shown}"
    );
}

/// [`plan_with_later_stages`] with the report-wide checks a pre-flight keeps.
fn plan_with_report_checks(rule_fit: Option<f64>) -> CheckpointPlan {
    use crate::cost_checkpoint::{ReportCheck, ReportCheckFigure};
    let check = |check, model: &str, usd| ReportCheckFigure {
        check,
        model: model.to_string(),
        usd,
    };
    CheckpointPlan {
        later_stages_usd: 0.8,
        report_checks: vec![
            check(ReportCheck::RuleFit, UNPRICED, rule_fit),
            check(ReportCheck::DuplicateCheck, "claude-sonnet-5-5", Some(0.2)),
            check(ReportCheck::CloneJudge, "claude-sonnet-5-5", Some(0.1)),
        ],
        ..plan_with_later_stages()
    }
}

/// Pieces 5 at $0.40 and joints $0.10, group review $0.30, fix $0.50, rule fit $0.40, duplicate
/// check $0.20 and the clone judge $0.10.
#[test]
#[serial_test::serial(process_env)]
fn the_report_checks_are_counted_while_their_work_is_owed() {
    let (_s, _g) = state_dir();
    let (_repo, store) = agent_run_under(plan_with_report_checks(Some(0.4)), PartStatus::Pending);
    let estimate = estimate_of(&store);
    assert!((estimate.usd - 3.6).abs() < 1e-9, "{estimate:?}");
    assert!(estimate.not_in_figure.is_empty(), "{estimate:?}");
    let text = estimate.render();
    assert!(
        text.contains("the rule fit judge") && text.contains("the clone judge"),
        "{text}"
    );

    // A finder piece is stored: the clone judge, which runs before the finder, has run.
    store_finder_piece_with_problems(&store, "p1", &priced_model(), 0.4, 3);
    let after_one = estimate_of(&store);
    assert!(
        !after_one.basis.contains("the clone judge"),
        "{after_one:?}"
    );
    assert!(
        after_one.basis.contains("the duplicate check"),
        "{after_one:?}"
    );
}

#[test]
#[serial_test::serial(process_env)]
fn a_report_check_with_no_list_price_is_named_and_never_counted_as_free() {
    let (_s, _g) = state_dir();
    let (_repo, store) = agent_run_under(plan_with_report_checks(None), PartStatus::Pending);
    let estimate = estimate_of(&store);
    assert!((estimate.usd - 3.2).abs() < 1e-9, "{estimate:?}");
    assert_eq!(
        estimate.not_priced,
        vec![format!(
            "the rule fit judge (its model {UNPRICED} has no list price)"
        )]
    );
    assert!(estimate.render().contains("at least $3.20"), "{estimate:?}");
}

/// Store a call of a report-wide check as the run's journal records one, its check read from the
/// request's own system prompt.
fn store_check_call(store: &Arc<RunStore>, system: String, entry: CallEntry) {
    let req = LlmRequest {
        system: Some(system),
        ..LlmRequest::new("Repository: acme/api")
    };
    super::journal::record_for_test(store, &req, entry);
}

/// The pre-flight's report-wide checks beside [`plan_with_later_stages`].
fn plan_with_checks(checks: &[(ReportCheck, f64)]) -> CheckpointPlan {
    let mut plan = plan_with_later_stages();
    plan.report_checks = checks
        .iter()
        .map(|(check, usd)| ReportCheckFigure {
            check: *check,
            model: "claude-haiku-5-5".to_string(),
            usd: Some(*usd),
        })
        .collect();
    plan
}

/// The five planned pieces, with the 12 problems the plan assumes, so nothing is rescaled.
fn store_every_piece(store: &RunStore) {
    for (i, problems) in [8usize, 1, 1, 1, 1].into_iter().enumerate() {
        let key = format!("piece-{}", i + 1);
        store_finder_piece_with_problems(store, &key, "claude-a", 0.4, problems);
    }
}

/// The run stopped in the group review: the finder and the rule fit judge are done and paid, so
/// only the group review and the duplicate check are left.
#[test]
#[serial_test::serial(process_env)]
fn a_paid_rule_fit_judge_is_not_counted_again_after_a_group_review_failure() {
    let (_s, _g) = state_dir();
    let plan = plan_with_checks(&[
        (ReportCheck::RuleFit, 0.4),
        (ReportCheck::DuplicateCheck, 0.2),
    ]);
    let (_repo, store) = agent_run_under(plan, PartStatus::Done);
    store.set_part("", PartKind::GroupReview, PartStatus::Failed, None);
    store_every_piece(&store);
    store_check_call(
        &store,
        crate::rule_fit::judge::system_prompt(),
        good_call(&priced_model(), Some(0.1)),
    );
    store_call(
        &store,
        "the group review",
        PartKind::GroupReview,
        failed_call(),
    );
    let estimate = estimate_of(&store);
    assert!(
        !estimate.basis.contains("the rule fit judge"),
        "the judge is done and paid: {}",
        estimate.basis
    );
    assert!(
        estimate.basis.contains("the duplicate check"),
        "{}",
        estimate.basis
    );
    assert!(
        (estimate.usd - 0.5).abs() < 1e-9,
        "the group review and the duplicate check: {estimate:?}"
    );
}

/// A judge stopped halfway, before the group review began: what it paid comes off its figure,
/// whether it was a call that names rules or the check of one.
#[test]
#[serial_test::serial(process_env)]
fn a_rule_fit_judge_stopped_halfway_is_counted_less_what_it_paid() {
    for system in [
        crate::rule_fit::judge::system_prompt(),
        crate::rule_fit::judge::check_system_prompt(),
    ] {
        rule_fit_stopped_halfway(system);
    }
}

fn rule_fit_stopped_halfway(system: String) {
    let (_s, _g) = state_dir();
    let plan = plan_with_checks(&[(ReportCheck::RuleFit, 0.4)]);
    let (_repo, store) = agent_run_under(plan, PartStatus::Done);
    store.set_part("", PartKind::GroupReview, PartStatus::Pending, None);
    store_every_piece(&store);
    store_check_call(&store, system, good_call(&priced_model(), Some(0.1)));
    let estimate = estimate_of(&store);
    assert!(
        (estimate.usd - 0.6).abs() < 1e-9,
        "0.3 group review and 0.4 less 0.1 for the judge: {estimate:?}"
    );
}

/// The clone judge ran and no finder piece is stored: what it paid comes off its figure.
#[test]
#[serial_test::serial(process_env)]
fn a_clone_judge_that_ran_is_not_counted_in_full_again() {
    let (_s, _g) = state_dir();
    let plan = plan_with_checks(&[(ReportCheck::CloneJudge, 0.2)]);
    let (_repo, store) = agent_run_under(plan, PartStatus::Pending);
    let whole = estimate_of(&store);
    store_check_call(
        &store,
        format!(
            "{} and the rest of its question",
            crate::onboard::clone_advisory::prompt::JUDGE_SYSTEM_PREFIX
        ),
        good_call(&priced_model(), Some(0.2)),
    );
    let after = estimate_of(&store);
    assert!(!after.basis.contains("the clone judge"), "{}", after.basis);
    assert!(
        (whole.usd - after.usd - 0.2).abs() < 1e-9,
        "{whole:?}\n{after:?}"
    );
}

/// #1124: the saved listing says each run's remaining cost as known, at least, or not known, by
/// the rule the resume plan prints. The offer on the scan screen then never shows a dollar figure
/// the plan calls not known. Three runs, one of each kind, in one state folder.
#[test]
#[serial_test::serial(process_env)]
fn the_saved_listing_says_known_at_least_or_not_known_as_the_resume_plan_does() {
    let (_s, _g) = state_dir();

    // Known: the run's own pre-flight figure prices all the work left.
    let repo = git_repo();
    let known = new_run(&repo);
    known.lock_state().record.estimate_usd = Some(10.0);
    known.persist().unwrap();
    store_call(&known, "scan one", PartKind::Scan, failed_call());
    set_all(&known, PartStatus::Failed, PartStatus::Pending);

    // Not known: nothing prices the work left.
    let unknown = new_run(&repo);
    unknown.lock_state().record.estimate_usd = None;
    unknown.persist().unwrap();
    store_call(&unknown, "scan one", PartKind::Scan, failed_call());
    set_all(&unknown, PartStatus::Failed, PartStatus::Pending);

    // At least: a later stage has no figure, the others are priced (the lower bound is 2.60).
    let mut partial_plan = plan_with_later_stages();
    partial_plan.later_stages[0].usd = None;
    partial_plan.later_stages[0].model = UNPRICED.to_string();
    let (_partial_repo, partial) = agent_run_under(partial_plan, PartStatus::Pending);

    let ids = [
        known.record().run_id,
        unknown.record().run_id,
        partial.record().run_id,
    ];
    drop((known, unknown, partial));

    let rows = crate::run_store::list_inspections_in(&crate::run_store::runs_dir(), |_| true);
    let row = |id: &str| {
        let found = rows
            .iter()
            .find(|r| r.id == id)
            .unwrap_or_else(|| panic!("the run {id} is listed: {rows:?}"));
        serde_json::to_value(found).expect("the row serializes")
    };
    let (known_row, unknown_row, partial_row) = (row(&ids[0]), row(&ids[1]), row(&ids[2]));
    assert_eq!(known_row["estimate_kind"], "known", "{known_row}");
    assert_eq!(unknown_row["estimate_kind"], "not_known", "{unknown_row}");
    assert_eq!(partial_row["estimate_kind"], "at_least", "{partial_row}");
    // The partial run's figure is the priced lower bound, not zero.
    let lower = partial_row["estimate_usd"].as_f64().expect("a figure");
    assert!((lower - 2.6).abs() < 1e-9, "{partial_row}");
}

/// Found by the first full click-through: a finder piece failed after it had cost money, and "Run
/// what remains" counted only the finished pieces against the limit.
#[test]
#[serial_test::serial(process_env)]
fn a_resume_counts_what_a_failed_piece_cost_against_the_limit() {
    use crate::ai_audit::UsageMeter;
    let paid = |cost: f64| crate::llm::LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
        text: String::new(),
        model: "claude-a".to_string(),
        backend: "api".to_string(),
        cost_usd: Some(cost),
        input_tokens: Some(1_000),
        output_tokens: Some(100),
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated: false,
    };
    let meter_of = |store: &RunStore, stored_spend_usd: f64| {
        let mut controls = crate::cost_cap::RunControls {
            max_cost_usd: Some(5.0),
            stored_spend_usd,
            ..Default::default()
        };
        store.arm_checkpoint(&mut controls);
        UsageMeter::with_controls(controls)
    };
    let finder = crate::stage_telemetry::Stage::Finder;
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let store = new_run(&repo);
    agent_finder(&store);
    let first = meter_of(&store, 0.0);
    first.record_stage(finder, &paid(1.5));
    store_finder_line(&store, "piece-1", "claude-a", Some(1.5));
    // The second piece costs $2 and fails: nothing of it is stored.
    first.record_stage(finder, &paid(2.0));

    assert!((store.stored_usd() - 1.5).abs() < 1e-9);
    let counted = store.stored_usd_for_limit(Some(5.0)).unwrap();
    assert!((counted - 3.5).abs() < 1e-6, "{counted}");
    let text = estimate_of(&store).render();
    assert!(
        text.contains("the stored calls cost $1.50")
            && text.contains("up to $2.00 more went to calls"),
        "{text}"
    );

    // The resume replays the stored piece, pays $1 and fails again: every dollar still counts once.
    let second = meter_of(&store, counted);
    second.record_resumed(finder, &paid(1.5));
    assert!((second.limit_spend_usd() - 3.5).abs() < 1e-6);
    second.record_stage(finder, &paid(1.0));
    assert!((second.limit_spend_usd() - 4.5).abs() < 1e-6);
    let counted = store.stored_usd_for_limit(Some(5.0)).unwrap();
    assert!((counted - 4.5).abs() < 1e-6, "{counted}");
    assert!(!second.cap_reached());
    second.record_stage(finder, &paid(0.5));
    assert!(second.cap_reached(), "the whole run reached the limit");
}

/// A run saved before the spend was written down reads as it did, and the figure never goes down.
#[test]
#[serial_test::serial(process_env)]
fn a_run_with_no_kept_spend_counts_its_stored_replies() {
    use crate::cost_checkpoint::{RunSpend, RUN_SPEND_FILE};
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let store = new_run(&repo);
    agent_finder(&store);
    store_finder_line(&store, "piece-1", "claude-a", Some(1.5));
    assert_eq!(store.stored_usd_for_limit(Some(5.0)), Ok(1.5));
    assert!(estimate_of(&store)
        .render()
        .contains("a spend limit counts it\n"));

    std::fs::write(store.dir().join(RUN_SPEND_FILE), "not json").unwrap();
    assert_eq!(store.stored_usd_for_limit(Some(5.0)), Ok(1.5));
    RunSpend::keep(store.dir(), 4.0);
    RunSpend::keep(store.dir(), 3.0);
    RunSpend::keep(store.dir(), f64::NAN);
    assert_eq!(RunSpend::of(store.dir()), Some(4.0));
    assert_eq!(store.stored_usd_for_limit(Some(5.0)), Ok(4.0));
}
