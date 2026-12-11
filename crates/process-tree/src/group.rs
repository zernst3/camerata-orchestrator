//! The process group of one started child, and the list of every live group in this process.
//!
//! The list exists for [`stop_every_tree`]: an exit through `std::process::exit` (the server's
//! and the command line's stop paths) runs no destructors, so no [`crate::TreeChild`] is
//! dropped and only a list kept here can reach the groups still running.
//!
//! A group id is signalled only while the group's leader has not been reaped. Until then the
//! system cannot hand the id out again, so a signal can never reach an unrelated process. Once
//! the leader is reaped the group is killed one last time and forgotten ([`Group::end`]).

use std::io;
use std::sync::{Mutex, MutexGuard, PoisonError};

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

/// Kill every live process group this process started, at once, and refuse every start after
/// it. For an exit that runs no destructors (`std::process::exit`); call it right before the
/// exit. Returns how many groups were signalled.
pub fn stop_every_tree() -> usize {
    let mut live = live();
    live.stopping = true;
    let groups = std::mem::take(&mut live.groups);
    for &id in &groups {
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

    pub(crate) fn signal_kill(&self) -> io::Result<()> {
        signal(self.id, Sig::Kill)
    }

    pub(crate) fn signal_term(&self) -> io::Result<()> {
        signal(self.id, Sig::Term)
    }

    /// Kill what is left of the group and take it off the list.
    pub(crate) fn end(self) {
        let mut live = live();
        let _ = signal(self.id, Sig::Kill);
        live.groups.retain(|&g| g != self.id);
    }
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
