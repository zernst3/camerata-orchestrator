//! Whether this app runs from the packaged Mac app (#1184), and what changes when it does.
//!
//! `scripts/build-app.sh` puts the three binaries in one bundle,
//! `Camerata.app/Contents/MacOS/{camerata-ui, camerata-server, camerata-key-reader}`, and the
//! operator opens it from Applications or the Dock. Two things differ from a `cargo run`:
//!
//! * **No command on screen.** The person in front of a packaged app has no checkout and no
//!   terminal, so a screen must name what they can do (quit the other copy, reinstall), never a
//!   command. The screens ask [`running_packaged`].
//! * **The PATH.** An app opened from Finder or the Dock inherits the minimal system PATH
//!   (`/usr/bin:/bin:/usr/sbin:/sbin`), which omits where Homebrew, Docker Desktop and user
//!   installs put their tools. The server the app starts runs those tools (git hosting helpers,
//!   the container tool, the scan tools, the `claude` CLI), so the app hands it a PATH with the
//!   usual install folders added ([`server_path`]). The list is fixed, not read from a login
//!   shell: a shell started at launch can hang on a prompt or print into the value.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// Whether `exe` is the executable of a macOS app bundle: `<name>.app/Contents/MacOS/<exe>`.
/// Pure, so the rule is tested without a bundle.
pub fn is_bundle_executable(exe: &Path) -> bool {
    let Some(macos) = exe.parent() else {
        return false;
    };
    let Some(contents) = macos.parent() else {
        return false;
    };
    let Some(bundle) = contents.parent() else {
        return false;
    };
    macos.file_name() == Some(OsStr::new("MacOS"))
        && contents.file_name() == Some(OsStr::new("Contents"))
        && bundle
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
}

/// Whether THIS process runs from a packaged app. An unreadable executable path is not packaged
/// (the developer screens show, as they always did).
pub fn running_packaged() -> bool {
    std::env::current_exe()
        .ok()
        .is_some_and(|exe| is_bundle_executable(&exe))
}

/// The install folders added to the server's PATH, in order, when they exist. `~` is the user's
/// home folder.
pub const EXTRA_PATH_DIRS: &[&str] = &[
    "/opt/homebrew/bin",
    "/opt/homebrew/sbin",
    "/usr/local/bin",
    "~/.docker/bin",
    "~/.local/bin",
    "~/.cargo/bin",
];

/// The PATH a packaged app's server gets: every entry of `current` as it was, in order, then each
/// folder of [`EXTRA_PATH_DIRS`] that `exists` and is not already there. `None` when nothing is
/// added (the server keeps the inherited PATH untouched) or when `current` is not valid UTF-8
/// (it is passed on as it is rather than rewritten). A `~` folder is skipped without a `home`.
pub fn server_path(
    current: Option<&OsStr>,
    home: Option<&Path>,
    exists: impl Fn(&Path) -> bool,
) -> Option<String> {
    let current = match current {
        Some(value) => Some(value.to_str()?.to_string()),
        None => None,
    };
    let mut entries: Vec<PathBuf> = current
        .as_deref()
        .map(|value| std::env::split_paths(value).collect())
        .unwrap_or_default();
    let mut added = false;
    for dir in EXTRA_PATH_DIRS {
        let candidate = match dir.strip_prefix("~/") {
            Some(rest) => match home {
                Some(home) => home.join(rest),
                None => continue,
            },
            None => PathBuf::from(dir),
        };
        if entries.contains(&candidate) || !exists(&candidate) {
            continue;
        }
        entries.push(candidate);
        added = true;
    }
    if !added {
        return None;
    }
    let joined: OsString = std::env::join_paths(entries).ok()?;
    joined.into_string().ok()
}

/// The environment the app adds to the server it starts: in a packaged app, the PATH of
/// [`server_path`] for this process; otherwise nothing (a `cargo run` inherits the developer's
/// shell PATH, which already has them).
pub fn server_env(packaged: bool) -> Vec<(String, String)> {
    if !packaged {
        return Vec::new();
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let current = std::env::var_os("PATH");
    server_path(current.as_deref(), home.as_deref(), Path::is_dir)
        .map(|path| vec![("PATH".to_string(), path)])
        .unwrap_or_default()
}

/// The checkout this app was built from: the workspace root, two folders above this crate's
/// manifest. The server reads its rule library from there in every build (`crates/rules`), so it
/// is a folder the packaged app already depends on.
pub fn built_checkout() -> Option<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
}

/// The folder a packaged app starts its server in: `checkout` when it is a folder that exists.
/// An app opened from Finder runs in `/`, so a server started there would miss every file it
/// reads relative to its folder (the shipped `.camerata/features.toml`, which keeps the SOC-2
/// lens off). `None` for a `cargo run` (the server inherits the developer's folder, as before) and
/// for a checkout that is gone (the server then starts where the app runs).
pub fn server_dir(
    packaged: bool,
    checkout: Option<&Path>,
    is_dir: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    if !packaged {
        return None;
    }
    checkout.filter(|dir| is_dir(dir)).map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_executable_inside_an_app_bundle_is_packaged() {
        assert!(is_bundle_executable(Path::new(
            "/Applications/Camerata.app/Contents/MacOS/camerata-ui"
        )));
        assert!(is_bundle_executable(Path::new(
            "/Users/auditor/target/app/Camerata.APP/Contents/MacOS/camerata-ui"
        )));
    }

    #[test]
    fn a_cargo_build_or_a_loose_binary_is_not_packaged() {
        for exe in [
            "/repo/target/debug/camerata-ui",
            "/repo/target/release/camerata-ui",
            "/repo/target/debug/deps/camerata_ui-0123456789abcdef",
            "/Applications/Camerata.app/camerata-ui",
            "/Applications/Camerata.app/Contents/camerata-ui",
            "/Applications/Camerata/Contents/MacOS/camerata-ui",
            "/Applications/Camerata.app/Contents/Resources/camerata-ui",
            "camerata-ui",
            "/",
        ] {
            assert!(!is_bundle_executable(Path::new(exe)), "{exe}");
        }
    }

    #[test]
    fn this_test_binary_is_not_packaged() {
        assert!(!running_packaged());
        assert!(server_env(false).is_empty());
    }

    #[test]
    fn a_packaged_app_starts_its_server_in_the_checkout_it_was_built_from() {
        let checkout = Path::new("/repo");
        assert_eq!(
            server_dir(true, Some(checkout), |_| true),
            Some(PathBuf::from("/repo"))
        );
        assert_eq!(
            server_dir(false, Some(checkout), |_| true),
            None,
            "cargo run"
        );
        assert_eq!(
            server_dir(true, Some(checkout), |_| false),
            None,
            "the checkout is gone"
        );
        assert_eq!(server_dir(true, None, |_| true), None);
    }

    #[test]
    fn the_built_checkout_holds_the_rule_library() {
        let checkout = built_checkout().expect("two folders above the crate");
        assert!(
            checkout.join("crates").join("rules").is_dir(),
            "{checkout:?}"
        );
        assert!(
            checkout.join(".camerata").join("features.toml").is_file(),
            "{checkout:?}"
        );
    }

    #[test]
    fn the_finder_path_gains_the_install_folders_that_exist_in_order() {
        let home = Path::new("/Users/auditor");
        let present = [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/Users/auditor/.local/bin",
        ];
        let got = server_path(
            Some(OsStr::new("/usr/bin:/bin:/usr/sbin:/sbin")),
            Some(home),
            |p| present.iter().any(|d| Path::new(d) == p),
        );
        assert_eq!(
            got.as_deref(),
            Some(
                "/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin:/usr/local/bin:\
                 /Users/auditor/.local/bin"
            )
        );
    }

    #[test]
    fn a_folder_already_on_the_path_is_not_added_twice_and_nothing_added_means_none() {
        let got = server_path(Some(OsStr::new("/opt/homebrew/bin:/usr/bin")), None, |p| {
            p == Path::new("/opt/homebrew/bin")
        });
        assert_eq!(
            got, None,
            "nothing new: the inherited PATH is kept as it is"
        );
    }

    #[test]
    fn no_home_skips_the_home_folders_and_no_path_starts_from_empty() {
        let got = server_path(None, None, |_| true);
        assert_eq!(
            got.as_deref(),
            Some("/opt/homebrew/bin:/opt/homebrew/sbin:/usr/local/bin")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_is_not_utf8_is_left_alone() {
        use std::os::unix::ffi::OsStrExt;
        let odd = OsStr::from_bytes(b"/usr/bin:/odd\xff");
        assert_eq!(server_path(Some(odd), None, |_| true), None);
    }
}
