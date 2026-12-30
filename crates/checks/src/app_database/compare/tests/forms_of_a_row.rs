//! Rows that have several forms, and what the code does with a row before the query gets it.

use super::*;

const FILES: &str = "create table things (id int, kind text not null, note text);";

fn asked(before: &str, row: &str) -> (Vec<String>, usize) {
    let code = format!("{before} supabase.from('things').insert({row});");
    let found = compared(&[FILES], &code);
    (differences(&found), found.not_compared.len())
}

const LEFT_OUT: &str = "left out things.kind (needed)";
const NOPE: &str = "column things.nope (never made)";

/// Every form is written out, and one of them has no `kind`.
#[test]
fn one_form_leaves_out_what_the_table_needs() {
    for (before, row) in [
        ("", "x ? { kind } : { note }"),
        ("", "[{ kind }, { note }]"),
        (
            "let row; if (x) row = { kind }; else row = { note };",
            "row",
        ),
        (
            "const rows = []; rows.push({ kind }); if (x) rows.push({ note });",
            "rows",
        ),
    ] {
        assert_eq!(
            asked(before, row),
            (vec![LEFT_OUT.to_string()], 0),
            "{before} {row}"
        );
    }
}

/// A condition decides, and nothing says how it goes.
#[test]
fn a_name_that_only_a_condition_gives() {
    for (before, row) in [
        ("const row = { note }; if (x) row.kind = k;", "row"),
        ("", "{ note, ...(kind && { kind }) }"),
        (
            "const rows = [{ note }]; for (const r of rows) { if (x) r.kind = k; }",
            "rows",
        ),
        (
            "let row = { note }; if (x) row = { kind }; if (!x) return;",
            "row",
        ),
        (
            "let row = { note }; if (x) { row = { kind, note }; }",
            "row",
        ),
        (
            "let row = { note }; if (!row.kind) row = { ...row, kind };",
            "row",
        ),
        (
            "let row = { note }; for (const a of b) { const next = { ...row, kind }; row = next; }",
            "row",
        ),
    ] {
        assert_eq!(asked(before, row), (vec![], 1), "{before} {row}");
    }
}

#[test]
fn a_name_that_every_form_has_in_the_end() {
    for (before, row) in [
        ("", "{ ...(x ? { kind } : { note }), kind }"),
        ("let row = null; if (x) row = { kind }; if (row)", "row"),
        ("const row = { note }; row.kind ??= k;", "row"),
        ("const row = { note }; row.kind ||= k;", "row"),
        (
            "const rows = [{ note }]; rows.forEach((r) => { r.kind = k; });",
            "rows",
        ),
        (
            "const rows = [{ note }]; for (const r of rows) { r.kind = k; }",
            "rows",
        ),
        (
            "let row = {}; if (x) row = { kind }; else if (y) row = { kind, note }; else return;",
            "row",
        ),
    ] {
        assert_eq!(asked(before, row), (vec![], 0), "{before} {row}");
    }
}

/// The same object under two names, or in a list.
#[test]
fn a_row_with_a_second_name() {
    for (before, row) in [
        ("const row = { note }; const same = row; same.kind = k;", "row"),
        ("const row = { note }; const same = row; row.kind = k;", "same"),
        ("const rows = []; const row = { note }; rows.push(row); row.kind = k;", "rows"),
        (
            "const rows = []; for (const a of b) { const row = { note }; rows.push(row); row.kind = a; }",
            "rows",
        ),
    ] {
        assert_eq!(asked(before, row), (vec![], 0), "{before} {row}");
    }
    let wrong = "const row = { kind }; const same = row; same.nope = 1;";
    assert_eq!(asked(wrong, "row"), (vec![NOPE.to_string()], 0));
}

#[test]
fn a_wrong_name_in_one_of_two_values_is_wrong() {
    let row = "let row; if (x) row = { kind, nope }; else row = { kind };";
    assert_eq!(asked(row, "row"), (vec![NOPE.to_string()], 0));
}

/// What a branch does before it leaves never gets to the code behind it.
#[test]
fn a_branch_that_leaves() {
    for leaves in ["return row;", "throw row;"] {
        let before = format!("const row = {{ kind }}; if (x) {{ row.nope = 1; {leaves} }}");
        assert_eq!(asked(&before, "row"), (vec![], 0), "{leaves}");
    }
    let each = "for (const a of b) { const row = { kind }; if (x) { row.nope = 1; continue; }";
    let code = format!("{each} supabase.from('things').insert(row); }}");
    assert_eq!(
        differences(&compared(&[FILES], &code)),
        Vec::<String>::new()
    );
    // Behind the loop it is reached.
    let after = "const row = { kind }; for (const a of b) { if (x) { row.nope = 1; break; } }";
    assert_eq!(asked(after, "row"), (vec![NOPE.to_string()], 0));
}

#[test]
fn names_that_are_taken_out_of_a_row() {
    let by_key = "Object.fromEntries(Object.entries({ kind, nope }).filter(([k]) => k !== 'nope'))";
    // Neither the wrong name nor the needed one is certain now.
    assert_eq!(asked("", by_key), (vec![], 2));
    let by_value = by_key.replace("([k]) => k !== 'nope'", "([, v]) => v !== undefined");
    assert_eq!(asked("", &by_value), (vec![NOPE.to_string()], 0));
    let taken = "let row = { kind, nope }; let nope; ({ nope, ...row } = row);";
    assert_eq!(asked(taken, "row"), (vec![], 1));
}

/// A long row of conditions costs no more than its length.
#[test]
fn many_forms_come_to_an_end() {
    let many = "x ? { kind } : ".repeat(3_000);
    let (found, _) = asked("", &format!("{many} {{ kind }}"));
    assert_eq!(found, Vec::<String>::new());
}

/// `if (isNew) insert(row); else update(row)`: what chose the form chooses the query too.
#[test]
fn a_row_that_an_insert_and_an_update_share() {
    let made = "const row = isNew ? { kind, note } : { note };";
    let both = "let row; if (isNew) row = { kind, note }; else row = { note };";
    let (insert, update) = (
        "supabase.from('things').insert(row)",
        "supabase.from('things').update(row).eq('id', 1)",
    );
    let sides = |made: &str| {
        [
            format!("{made} if (isNew) await {insert}; else await {update};"),
            format!("{made} isNew ? await {insert} : await {update};"),
            format!("{made} if (!isNew) {{ await {update}; return; }} await {insert};"),
        ]
    };
    for code in sides(made).into_iter().chain(sides(both)) {
        let found = compared(&[FILES], &code);
        assert_eq!(differences(&found), Vec::<String>::new(), "{code}");
        assert_eq!(found.not_compared.len(), 1, "{code}");
        // A wrong name is wrong in both of them.
        let wrong = code.replacen("{ kind, note }", "{ kind, nope }", 1);
        let found = compared(&[FILES], &wrong);
        assert!(!found.differences.is_empty(), "{wrong}");
    }
    // Two tables: each form is for one of them, and nothing shows which.
    let shops = "create table shops (id int, title text);";
    let code = "const row = isUser ? { title } : { kind, note };
        if (isUser) supabase.from('shops').insert(row); else supabase.from('things').insert(row);";
    let found = compared(&[FILES, shops], code);
    assert_eq!(differences(&found), Vec::<String>::new());
    assert!(!found.not_compared.is_empty());
}

/// The value before it never gets to the query.
#[test]
fn a_value_that_every_way_replaces() {
    for before in [
        "let row = { nope }; switch (x) { case 'a': row = { kind }; break; default: row = { kind, note }; }",
        "let row = { nope }; try { row = { kind }; } catch { return; }",
        "let row = { kind, nope }; { const { nope, ...rest } = row; row = rest; }",
    ] {
        assert_eq!(asked(before, "row"), (vec![], 0), "{before}");
    }
}
