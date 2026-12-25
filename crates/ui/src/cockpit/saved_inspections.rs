//! The scan screen's offer to finish a saved inspection.
//!
//! A cockpit scan is saved as a run as it goes. When the app is closed or crashes in the middle of
//! one (or a part failed and the app was closed), the run stays on disk. On app start and on
//! opening a project this panel lists the project's saved inspections (`GET /api/inspections`) and
//! offers the newest unfinished one: "This inspection was interrupted" (its process is gone) or
//! "This inspection did not finish" (it ended with a part left), with "Run what remains". The plan
//! and estimate preview, the resume request and the Bombe are the ones the incomplete-scan banner
//! uses ([`run_what_remains`]); this panel only adds the way in from a screen that has no report.
//! Zach's rule: any interruption should cost minutes, never the run.

use super::scan::{
    AuditJob, NotStarted, PollAnswer, ResumePlanView, RESUME_CONFIRM_CONTROL,
    RUN_WHAT_REMAINS_CONTROL,
};
use camerata_ui::app_folder::{use_app_folder_copy, AppFolder};
use camerata_ui_core::saved_inspections::{Offer, SavedInspection, SavedInspections, StateFolder};
use dioxus::prelude::*;

use crate::server_line::sent;

/// The saved inspections of the open project, newest first, with what the move of saved runs out
/// of the cache folder did (issue 342). Empty when the server cannot be reached or answers
/// anything else: the panel then shows nothing rather than a false alarm.
pub(super) async fn fetch_saved_inspections() -> SavedInspections {
    let Ok(resp) = reqwest::get(format!("{}/api/inspections", crate::bff_base())).await else {
        return SavedInspections::default();
    };
    if !resp.status().is_success() {
        return SavedInspections::default();
    }
    resp.json::<SavedInspections>().await.unwrap_or_default()
}

/// The move's notice (how many saved runs moved this week) and the saved runs left in both
/// folders, each with both locations. Renders nothing when there is nothing to say.
fn state_folder_block(folder: &StateFolder) -> Element {
    rsx! {
        if let Some(line) = folder.moved_line() {
            p { class: "onboard-gate-hint saved-runs-moved", "{line}" }
        }
        if !folder.runs_in_both.is_empty() {
            div { class: "onboard-gate saved-runs-attention",
                span { class: "onboard-gate-dot" }
                div {
                    p { class: "onboard-gate-h", {StateFolder::ATTENTION_HEADING} }
                    p { class: "onboard-gate-b", {StateFolder::ATTENTION_TEXT} }
                    ul { class: "saved-inspection-reasons",
                        for run in folder.runs_in_both.iter() {
                            li { key: "{run.run_id}", "{run.line()}" }
                        }
                    }
                }
            }
        }
    }
}

/// Wait until the audit job `job_id` is no longer running (done, failed or cancelled), or until it
/// has vanished (the server restarted). `status` asks the server for the job's status, `None` when
/// the job is unknown; `pause` waits between asks. The Bombe is held by the caller.
pub(super) async fn wait_until_job_ends<S, SF, P, PF>(mut status: S, mut pause: P)
where
    S: FnMut() -> SF,
    SF: std::future::Future<Output = Option<String>>,
    P: FnMut() -> PF,
    PF: std::future::Future<Output = ()>,
{
    let mut misses = 0u32;
    loop {
        pause().await;
        match status().await {
            Some(state) => {
                misses = 0;
                if state != "running" {
                    return;
                }
            }
            None => {
                misses += 1;
                if misses >= 3 {
                    return;
                }
            }
        }
    }
}

/// [`wait_until_job_ends`] against the server's job, polled every second and a half. While no server
/// says otherwise the job counts as running: a second paid run must not start beside it.
pub(super) async fn wait_for_audit_job(job: &AuditJob) {
    wait_until_job_ends(
        || async {
            match job.poll().await {
                PollAnswer::Status(js) => Some(js.job.status),
                PollAnswer::NoAnswer => Some("running".to_string()),
                PollAnswer::Unknown => None,
            }
        },
        || tokio::time::sleep(std::time::Duration::from_millis(1500)),
    )
    .await;
}

/// What "Start again on this build" asks for: the saved inspection to start again, and the spend
/// limit to start it under (`None` for no limit).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct StartAgain {
    pub(super) run_id: String,
    pub(super) max_cost_usd: Option<f64>,
}

/// "Start again on this build" for the saved inspection `run_id` (one another build started): the
/// server starts it again from scratch on this build, as a new run, and answers with the job id;
/// or the plain reason it cannot.
pub(super) async fn start_again_on_this_build(
    folder: &AppFolder,
    run_id: &str,
    max_cost_usd: Option<f64>,
) -> Result<String, NotStarted> {
    // The limit always goes with the restart: empty is no limit (#927).
    let limit = max_cost_usd.map(|usd| usd.to_string()).unwrap_or_default();
    let resp = crate::server_line::sent(
        folder,
        reqwest::Client::new().post(format!(
            "{}/api/inspections/{run_id}/restart?max_cost_usd={limit}",
            crate::bff_base()
        )),
    )
    .await
    .map_err(|e| format!("could not reach the app's server: {e}"))?;
    let ok = resp.status().is_success();
    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    if ok {
        body["job_id"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| "the server did not return a job".to_string().into())
    } else {
        let otherwise = "the inspection could not be started again";
        Err(NotStarted::answered(&body, otherwise))
    }
}

/// What a row offers in place of a plain "Run what remains" when another build started it: the
/// refusal in plain words and, for a cockpit inspection, "Start again on this build".
fn other_build_block(
    row: &SavedInspection,
    busy: bool,
    on_restart: Option<EventHandler<StartAgain>>,
) -> Element {
    let Some(refusal) = row.other_build_refusal() else {
        return rsx! {};
    };
    rsx! {
        p { class: "onboard-gate-b scan-resume-refusal saved-inspection-other-build", "{refusal}" }
        if row.can_start_again_here() {
            StartAgainOnThisBuild {
                key: "{row.id}",
                run_id: row.id.clone(),
                limit_text: row.start_again_limit_text(),
                busy,
                on_restart,
            }
        }
    }
}

/// The `data-control` marks of "Start again on this build" and its limit field, which the click
/// tests find them by.
pub(super) mod mark {
    pub const START_AGAIN: &str = "start-again";
    pub const START_AGAIN_LIMIT: &str = "start-again-limit";
}

/// "Start again on this build" with its spend limit field (#927), filled in with the limit the
/// inspection was saved with. The click checks the field as the scan screen checks its own limit
/// ([`camerata_ui_core::scan::parse_spend_limit`]): blank is no limit; a value that is not a
/// positive dollar amount is refused under the field and nothing is sent.
#[component]
fn StartAgainOnThisBuild(
    run_id: String,
    limit_text: String,
    busy: bool,
    on_restart: Option<EventHandler<StartAgain>>,
) -> Element {
    let mut text = use_signal(|| limit_text.clone());
    let mut refusal = use_signal(|| Option::<String>::None);
    rsx! {
        div { class: "audit-model-row saved-inspection-start-again",
            label { class: "audit-model-label", "Spend limit (USD)" }
            div { class: "audit-run-control",
                input {
                    class: "scan-start-again-limit",
                    "data-control": mark::START_AGAIN_LIMIT,
                    r#type: "text",
                    placeholder: "no limit",
                    value: "{text}",
                    disabled: busy,
                    oninput: move |e| {
                        text.set(e.value());
                        refusal.set(None);
                    },
                }
            }
        }
        button {
            class: "scan-start-again",
            "data-control": mark::START_AGAIN,
            r#type: "button",
            disabled: busy,
            title: "Start this inspection again from the beginning on this build, under the spend limit above. Nothing from the earlier run is reused.",
            onclick: move |_| match camerata_ui_core::scan::parse_spend_limit(&text()) {
                Ok(max_cost_usd) => {
                    refusal.set(None);
                    if let Some(handler) = on_restart {
                        handler.call(StartAgain {
                            run_id: run_id.clone(),
                            max_cost_usd,
                        });
                    }
                }
                Err(why) => refusal.set(Some(why)),
            },
            "Start again on this build"
        }
        if let Some(why) = refusal() {
            p { class: "src-refusal scan-start-again-refusal", "{why}" }
        }
    }
}

/// "Delete source" for the saved run `run_id` no project owns (#889): the server removes the
/// Claude Code sessions the run's list names (their prompts hold the client's source), then the
/// list. `Ok` is the sentence to show; `Err` is the plain reason it could not.
pub(super) async fn delete_run_source(folder: &AppFolder, run_id: &str) -> Result<String, String> {
    let resp = sent(
        folder,
        reqwest::Client::new().post(format!(
            "{}/api/inspections/{run_id}/delete-source",
            crate::bff_base()
        )),
    )
    .await
    .map_err(|e| format!("could not reach the app's server: {e}"))?;
    let ok = resp.status().is_success();
    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    let message = body["message"].as_str().map(str::to_string);
    if ok {
        Ok(message.unwrap_or_else(|| {
            "The Claude Code session files of this run were removed from this machine.".to_string()
        }))
    } else {
        Err(message.unwrap_or_else(|| "The source code could not be removed.".to_string()))
    }
}

/// The "Delete source" action on one saved run's row: the button, a confirmation naming what goes
/// and what stays, and the result line. The words are the project action's
/// ("Delete source code", "The source code was removed from this machine."). `on_removed` is
/// called with the server's sentence once the server removed the sessions, so a list around the
/// row can read it again and keep the sentence if the row leaves it (#906, #997).
#[component]
pub(super) fn RunDeleteSource(
    run_id: String,
    #[props(default)] on_removed: Option<EventHandler<String>>,
) -> Element {
    let app_folder = use_app_folder_copy();
    let mut confirming = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let mut result = use_signal(|| Option::<Result<String, String>>::None);
    let id = run_id.clone();
    let confirm = move |_| {
        let id = id.clone();
        busy.set(true);
        spawn(async move {
            let outcome = delete_run_source(&app_folder(), &id).await;
            // A removed run's confirmation is done; a refused one can be tried again.
            let removed = outcome.as_ref().ok().cloned();
            if removed.is_some() {
                confirming.set(false);
            }
            result.set(Some(outcome));
            busy.set(false);
            if let (Some(line), Some(done)) = (removed, on_removed) {
                done.call(line);
            }
        });
    };
    let removed = matches!(result(), Some(Ok(_)));
    rsx! {
        div { class: "saved-run-delete",
            if !removed && !confirming() {
                button {
                    class: "btn-danger-outline saved-run-delete-button",
                    r#type: "button",
                    title: "Remove the Claude Code session files this run left on this machine. Their prompts hold the client's source.",
                    onclick: move |_| {
                        result.set(None);
                        confirming.set(true);
                    },
                    "Delete source"
                }
            }
            if confirming() && !removed {
                p { class: "onboard-gate-b saved-run-delete-confirm",
                    "Camerata will remove the Claude Code session files this run left on this machine. Their prompts hold the client's source. The run's findings, reports and exports stay."
                }
                button {
                    class: "btn-edit-sm",
                    r#type: "button",
                    disabled: busy(),
                    onclick: move |_| confirming.set(false),
                    "Cancel"
                }
                button {
                    class: "btn-solid-danger saved-run-delete-confirm-button",
                    r#type: "button",
                    disabled: busy(),
                    onclick: confirm,
                    if busy() { "Deleting\u{2026}" } else { "Delete source code" }
                }
            }
            match result() {
                Some(Ok(line)) => rsx! {
                    p { class: "onboard-gate-hint saved-run-delete-result", "{line}" }
                },
                Some(Err(why)) => rsx! {
                    p { class: "src-refusal saved-run-delete-refusal", "{why}" }
                },
                None => rsx! {},
            }
        }
    }
}

/// The offer: the newest unfinished inspection with "Run what remains", and the others listed.
/// Renders nothing when there is nothing to offer or list.
#[component]
pub(super) fn SavedInspectionsPanel(
    saved: Vec<SavedInspection>,
    // The inspection whose plan is shown, and the plan (fetched when "Run what remains" is asked).
    #[props(default)] plan: Option<(String, ResumePlanView)>,
    // True while a resume runs.
    #[props(default)] busy: bool,
    // Why the last resume could not start, in plain words.
    #[props(default)] error: Option<String>,
    #[props(default)] on_plan: Option<EventHandler<String>>,
    #[props(default)] on_resume: Option<EventHandler<String>>,
    // "Start again on this build", for an inspection another build started, with the limit to
    // start it under.
    #[props(default)] on_restart: Option<EventHandler<StartAgain>>,
    // What the move of saved runs out of the cache folder did (issue 342).
    #[props(default)] state_folder: StateFolder,
    // The open project, the one "Import into a project" imports into (#906). Without it no
    // import is offered.
    #[props(default)] project_id: Option<String>,
) -> Element {
    let offer = camerata_ui_core::saved_inspections::offer(saved);
    if offer.offered.is_none()
        && offer.others.is_empty()
        && offer.deletable.is_empty()
        && (offer.importable.is_empty() || project_id.is_none())
        && state_folder.is_empty()
    {
        return rsx! {};
    }
    // The plan block of the inspection `id`, shown under its "Run what remains".
    let plan_block = |id: &str| -> Element {
        match &plan {
            Some((plan_id, plan)) if plan_id == id => rsx! {
                div { class: "scan-resume-plan",
                    pre { class: "scan-resume-plan-text", "{plan.text}" }
                    if let Some(why) = plan.refusal.clone() {
                        {super::scan::refused_resume(id, &why)}
                    } else {
                        button {
                            "data-control": RESUME_CONFIRM_CONTROL,
                            class: "scan-resume-confirm",
                            r#type: "button",
                            disabled: busy,
                            onclick: {
                                let id = id.to_string();
                                move |_| {
                                    if let Some(handler) = on_resume {
                                        handler.call(id.clone());
                                    }
                                }
                            },
                            "Start: run only these parts"
                        }
                    }
                }
            },
            _ => rsx! {},
        }
    };
    rsx! {
        div { class: "saved-inspections",
            {state_folder_block(&state_folder)}
            if let Some(offered) = offer.offered.clone() {
                div { class: "onboard-gate saved-inspection-offer",
                    span { class: "onboard-gate-dot" }
                    div {
                        p { class: "onboard-gate-h", "{offered.headline()}" }
                        p { class: "onboard-gate-b", "{offered.summary()}" }
                        if let Some(line) = offered.started_on_line() {
                            p { class: "onboard-gate-hint saved-inspection-build", "{line}" }
                        }
                        if !offered.reasons.is_empty() {
                            ul { class: "saved-inspection-reasons",
                                for (i , why) in offered.reasons.iter().enumerate() {
                                    li { key: "{i}", "{why}" }
                                }
                            }
                        }
                        if offered.other_build {
                            {other_build_block(&offered, busy, on_restart)}
                        } else {
                            button {
                                "data-control": RUN_WHAT_REMAINS_CONTROL,
                                class: "scan-run-what-remains",
                                r#type: "button",
                                disabled: busy,
                                title: "Show what would run again and what it should cost. Nothing is sent until you confirm.",
                                onclick: {
                                    let id = offered.id;
                                    move |_| {
                                        if let Some(handler) = on_plan {
                                            handler.call(id.clone());
                                        }
                                    }
                                },
                                "Run what remains"
                            }
                            {plan_block(&offered.id)}
                        }
                        if let Some(why) = error {
                            p { class: "onboard-gate-b scan-resume-refusal", "{why}" }
                        }
                    }
                }
            }
            if !offer.others.is_empty() {
                div { class: "saved-inspection-others",
                    p { class: "scan-section-sub", "Other saved inspections of this project" }
                    ul { class: "saved-inspection-list",
                        for other in offer.others.iter() {
                            li { key: "{other.id}",
                                span { "{other.list_line()}" }
                                if let Some(line) = other.started_on_line() {
                                    p { class: "onboard-gate-hint saved-inspection-build", "{line}" }
                                }
                                {other_build_block(other, busy, on_restart)}
                                if other.resumable_here {
                                    button {
                                        class: "scan-run-what-remains saved-inspection-other-button",
                                        r#type: "button",
                                        disabled: busy,
                                        onclick: {
                                            let id = other.id.clone();
                                            move |_| {
                                                if let Some(handler) = on_plan {
                                                    handler.call(id.clone());
                                                }
                                            }
                                        },
                                        "Run what remains"
                                    }
                                }
                                if let Some(where_) = other.resume_elsewhere() {
                                    p { class: "onboard-gate-hint", "{where_}" }
                                }
                                {plan_block(&other.id)}
                            }
                        }
                    }
                }
            }
            if !offer.deletable.is_empty() {
                div { class: "saved-inspection-sessions",
                    p { class: "scan-section-sub", "Saved runs with Claude Code session files" }
                    ul { class: "saved-inspection-list",
                        for run in offer.deletable.iter() {
                            li { key: "{run.id}",
                                span { "{run.list_line()}" }
                                RunDeleteSource { run_id: run.id.clone() }
                                if run.can_import && project_id.is_some() {
                                    super::outside_runs::RunImport {
                                        run_id: run.id.clone(),
                                        project: project_id.clone(),
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !offer.importable.is_empty() && project_id.is_some() {
                div { class: "saved-inspection-imports",
                    p { class: "scan-section-sub", "{Offer::IMPORT_HEADING}" }
                    ul { class: "saved-inspection-list",
                        for run in offer.importable.iter() {
                            li { key: "{run.id}", class: "saved-inspection-import-row",
                                span { "{run.list_line()}" }
                                super::outside_runs::RunImport {
                                    run_id: run.id.clone(),
                                    project: project_id.clone(),
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// #892: the resume refusal of #576 on the real panel, from a run the server's own code seeded.
#[cfg(test)]
mod resume_refusal_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use camerata_ui_core::saved_inspections::SavedStatus;

    fn row(id: &str, started: &str, status: SavedStatus) -> SavedInspection {
        SavedInspection {
            id: id.to_string(),
            started: started.to_string(),
            repos: vec!["acme/one".to_string()],
            status,
            origin: "cockpit".to_string(),
            remaining_parts: 4,
            estimate_usd: 0.25,
            estimate_kind: camerata_ui_core::saved_inspections::EstimateKind::Known,
            resumable_here: matches!(status, SavedStatus::Interrupted | SavedStatus::Incomplete),
            reasons: Vec::new(),
            started_on_build: Some("aaaaaaaaaaaa".to_string()),
            built_from: None,
            other_build: false,
            build_refusal: None,
            can_delete_source: false,
            can_import: false,
            spend_limit_usd: None,
        }
    }

    const KEPT_FOLDER: &str = "/Users/auditor/camerata-scan-acme";
    const OTHER_BUILD_REFUSAL: &str = "This inspection was started on build 1a2b3c4d5e6f and \
        cannot be continued on this build (aaaaaaaaaaaa). The build that starts an inspection \
        must finish it. Open build 1a2b3c4d5e6f from the folder \
        /Users/auditor/camerata-scan-acme to run what remains, or start the inspection again on \
        this build.";

    /// A cockpit inspection started on another build, as `GET /api/inspections` lists it.
    fn other_build_json() -> serde_json::Value {
        serde_json::json!({
            "id": "r1", "started": "2026-10-29T10:00:00Z", "repos": ["acme/one"],
            "status": "interrupted", "origin": "cockpit", "remaining_parts": 6,
            "estimate_usd": 0.4, "resumable_here": false, "reasons": [],
            "started_on_build": "1a2b3c4d5e6f", "built_from": KEPT_FOLDER,
            "other_build": true, "build_refusal": OTHER_BUILD_REFUSAL
        })
    }

    fn other_build_row() -> SavedInspection {
        serde_json::from_value(other_build_json()).unwrap()
    }

    fn render(saved: Vec<SavedInspection>, plan: Option<(String, ResumePlanView)>) -> String {
        #[derive(Clone, PartialEq, Props)]
        struct Harness {
            saved: Vec<SavedInspection>,
            plan: Option<(String, ResumePlanView)>,
        }
        fn app(h: Harness) -> Element {
            rsx! {
                SavedInspectionsPanel { saved: h.saved, plan: h.plan }
            }
        }
        let mut vdom = VirtualDom::new_with_props(app, Harness { saved, plan });
        vdom.rebuild_in_place();
        dioxus_ssr::render(&vdom)
    }

    /// Key test (a), the scan-screen half: a killed cockpit scan shows as interrupted with the
    /// button.
    #[test]
    fn an_interrupted_inspection_is_offered_with_run_what_remains() {
        let html = render(
            vec![row("r1", "2026-10-29T10:00:00Z", SavedStatus::Interrupted)],
            None,
        );
        assert!(html.contains("This inspection was interrupted"), "{html}");
        assert!(html.contains("Run what remains"), "{html}");
        assert!(html.contains("4 parts remain"), "{html}");
        assert!(html.contains("$0.25"), "{html}");
        assert!(!html.contains("did not finish"), "{html}");
    }

    #[test]
    fn an_incomplete_inspection_says_it_did_not_finish() {
        let html = render(
            vec![row("r1", "2026-10-29T10:00:00Z", SavedStatus::Incomplete)],
            None,
        );
        assert!(html.contains("This inspection did not finish"), "{html}");
        assert!(html.contains("Run what remains"), "{html}");
    }

    /// #1124, the twin: a remaining cost that really is zero still reads as $0.00.
    #[test]
    fn a_real_zero_remaining_cost_still_reads_as_zero_dollars() {
        let zero: SavedInspection = serde_json::from_value(serde_json::json!({
            "id": "r1", "started": "2026-10-29T10:00:00Z", "repos": ["acme/one"],
            "status": "interrupted", "origin": "cockpit", "remaining_parts": 2,
            "estimate_usd": 0.0, "estimate_kind": "known", "resumable_here": true,
            "reasons": []
        }))
        .unwrap();
        let html = render(vec![zero], None);
        assert!(html.contains("should cost about $0.00 more"), "{html}");
        assert!(!html.contains("not known"), "{html}");
    }

    #[test]
    fn several_saved_inspections_offer_the_newest_and_list_the_others() {
        let html = render(
            vec![
                row("old", "2026-10-27T10:00:00Z", SavedStatus::Incomplete),
                row("new", "2026-10-29T10:00:00Z", SavedStatus::Interrupted),
                row("done", "2026-10-28T10:00:00Z", SavedStatus::Complete),
            ],
            None,
        );
        assert!(html.contains("This inspection was interrupted"), "{html}");
        assert!(
            html.contains("Other saved inspections of this project"),
            "{html}"
        );
        assert!(
            html.contains("2026-10-27T10:00:00Z on acme/one: did not finish"),
            "{html}"
        );
        assert!(
            !html.contains("2026-10-28T10:00:00Z"),
            "a complete inspection is not listed: {html}"
        );
        // One main button for the offered one, one small one for the listed one.
        assert_eq!(html.matches("Run what remains").count(), 2, "{html}");
    }

    /// Key test (b), the screen half: a running inspection is shown as running and has no button.
    #[test]
    fn a_running_inspection_is_never_offered_for_resuming() {
        let html = render(
            vec![row("live", "2026-10-29T10:00:00Z", SavedStatus::Live)],
            None,
        );
        assert!(html.contains("running now"), "{html}");
        assert!(!html.contains("Run what remains"), "{html}");
        assert!(!html.contains("This inspection was interrupted"), "{html}");
    }

    #[test]
    fn nothing_saved_renders_nothing() {
        assert_eq!(render(Vec::new(), None).trim(), "");
        let html = render(
            vec![row("done", "2026-10-29T10:00:00Z", SavedStatus::Complete)],
            None,
        );
        assert_eq!(html.trim(), "");
    }

    /// Issue 342 (PO ruling 2026-12-01): a saved run in both folders is shown as needing
    /// attention with both locations, and how many runs moved is one line, even when no
    /// inspection of the open project is unfinished.
    #[test]
    fn a_run_in_both_folders_is_shown_with_both_locations_and_the_move_is_one_line() {
        use camerata_ui_core::saved_inspections::RunInBoth;
        fn app() -> Element {
            rsx! {
                SavedInspectionsPanel {
                    saved: Vec::new(),
                    state_folder: StateFolder {
                        runs_moved: 4,
                        runs_in_both: vec![RunInBoth {
                            run_id: "r-1".to_string(),
                            locations: vec![
                                "/Users/auditor/data/camerata/runs/r-1".to_string(),
                                "/Users/auditor/cache/camerata/runs/r-1".to_string(),
                            ],
                        }],
                    },
                }
            }
        }
        let mut vdom = VirtualDom::new(app);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("Saved runs that need attention"), "{html}");
        assert!(
            html.contains(
                "r-1 is in /Users/auditor/data/camerata/runs/r-1 and in \
                 /Users/auditor/cache/camerata/runs/r-1"
            ),
            "{html}"
        );
        assert!(
            html.contains(
                "4 saved runs were moved from the cache folder to the app data folder this week."
            ),
            "{html}"
        );
    }

    #[test]
    fn the_plan_and_its_estimate_show_under_the_offer_and_a_refusal_has_no_start_button() {
        let saved = vec![row("r1", "2026-10-29T10:00:00Z", SavedStatus::Interrupted)];
        let html = render(
            saved.clone(),
            Some((
                "r1".to_string(),
                ResumePlanView {
                    text: "Resume: what remains\n  - calibration (was running)\n".to_string(),
                    refusal: None,
                    ..ResumePlanView::default()
                },
            )),
        );
        assert!(html.contains("what remains"), "{html}");
        assert!(html.contains("scan-resume-confirm"), "{html}");
        let html = render(
            saved,
            Some((
                "r1".to_string(),
                ResumePlanView {
                    text: "Resume: what remains\n".to_string(),
                    refusal: Some("the repo moved on".to_string()),
                    ..ResumePlanView::default()
                },
            )),
        );
        assert!(
            html.contains("Cannot resume now: the repo moved on"),
            "{html}"
        );
        assert!(!html.contains("scan-resume-confirm"), "{html}");
    }

    #[test]
    fn a_command_line_inspection_is_listed_with_where_to_resume_it() {
        let mut cli = row("cli-1", "2026-10-29T10:00:00Z", SavedStatus::Interrupted);
        cli.origin = "cli".to_string();
        cli.resumable_here = false;
        let html = render(vec![cli], None);
        assert!(html.contains("camerata inspect --resume cli-1"), "{html}");
        assert!(!html.contains("Run what remains"), "{html}");
    }

    #[test]
    fn every_unfinished_row_says_which_build_started_it() {
        let html = render(
            vec![
                row("new", "2026-10-29T10:00:00Z", SavedStatus::Interrupted),
                row("old", "2026-10-27T10:00:00Z", SavedStatus::Incomplete),
            ],
            None,
        );
        assert_eq!(
            html.matches("Started on build aaaaaaaaaaaa").count(),
            2,
            "the offer and the listed row: {html}"
        );
    }

    /// An inspection another build started shows the refusal (naming the kept folder) in place of
    /// "Run what remains", with "Start again on this build".
    #[test]
    fn an_inspection_another_build_started_shows_the_refusal_and_start_again() {
        let html = render(vec![other_build_row()], None);
        assert!(html.contains("Started on build 1a2b3c4d5e6f"), "{html}");
        assert!(html.contains("must finish it"), "{html}");
        assert!(html.contains(KEPT_FOLDER), "{html}");
        assert!(html.contains("Start again on this build"), "{html}");
        assert!(!html.contains("Run what remains"), "{html}");
        assert!(!html.contains("not sent again"), "{html}");
        assert!(!html.contains("camerata inspect --resume"), "{html}");
    }

    thread_local! {
        static PANEL_ROWS: std::cell::RefCell<Vec<SavedInspection>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    /// The real panel, its "Start again on this build" wired to the same request the scan screen
    /// sends ([`start_again_on_this_build`]).
    fn panel_with_start_again() -> Element {
        let saved = PANEL_ROWS.with(|r| r.borrow().clone());
        rsx! {
            SavedInspectionsPanel {
                saved,
                on_plan: EventHandler::new(|id: String| {
                    spawn(async move {
                        let _ = super::super::scan::resume_plan(&id).await;
                    });
                }),
                on_resume: EventHandler::new(|id: String| {
                    spawn(async move {
                        let _ = super::super::scan::resume_start(&AppFolder::default(), &id).await;
                    });
                }),
                on_restart: EventHandler::new(|again: StartAgain| {
                    spawn(async move {
                        let _ = start_again_on_this_build(&AppFolder::default(), &again.run_id, again.max_cost_usd).await;
                    });
                }),
            }
        }
    }

    /// A real click on "Start again on this build" asks the server to start the inspection again
    /// (`POST /api/inspections/r1/restart`) and asks for no plan and no resume.
    #[tokio::test(flavor = "current_thread")]
    #[serial_test::serial(process_env)]
    async fn clicking_start_again_on_this_build_starts_the_inspection_again() {
        use dioxus::dioxus_core::{ElementId, Mutation};
        use std::any::Any;
        use std::rc::Rc;
        use std::time::Duration;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/inspections/r1/restart"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"job_id": "j2"})),
            )
            .expect(1)
            .mount(&server)
            .await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));

        PANEL_ROWS.with(|r| *r.borrow_mut() = vec![other_build_row()]);
        let mut vdom = VirtualDom::new(panel_with_start_again);
        let edits = vdom.rebuild_to_vec();
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("must finish it"), "{html}");
        assert!(!html.contains("Run what remains"), "{html}");
        let clicks: Vec<ElementId> = edits
            .edits
            .iter()
            .filter_map(|e| match e {
                Mutation::NewEventListener { name, id } if name == "click" => Some(*id),
                _ => None,
            })
            .collect();
        assert_eq!(clicks.len(), 1, "only Start again is clickable: {html}");
        let data: Box<dyn Any> = Box::new(dioxus::html::SerializedMouseData::default());
        let platform: Rc<dyn Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
        vdom.runtime().handle_event(
            "click",
            dioxus::dioxus_core::Event::new(platform, true),
            clicks[0],
        );
        let until = tokio::time::Instant::now() + Duration::from_millis(500);
        while tokio::time::Instant::now() < until {
            let _ = tokio::time::timeout(Duration::from_millis(10), vdom.wait_for_work()).await;
            let _ = vdom.render_immediate_to_vec();
        }
        let requests = server.received_requests().await.unwrap_or_default();
        let mut paths: Vec<String> = requests.iter().map(|r| r.url.path().to_string()).collect();
        paths.retain(|path| path != "/api/health"); // Where the window learns its folder.
        assert_eq!(paths, vec!["/api/inspections/r1/restart".to_string()]);
    }

    /// A saved command line run no project owns, with Claude Code session files to delete.
    fn run_with_sessions() -> SavedInspection {
        SavedInspection {
            can_delete_source: true,
            origin: "cli".to_string(),
            ..row("r9", "2026-12-01T10:00:00Z", SavedStatus::Complete)
        }
    }

    /// #889: a run with session files to delete is listed with "Delete source" even when it is
    /// complete (a complete run is otherwise never listed); a run without them shows nothing.
    #[test]
    fn a_run_with_sessions_is_listed_with_delete_source_and_one_without_is_not() {
        let html = render(vec![run_with_sessions()], None);
        assert!(
            html.contains("Saved runs with Claude Code session files"),
            "{html}"
        );
        assert!(
            html.contains("2026-12-01T10:00:00Z on acme/one: complete"),
            "{html}"
        );
        assert!(html.contains(">Delete source<"), "{html}");
        assert!(
            !html.contains("Delete source code"),
            "the confirmation is not shown until the first click: {html}"
        );
        let plain = render(
            vec![row("r8", "2026-12-01T10:00:00Z", SavedStatus::Complete)],
            None,
        );
        assert!(!plain.contains("Delete source"), "{plain}");
    }

    /// Pump the virtual DOM for `ms` and return the click listeners its edits created.
    async fn click_listeners_after(
        vdom: &mut VirtualDom,
        ms: u64,
    ) -> Vec<dioxus::dioxus_core::ElementId> {
        use dioxus::dioxus_core::Mutation;
        let mut found = Vec::new();
        let until = tokio::time::Instant::now() + std::time::Duration::from_millis(ms);
        while tokio::time::Instant::now() < until {
            let _ =
                tokio::time::timeout(std::time::Duration::from_millis(10), vdom.wait_for_work())
                    .await;
            for edit in vdom.render_immediate_to_vec().edits {
                if let Mutation::NewEventListener { name, id } = edit {
                    if name == "click" {
                        found.push(id);
                    }
                }
            }
        }
        found
    }

    fn click(vdom: &mut VirtualDom, id: dioxus::dioxus_core::ElementId) {
        use std::any::Any;
        use std::rc::Rc;
        let data: Box<dyn Any> = Box::new(dioxus::html::SerializedMouseData::default());
        let platform: Rc<dyn Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
        vdom.runtime()
            .handle_event("click", dioxus::dioxus_core::Event::new(platform, true), id);
    }

    thread_local! {
        static DELETE_ROW: std::cell::RefCell<Vec<SavedInspection>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    fn panel_with_delete_row() -> Element {
        let saved = DELETE_ROW.with(|r| r.borrow().clone());
        rsx! {
            SavedInspectionsPanel { saved }
        }
    }

    /// The real row, clicked the way a person does: "Delete source" asks, "Delete source code"
    /// sends `POST /api/inspections/r9/delete-source`, and the result line shows the server's
    /// sentence. Asking sends nothing.
    #[tokio::test(flavor = "current_thread")]
    #[serial_test::serial(process_env)]
    async fn clicking_delete_source_asks_then_sends_the_delete_and_shows_the_result() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        let said = "The Claude Code session files of run r9 were removed from this machine. Its \
                    findings, reports and any checkout stay.";
        Mock::given(method("POST"))
            .and(path("/api/inspections/r9/delete-source"))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                serde_json::json!({ "ok": true, "code": "deleted", "message": said }),
            ))
            .expect(1)
            .mount(&server)
            .await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));

        DELETE_ROW.with(|r| *r.borrow_mut() = vec![run_with_sessions()]);
        let mut vdom = VirtualDom::new(panel_with_delete_row);
        let first: Vec<_> = vdom
            .rebuild_to_vec()
            .edits
            .into_iter()
            .filter_map(|e| match e {
                dioxus::dioxus_core::Mutation::NewEventListener { name, id } if name == "click" => {
                    Some(id)
                }
                _ => None,
            })
            .collect();
        assert_eq!(first.len(), 1, "only Delete source is clickable");

        click(&mut vdom, first[0]);
        let confirm = click_listeners_after(&mut vdom, 200).await;
        let html = dioxus_ssr::render(&vdom);
        assert!(
            html.contains("Camerata will remove the Claude Code session files this run left"),
            "{html}"
        );
        assert!(html.contains("Delete source code"), "{html}");
        assert!(
            server
                .received_requests()
                .await
                .unwrap_or_default()
                .is_empty(),
            "asking sends nothing"
        );
        // Cancel, then Delete source code.
        assert_eq!(confirm.len(), 2, "{html}");
        click(&mut vdom, confirm[1]);
        let _ = click_listeners_after(&mut vdom, 500).await;
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains(said), "{html}");
        assert!(
            !html.contains(">Delete source<") && !html.contains("Delete source code"),
            "the action is gone once the sessions are: {html}"
        );
    }

    /// A refusal is shown in plain words and the action stays, so it can be tried again.
    #[tokio::test(flavor = "current_thread")]
    #[serial_test::serial(process_env)]
    async fn a_refused_delete_shows_the_reason_and_keeps_the_action() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/inspections/r9/delete-source"))
            .respond_with(ResponseTemplate::new(409).set_body_json(serde_json::json!({
                "ok": false, "code": "run_imported",
                "message": "Run r9 was imported into a project. Delete the source from that project instead."
            })))
            .mount(&server)
            .await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        DELETE_ROW.with(|r| *r.borrow_mut() = vec![run_with_sessions()]);
        let mut vdom = VirtualDom::new(panel_with_delete_row);
        let first = vdom
            .rebuild_to_vec()
            .edits
            .into_iter()
            .find_map(|e| match e {
                dioxus::dioxus_core::Mutation::NewEventListener { name, id } if name == "click" => {
                    Some(id)
                }
                _ => None,
            });
        click(&mut vdom, first.expect("the button"));
        let confirm = click_listeners_after(&mut vdom, 200).await;
        click(&mut vdom, confirm[1]);
        let _ = click_listeners_after(&mut vdom, 500).await;
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("was imported into a project"), "{html}");
        assert!(!html.contains("were removed from this machine"), "{html}");
        assert!(
            html.contains("Delete source code"),
            "the confirmation stays: {html}"
        );
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn the_list_is_fetched_from_the_inspections_endpoint() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/inspections"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "project_id": "p1",
                "inspections": [{
                    "id": "r1", "started": "2026-10-29T10:00:00Z", "repos": ["acme/one"],
                    "status": "interrupted", "origin": "cockpit", "remaining_parts": 2,
                    "estimate_usd": 0.1, "resumable_here": true, "reasons": []
                }]
            })))
            .expect(1)
            .mount(&server)
            .await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let listed = fetch_saved_inspections().await.inspections;
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].status, SavedStatus::Interrupted);
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn an_unreachable_server_lists_nothing() {
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", "http://127.0.0.1:9");
        let listed = fetch_saved_inspections().await;
        assert!(listed.inspections.is_empty() && listed.state_folder.is_empty());
    }

    #[tokio::test]
    async fn waiting_for_a_job_ends_when_it_is_done_failed_or_gone() {
        use std::cell::Cell;
        let asks = Cell::new(0u32);
        wait_until_job_ends(
            || {
                asks.set(asks.get() + 1);
                let n = asks.get();
                async move { Some(if n < 3 { "running" } else { "done" }.to_string()) }
            },
            || async {},
        )
        .await;
        assert_eq!(asks.get(), 3, "kept asking while it ran");

        let asks = Cell::new(0u32);
        wait_until_job_ends(
            || {
                asks.set(asks.get() + 1);
                async { None }
            },
            || async {},
        )
        .await;
        assert_eq!(
            asks.get(),
            3,
            "gave up after three misses (the server restarted)"
        );
    }

    /// The scan screen itself, on open: the interrupted inspection of the open project is offered
    /// with "Run what remains" before anything else, and once a scan has run the offer gives way
    /// to its results.
    mod on_the_scan_screen {
        use super::super::super::scan::{AuditJobs, OnboardView, ScanReportView};
        use super::*;
        use std::time::Duration;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        fn screen_without_a_scan() -> Element {
            use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
            use_context_provider(AuditJobs::default);
            use_context_provider(crate::loading::LoadingCount::default);
            use_context_provider(|| Signal::new(crate::cockpit::CockpitView::Onboard));
            use_context_provider(|| Signal::new(None::<ScanReportView>));
            rsx! { OnboardView { connection: None } }
        }

        async fn pump(vdom: &mut VirtualDom, ms: u64) {
            let until = tokio::time::Instant::now() + Duration::from_millis(ms);
            while tokio::time::Instant::now() < until {
                let _ = tokio::time::timeout(Duration::from_millis(10), vdom.wait_for_work()).await;
                let _ = vdom.render_immediate_to_vec();
            }
        }

        #[tokio::test(flavor = "current_thread")]
        #[serial_test::serial(process_env)]
        async fn an_interrupted_inspection_is_offered_when_the_screen_opens() {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/api/inspections"))
                .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "project_id": "p1",
                    "inspections": [{
                        "id": "r1", "started": "2026-10-29T10:00:00Z", "repos": ["acme/one"],
                        "status": "interrupted", "origin": "cockpit", "remaining_parts": 6,
                        "estimate_usd": 0.4, "resumable_here": true, "reasons": []
                    }]
                })))
                .mount(&server)
                .await;
            let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
            let mut vdom = VirtualDom::new(screen_without_a_scan);
            vdom.rebuild_in_place();
            pump(&mut vdom, 700).await;
            let html = dioxus_ssr::render(&vdom);
            assert!(html.contains("This inspection was interrupted"), "{html}");
            assert!(html.contains("Run what remains"), "{html}");
            assert!(html.contains("6 parts remain"), "{html}");
        }

        /// The scan screen itself, for an inspection another build started: the refusal and
        /// "Start again on this build", never "Run what remains".
        #[tokio::test(flavor = "current_thread")]
        #[serial_test::serial(process_env)]
        async fn an_inspection_another_build_started_is_offered_to_start_again_on_the_screen() {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/api/inspections"))
                .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "project_id": "p1",
                    "inspections": [other_build_json()]
                })))
                .mount(&server)
                .await;
            let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
            let mut vdom = VirtualDom::new(screen_without_a_scan);
            vdom.rebuild_in_place();
            pump(&mut vdom, 700).await;
            let html = dioxus_ssr::render(&vdom);
            assert!(html.contains("This inspection was interrupted"), "{html}");
            assert!(html.contains("Started on build 1a2b3c4d5e6f"), "{html}");
            assert!(html.contains("must finish it"), "{html}");
            assert!(html.contains("Start again on this build"), "{html}");
            assert!(!html.contains("Run what remains"), "{html}");
        }
    }
}

#[cfg(test)]
mod restart_limit_tests;
