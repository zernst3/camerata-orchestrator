//! The depth check in front of every `toml` parse of a scanned repository's file (#990).
//!
//! The `toml` crate (0.8, through `toml_edit`) parses recursively: each level of inline array or
//! inline table nesting, and each part of a table header or dotted key, is another set of parser
//! frames. Its own recursion limit (128) is far past what fits a 2 MiB stack (tokio's worker and
//! blocking-pool default) in an unoptimised build, measured on a fresh 2 MiB thread:
//!
//! | Shape | Stack per level (debug) | Overflowed at (fresh 2 MiB thread) |
//! |---|---|---|
//! | inline arrays `[[[...]]]` | about 19 KB | about 106 |
//! | inline tables `{a = {a = ...}}` | about 21 KB | about 96 |
//! | table header or dotted key parts `[a.b.c...]` | about 7 KB | not reached under the crate's 128 |
//!
//! A scan does not parse on a fresh thread: the parse runs under every poll frame of the path
//! polling it, so a hostile manifest (an `x = [[[[...]]]]` 100 deep) aborts the process. A stack
//! overflow aborts rather than unwinds, so the inspection (and the server hosting it) dies.
//!
//! [`toml_depth`] measures the nesting in one linear pass with constant stack (its only state is a
//! heap stack of open brackets), skipping comments and strings, and [`parse_table`] /
//! [`from_str`] refuse a text deeper than [`MAX_TOML_NESTING`] before the parser sees it. Every
//! level counts the same, the header and key parts included, so the bound holds for any shape.
//! The limit is a wide margin over real manifests (a `Cargo.toml` or `pyproject.toml` nests six or
//! seven levels) and costs at most about 700 KB of stack, the budget the two 2 MiB scan path tests
//! prove for a Rust file 32 braces deep.
//!
//! This lives in `camerata-ai-detect` because that is the lowest crate that parses a scanned
//! repository's TOML (stack detection reads every `Cargo.toml` and `pyproject.toml`), and both
//! `camerata-checks` (which re-exports it beside the `syn` guard, `extract::nesting`) and the
//! server depend on it. A caller that refuses a file says so by name: see
//! [`TomlReadError::TooDeep`] and [`too_deep_label`].

/// The deepest nesting a scanned repository's TOML file may have and still be parsed.
pub const MAX_TOML_NESTING: usize = 32;

/// Why a scanned repository's TOML text was not parsed.
#[derive(Debug)]
pub enum TomlReadError {
    /// Nested deeper than [`MAX_TOML_NESTING`]: refused before the parser saw it.
    TooDeep,
    /// Not valid TOML (or, for [`from_str`], not the shape asked for).
    Invalid(toml::de::Error),
}

impl TomlReadError {
    /// Whether the text was refused for its depth.
    pub fn is_too_deep(&self) -> bool {
        matches!(self, TomlReadError::TooDeep)
    }
}

impl std::fmt::Display for TomlReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TomlReadError::TooDeep => f.write_str(&too_deep_label()),
            TomlReadError::Invalid(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for TomlReadError {}

/// The reason a TOML file too deep to parse is not read, as Coverage states it.
pub fn too_deep_label() -> String {
    format!("nested more than {MAX_TOML_NESTING} levels deep, too deep to read safely")
}

/// Parse a scanned repository's TOML text as a table, or refuse it unread when it is nested deeper
/// than [`MAX_TOML_NESTING`].
pub fn parse_table(text: &str) -> Result<toml::Table, TomlReadError> {
    if !within_limit(text) {
        return Err(TomlReadError::TooDeep);
    }
    text.parse::<toml::Table>().map_err(TomlReadError::Invalid)
}

/// Deserialize a scanned repository's TOML text, or refuse it unread when it is nested deeper than
/// [`MAX_TOML_NESTING`].
pub fn from_str<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, TomlReadError> {
    if !within_limit(text) {
        return Err(TomlReadError::TooDeep);
    }
    toml::from_str(text).map_err(TomlReadError::Invalid)
}

/// Whether `text` nests no deeper than [`MAX_TOML_NESTING`]. Stops at the first excess.
pub fn within_limit(text: &str) -> bool {
    scan(text.as_bytes(), Some(MAX_TOML_NESTING)) <= MAX_TOML_NESTING
}

/// The deepest nesting of `text` read as TOML: how many tables and arrays hold its deepest value.
/// The root table is level 0; each part of the table header in force is a level (`[a.b]` is 2,
/// `[[a.b]]` 3: the array and its element), each part of a dotted key before the last is a level
/// (`a.b.c = 1` is 2), and each inline array or inline table opened is a level. Comments and
/// strings do not count. Linear time, constant call stack; text
/// that is not valid TOML still gets an answer (the parser then refuses it on its own).
pub fn toml_depth(text: &str) -> usize {
    scan(text.as_bytes(), None)
}

/// Where the scan is in the TOML grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum At {
    /// The start of a top-level line: a header, a key or nothing.
    LineStart,
    /// Inside a key, before its `=`.
    Key,
    /// Where a value starts (after `=`, `[` or `,` in an array).
    Value,
    /// After a complete value or header, until a separator or the end of the line.
    After,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Open {
    Array,
    Table,
}

/// The UTF-8 byte order mark.
const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

fn scan(b: &[u8], stop_over: Option<usize>) -> usize {
    // The open inline arrays and tables, each with the level of what it holds. On the heap: the
    // call stack stays constant however deep the text is.
    let mut open: Vec<(Open, usize)> = Vec::new();
    let mut table_level = 0usize;
    let mut key_parts = 0usize;
    let mut at = At::LineStart;
    let mut max = 0usize;
    // The parser drops a leading UTF-8 byte order mark (`toml_edit`'s document parser takes an
    // optional `EF BB BF` first). Skip it too, or the first line would not start at
    // `At::LineStart` and a header there would be read as a key and counted as nothing.
    let mut i = if b.starts_with(UTF8_BOM) {
        UTF8_BOM.len()
    } else {
        0
    };
    let over = |max: usize| stop_over.is_some_and(|limit| max > limit);
    while i < b.len() {
        let c = b[i];
        // A comment runs to the end of the line wherever it starts outside a string.
        if c == b'#' {
            i = skip_to_newline(b, i);
            continue;
        }
        if c == b'\n' {
            if open.is_empty() {
                at = At::LineStart;
            }
            i += 1;
            continue;
        }
        if matches!(c, b' ' | b'\t' | b'\r') {
            i += 1;
            continue;
        }
        let container = open.last().map_or(table_level, |&(_, level)| level);
        match at {
            At::LineStart if c == b'[' => {
                // A table header: `[a.b]`, or `[[a.b]]` for an array of tables (one level more).
                let (parts, end) = header(b, i);
                table_level = parts;
                max = max.max(table_level);
                if over(max) {
                    return max;
                }
                at = At::After;
                i = end;
            }
            At::LineStart | At::Key => {
                if at == At::LineStart || key_parts == 0 {
                    key_parts = 1;
                    at = At::Key;
                }
                match c {
                    b'"' | b'\'' => i = skip_string(b, i),
                    b'.' => {
                        key_parts += 1;
                        i += 1;
                    }
                    b'=' => {
                        max = max.max(container + key_parts - 1);
                        if over(max) {
                            return max;
                        }
                        at = At::Value;
                        i += 1;
                    }
                    // An empty inline table, or a stray closer: let the closer logic below run.
                    b'}' | b']' => {
                        close(&mut open, &mut at);
                        i += 1;
                    }
                    _ => i += 1,
                }
            }
            At::Value | At::After => match c {
                b'"' | b'\'' => {
                    i = skip_string(b, i);
                    at = At::After;
                }
                b'[' | b'{' if at == At::Value => {
                    let level = open_level(&open, table_level, key_parts);
                    max = max.max(level);
                    if over(max) {
                        return max;
                    }
                    if c == b'[' {
                        open.push((Open::Array, level));
                        at = At::Value;
                    } else {
                        open.push((Open::Table, level));
                        key_parts = 0;
                        at = At::Key;
                    }
                    i += 1;
                }
                b']' | b'}' => {
                    close(&mut open, &mut at);
                    i += 1;
                }
                b',' => {
                    match open.last() {
                        Some((Open::Table, _)) => {
                            key_parts = 0;
                            at = At::Key;
                        }
                        _ => at = At::Value,
                    }
                    i += 1;
                }
                // A number, a date, `true`: no nesting (a float's dot is not a key part).
                _ => i += 1,
            },
        }
    }
    max
}

/// The level of an inline array or table opened now: one under an array it is an element of; as
/// the value of `key =`, its container's level plus the key's parts (the tables a dotted key
/// makes, then the opened one).
fn open_level(open: &[(Open, usize)], table_level: usize, key_parts: usize) -> usize {
    match open.last() {
        Some(&(Open::Array, level)) => level + 1,
        Some(&(Open::Table, level)) => level + key_parts,
        None => table_level + key_parts,
    }
}

/// Close the innermost open bracket (a stray closer at the top closes nothing).
fn close(open: &mut Vec<(Open, usize)>, at: &mut At) {
    open.pop();
    *at = At::After;
}

/// A header starting at `b[start] == '['`: its levels (its parts, one more for `[[...]]`) and the index after
/// its closing bracket (or the end of the line, for a header left open).
fn header(b: &[u8], start: usize) -> (usize, usize) {
    let mut i = start + 1;
    let mut parts = 1usize;
    if b.get(i) == Some(&b'[') {
        parts += 1;
        i += 1;
    }
    while i < b.len() {
        match b[i] {
            b'"' | b'\'' => i = skip_string(b, i),
            b'.' => {
                parts += 1;
                i += 1;
            }
            b']' => {
                i += 1;
                if b.get(i) == Some(&b']') {
                    i += 1;
                }
                return (parts, i);
            }
            b'\n' => return (parts, i),
            _ => i += 1,
        }
    }
    (parts, i)
}

fn skip_to_newline(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i] != b'\n' {
        i += 1;
    }
    i
}

/// Skip the string starting at `b[start]` (`"` or `'`): a basic string honours `\` escapes, a
/// literal one does not; a tripled quote opens a multi-line string that runs to the next tripled
/// quote, and a single-line one ends at its quote or the end of the line.
fn skip_string(b: &[u8], start: usize) -> usize {
    let quote = b[start];
    let escapes = quote == b'"';
    let triple = b.get(start + 1) == Some(&quote) && b.get(start + 2) == Some(&quote);
    let mut i = start + if triple { 3 } else { 1 };
    while i < b.len() {
        let c = b[i];
        if escapes && c == b'\\' {
            i += 2;
        } else if triple {
            if c == quote && b.get(i + 1) == Some(&quote) && b.get(i + 2) == Some(&quote) {
                // Up to two more quotes may end the string's content (`""""a"""""`).
                let mut end = i + 3;
                while end < b.len() && end < i + 5 && b[end] == quote {
                    end += 1;
                }
                return end;
            }
            i += 1;
        } else if c == quote {
            return i + 1;
        } else if c == b'\n' {
            return i;
        } else {
            i += 1;
        }
    }
    b.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrays(n: usize) -> String {
        format!("x = {}1{}\n", "[".repeat(n), "]".repeat(n))
    }

    fn tables(n: usize) -> String {
        format!("x = {}1{}\n", "{a = ".repeat(n), "}".repeat(n))
    }

    fn header_of(parts: usize) -> String {
        let keys: Vec<String> = (0..parts).map(|i| format!("k{i}")).collect();
        format!("[{}]\nz = 1\n", keys.join("."))
    }

    #[test]
    fn counts_the_tables_and_arrays_around_the_deepest_value() {
        assert_eq!(toml_depth(""), 0);
        assert_eq!(toml_depth("name = \"acme\"\n"), 0);
        assert_eq!(toml_depth("a.b.c = 1\n"), 2);
        assert_eq!(toml_depth("[package]\nname = \"acme\"\n"), 1);
        assert_eq!(toml_depth("[[bin]]\nname = \"acme\"\n"), 2);
        assert_eq!(toml_depth(&arrays(5)), 5);
        assert_eq!(toml_depth(&tables(5)), 5);
        assert_eq!(toml_depth(&header_of(40)), 40);
        // A dotted key inside an inline table counts too: the inline table, a, b, the array.
        assert_eq!(toml_depth("x = { a.b.c = [1] }\n"), 4);
        // Siblings do not add up: depth, not a count.
        assert_eq!(toml_depth("x = [[1], [2], [3]]\ny = {a = 1, b = 2}\n"), 2);
        // A multi-line array is one value.
        assert_eq!(toml_depth("x = [\n  [1],\n  [2],\n]\ny = 1\n"), 2);
        // A header nests what follows it.
        assert_eq!(toml_depth("[a.b]\nx = [[1]]\n"), 4);
    }

    #[test]
    fn comments_strings_and_floats_do_not_count() {
        assert_eq!(toml_depth("# [[[[[[\nx = \"[[[[{{{{\"\n"), 0);
        assert_eq!(toml_depth("x = '[[[['\ny = \'\'\'\n[[[[\n\'\'\'\n"), 0);
        assert_eq!(toml_depth("x = \"\"\"\n{{{{ \\\"\"\" \n\"\"\"\n"), 0);
        assert_eq!(toml_depth("\"a.b.c\" = 1\n"), 0);
        assert_eq!(toml_depth("[\"a.b.c\"]\nx = 1\n"), 1);
        assert_eq!(
            toml_depth("version = 1.5\nwhen = 2026-01-01T00:00:00.5Z\n"),
            0
        );
        assert_eq!(toml_depth("x = [1.5, 2.5, 3.5, 4.5, 5.5]\n"), 1);
        assert_eq!(toml_depth("x = [ # a comment [[[[\n 1 ]\n"), 1);
    }

    /// The parser drops a leading UTF-8 byte order mark, so the check reads the header after it
    /// as a header (it once read the mark as the start of a key and the header as nothing).
    #[test]
    fn a_byte_order_mark_does_not_hide_the_first_header() {
        assert_eq!(toml_depth("\u{FEFF}[a.b.c]\nz = 1\n"), 3);
        let deep = format!("\u{FEFF}{}", header_of(MAX_TOML_NESTING + 1));
        assert!(!within_limit(&deep));
        assert!(parse_table(&deep).expect_err("too deep").is_too_deep());
        let at_limit = format!("\u{FEFF}{}", header_of(MAX_TOML_NESTING));
        assert_eq!(toml_depth(&at_limit), MAX_TOML_NESTING);
        assert!(parse_table(&at_limit).is_ok(), "{at_limit}");
        // A mark anywhere but the start is not skipped: the parser refuses it there.
        assert!(parse_table("x = 1\n\u{FEFF}[a]\n").is_err());
    }

    /// Real manifests stay far under the limit and parse as before.
    #[test]
    fn a_real_manifest_is_far_under_the_limit_and_parses() {
        let cargo = "[package]\nname = \"acme\"\nversion = \"0.1.0\"\n\n\
                     [target.'cfg(unix)'.dependencies]\n\
                     tokio = { version = \"1\", features = [\"full\", \"macros\"] }\n\n\
                     [workspace]\nmembers = [\"crates/*\"]\n";
        assert_eq!(toml_depth(cargo), 5);
        let table = parse_table(cargo).expect("parses");
        assert!(table.contains_key("package"));
        let pyproject = "[tool.poetry.group.dev.dependencies]\npytest = { version = \"^8\", \
                         extras = [\"cov\"] }\n";
        assert_eq!(toml_depth(pyproject), 7);
        assert!(parse_table(pyproject).is_ok());
    }

    #[test]
    fn refuses_past_the_limit_for_every_shape() {
        for (deep, at_limit) in [
            (arrays(MAX_TOML_NESTING + 1), arrays(MAX_TOML_NESTING)),
            (tables(MAX_TOML_NESTING + 1), tables(MAX_TOML_NESTING)),
            (header_of(MAX_TOML_NESTING + 1), header_of(MAX_TOML_NESTING)),
        ] {
            assert_eq!(toml_depth(&at_limit), MAX_TOML_NESTING);
            assert!(within_limit(&at_limit), "{at_limit}");
            assert!(parse_table(&at_limit).is_ok(), "{at_limit}");
            assert!(!within_limit(&deep), "{deep}");
            let refused = parse_table(&deep).expect_err("too deep");
            assert!(refused.is_too_deep());
            assert_eq!(
                refused.to_string(),
                "nested more than 32 levels deep, too deep to read safely"
            );
            assert!(from_str::<toml::Value>(&deep)
                .expect_err("too deep")
                .is_too_deep());
        }
        // Invalid TOML under the limit is the parser's own error, not a depth refusal.
        assert!(!parse_table("x = [").expect_err("invalid").is_too_deep());
    }

    /// Tokio's default worker and blocking-pool stack.
    const SMALL_STACK: usize = 2 * 1024 * 1024;

    /// The shapes that overflow the parser on a 2 MiB stack are refused on one, without a crash,
    /// and the deepest text the guard admits parses on one. An overflow aborts the test binary.
    #[test]
    fn deep_manifests_are_refused_on_a_two_mib_stack_and_the_limit_parses_on_one() {
        std::thread::Builder::new()
            .stack_size(SMALL_STACK)
            .spawn(|| {
                for hostile in [arrays(120), tables(120), arrays(100_000), tables(100_000)] {
                    assert!(parse_table(&hostile).expect_err("refused").is_too_deep());
                }
                for limit in [
                    arrays(MAX_TOML_NESTING),
                    tables(MAX_TOML_NESTING),
                    header_of(MAX_TOML_NESTING),
                ] {
                    assert!(parse_table(&limit).is_ok());
                }
            })
            .expect("spawn")
            .join()
            .expect("no panic");
    }
}
