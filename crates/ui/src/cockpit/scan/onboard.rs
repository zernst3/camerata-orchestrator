//! The onboarding view and the greenfield form and result.

use super::*;
use crate::cockpit::long_text::RuleWords;
use crate::cockpit::settings_overlay::{SettingsDoor, SettingsOverlay, SETTINGS_GEAR};
use crate::cockpit::top_bar::StepBelow;
use camerata_ui_core::console_nav::InspectionScreen;
use camerata_ui_core::settings_place::SettingsPlace;

/// Which onboarding path the user is setting up.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::cockpit) enum OnboardPath {
    /// Install governance into an EXISTING repo (scan → propose → audit → arm).
    Brownfield,
    /// Scaffold a NEW repo with the rules baked in from commit zero.
    Greenfield,
}

/// The repo-onboarding ENTRY POINT: bring a repo new to Camerata under
/// governance. Brownfield (existing repo) and greenfield (new repo) are the two
/// paths. This is distinct from a story's Investigation phase — onboarding sets
/// up the REPO's rules + CI gate; Investigation is per-STORY refinement.
///
/// Connection-gated and honest: the scan/audit/arm engine runs against GitHub, so
/// the actionable steps light up once a GitHub token is connected. Until then it
/// explains exactly what each step will do.
/// The outcome of trying to derive a repo from a navigated-to folder.
pub(in crate::cockpit) enum RepoDetect {
    /// Derived `owner/repo` AND the local folder it lives in (recorded as the repo's path).
    /// `onboarded_in` names the project that already onboarded this repo, if any (#50): onboarding
    /// is one-time, so the caller blocks a re-onboard and routes the user to the workspace.
    Found {
        repo: String,
        path: String,
        onboarded_in: Option<String>,
        /// What is limited for a folder that is not on GitHub (it can be inspected, but push and
        /// pull requests are GitHub-only). `None` for a GitHub repo.
        note: Option<String>,
    },
    /// The folder is inside the repository `name`, whose own folder is `root` (#788): refused,
    /// with the server's notice and the root that **Use <name> instead** picks.
    Inside {
        name: String,
        root: String,
        message: String,
    },
    /// The server could not check the folder against the repo path rule (#788, fail closed):
    /// refused under the picker, in the server's own sentence.
    Refused(String),
    /// Couldn't derive one — carries a human reason for a toast.
    Failed(String),
}

/// Let the user NAVIGATE to a local repo folder. `None` when they cancelled.
pub(in crate::cockpit) async fn pick_local_folder() -> Option<String> {
    camerata_ui::platform::current()
        .pick_folder("Choose a local repo folder")
        .await
        .map(|folder| folder.to_string_lossy().to_string())
}

/// Derive the `owner/repo` of the local folder `path` from its git origin remote (server-side).
pub(in crate::cockpit) async fn detect_repo_at(path: &str) -> RepoDetect {
    let path = path.to_string();
    let resp = match reqwest::Client::new()
        .post(format!("{}/api/git/detect-repo", crate::bff_base()))
        .json(&serde_json::json!({ "path": path }))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return RepoDetect::Failed(format!("couldn't reach the local server ({e})")),
    };
    let v: serde_json::Value = match resp.json().await {
        Ok(v) => v,
        Err(_) => return RepoDetect::Failed("unexpected response from the server".to_string()),
    };
    if v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false) {
        match v.get("repo").and_then(|r| r.as_str()) {
            Some(r) => RepoDetect::Found {
                repo: r.to_string(),
                path,
                onboarded_in: v
                    .get("onboarded_project")
                    .and_then(|p| p.as_str())
                    .map(|s| s.to_string()),
                note: v
                    .get("note")
                    .and_then(|n| n.as_str())
                    .map(|s| s.to_string()),
            },
            None => RepoDetect::Failed("no repo in the response".to_string()),
        }
    } else if v.get("code").and_then(|c| c.as_str()) == Some("inside_repository") {
        let text = |k: &str| {
            v.get(k)
                .and_then(|s| s.as_str())
                .unwrap_or_default()
                .to_string()
        };
        RepoDetect::Inside {
            name: text("repo"),
            root: text("root"),
            message: text("message"),
        }
    } else if v.get("code").and_then(|c| c.as_str()) == Some("repo_path_unchecked") {
        RepoDetect::Refused(
            v.get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("This folder can't be used: the repository check could not run.")
                .to_string(),
        )
    } else {
        RepoDetect::Failed(
            v.get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("could not detect a repo in that folder")
                .to_string(),
        )
    }
}

/// The result of a greenfield scaffold call, as returned by `POST /api/onboard/greenfield`.
#[derive(Clone, PartialEq, serde::Deserialize)]
pub(in crate::cockpit) struct GreenfieldScaffoldResult {
    pub ok: bool,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub files_written: Vec<String>,
    #[serde(default)]
    pub commit_sha: String,
    #[serde(default)]
    pub message: String,
}

/// Resolve the adopted directive for a corpus rule: uses the default option's
/// directive, falling back to the rule title when options are absent or the default
/// is unset. Mirrors the resolve logic in the brownfield apply path.
pub(in crate::cockpit) fn resolve_gf_directive(r: &ProposedRuleView) -> String {
    if r.options.is_empty() {
        return r.title.clone();
    }
    r.default_option
        .as_ref()
        .and_then(|oid| r.options.iter().find(|o| &o.id == oid))
        .map(|o| o.directive.clone())
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| r.title.clone())
}

/// Call `POST /api/onboard/greenfield` with the given name, local directory path,
/// and selected arm rules. Resolves each `ProposedRuleView` into an `ArmRuleReq`
/// (directive resolved from the default option). Returns `None` on network failure.
pub(in crate::cockpit) async fn scaffold_greenfield_api(
    name: &str,
    dest_path: &str,
    rules: &[ProposedRuleView],
) -> Option<GreenfieldScaffoldResult> {
    // Resolve each corpus rule to its ArmRuleReq shape (id + resolved directive).
    let arm_rules: Vec<ArmRuleReq> = rules
        .iter()
        .filter(|r| r.scope != "cross-repo" && r.scope != "process")
        .map(|r| ArmRuleReq {
            id: r.id.clone(),
            title: r.title.clone(),
            directive: resolve_gf_directive(r),
            option: r.default_option.clone(),
            enforcement: r.enforcement.clone(),
            scope: "repo-local".to_string(),
            repos: vec![name.to_string()],
        })
        .collect();
    reqwest::Client::new()
        .post(format!("{}/api/onboard/greenfield", crate::bff_base()))
        .json(&serde_json::json!({
            "name": name,
            "path": dest_path,
            "rules": arm_rules,
        }))
        .send()
        .await
        .ok()?
        .json::<GreenfieldScaffoldResult>()
        .await
        .ok()
}

/// How often the saved inspections are read again while one lists as live and no job is in flight
/// on this screen (a Stop's worker still winding down), and how many times at most per run that
/// ended: three minutes, then the next read is the operator's own (a restart or a new run).
const LIVE_REREAD_EVERY: std::time::Duration = std::time::Duration::from_secs(2);
const LIVE_REREADS: u32 = 90;

/// The repositories picked on the Inspection screen, kept while the operator is on another screen
/// (Settings, to save the API key) or on the Projects home, and given back only to the project they
/// were picked for: the Rules screen can open another project without rebuilding anything around
/// this.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::cockpit) struct PickedRepos(pub Signal<PickedList>);

#[derive(Clone, Default, PartialEq)]
pub(in crate::cockpit) struct PickedList {
    /// The project the screen showed last.
    project: String,
    /// By project, one name on each line, as the screen holds them.
    names: std::collections::HashMap<String, String>,
}

impl PickedList {
    /// An inspection of `project` is set up anew: its list starts empty.
    pub(in crate::cockpit) fn forget(&mut self, project: &str) {
        self.names.remove(project);
    }
}

/// Why the screen waits, until the server has said which project is open.
const PROJECT_NOT_SAID: &str = "The server has not said yet which project is open.";

/// The `data-control` mark of the **Propose rules** button.
pub(super) const CTRL_PROPOSE: &str = "propose-rules";

/// The `data-control` mark of the Inspection screen's **Schedule health** view button (#794).
pub(in crate::cockpit) const MARK_SCHEDULE_HEALTH: &str = "inspection-view-schedule-health";

#[component]
pub(in crate::cockpit) fn OnboardView(connection: Option<ProviderView>) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut path = use_signal(|| OnboardPath::Brownfield);
    let step_below = try_use_context::<StepBelow>();
    let mut repo = use_signal(String::new);
    let picked = try_use_context::<PickedRepos>();
    // The open project, blank for none. What the shell keeps from the last visit is shown once the
    // server has said it: until then nobody knows whose scan that is.
    let mut project = use_signal(|| Option::<String>::None);
    let project_known = move || project.read().is_some() || picked.is_none();
    // The kept list is the open project's, so what is picked here is kept in it. Until the server
    // has said which project is open, the empty field must not be written over the list.
    let mut list_is_ours = use_signal(|| false);
    use_effect(move || {
        let names = repo();
        if let Some(mut picked) = picked.filter(|_| list_is_ours()) {
            let mut list = picked.0.write();
            let project = list.project.clone();
            list.names.insert(project, names);
        }
    });
    // The scan result lives in app-scope context so it survives leaving + returning to this
    // view (a running audit job keeps going server-side; the scan shouldn't vanish).
    let mut scan = use_context::<Signal<Option<ScanReportView>>>();
    let mut scanning = use_signal(|| false);
    // Why the last Propose rules attempt failed (#1187), until the next attempt starts. The scan
    // above and the saved draft are left exactly as they were by a failure, so every rule the
    // operator chose before it is still chosen.
    let propose_failure =
        use_signal(|| Option::<camerata_ui_core::propose_failure::ProposeFailure>::None);
    // Set when a proposal left some of the repositories out: names them and why (#1187).
    let propose_partial = use_signal(|| Option::<String>::None);
    let propose_state = super::propose::ProposeState {
        scan,
        failure: propose_failure,
        partial: propose_partial,
    };
    // Propose rules, from the button and from Retry: one path. A press that follows a failure is a
    // Retry, so the saved draft (which holds the rules chosen before the failure) is kept; a failure
    // leaves the scan on screen and the draft as they were.
    let folder = use_app_folder();
    let folder_restore = folder.clone();
    // Whether it is known what is saved, and why not. A proposal clears the saved draft, so it waits
    // until the draft was read, and gives way to it.
    let mut draft_read = use_signal(|| false);
    let draft_waits = use_signal(|| Option::<String>::None);
    let kept_above = use_kept_above();
    let start_propose = EventHandler::new(move |repos: Vec<String>| {
        let (folder, kept_above) = (folder.clone(), kept_above.clone());
        let retry = propose_failure.peek().is_some();
        let mut state = propose_state;
        state.failure.set(None);
        state.partial.set(None);
        scanning.set(true);
        spawn(async move {
            let had_a_scan = scan.peek().is_some();
            while !*draft_read.peek() {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            if !had_a_scan && scan.peek().is_some() {
                scanning.set(false);
                return;
            }
            let project = project.peek().clone().unwrap_or_default();
            let result = super::propose::propose_rules(&folder, &repos).await;
            if result.is_ok() && !retry {
                if let Err(why) = clear_onboarding_draft(&folder, &project).await {
                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, why);
                }
                // With results on the screen it is their own proposal that comes again.
                if !had_a_scan {
                    kept_above.start_anew(&project);
                }
            }
            state.show(result, &repos);
            scanning.set(false);
        });
    });
    let connected = connection.as_ref().map(|c| c.live).unwrap_or(false);
    // The part of the project's deleted-source block that touches the repos listed to scan.
    let scan_scope: Vec<String> = repo()
        .lines()
        .flat_map(|l| l.split(','))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let scan_blocked = crate::source_ui::use_scan_block()
        .and_then(|b| camerata_ui_core::readiness::scan_block_for(&b, &scan_scope));

    // Saved inspections of the open project: an inspection the app lost (it was closed, crashed
    // or the machine died) or that ended with a part left is offered here, on app start and when
    // a project is opened, with "Run what remains". Any interruption should cost minutes, never
    // the run. The plan preview, the resume and the Bombe are the ones the incomplete-scan banner
    // uses; this is the way in from a screen that has no report yet.
    let mut saved_epoch = use_signal(|| 0u32);
    let saved_res = use_resource(move || async move {
        let _ = saved_epoch();
        super::saved_inspections::fetch_saved_inspections().await
    });
    let saved_body: camerata_ui_core::saved_inspections::SavedInspections =
        saved_res.read().clone().unwrap_or_default();
    let saved = saved_body.inspections;
    // What the move of saved runs out of the cache folder did (issue 342): shown with the list.
    let state_folder = saved_body.state_folder;
    // The project the list is of: "Import into a project" on a run's row imports into it (#906).
    let saved_project = saved_body.project_id;
    let mut saved_plan = use_signal(|| Option::<(String, ResumePlanView)>::None);
    use_context_provider(|| ResumePlanShown(saved_plan));
    let mut saved_busy = use_signal(|| false);
    let mut saved_error = use_signal(|| Option::<String>::None);
    // Why proposing the rules failed after Run what remains (#1188): the repositories asked for and
    // the failure, shown with a Retry. The job keeps running while it is up; the results appear
    // once a proposal succeeds. `resume_retrying` is true while the Retry's request is out.
    let mut resume_failure = use_signal(|| {
        Option::<(
            Vec<String>,
            camerata_ui_core::propose_failure::ProposeFailure,
        )>::None
    });
    let mut resume_retrying = use_signal(|| false);
    // The job a failed proposal left with nobody to follow it: `resume_job` is its id while no
    // results are mounted to poll it, and `resume_job_over` is true once it has ended.
    let mut resume_job = use_signal(|| Option::<AuditJob>::None);
    let mut resume_job_over = use_signal(|| false);
    // Where the resume path's own proposal attempts report a failure through 1198's `ProposeState`
    // (#1187), so the Propose rules notice under the button is not the one drawn for them: this
    // path has its own notice and Retry (`resume_failure`), which also hand the job back.
    let resume_attempt =
        use_signal(|| Option::<camerata_ui_core::propose_failure::ProposeFailure>::None);
    let resume_state = super::propose::ProposeState {
        scan,
        failure: resume_attempt,
        partial: propose_partial,
    };
    let jobs = use_context::<AuditJobs>();
    // The newest inspection of the open project that is not over.
    let job_here = move || jobs.of(project.read().as_deref());
    // Captured here, in the render body: a task cannot always find it (`LoadingGuard::new`).
    let loading_count = use_context::<crate::loading::LoadingCount>();
    let saved_for_resume = saved.clone();
    // The project the runs of the list are of, which the job then belongs to.
    let project_of_saved = saved_project.clone();
    let on_saved_plan = EventHandler::new(move |run_id: String| {
        saved_error.set(None);
        spawn(async move {
            let plan = resume_plan_or_why(&run_id).await;
            saved_plan.set(Some((run_id, plan)));
        });
    });
    // "Run what remains" (`restart` `None`) and "Start again on this build" (`restart` holds the
    // limit to start it under, for an inspection another build started) run the same way: one
    // job, the Bombe held throughout.
    let start_saved_job = move |run_id: String, restart: Option<Option<f64>>| {
        let of_project = project_of_saved.clone().or_else(|| project.peek().clone());
        let repos = saved_for_resume
            .iter()
            .find(|r| r.id == run_id)
            .map(|r| r.repos.clone())
            .unwrap_or_default();
        saved_plan.set(None);
        saved_error.set(None);
        resume_failure.set(None);
        resume_job.set(None);
        resume_job_over.set(false);
        saved_busy.set(true);
        spawn(async move {
            // The Bombe runs from the start request to the end of the job; the scan results
            // mount while it runs and pick the job up from `AuditJobs` (as they do for a
            // scan started before the view was left), so the report appears there.
            let result = run_what_remains(
                loading_count,
                || {
                    let of_project = of_project.unwrap_or_default();
                    jobs.begin(app_folder(), of_project, move |folder, _| async move {
                        match restart {
                            Some(limit) => {
                                super::saved_inspections::start_again_on_this_build(
                                    &folder, &run_id, limit,
                                )
                                .await
                            }
                            None => resume_start(&folder, &run_id).await,
                        }
                    })
                },
                |job| async move {
                    repo.set(repos.join("\n"));
                    // The results pick a running job up when they mount, so they are taken down
                    // first: with a restored draft open they are already mounted and would never
                    // follow this job (#1188).
                    scan.set(None);
                    // The rules the results are drawn over, fetched the way PR 1198's resume path
                    // does (`show_resumed_report`, so a proposal that left repositories out gets
                    // its note too). A failure lands in `resume_attempt` and is said below, with
                    // its Retry, and never dropped: the job still runs and ends in the saved
                    // inspection.
                    let mut attempt = resume_attempt;
                    attempt.set(None);
                    super::propose::show_resumed_report(&app_folder(), &repos, resume_state).await;
                    let failed = attempt.peek().clone();
                    if let Some(failure) = failed {
                        resume_failure.set(Some((repos.clone(), failure)));
                        attempt.set(None);
                    }
                    super::saved_inspections::wait_for_audit_job(&job).await;
                    resume_job_over.set(true);
                },
            )
            .await;
            saved_busy.set(false);
            saved_epoch += 1;
            if let Err(why) = result {
                let lead = if restart.is_some() {
                    "Cannot start it again now"
                } else {
                    "Cannot resume now"
                };
                saved_error.set(Some(format!("{lead}: {why}")));
            }
        });
    };
    // Retry after a failed proposal on the resume path: the same request again, for the same
    // repositories. The saved draft is not touched by either try.
    let on_resume_retry = EventHandler::new(move |_: ()| {
        let Some((repos, _)) = resume_failure.peek().clone() else {
            return;
        };
        resume_failure.set(None);
        resume_retrying.set(true);
        spawn(async move {
            let mut state = resume_state;
            state.failure.set(None);
            let result = super::propose::propose_rules(&app_folder(), &repos).await;
            // The results mount and pick the job up from `AuditJobs`: give it back (before
            // the report goes up) if it was let go while the failure was up.
            if result.is_ok() {
                let let_go = resume_job.peek().clone();
                if let Some(job) = let_go {
                    jobs.keep(job);
                    resume_job.set(None);
                }
            }
            if !state.show(result, &repos) {
                let failed = state.failure.peek().clone();
                if let Some(failure) = failed {
                    resume_failure.set(Some((repos, failure)));
                }
                state.failure.set(None);
            }
            resume_retrying.set(false);
        });
    });
    // A failed proposal leaves no results mounted, and the results are what clear the running job
    // when it ends. Once the job is over with the failure still up, nothing follows it: let it go
    // here, so the screen is not left "running" for good if Retry is never pressed. Retry gives it
    // back to the results it brings.
    use_effect(move || {
        let failing = resume_failure().is_some();
        let over = resume_job_over();
        let running = job_here();
        if job_to_let_go(failing, over, running.is_some()) {
            if let Some(job) = &running {
                jobs.let_go(job);
            }
            resume_job.set(running);
        }
    });
    let on_saved_resume = {
        let mut start = start_saved_job.clone();
        EventHandler::new(move |run_id: String| start(run_id, None))
    };
    let on_saved_restart = {
        let mut start = start_saved_job;
        EventHandler::new(move |again: super::saved_inspections::StartAgain| {
            start(again.run_id, Some(again.max_cost_usd))
        })
    };

    // Greenfield-specific state: the new repo's name, the local directory to create,
    // the selected corpus rules to bake in, the in-progress flag, and the scaffold result.
    // These signals are mutated inside the GreenfieldForm child component — the parent
    // holds them in scope so they survive path switches.
    let gf_name = use_signal(String::new);
    let gf_path = use_signal(String::new);
    // Set of corpus rule ids the user selected to bake into the new repo.
    let gf_selected_ids = use_signal(std::collections::BTreeSet::<String>::new);
    let gf_scaffolding = use_signal(|| false);
    let gf_result = use_signal(|| Option::<GreenfieldScaffoldResult>::None);
    // Load corpus rules for the greenfield picker (the full library, no scan needed).
    let corpus_res = use_resource(fetch_corpus_rules);
    let corpus_rules: Vec<ProposedRuleView> =
        corpus_res.read().clone().flatten().unwrap_or_default();

    // RESTORE a saved onboarding draft on first mount (issue #27): if there's no live scan
    // but a draft exists on disk, bring its scan back so the architect resumes exactly where
    // they left off — no re-scan. ScanResults then rehydrates its own selection/dispositions/
    // audit from the same draft.
    use_future(move || {
        let folder = folder_restore.clone();
        async move {
            let mut waits = draft_waits;
            let open = loop {
                let said = open_project_id(&folder).await;
                // Mounted alone, there is nothing from another visit to tell apart.
                if said.is_some() || picked.is_none() {
                    break said;
                }
                waits.set(Some(PROJECT_NOT_SAID.to_string()));
                tokio::time::sleep(DECISION_RETRY).await;
            };
            if waits.peek().is_some() {
                waits.set(None);
            }
            if let (Some(mut picked), Some(open)) = (picked, open.clone()) {
                let is_one = !open.is_empty();
                let kept = picked.0.peek().clone();
                if kept.project != open && !kept.project.is_empty() {
                    scan.set(None);
                }
                // What was picked while the server did not answer is the newer list.
                let names = kept.names.get(&open).filter(|n| !n.trim().is_empty());
                if let Some(names) = names.filter(|_| repo.peek().trim().is_empty()) {
                    repo.set(names.clone());
                }
                picked.0.write().project = open;
                list_is_ours.set(is_one);
            }
            project.set(open);
            if scan.peek().is_none() {
                let loaded = match read_onboarding_draft(&folder, draft_waits).await {
                    Ok(draft) => draft,
                    Err(message) => {
                        // An unreadable draft is said out loud, never taken for "nothing saved".
                        crate::toast::push_toast(
                            toasts,
                            crate::toast::ToastKind::Error,
                            message.message,
                        );
                        None
                    }
                };
                if let Some(draft) = loaded {
                    // Rehydrate the repos textarea too — otherwise it reloads empty (showing the
                    // placeholder) even though the scan + rules restored, which reads as "the repos
                    // were lost." The repo set is exactly the scanned repos.
                    if repo.peek().trim().is_empty() {
                        repo.set(draft.scan.repos.join("\n"));
                    }
                    scan.set(Some(draft.scan));
                }
            }
            draft_read.set(true);
        }
    });

    // The open project, for the Inspection settings: the start screen shows them BEFORE any run.
    let active_project = use_resource(fetch_active_project);
    let active_project = active_project.read().clone().flatten();
    // What the settings last saved, shared with the results' run block (see `LiveProject`).
    let settings = use_context_provider(SettingsDoor::new);
    let mut live_project = settings.project();
    use_context_provider(|| LiveProject(live_project));
    let run_in_flight = jobs.busy(project.read().as_deref());
    // Read the saved inspections again when a run ends (#1188). A run the operator stopped, or one
    // that failed, is listed as unfinished from then on; the list read when the screen opened
    // does not know it, so without this the offer would wait for a restart. A Stop's worker may
    // still hold the run's lock then, so the run lists as live: see `LIVE_REREADS` below.
    let mut had_run = use_signal(|| false);
    use_effect(move || {
        let running = job_here().is_some();
        let was_running = *had_run.peek();
        if was_running != running {
            had_run.set(running);
            if was_running {
                saved_epoch += 1;
            }
        }
    });
    // After a Stop the job is marked stopped at once, but the worker holds the run's lock until its
    // piece winds down, so the list read just above lists the run as live and no offer is drawn.
    // While a run lists as live and no job is in flight on this screen, read the list again every
    // few seconds, so the offer appears in the same session. At most `LIVE_REREADS` reads per run
    // that ended, so a run another process really works on costs a bounded number of requests.
    let mut live_rereads = use_signal(|| 0u32);
    let a_run_lists_as_live = saved
        .iter()
        .any(|r| r.status == camerata_ui_core::saved_inspections::SavedStatus::Live);
    use_effect(move || {
        if job_here().is_some() {
            live_rereads.set(0);
        }
    });
    let read_number = *saved_epoch.read();
    use_effect(use_reactive!(|a_run_lists_as_live,
                              run_in_flight,
                              read_number| {
        let _ = read_number;
        if !a_run_lists_as_live || run_in_flight || *live_rereads.peek() >= LIVE_REREADS {
            return;
        }
        spawn(async move {
            tokio::time::sleep(LIVE_REREAD_EVERY).await;
            if job_here().is_none() {
                live_rereads += 1;
                saved_epoch += 1;
            }
        });
    }));
    // Whether the results below hold an inspection's report (#1188): then its own banner offers
    // Run what remains for it. A restored draft holds the proposed rules and no report, so the
    // saved inspection the crash cut short is offered above them.
    let result_on_screen = use_signal(|| false);
    use_context_provider(|| ResultOnScreen(result_on_screen));

    let brownfield_cls = if path() == OnboardPath::Brownfield {
        "onboard-path on"
    } else {
        "onboard-path"
    };
    let greenfield_cls = if path() == OnboardPath::Greenfield {
        "onboard-path on"
    } else {
        "onboard-path"
    };

    // The flow steps differ slightly by path; both are gated on a connection.
    let all_steps: &[(&str, &str)] = match path() {
        OnboardPath::Brownfield => &[
            ("Point at the repo(s)", "Name the existing owner/repo(s) your token can reach, or browse to a local folder."),
            ("Propose rules per repo", "Camerata detects each repo's stack and proposes a starter ruleset per repo. You review it and do not author from scratch."),
            ("Pick rules", "Select rules per repo (project-level rules apply to all). Click a rule to read its options and choose an alternative."),
            ("Inspect, then triage", "Inspect the code against your selected rules and the security floor, then triage the findings (Unresolved / Ignored / Tech debt). Not required to finish onboarding."),
            ("Add rules to repo(s)", "Write the governance files onto a camerata/onboard-governance branch in each local clone and push it — no PR (Open governance PR separately). Applying marks the repo onboarded."),
            ("Wire mechanical rules into CI", "The final step: add the selected mechanical rules to each repo's existing CI as enforced lint gates."),
        ],
        OnboardPath::Greenfield => &[
            ("Name the new repo", "Camerata scaffolds it with the rules baked in from commit zero."),
            ("Pick the starter ruleset", "Start from the corpus defaults for your stack; edit and approve."),
            ("Scaffold + arm", "Create the repo with CONVENTIONS.md/AGENTS.md, the CI gate, and the gate config already in place — governed from the first commit."),
        ],
    };
    // A step that only a switched-off part offers is not listed.
    let steps: Vec<(&str, &str)> = all_steps
        .iter()
        .filter(|(title, _)| match *title {
            "Add rules to repo(s)" => {
                crate::features::on(crate::features::Feature::EmitRulesToRepos)
            }
            "Wire mechanical rules into CI" => {
                crate::features::on(crate::features::Feature::CiGateSetup)
            }
            _ => true,
        })
        .copied()
        .collect();

    // An inspection of this project whose end was seen here is let go once no results will come for
    // it: its report is among the saved inspections. One of another project waits for its own.
    let mut ended = use_signal(Vec::<AuditJob>::new);
    use_effect(move || {
        let newest = job_here();
        let results_come = scan.read().as_ref().is_some_and(|s| !s.gated)
            || !draft_read()
            || scanning()
            || saved_busy()
            || resume_failure.read().is_some();
        for job in ended.read().iter() {
            let ours = project.read().as_ref() == Some(&job.project);
            if ours && (newest.as_ref() != Some(job) || !results_come) {
                jobs.let_go(job);
            }
        }
    });
    // The choices of the next run, once there are rules to run with.
    let this_run = scan.read().as_ref().filter(|s| !s.gated).map(|report| {
        let live = live_project.read();
        let finder = live.as_ref().or(active_project.as_ref());
        rsx! {
            ThisRunSettings {
                project_id: project.read().clone().unwrap_or_default(),
                finder: finder.map(|p| p.review.finder).unwrap_or_default(),
                recommended_mode: recommend_scan_mode(report),
                busy: run_in_flight,
            }
        }
    });
    let results_shown = path() == OnboardPath::Brownfield
        && project_known()
        && scan.read().as_ref().is_some_and(|s| !s.gated);
    rsx! {
        div { class: "onboard",
            div { class: "onboard-head",
                p { class: "onboard-title", "Inspection" }
                p { class: "onboard-sub", "Choose rules, inspect, then review and export." }
                if let Some(why) = draft_waits() {
                    DraftWaits { why }
                }
                // The results follow the newest inspection of their project. Every other one is
                // followed here.
                {
                    let beside: Vec<AuditJob> = jobs
                        .all()
                        .into_iter()
                        .filter(|job| !results_shown || Some(job) != job_here().as_ref())
                        .collect();
                    let starts = !results_shown && jobs.is_starting(project.read().as_deref());
                    let lines = rsx! {
                        for job in beside.iter().cloned() {
                            RunningInspection {
                                key: "{job.project} {job.id}",
                                elsewhere: project.read().as_ref().is_some_and(|open| *open != job.project),
                                job,
                                on_over: move |job| ended.write().push(job),
                            }
                        }
                        if starts {
                            StartingInspection {}
                        }
                    };
                    // The results have a place of their own for what the run does.
                    if !results_shown && (starts || !beside.is_empty()) {
                        rsx! { RunStatusPlace { last: false, {lines} } }
                    } else {
                        lines
                    }
                }
                button {
                    id: SETTINGS_GEAR,
                    "data-control": SETTINGS_GEAR,
                    "data-tour": camerata_ui_core::walkthrough::target::CLIENT_NAME,
                    class: "btn-secondary settings-gear",
                    title: "The settings of the inspection: finder and models, where it runs, the client name and this run",
                    "aria-haspopup": "dialog",
                    disabled: active_project.is_none(),
                    onclick: move |_| settings.open(SettingsPlace::Top, SETTINGS_GEAR),
                    span { "aria-hidden": "true", "\u{2699} " }
                    "Settings"
                }
                // The inspection's start screen carries the "Guided inspection" switch.
                crate::walkthrough::GuidedSwitch {}
                if crate::features::on(crate::features::Feature::ScheduledInspections) {
                    // Schedule is a step below this page (#1511).
                    button {
                        id: MARK_SCHEDULE_HEALTH,
                        "data-control": MARK_SCHEDULE_HEALTH,
                        class: "limits-view-btn",
                        onclick: move |_| {
                            if let Some(step) = step_below {
                                step.open(InspectionScreen::Schedule, MARK_SCHEDULE_HEALTH);
                            }
                        },
                        "Schedule health"
                    }
                }
            }

            // The Inspection settings: the finder, every model, where it runs, the client name and
            // the choices of the next run. They tell the page when something changes, so the
            // estimate and the line "This run" follow. Client name lives here only: the results do
            // not carry a second field.
            if let Some(p) = active_project.as_ref() {
                SettingsOverlay {
                    door: settings,
                    project_id: p.id.clone(),
                    run_in_flight,
                    on_changed: move |changed: ProjectView| live_project.set(Some(changed)),
                    this_run: this_run.clone(),
                }
            }

            // Path chooser.
            if crate::features::on(crate::features::Feature::CreateApp) {
            div { class: "onboard-paths",
                button {
                    class: "{brownfield_cls}",
                    onclick: move |_| path.set(OnboardPath::Brownfield),
                    span { class: "onboard-path-h", "Brownfield" }
                    span { class: "onboard-path-d", "Install governance into an existing repo." }
                }
                button {
                    class: "{greenfield_cls}",
                    onclick: move |_| path.set(OnboardPath::Greenfield),
                    span { class: "onboard-path-h", "Greenfield" }
                    span { class: "onboard-path-d", "Scaffold a new repo, governed from commit zero." }
                }
            }
            }

            // No GitHub gate: onboarding reads LOCAL code only. A token is only needed LATER
            // (development time) to push the governance branch / open a PR — surface that when
            // it's missing, but never block onboarding on it.
            if !connected && crate::features::on(crate::features::Feature::EmitRulesToRepos) {
                div { class: "onboard-note",
                    "Onboarding works on your local repo folders — no GitHub connection needed here. (A token is only needed later, to push the governance branch and open a PR.)"
                }
            }

            // ── Brownfield path: browse existing repos + scan ─────────────────
            if path() == OnboardPath::Brownfield {
                // A saved inspection to finish comes before starting another. It is offered with
                // the restored draft open too (#1188): the draft holds the rules proposed before
                // the crash, and the run the crash cut short is what the operator finishes first.
                if scan().is_none() || (!result_on_screen() && !run_in_flight) {
                    super::saved_inspections::SavedInspectionsPanel {
                        saved: saved.clone(),
                        plan: saved_plan(),
                        busy: saved_busy() || run_in_flight,
                        error: saved_error(),
                        on_plan: Some(on_saved_plan),
                        on_resume: Some(on_saved_resume),
                        on_restart: Some(on_saved_restart),
                        state_folder: state_folder.clone(),
                        project_id: saved_project.clone(),
                    }
                    // Every earlier inspection of the project, complete ones included, and the
                    // way back into any of them (#1189).
                    if let Some(project) = saved_project.clone() {
                        crate::cockpit::inspection_history::SavedInspectionsScreen {
                            key: "{project}",
                            project_id: project,
                        }
                    }
                }
                if let Some((_, failure)) = resume_failure() {
                    ProposeFailureNotice {
                        failure,
                        busy: resume_retrying(),
                        on_retry: move |_| on_resume_retry.call(()),
                    }
                }
                div { class: "onboard-repo-block",
                    label { class: "onboard-repo-label", "Repositories: browse to each repo's local folder or clone it from its GitHub address (a feature often spans several)" }
                    {
                        let names: Vec<String> = repo()
                            .lines()
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect();
                        rsx! {
                            if names.is_empty() {
                                p { class: "onboard-repos-empty", "No repos yet. Browse to a local repo folder or clone one from its GitHub address." }
                            } else {
                                div { class: "onboard-repos-list",
                                    for name in names {
                                        {
                                            let name_rm = name.clone();
                                            rsx! {
                                                div { class: "onboard-repo-chip", key: "{name}",
                                                    span { class: "onboard-repo-chip-name", "{name}" }
                                                    button {
                                                        class: "onboard-repo-chip-x",
                                                        title: "Remove",
                                                        onclick: move |_| {
                                                            let kept: Vec<String> = repo()
                                                                .lines()
                                                                .map(|s| s.trim().to_string())
                                                                .filter(|s| !s.is_empty() && s != &name_rm)
                                                                .collect();
                                                            repo.set(kept.join("\n"));
                                                        },
                                                        "\u{2715}"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    // #788: a folder inside a repository is refused with a notice under the
                    // picker, and a change to a folder another project uses asks first.
                    super::repo_picker::RepoPicker {
                        repo,
                        project: active_project.as_ref().map(|p| p.id.clone()),
                    }
                    // #1186: or type the repository's GitHub address and let the app clone it.
                    super::repo_address::RepoAddress {
                        repo,
                        project: active_project.as_ref().map(|p| p.id.clone()),
                    }
                    p { class: "scan-section-sub", "Only the currently checked-out branch of each repo is read. Switch branches first if you want a different branch." }
                    ScanReposButton {
                        repos: scan_scope.clone(),
                        scanning: scanning(),
                        blocked: scan_blocked.clone(),
                        on_scan: start_propose,
                    }
                    if let Some(said) = propose_partial() {
                        ProposePartialNotice { said }
                    }
                    if let Some(failure) = propose_failure() {
                        ProposeFailureNotice {
                            failure,
                            busy: scanning(),
                            on_retry: {
                                let repos = scan_scope.clone();
                                move |_| start_propose.call(repos.clone())
                            },
                        }
                    }
                }
            }

            // ── Greenfield path: name + directory + starter ruleset ────────────
            if path() == OnboardPath::Greenfield {
                GreenfieldForm {
                    gf_name,
                    gf_path,
                    gf_selected_ids,
                    gf_scaffolding,
                    gf_result,
                    corpus_rules: corpus_rules.clone(),
                    toasts,
                }
            }

            // Brownfield-only: scan results + flow steps.
            if path() == OnboardPath::Brownfield {
                // Scan results: the audit findings + proposed-rules tables (chorale).
                if let Some(report) = scan().filter(|_| project_known()) {
                    {
                        // Only the GitHub-connect gate is drawn as a banner here. A blocked report
                        // (the server refused before it read anything) never reaches this screen:
                        // Propose rules and the resume path turn it into a failure with a Retry
                        // (#1187), and the draft is saved only from the result view below, so a
                        // blocked report is never restored from it either.
                        rsx! {
                            if report.gated {
                                div { class: "onboard-gate",
                                    span { class: "onboard-gate-dot" }
                                    div {
                                        p { class: "onboard-gate-h", "Scan not run" }
                                        p { class: "onboard-gate-b", RuleWords { text: report.message.clone().unwrap_or_default() } }
                                    }
                                }
                            } else {
                                {
                                    // Key by the SCAN's identity (repo set + proposed-rule count) so a
                                    // RE-SCAN remounts ScanResults/ProposedRulesTable with fresh rows and
                                    // a fresh "recommended -> selected" pass. The project is no part of it:
                                    // it is said once for as long as this screen is open, and a key that
                                    // changed then would draw the results a second time, read the draft
                                    // again and drop the ticks made before.
                                    let scan_key = proposal_key(&report);
                                    rsx! { ScanResults { key: "{scan_key}", report, project: project() } }
                                }
                            }
                        }
                    }
                }

                // The flow (shown until a scan has run).
                if scan().is_none() {
                    div { class: "onboard-steps",
                        for (i , (h , b)) in steps.iter().enumerate() {
                            div { class: "onboard-step",
                                span { class: "onboard-step-n", "{i + 1}" }
                                div {
                                    p { class: "onboard-step-h", "{h}" }
                                    p { class: "onboard-step-b", "{b}" }
                                }
                            }
                        }
                    }
                }
            }

            // Greenfield: flow steps (shown until scaffolding, handled inside GreenfieldForm).
            if path() == OnboardPath::Greenfield && gf_result().is_none() && !gf_scaffolding() {
                div { class: "onboard-steps",
                    for (i , (h , b)) in steps.iter().enumerate() {
                        div { class: "onboard-step",
                            span { class: "onboard-step-n", "{i + 1}" }
                            div {
                                p { class: "onboard-step-h", "{h}" }
                                p { class: "onboard-step-b", "{b}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The brownfield "Propose rules" start button. Proposing rules reads the repos' source, so it is off for
/// any listed repo whose source was deleted from this machine, with the way back beside it.
#[component]
pub(super) fn ScanReposButton(
    repos: Vec<String>,
    scanning: bool,
    blocked: Option<camerata_ui_core::readiness::ScanBlock>,
    on_scan: EventHandler<Vec<String>>,
) -> Element {
    rsx! {
        if let Some(block) = blocked.clone() {
            crate::source_ui::ScanBlockNotice { block }
        }
        button {
            class: "onboard-cta",
            "data-control": CTRL_PROPOSE,
            disabled: repos.is_empty() || scanning || blocked.is_some(),
            onclick: {
                let repos = repos.clone();
                move |_| {
                    if repos.is_empty() {
                        return;
                    }
                    on_scan.call(repos.clone());
                }
            },
            if scanning { "Proposing rules\u{2026}" } else { "Propose rules" }
        }
    }
}

/// The note under Propose rules when the proposal left some repositories out (#1187). It is not a
/// failure: the rules shown are real, so there is no Retry, only what to fix.
#[component]
pub(super) fn ProposePartialNotice(said: String) -> Element {
    rsx! {
        div { class: "propose-partial", role: "status",
            p { class: "propose-partial-text", RuleWords { text: said } }
        }
    }
}

/// Whether the running job is let go of by the screen (#1188): a failed proposal is up, so no
/// results are mounted to follow the job, and the job is over, so nothing will end it either.
/// Letting it go stops the screen reading as running for good when Retry is never pressed.
fn job_to_let_go(failing: bool, job_over: bool, running: bool) -> bool {
    failing && job_over && running
}

/// Why Propose rules failed, in plain words, with a Retry (#1187). Never shown for a success, and
/// shown for every failure: a cause the desktop cannot place still has its sentence and its Retry.
#[component]
pub(super) fn ProposeFailureNotice(
    failure: camerata_ui_core::propose_failure::ProposeFailure,
    busy: bool,
    on_retry: EventHandler<()>,
) -> Element {
    rsx! {
        div {
            class: "propose-failure",
            role: "alert",
            "data-cause": failure.cause(),
            p { class: "propose-failure-text", RuleWords { text: failure.message().to_string() } }
            button {
                class: "btn-edit-sm propose-retry",
                disabled: busy,
                onclick: move |_| on_retry.call(()),
                "Retry"
            }
        }
    }
}

/// Greenfield onboarding form: name the new repo, pick a local directory, select
/// starter rules from the corpus, and scaffold the repo with governance baked in
/// from commit zero.
///
/// Reuses the same arm emit path as brownfield apply — the governance files emitted
/// here are identical in structure to what a brownfield onboarding would write.
#[allow(clippy::too_many_arguments)]
#[component]
pub(in crate::cockpit) fn GreenfieldForm(
    mut gf_name: Signal<String>,
    mut gf_path: Signal<String>,
    mut gf_selected_ids: Signal<std::collections::BTreeSet<String>>,
    mut gf_scaffolding: Signal<bool>,
    mut gf_result: Signal<Option<GreenfieldScaffoldResult>>,
    corpus_rules: Vec<ProposedRuleView>,
    toasts: Signal<Vec<crate::toast::Toast>>,
) -> Element {
    let can_scaffold = !gf_name().trim().is_empty() && !gf_path().trim().is_empty();
    // Split corpus into recommended (suggested for the greenfield starter set) and the rest.
    let (recommended, available): (Vec<_>, Vec<_>) =
        corpus_rules.iter().partition(|r| r.recommended);

    rsx! {
        div { class: "gf-form",
            // Step 1: name the repo.
            div { class: "gf-field",
                label { class: "gf-label", "New repo name" }
                input {
                    class: "gf-input",
                    r#type: "text",
                    placeholder: "my-project",
                    value: "{gf_name}",
                    oninput: move |e| {
                        gf_name.set(e.value());
                        // Clear a prior scaffold result when the name changes.
                        gf_result.set(None);
                    },
                }
                p { class: "gf-hint", "Used as the initial commit label. You can connect a GitHub remote later." }
            }

            // Step 2: choose the local directory.
            div { class: "gf-field",
                label { class: "gf-label", "Local directory" }
                div { class: "gf-dir-row",
                    span { class: "gf-dir-path",
                        if gf_path().is_empty() {
                            span { class: "gf-dir-empty", "No directory chosen yet" }
                        } else {
                            "{gf_path()}"
                        }
                    }
                    button {
                        class: "btn-edit-sm",
                        onclick: move |_| {
                            spawn(async move {
                                let Some(folder) = camerata_ui::platform::current()
                                    .pick_folder("Choose the PARENT folder — Camerata creates the repo directory inside it")
                                    .await
                                else {
                                    return;
                                };
                                let parent = folder.to_string_lossy().to_string();
                                let name = gf_name.peek().trim().to_string();
                                let dest = if name.is_empty() {
                                    parent.clone()
                                } else {
                                    format!("{}/{}", parent.trim_end_matches('/'), name)
                                };
                                gf_path.set(dest);
                                gf_result.set(None);
                            });
                        },
                        "Choose parent folder\u{2026}"
                    }
                }
                p { class: "gf-hint", "Camerata creates a new directory here for the repo. The directory must not already exist." }
            }

            // Step 3: starter ruleset picker.
            div { class: "gf-field",
                label { class: "gf-label", "Starter ruleset" }
                p { class: "gf-hint", "Select the rules to bake in from the first commit. Recommended rules are pre-ticked. You can change these after onboarding." }
                if corpus_rules.is_empty() {
                    p { class: "gf-hint", "Loading corpus rules\u{2026}" }
                } else {
                    div { class: "gf-rules-list",
                        // Recommended rules first.
                        if !recommended.is_empty() {
                            p { class: "gf-rules-group-h", "Recommended" }
                            for rule in &recommended {
                                {
                                    let rid = rule.id.clone();
                                    let rid2 = rid.clone();
                                    let checked = gf_selected_ids().contains(&rid);
                                    rsx! {
                                        label { class: "gf-rule-row", key: "{rid}",
                                            input {
                                                r#type: "checkbox",
                                                checked,
                                                onchange: move |_| {
                                                    let mut ids = gf_selected_ids();
                                                    if ids.contains(&rid2) { ids.remove(&rid2); } else { ids.insert(rid2.clone()); }
                                                    gf_selected_ids.set(ids);
                                                },
                                            }
                                            span { class: "gf-rule-id", "{rule.id}" }
                                            span { class: "gf-rule-title", " \u{2014} {rule.title}" }
                                            if !rule.domain.is_empty() && rule.domain != "*" {
                                                span { class: "gf-rule-domain", " [{rule.domain}]" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        // Available (not pre-ticked) rules.
                        if !available.is_empty() {
                            p { class: "gf-rules-group-h", "Available" }
                            for rule in &available {
                                {
                                    let rid = rule.id.clone();
                                    let rid2 = rid.clone();
                                    let checked = gf_selected_ids().contains(&rid);
                                    rsx! {
                                        label { class: "gf-rule-row", key: "{rid}",
                                            input {
                                                r#type: "checkbox",
                                                checked,
                                                onchange: move |_| {
                                                    let mut ids = gf_selected_ids();
                                                    if ids.contains(&rid2) { ids.remove(&rid2); } else { ids.insert(rid2.clone()); }
                                                    gf_selected_ids.set(ids);
                                                },
                                            }
                                            span { class: "gf-rule-id", "{rule.id}" }
                                            span { class: "gf-rule-title", " \u{2014} {rule.title}" }
                                            if !rule.domain.is_empty() && rule.domain != "*" {
                                                span { class: "gf-rule-domain", " [{rule.domain}]" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Step 4: scaffold CTA.
            button {
                class: "onboard-cta",
                disabled: !can_scaffold || gf_scaffolding(),
                onclick: move |_| {
                    let name = gf_name().trim().to_string();
                    let dest = gf_path().trim().to_string();
                    if name.is_empty() {
                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Warning, "Enter a name for the new repo.");
                        return;
                    }
                    if dest.is_empty() {
                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Warning, "Choose a directory for the new repo.");
                        return;
                    }
                    // Resolve the selected corpus rules from the full list.
                    let ids = gf_selected_ids();
                    let selected: Vec<ProposedRuleView> = corpus_rules
                        .iter()
                        .filter(|r| ids.contains(&r.id))
                        .cloned()
                        .collect();
                    gf_scaffolding.set(true);
                    gf_result.set(None);
                    spawn(async move {
                        let result = scaffold_greenfield_api(&name, &dest, &selected).await;
                        gf_scaffolding.set(false);
                        gf_result.set(result);
                    });
                },
                if gf_scaffolding() { "Scaffolding\u{2026}" } else { "Scaffold repo" }
            }

            // Step 5: result.
            if let Some(result) = gf_result() {
                GreenfieldResultView { result }
            }
        }
    }
}

/// Displays the outcome of a greenfield scaffold: success with file list and commit
/// sha, or an error message.
#[component]
pub(in crate::cockpit) fn GreenfieldResultView(result: GreenfieldScaffoldResult) -> Element {
    if result.ok {
        rsx! {
            div { class: "gf-result gf-result-ok",
                p { class: "gf-result-h", "Repo scaffolded" }
                p { class: "gf-result-msg", "{result.message}" }
                div { class: "gf-result-files",
                    p { class: "gf-result-files-h", "Files committed:" }
                    ul {
                        for f in &result.files_written {
                            li { class: "gf-result-file", "{f}" }
                        }
                    }
                }
                if !result.commit_sha.is_empty() {
                    p { class: "gf-result-sha", "Initial commit: {result.commit_sha}" }
                }
                p { class: "gf-result-path", "Location: {result.path}" }
                p { class: "gf-result-next",
                    "The repo is governed from the first commit. Connect it to a remote \
                     (e.g. create a GitHub repo and add it as origin) whenever you are ready."
                }
            }
        }
    } else {
        rsx! {
            div { class: "gf-result gf-result-err",
                p { class: "gf-result-h", "Scaffold failed" }
                p { class: "gf-result-msg", "{result.message}" }
            }
        }
    }
}
