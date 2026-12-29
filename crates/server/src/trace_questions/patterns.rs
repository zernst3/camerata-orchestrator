//! Whether a pattern says how the whole of a good value looks. `/^a|b$/` holds one end for each half,
//! `/m` takes one good line of many, and dots beside slashes let `../` through.

/// What stands between the brackets of a class, from behind `[`: its length with the closing bracket,
/// whether it takes too much, and whether it takes a dot or a slash.
fn class(text: &str) -> Option<(usize, bool, bool, bool)> {
    let (mut wide, mut dot, mut slash) = (text.starts_with('^'), false, false);
    let all: Vec<(usize, char)> = text.char_indices().collect();
    let mut n = 0;
    while let Some((at, c)) = all.get(n).copied() {
        let next = |more: usize| all.get(n + more).map(|(_, c)| *c);
        match c {
            ']' if n > 0 => return Some((at + 1, wide, dot, slash)),
            '\\' => {
                let own = next(1)?;
                wide |= matches!(own, 'S' | 'W' | 'D' | 'p' | 'P');
                dot |= own == '.';
                slash |= matches!(own, '/' | '\\');
                n += 1;
            }
            '.' => dot = true,
            '/' => slash = true,
            // `a-z` and not ` -~`
            '-' if n > 0 && next(1).is_some_and(|c| c != ']') => {
                let from = all[n - 1].1;
                let to = next(1)?;
                let is_escaped = n > 1 && all[n - 2].1 == '\\';
                let same = |is: fn(&char) -> bool| is(&from) && is(&to);
                wide |= !is_escaped
                    && !same(char::is_ascii_lowercase)
                    && !same(char::is_ascii_uppercase)
                    && !same(char::is_ascii_digit);
            }
            _ => {}
        }
        n += 1;
    }
    None
}

/// Whether the pattern in `text` holds the whole of a value. `is_whole` says that the call around it
/// does so by itself.
pub(super) fn is_tight(text: &str, is_whole: bool) -> bool {
    // In a text every backslash is written twice.
    let text = text.replace("\\\\", "\\");
    let quotes = ['/', '"', '\'', '`'];
    let start = match text.find('^') {
        Some(at) if text[..at].ends_with(quotes) => at + 1,
        _ if is_whole => match text.find(quotes) {
            Some(at) => at + 1,
            None => return false,
        },
        _ => return false,
    };
    let sign = text[..start].trim_end_matches('^').chars().next_back();
    let Some(sign) = sign else { return false };
    let body = &text[start..];
    let (mut depth, mut dot, mut slash, mut either) = (0i32, false, false, false);
    let mut group_dot = false;
    let mut at = 0;
    let mut is_closed = false;
    while let Some(c) = body[at..].chars().next() {
        let rest = &body[at + c.len_utf8()..];
        if c == sign {
            if !(is_closed || is_whole) || !has_no_loose_sign(rest, sign) {
                return false;
            }
            return !(slash && dot || slash && group_dot && either);
        }
        is_closed = false;
        at += c.len_utf8();
        match c {
            '\\' => {
                let Some(own) = rest.chars().next() else {
                    return false;
                };
                if matches!(own, 'S' | 'W' | 'D' | 'p' | 'P') {
                    return false;
                }
                slash |= matches!(own, '/' | '\\');
                group_dot |= own == '.' && depth > 0;
                is_closed = matches!(own, 'z' | 'Z') && depth == 0;
                at += own.len_utf8();
            }
            '[' => {
                let Some((len, wide, own_dot, own_slash)) = class(rest) else {
                    return false;
                };
                if wide {
                    return false;
                }
                dot |= own_dot;
                slash |= own_slash;
                at += len;
            }
            '.' => return false,
            '/' => slash = true,
            '(' => depth += 1,
            ')' => depth -= 1,
            '|' if depth <= 0 && !is_whole => return false,
            '|' => either = true,
            '$' if rest.starts_with('{') => return false,
            '$' => is_closed = depth == 0,
            _ => {}
        }
    }
    false
}

/// Whether what follows a pattern doesn't let it look at one line of many.
fn has_no_loose_sign(after: &str, sign: char) -> bool {
    let own = |text: &str| -> String {
        let all = text.chars();
        all.take_while(char::is_ascii_alphabetic).collect()
    };
    if sign == '/' {
        return !own(after).contains('m');
    }
    // `new RegExp('^a$', 'm')`, `re.compile('^a$', re.M)`
    let next = after.trim_start().strip_prefix(',').unwrap_or_default();
    let next = next.trim_start();
    let quoted = next.strip_prefix(['"', '\'', '`']);
    !quoted.is_some_and(|text| own(text).len() < 7 && own(text).contains('m'))
        && !next.contains("re.M")
        && !next.contains("MULTILINE")
}

#[cfg(test)]
mod tests {
    use super::is_tight;

    #[test]
    fn a_pattern_holds_the_whole_of_a_value() {
        for look in [
            "/^[a-z]+$/",
            "/^[a-z]+$/i",
            r"/^[\w-]+\.pdf$/",
            "/^(a|b)$/",
            r"/^[\w-]+(?:\/[\w-]+)*$/",
            r#"re.match(r"^\d+$", path)"#,
            r#""^\\w+$""#,
            "'^[0-9]+$'",
            r"/^uploads\/[a-f0-9]{32}\.pdf$/",
        ] {
            assert!(is_tight(look, false), "{look}");
        }
        for look in [
            "/^a|b$/",
            "/(^a|b$)/",
            "/^a$|^b$/",
            "/^[a-z]+$/m",
            "/^[a-z]+$/gim",
            "new RegExp('^[a-z]+$', 'm')",
            r#"re.compile(r"^[a-z]+$", re.MULTILINE)"#,
            r"/^[\w.\/-]+$/",
            r"/^(?:\w|\.|\/)+$/",
            "/^[ -~]+$/",
            r"/^[\s\S]+$/",
            r"/^\S+$/",
            "/^.{1,20}$/",
            "/^[^;]+$/",
            "/^[a-z]+/",
            "/[a-z]+$/",
            "'.'",
            "`^${look}$`",
        ] {
            assert!(!is_tight(look, false), "{look}");
        }
        assert!(is_tight(r#"re.fullmatch(r"a|b", path)"#, true));
        assert!(!is_tight(r#"re.fullmatch(r".*", path)"#, true));
    }
}
