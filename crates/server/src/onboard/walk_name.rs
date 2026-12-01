//! The name a walk gives a path it met on disk (GitHub #360).
//!
//! A directory walk hands back the platform's own path, which on Linux can hold bytes that are not
//! UTF-8. Such a path used to be turned into text with `to_string_lossy`, which reads every
//! invalid byte as U+FFFD: the file was then read under a name it does not have, while
//! `git ls-files` named the same file as not read ([`super::name_not_text_label`]), so one file
//! was both read and named as not read. [`WalkName::of`] is the one conversion every walk uses
//! now: a name that is UTF-8 is text as before, and one that is not is shown exactly as
//! `git ls-files` shows it (each invalid byte as an uppercase hex escape,
//! [`super::display_non_utf8_path`]), so the two meet as the same name and the file is named as
//! not read once, never read. macOS cannot hold such a name, so this only matters on Linux.

use std::path::Path;

/// A walked path's name, relative to the repository root, forward-slashed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum WalkName {
    /// The name is UTF-8 text.
    Text(String),
    /// The name is not UTF-8 text, shown with each invalid byte as an uppercase hex escape
    /// (`caf\xE9.py`). The file is never opened by this name.
    NotText(String),
}

impl WalkName {
    /// The name of `rel` (a path relative to the repository root).
    pub(super) fn of(rel: &Path) -> Self {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let bytes = rel.as_os_str().as_bytes();
            match std::str::from_utf8(bytes) {
                Ok(text) => WalkName::Text(text.replace('\\', "/")),
                Err(_) => WalkName::NotText(super::display_non_utf8_path(bytes)),
            }
        }
        #[cfg(not(unix))]
        {
            match rel.to_str() {
                Some(text) => WalkName::Text(text.replace('\\', "/")),
                // A name Windows holds that is not valid UTF-16 has no lossless text form; it is
                // still named as not read, never read.
                None => WalkName::NotText(rel.to_string_lossy().replace('\\', "/")),
            }
        }
    }

    /// The name as it is shown and matched: the text, or the hex-escaped form.
    pub(super) fn shown(&self) -> &str {
        match self {
            WalkName::Text(name) | WalkName::NotText(name) => name,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_utf8_name_is_its_text_forward_slashed() {
        assert_eq!(
            WalkName::of(Path::new("src/main.rs")),
            WalkName::Text("src/main.rs".to_string())
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_utf8_is_shown_as_git_ls_files_shows_it() {
        use std::os::unix::ffi::OsStrExt;
        let name = WalkName::of(Path::new(std::ffi::OsStr::from_bytes(b"src/caf\xe9.py")));
        assert_eq!(name, WalkName::NotText("src/caf\\xE9.py".to_string()));
        assert_eq!(
            name.shown(),
            super::super::display_non_utf8_path(b"src/caf\xe9.py")
        );
    }
}
