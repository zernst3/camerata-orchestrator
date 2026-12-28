//! The run chip (#1514, navigation plan C4): what an inspection does, on every screen of its
//! project and on Projects, so a run that waits at its spend limit is never out of sight. The
//! words are `camerata_ui_core::inspection_strip::session_chip`.
//!
//! The chip reads what the window keeps of the run ([`RunSession`]). An inspection that no results
//! follow yet (one the project's card started, say) it asks for itself, and only reads: the job and
//! its report stay for the results of its project.

use std::time::Duration;

use camerata_ui_core::app_nav::ProjectId;
use camerata_ui_core::inspection_strip::{session_chip, Session};
use dioxus::prelude::*;

use super::bff::{fetch_projects, set_active_project};
use super::scan::{
    AuditJob, AuditJobs, JobStateView, PollAnswer, RunSession, RunSessions, LOST_AFTER,
};
use super::top_bar::{JustOpened, OpenAt, Opened};
use super::{CockpitScreen, CockpitView};
use camerata_ui::app_folder::use_app_folder;

pub(super) const RUN_CHIP: &str = "run-status-chip";

/// What the server says of a job that no results follow.
fn told(job: JobStateView) -> Session {
    let failed = job.status == "failed";
    Session {
        running: !failed && !matches!(job.status.as_str(), "done" | "cancelled"),
        parts: Some((job.done, job.total)),
        checkpoint: job.cost_checkpoint,
        failed: failed.then(|| job.message.unwrap_or_default()),
        ..Session::default()
    }
}

/// Ask for `job` until it has ended.
async fn read_on(job: AuditJob, mut seen: Signal<Option<Session>>) {
    let mut misses = 0;
    loop {
        match job.poll().await {
            PollAnswer::Status(answer) => {
                misses = 0;
                let now = told(answer.job);
                let ended = !now.running;
                seen.set(Some(now));
                if ended {
                    return;
                }
            }
            PollAnswer::Unknown => return seen.set(None),
            PollAnswer::NoAnswer => {
                misses += 1;
                if misses == LOST_AFTER {
                    let gone_quiet = Session {
                        running: true,
                        out_of_reach: true,
                        ..Session::default()
                    };
                    seen.set(Some(gone_quiet));
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(1500)).await;
    }
}

/// The chip of `project`, when there is something to say. `name` goes before it where the project
/// is not the open one. It is made for one project: draw it in a list, with the project as its key.
#[component]
pub(super) fn RunChip(
    project: String,
    #[props(default)] name: Option<String>,
    on_press: EventHandler<()>,
) -> Element {
    let jobs = try_use_context::<AuditJobs>();
    let run: Option<RunSession> = use_hook(|| {
        let all = try_consume_context::<RunSessions>()?;
        (!project.is_empty()).then(|| all.of(&ProjectId::new(&project)))
    });
    let of = project.clone();
    let alone = use_memo(move || {
        let job = jobs?.of(Some(&of))?;
        let followed = run.is_some_and(|run| run.following.read().is_some());
        (!followed).then_some(job)
    });
    let mut seen = use_signal(|| Option::<Session>::None);
    use_resource(move || {
        let job = alone();
        async move {
            seen.set(None);
            if let Some(job) = job {
                read_on(job, seen).await;
            }
        }
    });
    let starting = jobs.is_some_and(|jobs| jobs.is_starting(Some(&project)));
    let kept = run.map(|run| run.session(starting)).unwrap_or_default();
    let session = match seen() {
        Some(seen) if !kept.starting && !kept.running => seen,
        _ => kept,
    };
    let text = session_chip(&session).filter(|_| !project.is_empty());
    let says = text.clone().map(|text| match &name {
        Some(name) => format!("{name}: {text}"),
        None => text,
    });
    let needs_you = !session.running && !session.starting;
    // The live region is there before its first words, or they would not be read out.
    rsx! {
        div { class: "run-chip-place", role: "status",
            if let Some(says) = says {
                button {
                    class: if needs_you { "run-chip run-chip-waits" } else { "run-chip" },
                    "data-control": RUN_CHIP,
                    "data-project": "{project}",
                    title: "{says}. Open the inspection",
                    onclick: move |_| on_press.call(()),
                    "{says}"
                }
            }
        }
    }
}

/// On Projects: the chip of every project of this window that has a run. A press opens the project
/// at what its inspection does.
#[component]
pub(super) fn RunChips() -> Element {
    let mut screen = use_context::<Signal<CockpitScreen>>();
    let (at, opened) = (try_use_context::<OpenAt>(), try_use_context::<JustOpened>());
    let toasts = try_use_context::<Signal<Vec<crate::toast::Toast>>>();
    let folder = use_app_folder();
    let known = use_hook(try_consume_context::<RunSessions>);
    let jobs = try_use_context::<AuditJobs>();
    let projects: Vec<String> = {
        let kept = known.iter().flat_map(RunSessions::projects);
        let mut all: Vec<String> = kept.map(|id| id.as_str().to_string()).collect();
        all.extend(jobs.iter().flat_map(AuditJobs::projects));
        all.retain(|id| !id.is_empty());
        all.sort();
        all.dedup();
        all
    };
    let any = !projects.is_empty();
    let names = use_resource(use_reactive!(|any| async move {
        if any {
            fetch_projects().await.unwrap_or_default()
        } else {
            Vec::new()
        }
    }));
    let open = move |id: String| {
        let folder = folder.clone();
        spawn(async move {
            if !set_active_project(&folder, &id).await {
                if let Some(toasts) = toasts {
                    let why = "Could not open the project.";
                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, why);
                }
                return;
            }
            if let Some((mut at, mut opened)) = at.zip(opened) {
                at.0.set(Some(CockpitView::Onboard));
                opened.0.set(Opened::AtStatus);
            }
            screen.set(CockpitScreen::InProject);
        });
    };
    // A project that is gone from the list has no run to go to.
    let named = names.read().clone().unwrap_or_default();
    let shown = named.into_iter().filter(|p| projects.contains(&p.id));
    rsx! {
        for project in shown {
            RunChip {
                key: "{project.id}",
                name: project.name.clone(),
                on_press: {
                    let (open, id) = (open.clone(), project.id.clone());
                    move |()| open(id.clone())
                },
                project: project.id.clone(),
            }
        }
    }
}
