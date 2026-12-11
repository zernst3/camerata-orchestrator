#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Install, read back and remove the scheduler entry (#794) against a temporary home folder,
//! with a recording stand-in for launchd and for the program check. No test writes to the real
//! LaunchAgents folder or calls the real launchd.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use camerata_api_types::scheduler_entry::{
    not_installed_because, not_removed_because, EntryState, DIFFERS_SENTENCE,
    NOT_INSTALLED_SENTENCE, NOT_MAC_SENTENCE, PROGRAM_GONE_SENTENCE, STALE_DIALOG_REASON,
};
use camerata_app_core::launchd_entry::{build_launchd_entry, EntryInputs, LABEL};

use super::*;

/// launchd as the tests see it: every call recorded, the job's loaded flag kept, and a failure
/// to play on demand.
#[derive(Default)]
pub(crate) struct Recording {
    pub(crate) calls: Mutex<Vec<String>>,
    pub(crate) loaded: Mutex<bool>,
    /// What `bootstrap` saw at the path when it was called.
    pub(crate) file_at_bootstrap: Mutex<Option<String>>,
    pub(crate) fail_bootstrap: Mutex<Option<String>>,
    pub(crate) fail_bootout: Mutex<Option<String>>,
    /// launchd accepts the bootstrap but does not list the job after it.
    pub(crate) drop_after_bootstrap: Mutex<bool>,
    /// After a bootstrap, asking whether the job is listed fails with this (a `launchctl print`
    /// that timed out).
    pub(crate) fail_is_loaded_after_bootstrap: Mutex<Option<String>>,
    /// `bootout` reports this failure although launchd did let the job go (a bootout that
    /// outlasted its time limit).
    pub(crate) bootout_fails_after_unloading: Mutex<Option<String>>,
    /// After a bootout, launchd still lists the job for this many more questions.
    pub(crate) bootout_lingers: Mutex<usize>,
    /// Every question whether the job is listed fails with this (a `launchctl print` that could
    /// not run).
    pub(crate) fail_is_loaded: Mutex<Option<String>>,
    bootstrapped: Mutex<bool>,
}

impl Recording {
    pub(crate) fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
    fn note(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }
}

impl Launchd for Recording {
    fn is_loaded(&self, label: &str) -> Result<bool, String> {
        self.note(format!("is_loaded {label}"));
        if let Some(why) = self.fail_is_loaded.lock().unwrap().clone() {
            return Err(why);
        }
        if *self.bootstrapped.lock().unwrap() {
            if let Some(why) = self.fail_is_loaded_after_bootstrap.lock().unwrap().clone() {
                return Err(why);
            }
        }
        let mut lingers = self.bootout_lingers.lock().unwrap();
        if *lingers > 0 && !*self.loaded.lock().unwrap() {
            *lingers -= 1;
            return Ok(true);
        }
        Ok(*self.loaded.lock().unwrap())
    }
    fn bootstrap(&self, plist: &Path) -> Result<(), String> {
        self.note(format!("bootstrap {}", plist.display()));
        *self.file_at_bootstrap.lock().unwrap() = std::fs::read_to_string(plist).ok();
        if let Some(why) = self.fail_bootstrap.lock().unwrap().clone() {
            return Err(why);
        }
        *self.loaded.lock().unwrap() = !*self.drop_after_bootstrap.lock().unwrap();
        *self.bootstrapped.lock().unwrap() = true;
        Ok(())
    }
    fn bootout(&self, label: &str) -> Result<(), String> {
        self.note(format!("bootout {label}"));
        if let Some(why) = self.fail_bootout.lock().unwrap().clone() {
            return Err(why);
        }
        *self.loaded.lock().unwrap() = false;
        if let Some(why) = self.bootout_fails_after_unloading.lock().unwrap().clone() {
            return Err(why);
        }
        Ok(())
    }
}

/// The program check as the tests see it: a set answer, every call recorded.
#[derive(Default)]
pub(crate) struct Probe {
    pub(crate) refuse: Mutex<Option<String>>,
    pub(crate) calls: Mutex<Vec<PathBuf>>,
}

impl RunDueProbe for Probe {
    fn runs_due(&self, program: &Path) -> Result<(), String> {
        self.calls.lock().unwrap().push(program.to_path_buf());
        match self.refuse.lock().unwrap().clone() {
            Some(why) => Err(why),
            None => Ok(()),
        }
    }
}

pub(super) struct Rig {
    _dir: tempfile::TempDir,
    pub(super) home: PathBuf,
    pub(super) program: PathBuf,
    pub(super) launchd: Arc<Recording>,
    pub(super) probe: Arc<Probe>,
    pub(super) host: SchedulerHost,
}

fn rig_on(mac: bool) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let bin = dir.path().join("app");
    std::fs::create_dir_all(&bin).unwrap();
    let program = bin.join("camerata");
    std::fs::write(&program, "made-up program").unwrap();
    let launchd = Arc::new(Recording::default());
    let probe = Arc::new(Probe::default());
    let host = SchedulerHost::with_parts(HostParts {
        mac,
        home: Some(home.clone()),
        program: Some(program.clone()),
        launchd: launchd.clone(),
        probe: probe.clone(),
    });
    Rig {
        _dir: dir,
        home,
        program,
        launchd,
        probe,
        host,
    }
}

pub(super) fn rig() -> Rig {
    rig_on(true)
}

impl Rig {
    pub(super) fn entry_path(&self) -> PathBuf {
        self.home
            .join("Library/LaunchAgents")
            .join(format!("{LABEL}.plist"))
    }
    pub(super) fn log_folder(&self) -> PathBuf {
        self.home.join("Library/Logs/Camerata")
    }
    pub(super) fn expected_text(&self) -> String {
        build_launchd_entry(&EntryInputs {
            program: &self.program,
            check_interval_minutes: 60,
            log_folder: &self.log_folder(),
            home: &self.home,
        })
        .unwrap()
        .text
    }
    pub(super) fn on_disk(&self) -> Option<String> {
        std::fs::read_to_string(self.entry_path()).ok()
    }
    /// Every file and folder under the home folder, relative to it.
    pub(super) fn tree(&self) -> Vec<String> {
        fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
            let Ok(read) = std::fs::read_dir(dir) else {
                return;
            };
            for e in read.flatten() {
                let p = e.path();
                out.push(p.strip_prefix(root).unwrap().display().to_string());
                if p.is_dir() {
                    walk(root, &p, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.home, &self.home, &mut out);
        out.sort();
        out
    }
}

// ── Showing the row ─────────────────────────────────────────────────────────────────────────

#[test]
fn off_the_mac_the_row_says_so_and_offers_nothing() {
    let r = rig_on(false);
    let view = r.host.view();
    assert_eq!(view.state, EntryState::NotMac);
    assert_eq!(view.sentence, NOT_MAC_SENTENCE);
    assert_eq!(view.path, None);
    assert_eq!(view.install_text, None);
    assert!(r.launchd.calls().is_empty());
}

#[test]
fn off_the_mac_install_and_remove_refuse_and_touch_nothing() {
    let r = rig_on(false);
    let text = r.expected_text();
    assert_eq!(r.host.install(&text).unwrap_err(), NOT_MAC_SENTENCE);
    assert_eq!(r.host.remove().unwrap_err(), NOT_MAC_SENTENCE);
    assert!(r.launchd.calls().is_empty(), "launchd was never asked");
    assert!(r.probe.calls.lock().unwrap().is_empty());
    assert!(r.tree().is_empty(), "nothing written: {:?}", r.tree());
}

#[test]
fn with_no_file_the_row_is_not_installed_and_shows_what_install_would_write() {
    let r = rig();
    let view = r.host.view();
    assert_eq!(view.state, EntryState::NotInstalled);
    assert_eq!(view.sentence, NOT_INSTALLED_SENTENCE);
    assert_eq!(view.label, LABEL);
    assert_eq!(view.path.as_deref(), Some(r.entry_path().to_str().unwrap()));
    assert_eq!(
        view.install_text.as_deref(),
        Some(r.expected_text().as_str())
    );
    assert_eq!(view.cannot_build, None);
    assert_eq!(view.on_disk_text, None);
    assert_eq!(view.check_interval_minutes, 60);
    assert_eq!(
        view.log_path.as_deref(),
        Some(
            r.log_folder()
                .join("schedule-run-due.log")
                .to_str()
                .unwrap()
        )
    );
    assert!(
        r.launchd.calls().is_empty(),
        "showing the row asks launchd nothing"
    );
    assert!(r.tree().is_empty(), "showing the row writes nothing");
}

#[test]
fn a_home_folder_nobody_knows_offers_no_install_and_says_why() {
    let launchd = Arc::new(Recording::default());
    let host = SchedulerHost::with_parts(HostParts {
        mac: true,
        home: None,
        program: Some(PathBuf::from(
            "/Applications/Camerata.app/Contents/MacOS/camerata",
        )),
        launchd: launchd.clone(),
        probe: Arc::new(Probe::default()),
    });
    let view = host.view();
    assert_eq!(view.state, EntryState::NotInstalled);
    assert_eq!(view.install_text, None);
    assert_eq!(
        view.cannot_build.as_deref(),
        Some("Camerata cannot find your home folder, so it cannot place the entry.")
    );
    assert_eq!(
        host.install("anything").unwrap_err(),
        not_installed_because(
            "Camerata cannot find your home folder, so it cannot place the entry"
        )
    );
    assert_eq!(
        host.remove().unwrap_err(),
        not_removed_because("Camerata cannot find your home folder, so it cannot place the entry")
    );
    assert!(launchd.calls().is_empty());
}

// ── Install ─────────────────────────────────────────────────────────────────────────────────

#[test]
fn install_writes_the_shown_text_registers_it_and_reads_it_back() {
    let r = rig();
    let text = r.expected_text();
    let view = r.host.install(&text).expect("installed");
    assert_eq!(view.state, EntryState::Installed);
    assert_eq!(
        view.sentence,
        "Installed. Checks every 60 minutes and at login."
    );
    assert_eq!(r.on_disk().as_deref(), Some(text.as_str()));
    assert_eq!(view.on_disk_text.as_deref(), Some(text.as_str()));
    let path = r.entry_path();
    assert_eq!(
        r.launchd.calls(),
        vec![
            format!("is_loaded {LABEL}"),
            format!("bootstrap {}", path.display()),
            format!("is_loaded {LABEL}"),
            // The answer's row asks launchd again (#1002).
            format!("is_loaded {LABEL}"),
        ],
        "registered once, after the file was written, then read back"
    );
    assert_eq!(
        r.launchd.file_at_bootstrap.lock().unwrap().as_deref(),
        Some(text.as_str()),
        "the file was whole on disk when launchd was asked to register it"
    );
    assert_eq!(*r.probe.calls.lock().unwrap(), vec![r.program.clone()]);
}

#[test]
fn the_installed_file_is_not_writable_by_others_and_its_log_folder_exists() {
    let r = rig();
    r.host.install(&r.expected_text()).expect("installed");
    let mode = std::fs::metadata(r.entry_path())
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(
        mode & 0o777,
        0o644,
        "launchd ignores a group or world writable entry"
    );
    assert!(
        r.log_folder().is_dir(),
        "launchd does not create the log folder"
    );
    assert_eq!(
        r.tree(),
        vec![
            "Library",
            "Library/LaunchAgents",
            &format!("Library/LaunchAgents/{LABEL}.plist"),
            "Library/Logs",
            "Library/Logs/Camerata",
        ],
        "one file and the folders that hold it and the log; no temporary file is left"
    );
}

#[test]
fn an_install_of_text_other_than_camerata_would_write_now_writes_nothing() {
    let r = rig();
    let shown = r.expected_text().replace("3600", "60");
    assert_eq!(
        r.host.install(&shown).unwrap_err(),
        not_installed_because(STALE_DIALOG_REASON)
    );
    assert!(r.tree().is_empty(), "nothing written: {:?}", r.tree());
    assert!(r.launchd.calls().is_empty());
}

#[test]
fn a_program_that_is_not_on_disk_is_refused_before_anything_is_written() {
    let r = rig();
    std::fs::remove_file(&r.program).unwrap();
    let err = r.host.install(&r.expected_text()).unwrap_err();
    assert_eq!(
        err,
        not_installed_because(&format!(
            "the Camerata program is not at {}",
            r.program.display()
        ))
    );
    assert!(r.tree().is_empty());
    assert!(r.launchd.calls().is_empty());
}

#[test]
fn a_program_without_the_run_due_command_is_refused_with_its_reason() {
    let r = rig();
    *r.probe.refuse.lock().unwrap() =
        Some("this Camerata program has no schedule run-due command yet".into());
    let err = r.host.install(&r.expected_text()).unwrap_err();
    assert_eq!(
        err,
        "Not installed: this Camerata program has no schedule run-due command yet."
    );
    assert!(r.tree().is_empty(), "nothing written");
    assert!(r.launchd.calls().is_empty(), "launchd was never asked");
    assert_eq!(r.host.view().state, EntryState::NotInstalled);
}

#[test]
fn a_registration_launchd_refuses_leaves_no_file_behind() {
    let r = rig();
    *r.launchd.fail_bootstrap.lock().unwrap() =
        Some("Bootstrap failed: 5: Input/output error".into());
    let err = r.host.install(&r.expected_text()).unwrap_err();
    assert_eq!(
        err,
        "Not installed: Bootstrap failed: 5: Input/output error."
    );
    assert_eq!(r.on_disk(), None, "the file is removed again");
    assert_eq!(r.host.view().state, EntryState::NotInstalled);
}

#[test]
fn a_job_launchd_does_not_list_after_registering_is_not_installed() {
    let r = rig();
    *r.launchd.drop_after_bootstrap.lock().unwrap() = true;
    let err = r.host.install(&r.expected_text()).unwrap_err();
    assert_eq!(
        err,
        not_installed_because("launchd does not list the entry after registering it")
    );
    assert_eq!(r.on_disk(), None, "the file is removed again");
    assert_eq!(r.host.view().state, EntryState::NotInstalled);
}

#[test]
fn a_file_that_cannot_be_written_is_not_installed_and_never_registered() {
    let r = rig();
    // A file where the LaunchAgents folder should be: nothing can be written inside it.
    std::fs::create_dir_all(r.home.join("Library")).unwrap();
    std::fs::write(r.home.join("Library/LaunchAgents"), "not a folder").unwrap();
    let err = r.host.install(&r.expected_text()).unwrap_err();
    assert!(err.starts_with("Not installed: "), "{err}");
    assert!(err.ends_with('.'), "{err}");
    assert!(
        !r.launchd.calls().iter().any(|c| c.starts_with("bootstrap")),
        "{:?}",
        r.launchd.calls()
    );
}

// ── Out of date and Reinstall ───────────────────────────────────────────────────────────────

pub(super) fn plant(r: &Rig, text: &str) {
    std::fs::create_dir_all(r.entry_path().parent().unwrap()).unwrap();
    std::fs::write(r.entry_path(), text).unwrap();
}

#[test]
fn an_entry_whose_program_is_gone_is_out_of_date_and_shows_the_file_as_it_is() {
    let r = rig();
    let gone = r.home.join("old-build/camerata");
    let text = build_launchd_entry(&EntryInputs {
        program: &gone,
        check_interval_minutes: 60,
        log_folder: &r.log_folder(),
        home: &r.home,
    })
    .unwrap()
    .text;
    plant(&r, &text);
    let view = r.host.view();
    assert_eq!(view.state, EntryState::ProgramGone);
    assert_eq!(view.sentence, PROGRAM_GONE_SENTENCE);
    assert_eq!(view.on_disk_text.as_deref(), Some(text.as_str()));
    assert_eq!(
        view.install_text.as_deref(),
        Some(r.expected_text().as_str())
    );
}

#[test]
fn an_edited_entry_differs() {
    let r = rig();
    plant(&r, &r.expected_text().replace("<true/>", "<false/>"));
    let view = r.host.view();
    assert_eq!(view.state, EntryState::Differs);
    assert_eq!(view.sentence, DIFFERS_SENTENCE);
}

#[test]
fn an_entry_that_cannot_be_read_differs_and_says_why() {
    let r = rig();
    std::fs::create_dir_all(r.entry_path()).unwrap();
    let view = r.host.view();
    assert_eq!(view.state, EntryState::Differs);
    assert_eq!(view.on_disk_text, None);
    let why = view.read_error.expect("a reason");
    assert!(
        why.starts_with("Camerata cannot read the entry file: "),
        "{why}"
    );
}

#[test]
fn reinstall_unregisters_the_old_entry_then_writes_and_registers_the_new_one() {
    let r = rig();
    plant(&r, &r.expected_text().replace("<true/>", "<false/>"));
    *r.launchd.loaded.lock().unwrap() = true;
    let view = r.host.install(&r.expected_text()).expect("reinstalled");
    assert_eq!(view.state, EntryState::Installed);
    assert_eq!(r.on_disk().as_deref(), Some(r.expected_text().as_str()));
    assert_eq!(
        r.launchd.calls(),
        vec![
            format!("is_loaded {LABEL}"),
            format!("bootout {LABEL}"),
            format!("is_loaded {LABEL}"),
            format!("bootstrap {}", r.entry_path().display()),
            format!("is_loaded {LABEL}"),
            // The answer's row asks launchd again (#1002).
            format!("is_loaded {LABEL}"),
        ],
        "the old job is let go and launchd no longer lists it before the new one is registered"
    );
}

#[test]
fn a_reinstall_whose_unregister_fails_changes_nothing() {
    let r = rig();
    let old = r.expected_text().replace("<true/>", "<false/>");
    plant(&r, &old);
    *r.launchd.loaded.lock().unwrap() = true;
    *r.launchd.fail_bootout.lock().unwrap() = Some("Boot-out failed: 3: No such process".into());
    let err = r.host.install(&r.expected_text()).unwrap_err();
    assert_eq!(err, "Not installed: Boot-out failed: 3: No such process.");
    assert_eq!(
        r.on_disk().as_deref(),
        Some(old.as_str()),
        "the old file is kept"
    );
    assert!(!r.launchd.calls().iter().any(|c| c.starts_with("bootstrap")));
}

#[test]
fn a_reinstall_whose_registration_fails_unregisters_and_removes_the_new_file() {
    let r = rig();
    plant(&r, &r.expected_text().replace("<true/>", "<false/>"));
    *r.launchd.loaded.lock().unwrap() = true;
    *r.launchd.fail_bootstrap.lock().unwrap() =
        Some("Bootstrap failed: 5: Input/output error".into());
    assert!(r.host.install(&r.expected_text()).is_err());
    assert_eq!(r.on_disk(), None);
    assert!(!*r.launchd.loaded.lock().unwrap());
    assert_eq!(r.host.view().state, EntryState::NotInstalled);
}

// ── Remove ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn remove_unregisters_the_entry_and_deletes_its_file() {
    let r = rig();
    r.host.install(&r.expected_text()).unwrap();
    let before = r.launchd.calls().len();
    let view = r.host.remove().expect("removed");
    assert_eq!(view.state, EntryState::NotInstalled);
    assert_eq!(r.on_disk(), None);
    assert_eq!(
        r.launchd.calls()[before..].to_vec(),
        vec![format!("is_loaded {LABEL}"), format!("bootout {LABEL}")]
    );
    assert!(
        r.log_folder().is_dir(),
        "the log is the owner's to read; Remove keeps it"
    );
}

#[test]
fn remove_of_an_entry_launchd_does_not_list_deletes_the_file_only() {
    let r = rig();
    plant(&r, &r.expected_text());
    let view = r.host.remove().expect("removed");
    assert_eq!(view.state, EntryState::NotInstalled);
    assert_eq!(r.launchd.calls(), vec![format!("is_loaded {LABEL}")]);
}

#[test]
fn a_remove_whose_unregister_fails_keeps_the_file_and_says_why() {
    let r = rig();
    r.host.install(&r.expected_text()).unwrap();
    *r.launchd.fail_bootout.lock().unwrap() =
        Some("Boot-out failed: 1: Operation not permitted".into());
    let err = r.host.remove().unwrap_err();
    assert_eq!(
        err,
        "Not removed: Boot-out failed: 1: Operation not permitted."
    );
    assert_eq!(r.on_disk().as_deref(), Some(r.expected_text().as_str()));
    assert_eq!(r.host.view().state, EntryState::Installed);
}

#[test]
fn removing_when_nothing_is_installed_asks_launchd_and_changes_nothing() {
    let r = rig();
    let view = r.host.remove().expect("nothing to remove");
    assert_eq!(view.state, EntryState::NotInstalled);
    assert!(r.tree().is_empty());
}

// ── Review round 2 ──────────────────────────────────────────────────────────────────────────

#[test]
fn a_registration_launchd_cannot_confirm_is_unregistered_again_before_the_file_goes() {
    let r = rig();
    *r.launchd.fail_is_loaded_after_bootstrap.lock().unwrap() =
        Some("launchctl did not finish within 20 seconds".into());
    let err = r.host.install(&r.expected_text()).unwrap_err();
    assert_eq!(
        err,
        "Not installed: launchctl did not finish within 20 seconds."
    );
    assert!(
        r.launchd.calls().contains(&format!("bootout {LABEL}")),
        "the job launchd took is unregistered again: {:?}",
        r.launchd.calls()
    );
    assert!(
        !*r.launchd.loaded.lock().unwrap(),
        "no job is left registered"
    );
    assert_eq!(r.on_disk(), None, "the file is removed again");
}

#[test]
fn a_failed_install_that_cannot_be_taken_back_says_what_is_left() {
    let r = rig();
    *r.launchd.fail_is_loaded_after_bootstrap.lock().unwrap() =
        Some("launchctl did not finish within 20 seconds".into());
    *r.launchd.fail_bootout.lock().unwrap() =
        Some("Boot-out failed: 1: Operation not permitted".into());
    let err = r.host.install(&r.expected_text()).unwrap_err();
    assert_eq!(
        err,
        "Not installed: launchctl did not finish within 20 seconds; the entry may still be \
         registered with launchd, because unregistering it failed: Boot-out failed: 1: \
         Operation not permitted."
    );
}

#[test]
fn a_remove_whose_unregister_reports_a_failure_after_launchd_let_go_still_deletes_the_file() {
    let r = rig();
    r.host.install(&r.expected_text()).unwrap();
    *r.launchd.bootout_fails_after_unloading.lock().unwrap() =
        Some("/bin/launchctl did not finish within 60 seconds".into());
    let view = r
        .host
        .remove()
        .expect("launchd no longer lists it, so it is removed");
    assert_eq!(view.state, EntryState::NotInstalled);
    assert_eq!(r.on_disk(), None);
}

#[test]
fn reinstall_waits_until_launchd_lets_the_old_job_go_before_registering_the_new_one() {
    let r = rig();
    plant(&r, &r.expected_text().replace("<true/>", "<false/>"));
    *r.launchd.loaded.lock().unwrap() = true;
    *r.launchd.bootout_lingers.lock().unwrap() = 2;
    let view = r.host.install(&r.expected_text()).expect("reinstalled");
    assert_eq!(view.state, EntryState::Installed);
    let calls = r.launchd.calls();
    let bootout = calls.iter().position(|c| c.starts_with("bootout")).unwrap();
    let bootstrap = calls
        .iter()
        .position(|c| c.starts_with("bootstrap"))
        .unwrap();
    assert_eq!(
        calls[bootout + 1..bootstrap]
            .iter()
            .filter(|c| c.starts_with("is_loaded"))
            .count(),
        3,
        "asked until launchd no longer listed the old job: {calls:?}"
    );
}

#[test]
fn a_program_running_from_a_translocated_copy_is_refused_before_anything_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let bin = dir
        .path()
        .join("AppTranslocation/0A1B/d/Camerata.app/Contents/MacOS");
    std::fs::create_dir_all(&bin).unwrap();
    let program = bin.join("camerata");
    std::fs::write(&program, "made-up program").unwrap();
    let launchd = Arc::new(Recording::default());
    let host = SchedulerHost::with_parts(HostParts {
        mac: true,
        home: Some(home.clone()),
        program: Some(program.clone()),
        launchd: launchd.clone(),
        probe: Arc::new(Probe::default()),
    });
    let text = host.view().install_text.unwrap();
    assert_eq!(
        host.install(&text).unwrap_err(),
        "Not installed: Camerata is running from a temporary copy macOS made of it, which is \
         gone once the app quits; move Camerata to Applications and open it from there."
    );
    assert!(launchd.calls().is_empty());
    assert!(!home.join("Library").exists(), "nothing written");
}
