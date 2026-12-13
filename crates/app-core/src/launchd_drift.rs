//! Drift detection for the scheduler entry (#794): is the launchd file on disk the one Camerata
//! installs, and is its program still there?
//!
//! Pure: the caller reads the file and answers whether a path is a file; this module only
//! compares.

use std::path::Path;

/// How the entry on disk compares with what Camerata installs now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drift {
    /// Byte for byte the text Camerata installs, and its program is there.
    Matches,
    /// The program the entry runs is not on disk.
    ProgramGone,
    /// Any other difference, or no text to compare with.
    Differs,
}

/// The program path an entry runs: the first string of its `ProgramArguments` array, with the
/// five XML escapes the builder writes undone. `None` when the text holds no such string.
///
/// This reads the entry Camerata writes (one key per line, `<array>` right after the key), and a
/// hand-edited one closely enough to name its program; anything else has no program and so
/// [`Drift::Differs`].
pub fn program_of(text: &str) -> Option<String> {
    const KEY: &str = "<key>ProgramArguments</key>";
    let after_key = &text[text.find(KEY)? + KEY.len()..];
    let body = after_key.trim_start().strip_prefix("<array>")?;
    let body = &body[..body.find("</array>")?];
    let start = body.find("<string>")? + "<string>".len();
    let end = start + body[start..].find("</string>")?;
    Some(xml_unescape(&body[start..end]))
}

/// Judges the entry on disk against the text Camerata would install now (`None` when that
/// cannot be built). `is_file` answers whether a path is a file on this machine.
///
/// The entry's own program comes first: an entry that runs a program no longer on disk is
/// [`Drift::ProgramGone`] whatever else differs, because that is what the owner has to fix.
/// Otherwise the text must equal the install text byte for byte to match.
pub fn judge(install_text: Option<&str>, on_disk: &str, is_file: &dyn Fn(&Path) -> bool) -> Drift {
    if let Some(program) = program_of(on_disk) {
        if !is_file(Path::new(&program)) {
            return Drift::ProgramGone;
        }
    }
    match install_text {
        Some(install) if install == on_disk => Drift::Matches,
        _ => Drift::Differs,
    }
}

/// Undoes the builder's five escapes in one pass, so `&amp;lt;` reads back as `&lt;`.
fn xml_unescape(escaped: &str) -> String {
    const ESCAPES: [(&str, char); 5] = [
        ("&amp;", '&'),
        ("&lt;", '<'),
        ("&gt;", '>'),
        ("&quot;", '"'),
        ("&apos;", '\''),
    ];
    let mut out = String::with_capacity(escaped.len());
    let mut rest = escaped;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match ESCAPES.iter().find(|(name, _)| rest.starts_with(name)) {
            Some((name, c)) => {
                out.push(*c);
                rest = &rest[name.len()..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
#[path = "launchd_drift_tests.rs"]
mod tests;
