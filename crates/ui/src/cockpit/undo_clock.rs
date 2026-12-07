//! The clock the review lanes' three undo bars read (#779).
//!
//! The detail's bar, the Tree dock and the Escalations dock arm and count down on milliseconds
//! from [`now_ms`]. In the product that is the real time since the pane started: the window is the
//! real five seconds. The click-through build (feature `liveview-review`) can read a manual clock
//! instead: when `CAMERATA_UNDO_CLOCK_FILE` names a file, `now_ms` reads its milliseconds from
//! it (a missing or unreadable file falls back to the real clock), so a test holds a window open
//! by leaving the file alone and closes it by writing a value past the window, and nothing
//! depends on how fast the machine is. Without that feature the manual clock is not compiled in:
//! the shipped binary never reads the variable. (The scan findings table's undo keeps its own
//! clock.)

use std::{
    path::{Path, PathBuf},
    time::Instant,
};

/// Where the manual clock lives, when a harness asked for one.
#[cfg(feature = "liveview-review")]
fn manual_clock() -> Option<&'static PathBuf> {
    static FILE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    FILE.get_or_init(|| std::env::var_os("CAMERATA_UNDO_CLOCK_FILE").map(PathBuf::from))
        .as_ref()
}

/// The shipped build has no manual clock: the variable is never read.
#[cfg(not(feature = "liveview-review"))]
fn manual_clock() -> Option<&'static PathBuf> {
    None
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
#[cfg_attr(not(feature = "liveview-review"), allow(dead_code))]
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
