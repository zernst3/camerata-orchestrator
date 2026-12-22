//! How a language puts a value into a text (#1741): an f-string, `.format(..)`, `%` and a sum in
//! Python, `#{..}`, `%` and `format(..)` in Ruby, `String.format(..)` and a sum in Java.
//!
//! Not read, and so silent: a list that is joined (`"".join([..])`, `[..].join('')`), `.concat(..)`,
//! `<<`, `string.Template`, a text inside another call (`text(f"..")`), a text that was put
//! together on another line and a call that goes over several lines. In Go and C# a method starts
//! with a capital letter (`db.Query(..)`), and this check knows no such call, so it reads neither
//! `fmt.Sprintf(..)` nor `$"{..}"`.

use super::receiver::{at_top_level, without_outer_brackets, VALUE};
use super::{extract_call_inner, split_top_level_args, split_top_level_plus};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Language {
    Python,
    Ruby,
    Java,
    /// Template texts and sums only, read by `classify_expr`.
    Other,
}

impl Language {
    pub(super) fn of(path: &str) -> Self {
        match path.rsplit('.').next() {
            Some("py") => Self::Python,
            Some("rb") => Self::Ruby,
            Some("java") => Self::Java,
            _ => Self::Other,
        }
    }
}

const SUM: &str = "string concatenation (`+`)";

/// A text and what is put into it.
#[derive(Debug, Default)]
pub(super) struct Text {
    /// The fixed parts, with [`VALUE`] for each value.
    pub(super) fixed: String,
    /// The expressions that are put in. One that is formatted as a number is left out, because
    /// the language refuses a text there.
    pub(super) values: Vec<String>,
    /// How they are put in, for the message.
    pub(super) how: &'static str,
    /// At least one part is written out (`first + second` has none).
    pub(super) written: bool,
}

/// Reads an expression as a text. `None` when it is something else, such as a name or a call.
pub(super) fn read(expr: &str, language: Language) -> Option<Text> {
    let segments = split_top_level_plus(expr);
    let mut text = Text {
        how: SUM,
        ..Text::default()
    };
    for segment in &segments {
        if let Some(part) = term(segment, language) {
            text.fixed.push_str(&part.fixed);
            text.values.extend(part.values);
            text.written = true;
            if text.how == SUM && !part.how.is_empty() {
                text.how = part.how;
            }
        } else {
            text.fixed.push(VALUE);
            text.values.push(segment.clone());
        }
    }
    (text.written || segments.len() > 1).then_some(text)
}

/// One part of a sum.
fn term(e: &str, language: Language) -> Option<Text> {
    let e = e.trim();
    if let Some(inner) = without_outer_brackets(e) {
        return term(inner, language);
    }
    if let Some(text) = literals(e, language) {
        return Some(text);
    }
    match language {
        Language::Python => percent_operator(e, language)
            .or_else(|| method_on_text(e, ".format(", language).map(|(t, a)| braces(&t, &a))),
        Language::Ruby => {
            percent_operator(e, language).or_else(|| format_call(e, &["format", "sprintf"]))
        }
        Language::Java => format_call(e, &["String.format"]).or_else(|| {
            method_on_text(e, ".formatted(", language)
                .map(|(t, a)| percent(&t, &a, "`.formatted(..)`"))
        }),
        Language::Other => None,
    }
}

/// `"text" % value`
fn percent_operator(e: &str, language: Language) -> Option<Text> {
    let mut at = None;
    at_top_level(e, |idx, ch| {
        if ch == '%' {
            at = Some(idx);
        }
        at.is_none()
    });
    let at = at?;
    let text = plain(&e[..at], language)?;
    let right = e[at + 1..].trim();
    let bracketed = [('(', ')'), ('[', ']'), ('{', '}')]
        .into_iter()
        .find_map(|(open, close)| right.strip_prefix(open)?.strip_suffix(close));
    let args = match bracketed {
        Some(inner) => split_top_level_args(inner)
            .into_iter()
            .filter(|arg| !arg.is_empty())
            .map(|arg| after_key(&arg).to_string())
            .collect(),
        None => vec![right.to_string()],
    };
    Some(percent(&text, &args, "the `%` operator"))
}

/// The value of an entry: `x` for `"id": x`, `id: x` and `"id" => x`.
fn after_key(entry: &str) -> &str {
    let mut from = 0;
    at_top_level(entry, |idx, ch| {
        if ch == ':' && !entry[idx..].starts_with("::") && idx > 0 {
            from = idx + 1;
        } else if entry[idx..].starts_with("=>") {
            from = idx + 2;
        }
        from == 0
    });
    entry[from..].trim()
}

/// The text and the arguments of `"text".method(args)`.
fn method_on_text(e: &str, method: &str, language: Language) -> Option<(String, Vec<String>)> {
    let mut at = None;
    at_top_level(e, |idx, _| {
        if e[idx..].starts_with(method) {
            at = Some(idx);
        }
        at.is_none()
    });
    let at = at?;
    let (inner, close) = extract_call_inner(e, at + method.len() - 1)?;
    let text = plain(&e[..at], language)?;
    (close + 1 == e.len()).then(|| (text, split_top_level_args(&inner)))
}

/// `format("text", value)`
fn format_call(e: &str, names: &[&str]) -> Option<Text> {
    let open = e.find('(')?;
    if !names.contains(&e[..open].trim_start_matches("Kernel.").trim()) {
        return None;
    }
    let (inner, close) = extract_call_inner(e, open)?;
    let args = split_top_level_args(&inner);
    let (first, rest) = args.split_first()?;
    let text = plain(first, Language::Java)?;
    (close + 1 == e.len()).then(|| percent(&text, rest, "`format(..)`"))
}

/// A text with nothing put in yet.
fn plain(e: &str, language: Language) -> Option<String> {
    let e = e.trim();
    let e = without_outer_brackets(e).unwrap_or(e);
    let text = literals(e, language)?;
    text.values.is_empty().then_some(text.fixed)
}

/// Reads `%s`, `%d`, `%(name)s`, `%{name}` and `%1$s`.
fn percent(text: &str, args: &[String], how: &'static str) -> Text {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Text {
        how,
        written: true,
        ..Text::default()
    };
    let mut positional = true;
    let mut numbers = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '%' {
            out.fixed.push(chars[i]);
            i += 1;
            continue;
        }
        i += 1;
        if chars.get(i) == Some(&'%') {
            out.fixed.push('%');
            i += 1;
            continue;
        }
        let mut kind = None;
        while let Some(&c) = chars.get(i) {
            i += 1;
            match c {
                '(' | '{' | '<' => {
                    positional = false;
                    let close = match c {
                        '(' => ')',
                        '{' => '}',
                        _ => '>',
                    };
                    while chars.get(i).is_some_and(|c| *c != close) {
                        i += 1;
                    }
                    i += 1;
                    if c == '{' {
                        kind = Some('s');
                        break;
                    }
                }
                '$' | '*' => positional = false,
                '-' | '+' | ' ' | '#' | '.' | ',' => {}
                c if c.is_ascii_digit() => {}
                c => {
                    kind = Some(c);
                    break;
                }
            }
        }
        out.fixed.push(VALUE);
        numbers.push(kind.is_some_and(|c| "diuoxXeEfFgG".contains(c)));
    }
    let one_each = positional && numbers.len() == args.len();
    for (i, arg) in args.iter().enumerate() {
        let number = if one_each {
            numbers[i]
        } else {
            numbers.iter().all(|n| *n)
        };
        if !number {
            out.values.push(arg.clone());
        }
    }
    out
}

/// Reads `{}`, `{0}` and `{name}` of `.format(..)`.
fn braces(text: &str, args: &[String]) -> Text {
    let mut out = Text {
        how: "`.format(..)`",
        written: true,
        ..Text::default()
    };
    let mut next = 0;
    for piece in fields(text) {
        let field = match piece {
            Piece::Fixed(fixed) => {
                out.fixed.push_str(&fixed);
                continue;
            }
            Piece::Field(field) => field,
        };
        out.fixed.push(VALUE);
        let (name, spec) = name_and_format(&field);
        if is_number_format(spec) {
            next += usize::from(name.is_empty());
            continue;
        }
        let name = name.split(['.', '[']).next().unwrap_or_default();
        let arg = if name.is_empty() {
            next += 1;
            args.get(next - 1)
        } else if let Ok(index) = name.parse::<usize>() {
            args.get(index)
        } else {
            args.iter().find(|arg| {
                arg.strip_prefix(name)
                    .is_some_and(|rest| rest.trim_start().starts_with('='))
            })
        };
        match arg {
            Some(arg) if !name.is_empty() && name.parse::<usize>().is_err() => {
                out.values
                    .push(arg[name.len()..].trim_start()[1..].trim().to_string());
            }
            Some(arg) if !arg.starts_with('*') => out.values.push(arg.clone()),
            // `*values` and `**values`
            _ => out.values.extend(args.iter().cloned()),
        }
    }
    out
}

enum Piece {
    Fixed(String),
    Field(String),
}

/// Cuts `a{b}c` into its pieces. `{{` and `}}` are brackets of the text.
fn fields(text: &str) -> Vec<Piece> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut fixed = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        if matches!(c, '{' | '}') && chars.get(i) == Some(&c) {
            fixed.push(c);
            i += 1;
        } else if c == '{' {
            let start = i;
            let mut depth = 1;
            while i < chars.len() && depth > 0 {
                depth += i32::from(chars[i] == '{') - i32::from(chars[i] == '}');
                i += 1;
            }
            out.push(Piece::Fixed(std::mem::take(&mut fixed)));
            let end = if depth == 0 { i - 1 } else { i };
            out.push(Piece::Field(chars[start..end].iter().collect()));
        } else {
            fixed.push(c);
        }
    }
    out.push(Piece::Fixed(fixed));
    out
}

/// `price:.2f` as `price` and `.2f`, `name!r` as `name` and nothing.
fn name_and_format(field: &str) -> (&str, &str) {
    let mut cut = None;
    at_top_level(field, |idx, ch| {
        if ch == ':' || (ch == '!' && !field[idx..].starts_with("!=")) {
            cut = Some(idx);
        }
        cut.is_none()
    });
    let Some(cut) = cut else {
        return (field.trim(), "");
    };
    let format = field[cut..]
        .split_once(':')
        .map_or("", |(_, format)| format);
    (field[..cut].trim(), format)
}

/// Python refuses a text for such a format.
fn is_number_format(format: &str) -> bool {
    !format.contains('{') && format.ends_with(|c| "dfFeEgGn%".contains(c))
}

/// One text, or several that stand side by side (`"a" f"b"`), and nothing else.
fn literals(e: &str, language: Language) -> Option<Text> {
    let mut out = Text {
        written: true,
        ..Text::default()
    };
    let mut rest = e.trim();
    if rest.is_empty() {
        return None;
    }
    while !rest.is_empty() {
        let letters = rest.chars().take_while(char::is_ascii_alphabetic).count();
        let prefix = rest[..letters].to_ascii_lowercase();
        let known = letters <= 2 && prefix.chars().all(|c| "rbfu".contains(c));
        if letters > 0 && !(language == Language::Python && known) {
            return None;
        }
        let quoted = &rest[letters..];
        let quote = quoted.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let puts_in = match language {
            Language::Python => prefix.contains('f'),
            Language::Ruby => quote == '"',
            _ => false,
        };
        let triple = quote.to_string().repeat(3);
        let mark = if language != Language::Ruby && quoted.starts_with(&triple) {
            triple
        } else {
            quote.to_string()
        };
        let body = &quoted[mark.len()..];
        let end = end_of_text(body, &mark, puts_in)?;
        put_in(&mut out, &body[..end], puts_in, language);
        rest = body[end + mark.len()..].trim_start();
    }
    Some(out)
}

/// Where the text ends. A quote inside a value (`f"{a["b"]}"`) does not end it.
fn end_of_text(body: &str, mark: &str, puts_in: bool) -> Option<usize> {
    let mut depth = 0i32;
    let mut escaped = false;
    for (idx, ch) in body.char_indices() {
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if depth == 0 && body[idx..].starts_with(mark) {
            return Some(idx);
        } else if puts_in && ch == '{' {
            depth += 1;
        } else if puts_in && ch == '}' {
            depth = (depth - 1).max(0);
        }
    }
    None
}

fn put_in(out: &mut Text, body: &str, puts_in: bool, language: Language) {
    if !puts_in {
        out.fixed.push_str(body);
        return;
    }
    if language == Language::Ruby {
        let mut rest = body;
        while let Some(at) = rest.find("#{") {
            out.fixed.push_str(&rest[..at]);
            let inner = &rest[at + 2..];
            let mut depth = 1;
            let end = inner.char_indices().find_map(|(i, c)| {
                depth += i32::from(c == '{') - i32::from(c == '}');
                (depth == 0).then_some(i)
            });
            let end = end.unwrap_or(inner.len());
            out.fixed.push(VALUE);
            out.values.push(inner[..end].trim().to_string());
            out.how = "text interpolation (`#{..}`)";
            rest = inner.get(end + 1..).unwrap_or_default();
        }
        out.fixed.push_str(rest);
        return;
    }
    for piece in fields(body) {
        match piece {
            Piece::Fixed(fixed) => out.fixed.push_str(&fixed),
            Piece::Field(field) => {
                out.fixed.push(VALUE);
                out.how = "an f-string (`{..}`)";
                let (name, format) = name_and_format(&field);
                if !is_number_format(format) {
                    out.values.push(name.to_string());
                }
            }
        }
    }
}
