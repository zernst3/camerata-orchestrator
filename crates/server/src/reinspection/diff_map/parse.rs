//! The pure reader of `git diff -M --unified=0` text: one [`FileDiff`] per `diff --git` block.
//!
//! Paths come, in order of preference, from the `rename from` / `rename to` lines, the `---` /
//! `+++` lines and the `diff --git` line itself; when more than one source names a path they must
//! agree. git quotes a name holding a quote, a backslash, a control character or (with
//! `core.quotePath`, which the caller sets) a byte outside ASCII, C style with octal escapes, and
//! adds a tab after an unquoted `---` / `+++` name holding a space. Content lines are kept apart
//! from structure: a `\r` before the line end is content, and a whole diff with CRLF line ends
//! is read as well. Anything this reader does not expect is an error naming the line.

use super::{DiffMapError, Hunk};

/// One file's block of the diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FileDiff {
    /// The path in the earlier commit; `None` when the file was added.
    pub(super) old_path: Option<Vec<u8>>,
    /// The path in the later commit; `None` when the file was removed.
    pub(super) new_path: Option<Vec<u8>>,
    pub(super) body: Body,
}

/// What changed inside a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Body {
    /// The changed runs of lines, in order (none for a pure rename, a mode-only change or an
    /// empty file).
    Text(Vec<Hunk>),
    /// git printed "Binary files ... differ": no lines to follow.
    Binary,
}

fn malformed(line: usize, why: impl Into<String>) -> DiffMapError {
    DiffMapError::Malformed {
        line,
        why: why.into(),
    }
}

/// A structure line without the `\r` a CRLF-converted diff would leave on it.
fn structure(line: &[u8]) -> &[u8] {
    line.strip_suffix(b"\r").unwrap_or(line)
}

/// Read the whole diff. Empty text is no change at all; any other text must be complete.
pub(super) fn parse_patch(patch: &[u8]) -> Result<Vec<FileDiff>, DiffMapError> {
    if patch.is_empty() {
        return Ok(Vec::new());
    }
    let Some(body) = patch.strip_suffix(b"\n") else {
        let last = patch.split(|b| *b == b'\n').count();
        return Err(malformed(last, "the text ends in the middle of a line"));
    };
    let lines: Vec<&[u8]> = body.split(|b| *b == b'\n').collect();
    let mut reader = Reader { lines, at: 0 };
    let mut files = Vec::new();
    while !reader.done() {
        files.push(reader.file()?);
    }
    Ok(files)
}

/// The extended header lines of one block.
#[derive(Default)]
struct Extended {
    new_file: bool,
    deleted_file: bool,
    rename_from: Option<Vec<u8>>,
    rename_to: Option<Vec<u8>>,
    /// Whether the block had any extended header line at all.
    any_line: bool,
}

/// One side of a `---` / `+++` line.
enum Side {
    DevNull,
    Path(Vec<u8>),
}

struct Reader<'a> {
    lines: Vec<&'a [u8]>,
    at: usize,
}

impl<'a> Reader<'a> {
    fn done(&self) -> bool {
        self.at >= self.lines.len()
    }

    /// The current line, raw.
    fn raw(&self) -> Option<&'a [u8]> {
        self.lines.get(self.at).copied()
    }

    /// The current line as structure.
    fn line(&self) -> Option<&'a [u8]> {
        self.raw().map(structure)
    }

    /// The 1-based number of the current line, for errors.
    fn number(&self) -> usize {
        self.at + 1
    }

    fn file(&mut self) -> Result<FileDiff, DiffMapError> {
        let start = self.number();
        let header = self
            .line()
            .and_then(|l| l.strip_prefix(b"diff --git "))
            .ok_or_else(|| malformed(start, "expected a `diff --git` line"))?;
        self.at += 1;
        let ext = self.extended()?;
        // The `diff --git` line is ambiguous for an unquoted rename (`a/a b/c b/a b/c` splits into
        // two equal halves), so it is read only when no rename lines name the paths.
        let from_header = if ext.rename_from.is_some() || ext.rename_to.is_some() {
            None
        } else {
            header_paths(header)
        };
        let mut minus = None;
        let mut plus = None;
        let body = match self.line() {
            Some(l) if l.starts_with(b"Binary files ") => {
                if !l.ends_with(b" differ") {
                    return Err(malformed(self.number(), "an unfinished binary file line"));
                }
                self.at += 1;
                Body::Binary
            }
            Some(l) if l.starts_with(b"--- ") => {
                minus = Some(side(&l[4..], b"a/").map_err(|w| malformed(self.number(), w))?);
                self.at += 1;
                let plus_line = self
                    .line()
                    .and_then(|l| l.strip_prefix(b"+++ "))
                    .ok_or_else(|| malformed(self.number(), "a `---` line without `+++`"))?;
                plus = Some(side(plus_line, b"b/").map_err(|w| malformed(self.number(), w))?);
                self.at += 1;
                let mut hunks = Vec::new();
                while self.line().is_some_and(|l| l.starts_with(b"@@ ")) {
                    self.hunk(&mut hunks)?;
                }
                if hunks.is_empty() {
                    return Err(malformed(self.number(), "a file with no hunk after `+++`"));
                }
                Body::Text(hunks)
            }
            Some(l) if l.starts_with(b"@@ ") => {
                return Err(malformed(self.number(), "a hunk before the `---` line"));
            }
            _ => {
                // git always prints a header line or a body after `diff --git`: a block with
                // neither was cut short.
                if !ext.any_line {
                    return Err(malformed(
                        start,
                        "a file with nothing after its `diff --git` line",
                    ));
                }
                Body::Text(Vec::new())
            }
        };
        if ext.new_file && ext.deleted_file {
            return Err(malformed(start, "a file both added and removed"));
        }
        if ext.new_file && matches!(minus, Some(Side::Path(_))) {
            return Err(malformed(
                start,
                "an added file with an old path on its `---` line",
            ));
        }
        if ext.deleted_file && matches!(plus, Some(Side::Path(_))) {
            return Err(malformed(
                start,
                "a removed file with a new path on its `+++` line",
            ));
        }
        let old_path = if ext.new_file {
            None
        } else {
            let mut sources = vec![ext.rename_from.clone()];
            sources.push(match minus {
                Some(Side::Path(ref p)) => Some(p.clone()),
                Some(Side::DevNull) => {
                    return Err(malformed(
                        start,
                        "`--- /dev/null` on a file that was not added",
                    ))
                }
                None => None,
            });
            sources.push(from_header.as_ref().map(|(a, _)| a.clone()));
            Some(agreed(sources, start)?)
        };
        let new_path = if ext.deleted_file {
            None
        } else {
            let mut sources = vec![ext.rename_to.clone()];
            sources.push(match plus {
                Some(Side::Path(ref p)) => Some(p.clone()),
                Some(Side::DevNull) => {
                    return Err(malformed(
                        start,
                        "`+++ /dev/null` on a file that was not removed",
                    ))
                }
                None => None,
            });
            sources.push(from_header.as_ref().map(|(_, b)| b.clone()));
            Some(agreed(sources, start)?)
        };
        if ext.rename_from.is_some() != ext.rename_to.is_some() {
            return Err(malformed(start, "a rename with only one side"));
        }
        if ext.rename_from.is_some() && (ext.new_file || ext.deleted_file) {
            return Err(malformed(
                start,
                "a rename that is also an addition or removal",
            ));
        }
        Ok(FileDiff {
            old_path,
            new_path,
            body,
        })
    }

    /// The extended header lines after `diff --git`, up to the body or the next block.
    fn extended(&mut self) -> Result<Extended, DiffMapError> {
        let mut ext = Extended::default();
        while let Some(l) = self.line() {
            if l.starts_with(b"diff --git ")
                || l.starts_with(b"--- ")
                || l.starts_with(b"@@ ")
                || l.starts_with(b"Binary files ")
            {
                break;
            }
            let n = self.number();
            if let Some(p) = l.strip_prefix(b"rename from ") {
                ext.rename_from = Some(name(p).map_err(|w| malformed(n, w))?);
            } else if let Some(p) = l.strip_prefix(b"rename to ") {
                ext.rename_to = Some(name(p).map_err(|w| malformed(n, w))?);
            } else if l.starts_with(b"new file mode ") {
                ext.new_file = true;
            } else if l.starts_with(b"deleted file mode ") {
                ext.deleted_file = true;
            } else if l.starts_with(b"copy from ") || l.starts_with(b"copy to ") {
                return Err(DiffMapError::Unsupported {
                    why: "the diff names a copy, and copies were not asked for".into(),
                });
            } else if !(l.starts_with(b"index ")
                || l.starts_with(b"old mode ")
                || l.starts_with(b"new mode ")
                || l.starts_with(b"similarity index ")
                || l.starts_with(b"dissimilarity index "))
            {
                return Err(malformed(n, "an unknown header line"));
            }
            ext.any_line = true;
            self.at += 1;
        }
        Ok(ext)
    }

    /// One `@@` hunk and its lines, split into runs of changes at each context line.
    fn hunk(&mut self, out: &mut Vec<Hunk>) -> Result<(), DiffMapError> {
        let n = self.number();
        let header = self.line().unwrap_or_default();
        let (old_start, old_len, new_start, new_len) =
            hunk_header(header).ok_or_else(|| malformed(n, "an unreadable hunk header"))?;
        if old_len == 0 && new_len == 0 {
            return Err(malformed(n, "an empty hunk"));
        }
        if (old_len > 0 && old_start == 0) || (new_len > 0 && new_start == 0) {
            return Err(malformed(n, "a hunk that starts at line 0"));
        }
        self.at += 1;
        // The next old and new line numbers, and how many lines the header still promises.
        let mut old_at = if old_len == 0 {
            old_start + 1
        } else {
            old_start
        };
        let mut new_at = if new_len == 0 {
            new_start + 1
        } else {
            new_start
        };
        let (mut old_left, mut new_left) = (old_len, new_len);
        let mut run: Option<Hunk> = None;
        let close = |run: &mut Option<Hunk>, out: &mut Vec<Hunk>| {
            if let Some(mut h) = run.take() {
                // git's numbering: an empty side names the line before it.
                if h.old_len == 0 {
                    h.old_start -= 1;
                }
                if h.new_len == 0 {
                    h.new_start -= 1;
                }
                out.push(h);
            }
        };
        while old_left > 0 || new_left > 0 {
            let n = self.number();
            let Some(raw) = self.raw() else {
                return Err(malformed(n, "the diff ends inside a hunk"));
            };
            match raw.first() {
                // A context line; an empty one is a blank context line (`diff.suppressBlankEmpty`).
                Some(b' ') | None => {
                    if old_left == 0 || new_left == 0 {
                        return Err(malformed(n, "more context than the hunk header promises"));
                    }
                    close(&mut run, out);
                    old_left -= 1;
                    new_left -= 1;
                    old_at += 1;
                    new_at += 1;
                }
                Some(b'-') => {
                    if old_left == 0 {
                        return Err(malformed(n, "more removed lines than the header promises"));
                    }
                    run.get_or_insert(Hunk {
                        old_start: old_at,
                        old_len: 0,
                        new_start: new_at,
                        new_len: 0,
                    })
                    .old_len += 1;
                    old_left -= 1;
                    old_at += 1;
                }
                Some(b'+') => {
                    if new_left == 0 {
                        return Err(malformed(n, "more added lines than the header promises"));
                    }
                    run.get_or_insert(Hunk {
                        old_start: old_at,
                        old_len: 0,
                        new_start: new_at,
                        new_len: 0,
                    })
                    .new_len += 1;
                    new_left -= 1;
                    new_at += 1;
                }
                Some(b'\\') => {}
                Some(_) => return Err(malformed(n, "a line inside a hunk that is not a change")),
            }
            self.at += 1;
        }
        close(&mut run, out);
        // "\ No newline at end of file" after the last line.
        while self.raw().is_some_and(|l| l.first() == Some(&b'\\')) {
            self.at += 1;
        }
        match self.line() {
            None => Ok(()),
            Some(l) if l.starts_with(b"@@ ") || l.starts_with(b"diff --git ") => Ok(()),
            Some(_) => Err(malformed(
                self.number(),
                "more lines in a hunk than its header promises",
            )),
        }
    }
}

/// The one path every source that named one gives; an error when they disagree or none does.
fn agreed(sources: Vec<Option<Vec<u8>>>, line: usize) -> Result<Vec<u8>, DiffMapError> {
    let mut named = sources.into_iter().flatten();
    let first = named
        .next()
        .ok_or_else(|| malformed(line, "a file whose path could not be read"))?;
    if named.any(|other| other != first) {
        return Err(malformed(
            line,
            "the lines of one file name different paths",
        ));
    }
    Ok(first)
}

/// The largest line number or line count a hunk header may name. Real files stay far below it, and
/// with every number bounded so, no sum or product the map computes can overflow.
pub(super) const MAX_LINE: usize = u32::MAX as usize;

/// `@@ -A[,B] +C[,D] @@[ context]` as `(A, B, C, D)`; a missing length is 1. A number above
/// [`MAX_LINE`] is unreadable.
fn hunk_header(line: &[u8]) -> Option<(usize, usize, usize, usize)> {
    let rest = line.strip_prefix(b"@@ -")?;
    let end = rest.windows(3).position(|w| w == b" @@")?;
    let after = &rest[end + 3..];
    if !(after.is_empty() || after.starts_with(b" ")) {
        return None;
    }
    let ranges = std::str::from_utf8(&rest[..end]).ok()?;
    let (old, new) = ranges.split_once(" +")?;
    let range = |r: &str| -> Option<(usize, usize)> {
        let digits = |s: &str| -> Option<usize> {
            if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            s.parse().ok().filter(|n| *n <= MAX_LINE)
        };
        match r.split_once(',') {
            Some((start, len)) => Some((digits(start)?, digits(len)?)),
            None => Some((digits(r)?, 1)),
        }
    };
    let (a, b) = range(old)?;
    let (c, d) = range(new)?;
    Some((a, b, c, d))
}

/// A `---` / `+++` side: `/dev/null`, or a path with its `a/` or `b/` prefix.
fn side(text: &[u8], prefix: &[u8]) -> Result<Side, String> {
    if text == b"/dev/null" {
        return Ok(Side::DevNull);
    }
    // git adds a tab after a name holding a space, quoted or not; a real tab in a name is
    // always quoted.
    let text = text.strip_suffix(b"\t").unwrap_or(text);
    let path = if text.first() == Some(&b'"') {
        unquote_all(text)?
    } else {
        text.to_vec()
    };
    path.strip_prefix(prefix)
        .map(|p| Side::Path(p.to_vec()))
        .ok_or_else(|| "a `---` or `+++` path without its a/ or b/ prefix".to_string())
}

/// A `rename from` / `rename to` name: quoted or as is.
fn name(text: &[u8]) -> Result<Vec<u8>, String> {
    if text.first() == Some(&b'"') {
        unquote_all(text)
    } else {
        Ok(text.to_vec())
    }
}

/// The two paths of a `diff --git a/X b/Y` line, without their prefixes, when they can be told
/// apart: either side quoted, or both unquoted and equal (an unquoted rename with a space in a
/// name is ambiguous here, and its `rename from` / `rename to` lines name it instead).
pub(super) fn header_paths(rest: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let (a, b) = if rest.first() == Some(&b'"') {
        let (a, used) = unquote_prefix(rest).ok()?;
        let b = rest[used..].strip_prefix(b" ")?;
        let b = if b.first() == Some(&b'"') {
            unquote_all(b).ok()?
        } else {
            b.to_vec()
        };
        (a, b)
    } else if rest.last() == Some(&b'"') {
        // The second side is quoted: it starts at the first ` "` from which the rest is one
        // whole quoted name.
        let at = (1..rest.len())
            .filter(|&i| rest[i] == b'"' && rest[i - 1] == b' ')
            .find(|&i| unquote_all(&rest[i..]).is_ok())?;
        (rest[..at - 1].to_vec(), unquote_all(&rest[at..]).ok()?)
    } else {
        if rest.len().is_multiple_of(2) {
            return None;
        }
        let half = rest.len() / 2;
        if rest[half] != b' ' {
            return None;
        }
        (rest[..half].to_vec(), rest[half + 1..].to_vec())
    };
    let a = a.strip_prefix(b"a/")?.to_vec();
    let b = b.strip_prefix(b"b/")?.to_vec();
    let quoted = rest.contains(&b'"');
    (quoted || a == b).then_some((a, b))
}

/// A whole C-style quoted name, and nothing after it.
fn unquote_all(text: &[u8]) -> Result<Vec<u8>, String> {
    let (out, used) = unquote_prefix(text)?;
    if used != text.len() {
        return Err("text after a quoted name".into());
    }
    Ok(out)
}

/// The C-style quoted name at the start of `text` (git's `quote_c_style`) and how many bytes it
/// took.
fn unquote_prefix(text: &[u8]) -> Result<(Vec<u8>, usize), String> {
    if text.first() != Some(&b'"') {
        return Err("a quoted name that does not start with a quote".into());
    }
    let mut out = Vec::new();
    let mut i = 1;
    while i < text.len() {
        match text[i] {
            b'"' => return Ok((out, i + 1)),
            b'\\' => {
                let esc = *text.get(i + 1).ok_or("a quoted name ends in a backslash")?;
                i += 2;
                out.push(match esc {
                    b'a' => 0x07,
                    b'b' => 0x08,
                    b't' => b'\t',
                    b'n' => b'\n',
                    b'v' => 0x0b,
                    b'f' => 0x0c,
                    b'r' => b'\r',
                    b'"' => b'"',
                    b'\\' => b'\\',
                    b'0'..=b'3' => {
                        let digits = text.get(i - 1..i + 2).ok_or("a short octal escape")?;
                        if !digits.iter().all(|d| (b'0'..=b'7').contains(d)) {
                            return Err("a bad octal escape".into());
                        }
                        i += 2;
                        digits.iter().fold(0u8, |acc, d| acc * 8 + (d - b'0'))
                    }
                    _ => return Err("an unknown escape in a quoted name".into()),
                });
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    Err("a quoted name with no closing quote".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_names_unquote_every_escape() {
        assert_eq!(
            unquote_all(br#""a\tb\nc\"d\\e\303\251\001\a\b\v\f\r""#).unwrap(),
            b"a\tb\nc\"d\\e\xc3\xa9\x01\x07\x08\x0b\x0c\r".to_vec()
        );
        for bad in [
            &br#""abc"#[..],
            br#""a\q""#,
            br#""a\9xx""#,
            br#""a\""#,
            br#""a"b"#,
        ] {
            assert!(
                unquote_all(bad).is_err(),
                "{}",
                String::from_utf8_lossy(bad)
            );
        }
    }

    #[test]
    fn header_paths_split_plain_quoted_and_mixed_headers() {
        let p = |a: &str, b: &str| Some((a.as_bytes().to_vec(), b.as_bytes().to_vec()));
        assert_eq!(
            header_paths(b"a/x y.txt b/x y.txt"),
            p("x y.txt", "x y.txt")
        );
        assert_eq!(header_paths(b"a/b b/b"), p("b", "b"));
        assert_eq!(header_paths(br#""a/q\"x" "b/q\"x""#), p("q\"x", "q\"x"));
        assert_eq!(header_paths(br#"a/plain "b/t\tx""#), p("plain", "t\tx"));
        assert_eq!(header_paths(br#""a/t\tx" b/plain"#), p("t\tx", "plain"));
        // An unquoted rename cannot be split here; its rename lines name it.
        assert_eq!(header_paths(b"a/old b/new name"), None);
        assert_eq!(header_paths(b"a/x b/y"), None);
        assert_eq!(header_paths(b"x x"), None);
    }

    #[test]
    fn hunk_headers_read_lengths_and_ignore_the_function_context() {
        assert_eq!(hunk_header(b"@@ -40 +40,3 @@"), Some((40, 1, 40, 3)));
        assert_eq!(
            hunk_header(b"@@ -0,0 +1,10 @@ fn a() {"),
            Some((0, 0, 1, 10))
        );
        assert_eq!(hunk_header(b"@@ -1,2 +3 @@ l1\r"), Some((1, 2, 3, 1)));
        assert_eq!(
            hunk_header(b"@@ -4294967295,0 +4294967295 @@"),
            Some((MAX_LINE, 0, MAX_LINE, 1))
        );
        for bad in [
            &b"@@ -1 +1"[..],
            b"@@ -1 +1 @@x",
            b"@@ -a +1 @@",
            b"@@ -1, +1 @@",
            b"@@ -+1 +1 @@",
            b"@@ -1 1 @@",
            b"@@ -99999999999999999999999 +1 @@",
            b"@@ -4294967296 +1 @@",
            b"@@ -1 +1,4294967296 @@",
            b"@@ -18446744073709551615,0 +1 @@",
        ] {
            assert_eq!(hunk_header(bad), None, "{}", String::from_utf8_lossy(bad));
        }
    }

    #[test]
    fn a_runs_numbering_follows_git_for_each_kind_of_change() {
        let one = |patch: &str| -> Vec<Hunk> {
            let text = format!("diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n{patch}");
            match parse_patch(text.as_bytes()).unwrap().remove(0).body {
                Body::Text(h) => h,
                Body::Binary => panic!("binary"),
            }
        };
        let h = |a, b, c, d| Hunk {
            old_start: a,
            old_len: b,
            new_start: c,
            new_len: d,
        };
        assert_eq!(one("@@ -0,0 +1,2 @@\n+a\n+b\n"), vec![h(0, 0, 1, 2)]);
        assert_eq!(one("@@ -3 +2,0 @@\n-a\n"), vec![h(3, 1, 2, 0)]);
        assert_eq!(
            one("@@ -5,3 +5,3 @@\n-a\n+A\n b\n-c\n+C\n"),
            vec![h(5, 1, 5, 1), h(7, 1, 7, 1)]
        );
        assert_eq!(one("@@ -5,2 +5,3 @@\n x\n+y\n z\n"), vec![h(5, 0, 6, 1)]);
        assert_eq!(one("@@ -5,3 +5,2 @@\n x\n-y\n z\n"), vec![h(6, 1, 5, 0)]);
    }
}
