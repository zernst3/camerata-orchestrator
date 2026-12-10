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
