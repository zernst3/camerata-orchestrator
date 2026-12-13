//! Construction sites: every `X::new` or `X::from` in a file where `X` names
//! `tokio::process::Command`, and every one the reader cannot place as tokio or std. A call
//! (`X::new(..)`) and the path passed as a function (`.map(X::new)`) are both constructions.
//!
//! The reader follows the file's own `use` declarations (nested groups and `as` renames
//! included) and `type` aliases. It fails closed: a bare `Command` the file binds to both
//! `tokio::process::Command` and `std::process::Command`, or that comes in through a glob, a
//! re-export or any other path, in a file that touches `tokio::process`, is UNCLASSIFIED and the
//! guard reports it. A conversion through `.into()` is not a named construction and is not seen;
//! that limit is stated in the decision record.

use crate::lex::is_ident_byte;

/// What a name in a file refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding {
    Tokio,
    Std,
    Unknown,
}

/// The `Command` names a file binds, and the `process` module names.
#[derive(Debug, Default)]
pub struct Bindings {
    /// `(name, what it binds)` for every `Command` (or rename of one) the file imports.
    commands: Vec<(String, Binding)>,
    /// `(name, what it binds)` for every `process` module (or rename of one).
    modules: Vec<(String, Binding)>,
    /// The file names `tokio::process` somewhere, so a bare `Command` in it may be tokio's.
    pub touches_tokio: bool,
}

impl Bindings {
    fn lookup(list: &[(String, Binding)], name: &str) -> Option<Binding> {
        let kinds: Vec<Binding> = list
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, b)| *b)
            .collect();
        match kinds.as_slice() {
            [] => None,
            [one, rest @ ..] if rest.iter().all(|k| k == one) => Some(*one),
            _ => Some(Binding::Unknown),
        }
    }
}

impl Bindings {
    /// Whether `name` is a `Command` or a `process` module this file binds to tokio's, or one
    /// the reader cannot place.
    pub fn may_be_tokio(&self, name: &str) -> bool {
        [&self.commands, &self.modules].iter().any(|list| {
            matches!(
                Self::lookup(list, name),
                Some(Binding::Tokio | Binding::Unknown)
            )
        })
    }
}

/// Read the bindings of `masked` code.
pub fn bindings(masked: &str) -> Bindings {
    let mut out = Bindings::default();
    for (path, alias) in use_paths(masked) {
        let segs: Vec<&str> = path.split("::").collect();
        let last = *segs.last().unwrap_or(&"");
        let name = alias.unwrap_or_else(|| last.to_string());
        let kind = match segs.as_slice() {
            [.., "tokio", "process", "Command"] | ["tokio", "process"] => Binding::Tokio,
            [.., "std", "process", "Command"] | ["std", "process"] => Binding::Std,
            _ => Binding::Unknown,
        };
        if path.starts_with("tokio::process") || path == "tokio::*" {
            out.touches_tokio = true;
        }
        if last == "*" {
            if path.starts_with("tokio::process") {
                out.commands.push(("Command".into(), Binding::Unknown));
            }
        } else if last == "Command" {
            out.commands.push((name, kind));
        } else if last == "process" {
            out.modules.push((name, kind));
        }
    }
    for (name, target) in type_aliases(masked) {
        let kind = match target.as_str() {
            "tokio::process::Command" => Binding::Tokio,
            "std::process::Command" => Binding::Std,
            _ => continue,
        };
        out.commands.push((name, kind));
    }
    out.touches_tokio |= masked.contains("tokio::process");
    out
}

/// One construction of a command: its byte offset and what the reader made of it.
#[derive(Debug, PartialEq, Eq)]
pub struct Construction {
    pub at: usize,
    pub kind: Binding,
    /// The path as written (`tokio::process::Command::new`, `Command::from`).
    pub text: String,
}

/// Every construction in `masked` that is tokio's or cannot be placed. Std constructions and
/// other types' `new` are dropped.
pub fn constructions(masked: &str, b: &Bindings) -> Vec<Construction> {
    let bytes = masked.as_bytes();
    let mut out = Vec::new();
    for ctor in ["::new", "::from"] {
        let mut i = 0;
        while let Some(at) = masked[i..].find(ctor).map(|p| p + i) {
            i = at + ctor.len();
            // Not followed by `(` is still a construction: the path passed as a function
            // (`.map(tokio::process::Command::new)`) builds a command per call.
            if bytes.get(i).is_some_and(|c| is_ident_byte(*c)) {
                continue;
            }
            let start = path_start(bytes, at);
            let path = &masked[start..at];
            let kind = match classify(path, b) {
                Some(Binding::Std) | None => continue,
                Some(kind) => kind,
            };
            out.push(Construction {
                at: start,
                kind,
                text: format!("{path}{ctor}"),
            });
        }
    }
    out.sort_by_key(|c| c.at);
    out
}

/// What the type path in front of `::new(` is, or `None` when it is not a `Command` at all.
fn classify(path: &str, b: &Bindings) -> Option<Binding> {
    let segs: Vec<&str> = path.split("::").collect();
    match segs.as_slice() {
        [.., "tokio", "process", "Command"] => Some(Binding::Tokio),
        [.., "std", "process", "Command"] => Some(Binding::Std),
        [module, "Command"] => match Bindings::lookup(&b.modules, module) {
            Some(kind) => Some(kind),
            None if b.touches_tokio => Some(Binding::Unknown),
            None => None,
        },
        [name] => match Bindings::lookup(&b.commands, name) {
            Some(kind) => Some(kind),
            None if *name == "Command" && b.touches_tokio => Some(Binding::Unknown),
            None => None,
        },
        [.., "Command"] if b.touches_tokio => Some(Binding::Unknown),
        _ => None,
    }
}

/// The start of the `a::b::C` path that ends at `end`.
fn path_start(bytes: &[u8], end: usize) -> usize {
    let mut i = end;
    loop {
        while i > 0 && is_ident_byte(bytes[i - 1]) {
            i -= 1;
        }
        if i >= 2 && &bytes[i - 2..i] == b"::" && i >= 3 && is_ident_byte(bytes[i - 3]) {
            i -= 2;
        } else {
            return i;
        }
    }
}

/// Every `(full path, rename)` a `use` declaration in `masked` brings in, groups flattened.
fn use_paths(masked: &str) -> Vec<(String, Option<String>)> {
    let bytes = masked.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(at) = masked[i..].find("use").map(|p| p + i) {
        i = at + 3;
        let word = (at == 0 || !is_ident_byte(bytes[at - 1]))
            && bytes.get(at + 3).is_some_and(|c| c.is_ascii_whitespace());
        if !word {
            continue;
        }
        let Some(end) = masked[at..].find(';').map(|p| p + at) else {
            break;
        };
        let tree: String = masked[at + 3..end]
            .chars()
            .filter(|c| !c.is_whitespace() || *c == ' ')
            .collect();
        flatten("", tree.trim().trim_start_matches("::"), &mut out);
        i = end;
    }
    out
}

/// Flatten one use tree (`a::{b, c::{d as e}}`) under `prefix` into `out`.
fn flatten(prefix: &str, tree: &str, out: &mut Vec<(String, Option<String>)>) {
    let tree = tree.trim();
    if tree.is_empty() {
        return;
    }
    if let Some(open) = tree.find('{') {
        let head = tree[..open].trim().trim_end_matches("::");
        let inner = tree[open + 1..].trim_end().trim_end_matches('}');
        let base = join(prefix, head);
        for part in split_top(inner) {
            flatten(&base, part, out);
        }
        return;
    }
    let (path, alias) = match tree.split_once(" as ") {
        Some((p, a)) => (p.trim(), Some(a.trim().to_string())),
        None => (tree, None),
    };
    let path: String = path.chars().filter(|c| !c.is_whitespace()).collect();
    let full = if path == "self" {
        prefix.to_string()
    } else {
        join(prefix, &path)
    };
    out.push((full, alias));
}

fn join(prefix: &str, rest: &str) -> String {
    match (prefix.is_empty(), rest.is_empty()) {
        (true, _) => rest.to_string(),
        (_, true) => prefix.to_string(),
        _ => format!("{prefix}::{rest}"),
    }
}

/// Split `a, b::{c, d}, e` on its top-level commas.
fn split_top(list: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (i, c) in list.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&list[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&list[start..]);
    parts
}

/// Every `type Name = path;` alias, with the path's whitespace removed.
fn type_aliases(masked: &str) -> Vec<(String, String)> {
    let bytes = masked.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(at) = masked[i..].find("type").map(|p| p + i) {
        i = at + 4;
        let word = (at == 0 || !is_ident_byte(bytes[at - 1]))
            && bytes.get(at + 4).is_some_and(|c| c.is_ascii_whitespace());
        let Some(end) = masked[at..].find(';').map(|p| p + at) else {
            break;
        };
        if !word {
            continue;
        }
        if let Some((name, target)) = masked[at + 4..end].split_once('=') {
            let target: String = target.chars().filter(|c| !c.is_whitespace()).collect();
            out.push((name.trim().to_string(), target));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(src: &str) -> Vec<(Binding, String)> {
        let masked = crate::lex::mask(src);
        let b = bindings(&masked);
        constructions(&masked, &b)
            .into_iter()
            .map(|c| (c.kind, c.text))
            .collect()
    }

    #[test]
    fn a_fully_qualified_tokio_command_is_found_and_std_is_dropped() {
        let src =
            "fn f() { tokio::process::Command::new(\"a\"); std::process::Command::new(\"b\"); }";
        assert_eq!(
            found(src),
            vec![(Binding::Tokio, "tokio::process::Command::new".into())]
        );
    }

    #[test]
    fn imports_renames_and_nested_groups_are_followed() {
        let src = concat!(
            "use tokio::{io, process::{Child, Command as Cmd}};\nuse std::process::Command;\n",
            "fn f() { Cmd::new(\"a\"); Command::new(\"b\"); }",
        );
        assert_eq!(found(src), vec![(Binding::Tokio, "Cmd::new".into())]);
        let src = "use tokio::process;\nfn f() { process::Command::from(x); }";
        assert_eq!(
            found(src),
            vec![(Binding::Tokio, "process::Command::from".into())]
        );
        let src = "type Launch = tokio::process::Command;\nfn f() { Launch::new(\"a\"); }";
        assert_eq!(found(src), vec![(Binding::Tokio, "Launch::new".into())]);
    }

    #[test]
    fn a_bare_command_the_reader_cannot_place_is_unclassified() {
        // Both imports in one file (one of them inside a function).
        let src = concat!(
            "use std::process::Command;\nfn t() { use tokio::process::Command; }\n",
            "fn f() { Command::new(\"a\"); }",
        );
        assert!(
            found(src).iter().all(|(k, _)| *k == Binding::Unknown),
            "{:?}",
            found(src)
        );
        // A glob import.
        let src = "use tokio::process::*;\nfn f() { Command::new(\"a\"); }";
        assert_eq!(found(src), vec![(Binding::Unknown, "Command::new".into())]);
        // A re-export from elsewhere in a file that touches tokio::process.
        let src =
            "use crate::proc::Command;\nfn f() -> tokio::process::Child { Command::new(\"a\") }";
        assert_eq!(found(src), vec![(Binding::Unknown, "Command::new".into())]);
    }

    #[test]
    fn other_types_and_files_without_tokio_are_left_alone() {
        assert!(found("fn f() { Vec::new(); String::from(\"x\"); }").is_empty());
        assert!(found("use std::process::Command;\nfn f() { Command::new(\"a\"); }").is_empty());
        assert!(found("fn f() { Command::new(\"a\"); }").is_empty());
    }
}
