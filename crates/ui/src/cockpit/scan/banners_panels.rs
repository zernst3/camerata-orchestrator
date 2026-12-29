//! The scan banners and the conventions, no-convention, not-assessed and patterns panels.

use super::*;
use crate::cockpit::long_text::{LongList, LongText, RuleWords};
use crate::cockpit::settings_overlay::OpenTheSetting;

/// The background-JOB failure banner: renders when an async audit job ends in the
/// `failed` state (the server's `jobs.fail` — see `run_job_body_with_panic_guard` and the
/// "no local repos" / panic-guard failure paths in `camerata_server`'s
/// `onboard_audit_start`), or when polling loses contact with a job that never reported
/// back. Distinct from [`AiReviewBlockedBanner`]: that one renders from a COMPLETED
/// report's `ai_blocked_reason` / `ai_error` fields, but a failed (or vanished) job never
/// produces a report at all (`audit` stays `None`), so without this banner the scan just
/// stops — the spinner clears and nothing else appears. That silent stop is the exact
/// "the scan dies with no error" bug this closes. Reuses the `onboard-gate` banner classes
/// for visual consistency with `AiReviewBlockedBanner`. Its own component (rather than
/// inline in `ScanResults`) so it is directly SSR-testable without standing up
/// `ScanResults`'s network-backed resources.
///
/// A start refused on a rule library that did not load in full (#816) names the rule file it
/// stopped on in `rule_file`; the banner then offers **Show**, which opens the Rules screen at
/// that file. A refusal that names only the library folder has no file, so no Show.
#[component]
pub(crate) fn ScanJobFailedBanner(
    message: Option<String>,
    #[props(default)] rule_file: Option<RuleFileProblemView>,
) -> Element {
    let nav = try_consume_context::<Signal<CockpitView>>();
    let focus = try_consume_context::<RuleFileFocus>();
    rsx! {
        if let Some(msg) = message {
            {
                let kind = job_failure_kind(&msg);
                // Only the refusal it came with: a file kept from an earlier failure never shows.
                let show = rule_file.clone().filter(|_| kind == JobFailureKind::RuleLibrary);
                rsx! {
                    div {
                        class: "onboard-gate scan-job-failed-banner",
                        "data-tour": camerata_ui_core::walkthrough::target::FAILED_PASSES,
                        span { class: "onboard-gate-dot" }
                        div {
                            p { class: "onboard-gate-h", "{kind.heading()}" }
                            p { class: "onboard-gate-b", RuleWords { text: msg.clone() } }
                            if let Some(hint) = kind.hint() {
                                p { class: "onboard-gate-hint", "{hint}" }
                            }
                            // A tool whose install changed (#709): its way out (#1115).
                            ReinstallToolButton { id: "job-failed-reinstall".to_string(), text: msg.clone() }
                            OpenTheSetting { id: "job-failed-open-setting", refusal: msg.clone() }
                            if let Some(file) = show {
                                button {
                                    id: "{RULE_FILE_SHOW_ID}",
                                    class: "btn-secondary",
                                    "data-control": CTRL_SHOW_RULE_FILE,
                                    onclick: move |_| {
                                        if let Some(RuleFileFocus(mut focus)) = focus {
                                            focus.set(Some(file.clone()));
                                        }
                                        if let Some(mut nav) = nav {
                                            nav.set(CockpitView::Rules);
                                        }
                                    },
                                    "Show"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// A refusal on a rule library that did not load in full (#816), shown where a start or a rescan
/// was asked for: the server's sentence, and **Show** when it names a rule file, which opens the
/// Rules screen at that file. One way to report a broken library everywhere it can stop work: the
/// pre-flight and **Rescan changes** use it (the start's failure banner is the same words under
/// its own heading). `id` is the element's id, so each place keeps its own.
#[component]
pub(crate) fn RuleLibraryRefusalNote(
    id: String,
    message: String,
    #[props(default)] rule_file: Option<RuleFileProblemView>,
) -> Element {
    let nav = try_consume_context::<Signal<CockpitView>>();
    let focus = try_consume_context::<RuleFileFocus>();
    let show_id = format!("{id}-show-rule-file");
    rsx! {
        div { id: "{id}", class: "rule-library-refusal", role: "alert",
            p { id: "{id}-text", class: "preflight-refusal-text", RuleWords { text: message } }
            if let Some(file) = rule_file {
                button {
                    id: "{show_id}",
                    class: "btn-secondary",
                    "data-control": CTRL_SHOW_RULE_FILE_INLINE,
                    onclick: move |_| {
                        if let Some(RuleFileFocus(mut focus)) = focus {
                            focus.set(Some(file.clone()));
                        }
                        if let Some(mut nav) = nav {
                            nav.set(CockpitView::Rules);
                        }
                    },
                    "Show"
                }
            }
        }
    }
}

/// The `data-control` mark of [`RuleLibraryRefusalNote`]'s **Show**.
pub(crate) const CTRL_SHOW_RULE_FILE_INLINE: &str = "show-rule-file-inline";

/// The html id of the failure banner's **Show** (#816).
pub(in crate::cockpit) const RULE_FILE_SHOW_ID: &str = "job-failed-show-rule-file";

/// The `data-control` mark of the failure banner's **Show** (#816). A const, not a literal, so
/// the mark is a dynamic attribute the click tests can find the button by.
pub(in crate::cockpit) const CTRL_SHOW_RULE_FILE: &str = "show-rule-file";

/// The `data-control` marks of the convention adoption: what opens its dialog and what commits it.
pub(in crate::cockpit) const CTRL_ADOPT_OPEN: &str = "adopt-open-dialog";
pub(in crate::cockpit) const CTRL_ADOPT_COMMIT: &str = "adopt-commit";
/// The html id of the dialog's field for the repository's name.
pub(in crate::cockpit) const ADOPT_CONFIRM_ID: &str = "adopt-dialog-confirm";

/// What kind of stop a job failure message is, which decides the heading and the hint under it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::cockpit) enum JobFailureKind {
    /// The server refused the scan for a client engagement (its own text says why).
    ClientLock,
    /// The start or the resume was refused for the agent finder's rule index (#885). The heading
    /// is the client lock's, but the server's text already carries its own fix, so the screen adds
    /// no backend and models hint: that advice would be wrong here.
    RuleIndex,
    /// The scan's status could not be read; it may still be running.
    LostContact,
    /// The server answered that it no longer knows the job (it restarted): the scan is dead and
    /// saved.
    Gone,
    /// The job failed on the backend setup (no API key, no Claude CLI, a CLI too old).
    Failed,
    /// The start was refused because the rule library did not load in full (#816). The
    /// server's sentence names the file or folder and what to do.
    RuleLibrary,
    /// Any other refusal or failure: the server's own text, with no guess at the cause.
    Other,
}

impl JobFailureKind {
    pub(in crate::cockpit) fn heading(self) -> &'static str {
        match self {
            Self::ClientLock | Self::RuleIndex => "Refused for a client engagement",
            Self::RuleLibrary => "Inspection not started",
            Self::LostContact => "Lost contact with the scan",
            Self::Gone => "Scan no longer running",
            Self::Failed | Self::Other => "Scan failed",
        }
    }

    pub(in crate::cockpit) fn hint(self) -> Option<&'static str> {
        match self {
            Self::ClientLock => Some(
                "Set this project to the Anthropic API with Anthropic models in its settings, then run the scan again.",
            ),
            Self::LostContact | Self::Gone | Self::RuleLibrary | Self::RuleIndex | Self::Other => None,
            Self::Failed => Some(
                "The background scan stopped before it could finish. Check your project's backend setup (Claude CLI on PATH, or an Anthropic API key), then retry the scan.",
            ),
        }
    }
}

/// How every client-lock refusal of a scan begins (`camerata_server::client_lock::refusal`; a
/// server test pins it). The screen matches it to show the server's text under its own heading.
const CLIENT_LOCK_PREFIX: &str = "This is a client engagement";

/// How every rule index refusal begins (`camerata_server::client_lock::RULE_INDEX_REASON`, which
/// both the fresh start's and a resume's text start with; a test pins the two together). It is
/// matched before [`CLIENT_LOCK_PREFIX`], which every refusal text also starts with.
pub(in crate::cockpit) const RULE_INDEX_PREFIX: &str =
    "This is a client engagement, so the agent finder's rule index is refused:";

/// How every refusal of a start on a short rule library begins (#816,
/// `camerata_server::RULE_LIBRARY_REFUSAL_PREFIX`; a test pins the two together).
pub(in crate::cockpit) const RULE_LIBRARY_REFUSAL_PREFIX: &str =
    "Not started: the rule library could not be fully loaded.";

/// True when a failure is about the backend setup, the only case the setup hint is true for.
fn mentions_backend_setup(message: &str) -> bool {
    let m = message.to_ascii_lowercase();
    ["api key", "claude cli", "claude code", "on path"]
        .iter()
        .any(|needle| m.contains(needle))
}

pub(in crate::cockpit) fn job_failure_kind(message: &str) -> JobFailureKind {
    if message == super::LOST_CONTACT_MESSAGE {
        JobFailureKind::LostContact
    } else if message == super::JOB_GONE_MESSAGE {
        JobFailureKind::Gone
    } else if message.starts_with(RULE_INDEX_PREFIX) {
        JobFailureKind::RuleIndex
    } else if message.starts_with(CLIENT_LOCK_PREFIX) {
        JobFailureKind::ClientLock
    } else if message.starts_with(RULE_LIBRARY_REFUSAL_PREFIX) {
        JobFailureKind::RuleLibrary
    } else if mentions_backend_setup(message) {
        JobFailureKind::Failed
    } else {
        JobFailureKind::Other
    }
}

/// The `data-control` marks of **Run what remains** in the incomplete banner and of the button that
/// confirms its plan.
pub(in crate::cockpit) const RUN_WHAT_REMAINS_CONTROL: &str = "resume-plan";
pub(in crate::cockpit) const RESUME_CONFIRM_CONTROL: &str = "resume-start";

/// The sentence under the incomplete banner's heading, from what really stopped the run (the
/// words of the server's own cause), or `None` for failures that are not a stop. A pause at a cost
/// checkpoint and a limit that could not be enforced are not "the spend limit".
pub(in crate::cockpit) fn stop_line_for(failed: &[FailedPassView]) -> Option<&'static str> {
    let any = |needle: &str| failed.iter().any(|f| f.reason.contains(needle));
    if any("could not be enforced") {
        Some("The spend limit could not be enforced, so the run stopped. The findings below cover only the part of the code and the rules that did run.")
    } else if any("paused because its projected cost") {
        Some("Paused at a cost checkpoint. The findings below cover only the part of the code and the rules that did run.")
    } else if any("spend limit") {
        Some("Stopped by the spend limit. The findings below cover only the part of the code and the rules that did run.")
    } else {
        None
    }
}

/// The progress line under the bar. Passes that did not run are named on their own and are NOT in
/// `done`, so a stopped scan never reads as complete. `paused` is true when the run stopped at a
/// cost checkpoint; with passes not run and no known cause the line says "NOT RUN" alone, never a
/// cause it cannot know.
#[cfg(test)]
pub(in crate::cockpit) fn job_progress_label(
    done: usize,
    total: usize,
    findings: usize,
    not_run: usize,
) -> String {
    job_progress_label_for(
        done,
        total,
        findings,
        not_run,
        NotRunCause::SpendLimit,
        false,
    )
}

/// What is known about why passes did not run, for the live progress line.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::cockpit) enum NotRunCause {
    /// The spend limit was reached (known to the caller; the live screen cannot tell it from an
    /// unknown cost, so only the pinned wording uses it).
    #[cfg_attr(not(test), allow(dead_code))]
    SpendLimit,
    /// The run paused at a cost checkpoint.
    Checkpoint,
    /// The poll does not say (the limit, an unknown cost, an outage): no cause is claimed.
    Unknown,
}

/// What Agent activity says while the inspection has no agent to show: the local checks come
/// before the first one when they are part of the inspection (`local_checks`), and an inspection
/// without an AI review has none.
pub(in crate::cockpit) fn no_agents_text(running: bool, local_checks: bool) -> &'static str {
    match (running, local_checks) {
        (true, true) => "No agent has started. The local checks run first. With an AI review, its agents show here once it starts.",
        (true, false) => "No agent has started. With an AI review, its agents show here once it starts.",
        (false, _) => "This inspection has no agent activity to show.",
    }
}

/// Whether a local check of the inspection still has to end. The server declares every local check
/// of a run at its start and none when they are switched off, so no check here means none runs.
pub(in crate::cockpit) fn local_checks_running(checks: Option<&DetProgressView>) -> bool {
    checks.is_some_and(|c| c.done < c.total)
}

/// How long an inspection may be without progress before the live view says so.
pub(in crate::cockpit) const STALL_AFTER_MS: u128 = 120_000;

/// The longest that Semgrep is taken to be reading with nothing to show for it. It ends each check
/// on each file by itself, and only a large repository gives the whole run longer than this. So a
/// longer silence is told as one.
const SEMGREP_MAY_READ_MS: u128 = 20 * 60 * 1_000;

/// The live view's line for an inspection that is silent because Semgrep still reads: it writes
/// its results only at the end, and large files take it minutes. `None` when it does not run, before
/// the silence is long enough to be told and after longer than Semgrep can take: it may then be a
/// stall.
pub(in crate::cockpit) fn still_reading_line(
    idle_ms: u128,
    checks: Option<&DetProgressView>,
) -> Option<String> {
    // Over several repos a tool is named `owner/repo:semgrep`.
    let reads = checks?.tools.iter().any(|t| {
        t.status == "running"
            && t.tool
                .rsplit(':')
                .next()
                .is_some_and(|name| name == "semgrep")
    });
    let silent = idle_ms > STALL_AFTER_MS && idle_ms <= SEMGREP_MAY_READ_MS;
    (reads && silent).then(|| {
        format!(
            "Semgrep is still reading large files. It shows its results at the end: nothing new \
             for {}",
            crate::cockpit::format_idle(idle_ms)
        )
    })
}

/// How far the job is. Before its number of passes is known there is no count to show ("0/0
/// passes" would read as nothing going on). The line then says that the local checks are running,
/// when they are (`local_checks`), and that the inspection has started otherwise; without an AI
/// review there never are passes.
pub(in crate::cockpit) fn job_progress_label_for(
    done: usize,
    total: usize,
    findings: usize,
    not_run: usize,
    cause: NotRunCause,
    local_checks: bool,
) -> String {
    if total == 0 && not_run == 0 {
        let doing = if local_checks {
            "The local checks are running"
        } else {
            "The inspection has started"
        };
        format!("{doing} \u{b7} {findings} finding(s) so far")
    } else if not_run > 0 {
        let why = match cause {
            NotRunCause::SpendLimit => " (spend limit)",
            NotRunCause::Checkpoint => " (paused at a cost checkpoint)",
            NotRunCause::Unknown => "",
        };
        format!("{done}/{total} passes \u{b7} {not_run} NOT RUN{why} \u{b7} {findings} finding(s) so far")
    } else {
        format!("{done}/{total} passes \u{b7} {findings} finding(s) so far")
    }
}

/// A plan the server refused, as both places that show a resume plan draw it (this banner and
/// the saved inspections panel): the refusal line, and **Start: run only these parts** switched
/// off beside it (#892). Start is switched off with `aria-disabled`, not `disabled`, so it keeps
/// focus and hover: its title and its description are the refusal line, the way the pre-flight's
/// refused Start says why (#816). It has no handler, so pressing it sends nothing.
pub(in crate::cockpit) fn refused_resume(run_id: &str, why: &str) -> Element {
    let line = format!("Cannot resume now: {why}");
    let said = format!("scan-resume-refusal-{run_id}");
    rsx! {
        p { id: "{said}", class: "onboard-gate-b scan-resume-refusal", role: "alert", RuleWords { text: line.clone() } }
        button {
            class: "scan-resume-start-refused",
            r#type: "button",
            "aria-disabled": "true",
            "aria-describedby": "{said}",
            title: "{line}",
            "Start: run only these parts"
        }
    }
}

/// Each tool a changed-install refusal names among `failed`, once, with the first reason that
/// names it, in the order the parts are listed.
fn refused_tools(failed: &[FailedPassView]) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = Vec::new();
    for f in failed {
        if let Some(tool) = camerata_api_types::tool_reinstall::refused_tool(&f.reason) {
            if !out.iter().any(|(seen, _)| *seen == tool) {
                out.push((tool, f.reason.clone()));
            }
        }
    }
    out
}

/// The INCOMPLETE banner: renders whenever any pass or stage failed or did not run (a spend
/// limit stop, a failed pass, a skipped stage) and nothing otherwise. Before this the desktop
/// app showed no failed pass of any cause, so an incomplete scan read as a clean one.
/// `compact` is the one-line form shown beside the export button, where the export will carry
/// the same disclosure. Its own component so it is SSR-testable without `ScanResults`.
#[component]
pub(in crate::cockpit) fn IncompletePassesBanner(
    failed_passes: Vec<FailedPassView>,
    compact: bool,
    // The saved run this scan is. With it, "Run what remains" is live; without, it stays off.
    #[props(default)] run_id: Option<String>,
    // What the resume would do, once asked for (`on_plan`): shown before anything is sent.
    #[props(default)] plan: Option<ResumePlanView>,
    // True while the resume job runs.
    #[props(default)] busy: bool,
    #[props(default)] on_plan: Option<EventHandler<String>>,
    // The run and the spend limit to resume at: `None` keeps the limit the run was saved with.
    #[props(default)] on_resume: Option<EventHandler<(String, Option<f64>)>>,
) -> Element {
    // What the operator typed in the confirmation's limit field; `None` shows the saved limit.
    let mut limit_edit = use_signal(|| Option::<String>::None);
    // The diagnostic bundle, once asked for: where it was saved and its preview, or the reason.
    let mut bundle = use_signal(|| Option::<Result<DiagnosticBundleView, String>>::None);
    if failed_passes.is_empty() {
        return rsx! {};
    }
    let n = failed_passes.len();
    let stop_line = stop_line_for(&failed_passes);
    if compact {
        return rsx! {
            div { class: "onboard-gate scan-incomplete-banner scan-incomplete-compact",
                span { class: "onboard-gate-dot" }
                p { class: "onboard-gate-b",
                    "Incomplete: {n} pass(es) or stage(s) did not run. The export will say so."
                }
            }
        };
    }
    rsx! {
        div { class: "onboard-gate scan-incomplete-banner",
            span { class: "onboard-gate-dot" }
            div {
                p { class: "onboard-gate-h", "Incomplete: {n} pass(es) or stage(s) did not run" }
                if let Some(line) = stop_line {
                    p { class: "onboard-gate-b", "{line}" }
                }
                ul { class: "scan-incomplete-list",
                    for (i , f) in failed_passes.iter().enumerate() {
                        li { key: "{i}",
                            details { class: "scan-failure",
                                summary { "{f.repo}: {f.pass} \u{2014} {f.reason}" }
                                p { class: "scan-failure-meta",
                                    "Class: {f.class}. Repo: {f.repo}. Part: {f.pass}. Files: {f.files.len()}."
                                }
                                if !f.files.is_empty() {
                                    p { class: "scan-failure-files", LongList { items: f.files.clone() } }
                                }
                                ol { class: "scan-failure-attempts",
                                    for (n , a) in f.attempts.iter().enumerate() {
                                        li { key: "{n}",
                                            "{a.line()}"
                                            if !a.rejections.is_empty() {
                                                ul { class: "scan-failure-rejections",
                                                    for (m , r) in a.rejections.iter().enumerate() {
                                                        li { key: "{m}", "Turned down: " RuleWords { text: r.to_string() } }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                button {
                                    class: "scan-failure-copy",
                                    r#type: "button",
                                    onclick: {
                                        let entry = f.clone();
                                        move |_| {
                                            let text = serde_json::to_string_pretty(&entry).unwrap_or_default();
                                            spawn(async move {
                                                let _ = crate::source_ui::copy_to_clipboard(&text).await;
                                            });
                                        }
                                    },
                                    "Copy as JSON"
                                }
                            }
                        }
                    }
                }
                // A tools part a changed install failed (#709): one button per tool (#1115). The
                // resume below then runs the part again on the fresh install.
                for (tool , reason) in refused_tools(&failed_passes) {
                    ReinstallToolButton {
                        key: "{tool}",
                        id: format!("failed-part-reinstall-{tool}"),
                        text: reason,
                    }
                }
                button {
                    "data-control": RUN_WHAT_REMAINS_CONTROL,
                    class: "scan-run-what-remains",
                    r#type: "button",
                    disabled: run_id.is_none() || busy,
                    title: if run_id.is_some() {
                        "Show what would run again and what it should cost. Nothing is sent until you confirm."
                    } else {
                        "This scan was not saved, so it cannot be resumed. Run it again."
                    },
                    onclick: {
                        let run_id = run_id.clone();
                        move |_| {
                            if let (Some(id), Some(handler)) = (run_id.clone(), on_plan) {
                                handler.call(id);
                            }
                        }
                    },
                    "Run what remains"
                }
                button {
                    class: "scan-diagnostic-bundle",
                    r#type: "button",
                    disabled: run_id.is_none(),
                    title: if run_id.is_some() {
                        "Save a bundle of this inspection's facts for a developer: counts, rule ids and hashed paths, never client code. Nothing is sent anywhere."
                    } else {
                        "This scan was not saved, so there is no run to make a bundle from."
                    },
                    onclick: {
                        let run_id = run_id;
                        move |_| {
                            if let Some(id) = run_id.clone() {
                                spawn(async move {
                                    bundle.set(Some(make_diagnostic_bundle(&id).await));
                                });
                            }
                        }
                    },
                    "Make a diagnostic bundle"
                }
                match bundle() {
                    Some(Ok(made)) => rsx! {
                        div { class: "scan-diagnostic-result",
                            p { class: "onboard-gate-b",
                                "Diagnostic bundle saved on this computer at {made.json}. Nothing was sent anywhere. Read the preview before you pass it on."
                            }
                            for (i , note) in made.notes.iter().enumerate() {
                                p { key: "{i}", class: "onboard-gate-hint", RuleWords { text: note.clone() } }
                            }
                            pre { class: "scan-diagnostic-preview", "{made.preview}" }
                        }
                    },
                    Some(Err(why)) => rsx! {
                        p { class: "onboard-gate-b scan-resume-refusal", "The diagnostic bundle was not made: " RuleWords { text: why } }
                    },
                    None => rsx! {},
                }
                if let Some(plan) = plan {
                    div { class: "scan-resume-plan",
                        pre { class: "scan-resume-plan-text", "{plan.text}" }
                        if let Some(why) = plan.refusal.clone() {
                            {refused_resume(run_id.as_deref().unwrap_or_default(), &why)}
                        } else {
                            {
                                let saved = plan.saved_limit_usd;
                                let shown = limit_edit().unwrap_or_else(|| {
                                    saved.map(|v| format!("{v:.2}")).unwrap_or_default()
                                });
                                let parsed = typed_limit(saved, &shown);
                                let invalid = parsed.clone().err();
                                rsx! {
                                    label { class: "scan-resume-limit-row",
                                        span { class: "scan-resume-limit-label", "Spend limit in dollars (change it to raise the limit for this resume)" }
                                        input {
                                            class: "scan-resume-limit",
                                            r#type: "text",
                                            inputmode: "decimal",
                                            value: "{shown}",
                                            oninput: move |e| limit_edit.set(Some(e.value())),
                                        }
                                    }
                                    if let Some(why) = invalid {
                                        p { class: "onboard-gate-b scan-resume-refusal", "{why}" }
                                    }
                                    button {
                                        "data-control": RESUME_CONFIRM_CONTROL,
                                        class: "scan-resume-confirm",
                                        r#type: "button",
                                        disabled: busy || parsed.is_err(),
                                        onclick: {
                                            let run_id = run_id.clone();
                                            move |_| {
                                                if let (Some(id), Some(handler), Ok(limit)) = (run_id.clone(), on_resume, parsed.clone()) {
                                                    handler.call((id, limit));
                                                }
                                            }
                                        },
                                        "Start: run only these parts"
                                    }
                                }
                            }
                        }
                    }
                }
                p { class: "onboard-gate-hint",
                    "A clean result here does NOT mean the missing parts are clean. Raise the limit or re-run to cover them."
                }
            }
        }
    }
}

/// The compliance-gate fix's unmissable banner: renders when the audit's AI review either
/// (a) did not run at all because the compliance backend gate was `Blocked` (`ai_blocked_reason`
/// set), or (b) was requested but every pass failed with a real error (`ai_error` set). Renders
/// nothing when both are `None` (the ordinary happy path — most audits). Deliberately its own
/// small component (rather than inline in `ScanResults`) so it is directly SSR-testable without
/// standing up `ScanResults`'s network-backed resources. See
/// `camerata_server::onboard::ScanReport::ai_blocked_reason` / `ai_error` for the server side.
#[component]
pub(in crate::cockpit) fn AiReviewBlockedBanner(
    ai_blocked_reason: Option<String>,
    ai_error: Option<String>,
) -> Element {
    rsx! {
        if let Some(reason) = ai_blocked_reason {
            div {
                class: "onboard-gate ai-review-blocked-banner",
                "data-tour": camerata_ui_core::walkthrough::target::FAILED_PASSES,
                span { class: "onboard-gate-dot" }
                div {
                    p { class: "onboard-gate-h", "AI review did not run" }
                    p { class: "onboard-gate-b", "AI review did not run: " RuleWords { text: reason } }
                    p { class: "onboard-gate-hint",
                        "Add an Anthropic API key in Settings, or enable \u{201c}Allow Claude CLI (personal subscription)\u{201d} for this project, then re-run the audit for the AI review. The deterministic security floor still ran; its findings (if any) are shown below."
                    }
                }
            }
        } else if let Some(err) = ai_error {
            div {
                class: "onboard-gate ai-review-error-banner",
                "data-tour": camerata_ui_core::walkthrough::target::FAILED_PASSES,
                span { class: "onboard-gate-dot" }
                div {
                    p { class: "onboard-gate-h", "AI review failed" }
                    p { class: "onboard-gate-b", "AI review did not run: " RuleWords { text: err } }
                    p { class: "onboard-gate-hint",
                        "Check the selected audit model id and your Anthropic API key or Claude CLI setup, then re-run the audit. The deterministic security floor still ran; its findings (if any) are shown below."
                    }
                }
            }
        }
    }
}

/// The one-rule-one-surface invariant, rendered (design §8).
///
/// The pipeline guarantees a rule emits deviations OR a convention row OR one no-convention row
/// OR a not-assessed row, never two in the same scan. When that is violated, something upstream is
/// mislabelling rows, and quietly picking a winner would hide it. The banner says in plain words
/// what it means for the numbers and that it is a fault of the app worth reporting, names the rules
/// with the tabs they are on, and copies them for that report ([`surface_conflict_report`]). No log
/// is mentioned: a person has none to open. The rows still render where they routed, because suppressing them
/// would hide evidence too.
///
/// Renders nothing in the healthy case, which is every case.
#[component]
pub(in crate::cockpit) fn KindSurfaceConflictBanner(findings: Vec<FindingView>) -> Element {
    let mut copied = use_signal(|| None::<bool>);
    let conflicts = rules_on_multiple_surfaces(&findings);
    if conflicts.is_empty() {
        return rsx! {};
    }
    let for_a_report = surface_conflict_report(&conflicts);
    // A variable, not a literal, so the attribute is set at run time (tests find it).
    let copy_mark = "kind-conflict-copy";
    let heading = match conflicts.len() {
        1 => "1 rule is listed on more than one tab".to_string(),
        n => format!("{n} rules are listed on more than one tab"),
    };
    rsx! {
        div { class: "kind-conflict-banner",
            p { class: "kind-conflict-h", "{heading}" }
            p { class: "kind-conflict-b", "{SURFACE_CONFLICT_MEANING}" }
            ul { class: "kind-conflict-list",
                for ((repo , rule_id) , surfaces) in conflicts.iter() {
                    {
                        let names: Vec<&'static str> = surfaces.iter().map(|s| s.label()).collect();
                        rsx! {
                            li { key: "{repo}\u{0}{rule_id}", "{rule_id} in {repo}: {names.join(\", \")}" }
                        }
                    }
                }
            }
            div { class: "kind-conflict-actions",
                button {
                    class: "btn-edit-sm",
                    r#type: "button",
                    "data-test": copy_mark,
                    title: "Copies the rules with their tabs. It names no repository.",
                    onclick: move |_| {
                        let text = for_a_report.clone();
                        spawn(async move {
                            copied.set(Some(crate::source_ui::copy_to_clipboard(&text).await));
                        });
                    },
                    "Copy for a report"
                }
                if let Some(ok) = copied() {
                    span { class: "onboard-gate-hint",
                        if ok { "Copied the rules and their tabs." } else { "Could not copy them." }
                    }
                }
            }
        }
    }
}

/// CONVENTIONS panel — the conventions this audit DERIVED from the client's own codebase, and
/// the decision to write them into that codebase's `AGENTS.md`.
///
/// ## What is in the list
///
/// Not only the `ConventionObserved` rows. Per the owner's §13 reversal, the convention BEHIND
/// a rule's `Deviation` rows is in here too, labelled "observed with N exceptions" with a jump
/// into the Queue for those exceptions:
///
/// > "I could decide that 'this is the correct convention even though there are inconsistencies
/// > that exist'. The remediation of those inconsistencies is a separate process."
///
/// So this panel takes the WHOLE finding set, not just the rows routed to its own surface, and
/// derives its list through `adopt::adoptable_conventions`. The exception count is context; no
/// code here reads it to decide anything.
///
/// ## Opt-out, and what that costs
///
/// Adopt is pre-checked (Q4) and Skip is the gesture. That makes the common case fast and it
/// makes one thing dangerous, which the commit dialog is built to say out loud: a convention
/// nobody opened can land in a client's `AGENTS.md`. This panel therefore records an OPENED
/// gesture per row — the "Open" button, which reveals the row's detail — and feeds it to
/// [`CommitPlan::unopened_count`]. Rendering a row is not opening it; nothing else writes that
/// record.
///
/// NO SEVERITY is rendered, here or on the other two panels (design §9.4): informational kinds
/// ship at `info` by construction, so a severity badge would imply a ranking decision that does
/// not exist.
///
/// Props-only, like every other Pass-2 component, so SSR can render each state.
#[component]
pub(in crate::cockpit) fn ConventionsPanel(
    /// The scan's findings. The WHOLE set, not one surface's rows — see the type doc.
    findings: Vec<FindingView>,
    /// Open the RULE HUB on a listed rule (design §8: "reachable from every surface that
    /// shows a rule id"). Defaulted so the panel's existing render tests keep compiling and
    /// asserting unchanged.
    #[props(default)]
    on_open_hub: Callback<RuleHubRequest>,
    /// The curator's adopt/skip and openness state. Default = nothing skipped, nothing
    /// opened, which is the opt-out starting position.
    #[props(default)]
    model: AdoptionModel,
    /// Flip one convention between Adopt and Skip. Carries its [`adoption_key`].
    #[props(default)]
    on_toggle: Callback<String>,
    /// The curator OPENED this convention's detail. The ONE writer of the openness record.
    #[props(default)]
    on_open: Callback<String>,
    /// Raise the commit dialog for one destination repository.
    #[props(default)]
    on_commit: Callback<String>,
    /// JUMP INTO THE QUEUE for one rule's exceptions, carrying the rule id (§13: a convention
    /// with deviations is adoptable "with a jump into the Queue").
    ///
    /// Deliberately the SAME gesture the rule hub's own jump performs — a column filter on
    /// the Queue, design §8's "a filter, not a hyperlink graph" — rather than a second
    /// navigation concept. It does not mark the convention opened and it does not change its
    /// adopt state: looking at the exceptions is not a decision about the convention.
    #[props(default)]
    on_review_exceptions: Callback<String>,
    /// Show ONLY the adopted-but-unopened rows — the commit dialog's third exit.
    #[props(default)]
    only_unopened: bool,
    /// Leave the unopened-only view.
    #[props(default)]
    on_clear_filter: Callback<()>,
    /// Whether a commit is in flight (disables the commit bars).
    #[props(default)]
    busy: bool,
) -> Element {
    let all = adoptable_conventions(&findings);
    if all.is_empty() {
        return rsx! {
            p { class: "kind-panel-empty", "No conventions observed in this scan." }
        };
    }
    let write_files = writes_rule_files();
    let with_exceptions = all.iter().filter(|c| c.deviating_sites > 0).count();
    // One group per DESTINATION repo, because one commit writes one `AGENTS.md` and the gate
    // asks for one repository name. A single-repo scan renders one group.
    let mut by_repo: std::collections::BTreeMap<String, Vec<AdoptableConvention>> =
        Default::default();
    for c in &all {
        by_repo.entry(c.repo.clone()).or_default().push(c.clone());
    }
    rsx! {
        div { class: "kind-panel",
            p { class: "kind-panel-sub",
                "Conventions this audit derived from the client's own codebase. "
                if write_files {
                    "Adopting one writes it into that repository's AGENTS.md, where it governs how future AI agents work on the code."
                } else {
                    "Adopting one saves it to this project's rules. Nothing is written to the repository."
                }
                " Adoption is OPT-OUT: every convention below is selected unless you skip it."
            }
            if with_exceptions > 0 {
                p { class: "kind-panel-sub adopt-exceptions-note",
                    "{with_exceptions} of these are conventions the codebase mostly follows; their exceptions are rows on the Queue tab and are counted there, not here. A convention is adoptable whatever its exception count \u{2014} adopting states the standard going forward; remediating the exceptions is separate work."
                }
            }
            if only_unopened {
                div { class: "adopt-filter-bar",
                    span { class: "adopt-filter-label",
                        if write_files {
                            "Showing only what this commit would write without your having opened it."
                        } else {
                            "Showing only what this would save without your having opened it."
                        }
                    }
                    button {
                        class: "btn-ghost adopt-filter-clear",
                        onclick: move |_| on_clear_filter.call(()),
                        "Show all"
                    }
                }
            }
            for (repo , rows) in by_repo.iter() {
                {
                    let plan = CommitPlan::conventions(&all, &model, repo);
                    let unopened: std::collections::BTreeSet<String> =
                        plan.unopened_rule_ids().into_iter().collect();
                    let shown: Vec<AdoptableConvention> = if only_unopened {
                        rows.iter().filter(|c| unopened.contains(&c.rule_id)).cloned().collect()
                    } else {
                        rows.clone()
                    };
                    rsx! {
                        div { key: "{repo}", class: "kind-panel-group adopt-group",
                            p { class: "kind-panel-group-h", "{repo}" }
                            ul { class: "kind-panel-list",
                                for c in shown.iter() {
                                    {
                                        let key = c.key();
                                        let adopted = model.is_adopted_for(c);
                                        let adoptable = c.is_adoptable();
                                        let req = RuleHubRequest {
                                            repo: c.repo.clone(),
                                            rule_id: c.rule_id.clone(),
                                        };
                                        let opened = model.was_opened(&key);
                                        let open_key = key.clone();
                                        let toggle_key = key.clone();
                                        rsx! {
                                            li {
                                                key: "{key}",
                                                class: if adopted && adoptable { "kind-panel-row adopt-row adopted" } else { "kind-panel-row adopt-row skipped" },
                                                span {
                                                    class: if adoptable && adopted { "adopt-state on" } else { "adopt-state off" },
                                                    if !adoptable {
                                                        if write_files { "Cannot write" } else { "Cannot save" }
                                                    } else if adopted {
                                                        "Adopt"
                                                    } else {
                                                        "Skipped"
                                                    }
                                                }
                                                button {
                                                    class: "rule-hub-link kind-panel-rule",
                                                    title: "Everything this scan knows about {c.rule_id}.",
                                                    onclick: move |_| on_open_hub.call(req.clone()),
                                                    "{c.rule_id}"
                                                }
                                                span { class: "kind-panel-label", "{c.label}" }
                                                span { class: "adopt-status", "{c.status_line()}" }
                                                if let Some(line) = c.default_line() {
                                                    span { class: "adopt-differs", "{line}" }
                                                }
                                                if !opened {
                                                    span { class: "adopt-unopened-flag", title: "You have not opened this one.", "not opened" }
                                                }
                                                span { class: "kind-panel-repo", "{c.repo}" }
                                                button {
                                                    class: "btn-ghost adopt-open",
                                                    onclick: move |_| on_open.call(open_key.clone()),
                                                    if opened { "Opened" } else { "Open" }
                                                }
                                                if adoptable {
                                                    button {
                                                        class: "btn-ghost adopt-toggle",
                                                        onclick: move |_| on_toggle.call(toggle_key.clone()),
                                                        if adopted { "Skip" } else { "Adopt" }
                                                    }
                                                }
                                                if opened {
                                                    div { class: "adopt-detail",
                                                        p { class: "adopt-detail-line",
                                                            if write_files {
                                                                "Writes \u{201c}{c.label}\u{201d} into {c.repo}'s AGENTS.md as this project's position on {c.rule_id}."
                                                            } else {
                                                                "Saves \u{201c}{c.label}\u{201d} as this project's position on {c.rule_id} for {c.repo}."
                                                            }
                                                        }
                                                        if let Some(reason) = c.blocked_reason() {
                                                            p { class: "adopt-detail-blocked", "{reason}" }
                                                        }
                                                        if c.deviating_sites > 0 {
                                                            p { class: "adopt-detail-line",
                                                                "{c.deviating_sites} site(s) do not follow it today. Those are Queue rows under {c.rule_id}; dispositioning them is separate work and does not gate this adoption."
                                                            }
                                                            {
                                                                let jump_rule = c.rule_id.clone();
                                                                let n = c.deviating_sites;
                                                                rsx! {
                                                                    button {
                                                                        class: "btn-ghost adopt-jump",
                                                                        onclick: move |_| on_review_exceptions.call(jump_rule.clone()),
                                                                        "Review the {n} exceptions in the Queue"
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if shown.is_empty() {
                                p { class: "kind-panel-empty", "Nothing unopened in {repo}." }
                            }
                            AdoptCommitBar {
                                plan,
                                busy,
                                on_commit: {
                                    let repo = repo.clone();
                                    Callback::new(move |()| on_commit.call(repo.clone()))
                                },
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Whether adopting a rule also writes it into the repository, or only saves it to the project.
fn writes_rule_files() -> bool {
    crate::features::on(crate::features::Feature::EmitRulesToRepos)
}

fn counts_line(plan: &CommitPlan, write_files: bool) -> String {
    if write_files {
        plan.counts_line()
    } else {
        plan.saved_counts_line()
    }
}

/// The footer under one destination's decision list: what a commit would write, and the button
/// that raises the gate.
///
/// Separate from the dialog on purpose. This bar states the counts WITHOUT the typed
/// confirmation, so the curator can read "27 to write, 3 skipped, 25 of them never opened"
/// before committing to the dialog at all — and can go open some of them instead.
///
/// Props-only.
#[component]
pub(in crate::cockpit) fn AdoptCommitBar(
    /// What a commit for this destination would do.
    plan: CommitPlan,
    /// A commit is in flight.
    #[props(default)]
    busy: bool,
    /// Raise the commit dialog.
    on_commit: Callback<()>,
) -> Element {
    let write_files = writes_rule_files();
    let n = plan.adopted_count();
    let unopened = plan.unopened_count();
    rsx! {
        div { class: "adopt-commit-bar",
            span { class: "adopt-commit-counts", "{counts_line(&plan, write_files)}" }
            if unopened > 0 {
                span { class: "adopt-commit-unopened", "{unopened} not opened" }
            }
            button {
                class: "btn-primary adopt-commit-btn",
                "data-control": CTRL_ADOPT_OPEN,
                disabled: n == 0 || busy,
                onclick: move |_| on_commit.call(()),
                if n == 0 && write_files {
                    "Nothing selected to write"
                } else if n == 0 {
                    "Nothing selected to save"
                } else if write_files {
                    "Write {n} into {plan.destination_repo}\u{2026}"
                } else {
                    "Save {n} to this project's rules\u{2026}"
                }
            }
        }
    }
}

/// THE COMMIT DIALOG — the gate (owner's Q4, design §13; the reviewed layout mockups).
///
/// > "Yes it should be opt out by default, make sure it is thoroughly gated and not an
/// > accidental click."
///
/// Five things the ruling requires, each one visible in the rsx below:
///
/// 1. **The destination repository, named.** Not "the repo", not "this project".
/// 2. **The adopted count and the skipped count.**
/// 3. **How many were adopted by default and never opened** — the number that matters, and the
///    one opt-out makes necessary. [`CommitPlan::unopened_count`] is a count of a recorded
///    gesture, not a ratio or a guess.
/// 4. **The repository name TYPED, not a checkbox.** A checkbox is muscle memory at 1am; typing
///    the destination cannot be done without reading it. The predicate is core's
///    [`commit_gate`] and the button reads nothing else.
/// 5. **Three exits.** Cancel, Review the unopened set, Commit. The safer path is offered
///    rather than only implied — which is the whole reason the third exit exists.
///
/// The third exit is hidden when there is nothing unopened to review, per the standing
/// hide-dead-end-affordances rule: a button that filters to an empty list is the 403-button bug
/// in miniature.
///
/// Props-only. SSR renders every state: untyped, mismatched, armed, empty, busy.
#[component]
pub(in crate::cockpit) fn ConventionCommitDialog(
    /// Exactly what the commit will do.
    plan: CommitPlan,
    /// What the curator has typed into the destination field so far.
    typed: String,
    /// The commit is in flight; every exit is disabled rather than hidden.
    #[props(default)]
    busy: bool,
    /// The destination field changed.
    on_typed: Callback<String>,
    /// Exit 1 — close, write nothing.
    on_cancel: Callback<()>,
    /// Exit 2 — close, and filter the panel to the rules this commit would write unopened.
    on_review_unopened: Callback<()>,
    /// Exit 3 — write. Only ever called when [`commit_gate`] is armed; the handler re-checks.
    on_commit: Callback<()>,
    /// Which option to keep for the rules another repository has saved with another one. Nothing
    /// can be written before it is answered.
    #[props(default)]
    question: Option<CompleteRefusal>,
    /// The answer: rule id and option id.
    #[props(default)]
    on_choose: Callback<(String, String)>,
) -> Element {
    let write_files = writes_rule_files();
    let gate = commit_gate(&plan, &typed);
    let armed = gate.is_armed() && question.is_none();
    let unopened = plan.unopened_count();
    let destination = plan.destination_repo.clone();
    rsx! {
        div { class: "rule-modal-overlay adopt-dialog-overlay",
            div {
                class: "rule-modal adopt-dialog",
                role: "dialog",
                "aria-modal": "true",
                onclick: move |e| e.stop_propagation(),
                crate::cockpit::esc::EscLayer { on_close: move |()| if !busy { on_cancel.call(()) } }
                div { class: "rule-modal-head",
                    span { class: "rule-modal-id",
                        if write_files { "Write to {destination}" } else { "Save rules for {destination}" }
                    }
                }
                p { class: "adopt-dialog-headline",
                    if write_files { "{plan.headline()}" } else { "{plan.saved_headline()}" }
                }
                p { class: "adopt-dialog-dest",
                    if write_files { "Destination repository: " } else { "The rules apply to: " }
                    span { class: "adopt-dialog-dest-name", "{destination}" }
                }
                p { class: "adopt-dialog-counts", "{counts_line(&plan, write_files)}" }
                if let Some(warning) = plan.unopened_warning() {
                    p { class: "adopt-dialog-warning", "{warning}" }
                }
                ul { class: "adopt-dialog-list",
                    for rule in plan.adopted.iter() {
                        li { key: "{rule.rule_id}", class: "adopt-dialog-item",
                            span { class: "adopt-dialog-item-rule", "{rule.rule_id}" }
                            span { class: "adopt-dialog-item-label", "{rule.label}" }
                            if !rule.opened {
                                span { class: "adopt-unopened-flag", "not opened" }
                            }
                        }
                    }
                }
                label { class: "adopt-dialog-confirm-label", r#for: "adopt-dialog-confirm",
                    if write_files {
                        "Type {destination} to confirm the destination."
                    } else {
                        "Type {destination} to confirm the repository."
                    }
                }
                input {
                    id: ADOPT_CONFIRM_ID,
                    class: "adopt-dialog-confirm-input",
                    r#type: "text",
                    autofocus: true,
                    autocomplete: "off",
                    placeholder: "{destination}",
                    value: "{typed}",
                    disabled: busy,
                    oninput: move |e| on_typed.call(e.value()),
                }
                if let Some(hint) = gate.hint(&destination) {
                    p { class: "adopt-dialog-hint", "{hint}" }
                }
                if let Some(refusal) = question {
                    OptionConflicts { refusal, on_choose }
                }
                div { class: "adopt-dialog-exits",
                    button {
                        class: "btn-ghost adopt-dialog-cancel",
                        disabled: busy,
                        onclick: move |_| on_cancel.call(()),
                        "Cancel"
                    }
                    if unopened > 0 {
                        button {
                            class: "btn-ghost adopt-dialog-review",
                            disabled: busy,
                            onclick: move |_| on_review_unopened.call(()),
                            "Review the {unopened} not opened"
                        }
                    }
                    button {
                        class: if armed { "btn-primary adopt-dialog-commit armed" } else { "btn-primary adopt-dialog-commit shut" },
                        "data-control": CTRL_ADOPT_COMMIT,
                        // The ONLY predicate. `commit_gate` is the same function the hint
                        // above reads, so a dialog that says "type the name" while offering a
                        // live button is unreachable.
                        disabled: !armed || busy,
                        onclick: move |_| {
                            if armed {
                                on_commit.call(());
                            }
                        },
                        if write_files {
                            if busy { "Writing\u{2026}" } else { "Commit" }
                        } else {
                            if busy { "Saving\u{2026}" } else { "Save" }
                        }
                    }
                }
            }
        }
    }
}

/// One `NoConvention` option pick, as the panel raises it.
#[derive(Clone, PartialEq, Debug)]
pub(in crate::cockpit) struct RecommendationPick {
    /// The rule's [`adoption_key`].
    pub key: String,
    /// The authored option to recommend, or `None` for "leave as reported".
    pub option_id: Option<String>,
}

/// What a row says when the server could not be asked what stands.
const RULINGS_UNREAD: &str = "Rulings could not be read. Reload to try again.";

/// What a split row with no convention record says: it cannot be ruled on from here.
const NO_RECORD_NOTE: &str =
    "This scan holds no record of this rule's options, so it cannot be ruled on here.";

/// NO CONVENTION panel — `NoConvention` rows: the codebase is inconsistent with no clear
/// majority. Exactly one row per rule (A5.3), listing the options actually observed with their
/// site counts where the producer could count them.
///
/// ## Picking an option is a GOVERNANCE ACT, and the panel says so
///
/// The owner's Q3 ruling:
///
/// > a `NoConvention` option pick IS client-facing. It feeds the derived decision set, so it is
/// > a governance act and must say so in the UI. It therefore inherits Q4's gating: the same
/// > typed-destination confirm, the same honest count of what was not opened.
///
/// So a pick here produces the SAME [`AdoptedRule`] an adoption produces, travels the same
/// [`CommitPlan`] and passes the same [`ConventionCommitDialog`]. The one difference is the
/// default, and it runs the other way: **"Leave as reported" is pre-selected.** Nothing is
/// written unless the curator chooses something, because unlike a convention the audit did not
/// derive an answer here — it found a split, and inventing a default would be the UI picking
/// the client's standard for them.
///
/// NO SEVERITY, here or anywhere informational (design §9.4).
#[component]
pub(in crate::cockpit) fn NoConventionPanel(
    findings: Vec<FindingView>,
    /// Open the RULE HUB on a listed rule. See [`ConventionsPanel`].
    #[props(default)]
    on_open_hub: Callback<RuleHubRequest>,
    /// The curator's picks and openness record. Default = everything left as reported.
    #[props(default)]
    model: AdoptionModel,
    /// A pick changed.
    #[props(default)]
    on_recommend: Callback<RecommendationPick>,
    /// The curator OPENED this rule's detail. The ONE writer of the openness record.
    #[props(default)]
    on_open: Callback<String>,
    /// Raise the commit dialog for one destination repository.
    #[props(default)]
    on_commit: Callback<String>,
    /// A commit is in flight.
    #[props(default)]
    busy: bool,
    /// The scan's convention records (with the reviewer's rulings applied). A rule with a record
    /// is ruled on through the standards routes, not by a local pick that records nothing.
    #[props(default)]
    conventions: Vec<camerata_api_types::audit::RuleConvention>,
    /// The server could not be asked for the rulings, so no row can say what stands.
    #[props(default)]
    rulings_unread: bool,
    /// The reviewer ruled on a rule: (repo, rule id, what they asked).
    #[props(default)]
    on_ruling: Callback<(String, String, super::queue_table::RulingAction)>,
) -> Element {
    let all = split_rules(&findings);
    if all.is_empty() {
        return rsx! {
            p { class: "kind-panel-empty", "Every assessed rule reached a convention \u{2014} nothing split." }
        };
    }
    let mut by_repo: std::collections::BTreeMap<String, Vec<SplitRule>> = Default::default();
    for r in &all {
        by_repo.entry(r.repo.clone()).or_default().push(r.clone());
    }
    // The prose the detail row needs when the producer enumerated nothing. Keyed the same way
    // the rules are, so a row with no options still shows its own honest explanation.
    let detail_of: std::collections::BTreeMap<String, String> = findings
        .iter()
        .filter(|f| {
            matches!(
                f.kind,
                Some(camerata_api_types::audit::FindingKind::NoConvention(_))
            )
        })
        .map(|f| (adoption_key(&f.repo, &f.rule_id), f.detail.clone()))
        .collect();
    rsx! {
        div { class: "kind-panel",
            p { class: "kind-panel-sub",
                "Rules where the codebase is split with no clear majority. Accept an option, or leave the rule to the client: either is a ruling the report carries, and a client package cannot be exported while a split has neither."
            }
            for (repo , rows) in by_repo.iter() {
                {
                    let plan = CommitPlan::recommendations(&all, &model, repo);
                    rsx! {
                        div { key: "{repo}", class: "kind-panel-group adopt-group",
                            p { class: "kind-panel-group-h", "{repo}" }
                            ul { class: "kind-panel-list",
                                for r in rows.iter() {
                                    {
                                        let key = r.key();
                                        let req = RuleHubRequest {
                                            repo: r.repo.clone(),
                                            rule_id: r.rule_id.clone(),
                                        };
                                        let options = r.options.clone();
                                        let summary: Vec<String> = r
                                            .options
                                            .iter()
                                            .filter_map(|(id, _, _)| r.option_line(id))
                                            .collect();
                                        let detail = detail_of.get(&key).cloned().unwrap_or_default();
                                        // A rule with a record is ruled on, so its state is the record's.
                                        let record = conventions
                                            .iter()
                                            .find(|c| c.repo == r.repo && c.rule_id.eq_ignore_ascii_case(&r.rule_id))
                                            .cloned();
                                        let ruling = record.as_ref().map(|c| {
                                            (
                                                camerata_ui_core::convention_view::split_state(c),
                                                c.standard.ruling_id.clone(),
                                                c.standard.option_id.clone(),
                                                camerata_ui_core::convention_view::accept_effect(c),
                                            )
                                        });
                                        let (repo_for_ruling, rule_for_ruling) = (r.repo.clone(), r.rule_id.clone());
                                        rsx! {
                                            if let Some((state, ruling_id, chosen, accept_effect)) = ruling {
                                                li {
                                                    key: "{key}",
                                                    class: if state.is_decided() { "kind-panel-row adopt-row adopted" } else { "kind-panel-row adopt-row skipped" },
                                                    "data-rule": "{r.rule_id}",
                                                    span {
                                                        class: if state.is_decided() { "adopt-state on" } else { "adopt-state off" },
                                                        "data-control": "state",
                                                        if rulings_unread { "{RULINGS_UNREAD}" } else { "{state.text()}" }
                                                    }
                                                    button {
                                                        class: "rule-hub-link kind-panel-rule",
                                                        title: "Everything this scan knows about {r.rule_id}.",
                                                        onclick: move |_| on_open_hub.call(req.clone()),
                                                        "{r.rule_id}"
                                                    }
                                                    if summary.is_empty() {
                                                        span { class: "kind-panel-label", LongText { text: detail } }
                                                    } else {
                                                        span { class: "kind-panel-label", "{summary.join(\" \u{00b7} \")}" }
                                                    }
                                                    span { class: "kind-panel-repo", "{r.repo}" }
                                                    select {
                                                        class: "adopt-pick",
                                                        "data-control": super::queue_table::CTRL_ACCEPT,
                                                        value: chosen.unwrap_or_default(),
                                                        onchange: {
                                                            let (repo, rule) = (repo_for_ruling.clone(), rule_for_ruling.clone());
                                                            move |e| {
                                                                let v = e.value();
                                                                if !v.is_empty() {
                                                                    on_ruling.call((repo.clone(), rule.clone(), super::queue_table::RulingAction::Accept(v)));
                                                                }
                                                            }
                                                        },
                                                        option { value: "", "Choose an option to accept" }
                                                        for (id , label , sites) in options.iter() {
                                                            option { key: "{id}", value: "{id}",
                                                                if let Some(n) = sites {
                                                                    "Accept: {label} ({n} sites)"
                                                                } else {
                                                                    "Accept: {label}"
                                                                }
                                                            }
                                                        }
                                                    }
                                                    p { class: "adopt-effect", "{accept_effect}" }
                                                    button {
                                                        class: "btn-ghost rule-hub-leave",
                                                        "data-control": super::queue_table::CTRL_LEAVE,
                                                        onclick: {
                                                            let (repo, rule) = (repo_for_ruling, rule_for_ruling);
                                                            move |_| on_ruling.call((repo.clone(), rule.clone(), super::queue_table::RulingAction::Leave))
                                                        },
                                                        "{camerata_ui_core::convention_view::LEAVE_LABEL}"
                                                    }
                                                    p { class: "adopt-effect", "{camerata_ui_core::convention_view::LEAVE_EFFECT}" }
                                                    if let Some(id) = ruling_id {
                                                        button {
                                                            class: "btn-ghost rule-hub-withdraw",
                                                            "data-control": super::queue_table::CTRL_WITHDRAW,
                                                            onclick: {
                                                                let (repo, rule) = (repo_for_ruling.clone(), rule_for_ruling.clone());
                                                                move |_| on_ruling.call((repo.clone(), rule.clone(), super::queue_table::RulingAction::Withdraw(id.clone())))
                                                            },
                                                            "Withdraw"
                                                        }
                                                    }
                                                    if !state.is_decided() && !rulings_unread {
                                                        p { class: "adopt-effect", "{camerata_ui_core::convention_view::NEEDS_DECISION}" }
                                                    }
                                                }
                                            } else {
                                                // No record of this rule's options: nothing can be ruled on, and
                                                // nothing here claims a choice. Read-only.
                                                li {
                                                    key: "{key}",
                                                    class: "kind-panel-row adopt-row skipped",
                                                    button {
                                                        class: "rule-hub-link kind-panel-rule",
                                                        title: "Everything this scan knows about {r.rule_id}.",
                                                        onclick: move |_| on_open_hub.call(req.clone()),
                                                        "{r.rule_id}"
                                                    }
                                                    if summary.is_empty() {
                                                        span { class: "kind-panel-label", LongText { text: detail } }
                                                    } else {
                                                        span { class: "kind-panel-label", "{summary.join(\" \u{00b7} \")}" }
                                                    }
                                                    span { class: "kind-panel-repo", "{r.repo}" }
                                                    p { class: "adopt-effect", "{NO_RECORD_NOTE}" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            AdoptCommitBar {
                                plan,
                                busy,
                                on_commit: {
                                    let repo = repo.clone();
                                    Callback::new(move |()| on_commit.call(repo.clone()))
                                },
                            }
                        }
                    }
                }
            }
        }
    }
}

/// NOT ASSESSED panel — `NotAssessed` rows: the rule was armed but could not be evaluated.
/// Honesty rows, grouped by the structured [`NotAssessedReason`] vocabulary.
///
/// NO buttons, now or later, until a per-rule re-run mechanism actually exists. A disabled
/// "re-run" would be the 403-button bug the standing hide-dead-end-affordances rule forbids.
#[component]
pub(in crate::cockpit) fn NotAssessedPanel(
    findings: Vec<FindingView>,
    /// Open the RULE HUB on a listed rule. See [`ConventionsPanel`].
    #[props(default)]
    on_open_hub: Callback<RuleHubRequest>,
) -> Element {
    use camerata_api_types::audit::FindingKind;
    if findings.is_empty() {
        return rsx! {
            p { class: "kind-panel-empty", "Every armed rule was assessed." }
        };
    }
    // Group by the structured reason (a closed vocabulary, so grouping is structural, not
    // prose-matched). BTreeMap for a stable order across renders.
    let mut by_reason: std::collections::BTreeMap<&'static str, Vec<FindingView>> =
        Default::default();
    for f in &findings {
        let reason = match &f.kind {
            Some(FindingKind::NotAssessed(na)) => na.reason.heading(),
            _ => "unknown",
        };
        by_reason.entry(reason).or_default().push(f.clone());
    }
    rsx! {
        div { class: "kind-panel",
            p { class: "kind-panel-sub",
                "Rules that were armed but could not be evaluated. These are honesty rows, not findings \u{2014} the scan cannot vouch for them either way."
            }
            for (reason , rows) in by_reason.iter() {
                div { key: "{reason}", class: "kind-panel-group",
                    p { class: "kind-panel-group-h", "{reason} \u{00b7} {rows.len()}" }
                    ul { class: "kind-panel-list",
                        for f in rows.iter() {
                            {
                                let detail = match &f.kind {
                                    Some(FindingKind::NotAssessed(na)) => na.reason_detail.clone(),
                                    _ => String::new(),
                                };
                                rsx! {
                                    li { key: "{f.repo}\u{0}{f.rule_id}", class: "kind-panel-row",
                                        {
                                            let req = RuleHubRequest {
                                                repo: f.repo.clone(),
                                                rule_id: f.rule_id.clone(),
                                            };
                                            rsx! {
                                                button {
                                                    class: "rule-hub-link kind-panel-rule",
                                                    title: "Everything this scan knows about {f.rule_id}.",
                                                    onclick: move |_| on_open_hub.call(req.clone()),
                                                    "{f.rule_id}"
                                                }
                                            }
                                        }
                                        span { class: "kind-panel-label", LongText { text: detail } }
                                        span { class: "kind-panel-repo", "{f.repo}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The read-only "Patterns across services" tab: the rules the services of a multi-repo project
/// differ on, one grid per rule. An observation, not a finding: nothing here is triaged, rated
/// or counted, and a service where a rule does not apply, or was not reviewed, is shown as such
/// and never as clean. Mirrors the report's section (`camerata_ui_core::patterns`).
#[component]
pub(in crate::cockpit) fn PatternsPanel(
    view: camerata_ui_core::patterns::PatternsView,
    titles: Option<std::collections::HashMap<String, String>>,
) -> Element {
    // The same rows the report prints: under the rule's title, and without a row whose rule is
    // not in the loaded library.
    let shown = view.rows_with_titles(titles.as_ref());
    if shown.is_empty() {
        return rsx! {
            p { class: "kind-panel-empty",
                "No rule was found violated in one service and clean in another."
            }
        };
    }
    rsx! {
        div { class: "kind-panel patterns-panel",
            p { class: "kind-panel-sub",
                "Where the services of this project differ on a rule. An observation, not a finding: it carries no severity and is in no count. A service where a rule does not apply, or was not reviewed, is shown as such and is never counted as clean."
            }
            for (row , title) in shown.iter() {
                div { key: "{row.rule_id}", class: "kind-panel-group",
                    p { class: "kind-panel-group-h", "{title}" }
                    p { class: "kind-panel-sub",
                        "{camerata_ui_core::patterns::pattern_sentence(title)}"
                    }
                    ul { class: "kind-panel-list",
                        for cell in row.cells.iter() {
                            li { key: "{cell.repo}", class: "kind-panel-row",
                                span { class: "kind-panel-repo", "{cell.repo}" }
                                span { class: "kind-panel-label", "{cell.label()}" }
                            }
                        }
                    }
                }
            }
            for theme in view.themes.iter() {
                div { key: "{theme.name}", class: "kind-panel-group",
                    p { class: "kind-panel-group-h", "{theme.name}" }
                    p { class: "kind-panel-sub", "{theme.note}" }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "banners_panels_other_check_tests.rs"]
mod other_check_tests;
