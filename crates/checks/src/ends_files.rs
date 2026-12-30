//! Which files matter to the comparisons of two ends (#1808) when they could not be read. An end may
//! stand in such a file, so nothing that is missing beside it is called a fault.

use crate::model_calls::skipped;

/// Files that only hold data, settings or text. No code that sends, runs or stores stands there.
const NO_CODE: &[&str] = &[
    ".json",
    ".jsonc",
    ".json5",
    ".yaml",
    ".yml",
    ".toml",
    ".ini",
    ".cfg",
    ".conf",
    ".env",
    ".sql",
    ".xml",
    ".plist",
    ".properties",
    ".prisma",
    ".proto",
    ".graphql",
    ".gql",
    ".pem",
    ".key",
];

/// Files that name nothing a comparison looks for: pictures, sound, fonts, archives, styles,
/// documents and what a package manager writes.
const NAMES_NOTHING: &[&str] = &[
    ".png", ".jpg", ".jpeg", ".gif", ".webp", ".avif", ".ico", ".icns", ".bmp", ".tif", ".tiff",
    ".svg", ".psd", ".ai", ".fig", ".sketch", ".mp3", ".mp4", ".m4a", ".mov", ".webm", ".wav",
    ".ogg", ".woff", ".woff2", ".ttf", ".otf", ".eot", ".zip", ".gz", ".tgz", ".tar", ".7z",
    ".jar", ".pdf", ".doc", ".docx", ".xls", ".xlsx", ".ppt", ".pptx", ".csv", ".tsv", ".md",
    ".mdx", ".rst", ".txt", ".css", ".scss", ".sass", ".less", ".styl", ".lock", ".map", ".snap",
    ".crt", ".cer", ".der", ".p12", ".pfx", ".gitkeep", ".keep",
];

/// The same for files known by their whole name.
const NAMES_NOTHING_BY_NAME: &[&str] = &[
    "license",
    "licence",
    "copying",
    "notice",
    "authors",
    "changelog",
    "readme",
    "codeowners",
    "package-lock.json",
    "pnpm-lock.yaml",
];

/// Whether a file may name something at all: a message, a setting, an address. Test code and
/// vendored or built code are no part of the app.
pub fn may_name_something(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    !skipped(path)
        && !NAMES_NOTHING.iter().any(|end| name.ends_with(end))
        && !NAMES_NOTHING_BY_NAME.contains(&name)
}

/// Whether a file only gives settings a value: `.env`, `.env.example`, `.env.local`.
pub fn is_env_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    name == ".env" || name.starts_with(".env.")
}

/// Whether code of the app may stand in a file: code that sends, receives, runs or stores.
pub fn may_hold_code(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    may_name_something(path)
        && !is_env_file(path)
        && !NO_CODE.iter().any(|end| lower.ends_with(end))
}

/// The most of a file that is looked through for the names of its ends when it is too large to be
/// read as code.
pub const MAX_LOOKED_THROUGH: usize = 16 * 1024 * 1024;

/// The text of a file with code. A zero sign inside a text (`"a\0b"`, written as it is) is valid
/// code, and only a few of them stand there: many mean another encoding or no text at all. Each
/// becomes another control sign, because a parser takes a zero for the end of the file.
pub fn text_of_code(path: &str, bytes: Vec<u8>) -> Option<String> {
    let text = String::from_utf8(bytes).ok()?;
    let zeros = text.bytes().filter(|byte| *byte == 0).count();
    match zeros {
        0 => Some(text),
        1..=20 if may_hold_code(path) && has_a_code_ending(path) => {
            Some(text.replace('\0', "\u{1}"))
        }
        _ => None,
    }
}

/// Whether the start of a file says that it holds data and no code, whatever its name is: many zero
/// signs, or signs that no text has. Weights of a model and an index of a search are such files.
pub fn is_data(start: &[u8]) -> bool {
    let start = &start[..start.len().min(START)];
    // Text in two bytes for each sign says so in its first two.
    if start.starts_with(&[0xff, 0xfe]) || start.starts_with(&[0xfe, 0xff]) {
        return false;
    }
    let of_no_text = |byte: &&u8| matches!(byte, 0..=8 | 14..=26 | 28..=31);
    start.iter().filter(of_no_text).count() * 20 > start.len()
}

/// How much of a file `is_data` looks at.
pub const START: usize = 8 * 1024;

/// `is_data` for a file on this machine. One that cannot be opened may hold anything.
pub fn is_data_file(file: &std::path::Path) -> bool {
    use std::io::Read;
    let mut start = Vec::new();
    let read = std::fs::File::open(file).and_then(|file| {
        let mut file = file.take(START as u64);
        file.read_to_end(&mut start)
    });
    read.is_ok() && is_data(&start)
}

fn has_a_code_ending(path: &str) -> bool {
    crate::client_server::syntax::is_ecma(path) || path.to_ascii_lowercase().ends_with(".py")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zero_sign_in_the_text_of_code_is_no_reason_to_leave_the_file_out() {
        let read = |path: &str, text: &str| text_of_code(path, text.as_bytes().to_vec());
        let known = read("src/a.ts", "const SEP = '\0';");
        assert_eq!(known.as_deref(), Some("const SEP = '\u{1}';"));
        assert!(read("a.py", "S = '\0'").is_some());
        assert_eq!(read("blob.bin", "a\0b"), None);
        assert_eq!(read("src/a.ts", &"a\0".repeat(100)), None);
        assert_eq!(text_of_code("src/a.ts", vec![0xff, 0xfe]), None);
        assert!(read("notes", "text").is_some());
    }

    #[test]
    fn the_start_of_a_file_says_whether_it_is_data() {
        let mut weights: Vec<u8> = (0..=255).cycle().take(9000).collect();
        assert!(is_data(&weights));
        weights.splice(0..0, *b"\x08\x07onnx");
        assert!(is_data(&weights));
        assert!(!is_data(
            "export const SEPARATOR = '\0';\n".repeat(20).as_bytes()
        ));
        assert!(!is_data("größe = 'größer'\r\n\tx = 1".as_bytes()));
        assert!(!is_data(b""));
        // Another encoding, with the mark that names it: code may stand there.
        assert!(!is_data(&[0xff, 0xfe, b'a', 0, b'=', 0, b'1', 0]));
    }

    #[test]
    fn a_file_that_could_not_be_read_matters_when_an_end_may_stand_in_it() {
        for (path, code, names) in [
            ("src/jobs.ts", true, true),
            ("worker/main.py", true, true),
            ("Makefile", true, true),
            ("lib/router.ex", true, true),
            ("shared", true, true),
            ("deploy/compose.yaml", false, true),
            ("data/cities.json", false, true),
            ("db/start.sql", false, true),
            (".env", false, true),
            ("app/.env.example", false, true),
            (".env.local", false, true),
            (".environment.ts", true, true),
            ("package-lock.json", false, false),
            ("public/logo.PNG", false, false),
            ("docs/a.md", false, false),
            ("LICENSE", false, false),
            ("app/style.css", false, false),
            ("tests/jobs.test.ts", false, false),
            ("dist/server.js", false, false),
        ] {
            assert_eq!(may_hold_code(path), code, "{path}");
            assert_eq!(may_name_something(path), names, "{path}");
        }
    }
}
