//! Whether a value that is said to be built by the app comes out of a request after all, or is only
//! what the function was handed. The names in the quoted code are followed back through the
//! assignments of the function, and of the functions around it.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::source::{words, Function, Source};

/// Names passed on one after the other before the search gives up.
const DEEPEST: usize = 6;

/// Reads something out of a request, an event or a message.
const READS: &str = r"(?x)
  \b(?i:req|request|ctx|context|c\.req|event|message|msg|job|payload|r)\s*\??\.\s*
    (?i:body|query|params|param\b|headers?\b|json\(|formData|form\b|args\b|get_json|data\b|files?\b
      |nextUrl|url\b|cookies?\b|rawBody|text\(|values\b|value\b|content\b|POST\b|GET\b|COOKIES\b
      |META\b|query_params|queryStringParameters|pathParameters|input\(|all\(|FormValue|PathValue
      |getParameter|getHeader)
  | \b(?:headers|cookies)\(\) | (?i:formData|searchParams|queryParams|routeParams)\b
  | \buse(?:Params|SearchParams)\( | \$_(?:GET|POST|REQUEST|COOKIE|FILES|SERVER)\b
  | \$request\b | \bparams\[ | \bc\.(?:Query|Param|PostForm|Bind\w*)\(
  | \blocation\.(?:search|hash) | \bdocument\.cookie | \bJSON\.parse\(";

/// Calls that give back what is stored, whatever they are asked with.
const LOOKUPS: &str =
    r"(?i)(?:^|\.)(?:find\w*|select\w*|query\w*|get_?by\w*|by_?id\w*|eq|where|get_object_or_404)$";
/// Calls that hand each part of a list to the function written in them.
const EACH: &str = r"(?:^|\.)(?:map|forEach|filter|flatMap|find|some|every|each|reduce)$";

const NO_VALUES: &[&str] = &[
    "await",
    "new",
    "return",
    "async",
    "typeof",
    "const",
    "let",
    "var",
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
    "this",
    "self",
    "yield",
    "as",
    "satisfies",
    "delete",
    "void",
    "throw",
    "instanceof",
    "nil",
];

fn regex(cell: &'static OnceLock<Option<Regex>>, text: &str) -> Option<&'static Regex> {
    cell.get_or_init(|| Regex::new(text).ok()).as_ref()
}

fn is_like(cell: &'static OnceLock<Option<Regex>>, look: &str, text: &str) -> bool {
    regex(cell, look).is_none_or(|look| look.is_match(text))
}

fn is_lookup(callee: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    // `findOneAndUpdate` and `findOrCreate` may give back what they were handed.
    static WRITES: OnceLock<Option<Regex>> = OnceLock::new();
    let writes = r"(?i)(?:updat|replac|creat|insert|upsert|modif|sav|build)\w*$";
    regex(&FIND, LOOKUPS).is_some_and(|look| look.is_match(callee))
        && !is_like(&WRITES, writes, callee)
}

/// Where the code of `range` reads a request, by the byte. What a lookup in a store is asked with
/// is no part of the value.
fn reads(source: &Source, range: Range<usize>) -> Option<usize> {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let text = source.code.get(range.clone())?;
    // `JSON.parse(await ...)` alone says nothing: whatever it reads is followed by its name.
    let asked = asked_with(source, &range);
    let mut hits = regex(&FIND, READS)?
        .find_iter(text)
        .map(|hit| range.start + hit.start());
    hits.find(|at| {
        let is_parse = source.code[*at..].starts_with("JSON.parse");
        !is_parse && !asked.iter().any(|asked| asked.contains(at))
    })
}

/// The brackets of the lookups in `range`.
fn asked_with(source: &Source, range: &Range<usize>) -> Vec<Range<usize>> {
    let own = source.pairs.iter().filter(|p| range.contains(&p.open));
    own.filter(|p| source.bare[p.open..].starts_with('('))
        .filter(|p| is_lookup(chain_before(&source.bare[range.start..p.open])))
        .map(|p| p.open..p.close)
        .collect()
}

fn chain_before(text: &str) -> &str {
    let text = text.trim_end();
    let is_part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '.' | '?');
    let from = text.char_indices().rev().find(|(_, c)| !is_part(*c));
    &text[from.map_or(0, |(at, c)| at + c.len_utf8())..]
}

/// The values in the code of `range`: `row.path` and `id`, and neither the keys of an object nor
/// what is called.
pub fn values(source: &Source, range: &Range<usize>) -> BTreeSet<String> {
    static CHAIN: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"[A-Za-z_$][\w$]*(?:\s*(?:\?\.|\.)\s*[A-Za-z_$][\w$]*)*";
    let text = source.bare.get(range.clone()).unwrap_or_default();
    let asked = asked_with(source, range);
    let mut found = BTreeSet::new();
    let hits = regex(&CHAIN, look)
        .into_iter()
        .flat_map(|look| look.find_iter(text));
    for (n, hit) in hits.enumerate() {
        let at = range.start + hit.start();
        let before = source.bare[..at].trim_end();
        let after = source.bare[range.start + hit.end()..].trim_start();
        let chain: String = hit
            .as_str()
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '?')
            .collect();
        let root = chain.split('.').next().unwrap_or_default();
        let is_key = after.starts_with(':')
            && !after.starts_with("::")
            && before.ends_with(['{', ','])
            // `f(name: value)` of some languages and `{ name: value }` are keys alike.
            || after.starts_with('=') && !after.starts_with("==") && before.ends_with(['(', ',']);
        if is_key
            || before.ends_with('.')
            || NO_VALUES.contains(&root)
            || asked.iter().any(|asked| asked.contains(&at))
        {
            continue;
        }
        if after.starts_with('(') {
            // `row.path.trim()` is about `row.path`. The call that sends is about what it is given.
            let has_none = after.trim_start_matches('(').trim_start().starts_with(')');
            let object = chain.rsplit_once('.').map(|(object, _)| object.to_string());
            found.extend(object.filter(|_| has_none || n > 0));
            continue;
        }
        found.insert(chain);
    }
    found
}

/// What a name is given: where, and the code on the right.
struct Given {
    at: usize,
    right: Range<usize>,
}

/// Every place in `range` that gives `name` or a part of it something.
fn given(source: &Source, name: &str, range: &Range<usize>) -> Vec<Given> {
    static SET: OnceLock<Option<Regex>> = OnceLock::new();
    static EACH_OF: OnceLock<Option<Regex>> = OnceLock::new();
    static PUTS: OnceLock<Option<Regex>> = OnceLock::new();
    let text = source.bare.get(range.clone()).unwrap_or_default();
    let mut found = Vec::new();
    let set = r"(?m)(\{[^{}=;]*\}|\[[^\[\]=;]*\]|[\w$.\[\], ]+)\s*(?::\s*[^=;\n(){}]{1,80})?(?:\+|:|\?\?|\|\|)?=";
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
            found.push(Given {
                at: range.start + whole.start(),
                right: end..source.end_of(end),
            });
        }
    }
    let each = r"\bfor\s*(?:await\s*)?\(?\s*(?:const|let|var)?\s*([^;=\n]{1,80}?)\s+(?:of|in)\s+";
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
        let puts_into =
            (callee.ends_with("assign") || callee.ends_with("merge") || callee.ends_with("extend"))
                && first == name;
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

/// Why the value quoted at `quote` is not one the app builds. `followed` has the functions whose
/// callers the answer looks at.
pub fn not_built(source: &Source, quote: &Range<usize>, followed: &[&str]) -> Option<String> {
    let own = source.line_range(source.line(quote.start)).start
        ..source.line_range(source.line(quote.end.max(1) - 1)).end;
    if let Some(at) = reads(source, own) {
        return Some(taken_out(source, at));
    }
    let mut seen = BTreeSet::new();
    let mut names: Vec<(String, usize)> = values(source, quote)
        .into_iter()
        .map(|value| (root_of(&value), quote.start))
        .collect();
    for _ in 0..DEEPEST {
        let mut next = Vec::new();
        for (name, at) in names {
            if !seen.insert((name.clone(), at)) {
                continue;
            }
            match behind(source, &name, at, quote.end, followed) {
                Err(why) => return Some(why),
                Ok(more) => next.extend(more),
            }
        }
        if next.is_empty() {
            return None;
        }
        names = next;
    }
    Some("its value passes through more names than the code follows".to_string())
}

fn root_of(value: &str) -> String {
    value.split('.').next().unwrap_or(value).to_string()
}

fn taken_out(source: &Source, at: usize) -> String {
    format!(
        "line {} there takes it out of a request or an event",
        source.line(at)
    )
}

/// The names that `name` has its value from, as used at `at` in the code before `end`.
fn behind(
    source: &Source,
    name: &str,
    at: usize,
    end: usize,
    followed: &[&str],
) -> Result<Vec<(String, usize)>, String> {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let around = source.around(at);
    let ranges = around
        .iter()
        .map(|f| (f.range.start..f.range.end.min(end.max(at)), Some(*f)));
    for (range, function) in ranges.chain([(0..source.bare.len(), None)]) {
        let is_param = function.is_some_and(|f| f.params.iter().any(|p| p == name));
        let mut next = Vec::new();
        let mut is_given = false;
        for one in given(source, name, &range) {
            // The same name in a function beside this one is another.
            let is_seen = source.around(one.at).iter().all(|f| f.range.contains(&at));
            if !is_seen || is_param && function.is_some_and(|f| in_head(source, f, one.at)) {
                continue;
            }
            is_given = true;
            if let Some(read) = reads(source, one.right.clone()) {
                return Err(taken_out(source, read));
            }
            let from = one.right.start;
            next.extend(
                values(source, &one.right)
                    .iter()
                    .map(|v| (root_of(v), from)),
            );
        }
        if let Some(function) = function.filter(|_| is_param) {
            match (&function.handed_to, &function.name) {
                (Some(callee), _) if is_like(&FIND, EACH, callee) => {
                    next.push((root_of(callee), function.range.start.saturating_sub(1)));
                }
                (_, Some(own)) if followed.contains(&own.as_str()) => {}
                (_, own) => {
                    let of = own.as_deref().unwrap_or("the function around it");
                    return Err(format!(
                        "`{}` is only what `{}` is handed, so whoever calls that has to be followed",
                        crate::two_ends::own_words(name),
                        crate::two_ends::own_words(of)
                    ));
                }
            }
            return Ok(next);
        }
        if is_given {
            next.retain(|(next, _)| next != name);
            return Ok(next);
        }
    }
    Ok(Vec::new())
}

/// Whether `at` stands among the parameters of `function`.
fn in_head(source: &Source, function: &Function, at: usize) -> bool {
    let head = source.pairs.iter().find(|p| p.open == function.range.start);
    head.is_some_and(|head| head.open <= at && at <= head.close)
}

/// Every value that goes into `quote`, also under the names it had before.
pub fn all_values(source: &Source, quote: &Range<usize>) -> BTreeSet<String> {
    let mut found = values(source, quote);
    let mut names: Vec<String> = found.iter().map(|value| root_of(value)).collect();
    let mut seen = BTreeSet::new();
    let around = source.around(quote.start);
    let range = around
        .last()
        .map_or(0..quote.end, |f| f.range.start..quote.end);
    while let Some(name) = names.pop() {
        if !seen.insert(name.clone()) || seen.len() > 50 {
            continue;
        }
        for one in given(source, &name, &range) {
            for value in values(source, &one.right) {
                names.push(root_of(&value));
                found.insert(value);
            }
        }
    }
    found
}
