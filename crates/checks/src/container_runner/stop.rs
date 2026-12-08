//! Stopping a phase: its container is removed however the phase ends early, and the copy's size
//! is watched while it runs.
//!
//! Killing the container command line does not stop the container: the engine runs it on the
//! command line's behalf, and `--rm` removes it only once its command ends. So a phase that ends
//! early must remove its container by name:
//! - at its timeout or past the copy size cap, the runner removes it and says so in the sentence;
//! - when the check itself is dropped mid-phase (an operator stop, a forced stop, a task abort,
//!   the app quitting while the runtime still runs) or panics, [`RemoveOnDrop`] asks for the
//!   removal from its own thread, because a dropped future can no longer await anything.
//!
//! A process killed outright (power loss, `kill -9`) runs no code at all; HARDENING.md section 5
//! lists that as an open item with the command that finds what it left.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::copy::dir_size;
use super::process::{CliInvocation, ContainerCli};

/// How often the copy's size is measured while a phase runs. A step can write for up to this
/// long past the cap before it is stopped.
pub(super) const COPY_SIZE_POLL: Duration = Duration::from_secs(1);

/// Removes the named container when dropped while armed. The runner arms one per phase and
/// disarms it once the phase's command line has ended on its own (`--rm` then removes the
/// container) or once it has removed the container itself.
pub(super) struct RemoveOnDrop {
    armed: Option<(Arc<dyn ContainerCli>, CliInvocation, String)>,
}

impl RemoveOnDrop {
    pub(super) fn new(cli: Arc<dyn ContainerCli>, inv: CliInvocation, name: String) -> Self {
        Self {
            armed: Some((cli, inv, name)),
        }
    }

    /// The container needs no removal from here.
    pub(super) fn disarm(&mut self) {
        self.armed = None;
    }
}

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let Some((cli, inv, name)) = self.armed.take() else {
            return;
        };
        // Its own thread and runtime: the runtime that dropped the phase may be shutting down,
        // and a task spawned on it then would never run.
        let thread_name = name.clone();
        let spawned = std::thread::Builder::new()
            .name("camerata-container-remove".to_string())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(e) => {
                        log_not_removed(&inv.program, &name, &e.to_string());
                        return;
                    }
                };
                if let Err(why) = runtime.block_on(cli.remove(&inv, &name)) {
                    log_not_removed(&inv.program, &name, &why);
                }
            });
        if let Err(e) = spawned {
            tracing::warn!(
                container = %thread_name,
                error = %e,
                "a stopped container check could not start removing its container"
            );
        }
    }
}

fn log_not_removed(program: &str, name: &str, why: &str) {
    tracing::warn!(
        container = %name,
        error = %camerata_secrets::model_input::redact_for_model(why),
        "a stopped container check's container could not be removed: remove it with `{program} \
         rm -f {name}`"
    );
}

/// Why the size watch stopped a phase.
pub(super) enum SizeStop {
    /// The copy held this many bytes, past the cap.
    Over(u64),
    /// The copy's size could not be read (fail closed: an unread size is never taken as small).
    Unreadable(String),
}

/// Measure the copy at `dir` every `poll` until it holds more than `cap` bytes or cannot be
/// measured. Never returns while the copy stays under the cap: the runner races it against the
/// phase.
pub(super) async fn watch_copy_size(dir: PathBuf, cap: u64, poll: Duration) -> SizeStop {
    loop {
        let measured = dir.clone();
        match tokio::task::spawn_blocking(move || dir_size(&measured)).await {
            Ok(Ok(size)) if size > cap => return SizeStop::Over(size),
            Ok(Ok(_)) => {}
            Ok(Err(e)) => return SizeStop::Unreadable(e.to_string()),
            Err(e) => return SizeStop::Unreadable(e.to_string()),
        }
        tokio::time::sleep(poll).await;
    }
}
