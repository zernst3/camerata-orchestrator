//! The running inspections that no results on the Inspection screen follow: the results are fetched
//! or failed to, the other path is open, or the inspection is another project's. A run costs money
//! all the same, so what it does and **Stop inspection** are always there.

use super::*;
use crate::cockpit::long_text::RuleWords;

/// The states a job does not leave again.
const ENDED: [&str; 3] = ["done", "failed", "cancelled"];

/// What inspection `job` does, with **Stop inspection**. Nothing once it is over, which `on_over`
/// hears: the results of its project take its report. `elsewhere`: the project is not the open one.
#[component]
pub(in crate::cockpit) fn RunningInspection(
    job: AuditJob,
    elsewhere: bool,
    on_over: EventHandler<AuditJob>,
) -> Element {
    let mut progress = use_signal(String::new);
    let mut over = use_signal(|| false);
    let followed = job.clone();
    use_future(move || {
        let job = followed.clone();
        async move {
            // The Bombe runs while an inspection does.
            let _guard = crate::loading::LoadingGuard::new();
            let mut misses = 0;
            loop {
                match job.poll().await {
                    PollAnswer::Status(js) if !ENDED.contains(&js.job.status.as_str()) => {
                        misses = 0;
                        let (job, cause) = (js.job, NotRunCause::Unknown);
                        let found = job.findings.len();
                        let checks = local_checks_running(Some(&job.deterministic));
                        let label = job_progress_label_for(
                            job.done,
                            job.total,
                            found,
                            job.not_run,
                            cause,
                            checks,
                        );
                        progress.set(label);
                    }
                    PollAnswer::NoAnswer => {
                        misses += 1;
                        if misses == LOST_AFTER {
                            progress.set(LOST_CONTACT_MESSAGE.to_string());
                        }
                    }
                    PollAnswer::Status(_) | PollAnswer::Unknown => break,
                }
                tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
            }
            over.set(true);
            on_over.call(job);
        }
    });
    let of_project = job.project.clone();
    // Which project is open may be known only later: ask again then.
    let its_name = use_resource(use_reactive!(|elsewhere| {
        let project = of_project.clone();
        async move {
            let projects = if elsewhere {
                fetch_projects().await
            } else {
                None
            };
            let named = projects?.into_iter().find(|p| p.id == project)?;
            Some(named.name)
        }
    }));
    if over() {
        return rsx! {};
    }
    let label = if elsewhere {
        let name = its_name.read().clone().flatten();
        let name = name.unwrap_or_else(|| "another project".to_string());
        format!("Camerata is inspecting the code of {name}. The result will be in that project.")
    } else {
        "Camerata is inspecting your code\u{2026}".to_string()
    };
    rsx! {
        div { class: "audit-thinking",
            span { class: "audit-thinking-label", "{label}" }
            StopInspection { job }
        }
        p { class: "job-progress-label", "{progress}" }
    }
}

/// What shows while the start of an inspection waits for its answer. There is no job to stop yet.
#[component]
pub(in crate::cockpit) fn StartingInspection() -> Element {
    rsx! {
        div { class: "audit-thinking",
            span { class: "audit-thinking-label", "Camerata is starting the inspection\u{2026}" }
        }
    }
}

/// The part of the page that says what the inspection does. The run chip leads here and gives it the
/// keyboard. `last`: no other such place takes over from this one once the results are read.
#[component]
pub(in crate::cockpit) fn RunStatusPlace(last: bool, children: Element) -> Element {
    use crate::cockpit::top_bar::{JustOpened, Opened};
    let opened = try_use_context::<JustOpened>();
    use_effect(move || {
        if let Some(mut opened) = opened.filter(|o| *o.0.read() == Opened::AtStatus) {
            if last {
                opened.0.set(Opened::Seen);
            }
            crate::cockpit::viewer::focus_element(RUN_STATUS);
        }
    });
    rsx! {
        div {
            id: RUN_STATUS,
            class: "run-status-place",
            role: "group",
            tabindex: "-1",
            "aria-label": "Status of the inspection",
            {children}
        }
    }
}

/// The name of the Status overlay to come (`InspectionOverlay::Status`), which takes this place.
pub(in crate::cockpit) const RUN_STATUS: &str = "run-status";

/// **Stop inspection** for `job`, and beside it why the last press did not stop it.
#[component]
pub(super) fn StopInspection(job: AuditJob, #[props(default)] stalled: bool) -> Element {
    let mut failed = use_signal(|| Option::<String>::None);
    rsx! {
        button {
            class: if stalled { "btn-stop btn-stop-stall" } else { "btn-stop" },
            "data-control": CTRL_STOP,
            onclick: move |_| {
                let job = job.clone();
                failed.set(None);
                spawn(async move { failed.set(job.stop().await.err()) });
            },
            "\u{25a0} Stop inspection"
        }
        if let Some(why) = failed() {
            span { class: "batch-error", role: "alert", "The inspection was not stopped: " RuleWords { text: why } }
        }
    }
}

/// The `data-control` mark of **Stop inspection**.
pub(super) const CTRL_STOP: &str = "stop-inspection";
