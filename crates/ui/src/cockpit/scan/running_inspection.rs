//! The running inspection on the Inspection screen while its results are not: they are fetched or
//! failed to, or the other path is open. The run costs money all the same, so what it does and
//! **Stop inspection** are always there.

use super::*;

/// The states a job does not leave again.
const ENDED: [&str; 3] = ["done", "failed", "cancelled"];

/// What inspection `job` does, with **Stop inspection**. Nothing once it is over: whoever shows the
/// results follows the job to its end and takes its report.
#[component]
pub(super) fn RunningInspection(job: String) -> Element {
    let mut progress = use_signal(String::new);
    let mut over = use_signal(|| false);
    let followed = job.clone();
    use_future(move || {
        let job = followed.clone();
        async move {
            let mut misses = 0;
            loop {
                match audit_job_poll_answer(&job).await {
                    PollAnswer::Status(js) if !ENDED.contains(&js.job.status.as_str()) => {
                        misses = 0;
                        let (job, cause) = (js.job, NotRunCause::Unknown);
                        let found = job.findings.len();
                        let label =
                            job_progress_label_for(job.done, job.total, found, job.not_run, cause);
                        progress.set(label);
                    }
                    PollAnswer::NoAnswer => {
                        misses += 1;
                        if misses == LOST_AFTER {
                            progress.set(LOST_CONTACT_MESSAGE.to_string());
                        }
                    }
                    PollAnswer::Status(_) | PollAnswer::Unknown => break over.set(true),
                }
                tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
            }
        }
    });
    if over() {
        return rsx! {};
    }
    rsx! {
        div { class: "audit-thinking",
            span { class: "audit-thinking-label", "Camerata is inspecting your code\u{2026}" }
            StopInspection { job }
        }
        p { class: "job-progress-label", "{progress}" }
    }
}

/// **Stop inspection** for `job`.
#[component]
pub(super) fn StopInspection(job: String, #[props(default)] stalled: bool) -> Element {
    rsx! {
        button {
            class: if stalled { "btn-stop btn-stop-stall" } else { "btn-stop" },
            "data-control": CTRL_STOP,
            onclick: move |_| {
                let job = job.clone();
                spawn(async move {
                    cancel_audit_job(&job).await;
                });
            },
            "\u{25a0} Stop inspection"
        }
    }
}

/// The `data-control` mark of **Stop inspection**.
pub(super) const CTRL_STOP: &str = "stop-inspection";
