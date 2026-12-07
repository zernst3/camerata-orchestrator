//! The one clock the undo windows read (#779).
//!
//! Every undo bar (the detail's, the Tree dock, the Escalations dock) arms and counts down on
//! milliseconds from [`now_ms`]. In production that is the real time since the pane started, so
//! the window is the real five seconds. The click-through harness sets `CAMERATA_UNDO_CLOCK_FILE`
//! to a file it owns; then the clock reads its milliseconds from that file instead (a missing or
//! unreadable file falls back to the real clock), so a test holds a window open by leaving the file alone and closes
//! it by writing a value past the window, and nothing depends on how fast the machine is.

use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Instant,
};

/// Where the manual clock lives, when a harness asked for one.
fn manual_clock() -> Option<&'static PathBuf> {
    static FILE: OnceLock<Option<PathBuf>> = OnceLock::new();
    FILE.get_or_init(|| std::env::var_os("CAMERATA_UNDO_CLOCK_FILE").map(PathBuf::from))
        .as_ref()
}

/// The undo clock's reading in milliseconds; `epoch` is when the pane started.
pub(crate) fn now_ms(epoch: Instant) -> u64 {
    manual_clock()
        .and_then(|file| read_manual(file))
        .unwrap_or_else(|| real_ms(epoch))
}

/// The real clock: milliseconds since the pane started.
fn real_ms(epoch: Instant) -> u64 {
    u64::try_from(epoch.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// What the manual clock's file says; `None` for a missing, unreadable or garbled file, so the
/// real clock runs instead and the env variable can never freeze a window by accident.
fn read_manual(file: &Path) -> Option<u64> {
    std::fs::read_to_string(file).ok()?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manual_clock_reads_its_file_and_a_bad_file_falls_back_to_the_real_clock() {
        let dir = tempfile::tempdir().expect("a folder");
        let file = dir.path().join("clock");
        assert_eq!(read_manual(&file), None, "no file: the real clock runs");
        std::fs::write(&file, "10000\n").unwrap();
        assert_eq!(read_manual(&file), Some(10_000));
        std::fs::write(&file, "soon").unwrap();
        assert_eq!(read_manual(&file), None, "garbled: the real clock runs");
    }

    #[test]
    fn without_a_manual_clock_the_real_time_runs() {
        // The test environment sets no CAMERATA_UNDO_CLOCK_FILE: production's clock.
        let epoch = Instant::now() - std::time::Duration::from_millis(1_500);
        assert!(now_ms(epoch) >= 1_500);
    }
}
