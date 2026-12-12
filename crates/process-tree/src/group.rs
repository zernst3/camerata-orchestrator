//! The process group of one started child, and the list of every live group in this process.
//!
//! The list exists for [`stop_every_tree`]: an exit through `std::process::exit` (the server's
//! and the command line's stop paths) runs no destructors, so no [`crate::TreeChild`] is
//! dropped and only a list kept here can reach the groups still running.
//!
//! When a group id may be signalled: while the group's leader has not been reaped, the system
//! cannot hand its id out again, so a signal reaches only this tree. Once the leader is reaped,
//! the id stays reserved only while the group still has members (POSIX: a group id is not
//! reused while the group exists). So after the reap a signal goes only after a probe (signal
//! 0) has found members, and the group is forgotten as soon as a probe finds none. The one gap:
//! the last member ends between a probe and the next signal, and in that instant the system
//! hands the same number to a new process that leads a group of its own.

use std::io;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How often a stop looks whether the rest of a group has ended during its grace.
const DRAIN_POLL: Duration = Duration::from_millis(20);

/// Every live group of this process, and whether [`stop_every_tree`] has run.
struct Live {
    groups: Vec<i32>,
    stopping: bool,
}

static LIVE: Mutex<Live> = Mutex::new(Live {
    groups: Vec::new(),
    stopping: false,
});

/// The list, also after a panic elsewhere held its lock: a stop must still reach every group.
fn live() -> MutexGuard<'static, Live> {
    LIVE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Stop every live process group this process started and refuse every start after it. For an
/// exit that runs no destructors (`std::process::exit`); call it right before the exit.
///
/// Each group gets SIGTERM (and SIGCONT, so a process stopped on the terminal handles it), then
/// up to `grace` to end, then SIGKILL. The grace lets a process inside a group stop the trees of
/// its own (the gateway stops its delegates' trees on SIGTERM). The call blocks for at most
/// `grace`. Returns how many groups were signalled.
pub fn stop_every_tree(grace: Duration) -> usize {
    let groups = {
        let mut live = live();
        live.stopping = true;
        std::mem::take(&mut live.groups)
    };
    for &id in &groups {
        let _ = stop_signals(id);
    }
    let deadline = Instant::now() + grace;
    let mut left = groups.clone();
    loop {
        left.retain(|&id| has_members(id));
        if left.is_empty() || Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(DRAIN_POLL);
    }
    for &id in &left {
        let _ = signal(id, Sig::Kill);
    }
    groups.len()
}

/// The process group a started child leads.
#[derive(Debug)]
pub(crate) struct Group {
    id: i32,
}

#[derive(Debug, Clone, Copy)]
enum Sig {
    Kill,
    Term,
    Cont,
}

impl Group {
    /// Record the group `child` leads (its id is the child's pid: `process_group(0)`). Refuses,
    /// and kills the group, when the child has no pid or [`stop_every_tree`] has run.
    #[cfg(unix)]
    pub(crate) fn register(child: &tokio::process::Child) -> io::Result<Self> {
        let Some(id) = child.id().and_then(|pid| i32::try_from(pid).ok()) else {
            // A child that was never waited on always has its pid; without one its group cannot
            // be stopped later. The caller drops the child, which kills it (kill_on_drop).
            return Err(io::Error::other(
                "the child had no process id right after it started, so its process group \
                 could not be stopped later; it was not left running",
            ));
        };
        let mut live = live();
        if live.stopping {
            drop(live);
            let _ = signal(id, Sig::Kill);
            return Err(io::Error::other(
                "the app is stopping, so no new child process is left running",
            ));
        }
        live.groups.push(id);
        Ok(Self { id })
    }

    /// The start of a stop: SIGTERM to the whole group, then SIGCONT, so a process stopped on
    /// the terminal (a read of `/dev/tty` from a background group) wakes to handle it. The
    /// SIGTERM's result.
    pub(crate) fn stop(&self) -> io::Result<()> {
        stop_signals(self.id)
    }

    /// SIGKILL to the whole group.
    pub(crate) fn kill(&self) -> io::Result<()> {
        signal(self.id, Sig::Kill)
    }

    /// End what is left of the group, without blocking the caller: when the probe finds members,
    /// SIGTERM them and let a thread give them until `deadline`, then SIGKILL. The receiver
    /// fires when the group is done; `None` when nothing was left. Dropping the receiver changes
    /// nothing: the thread still finishes the stop.
    pub(crate) fn drain(self, deadline: Instant) -> Option<tokio::sync::oneshot::Receiver<()>> {
        if !has_members(self.id) {
            self.forget();
            return None;
        }
        let _ = self.stop();
        let (done, finished) = tokio::sync::oneshot::channel();
        let id = self.id;
        let started = std::thread::Builder::new()
            .name(format!("camerata-tree-stop-{id}"))
            .spawn(move || {
                self.drain_blocking(deadline);
                let _ = done.send(());
            });
        match started {
            Ok(_) => Some(finished),
            Err(_) => {
                // No thread could start: nothing is left to finish the stop later, so end the
                // group now rather than leave it running.
                let _ = signal(id, Sig::Kill);
                forget_id(id);
                None
            }
        }
    }

    /// End what is left of the group, blocking: SIGTERM when the probe finds members, then wait
    /// until none are left or `deadline` passes, then SIGKILL. The group is forgotten after.
    pub(crate) fn drain_blocking(self, deadline: Instant) {
        if has_members(self.id) {
            let _ = self.stop();
        }
        loop {
            if !has_members(self.id) {
                break;
            }
            if Instant::now() >= deadline {
                let _ = self.kill();
                break;
            }
            std::thread::sleep(DRAIN_POLL);
        }
        self.forget();
    }

    /// Take the group off the list: it is never signalled again.
    pub(crate) fn forget(self) {
        forget_id(self.id);
    }
}

fn forget_id(id: i32) {
    live().groups.retain(|&g| g != id);
}

/// SIGTERM then SIGCONT to group `id`; the SIGTERM's result.
fn stop_signals(id: i32) -> io::Result<()> {
    let term = signal(id, Sig::Term);
    let _ = signal(id, Sig::Cont);
    term
}

/// Whether group `id` still has a process in it (signal 0). An unreaped leader counts. A probe
/// that fails for another reason than "no such group" counts as members, so the stop goes on to
/// its SIGKILL rather than give up early.
#[cfg(unix)]
fn has_members(id: i32) -> bool {
    use rustix::process::{test_kill_process_group, Pid};
    let Some(pid) = Pid::from_raw(id) else {
        return false;
    };
    !matches!(test_kill_process_group(pid), Err(rustix::io::Errno::SRCH))
}

#[cfg(not(unix))]
fn has_members(_id: i32) -> bool {
    false
}

/// Send `sig` to every process in group `id`. A group with nothing left in it is not an error.
#[cfg(unix)]
fn signal(id: i32, sig: Sig) -> io::Result<()> {
    use rustix::process::{kill_process_group, Pid, Signal};
    let Some(pid) = Pid::from_raw(id) else {
        return Err(io::Error::other(format!("{id} is not a process group id")));
    };
    let sig = match sig {
        Sig::Kill => Signal::KILL,
        Sig::Term => Signal::TERM,
        Sig::Cont => Signal::CONT,
    };
    match kill_process_group(pid, sig) {
        Ok(()) | Err(rustix::io::Errno::SRCH) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

#[cfg(not(unix))]
fn signal(_id: i32, _sig: Sig) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "this platform has no process groups",
    ))
}
