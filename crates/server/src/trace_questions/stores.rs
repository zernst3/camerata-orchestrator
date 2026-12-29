//! Whether a call that is named like a question to a store is one. The name of `db` isn't enough:
//! when the file shows what `db` is, that has to be a store too, and a statement of SQL has to read
//! a table. `select $1 as path` gives back what it is handed.

use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::known::{gives, Gives, STORES};
use super::made::{given, regex, Call};
use super::source::{parts, words, Source};

fn is_like(cell: &'static OnceLock<Option<Regex>>, look: &str, text: &str) -> bool {
    regex(cell, look).is_some_and(|look| look.is_match(text))
}

/// What a call gives back, by its names and by what the file shows of them. `calls` are those of the
/// same code.
pub(super) fn gives_here(source: &Source, call: &Call, calls: &[Call]) -> Gives {
    let args = &source.code[call.open + 1..call.close];
    let what = gives(&call.chain, args);
    if what != Gives::Stored {
        return what;
    }
    // `db.prepare(TEXT).get(id)`
    let chain = calls
        .iter()
        .filter(|one| one.start == call.start && one.open <= call.open);
    let chain: Vec<&Call> = chain.collect();
    let is_put_in = chain.iter().any(|one| gives_back_a_value(source, one));
    let mut chain = chain
        .into_iter()
        .filter(|one| is_handed_a_statement(source, one));
    let is_read = !is_put_in
        && is_a_store(source, call)
        && chain.all(|one| reads_a_table(&statement(source, one)))
        && !is_of_a_cursor(source, call);
    if is_read {
        Gives::Stored
    } else {
        Gives::Unknown
    }
}

/// `db.select({ path: sql`${body.path}` })` and `db.select(db.raw('? as path', [body.path]))`.
fn gives_back_a_value(source: &Source, call: &Call) -> bool {
    static NAME: OnceLock<Option<Regex>> = OnceLock::new();
    static RAW: OnceLock<Option<Regex>> = OnceLock::new();
    static PUT: OnceLock<Option<Regex>> = OnceLock::new();
    let args = &source.code[call.open + 1..call.close];
    is_like(
        &NAME,
        r"(?i)select|column|pluck|extras|annotate|attributes|values|project",
        call.last(),
    ) && is_like(
        &RAW,
        r"(?i)\braw\w*\s*\(|\bliteral\w*\s*\(|\bvalue\s*\(|\bsql\b[^`]{0,40}`",
        args,
    ) && is_like(&PUT, r"\$\{|\?|:\w|,|\+|\b(?:literal\w*|value)\s*\(", args)
}

/// Whether what the file shows of the object of a call is a store. Nothing shown is no objection.
fn is_a_store(source: &Source, call: &Call) -> bool {
    static STORE: OnceLock<Option<Regex>> = OnceLock::new();
    static MADE: OnceLock<Option<Regex>> = OnceLock::new();
    static READ: OnceLock<Option<Regex>> = OnceLock::new();
    let own = ["this", "self", "ctx", "context", "app", "deps"];
    let mut names = call.chain.split('.').skip_while(|part| own.contains(part));
    let Some(name) = names.next().filter(|name| !name.is_empty()) else {
        return false;
    };
    let made = r"(?i)client|connect|database|data_?source|engine|\bsession(?:local|maker)?\s*\(|\bmodel|pgTable|getRepository|require\(";
    let read = r"(?i)\b(?:body|query|params|searchParams|headers|cookies|formData|json)\b";
    given(source, name, &(0..source.bare.len()))
        .iter()
        .all(|one| {
            let right = &source.bare[one.right.clone()];
            let is_nothing = matches!(right.trim(), "null" | "undefined" | "None" | "nil" | "");
            let has_one = || words(right).any(|word| is_like(&STORE, STORES, word));
            // `db.query = db.query.bind(db)` and a row of the same name are not worth a closer look.
            is_nothing || (is_like(&MADE, made, right) || has_one()) && !is_like(&READ, read, right)
        })
}

/// Whether a call takes SQL as a text, by its name or by what it is handed.
fn is_handed_a_statement(source: &Source, call: &Call) -> bool {
    static NAME: OnceLock<Option<Regex>> = OnceLock::new();
    static TEXT: OnceLock<Option<Regex>> = OnceLock::new();
    static CLASS: OnceLock<Option<Regex>> = OnceLock::new();
    let args = source.code[call.open + 1..call.close].trim();
    let name = r"(?i)^(?:\$?query(?:_?raw\w*|_?rows?\w*|_?one|_?all)?|\$?execute\w*|raw|prepare|fetch_?(?:row|one|all|val))$";
    // `session.query(Order)` names a class.
    let class = r"^[A-Z]\w*[a-z]\w*(?:\.\w+)*\s*(?:,|$)";
    if args.is_empty() || is_like(&CLASS, class, args) {
        return false;
    }
    let text = r#"(?i)^(?:\w+\s*)?["'`]{1,3}\s*(?:select|with|insert|update|delete|call|values|table|merge)\b"#;
    is_like(&NAME, name, call.last()) || is_like(&TEXT, text, &statement(source, call))
}

/// The statement that a call is handed, with the text of a name that the file gives one.
fn statement(source: &Source, call: &Call) -> String {
    let inside = call.open + 1..call.close;
    let first = parts(&source.bare[inside.clone()])[0].len();
    let first = &source.code[inside.start..inside.start + first];
    let name = first.trim();
    let is_name = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    let all: Vec<Range<usize>> = is_name
        .then(|| given(source, name, &(0..source.bare.len())))
        .into_iter()
        .flatten()
        .map(|one| one.right)
        .collect();
    match all.as_slice() {
        [one] => source.code[one.clone()].trim().to_string(),
        _ => first.trim().to_string(),
    }
}

/// Whether a statement of SQL gives back what is stored: every field comes out of a table, nothing is
/// put into it as a text and nothing it is handed is given back.
pub(super) fn reads_a_table(statement: &str) -> bool {
    static CLASS: OnceLock<Option<Regex>> = OnceLock::new();
    static START: OnceLock<Option<Regex>> = OnceLock::new();
    static FROM: OnceLock<Option<Regex>> = OnceLock::new();
    static CALLED: OnceLock<Option<Regex>> = OnceLock::new();
    static MORE: OnceLock<Option<Regex>> = OnceLock::new();
    // `session.execute(select(Order))`
    if is_like(&CLASS, r"^select\(\s*[A-Z]\w*[a-z]", statement) {
        return true;
    }
    let is_a_text = is_like(
        &START,
        r#"(?i)^(?:sql|raw|text|\w+\.sql|r)?\s*\(?["'`]{1,3}\s*select\b"#,
        statement,
    );
    let is_tagged = statement.trim_start().to_ascii_lowercase().contains("sql`");
    let is_put_in = !is_tagged && statement.contains("${") || statement.contains('+');
    let from = r#"(?i)\bfrom\s+(?:only\s+)?["`\[]?[A-Za-z_][\w.$"`\]]*\s*(\()?"#;
    let Some(from) = regex(&FROM, from).and_then(|look| look.captures(statement)) else {
        return false;
    };
    let (Some(whole), is_a_call) = (from.get(0), from.get(1).is_some()) else {
        return false;
    };
    let fields = &statement[..whole.start()];
    let hands_back = ["${", "$1", "%", "?", ":", "@", "{"];
    // A function in the place of a table, and what gives back more than the table has.
    let called = r"(?i)(?:\bjoin|\blateral|\bfrom|,)\s+(?:lateral\s+|only\s+)?[\w.]+\s*\([^)]*(?:\$|\?|%|:\w|@)";
    let more = r"(?i)\bunion\b|\breturning\b|\b(?:insert|update|delete)\b|(?:\$\d+|\?|%s|:\w+|\})(?:::\w+)?\s*\)?\s+as\s+\w";
    // `select (select 1 from files), $1 path` ends its fields later, and a function may give back
    // anything but for the ones that count or join.
    static FUNCTION: OnceLock<Option<Regex>> = OnceLock::new();
    let known = [
        "count",
        "max",
        "min",
        "sum",
        "avg",
        "lower",
        "upper",
        "trim",
        "coalesce",
        "distinct",
        "concat",
        "substring",
        "array_agg",
        "string_agg",
        "json_agg",
        "jsonb_agg",
        "json_build_object",
        "jsonb_build_object",
        "to_char",
        "date_trunc",
        "round",
        "cast",
        "sql",
        "text",
        "raw",
    ];
    let functions = regex(&FUNCTION, r"(\w+)\s*\(").into_iter();
    let mut functions = functions.flat_map(|look| look.captures_iter(fields));
    let is_whole = fields.matches('(').count()
        <= fields.matches(')').count() + usize::from(statement.starts_with(char::is_alphabetic));
    let is_plain =
        is_whole && functions.all(|hit| known.contains(&hit[1].to_ascii_lowercase().as_str()));
    is_a_text
        && is_plain
        && !is_put_in
        && !is_a_call
        && !hands_back.iter().any(|sign| fields.contains(sign))
        && !is_like(&CALLED, called, statement)
        && !is_like(&MORE, more, statement)
}

/// `cursor.fetchone()` gives back what the statement before it asked for. `true` when that one is not
/// known to read a table.
fn is_of_a_cursor(source: &Source, call: &Call) -> bool {
    let is_empty = source.bare[call.open + 1..call.close].trim().is_empty();
    if !is_empty || !call.last().to_ascii_lowercase().starts_with("fetch") {
        return false;
    }
    let object = call.chain.rsplit_once('.').map_or("", |(object, _)| object);
    let from = source
        .around(call.start)
        .first()
        .map_or(0, |f| f.range.start);
    let all = super::made::calls_in(source, &(from..call.start));
    let ran = all.iter().filter(|one| {
        let of = one.chain.rsplit_once('.');
        of.is_some_and(|(of, name)| of == object && name.starts_with("execute"))
    });
    let last = ran.max_by_key(|one| one.start);
    last.is_none_or(|one| !reads_a_table(&statement(source, one)))
}

#[cfg(test)]
mod tests {
    use super::reads_a_table;

    #[test]
    fn a_statement_reads_a_table_or_gives_back_what_it_is_handed() {
        for good in [
            "'select path from files where id = $1'",
            "\"SELECT f.path, count(*) FROM files f JOIN orders o ON o.id = f.id WHERE o.id = $1\"",
            "sql`select path from files where id = ${id}`",
            "select(File).where(File.id == id)",
            "'select path from files where id in (select id from old where n = $1)'",
        ] {
            assert!(reads_a_table(good), "{good}");
        }
        for bad in [
            "'select $1 as path'",
            "`select '${path}' as path from files`",
            "`select path from files where ${own}`",
            "'select path from files where ' + own",
            "req.body.sql",
            "LAST_FILES",
            "'select path from jsonb_to_recordset($1) as t(path text)'",
            "'select path from files, unnest($1) as t(path)'",
            "'select path from files union select $1'",
            "'insert into files (path) values ($1) returning path'",
            "'with t as (select $1 as path) select path from t'",
            "'select path from (select $1 as path) t'",
            "'select (select 1 from files), $1::text path from files'",
            "'select echo(path) from files'",
        ] {
            assert!(!reads_a_table(bad), "{bad}");
        }
    }
}
