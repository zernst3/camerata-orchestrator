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

use std::path::PathBuf;

/// Environment variable that replaces the platform data directory. See the module docs.
pub const DATA_DIR_ENV: &str = "CAMERATA_DATA_DIR";

/// `CAMERATA_DATA_DIR` when set and non-blank, otherwise `dirs::data_dir()`.
///
/// While the process is a test, an override whose stores folder (`<override>/camerata`) is inside
/// this machine's real app data folder fails the test (#1134): a cargo test binary panics and a
/// binary a test started exits 86. The override is the one route to the real folder that a test
/// controls, and it is checked as a place, not a spelling (`..`, a relative path, a link and, on
/// macOS, letter case). See `state_dir` for the rule, which the state folder's override shares.
pub fn data_dir() -> Option<PathBuf> {
    let override_dir = std::env::var_os(DATA_DIR_ENV);
    let dir = data_dir_from(override_dir.as_deref(), dirs::data_dir());
    let overridden = override_dir
        .as_deref()
        .is_some_and(|v| !v.to_string_lossy().trim().is_empty());
    if let (true, Some(base)) = (overridden, dir.as_deref()) {
        crate::state_dir::refuse_override_in_real_folder(
            DATA_DIR_ENV,
            "app data folder",
            &base.join("camerata"),
            &[crate::state_dir::real_app_data_folder()],
        );
    }
    dir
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

/// The person's Documents folder, for a file they save themselves. Nothing is kept there.
pub fn documents_dir() -> Option<PathBuf> {
    dirs::document_dir()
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
}
