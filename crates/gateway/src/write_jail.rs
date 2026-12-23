//! Where a governed write lands, and the path rules on that place.
//!
//! Both write tools use it: the MCP `gated_write` (`src/main.rs`) and the in-process one
//! (`camerata-server::api_agent_driver`), so the two cannot differ on what is inside the worktree.
//!
//! A repository can carry links. Two things follow:
//!
//! * The jail check is on the path with every link resolved, and a link that leads to nothing yet
//!   ends the check with a refusal: writing through it would create its target, wherever that is.
//! * The rules that read a path ([`crate::evaluate_call`]) see the path the agent named AND the
//!   path the write reaches, so a link to a protected folder does not hide the folder's name.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use camerata_core::{Decision, RuleId, ToolCall};

/// Lexically normalize a path: resolve `.` and `..` WITHOUT touching the filesystem (so it works
/// for a file that does not exist yet).
pub fn normalize_lexical(p: &Path) -> PathBuf {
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

/// `p` with every link in its existing part resolved, joined with the part that does not exist
/// yet. `None` when a component exists but cannot be resolved (a link to nothing, a link loop, a
/// folder that may not be read): where a write to it would land is then unknown.
pub fn resolve_links(p: &Path) -> Option<PathBuf> {
    let mut ancestor = p.to_path_buf();
    let mut tail: Vec<OsString> = Vec::new();
    loop {
        if let Ok(mut resolved) = std::fs::canonicalize(&ancestor) {
            resolved.extend(tail.iter().rev());
            return Some(resolved);
        }
        match std::fs::symlink_metadata(&ancestor) {
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {}
            _ => return None,
        }
        let Some(name) = ancestor.file_name().map(ToOwned::to_owned) else {
            return Some(normalize_lexical(p));
        };
        tail.push(name);
        if !ancestor.pop() {
            return Some(normalize_lexical(p));
        }
    }
}

/// The absolute path a write to `target` must go to, or `None` when that is not inside `root`.
/// A relative target resolves against `root`, never the process folder, and the caller writes to
/// exactly the returned path, so the check and the write are about the same place.
pub fn resolve_write_target(root: &Path, target: &str) -> Option<PathBuf> {
    // An absolute target replaces the root in `join`.
    let target = resolve_links(&normalize_lexical(&root.join(target)))?;
    let root = resolve_links(&normalize_lexical(root))?;
    target.starts_with(&root).then_some(target)
}

/// The active rules on one write: first on the call as the agent made it, then, when links lead
/// the write elsewhere inside `root`, on the path it reaches. `write_target` is
/// [`resolve_write_target`]'s answer for the call's `path`.
pub fn evaluate_write(
    rule_subset: &[RuleId],
    call: &ToolCall,
    root: &Path,
    write_target: &Path,
) -> Decision {
    let as_named = crate::evaluate_call(rule_subset, call);
    if !matches!(as_named, Decision::Allow) {
        return as_named;
    }
    let reached = resolve_links(&normalize_lexical(root))
        .and_then(|root| write_target.strip_prefix(root).ok().map(Path::to_path_buf))
        .unwrap_or_else(|| write_target.to_path_buf());
    let named = call.input["path"].as_str().unwrap_or_default();
    if Path::new(named).ends_with(&reached) {
        return as_named;
    }
    let mut reached_call = call.clone();
    reached_call.input["path"] = reached.to_string_lossy().into();
    crate::evaluate_call(rule_subset, &reached_call)
}
