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

/// What the code may make that no list has.
pub(super) fn hides(code: &str) -> Hides {
    let code = code.to_lowercase();
    if !makes_something(&code) {
        return Hides::Nothing;
    }
    let is_built = code.contains("execute") && (code.contains('%') || code.contains("||"));
    if is_built {
        Hides::Everything
    } else {
        Hides::Names(words(&code))
    }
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
        ("rename" | "inherit", _) => true,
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
    fn a_name_that_is_built_may_be_any_name() {
        for code in [
            "execute format('alter table %I add column tenant_id uuid', t)",
            "execute format('alter table %I add %I uuid', t, c)",
            "execute 'create table ' || name || ' (id int)'",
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
}
