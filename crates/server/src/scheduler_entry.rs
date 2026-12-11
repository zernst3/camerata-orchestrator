//! Installing, showing and removing the scheduler entry (#794): the one launchd file per Mac that
//! runs `camerata schedule run-due` with the app closed (ruling D1).
//!
//! # Who installs it
//!
//! Only the owner's click on **Install** in the app's Schedule health view, through
//! [`routes::install_entry`]. The command line never installs it (#499 only prints it). The text
//! is built by `camerata_app_core::launchd_entry` and the install request carries the exact text
//! the dialog showed: when what Camerata would write now is different, nothing is written.
//!
//! # Install
//!
//! Under one lock, in this order, and each step stops on a refusal with "Not installed: <the
//! reason>.":
//!
//! 1. Off the Mac, refuse. The entry must build (home folder, program, log folder); the shown
//!    text must equal it; the program must be a file on disk; and the program must have the
//!    `schedule run-due` command ([`RunDueProbe`]). Nothing is written before all four hold.
//! 2. If launchd lists the job already (a Reinstall), unregister it first. A refusal here changes
//!    nothing: the old file stays.
//! 3. Create the LaunchAgents folder and the log folder (launchd creates neither), then write the
//!    file through a temporary file in the same folder renamed over it, mode 0644 (launchd ignores
//!    an entry others can write to).
//! 4. Register it (`launchctl bootstrap gui/<uid> <file>`), read the file back and check launchd
//!    lists the job.
//!
//! From step 3 on, any failure unregisters the job if launchd lists it and deletes the file, so
//! nothing is left half done; the row then reads Not installed. Folders it created stay: they
//! hold nothing.
//!
//! # Remove
//!
//! If launchd lists the job, unregister it (`launchctl bootout gui/<uid>/<label>`); a refusal
//! keeps the file and says why. Then delete the file. The log folder is the owner's to read and
//! stays. Removing never touches a schedule or its history.
//!
//! # Show
//!
//! [`SchedulerHost::view`] reads the file and judges it with `camerata_app_core::launchd_drift`.
//! When the file is exactly what Camerata installs, it then asks launchd whether it lists the
//! job (#1002), on every view, so the row never reads Installed for a file launchd is not
//! running: a job let go with `launchctl bootout`, refused at login or a file copied in by hand
//! reads Not loaded (Blocked, with Reinstall), and a question launchd does not answer reads
//! launchd unanswered (Blocked, with the reason). A file that is missing or out of date is
//! judged from the file alone. It writes nothing.
//!
//! # Seams
//!
//! A state built by `AppState::new` holds [`SchedulerHost::none`], which installs nothing and
//! answers as off the Mac; only `AppState::from_env` installs [`SchedulerHost::production`].
//! Tests pass a temporary home folder and recording stand-ins for [`Launchd`] and [`RunDueProbe`]
//! through [`SchedulerHost::with_parts`], so no test writes to the real LaunchAgents folder or
//! calls the real launchd.

use std::io::Write as _;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use camerata_api_types::scheduler_entry::{
    launchd_did_not_answer, not_installed_because, not_removed_because, EntryState,
    SchedulerEntryView, NOT_MAC_SENTENCE, STALE_DIALOG_REASON,
};
use camerata_app_core::launchd_drift::{judge, Drift};
use camerata_app_core::launchd_entry::{
    build_launchd_entry, entry_file, EntryInputs, LaunchdEntry, DEFAULT_CHECK_INTERVAL_MINUTES,
    LABEL, LOG_FILE_NAME,
};

pub mod routes;
mod system;

/// The log folder under the home folder: the macOS place for a program's logs.
pub const LOG_FOLDER: &str = "Library/Logs/Camerata";

/// The entry file's mode: launchd refuses an entry that others can write to.
const ENTRY_MODE: u32 = 0o644;

/// Why nothing can be placed without a home folder.
const NO_HOME: &str = "Camerata cannot find your home folder, so it cannot place the entry";
/// Why nothing can be built without the program.
const NO_PROGRAM: &str = "Camerata cannot find its camerata program beside the app";
/// launchd took the entry but does not list it.
const NOT_LISTED: &str = "launchd does not list the entry after registering it";
/// The file read back is not what was written.
const READ_BACK_DIFFERS: &str = "the file read back differs from what Camerata wrote";
/// launchd still lists a job it was asked to let go.
const STILL_LISTED: &str = "launchd still lists the old entry after unregistering it";
/// The program is a copy macOS made to run a quarantined app (App Translocation): it is gone
/// once the app quits, so an entry pointing at it would be out of date at the next login.
const TRANSLOCATED: &str = "Camerata is running from a temporary copy macOS made of it, which is \
     gone once the app quits; move Camerata to Applications and open it from there";
/// The folder name macOS gives such a copy's path.
const TRANSLOCATION_FOLDER: &str = "AppTranslocation";
/// The program is on a mounted disk (a disk image opened from Downloads, or another disk): once
/// it is ejected the entry points at nothing, and launchd may run it before the disk is mounted.
const ON_MOUNTED_DISK: &str = "Camerata is running from a disk image or another disk under \
     /Volumes, which is gone once it is ejected; move Camerata to Applications and open it from \
     there";
/// The folder macOS mounts every disk other than the startup disk under.
const VOLUMES_FOLDER: &str = "Volumes";
/// How often a Reinstall asks whether launchd has let the old job go, and how many times. A
/// registration sent while launchd is still tearing the old job down fails with an input/output
/// error.
const SETTLE_POLL: std::time::Duration = std::time::Duration::from_millis(200);
const SETTLE_TRIES: usize = 25;

/// What Camerata asks launchd. Production runs `launchctl` in the owner's GUI domain; every test
/// passes a recording stand-in, so no test calls the real launchd.
pub trait Launchd: Send + Sync {
    /// Whether launchd lists the job `label` in the owner's GUI domain now.
    fn is_loaded(&self, label: &str) -> Result<bool, String>;
    /// Registers the entry file at `plist` (`launchctl bootstrap gui/<uid> <plist>`).
    fn bootstrap(&self, plist: &Path) -> Result<(), String>;
    /// Unregisters the job `label` (`launchctl bootout gui/<uid>/<label>`).
    fn bootout(&self, label: &str) -> Result<(), String>;
}

/// Whether the program the entry would run has the command it runs. Until it does (#499), an
/// installed entry would run nothing every hour while the row read Installed, so the install is
/// refused instead.
pub trait RunDueProbe: Send + Sync {
    fn runs_due(&self, program: &Path) -> Result<(), String>;
}

/// Where and how the entry is installed on this machine.
pub struct SchedulerHost {
    mac: bool,
    home: Option<PathBuf>,
    program: Option<PathBuf>,
    check_interval_minutes: u32,
    launchd: Arc<dyn Launchd>,
    probe: Arc<dyn RunDueProbe>,
    /// One install or removal at a time: two clicks never interleave their writes and launchd
    /// calls.
    lock: Mutex<()>,
}

/// The parts of a host a caller chooses.
pub struct HostParts {
    /// Whether this is a Mac (launchd is there).
    pub mac: bool,
    /// The owner's home folder, absolute.
    pub home: Option<PathBuf>,
    /// The `camerata` program the entry runs, absolute.
    pub program: Option<PathBuf>,
    pub launchd: Arc<dyn Launchd>,
    pub probe: Arc<dyn RunDueProbe>,
}

impl SchedulerHost {
    /// The real host: on the Mac, the owner's home folder, the `camerata` program beside this
    /// server and `launchctl`. Off the Mac it installs nothing.
    pub fn production() -> Self {
        let mac = cfg!(target_os = "macos");
        // A relative HOME would place (and remove) the entry relative to the server's folder.
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|h| h.is_absolute());
        let program = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("camerata")));
        Self::with_parts(HostParts {
            mac,
            home,
            program,
            launchd: Arc::new(system::Launchctl),
            probe: Arc::new(system::HelpProbe),
        })
    }

    /// A host that installs nothing and answers as off the Mac: what a state built for tests
    /// holds unless the test passes its own.
    pub fn none() -> Self {
        Self::with_parts(HostParts {
            mac: false,
            home: None,
            program: None,
            launchd: Arc::new(system::NoLaunchd),
            probe: Arc::new(system::NoProbe),
        })
    }

    pub fn with_parts(parts: HostParts) -> Self {
        Self {
            mac: parts.mac,
            home: parts.home,
            program: parts.program,
            check_interval_minutes: DEFAULT_CHECK_INTERVAL_MINUTES,
            launchd: parts.launchd,
            probe: parts.probe,
            lock: Mutex::new(()),
        }
    }

    fn log_folder(&self) -> Option<PathBuf> {
        self.home.as_ref().map(|h| h.join(LOG_FOLDER))
    }

    /// The entry Camerata would install now, or the reason it cannot be built (no trailing
    /// period).
    fn expected(&self) -> Result<LaunchdEntry, String> {
        let home = self.home.as_deref().ok_or(NO_HOME)?;
        let program = self.program.as_deref().ok_or(NO_PROGRAM)?;
        let log_folder = home.join(LOG_FOLDER);
        build_launchd_entry(&EntryInputs {
            program,
            check_interval_minutes: self.check_interval_minutes,
            log_folder: &log_folder,
            home,
        })
        .map_err(|e| e.to_string().trim_end_matches('.').to_string())
    }

    /// The row as it is now. Reads the entry file and, when it is what Camerata installs, asks
    /// launchd whether it lists the job; writes nothing.
    pub fn view(&self) -> SchedulerEntryView {
        let minutes = self.check_interval_minutes;
        let mut view = SchedulerEntryView {
            state: EntryState::NotMac,
            sentence: EntryState::NotMac.sentence(minutes),
            label: LABEL.to_string(),
            path: None,
            install_text: None,
            cannot_build: None,
            on_disk_text: None,
            read_error: None,
            launchd_error: None,
            check_interval_minutes: minutes,
            log_path: None,
        };
        if !self.mac {
            return view;
        }
        let expected = self.expected();
        match &expected {
            Ok(entry) => view.install_text = Some(entry.text.clone()),
            Err(why) => view.cannot_build = Some(format!("{why}.")),
        }
        view.log_path = self
            .log_folder()
            .map(|f| f.join(LOG_FILE_NAME).display().to_string());
        let state = match self.home.as_deref() {
            None => EntryState::NotInstalled,
            Some(home) => {
                let path = entry_file(home);
                view.path = Some(path.display().to_string());
                match std::fs::read_to_string(&path) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => EntryState::NotInstalled,
                    Err(e) => {
                        view.read_error =
                            Some(format!("Camerata cannot read the entry file: {e}."));
                        EntryState::Differs
                    }
                    Ok(text) => {
                        let install = expected.as_ref().ok().map(|e| e.text.as_str());
                        let drift = judge(install, &text, &|p: &Path| p.is_file());
                        view.on_disk_text = Some(text);
                        match drift {
                            Drift::Matches => match self.launchd.is_loaded(LABEL) {
                                Ok(true) => EntryState::Installed,
                                Ok(false) => EntryState::NotLoaded,
                                Err(why) => {
                                    view.launchd_error = Some(launchd_did_not_answer(&why));
                                    EntryState::LaunchdUnanswered
                                }
                            },
                            Drift::ProgramGone => EntryState::ProgramGone,
                            Drift::Differs => EntryState::Differs,
                        }
                    }
                }
            }
        };
        view.state = state;
        view.sentence = state.sentence(minutes);
        view
    }

    /// Installs the entry the dialog showed (`shown_text`), or says in one sentence why not.
    /// See the module docs for the steps.
    pub fn install(&self, shown_text: &str) -> Result<SchedulerEntryView, String> {
        if !self.mac {
            return Err(NOT_MAC_SENTENCE.to_string());
        }
        let _one = self
            .lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let refuse = not_installed_because;
        let entry = self.expected().map_err(|why| refuse(&why))?;
        if entry.text != shown_text {
            return Err(refuse(STALE_DIALOG_REASON));
        }
        // `expected` built, so the program is known.
        let program = self.program.as_deref().ok_or_else(|| refuse(NO_PROGRAM))?;
        // Where the program lives is judged before whether it is there: a disk that is mounted
        // now is refused for the same reason as one that was ejected.
        if let Some(why) = unsteady_place(program) {
            return Err(refuse(why));
        }
        if !program.is_file() {
            return Err(refuse(&format!(
                "the Camerata program is not at {}",
                program.display()
            )));
        }
        self.probe.runs_due(program).map_err(|why| refuse(&why))?;
        if self.launchd.is_loaded(LABEL).map_err(|why| refuse(&why))? {
            self.unregister(true).map_err(|why| refuse(&why))?;
        }
        let mut registering = false;
        if let Err(why) = self.write_register_read_back(&entry, &mut registering) {
            return Err(match self.undo(&entry.path, registering) {
                None => refuse(&why),
                Some(left) => refuse(&format!("{why}; {left}")),
            });
        }
        Ok(self.view())
    }

    /// Unregisters the job. A bootout that reports a failure after launchd did let the job go
    /// (one that outlasted its time limit while the job stopped) counts as done. With `settle`,
    /// waits until launchd no longer lists the job, so a registration right after it is not
    /// refused while launchd is still tearing the old one down.
    fn unregister(&self, settle: bool) -> Result<(), String> {
        if let Err(why) = self.launchd.bootout(LABEL) {
            return match self.launchd.is_loaded(LABEL) {
                Ok(false) => Ok(()),
                _ => Err(why),
            };
        }
        if !settle {
            return Ok(());
        }
        for _ in 0..SETTLE_TRIES {
            if !self.launchd.is_loaded(LABEL)? {
                return Ok(());
            }
            std::thread::sleep(SETTLE_POLL);
        }
        Err(STILL_LISTED.to_string())
    }

    /// Steps 3 and 4 of an install. Any error leaves the cleanup to the caller; `registering`
    /// is set once launchd has been asked to register the file, whatever it answered.
    fn write_register_read_back(
        &self,
        entry: &LaunchdEntry,
        registering: &mut bool,
    ) -> Result<(), String> {
        let folder = entry
            .path
            .parent()
            .ok_or_else(|| "the entry file has no folder".to_string())?;
        std::fs::create_dir_all(folder)
            .map_err(|e| format!("cannot create {}: {e}", folder.display()))?;
        if let Some(log_folder) = self.log_folder() {
            std::fs::create_dir_all(&log_folder)
                .map_err(|e| format!("cannot create {}: {e}", log_folder.display()))?;
        }
        write_atomically(&entry.path, &entry.text)?;
        *registering = true;
        self.launchd.bootstrap(&entry.path)?;
        let back = std::fs::read_to_string(&entry.path)
            .map_err(|e| format!("cannot read {} back: {e}", entry.path.display()))?;
        if back != entry.text {
            return Err(READ_BACK_DIFFERS.to_string());
        }
        if !self.launchd.is_loaded(LABEL)? {
            return Err(NOT_LISTED.to_string());
        }
        Ok(())
    }

    /// Takes a failed install back to Not installed: unregister the job if launchd was asked to
    /// register it (whatever it answered: a registration that timed out may have been taken),
    /// then delete the file. Returns what could not be taken back, as words for the refusal, so
    /// the owner is never told "Not installed" about an entry that may still run.
    fn undo(&self, path: &Path, registering: bool) -> Option<String> {
        let mut left = Vec::new();
        if registering {
            if let Err(why) = self.unregister(false) {
                left.push(format!(
                    "the entry may still be registered with launchd, because unregistering it \
                     failed: {why}"
                ));
            }
        }
        match std::fs::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => left.push(format!("its file is still at {}: {e}", path.display())),
        }
        (!left.is_empty()).then(|| left.join("; "))
    }

    /// Unregisters the entry and deletes its file, or says in one sentence why not.
    pub fn remove(&self) -> Result<SchedulerEntryView, String> {
        if !self.mac {
            return Err(NOT_MAC_SENTENCE.to_string());
        }
        let _one = self
            .lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let home = self
            .home
            .as_deref()
            .ok_or_else(|| not_removed_because(NO_HOME))?;
        let path = entry_file(home);
        if self
            .launchd
            .is_loaded(LABEL)
            .map_err(|why| not_removed_because(&why))?
        {
            self.unregister(false)
                .map_err(|why| not_removed_because(&why))?;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(not_removed_because(&format!(
                    "cannot delete {}: {e}",
                    path.display()
                )))
            }
        }
        Ok(self.view())
    }
}

/// Why `program` is somewhere an entry cannot keep pointing at, or `None` when it is not: a copy
/// macOS made to run a quarantined app (a path through `AppTranslocation`), or a program on a
/// mounted disk (`/Volumes/...`). Only the top folder `/Volumes` counts, in any letter case
/// since the Mac's disk ignores it; `/System/Volumes/Data/Applications` is the startup disk's
/// own Applications folder and is allowed.
fn unsteady_place(program: &Path) -> Option<&'static str> {
    if program
        .components()
        .any(|c| c.as_os_str() == TRANSLOCATION_FOLDER)
    {
        return Some(TRANSLOCATED);
    }
    let mut parts = program.components();
    let on_volumes = matches!(parts.next(), Some(std::path::Component::RootDir))
        && parts
            .next()
            .and_then(|c| c.as_os_str().to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case(VOLUMES_FOLDER));
    on_volumes.then_some(ON_MOUNTED_DISK)
}

/// Writes `text` to a temporary file beside `path`, mode [`ENTRY_MODE`], syncs it and renames it
/// over `path`, so launchd and the drift check never read half a file. The temporary file is
/// removed on any failure.
fn write_atomically(path: &Path, text: &str) -> Result<(), String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "the entry file has no name".to_string())?;
    let temp = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    write_then_rename(&temp, path, text).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        format!("cannot write {}: {e}", path.display())
    })
}

fn write_then_rename(temp: &Path, path: &Path, text: &str) -> std::io::Result<()> {
    let mut file = std::fs::File::create(temp)?;
    file.set_permissions(std::fs::Permissions::from_mode(ENTRY_MODE))?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(temp, path)
}

#[cfg(test)]
#[path = "scheduler_entry_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "scheduler_entry_route_tests.rs"]
mod route_tests;

#[cfg(test)]
#[path = "scheduler_entry_place_and_load_tests.rs"]
mod place_and_load_tests;
