//! The command line's default stop for the child process trees it started (#867).
//!
//! Every child the engine starts leads a process group of its own (`camerata-process-tree`), so
//! the terminal's Ctrl+C, SIGTERM or the SIGHUP of a closed terminal no longer reaches the child
//! or what it started: the terminal signals only the command line's own group. Left to their
//! default, those signals end the command line at once, with no destructor run, and every child
//! tree would run on. So [`install`] takes them over for the whole process: the first one kills
//! every live child group ([`camerata_process_tree::stop_every_tree`]) and exits with the shell's
//! code for that signal (130, 143, 129), as the default would have.
//!
//! A command with a stop of its own (an inspection, a resume, a recheck: the operator stop
//! listener, #583) owns the signals instead: [`listener_owns_signals`] is set when that listener
//! starts, and from then on this stop leaves every signal to it. Its forced exit kills every child
//! group itself.
//!
//! SIGHUP set to ignored at start (`nohup`) stays ignored, as the listener keeps it (#851).

use std::sync::atomic::{AtomicBool, Ordering};

/// Set once the operator stop listener has started: the signals are its to handle.
static LISTENER_OWNS: AtomicBool = AtomicBool::new(false);

/// Hand every later signal to the operator stop listener.
pub fn listener_owns_signals() {
    LISTENER_OWNS.store(true, Ordering::SeqCst);
}

/// The exit code for a signal the default stop handled: 128 plus the signal's number, the code
/// a shell shows for a process its default action ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    Interrupt,
    Terminate,
    Hangup,
}

impl Heard {
    pub fn exit_code(self) -> i32 {
        match self {
            Heard::Interrupt => 130,
            Heard::Terminate => 143,
            Heard::Hangup => 129,
        }
    }
}

/// What the default stop does with a signal it heard: `None` leaves it to the listener,
/// `Some(code)` is the exit after every child group is killed.
pub fn on_signal(heard: Heard, listener_owns: bool) -> Option<i32> {
    (!listener_owns).then(|| heard.exit_code())
}

/// Take SIGINT, SIGTERM and (unless it was ignored at start) SIGHUP over for the whole process,
/// on a task of the current runtime. Call it once, at the start of `main`. When a handler cannot
/// be installed the signal keeps its default.
pub fn install() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        // Read before a handler would replace an ignored SIGHUP.
        let hangup_ignored = camerata_sighup_probe::sighup_ignored() == Some(true);
        let Ok(mut interrupt) = signal(SignalKind::interrupt()) else {
            return;
        };
        let Ok(mut terminate) = signal(SignalKind::terminate()) else {
            return;
        };
        let mut hangup = if hangup_ignored {
            None
        } else {
            signal(SignalKind::hangup()).ok()
        };
        tokio::spawn(async move {
            loop {
                let hangup = hangup.as_mut();
                let heard = tokio::select! {
                    Some(()) = interrupt.recv() => Heard::Interrupt,
                    Some(()) = terminate.recv() => Heard::Terminate,
                    Some(()) = async move {
                        match hangup {
                            Some(hangup) => hangup.recv().await,
                            None => std::future::pending().await,
                        }
                    } => Heard::Hangup,
                    else => return,
                };
                if let Some(code) = on_signal(heard, LISTENER_OWNS.load(Ordering::SeqCst)) {
                    camerata_process_tree::stop_every_tree(camerata_process_tree::STOP_GRACE);
                    std::process::exit(code);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_signal_exits_with_the_shells_code_unless_the_listener_owns_it() {
        for (heard, code) in [
            (Heard::Interrupt, 130),
            (Heard::Terminate, 143),
            (Heard::Hangup, 129),
        ] {
            assert_eq!(on_signal(heard, false), Some(code));
            assert_eq!(on_signal(heard, true), None);
        }
    }
}
