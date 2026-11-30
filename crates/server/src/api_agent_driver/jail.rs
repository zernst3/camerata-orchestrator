use super::*;

/// Lexically normalize a path: resolve `.` and `..` WITHOUT touching the filesystem
/// (so it works for not-yet-created files).
fn normalize_lexical(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Resolve symlinks in the EXISTING ancestor prefix of `p`, rejoining the canonical
/// existing prefix with the remaining not-yet-created tail. Canonicalizing the deepest
/// existing ancestor resolves every symlink in that prefix; the tail names components
/// that do not exist yet, so none of them can be a symlink. This is what stops a
/// repo-committed symlink directory from smuggling a write outside the jail.
pub(super) fn canonicalize_existing_prefix(p: &Path) -> PathBuf {
    let mut ancestor = p.to_path_buf();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    loop {
        if let Ok(canon) = std::fs::canonicalize(&ancestor) {
            let mut resolved = canon;
            for seg in tail.iter().rev() {
                resolved.push(seg);
            }
            return resolved;
        }
        match ancestor.file_name() {
            Some(name) => {
                tail.push(name.to_os_string());
                if !ancestor.pop() {
                    return normalize_lexical(p);
                }
            }
            None => return normalize_lexical(p),
        }
    }
}

/// Resolve `path` to the absolute location it must be WRITTEN to inside `worktree`, or
/// return an error when it escapes the jail. Relative paths resolve against the worktree;
/// absolute paths are taken as-is. Symlinks in the existing ancestor prefix (of both the
/// target and the worktree) are resolved BEFORE a component-wise prefix check, so a
/// symlinked directory component cannot smuggle a write outside the worktree (GATE-F1)
/// and a legit write under a symlinked worktree prefix is not falsely denied (GATE-F5).
/// The returned path is the resolved write target, so the caller writes to exactly what
/// was checked (no path-doubling — GATE-F3).
pub(super) fn assert_in_worktree(worktree: &Path, path: &str) -> anyhow::Result<PathBuf> {
    // Reject obvious `..` traversals immediately (defence-in-depth; the gateway rules
    // also catch these via SEC-NO-PATH-ESCAPE-1).
    if path.contains("..") {
        anyhow::bail!("path `{path}` contains `..` which may escape the worktree");
    }
    let t = Path::new(path);
    let abs = if t.is_absolute() {
        t.to_path_buf()
    } else {
        worktree.join(t)
    };
    let target = canonicalize_existing_prefix(&normalize_lexical(&abs));
    let root = canonicalize_existing_prefix(&normalize_lexical(worktree));
    if !target.starts_with(&root) {
        anyhow::bail!(
            "path `{path}` resolves to `{}` which is not under worktree `{}`",
            target.display(),
            root.display()
        );
    }
    Ok(target)
}

// ─── read jail ────────────────────────────────────────────────────────────────

/// The places the read tools may read: the worktree plus the read folders the run declared.
/// Every root is canonical (symlinks resolved), so a prefix check against it cannot be fooled
/// by a link. With no root at all, every read is refused.
pub(super) struct ReadJail {
    /// Relative paths resolve against this (the worktree).
    pub(super) base: Option<PathBuf>,
    pub(super) roots: Vec<PathBuf>,
}

/// A canonical folder the jail may open, or `None` when the folder would open (nearly)
/// everything: an empty path, a path that is not absolute once symlinks are resolved, or one with
/// no parent (the filesystem root, which a link such as `x -> /` resolves to). An empty path in
/// particular is a prefix of every path, so it must never become a root.
fn usable_jail_root(p: &Path) -> Option<PathBuf> {
    if p.as_os_str().is_empty() {
        return None;
    }
    let canonical = canonicalize_existing_prefix(p);
    if canonical.as_os_str().is_empty() || !canonical.is_absolute() || canonical.parent().is_none()
    {
        return None;
    }
    Some(canonical)
}

pub(super) fn read_jail(driver: &ApiAgentDriver) -> ReadJail {
    let worktree = usable_jail_root(&driver.worktree);
    // Relative paths resolve against the worktree only while it is a usable root.
    let base = worktree.as_ref().map(|_| driver.worktree.clone());
    let roots = worktree
        .into_iter()
        .chain(driver.read_roots.iter().filter_map(|r| usable_jail_root(r)))
        .collect();
    ReadJail { base, roots }
}

impl ReadJail {
    pub(super) fn refusal(&self, raw: &str, why: &str) -> String {
        format!(
            "DENIED: `{raw}` {why}. Reads are limited to the worktree and the read folders \
             declared for this run. Nothing was read."
        )
    }

    /// The path to put in the read log for an allowed read: relative to the worktree when it is
    /// under it, else the full path inside the declared read folder.
    pub(super) fn logged_path(&self, raw: &str) -> String {
        let Ok(canonical) = self.resolve(raw) else {
            return raw.to_string();
        };
        let relative = self
            .roots
            .first()
            .filter(|_| self.base.is_some())
            .and_then(|wt| canonical.strip_prefix(wt).ok());
        match relative {
            Some(rel) if rel.as_os_str().is_empty() => ".".to_string(),
            Some(rel) => rel.display().to_string(),
            None => canonical.display().to_string(),
        }
    }

    pub(super) fn contains(&self, canonical: &Path) -> bool {
        self.roots.iter().any(|r| canonical.starts_with(r))
    }

    /// Resolve `raw` to a canonical path inside the jail, or the refusal text the model sees.
    /// Refuses `..`, absolute paths outside every root and symlinks that lead out. The path
    /// need not exist (a missing file inside the jail is a plain not-found, not a refusal).
    pub(super) fn resolve(&self, raw: &str) -> Result<PathBuf, String> {
        let p = Path::new(raw);
        if p.components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(self.refusal(raw, "contains `..`, which can leave the jail"));
        }
        let abs = if p.is_absolute() {
            p.to_path_buf()
        } else if let Some(base) = &self.base {
            base.join(p)
        } else {
            return Err(self.refusal(raw, "cannot be resolved because no worktree is set"));
        };
        let canonical = canonicalize_existing_prefix(&abs);
        if self.contains(&canonical) {
            Ok(canonical)
        } else {
            Err(self.refusal(raw, "is outside the places this run may read"))
        }
    }
}
