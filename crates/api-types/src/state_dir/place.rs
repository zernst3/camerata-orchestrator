//! Where a path really is, so the override tripwire compares places and not spellings (#1134).
//!
//! A path can name a folder in more than one way: `..` that climbs out and back in, a relative
//! path from the working folder, a link to the folder or letter case on a volume that ignores it.
//! A [`Place`] holds the forms the tripwire compares:
//!
//! * the **spelled** form: absolute (a relative path is taken from the working folder) with `.`
//!   and `..` folded in the text, and
//! * the **resolved** form: the path walked one component at a time, a link followed wherever the
//!   part so far exists (a `..` is taken after that, as the operating system takes it), and the
//!   rest kept as spelled. So a folder that does not exist yet is still placed by its nearest
//!   existing ancestor.
//!
//! A place is inside another when ANY form of the first is inside ANY form of the second. Either
//! form being inside is enough to refuse: the spelled form catches a folder that is made later,
//! the resolved form catches a link. Letter case is ignored on macOS only. Not detected: a hard
//! link, a bind mount, and a volume that ignores case other than the macOS default.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use super::Platform;

/// A path in the forms the tripwire compares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Place {
    forms: Vec<PathBuf>,
}

impl Place {
    /// `path` made absolute against `cwd`, in both forms (one when they are the same).
    pub(super) fn of(path: &Path, cwd: &Path) -> Self {
        let absolute = if path.is_absolute() {
            path.to_path_buf()
        } else {
            cwd.join(path)
        };
        let spelled = folded(&absolute);
        let resolved = resolved(&absolute);
        let mut forms = vec![spelled];
        if !forms.contains(&resolved) {
            forms.push(resolved);
        }
        Self { forms }
    }

    /// True when some form of `self` is inside (or is) some form of `outer`.
    pub(super) fn is_inside(&self, outer: &Self, platform: Platform) -> bool {
        self.forms.iter().any(|inner| {
            outer
                .forms
                .iter()
                .any(|out| starts_with(inner, out, platform))
        })
    }
}

/// `path` with `.` dropped and `..` taken in the text (a `..` at the root stays at the root).
fn folded(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                // Never pops the root or a drive prefix.
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// `path` walked one component at a time with every existing part resolved (links followed).
fn resolved(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                // The operating system follows a link before it takes the `..` after it.
                if let Ok(real) = std::fs::canonicalize(&out) {
                    out = real;
                }
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                }
            }
            Component::Normal(name) => {
                out.push(name);
                if let Ok(real) = std::fs::canonicalize(&out) {
                    out = real;
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Whole components, so `camerata-other` is not inside `camerata`; letter case ignored on macOS.
fn starts_with(path: &Path, base: &Path, platform: Platform) -> bool {
    match platform {
        Platform::Other => path.starts_with(base),
        Platform::MacOs => {
            let lower = |p: &Path| -> Vec<OsString> {
                p.components()
                    .map(|c| OsString::from(c.as_os_str().to_string_lossy().to_lowercase()))
                    .collect()
            };
            lower(path).starts_with(&lower(base))
        }
    }
}
