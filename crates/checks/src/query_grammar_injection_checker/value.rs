//! What a value in the text of a Python, Ruby or Java query is (#1741). Three answers, and no
//! attempt to follow a value through the code:
//!
//! - **fixed**: a literal, a number, or a name that is assigned once in this file, from a literal,
//!   and never changed. In Python also a list of nothing but `%s` or `?`.
//! - **from outside**: the value goes straight from a request, the command line or a parameter of a
//!   handler into the query. When the code does anything with it on the way, this is not the answer.
//! - **unclear**: everything else. A person looks at it. No name, no list and no `if` makes a
//!   value fixed.

use super::code_lines::{
    assignment, has_word, indent, is_name, is_name_part, is_one_word, split_once, statement,
    without_texts, Function,
};
use super::extract_call_inner;
use super::receiver::{at_top_level, without_outer_brackets};
use super::text_forms::{self, Language};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Origin {
    Fixed,
    Outside,
    Unclear,
}

/// Where an expression stands.
#[derive(Clone, Copy)]
pub(super) struct Place<'a> {
    pub(super) lines: &'a [String],
    pub(super) line: usize,
    pub(super) language: Language,
}

impl Place<'_> {
    pub(super) fn origin(&self, value: &str) -> Origin {
        let value = bare(value);
        if is_literal(value, self.language)
            || is_number(value, self.language)
            || self.is_fixed_name(value)
            || self.is_mark_list(value)
        {
            Origin::Fixed
        } else if starts_outside(value, self.language) || self.is_name_from_outside(value) {
            Origin::Outside
        } else {
            Origin::Unclear
        }
    }

    // ── fixed ───────────────────────────────────────────────────────────────────────────────

    /// A name that is assigned once in the file, from a literal, and that every other place reads.
    fn is_fixed_name(&self, value: &str) -> bool {
        match self.language {
            Language::Python => {
                let name = value
                    .strip_prefix("self.")
                    .or_else(|| value.strip_prefix("cls."))
                    .unwrap_or(value);
                let values = python_values(self.lines, name);
                values
                    .is_some_and(|v| matches!(v.as_slice(), [v] if is_literal(v, Language::Python)))
            }
            Language::Ruby => value.starts_with(char::is_uppercase) && self.is_constant(value),
            Language::Java => self.is_constant(value),
            Language::Other => false,
        }
    }

    /// `TABLE = "notes"` in Ruby and `final String TABLE = "notes";` in Java.
    fn is_constant(&self, name: &str) -> bool {
        if !is_name(name) {
            return false;
        }
        let mut assigned = 0;
        for line in self.lines {
            let code = without_texts(line);
            if !has_word(&code, name) {
                continue;
            }
            if let Some((left, right)) = assignment(line) {
                let words: Vec<&str> = left.split_whitespace().collect();
                let is_the_one = match self.language {
                    Language::Java => {
                        words.ends_with(&["String", name]) && words.contains(&"final")
                    }
                    _ => words == [name],
                };
                let right = right
                    .trim()
                    .trim_end_matches(';')
                    .trim_end_matches(".freeze");
                if is_the_one && is_literal(right, self.language) {
                    assigned += 1;
                    continue;
                }
            }
            if !only_reads(&code, name, self.language) {
                return false;
            }
        }
        assigned == 1
    }

    /// `",".join(["%s"] * len(ids))` and the like, or a name that only holds such lists.
    fn is_mark_list(&self, value: &str) -> bool {
        if self.language != Language::Python {
            return false;
        }
        if joins_marks(value) {
            return true;
        }
        let function = Function::around(self.lines, self.line);
        if has_word(&function.head, value) {
            return false;
        }
        python_values(&self.lines[function.first..function.end], value)
            .is_some_and(|values| !values.is_empty() && values.iter().all(|v| joins_marks(v)))
    }

    // ── from outside ────────────────────────────────────────────────────────────────────────

    /// A parameter of a handler, or a name that was given a value from outside. Another line that
    /// speaks of the name may check or change it, so then the answer is no.
    fn is_name_from_outside(&self, name: &str) -> bool {
        if !is_name(name) {
            return false;
        }
        let function = match self.language {
            Language::Python => Function::around(self.lines, self.line),
            language => Function::above(self.lines, self.line, language),
        };
        let mentions: Vec<usize> = (function.first..self.line)
            .filter(|&at| has_word(&self.lines[at], name))
            .collect();
        if has_word(&function.head, name) {
            return mentions.is_empty() && function.is_handler_parameter(name, self.language);
        }
        match mentions.as_slice() {
            [at] => self.gives_from_outside(*at, name),
            // set at the top of the file
            [] => {
                let top: Vec<usize> = (0..self.lines.len())
                    .filter(|&at| indent(&self.lines[at]) == 0 && has_word(&self.lines[at], name))
                    .filter(|&at| at != self.line)
                    .collect();
                matches!(top.as_slice(), [at] if self.gives_from_outside(*at, name))
            }
            _ => false,
        }
    }

    fn gives_from_outside(&self, at: usize, name: &str) -> bool {
        let Some((left, right)) = assignment(&self.lines[at]) else {
            return false;
        };
        let left = left.split(':').next().unwrap_or_default().trim();
        let target = match self.language {
            Language::Java => left
                .trim_start_matches("final ")
                .trim_start_matches("String "),
            _ => left,
        };
        let right = bare(right.trim().trim_end_matches(';'));
        target == name && starts_outside(right, self.language)
    }
}

/// The value without brackets around it and without `str(..)`.
fn bare(value: &str) -> &str {
    let mut value = value.trim();
    loop {
        let inner = without_outer_brackets(value).or_else(|| whole_call(value, "str("));
        match inner {
            Some(inner) if !inner.trim().is_empty() => value = inner.trim(),
            _ => return value,
        }
    }
}

/// `x` when the whole expression is `name(x)`. `call` ends with the bracket.
fn whole_call<'e>(e: &'e str, call: &str) -> Option<&'e str> {
    if !e.starts_with(call) {
        return None;
    }
    let (_, close) = extract_call_inner(e, call.len() - 1)?;
    (close + 1 == e.len()).then(|| &e[call.len()..close])
}

fn is_literal(e: &str, language: Language) -> bool {
    let e = bare(e);
    let digits = |e: &str| {
        e.starts_with(|c: char| c.is_ascii_digit())
            && e.chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '.' | '_'))
    };
    digits(e)
        || text_forms::read(e, language)
            .is_some_and(|text| text.values.iter().all(|value| digits(value)))
}

/// Calls whose result is a number, whatever goes in.
const NUMBER_CALLS: &[&str] = &[
    "int(",
    "float(",
    "len(",
    "Integer(",
    "Float(",
    "Integer.parseInt(",
    "Integer.valueOf(",
    "Long.parseLong(",
    "Long.valueOf(",
];

/// A number that the code made: `int(page)`, `(int(page) - 1) * 20`, `params[:id].to_i`.
fn is_number(e: &str, language: Language) -> bool {
    let e = bare(e);
    for sign in ["*", "-", "/"] {
        if let Some((first, second)) = split_once(e, sign) {
            return is_number(first, language) && is_number(second, language);
        }
    }
    let methods: &[&str] = match language {
        Language::Ruby => &[".to_i", ".to_f", ".size", ".length"],
        Language::Java => &[".size()", ".length()"],
        _ => &[],
    };
    (!e.is_empty() && e.chars().all(|c| c.is_ascii_digit()))
        || NUMBER_CALLS
            .iter()
            .any(|call| whole_call(e, call).is_some())
        || (is_one_word(e) && methods.iter().any(|method| e.ends_with(method)))
}

/// `", ".join(..)` over nothing but `"%s"` or `"?"`.
fn joins_marks(e: &str) -> bool {
    let Some((sign, _)) = split_once(e, ".join(") else {
        return false;
    };
    let quoted = |e: &str| {
        let e = e.trim();
        ['"', '\'']
            .iter()
            .find_map(|q| e.strip_prefix(*q)?.strip_suffix(*q))
            .map(str::to_string)
    };
    if quoted(sign).is_none_or(|s| s.trim() != ",") {
        return false;
    }
    let Some(inner) = whole_call(&e[sign.len()..], ".join(") else {
        return false;
    };
    let is_mark = |e: &str| quoted(e).is_some_and(|mark| mark == "%s" || mark == "?");
    let is_loop = |e: &str| split_once(e, " for ").is_some_and(|(mark, _)| is_mark(mark));
    let inner = inner.trim();
    if is_loop(inner) || in_brackets(inner).is_some_and(is_loop) {
        return true;
    }
    let Some((first, times)) = split_once(inner, "*") else {
        return false;
    };
    let times = times.trim();
    let first = in_brackets(first.trim()).unwrap_or(first);
    is_mark(first.trim().trim_end_matches(','))
        && (is_name(times) || is_number(times, Language::Python))
}

/// The inside of `[a]` or `(a)` when the brackets go around the whole expression.
fn in_brackets(e: &str) -> Option<&str> {
    let mut outside = false;
    at_top_level(e, |_, _| {
        outside = true;
        false
    });
    let inner = [('[', ']'), ('(', ')')]
        .into_iter()
        .find_map(|(open, close)| e.strip_prefix(open)?.strip_suffix(close))?;
    (!outside && !inner.contains(['[', ']'])).then_some(inner)
}

/// Words that say a program changes names in a way this file doesn't show.
const CHANGES_NAMES: &[&str] = &["setattr", "globals", "locals", "vars", "__dict__", "exec"];

/// What a Python name is given in these lines, or `None` when a line does more than read it. A
/// Python text can't be changed, so only a new value for the name matters.
fn python_values(lines: &[String], name: &str) -> Option<Vec<String>> {
    if !is_name(name) {
        return None;
    }
    let mut values = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let first = at;
        let whole = statement(lines, &mut at);
        let code = without_texts(&whole);
        if CHANGES_NAMES.iter().any(|word| has_word(&code, word)) {
            return None;
        }
        if !has_word(&code, name) {
            continue;
        }
        if let Some((left, right)) = assignment(&whole) {
            let (target, kind) = left.split_once(':').unwrap_or((left, ""));
            // `table: str = ".."` in a class can be the default of a parameter
            if target.trim() == name && (kind.is_empty() || indent(&lines[first]) == 0) {
                let code = without_texts(right);
                if code.contains(';') || has_word(&code, name) {
                    return None;
                }
                values.push(right.trim().to_string());
                continue;
            }
        }
        if !only_reads(&code, name, Language::Python) {
            return None;
        }
    }
    Some(values)
}

/// Whether a line without its texts only reads the name.
fn only_reads(code: &str, name: &str, language: Language) -> bool {
    let first = code.split_whitespace().next().unwrap_or_default();
    let binds: &[&str] = match language {
        Language::Python => &[
            "def", "async", "class", "for", "with", "import", "from", "global", "nonlocal", "del",
            "except", "match", "case",
        ],
        _ => &[],
    };
    if binds.contains(&first) || code.contains(';') && language == Language::Python {
        return false;
    }
    if language == Language::Python
        && ["for", "as", "lambda"]
            .iter()
            .any(|word| has_word(code, word))
    {
        return false;
    }
    if let Some((left, _)) = assignment(code) {
        if has_word(left, name) {
            return false;
        }
    }
    let mut from = 0;
    while let Some(found) = code[from..].find(name) {
        let at = from + found;
        from = at + name.len();
        let before = &code[..at];
        let after = &code[from..];
        if before.ends_with(is_name_part) || after.starts_with(is_name_part) {
            continue;
        }
        let after = after.trim_start();
        let sets = (after.starts_with('=') && !after.starts_with("==")) || after.starts_with(":=");
        let changes = match language {
            Language::Ruby => after.starts_with(['.', '[']) || after.starts_with("<<"),
            // `String name` is a new variable of that name
            Language::Java => {
                before.ends_with(' ')
                    && before.trim_end().ends_with(|c| is_name_part(c) || c == '>')
                    && !has_word(
                        before.split_whitespace().last().unwrap_or_default(),
                        "return",
                    )
            }
            _ => false,
        };
        if sets || changes {
            return false;
        }
    }
    true
}

/// The parts of a Python request that hold what a visitor sent.
const PYTHON_FIELDS: &[&str] = &[
    "args",
    "form",
    "values",
    "json",
    "get_json",
    "data",
    "GET",
    "POST",
    "COOKIES",
    "cookies",
    "headers",
    "query_params",
    "path_params",
    "view_args",
    "query",
];

/// Steps that hand a value on as it is.
const HANDS_ON: &[&str] = &[
    "get",
    "strip",
    "lstrip",
    "rstrip",
    "lower",
    "upper",
    "fetch",
    "first",
    "last",
    "chomp",
    "downcase",
    "upcase",
    "to_s",
    "dig",
    "trim",
    "toLowerCase",
    "toUpperCase",
];

/// Whether an expression starts with what somebody outside sent, and only hands it on. A
/// conversion (`int(..)`, `type=int`, `.to_i`) or a step this list doesn't know is no such thing.
fn starts_outside(e: &str, language: Language) -> bool {
    // `request.args.get("q") or ""`
    let e = split_once(e, " or ").map_or(e, |(first, _)| first).trim();
    if !is_one_word(e) || e.contains("type=") || e.contains("type =") {
        return false;
    }
    let mut path = String::new();
    at_top_level(e, |_, c| {
        path.push(c);
        true
    });
    let path = path
        .trim_start_matches("self.")
        .trim_start_matches("flask.");
    let names: Vec<&str> = path.split('.').collect();
    let read = match (language, names.as_slice()) {
        (Language::Python, ["request" | "req", field, ..]) if PYTHON_FIELDS.contains(field) => 2,
        (Language::Python, ["sys", "argv", ..]) => 2,
        (Language::Python, ["input" | "get_argument" | "get_query_argument", ..]) => {
            if !e.contains('(') {
                return false;
            }
            1
        }
        (Language::Ruby, ["params" | "cookies" | "ARGV" | "gets", ..]) => 1,
        (Language::Ruby, ["request", "params" | "cookies" | "headers", ..]) => 2,
        (
            Language::Java,
            ["request" | "req", "getParameter" | "getHeader" | "getQueryString", ..],
        ) => 2,
        _ => return false,
    };
    names[read..].iter().all(|name| HANDS_ON.contains(name))
}
