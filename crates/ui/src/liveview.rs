//! The liveview build of the review lanes (review UI spec section 13), behind the
//! `liveview-review` feature.
//!
//! `camerata-ui liveview --project <id>` serves the review shell and its lanes to a browser on
//! 127.0.0.1, using Dioxus's official liveview integration with axum (`dioxus-liveview`, which
//! is on 0.7.9 beside the rest of the Dioxus family). The components run in this process and a
//! thin script in the page sends events over a websocket and applies the edits that come back,
//! so every click in a browser runs the same host closures the desktop app runs.
//!
//! What it mounts, and nothing else: [`ReviewShellHost`] (the lane switcher, the progress strip
//! and the Tree, Escalations, Engine Check and Settings lanes), the export panel (so the
//! release gate's blocked state, its doors and its Export button are there), and the three
//! overlays the lanes open (the code viewer, the stacked view and the command palette). The
//! cockpit's other screens are not linked into this tree. It reads and writes through
//! `HttpReviewSource` and `ReviewWrites` against `CAMERATA_BFF_URL` (or the default BFF address),
//! the same data path the desktop app uses; there is no second one.
//!
//! The one thing that differs from the desktop: native dialogs and the clipboard. A browser
//! driven by a test has no dialog to click, so this build installs a
//! [`RecordingPlatform`](camerata_ui::platform::RecordingPlatform) and serves two routes beside
//! the page for the test to script its answers and read back what the app asked for:
//!
//! - `POST /__platform/script` with a [`Script`] (JSON): answers for the next dialogs and copies;
//! - `GET /__platform/calls`: every call so far, oldest first.
//!
//! The page's fonts come from the app itself, never the network (#1105): `GET /__fonts/<file>`
//! serves the bundled Inter and JetBrains Mono files and their OFL license files
//! (`camerata_ui::fonts`), and the page's `@font-face` rules name them.
//!
//! Only these routes exist: `/` (the page), `/ws` (the live connection), the two above,
//! `/__fonts/<file>` and `/__health`. Anything else is a 404.
//!
//! The review mount's page takes `?inspection=<id>` (#790): the lanes open on that inspection, as
//! #419's **Open** opens it in the desktop app, so an earlier one shows read only with **Open
//! latest**. Without it they show the latest.
//!
//! # The whole app (`--app`)
//!
//! `camerata-ui liveview --app` serves the whole desktop app instead, for the click-through tests
//! of whole flows (#757): the real [`AppShell`](crate::AppShell) the desktop window shows, so the
//! Projects home, the real `CockpitNav` with every in-project tab, the Inspection setup and its
//! live run, the results, the review shell and Settings, with the same contexts, chrome and
//! server reads. Only the desktop's launch side effects are left out (starting a server, the
//! clipboard bridge): the test starts the server, and the browser is the window. A screen a story
//! adds to the cockpit (a new `CockpitView` and its nav tab) is served here as soon as the
//! cockpit has it, with no change to this file: the nav is the route slot. The routes are the
//! ones above, so everything else is a 404 here too.
//!
//! The default mount (`--project <id>`) is unchanged. Both exist only with the
//! `liveview-review` feature, which no release build turns on.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
use camerata_ui::platform::{Call, RecordingPlatform, Script};
use camerata_ui_core::tree::export::Door;
use camerata_ui_core::viewer::ViewerCache;
use dioxus::prelude::*;
use dioxus_liveview::{axum_socket, interpreter_glue, LiveViewPool};

use super::palette::{PaletteRoot, PaletteSlot};
use super::review_shell::{OpenInspection, ReviewShellHost};
use super::scan::{AuditReportExportPanel, RuleHubRequest};
use super::stack::{StackRoot, StackSlot};
use super::tree::{DoorRequest, ShellRefresh};
use super::viewer::{ViewerHubOpen, ViewerRoot, ViewerSlot};
use crate::toast::{Toast, ToastHost};

/// The path of the live connection.
const WS_PATH: &str = "/ws";

/// What the page mounts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Mount {
    /// The review lanes of one project, and nothing else (the default).
    Review { project: String },
    /// The whole desktop app, from the Projects home (`--app`).
    App,
}

/// What `camerata-ui liveview` takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Options {
    pub mount: Mount,
    /// The port to bind on 127.0.0.1; 0 asks the system for a free one.
    pub port: u16,
}

/// Read `--project <id>` or `--app`, and `--port <n>`.
pub(crate) fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut project = None;
    let mut app = false;
    let mut port = 0u16;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--project" => {
                project = Some(it.next().ok_or("--project needs a project id")?.clone());
            }
            "--app" => app = true,
            "--port" => {
                port = it
                    .next()
                    .ok_or("--port needs a number")?
                    .parse()
                    .map_err(|e| format!("--port: {e}"))?;
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let mount = match (app, project) {
        (true, None) => Mount::App,
        (true, Some(_)) => return Err("--app serves every project: leave out --project".into()),
        (false, Some(project)) => Mount::Review { project },
        (false, None) => return Err("--project <id> or --app is required".into()),
    };
    Ok(Options { mount, port })
}

/// `camerata-ui liveview`: serve until killed. Prints `liveview listening on http://ADDR` once
/// the port is bound, so a test that asked for port 0 learns the real one. Returns an exit code.
pub(crate) fn run_cli(args: &[String]) -> i32 {
    let options = match parse_args(args) {
        Ok(o) => o,
        Err(message) => {
            eprintln!("camerata-ui liveview: {message}");
            eprintln!("usage: camerata-ui liveview (--project <id> | --app) [--port <n>]");
            return 2;
        }
    };
    let platform = Arc::new(RecordingPlatform::new());
    if camerata_ui::platform::install(platform.clone()).is_err() {
        eprintln!("camerata-ui liveview: a platform was already installed");
        return 1;
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("camerata-ui liveview: no runtime: {e}");
            return 1;
        }
    };
    runtime.block_on(async move {
        let addr = SocketAddr::from(([127, 0, 0, 1], options.port));
        let listener = match tokio::net::TcpListener::bind(addr).await {
            Ok(l) => l,
            Err(e) => {
                eprintln!("camerata-ui liveview: cannot bind {addr}: {e}");
                return 1;
            }
        };
        let bound = listener.local_addr().map_or(addr, |a| a);
        println!("liveview listening on http://{bound}");
        let app = router(options.mount, platform);
        match axum::serve(listener, app).await {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("camerata-ui liveview: {e}");
                1
            }
        }
    })
}

#[derive(Clone)]
struct Served {
    mount: Mount,
    pool: LiveViewPool,
    platform: Arc<RecordingPlatform>,
}

/// The whole route table, the same for both mounts. Nothing else is served.
pub(crate) fn router(mount: Mount, platform: Arc<RecordingPlatform>) -> Router {
    let served = Served {
        mount,
        pool: LiveViewPool::new(),
        platform,
    };
    Router::new()
        .route("/", get(page))
        .route(WS_PATH, get(live))
        .route("/__health", get(|| async { "ok" }))
        .route("/__platform/script", post(script))
        .route("/__platform/calls", get(calls))
        .route("/__fonts/{file}", get(font))
        .fallback(|| async { StatusCode::NOT_FOUND })
        .with_state(served)
}

/// The page's query: the inspection the review lanes open on (#790); none is the latest.
#[derive(Debug, Default, serde::Deserialize)]
struct PageQuery {
    #[serde(default)]
    inspection: Option<String>,
}

/// The live connection's path, carrying the page's inspection. The id is percent-encoded, so
/// whatever the address held, only letters, digits and `%` reach the page's script.
fn ws_path(inspection: Option<&str>) -> String {
    match inspection.map(str::trim).filter(|i| !i.is_empty()) {
        None => WS_PATH.to_string(),
        Some(id) => {
            let encoded: String = id
                .bytes()
                .map(|b| {
                    if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' {
                        (b as char).to_string()
                    } else {
                        format!("%{b:02X}")
                    }
                })
                .collect();
            format!("{WS_PATH}?inspection={encoded}")
        }
    }
}

/// The page: an empty mount point and the script that connects to `/ws`.
async fn page(State(served): State<Served>, Query(q): Query<PageQuery>) -> Html<String> {
    let title = match served.mount {
        Mount::Review { .. } => "Camerata review (liveview)",
        Mount::App => "Camerata (liveview, whole app)",
    };
    Html(format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>{title}</title><style>{}</style></head>\
         <body><div id=\"main\"></div>{}</body></html>",
        camerata_ui::fonts::font_face_css(camerata_ui::fonts::LIVEVIEW_PREFIX),
        interpreter_glue(&ws_path(q.inspection.as_deref()))
    ))
}

/// A bundled font or license file, from the binary. Any other name is a 404.
async fn font(axum::extract::Path(file): axum::extract::Path<String>) -> impl IntoResponse {
    match camerata_ui::fonts::asset(&file) {
        Some((content_type, bytes)) => (
            [
                (axum::http::header::CONTENT_TYPE, content_type),
                // The files never change within a build, so a page may keep them.
                (axum::http::header::CACHE_CONTROL, "public, max-age=3600"),
            ],
            bytes,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn live(
    ws: WebSocketUpgrade,
    State(served): State<Served>,
    Query(q): Query<PageQuery>,
) -> impl IntoResponse {
    let inspection = q.inspection.filter(|i| !i.trim().is_empty());
    ws.on_upgrade(move |socket| async move {
        let socket = axum_socket(socket);
        let _ = match served.mount {
            Mount::Review { project } => {
                served
                    .pool
                    .launch_with_props(socket, root, (project, inspection))
                    .await
            }
            Mount::App => served.pool.launch(socket, app_root).await,
        };
    })
}

async fn script(State(served): State<Served>, Json(script): Json<Script>) -> StatusCode {
    served.platform.script(script);
    StatusCode::NO_CONTENT
}

async fn calls(State(served): State<Served>) -> Json<Vec<Call>> {
    Json(served.platform.calls())
}

/// The root the pool launches for each connection: the project, and the inspection opened.
fn root((project_id, inspection): (String, Option<String>)) -> Element {
    rsx! { LiveviewApp { project_id, inspection } }
}

/// The root of the whole-app mount: the desktop window's own content.
fn app_root() -> Element {
    rsx! { crate::AppShell {} }
}

/// The review lanes and what they share, and nothing from the rest of the cockpit.
#[component]
fn LiveviewApp(project_id: String, inspection: Option<String>) -> Element {
    crate::loading::provide_loading_context();
    // The inspection the lanes show (#790), as #419's Open sets it; Open latest clears it.
    let opened = use_signal(|| inspection.clone());
    use_context_provider(|| OpenInspection(opened));
    // The toast stack the lanes push into ("Budget is now ...", "Copied the permalink").
    let toasts = use_signal(Vec::<Toast>::new);
    use_context_provider(|| toasts);
    // What the results screen provides to its lanes: the viewer, the stack and the palette (each
    // an overlay the lanes register a link with), and the two signals the export panel and the
    // lanes talk through (a door to a held row, and the counter that re-reads the shell).
    use_context_provider(|| Signal::new(ViewerCache::new()));
    use_context_provider(|| ViewerSlot(Signal::new(None)));
    use_context_provider(|| StackSlot(Signal::new(None)));
    let palette = use_context_provider(|| PaletteSlot(Signal::new(None)));
    // The desktop results view listens for Ctrl or Cmd K at the document (its review bridge) and
    // hands the chord to the palette's link; the lanes' shell registers that link here too.
    use_future(move || async move {
        loop {
            let mut listener = dioxus::document::eval(super::review::REVIEW_BRIDGE_JS);
            while let Ok(msg) = listener.recv::<serde_json::Value>().await {
                if let Some((key, mods, modal)) = super::review::parse_chord_message(&msg) {
                    super::palette::route_chord(Some(palette), &key, mods, modal);
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        }
    });
    let hub_open = use_signal(|| Option::<RuleHubRequest>::None);
    use_context_provider(|| ViewerHubOpen(hub_open));
    let door = use_signal(|| Option::<Door>::None);
    use_context_provider(|| DoorRequest(door));
    let refresh = use_signal(|| 0u32);
    use_context_provider(|| ShellRefresh(refresh));
    use_context_provider(super::export_gate::HeldRows::new);
    // The export panel posts the stored decisions, not a screen's draft: it starts with none.
    let dispositions = use_signal(HashMap::new);

    rsx! {
        style { dangerous_inner_html: crate::style::GLOBAL_CSS }
        div { class: "app-root", "data-liveview": "review",
            ReviewShellHost { project_id: project_id.clone(),
                div { class: "pane-empty",
                    "The flat view is the Queue of the desktop app. This build serves the review lanes only."
                }
            }
            // The export panel acts on the inspection the lanes show (#790): drawn afresh when
            // **Open latest** changes it, so its gate and its export never hold the other one's.
            for shown in std::iter::once(opened.read().clone()) {
                AuditReportExportPanel {
                    key: "{shown.as_deref().unwrap_or(\"latest\")}",
                    project_id: project_id.clone(),
                    dispositions,
                }
            }
        }
        StackRoot {}
        PaletteRoot {}
        ViewerRoot {}
        ToastHost {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn the_arguments_name_a_project_and_optionally_a_port() {
        assert_eq!(
            parse_args(&args(&["--project", "proj-1", "--port", "8123"])),
            Ok(Options {
                mount: Mount::Review {
                    project: "proj-1".into()
                },
                port: 8123
            })
        );
        assert_eq!(parse_args(&args(&["--project", "p"])).unwrap().port, 0);
        assert!(parse_args(&args(&[])).is_err());
        assert!(parse_args(&args(&["--project", "p", "--bogus"])).is_err());
        assert!(parse_args(&args(&["--project", "p", "--port", "x"])).is_err());
    }

    #[test]
    fn app_mounts_the_whole_app_and_takes_no_project() {
        assert_eq!(
            parse_args(&args(&["--app", "--port", "0"])),
            Ok(Options {
                mount: Mount::App,
                port: 0
            })
        );
        assert!(parse_args(&args(&["--app", "--project", "p"])).is_err());
    }

    #[test]
    fn the_page_hands_the_inspection_to_the_live_connection_and_nothing_else() {
        assert_eq!(ws_path(None), "/ws");
        assert_eq!(ws_path(Some("  ")), "/ws");
        assert_eq!(
            ws_path(Some("insp-proj-1-20261101-e174")),
            "/ws?inspection=insp-proj-1-20261101-e174"
        );
        // Whatever the address held, only letters, digits, `-`, `_` and `%` reach the script.
        assert_eq!(
            ws_path(Some("a\"+x</script>")),
            "/ws?inspection=a%22%2Bx%3C%2Fscript%3E"
        );
    }
}
