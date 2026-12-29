//! Whether a check looks at the whole of a value. `KINDS.includes(path.slice(0, 1))` says something
//! about its first sign, and `isOwnPath(ROOT + path)` about a text that always begins well.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::helpers::Checks;
use super::made::{calls_in, given, regex, root_of, values, As, Call};
use super::origin::covers;
use super::source::{parts, words, Function, Source};

fn is_like(cell: &'static OnceLock<Option<Regex>>, look: &str, text: &str) -> bool {
    regex(cell, look).is_some_and(|look| look.is_match(text))
}

/// Whether the code in `range` is one value and all of it, in this or another form.
pub(super) fn is_entire(source: &Source, range: &Range<usize>) -> bool {
    static CUT: OnceLock<Option<Regex>> = OnceLock::new();
    static KEEPS: OnceLock<Option<Regex>> = OnceLock::new();
    let bare = source.bare[range.clone()].trim();
    let code = &source.code[range.clone()];
    // `path[0]`, `path[1:]`, `a + b`, `a ? b : c`
    let cut = r"[\w)\]]\s*(?:\?\.)?\[\s*-?\d|\[[^\]\n]*:[^\]\n]*\]|\+|\?\s|\s%\s";
    if is_like(&CUT, cut, bare) || code.contains("${") || code.contains("#{") {
        return false;
    }
    // What a path becomes when it is made whole is the path that is used.
    let keeps = r"(?x)^(?:.*\.)?(?:String|str|toString|trim|strip|toLowerCase|toUpperCase|lower|upper|json|text|formData|form
        |get_json|body|get|getAll|header|param|query|data|valid|parse|loads|load|fromEntries|entries|stringify)$
        |^(?:.*\.)?(?:resolve|normalize|normpath|realpath|realpathSync|abspath|Clean|Abs)$
        |^(?:path|posix|win32|path\.posix|path\.win32|os\.path|filepath)\.(?:join|Join)$";
    calls_in(source, range)
        .iter()
        .all(|call| is_like(&KEEPS, keeps, &call.chain))
}

/// The values that a check of `about` in `function` keeps right: each one that goes into it whole.
pub(super) fn behind(
    source: &Source,
    about: BTreeSet<String>,
    range: &Range<usize>,
) -> BTreeSet<String> {
    let mut left: Vec<String> = about.into_iter().collect();
    let mut found = BTreeSet::new();
    while let Some(value) = left.pop() {
        if found.len() > 50 || !found.insert(value.clone()) {
            continue;
        }
        let root = root_of(&value);
        let rest = &value[root.len()..];
        for one in given(source, root, range) {
            let left_side = source.bare[one.at..one.right.start].trim_end_matches(['=', ' ']);
            let is_first = left_side.ends_with(']') || source.bare[one.at..].starts_with('[');
            let is_field = left_side.ends_with('}') || source.bare[one.at..].starts_with('{');
            if is_first || !is_entire(source, &one.right) {
                continue;
            }
            let field = if is_field {
                format!(".{root}{rest}")
            } else {
                rest.to_string()
            };
            let all = values(source, &one.right, As::Value).into_iter();
            left.extend(all.map(|value| format!("{value}{field}")));
        }
    }
    found
}

/// Which of the things a function is handed `values` are, each with the field of it: `(0, ".path")`.
pub(super) fn handed(
    source: &Source,
    function: &Function,
    values: &BTreeSet<String>,
) -> BTreeSet<(usize, String)> {
    let head = function.head.start + 1..function.head.end.max(function.head.start + 2) - 1;
    let head = source.bare.get(head).unwrap_or_default();
    let mut found = BTreeSet::new();
    for (n, part) in parts(head).into_iter().enumerate() {
        let is_apart = part.trim_start().starts_with('{');
        for value in values {
            let root = root_of(value);
            if !words(part).any(|word| word == root) {
                continue;
            }
            let rest = &value[root.len()..];
            let field = if is_apart {
                format!(".{value}")
            } else {
                rest.to_string()
            };
            found.insert((n, field));
        }
    }
    found
}

/// The value `field` of the thing in `range`, as the caller names it.
pub(super) fn named(source: &Source, range: &Range<usize>, field: &str) -> BTreeSet<String> {
    let own = source.bare[range.clone()].trim_start();
    if !field.is_empty() && own.starts_with('{') {
        let open = range.end - source.bare[range.clone()].trim_start().len();
        let Some(pair) = source.pairs.iter().find(|p| p.open == open) else {
            return BTreeSet::new();
        };
        let field = field.trim_start_matches('.');
        let (key, rest) = field.split_once('.').unwrap_or((field, ""));
        for part in super::secrets::split(source, open + 1..pair.close) {
            let text = &source.bare[part.clone()];
            let name = text.split(':').next().unwrap_or(text);
            if name.trim() == key {
                let skip = if text.contains(':') {
                    name.len() + 1
                } else {
                    0
                };
                let rest = if rest.is_empty() {
                    String::new()
                } else {
                    format!(".{rest}")
                };
                return named(source, &(part.start + skip..part.end), &rest);
            }
        }
        return BTreeSet::new();
    }
    if !is_entire(source, range) {
        return BTreeSet::new();
    }
    let all = values(source, range, As::Value).into_iter();
    all.map(|value| format!("{value}{field}")).collect()
}

/// The fields of what `call` checked that go into `used`, and whether all of it does.
pub(super) fn fields_of(
    source: &Source,
    call: &Call,
    used: &Range<usize>,
    is: As,
) -> (BTreeSet<String>, bool) {
    const AROUND: &[&str] = &["", "data", "output", "value", "body"];
    let around = source.around(used.start);
    let range = around
        .last()
        .map_or(0..used.end, |f| f.range.start..used.end);
    let checked = values(source, &(call.open + 1..call.close), As::Value);
    let mut left: Vec<String> = values(source, used, is).into_iter().collect();
    let mut seen = BTreeSet::new();
    let (mut fields, mut is_all) = (BTreeSet::new(), false);
    let mut add = |rest: &str| {
        let last = rest.rsplit('.').next().unwrap_or(rest);
        if AROUND.contains(&last) {
            is_all = true;
        } else {
            fields.insert(last.to_string());
        }
    };
    while let Some(value) = left.pop() {
        if seen.len() > 50 || !seen.insert(value.clone()) {
            continue;
        }
        if let Some(own) = checked.iter().find(|own| covers(own, &value)) {
            add(&value[own.len()..]);
            continue;
        }
        let root = root_of(&value);
        let rest = &value[root.len()..];
        for one in given(source, root, &range) {
            let left_side = source.bare[one.at..one.right.start].trim_end_matches(['=', ' ']);
            let is_apart = left_side.ends_with('}') || source.bare[one.at..].starts_with('{');
            let rest = if is_apart {
                format!(".{root}{rest}")
            } else {
                rest.to_string()
            };
            if one.right.contains(&call.start) {
                add(&rest);
            } else {
                let all = values(source, &one.right, As::Value).into_iter();
                left.extend(all.map(|value| format!("{value}{rest}")));
            }
        }
    }
    (fields, is_all)
}

impl Checks<'_, '_> {
    /// Whether the code in `range` is a list, a set or the keys of something. A text has the same
    /// `includes`, and says yes to every piece of itself.
    pub(super) fn is_a_list(&self, source: &Source, range: &Range<usize>) -> bool {
        let code = source.code[range.clone()].trim().trim_end_matches(';');
        if is_written_as_a_list(code) {
            return true;
        }
        let bare = code.trim_matches(['(', ')', ' ', '!']);
        let is_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '.');
        if bare.is_empty() || !bare.chars().all(is_name) {
            return false;
        }
        let root = root_of(bare);
        let field = &bare[root.len()..];
        let is_one = |source: &Source, right: &Range<usize>| {
            let code = source.code[right.clone()].trim().trim_end_matches(';');
            if field.is_empty() {
                return is_written_as_a_list(code);
            }
            // `FILES.kinds` of `{ kinds: ['a', 'b'] }`
            let key = regex::escape(field.trim_start_matches('.'));
            let look = Regex::new(&format!(r"\b{key}\s*:\s*(?:\[|new\s+Set\b)")).ok();
            field == ".options" && code.contains("enum(")
                || look.is_some_and(|look| look.find_iter(code).count() == 1)
        };
        let here = given(source, root, &(0..source.bare.len()));
        if !here.is_empty() {
            return here.iter().all(|one| is_one(source, &one.right));
        }
        let look = |source: &Source, one: &super::made::Given| is_one(source, &one.right);
        self.judge.is_given_as(root, &look) == Some(true)
    }
}

/// `['a', 'b']`, `new Set([...])`, `text.split(',')` and `('a', 'b')` of Python.
fn is_written_as_a_list(code: &str) -> bool {
    static LIST: OnceLock<Option<Regex>> = OnceLock::new();
    static NONE: OnceLock<Option<Regex>> = OnceLock::new();
    let list = r#"(?x)^\(*\s*(?:await\s+)?(?:new\s+)?(?:\[|(?:Set|Map)\s*[<(]|Object\.(?:keys|values|freeze)\(|Array\.(?:from|of)\(
        |(?:frozenset|set|list|tuple)\(|(?:List|Set|ImmutableSet|ImmutableList)\.(?:of|copyOf)\(|Arrays\.asList\(
        |\{\s*["'\w]|\(\s*["'][^"']*["']\s*,) | \.split\([^()]*\)\)*$"#;
    let none = r"\.(?:join|toString|pop|shift|at|find|reduce)\s*\(|\bString\(|\]\s*\[|\]\s*\+";
    is_like(&LIST, list, code) && !is_like(&NONE, none, code)
}

#[cfg(test)]
mod tests {
    use super::is_written_as_a_list;

    #[test]
    fn a_text_is_no_list() {
        for code in [
            "['a', 'b']",
            "['a', 'b'] as const",
            "new Set(['a'])",
            "Object.keys(FILES)",
            "process.env.KINDS.split(',')",
            "('a', 'b')",
            "{'a', 'b'}",
        ] {
            assert!(is_written_as_a_list(code), "{code}");
        }
        for code in [
            "'a,b'",
            "('a,b')",
            "`a,b`",
            "['a', 'b'].join(',')",
            "['ab'][0]",
            "KINDS",
        ] {
            assert!(!is_written_as_a_list(code), "{code}");
        }
    }
}
