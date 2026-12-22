//! A file path as far as the code settles it, and where it is in the repository.
//!
//! Only paths the code writes from literals are settled: `"prompts/a.txt"`,
//! `path.join(__dirname, "prompts", "a.txt")`, `Path(__file__).parent / "prompts" / "a.txt"`,
//! `new URL("./a.txt", import.meta.url)`. Anything the code builds from other values at runtime
//! is [`StaticPath::Computed`], which the map reports as not determined.

use super::form::Expr;
use super::trace::{Scope, Tracer};
use crate::ai_app::inventory::RepoPath;

/// Stands for the path of the file the code is in.
const FILE: &str = "\u{1}file";

/// How many names deep a path is followed through local bindings.
const MAX_HOPS: usize = 8;

/// A path as the code writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StaticPath {
    /// The path, with [`FILE`] where it is anchored to the file it is in.
    Written(String),
    /// The code builds the path at runtime.
    Computed,
}

/// The path an expression names.
pub(crate) fn static_path(expr: &Expr, tracer: &Tracer<'_>, scope: &Scope) -> StaticPath {
    match text(expr, tracer, scope, 0) {
        Some(path) => StaticPath::Written(path),
        None => StaticPath::Computed,
    }
}

fn text(expr: &Expr, tracer: &Tracer<'_>, scope: &Scope, hops: usize) -> Option<String> {
    // A path put together from names that each hold the one before several times has more parts
    // with every name, so each part takes a step of the trace.
    if hops > MAX_HOPS || !tracer.spend() {
        return None;
    }
    let next = |e: &Expr| text(e, tracer, scope, hops + 1);
    match expr {
        Expr::Text { value, .. } => Some(value.clone()),
        Expr::Name { name, .. } => match name.as_str() {
            "__dirname" => Some(format!("{FILE}/..")),
            "__file__" | "__filename" => Some(FILE.to_string()),
            _ => tracer.single_binding(name, scope).and_then(next),
        },
        Expr::Member {
            base,
            field: Some(field),
            ..
        } => match (base.chain().as_deref(), field.as_str()) {
            (Some([meta]), "url" | "filename") if meta == "import.meta" => Some(FILE.to_string()),
            (Some([meta]), "dirname") if meta == "import.meta" => Some(format!("{FILE}/..")),
            (_, "parent") => next(base).map(|b| format!("{b}/..")),
            _ => None,
        },
        Expr::Binary {
            op, left, right, ..
        } => {
            let (l, r) = (next(left)?, next(right)?);
            match op.as_str() {
                "/" => Some(format!("{l}/{r}")),
                "+" => Some(format!("{l}{r}")),
                _ => None,
            }
        }
        Expr::Call { callee, args, .. } => {
            let chain = callee.call_chain();
            let last = chain.last().map(String::as_str).unwrap_or_default();
            let values: Vec<&Expr> = args.iter().map(|a| &a.value).collect();
            match last {
                "join" | "resolve" if !values.is_empty() => {
                    let parts: Option<Vec<String>> = values.iter().map(|v| next(v)).collect();
                    let parts = parts?;
                    (!parts.is_empty()).then(|| parts.join("/"))
                }
                "dirname" => next(values.first()?).map(|p| format!("{p}/..")),
                "URL" => {
                    let relative = next(values.first()?)?;
                    let base = next(values.get(1)?)?;
                    Some(format!("{base}/../{relative}"))
                }
                "Path" | "PurePath" | "PosixPath" | "fileURLToPath" | "str" | "abspath"
                | "realpath" | "normpath" => next(values.first()?),
                "resolve" | "absolute" => match callee.as_ref() {
                    Expr::Member { base, .. } => next(base),
                    _ => None,
                },
                _ => None,
            }
        }
        _ => None,
    }
}

/// Where a written path is in the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Placed {
    /// The path in the repository, and whether that file was among the files read.
    Found { path: RepoPath, read: bool },
    /// The path leaves the repository or is absolute.
    Outside,
}

/// Place a written path for the file `file` of a repository with `files`.
pub(crate) fn place(written: &str, file: &str, files: &[(String, String)]) -> Placed {
    let exists = |p: &str| files.iter().any(|(f, _)| f == p);
    let anchored = written.contains(FILE);
    if !anchored && written.starts_with('/') {
        return Placed::Outside;
    }
    let directory = file.rsplit_once('/').map(|(d, _)| d).unwrap_or_default();
    let mut candidates: Vec<String> = Vec::new();
    if anchored {
        candidates.push(written.replace(FILE, file));
    } else {
        candidates.push(written.to_string());
        if !directory.is_empty() {
            candidates.push(format!("{directory}/{written}"));
        }
    }
    let normalized: Vec<String> = candidates.iter().filter_map(|c| normalize(c)).collect();
    if let Some(found) = normalized.iter().find(|c| exists(c)) {
        return found_at(found, true);
    }
    if !anchored {
        let suffix = format!("/{}", normalized.first().cloned().unwrap_or_default());
        let matches: Vec<&String> = files
            .iter()
            .map(|(f, _)| f)
            .filter(|f| f.ends_with(&suffix))
            .collect();
        if let [one] = matches.as_slice() {
            return found_at(one, true);
        }
    }
    match normalized.first() {
        Some(first) => found_at(first, false),
        None => Placed::Outside,
    }
}

fn found_at(path: &str, read: bool) -> Placed {
    match RepoPath::new(path) {
        Ok(path) => Placed::Found { path, read },
        Err(_) => Placed::Outside,
    }
}

/// `a/./b/../c` as `a/c`; `None` when the path climbs above the repository root.
fn normalize(path: &str) -> Option<String> {
    let mut out: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                out.pop()?;
            }
            other => out.push(other),
        }
    }
    (!out.is_empty()).then(|| out.join("/"))
}
