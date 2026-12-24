//! Watch the server while the app is open and start it again when it is gone.
//!
//! The screen keeps the decisions the server has not stored, so the app must not be closed to get the
//! server back. The rules:
//!   - Gone means that the app's own server ended or that nothing answers on the address. A server
//!     that is only slow is left alone.
//!   - One copy of the app starts it: the one that started the last server, or any other copy once
//!     that one has closed. When several start one at the same moment, the lock on the data folder
//!     lets one through ([`camerata_api_types::server_lock`]) and all of them use it.
//!   - A server a person started or stopped is not started again by itself. One of another build or on
//!     other folders is not competed with, and one a person started is not stopped either.
//!   - Starts come at growing pauses. After [`STARTS`] in a row, or [`STARTS_AN_HOUR`], only the button
//!     starts one.
//!   - A server program that was replaced while the app is open is stopped again: the app and its
//!     server must be of one build.
//!
//! The new server treats an inspection that was running as it does after a restart of the app: it is
//! interrupted, and only the reviewer goes on with it.

use std::time::{Duration, Instant};

use camerata_api_types::{process_alive, server_lock};

use crate::port_holder;
use crate::server_line::Line;
use crate::server_process::{
    decide_reuse_or_spawn, ensure_server_running, is_held, try_to_start, LaunchDecision,
    ServerGuard, ServerLaunchConfig, Started, When, KEEP_OPEN,
};

/// How many starts in a row, with no steady run in between, before the app stops trying.
const STARTS: u32 = 5;

/// How many starts by itself within [`Pace::hour`], steady runs or not, before the app stops trying.
const STARTS_AN_HOUR: usize = 10;

/// How many looks a server may be silent before the app asks what is on its address: a busy one
/// misses a look now and then.
const SILENT_LOOKS: u32 = 10;

const STARTING: &str = "The Camerata server stopped. The app is starting it again. Decisions that \
                        are not stored yet are kept here and sent when it answers.";
const GAVE_UP: &str = "The Camerata server is not running and could not be started again. Keep \
                       this window open: decisions that are not stored yet are only kept here. \
                       Free some memory and disk space, then press Start again.";
const KEEPS_STOPPING: &str = "The Camerata server keeps stopping. The app started it again ten \
                              times within an hour and does not go on by itself. Keep this window \
                              open: decisions that are not stored yet are only kept here. Press \
                              Start again to go on.";
const REPLACED: &str = "The Camerata server program on this computer is now another version than \
                        this window, so the app stopped it again and sent it nothing. Keep this \
                        window open: decisions that are not stored yet are only kept here. Put \
                        the server program of this version back, then press Start again. If you \
                        cannot, write those decisions down, then close the app and open it again.";
const STOPPED: &str =
    "The Camerata server was stopped outside this window. Keep this window open: \
                       decisions that are not stored yet are only kept here. Press Start again to \
                       go on.";
const OTHER_COPY: &str = "The Camerata server is gone. The other open copy of Camerata started it \
                          and starts it again. Keep this window open: decisions that are not \
                          stored yet are only kept here. If this line stays, press Start again.";
const OTHER_SERVER: &str = "A Camerata server of another version or on another data folder is on \
                            this app's address now. Decide nothing here until it is gone: quit it, \
                            then press Start again.";

/// How long the watch waits for what.
pub struct Pace {
    /// Between two looks at the server.
    pub look: Duration,
    /// After the first start. It doubles with each further one.
    pub pause: Duration,
    /// A server that ran this long is steady: the count of starts begins again.
    pub steady: Duration,
    /// The time over which [`STARTS_AN_HOUR`] counts.
    pub hour: Duration,
}

impl Pace {
    pub const APP: Self = Self {
        look: Duration::from_secs(2),
        pause: Duration::from_secs(2),
        steady: Duration::from_secs(60),
        hour: Duration::from_secs(60 * 60),
    };
}

/// Start the server, or use the one that runs, and keep one running for as long as this is polled.
/// The module docs have the rules. It ends only when the app opened onto a server it refuses:
/// `BuildGuard` shows that one, and the app has to be opened again.
pub async fn keep_server_running(cfg: &ServerLaunchConfig, line: &Line, pace: &Pace) {
    let _watched = line.watched();
    let started = ensure_server_running(cfg, line).await;
    // The last start of this app failed, so the next one is this app's too.
    let mut failed = started.is_err();
    let mut starts = 0;
    let mut guard = match started {
        Ok(guard) => guard,
        Err(e) => {
            eprintln!("{e}");
            if !line.asks() {
                return;
            }
            if !is_held(&cfg.addr) {
                starts = STARTS;
            }
            ServerGuard::reused()
        }
    };
    let mut last_start = Instant::now();
    let mut by_itself: Vec<Instant> = Vec::new();
    let mut silent = 0;
    loop {
        let asked = tokio::time::timeout(pace.look, line.start.notified())
            .await
            .is_ok();
        let lost = line.lost();
        match decide_reuse_or_spawn(&cfg.base_url(), &cfg.expected).await {
            LaunchDecision::ReuseExisting => {
                if guard.child_exited() {
                    guard = ServerGuard::reused();
                }
                if last_start.elapsed() >= pace.steady {
                    starts = 0;
                }
                (failed, silent) = (false, 0);
                line.let_go(lost);
                line.clear();
                continue;
            }
            LaunchDecision::Refuse(_) => {
                line.hold(true);
                // The app's own one is there since the launch, and the mismatch screen shows it.
                if guard.child_exited() {
                    line.ask(OTHER_SERVER);
                }
                continue;
            }
            LaunchDecision::SpawnNew => {}
        }
        if !guard.child_exited() {
            silent += 1;
            if let Some(pid) = guard.pid().filter(|_| silent >= SILENT_LOOKS) {
                line.say(format!(
                    "The Camerata server does not answer. It may be busy with an inspection, so \
                     the app waits for it and does not stop it. {KEEP_OPEN} If it never answers, \
                     quit {} (process {pid}) yourself.",
                    crate::server_process::SERVER_BIN_NAME
                ));
            }
            continue;
        }
        if is_held(&cfg.addr) {
            let listeners = port_holder::listeners(&cfg.addr);
            let holder = listeners.iter().find(|l| l.on_our_address);
            // One on every address of this machine leaves room for ours.
            if holder.is_some() || listeners.is_empty() {
                silent += 1;
                let too_long = silent >= SILENT_LOOKS && !line.asks();
                if holder.is_some_and(|l| !l.is_server()) || too_long || asked {
                    // Waits for a server that works, and names another program.
                    match try_to_start(cfg, line, When::WhileOpen).await {
                        Ok(Started::Up(found)) => guard = found,
                        Ok(Started::Unfit(unfit)) => {
                            starts = STARTS;
                            send_away(unfit, line);
                        }
                        Ok(Started::No) | Err(_) => {}
                    }
                }
                continue;
            }
        }
        // It is gone, and the next one on its address may be anybody's.
        line.hold(true);
        silent = 0;
        let pause = pace.pause * 2_u32.pow(starts) / 2;
        by_itself.retain(|start| start.elapsed() < pace.hour);
        if asked {
            starts = 0;
            by_itself.clear();
        } else if starts >= STARTS {
            if !line.asks() {
                line.ask(GAVE_UP);
            }
            continue;
        } else if let Some(why) = not_ours_to_start(&mut guard).filter(|_| !failed) {
            line.ask(why);
            continue;
        } else if starts > 0 && last_start.elapsed() < pause {
            continue;
        } else if by_itself.len() >= STARTS_AN_HOUR {
            starts = STARTS;
            line.ask(KEEPS_STOPPING);
            continue;
        } else {
            by_itself.push(Instant::now());
        }
        line.say(STARTING);
        starts += 1;
        let started = try_to_start(cfg, line, When::WhileOpen).await;
        failed = !matches!(started, Ok(Started::Up(_)));
        guard = match started {
            Ok(Started::Up(found)) => found,
            Ok(Started::Unfit(unfit)) => {
                starts = STARTS;
                send_away(unfit, line);
                ServerGuard::reused()
            }
            Ok(Started::No) => ServerGuard::reused(),
            // The line has the reason, and what to do about it.
            Err(e) => {
                eprintln!("{e}");
                starts = STARTS;
                ServerGuard::reused()
            }
        };
        last_start = Instant::now();
    }
}

/// Stop a server this app started and must not use, and say so.
fn send_away(unfit: ServerGuard, line: &Line) {
    drop(unfit);
    line.ask(REPLACED);
}

/// Why this app does not start the next server by itself, or `None` when it does.
fn not_ours_to_start(guard: &mut ServerGuard) -> Option<&'static str> {
    // The server ends without an error only when it is told to stop.
    if let Some(status) = guard.exit_status() {
        return status.success().then_some(STOPPED);
    }
    match server_lock::path().and_then(|path| server_lock::started_by(&path)) {
        None => Some(STOPPED),
        Some(app) if app != std::process::id() && process_alive::is_alive(app) => Some(OTHER_COPY),
        Some(_) => None,
    }
}

#[cfg(all(test, unix))]
#[path = "server_watch_tests.rs"]
mod tests;
