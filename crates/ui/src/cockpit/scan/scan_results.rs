//! The scan results component.

use super::*;
use crate::cockpit::long_text::{FoldedBlock, LongList, LongText, RuleWords, WholeList};
use crate::cockpit::settings_overlay::OpenTheSetting;
use crate::delivery_notice::Delivery;
use camerata_ui_core::inspection_views::{view_to_show, InspectionView, ViewCounts};
use camerata_ui_core::project_inspection;

/// Whether the triage button for `st` is the lit one. The Rule options view is one more view of
/// the same switch, so while it is open no triage view is lit.
pub(in crate::cockpit) fn triage_tab_active(
    current: TriageState,
    st: TriageState,
    rule_options_open: bool,
) -> bool {
    current == st && !rule_options_open
}

/// Why the pre-flight lets nothing start, when it says so.
fn refusal_of(state: PreflightState) -> Option<String> {
    match state {
        PreflightState::Ready { start_refusal, .. } => start_refusal,
        PreflightState::Failed(why) => Some(why),
        PreflightState::Loading | PreflightState::Refused { .. } => None,
        // The refusal was for the plan before the change.
        PreflightState::Changed { .. } => None,
    }
}

/// Said when a changed setting got no answer for so long that nothing is planned or started.
const SETTING_ON_ITS_WAY: &str =
    "A change that was just made is still being saved, so nothing was \
     started. Look in the settings that it is there, then work out the pre-flight again.";

/// Said when **Start** is pressed while a change is on its way. Most of them change the run, so it
/// promises no start.
const START_WAITS: &str =
    "A change is still being saved, so nothing has started yet. Stay on this \
     page: if the change is for this run, the pre-flight has to be worked out again first.";

/// Said when the wait ended with an old plan, for a person who looked away meanwhile.
const RUN_CHANGED_MEANWHILE: &str = "What this run is made with changed, so nothing was started. \
     Work out the pre-flight again.";

/// The html id of the button that shows the one table: Queue, or the old screens' Review button.
const REVIEW_OPEN_ID: &str = "review-open";

/// The `data-control` mark of the **Retry** that reads the decision store again.
pub(in crate::cockpit) const DECISIONS_RETRY_CONTROL: &str = "decisions-retry";

/// Waits for the decisions that are on their way, and says for which project and whether the server
/// has every one: only then may the saved draft be thrown away.
async fn decisions_are_stored(
    desk: Option<DecisionDesk>,
    given: Option<String>,
    folder: &AppFolder,
    writes: &crate::cockpit::tree::WritesOut,
    shown: Signal<std::collections::HashMap<String, Disposition>>,
) -> (String, bool) {
    let project = match &desk {
        Some(desk) => desk.project_id().await,
        None => project_of(given, folder).await.unwrap_or_default(),
    };
    // A decision of the table is in the queue only when it got no answer.
    let over = writes.over(&project, super::exports::WRITES_WAIT).await;
    let stored = over && !desk.is_some_and(|desk| desk.holds_alone(shown));
    (project, stored)
}

/// Renders one brownfield scan's results: the audit summary, the findings table,
/// and the proposed-rules table. Keyed by the parent so a new scan remounts the
/// chorale tables with fresh rows.
///
/// `project` is the project the scan is of, blank when none is open. Everything these results start,
/// show and save is that project's, whichever one the server has open later. The server is asked
/// when it is not given.
#[component]
pub(in crate::cockpit) fn ScanResults(report: ScanReportView, project: Option<String>) -> Element {
    let app_folder = use_app_folder_copy();
    let project_here = use_signal(|| project);
    // What is saved is the report as it came; `report` is what this version shows of it.
    let scan = report;
    let report = scan.clone().without_switched_off_proposals();
    // Phase 2 audit result (findings against the selected rules); None until the
    // architect picks rules and runs the audit.
    // It is the project's, kept above the page with everything else about the run (`RunSession`).
    let run = use_kept::<RunSession>(project_here.peek().as_deref());
    let proposal = proposal_key(&scan);
    // What was decided, ticked and typed on these results, kept above the page as well.
    let kept = use_kept::<ReviewSession>(project_here.peek().as_deref());
    use_hook(|| {
        run.take_up(&proposal);
        kept.take_up(&proposal, &report);
    });
    let review_now = kept.now;
    let leaving = kept.clone();
    use_drop(move || leaving.leave());
    let mut audit = run.audit;
    // The inspection this screen shows, for what has to replace it from outside the screen's own
    // flow (the click tests swap it, as a new inspection does).
    use_context_provider(|| InspectionSignal(audit));
    // Tell the screen above whether this one holds an inspection's report (#1188), and that it no
    // longer does once it goes.
    let result_flag = try_use_context::<ResultOnScreen>();
    use_effect(move || {
        if let Some(ResultOnScreen(mut on_screen)) = result_flag {
            on_screen.set(audit().is_some());
        }
    });
    use_drop(move || {
        if let Some(ResultOnScreen(mut on_screen)) = result_flag {
            on_screen.set(false);
        }
    });
    let auditing = run.auditing;
    use_bombe_while(auditing);
    // The model registry: prices for the Engine finder's estimate. The inspection's models are
    // the PROJECT's (Inspection settings); this screen picks none of them.
    // The open project. The Inspection settings on this screen tell it when something changes
    // (a finder or a backend pick), so the run block and the estimate follow without a remount.
    let active_project_res = use_resource(fetch_active_project);
    let live_project = try_use_context::<LiveProject>();
    let active_project: Option<ProjectView> = live_project
        .and_then(|l| l.0.read().clone())
        .or_else(|| active_project_res.read().clone().flatten());
    // The list also carries the fix stage's model, which the server resolves from the open
    // project, so it is fetched again when the project's models change.
    let model_picks = use_memo(move || {
        live_project.and_then(|l| l.0.read().as_ref().map(|p| p.step_models.clone()))
    });
    let models_res = use_resource(move || {
        let picks = model_picks();
        async move { (picks, fetch_audit_models().await) }
    });
    // While the list for the new picks is under way, the fix model in hand is the old one: it is
    // left out, so no figure is shown for the fixes.
    let models = models_res.read().clone().and_then(|(picks, list)| {
        let mut list = list?;
        if picks != model_picks() {
            list.fix_model = None;
        }
        Some(list)
    });
    // The finder in effect. A screen with no project runs as a new project does, on the Agent
    // finder (the server resolves a run with no project the same way).
    let finder_now = use_memo(move || {
        live_project
            .and_then(|l| l.0.read().as_ref().map(|p| p.review.finder))
            .or_else(|| {
                active_project_res
                    .read()
                    .clone()
                    .flatten()
                    .map(|p| p.review.finder)
            })
            .unwrap_or_default()
    });
    let finder = finder_now();
    // The project of these results: the one they were given, whichever the server has open by now
    // (another window may have opened another one), else the open one. Blank for none.
    let project_id = project_here
        .read()
        .clone()
        .filter(|id| !id.is_empty())
        .or_else(|| active_project.as_ref().map(|p| p.id.clone()))
        .unwrap_or_default();
    // Scan mode (user-facing): "auto" (default: the server picks batch on the API backend),
    // "parallel" / "sequential" (forced real time), "batch" (forced batch), or "job" (async:
    // submit, walk away, poll). Job sends "auto", so it batches on the API backend too.
    // AUTO-SELECTED by the scan's scale; the user can override.
    let recommended_mode = recommend_scan_mode(&report);
    // What the operator chose for the run, kept while another screen is open.
    let run_choices = use_run_choices(&project_id);
    let choices = run_choices.get();
    let audit_mode = choices.mode.clone().unwrap_or(recommended_mode.clone());
    // Full scan: when ON, ignore the incremental cache and re-audit every file. Off by default
    // (so re-scans are incremental — only changed files cost AI tokens). The first scan of a
    // project is full regardless (no cache yet).
    let audit_full_scan = choices.full;
    // Spend limit (USD): blank = none. The run stops between passes once actual spend reaches
    // it and lists what it did not run (the server twin of `camerata inspect --max-cost-usd`).
    // Deep security review tier (#55): opt-in, the most expensive tier.
    // Runs three extra whole-repo passes (SOC-2 gap analysis, deep security audit,
    // threat model) after the standard audit and attaches the results as `report.deep`.
    // Output is ADVISORY — never a SOC-2 report or a penetration test.
    let audit_deep = choices.deep;
    // The pre-flight of the inspection the operator asked for, and that inspection, held until
    // Start in the pre-flight panel sends it (#564). A change to the run's choices takes that
    // inspection away, so an old plan can't be started, also one that is still being worked out; the
    // panel stays and offers to work the plan out again.
    let mut preflight = use_signal(|| Option::<PreflightState>::None);
    let mut pending_start = use_signal(|| Option::<PendingStart>::None);
    let mut plan_is_old = move |what: ChangedChoice| {
        pending_start.set(None);
        let state = preflight.peek().clone();
        if let Some(state) = state {
            preflight.set(Some(state.after_change(what)));
        }
    };
    let mut planned_for = use_signal(|| choices.clone());
    use_effect(move || {
        let now = run_choices.get();
        if *planned_for.peek() != now {
            let limit_only = RunChoices {
                spend_limit: now.spend_limit.clone(),
                ..planned_for.peek().clone()
            } == now;
            planned_for.set(now);
            plan_is_old(if limit_only {
                ChangedChoice::SpendLimit
            } else {
                ChangedChoice::Other
            });
        }
    });
    // A setting of the project does the same, also one that was stored after the settings had
    // closed: the plan was made with the old one. While an inspection that was asked for still
    // waits for that answer there is no plan yet, and it goes on.
    let mut planned_project = use_signal(|| None::<ProjectView>);
    use_effect(move || {
        let live = live_project.and_then(|l| l.0.read().clone());
        let now = live.or_else(|| active_project_res.read().clone().flatten());
        let before = planned_project.replace(now.clone());
        if before.is_some() && before != now && pending_start.peek().is_some() {
            plan_is_old(ChangedChoice::Other);
        }
    });
    let mut ask_again = use_signal(|| 0_u32);
    let would_inspect = use_signal(|| Option::<RulesNow>::None);
    // Whether a press on Inspect would now send other rules than the inspection that waits for Start:
    // one was ticked or unticked, another alternative was chosen or a custom rule changed.
    let rules_changed = move || {
        let now = *would_inspect.peek();
        pending_start.peek().as_ref().is_some_and(|waiting| {
            now.is_some_and(|now| !same_rules(&waiting.rules, &now.call(())))
        })
    };
    // Checks to run: which kinds of check the run makes (see `ChecksToRun`). One select, the same
    // two request flags the two checkboxes it replaced sent.
    let checks = choices.checks;
    // pw/cockpit-ui Feature 5: feature-flag map. Controls per-feature affordances —
    // SOC-2 section visibility, deep-export scope. Fetched once on mount; degrades
    // gracefully (all flags default to false) when the server is old.
    let feature_flags_res = use_resource(fetch_feature_flags);
    let feature_flags = feature_flags_res.read().clone().unwrap_or_default();
    // Live progress for an async job: (passes done, passes total, findings so far).
    let job_progress = run.progress;
    // Live DETERMINISTIC-pass progress (floor + preview tools), rendered above the AI
    // agent-activity drawer. Primary progress view in deterministic-only mode (no AI drawer).
    let det_progress = run.deterministic;
    // Background-job FAILURE message (silent-death fix): set by `poll_job` when a job ends
    // `failed` or vanishes mid-poll. Rendered by `ScanJobFailedBanner`, UNCONDITIONALLY —
    // not gated on a report existing, since a failed job never produces one.
    let mut job_failed_message = run.failed;
    // The rule file a refused start names (#816), for the failure banner's Show.
    let job_failed_rule_file = run.failed_rule_file;
    // The Rules screen's band for the same file: a later start clears it too.
    let rule_file_focus = try_consume_context::<RuleFileFocus>();
    // The jobs of the window (they survive navigation).
    let jobs = use_context::<AuditJobs>();
    // The job this screen follows, for its **Stop inspection**.
    let following = run.following;
    // The audited repos whose source was deleted from this machine: audit, apply and open-PR
    // all need the source on disk, so they switch off and say why.
    let scan_blocked = crate::source_ui::use_scan_block()
        .and_then(|b| camerata_ui_core::readiness::scan_block_for(&b, &report.repos));
    let scan_idle_ms = run.idle_ms;
    // A wait the provider asked for, as the latest poll served it (#948).
    let scan_provider_wait = run.provider_wait;
    // "Run what remains": the plan is fetched first and shown with its estimate; confirming
    // starts the resume job and follows it.
    // The screen above holds the plan, which its own button may have asked for.
    let own_plan = use_signal(|| Option::<(String, ResumePlanView)>::None);
    let mut resume_plan_shown = try_use_context::<ResumePlanShown>().map_or(own_plan, |p| p.0);
    let on_plan = EventHandler::new(move |run_id: String| {
        spawn(async move {
            let plan = resume_plan_or_why(&run_id).await;
            resume_plan_shown.set(Some((run_id, plan)));
        });
    });
    // The cost panel: the run's checkpoint from the polled job, and where the operator stands on
    // approving a pause. The run resumes only from the confirming click (`resume_on_approval`).
    let mut cost_checkpoint = run.checkpoint;
    let mut approve_step = run.approval;
    // Whether an inspection of this project runs, here or as far as the window knows, or waits for
    // the answer to its start.
    let is_running = move || auditing() || jobs.busy(project_here.read().as_deref());
    // The start waits for its answer: there is no job to follow, or to stop, yet.
    let is_starting =
        move || following().is_none() && jobs.is_starting(project_here.read().as_deref());
    let on_approve_confirm = EventHandler::new(move |()| {
        let (Some(cp), Some(run_id)) = (
            cost_checkpoint.peek().clone(),
            audit.peek().as_ref().and_then(|a| a.run_id.clone()),
        ) else {
            return;
        };
        let step = *approve_step.peek();
        forget_job_failure(job_failed_message, job_failed_rule_file, rule_file_focus);
        run.begin();
        let (given, folder) = (project_here.peek().clone(), app_folder());
        run.spawn(async move {
            let started = resume_on_approval(step, &cp, &run_id, |id, usd| {
                resume_in(jobs, given, folder, id, Some(usd), "Approve and continue")
            })
            .await
            .unwrap_or_else(|| Err("the approval was not confirmed".to_string()));
            match started {
                Ok(job) => run.follow(job, jobs).await,
                Err(why) => {
                    // The run is still paused: keep the pause on screen beside the reason.
                    cost_checkpoint.set(Some(cp));
                    run.not_started(why);
                }
            }
        });
    });
    let on_resume = EventHandler::new(move |(run_id, limit): (String, Option<f64>)| {
        resume_plan_shown.set(None);
        forget_job_failure(job_failed_message, job_failed_rule_file, rule_file_focus);
        run.begin();
        let (given, folder) = (project_here.peek().clone(), app_folder());
        run.spawn(async move {
            match resume_in(jobs, given, folder, run_id, limit, "Run what remains").await {
                Ok(job) => run.follow(job, jobs).await,
                Err(why) => run.not_started(why),
            }
        });
    });
    // A job of this project nobody follows: one whose start was answered after the results that
    // asked for it were left, one that was started elsewhere in the window and the one because of
    // which a start from here was refused.
    use_effect(move || {
        if jobs.all().is_empty() || auditing() {
            return;
        }
        let (given, folder) = (project_here.peek().clone(), app_folder());
        spawn(async move {
            let project = project_of(given, &folder).await;
            let mut auditing = auditing;
            let job = jobs.of(project.as_deref()).filter(|_| !*auditing.peek());
            if let Some(job) = job {
                auditing.set(true);
                run.spawn(run.follow(job, jobs));
            }
        });
    });
    // Selected-rule count, set by ProposedRulesTable and read here for the cost estimate
    // (the estimate also depends on the model + mode pickers, which live in this component).
    let selected_count = use_signal(|| 0usize);
    use_context_provider(|| selected_count);

    // Per-repo rule selection. For a multi-repo scan the architect views ONE repo's rule
    // table at a time (the single-select below) and each repo keeps its own picks. This
    // lifted `repo -> selected rule ids` map is the source of truth the per-repo tables seed
    // from and write back to, so switching repos preserves each repo's selection and one
    // audit covers every repo against its own rules. Empty for a single-repo scan (the table
    // then behaves as the original whole-set table).
    //
    // PRE-SEED every repo with its recommended rules so a repo the architect never opens
    // still audits against a sensible default set (not just the always-on security floor), and
    // with the rules the project has saved, so completing this scan does not undo them.
    let mut repo_selection = review_now.ticks;
    // Shared so the custom-rules panel can auto-select a newly created rule for its repo(s).
    use_context_provider(|| repo_selection);
    // Which repo's rule table is in view. Defaults to the first scanned repo. Provided as
    // context so the rule-detail modal + the table key the per-repo `chosen` map by it.
    // Per-repo sizes: the estimate's input (several repos always, and one repo too under the
    // Agent finder, whose figures come with the sizes) and, for every project, the pre-start
    // check of files over the read limit. The pre-start check restarts the fetch after a file is
    // excluded by agreement.
    let mut repo_sizes = {
        let repos = report.repos.clone();
        use_resource(move || {
            let repos = repos.clone();
            async move { fetch_repo_sizes(&repos).await }
        })
    };
    // The pre-start block: every file over the read limit that the project's exclusion list does
    // not name. A warning: Start stays on.
    let over_limit = over_limit_block_of(&repo_sizes.read().clone().flatten());
    let viewed_repo = review_now.viewed_repo;
    use_context_provider(|| viewed_repo);
    let mut viewed_repo = viewed_repo;
    let multi_repo = report.repos.len() > 1;
    let audited = audit.read().clone();
    let findings: Vec<FindingView> = audited
        .as_ref()
        .map(|a| a.findings.clone())
        .unwrap_or_default();
    // The rules those findings are read with; `report` has only the ones that can be picked.
    let result_rules = scan.rules_of_results(&findings);
    // #762: the framework references of the inspection the Queue shows, for its pane, its
    // full detail modal and the Rule Hub.
    crate::cockpit::framework_refs::use_provide_snapshot_refs(
        project_id.clone(),
        audited.as_ref().and_then(|a| a.run_id.clone()),
    );

    // The architect's PER-REPO alternative choices, keyed `chosen_key(repo, rule_id)` ->
    // option id. Per-repo so picking an alternative for a rule in one repo doesn't change
    // another repo's choice. Seeded with the option the project has saved, else the rule's default.
    let mut chosen = review_now.picks;
    use_context_provider(|| chosen);

    // User-authored custom rules (Custom + Custom Global), shared via context so the table, the
    // create/edit/delete modal, and the audit/arm closures all read/write the same list. Seeded
    // from the active project's existing custom rules (so re-opening shows them); the draft
    // restore below overlays any in-flight onboarding additions.
    let custom_rules = review_now.custom;
    // A plan is for the rules it was made with too. The table puts each tick in the map one step
    // later, so this hears of a tick when the panel can already tell the rules of now.
    use_effect(move || {
        let _ = (repo_selection.read(), chosen.read(), custom_rules.read());
        let _ = would_inspect.read();
        if rules_changed() {
            plan_is_old(ChangedChoice::Other);
        }
    });
    use_context_provider(|| custom_rules);

    // Per-rule repo placement OVERRIDE (rule id -> repos it installs into). Starts EMPTY:
    // an entry exists only when the architect explicitly overrides a rule's target repos.
    // With no entry, arm falls back to the per-repo SELECTION — i.e. the rule installs into
    // exactly the repos whose table checked it (matching what the audit scans). Seeding this
    // with each rule's scan binding (the old behavior) made the override always-present, so
    // arm ignored the per-repo selection and pushed every "available" rule to all repos.
    // (There's no placement-editor UI yet; this map is the seam for one.)
    let placement = review_now.placement;
    use_context_provider(|| placement);

    // The open row-detail rule, shared with ProposedRulesTable. Provided HERE (not in
    // the table) so the modal renders at this subtree's root, outside the chorale
    // table — see RuleDetailModal / ProposedRulesTable for the reopen-bug rationale.
    let detail_rule = use_signal(|| Option::<ProposedRuleView>::None);
    use_context_provider(|| detail_rule);

    // The open finding (row-click) — same host-outside-the-table pattern, shared with
    // FindingsTable. The modal shows the violated rule's directive + the full detail.
    let mut detail_finding = use_signal(|| Option::<FindingView>::None);
    use_context_provider(|| detail_finding);
    // The code viewer's two shared pieces: the file cache (last 8 files, so it outlives a switch
    // between triage tables) and the request the finding modal's "Open in viewer" button writes.
    use_context_provider(|| Signal::new(camerata_ui_core::viewer::ViewerCache::new()));
    let viewer_request = super::viewer::ViewerRequest(use_signal(|| Option::<String>::None));
    use_context_provider(|| viewer_request);
    // Where the Queue registers what the viewer needs (see `FindingsTable`).
    use_context_provider(|| super::viewer::ViewerSlot(Signal::new(None)));
    // The same for the stacked group view (work order B.2).
    use_context_provider(|| super::stack::StackSlot(Signal::new(None)));
    use_context_provider(|| super::palette::PaletteSlot(Signal::new(None)));

    // rule id -> what it enforces (the chosen/default alternative's directive, else
    // the rule title), for the findings-table rule-id hover.
    let descriptions: std::collections::HashMap<String, String> = result_rules
        .iter()
        .map(|r| {
            let picked = chosen
                .read()
                .get(&chosen_key(&viewed_repo(), &r.id))
                .cloned()
                .or_else(|| r.default_option.clone());
            let desc = picked
                .and_then(|oid| {
                    r.options
                        .iter()
                        .find(|o| o.id == oid)
                        .map(|o| o.directive.clone())
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| r.title.clone());
            (r.id.clone(), desc)
        })
        .collect();

    let descriptions_modal = descriptions.clone();

    // ── Triage state (issue #26) ──────────────────────────────────────────────
    // Each finding lives in one of three tables: Unresolved (the default), Ignored, or
    // Tech debt. The architect moves findings between them until nothing is Unresolved, then
    // Processes the ignored + tech-debt buckets. State is LOCAL until Process.
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    // An inspection that was asked for did not start: it stays there until it was read.
    let say_not_started = move |why: &str| {
        crate::toast::push_toast_with(
            toasts,
            crate::toast::ToastKind::Warning,
            why,
            crate::toast::ToastLife::UntilDismissed,
        );
    };
    // The setting that was just changed got no answer in time. Whether the plan has it is not known,
    // so it is an old one: Start is off, and the plan can be worked out again.
    let mut setting_not_stored = move || {
        plan_is_old(ChangedChoice::Other);
        say_not_started(SETTING_ON_ITS_WAY);
    };
    // The shared scan state (reset to None for a new inspection) + the cockpit view (so
    // "Complete onboarding" can switch the tab to Governed Development).
    let mut onboard_scan = use_context::<Signal<Option<ScanReportView>>>();
    let mut view = use_context::<Signal<CockpitView>>();
    // When the draft last auto-saved (shown with a check), the two-click "Set up a new inspection"
    // arm, and the in-flight "complete onboarding" flag.
    let mut last_saved = review_now.last_saved;
    // Why the last draft save failed (#1579): shown in one line in place of the check, so a draft
    // the server refused (one over its body limit) is never lost silently.
    let mut save_error = review_now.save_error;
    let mut restart_arm = use_signal(|| false);
    let mut finishing = use_signal(|| false);
    let finish_waits = use_signal(|| false);
    // Why **Complete onboarding** was refused, with the rules it asks one option for.
    let mut complete_refusal = use_signal(|| Option::<CompleteRefusal>::None);
    let dispositions = review_now.decided;
    // The status the old findings table is on. The draft has a field for it, so it is still read
    // and written; the one table keeps its own statuses.
    let mut triage_view = review_now.triage_view;
    // The screens the one table replaced, for the tests that ask for them (never in the product).
    let old = use_hook(super::old_screens::on);
    // How the Queue is cut (work order B.4). Saved in the draft beside `triage_view`, so a
    // reload comes back to the same cut. Lifted here so it outlives the table, which remounts
    // on a triage-view switch.
    let order_preset = review_now.order;
    // The one table reads the same saved order (#1588: Area first or Flat) and cites each
    // rule's standard in its side pane, as the Queue's pane did.
    let mut review_standards =
        use_signal(|| std::sync::Arc::new(std::collections::HashMap::<String, String>::new()));
    use_effect(use_reactive((&descriptions,), move |(d,)| {
        if *review_standards.peek().as_ref() != d {
            review_standards.set(std::sync::Arc::new(d));
        }
    }));
    use_context_provider(|| crate::cockpit::tree::ReviewLink {
        order_preset,
        standards: review_standards,
    });
    // THE REVIEW TIMER (INTERNAL ONLY, step 7a): per-group active time and the per-row reviewed
    // record. Created here so it outlives the table, which remounts on a triage-view switch; its
    // log is saved in the draft beside the dispositions. The bridge starts with it and stops when
    // this view unmounts.
    let review = use_hook(|| kept.timer.clone());
    // The draft's auto-save goes through one in-flight slot (`save_onboarding_draft_ordered`).
    let save_queue = use_hook(|| kept.saves.clone());
    let saves_complete = save_queue.clone();
    use_context_provider(|| -> DraftSaves { save_queue.clone() });
    super::review::use_review_clock(&review);
    // The viewer and the stacked view draw the timer's Pause / Resume control too (they cover the
    // strip), and find the one timer here.
    use_context_provider(|| review.clone());
    let mut stats_open = use_signal(|| false);
    // THE REWRITE ADVISORY (INTERNAL ONLY): fetched each time the stats view opens, drawn in it.
    let mut advisory_panel =
        use_signal(|| Option::<camerata_ui_core::rewrite_advisory::PanelState>::None);
    // The one door to the stats: the table's strip has it, and so had the old Queue's.
    let stats_project = project_id.clone();
    let open_stats = use_callback(move |()| {
        stats_open.set(true);
        advisory_panel.set(Some(
            camerata_ui_core::rewrite_advisory::PanelState::Loading,
        ));
        let pid = stats_project.clone();
        spawn(async move {
            let state = super::review::fetch_rewrite_advisory(&pid).await;
            advisory_panel.set(Some(state));
        });
    });
    use_context_provider(|| crate::cockpit::one_table::ReviewTimeDoor(open_stats));
    // Which button of the page is on (#1624): the one signal, so two lists are never on at once.
    // Session state, deliberately NOT persisted in the draft: it is a lens and not a decision, and
    // the page always opens on the Queue.
    let ReviewNow {
        view: mut view_on,
        counts: mut view_counts,
        queue_rows,
        tree_rows,
        totals: table_totals,
        ..
    } = review_now;
    use_context_provider(|| kept.view_control());
    // The one table's search, filters, open groups, ticks, cursor and scroll: held here, so
    // another button and back finds the table as it was.
    let kept_table = super::one_table::use_latest_table(project_here.peek().as_deref());
    // The old screens' Review button. The page has none, and this stays off there.
    let mut review_open = use_signal(|| false);
    let door = review_now.door;
    use_context_provider(|| crate::cockpit::tree::DoorRequest(door));
    // Bumped after every write in the tree, so the shell's counts and the export panel's gate
    // read again.
    let mut review_refresh = kept.writes;
    use_context_provider(|| crate::cockpit::tree::ShellRefresh(review_refresh));
    // The rows the release gate holds, shared by the export panel and the triage table.
    use_context_provider(|| kept.held);
    use_effect(move || {
        // The export panel's `open` on a held row: its table goes on and takes the door.
        if door.read().is_some() {
            view_on.set(InspectionView::Queue);
            if old {
                review_open.set(true);
            }
        }
    });
    // The rule library, for the titles the patterns tab prints (the report prints titles too).
    let pattern_titles_res = use_resource(fetch_corpus_rules);
    let pattern_titles = move || {
        pattern_titles_res
            .read()
            .as_ref()
            .and_then(|loaded| loaded.as_ref())
            .map(|rules| {
                rules
                    .iter()
                    .map(|r| (r.id.clone(), r.title.clone()))
                    .collect::<std::collections::HashMap<String, String>>()
            })
    };
    // THE RULE HUB (design §8): which (repo, rule) the hub is open on, and the Queue jump it
    // can perform. Both session-local lenses like `view_on`, and deliberately not persisted
    // for the same reason: an open modal is not a decision.
    let mut hub_open = use_signal(|| Option::<RuleHubRequest>::None);
    // The code viewer opens the hub with `H`, disarms its keys while it is up and takes the
    // keyboard back when it closes, so it needs to see this signal.
    use_context_provider(|| super::viewer::ViewerHubOpen(hub_open));
    let open_rule = use_callback(move |r: RuleHubRequest| hub_open.set(Some(r)));
    use_context_provider(|| crate::cockpit::one_table::RuleHubDoor(open_rule));
    // Closing it gives the keyboard back to where it was opened from: the viewer (which does
    // that itself) or the detail pane.
    super::viewer::use_hub_focus_return(hub_open, try_use_context::<super::viewer::ViewerSlot>());
    // The place a reviewer opened from the hub (a place that follows a standard has no row). The
    // viewer for it is drawn above the hub, so closing it leaves the hub as it was.
    let mut place_open = use_signal(|| Option::<super::queue_table::PlaceOpen>::None);
    // The reviewer's active rulings, as the server holds them: read on load and again after every
    // ruling (the review counter), so a reload never loses one.
    let rulings_res = {
        use_resource(move || {
            // A new inspection in this screen has its own rulings: read them again.
            let _ = audit.read().as_ref().and_then(|a| a.run_id.clone());
            let _ = review_refresh.read();
            // Read inside the resource, so it runs again once the project is known.
            let pid = live_project
                .and_then(|l| l.0.read().clone())
                .or_else(|| active_project_res.read().clone().flatten())
                .map(|p| p.id)
                .unwrap_or_default();
            async move {
                if pid.is_empty() {
                    Some(Vec::new())
                } else {
                    super::wire::fetch_rulings(&pid).await
                }
            }
        })
    };
    // The server could not be asked for the rulings: the panel says so, not "No choice yet".
    let rulings_unread = matches!(&*rulings_res.read(), Some(None));
    // The INSPECTION's convention records (the scan report this screen opened on is the phase-1
    // scan, which holds none) with those rulings shown on them.
    let convention_records: Vec<camerata_api_types::audit::RuleConvention> = {
        let rulings = rulings_res.read().clone().flatten().unwrap_or_default();
        super::queue_table::with_rulings(
            &audit
                .read()
                .as_ref()
                .map(|a| a.conventions.clone())
                .unwrap_or_default(),
            &rulings,
        )
    };
    // The ruling the screen shows on a rule's standard, by its id (#1713).
    let shown_ruling = move |repo: &str, rule_id: &str| -> Option<String> {
        let read = rulings_res.read();
        let rulings = read.as_ref()?.as_ref()?;
        let on_it = |r: &&camerata_api_types::decisions::StandardRuling| {
            r.repo == repo && r.rule_id.eq_ignore_ascii_case(rule_id)
        };
        rulings.iter().rev().find(on_it).map(|r| r.id.clone())
    };
    let mut queue_rule_filter = review_now.rule_filter;
    let mut processing = use_signal(|| false);
    // The delivery notice under Process (#814): the server refused an Ignore or a Tech debt on a
    // client engagement. Cleared when Process is clicked again.
    let mut process_notice = use_signal(|| Option::<String>::None);
    // ── THE GATED CONVENTION COMMIT (design §3; Q3 + Q4) ──────────────────────
    // The curator's adopt/skip state, his openness record, and his `NoConvention` picks. One
    // model serves both informational panels because a pick and an adoption write the same
    // thing by the same path (Q3).
    //
    // Kept while the app runs, like `view_on`, and deliberately NOT in the draft. The openness
    // record in particular must not be restored after a restart: "I opened this one" is a claim
    // about THIS sitting, and a stale one would quietly shrink the number the whole gate exists to
    // show.
    let mut adoption = review_now.adoption;
    let mut commit_dialog = use_signal(|| Option::<CommitDialogState>::None);
    let mut unopened_only = review_now.unopened_only;
    let mut committing = use_signal(|| false);

    // ── Auto-save / restore the onboarding draft (issue #27) ──────────────────
    // On mount, rehydrate this scan's audit / selection / dispositions / view from the saved
    // draft (only when it's the SAME scan). The `draft_loaded` gate keeps the save effect from
    // overwriting the draft with initial (un-rehydrated) state before the restore runs.
    // A report that takes the place of the one shown (Run what remains) can have other rows: the
    // one table reads them from the server and must be told.
    let mut had_report = use_signal(|| false);
    use_effect(move || {
        let has = audit.read().is_some();
        if has && *had_report.peek() {
            review_refresh += 1;
        }
        had_report.set(has);
    });

    let mut audit_w = audit;
    let mut repo_selection_w = repo_selection;
    let mut chosen_w = chosen;
    let mut custom_rules_w = custom_rules;
    let mut order_preset_w = order_preset;
    let mut draft_loaded = review_now.loaded;
    // The draft's ticks of proposals this version does not show. The rules table writes back only
    // what it lists, so they are kept here and saved with the draft again.
    let mut hidden_ticks = review_now.hidden_ticks;
    // Counts the changes made to the ticks from outside the rules table, which then starts anew.
    let mut ticks_changed = use_signal(|| 0u32);
    // Set when the saved draft could not be read: nothing is written over it from this screen.
    let mut draft_unreadable = review_now.unreadable;
    // Why no server has said yet what is saved. The results are not shown until one has: what is
    // done on them would be saved over the draft, or lost when the draft comes in over it.
    let draft_waits = use_signal(|| Option::<String>::None);
    // What the draft holds by now is known: until then nothing is saved over it. Of this visit and
    // not kept, since rules may be saved into it while another screen shows.
    let mut draft_followed = use_signal(|| false);
    let draft_is_late = use_signal(|| false);
    // The project's queue of decisions on their way to the store ([`DecisionDesk`]). It outlives
    // this screen. The draft carries only what the store does not hold yet.
    let desk = review_now.desk;
    let folder = use_app_folder();
    let folder_complete = folder.clone();
    let (kept_restart, kept_complete) = (kept.clone(), kept.clone());
    let above_restart = use_kept_above();
    let above_complete = above_restart.clone();
    use_context_provider(|| review_now);
    use_context_provider(|| DeskOnScreen(desk));
    // `None` while the store is still being read: the Queue waits for it.
    let decision_availability = review_now.availability;
    let decision_banner = review_now.banner;
    let bridge_tick = kept.stored;
    // Changes the store has refused, in words naming the site: shown until they are stored.
    let sync_errors = review_now.refused;
    // Decisions the store could not be asked to keep: they are on this screen and nowhere else.
    let unsent = review_now.unsent;
    // Decisions that gave way to a newer one made elsewhere, in words.
    let gave_way = review_now.gave_way;
    // The sites whose stored decision replaced a stale one, for the Queue table's undo bar (#1007).
    use_context_provider(|| ReplacedKeys(review_now.replaced));
    // The sites in words (`path:line`), for those errors.
    let mut site_labels = review_now.sites;
    // The one table hands a decision the server did not answer to the same desk, and says on the
    // row that it is not stored yet.
    let waiting_changed = kept.waiting;
    // The writes of the table that are on their way: the export waits for them. The app holds them;
    // these results mounted alone have their own.
    let writes_out = use_hook(|| {
        try_consume_context::<crate::cockpit::tree::WritesOut>()
            .unwrap_or_else(|| provide_context(crate::cockpit::tree::WritesOut::default()))
    });
    let writes_complete = writes_out.clone();
    // **Set up a new inspection** and **Complete onboarding** throw the draft away: not while only
    // the draft has a decision.
    let anew_waits = use_memo(move || {
        let _ = (waiting_changed(), bridge_tick(), sync_errors.read().len());
        desk.read()
            .as_ref()
            .is_some_and(|desk| desk.holds_alone(dispositions))
    });
    let table_desk = use_hook(|| kept.table_desk.clone());
    use_context_provider(|| super::one_table::Waiting {
        store: std::rc::Rc::new(table_desk.clone()),
        changed: waiting_changed,
    });
    let desk_screen = kept.desk_screen(toasts);
    // Set once the saved draft's ticks are in `repo_selection`, for the rules table to show them.
    // Separate from `draft_loaded`: the decisions are read in between, and the table, the map and
    // the Start panel must not disagree meanwhile.
    let mut saved_ticks_in = review_now.ticks_in;
    use_context_provider(|| saved_ticks_in);
    let ticks_on_screen = use_context_provider(|| TicksOnScreen(Signal::new(None)));
    {
        let report_repos = report.repos.clone();
        let (scan, shown) = (scan.clone(), report.clone());
        let review_restore = review.clone();
        let desks = try_use_context::<DecisionDesks>();
        let folder = folder.clone();
        let mut desk = desk;
        let kept = kept.clone();
        use_future(move || {
            let kept = kept.clone();
            let folder = folder.clone();
            let report_repos = report_repos.clone();
            let (scan, shown) = (scan.clone(), shown.clone());
            let review_restore = review_restore.clone();
            let desks = desks.clone();
            let table_desk = table_desk.clone();
            async move {
                // These results were here before: everything is on the screen, and the draft is
                // read for what became of its rules meanwhile.
                let is_back = *draft_loaded.peek();
                if is_back {
                    // Another window may have decided too. A server that is away holds up nothing.
                    let opened = desk.peek().clone();
                    if let Some(opened) = opened {
                        spawn(async move { opened.read(&Default::default()).await });
                    }
                    draft_is_saved(&kept.saves, draft_is_late).await;
                }
                let draft = match read_onboarding_draft(&folder, draft_waits).await {
                    Ok(draft) => draft,
                    Err(message) => {
                        // Said out loud, and the saved draft is left exactly as it is: this
                        // screen writes nothing over a draft it could not read.
                        eprintln!("[camerata-ui] {}", message.message);
                        crate::toast::push_toast(
                            toasts,
                            crate::toast::ToastKind::Error,
                            message.message,
                        );
                        // Only a draft that exists and cannot be read is protected from
                        // being written over; a file the server put aside is safe already.
                        draft_unreadable.set(message.kind == DraftLoadKind::Unparseable);
                        None
                    }
                };
                if is_back {
                    let same = draft.filter(|d| d.scan.repos == report_repos);
                    if let Some(d) = same {
                        ticks_on_screen.keep();
                        if kept.follow_draft(&scan, &shown, &d) {
                            ticks_changed += 1;
                        }
                    }
                    draft_followed.set(true);
                    return;
                }
                // The draft's dispositions: old-style ones to migrate, or changes the store did
                // not hold yet when it was saved. Only a draft of THIS scan counts.
                let draft_queue = draft
                    .as_ref()
                    .filter(|d| d.scan.repos == report_repos)
                    .map(OnboardingDraft::waiting)
                    .unwrap_or_default();
                if let Some(d) = draft {
                    if d.scan.repos == report_repos {
                        if d.review_log.just_failed {
                            // Part of the saved review-time record could not be read. What could
                            // be read is loaded, and the original is kept verbatim in the draft.
                            eprintln!("[camerata-ui] part of the saved review log could not be read; the original is kept in the draft");
                            crate::toast::push_toast(
                                toasts,
                                crate::toast::ToastKind::Warning,
                                "Part of the saved review-time record could not be read. The rest was loaded, and the original is kept untouched in your saved review.",
                            );
                        }
                        review_restore.restore(d.review_log.clone());
                        // A run may have ended while the draft waited: its result is the newer one.
                        if d.audit.is_some() && audit_w.peek().is_none() {
                            audit_w.set(d.audit);
                        }
                        kept.note_draft(&d.repo_selection, &d.chosen);
                        if !d.repo_selection.is_empty() {
                            // The saved ticks win over any made before the draft was read. A
                            // repository the draft has no ticks for keeps its own.
                            ticks_on_screen.keep();
                            let mut ticks = d.repo_selection;
                            hidden_ticks.set(set_hidden_aside(&scan, &shown, &mut ticks));
                            repo_selection_w.write().extend(ticks);
                            saved_ticks_in.set(true);
                        }
                        if !d.chosen.is_empty() {
                            chosen_w.set(d.chosen);
                        }
                        if !d.custom.is_empty() {
                            custom_rules_w.set(d.custom);
                        }
                        if !d.viewed_repo.is_empty() {
                            viewed_repo.set(d.viewed_repo);
                        }
                        triage_view.set(d.triage_view);
                        order_preset_w.set(d.order_preset);
                    }
                }
                // The decisions live on the server. Read them (migrating an old draft's once),
                // show them with the draft's not-yet-stored changes over them, and set the
                // banner if the store cannot be read.
                let opened = {
                    let given = project_here.peek().clone();
                    let project = project_of(given, &app_folder()).await.unwrap_or_default();
                    DecisionDesk::open(desks, &folder, &project, desk_screen).await
                };
                desk.set(Some(opened.clone()));
                table_desk.set(&opened);
                opened.read(&draft_queue).await;
                draft_followed.set(true);
                draft_loaded.set(true);
            }
        });
    }
    // Review writes to the store itself, so the Queue's copy is behind once Review has been open.
    let queue_behind = super::queue_reread::use_behind_after_review(
        review_open,
        draft_loaded,
        move || async move {
            let opened = desk.peek().clone();
            if let Some(opened) = opened {
                opened.read(&Default::default()).await;
                opened.store_what_waits();
            }
            // The export line reads the same store: a decision made in another window counts.
            review_refresh += 1;
        },
    );
    // The one table writes to the store too, and this screen counts, exports and saves from its
    // own copy: read the store again after every write.
    super::queue_reread::use_reread_after_writes(
        !old,
        review_refresh,
        draft_loaded,
        move || async move {
            let opened = desk.peek().clone();
            if let Some(opened) = opened {
                opened.read(&Default::default()).await;
            }
        },
    );
    {
        let scan = scan.clone();
        let review_save = review.clone();
        let save_queue = save_queue.clone();
        let kept_save = kept.clone();
        use_effect(move || {
            // Track every persisted slice so the effect re-runs on any change.
            let audit_v = audit.read().clone();
            let sel = with_hidden(repo_selection.read().clone(), &hidden_ticks.read());
            let cho = chosen.read().clone();
            let cust = custom_rules.read().clone();
            let disp = dispositions.read().clone();
            let vr = viewed_repo();
            let tv = triage_view();
            let op = order_preset();
            let availability = decision_availability();
            let _ = bridge_tick();
            // The review log as last flushed by the timer (decisions, group changes, pauses and
            // every 30 seconds of work). Reading the handle's signal is what re-runs this on a
            // flush; the timer's own state is not a signal.
            let mut review_log = camerata_ui_core::review_timer::SavedReviewLog {
                log: review_save.saved_log(),
                // Whatever could not be read when the draft was loaded is written back verbatim.
                unreadable: review_save.unreadable(),
                just_failed: false,
            };
            if !draft_loaded() {
                return;
            }
            // The draft is saved only while it can be: with a saved draft this build cannot
            // read, nothing is written over it. The decisions below are the server's own store
            // and are written either way.
            let save_draft = !draft_unreadable() && draft_followed();
            // Each group's reviewed flag is refreshed from the dispositions right here, the one
            // place the log is written out, so it can never be stale in the draft.
            let queue_rows = audit_v
                .as_ref()
                .map(|a| findings_on_surface(&a.findings, KindSurface::Queue));
            if let Some(rows) = queue_rows {
                review_log
                    .log
                    .sync_groups(&camerata_ui_core::review_timer::undecided_by_group(
                        &rows, &disp,
                    ));
            }
            // The sites in words, for an error that names one.
            if let Some(a) = audit_v.as_ref() {
                let labels: std::collections::HashMap<String, String> = a
                    .findings
                    .iter()
                    .map(|f| (finding_key(f), format!("{}:{}", f.path, f.line)))
                    .collect();
                site_labels.set(labels);
            }
            // Stamp every new change with the run it is made on and the moment, then take what
            // the draft keeps of the queue. While the decision state is unknown that is the
            // queue exactly as it was loaded.
            let Some(desk) = desk() else {
                return;
            };
            if availability.is_some_and(|a| a != camerata_ui_core::decisions::Availability::Unknown)
            {
                let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
                desk.queue.want(&disp, &now);
            }
            let queue_state = desk.queue.draft(&disp);
            let draft = OnboardingDraft {
                scan: scan.clone(),
                audit: audit_v,
                repo_selection: sel,
                chosen: cho,
                custom: cust,
                // The decisions are the server's. The draft keeps only the queue: the changes
                // the store does not hold yet (an Unresolved entry is an undo waiting to be
                // revoked), the store's state as last read, and when each change was decided.
                dispositions: queue_state.pending,
                last_known: queue_state.last_known,
                pending_stamps: queue_state.stamps,
                unanswered: queue_state.unanswered,
                waiting_asks: queue_state.asks,
                viewed_repo: vr,
                triage_view: tv,
                order_preset: op,
                review_log,
            };
            if save_draft {
                let queue = save_queue.clone();
                let desk = desk.clone();
                let noted = kept_save.clone();
                // It goes on when the page goes: a tick made right before is in it.
                kept_save.save_with(async move {
                    let project_id = async || desk.project_id().await;
                    save_onboarding_draft_ordered(
                        &queue,
                        &desk.folder,
                        project_id,
                        draft,
                        |saved, outcome| match outcome {
                            Ok(()) => {
                                noted.note_draft(&saved.repo_selection, &saved.chosen);
                                // Stamp the local time so the UI can show "auto-saved at HH:MM:SS".
                                last_saved.set(Some(
                                    chrono::Local::now().format("%-I:%M:%S %p").to_string(),
                                ));
                                save_error.set(None);
                            }
                            Err(reason) => {
                                // Not saved: no check, and the reason on screen.
                                last_saved.set(None);
                                save_error.set(Some(reason));
                            }
                        },
                    )
                    .await;
                });
            }
            // Write the screen's decisions through to the store as they happen.
            if availability.is_some_and(|a| a != camerata_ui_core::decisions::Availability::Unknown)
            {
                desk.store_what_waits();
            }
        });
    }

    // ── Pass 2 step 1: the kind switcher is the PRIMARY axis ─────────────────
    // The five-kind taxonomy splits one list into four surfaces: the Queue (the two accusing
    // kinds plus any kind-less alarm row) and three informational panels. Everything below
    // that is per-disposition triage belongs to the Queue ALONE — counts, sub-tabs, the table,
    // and Process — so each is computed over `queue_findings`, not the raw set. Leaving the
    // informational rows in the disposition tally parked them as Unresolved forever, which the
    // Process gate blocks on.
    let recommendations = audited
        .as_ref()
        .map(|a| a.recommendations.clone())
        .unwrap_or_default();
    let audit_stamp = audited
        .as_ref()
        .map(|a| a.provenance.started_at.clone())
        .unwrap_or_default();
    // The number on every button (#1624): the rows its list shows.
    let counts = {
        let mut counts = if old {
            ViewCounts::of_surfaces(&surface_counts(&findings))
        } else {
            ViewCounts::of_lists(&findings).with_table(&findings, queue_rows(), tree_rows())
        };
        counts.rule_options =
            super::rule_options::multi_option_rules(&result_rules, &recommendations).count();
        counts.patterns = audited
            .as_ref()
            .map(|a| &a.patterns_across_services)
            .filter(|p| p.is_present())
            .map(|p| p.count_with_titles(pattern_titles().as_ref()));
        counts
    };
    use_effect(use_reactive((&counts,), move |(now,)| {
        if *view_counts.peek() != now {
            view_counts.set(now);
        }
    }));
    let shown_view = view_to_show(view_on(), &counts);
    // On the old screens the rule options were a view of the old table.
    let options_on = shown_view == InspectionView::RuleOptions;
    let old_queue = old && (shown_view == InspectionView::Queue || options_on);
    // Another inspection's results: the page opens on the Queue.
    let mut stamp_before = review_now.report_shown;
    use_effect(use_reactive((&audit_stamp,), move |(now,)| {
        if now.is_empty() || stamp_before.peek().as_ref() == Some(&now) {
            return;
        }
        let first = stamp_before.peek().is_none();
        stamp_before.set(Some(now));
        if !first {
            view_on.set(InspectionView::Queue);
        }
    }));
    let queue_findings = findings_on_surface(&findings, KindSurface::Queue);
    // The figures line counts what the table has: a convention is no finding, and the other
    // buttons say how many of those there are. The old screens count every row.
    let headline = if old {
        camerata_ui_core::headline::headline_counts(&findings)
    } else {
        let reported = camerata_ui_core::headline::headline_counts(&queue_findings);
        match (queue_rows(), table_totals()) {
            (Some(rows), Some(t)) => reported.with_table(rows, t.high),
            _ => reported,
        }
    };
    // Kind-less rows are an ALARM (an unmapped emission path), surfaced as a red chip on the
    // Queue tab. Never hidden, never folded into Defect.
    let n_unspecified = unspecified_kind_count(&findings);

    // Live per-table counts (recompute reactively as dispositions change).
    //
    // Pass 2 step 3: this was an inline five-way loop that duplicated `TriageModel::counts`.
    // With a fifth disposition the duplicate became a real drift risk — a state the loop
    // forgot would show a permanent zero on its tab AND silently stop blocking the Process
    // gate — so the tally is now taken by core's own function, the one the unit tests cover.
    let triage_model = TriageModel {
        dispositions: dispositions.read().clone(),
        triage_view: triage_view(),
    };
    let triage_counts: TriageCounts = triage_model.counts(&queue_findings);
    // The same tally per repo, shown under the tabs when the scan covers several repos.
    let repo_counts: Vec<(String, TriageCounts)> = triage_model.counts_by_repo(&queue_findings);

    // THE RULE HUB's data for whichever rule is open, derived once per render from the scan's
    // own rows by core's `rule_hub`. A request for a rule with no rows in that repo resolves
    // to `None` and the modal simply does not mount — the hub describes what a scan FOUND, and
    // an empty strip would be a dead affordance.
    let open_hub: Option<RuleHubView> = hub_open.read().as_ref().and_then(|r| {
        camerata_ui_core::triage::rule_hub_with_conventions(
            &findings,
            &convention_records,
            &r.repo,
            &r.rule_id,
        )
    });

    // A rule with neither a finding nor a convention in that repo (its rows went to another rule)
    // has nothing to show: say so, or the press would do nothing.
    let hub_empty = open_hub.is_none() && hub_open.read().is_some();
    use_effect(use_reactive((&hub_empty,), move |(empty,)| {
        if !empty {
            return;
        }
        let asked = hub_open.peek().clone();
        if let Some(r) = asked {
            crate::toast::push_toast(
                toasts,
                crate::toast::ToastKind::Info,
                format!(
                    "The inspection recorded nothing under {} in {}.",
                    r.rule_id, r.repo
                ),
            );
            hub_open.set(None);
        }
    }));

    // THE ALTERNATIVES CONTEXT for the open hub (design §9.1): the Evaluated-against line and
    // the Why? answer, at the surface every rule id already opens. `None` unless the rule is
    // multi-option AND the audit recorded a recommendation for it, which is the common case —
    // the hub must say nothing rather than render an empty line.
    //
    // Built from exactly the three sources the Rule options view joins, through the SAME
    // pure `alternative_controls_row`, so the hub and the panel cannot disagree about which
    // option a rule is evaluated against. `staged` is `None` here because the staged-override
    // map is the panel's own state: the hub reports what the scan did, and the panel is where
    // a change is made. See the panel's doc comment.
    let open_hub_alternatives: Option<AlternativeControlsRow> =
        hub_open.read().as_ref().and_then(|req| {
            let rec = audited
                .as_ref()
                .and_then(|a| a.recommendations.get(&req.rule_id))
                .cloned()?;
            let rule = result_rules
                .iter()
                .find(|r| r.id == req.rule_id && r.options.len() >= 2)?;
            let scoped: Vec<&FindingView> = findings
                .iter()
                .filter(|f| f.repo == req.repo && f.rule_id == req.rule_id)
                .collect();
            let evaluated = scoped
                .iter()
                .find_map(|f| f.evaluated_option_id.clone())
                .filter(|o| !o.is_empty());
            Some(alternative_controls_row(
                rule,
                &rec,
                scoped.len(),
                evaluated.as_deref(),
                None,
                false,
            ))
        });

    // The run this screen follows: its progress, Stop, a wait, its cost and why it failed. It costs
    // money whatever else is on the screen, so it is drawn while the saved draft waits too.
    let running = rsx! {
        // Live progress for an async job: a determinate bar (it grows as repos are
        // discovered) + a findings-so-far count, so a walk-away scan shows life.
        if let Some((done, total, nf, not_run)) = job_progress() {
            {
                let not_run_cause = if cost_checkpoint().is_some_and(|c| c.stopped) {
                    NotRunCause::Checkpoint
                } else {
                    NotRunCause::Unknown
                };
                let pct = (done * 100).checked_div(total).unwrap_or(0).min(100);
                let n_repos = report.repos.len();
                rsx! {
                    div { class: "job-progress",
                        div { class: "job-progress-track",
                            div { class: "job-progress-fill", style: "width: {pct}%" }
                        }
                        span { class: "job-progress-label", "{job_progress_label_for(done, total, nf, not_run, not_run_cause, local_checks_running(det_progress().as_ref()))}" }
                        // Multi-repo scans run ONE repo at a time, and the pass
                        // denominator grows as each repo is reached — so the agent
                        // activity below shows only the repo currently running, not all
                        // of them. Make the full scope explicit so it doesn't look like
                        // only one repo is being scanned.
                        if n_repos > 1 {
                            div { class: "job-progress-scope",
                                span { class: "job-progress-scope-h", "{n_repos} repos in scope, scanned one at a time:" }
                                for repo in report.repos.iter() {
                                    span { key: "{repo}", class: "job-progress-repo", "{repo}" }
                                }
                                span { class: "job-progress-scope-note", "The pass count climbs as each repo is reached; agent activity shows the repo running now." }
                            }
                        }
                    }
                }
            }
        }
        // While the audit runs the background Bombe machine activates via
        // the global loading guard — just show the text label inline.
        if auditing() && !is_starting() {
            div { class: "audit-thinking",
                span { class: "audit-thinking-label", "Camerata is inspecting your code\u{2026}" }
                if let Some(job) = following() {
                    StopInspection { job }
                }
            }
        }
        if is_starting() {
            StartingInspection {}
        }
        // A wait the provider asked for (#948): the scan is waiting out a rate limit or an
        // overload, which is not a stall; say so and when it retries, in place of the
        // stall warning. Semgrep reading large files is no stall either. Otherwise the stall
        // warning: shown when the job has been idle above the threshold. The server sends
        // idle_ms; we show a warning if it's over 2 minutes (`STALL_AFTER_MS`).
        if auditing() {
            if let Some(wait) = scan_provider_wait() {
                div { class: "scan-provider-wait",
                    span { class: "scan-provider-wait-icon", "\u{23f3}" }
                    span { class: "scan-provider-wait-text", "{provider_wait_line(&wait)}" }
                }
            } else if let Some(idle) = scan_idle_ms() {
                if let Some(line) = still_reading_line(idle, det_progress().as_ref()) {
                    div { class: "scan-provider-wait",
                        span { class: "scan-provider-wait-icon", "\u{23f3}" }
                        span { class: "scan-provider-wait-text", "{line}" }
                    }
                } else if idle > STALL_AFTER_MS {
                    div { class: "run-stall-warning scan-stall-warning",
                        div { class: "run-stall-warning-head",
                            span { class: "run-stall-icon", "\u{26a0}" }
                            span { class: "run-stall-title", "No progress for {format_idle(idle)}: the inspection may be stalled" }
                            if let Some(job) = following() {
                                StopInspection { job, stalled: true }
                            }
                        }
                    }
                }
            }
        }
        // Deterministic-scan PROGRESS — rendered ABOVE the AI agent-activity drawer.
        // Shows the deterministic pass's per-tool start/run/done + findings count and
        // an overall done/total. It's the PRIMARY progress view in deterministic-only
        // mode (where the AI drawer below is empty).
        if let Some(dp) = det_progress() {
            DeterministicProgress { progress: dp }
        }
        // Background-job FAILURE banner (silent-death fix): rendered UNCONDITIONALLY,
        // not gated on `audited.is_some()` below — a failed or vanished job never
        // produces a report, so this is the only place a failure would ever surface.
        // The run's cost against the amount approved, live and after it ends; a pause
        // before going over offers the one-click approval. Nothing without a spend limit.
        CostCheckpointPanel {
            checkpoint: cost_checkpoint(),
            run_id: audit().as_ref().and_then(|a| a.run_id.clone()),
            step: approve_step(),
            busy: is_running(),
            on_ask: Some(EventHandler::new(move |()| { let next = approve_step.peek().ask(); approve_step.set(next); })),
            on_back: Some(EventHandler::new(move |()| { let next = approve_step.peek().back(); approve_step.set(next); })),
            on_stop: Some(EventHandler::new(move |()| { let next = approve_step.peek().stop(); approve_step.set(next); })),
            on_confirm: Some(on_approve_confirm),
        }
        ScanJobFailedBanner { message: job_failed_message(), rule_file: job_failed_rule_file() }
    };
    let running = rsx! {
        RunStatusPlace { last: true, {running} }
    };
    // Results that were here before are still known, and the store takes what is decided on them.
    // Only the draft waits: it is read, and what changed in it taken over, before it is saved.
    let draft_line = draft_waits().map(|why| rsx! { DraftWaits { why } });
    if let Some(why) = draft_waits().filter(|_| !draft_loaded()) {
        return rsx! {
            DraftWaits { why }
            {running}
            if !auditing() && audited.is_some() {
                p { class: "scan-section-sub",
                    "The inspection has ended. Its result shows as soon as the saved draft is read."
                }
            }
        };
    }
    // The lists of the other buttons. Each is mounted alone, in the place of the table.
    let informational = rsx! {
        if shown_view == InspectionView::Patterns {
            PatternsPanel {
                view: audited
                    .as_ref()
                    .map(|a| a.patterns_across_services.clone())
                    .unwrap_or_default(),
                titles: pattern_titles(),
            }
        } else if shown_view == InspectionView::Conventions {
            // The WHOLE finding set, not this surface's rows: per §13 the convention
            // behind a rule's Deviation rows is adoptable too, and those rows live on
            // the Queue. `adoptable_conventions` does the routing.
            ConventionsPanel {
                findings: findings.clone(),
                on_open_hub: Callback::new(move |r: RuleHubRequest| hub_open.set(Some(r))),
                model: adoption(),
                busy: committing(),
                only_unopened: unopened_only(),
                on_clear_filter: Callback::new(move |()| unopened_only.set(false)),
                on_toggle: {
                    let rows = findings.clone();
                    Callback::new(move |key: String| {
                        // A convention that differs from the rule's default is off until
                        // ticked, so the toggle goes through the convention itself.
                        match adoptable_conventions(&rows).into_iter().find(|c| c.key() == key) {
                            Some(c) => adoption.write().toggle_adopted_for(&c),
                            None => adoption.write().toggle_adopted(&key),
                        }
                    })
                },
                // THE ONE WRITER of the openness record. Nothing else in this file
                // calls `mark_opened`, which is what makes the dialog's "not opened"
                // count a record of a gesture rather than an inference.
                on_open: Callback::new(move |key: String| {
                    adoption.write().mark_opened(&key);
                }),
                on_commit: Callback::new(move |repo: String| {
                    commit_dialog.set(Some(CommitDialogState::open(
                        KindSurface::Conventions,
                        repo,
                    )));
                }),
                // §13's "with a jump into the Queue". Byte-for-byte the rule hub's
                // own jump (a column filter plus the kind switch), so there is one
                // way to land on a rule's rows rather than two that can diverge.
                on_review_exceptions: Callback::new(move |rule_id: String| {
                    kept_table.show_rule(&rule_id);
                    queue_rule_filter.set(Some(rule_id));
                    view_on.set(InspectionView::Queue);
                }),
            }
        } else if shown_view == InspectionView::NoConvention {
            NoConventionPanel {
                findings: findings_on_surface(&findings, KindSurface::NoConvention),
                conventions: convention_records.clone(),
                rulings_unread,
                on_ruling: {
                    let (folder, project_id) = (folder.clone(), project_id.clone());
                    Callback::new(move |(repo, rule, action): (String, String, super::queue_table::RulingAction)| {
                        let (folder, project_id) = (folder.clone(), project_id.clone());
                        let seen = shown_ruling(&repo, &rule);
                        rule_on(folder, project_id, (repo, rule), (action, seen), review_refresh, move |ruled| {
                            if let Err(msg) = ruled {
                                crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, msg);
                            }
                        });
                    })
                },
                on_open_hub: Callback::new(move |r: RuleHubRequest| hub_open.set(Some(r))),
                model: adoption(),
                busy: committing(),
                on_recommend: Callback::new(move |pick: RecommendationPick| {
                    adoption.write().set_recommendation(&pick.key, pick.option_id);
                }),
                on_open: Callback::new(move |key: String| {
                    adoption.write().mark_opened(&key);
                }),
                on_commit: Callback::new(move |repo: String| {
                    commit_dialog.set(Some(CommitDialogState::open(
                        KindSurface::NoConvention,
                        repo,
                    )));
                }),
            }
        } else if shown_view == InspectionView::NotAssessed {
            NotAssessedPanel {
                findings: findings_on_surface(&findings, KindSurface::NotAssessed),
                on_open_hub: Callback::new(move |r: RuleHubRequest| hub_open.set(Some(r))),
            }
        }
    };

    let project_missing = project_id.is_empty();
    // Sends the inspection the pre-flight is of.
    let start_now = use_callback(move |()| {
        if is_running() {
            return;
        }
        // A tick of this very moment, before the screen was drawn again.
        if rules_changed() {
            plan_is_old(ChangedChoice::Other);
            return;
        }
        let Some(p) = pending_start.take() else {
            return;
        };
        preflight.set(None);
        audit.set(None);
        // Decisions are the server's and carry across a re-audit by site key
        // (an exact match keeps its decision; a moved or new site is
        // Unresolved because its key is not in the map). The map is NOT
        // cleared: the write-through bridge would read that as the reviewer
        // undoing every decision.
        triage_view.set(TriageState::Unresolved);
        view_on.set(InspectionView::Queue);
        detail_finding.set(None);
        // Clear any PREVIOUS run's failure banner — a fresh scan starting
        // is not itself a failure, and a stale message here would look
        // like this new run already failed before it even began.
        forget_job_failure(job_failed_message, job_failed_rule_file, rule_file_focus);
        run.begin();
        // A job of the server, kept above the page: whichever screen shows by
        // then, the answer to the start and the run are followed.
        let (given, folder) = (project_here.peek().clone(), app_folder());
        run.spawn(async move {
            let project = project_of(given, &folder).await.unwrap_or_default();
            let started = jobs
                .begin(folder, project, move |folder, project| async move {
                    audit_job_start(
                        &folder,
                        &project,
                        &p.repos,
                        &p.rules,
                        &p.exec_mode,
                        p.incremental,
                        p.deep,
                        p.run_ai_review,
                        p.run_deterministic,
                        p.max_cost_usd,
                    )
                    .await
                })
                .await;
            match started {
                Ok(job) => run.follow(job, jobs).await,
                Err(why) => run.not_started(format!("The inspection was not started: {why}")),
            }
        });
    });
    // For the two buttons that wait until a changed setting is stored.
    let (writes_start, project_start) = (writes_out.clone(), project_id.clone());
    let (writes_audit, project_audit) = (writes_out.clone(), project_id.clone());
    rsx! {
        {draft_line}
        // The saved draft cannot be read: this screen saves nothing over it. A banner, not a
        // toast, because it stays true for as long as the screen is open.
        if draft_unreadable() {
            div { class: "decisions-banner", role: "alert",
                span {
                    "Your saved review could not be read, so this screen is not saving this review. \
                     The saved file is untouched and nothing was deleted. Your decisions are still \
                     saved to the decision store."
                }
            }
        }
        // The decision store could not be read: say so, never draw a decision as Unresolved.
        if let Some(text) = decision_banner().filter(|_| !unsent()) {
            div { class: "decisions-banner", role: "alert",
                span { "{text}" }
                button {
                    class: "btn-run",
                    "data-control": DECISIONS_RETRY_CONTROL,
                    onclick: move |_| {
                        let desk = desk.peek().clone();
                        // The project was asked for while the server was away: without it there is
                        // no table to read.
                        if project_missing {
                            let mut project = active_project_res;
                            project.restart();
                        }
                        spawn(async move {
                            if let Some(desk) = desk {
                                desk.read(&Default::default()).await;
                            }
                            // The table and its counts are read again with it.
                            review_refresh += 1;
                        });
                    },
                    "Retry"
                }
            }
        }
        if unsent() {
            div { class: "decisions-banner", role: "alert", span { "{UNSENT_DECISIONS}" } }
        }
        for text in gave_way() {
            div { class: "decisions-error", role: "alert", RuleWords { text: text } }
        }
        NotTakenLines { lines: sync_errors, desk }
        // Row-detail modal: hosted here, at the results-subtree root, so it is NOT a
        // sibling of the chorale table (see RuleDetailModal for why).
        RuleDetailModal {}
        // THE INTERNAL REVIEW-TIME STATS (step 7a): per repo, per group type, per severity.
        // Hosted here for the same reason as every overlay. Computed when it opens from the live
        // log and the current dispositions; close and reopen to refresh. Not part of any export.
        if stats_open() {
            {
                let stats = camerata_ui_core::review_stats::ReviewStats::compute(
                    &review.log(),
                    &queue_findings,
                    &dispositions.read(),
                );
                let json = stats.to_json();
                rsx! {
                    super::review::ReviewStatsModal {
                        stats,
                        advisory: advisory_panel(),
                        on_save: Callback::new(move |()| {
                            let json = json.clone();
                            spawn(async move {
                                // A cancelled dialog is silent; a failed write is not.
                                if save_text("camerata-review-time.json", json).await
                                    == Some(false)
                                {
                                    crate::toast::push_toast(
                                        toasts,
                                        crate::toast::ToastKind::Error,
                                        "Could not save the review-time stats file. Check the folder and try again.",
                                    );
                                }
                            });
                        }),
                        on_close: Callback::new(move |()| {
                            stats_open.set(false);
                            focus_detail_pane();
                        }),
                    }
                }
            }
        }
        // THE STACKED GROUP VIEW (work order B.2), hosted here for the same reason. It is a
        // layer UNDER the code viewer (lower z-index, and first in the DOM so order agrees).
        super::stack::StackRoot {}
        // THE COMMAND PALETTE (work order B.8), hosted here for the same reason. It is refused
        // while the viewer or the stack is up, so it never opens over them.
        super::palette::PaletteRoot {}
        // THE CODE VIEWER, hosted here for the same reason: it is a full-window overlay.
        super::viewer::ViewerRoot {}
        // THE RULE HUB (design §8). Hosted at the same root and for the same reason: it is an
        // overlay, and an overlay that is a sibling of a chorale table left a ghost
        // click-eater in the desktop webview.
        if let Some(hub) = open_hub {
            RuleHubModal {
                hub,
                alternatives: open_hub_alternatives,
                // ONE jump, and it is the derivation's own `hub.jump`. Into the Queue it is a
                // COLUMN FILTER — design §8's "a filter, not a hyperlink graph" — so the
                // curator lands in a normal, visibly filtered table with the controls to clear
                // it already on screen, rather than in a special mode he has to find his way
                // out of. Into a panel it is just the kind switcher, flipped.
                on_jump: Callback::new(move |surface: KindSurface| {
                    if surface == KindSurface::Queue {
                        queue_rule_filter
                            .set(hub_open.peek().as_ref().map(|r| r.rule_id.clone()));
                    }
                    if let (KindSurface::Queue, Some(hub)) = (surface, hub_open.peek().as_ref()) {
                        kept_table.show_rule(&hub.rule_id);
                    }
                    view_on.set(InspectionView::of_surface(surface));
                    hub_open.set(None);
                }),
                on_close: Callback::new(move |()| hub_open.set(None)),
                on_open_place: Some(Callback::new(move |p: super::queue_table::PlaceOpen| {
                    place_open.set(Some(p));
                })),
                // The reviewer's ruling on the standard: accept an option, leave it to the
                // client or withdraw. Saved on the server; the review is read again after.
                on_ruling: {
                    let (folder, project_id) = (folder.clone(), project_id.clone());
                    Some(Callback::new(move |action: super::queue_table::RulingAction| {
                        let Some(req) = hub_open.peek().clone() else {
                            return;
                        };
                        let (folder, project_id) = (folder.clone(), project_id.clone());
                        let seen = shown_ruling(&req.repo, &req.rule_id);
                        let standard = (req.repo, req.rule_id);
                        rule_on(folder, project_id, standard, (action, seen), review_refresh, move |ruled| match ruled {
                            Ok(()) => hub_open.set(None),
                            Err(msg) => crate::toast::push_toast(
                                toasts,
                                crate::toast::ToastKind::Error,
                                msg,
                            ),
                        });
                    }))
                },
            }
        }
        // THE PLACE VIEWER, above the hub: the code viewer on one place the hub listed.
        if let Some(place) = place_open.read().clone() {
            {
                let choice = audited_shas(&report, audited.as_ref());
                rsx! {
                    super::super::place_viewer::PlaceViewer {
                        sha: choice.shas.get(&place.repo).cloned().unwrap_or_default(),
                        sha_conflict: choice.conflicts.contains(&place.repo),
                        project_id: project_id.clone(),
                        on_close: Callback::new(move |()| place_open.set(None)),
                        place,
                    }
                }
            }
        }
        // THE COMMIT DIALOG (Q4's gate). Hosted at the results-subtree root for the same
        // reason the hub is: an overlay that is a sibling of a chorale table left a ghost
        // click-eater in the desktop webview.
        //
        // ON FOCUS AND THE PANE'S KEYS. The dialog takes keyboard focus, and the destination
        // it asks the curator to type contains `c`, `i`, `t` and `f` more often than not. It
        // cannot arm the detail pane's disposition keys, for two independent reasons, and
        // both are asserted rather than assumed:
        //
        //  * STRUCTURAL — the dialog is raised only from the Conventions and No-convention
        //    panels, which render in the `else if` branches where `FindingsTable` (and so the
        //    pane, and so the keydown handler that lives on it) is not mounted at all.
        //  * BY CONSTRUCTION — `pane_command`'s scope gate is unconditional: anything but
        //    `PaneFocus::Cursor` returns `None` for every key, and the dialog's input is not
        //    the pane's cursor. `pane_keys_armed` is DEFINED as that same call, so the
        //    indicator cannot disagree with the handler.
        if let Some(dialog) = commit_dialog() {
            {
                let mut plan = match dialog.surface {
                    KindSurface::NoConvention => CommitPlan::recommendations(
                        &split_rules(&findings),
                        &adoption.read(),
                        &dialog.destination,
                    ),
                    _ => CommitPlan::conventions(
                        &adoptable_conventions(&findings),
                        &adoption.read(),
                        &dialog.destination,
                    ),
                };
                with_answers(&mut plan.adopted, &dialog.answers, &result_rules);
                let rules = result_rules.clone();
                let typed = dialog.typed.clone();
                let commit_plan = plan.clone();
                let project_id_commit = project_id.clone();
                let scanned = report.repos.clone();
                let write_files =
                    crate::features::on(crate::features::Feature::EmitRulesToRepos);
                rsx! {
                    ConventionCommitDialog {
                        plan,
                        typed: typed.clone(),
                        busy: committing(),
                        question: dialog.question.clone(),
                        on_choose: Callback::new(move |(rule, option): (String, String)| {
                            if let Some(d) = commit_dialog.write().as_mut() {
                                d.question = d.question.take().and_then(|q| q.without(&rule));
                                d.answers.insert(rule, option);
                            }
                        }),
                        on_typed: Callback::new(move |v: String| {
                            if let Some(d) = commit_dialog.write().as_mut() {
                                d.typed = v;
                            }
                        }),
                        on_cancel: Callback::new(move |()| commit_dialog.set(None)),
                        // Exit 2 — the safer path, offered rather than implied. It closes the
                        // dialog and narrows the panel to exactly the rules the commit would
                        // write unopened. It does NOT mark them opened: that would be the gate
                        // clearing its own warning.
                        on_review_unopened: Callback::new(move |()| {
                            unopened_only.set(true);
                            commit_dialog.set(None);
                        }),
                        on_commit: Callback::new(move |()| {
                            // THE ENFORCEMENT. The button's `disabled` attribute is a hint to
                            // the eye; this re-check is what actually holds, and it reads the
                            // same `commit_gate` the dialog rendered.
                            let typed = commit_dialog
                                .peek()
                                .as_ref()
                                .map(|d| d.typed.clone())
                                .unwrap_or_default();
                            if !commit_gate(&commit_plan, &typed).is_armed() {
                                return;
                            }
                            let project_id = project_id_commit.clone();
                            let destination = commit_plan.destination_repo.clone();
                            let adopted = commit_plan.adopted.clone();
                            let scanned = scanned.clone();
                            let rules = rules.clone();
                            let (answers, asked_repos) = commit_dialog
                                .peek()
                                .as_ref()
                                .map(|d| (d.answers.clone(), d.asked_repos.clone()))
                                .unwrap_or_default();
                            committing.set(true);
                            let left = crate::cockpit::tree::LeftBehind::here();
                            let (folder, project) = (app_folder(), project_id.clone());
                            let write = {
                                let (destination, adopted) = (destination.clone(), adopted.clone());
                                let answers = answers.clone();
                                async move {
                                    commit_adoptions(
                                        &folder,
                                        &project_id,
                                        &destination,
                                        &adopted,
                                        &answers,
                                        &rules,
                                        write_files,
                                    )
                                    .await
                                }
                            };
                            let written = move |done: Result<String, CompleteRefusal>| {
                                committing.set(false);
                                let (ok, msg) = match done {
                                    Ok(msg) => (true, msg),
                                    Err(refusal) if refusal.conflicts.is_empty() => {
                                        (false, refusal.message)
                                    }
                                    Err(question) => {
                                        if let Some(d) = commit_dialog.write().as_mut() {
                                            for c in &question.conflicts {
                                                d.asked_repos.extend(question.repos_of(&c.rule_id));
                                            }
                                            d.question = Some(question);
                                        }
                                        return;
                                    }
                                };
                                if ok {
                                    commit_dialog.set(None);
                                    // The draft holds the adoption too, or completing onboarding
                                    // would take the rule for one nobody ticked. The table is
                                    // drawn anew for it: a tick of this moment is kept first.
                                    ticks_on_screen.keep();
                                    adopt_on_screen(
                                        &mut repo_selection.write(),
                                        &mut chosen.write(),
                                        &scanned,
                                        &destination,
                                        &adopted,
                                    );
                                    // An answer is for every repository, as the question said.
                                    let everywhere = [scanned, asked_repos].concat();
                                    for (rule, option) in &answers {
                                        pick_everywhere(
                                            &mut chosen.write(),
                                            &everywhere,
                                            rule,
                                            option,
                                        );
                                    }
                                    ticks_changed += 1;
                                }
                                crate::toast::push_toast(
                                    toasts,
                                    if ok {
                                        crate::toast::ToastKind::Info
                                    } else {
                                        crate::toast::ToastKind::Error
                                    },
                                    msg,
                                );
                            };
                            crate::cockpit::tree::run_to_the_end_of(&project, write, written, move |done| {
                                left.hear("Adopted rules", done.map(|_| ()).map_err(|r| r.message));
                            });
                        }),
                    }
                }
            }
        }
        // Finding-detail modal: click any findings row to read the violated rule's full
        // directive + the complete explanation the row cell truncates.
        if let Some(f) = detail_finding() {
            {
                let directive = descriptions_modal.get(&f.rule_id).cloned();
                let mut detail_finding = detail_finding;
                rsx! {
                    div { class: "rule-modal-overlay", onclick: move |_| detail_finding.set(None),
                        div { class: "rule-modal", onclick: move |e| e.stop_propagation(),
                            crate::cockpit::esc::EscLayer { on_close: move |()| detail_finding.set(None) }
                            div { class: "rule-modal-head",
                                span { class: "rule-modal-id", "{f.rule_id}" }
                                button { class: "rule-modal-close", onclick: move |_| detail_finding.set(None), "\u{2715}" }
                            }
                            div { class: "rule-modal-meta",
                                span { class: "rule-modal-tag", "severity · {f.severity}" }
                                span { class: "rule-modal-tag", "{finding_location_label(&f)}" }
                                span { class: "rule-modal-tag", "{f.status}" }
                                // Authority: deterministic floor (stable, gateable) vs AI-advisory
                                // (model-inferred, id/severity may vary run-to-run).
                                span { class: "rule-modal-tag",
                                    "{Authority::of(&f, is_enforced_floor(&f.rule_id)).in_words()}"
                                }
                            }
                            if let Some(d) = directive {
                                p { class: "rule-modal-label", "Rule violated" }
                                p { class: "rule-modal-detail", LongText { text: d } }
                            }
                            p { class: "rule-modal-label", "Finding" }
                            p { class: "rule-modal-title", "{f.snippet}" }
                            // Enclosing-code-block context (finding-code-context feature,
                            // docs/design/2026-07-27_finding-code-context.md) and the
                            // recommended fix (docs/design/2026-07-26_audit-report-refinements.md),
                            // each a fresh section per finding.
                            FindingDetailSections {
                                finding: f.clone(),
                                // The viewer lives in the Queue, so the door only exists while
                                // the Queue is the surface on screen. The modal closes; the
                                // Queue aims its cursor at this finding and opens the viewer.
                                on_open_viewer: (old && view_on() == InspectionView::Queue).then(|| {
                                    let key = finding_key(&f);
                                    let mut req = viewer_request.0;
                                    Callback::new(move |()| {
                                        req.set(Some(key.clone()));
                                        detail_finding.set(None);
                                    })
                                }),
                            }
                            p { class: "rule-modal-label", "Explanation" }
                            {
                                // Bold the calibration "[needs review: …]" flag so the reason it
                                // was hedged stands out from the explanation body.
                                let (body, nr) = split_needs_review(&f.detail);
                                rsx! {
                                    p { class: "rule-modal-detail",
                                        LongText { text: body }
                                        if let Some(reason) = nr {
                                            " "
                                            b { class: "nr-inline",
                                                if reason.is_empty() { "[needs review]" } else { "[needs review: {reason}]" }
                                            }
                                        }
                                    }
                                }
                            }
                            if !f.also_matches.is_empty() {
                                p { class: "rule-modal-label", "Also violates at this location" }
                                div { class: "rule-modal-meta",
                                    for rid in f.also_matches.iter() {
                                        span { class: "rule-modal-tag", "{rid}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        div { class: "scan-results",
            if let Some(msg) = report.message.clone() {
                {
                    // Feature B — the compliance-safety gate: a `CliFallbackWarn` resolution
                    // (API-required, no key, but the project's "Allow Claude CLI" toggle is ON)
                    // doesn't abort the scan — it proceeds on the operator's personal-subscription
                    // CLI and folds a `⚠ COMPLIANCE:`-prefixed warning into this same joined-by-
                    // " · " message alongside routine scan notes (see `audit_repos` in
                    // crates/server/src/onboard.rs). Split those parts out into a dedicated,
                    // higher-alarm banner so a compliance-relevant event can never be mistaken
                    // for routine scan trivia buried in the plain note line.
                    let (compliance_notes, other_notes) = split_compliance_notes(&msg);
                    rsx! {
                        for note in compliance_notes.iter() {
                            div { class: "compliance-warning-banner",
                                span { class: "compliance-warning-icon", "\u{26a0}" }
                                div {
                                    p { class: "compliance-warning-title", "Compliance warning" }
                                    p { class: "compliance-warning-text", RuleWords { text: note.clone() } }
                                }
                            }
                        }
                        if let Some(rest) = other_notes {
                            p { class: "scan-note", WholeList { items: camerata_ui_core::long_text::notes_of(&rest) } }
                        }
                    }
                }
            }
            div { class: "scan-summary",
                span { class: "scan-stat",
                    span { class: "scan-stat-n", "{report.repos.len()}" }
                    " repos"
                }
                // Before an inspection there is nothing to say about findings, and the files are
                // the ones Propose rules found: nothing has been inspected yet.
                if audited.is_some() {
                    span { class: "scan-stat",
                        span { class: "scan-stat-n", "{headline.total}" }
                        " findings"
                    }
                    span { class: "scan-stat",
                        span { class: "scan-stat-n high", "{headline.high}" }
                        " high severity findings"
                    }
                    span { class: "scan-stat",
                        span { class: "scan-stat-n high", "{headline.enforced}" }
                        " enforced (new)"
                    }
                    if headline.preview > 0 {
                        span { class: "scan-stat",
                            title: "Found by rules that are not enforced until they are wired into CI. They are open findings: nobody waived them.",
                            span { class: "scan-stat-n", "{headline.preview}" }
                            " preview (not enforced yet)"
                        }
                    }
                    span { class: "scan-stat",
                        span { class: "scan-stat-n", "{headline.suppressed}" }
                        " suppressed (debt/waived)"
                    }
                    if headline.added > 0 {
                        span { class: "scan-stat",
                            title: "Rows of the review that the inspection did not report: findings the reviewer added, and rows the review set apart.",
                            span { class: "scan-stat-n", "{headline.added}" }
                            " added in the review"
                        }
                    }
                }
                span { class: "scan-stat",
                    span { class: "scan-stat-n", "{report.files_scanned}" }
                    if audited.is_some() { " files scanned" } else { " files found" }
                }
                if report.files_excluded > 0 {
                    span { class: "scan-stat",
                        span { class: "scan-stat-n", "{report.files_excluded}" }
                        " excluded as noise"
                    }
                }
                if !report.excluded_mechanical_rules.is_empty() {
                    span { class: "scan-stat",
                        title: "They are listed below.",
                        span { class: "scan-stat-n", "{report.excluded_mechanical_rules.len()}" }
                        " mechanical rule(s) enforced in CI, not scanned"
                    }
                }
            }
            if !report.coverage_notes.is_empty() {
                // The notes can run to hundreds of lines on a many-repo scan, so they sit in a
                // collapsed container whose open body scrolls inside itself. The header counts
                // every note; a note repeated across repos is one group line (#1583). Every row
                // uses the same fixed columns (tool | repo | message) so each message starts at
                // one x.
                details { class: "scan-coverage-notes",
                    summary { class: "scan-coverage-summary",
                        span { class: "scan-coverage-notes-title", "Scan coverage" }
                        span { class: "scan-coverage-count", "{report.coverage_notes.len()}" }
                    }
                    div { class: "scan-coverage-grid",
                        for group in super::coverage_groups::group_coverage_notes(&report.coverage_notes) {
                            if group.repos.len() > 1 {
                                details { class: "scan-coverage-group",
                                    summary { class: "scan-coverage-group-head",
                                        span { class: "scan-coverage-note-tool", title: "{group.tool}", "{group.tool}" }
                                        span { class: "scan-coverage-note-repo", "{group.repos.len()} repos" }
                                        span { class: "scan-coverage-note-msg", "{group.message}" }
                                    }
                                    ul { class: "scan-coverage-group-repos",
                                        for repo in group.repos.iter() {
                                            li { key: "{repo}", title: "{repo}", "{repo}" }
                                        }
                                    }
                                }
                            } else {
                                div { class: "scan-coverage-note",
                                    span { class: "scan-coverage-note-tool", title: "{group.tool}", "{group.tool}" }
                                    // #894: the repository the note is about. A note about the
                                    // whole scan leaves the cell empty so columns stay aligned.
                                    if let Some(repo) = group.repos.first() {
                                        span { class: "scan-coverage-note-repo", title: "{repo}", "{repo}" }
                                    } else {
                                        span { class: "scan-coverage-note-norepo" }
                                    }
                                    span { class: "scan-coverage-note-msg", "{group.message}" }
                                }
                            }
                        }
                    }
                    // A tool a changed install kept from running (#709), the dependency audit's
                    // osv-scanner among them: one button per tool (#1115).
                    for (i , note) in report.coverage_notes.iter().enumerate() {
                        if report.coverage_notes[..i].iter().all(|earlier| {
                            camerata_api_types::tool_reinstall::refused_tool(&earlier.message)
                                != camerata_api_types::tool_reinstall::refused_tool(&note.message)
                        }) {
                            ReinstallToolButton {
                                key: "{i}",
                                id: format!("coverage-note-reinstall-{i}"),
                                text: note.message.clone(),
                            }
                        }
                    }
                }
            }

            if !report.excluded_mechanical_rules.is_empty() {
                FoldedBlock {
                    class: "scan-coverage-notes",
                    title: "Mechanical rules enforced in CI, not scanned",
                    count: report.excluded_mechanical_rules.len().to_string(),
                    LongList { items: report.excluded_mechanical_rules.clone() }
                }
            }

            // Onboarding status + lifecycle actions. The post-scan steps (audit, triage,
            // apply, wire-CI) are all optional, so "Complete onboarding" is available here.
            div { class: "onboard-actionbar",
                if let Some(reason) = save_error() {
                    span { class: "onboard-save-error", role: "alert", "Draft not saved: " RuleWords { text: reason } }
                } else if let Some(ts) = last_saved() {
                    span { class: "onboard-saved", "✓ Auto-saved at {ts}" }
                }
                if finish_waits() {
                    span { class: "onboard-save-error", role: "status", {WAITS_FOR_THE_DRAFT} }
                }
                div { class: "onboard-actionbar-spacer" }
                if anew_waits() {
                    span { class: "onboard-save-error", role: "status", {project_inspection::ANEW_WAITS} }
                } else {
                    span { class: "onboard-anew-hint", {project_inspection::EARLIER_ARE_KEPT} }
                }
                button {
                    class: "btn-secondary danger",
                    "data-control": CTRL_START_OVER,
                    disabled: anew_waits() || !draft_loaded(),
                    onclick: move |_| {
                        if restart_arm() {
                            let (folder, kept_anew) = (folder.clone(), kept_restart.clone());
                            let above = above_restart.clone();
                            let desk = desk.peek().clone();
                            let writes = writes_out.clone();
                            spawn(async move {
                                let given = project_here.peek().clone();
                                let (project, stored) =
                                    decisions_are_stored(desk, given, &folder, &writes, dispositions).await;
                                restart_arm.set(false);
                                if !stored {
                                    crate::toast::push_toast(
                                        toasts,
                                        crate::toast::ToastKind::Error,
                                        project_inspection::ANEW_WAITS,
                                    );
                                    return;
                                }
                                match clear_onboarding_draft(&folder, &project).await {
                                    Ok(()) => {
                                        run.start_anew();
                                        kept_anew.start_anew();
                                        above.start_anew(&project);
                                        onboard_scan.set(None);
                                    }
                                    Err(why) => crate::toast::push_toast(
                                        toasts,
                                        crate::toast::ToastKind::Error,
                                        why,
                                    ),
                                }
                            });
                        } else {
                            restart_arm.set(true);
                        }
                    },
                    if restart_arm() { {project_inspection::SET_UP_ANEW_CONFIRM} } else { {project_inspection::SET_UP_ANEW} }
                }
                button {
                    class: "btn-run",
                    "data-control": CTRL_COMPLETE,
                    disabled: finishing() || anew_waits(),
                    onclick: move |_| {
                        let (saves, folder) = (saves_complete.clone(), folder_complete.clone());
                        let kept_done = kept_complete.clone();
                        let above = above_complete.clone();
                        let (desk, writes) = (desk.peek().clone(), writes_complete.clone());
                        finishing.set(true);
                        complete_refusal.set(None);
                        spawn(async move {
                            let given = project_here.peek().clone();
                            if !decisions_are_stored(desk, given, &folder, &writes, dispositions).await.1 {
                                crate::toast::push_toast(
                                    toasts,
                                    crate::toast::ToastKind::Error,
                                    project_inspection::ANEW_WAITS,
                                );
                                finishing.set(false);
                                return;
                            }
                            draft_is_saved(&saves, finish_waits).await;
                            match complete_onboarding(&folder).await {
                                Ok(()) => {
                                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, "Onboarding complete. Rules saved to the project.");
                                    run.start_anew();
                                    kept_done.start_anew();
                                    if let Some(project) = project_here.peek().as_deref() {
                                        above.start_anew(project);
                                    }
                                    onboard_scan.set(None);
                                    view.set(CockpitView::Stories);
                                }
                                Err(refusal) if refusal.conflicts.is_empty() => {
                                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, refusal.message);
                                }
                                Err(refusal) => complete_refusal.set(Some(refusal)),
                            }
                            finishing.set(false);
                        });
                    },
                    if finishing() { "Finishing…" } else { "Complete onboarding" }
                }
            }
            if let Some(refusal) = complete_refusal() {
                OptionConflicts {
                    refusal,
                    on_choose: {
                        let repos = report.repos.clone();
                        Callback::new(move |(rule, option): (String, String)| {
                            // Also where the rule is saved outside this scan.
                            let mut everywhere = repos.clone();
                            if let Some(refusal) = complete_refusal.peek().as_ref() {
                                everywhere.extend(refusal.repos_of(&rule));
                            }
                            pick_everywhere(&mut chosen.write(), &everywhere, &rule, &option);
                            let left = complete_refusal.peek().clone();
                            complete_refusal.set(left.and_then(|r| r.without(&rule)));
                        })
                    },
                }
            }

            // The detected stack list, with the AI app chip and its "Found in" line (#370).
            DetectedStacks { stacks: report.stacks.clone() }

            // ── Phase 1 result: the proposed ruleset to pick from ──────────────
            p {
                class: "scan-section-h",
                // The walkthrough points here for the stack rules.
                "data-tour": camerata_ui_core::walkthrough::target::RULES,
                "1. Choose rules"
            }
            ChooseRulesIntro {}
            p { class: "scan-section-sub", "Click a rule row to read its full context and choose its alternative." }
            // Per-repo view switch (multi-repo only): pick which repo's recommended-rule
            // table to view + select. Each repo keeps its own selection; the audit runs every
            // repo against its own picks.
            if multi_repo {
                div { class: "repo-select",
                    label { class: "repo-select-label", "Repo ruleset:" }
                    select {
                        class: "repo-select-input",
                        value: "{viewed_repo}",
                        onchange: move |e| {
                            ticks_on_screen.keep();
                            viewed_repo.set(e.value());
                        },
                        for repo in report.repos.iter() {
                            option { key: "{repo}", value: "{repo}", "{repo}" }
                        }
                    }
                    span { class: "repo-select-hint",
                        "Showing rules for this repo. Each repo has its own selection; the inspection checks every repo against its own rules."
                    }
                }
            }
            // Author custom rules (#49) — they appear in the Custom / Custom Global groups below.
            CustomRulesPanel { all_repos: report.repos.clone(), editor: review_now.writing }
            {
                let repos_audit = report.repos.clone();
                let recommended_audit = recommended_mode.clone();
                let mut audit_now = move |rules: Vec<SelectedAuditRule>| {
                            // The finder as it is now: this may have waited for its change.
                            let live = live_project.and_then(|l| l.0.peek().clone());
                            let now = live.or_else(|| active_project_res.peek().clone().flatten());
                            let finder = now.map(|p| p.review.finder).unwrap_or_default();
                            let repos = repos_audit.clone();
                            let choices = run_choices.get();
                            let mode = choices.mode.unwrap_or(recommended_audit.clone());
                            // The checks the operator picked, as the two request flags.
                            let (ai, det) = choices.checks.flags();
                            let deep = choices.deep && ai;
                            // The Agent finder always inspects every file; the Engine finder
                            // is incremental unless Full inspection is ticked (only files
                            // changed since the last inspection cost AI tokens).
                            let incremental = camerata_ui_core::scan::inspection_run::incremental_flag(finder, choices.full);
                            // A spend limit that is not a positive number stops the scan from
                            // starting (and says why) rather than silently running unlimited.
                            let max_cost = match camerata_ui_core::scan::parse_spend_limit(&choices.spend_limit) {
                                Ok(v) => v,
                                Err(msg) => {
                                    job_failed_message.set(Some(msg));
                                    return;
                                }
                            };
                            // Every scan runs as a saved server-side job, whatever the picked mode:
                            // the job is the only path that saves the run (its journal and
                            // checkpoints), so it is the only one "Run what remains" can resume,
                            // and its progress is pollable. The picked mode still decides HOW the
                            // model is called (see `exec_mode`); "Background job" is the server's
                            // default.
                            // Run mode is the Engine finder's: an Agent run sends the default, whatever
                            // an earlier Engine pick left in the box.
                            let exec_mode = if finder == camerata_api_types::project::ProjectFinder::Agent {
                                "auto".to_string()
                            } else {
                                job_exec_mode(&mode)
                            };
                            // The pre-flight first (#564): the plan of exactly this inspection is
                            // fetched and shown, and Start in the panel sends it.
                            let pending = PendingStart {
                                repos,
                                rules,
                                exec_mode,
                                incremental,
                                deep,
                                run_ai_review: ai,
                                run_deterministic: det,
                                max_cost_usd: max_cost,
                            };
                            forget_job_failure(job_failed_message, job_failed_rule_file, rule_file_focus);
                            pending_start.set(Some(pending.clone()));
                            preflight.set(Some(PreflightState::Loading));
                            spawn(async move {
                                let state = fetch_plan(&pending).await;
                                // A newer Inspect or a Back while this was in flight wins.
                                if pending_start.peek().as_ref() == Some(&pending) {
                                    preflight.set(Some(state));
                                }
                            });
                        };
                // Per-repo binding drives RECOMMENDATION (pre-selection), NOT visibility: every
                // repo's table shows the WHOLE rule library so the architect can manually add
                // ANY rule to ANY repo. (Filtering visibility by the repo binding hid rules that
                // were auto-suggested for a sibling repo — e.g. ci-cd suggested for repo A never
                // appeared in repo B's table, so it couldn't be added there at all.) The viewed
                // repo only changes which rules are pre-checked, via the seeded per-repo selection.
                let view_repo = if multi_repo { viewed_repo() } else { String::new() };
                // Merge in the user's custom rules (#49). VISIBLE in this repo's table = corpus
                // rules + Custom Global + this repo's own Custom rules (repo-scoped customs don't
                // leak into sibling repos). The cross-repo `all_rules` lookup gets EVERY custom
                // (all repos) so arm/audit can resolve them. The table is re-keyed on a custom
                // signature so creating/editing/deleting a custom rule remounts it with the change.
                let actual_repo = viewed_repo();
                let (visible_customs, all_customs, custom_sig) = {
                    let cust = custom_rules.read();
                    let all_repos = report.repos.clone();
                    let visible: Vec<ProposedRuleView> = cust
                        .iter()
                        .filter(|c| c.is_global() || c.domain.trim() == actual_repo)
                        .map(|c| c.to_proposed(&all_repos))
                        .collect();
                    let all: Vec<ProposedRuleView> = cust.iter().map(|c| c.to_proposed(&all_repos)).collect();
                    let sig = cust.iter().map(|c| format!("{}\u{1}{}", c.name, c.domain)).collect::<Vec<_>>().join("\u{2}");
                    (visible, all, sig)
                };
                let mut all_rules = report.proposed_rules.clone();
                all_rules.extend(all_customs);
                let mut visible_rules = report.proposed_rules.clone();
                visible_rules.extend(visible_customs);
                rsx! {
                    ProposedRulesTable {
                        // Key on the viewed repo + custom signature so switching repos OR adding/
                        // editing/deleting a custom rule remounts the table with the change. The
                        // key is the whole block's: the Start panel below remounts with the table.
                        key: "{view_repo}\u{1f}{custom_sig}\u{1f}{ticks_changed}",
                        rules: visible_rules.clone(),
                        view_repo: view_repo.clone(),
                        repo_selection,
                    }
                    StartPanel {
                        rules: visible_rules,
                        all_rules: all_rules.clone(),
                        view_repo,
                        repo_selection,
                        findings: findings.clone(),
                        ask_again,
                        would_inspect,
                        auditing: is_running(),
                        scan_block: scan_blocked.clone(),
                        over_limit: over_limit.clone(),
                        floor_on: checks.flags().1,
                        on_exclude: {
                            let exclude_pid = project_id.clone();
                            EventHandler::new(move |(repo, path): (String, String)| {
                                let pid = exclude_pid.clone();
                                spawn(async move {
                                    match exclude_file_by_agreement(&app_folder(), &pid, &repo, &path).await {
                                        Ok(list) => {
                                            crate::cockpit::scan_exclusions::publish_exclusions(&pid, list);
                                            repo_sizes.restart();
                                        }
                                        Err(why) => crate::toast::push_toast(
                                            toasts,
                                            crate::toast::ToastKind::Error,
                                            &why,
                                        ),
                                    }
                                });
                            })
                        },
                        on_remove: {
                            let remove_pid = project_id.clone();
                            EventHandler::new(move |pattern: String| {
                                let pid = remove_pid.clone();
                                spawn(async move {
                                    match remove_exclusion_pattern(&app_folder(), &pid, &pattern).await {
                                        Ok(list) => {
                                            crate::cockpit::scan_exclusions::publish_exclusions(&pid, list);
                                            repo_sizes.restart();
                                        }
                                        Err(why) => crate::toast::push_toast(
                                            toasts,
                                            crate::toast::ToastKind::Error,
                                            &why,
                                        ),
                                    }
                                });
                            })
                        },
                        on_audit: {
                            let (writes, project) = (writes_audit.clone(), project_audit.clone());
                            move |rules: Vec<SelectedAuditRule>| {
                                if !writes.any(&project) {
                                    return audit_now(rules);
                                }
                                // A setting that was just changed is on its way: the plan is made
                                // once the server has it.
                                pending_start.set(None);
                                preflight.set(Some(PreflightState::Loading));
                                let (writes, project) = (writes.clone(), project.clone());
                                let mut audit_now = audit_now.clone();
                                spawn(async move {
                                    let stored = writes.over(&project, WRITES_WAIT).await;
                                    let still_asked = pending_start.peek().is_none()
                                        && matches!(*preflight.peek(), Some(PreflightState::Loading));
                                    match (still_asked, stored) {
                                        (true, true) => audit_now(rules),
                                        (true, false) => setting_not_stored(),
                                        (false, _) => {}
                                    }
                                });
                            }
                        },
                        ExportProposedRulesCsv { rules: all_rules }
                    }
                }
            }

            // ── 2. Inspect: the run block, the estimate, the progress and the cost ──────────
            // The Inspect button is the Start panel's (above); it acts on the ticked rules and on
            // the choices here. The explanations live behind the "?" buttons.
            div { class: "audit-cta",
                p { class: "scan-section-h", "2. Inspect" }
                p { class: "scan-section-sub", "Tick the rules above, then press \u{201c}Inspect code against selected rules\u{201d}." }
                ThisRunLine {
                    project_id: project_id.clone(),
                    finder,
                    recommended_mode: recommended_mode.clone(),
                }
                if let Some(refusal) = preflight().and_then(refusal_of) {
                    OpenTheSetting { id: "preflight-open-setting", refusal }
                }
                if let Some(state) = preflight() {
                    PreflightPanel {
                        state,
                        busy: is_running(),
                        on_back: move |()| {
                            preflight.set(None);
                            pending_start.set(None);
                        },
                        on_again: move |()| ask_again += 1,
                        on_start: move |()| {
                            let (writes, project) = (writes_start.clone(), project_start.clone());
                            if !writes.any(&project) {
                                return start_now.call(());
                            }
                            // The plan is of the settings as they were. When the one that is on
                            // its way changes them, the plan is old and nothing starts.
                            let planned = pending_start.peek().clone();
                            crate::toast::push_toast(
                                toasts,
                                crate::toast::ToastKind::Info,
                                START_WAITS,
                            );
                            spawn(async move {
                                let stored = writes.over(&project, WRITES_WAIT).await;
                                let live = live_project.and_then(|l| l.0.peek().clone());
                                let same = live.is_none() || live == *planned_project.peek();
                                let still_asked = *pending_start.peek() == planned;
                                let old_now = matches!(*preflight.peek(), Some(PreflightState::Changed { .. }));
                                match (stored, still_asked) {
                                    (true, true) if same => start_now.call(()),
                                    (true, true) => {
                                        plan_is_old(ChangedChoice::Other);
                                        say_not_started(RUN_CHANGED_MEANWHILE);
                                    }
                                    (true, false) if old_now => say_not_started(RUN_CHANGED_MEANWHILE),
                                    (false, true) => setting_not_stored(),
                                    // It was put away with Back, or another one was asked for.
                                    (_, false) => {}
                                }
                            });
                        },
                    }
                }
                // Wiring mechanical rules into CI only needs the SELECTED rules, not an inspection,
                // and the post-inspection section below (which hosts the CI-wiring story) never
                // renders while `code_chars == 0`. So offer it here too.
                if report.code_chars == 0 {
                    WireCiStep {
                        repos: report.repos.clone(),
                        rules: ci_rule_items_from_proposed(&report.proposed_rules),
                        hint: "You can file the CI-wiring stories (GitHub issues) from your selected rules without running the inspection. Optional, and not required to finish onboarding.",
                    }
                }
                // Cost: the ESTIMATE for this run, and once the inspection has run the ACTUAL billed
                // usage beside it, so the estimate is verifiable. The estimate is the finder's own:
                // the Engine finder's figure, or the Agent finder's (never the Engine's).
                if report.code_chars > 0 {
                    {
                        let uses_model = checks.uses_a_model();
                        // The Finder model the project uses, named on the Agent estimate.
                        let finder_model_name = camerata_api_types::project::model_display_name(
                            active_project
                                .as_ref()
                                .map(|p| p.review.finder_model.trim())
                                .filter(|m| !m.is_empty())
                                .unwrap_or(camerata_api_types::project::FINDER_DEFAULT_MODEL),
                        );
                        let backend = active_project.as_ref().map(|p| p.backend).unwrap_or_default();
                        let estimate: EstimateShown = if !uses_model {
                            EstimateShown::deterministic()
                        } else if finder == camerata_api_types::project::ProjectFinder::Agent {
                            agent_estimate_block(
                                &report,
                                models.as_ref(),
                                active_project.as_ref(),
                                &repo_sizes.read().clone(),
                                &repo_selection.read().clone(),
                                selected_count(),
                                &audit_mode,
                                backend,
                                &finder_model_name,
                            )
                        } else {
                            engine_estimate_block(
                                &report,
                                models.as_ref(),
                                active_project.as_ref(),
                                &repo_sizes.read().clone(),
                                &repo_selection.read().clone(),
                                selected_count(),
                                &audit_mode,
                                backend,
                                camerata_ui_core::scan::inspection_run::incremental_flag(finder, audit_full_scan),
                                audit_deep,
                            )
                        };
                        // ACTUAL, once the inspection finished and the backend reported usage.
                        let actual = audited.as_ref().and_then(|a| a.actual_usage.clone()).filter(|u| u.calls > 0);
                        rsx! {
                            if let Some(u) = actual {
                                {
                                    let act_toks = u.input_tokens + u.output_tokens;
                                    let act_dollar = if !u.cost_complete { "n/a".to_string() }
                                        else if u.cost_usd < 0.01 { "<$0.01".to_string() }
                                        else { format!("${:.2}", u.cost_usd) };
                                    // Show cache savings line when the API backend ran with
                                    // prompt caching active (cache_read > 0 means the cache
                                    // was hit at least once; creation > 0 means the cache
                                    // was written at least once).
                                    let cache_active = u.cache_read_input_tokens > 0
                                        || u.cache_creation_input_tokens > 0;
                                    let est_was = estimate.short.clone();
                                    rsx! {
                                        div { class: "audit-cost",
                                            div { class: "audit-cost-main",
                                                span { class: "audit-cost-label", "Actual cost" }
                                                span { class: "audit-cost-val", "{act_dollar}" }
                                                span { class: "audit-cost-meta", "{human_tokens(act_toks)} tokens \u{b7} {u.calls} calls \u{b7} est. was {est_was}" }
                                            }
                                            p { class: "audit-cost-note",
                                                if u.cost_complete {
                                                    "Real billed usage for this run ({human_tokens(u.input_tokens)} in / {human_tokens(u.output_tokens)} out). "
                                                } else {
                                                    "Real token usage shown. A dollar figure needs every call to report cost, and some did not, so it is left out rather than understated. "
                                                }
                                                if cache_active {
                                                    "Prompt cache: {human_tokens(u.cache_creation_input_tokens)} tok written (1.25x), {human_tokens(u.cache_read_input_tokens)} tok read (0.1x). "
                                                }
                                                "The deterministic security floor ran free."
                                            }
                                        }
                                    }
                                }
                            } else {
                                InspectionEstimate { block: estimate.block.clone() }
                            }
                        }
                    }
                }
                {running}
                // Live feedback: open this to watch the AI's actual prompt + output for
                // the audit (so you can trust it's really working, not hung). Shown ONLY for
                // a current-session audit (running or done THIS mount). The transcript lives
                // server-side, so without this gate a remount (e.g. switching cockpit tabs
                // and back) re-renders the PREVIOUS run's transcript while the findings —
                // which are client state — are gone: a confusing half-restored state. Gating
                // it on the same lifecycle as the findings keeps the two consistent (both
                // present during/after an audit, both absent on a fresh remount).
                if auditing() || audited.is_some() {
                    crate::agent_activity::AgentActivity {
                        run_id: "scan-audit".to_string(),
                        empty: no_agents_text(auditing(), det_progress().is_some()),
                    }
                }
                // The finished run's figures (#293): operator only, metrics only, never part of
                // the client package. The report gives scope and stage figures; the run's saved
                // folder gives wall clock and batch status.
                if !auditing() {
                    if let Some(a) = audited.as_ref() {
                        RunFiguresSection {
                            key: "{a.run_id.clone().unwrap_or_default()}",
                            report: a.run_figures_report(),
                            run_id: a.run_id.clone(),
                        }
                    }
                }
            }

            // ── Findings (after the audit runs) ────────────────────────────────
            if audited.is_some() {
                p { class: "scan-section-h", "Findings" }
                QueueIntro {}

                // The one-rule-one-surface invariant (design §8), asserted. Silent in the
                // healthy case, which is every case; loud when the pipeline mislabels a rule.
                KindSurfaceConflictBanner { findings: findings.clone() }

                // ── AI-review-did-not-run / AI-review-failed banner ────────────────
                // Compliance-gate fix: a `Blocked` project (API-only, no Anthropic key) or a
                // hard AI-pass failure (bad model id, an API/CLI error, an auth failure) must
                // NEVER look like a silent, clean scan. Rendered UNCONDITIONALLY whenever
                // either field is set on the audited report — including when `findings` is
                // empty, since an empty-but-blocked/failed table is exactly the case that used
                // to look like a clean pass. This is intentionally its own banner (not folded
                // into the gate box above, which only covers the pre-audit `scan()` report):
                // the deterministic floor (and preview linters / dep-audit) may well have run
                // and produced real findings below, so this is a partial-result notice, not a
                // "nothing happened" gate. Extracted into its own component so it's directly
                // SSR-testable without standing up the whole `ScanResults` tree (which needs
                // network resources under `use_resource`).
                AiReviewBlockedBanner {
                    ai_blocked_reason: audited.as_ref().and_then(|a| a.ai_blocked_reason.clone()),
                    ai_error: audited.as_ref().and_then(|a| a.ai_error.clone()),
                }
                // Passes or stages that failed or did not run (spend limit, failures): the scan
                // is INCOMPLETE and must say so wherever its results are read.
                IncompletePassesBanner {
                    failed_passes: audited.as_ref().map(|a| a.failed_passes.clone()).unwrap_or_default(),
                    compact: false,
                    run_id: audited.as_ref().and_then(|a| a.run_id.clone()),
                    plan: resume_plan_shown()
                        .filter(|(id, _)| audited.as_ref().is_some_and(|a| a.run_id.as_ref() == Some(id)))
                        .map(|(_, plan)| plan),
                    busy: is_running(),
                    on_plan: Some(on_plan),
                    on_resume: Some(on_resume),
                }

                // One row of buttons over one table (#1624). Each says how many rows it shows.
                super::view_buttons::ViewButtons {
                    shown: (!review_open()).then_some(shown_view),
                    counts,
                    n_unspecified,
                    table_id: (!old).then(|| REVIEW_OPEN_ID.to_string()),
                    on_pick: move |next: InspectionView| {
                        review_open.set(false);
                        view_on.set(next);
                    },
                }
                if old && !project_id.is_empty() {
                    button {
                        "data-control": REVIEW_OPEN_ID,
                        id: REVIEW_OPEN_ID,
                        class: if review_open() { "kind-tab active" } else { "kind-tab" },
                        title: "The tree of groups: decide a whole group at once, with the exceptions listed.",
                        onclick: move |_| {
                            view_on.set(InspectionView::Queue);
                            review_open.set(true);
                        },
                        "Review"
                    }
                }

                if !old {
                    // The rule options' staged picks are the host's, so it is around every list:
                    // a look at the findings does not drop a pick (#800). Keyed on the audit's own
                    // stamp: another inspection starts with none staged.
                    RuleOptionsHost {
                        key: "{audit_stamp}",
                        project_id: project_id.clone(),
                        proposed_rules: result_rules.clone(),
                        findings: findings.clone(),
                        repos: report.repos.clone(),
                        recommendations: recommendations.clone(),
                        audit,
                        conventions: convention_records.clone(),
                        if shown_view == InspectionView::Queue {
                            if project_id.is_empty() {
                                p { class: "review-loading", "Open the project of this inspection to review its findings." }
                            } else {
                                crate::cockpit::review_shell::ReviewShellHost { project_id: project_id.clone() }
                            }
                        } else if shown_view == InspectionView::RuleOptions {
                            if counts.rule_options == 0 {
                                p { class: "review-loading", "No rule in this inspection has more than one option." }
                            } else {
                                RuleOptionsView {}
                            }
                        } else {
                            {informational}
                        }
                    }
                } else if review_open() {
                    crate::cockpit::review_shell::ReviewShellHost { project_id: project_id.clone(),
                        crate::cockpit::tree::FlatLanePointer {}
                    }
                } else if queue_behind() && old_queue {
                    p { class: "review-loading", "Reading the decisions made in Review" }
                } else if old_queue && decision_availability().is_none() {
                    // The decision store has not answered. Which rows are decided is not known, so
                    // none is offered: a row decided earlier would be offered again, and a
                    // decision made now would be replaced by the answer.
                    p { class: "review-loading", "Reading your decisions" }
                } else if old_queue
                    && decision_availability()
                        != Some(camerata_ui_core::decisions::Availability::Unknown)
                {
                    // The rule options (audit-integrated alternative recommendation): the one
                    // source behind the Option popover on a rule's group header and the Rule
                    // options view of this same table. Keyed on the audit's own started_at stamp
                    // so a fresh audit run (a different rule selection) gets a clean remount
                    // instead of reusing stale staged-override state.
                    {
                        rsx! {
                            RuleOptionsHost {
                                key: "{audit_stamp}",
                                project_id: project_id.clone(),
                                proposed_rules: result_rules.clone(),
                                findings: findings.clone(),
                                repos: report.repos.clone(),
                                recommendations: recommendations.clone(),
                                audit,
                                conventions: convention_records.clone(),
                                    // Single-select over the triage tables, each with a live count. The set
                                    // and its order come from `TriageState::all()` and the count from
                                    // `TriageCounts::of`, so a disposition can never exist without a tab or
                                    // sit behind a tab that shows a permanent zero.
                                    div { class: "triage-switch",
                                        for st in TriageState::all() {
                                            {
                                                let count = triage_counts.of(st);
                                                let active = triage_tab_active(triage_view(), st, options_on);
                                                rsx! {
                                                    button {
                                                        key: "{st.label()}",
                                                        class: if active { "triage-tab active" } else { "triage-tab" },
                                                        onclick: move |_| {
                                                            view_on.set(InspectionView::Queue);
                                                            triage_view.set(st);
                                                        },
                                                        "{st.label()} "
                                                        span { class: "triage-tab-count", "{count}" }
                                                    }
                                                }
                                            }
                                        }
                                        RuleOptionsTab {
                                            active: options_on,
                                            on_click: Callback::new(move |()| view_on.set(if options_on { InspectionView::Queue } else { InspectionView::RuleOptions })),
                                        }
                                    }

                                    // Several repos: how much is left to review in each, beside the total above.
                                    if repo_counts.len() > 1 {
                                        div { class: "triage-repo-counts",
                                            for (repo, counts) in repo_counts.iter() {
                                                span {
                                                    key: "{repo}",
                                                    class: "triage-repo-count",
                                                    "{repo_counts_line(repo, *counts)}"
                                                }
                                            }
                                        }
                                    }

                                if options_on {
                                    RuleOptionsView {}
                                } else {
                                    // Wrapped so the key is the first node in its block (Dioxus requirement);
                                    // keying on the view remounts the table so its frozen rows reflect the switch.
                                    // Fed the QUEUE rows only: the informational kinds have their own panels.
                                    {
                                        let sha_choice = audited_shas(&report, audited.as_ref());
                                        rsx! {
                                            FindingsTable {
                                                key: "{triage_view().label()}",
                                                findings: queue_findings.clone(),
                                                repos: report.repos.clone(),
                                                descriptions: descriptions.clone(),
                                                triage_view: triage_view(),
                                                dispositions,
                                                order_preset,
                                                on_open_hub: Callback::new(move |r: RuleHubRequest| hub_open.set(Some(r))),
                                                queue_rule_filter,
                                                audited_shas: sha_choice.shas.clone(),
                                                sha_conflicts: sha_choice.conflicts.clone(),
                                                audited_origins: audited_origins(&report, audited.as_ref()),
                                                project_id: project_id.clone(),
                                                counts: Some(triage_counts),
                                                review: Some(review.clone()),
                                                on_open_stats: open_stats,
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                } else {
                    {informational}
                }

                // Process: commit the ignored bucket to the baseline and file the tech-debt
                // bucket as tickets. Enabled only once nothing remains OUTSTANDING — which,
                // since Pass 2 step 3, a Confirmed row is not: it is decided, just decided to
                // be real. The gate's whole rule lives in `TriageCounts` (core, unit-tested);
                // `ProcessGate` renders it and this closure performs the commit.
                if shown_view == InspectionView::Queue && !review_open() && !queue_behind() && ((old && triage_view() == TriageState::TechDebt) || triage_counts.outstanding() == 0) {
                    {
                    // QUEUE rows only. Process commits dispositions (baseline waivers,
                    // tickets); an informational row has no disposition to commit, and
                    // including one could only produce a waiver for a compliment.
                    let findings_for_process = queue_findings.clone();
                    rsx! {
                    ProcessGate {
                        counts: triage_counts,
                        processing: processing(),
                        notice: process_notice(),
                        on_process: Callback::new(move |()| {
                                let d = dispositions.read().clone();
                                // Group ignored findings by (repo, reason) -> baseline waiver;
                                // group tech-debt by repo -> a tracked ticket.
                                let mut ignore_groups: std::collections::HashMap<(String, String), Vec<FindingView>> = Default::default();
                                // Tech-debt "resolve later" -> a tracked ticket (GitHub issue), grouped by repo.
                                let mut debt_later: std::collections::HashMap<String, Vec<FindingView>> = Default::default();
                                // Tech-debt "resolve now" -> ALSO a GitHub issue (the story), grouped by repo.
                                // The story makes it into GitHub now (Pillar 1); the dev-engine INGEST of a
                                // resolve-now story is Pillar 2 — same issue, flagged in its title for pickup.
                                let mut debt_now: std::collections::HashMap<String, Vec<FindingView>> = Default::default();
                                for f in &findings_for_process {
                                    let disp = d.get(&finding_key(f)).cloned().unwrap_or_default();
                                    match disp.state {
                                        TriageState::Ignored => {
                                            ignore_groups.entry((f.repo.clone(), disp.reason.clone())).or_default().push(f.clone());
                                        }
                                        TriageState::TechDebt => match disp.bucket {
                                            TechDebtBucket::Later => debt_later.entry(f.repo.clone()).or_default().push(f.clone()),
                                            TechDebtBucket::Now => debt_now.entry(f.repo.clone()).or_default().push(f.clone()),
                                        },
                                        // FalsePositive is a Process-time NO-OP by design (CRITICAL,
                                        // differs from Ignored): it never reaches the baseline and
                                        // never files a ticket. Its only effects are (report export,
                                        // separately) exclusion from the findings section + a
                                        // methodology counter. See `TriageState::FalsePositive`'s doc.
                                        TriageState::FalsePositive => {}
                                        // Confirmed is a Process-time NO-OP too, for a
                                        // different reason than FalsePositive: the finding is
                                        // REAL, so there is nothing to waive and nothing to
                                        // ticket — the client's action item is the finding
                                        // itself, which the report already carries. Owner's
                                        // Q2 ruling (2026-10-12): Confirmed stays local to
                                        // this draft and the export reads it; a durable
                                        // per-finding record across engagements is a backend
                                        // surface Pass 2 does not invent.
                                        TriageState::Confirmed => {}
                                        TriageState::Unresolved => {}
                                        // A merged row is the same problem as another row: there
                                        // is nothing to waive or ticket for it either.
                                        TriageState::MergedInto => {}
                                    }
                                }
                                if ignore_groups.is_empty() && debt_later.is_empty() && debt_now.is_empty() { return; }
                                processing.set(true);
                                process_notice.set(None);
                                spawn(async move {
                                    let mut ok = 0usize;
                                    // Real failures only (`Delivery::Failed`, e.g. a missing
                                    // token). A refusal is not counted here: it is the notice.
                                    let mut failed = 0usize;
                                    // The first delivery refusal (#785): shown as the owner's
                                    // notice, not as a missing token.
                                    let mut refused: Option<String> = None;
                                    for ((repo, reason), group) in &ignore_groups {
                                        let r = if reason.trim().is_empty() { "Accepted during onboarding triage".to_string() } else { reason.clone() };
                                        match ignore_findings(&app_folder(), repo, group, &r, None).await {
                                            Delivery::Done(_) => ok += group.len(),
                                            Delivery::Refused(n) => { refused.get_or_insert(n); }
                                            Delivery::Failed => failed += group.len(),
                                        }
                                    }
                                    for (repo, group) in &debt_later {
                                        match create_ticket(&app_folder(), repo, group, None).await {
                                            Delivery::Done(_) => ok += group.len(),
                                            Delivery::Refused(n) => { refused.get_or_insert(n); }
                                            Delivery::Failed => failed += group.len(),
                                        }
                                    }
                                    // Resolve-now -> a GitHub issue titled so the dev layer (Pillar 2) can pick
                                    // it up for ingest. For Pillar 1 the win is: the story lands in GitHub.
                                    for (repo, group) in &debt_now {
                                        let title = format!("Tech debt (resolve now): {} finding(s) for the dev engine", group.len());
                                        match create_ticket(&app_folder(), repo, group, Some(&title)).await {
                                            Delivery::Done(_) => ok += group.len(),
                                            Delivery::Refused(n) => { refused.get_or_insert(n); }
                                            Delivery::Failed => failed += group.len(),
                                        }
                                    }
                                    let msg = format!("Processed {ok} finding(s): ignores → baseline; tech-debt → GitHub issues (resolve-now issues are flagged for the dev engine when Pillar 2 lands).");
                                    if let Some(notice) = refused {
                                        // The notice under Process, never a toast (#814). What
                                        // went and what failed on another repository are still
                                        // reported; the refusal must not hide a real failure.
                                        process_notice.set(Some(notice));
                                        if failed > 0 {
                                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Warning, format!("Processed {ok}; {failed} failed (needs GitHub Issues write)."));
                                        } else if ok > 0 {
                                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, msg);
                                        }
                                    } else if failed == 0 {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, msg);
                                    } else {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Warning, format!("Processed {ok}; {failed} failed (needs GitHub Issues write)."));
                                    }
                                    processing.set(false);
                                });
                        }),
                    }
                    }
                    }
                }

                // ── PDF audit-report export (brownfield audit hardening, Pass B) ──────
                // Board-forwardable export of the CURRENT triage state (including any
                // still-Unresolved findings — a draft mid-engagement report is legitimate;
                // this is never gated on the outstanding count). Project id + the lifted
                // dispositions map come from this component's own state.
                {
                    let pid_report = project_id.clone();
                    let pid_remediation = project_id.clone();
                    rsx! {
                        IncompletePassesBanner {
                            failed_passes: audited.as_ref().map(|a| a.failed_passes.clone()).unwrap_or_default(),
                            compact: true,
                        }
                        AuditReportExportPanel {
                            project_id: pid_report,
                            dispositions,
                            no_project: project_id.is_empty()
                                && active_project_res.read().is_some(),
                        }
                        super::remediation::RemediationPlanPanel { project_id: pid_remediation, dispositions }
                    }
                }

                // ── Deep security review tier output (#55) ────────────────────────────
                // Shown only when the audit ran with deep:true and the server returned the
                // three-lens report. Everything here is ADVISORY — never a SOC-2 report or
                // a penetration test. The disclaimer at the top of each lens makes this explicit.
                //
                // pw/cockpit-ui Feature 5: the SOC-2 lens (soc2-gap) is gated by the `soc2`
                // feature flag. When the flag is off, the SOC-2 section is hidden entirely;
                // deep-security and threat-model still render. The flag state comes from the
                // `feature_flags` map fetched at mount time.
                {
                    let soc2_on = feature_flags.soc2;
                    if let Some(deep) = audited.as_ref().and_then(|a| a.deep.clone()) {
                        rsx! {
                        div { class: "deep-tier-panel",
                            p { class: "deep-tier-heading", "Deep security review tier (ADVISORY)" }
                            // Tier-level disclaimer — surfaced prominently before any findings.
                            if !deep.disclaimer.is_empty() {
                                p { class: "deep-tier-disclaimer", "{deep.disclaimer}" }
                            } else {
                                p { class: "deep-tier-disclaimer",
                                    "ADVISORY ONLY. This output is model-inferred from static code. \
                                     It is not a SOC-2 report, not a certification, and not a penetration test. \
                                     Controls that require organisational evidence (policies, HR, vendor contracts) \
                                     cannot be assessed from code alone. A qualified professional must review and \
                                     validate these findings before any compliance or security claim is made."
                                }
                            }
                            // Feature 5: when soc2 flag is OFF, show a notice that the SOC-2
                            // affordance is disabled for this workspace, but do NOT hide the
                            // deep-security or threat-model sections.
                            if !soc2_on {
                                p { class: "deep-soc2-disabled-notice",
                                    "\u{1F512} SOC-2 gap analysis is disabled for this workspace \
                                     (feature flag \u{2018}soc2\u{2019} is off). \
                                     Deep security and threat model results are shown below."
                                }
                            }
                            for lens in deep.lenses.iter() {
                                {
                                    // Feature 5: skip the soc2-gap lens when the flag is off.
                                    if lens.lens == "soc2-gap" && !soc2_on {
                                        rsx! {}
                                    } else {
                                    let (heading, description) = match lens.lens.as_str() {
                                        "soc2-gap"       => ("SOC-2 Readiness Gap Analysis",
                                                              "Maps the repo's detectable practices against SOC-2 Common Criteria and reports gaps. \
                                                               This is a gap analysis, not a SOC-2 report. \
                                                               Controls needing organisational evidence are marked unknown."),
                                        "deep-security"  => ("Deep Security Audit",
                                                              "Authorization, authentication, sensitive-data handling, and injection paths beyond the \
                                                               deterministic floor. Every finding is advisory — a human must validate each one."),
                                        "threat-model"   => ("Threat Model",
                                                              "Entry points, trust boundaries, sensitive-data paths, and STRIDE-flavoured threats with \
                                                               mitigation directions. Model-inferred from the repo structure."),
                                        other            => (other, ""),
                                    };
                                    let lens = lens.clone();
                                    rsx! {
                                        div { class: "deep-lens", key: "{lens.lens}",
                                            p { class: "deep-lens-heading", "{heading}" }
                                            p { class: "deep-lens-desc", "{description}" }
                                            if !lens.disclaimer.is_empty() {
                                                p { class: "deep-lens-disclaimer", "{lens.disclaimer}" }
                                            }
                                            if !lens.summary.is_empty() {
                                                p { class: "deep-lens-summary", LongText { text: lens.summary.clone() } }
                                            }
                                            // SOC-2 gap table (only rendered when soc2 flag is on,
                                            // which is guaranteed by the lens filter above — belt + suspenders).
                                            if !lens.soc2_gaps.is_empty() && soc2_on {
                                                div { class: "soc2-gap-table",
                                                    div { class: "soc2-gap-row header",
                                                        span { class: "soc2-col-ctrl", "Control" }
                                                        span { class: "soc2-col-title", "Title" }
                                                        span { class: "soc2-col-status", "Status" }
                                                        span { class: "soc2-col-obs", "Observed" }
                                                        span { class: "soc2-col-gap", "Gap / Remediation" }
                                                    }
                                                    for (i, gap) in lens.soc2_gaps.iter().enumerate() {
                                                        div { key: "{i}", class: "soc2-gap-row soc2-status-{gap.status}",
                                                            span { class: "soc2-col-ctrl", "{gap.control}" }
                                                            span { class: "soc2-col-title", "{gap.title}" }
                                                            span { class: "soc2-col-status soc2-badge-{gap.status}", "{gap.status}" }
                                                            span { class: "soc2-col-obs", LongText { text: gap.observed.clone() } }
                                                            span { class: "soc2-col-gap", LongText { text: gap.gap.clone() } }
                                                        }
                                                    }
                                                }
                                            }
                                            // Free-text detail (deep-security + threat-model)
                                            if !lens.detail.is_empty() {
                                                pre { class: "deep-lens-detail", LongText { text: lens.detail.clone() } }
                                            }
                                        }
                                    }
                                    }
                                }
                            }

                            // pw/cockpit-ui Feature 4: deep-report export button.
                            // Placed at the bottom of the deep-tier panel so it's visible after
                            // reviewing the findings. Project id comes from the active project.
                            {
                                let pid_export = project_id.clone();
                                rsx! {
                                    DeepReportExportPanel {
                                        project_id: pid_export,
                                        soc2_enabled: soc2_on,
                                    }
                                }
                            }
                        }
                        }
                    } else {
                        rsx! {}
                    }
                }

                // ── Optional: wire CI rules into CI (#32) ─────────────────────────
                // Files per-tier STORIES (GitHub issues) per repo to add the selected CI-tier
                // rules to that repo's existing CI as enforced lint gates. Mechanical and
                // architectural land as SEPARATE issues — architectural needs team refinement
                // first. This is OPTIONAL — it does NOT gate "onboarded". Use "Complete
                // onboarding" above to finish at any point; the dev layer picks up each CI
                // story independently.
                if triage_counts.outstanding() == 0 {
                    WireCiStep {
                        repos: report.repos.clone(),
                        rules: ci_rule_items_from_proposed(&report.proposed_rules),
                        hint: "Optional, and independent of the tech-debt work above. This files per-tier CI-wiring stories (GitHub issues — one mechanical, one architectural); neither is required to finish onboarding — use \u{201c}Complete onboarding\u{201d} whenever you're ready.",
                    }
                }
            }
        }
    }
}

/// The optional step that files the stories for wiring the selected rules into CI. Nothing of it is
/// drawn while `ci_gate_setup` is off.
#[component]
pub(super) fn WireCiStep(repos: Vec<String>, rules: Vec<CiRuleItem>, hint: String) -> Element {
    if !crate::features::on(crate::features::Feature::CiGateSetup) {
        return rsx! {};
    }
    rsx! {
        div { class: "onboard-final-step",
            span { class: "onboard-step-eyebrow", "Optional: wire CI rules into CI" }
            CiRulesPanel { repos, rules }
            p { class: "section-hint", {hint} }
        }
    }
}

/// The first paragraph under "1. Choose rules". It names arming only while rules can be written
/// into repositories.
#[component]
pub(super) fn ChooseRulesIntro() -> Element {
    let arming = if crate::features::on(crate::features::Feature::EmitRulesToRepos) {
        " (arming generates the governance PR)"
    } else {
        ""
    };
    rsx! {
        p { class: "scan-section-sub", "Camerata mapped the stack and proposes these rules. Pick the ones to enforce and choose alternatives; you own the final set{arming}." }
    }
}

/// The paragraph under the Findings heading that explains the Queue and its four tables.
#[component]
pub(super) fn QueueIntro() -> Element {
    rsx! {
        p { class: "scan-section-sub",
            {format!("The Queue holds the findings: defects and deviations. Decide each one: confirm it, ignore it with a reason, save it as tech debt for now or for later, or mark it a false positive with a reason (the tool was wrong: it is left out of the problem lists, kept with the reason on the {} sheet and never baselined). A decision can be taken back at any time. The other buttons show what is not a finding: nothing there is wrong.", camerata_api_types::RULED_OUT_SHEET)}
            if super::queue_table::processes_buckets() {
                " When nothing is Unresolved, Process the ignored and the tech debt findings."
            }
        }
    }
}

/// Ask the server to record a ruling on the standard of one rule (`(repo, rule)`), then read the
/// review and the rulings again (the table, the export line and the controls follow it). `Err` is
/// the server's reason, for a toast. An export waits for the ruling. With `action` comes the ruling
/// the screen showed: when another one is in force the server refuses, and the screen reads it.
fn rule_on(
    folder: AppFolder,
    project_id: String,
    (repo, rule_id): (String, String),
    (action, seen): (super::queue_table::RulingAction, Option<String>),
    mut refresh: Signal<u32>,
    mut ruled: impl FnMut(Result<(), String>) + 'static,
) {
    let left = crate::cockpit::tree::LeftBehind::here();
    let (project, rule) = (project_id.clone(), rule_id.clone());
    crate::cockpit::tree::run_to_the_end_of(
        &project,
        async move {
            super::wire::post_ruling(&folder, &project_id, &repo, &rule_id, &action, seen).await
        },
        move |answer| {
            let changed = camerata_api_types::decisions::RULING_CHANGED_MESSAGE;
            if answer.as_ref().err().is_none_or(|why| why == changed) {
                refresh += 1;
            }
            ruled(answer);
        },
        move |answer| left.hear(&rule, answer),
    );
}

/// The project of the results: the one they were given, else the one the server has open. `None` when
/// the server does not say.
async fn project_of(given: Option<String>, folder: &AppFolder) -> Option<String> {
    match given {
        Some(project) => Some(project),
        None => open_project_id(folder).await,
    }
}

/// Start what is left of run `run_id` as a job of the project `given`, by the button `button`. The
/// job is kept whichever screen shows by then; `Err` says why there is none.
async fn resume_in(
    jobs: AuditJobs,
    given: Option<String>,
    folder: AppFolder,
    run_id: String,
    limit: Option<f64>,
    button: &'static str,
) -> Result<AuditJob, String> {
    let project = project_of(given, &folder).await.unwrap_or_default();
    jobs.begin(folder, project, move |folder, _| async move {
        resume_start_at(&folder, &run_id, limit, button).await
    })
    .await
}

/// What tells one proposal of rules from another: its repositories and the number of its rules.
/// Another one is drawn anew, with none of the results of the one before.
pub(in crate::cockpit) fn proposal_key(scan: &ScanReportView) -> String {
    format!("{}|{}", scan.repos.join(","), scan.shown_proposal_count())
}

/// The screen's inspection signal, shared as context.
/// The export panel asks again which inspection it is about when it changes (#1715).
#[derive(Clone, Copy)]
pub(in crate::cockpit) struct InspectionSignal(pub Signal<Option<ScanReportView>>);
