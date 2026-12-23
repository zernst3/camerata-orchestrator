//! Tables that the Drizzle schema of a project declares with Row Level Security:
//! `pgTable('notes', { ... }).enableRLS()`, the newer `pgTable.withRLS('notes', { ... })`, or a
//! `pgPolicy(...)` inside the table, which switches it on as well.
//!
//! Only `pgTable` is read, so every table is one of the schema `public`. The schema has to stand in
//! the app of the Supabase project itself: a table of that name in another app of the repository is
//! another table.

use std::collections::BTreeSet;

use crate::extract::paths::is_test_path;

const ENDINGS: &[&str] = &[".ts", ".mts", ".js", ".mjs"];

/// The first folders of an app's own code. Anything else, such as `apps/shop` or `packages/db`, may
/// be another app.
const OWN_CODE: &[&str] = &[
    "src", "db", "database", "drizzle", "lib", "server", "app", "schema",
];

/// The names of those tables in the app whose folder is `app` (with its `/`, empty at the root of the
/// repository). A name that is declared without Row Level Security as well is left out.
pub(super) fn tables_with_rls(files: &[(String, String)], app: &str) -> BTreeSet<String> {
    let mut on = BTreeSet::new();
    let mut off = BTreeSet::new();
    for (path, content) in files {
        let own = path.strip_prefix(app).is_some_and(|rest| {
            let folder = rest.split_once('/');
            folder.is_some_and(|(first, _)| OWN_CODE.contains(&first))
        });
        if own
            && content.contains("pgTable")
            && ENDINGS.iter().any(|end| path.ends_with(end))
            && !is_test_path(path)
        {
            read(content, &mut on, &mut off);
        }
    }
    on.retain(|name| !off.contains(name));
    on
}

fn read(content: &str, with: &mut BTreeSet<String>, without: &mut BTreeSet<String>) {
    // Quoted texts are blanked in `code`, so a call or a bracket in one is never seen.
    let (text, code) = without_comments(content);
    let mut from = 0;
    while let Some(at) = code[from..].find("pgTable").map(|i| i + from) {
        from = at + "pgTable".len();
        if code[..at].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '.')) {
            continue;
        }
        let rest = code[from..].trim_start();
        let named = rest.strip_prefix(".withRLS");
        let open = code.len() - named.unwrap_or(rest).trim_start().len();
        let Some(close) = closing(&code, open) else {
            continue;
        };
        let after = code[close + 1..].trim_start();
        let on = named.is_some()
            || after
                .strip_prefix('.')
                .is_some_and(|call| call.trim_start().starts_with("enableRLS("))
            || code[open..close].contains("pgPolicy(");
        if let Some(name) = first_text(&text[open + 1..close]) {
            if on { &mut *with } else { &mut *without }.insert(name);
        }
    }
}

/// The text that the arguments start with: `'notes', ...`.
fn first_text(arguments: &str) -> Option<String> {
    let arguments = arguments.trim_start();
    let quote = arguments.chars().next()?;
    if !matches!(quote, '\'' | '"' | '`') {
        return None;
    }
    let rest = &arguments[1..];
    Some(rest[..rest.find(quote)?].to_string())
}

/// The index of the `)` that closes the `(` at `open`.
fn closing(code: &str, open: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (i, b) in code.bytes().enumerate().skip(open) {
        match b {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ if depth == 0 => return None,
            _ => {}
        }
    }
    None
}

/// `content` with its comments blanked, and the same with every quoted text blanked too. Both keep
/// the length in bytes.
fn without_comments(content: &str) -> (String, String) {
    let bytes = content.as_bytes();
    let mut text = bytes.to_vec();
    let mut code = bytes.to_vec();
    let mut i = 0;
    while i < bytes.len() {
        let next = bytes.get(i + 1);
        let (end, comment) = match bytes[i] {
            b'/' if next == Some(&b'/') => {
                let line = bytes[i..].iter().position(|b| *b == b'\n');
                (line.map_or(bytes.len(), |n| i + n), true)
            }
            b'/' if next == Some(&b'*') => {
                let end = content[i + 2..].find("*/");
                (end.map_or(bytes.len(), |n| i + n + 4), true)
            }
            quote @ (b'\'' | b'"' | b'`') => {
                let mut j = i + 1;
                while j < bytes.len() && bytes[j] != quote {
                    j += if bytes[j] == b'\\' { 2 } else { 1 };
                }
                ((j + 1).min(bytes.len()), false)
            }
            _ => {
                i += 1;
                continue;
            }
        };
        if comment {
            text[i..end].fill(b' ');
        }
        code[i..end].fill(b' ');
        i = end;
    }
    let read = |bytes| String::from_utf8(bytes).unwrap_or_default();
    (read(text), read(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(text: &str) -> Vec<String> {
        let files = [("src/db/schema.ts".to_string(), text.to_string())];
        tables_with_rls(&files, "").into_iter().collect()
    }

    #[test]
    fn broken_or_odd_code_never_panics() {
        for text in [
            "pgTable",
            "pgTable(",
            "pgTable('",
            "pgTable('a'",
            "pgTable('ä', {}).enableRLS() /* ü",
            "pgTable(name, {}).enableRLS()",
            "pgTable.withRLS",
            "'pgTable(\\",
        ] {
            let _ = names(text);
        }
        assert_eq!(names("pgTable('ä', {}).enableRLS() /* ü"), ["ä"]);
    }

    #[test]
    fn a_test_file_declares_no_table() {
        let call = "pgTable('a', {}).enableRLS()".to_string();
        let files = [("src/db/__tests__/schema.test.ts".to_string(), call)];
        assert!(tables_with_rls(&files, "").is_empty());
    }
}
