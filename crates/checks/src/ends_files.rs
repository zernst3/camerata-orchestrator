//! Which files matter to the comparisons of two ends (#1808) when they could not be read. An end may
//! stand in such a file, so nothing that is missing beside it is called a fault.

use std::borrow::Cow;

use crate::model_calls::skipped;

/// Why a file was not read: it is larger than a file of code is.
pub const TOO_LARGE: &str = "it is too large to read";
/// Why a file was not read: a line in it is longer than one of code is.
pub const LONG_LINE: &str = "a line in it is too long";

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
/// documents, built programs, stores and what a package manager writes.
const NAMES_NOTHING: &[&str] = &[
    ".png", ".jpg", ".jpeg", ".gif", ".webp", ".avif", ".ico", ".icns", ".bmp", ".tif", ".tiff",
    ".svg", ".psd", ".ai", ".fig", ".sketch", ".mp3", ".mp4", ".m4a", ".mov", ".webm", ".wav",
    ".ogg", ".woff", ".woff2", ".ttf", ".otf", ".eot", ".zip", ".gz", ".tgz", ".tar", ".7z",
    ".jar", ".pdf", ".doc", ".docx", ".xls", ".xlsx", ".ppt", ".pptx", ".csv", ".tsv", ".md",
    ".mdx", ".rst", ".txt", ".css", ".scss", ".sass", ".less", ".styl", ".lock", ".map", ".snap",
    ".crt", ".cer", ".der", ".p12", ".pfx", ".gitkeep", ".keep", ".mo", ".pyc", ".pyd", ".so",
    ".dll", ".dylib", ".exe", ".wasm", ".whl", ".dxt", ".mcpb", ".vsix", ".db", ".sqlite",
    ".sqlite3", ".po", ".pot", ".parquet", ".npy", ".npz", ".pkl", ".onnx", ".bin", ".heic",
    ".flac", ".mkv", ".ttc", ".crl", "-shm", "-wal",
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
    "tsconfig.tsbuildinfo",
    ".coverage",
    ".ds_store",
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

/// Whether a file that was not read, for the reason `why`, holds data: nobody writes a line as long as
/// that, or so much. `ends` are the endings of such files.
pub(crate) fn is_large_data(path: &str, why: &str, ends: &[&str]) -> bool {
    ends.iter().any(|end| path.ends_with(end)) && [TOO_LARGE, LONG_LINE].contains(&why)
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

/// Endings of files that people write code in. An empty byte in one is a slip, and what else stands in
/// it may be an end.
const CODE: &[&str] = &[
    "ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs", "vue", "svelte", "astro", "py", "pyi",
    "go", "rb", "erb", "rake", "java", "kt", "kts", "scala", "groovy", "gradle", "cs", "fs", "vb",
    "php", "rs", "ex", "exs", "erl", "hs", "clj", "swift", "dart", "lua", "pl", "pm", "r", "jl",
    "nim", "zig", "c", "cc", "cpp", "h", "hpp", "sh", "bash", "zsh", "fish", "ps1", "bat", "cmd",
    "mk", "tf", "hcl", "nix", "html", "htm", "ejs", "hbs", "txt",
];

/// The same for files without an ending.
const CODE_BY_NAME: &[&str] = &["makefile", "dockerfile", "procfile", "justfile", "rakefile"];

/// Whether people write what stands in a file of this name: code or settings.
fn is_written_by_hand(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    let (start, ending) = name.rsplit_once('.').unwrap_or((name, ""));
    is_env_file(path)
        || CODE.contains(&ending)
        || CODE_BY_NAME.contains(&start)
        || CODE_BY_NAME.contains(&ending)
        || NO_CODE.iter().any(|end| name.ends_with(end))
}

/// How much of a file is enough for [`holds_data`].
pub const START: u64 = 64 * 1024;

/// Whether what stands in a file is data and no text: a picture, a store, a built program. No text has
/// an empty byte in it, but for one whose letters take two bytes each. A file with a letter of an old
/// code is a text that can't be read, and so is a file of code with an empty byte.
pub fn holds_data(path: &str, bytes: &[u8]) -> bool {
    if is_written_by_hand(path) {
        return false;
    }
    let start = &bytes[..bytes.len().min(4096)];
    let empty = |odd: usize| {
        let all = start.iter().skip(odd).step_by(2);
        all.filter(|byte| **byte == 0).count()
    };
    let is_wide = start.starts_with(&[0xff, 0xfe]) || start.starts_with(&[0xfe, 0xff]) || {
        let (even, odd) = (empty(0), empty(1));
        even.min(odd) == 0 && even.max(odd) * 5 > start.len() * 2
    };
    bytes.contains(&0) && !is_wide
}

/// The files without the mark that some editors put at the start of each. Nobody sees it, and with it
/// the first word of a file is another word.
pub(crate) fn without_marks(files: &[(String, String)]) -> Cow<'_, [(String, String)]> {
    const MARK: char = '\u{feff}';
    if !files.iter().any(|(_, text)| text.starts_with(MARK)) {
        return Cow::Borrowed(files);
    }
    let plain = files.iter().map(|(path, text)| {
        let text = text.strip_prefix(MARK).unwrap_or(text);
        (path.clone(), text.to_string())
    });
    Cow::Owned(plain.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_is_told_from_text_in_another_code() {
        let wide =
            |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        assert!(holds_data(
            "a.odd",
            b"\x89PIC\r\n\0\0\0\rIHDR\0\x01\xff\x12\0abcdefgh"
        ));
        assert!(!holds_data("a.odd", b"const a = 'x';\n"));
        // One letter in an old code, and text with two bytes for each letter.
        assert!(!holds_data("a.odd", b"const a = '\xe9';\n"));
        assert!(!holds_data(
            "a.odd",
            &wide("const a = process.env.SHOP_URL;\n")
        ));
        assert!(!holds_data(
            "a.odd",
            &[&[0xff, 0xfe][..], &wide("a")].concat()
        ));
    }

    #[test]
    fn a_file_of_code_or_settings_with_an_empty_byte_is_no_data() {
        let bytes = b"const sep = '\0', a = process.env.SHOP_URL;\n";
        for path in [
            "src/a.js",
            "app/a.PY",
            "deploy/a.yaml",
            ".env",
            "Dockerfile.web",
            "web.dockerfile",
        ] {
            assert!(!holds_data(path, bytes), "{path}");
        }
        for path in ["art/logo.odd", "bin/agent", "lib/libshop.so.1"] {
            assert!(holds_data(path, bytes), "{path}");
        }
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
            ("locale/es/LC_MESSAGES/django.mo", false, false),
            ("docs/a.md", false, false),
            ("LICENSE", false, false),
            ("app/style.css", false, false),
            (".coverage", false, false),
            ("app/.DS_Store", false, false),
            ("db.sqlite3-wal", false, false),
            ("web/tsconfig.tsbuildinfo", false, false),
            ("fonts/a.ttc", false, false),
            ("tls/a.crl", false, false),
            ("app/coverage.py", true, true),
            ("tests/jobs.test.ts", false, false),
            ("dist/server.js", false, false),
        ] {
            assert_eq!(may_hold_code(path), code, "{path}");
            assert_eq!(may_name_something(path), names, "{path}");
        }
    }
}
