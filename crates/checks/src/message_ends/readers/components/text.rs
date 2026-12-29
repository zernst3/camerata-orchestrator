//! Code and markup as text: where a comment begins, where a quote and a bracket end.

/// The text as blanks, with every place where it was.
pub(super) fn blank(text: &str) -> String {
    let all = text.bytes();
    all.map(|b| if b == b'\n' { '\n' } else { ' ' }).collect()
}

/// Markup without its comments.
pub(super) fn without(text: &str, from: &str, to: &str) -> String {
    let mut found = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(start) = text[at..].find(from).map(|n| at + n) {
        let end = text[start..].find(to);
        let end = end.map_or(text.len(), |n| start + n + to.len());
        found += &text[at..start];
        found += &blank(&text[start..end]);
        at = end;
    }
    found += &text[at..];
    found
}

/// Code without comments, and whether every text and comment in it ended. `"image/*"` begins no
/// comment, and `https://` neither.
pub(super) fn without_comments(code: &str) -> (String, bool) {
    let mut found = String::with_capacity(code.len());
    let mut is_whole = true;
    let mut at = 0;
    // What stands before a `/` says whether it divides.
    let mut before = '(';
    let mut word = String::new();
    while let Some(c) = code[at..].chars().next() {
        let rest = &code[at..];
        let len = match c {
            '/' if rest.starts_with("//") => {
                let len = rest.find('\n').unwrap_or(rest.len());
                found += &blank(&rest[..len]);
                at += len;
                continue;
            }
            '/' if rest.starts_with("/*") => {
                let len = rest[2..].find("*/").map(|n| n + 4);
                is_whole &= len.is_some();
                let len = len.unwrap_or(rest.len());
                found += &blank(&rest[..len]);
                at += len;
                continue;
            }
            '/' => {
                let is_first = "(,=:[!&|?{};+->".contains(before);
                let after_word =
                    matches!(word.as_str(), "return" | "typeof" | "case" | "in" | "of");
                let len = Some(rest).filter(|_| is_first || after_word);
                len.and_then(pattern_len).unwrap_or(1)
            }
            '"' | '\'' | '`' => {
                let len = quote_len(rest);
                is_whole &= len.is_some();
                len.unwrap_or(rest.len())
            }
            c => c.len_utf8(),
        };
        found += &rest[..len];
        at += len;
        if c.is_alphanumeric() || c == '_' || c == '$' {
            if !(before.is_alphanumeric() || before == '_' || before == '$') {
                word.clear();
            }
            word.push(c);
        } else if !c.is_whitespace() {
            word.clear();
        }
        if !c.is_whitespace() {
            before = c;
        } else if !word.is_empty() {
            // The next letter begins another word.
            before = ' ';
        }
    }
    (found, is_whole)
}

/// How long a text in quotes is. One in `'` or `"` ends on its line.
fn quote_len(text: &str) -> Option<usize> {
    let quote = text.chars().next()?;
    let mut is_escaped = false;
    for (at, c) in text.char_indices().skip(1) {
        match c {
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            c if c == quote => return Some(at + 1),
            '\n' if quote != '`' => return None,
            _ => {}
        }
    }
    None
}

/// How long `/a["'/*]/g` is.
fn pattern_len(text: &str) -> Option<usize> {
    let (mut is_escaped, mut is_in_class) = (false, false);
    for (at, c) in text.char_indices().skip(1) {
        match c {
            '\n' => return None,
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            '[' => is_in_class = true,
            ']' => is_in_class = false,
            '/' if !is_in_class => return Some(at + 1),
            _ => {}
        }
    }
    None
}

/// The place behind the quote that begins here.
pub(super) fn after_quote(text: &str, at: usize) -> usize {
    let quote = text[at..].chars().next().unwrap_or('"');
    let rest = &text[at + 1..];
    rest.find(quote).map_or(text.len(), |n| at + n + 2)
}

pub(super) fn after_braces(text: &str, from: usize) -> usize {
    let mut depth = 0_i32;
    let mut at = from;
    while let Some(c) = text[at..].chars().next() {
        match c {
            '"' | '\'' | '`' => {
                at += quote_len(&text[at..]).unwrap_or(1);
                continue;
            }
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' => depth -= 1,
            _ => {}
        }
        at += c.len_utf8();
        if depth == 0 {
            return at;
        }
    }
    text.len()
}

/// The parts of a list, without what stands around it: `a, b: { c, d }` has two.
pub(super) fn parts(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let (mut from, mut at) = (0, 0);
    while let Some(c) = text[at..].chars().next() {
        match c {
            '{' | '(' | '[' => at = after_braces(text, at),
            '"' | '\'' | '`' => at += quote_len(&text[at..]).unwrap_or(1),
            '}' | ')' | ']' => break,
            ',' => {
                found.push(text[from..at].trim());
                at += 1;
                from = at;
            }
            c => at += c.len_utf8(),
        }
    }
    found.push(text[from..at].trim());
    found.retain(|part| !part.is_empty());
    found
}

/// Every place of a word, with the text after it.
pub(super) fn places_of<'a>(text: &'a str, word: &str) -> Vec<(usize, &'a str)> {
    let all = text.match_indices(word).filter(|(at, _)| {
        let before = text[..*at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        let ends = word.ends_with(':') || !after.is_some_and(is_in_a_name);
        ends && !before.is_some_and(|c| is_in_a_name(c) || word == "on:" && c == ':')
    });
    all.map(|(at, _)| (at, &text[at + word.len()..])).collect()
}

pub(super) fn is_in_a_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$')
}

/// The name at the start of a text.
pub(super) fn name_at(text: &str) -> &str {
    &text[..text.find(|c| !is_in_a_name(c)).unwrap_or(text.len())]
}

/// The text between quotes at the start, and what follows it.
pub(super) fn first_text(text: &str) -> Option<(&str, &str)> {
    let quote = text.chars().next();
    let quote = quote.filter(|c| matches!(c, '"' | '\'' | '`'))?;
    let (inside, rest) = text[1..].split_once(quote)?;
    (!inside.contains("${") && !inside.contains('\n')).then_some((inside, rest))
}

pub(super) fn texts_in(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    // The question itself may hold texts too.
    let mut rest = text.split_once('?').map_or(text, |(_, rest)| rest);
    while let Some(at) = rest.find(['"', '\'', '`']) {
        let Some((inside, after)) = first_text(&rest[at..]) else {
            break;
        };
        found.push(inside);
        rest = after;
    }
    found
}
