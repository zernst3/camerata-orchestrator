//! A grandchild a test plants under a command, to see whether stopping the command stops it too
//! (#867).
//!
//! The planted grandchild is `sleep 300` started in the background by the command's shell, with
//! its stdout on a FIFO this helper reads on a thread of its own. The grandchild writes its pid
//! first ([`PlantedGrandchild::wait_up`]); the FIFO reaches its end only when the grandchild has
//! exited, since it is the FIFO's one writer ([`PlantedGrandchild::gone`]). So the test waits on
//! events, not on a clock: the ceiling ([`CEILING`]) only bounds a failure. A grandchild still
//! running when the helper is dropped (a failing test) is killed by its pid then.

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

/// How long a failing test waits for the grandchild to start, or to be gone, before it says so.
/// A passing test never waits this long: both are events.
pub const CEILING: Duration = Duration::from_secs(30);

enum Event {
    Up(i32),
    Gone,
}

/// A FIFO and the thread reading it, for one planted grandchild.
pub struct PlantedGrandchild {
    dir: PathBuf,
    fifo: PathBuf,
    events: Receiver<Event>,
    pid: Option<i32>,
    gone: bool,
}

impl PlantedGrandchild {
    /// Make the FIFO in a fresh scratch folder and start reading it.
    ///
    /// # Panics
    /// When the folder or the FIFO cannot be made (a test setup failure).
    #[allow(clippy::unwrap_used)]
    pub fn new(name: &str) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "camerata-planted-{name}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let fifo = dir.join("grandchild.fifo");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(made.success(), "mkfifo {} failed", fifo.display());
        let (tx, events) = mpsc::channel();
        let path = fifo.clone();
        std::thread::spawn(move || {
            // Blocks until the grandchild opens the FIFO to write.
            let Ok(file) = File::open(&path) else {
                return;
            };
            let mut reader = BufReader::new(file);
            let mut line = String::new();
            if reader.read_line(&mut line).is_ok() {
                if let Ok(pid) = line.trim().parse() {
                    let _ = tx.send(Event::Up(pid));
                }
            }
            let mut rest = Vec::new();
            let _ = reader.read_to_end(&mut rest);
            let _ = tx.send(Event::Gone);
        });
        Self {
            dir,
            fifo,
            events,
            pid: None,
            gone: false,
        }
    }

    /// Shell text that starts the grandchild in the background and then waits for it, so the
    /// shell running it is the grandchild's parent and never ends on its own.
    pub fn script(&self) -> String {
        format!(
            "sh -c 'echo $$; exec sleep 300' > '{}' & wait",
            self.fifo.display()
        )
    }

    /// The FIFO the grandchild must hold as its stdout, for a test that starts it its own way:
    /// the grandchild writes its pid there first, and must keep it open until it exits.
    pub fn fifo(&self) -> &std::path::Path {
        &self.fifo
    }

    /// Block until the grandchild is running; its pid.
    ///
    /// # Panics
    /// When it has not started within [`CEILING`].
    pub fn wait_up(&mut self) -> i32 {
        if let Some(pid) = self.pid {
            return pid;
        }
        match self.events.recv_timeout(CEILING) {
            Ok(Event::Up(pid)) => {
                self.pid = Some(pid);
                pid
            }
            Ok(Event::Gone) => panic!("the planted grandchild ended before it wrote its pid"),
            Err(_) => panic!("the planted grandchild did not start within {CEILING:?}"),
        }
    }

    /// Block until the grandchild has exited (its end of the FIFO is closed): `true`, or `false`
    /// when it is still running after [`CEILING`].
    pub fn gone(&mut self) -> bool {
        if self.gone {
            return true;
        }
        loop {
            match self.events.recv_timeout(CEILING) {
                Ok(Event::Up(pid)) => self.pid = Some(pid),
                Ok(Event::Gone) | Err(RecvTimeoutError::Disconnected) => {
                    self.gone = true;
                    return true;
                }
                Err(RecvTimeoutError::Timeout) => return false,
            }
        }
    }
}

impl Drop for PlantedGrandchild {
    fn drop(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Up(pid) => self.pid = Some(pid),
                Event::Gone => self.gone = true,
            }
        }
        if !self.gone {
            if let Some(pid) = self.pid {
                let _ = std::process::Command::new("kill")
                    .args(["-KILL", &pid.to_string()])
                    .output();
            } else {
                // The reader may still wait for a writer: open one so its thread can end.
                let _ = OpenOptions::new().write(true).open(&self.fifo);
            }
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}
