//! Where Camerata keeps its per-user stores, with one seam for tests and sandboxes.
//!
//! The one implementation (#566): `camerata-server` re-exports it from `app_dirs`, and the app
//! reads it to know which folder the server it starts or attaches to must report.
//!
//! Every store (`projects.json`, `inspections/`, `scan-cache.json`, ...) lives under
//! `<data_dir>/camerata/`. `data_dir` is the platform's per-user application-data directory
//! (`dirs::data_dir()`), unless `CAMERATA_DATA_DIR` is set to a non-empty path, in which case
//! that path replaces it. The override is read ONLY when set, so a normal install is unchanged.
//!
//! The override exists so a process that must not touch the real stores (an end-to-end test, a
//! sandboxed run) can point the whole store tree at a temporary directory. The tooling
//! directory (`tool_provisioning::tooling_dir`) deliberately does NOT follow it: those are
//! shared tool binaries, never client data, and re-provisioning them per sandbox would cost
//! minutes.
//!
//! # Tests
//!
//! A Camerata binary a test started (the same marks as the state folder guard:
//! nextest's `NEXTEST_RUN_ID`, `CARGO_TARGET_TMPDIR` from a runner that passes it on, or
//! `state_dir::TEST_SPAWN_ENV`, which `camerata_test_env::offline_command` sets) refuses this
//! machine's real app data folder (#985). With no `CAMERATA_DATA_DIR` and a platform folder
//! outside the temp dir, [`data_dir`] prints one line naming the variable to set and the real
//! folder, and the process exits with `state_dir::TEST_SPAWN_REFUSAL_EXIT` before anything there
//! is read or written. On macOS the default app data folder is the default state folder, so a
//! binary given only `CAMERATA_STATE_DIR` would otherwise still reach it. A cargo test binary
//! itself (`target/<profile>/deps/...`) is not refused here: it would end the test process, and
//! in process tests set the override through `camerata_test_env::EnvGuard`.

use std::path::{Path, PathBuf};

/// Environment variable that replaces the platform data directory. See the module docs.
pub const DATA_DIR_ENV: &str = "CAMERATA_DATA_DIR";

/// `CAMERATA_DATA_DIR` when set and non-blank, otherwise `dirs::data_dir()`.
///
/// In a binary a test started, the platform folder outside the temp dir is refused: the process
/// prints one line and exits (see the module docs).
pub fn data_dir() -> Option<PathBuf> {
    let resolved = data_dir_from(std::env::var_os(DATA_DIR_ENV).as_deref(), dirs::data_dir());
    let overridden =
        std::env::var_os(DATA_DIR_ENV).is_some_and(|v| !v.to_string_lossy().trim().is_empty());
    let test_binary = std::env::current_exe()
        .ok()
        .is_some_and(|exe| crate::state_dir::is_cargo_test_binary(&exe));
    if refuse_in_test(
        overridden,
        test_binary,
        crate::state_dir::started_by_test(),
        resolved.as_deref(),
        &std::env::temp_dir(),
    ) {
        if let Some(real) = &resolved {
            eprintln!("{}", refusal(real));
        }
        std::process::exit(crate::state_dir::TEST_SPAWN_REFUSAL_EXIT)
    }
    resolved
}

/// The pure rule behind the test guard of [`data_dir`]: refuse when a test started this binary
/// (it is not a cargo test binary itself), no override names the folder, and the platform
/// folder is outside `temp`. No platform folder at all is nothing to refuse.
fn refuse_in_test(
    overridden: bool,
    test_binary: bool,
    started_by_test: bool,
    resolved: Option<&Path>,
    temp: &Path,
) -> bool {
    !overridden
        && !test_binary
        && started_by_test
        && resolved.is_some_and(|dir| !dir.starts_with(temp))
}

/// The one line a binary a test started prints before it exits with
/// `state_dir::TEST_SPAWN_REFUSAL_EXIT`. It names the store root, `<data dir>/camerata`.
fn refusal(platform: &Path) -> String {
    format!(
        "[camerata] Refused: a test started this Camerata binary without {DATA_DIR_ENV}, so it \
         would read or write this machine's real app data folder ({}). Set {DATA_DIR_ENV} to a \
         temp folder on the command that starts it.",
        platform.join("camerata").display()
    )
}

/// The pure resolution behind [`data_dir`], so it is testable without touching the process
/// environment.
fn data_dir_from(
    override_dir: Option<&std::ffi::OsStr>,
    platform: Option<PathBuf>,
) -> Option<PathBuf> {
    match override_dir {
        Some(v) if !v.to_string_lossy().trim().is_empty() => Some(PathBuf::from(v)),
        _ => platform,
    }
}

/// `<data_dir>/camerata`, the root every store shares.
pub fn camerata_dir() -> Option<PathBuf> {
    data_dir().map(|d| d.join("camerata"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn override_wins_when_set() {
        let got = data_dir_from(Some(OsStr::new("/tmp/x")), Some(PathBuf::from("/real")));
        assert_eq!(got, Some(PathBuf::from("/tmp/x")));
    }

    #[test]
    fn blank_override_falls_back_to_the_platform_dir() {
        let platform = Some(PathBuf::from("/real"));
        assert_eq!(
            data_dir_from(Some(OsStr::new("  ")), platform.clone()),
            platform
        );
        assert_eq!(
            data_dir_from(Some(OsStr::new("")), platform.clone()),
            platform
        );
        assert_eq!(data_dir_from(None, platform.clone()), platform);
    }

    #[test]
    fn no_platform_dir_and_no_override_is_none() {
        assert_eq!(data_dir_from(None, None), None);
    }

    /// #985: only a binary a test started, with no override and a real folder outside the temp
    /// dir, is refused. A cargo test binary, an override, a folder inside the temp dir and no
    /// folder at all are not.
    #[test]
    fn the_test_guard_refuses_only_a_started_binary_on_a_real_folder() {
        let temp = Path::new("/tmp");
        let real = Some(Path::new("/home/acme/.local/share"));
        let inside = Some(Path::new("/tmp/home/.local/share"));
        assert!(refuse_in_test(false, false, true, real, temp));
        assert!(!refuse_in_test(true, false, true, real, temp));
        assert!(!refuse_in_test(false, true, true, real, temp));
        assert!(!refuse_in_test(false, false, false, real, temp));
        assert!(!refuse_in_test(false, false, true, inside, temp));
        assert!(!refuse_in_test(false, false, true, None, temp));
    }

    #[test]
    fn the_refusal_names_the_variable_and_the_real_store_root() {
        let line = refusal(Path::new("/home/acme/.local/share"));
        assert!(line.starts_with(
            "[camerata] Refused: a test started this Camerata binary without CAMERATA_DATA_DIR"
        ));
        assert!(line.contains("/home/acme/.local/share/camerata"), "{line}");
        assert!(
            line.contains("Set CAMERATA_DATA_DIR to a temp folder"),
            "{line}"
        );
    }
}
