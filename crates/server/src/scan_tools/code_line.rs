//! The line of code a linter's row is about.
//!
//! A linter names a file and a line and writes a message; its row's snippet is that message. A
//! reader needs the code, so the line is read here once, while the checkout is there, and kept
//! beside the message ([`CODE_LINE_CAPTURE`]). Which of the two a screen or the package shows is
//! decided by [`camerata_api_types::snippet::code_shown`] alone.

use std::collections::HashMap;
use std::path::Path;

pub(crate) use camerata_api_types::snippet::CODE_LINE_CAPTURE;
use camerata_api_types::snippet::{code_shown, is_outside_tool};

use crate::onboard::{redact, Finding};

/// The longest line kept, as for every other snippet.
const MAX_CHARS: usize = 160;
/// A larger file is not read again for one line.
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// The code `f` shows a reader.
pub(crate) fn shown_code(f: &Finding) -> &str {
    code_shown(
        &f.snippet,
        f.preview_tool.as_deref(),
        f.captures.get(CODE_LINE_CAPTURE).map(String::as_str),
    )
}

/// Keep the line of code of every outside tool's row in `rows`. `files` are the scanned files of
/// the repository and `root` its folder, for a file not among them. A line that can't be read
/// leaves the row as it is, and the row then shows no code.
pub(crate) fn record_code_lines(
    rows: &mut [Finding],
    files: &[(String, String)],
    root: Option<&Path>,
) {
    let scanned: HashMap<&str, &str> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let mut by_file: HashMap<String, Vec<&mut Finding>> = HashMap::new();
    for row in rows
        .iter_mut()
        .filter(|f| f.line > 0 && is_outside_tool(f.preview_tool.as_deref()))
    {
        by_file.entry(row.path.clone()).or_default().push(row);
    }
    for (path, rows) in by_file {
        let on_disk;
        let source = match scanned.get(path.as_str()) {
            Some(text) => *text,
            None => match root.and_then(|root| read_inside(root, &path)) {
                Some(text) => {
                    on_disk = text;
                    on_disk.as_str()
                }
                None => continue,
            },
        };
        // The whole file is masked first: some keys are known only by the line above them.
        // Masking keeps the line count.
        let masked = redact::redact_visible(source);
        let lines: Vec<&str> = masked.lines().collect();
        for row in rows {
            let Some(line) = lines.get(row.line - 1).filter(|l| !l.trim().is_empty()) else {
                continue;
            };
            row.captures.insert(
                CODE_LINE_CAPTURE.to_string(),
                redact::snippet_from_line(line, MAX_CHARS),
            );
        }
    }
}

/// The text of the regular file `path` names inside `root`, never one outside it.
fn read_inside(root: &Path, path: &str) -> Option<String> {
    let rel = Path::new(path);
    let leaves = rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir));
    let full = root.join(rel);
    if leaves || !crate::onboard::files::is_regular_file_inside(root, &full) {
        return None;
    }
    if std::fs::metadata(&full).ok()?.len() > MAX_FILE_BYTES {
        return None;
    }
    let bytes = std::fs::read(&full).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
#[path = "code_line_tests.rs"]
mod tests;
