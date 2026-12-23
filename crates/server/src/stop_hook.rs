//! The server's stop: what it does when it is told to end (#867).
//!
//! Every child the server starts leads a process group of its own, so a terminal's Ctrl+C or
//! hangup and the app's SIGTERM reach the server alone. The server ends with
//! `std::process::exit`, which runs no destructors, so no dropped child stops its tree: the hook
//! stops every tree itself first. A child that ignores SIGTERM is killed only after
//! [`camerata_process_tree::STOP_GRACE`], so the app waits longer than that before it kills its
//! server (`crates/ui/src/server_process.rs`). A SIGKILL of the server cannot be caught and is
//! not covered.

/// Take over Ctrl+C, SIGTERM and SIGHUP (a closed terminal): end the in-flight `claude` calls,
/// stop every child's process tree and exit. A SIGHUP ignored at start (`nohup`) stays ignored.
/// The handlers are installed before this returns. Call it from inside a tokio runtime.
pub fn install() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        // Read before a handler would replace an ignored SIGHUP.
        let hangup_ignored = camerata_sighup_probe::sighup_ignored() == Some(true);
        let mut interrupt = signal(SignalKind::interrupt()).ok();
        let mut terminate = signal(SignalKind::terminate()).ok();
        let mut hangup = if hangup_ignored {
            None
        } else {
            signal(SignalKind::hangup()).ok()
        };
        tokio::spawn(async move {
            let name = tokio::select! {
                () = heard(&mut interrupt) => "SIGINT",
                () = heard(&mut terminate) => "SIGTERM",
                () = heard(&mut hangup) => "SIGHUP",
            };
            stop_and_exit(name);
        });
    }
    #[cfg(not(unix))]
    tokio::spawn(async {
        let _ = tokio::signal::ctrl_c().await;
        stop_and_exit("Ctrl+C");
    });
}

/// The next delivery of `signal`; never, for a signal that is not listened for.
#[cfg(unix)]
async fn heard(signal: &mut Option<tokio::signal::unix::Signal>) {
    if let Some(signal) = signal {
        if signal.recv().await.is_some() {
            return;
        }
    }
    std::future::pending().await
}

/// End the in-flight `claude` calls, stop every tree and exit.
fn stop_and_exit(name: &str) -> ! {
    use std::io::Write;
    crate::llm::kill_inflight_claude();
    camerata_process_tree::stop_every_tree(camerata_process_tree::STOP_GRACE);
    // Written after the stop and with the error ignored: after a hangup the terminal is gone,
    // and `println!` panics when it cannot write.
    let _ = writeln!(std::io::stdout(), "camerata-server: stopped on {name}");
    std::process::exit(0);
}
