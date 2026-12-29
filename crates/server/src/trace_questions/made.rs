//! What a piece of code is made of: the names in it, the calls whose result nobody knows and what it
//! asks a store for. And where a name gets its value from.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::known::{hands_over, Gives};
use super::source::{words, Source};

const NO_VALUES: &[&str] = &[
    "await",
    "new",
    "return",
    "async",
    "typeof",
    "const",
    "let",
    "var",
    "val",
    "mut",
    "final",
    "if",
    "else",
    "for",
    "of",
    "in",
    "is",
    "not",
    "and",
    "or",
    "true",
    "false",
    "null",
    "undefined",
    "None",
    "True",
    "False",
    "function",
    "import",
    "export",
    "yield",
    "as",
    "satisfies",
    "delete",
    "void",
    "throw",
    "instanceof",
    "nil",
    "public",
    "private",
    "static",
];

pub(super) fn regex(cell: &'static OnceLock<Option<Regex>>, text: &str) -> Option<&'static Regex> {
    cell.get_or_init(|| Regex::new(text).ok()).as_ref()
}

/// What a piece of code does with the values in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum As {
    /// It is a value.
    Value,
    /// Its first call hands the values over: `inngest.send({ ... })`.
    Supplier,
    /// Its first call uses them, whatever its name is: `storage.remove(path)`.
    Use,
}

/// A call, by the bytes: from its first name to the bracket behind what it is handed.
pub(super) struct Call {
    pub start: usize,
    /// Its names without what stands in brackets: `db.from.select.eq`. It begins with a dot when it
    /// is called on something in brackets.
    pub chain: String,
    pub open: usize,
    pub close: usize,
}

impl Call {
    pub fn last(&self) -> &str {
        self.chain.rsplit('.').next().unwrap_or(&self.chain)
    }
}

/// The names in front of the byte `to`, back over the brackets of the calls before them.
pub(super) fn chain_before(source: &Source, to: usize) -> (usize, String) {
    let mut chain = String::new();
    let mut start = to;
    loop {
        let before = super::source::strip_types(&source.bare[..start]).trim_end();
        let is_part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '.' | '?' | '!');
        let from = before.char_indices().rev().find(|(_, c)| !is_part(*c));
        let from = from.map_or(0, |(at, c)| at + c.len_utf8());
        // `!isOwnPath(path)` and `...rest(path)` begin behind their signs.
        let own = before[from..].trim_start_matches('!');
        let own = own.strip_prefix("...").unwrap_or(own);
        let from = before.len() - own.len();
        let own: String = before[from..]
            .chars()
            .filter(|c| !matches!(c, '?' | '!'))
            .collect();
        if own.is_empty() {
            return (start, chain);
        }
        start = from;
        chain.insert_str(0, &own);
        if !own.starts_with('.') {
            return (start, chain);
        }
        let before = source.bare[..start].trim_end();
        let pair = source.pairs.iter().find(|p| p.close + 1 == before.len());
        let Some(pair) = pair.filter(|_| before.ends_with([')', ']'])) else {
            return (start, chain);
        };
        start = pair.open;
    }
}

/// Every call that opens in `range`.
pub(super) fn calls_in(source: &Source, range: &Range<usize>) -> Vec<Call> {
    let own = source.pairs.iter().filter(|p| range.contains(&p.open));
    own.filter(|p| source.bare[p.open..].starts_with('('))
        .filter(|p| !source.functions.iter().any(|f| f.head.contains(&p.open)))
        .filter_map(|p| {
            let (start, chain) = chain_before(source, p.open);
            let is_none = chain.is_empty() || NO_VALUES.contains(&chain.as_str());
            let word = [
                "while", "switch", "catch", "with", "match", "unless", "elif", "super",
            ];
            (!is_none && !word.contains(&chain.as_str())).then_some(Call {
                start,
                chain,
                open: p.open,
                close: p.close,
            })
        })
        .collect()
}

/// Whether the code before a call in a range only waits for it or keeps what it gives back.
fn is_first(before: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"^(?:[^()=]*=\s*(?:(?:async\s*)?\([^()]*\)\s*=>\s*|(?:async\s+)?[\w$]+\s*=>\s*)?)?\s*(?:(?:await|return|yield|void|go|defer|new)\s+)*$";
    regex(&FIND, look).is_some_and(|look| look.is_match(before))
}

/// What a piece of code is made of.
#[derive(Default)]
pub(super) struct Made {
    /// The names in it with their fields, and where they stand.
    pub names: Vec<(String, usize)>,
    /// The calls nobody knows the result of.
    pub unknown: Vec<(String, usize)>,
    /// What it asks a store for.
    pub lookups: Vec<Range<usize>>,
}

/// Calls that read a request or an answer as a whole. What they are made on is not the value.
const READ_ALL: &[&str] = &[
    "json",
    "formData",
    "form",
    "text",
    "body",
    "arrayBuffer",
    "blob",
    "get_json",
    "bytes",
];

/// Take the code of `range` apart. When its first call hands the values over or uses them, only
/// what that is handed counts. `functions` are those whose callers the answer looks at, and
/// `checked` the calls that give back what they checked.
pub(super) fn made_of(
    source: &Source,
    range: &Range<usize>,
    is: As,
    functions: &[&str],
    checked: &[Range<usize>],
) -> Made {
    let mut made = Made::default();
    let mut skip: Vec<Range<usize>> = Vec::new();
    let mut objects_out: Vec<usize> = Vec::new();
    let calls = calls_in(source, range);
    // The call that hands the values over, with those before it in its chain.
    let is_of_the_first = |call: &Call| {
        let start = call.start.max(range.start);
        is != As::Value && is_first(&source.bare[range.start..start])
    };
    let first: Vec<&Call> = calls.iter().filter(|call| is_of_the_first(call)).collect();
    let is_new =
        |call: &Call| source.bare[..call.start].trim_end().ends_with("new") || call.last() == "new";
    let hands = first.iter().any(|call| {
        let hands = hands_over(call.last()) || functions.contains(&call.last());
        is == As::Use || hands || is_new(call)
    });
    let last = first.iter().map(|call| call.open).max().unwrap_or(0);
    // `getRepository(Order).save(...)` names its table there.
    let before_the_last: Vec<Range<usize>> = first
        .iter()
        .filter(|call| hands && call.open < last)
        .map(|call| call.open..call.close)
        .collect();
    for call in &calls {
        let args = &source.code[call.open + 1..call.close];
        let what = super::stores::gives_here(source, call, &calls);
        let start = call.start.max(range.start);
        if checked.iter().any(|checked| checked.contains(&call.open)) {
            skip.push(start..call.close + 1);
            continue;
        }
        // `nanoid(12)` makes one up, and `customId(req.body.id)` may give back what it is handed.
        let own = call.open + 1..call.close;
        let is_made_up = what == Gives::MadeUp && chains(source, &own).is_empty();
        if (what == Gives::Stored || is_made_up) && !is_new(call) {
            skip.push(start..call.close + 1);
            if what == Gives::Stored {
                made.lookups.push(start..call.close + 1);
            }
            continue;
        }
        let after = source.bare[call.close + 1..].trim_start();
        // An object holds what it is given. Without `new` only Python writes it like this for sure:
        // in Go and C# every function begins with a capital.
        let is_class =
            is_new(call) || source.by_indent && call.last().starts_with(|c: char| c.is_uppercase());
        let holds = is_class && !args.trim().is_empty() && !after.starts_with(['.', '?', '[']);
        let is_time = is_new(call) && call.chain == "Date";
        if holds || is_time || hands && is_of_the_first(call) {
            objects_out.push(call.start);
        } else if !matches!(what, Gives::ItsParts | Gives::MadeUp) {
            made.unknown.push((call.chain.clone(), call.start));
        }
    }
    skip.extend(only_asked(source, range));
    let is_skipped = |at: usize| skip.iter().any(|range| range.contains(&at));
    made.unknown.retain(|(_, at)| !is_skipped(*at));
    for (chain, at) in chains(source, range) {
        let root = root_of(&chain);
        let after = source.bare[at..].trim_start_matches(is_in_chain);
        let is_head = source.functions.iter().any(|f| f.head.contains(&at));
        if is_skipped(at) || is_head || NO_VALUES.contains(&root) {
            continue;
        }
        let after = after_types(after);
        if after.starts_with('(') {
            // `row.path.trim()` is about `row.path`.
            if let Some((object, method)) = chain.rsplit_once('.') {
                if READ_ALL.contains(&method) {
                    made.names.push((chain, at));
                } else if !objects_out.contains(&at) {
                    made.names.push((object.to_string(), at));
                }
            }
            continue;
        }
        let is_class = chain.starts_with(|c: char| c.is_uppercase()) && !chain.contains('.');
        if !(is_class && before_the_last.iter().any(|args| args.contains(&at))) {
            made.names.push((chain, at));
        }
    }
    made
}

/// What `big ? 'a' : 'b'` only asks: it chooses between the values behind it and is none of them.
fn only_asked(source: &Source, range: &Range<usize>) -> Vec<Range<usize>> {
    if !source.is_script {
        return Vec::new();
    }
    let text = source.bare[range.clone()].as_bytes();
    // For each bracket that is open, where the expression in it begins, and the question in it.
    let mut open: Vec<(usize, Option<Range<usize>>)> = vec![(0, None)];
    let mut found = Vec::new();
    let near = |at: usize| text.get(at).copied().unwrap_or(b' ');
    for (at, c) in text.iter().enumerate() {
        let before = if at == 0 { b' ' } else { near(at - 1) };
        let after = near(at + 1);
        let Some(last) = open.last_mut() else {
            return Vec::new();
        };
        match c {
            b'(' | b'[' | b'{' => open.push((at + 1, None)),
            b')' | b']' | b'}' => {
                open.pop();
            }
            b'?' if before != b'?' && !matches!(after, b'?' | b'.' | b':' | b',' | b')' | b'=') => {
                *last = (at + 1, Some(last.0..at));
            }
            b':' => {
                if let Some(asked) = last.1.take() {
                    found.push(range.start + asked.start..range.start + asked.end);
                }
                last.0 = at + 1;
            }
            b',' | b';' | b'\n' => *last = (at + 1, None),
            b'=' if after != b'=' && !matches!(before, b'=' | b'!' | b'<' | b'>') => {
                *last = (at + 1, None);
            }
            b'>' if before == b'=' => *last = (at + 1, None),
            _ => {}
        }
    }
    found
}

fn is_in_chain(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$' | '.' | '?') || c.is_whitespace()
}

/// What follows a name behind the types it is called with: `<Row>(`.
fn after_types(after: &str) -> &str {
    if !after.starts_with('<') {
        return after;
    }
    let end = after.find(">(").map(|end| end + 1);
    let is_types = |own: &str| {
        own.chars()
            .all(|c| c.is_alphanumeric() || "<>[]{}_,.:; |".contains(c))
    };
    end.filter(|end| is_types(&after[..*end]))
        .map_or(after, |end| &after[end..])
}

/// Every name with its fields in `range` that stands for a value or is called, with where it
/// starts: neither the keys of an object nor types.
fn chains(source: &Source, range: &Range<usize>) -> Vec<(String, usize)> {
    static CHAIN: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"[A-Za-z_$][\w$]*!?(?:\s*(?:\?\.|\.)\s*[A-Za-z_$][\w$]*!?)*";
    let text = source.bare.get(range.clone()).unwrap_or_default();
    let mut found = Vec::new();
    for hit in regex(&CHAIN, look)
        .into_iter()
        .flat_map(|look| look.find_iter(text))
    {
        let at = range.start + hit.start();
        let before = source.bare[..at].trim_end();
        let after = source.bare[range.start + hit.end()..].trim_start();
        let is_key = after.starts_with(':')
            && !after.starts_with("::")
            && before.ends_with(['{', ','])
            // `f(name: value)` of some languages and `{ name: value }` are keys alike.
            || after.starts_with('=')
                && !after.starts_with("==")
                && !after.starts_with("=>")
                && !after.starts_with("=~");
        let is_type = ["as", "satisfies", "instanceof"].iter().any(|word| {
            let rest = before.strip_suffix(word);
            rest.is_some_and(|rest| rest.is_empty() || rest.ends_with(char::is_whitespace))
        });
        let is_number = source.bare[..at].ends_with(|c: char| c.is_alphanumeric());
        if is_key || is_type || is_number || before.ends_with('.') && !before.ends_with("...") {
            continue;
        }
        let chain = hit.as_str().chars();
        let chain = chain.filter(|c| !c.is_whitespace() && !matches!(c, '?' | '!'));
        found.push((chain.collect(), at));
    }
    found
}

/// The values in the code of `range`: `row.path` and `id`, and not what a store is asked with.
pub(super) fn values(source: &Source, range: &Range<usize>, is: As) -> BTreeSet<String> {
    let made = made_of(source, range, is, &[], &[]);
    made.names.into_iter().map(|(name, _)| name).collect()
}

/// What a name is given: where, and the code on the right.
pub(super) struct Given {
    pub at: usize,
    pub right: Range<usize>,
}

/// The brackets in `range` that take something apart, `{ path = 'a' }` in `const { path = 'a' } =
/// body`, each with the code behind its own sign.
fn patterns(source: &Source, range: &Range<usize>) -> Vec<(Range<usize>, Range<usize>)> {
    static SIGN: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"^\s*(?::\s*[^=;\n(){}]{1,80})?=(?:[^=>~]|$)";
    let own = source.pairs.iter();
    let own = own.filter(|p| range.contains(&p.open) && p.close < range.end);
    own.filter(|p| source.bare[p.open..].starts_with(['{', '[']))
        .filter_map(|p| {
            let after = &source.bare[p.close + 1..range.end];
            regex(&SIGN, look)?.find(after)?;
            let from = p.close + 1 + after.find('=')? + 1;
            Some((p.open..p.close, from..source.end_of(from)))
        })
        .collect()
}

/// Every place in `range` that gives `name` or a part of it something.
pub(super) fn given(source: &Source, name: &str, range: &Range<usize>) -> Vec<Given> {
    static SET: OnceLock<Option<Regex>> = OnceLock::new();
    static EACH_OF: OnceLock<Option<Regex>> = OnceLock::new();
    static PUTS: OnceLock<Option<Regex>> = OnceLock::new();
    let text = source.bare.get(range.clone()).unwrap_or_default();
    let mut found = Vec::new();
    let patterns = patterns(source, range);
    let set = r"(?m)(\{[^{}=;]*\}|\[[^\[\]=;]*\]|[\w$.\[\], '\x22]+)\s*(?::\s*[^=;\n(){}]{1,80})?(?:\+|:|\?\?|\|\|)?=";
    for hit in regex(&SET, set)
        .into_iter()
        .flat_map(|set| set.captures_iter(text))
    {
        let (Some(whole), Some(left)) = (hit.get(0), hit.get(1)) else {
            continue;
        };
        let end = range.start + whole.end();
        let is_other = source.bare[end..].starts_with(['=', '>'])
            || source.bare[..end - 1].ends_with(['!', '<', '>', '=']);
        if !is_other && words(left.as_str()).any(|word| word == name) {
            let at = range.start + whole.start();
            let right = end..source.end_of(end);
            // The sign inside `const { path = 'a' } = body` gives only the default.
            let sign = end - 1;
            let around = patterns.iter().filter(|(pair, _)| pair.contains(&sign));
            let right = match around.min_by_key(|(pair, _)| pair.len()) {
                Some((pair, _)) => {
                    let end = super::source::parts(&source.bare[end..pair.end])[0].len() + end;
                    right.start..end
                }
                None => right,
            };
            found.push(Given { at, right });
        }
    }
    // And the one behind the bracket gives everything that is taken out of it.
    for (pair, right) in &patterns {
        let is_new = !found.iter().any(|one| one.right.start == right.start);
        if is_new && words(&source.bare[pair.clone()]).any(|word| word == name) {
            found.push(Given {
                at: pair.start,
                right: right.clone(),
            });
        }
    }
    let each = r"\bfor\s*(?:await\s*)?\(?\s*(?:const|let|var)?\s*([^;\n]{1,160}?)\s+(?:of|in)\s+";
    for hit in regex(&EACH_OF, each)
        .into_iter()
        .flat_map(|each| each.captures_iter(text))
    {
        if let (Some(whole), Some(left)) = (hit.get(0), hit.get(1)) {
            let end = range.start + whole.end();
            if words(left.as_str()).any(|word| word == name) {
                let line = source.line_range(source.line(end)).end;
                found.push(Given {
                    at: range.start + whole.start(),
                    right: end..source.end_of(end).min(line),
                });
            }
        }
    }
    // `Object.assign(row, req.body)`, `row.push(x)`.
    let puts = r"([\w$.]+)\s*\(";
    for hit in regex(&PUTS, puts)
        .into_iter()
        .flat_map(|puts| puts.captures_iter(text))
    {
        let (Some(whole), Some(callee)) = (hit.get(0), hit.get(1)) else {
            continue;
        };
        let open = range.start + whole.end() - 1;
        let Some(pair) = source.pairs.iter().find(|p| p.open == open) else {
            continue;
        };
        let inside = open + 1..pair.close;
        let callee = callee.as_str();
        let first = super::source::parts(&source.bare[inside.clone()])[0]
            .trim()
            .to_string();
        let puts = [
            "assign",
            "merge",
            "extend",
            "defaults",
            ".set",
            "setattr",
            "defineProperty",
        ];
        let is_of_it = root_of(&first) == name;
        let puts_into = is_of_it && puts.iter().any(|end| callee.ends_with(end));
        let method = callee
            .strip_prefix(name)
            .and_then(|rest| rest.strip_prefix('.'));
        let changes = method.is_some_and(|m| {
            matches!(
                m,
                "push" | "unshift" | "set" | "append" | "add" | "update" | "splice"
            )
        });
        if puts_into || changes {
            found.push(Given {
                at: open,
                right: inside,
            });
        }
    }
    found
}

/// Every value that goes into `used`, also under the names it had before.
pub(super) fn all_values(source: &Source, used: &Range<usize>, is: As) -> BTreeSet<String> {
    let around = source.around(used.start);
    let range = around
        .last()
        .map_or(0..used.end, |f| f.range.start..used.end);
    all_behind(source, values(source, used, is), &range)
}

/// `found` and every value that one of them is given in `range`, on all ways back.
pub(super) fn all_behind(
    source: &Source,
    mut found: BTreeSet<String>,
    range: &Range<usize>,
) -> BTreeSet<String> {
    let mut names: Vec<String> = found.iter().map(|v| root_of(v).to_string()).collect();
    let mut seen = BTreeSet::new();
    while let Some(name) = names.pop() {
        if !seen.insert(name.clone()) || seen.len() > 50 {
            continue;
        }
        for one in given(source, &name, range) {
            for value in values(source, &one.right, As::Value) {
                names.push(root_of(&value).to_string());
                found.insert(value);
            }
        }
    }
    found
}

/// `row` of `row.path`.
pub(super) fn root_of(value: &str) -> &str {
    value.split('.').next().unwrap_or(value)
}
