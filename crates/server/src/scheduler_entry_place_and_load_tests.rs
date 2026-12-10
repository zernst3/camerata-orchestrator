#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #1002: where the scheduler entry's program may live, and the row asking launchd whether the
//! entry is loaded. The same temporary home folder and recording launchd as
//! `scheduler_entry_tests.rs`; no test writes to the real LaunchAgents folder or calls the real
//! launchd.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::tests::{Probe, Recording};
use super::*;

// ── A program on a mounted disk ─────────────────────────────────────────────────────────────

/// The refusal for a program on a mounted disk, as the install dialog shows it.
const ON_VOLUMES: &str = "Not installed: Camerata is running from a disk image or another disk \
     under /Volumes, which is gone once it is ejected; move Camerata to Applications and open it \
     from there.";

#[test]
fn a_program_running_from_a_mounted_disk_image_is_refused_before_anything_is_written() {
    // Both spellings: the Mac's disk ignores letter case, so `/volumes` is the same folder.
    for program in [
        "/Volumes/Camerata/Camerata.app/Contents/MacOS/camerata",
        "/volumes/Camerata/Camerata.app/Contents/MacOS/camerata",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let launchd = Arc::new(Recording::default());
        let probe = Arc::new(Probe::default());
        let host = SchedulerHost::with_parts(HostParts {
            mac: true,
            home: Some(home.clone()),
            program: Some(PathBuf::from(program)),
            launchd: launchd.clone(),
            probe: probe.clone(),
        });
        let text = host.view().install_text.expect("the entry builds");
        assert_eq!(host.install(&text).unwrap_err(), ON_VOLUMES, "{program}");
        assert!(launchd.calls().is_empty(), "launchd was never asked");
        assert!(
            probe.calls.lock().unwrap().is_empty(),
            "the program was never run"
        );
        assert!(!home.join("Library").exists(), "nothing written");
    }
}

#[test]
fn only_the_top_volumes_folder_counts_as_a_mounted_disk() {
    for allowed in [
        "/Applications/Camerata.app/Contents/MacOS/camerata",
        "/System/Volumes/Data/Applications/Camerata.app/Contents/MacOS/camerata",
        "/Users/auditor/Applications/Volumes/Camerata.app/Contents/MacOS/camerata",
        "/VolumesArchive/Camerata.app/Contents/MacOS/camerata",
    ] {
        assert_eq!(unsteady_place(Path::new(allowed)), None, "{allowed}");
    }
    assert_eq!(
        unsteady_place(Path::new("/VOLUMES/Camerata/camerata")),
        Some(ON_MOUNTED_DISK)
    );
}

// ── The row asks launchd ────────────────────────────────────────────────────────────────────

use camerata_api_types::scheduler_entry::{
    launchd_did_not_answer, RowButton, RowStatus, LAUNCHD_UNANSWERED_SENTENCE, NOT_LOADED_SENTENCE,
};
use camerata_app_core::launchd_entry::LABEL;

use super::tests::{plant, rig};

#[test]
fn an_entry_file_launchd_is_not_running_is_blocked_and_offers_reinstall() {
    let r = rig();
    plant(&r, &r.expected_text());
    let tree = r.tree();
    let view = r.host.view();
    assert_eq!(view.state, EntryState::NotLoaded);
    assert_eq!(view.status(), RowStatus::Blocked);
    assert_eq!(view.sentence, NOT_LOADED_SENTENCE);
    assert_eq!(
        view.state.buttons(),
        &[RowButton::Show, RowButton::Reinstall, RowButton::Remove]
    );
    assert_eq!(
        view.on_disk_text.as_deref(),
        Some(r.expected_text().as_str())
    );
    assert_eq!(view.launchd_error, None);
    assert_eq!(
        r.launchd.calls(),
        vec![format!("is_loaded {LABEL}")],
        "the row asks launchd once"
    );
    assert_eq!(r.tree(), tree, "showing the row writes nothing");

    // Reinstall registers the file again; the row then reads Installed.
    let view = r.host.install(&r.expected_text()).expect("reinstalled");
    assert_eq!(view.state, EntryState::Installed);
    assert!(*r.launchd.loaded.lock().unwrap());
}

#[test]
fn an_entry_file_launchd_is_running_is_installed_and_launchd_was_asked() {
    let r = rig();
    plant(&r, &r.expected_text());
    *r.launchd.loaded.lock().unwrap() = true;
    let view = r.host.view();
    assert_eq!(view.state, EntryState::Installed);
    assert_eq!(view.status(), RowStatus::Pass);
    assert_eq!(r.launchd.calls(), vec![format!("is_loaded {LABEL}")]);
}

#[test]
fn each_view_asks_launchd_again_so_a_job_let_go_since_reads_blocked() {
    let r = rig();
    r.host.install(&r.expected_text()).expect("installed");
    assert_eq!(r.host.view().state, EntryState::Installed);
    // The job is let go outside Camerata (`launchctl bootout`, or launchd refused it at login).
    *r.launchd.loaded.lock().unwrap() = false;
    assert_eq!(r.host.view().state, EntryState::NotLoaded);
}

#[test]
fn an_entry_file_launchd_cannot_be_asked_about_is_blocked_and_says_why() {
    let r = rig();
    plant(&r, &r.expected_text());
    *r.launchd.fail_is_loaded.lock().unwrap() =
        Some("launchctl did not finish within 20 seconds".into());
    let view = r.host.view();
    assert_eq!(view.state, EntryState::LaunchdUnanswered);
    assert_eq!(view.status(), RowStatus::Blocked);
    assert_eq!(view.sentence, LAUNCHD_UNANSWERED_SENTENCE);
    assert_eq!(
        view.launchd_error.as_deref(),
        Some("launchd did not answer: launchctl did not finish within 20 seconds.")
    );
    assert_eq!(
        view.launchd_error,
        Some(launchd_did_not_answer(
            "launchctl did not finish within 20 seconds"
        ))
    );
    assert!(view.state.buttons().contains(&RowButton::Reinstall));
}

#[test]
fn an_out_of_date_or_missing_entry_is_judged_from_the_file_without_asking_launchd() {
    let r = rig();
    // No file: Not installed, launchd not asked.
    assert_eq!(r.host.view().state, EntryState::NotInstalled);
    // A file that differs is already Blocked with Reinstall; launchd is not asked.
    plant(&r, &r.expected_text().replace("<true/>", "<false/>"));
    assert_eq!(r.host.view().state, EntryState::Differs);
    assert!(r.launchd.calls().is_empty(), "{:?}", r.launchd.calls());
}
