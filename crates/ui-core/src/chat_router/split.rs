//! Splitting a document into registry pieces (#1136): by heading, never inside a code fence, and
//! cutting an oversized section into parts so no single piece can eat the chat's budget.

use super::estimate_tokens;
use super::registry::PieceSpec;

/// A short, id-safe slug of a heading.
fn slug(title: &str) -> String {
    let mut out = String::new();
    let mut last_dash = true;
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 40 {
            break;
        }
    }
    out.trim_matches('-').to_string()
}

/// One section before it is cut into parts: its level-2 index, sub index, titles and text.
struct Section {
    h2: usize,
    sub: usize,
    h2_title: String,
    title: String,
    text: String,
}

/// Cut `text` into pieces at `##` and `###` headings. Ids look like `<prefix>:<h2>.<sub>-<slug>`;
/// the group of a piece is its `##` section (`<prefix>:<h2>`). Text before the first `##` is the
/// section `0.0`. A section over `max_piece_tokens` is cut at line boundaries into `-pN` parts.
/// Concatenating every piece body gives back the document, byte for byte.
pub fn split_markdown(
    prefix: &str,
    doc_label: &str,
    text: &str,
    max_piece_tokens: u64,
) -> Vec<PieceSpec> {
    let mut sections: Vec<Section> = Vec::new();
    let mut in_fence = false;
    let mut h2 = 0usize;
    let mut sub = 0usize;
    let mut h2_title = String::from("Overview");
    let mut cur = Section {
        h2: 0,
        sub: 0,
        h2_title: h2_title.clone(),
        title: "Overview".to_string(),
        text: String::new(),
    };
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_fence = !in_fence;
        }
        let heading = if in_fence {
            None
        } else if let Some(rest) = line.strip_prefix("## ") {
            Some((2, rest.trim().to_string()))
        } else {
            line.strip_prefix("### ")
                .map(|rest| (3, rest.trim().to_string()))
        };
        if let Some((level, title)) = heading {
            if !cur.text.is_empty() {
                sections.push(cur);
            }
            if level == 2 {
                h2 += 1;
                sub = 0;
                h2_title = title.clone();
            } else {
                sub += 1;
            }
            cur = Section {
                h2,
                sub,
                h2_title: h2_title.clone(),
                title,
                text: String::new(),
            };
        }
        cur.text.push_str(line);
    }
    if !cur.text.is_empty() {
        sections.push(cur);
    }

    let max_bytes = usize::try_from(max_piece_tokens.saturating_mul(4)).unwrap_or(usize::MAX);
    let mut out = Vec::new();
    for s in sections {
        let base = format!("{prefix}:{}.{}-{}", s.h2, s.sub, slug(&s.title));
        let group_id = format!("{prefix}:{}", s.h2);
        let describe = |part: Option<usize>| {
            let mut d = if s.sub == 0 || s.title == s.h2_title {
                format!("{doc_label} > {}", s.title)
            } else {
                format!("{doc_label} > {} > {}", s.h2_title, s.title)
            };
            if let Some(n) = part {
                d.push_str(&format!(" (part {n})"));
            }
            d
        };
        if estimate_tokens(&s.text) <= max_piece_tokens {
            out.push(
                PieceSpec::new(&base, &describe(None), &s.text)
                    .in_group(&group_id, &format!("{doc_label} > {}", s.h2_title)),
            );
            continue;
        }
        let mut part = 1usize;
        let mut chunk = String::new();
        let flush = |chunk: &mut String, part: &mut usize, out: &mut Vec<PieceSpec>| {
            if chunk.is_empty() {
                return;
            }
            let id = format!("{base}-p{part}");
            out.push(
                PieceSpec::new(&id, &describe(Some(*part)), chunk)
                    .in_group(&group_id, &format!("{doc_label} > {}", s.h2_title)),
            );
            chunk.clear();
            *part += 1;
        };
        for line in s.text.split_inclusive('\n') {
            if !chunk.is_empty() && chunk.len() + line.len() > max_bytes {
                flush(&mut chunk, &mut part, &mut out);
            }
            chunk.push_str(line);
            // A single line longer than the cap is cut on a char boundary.
            while chunk.len() > max_bytes {
                let mut cut = max_bytes;
                while !chunk.is_char_boundary(cut) {
                    cut -= 1;
                }
                let rest = chunk.split_off(cut);
                flush(&mut chunk, &mut part, &mut out);
                chunk = rest;
            }
        }
        flush(&mut chunk, &mut part, &mut out);
    }
    out
}

/// Cut plain text (no headings) into pieces of at most `max_piece_tokens`, at line boundaries.
/// Ids are `<prefix>:<n>`; the description is `<label> (part n)` plus the chunk's first line.
pub fn split_lines(prefix: &str, label: &str, text: &str, max_piece_tokens: u64) -> Vec<PieceSpec> {
    let max_bytes = usize::try_from(max_piece_tokens.saturating_mul(4)).unwrap_or(usize::MAX);
    let mut out = Vec::new();
    let mut chunk = String::new();
    let mut n = 1usize;
    let mut push = |chunk: &mut String, n: &mut usize| {
        if chunk.trim().is_empty() {
            chunk.clear();
            return;
        }
        let first: String = chunk
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(70)
            .collect();
        out.push(PieceSpec::new(
            &format!("{prefix}:{n}"),
            &format!("{label} (part {n}): {first}"),
            chunk,
        ));
        chunk.clear();
        *n += 1;
    };
    for line in text.split_inclusive('\n') {
        if !chunk.is_empty() && chunk.len() + line.len() > max_bytes {
            push(&mut chunk, &mut n);
        }
        chunk.push_str(line);
    }
    push(&mut chunk, &mut n);
    out
}
