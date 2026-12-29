//! Whether code that a migration runs, a `DO` block or a function, may make a table, a view, a
//! function or a column in a way that is not read.

use camerata_api_types::app_database::Hides;

use crate::app_database::words;

/// What `create` makes that a query may ask for.
const KINDS: &[&str] = &[
    "extension",
    "foreign",
    "function",
    "materialized",
    "procedure",
    "recursive",
    "schema",
    "table",
    "view",
];

/// What `add` puts on a table without a new column.
const RULES: &[&str] = &[
    "check",
    "constraint",
    "exclude",
    "foreign",
    "generated",
    "not",
    "primary",
    "table",
    "unique",
    "value",
];

/// What has a name that no query asks for: `alter index a rename to b`.
const NOT_ASKED: &[&str] = &[
    "index",
    "policy",
    "publication",
    "role",
    "sequence",
    "trigger",
    "type",
];

/// What the code may make that no list has.
pub(super) fn hides(code: &str) -> Hides {
    let code = code.to_lowercase();
    if !makes_something(&code) {
        return Hides::Nothing;
    }
    let is_built = code.contains("execute") && (code.contains('%') || code.contains("||"));
    // Only a name that is put together may be any name. One that is written out is that one, also
    // when other parts of the text are filled in: `format('create function next_no() ... %s', x)`.
    let Some(made) = written_names(&code) else {
        return match is_built {
            true => Hides::Everything,
            false => Hides::Names(words(&code)),
        };
    };
    let only_functions = made.iter().all(|(kind, _)| is_function(kind));
    let names = made.into_iter().map(|(_, name)| name).collect();
    match only_functions {
        true => Hides::Functions(names),
        false => Hides::Names(names),
    }
}

/// The rules that the code may put on a column and that no list has: `add constraint`, `set not
/// null`, a unique index.
pub(super) fn hidden_rules(code: &str) -> Option<Hides> {
    let code = code.to_lowercase();
    let changes = code.contains("alter table") || code.contains("create unique index");
    let rules = ["unique", "primary key", "foreign key", "not null"];
    if !changes || !rules.iter().any(|rule| code.contains(rule)) {
        return None;
    }
    // Which column it is, is put together too: `unique (%I)`, `alter column %I set not null`.
    let is_any = [
        "(%",
        "column %",
        "column ' ||",
        "(' ||",
        "column '||",
        "('||",
    ];
    Some(Hides::Rules(
        match is_any.iter().any(|s| code.contains(s)) {
            true => Vec::new(),
            false => words(&code),
        },
    ))
}

fn is_function(kind: &str) -> bool {
    matches!(kind, "function" | "procedure")
}

/// Words that may stand between what is made and its name.
const BETWEEN: &[&str] = &["if", "not", "exists", "column", "only"];

/// What the text makes, each with its kind and its name. `None` when a name is not written out, or
/// something is made in a way that names nothing.
fn written_names(code: &str) -> Option<Vec<(&str, String)>> {
    let mut found = Vec::new();
    let mut rest = code;
    // What the last `alter` is about.
    let mut altered = "";
    while let Some((word, after)) = next_word(rest) {
        rest = after;
        if word == "alter" {
            altered = next_word(after).map_or("", |(kind, _)| kind);
        }
        let kind = match word {
            "create" => match made(after) {
                // Nobody says what it creates.
                Some(("extension", _)) => return None,
                Some((kind, after)) => {
                    rest = after;
                    kind
                }
                None => continue,
            },
            "add" if next_word(after).is_some_and(|(next, _)| !RULES.contains(&next)) => "column",
            // `rename constraint a to b` changes no name that a query asks for.
            "rename" if next_word(after).is_some_and(|(next, _)| next == "constraint") => continue,
            "rename" if NOT_ASKED.contains(&altered) => continue,
            // `add %I uuid`: no word follows at all.
            "add" if after.trim_start().starts_with(['%', '\'']) => return None,
            "rename" | "inherit" | "import" => return None,
            _ => continue,
        };
        let mut name = rest.trim_start();
        while let Some((word, after)) = next_word(name) {
            if !BETWEEN.contains(&word) || !name.starts_with(word) {
                break;
            }
            name = after.trim_start();
        }
        let is_part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '"' | '$');
        let end = name.find(|c| !is_part(c)).unwrap_or(name.len());
        let (own, next) = name.split_at(end);
        // `'create table orders_' || year`, `create table %I`
        let goes_on = next.starts_with(['%', '\'', '|']);
        let last = own.rsplit('.').next().unwrap_or_default().trim_matches('"');
        if goes_on || last.is_empty() {
            return None;
        }
        found.push((kind, last.to_string()));
        rest = next;
    }
    Some(found)
}

/// What stands after `create`, when a query may ask for it.
fn made(after: &str) -> Option<(&str, &str)> {
    let mut rest = after;
    loop {
        let (word, after) = next_word(rest)?;
        rest = after;
        match word {
            "or" | "replace" | "unlogged" | "materialized" | "recursive" | "foreign" => {}
            _ => return KINDS.contains(&word).then_some((word, rest)),
        }
    }
}

/// The next word with what follows it.
fn next_word(text: &str) -> Option<(&str, &str)> {
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let start = text.find(is_part)?;
    let word = &text[start..];
    let end = word.find(|c| !is_part(c)).unwrap_or(word.len());
    Some(word.split_at(end))
}

fn makes_something(code: &str) -> bool {
    let is_sign = |c: char| !(c.is_alphanumeric() || matches!(c, '_' | '%'));
    let said: Vec<&str> = code.split(is_sign).filter(|w| !w.is_empty()).collect();
    let changes_a_table = said.windows(2).any(|two| two == ["alter", "table"]);
    (0..said.len()).any(|at| match (said[at], &said[at + 1..]) {
        ("create", ["or", "replace", kind, ..] | ["unlogged", kind, ..] | [kind, ..]) => {
            KINDS.contains(kind)
        }
        ("add", [what, ..]) => changes_a_table && !RULES.contains(what),
        ("rename", ["constraint", ..]) => false,
        ("rename", _) => {
            let altered = said[..at].iter().rposition(|word| *word == "alter");
            !altered.is_some_and(|alter| NOT_ASKED.contains(&said[alter + 1]))
        }
        ("inherit", _) => true,
        ("set", ["schema", ..]) | ("import", ["foreign", ..]) => true,
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_that_only_sets_rules_and_rights_hides_nothing() {
        for code in [
            "execute format('alter table %I enable row level security', t)",
            "execute format('create policy %I on %I for select using (true)', p, t)",
            "execute format('create trigger touch before update on %I execute function touch()', t)",
            "alter table orders add constraint total_positive check (total >= 0)",
            "execute format('alter table %I add constraint %I check (true)', t, c)",
            "execute 'alter publication supabase_realtime add table orders'",
            "update orders set total = 1",
        ] {
            assert_eq!(hides(code), Hides::Nothing, "{code}");
        }
    }

    #[test]
    fn a_built_rule_hides_rules_only() {
        let rename = "execute format('alter table %I.%I rename constraint %I to %I', s, t, a, b)";
        assert_eq!(
            (hides(rename), hidden_rules(rename)),
            (Hides::Nothing, None)
        );
        let index = "execute format('alter index %I.%I rename to %I', s, a, b)";
        assert_eq!(hides(index), Hides::Nothing);
        let any = "execute format('alter table %I add constraint %I unique (%I)', t, n, c)";
        assert_eq!(hides(any), Hides::Nothing);
        assert_eq!(hidden_rules(any), Some(Hides::Rules(Vec::new())));
        let one = "execute format('alter table %I alter column team_id set not null', t)";
        let Some(Hides::Rules(names)) = hidden_rules(one) else {
            panic!("a rule");
        };
        assert!(names.contains(&"team_id".to_string()));
    }

    #[test]
    fn a_name_that_is_built_may_be_any_name() {
        for code in [
            "execute format('alter table %I add %I uuid', t, c)",
            "execute format('alter table orders add column if not exists %I uuid', c)",
            "execute 'create table ' || name || ' (id int)'",
            "execute 'create table orders_' || year || ' (id int)'",
            "execute format('create table %I.orders_%s (id int)', s, y)",
            "execute format('alter table orders rename note to %I', c)",
            "execute format('create function one() returns int as $f$ select %s $f$', n); \
             execute format('create view %I as select 1', v)",
        ] {
            assert_eq!(hides(code), Hides::Everything, "{code}");
        }
    }

    #[test]
    fn a_name_that_is_written_out_hides_itself() {
        let found = hides("begin alter table orders add column Note text; end");
        let Hides::Names(names) = found else {
            panic!("{found:?}");
        };
        assert!(names.contains(&"note".to_string()));
        assert!(!names.contains(&"total".to_string()));
    }

    #[test]
    fn a_name_that_is_written_out_in_a_built_text_hides_itself_only() {
        let column = "execute format('alter table %I add column if not exists tenant_id uuid', t)";
        let Hides::Names(names) = hides(column) else {
            panic!("{:?}", hides(column));
        };
        assert!(names.contains(&"tenant_id".to_string()));
        assert!(!names.contains(&"note".to_string()));
        let function = "execute format('create or replace function \"jobs\".next_no(kind text) \
             returns int as $f$ select %s $f$', columns)";
        let expected = Hides::Functions(vec!["next_no".to_string()]);
        assert_eq!(hides(function), expected);
    }
}
