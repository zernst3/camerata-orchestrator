//! `.env.example` and files like it. Only names are taken; a value is stepped over and never
//! kept.

use super::form::{Ends, Kind, NotRead, Set, SettingName, Why};
use crate::client_server::server::packages::Packages;
use crate::client_server::Place;
use crate::model_calls::skipped;

/// Whether the file at `path` shows a person what to set.
pub(super) fn is_example(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    // `env.example.txt` and `.env.example.jinja`.
    let file = [".txt", ".jinja", ".j2"]
        .iter()
        .find_map(|end| file.strip_suffix(end))
        .unwrap_or(file);
    let words: Vec<&str> = file
        .split(['.', '-', '_'])
        .filter(|w| !w.is_empty())
        .collect();
    let is_sign = |w: &&str| matches!(*w, "example" | "sample" | "template" | "dist");
    let is_known = |w: &&str| {
        let of_a_stage = ["local", "development", "production", "staging", "test"];
        is_sign(w) || matches!(*w, "env" | "envrc") || of_a_stage.contains(w)
    };
    words.iter().any(|w| matches!(*w, "env" | "envrc"))
        && words.iter().any(is_sign)
        // `.env.docker.example` is one too, and `env.example.ts` is code.
        && (words.last().is_some_and(is_sign) || words.iter().all(is_known))
}

/// Whether the file at `path` gives settings their values: `.env`, `.env.local`, `docker-compose.env`.
pub(super) fn is_env_file(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    !is_example(path) && (file.starts_with(".env") || file.ends_with(".env"))
}

pub(super) fn read(files: &[(String, String)], packages: &Packages, ends: &mut Ends) {
    let own = files.iter().filter(|(path, _)| !skipped(path));
    for (path, text) in own.clone().filter(|(path, _)| is_example(path)) {
        file(path, text, Kind::Example, packages, ends);
    }
    // A file with values that is in the repository shows what to set where no example does.
    let with_example = ends.described.clone();
    for (path, text) in own.filter(|(path, _)| is_env_file(path)) {
        if !with_example.contains(packages.folder_of(path)) {
            file(path, text, Kind::EnvFile, packages, ends);
        }
    }
}

fn file(path: &str, text: &str, kind: Kind, packages: &Packages, ends: &mut Ends) {
    let unit = packages.folder_of(path).to_string();
    ends.described.insert(unit.clone());
    let (names, whole) = names(text);
    for (name, line, named) in names {
        ends.sets.push(Set {
            name,
            kind: match named {
                Kind::Example => kind,
                other => other,
            },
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

pub(super) fn at(path: &str, line: usize) -> Place {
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
        let name = name.trim_end();
        if let Some(name) = SettingName::read(name) {
            found.push((name, i + 1, Kind::Example));
        } else if let Some(name) = in_small(name) {
            // A class of settings reads it in any letters.
            found.push((name, i + 1, Kind::ExampleComment));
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

/// The setting that a name in small letters means: `mail_key=x`.
fn in_small(name: &str) -> Option<SettingName> {
    let is_small = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_';
    let name = name
        .bytes()
        .all(is_small)
        .then(|| name.to_ascii_uppercase())?;
    SettingName::read(&name)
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
