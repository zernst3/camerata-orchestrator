//! The names of the columns that a view shows, read from its query.

use std::collections::BTreeMap;

use camerata_api_types::app_database::Name;

use super::tokens::{listed, tokens, Cursor, Spanned, Token};

/// The names of columns, `None` when they can't be told.
type Columns = Option<Vec<String>>;

/// The columns of `create view name as select ...`. `of` gives those of a table or another view
/// that is there already, for a `*`. `None` when one of the names can't be told.
pub(super) fn columns(text: &str, schema: &str, of: &dyn Fn(&Name) -> Columns) -> Columns {
    let all = tokens(text);
    let start = all.iter().position(|s| is_word(s, "view"))? + 1;
    let mut at = Cursor::new(&all[start..]);
    at.take(&["if", "not", "exists"]);
    at.qualified(schema)?;
    if let Some(named) = at.group() {
        return names(named);
    }
    // `with (security_invoker = true)`, `using heap`
    let query = at.rest().iter().position(|s| is_word(s, "as"))? + 1;
    let env = Env {
        schema,
        of,
        rows: BTreeMap::new(),
    };
    env.query(&at.rest()[query..])
}

struct Env<'e> {
    schema: &'e str,
    of: &'e dyn Fn(&Name) -> Columns,
    /// What `with latest as (...)` names.
    rows: BTreeMap<String, Columns>,
}

/// Words that end the list of a `select`.
const AFTER_LIST: &[&str] = &[
    "from",
    "where",
    "group",
    "having",
    "window",
    "union",
    "intersect",
    "except",
    "order",
    "limit",
    "offset",
    "fetch",
    "for",
    "with",
];

/// Words that end the sources of a `select`.
const AFTER_SOURCES: &[&str] = &[
    "where",
    "group",
    "having",
    "window",
    "union",
    "intersect",
    "except",
    "order",
    "limit",
    "offset",
    "fetch",
    "for",
    "with",
];

/// Words that begin another source.
const BETWEEN_SOURCES: &[&str] = &[
    "join", "inner", "left", "right", "full", "cross", "natural", "outer",
];

/// Words that say more of a source and are no name for it.
const NO_ALIAS: &[&str] = &["on", "using", "tablesample"];

impl Env<'_> {
    fn query(&self, query: &[Spanned]) -> Columns {
        let mut at = Cursor::new(query);
        if let Some(inside) = at.group() {
            return self.query(inside);
        }
        if at.take(&["with"]) {
            return self.with(at);
        }
        if !at.take(&["select"]) {
            return None;
        }
        at.take(&["all"]);
        if at.take(&["distinct"]) && at.take(&["on"]) {
            at.group()?;
        }
        let list = at.rest();
        let end = outside(list, AFTER_LIST).unwrap_or(list.len());
        let (list, rest) = list.split_at(end);
        let has_star = |one: &&[Spanned]| one.last().is_some_and(|s| s.token == Token::Sign('*'));
        let items = listed(list);
        let sources = match items.iter().any(has_star) {
            true => self.sources(rest),
            false => Vec::new(),
        };
        let mut found = Vec::new();
        for item in &items {
            if has_star(item) {
                found.extend(star(item, &sources)?);
            } else {
                found.push(name_of(item)?);
            }
        }
        Some(found)
    }

    /// `latest as (select ...), more as (...) select ...`
    fn with(&self, mut at: Cursor<'_>) -> Columns {
        let mut env = Env {
            rows: self.rows.clone(),
            ..*self
        };
        at.take(&["recursive"]);
        loop {
            let name = at.name()?;
            let named = at.group();
            if !at.take(&["as"]) {
                return None;
            }
            at.take(&["not"]);
            at.take(&["materialized"]);
            let inside = at.group()?;
            let columns = named.map_or_else(|| env.query(inside), names);
            env.rows.insert(name, columns);
            if !at.take_sign(',') {
                return env.query(at.rest());
            }
        }
    }

    /// The rows that a `from` names, each by the name that its columns go by.
    fn sources(&self, from: &[Spanned]) -> Vec<(String, Columns)> {
        let from = from.get(1..).unwrap_or_default();
        let from = &from[..outside(from, AFTER_SOURCES).unwrap_or(from.len())];
        let mut found = Vec::new();
        for listed in listed(from) {
            let mut rest = listed;
            loop {
                let end = outside(rest, BETWEEN_SOURCES).unwrap_or(rest.len());
                if end > 0 {
                    found.push(self.source(&rest[..end]));
                }
                if end == rest.len() {
                    break;
                }
                let words = rest[end..].iter();
                let is_more = |s: &&Spanned| BETWEEN_SOURCES.iter().any(|w| is_word(s, w));
                rest = &rest[end + words.take_while(is_more).count()..];
            }
        }
        found
    }

    fn source(&self, one: &[Spanned]) -> (String, Columns) {
        // A name that no `latest.*` can have.
        let not_known = || ("*".to_string(), None);
        let mut at = Cursor::new(one);
        at.take(&["lateral"]);
        at.take(&["only"]);
        let (own, columns) = if let Some(inside) = at.group() {
            (String::new(), self.query(inside))
        } else {
            let is_plain = one.get(1).is_none_or(|s| s.token != Token::Sign('.'));
            let Some(name) = at.qualified(self.schema) else {
                return not_known();
            };
            // The rows of a function are not read.
            let is_function = at.group().is_some();
            let rows = self.rows.get(&name.name).filter(|_| is_plain);
            let columns = match rows {
                _ if is_function => None,
                Some(rows) => rows.clone(),
                None => (self.of)(&name),
            };
            (name.name, columns)
        };
        at.take(&["as"]);
        let is_alias = !NO_ALIAS
            .iter()
            .any(|w| at.rest().first().is_some_and(|s| is_word(s, w)));
        let alias = is_alias.then(|| at.name()).flatten();
        let columns = match at.group().filter(|_| alias.is_some()) {
            Some(named) => names(named),
            None => columns,
        };
        (alias.unwrap_or(own), columns)
    }
}

/// `*`, `o.*`, `shop.orders.*`
fn star(item: &[Spanned], sources: &[(String, Columns)]) -> Columns {
    let of = match item {
        [_] => None,
        [.., name, dot, _] if dot.token == Token::Sign('.') => Some(name_in(name)?),
        // `count(*)` ends with a bracket, so this multiplies.
        _ => return None,
    };
    let own = sources
        .iter()
        .filter(|(name, _)| of.is_none_or(|of| of == name));
    let mut found = Vec::new();
    for (_, columns) in own.clone() {
        found.extend(columns.clone()?);
    }
    own.count().gt(&0).then_some(found)
}

/// The name of one part of the list: `total`, `o.total`, `total::text`, `count(*)`, `a + b as sum`.
fn name_of(item: &[Spanned]) -> Option<String> {
    if let [.., word, name] = item {
        if is_word(word, "as") {
            return name_in(name).map(str::to_string);
        }
    }
    let mut at = Cursor::new(item);
    let mut name = at.name()?;
    while at.take_sign('.') {
        name = at.name()?;
    }
    at.group();
    let is_cast = at.take_sign(':') && at.take_sign(':');
    // `total::numeric(10, 2)`, `day::timestamp with time zone`: more words are no other name, but
    // `total amount` is one.
    (is_cast || at.is_done()).then_some(name)
}

fn names(list: &[Spanned]) -> Columns {
    let mut names = listed(list).into_iter().map(|one| match one {
        [name] => name_in(name).map(str::to_string),
        _ => None,
    });
    names.by_ref().collect()
}

fn name_in(one: &Spanned) -> Option<&str> {
    match &one.token {
        Token::Word(name) | Token::Quoted(name) => Some(name),
        Token::Text | Token::Sign(_) => None,
    }
}

fn is_word(one: &Spanned, word: &str) -> bool {
    matches!(&one.token, Token::Word(w) if w == word)
}

/// Where the first of the words stands that is in no bracket.
fn outside(all: &[Spanned], words: &[&str]) -> Option<usize> {
    let mut depth = 0i32;
    all.iter().position(|one| {
        match one.token {
            Token::Sign('(' | '[') => depth += 1,
            Token::Sign(')' | ']') => depth -= 1,
            _ => {}
        }
        depth == 0 && words.iter().any(|word| is_word(one, word))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str) -> Option<String> {
        let known = |name: &Name| {
            let columns: &[&str] = match name.name.as_str() {
                "orders" => &["id", "total"],
                "lines" => &["order_id", "price"],
                _ => return None,
            };
            Some(columns.iter().map(|c| c.to_string()).collect())
        };
        Some(columns(text, "public", &known)?.join(" "))
    }

    #[test]
    fn each_part_of_the_list_has_a_name() {
        for (query, expected) in [
            ("select id, o.total from orders o", "id total"),
            ("select a + b as sum, count(*) as n from orders", "sum n"),
            (
                "select o.total::numeric(10, 2), count(*) from orders o",
                "total count",
            ),
            (
                "select extract(epoch from o.at) as at, o.\"Id\" from orders o",
                "at Id",
            ),
            (
                "select distinct on (o.id) o.id from orders o order by o.id",
                "id",
            ),
            ("(select id from orders) union all select n from more", "id"),
            (
                "select case when a then b else c end as kind from orders",
                "kind",
            ),
        ] {
            let text = format!("create or replace view v with (security_invoker = on) as {query}");
            assert_eq!(of(&text).as_deref(), Some(expected), "{query}");
        }
        let named = "create materialized view if not exists shop.v (a, b) as select 1, 2";
        assert_eq!(of(named).as_deref(), Some("a b"));
    }

    #[test]
    fn a_star_is_the_columns_of_what_it_stands_for() {
        for (query, expected) in [
            ("select * from orders", "id total"),
            ("select o.id, l.* from orders o left join public.lines l on l.order_id = o.id where true", "id order_id price"),
            ("select * from orders, lines", "id total order_id price"),
            ("with latest as (select id as last from orders) select * from latest", "last"),
            ("select x.*, 1 as one from (select total from orders) as x", "total one"),
            ("select * from make(1) as made(a, b)", "a b"),
        ] {
            let text = format!("create view v as {query}");
            assert_eq!(of(&text).as_deref(), Some(expected), "{query}");
        }
    }

    #[test]
    fn a_name_that_can_not_be_told_leaves_all_open() {
        for query in [
            "select * from elsewhere",
            "select * from make(1)",
            "select id, a + b from orders",
            "select id, total amount from orders",
            "select case when a then b end from orders",
            "select o.* from orders p",
            "values (1, 2)",
        ] {
            assert_eq!(of(&format!("create view v as {query}")), None, "{query}");
        }
    }
}
