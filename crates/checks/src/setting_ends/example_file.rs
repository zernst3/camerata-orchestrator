//! `.env.example` and files like it. Only names are taken; a value is stepped over and never
//! kept.

use super::form::{Ends, Kind, NotRead, Set, SettingName, Why};
use crate::client_server::server::packages::Packages;
use crate::client_server::Place;
use crate::model_calls::skipped;

/// Whether the file at `path` shows a person what to set.
pub(super) fn is_example(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let words: Vec<&str> = file
        .split(['.', '-', '_'])
        .filter(|w| !w.is_empty())
        .collect();
    let is_sign = |w: &&str| matches!(*w, "example" | "sample" | "template" | "dist");
    words.iter().any(|w| matches!(*w, "env" | "envrc"))
        && words.iter().any(is_sign)
        // `env.example.ts` is code.
        && words.iter().all(|w| {
            is_sign(w)
                || matches!(
                    *w,
                    "env" | "envrc" | "local" | "development" | "production" | "staging" | "test"
                )
        })
}

pub(super) fn read(files: &[(String, String)], packages: &Packages, ends: &mut Ends) {
    for (path, text) in files {
        if !is_example(path) || skipped(path) {
            continue;
        }
        let unit = packages.folder_of(path).to_string();
        ends.described.insert(unit.clone());
        let (names, whole) = names(text);
        for (name, line, kind) in names {
            ends.sets.push(Set {
                name,
                kind,
                unit: unit.clone(),
                place: at(path, line),
            });
        }
        if let Err(line) = whole {
            ends.not_read.push(NotRead {
                place: at(path, line),
                why: Why::ValueNotClosed,
            });
        }
    }
}

fn at(path: &str, line: usize) -> Place {
    let line = u32::try_from(line).unwrap_or(u32::MAX);
    Place {
        file: path.to_string(),
        line,
        end_line: line,
    }
}

/// A name, its line, and whether it is commented out.
type Named = (SettingName, usize, Kind);

/// The names a file sets with their lines, and the line of a value that has no end.
fn names(text: &str) -> (Vec<Named>, Result<(), usize>) {
    let mut found = Vec::new();
    let mut lines = text.lines().enumerate();
    while let Some((i, line)) = lines.next() {
        let line = line.trim();
        // `# NAME=x` is a setting that may be left out. Its value ends with the line.
        if let Some(comment) = line.strip_prefix('#') {
            let name = comment.split_once('=').map(|(name, _)| name.trim());
            if let Some(name) = name.and_then(SettingName::read) {
                found.push((name, i + 1, Kind::ExampleComment));
            }
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim_start();
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        // `ABC123==` is the end of a coded text and no name.
        if value.starts_with('=') {
            continue;
        }
        if let Some(name) = SettingName::read(name.trim_end()) {
            found.push((name, i + 1, Kind::Example));
        }
        let value = value.trim_start();
        let end = match value.chars().next() {
            Some(quote @ ('"' | '\'' | '`')) if !closes(&value[1..], quote) => End::Quote(quote),
            _ if value.contains("-----BEGIN") && !value.contains("-----END") => End::Block,
            _ => continue,
        };
        // The lines up to the end belong to the value.
        let closed = lines.any(|(_, line)| match end {
            End::Quote(quote) => closes(line, quote),
            End::Block => line.contains("-----END"),
        });
        if !closed {
            return (found, Err(i + 1));
        }
    }
    (found, Ok(()))
}

enum End {
    Quote(char),
    Block,
}

/// Whether `text` holds the closing `quote`. Only double quotes know a backslash.
fn closes(text: &str, quote: char) -> bool {
    let mut escaped = false;
    text.chars().any(|c| {
        let is_end = c == quote && !escaped;
        escaped = quote == '"' && c == '\\' && !escaped;
        is_end
    })
}
