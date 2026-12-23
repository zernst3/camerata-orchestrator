//! Camerata — the Enterprise Cockpit (Dioxus DESKTOP).
//!
//! The architect's control surface: brownfield onboarding (scan → propose a starter
//! ruleset → audit → arm), findings triage, routines, and the local workspace. The
//! desktop shell launches the Axum BFF (`camerata-server`) as a SUBPROCESS (or reuses a
//! healthy one already on the port — see `server_process`) and talks to it over
//! localhost HTTP — the same server that runs in the cloud, so the UI has no compile
//! dependency on the backend crates and never calls them in-process for cockpit data.
//!
//! Run it with:
//!     cargo run -p camerata-ui
//! or build the packaged Mac app, `Camerata.app`, with `scripts/build-app.sh` (#1184; the
//! `packaged` module holds what differs when it runs from the bundle).
//! (or `dx serve` from crates/ui if you have the Dioxus CLI and prefer hot-reload).
//!
//! The review gallery (static pages from fixtures, no window) is this binary's `gallery` subcommand:
//!     cargo run -p camerata-ui -- gallery <out dir>

use camerata_ui::desktop_chrome::{self, CLIPBOARD_SHIM_SCRIPT, GOOGLE_FONTS_LINK};

mod agent_activity;
mod bombe_bg;
mod build_guard;
mod chat;
#[cfg(test)]
mod chat_ui_tests;
/// #788: real-component click tests, shared (mount, scripted folder dialog, click by mark).
#[cfg(test)]
mod click_harness;
mod cockpit;
mod credentials;
mod delete_project_ui;
mod delivery_notice;
mod design;
mod features;
mod gallery;
pub mod loading;
pub mod md;
mod packaged;
mod provider_safety;
mod readiness_gate;
mod routines;
mod run_hold_notice;
mod server_process;
mod source_ui;
mod style;
mod terminal;
mod test_harness;
mod toast;
mod vcs_settings;
mod walkthrough;
mod workspace;

use dioxus::prelude::*;

/// Where the BFF subprocess binds by default, and so the URL the cockpit fetches from. The desktop
/// shell talks to this local server over HTTP (the same server that runs in the
/// cloud later); the UI never calls the backend crates in-process for cockpit data.
pub const BFF_ADDR: &str = "127.0.0.1:8787";

/// The address the app starts or attaches to its server on: `CAMERATA_SERVER_ADDR` when set (an
/// inspection on its own address, beside a dev server on the default one; #566), else
/// [`BFF_ADDR`].
pub fn bff_addr() -> String {
    server_process::bff_addr_from(
        std::env::var(server_process::SERVER_ADDR_ENV)
            .ok()
            .as_deref(),
        BFF_ADDR,
    )
}

/// The BFF base URL the cockpit's HTTP helpers talk to: `http://` and [`bff_addr`]. Tests override
/// it via `CAMERATA_BFF_URL` to point a helper at a mock server (wiremock). Network helpers call
/// this, never a fixed address, so they are testable and follow the address the app runs on. (The
/// override is process-global env, so mock-server tests that set it should not run concurrently
/// with other helpers that read it — keep such tests narrowly scoped.)
pub fn bff_base() -> String {
    std::env::var("CAMERATA_BFF_URL").unwrap_or_else(|_| format!("http://{}", bff_addr()))
}

fn main() {
    // `cargo run -p camerata-ui -- gallery <out dir>` writes the review gallery's static pages and
    // never opens the cockpit window; with no arguments the app launches as always.
    let args: Vec<String> = std::env::args().skip(1).collect();
    // `camerata-ui liveview --project <id>` (feature `liveview-review`) serves the review lanes to a
    // browser on localhost, for the click-through tests (review UI spec section 13).
    #[cfg(feature = "liveview-review")]
    if args.first().map(String::as_str) == Some("liveview") {
        std::process::exit(cockpit::liveview::run_cli(&args[1..]));
    }
    if let gallery::Launch::Gallery(rest) = gallery::route(&args) {
        std::process::exit(gallery::run_cli(&rest));
    }
    // Auto-load the gitignored .env at the repo root (and any parent), so the
    // GitHub token etc. are inherited by the spawned BFF without exporting them.
    // Run from the repo dir (`cargo run -p camerata-ui`) so `.env` is found. It sets the
    // documented names only.
    let from_file = dotenvy::dotenv_iter().into_iter().flatten();
    let (allowed, left_out) =
        camerata_api_types::env_file::documented_part(from_file.map_while(Result::ok));
    let _ = dotenvy::from_read(allowed.as_bytes());
    if let Some(message) = camerata_api_types::env_file::left_out_message(left_out) {
        eprintln!("{message}");
    }
    // Set the OS window title, install a native menu bar, and inject a
    // clipboard-shim script.  See the individual items and `app_menu_bar` for
    // rationale.  The decision note is at
    // docs/decisions/2026-06-24_desktop_clipboard.md.
    use dioxus::desktop::{Config, WindowBuilder, WindowCloseBehaviour};
    dioxus::LaunchBuilder::desktop()
        .with_cfg(
            Config::new()
                .with_menu(desktop_chrome::app_menu_bar())
                .with_window(WindowBuilder::new().with_title("Camerata Orchestrator"))
                // Ensure closing the window CLOSES it (does not hide it — the macOS
                // default for Dioxus when not set explicitly is WindowHides, which
                // keeps the process alive and the BFF subprocess bound on :8787).
                .with_close_behaviour(WindowCloseBehaviour::WindowCloses)
                // Ensure the process exits when the last window closes.  The
                // server_process exit watchdog notices the app is gone and SIGTERMs
                // the spawned BFF, so the :8787 bind is released within ~a second.
                // Without this, a hidden window keeps the process (and the stale
                // server) alive to shadow the freshly-built one on the next `cargo run`.
                .with_exits_when_last_window_closes(true)
                // Google Fonts for "Courier Prime" (title/mono) and "Inter" (sans body),
                // followed by the JS shim for Cmd-C / Cmd-X / Cmd-A.
                // See docs/decisions/2026-06-24_desktop_clipboard.md for the shim rationale.
                .with_custom_head(format!("{GOOGLE_FONTS_LINK}\n{CLIPBOARD_SHIM_SCRIPT}")),
        )
        .launch(App);
}

/// Root. Injects the global stylesheet, stands up the BFF subprocess once, and shows the
/// Enterprise Cockpit.
#[component]
fn App() -> Element {
    // Stand up the BFF once, as a SUBPROCESS (Phase G), so the desktop shell talks to
    // the exact same HTTP server that will run in the cloud — without the UI compiling
    // against the server crate.  `ensure_server_running` reuses a healthy BFF already
    // on :8787 (e.g. a standalone `camerata-server`), otherwise spawns the resolved
    // binary, waits for /api/health, and reclaims the port from unhealthy squatters
    // (the old PORT-TAKEOVER retry loop, preserved in `server_process`).  The runtime
    // lives only for the launch sequence; the guard is parked for the app's lifetime
    // and the spawned child is SIGTERMed on app exit by the watchdog subprocess
    // (tao exits via `process::exit`, so Drop alone would leak the server).
    // The macOS clipboard bridge: Cmd-C/X/V handled via page JS + Rust +
    // pbcopy/pbpaste, independent of the (historically unreliable) native
    // menu/responder-chain dispatch. No-op on other platforms. See
    // desktop_chrome::use_clipboard_bridge and
    // docs/design/2026-07-28_desktop-copy-paste-fix.md.
    desktop_chrome::use_clipboard_bridge();

    // Self-driving clipboard diagnostic: `CAMERATA_CLIPBOARD_PROBE=1 cargo run
    // -p camerata-ui` mechanically exercises Cmd-C/V/X/A inside the LIVE
    // cockpit and prints a PROBE RESULT verdict. No-op without the env var.
    camerata_ui::clipboard_probe::arm_if_requested();

    use_hook(|| {
        std::thread::spawn(|| match tokio::runtime::Runtime::new() {
            Ok(rt) => rt.block_on(async {
                let mut cfg = server_process::ServerLaunchConfig::for_addr(&bff_addr());
                // A packaged app opened from Finder has the minimal system PATH; its server gets
                // the usual install folders added (#1184, `packaged::server_env`).
                // It also starts the server in the checkout it was built from, not in `/`.
                let is_packaged = packaged::running_packaged();
                cfg.extra_env.extend(packaged::server_env(is_packaged));
                cfg.current_dir = packaged::server_dir(
                    is_packaged,
                    packaged::built_checkout().as_deref(),
                    std::path::Path::is_dir,
                );
                match server_process::ensure_server_running(&cfg).await {
                    Ok(guard) => server_process::hold_for_app_lifetime(guard),
                    // ensure_server_running already exhausted the takeover retries;
                    // its error carries the loud FATAL banner.  Print and give up —
                    // the cockpit will show its connection-health toasts.
                    Err(e) => eprintln!("{e}"),
                }
            }),
            Err(e) => eprintln!("[camerata-ui] could not start BFF launcher runtime: {e}"),
        });
    });

    rsx! { AppShell {} }
}

/// Everything the window shows once the launch side effects are under way: the shared contexts,
/// the global chrome, and the cockpit behind the build guard. Split from `App` so a test can mount
/// it (and prove the guard wraps the cockpit) without starting a server.
#[component]
fn AppShell() -> Element {
    // Global ref-counted in-flight loading count.  Any component or async
    // helper that holds a `loading::LoadingGuard` for its duration
    // increments this; the background Bombe machine watches it and activates
    // animations while count > 0.  Provided BEFORE the BombeBg mount so the
    // context is available when BombeBg first renders.
    loading::provide_loading_context();

    // App-wide toast stack, shared via context so any component can push
    // notifications/errors. The ConnectionWatcher below seeds it from the
    // integration health probe.
    let toasts = use_signal(Vec::<toast::Toast>::new);
    use_context_provider(|| toasts);

    // Ask-a-finding (#54): lifted to App so both CockpitApp (writer, inside
    // CockpitShell) and ChatBubble (reader, sibling of CockpitShell) share the
    // same signal. CockpitApp detects this via `try_consume_context` and skips
    // its own `use_context_provider` call when the parent already provides it.
    // Which cockpit screen is showing (projects home or inside a project), lifted here so the chat
    // bubble knows whether a project is open on screen. CockpitShell reads this same signal.
    let screen = use_signal(|| cockpit::CockpitScreen::Projects);
    use_context_provider(|| screen);

    let ask_finding = use_signal(|| Option::<chat::FindingContext>::None);
    use_context_provider(|| ask_finding);

    // Governance rules catalog (the chat assistant's Layer-2 context) fetched ONCE at app scope
    // and shared via context, so it is available to the chat anywhere in the app and SURVIVES
    // the ChatBubble mounting/unmounting. Previously each ChatBubble fetched its own copy, so it
    // re-loaded on every open and could sit stuck on "Governance rules catalog (loading…)".
    let rules_catalog = use_resource(chat::fetch_rules_catalog);
    use_context_provider(|| rules_catalog);

    // OpenRouter provider-safety policy (Pass 2): one shared signal, fetched once here and
    // written by both the settings toggle (credentials.rs) and every provider picker
    // instance, so the global banner below can never see a stale/disagreeing value.  See
    // provider_safety::provide_provider_policy_context and
    // docs/design/2026-07-28_openrouter-provider-safety.md §3/§4.
    provider_safety::provide_provider_policy_context();

    rsx! {
        // Global stylesheet, injected as a raw <style> so it works identically on
        // desktop without the asset pipeline. Keeps the whole look in one place.
        style { dangerous_inner_html: style::GLOBAL_CSS }

        // The always-visible testing-mode warning (design doc §4). Mounted as a top-level
        // sibling of app-root — NOT nested inside any per-screen component — so it is
        // genuinely global chrome: it renders (or doesn't) identically no matter which
        // cockpit view/tab is active, and its fixed positioning + z-index (see
        // `.testing-mode-banner` in style.rs) keep it above everything else, including the
        // Bombe background and the app shell. Non-dismissible: it has no close affordance,
        // only reading `safe_mode` turning back on makes it disappear.
        provider_safety::TestingModeBanner {}

        // The Bombe machine background — fixed full-viewport layer at z-index 0,
        // pointer-events:none.  Activates .bombe-running (animations, higher opacity)
        // while the global loading count > 0.  Mounted BEFORE app-root so it paints
        // below the app shell (z-index 1).
        bombe_bg::BombeBg {}

        // The cockpit and its floating panels show only when the server answering on the BFF
        // address is from the same build as this app (build_guard).
        build_guard::BuildGuard { ui_build: build_guard::UI_COMMIT.map(str::to_string),
            div { class: "app-root",
                // Watches connection health and pushes warning/error toasts; renders nothing.
                toast::ConnectionWatcher {}
                // Drains the server-side event-ingest feed (tracker/deploy) into toasts.
                toast::NotificationPoller {}
                cockpit::CockpitShell {}
            }
            // The toast stack is a SEPARATE top-layer overlay — a sibling of app-root,
            // position:fixed, pointer-events:none on the layer (so it never blocks the
            // UI behind it) with pointer-events:auto on each toast.
            toast::ToastHost {}
            // The research chat bubble: a floating, always-available AI scratchpad.
            // Receives the ask-a-finding signal: when any FindingsTable row's "Ask AI"
            // button fires, it writes a FindingContext here and the panel auto-opens
            // in Project mode focused on that finding.
            chat::ChatBubble {
                finding: ask_finding(),
                project_open: screen() == cockpit::CockpitScreen::InProject,
            }
            // The in-app terminal: a floating PTY-backed shell panel with tab support.
            // FAB sits to the LEFT of the chat FAB so both are reachable without overlap.
            terminal::TerminalBubble {}
        }
    }
}

#[cfg(test)]
mod key_semantics_tests;
