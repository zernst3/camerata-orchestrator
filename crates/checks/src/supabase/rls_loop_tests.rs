//! The loop that switches Row Level Security on for every table of a schema: the ways to write it
//! that count, and what looks like one of them and leaves a table open. A table that such a loop
//! protects goes to a reviewer. Every other one stays critical.

use super::rls_checker::SupabaseRlsChecker;
use super::whole_reason_tests::all_files;
use crate::arch_checker::{ArchChecker, ArchViolation, RepoView};

const START: &str = "supabase/migrations/0001_start.sql";
const PROTECT: &str = "supabase/migrations/0002_protect.sql";
const AFTER: &str = "supabase/migrations/0003_after.sql";
const BOATS: &str = "create table public.boats (id int, owner_id uuid);\n";
const ON: &str = "execute format('alter table public.%I enable row level security;', t);";
const DROP: &str = "execute format('drop policy if exists \"old %I\" on public.%I;', t, t);";
const LOOP: &str = "for t in (select tablename from pg_tables where schemaname = 'public') loop";

/// The whole form: all three ways at once.
fn whole() -> String {
    block("t text;", &format!("{LOOP} {DROP} {ON} end loop;"))
}

fn block(declared: &str, body: &str) -> String {
    format!("do $$\ndeclare {declared}\nbegin\n  {body}\nend $$;\n")
}

/// Each `sql` in a migration of its own after the one that makes `public.boats`.
fn later(expected: &str, cases: &[(&'static str, String)]) {
    let cases: Vec<_> = cases
        .iter()
        .map(|(name, sql)| (*name, vec![(START, BOATS), (PROTECT, sql.as_str())]))
        .collect();
    all_files(&SupabaseRlsChecker, expected, &cases);
}

fn rows(files: &[(&str, &str)]) -> Vec<ArchViolation> {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(path, text)| ((*path).to_string(), (*text).to_string()))
        .collect();
    SupabaseRlsChecker.check(&RepoView {
        spec: "test/repo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

fn message(files: &[(&str, &str)], rule: &str) -> String {
    let rows = rows(files);
    let row = rows.iter().find(|v| v.rule_id == rule);
    row.unwrap_or_else(|| panic!("no {rule}: {rows:#?}"))
        .message
        .clone()
}

// ── What counts ─────────────────────────────────────────────────────────────────────────────

#[test]
fn the_three_ways_to_write_the_loop_count_alone_and_together() {
    let record = "r record;";
    let by_record =
        "execute format('alter table public.%I enable row level security', r.tablename);";
    let write = "execute format('create policy \"own rows\" on public.%I for select using (kind = \
                 ''open'' and owner_id = auth.uid())', t);";
    later(
        "held/critical",
        &[
            ("all three", whole()),
            (
                "brackets around the query",
                block(record, &format!("for r in (select tablename from pg_tables where schemaname = 'public') loop {by_record} end loop;")),
            ),
            (
                "brackets around a query for named tables",
                block("t text;", &format!("for t in (select tablename from pg_tables where schemaname = 'public' and tablename in ('berths', 'boats')) loop {ON} end loop;")),
            ),
            (
                "a text as the variable",
                block("t text;", &format!("for t in select tablename from pg_tables where schemaname = 'public' loop {ON} end loop;")),
            ),
            (
                "a name as the variable",
                block("t name;", &format!("{LOOP} {ON} end loop;")),
            ),
            (
                "an old policy dropped before",
                block(record, &format!("for r in select tablename from pg_tables where schemaname = 'public' loop execute format('drop policy if exists \"old\" on public.%I', r.tablename); {by_record} end loop;")),
            ),
            (
                "a policy written after",
                block("t text;", &format!("{LOOP} {ON} {write} end loop;")),
            ),
            (
                "a name put together for the policy, and a gap with a number",
                block("t text;", &format!("{LOOP} {ON} execute format('drop policy if exists %2$I on public.%1$I', t, 'own ' || t); {write} end loop;")),
            ),
            (
                "comments and line ends between the words",
                block("t text; -- the table", &format!("/* all of them */ {LOOP}\n -- first\n {DROP}\n\n{ON} /* done */ end loop;")),
            ),
            (
                "upper case",
                whole().replace("for t in", "FOR T IN").replace("select tablename", "SELECT TABLENAME").replace("alter table", "ALTER TABLE"),
            ),
        ],
    );
}

#[test]
fn the_row_names_the_block_and_the_policies_it_writes() {
    let rule = "SUPABASE-RLS-ENABLED-1";
    let said = message(&[(START, BOATS), (PROTECT, &whole())], rule);
    let place = format!("the block at {PROTECT}:1 switches it on");
    assert!(said.contains(&place), "{said}");
    assert!(!said.contains("writes policies"), "{said}");
    let open = block("t text;", &format!("{LOOP} {ON} execute format('create policy \"all\" on public.%I using (true)', t); end loop;"));
    let said = message(&[(START, BOATS), (PROTECT, &open)], rule);
    assert!(said.contains("The same block writes policies"), "{said}");
    let said = message(
        &[(START, BOATS), (PROTECT, &open)],
        "SUPABASE-RLS-NO-POLICY-1",
    );
    assert!(said.contains(&format!("at {PROTECT}:1 may")), "{said}");
}

// ── What stays critical ─────────────────────────────────────────────────────────────────────

#[test]
fn without_the_later_step_the_table_is_open() {
    all_files(
        &SupabaseRlsChecker,
        "defect/critical",
        &[("no step", vec![(START, BOATS)])],
    );
}

#[test]
fn a_table_that_is_switched_off_again_is_open() {
    let whole = whole();
    let off = "alter table public.boats disable row level security;";
    let in_a_block = format!("do $$ begin {off} end $$;");
    let same = format!("{whole}{off}");
    all_files(
        &SupabaseRlsChecker,
        "defect/critical",
        &[
            (
                "in a later migration",
                vec![(START, BOATS), (PROTECT, &whole), (AFTER, off)],
            ),
            (
                "in a later block",
                vec![(START, BOATS), (PROTECT, &whole), (AFTER, &in_a_block)],
            ),
            ("below the loop", vec![(START, BOATS), (PROTECT, &same)]),
        ],
    );
}

#[test]
fn a_loop_for_another_schema_leaves_the_table_open() {
    let yard = whole().replace("'public'", "'yard'");
    later(
        "defect/critical",
        &[
            (
                "the filter and the text",
                yard.replace("public.%I", "yard.%I"),
            ),
            ("the filter", yard),
            (
                "the text",
                whole().replace("alter table public", "alter table yard"),
            ),
            (
                "a filter in capitals",
                whole().replace("'public'", "'Public'"),
            ),
        ],
    );
}

#[test]
fn a_loop_for_named_tables_leaves_the_others_open() {
    let named =
        |list: &str| whole().replace("= 'public')", &format!("= 'public' and tablename {list})"));
    later(
        "defect/critical",
        &[
            ("another table", named("in ('berths')")),
            ("a name in capitals", named("in ('Boats')")),
            ("a name with a quote", named("in ('boats''')")),
            ("one name", named("= 'berths'")),
            ("not this one", named("not in ('boats')")),
            ("not this one by its sign", named("<> 'boats'")),
        ],
    );
}

#[test]
fn a_table_made_after_the_loop_is_open() {
    let whole = whole();
    let files = [
        (START, BOATS),
        (PROTECT, whole.as_str()),
        (AFTER, "create table public.trips (id int);"),
    ];
    let rows = rows(&files);
    let open: Vec<_> = rows
        .iter()
        .filter(|v| v.grade == crate::arch_checker::ViolationGrade::Defect)
        .map(|v| (v.object.as_deref(), v.severity))
        .collect();
    assert_eq!(open, [(Some("public.trips"), "critical")], "{rows:#?}");
    let too_early = format!("{whole}{BOATS}");
    all_files(
        &SupabaseRlsChecker,
        "defect/critical",
        &[
            ("above the table", vec![(START, &too_early)]),
            (
                "in an earlier file",
                vec![(START, &whole), (PROTECT, BOATS)],
            ),
        ],
    );
}

#[test]
fn a_loop_in_a_file_that_is_not_run_protects_nothing() {
    let whole = whole();
    let undone = format!("begin; {whole} rollback;");
    let down = format!("-- migrate:up\nselect 1;\n-- migrate:down\n{whole}");
    let mut cases: Vec<(&str, Vec<(&str, &str)>)> = [
        "supabase/migrations/down/0002_protect.sql",
        "supabase/migrations/0002_protect.down.sql",
        "supabase/tests/protect.sql",
        "supabase/seed.sql",
        "supabase/seeds/protect.sql",
    ]
    .into_iter()
    .map(|path| (path, vec![(START, BOATS), (path, whole.as_str())]))
    .collect();
    cases.push(("rolled back", vec![(START, BOATS), (PROTECT, &undone)]));
    cases.push((
        "the half that undoes",
        vec![(START, BOATS), (PROTECT, &down)],
    ));
    all_files(&SupabaseRlsChecker, "defect/critical", &cases);
}

#[test]
fn a_loop_in_a_file_that_may_not_run_counts_as_the_plain_statement_there_does() {
    let whole = whole();
    let plain = "alter table public.boats enable row level security;";
    let off = "alter table public.boats disable row level security;";
    for on in [whole.as_str(), plain] {
        // The migrations of a Supabase project are complete, so nothing beside them protects.
        all_files(
            &SupabaseRlsChecker,
            "defect/critical",
            &[(on, vec![(START, BOATS), ("notes/protect.sql", on)])],
        );
        // Without one, a reviewer asks whether that file ran.
        let start = format!("{BOATS}{off}grant all on public.boats to anon;");
        let api = (
            "package.json",
            "{\"dependencies\":{\"@supabase/supabase-js\":\"2\"}}",
        );
        let start = ("db/migrations/1_start.sql", start.as_str());
        all_files(
            &SupabaseRlsChecker,
            "review/critical",
            &[(on, vec![api, start, ("notes/protect.sql", on)])],
        );
        all_files(
            &SupabaseRlsChecker,
            "defect/critical",
            &[(on, vec![api, start])],
        );
    }
}

#[test]
fn a_loop_that_leaves_some_tables_out_protects_none() {
    let of = |body: &str| {
        block(
            "t text; r record;",
            &body.replace("LOOP", LOOP).replace("ON", ON),
        )
    };
    later(
        "defect/critical",
        &[
            ("continue", of("LOOP continue when t like 'old%'; ON end loop;")),
            ("continue below", of("LOOP ON continue when t = 'boats'; end loop;")),
            ("an if", of("LOOP if t <> 'boats' then ON end if; end loop;")),
            ("an exit", of("LOOP exit when t = 'boats'; ON end loop;")),
            ("an exit below", of("LOOP ON exit; end loop;")),
            ("a return before the loop", of("return; LOOP ON end loop;")),
            ("a handler", of("LOOP ON end loop; exception when others then null;")),
            ("a handler inside", of("LOOP begin ON exception when others then null; end; end loop;")),
            ("another filter", of("for t in (select tablename from pg_tables where schemaname = 'public' and tableowner = 'x') loop ON end loop;")),
            ("a filter behind the brackets", of("for t in (select tablename from pg_tables) where schemaname = 'public' loop ON end loop;")),
            ("a limit", of("for t in (select tablename from pg_tables where schemaname = 'public' limit 1) loop ON end loop;")),
            ("a limit behind the brackets", of("for t in (select tablename from pg_tables where schemaname = 'public') limit 1 loop ON end loop;")),
            ("without what another query finds", of("for t in (select tablename from pg_tables where schemaname = 'public') except select 'boats' loop ON end loop;")),
            ("a bracket too few", of("for t in (select tablename from pg_tables where schemaname = 'public' loop ON end loop;")),
        ],
    );
}

#[test]
fn text_that_only_looks_like_the_loop_protects_nothing() {
    let of = |body: &str| block("t text;", &body.replace("LOOP", LOOP).replace("ON", ON));
    let quoted = ON.trim_end_matches(';').replace('\'', "''");
    later(
        "defect/critical",
        &[
            ("the statement is commented out", of("LOOP -- ON\n end loop;")),
            ("the block is commented out", format!("/* {} */", whole())),
            ("each line is commented out", whole().replace('\n', "\n-- ").replacen("do", "-- do", 1)),
            ("a message", of(&format!("LOOP raise notice '{quoted}'; end loop;"))),
            ("the built text is shown", of("LOOP raise notice '%', format('alter table public.%I enable row level security;', t); end loop;")),
            ("only policies", of(&format!("LOOP {DROP} end loop;"))),
            ("a policy that names it", of("LOOP execute format('create policy \"alter table public.%I enable row level security\" on public.%I using (true)', t, t); end loop;")),
        ],
    );
}

// ── Attempts to get past it ─────────────────────────────────────────────────────────────────

#[test]
fn a_text_with_another_gap_or_value_is_not_read() {
    let on = |built: &str| {
        block(
            "t text; s text;",
            &format!("{LOOP} execute {built}; end loop;"),
        )
    };
    later(
        "defect/critical",
        &[
            ("%s for the table", on("format('alter table public.%s enable row level security', t)")),
            ("a gap for the schema", on("format('alter table %I.%I enable row level security', 'yard', t)")),
            ("%s for the schema", on("format('alter table %s.%I enable row level security', 'yard', t)")),
            ("a gap for schema and table", on("format('alter table %s enable row level security', 'public.' || t)")),
            ("a gap for the verb", on("format('alter table public.%I %s row level security', t, 'enable')")),
            ("another variable", on("format('alter table public.%I enable row level security', s)")),
            ("a text for the table", on("format('alter table public.%I enable row level security', 'berths')")),
            ("something joined to it", on("format('alter table public.%I enable row level security', t || '_old')")),
            ("one value too many", on("format('alter table public.%I enable row level security', t, t)")),
            ("a text put together", on("'alter table public.' || t || ' enable row level security'")),
            ("two texts put together", on("format('alter table public.%I ' || 'enable row level security', t)")),
            ("a function around it", on("replace(format('alter table public.%I enable row level security', t), 'enable', 'disable')")),
            ("switched off in the same text", on("format('alter table public.%I enable row level security; alter table public.%I disable row level security', t, t)")),
            ("values given apart", on("format('alter table public.%I enable row level security', t) using t")),
        ],
    );
}

#[test]
fn a_variable_that_stands_for_something_else_is_not_read() {
    let with = |declared: &str, body: &str| block(declared, &body.replace("ON", ON));
    let query = "select tablename from pg_tables where schemaname = 'public'";
    later(
        "defect/critical",
        &[
            (
                "a variable named like the column",
                with(
                    "tablename text; t text;",
                    &format!("for t in ({query}) loop ON end loop;"),
                ),
            ),
            (
                "a variable named like the filter",
                with(
                    "schemaname text; t text;",
                    &format!("for t in ({query}) loop ON end loop;"),
                ),
            ),
            (
                "declared twice",
                with(
                    "t text; t record;",
                    &format!("for t in ({query}) loop ON end loop;"),
                ),
            ),
            (
                "a whole row",
                with(
                    "t record;",
                    &format!("for t in ({query}) loop ON end loop;"),
                ),
            ),
            (
                "a list",
                with(
                    "t text[];",
                    &format!("for t in ({query}) loop ON end loop;"),
                ),
            ),
            (
                "a value from the start",
                with(
                    "t text := 'berths';",
                    &format!("for t in ({query}) loop ON end loop;"),
                ),
            ),
            (
                "not declared",
                with("s text;", &format!("for t in ({query}) loop ON end loop;")),
            ),
            (
                "another one in the loop",
                with(
                    "t text; s text;",
                    &format!("for s in ({query}) loop ON end loop;"),
                ),
            ),
            (
                "an inner one of the same name",
                with(
                    "t text;",
                    &format!("for t in ({query}) loop declare t text; begin ON end; end loop;"),
                ),
            ),
            (
                "set in the loop",
                with(
                    "t text;",
                    &format!("for t in ({query}) loop t := 'berths'; ON end loop;"),
                ),
            ),
            (
                "filled in the loop",
                with(
                    "t text;",
                    &format!("for t in ({query}) loop select 'berths' into t; ON end loop;"),
                ),
            ),
        ],
    );
}

#[test]
fn another_statement_beside_the_switch_is_read_to_its_end() {
    let beside = |statement: &str| {
        let on = "execute format('alter table public.%I enable row level security', t);";
        block("t text;", &format!("{LOOP} {on} {statement} end loop;"))
    };
    let off = "alter table public.boats disable row level security";
    let of = |text: &str| beside(&format!("execute format('{text}', t);"));
    later(
        "defect/critical",
        &[
            ("switched off after a policy", of(&format!("drop policy if exists p on public.%I; {off}"))),
            ("switched off before a policy", of(&format!("{off}; drop policy if exists p on public.%I"))),
            ("switched off by itself", of("alter table public.%I disable row level security")),
            ("a policy that must be there", of("drop policy p on public.%I")),
            ("a changed policy", of("alter policy p on public.%I using (true)")),
            ("a right", of("grant all on public.%I to anon")),
            ("no force", of("alter table public.%I no force row level security")),
            ("a gap that may hold anything", beside("execute format('drop policy if exists p on public.%s', t);")),
            ("a gap with a number that may hold anything", beside("execute format('drop policy if exists p on public.%1$s', t);")),
            ("a value that ends the quotes", beside(&format!("execute format('create policy p on public.%I using (a = ''%L'')', t, '; {off}; --');"))),
            ("a value from a function", beside("execute format('drop policy if exists p on public.%I', helper(t));")),
            ("a plain text", beside(&format!("execute 'drop policy if exists p on public.boats; {off}';"))),
            ("a call", beside("perform helper(t);")),
            ("a switch for another schema before it", block("t text;", &format!("{LOOP} execute format('alter table harbour.%I enable row level security', t); {ON} end loop;"))),
            ("a second switch for another schema", beside("execute format('alter table harbour.%I enable row level security', t);")),
            ("a second loop", beside(&format!("end loop; {LOOP} execute format('alter table public.%I disable row level security', t);"))),
            ("a loop in the loop", beside("for t in select 'boats' loop null; end loop;")),
            ("a sign in another code", beside("execute format(E'drop policy if exists p on public.%I \\x3b select 1', t);")),
        ],
    );
}

#[test]
fn comments_and_quotes_in_each_other_hide_nothing() {
    let whole = whole();
    let body = whole
        .trim_start_matches("do $$")
        .trim_end()
        .trim_end_matches("$$;");
    let inner = body
        .replace("begin\n", "begin /* /* */\n")
        .replace("\nend", " -- */\nend");
    let off = "alter table public.boats disable row level security;";
    later(
        "defect/critical",
        &[
            // PostgreSQL closes this comment only at the second `*/`, so the block does nothing.
            ("a comment in a comment", format!("do $${inner}$$;")),
            ("the loop as a text", format!("do $$ begin perform $q$ {body} $q$; end $$;")),
            ("the text in dollar quotes, with more behind it", whole.replace(DROP, &format!("execute format($q$drop policy if exists p on public.%I; {off}$q$, t);"))),
            ("the switch in dollar quotes, off in the same text", whole.replace(ON, &format!("execute format($q$alter table public.%I enable row level security; {off}$q$, t);"))),
            ("a block in another language", format!("do $f$ begin execute $q$ {whole} {off} $q$; end $f$;")),
            ("a function that nobody calls", format!("create function public.protect() returns void language plpgsql as $f${body}$f$;")),
            ("a word cut by a comment", whole.replace("execute format('alter", "exe/**/cute format('alter")),
            ("a word cut by two comments", whole.replace("execute format('alter", "exe/**//**/cute format('alter")),
        ],
    );
    let nested_tags = format!("do $a${body}$a$;");
    later("held/critical", &[("another mark", nested_tags)]);
}

// ── Which block a row names ─────────────────────────────────────────────────────────────────

#[test]
fn a_row_names_the_last_block_that_may_switch_it_on() {
    let policy =
        "do $$ begin if 1 = 1 then create policy p on public.boats using (true); end if; end $$;";
    let switch = "do $$ begin if 1 = 1 then alter table public.boats enable row level security; end if; end $$;";
    let names = |files: &[(&str, &str)], place: &str| {
        let said = message(files, "SUPABASE-RLS-ENABLED-1");
        assert!(
            said.contains(&format!("event trigger at {place}:1 may")),
            "{said}"
        );
    };
    names(&[(START, BOATS), (PROTECT, policy), (AFTER, switch)], AFTER);
    names(
        &[(START, BOATS), (PROTECT, switch), (AFTER, policy)],
        PROTECT,
    );
    names(&[(START, BOATS), (PROTECT, switch), (AFTER, switch)], AFTER);
    // With no such block, the one that may write a policy.
    names(&[(START, BOATS), (PROTECT, policy)], PROTECT);
    // A table without a policy lacks the other half.
    let on = format!("{BOATS}alter table public.boats enable row level security;");
    let files = [(START, on.as_str()), (PROTECT, policy), (AFTER, switch)];
    let said = message(&files, "SUPABASE-RLS-NO-POLICY-1");
    assert!(
        said.contains(&format!("event trigger at {PROTECT}:1 may")),
        "{said}"
    );
}
