//! Where a value is from. The code follows it back through the assignments of the function and of
//! the functions around it, and takes it for one the app builds only when every way ends at
//! something it knows ([`super::known`]). A parameter, an import, `this` and a call it doesn't know
//! leave the value open: a list of bad sources would never end.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::made::{calls_in, chain_before, given, made_of, regex, root_of, As, Given, Made};
use super::source::{words, Function, Source};

/// Names passed on one after the other before the search gives up.
const DEEPEST: usize = 6;

/// Reads something out of a request, an event or a message.
const READS: &str = r"(?x)
  \b(?i:req|request|ctx|context|c\.req|event|message|msg|job|payload|r)\s*\??\.\s*
    (?i:body|query|params|param\b|headers?\b|json\b|formData|form\b|args\b|get_json|data\b|files?\b
      |nextUrl|url\b|cookies?\b|rawBody|text\(|values\b|value\b|content\b|POST\b|GET\b|COOKIES\b
      |META\b|query_params|queryStringParameters|pathParameters|input\(|all\(|FormValue|PathValue
      |getParameter|getHeader)
  | \b(?:headers|cookies)\(\) | (?i:formData|searchParams|queryParams|routeParams)\b
  | \buse(?:Params|SearchParams)\( | \$_(?:GET|POST|REQUEST|COOKIE|FILES|SERVER)\b
  | \$request\b | \bparams(?:\[|\.fetch\b) | \bc\.(?:Query|Param|PostForm|Bind\w*)\(
  | \blocation\.(?:search|hash) | \bdocument\.cookie | \b(?:local|session)Storage\b";

/// Calls that hand each part of a list to the function written in them.
const EACH: &str = r"(?:^|\.)(?:map|forEach|filter|flatMap|find|some|every|each|reduce|sort)$";

fn is_like(cell: &'static OnceLock<Option<Regex>>, look: &str, text: &str) -> bool {
    regex(cell, look).is_none_or(|look| look.is_match(text))
}

/// Why a value is not known to be one the app builds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Open {
    /// As it is written: `event.data.path`. A call is named by its names.
    pub value: String,
    /// The name it is handed on under: `path` in `{ path: event.data.name }`.
    pub key: Option<String>,
    pub at: usize,
    pub why: String,
    /// The value is what a function is handed, with the name of the function when it has one.
    pub handed_to: Option<Option<String>>,
}

/// What came of following a piece of code back.
#[derive(Debug, Default)]
pub(super) struct Followed {
    pub open: Vec<Open>,
    /// What it asks a store for, on every way.
    pub lookups: Vec<Range<usize>>,
}

/// Where a way back may end, beside what the code knows by itself.
#[derive(Debug, Default)]
pub(super) struct Ends<'a> {
    /// The functions whose callers the answer looks at.
    pub functions: Vec<&'a str>,
    /// The values that a check has looked at: `body` for `body.path`.
    pub values: BTreeSet<String>,
    /// The calls that give back what they checked.
    pub calls: Vec<Range<usize>>,
    /// A call that the code doesn't know is followed through what it is handed.
    pub through_calls: bool,
}

impl Ends<'_> {
    fn made_of(&self, source: &Source, range: &Range<usize>, is: As) -> Made {
        let mut made = made_of(source, range, is, &self.functions, &self.calls);
        if self.through_calls {
            made.unknown.clear();
        }
        made
    }
}

/// Whether what is true of `whole` is true of `value`: `body` for `body.path`.
pub(super) fn covers(whole: &str, value: &str) -> bool {
    let rest = value.strip_prefix(whole);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// Follow every value of `range` back.
pub(super) fn follow(source: &Source, range: &Range<usize>, is: As, ends: &Ends<'_>) -> Followed {
    let mut out = Followed::default();
    let made = ends.made_of(source, range, is);
    out.lookups.extend(made.lookups);
    if let Some(at) = hidden_in_a_text(source, range) {
        out.open.push(Open {
            value: String::new(),
            key: key_of(source, at),
            at,
            why: format!(
                "the text in line {} there has values in it",
                source.line(at)
            ),
            handed_to: None,
        });
    }
    for (chain, at) in made.unknown {
        out.open.push(Open {
            why: unknown(source, &chain, at),
            value: chain,
            key: key_of(source, at),
            at,
            handed_to: None,
        });
    }
    for (value, at) in made.names {
        let way = way_back(source, &value, at, ends, &mut out.lookups);
        if let Err((why, handed_to)) = way {
            let key = key_of(source, at);
            out.open.push(Open {
                value,
                key,
                at,
                why,
                handed_to,
            });
        }
    }
    out
}

fn unknown(source: &Source, chain: &str, at: usize) -> String {
    if let Some(read) = reads(source, at..source.end_of(at)) {
        return taken_out(source, read);
    }
    format!(
        "it calls `{}` in line {}, and the code doesn't know what that gives back",
        crate::two_ends::own_words(chain.trim_start_matches('.')),
        source.line(at)
    )
}

/// Where the code of `range` reads a request, by the byte.
fn reads(source: &Source, range: Range<usize>) -> Option<usize> {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let text = source.code.get(range.clone())?;
    let hit = regex(&FIND, READS)?.find(text)?;
    Some(range.start + hit.start())
}

/// A text in which the language puts values, other than between backticks: `f"{path}"`, `"#{path}"`.
fn hidden_in_a_text(source: &Source, range: &Range<usize>) -> Option<usize> {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    if source.is_script {
        return None;
    }
    let look = r#"\b[fF][rR]?["']|\$"|#\{|\$\{?[A-Za-z_]|\\\(|\{[A-Za-z_]\w*[}:]"#;
    let code = source.code.get(range.clone())?;
    let is_text = |n: usize| source.bare.as_bytes().get(n) != source.code.as_bytes().get(n);
    let hits = regex(&FIND, look)?.find_iter(code);
    let mut hits = hits.map(|hit| (range.start + hit.start(), range.start + hit.end()));
    hits.find(|(at, end)| {
        is_text(*at) || source.code[..*end].ends_with(['"', '\'']) && is_text(*end)
    })
    .map(|(at, _)| at)
}

fn taken_out(source: &Source, at: usize) -> String {
    format!(
        "line {} there takes it out of a request or an event",
        source.line(at)
    )
}

/// A setting of the app, or a constant by the way it is written.
pub(super) fn is_fixed(value: &str) -> bool {
    const SETTINGS: &[&str] = &[
        "process.env",
        "import.meta.env",
        "Deno.env",
        "Bun.env",
        "os.environ",
        "settings",
        "env",
    ];
    let name = root_of(value);
    SETTINGS.iter().any(|one| covers(one, value)) || is_loud(name)
}

/// Whether a name is written like a constant: `MOST_FILES`.
pub(super) fn is_loud(name: &str) -> bool {
    let is_loud = |c: char| c.is_uppercase() || c.is_numeric() || c == '_';
    name.len() > 1 && name.chars().all(is_loud)
}

/// Whether the name `value`, as used at `at`, holds something of the app: every way back ends at
/// something known, or the file brings in the whole of it from another one.
pub(super) fn is_known(source: &Source, value: &str, at: usize) -> bool {
    way_back(source, value, at, &Ends::default(), &mut Vec::new()).is_ok()
        || !value.contains('.') && is_brought_in(source, value)
}

/// Whether the file brings a name in from another one.
fn is_brought_in(source: &Source, name: &str) -> bool {
    let look = format!(r"\bimport\b[^;'\x22()]*\b{}\b", regex::escape(name));
    Regex::new(&look).is_ok_and(|look| look.is_match(&source.bare))
}

/// Whether a name that is written like a setting or a constant is one in this file: nobody hands it
/// in, a setting is brought in, and a constant gets its value once.
fn is_one_here(source: &Source, name: &str, at: usize) -> bool {
    let around = source.around(at);
    if around.iter().any(|f| f.params.iter().any(|p| p == name)) {
        return false;
    }
    let all = given(source, name, &(0..source.bare.len()));
    if is_a_setting(name) {
        return all.is_empty() && is_brought_in(source, name);
    }
    !is_loud(name) || all.len() <= 1 && all.iter().all(|one| source.around(one.at).is_empty())
}

/// Names that say so and prove nothing.
pub(super) fn is_a_setting(name: &str) -> bool {
    matches!(name, "settings" | "env")
}

/// What may change the object `name` between `from` and `to`, by the byte: somebody else is handed
/// it, or it is changed under another name.
pub(super) fn is_changed(source: &Source, name: &str, from: usize, to: usize) -> Option<usize> {
    static QUIET: OnceLock<Option<Regex>> = OnceLock::new();
    let quiet = r"(?i)^(?:console|log|logger|print|debug|tracing|sentry)\b|\.(?:json|log|info|warn|error|debug|captureException)$|^(?:String|Number|Boolean|JSON\.stringify|Object\.(?:keys|values|entries|freeze)|expect|assert|len|str|fmt\.Print\w*)$";
    let range = from..to.max(from);
    for call in calls_in(source, &range) {
        let mut handed = super::source::parts(&source.bare[call.open + 1..call.close]).into_iter();
        let is_handed = handed.any(|part| part.trim() == name);
        let what = super::stores::gives_here(source, &call, &[]);
        let is_known = what == super::known::Gives::Stored;
        if is_handed && call.close < to && !is_known && !is_like(&QUIET, quiet, &call.chain) {
            return Some(call.start);
        }
    }
    // `const other = row; other.path = x`, `rows.forEach((r) => { r.path = x; })`
    let text = source.bare.get(range.clone())?;
    let escaped = regex::escape(name);
    let names = [
        format!(r"([A-Za-z_$][\w$]*)\s*(?::[^=;\n]*)?=\s*{escaped}\s*(?:;|\n|$)"),
        format!(r"\bfor\s*(?:await\s*)?\(?\s*(?:const|let|var)?\s*(\w+)\s+(?:of|in)\s+{escaped}\b"),
        format!(r"\b{escaped}\s*\??\.\s*(?:forEach|map|each)\s*\(\s*(?:async\s*)?\(?\s*(\w+)"),
    ];
    let names = names.iter().filter_map(|look| Regex::new(look).ok());
    let others: Vec<String> = names
        .flat_map(|look| {
            let hits = look.captures_iter(text).map(|hit| hit[1].to_string());
            hits.collect::<Vec<_>>()
        })
        .collect();
    others
        .iter()
        .filter(|other| *other != name)
        .find_map(|other| {
            let all = given(source, other, &range).into_iter();
            let mut into = all.filter(|one| {
                let left = source.bare[one.at..one.right.start].replace(char::is_whitespace, "");
                left.contains(&format!("{other}."))
                    || left.contains(&format!("{other}["))
                    || left == "("
            });
            into.next().map(|one| one.at)
        })
}

/// The key that the value at `at` stands behind: `path` for `{ path: pick(event) }` and `{ path }`.
fn key_of(source: &Source, at: usize) -> Option<String> {
    let mut at = at;
    loop {
        let around = source.pairs.iter().filter(|p| p.open < at && at < p.close);
        let pair = around.max_by_key(|p| p.open).filter(|p| !p.is_block)?;
        let inside = &source.bare[pair.open + 1..pair.close];
        let mut from = pair.open + 1;
        let own = super::source::parts(inside).into_iter().find(|part| {
            let is_here = (from..=from + part.len()).contains(&at);
            from += part.len() + 1;
            is_here
        })?;
        let word = own.trim_start().trim_start_matches(['"', '\'']);
        let end = word.find(|c: char| !c.is_alphanumeric() && c != '_' && c != '$');
        let (key, rest) = word.split_at(end.unwrap_or(word.len()));
        let rest = rest.trim_start_matches(['"', '\'']).trim_start();
        let is_key = rest.starts_with(':') || rest.starts_with('=') && !rest.starts_with("==");
        let is_short = rest.is_empty() && source.bare[pair.open..].starts_with('{');
        if !key.is_empty() && (is_key || is_short) {
            return Some(key.to_string());
        }
        at = pair.open;
    }
}

type NotKnown = (String, Option<Option<String>>);

/// Follow the name `value` as it is used at `at` until every way ends at something known.
fn way_back(
    source: &Source,
    value: &str,
    at: usize,
    ends: &Ends<'_>,
    lookups: &mut Vec<Range<usize>>,
) -> Result<(), NotKnown> {
    let mut seen = BTreeSet::new();
    let mut names = vec![(value.to_string(), at)];
    for _ in 0..DEEPEST {
        let mut next = Vec::new();
        for (name, at) in names {
            if seen.insert((name.clone(), at)) {
                next.extend(behind(source, &name, at, ends, lookups)?);
            }
        }
        if next.is_empty() {
            return Ok(());
        }
        names = next;
    }
    Err((
        "its value passes through more names than the code follows".to_string(),
        None,
    ))
}

/// The names that `value` is made of where it is given, as used at `at`.
fn behind(
    source: &Source,
    value: &str,
    at: usize,
    ends: &Ends<'_>,
    lookups: &mut Vec<Range<usize>>,
) -> Result<Vec<(String, usize)>, NotKnown> {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let shown = || crate::two_ends::own_words(&crate::name_links::cut(value, 80));
    let name = root_of(value);
    let line = source.line_range(source.line(at));
    let is_checked = ends.values.iter().any(|one| covers(one, value));
    if is_checked || is_fixed(value) && is_one_here(source, name, at) {
        return Ok(Vec::new());
    }
    if matches!(name, "this" | "self" | "super") || value.starts_with('.') {
        return Err((format!("`{}` is filled somewhere else", shown()), None));
    }
    let around = source.around(at);
    let ranges = around.iter().map(|f| (f.range.clone(), Some(*f)));
    for (range, function) in ranges.chain([(0..source.bare.len(), None)]) {
        let is_param = function.is_some_and(|f| f.params.iter().any(|p| p == name));
        let mut next = Vec::new();
        let mut is_given = false;
        let all = given(source, name, &range);
        for one in &all {
            let inner = source.around(one.at).into_iter();
            let mut inner = inner.filter(|f| !f.range.contains(&at));
            // The same name in a function beside this one is another when it is made there.
            let is_other =
                inner.any(|f| f.params.iter().any(|p| p == name) || makes(source, f, name, &all));
            if is_other || is_param && function.is_some_and(|f| f.head.contains(&one.at)) {
                continue;
            }
            is_given = true;
            let made = ends.made_of(source, &one.right, As::Value);
            if let Some((chain, at)) = made.unknown.first() {
                return Err((unknown(source, chain, *at), None));
            }
            if let Some(at) = hidden_in_a_text(source, &one.right) {
                let line = source.line(at);
                return Err((
                    format!("the text in line {line} there has values in it"),
                    None,
                ));
            }
            lookups.extend(made.lookups);
            next.extend(made.names);
        }
        // The fields of what was read may be others by now.
        let after = source.bare[at..].trim_start_matches(|c: char| c.is_alphanumeric() || c == '_');
        let is_object = value != name
            || after.starts_with(['.', '[', '?'])
            || all.iter().any(|one| {
                let right = source.bare[one.right.clone()].trim_start();
                right.starts_with(['{', '[']) || right.starts_with("await") || right.contains('(')
            });
        let first = all.iter().map(|one| one.right.end).min();
        let first = first.or(function.filter(|_| is_param).map(|f| f.head.end));
        if let Some(from) = first.filter(|_| is_object) {
            if let Some(by) = is_changed(source, name, from, at) {
                return Err((
                    format!("line {} there may change `{name}`", source.line(by)),
                    None,
                ));
            }
        }
        if let Some(function) = function.filter(|_| is_param) {
            match (&function.handed_to, &function.name) {
                (Some(callee), _) if is_like(&FIND, EACH, callee) => {
                    let object = called_on(source, function);
                    let made = ends.made_of(source, &object, As::Value);
                    if let Some((chain, at)) = made.unknown.first() {
                        return Err((unknown(source, chain, *at), None));
                    }
                    lookups.extend(made.lookups);
                    next.extend(made.names);
                }
                (_, Some(own)) if ends.functions.contains(&own.as_str()) => {}
                (_, own) => {
                    let of = own.as_deref().unwrap_or("the function around it");
                    let why = match reads(source, line.clone()) {
                        Some(read) => taken_out(source, read),
                        None => format!(
                            "`{}` is only what `{}` is handed, so whoever calls that has to be \
                             followed",
                            shown(),
                            crate::two_ends::own_words(of)
                        ),
                    };
                    return Err((why, Some(own.clone())));
                }
            }
            return Ok(next);
        }
        if is_given {
            return Ok(next);
        }
    }
    let why = match reads(source, line) {
        Some(read) => taken_out(source, read),
        None => format!(
            "nothing in that file shows what gives `{}` its value",
            shown()
        ),
    };
    Err((why, None))
}

/// The list behind `rows.map(...)`, for the function that is handed to it.
fn called_on(source: &Source, function: &Function) -> Range<usize> {
    let at = function.range.start;
    let around = source.pairs.iter().filter(|p| p.open < at && at < p.close);
    let open = around.map(|p| p.open).max().unwrap_or(0);
    let (from, _) = chain_before(source, open);
    let dot = source.bare[..open].rfind('.').unwrap_or(0);
    from..dot.max(from)
}

/// Whether `name` is made in `function`, and is not a name of the file that it only fills.
fn makes(source: &Source, function: &Function, name: &str, all: &[Given]) -> bool {
    const MAKES: &[&str] = &["const", "let", "var", "val", "for"];
    let own = all.iter().filter(|one| function.range.contains(&one.at));
    let mut own = own.filter(|_| !name.is_empty());
    own.any(|one| {
        let before = source.bare[..one.at].trim_end();
        let code = &source.bare[one.at..one.right.start];
        words(code).any(|word| MAKES.contains(&word))
            || code.contains(":=")
            || words(before)
                .last()
                .is_some_and(|word| MAKES.contains(&word) && before.ends_with(word))
    })
}
