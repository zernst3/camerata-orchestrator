//! Client-facing fix text preparation: the ONE place a rule's authored `remediation` (and a
//! model-written `fix_specific`) is made presentable before any artifact renders it.
//!
//! Authored remediation lives in TOML multi-line strings, so it carries the source file's hard
//! line wraps (a newline every ~90 columns, mid-sentence) and inline-code spans in backticks.
//! Rendered as-is, the PDF card broke lines mid-sentence and printed the backticks literally.
//!
//! The contract:
//! - [`prepare`] joins every single newline into one space and keeps a blank line as a
//!   paragraph break (normalised to exactly `"\n\n"`). Code-span backticks survive.
//! - [`segments`] is the ONE parser of code spans. The PDF template never parses backticks: Rust
//!   sends it the text and code runs, so the PDF and the plain-text artifacts cannot disagree.
//! - [`plain`] is [`segments`] joined with the span delimiters dropped, for the plain-text
//!   artifacts (xlsx cells, CSV, json/inspection.json) where delimiters would read as stray
//!   punctuation.

/// Join hard line wraps into spaces, keep blank-line paragraph breaks, trim the ends.
pub(crate) fn prepare(text: &str) -> String {
    let normalised = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut paragraphs: Vec<String> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for line in normalised.split('\n') {
        let line = line.trim();
        if line.is_empty() {
            if !current.is_empty() {
                paragraphs.push(current.join(" "));
                current.clear();
            }
        } else {
            current.push(line);
        }
    }
    if !current.is_empty() {
        paragraphs.push(current.join(" "));
    }
    paragraphs.join("\n\n")
}

/// One piece of fix text: prose, or code (a span set in mono by the PDF).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seg {
    /// Prose.
    Text(String),
    /// Code, set in mono; its own backticks, if any, are part of the text.
    Code(String),
}

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

/// True when a template body reads as code: it starts and ends with a non-space and holds a
/// space or a code separator. One plain word ("the`foo` call") does not.
fn looks_like_code(body: &str) -> bool {
    let (Some(first), Some(last)) = (body.chars().next(), body.chars().next_back()) else {
        return false;
    };
    !first.is_whitespace()
        && !last.is_whitespace()
        && body
            .chars()
            .any(|c| c.is_whitespace() || "()[]{}<>=;,$+*/\\\"'|&%:.-".contains(c))
}

/// A byte after a backtick that says the backtick CLOSES something (prose such as
/// "(`A`) and", "`A`=`b`", "`GET`/`POST`", "`db`.`t`", "`KEY`, the"): whitespace or closing
/// punctuation. A backtick followed by one of these is never a template opener.
fn closes_something(b: u8) -> bool {
    b.is_ascii_whitespace() || b")]}=/.,;:'\"`!?>|&".contains(&b)
}

/// True when run `j` opens a tagged template NESTED inside an outer single-backtick span. It needs
/// a real tag: the backtick is glued to an identifier on its left, is not followed by closing
/// punctuation, `=`, `/`, `.`, `,`, `;`, `:` or whitespace, the next run is a single backtick,
/// the text between them reads as code, and that closing backtick is not glued to a word. When it
/// is still ambiguous the plain CommonMark reading (separate spans) wins, which keeps every
/// backtick as the delimiter of a span the reader sees as code.
fn opens_nested_template(text: &str, runs: &[(usize, usize)], j: usize) -> bool {
    let (start, len) = runs[j];
    let Some(&(next, next_len)) = runs.get(j + 1) else {
        return false;
    };
    let bytes = text.as_bytes();
    len == 1
        && next_len == 1
        && start > 0
        && is_ident(bytes[start - 1])
        && bytes.get(start + 1).is_some_and(|b| !closes_something(*b))
        && bytes.get(next + 1).is_none_or(|b| !is_ident(*b))
        && looks_like_code(&text[start + 1..next])
}

/// The wrapped-template-at-the-end shape: a single backtick opens run `k`, a single backtick (the
/// template or inner span) is run `k + 1`, and ONE run of two (the inner closer and the wrapper's
/// closer fused) is run `k + 2`, with no other run of two anywhere (so it cannot be a double
/// delimiter) and no word glued to its end. Returns the fused run's index. The code is then
/// everything between the opener and the first backtick of the fused run:
/// `` `echo `date`` ``, `` `const q = sql`select 1`` ``.
fn fused_closer(text: &str, runs: &[(usize, usize)], k: usize) -> Option<usize> {
    let (start, n) = runs[k];
    let (single, fused) = (runs.get(k + 1)?, runs.get(k + 2)?);
    if n != 1 || single.1 != 1 || fused.1 != 2 {
        return None;
    }
    if runs.iter().filter(|r| r.1 == 2).count() != 1 {
        return None;
    }
    if text
        .as_bytes()
        .get(fused.0 + 2)
        .is_some_and(|b| is_ident(*b))
    {
        return None;
    }
    looks_like_code(&text[start + 1..fused.0 + 1]).then_some(k + 2)
}

/// The run that closes the span opened at run `k`: the next run of the same length, skipping a
/// balanced tagged-template pair when the span is a single backtick (so a template the model
/// wrapped in single backticks, `` `const r = await sql`select 1`;` ``, is ONE span).
fn closer_of(text: &str, runs: &[(usize, usize)], k: usize) -> Option<usize> {
    let n = runs[k].1;
    let mut j = k + 1;
    while j < runs.len() {
        if runs[j].1 == n {
            if n == 1 && opens_nested_template(text, runs, j) {
                j += 2;
                continue;
            }
            return Some(j);
        }
        j += 1;
    }
    None
}

/// Split prepared text into prose and code segments. The rule, and the only place it lives:
/// - A code span opened by a run of N backticks closes at the next run of exactly N. One leading
///   and one trailing space are stripped when both are present and the body is not all spaces.
///   The delimiters are not part of the code.
/// - A run with no matching closer is literal prose, and the scan goes on after it.
/// - A run of three or more backticks (a fence) is never a span: it prints literally, and a
///   longer run inside a span is body text.
/// - A single-backtick span may hold balanced tagged templates: `` `const r = await sql`select 1`;` ``
///   is ONE code run that keeps both template backticks.
/// - A single backtick that directly follows an identifier character (a tagged template such as
///   sql`select 1`) is part of the code itself when its body looks like code (see
///   [`looks_like_code`], which counts whitespace and the separators `()[]{}<>=;,$+*/\"'|&%:.-`):
///   the code is the attached identifier, the opening backtick, the body and the closing
///   backtick, all kept. A one-word body such as t`Hello` keeps the CommonMark reading, a span.
///   An ordinary prose span opens after a space or punctuation, and a word glued to a one-word
///   span ("the`foo` call") is not a template, so both read as they did before.
///
/// A backtick inside code is never dropped.
pub(crate) fn segments(text: &str) -> Vec<Seg> {
    let bytes = text.as_bytes();
    // Maximal backtick runs as (start, len).
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let st = i;
            while i < bytes.len() && bytes[i] == b'`' {
                i += 1;
            }
            if i - st <= 2 {
                runs.push((st, i - st));
            }
        } else {
            i += 1;
        }
    }
    let mut out: Vec<Seg> = Vec::new();
    let mut pos = 0usize;
    let mut k = 0usize;
    while k < runs.len() {
        let (start, n) = runs[k];
        let Some(j0) = (k + 1..runs.len()).find(|&j| runs[j].1 == n) else {
            k += 1;
            continue;
        };
        let prefix = &text[pos..start];
        if let Some(f) = fused_closer(text, &runs, k)
            .filter(|_| !(prefix.as_bytes().last().is_some_and(|b| is_ident(*b))))
        {
            // The fused run closes the inner backtick and the wrapper at once.
            if !prefix.is_empty() {
                out.push(Seg::Text(prefix.to_string()));
            }
            out.push(Seg::Code(text[start + 1..runs[f].0 + 1].to_string()));
            pos = runs[f].0 + 2;
            k = f + 1;
            continue;
        }
        let tagged = n == 1
            && prefix.as_bytes().last().is_some_and(|b| is_ident(*b))
            && looks_like_code(&text[start + n..runs[j0].0]);
        // A tagged template closes at the next backtick. Any other span may hold balanced tagged
        // templates; with no closer after them the run is literal (every backtick prints).
        let j = if tagged {
            j0
        } else {
            let Some(j) = closer_of(text, &runs, k) else {
                k += 1;
                continue;
            };
            j
        };
        let (cstart, _) = runs[j];
        let cend = cstart + n;
        if tagged {
            // Back up over the attached identifier (letters, digits, `_`, `$`, inner dots).
            let pb = prefix.as_bytes();
            let mut s = pb.len();
            while s > 0 && (is_ident(pb[s - 1]) || pb[s - 1] == b'.') {
                s -= 1;
            }
            while s < pb.len() && !is_ident(pb[s]) {
                s += 1;
            }
            if s > 0 {
                out.push(Seg::Text(prefix[..s].to_string()));
            }
            out.push(Seg::Code(format!("{}{}", &prefix[s..], &text[start..cend])));
        } else {
            if !prefix.is_empty() {
                out.push(Seg::Text(prefix.to_string()));
            }
            let body = &text[start + n..cstart];
            let stripped = if body.len() >= 2
                && body.starts_with(' ')
                && body.ends_with(' ')
                && !body.bytes().all(|b| b == b' ')
            {
                &body[1..body.len() - 1]
            } else {
                body
            };
            out.push(Seg::Code(stripped.to_string()));
        }
        pos = cend;
        k = j + 1;
    }
    if pos < text.len() {
        out.push(Seg::Text(text[pos..].to_string()));
    }
    out
}

/// [`prepare`], then drop the backtick delimiters around each code span (see [`segments`]); the
/// backticks that belong to the code, and unmatched runs, stay.
pub(crate) fn plain(text: &str) -> String {
    join_plain(&segments(&prepare(text)))
}

/// The text of `segs` with the span delimiters already dropped, as one string.
pub(crate) fn join_plain(segs: &[Seg]) -> String {
    segs.iter()
        .map(|s| match s {
            Seg::Text(t) | Seg::Code(t) => t.as_str(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hard_wrapped_remediation_becomes_one_paragraph() {
        let src = "Rotate the key immediately: treat it as\ncompromised, since it has shipped.\nRemove it from `.env`\nand `VITE_`,\nREACT_APP_.";
        assert_eq!(
            prepare(src),
            "Rotate the key immediately: treat it as compromised, since it has shipped. Remove it from `.env` and `VITE_`, REACT_APP_."
        );
    }

    #[test]
    fn a_blank_line_still_splits_paragraphs() {
        assert_eq!(
            prepare("one\nwrapped\n\ntwo\n\n\n\nthree"),
            "one wrapped\n\ntwo\n\nthree"
        );
        // Blank lines made of spaces and CRLF endings behave the same.
        assert_eq!(prepare("a\r\nb\r\n  \r\nc"), "a b\n\nc");
    }

    #[test]
    fn leading_and_trailing_whitespace_is_trimmed() {
        assert_eq!(prepare("\n\n  hello\nworld  \n\n"), "hello world");
        assert_eq!(prepare(""), "");
        assert_eq!(prepare("  \n \n"), "");
    }

    #[test]
    fn plain_text_strips_the_backticks_of_each_span_and_nothing_else() {
        assert_eq!(
            plain("Edit `apps/web/.env.production`\nand `VITE_`."),
            "Edit apps/web/.env.production and VITE_."
        );
    }

    #[test]
    fn plain_text_keeps_backticks_that_are_not_a_span() {
        // Unclosed, empty and triple runs are not spans: they print literally.
        assert_eq!(plain("a ` b"), "a ` b");
        assert_eq!(plain("a `` b"), "a `` b");
        assert_eq!(plain("add ```rust fence"), "add ```rust fence");
    }

    #[test]
    fn plain_text_has_no_backticks_for_the_service_role_remediation_shape() {
        let src = "Remove it from\n`apps/web/.env.production` and any client-bundle-prefixed environment variable (`NEXT_PUBLIC_`, `VITE_`,\n`REACT_APP_`, `EXPO_PUBLIC_`), and move it.";
        let out = plain(src);
        assert!(!out.contains('`'), "{out}");
        assert!(!out.contains('\n'), "{out}");
    }

    #[test]
    fn a_tagged_template_is_one_code_segment_with_its_backticks() {
        let segs = segments("Run const rows = await sql`select id limit 30`; then set `x` to 1.");
        assert_eq!(
            segs,
            vec![
                Seg::Text("Run const rows = await ".to_string()),
                Seg::Code("sql`select id limit 30`".to_string()),
                Seg::Text("; then set ".to_string()),
                Seg::Code("x".to_string()),
                Seg::Text(" to 1.".to_string()),
            ]
        );
    }

    #[test]
    fn a_longer_run_wraps_code_that_holds_backticks() {
        assert_eq!(
            segments("Use `` echo `date` `` now"),
            vec![
                Seg::Text("Use ".to_string()),
                Seg::Code("echo `date`".to_string()),
                Seg::Text(" now".to_string()),
            ]
        );
    }
}
