//! A stored value: whether the type or a constraint of a column keeps a wrong one out. The
//! migrations are code like any other, so a line of them is proof when it stands there, belongs to
//! the column the value goes through, and no other statement takes it back
//! ([`super::column_changes`]).

use std::collections::BTreeSet;
use std::sync::OnceLock;

use regex::Regex;

use super::answers::{Answer, BarrierKind, By, Hop, Quoted, Supplier};
use super::column_changes::changes;
use super::judge::{Judge, Row};
use super::made::{all_values, As};
use super::others::plain;
use super::patterns::is_tight;
use super::source::{words, Source};
use super::suppliers::singular;
use crate::two_ends::{own_words, RepoCode};

fn regex(cell: &'static OnceLock<Option<Regex>>, text: &str) -> Option<&'static Regex> {
    cell.get_or_init(|| Regex::new(text).ok()).as_ref()
}

/// A line of SQL without its comment and its texts: `text default 'uuid' -- a uuid` limits nothing.
fn bare(quote: &str) -> String {
    let mut out = String::new();
    for line in quote.lines() {
        let line = line.split("--").next().unwrap_or_default();
        out.extend(line.split('\'').step_by(2));
        out.push('\n');
    }
    out
}

/// A column as it is quoted.
struct Column {
    /// Without case and `_`.
    name: String,
    /// What stands behind the name.
    definition: String,
}

/// The column a quote is about. Of several columns it is the last one: the type of a column beside
/// it says nothing about it.
fn column_of(quote: &str) -> Option<Column> {
    static TABLE: OnceLock<Option<Regex>> = OnceLock::new();
    static NAME: OnceLock<Option<Regex>> = OnceLock::new();
    static CONSTRAINT: OnceLock<Option<Regex>> = OnceLock::new();
    let table = regex(
        &TABLE,
        r#"(?is)^\s*(?:create\s+table\s[^(]*\(|alter\s+table\s+(?:if\s+exists\s+)?(?:only\s+)?[\w."`]+)"#,
    )?;
    let name = regex(
        &NAME,
        r#"(?i)^\W*(?:add\s+(?:column\s+)?(?:if\s+not\s+exists\s+)?|alter\s+(?:column\s+)?)?["`]?(\w+)"#,
    )?;
    let constraint = regex(
        &CONSTRAINT,
        r#"(?i)^\W*(?:add\s+)?(?:constraint\s+["`]?\w+["`]?\s+)?check\s*\(\W*(\w+)"#,
    )?;
    let quote = bare(quote);
    let columns = table.replace(&quote, "");
    let mut parts = vec![String::new()];
    let mut depth = 0i32;
    for c in columns.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        // A constraint may go on in the next line.
        if (c == '\n' || c == ',') && depth <= 0 {
            parts.push(String::new());
            continue;
        }
        if let Some(part) = parts.last_mut() {
            part.push(c);
        }
    }
    let last = parts
        .into_iter()
        .rev()
        .find(|part| part.chars().any(char::is_alphanumeric))?;
    // A constraint of the table is about the column in it.
    if let Some(of) = constraint.captures(&last).and_then(|hit| hit.get(1)) {
        return Some(Column {
            name: plain(of.as_str()),
            definition: last.clone(),
        });
    }
    let name = name.captures(&last)?.get(1)?;
    Some(Column {
        name: plain(name.as_str()),
        definition: last[name.end()..].to_string(),
    })
}

/// What stands in the brackets of the first `check (...)`.
fn check_of(definition: &str) -> Option<&str> {
    static CHECK: OnceLock<Option<Regex>> = OnceLock::new();
    let start = regex(&CHECK, r"(?i)\bcheck\s*\(")?.find(definition)?.end();
    let mut depth = 0i32;
    let end = definition[start..].char_indices().find(|(_, c)| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        depth < 0
    });
    end.map(|(end, _)| &definition[start..start + end])
}

/// Whether a constraint says which values the column may have: a list, a pattern or numbers. That
/// it isn't empty or isn't too long says nothing about what stands in it.
fn check_limits(column: &Column, quote: &str) -> bool {
    static LOOKS: OnceLock<Option<Regex>> = OnceLock::new();
    static LOOSE: OnceLock<Option<Regex>> = OnceLock::new();
    static ALONE: OnceLock<Option<Regex>> = OnceLock::new();
    let looks = regex(
        &LOOKS,
        r#"(?i)(\w+)["`\s]*(?:::\s*\w+\s*)?(?:\bin\s*\(|~|\bsimilar\s+to\b|(?:<=?|>=?|=)\s*-?\d|\bbetween\s+-?\d)"#,
    );
    let loose = regex(
        &LOOSE,
        r"(?i)\bor\b|\bnot\s+valid\b|\d\s*::\s*(?:text|varchar|char)",
    );
    // `((order_number)::text ~ '...')`, as a database writes it down. The brackets of a call stay.
    let alone = regex(
        &ALONE,
        r#"(?i)(^|[^\w\s]\s*|\band\s+)\(\s*["`]?(\w+)["`]?\s*\)"#,
    );
    let (Some(check), Some(alone)) = (check_of(&column.definition), alone) else {
        return false;
    };
    let check = &*alone.replace_all(check, "$1$2");
    let is_loose = loose.is_none_or(|l| l.is_match(check) || l.is_match(&column.definition));
    let mut hits = looks
        .into_iter()
        .flat_map(|looks| looks.captures_iter(check));
    !is_loose && holds_the_whole(quote) && hits.any(|hit| plain(&hit[1]) == column.name)
}

/// Whether every pattern in a line of SQL holds a whole value: `~ '.'` takes any text with a sign.
fn holds_the_whole(quote: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let quote: String = quote
        .lines()
        .filter_map(|line| line.split("--").next())
        .collect();
    let look = r"(?i)(~\*?|\bsimilar\s+to\b)\s*(?:e\s*)?('[^']*')?";
    let find = regex(&FIND, look).into_iter();
    let mut all = find.flat_map(|find| find.captures_iter(&quote));
    all.all(|hit| match hit.get(2) {
        Some(text) if hit[1].starts_with('~') => is_tight(text.as_str(), false),
        Some(text) => !text.as_str().contains(['%', '_']),
        None => false,
    })
}

/// The type of a column, by the word that names it: `uuid` of `uuid not null`, of `type uuid using
/// x` and of `uuid('order_number')`, `UUIDField` of `models.UUIDField(default=...)`. A default, a
/// reference and a value made by the database say nothing about what else fits in.
fn type_of(definition: &str) -> Option<String> {
    static SETS: OnceLock<Option<Regex>> = OnceLock::new();
    static WRAPS: OnceLock<Option<Regex>> = OnceLock::new();
    static CHAIN: OnceLock<Option<Regex>> = OnceLock::new();
    let sets = regex(&SETS, r"(?i)^(?:(?:set\s+data\s+)?type|mapped)\b\s*\[?\s*")?;
    // What SQLAlchemy writes around a type. A name of its own may stand before it.
    let wraps = regex(
        &WRAPS,
        r"^(?:\w+\.)*(?:Column|mapped_column)\s*\(\s*(?:\x22[^\x22]*\x22\s*,)?\s*,?\s*",
    )?;
    let chain = regex(&CHAIN, r"^\w+(?:\.\w+)*")?;
    let own = definition.trim_start_matches(|c: char| c.is_whitespace() || "\"`:=]".contains(c));
    let own = sets.replace(own, "");
    let own = wraps.replace(&own, "");
    let name = chain.find(&own)?.as_str();
    // `Column(default=...)` names no type.
    let is_a_setting = own[name.len()..].trim_start().starts_with('=');
    (!is_a_setting).then(|| name.rsplit('.').next().unwrap_or(name).to_string())
}

/// Whether the type of the column refuses free text.
fn type_limits(column: &Column) -> bool {
    static LIMITS: OnceLock<Option<Regex>> = OnceLock::new();
    static NATIVE: OnceLock<Option<Regex>> = OnceLock::new();
    let limits = regex(
        &LIMITS,
        r"(?ix)^(?:uuid | (?:small|big|tiny|medium)?int(?:eger)?[248]? | (?:small|big)?serial | bool(?:ean)?
          | date(?:time)? | time | timestamp(?:tz)? | numeric | decimal | real | double | float[48]?
          | uniqueidentifier | \w*enum | (?:uuid|(?:small|big|positive|positivebig)*(?:integer|int)
          |boolean|date|datetime|time|decimal|float)field)$",
    );
    // `order_number String @db.Uuid`
    let native = regex(
        &NATIVE,
        r"@db\.(?:Uuid|UniqueIdentifier|\w*Int|Date\w*|Decimal)\b",
    );
    let has_limit = |name: &str| limits.is_some_and(|limits| limits.is_match(name));
    type_of(&column.definition).is_some_and(|name| has_limit(&name))
        || native.is_some_and(|native| native.is_match(&column.definition))
}

/// Whether the quoted column has a type or a constraint that refuses free text.
#[cfg(test)]
fn limits(quote: &str) -> bool {
    column_of(quote).is_some_and(|column| type_limits(&column) || check_limits(&column, quote))
}

/// SQLite takes any text in a column of any type, unless the table is strict.
fn takes_any_type(repo: &RepoCode, statement: &str) -> bool {
    let lower = statement.to_ascii_lowercase();
    let is_strict = lower.trim_end_matches([';', ' ', '\n']).ends_with("strict");
    let is_sqlite = |text: &str| {
        ["sqlite", "libsql", "D1Database"]
            .iter()
            .any(|word| text.contains(word))
    };
    let mut files = repo.files.iter();
    !is_strict && files.any(|(path, text)| super::suppliers::runs(path) && is_sqlite(text))
}

/// Whether the quoted column keeps wrong values out of the table it stands in.
fn holds(judge: &Judge<'_>, at: &Quoted) -> bool {
    let Some(column) = column_of(&at.quote) else {
        return false;
    };
    check_limits(&column, &at.quote)
        || type_limits(&column)
            && crate::two_ends::out_of_room(judge.code, &at.path).is_some_and(|(repo, _)| {
                let table = table_around(judge, at).map(|(_, whole)| whole);
                !takes_any_type(repo, &table.unwrap_or_default())
            })
}

/// The head and the whole of the table that the quoted lines stand in: a statement of SQL, or a
/// model of another schema.
fn table_around(judge: &Judge<'_>, at: &Quoted) -> Option<(String, String)> {
    let (source, quote) = judge.stands(at)?;
    let end = quote.end.max(1) - 1;
    if at.path.ends_with(".sql") {
        let from = source.bare[..end].rfind(';').map_or(0, |at| at + 1);
        let to = source.bare[end..]
            .find(';')
            .map_or(source.bare.len(), |n| end + n);
        let whole = source.code[from..to].to_string();
        return Some((whole.clone(), whole));
    }
    if at.path.ends_with(".py") {
        return class_around(&source, end);
    }
    let line = source.line_range(source.line(end)).start;
    let around = source
        .pairs
        .iter()
        .filter(|p| p.open < line && line < p.close && source.bare[p.open..].starts_with('{'));
    let block = around.max_by_key(|p| p.open)?;
    let before = &source.code[..block.open];
    let start = before.rfind(['}', ';']).map_or(0, |at| at + 1);
    let whole = &source.code[block.open..block.close];
    // `@@map("orders")` gives a model the name of its table.
    let map = whole
        .lines()
        .find(|line| line.trim_start().starts_with("@@map"));
    let head = format!(
        "{} {}",
        &source.code[start..block.open],
        map.unwrap_or_default()
    );
    Some((head, whole.to_string()))
}

/// The class of a Python model, with the line that gives its table a name.
fn class_around(source: &Source, at: usize) -> Option<(String, String)> {
    let line = source.line(at);
    let text = |n: usize| &source.code[source.line_range(n)];
    let is_class = |n: &usize| text(*n).trim_start().starts_with("class ");
    let start = (1..line).rev().find(is_class)?;
    let last = source.line(source.code.len());
    let is_next = |n: &usize| !text(*n).trim().is_empty() && !text(*n).starts_with([' ', '\t']);
    let end = (line + 1..=last).find(is_next).unwrap_or(last + 1);
    let lines: Vec<&str> = (start..end).map(text).collect();
    let mut names = lines.iter().map(|line| line.trim_start());
    let name = names.find(|l| l.starts_with("__tablename__") || l.starts_with("db_table"));
    let class = text(start).trim_start().trim_start_matches("class ");
    let class = class.split(['(', ':']).next().unwrap_or(class);
    Some((
        format!("{class} {}", name.unwrap_or_default()),
        lines.join("\n"),
    ))
}

/// Whether `text` has the table `name` in it, in any spelling.
pub(super) fn names_table(text: &str, name: &str) -> bool {
    let wanted = plain(name.trim().rsplit('.').next().unwrap_or(name));
    let one = singular(&wanted);
    words(text)
        .map(plain)
        .any(|word| word == wanted || word == one)
}

/// Whether the quoted column belongs to `table`.
fn is_of(judge: &Judge<'_>, table: &Hop, at: &Quoted) -> bool {
    static HEAD: OnceLock<Option<Regex>> = OnceLock::new();
    let Some((head, _)) = table_around(judge, at) else {
        return false;
    };
    if !at.path.ends_with(".sql") {
        return names_table(&head, &table.name);
    }
    let of = regex(
        &HEAD,
        r#"(?i)\b(?:create|alter)\s+(?:\w+\s+){0,2}?table\s+(?:if\s+(?:not\s+)?exists\s+)?(?:only\s+)?([\w."`]+)"#,
    );
    let of = of.and_then(|of| of.captures(&head));
    let name = |name: &str| {
        let own = name.trim().rsplit('.').next().unwrap_or(name);
        plain(own.trim_matches(['"', '`']))
    };
    of.is_some_and(|of| name(&of[1]) == name(&table.name))
}

/// The table on the way whose column `at` is quoted from.
fn table_of<'h>(judge: &Judge<'_>, hops: &'h [Hop], at: &Quoted) -> Option<&'h Hop> {
    hops.iter()
        .find(|hop| hop.kind == By::Table && is_of(judge, hop, at))
}

/// The places of an answer that are said to be such a column, with whom each stands behind.
fn quoted(answer: &Answer) -> impl Iterator<Item = (&Supplier, &Quoted)> {
    answer.suppliers.iter().flat_map(|supplier| {
        let columns = supplier.between.iter();
        columns
            .filter(|b| b.kind == BarrierKind::Column)
            .map(move |b| (supplier, &b.at))
    })
}

/// Every name in a value: `data` and `ordernumber` for `data.order_number`.
fn names_in(values: BTreeSet<String>) -> BTreeSet<String> {
    values
        .iter()
        .flat_map(|value| value.split('.').map(plain))
        .collect()
}

/// Whether the value of the finding goes through the column `name`: the reported code uses a value
/// of that name, or, when it has none of the names the supplier writes, the supplier writes it.
fn is_the_one(judge: &Judge<'_>, name: &str, supplier: &Supplier, rows: &[&Row]) -> bool {
    let written: BTreeSet<String> = words(&supplier.at.quote).map(plain).collect();
    rows.iter().all(|row| {
        let used = judge
            .source(&row.path)
            .map_or_else(BTreeSet::new, |source| {
                let line = source.line_range(row.line);
                names_in(all_values(
                    &source,
                    &source.statement(line.end.max(1) - 1),
                    As::Use,
                ))
            });
        used.contains(name) || written.contains(name) && used.is_disjoint(&written)
    })
}

/// Whether a column of the table `hop` keeps wrong values out for every supplier of the answer. Who
/// writes to it doesn't matter then.
pub(super) fn holds_for_all(judge: &Judge<'_>, answer: &Answer, hop: &Hop) -> bool {
    hop.kind == By::Table
        && !answer.suppliers.is_empty()
        && answer.suppliers.iter().all(|s| {
            s.between.iter().any(|b| {
                b.kind == BarrierKind::Column && holds(judge, &b.at) && is_of(judge, hop, &b.at)
            })
        })
}

/// What the columns an answer names still lack.
pub(super) fn lacking(judge: &Judge<'_>, answer: &Answer, rows: &[&Row]) -> Vec<String> {
    let mut lacks = Vec::new();
    for (supplier, at) in quoted(answer) {
        let shown = format!("{} line {}", own_words(&at.path), at.line);
        let Some(column) = column_of(&at.quote).filter(|_| holds(judge, at)) else {
            lacks.push(format!(
                "{shown} is said to be a column that keeps wrong values out, and the quoted code has \
                 no type or constraint that does; a text column takes anything, one that is only \
                 not empty or not too long too, and SQLite in every type"
            ));
            continue;
        };
        let Some(table) = table_of(judge, &answer.reached_by, at) else {
            lacks.push(format!(
                "{shown} is a column, and `reached_by` names no table it belongs to"
            ));
            continue;
        };
        if !is_the_one(judge, &column.name, supplier, rows) {
            lacks.push(format!(
                "{shown} is another column than the one the value of the finding goes through"
            ));
            continue;
        }
        let mut passed: Vec<_> = answer
            .not_suppliers
            .iter()
            .filter(|n| !n.why.trim().is_empty())
            .collect();
        for change in changes(judge, table.name.trim(), &column.name, at) {
            // Each reason is for one statement.
            let near = passed.iter().position(|n| {
                n.path == change.path && n.line.abs_diff(change.line) <= super::judge::NEAR
            });
            if let Some(near) = near {
                passed.remove(near);
                continue;
            }
            if quoted(answer)
                .any(|(_, q)| q.path == change.path && q.lines().contains(&change.line))
            {
                continue;
            }
            lacks.push(format!(
                "{} line {} changes the table `{}` and may take back what {shown} says; read it, \
                 and quote it as the column when it counts, or name it in `not_suppliers` with the \
                 reason when the limit stays",
                own_words(&change.path),
                change.line,
                own_words(&table.name)
            ));
        }
    }
    lacks
}

#[cfg(test)]
mod tests {
    use super::{column_of, limits};

    #[test]
    fn only_a_type_or_a_constraint_keeps_a_wrong_value_out() {
        for quote in [
            "id uuid not null",
            "\"order_id\" UUID references orders (id)",
            "alter column id type bigint",
            "check (kind in ('a', 'b'))",
            "id String @id @db.Uuid",
            "status order_status_enum",
            "status: statusEnum('status').notNull()",
            "create table orders (id text, kind uuid not null);",
            "alter table orders add column kind uuid",
            "kind text check (\n  kind in ('a', 'b')\n)",
            "order_number text check (order_number ~ '^[0-9]+$')",
            "constraint n check (n >= 0 and n < 10)",
            "order_number text check (((order_number)::text ~ '^a$'))",
        ] {
            assert!(limits(quote), "{quote}");
        }
        for quote in [
            "id text not null",
            "id text default 'uuid'",
            "id text -- a uuid",
            "name varchar(200)",
            "checked_by text",
            // The type of the column beside it.
            "id uuid primary key,\n  order_number text not null",
            "create table orders (id uuid primary key, order_number text);",
            // Not empty, not too long, not one of a list, or something else as well.
            "order_number text check (order_number <> '')",
            "order_number text check (char_length(order_number) < 200)",
            "order_number text check (length (order_number) in (4))",
            "order_number text check (order_number not in ('a'))",
            "order_number text check (order_number !~ 'a')",
            "order_number text check (order_number ~ '.')",
            "order_number text check (order_number ~ '^a|b$')",
            "order_number text check (order_number similar to '%')",
            "order_number text check (order_number > 0::text)",
            "order_number text check (kind in ('a') or true)",
            "order_number text check (kind in ('a'))",
            "add constraint n check (n in ('a')) not valid",
            // A name is no type.
            "uuid text not null",
            // Only the code knows the list.
            "orderNumber: text('order_number', { enum: ['a', 'b'] })",
        ] {
            assert!(!limits(quote), "{quote}");
        }
    }

    #[test]
    fn a_quote_names_its_column_in_every_form() {
        for quote in [
            "order_number uuid not null,",
            "orderNumber: uuid('order_number')",
            "alter table orders add column if not exists order_number uuid;",
            "alter table public.orders\n  alter column order_number type uuid;",
            "create table orders (\n  id bigint,\n  \"order_number\" uuid\n);",
            "add constraint a_list check (order_number in ('a'))",
        ] {
            let column = column_of(quote).map(|column| column.name);
            assert_eq!(column.as_deref(), Some("ordernumber"), "{quote}");
        }
    }
}
