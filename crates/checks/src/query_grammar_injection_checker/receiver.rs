//! Which `.filter(...)`, `.or(...)` or `$where` takes no query text (#1736).
//!
//! Arrays, streams, data frames, page libraries and numbers have methods of the same names. A row
//! is left out only when the call itself or its receiver shows that no text for a database goes
//! in: a function, the yes or no of a comparison, a value for a named column, a number, or a
//! selector for elements of a page. A receiver that the file does not explain stays reported.

use super::origin::Place;
use super::scope::{all_bindings, has_word, is_name, only_binding};
use super::text::{
    closing_bracket, code_chars, is_literal, pieces, split_top_level, top_level, Piece,
};

/// How many lines above a call its chain is read.
const CHAIN_LINES: usize = 60;

/// Names that say that a file or a chain talks to a database, a directory or a search service.
const CLIENTS: &[&str] = &[
    "supabase",
    "postgrest",
    "knex",
    "sequelize",
    "typeorm",
    "prisma",
    "drizzle",
    "mongo",
    "sqlalchemy",
    "ldap",
    "graph",
    "query",
    "database",
    "repository",
];

/// One step of a chain: `from` in `db.from('a').select()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Step {
    name: String,
    is_called: bool,
}

/// Whether `expr` is a function: `x => ..`, `async (x) => ..`, `(x: Item): x is Paid => ..`,
/// `x -> ..` or `lambda x: ..`. A `function (x) { .. }` needs no answer here, because its body
/// stands in brackets.
pub(super) fn is_function(expr: &str) -> bool {
    let e = expr.trim();
    let e = e
        .strip_prefix("async ")
        .or_else(|| e.strip_prefix("static "))
        .unwrap_or(e)
        .trim_start();
    if e.starts_with("lambda ") || e.starts_with("lambda:") {
        return true;
    }
    let is_arrow = |s: &str| s.starts_with("=>") || s.starts_with("->");
    let after = if e.starts_with(['(', '<']) {
        // `<T,>(x: T) => ..`
        let open = e.find('(').unwrap_or(0);
        match closing_bracket(&e[open..]) {
            Some(close) => e[open + close + 1..].trim_start(),
            None => return false,
        }
    } else {
        e.trim_start_matches(is_name).trim_start()
    };
    // The type that the function returns stands between a colon and the arrow.
    let returned = after.strip_prefix(':').is_some_and(|rest| {
        top_level(rest)
            .iter()
            .find(|(at, c)| *c == '+' || is_arrow(&rest[*at..]))
            .is_some_and(|(_, c)| *c != '+')
    });
    after.len() < e.len() && (is_arrow(after) || returned)
}

/// Whether `expr` is a yes or a no: `a + b > 10`. A `<` or `>` counts with blanks around it only,
/// for `build<string>(q)` is a call.
pub(super) fn is_comparison(expr: &str) -> bool {
    top_level(expr).iter().any(|(at, _)| {
        let rest = &expr[*at..];
        ["==", "!=", "<=", ">="]
            .iter()
            .any(|sign| rest.starts_with(sign))
            || rest.starts_with(" < ")
            || rest.starts_with(" > ")
    })
}

/// The name and the value of a named argument in Python: `name="Dr. " + name`.
pub(super) fn named_argument(expr: &str) -> Option<(&str, &str)> {
    let (name, value) = expr.split_once('=')?;
    let name = name.trim();
    let is_plain = !name.is_empty()
        && name.chars().all(is_name)
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && !value.starts_with('=');
    is_plain.then(|| (name, value.trim()))
}

/// Whether a named argument of `.filter(...)` gives a column its value, as in Django. A name that
/// says that a condition follows does so only on the `objects` of a model, or where it looks a
/// column up (`text__startswith`).
pub(super) fn is_bound_to_a_column(name: &str, chain: &[Step]) -> bool {
    // Each may be a part of the name: `filter_expr`, `where_clause`, `rawCondition`.
    const CONDITIONS: &[&str] = &[
        "clause",
        "cond",
        "criteri",
        "expr",
        "filter",
        "predicate",
        "query",
        "sql",
        "text",
        "where",
    ];
    // These words hold one of them by chance, and Playwright's `has_text` picks what a page shows.
    const OTHERS: &[&str] = &["context", "second", "has_text", "has_not_text"];
    let mut rest = name.to_ascii_lowercase();
    for word in OTHERS {
        rest = rest.replace(word, "");
    }
    !CONDITIONS.iter().any(|word| rest.contains(word))
        || name.contains("__")
        || chain.iter().any(|step| step.name == "objects")
}

/// Whether what a chain hangs on takes no text for a database in `built`, the argument of its
/// last call `needle`. A set of elements has a `filter` and no `or`.
pub(super) fn takes_no_query(place: Place<'_>, needle: &str, built: &str, chain: &[Step]) -> bool {
    is_a_sum_of_numbers(place, built, chain)
        || (needle == ".filter(" && selects_on_a_page(place, built, chain))
}

/// `bits.or(low + 1)`: no part is a text and one is a number, where nothing names a client.
fn is_a_sum_of_numbers(place: Place<'_>, built: &str, chain: &[Step]) -> bool {
    let parts = split_top_level(built, '+');
    let is_number = |part: &String| {
        is_literal(part) && !part.starts_with(['\'', '"', '`']) && part.parse::<f64>().is_ok()
    };
    let has_text = parts.iter().any(|part| part.contains(['\'', '"', '`']));
    let names_a_client = |text: &str| {
        let lower = text.to_ascii_lowercase();
        CLIENTS.iter().any(|client| lower.contains(client))
    };
    parts.len() > 1
        && !has_text
        && parts.iter().any(is_number)
        && !is_of_a_client(chain)
        && !place.code.iter().any(|line| names_a_client(line))
}

/// `$('li').filter('.' + kind)`: jQuery, cheerio, D3 and lodash, known by where the chain starts.
fn selects_on_a_page(place: Place<'_>, built: &str, chain: &[Step]) -> bool {
    let is_script = [".js", ".jsx", ".ts", ".tsx"]
        .iter()
        .any(|end| place.path.ends_with(end));
    if !is_script || is_of_a_client(chain) || holds_an_operator(&fixed_text(built)) {
        return false;
    }
    let Some(root) = chain.first() else {
        return false;
    };
    if starts_on_a_page(place, chain) {
        return true;
    }
    // `const rows = $('tr')`
    let Some((at, bound)) = only_binding(place.code, &root.name) else {
        return false;
    };
    let set = chain_of(&bound);
    !root.is_called
        && !place.code[at].contains("await")
        && !is_of_a_client(&set)
        && starts_on_a_page(place, &set)
}

fn starts_on_a_page(place: Place<'_>, chain: &[Step]) -> bool {
    let Some(root) = chain.first() else {
        return false;
    };
    let is_library = |words: &[&str]| is_the_library(place, &root.name, words);
    match root.name.as_str() {
        "$" => root.is_called && is_library(&["jquery", "cheerio"]),
        "jQuery" | "cheerio" => root.is_called && is_library(&["jquery", "cheerio"]),
        "_" | "lodash" => {
            (root.is_called || chain.get(1).is_some_and(|step| step.name == "chain"))
                && is_library(&["lodash", "underscore"])
        }
        "d3" => {
            chain
                .get(1)
                .is_some_and(|step| ["select", "selectAll"].contains(&step.name.as_str()))
                && is_library(&["d3"])
        }
        _ => false,
    }
}

/// Whether nothing in the file gives the short `name` of a library another meaning: each statement
/// that sets it, imports it or takes it as a parameter names the library.
fn is_the_library(place: Place<'_>, name: &str, words: &[&str]) -> bool {
    // `$('a').filter('[b=' + c)` has an equals sign and sets nothing.
    let only_calls = |line: &str| {
        let left = line.split('=').next().unwrap_or_default();
        left.match_indices(name)
            .all(|(at, _)| left[at + name.len()..].starts_with('('))
    };
    let set: Vec<usize> = all_bindings(place.code, name)
        .into_iter()
        .map(|(at, _)| at)
        .filter(|at| !only_calls(&place.code[*at]))
        .collect();
    let names_it = |line: &String| words.iter().any(|w| line.to_ascii_lowercase().contains(w));
    let file_names_it = place.code.iter().any(names_it);
    place.code.iter().enumerate().all(|(at, line)| {
        let imports = has_word(line, name) && is_part_of_a_list_of_names(line);
        let takes = [
            format!("function {name}("),
            format!("({name})"),
            format!("({name},"),
            format!(", {name})"),
            format!(", {name},"),
        ]
        .iter()
        .any(|form| line.contains(form.as_str()));
        (!set.contains(&at) || names_it(line))
            && (!imports
                || place.code[at..=end_of_names(place.code, at)]
                    .iter()
                    .any(names_it))
            && (!takes || file_names_it)
    })
}

/// Whether `line` starts an import, or holds nothing but names up to the bracket that ends the
/// list: `$,` or `table as $ } from './db'`.
fn is_part_of_a_list_of_names(line: &str) -> bool {
    let text = line.trim_start();
    let names = text.split('}').next().unwrap_or_default();
    let is_one_name = |entry: &str| {
        let entry = entry.replace(':', " as ");
        let words: Vec<&str> = entry.split_whitespace().collect();
        entry.chars().all(|c| is_name(c) || c.is_whitespace())
            && matches!(words.as_slice(), [] | [_] | [_, "as", _])
    };
    text.strip_prefix("import")
        .is_some_and(|rest| !rest.starts_with(is_name))
        || (!text.starts_with("export ") && names.split([',', '{']).all(is_one_name))
}

/// The line on which the names that stand in line `at` end, with the text behind them that says
/// where they come from.
fn end_of_names(code: &[String], at: usize) -> usize {
    let ends = |line: &String| line.contains(['}', '\'', '"']);
    let next = code[at..].iter().take(CHAIN_LINES).position(ends);
    at + next.unwrap_or(0)
}

/// Whether a step of the chain belongs to a client of a database.
fn is_of_a_client(chain: &[Step]) -> bool {
    chain.iter().enumerate().any(|(i, step)| {
        let lower = step.name.to_ascii_lowercase();
        // `jQuery` ends like a query.
        let is_named = lower != "jquery" && CLIENTS.iter().any(|client| lower.contains(client));
        is_named
            || ["db", "conn", "session", "qb"].contains(&lower.as_str())
            || (i > 0 && ["from", "from_", "rpc", "table"].contains(&lower.as_str()))
    })
}

/// The fixed parts of a built text, with a blank for each value.
fn fixed_text(built: &str) -> String {
    let parts = pieces(built);
    let text = parts.iter().map(|piece| match piece {
        Piece::Text(text) => text.as_str(),
        Piece::Value(_) => " ",
    });
    text.collect()
}

/// Whether a text holds a condition of PostgREST: `name.eq.` or `name=eq.`.
fn holds_an_operator(text: &str) -> bool {
    const OPERATORS: &[&str] = &[
        "eq", "neq", "gt", "gte", "lt", "lte", "like", "ilike", "match", "imatch", "is", "in",
        "cs", "cd", "ov", "fts", "plfts", "phfts", "wfts", "not", "or", "and",
    ];
    OPERATORS
        .iter()
        .any(|op| text.contains(&format!(".{op}.")) || text.contains(&format!("={op}.")))
}

/// The chain in front of byte `column` of line `idx`, also when it starts some lines above.
pub(super) fn chain_before(code: &[String], idx: usize, column: usize) -> Vec<Step> {
    let mut text = code[idx.saturating_sub(CHAIN_LINES)..idx].join("\n");
    text.push('\n');
    text.push_str(&code[idx][..column]);
    chain_of(&text)
}

/// The chain that ends with `text`, first step first. Empty when it starts with something that is
/// no name, such as `[a, b]` or `(a || b)`.
fn chain_of(text: &str) -> Vec<Step> {
    // Line by line, for an odd quote in one line must not hide the ones below it.
    let chars: Vec<char> = text
        .lines()
        .flat_map(|line| {
            let mut kept: Vec<char> = code_chars(line).into_iter().map(|(_, c)| c).collect();
            kept.push('\n');
            kept
        })
        .collect();
    let mut steps = Vec::new();
    let mut end = chars.len();
    let is_gap = |c: char| c.is_whitespace() || matches!(c, '\\' | '?' | '!');
    loop {
        while end > 0 && is_gap(chars[end - 1]) {
            end -= 1;
        }
        let mut is_called = false;
        while end > 0 && matches!(chars[end - 1], ')' | ']' | '>') {
            let Some(open) = opening_of(&chars[..end]) else {
                return Vec::new();
            };
            is_called |= chars[open] == '(';
            end = open;
        }
        let start = chars[..end]
            .iter()
            .rposition(|c| !is_name(*c))
            .map_or(0, |at| at + 1);
        if start == end {
            return Vec::new();
        }
        steps.insert(
            0,
            Step {
                name: chars[start..end].iter().collect(),
                is_called,
            },
        );
        end = start;
        while end > 0 && is_gap(chars[end - 1]) {
            end -= 1;
        }
        if end == 0 || chars[end - 1] != '.' {
            return steps;
        }
        end -= 1;
    }
}

/// Where the bracket that closes at the end of `chars` was opened.
fn opening_of(chars: &[char]) -> Option<usize> {
    let shut = *chars.last()?;
    let open = match shut {
        ')' => '(',
        ']' => '[',
        _ => '<',
    };
    let mut depth = 0i32;
    chars.iter().rposition(|c| {
        depth += i32::from(*c == shut) - i32::from(*c == open);
        depth == 0
    })
}
