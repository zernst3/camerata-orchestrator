//! The project readiness gate (adapter layer).
//!
//! Pure logic — parsing the readiness string, banner wording, which repos need resolving, whether
//! an action is gated — lives in `camerata_ui_core::readiness` and is unit-tested there. This module
//! is the Dioxus + `rfd` + HTTP adapter around it: the two BFF client fns (`fetch_readiness`,
//! `link_repo`), the paused banner, and the clone-or-link modal (native folder pickers).
//!
//! See `docs/decisions/2026-07-01_project-readiness-gate.md`. Server contracts:
//! - `GET  /api/projects/:id/readiness` → `{ ok, readiness, repos: [{resolved, path, reason, ...}] }`
//! - `POST /api/projects/:id/repos/:repo/link` (`:repo` percent-encoded) body `{ path, confirm? }`
//!   → success `{ ok:true, readiness }`; failure (400) `{ ok:false, error }`; a change to a folder
//!   another project uses (409) `{ ok:false, code:"confirm_change", projects, error }`, until the
//!   operator's **Change for all** re-sends it with `confirm: true` (#788).
//! - Clone reuses the EXISTING `POST /api/projects/:id/checkout` (see `workspace::clone_project`).

use crate::cockpit::long_text::RuleWords;
use camerata_ui::app_folder::{use_app_folder_copy, AppFolder};
use dioxus::prelude::*;

use crate::server_line::sent;

use crate::cockpit::scan::repo_picker::{PathNotice, PathNoticeView};

pub use camerata_ui_core::readiness::{
    paused_banner_text, resolve_prompt_text, scan_block, unresolved_repos, ProjectReadiness,
    RepoResolution,
};

/// The parsed readiness snapshot for the active project: the derived state plus the per-repo
/// resolution rows the modal drives off of.
#[derive(Clone, PartialEq)]
pub struct Readiness {
    pub state: ProjectReadiness,
    pub repos: Vec<RepoResolution>,
}

impl Readiness {
    /// The repos that still need a local clone (owned copies, so callers can move them into rsx).
    pub fn unresolved(&self) -> Vec<RepoResolution> {
        unresolved_repos(&self.repos).into_iter().cloned().collect()
    }
}

/// Percent-encode a `owner/repo` for the `:repo` path segment of the link endpoint.
pub(crate) fn enc_repo(repo: &str) -> String {
    repo.replace('%', "%25")
        .replace('/', "%2F")
        .replace(' ', "%20")
}

/// Parse the shared readiness JSON body (`{ ok, readiness, repos }`) into a `Readiness`. An
/// unknown project reports `{ ok:false, readiness:"unlinked" }`; that still parses to an
/// `Unlinked` readiness (fail-safe), which is exactly the paused state we want.
fn parse_readiness(v: &serde_json::Value) -> Readiness {
    let state = ProjectReadiness::parse(v.get("readiness").and_then(|r| r.as_str()).unwrap_or(""));
    let repos = v
        .get("repos")
        .and_then(|r| r.as_array())
        .map(|arr| {
            arr.iter()
                .map(|it| RepoResolution {
                    repo: it
                        .get("repo")
                        .and_then(|s| s.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    resolved: it
                        .get("resolved")
                        .and_then(|b| b.as_bool())
                        .unwrap_or(false),
                    path: it
                        .get("path")
                        .and_then(|s| s.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    reason: it
                        .get("reason")
                        .and_then(|s| s.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    source_deleted: it
                        .get("source_deleted")
                        .and_then(|b| b.as_bool())
                        .unwrap_or(false),
                    deleted_at: it
                        .get("deleted_at")
                        .and_then(|s| s.as_str())
                        .map(str::to_string),
                    root: it.get("root").and_then(|s| s.as_str()).map(str::to_string),
                })
                .collect()
        })
        .unwrap_or_default();
    Readiness { state, repos }
}

/// GET the project's derived readiness + per-repo resolution. Returns `None` only on a transport
/// failure; a well-formed `{ ok:false, ... }` (unknown project) still parses to an `Unlinked`
/// snapshot so the gate pauses rather than releasing actions.
pub async fn fetch_readiness(project_id: &str) -> Option<Readiness> {
    let v: serde_json::Value = reqwest::get(format!(
        "{}/api/projects/{}/readiness",
        crate::bff_base(),
        project_id
    ))
    .await
    .ok()?
    .json()
    .await
    .ok()?;
    Some(parse_readiness(&v))
}

/// Counts how often another project was opened or a folder linked or cloned, on whatever screen.
static PROJECT_CHANGED: std::sync::LazyLock<tokio::sync::watch::Sender<u64>> =
    std::sync::LazyLock::new(|| tokio::sync::watch::channel(0).0);

/// Another project is open, or one of its repositories has got a folder on this machine: the window
/// reads both again.
pub(crate) fn project_changed() {
    PROJECT_CHANGED.send_modify(|n| *n += 1);
}

/// Hears of every [`project_changed`] from here on.
pub(crate) fn project_changes() -> tokio::sync::watch::Receiver<u64> {
    PROJECT_CHANGED.subscribe()
}

/// The outcome of a link attempt against `POST /api/projects/:id/repos/:repo/link`.
#[derive(Clone, PartialEq)]
pub enum LinkOutcome {
    /// The path was accepted and recorded; carries the recomputed readiness.
    Linked(Readiness),
    /// The path was rejected (400 `{ ok:false, error }`); nothing was recorded. Carries the
    /// server's reason for inline display.
    Rejected(String),
    /// The path would change the local folder other projects use (#788): nothing was recorded
    /// until the operator confirms. Carries the confirm text, which names those projects.
    Confirm(String),
}

/// POST a local `path` to link an unresolved repo. On success (`ok:true`) returns the recomputed
/// readiness; on the 400 rejection path (`ok:false`) returns the server's `error` verbatim so the
/// modal can show it inline WITHOUT closing (nothing was recorded on the server). A change to a
/// folder another project uses comes back as [`LinkOutcome::Confirm`]; `confirm` is the
/// operator's **Change for all**. A transport failure collapses to a generic rejection so the
/// caller never silently swallows it.
pub async fn link_repo(
    folder: &AppFolder,
    project_id: &str,
    repo: &str,
    path: &str,
    confirm: bool,
) -> LinkOutcome {
    let mut body = serde_json::json!({ "path": path });
    if confirm {
        body["confirm"] = serde_json::json!(true);
    }
    let resp = sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/repos/{}/link",
                crate::bff_base(),
                project_id,
                enc_repo(repo),
            ))
            .json(&body),
    )
    .await;
    let Ok(resp) = resp else {
        return LinkOutcome::Rejected("network error contacting the server".to_string());
    };
    let Ok(v) = resp.json::<serde_json::Value>().await else {
        return LinkOutcome::Rejected("the server returned an unreadable response".to_string());
    };
    if v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false) {
        project_changed();
        LinkOutcome::Linked(parse_readiness(&v))
    } else if v.get("code").and_then(|c| c.as_str()) == Some("confirm_change") {
        let text = v
            .get("message")
            .or_else(|| v.get("error"))
            .and_then(|m| m.as_str())
            .unwrap_or("This changes the local folder other projects use.")
            .to_string();
        LinkOutcome::Confirm(text)
    } else {
        let err = v
            .get("error")
            .and_then(|e| e.as_str())
            .unwrap_or("that folder could not be linked")
            .to_string();
        LinkOutcome::Rejected(err)
    }
}

/// The `data-control` mark of **Select existing clone…** (a click test finds it by this).
const SELECT_EXISTING: &str = crate::cockpit::scan::repo_picker::mark::SELECT_EXISTING;

/// A link the server holds for the operator's confirm: the clone picked for `repo`, and the
/// confirm text naming the other projects that use the repository.
#[derive(Clone, PartialEq)]
struct PendingLink {
    repo: String,
    folder: String,
    message: String,
}

/// What a link sends: the project, the repository and the folder picked.
#[derive(Clone)]
struct LinkTarget {
    project: String,
    repo: String,
    folder: String,
}

/// The modal's state a link writes to.
#[derive(Clone, Copy)]
struct LinkState {
    busy_repo: Signal<Option<String>>,
    link_error: Signal<Option<(String, String)>>,
    pending: Signal<Option<PendingLink>>,
}

/// Link `target.folder` to `target.repo` (`confirm` is the operator's **Change for all**), and
/// show what came of it: a link re-fetches readiness, a refusal shows inline, a change to a folder
/// other projects use waits for the confirm. Nothing is recorded on a refusal or a confirm.
async fn link_folder(
    folder: AppFolder,
    target: LinkTarget,
    confirm: bool,
    state: LinkState,
    on_resolved: EventHandler<()>,
) {
    let LinkState {
        mut busy_repo,
        mut link_error,
        mut pending,
    } = state;
    busy_repo.set(Some(target.repo.clone()));
    link_error.set(None);
    pending.set(None);
    let outcome = link_repo(
        &folder,
        &target.project,
        &target.repo,
        &target.folder,
        confirm,
    )
    .await;
    busy_repo.set(None);
    match outcome {
        // Success: re-fetch readiness + close (parent decides).
        LinkOutcome::Linked(_) => on_resolved.call(()),
        // Nothing recorded: show inline, keep the modal open.
        LinkOutcome::Rejected(msg) => link_error.set(Some((target.repo, msg))),
        LinkOutcome::Confirm(message) => pending.set(Some(PendingLink {
            repo: target.repo,
            folder: target.folder,
            message,
        })),
    }
}

/// The banner's way to the window that links a repository.
pub(crate) const LINK_REPO: &str = "link-repo";

/// The persistent paused banner. Shown at the top of every in-project surface when the project is
/// not fully ready; its single call-to-action re-opens the resolve modal. Renders nothing when the
/// project is `Ready`.
#[component]
pub fn PausedBanner(readiness: Readiness, open_modal: EventHandler<()>) -> Element {
    let Some(text) = paused_banner_text(readiness.state, readiness.unresolved().len()) else {
        return rsx! {};
    };
    rsx! {
        div { class: "readiness-banner",
            span { class: "readiness-banner-dot" }
            span { class: "readiness-banner-text", "{text}" }
            button {
                class: "btn-run readiness-banner-btn",
                "data-control": LINK_REPO,
                onclick: move |_| open_modal.call(()),
                "Link repo"
            }
        }
    }
}

/// The clone-or-link resolve modal. For each unresolved repo it offers Clone (native folder picker
/// for the destination parent → the existing `checkout` flow) and Select existing (native folder
/// picker → the `link` endpoint, validating origin). Dismiss leaves the project paused.
///
/// `on_resolved` fires after any successful clone/link so the parent can re-fetch readiness.
/// `on_close` closes the modal (Dismiss / the ✕ / overlay click) WITHOUT changing readiness.
#[component]
pub fn ResolveModal(
    project_id: String,
    readiness: Readiness,
    on_resolved: EventHandler<()>,
    on_close: EventHandler<()>,
) -> Element {
    let app_folder = use_app_folder_copy();
    let unresolved = readiness.unresolved();
    // Early-return when there are no unresolved repos (project is Ready). This can happen when
    // `on_resolved` triggers a readiness re-fetch and the last repo just resolved, but
    // `modal_open` hasn't been cleared yet. Rendering nothing here prevents the contradictory
    // "paused until each repo resolves" header + "Dismiss (stay paused)" button from showing on
    // an already-Ready project. The parent's `modal_open.set(false)` in `on_resolved` provides
    // a second line of defence, but this guard ensures correctness regardless of state ordering.
    if unresolved.is_empty() {
        return rsx! {};
    }
    // Per-repo inline error (keyed by repo id) surfaced from a rejected link.
    let mut link_error = use_signal(|| None::<(String, String)>);
    // The repo currently mid clone-or-link (disables its buttons + shows a spinner label).
    let mut busy_repo = use_signal(|| None::<String>);
    // A link that waits for the operator's confirm (#788): nothing is recorded until then.
    let mut pending = use_signal(|| None::<PendingLink>);

    rsx! {
        div { class: "rule-modal-overlay", onclick: move |_| on_close.call(()),
            div { class: "rule-modal readiness-modal", onclick: move |e| e.stop_propagation(),
                crate::cockpit::esc::EscLayer { on_close: move |()| on_close.call(()) }
                div { class: "rule-modal-head",
                    span { class: "rule-modal-id", "Link this project's repo" }
                    button { class: "rule-modal-close", onclick: move |_| on_close.call(()), "\u{2715}" }
                }
                p { class: "rule-modal-detail",
                    "This project is paused until each repo below resolves to a local clone. \
                     Clone it now, or select a local clone you already have. Dismissing leaves \
                     the project paused."
                }

                for repo in unresolved.iter() {
                    {
                        let repo_id = repo.repo.clone();
                        let prompt = resolve_prompt_text(&repo_id);
                        // #834: a saved folder that is there but is not the repository's root.
                        let not_root = repo.root.as_deref().map(|root| {
                            camerata_ui_core::readiness::not_root_text(
                                &repo.path,
                                root,
                                "Select existing clone\u{2026} and pick",
                            )
                        });
                        let is_busy = busy_repo().as_deref() == Some(repo_id.as_str());
                        let err = link_error()
                            .filter(|(r, _)| r == &repo_id)
                            .map(|(_, m)| m);
                        let confirm = pending().filter(|p| p.repo == repo_id);
                        // Clones of the ids for the two onclick closures.
                        let pid_clone = project_id.clone();
                        let repo_clone = repo_id.clone();
                        let pid_link = project_id.clone();
                        let repo_link = repo_id.clone();
                        rsx! {
                            div { key: "{repo_id}", class: "readiness-repo",
                                p { class: "readiness-repo-name", "{repo_id}" }
                                if let Some(line) = not_root {
                                    p { class: "readiness-repo-prompt readiness-repo-not-root", "{line}" }
                                } else {
                                    p { class: "readiness-repo-prompt", "{prompt}" }
                                }
                                div { class: "readiness-repo-actions",
                                    // ── Clone → pick a destination parent, reuse checkout ──
                                    button {
                                        class: "btn-run",
                                        disabled: is_busy,
                                        onclick: move |_| {
                                            let pid = pid_clone.clone();
                                            let rp = repo_clone.clone();
                                            busy_repo.set(Some(rp));
                                            link_error.set(None);
                                            spawn(async move {
                                                // The native folder picker (destination parent). If the
                                                // user cancels, just clear busy — nothing happened.
                                                let picked = camerata_ui::platform::current()
                                                    .pick_folder("Choose a destination folder to clone into")
                                                    .await;
                                                if picked.is_none() {
                                                    busy_repo.set(None);
                                                    return;
                                                }
                                                // Reuse the existing project checkout flow (clones every
                                                // not-yet-cloned repo under the workspace). We don't pass
                                                // the picked path to the legacy endpoint; the picker keeps
                                                // the UX consistent with the Workspace clone and confirms
                                                // intent. On completion, re-fetch readiness.
                                                let _ = crate::workspace::clone_project_public(&app_folder(), &pid).await;
                                                busy_repo.set(None);
                                                on_resolved.call(());
                                            });
                                        },
                                        if is_busy { "Working\u{2026}" } else { "Clone it now" }
                                    }
                                    // ── Select existing → pick a folder, POST /link, validate ──
                                    button {
                                        class: "btn-edit-sm",
                                        "data-control": SELECT_EXISTING,
                                        disabled: is_busy,
                                        onclick: move |_| {
                                            let pid = pid_link.clone();
                                            let rp = repo_link.clone();
                                            busy_repo.set(Some(rp.clone()));
                                            link_error.set(None);
                                            pending.set(None);
                                            spawn(async move {
                                                let picked = camerata_ui::platform::current()
                                                    .pick_folder("Select the local clone folder")
                                                    .await;
                                                let Some(folder) = picked else {
                                                    busy_repo.set(None);
                                                    return;
                                                };
                                                let path = folder.to_string_lossy().to_string();
                                                link_folder(
                                                    app_folder(),
                                                    LinkTarget { project: pid, repo: rp, folder: path },
                                                    false,
                                                    LinkState { busy_repo, link_error, pending },
                                                    on_resolved,
                                                )
                                                .await;
                                            });
                                        },
                                        "Select existing clone\u{2026}"
                                    }
                                }
                                if let Some(msg) = err {
                                    p { class: "readiness-repo-error", RuleWords { text: msg } }
                                }
                                // #788: the clone picked would change the folder other projects
                                // use. **Change for all** links it; **Cancel** changes nothing.
                                if let Some(target) = confirm {
                                    {
                                        let message = target.message.clone();
                                        let link = LinkTarget {
                                            project: project_id.clone(),
                                            repo: target.repo.clone(),
                                            folder: target.folder.clone(),
                                        };
                                        rsx! {
                                            PathNoticeView {
                                                notice: PathNotice::Confirm {
                                                    repo: target.repo,
                                                    folder: target.folder,
                                                    message,
                                                },
                                                busy: is_busy,
                                                on_use: move |_| {},
                                                on_change_all: move |_| {
                                                    // One link at a time: a double click sends one.
                                                    if busy_repo.peek().is_some() {
                                                        return;
                                                    }
                                                    busy_repo.set(Some(link.repo.clone()));
                                                    spawn(link_folder(
                                                        app_folder(),
                                                        link.clone(),
                                                        true,
                                                        LinkState { busy_repo, link_error, pending },
                                                        on_resolved,
                                                    ));
                                                },
                                                on_cancel: move |_| pending.set(None),
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                div { class: "readiness-modal-foot",
                    button { class: "btn-edit-sm", onclick: move |_| on_close.call(()), "Dismiss (stay paused)" }
                }
            }
        }
    }
}

/// #788: the modal's confirm, clicked on the real component.
#[cfg(test)]
mod confirm_tests;

/// #834: a saved folder that is not its repository's root, named in the modal.
#[cfg(test)]
mod not_root_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enc_repo_encodes_slash_percent_space() {
        assert_eq!(enc_repo("zernst3/agora"), "zernst3%2Fagora");
        assert_eq!(enc_repo("a b/c"), "a%20b%2Fc");
        assert_eq!(enc_repo("a%b"), "a%25b");
    }

    #[test]
    fn parse_readiness_reads_state_and_repos() {
        let v = serde_json::json!({
            "ok": true,
            "readiness": "partial",
            "repos": [
                { "resolved": true, "repo": "a/one", "path": "/ws/a/one", "reason": "ok" },
                { "resolved": false, "repo": "a/two", "path": "", "reason": "no local match" },
            ],
        });
        let r = parse_readiness(&v);
        assert_eq!(r.state, ProjectReadiness::Partial);
        assert_eq!(r.repos.len(), 2);
        assert_eq!(r.unresolved().len(), 1);
        assert_eq!(r.unresolved()[0].repo, "a/two");
    }

    #[test]
    fn parse_readiness_unknown_project_is_unlinked() {
        let v = serde_json::json!({ "ok": false, "readiness": "unlinked" });
        let r = parse_readiness(&v);
        assert_eq!(r.state, ProjectReadiness::Unlinked);
        assert!(r.repos.is_empty());
    }

    // ── wiremock: fetch_readiness parses { ok, readiness, repos } ─────────────────
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn fetch_readiness_parses_state_and_repos() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/projects/proj-7/readiness"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ok": true,
                "readiness": "partial",
                "repos": [
                    { "resolved": true, "repo": "acme/alpha", "path": "/ws/acme/alpha", "reason": "ok" },
                    { "resolved": false, "repo": "acme/beta", "path": "", "reason": "no local match" },
                ],
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::fetch_readiness("proj-7").await;

        let r = out.expect("readiness parsed");
        assert_eq!(r.state, ProjectReadiness::Partial);
        assert_eq!(r.repos.len(), 2);
        let un = r.unresolved();
        assert_eq!(un.len(), 1);
        assert_eq!(un[0].repo, "acme/beta");
        assert_eq!(un[0].reason, "no local match");
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn fetch_readiness_unknown_project_pauses() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/projects/nope/readiness"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ok": false,
                "readiness": "unlinked",
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::fetch_readiness("nope").await;

        let r = out.expect("still parses");
        assert_eq!(r.state, ProjectReadiness::Unlinked);
        assert!(r.state.is_paused());
    }

    // ── wiremock: link_repo success returns the new readiness ─────────────────────
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn link_repo_success_returns_new_readiness() {
        use wiremock::matchers::{body_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        // The `:repo` segment is percent-encoded on the wire (`/` → `%2F`); wiremock matches the
        // raw request path, so the matcher must use the encoded segment.
        Mock::given(method("POST"))
            .and(path("/api/projects/proj-7/repos/acme%2Fbeta/link"))
            .and(body_json(serde_json::json!({ "path": "/local/acme/beta" })))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ok": true,
                "readiness": "ready",
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::link_repo(
            &AppFolder::default(),
            "proj-7",
            "acme/beta",
            "/local/acme/beta",
            false,
        )
        .await;

        match out {
            LinkOutcome::Linked(r) => assert_eq!(r.state, ProjectReadiness::Ready),
            LinkOutcome::Rejected(m) | LinkOutcome::Confirm(m) => {
                panic!("expected Linked, got {m}")
            }
        }
    }

    // ── wiremock: link_repo 400 { ok:false, error } surfaces the error ────────────
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn link_repo_rejection_surfaces_error() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/projects/proj-7/repos/acme%2Fbeta/link"))
            .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
                "ok": false,
                "error": "That folder's origin doesn't match acme/beta",
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::link_repo(
            &AppFolder::default(),
            "proj-7",
            "acme/beta",
            "/wrong/folder",
            false,
        )
        .await;

        match out {
            LinkOutcome::Rejected(msg) => {
                assert!(msg.contains("origin doesn't match"), "got: {msg}");
            }
            LinkOutcome::Linked(_) | LinkOutcome::Confirm(_) => {
                panic!("expected Rejected on a 400")
            }
        }
    }

    // ── Tier 1 render: the paused banner shows text + a Link repo button ──────────
    #[test]
    fn paused_banner_renders_text_and_button() {
        fn harness() -> Element {
            rsx! {
                PausedBanner {
                    readiness: Readiness {
                        state: ProjectReadiness::Unlinked,
                        repos: vec![RepoResolution {
                            repo: "acme/beta".to_string(),
                            resolved: false,
                            path: String::new(),
                            reason: "no local match".to_string(),
                            source_deleted: false,
                            deleted_at: None,
                            root: None,
                        }],
                    },
                    open_modal: move |_| {},
                }
            }
        }
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("Paused"), "banner headline renders");
        assert!(html.contains("Link repo"), "CTA button renders");
    }

    #[test]
    fn ready_banner_renders_nothing() {
        fn harness() -> Element {
            rsx! {
                PausedBanner {
                    readiness: Readiness { state: ProjectReadiness::Ready, repos: vec![] },
                    open_modal: move |_| {},
                }
            }
        }
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(
            !html.contains("readiness-banner"),
            "ready state renders no banner"
        );
    }

    fn deleted_repo(repo: &str) -> RepoResolution {
        RepoResolution {
            repo: repo.to_string(),
            resolved: false,
            path: String::new(),
            reason: "source deleted".to_string(),
            source_deleted: true,
            deleted_at: Some("2026-10-24T17:40:19Z".to_string()),
            root: None,
        }
    }

    #[test]
    fn parse_readiness_reads_the_deleted_source_fields() {
        let v = serde_json::json!({
            "ok": true,
            "readiness": "ready",
            "repos": [
                { "resolved": false, "repo": "a/gone", "path": "", "reason": "source deleted",
                  "source_deleted": true, "deleted_at": "2026-10-24T17:40:19Z" },
                { "resolved": true, "repo": "a/here", "path": "/ws/a/here", "reason": "ok" },
            ],
        });
        let r = parse_readiness(&v);
        assert_eq!(r.state, ProjectReadiness::Ready);
        assert!(r.repos[0].source_deleted);
        assert_eq!(
            r.repos[0].deleted_at.as_deref(),
            Some("2026-10-24T17:40:19Z")
        );
        assert!(!r.repos[1].source_deleted);
        assert!(
            r.unresolved().is_empty(),
            "a deleted repo has nothing to link"
        );
        let block = scan_block(&r.repos).expect("blocked");
        assert_eq!(block.repos[0].0, "a/gone");
    }

    #[test]
    fn resolve_modal_does_not_open_for_deleted_repos() {
        fn harness() -> Element {
            rsx! {
                ResolveModal {
                    project_id: "p1".to_string(),
                    readiness: Readiness {
                        // Even a stale partial state with only deleted repos left must not
                        // offer to clone or link anything.
                        state: ProjectReadiness::Partial,
                        repos: vec![deleted_repo("a/gone")],
                    },
                    on_resolved: move |_| {},
                    on_close: move |_| {},
                }
            }
        }
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(!html.contains("readiness-modal"), "no modal: {html}");
        assert!(!html.contains("Clone it now"));
        assert!(!html.contains("Select existing clone"));
    }

    #[test]
    fn the_paused_banner_never_counts_a_deleted_repo() {
        fn harness() -> Element {
            rsx! {
                PausedBanner {
                    readiness: Readiness {
                        state: ProjectReadiness::Ready,
                        repos: vec![deleted_repo("a/gone")],
                    },
                    open_modal: move |_| {},
                }
            }
        }
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(!html.contains("readiness-banner"), "{html}");
    }
}
