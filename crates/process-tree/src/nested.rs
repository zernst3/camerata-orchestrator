//! A process that is itself inside another process's tree (#867).
//!
//! The gateway is the MCP server of the lead agent: the lead's `claude` starts it, so it is in
//! the lead's process group. Its delegates start through the process tree too, each in a group
//! of its own, which the lead's stop cannot see. So the gateway stops its own trees when the
//! lead's stop reaches it (SIGTERM to the lead's group) and when its input ends (the lead is
//! gone). The lead's stop gives the group [`crate::STOP_GRACE`]; this stop uses the shorter
//! [`crate::NESTED_STOP_GRACE`], so it ends before the outer SIGKILL.

use std::future::Future;
use std::io;

use crate::{stop_every_tree, NESTED_STOP_GRACE};

/// Run `serving` (for an MCP server: until its input ends) until it ends or SIGTERM arrives,
/// then stop every tree this process started ([`stop_every_tree`] with
/// [`NESTED_STOP_GRACE`]). The output of `serving`, or `None` when SIGTERM ended it; the caller
/// then exits (143 is the shell's code for SIGTERM). Refuses when SIGTERM cannot be listened
/// for, rather than serve without a stop.
#[cfg(unix)]
pub async fn serve_until_stopped<F: Future>(serving: F) -> io::Result<Option<F::Output>> {
    use tokio::signal::unix::{signal, SignalKind};
    let mut terminate = signal(SignalKind::terminate())?;
    let ended = tokio::select! {
        out = serving => Some(out),
        _ = terminate.recv() => None,
    };
    // Blocks this thread for at most the grace: the process is about to exit.
    stop_every_tree(NESTED_STOP_GRACE);
    Ok(ended)
}

/// Off unix there are no trees to stop (every start refuses), so this only serves.
#[cfg(not(unix))]
pub async fn serve_until_stopped<F: Future>(serving: F) -> io::Result<Option<F::Output>> {
    let out = serving.await;
    stop_every_tree(NESTED_STOP_GRACE);
    Ok(Some(out))
}
