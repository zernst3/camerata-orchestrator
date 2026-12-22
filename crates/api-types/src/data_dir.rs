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
//! Under a test this machine's real app data folder is never used (#985), by the same marks as
//! the state folder guard. With no `CAMERATA_DATA_DIR` and a platform folder outside the temp
//! dir:
//!
//! - a cargo test binary itself (`target/<profile>/deps/...`) is redirected: [`data_dir`]
//!   returns `<temp>/camerata-test-data`, so every store an in process test opens (the
//!   `vuln-intel` cache, the schedule store, ...) lives under
//!   `<temp>/camerata-test-data/camerata`. A test that wants its own folder still sets the
//!   override through `camerata_test_env::EnvGuard`;
//! - a Camerata binary a test started (nextest's `NEXTEST_RUN_ID`, `CARGO_TARGET_TMPDIR` from a
//!   runner that passes it on or `state_dir::TEST_SPAWN_ENV`, which
//!   `camerata_test_env::offline_command` sets) is refused: [`data_dir`] prints one line naming
//!   the variable to set and the real folder, and the process exits with
//!   `state_dir::TEST_SPAWN_REFUSAL_EXIT` before anything there is read or written. On macOS the
//!   default app data folder is the default state folder, so a binary given only
//!   `CAMERATA_STATE_DIR` would otherwise still reach it.

use std::path::{Path, PathBuf};

/// Environment variable that replaces the platform data directory. See the module docs.
pub const DATA_DIR_ENV: &str = "CAMERATA_DATA_DIR";

/// `CAMERATA_DATA_DIR` when set and non-blank, otherwise `dirs::data_dir()`.
///
/// While the process is a test, an override whose stores folder (`<override>/camerata`) is inside
/// this machine's real app data folder fails the test (#1134): a cargo test binary panics and a
/// binary a test started exits 86. The override is the one route to the real folder that a test
/// controls, and it is checked as a place, not a spelling (`..`, a relative path, a link and, on
/// macOS, letter case). See `state_dir` for the rule, which the state folder's override shares.
///
/// Under a test without an override the platform folder outside the temp dir is never used (see
/// the module docs): a cargo test binary gets `<temp>/camerata-test-data` in its place, and a
/// binary a test started prints one line and exits.
pub fn data_dir() -> Option<PathBuf> {
    let override_dir = std::env::var_os(DATA_DIR_ENV);
    let resolved = data_dir_from(override_dir.as_deref(), dirs::data_dir());
    let overridden = override_dir
        .as_deref()
        .is_some_and(|v| !v.to_string_lossy().trim().is_empty());
    if let (true, Some(base)) = (overridden, resolved.as_deref()) {
        crate::state_dir::refuse_override_in_real_folder(
            DATA_DIR_ENV,
            "app data folder",
            &base.join("camerata"),
            &[crate::state_dir::real_app_data_folder()],
        );
    }
    let test_binary = std::env::current_exe()
        .ok()
        .is_some_and(|exe| crate::state_dir::is_cargo_test_binary(&exe));
    let temp = std::env::temp_dir();
    match data_guard(
        overridden,
        test_binary,
        crate::state_dir::started_by_test(),
        resolved.as_deref(),
        &temp,
    ) {
        DataGuard::Off => resolved,
        DataGuard::Redirect => Some(test_data_dir(&temp)),
        DataGuard::Refuse => {
            if let Some(real) = &resolved {
                crate::print::errln!("{}", refusal(real));
            }
            std::process::exit(crate::state_dir::TEST_SPAWN_REFUSAL_EXIT)
        }
    }
}

/// What the test guard of [`data_dir`] does with the resolved folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DataGuard {
    /// Not under a test, an override names the folder or the folder is inside the temp dir:
    /// use it as resolved.
    Off,
    /// A cargo test binary: use [`test_data_dir`] under the temp dir.
    Redirect,
    /// A binary a test started: refuse and exit.
    Refuse,
}

/// The pure rule behind the test guard of [`data_dir`]. An override or a folder inside `temp`
/// is used as is. Otherwise a cargo test binary is redirected (also when no platform folder
/// exists, so a test always resolves the same place) and a binary a test started is refused.
/// A started binary with no platform folder has nothing to refuse.
fn data_guard(
    overridden: bool,
    test_binary: bool,
    started_by_test: bool,
    resolved: Option<&Path>,
    temp: &Path,
) -> DataGuard {
    let outside_temp = resolved.is_none_or(|dir| !dir.starts_with(temp));
    if overridden || !outside_temp {
        DataGuard::Off
    } else if test_binary {
        DataGuard::Redirect
    } else if started_by_test && resolved.is_some() {
        DataGuard::Refuse
    } else {
        DataGuard::Off
    }
}

/// The app data folder a cargo test binary uses in place of the platform folder:
/// `<temp>/camerata-test-data`, so the store root is `<temp>/camerata-test-data/camerata`.
fn test_data_dir(temp: &Path) -> PathBuf {
    temp.join("camerata-test-data")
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

    /// #985: a binary a test started, with no override and a real folder outside the temp dir,
    /// is refused. A cargo test binary on that folder is redirected under the temp dir. An
    /// override, a folder inside the temp dir and no folder at all leave the guard off.
    #[test]
    fn the_test_guard_refuses_only_a_started_binary_on_a_real_folder() {
        let temp = Path::new("/tmp");
        let real = Some(Path::new("/home/acme/.local/share"));
        let inside = Some(Path::new("/tmp/home/.local/share"));
        assert_eq!(
            data_guard(false, false, true, real, temp),
            DataGuard::Refuse
        );
        assert_eq!(
            data_guard(false, true, true, real, temp),
            DataGuard::Redirect
        );
        assert_eq!(
            data_guard(false, true, false, real, temp),
            DataGuard::Redirect
        );
        assert_eq!(data_guard(true, false, true, real, temp), DataGuard::Off);
        assert_eq!(data_guard(true, true, true, real, temp), DataGuard::Off);
        assert_eq!(data_guard(false, false, false, real, temp), DataGuard::Off);
        assert_eq!(data_guard(false, false, true, inside, temp), DataGuard::Off);
        assert_eq!(data_guard(false, true, true, inside, temp), DataGuard::Off);
        assert_eq!(data_guard(false, false, true, None, temp), DataGuard::Off);
        assert_eq!(
            data_guard(false, true, true, None, temp),
            DataGuard::Redirect
        );
    }

    /// The redirect target is one fixed folder under the temp dir, so every store a cargo test
    /// binary opens without an override lands under `<temp>/camerata-test-data/camerata`.
    #[test]
    fn a_redirected_test_binary_gets_a_folder_under_the_temp_dir() {
        let temp = Path::new("/tmp");
        assert_eq!(
            test_data_dir(temp),
            PathBuf::from("/tmp/camerata-test-data")
        );
        assert!(test_data_dir(temp).join("camerata").starts_with(temp));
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
