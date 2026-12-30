//! Who can call a function after the statements in a `DO` block, after a move and in a database
//! without Supabase. A right that is given counts wherever it stands. One that is taken counts only
//! when the statement surely ran.

use super::function_flow_tests::{all, files_say, made, rows, sql_says, word};
use super::search_path_checker::SupabaseFnSearchPathChecker;

const BODY: &str = "begin delete from invoices where id = p_id; end;";
const TAKE: &str =
    "revoke execute on function public.f(uuid, text) from public, anon, authenticated;";
const GIVE: &str = "grant execute on function public.f(uuid, text) to anon;";

fn f() -> String {
    made(BODY)
}

/// The function with its rights taken away, and then a block with this body.
fn closed_then(block: &str) -> &'static str {
    sql_says(&format!("{}{TAKE}\ndo $x$ {block} $x$;", f()))
}

/// The function as it was made, and then a block with this body.
fn open_then(block: &str) -> &'static str {
    sql_says(&format!("{}do $x$ {block} $x$;", f()))
}

#[test]
fn a_right_that_a_block_may_give_counts() {
    let each = |list: &str, text: &str| {
        format!(
            "declare r text; begin foreach r in array array[{list}] loop execute \
             format('{text}', r); end loop; end"
        )
    };
    let picked = |schema: &str| {
        format!(
            "declare r record; begin for r in select p.proname from pg_proc p join pg_namespace n on \
             n.oid = p.pronamespace where n.nspname = '{schema}' loop execute \
             format('grant execute on function {schema}.%I to anon', r.proname); end loop; end"
        )
    };
    all(
        closed_then,
        &[
            ("begin null; end", "quiet"),
            (&format!("begin {GIVE} end"), "fault"),
            (&format!("begin if current_user = 'ci' then {GIVE} end if; end"), "fault"),
            (&format!("begin execute '{GIVE}'; end"), "fault"),
            ("begin execute 'grant execute on function public.f(uuid, text) to ' || 'anon'; end", "fault"),
            (&each("'f'", "grant execute on function public.%I to anon"), "fault"),
            (&each("'anon'", "grant execute on function public.f(uuid, text) to %I"), "fault"),
            (&each("'anon'", "grant execute on function public.f(uuid, text) to service_role, %I"), "fault"),
            (&each("'service_role'", "grant execute on function public.f(uuid, text) to %I"), "quiet"),
            // Nothing says which roles it means.
            (&each("current_user", "grant execute on function public.f(uuid, text) to %I"), "fault"),
            (&each("'f'", "grant execute on function app.%I to anon"), "quiet"),
            (&each("'f'", "grant execute on function public.%I to service_role"), "quiet"),
            (&each("'f'", "grant usage on sequence public.%I to anon"), "quiet"),
            (&picked("public"), "fault"),
            (&picked("app"), "quiet"),
            ("begin grant usage on schema public to anon; end", "quiet"),
            ("begin execute 'revoke grant option for execute on function public.f(uuid, text) from anon'; end", "quiet"),
        ],
    );
}

/// It is held for a reviewer when the block surely takes the right away, and a fault as long as it
/// only may.
#[test]
fn a_right_that_a_block_takes_away_is_gone_only_for_sure() {
    all(
        open_then,
        &[
            ("begin null; end", "fault"),
            (&format!("begin {TAKE} end"), "held"),
            (&format!("declare n int; begin n := 1; {TAKE} end"), "held"),
            (&format!("declare begin {TAKE} end"), "held"),
            (&format!("<<one>> begin {TAKE} end"), "held"),
            (&format!("begin begin {TAKE} end; end"), "held"),
            (&format!("begin execute '{TAKE}'; end"), "held"),
            (&format!("begin if true then null; end if; {TAKE} end"), "held"),
            (&format!("begin if true then null; else null; end if; {TAKE} end"), "held"),
            (&format!("begin case when true then null; else null; end case; {TAKE} end"), "held"),
            (&format!("begin for i in 1..2 loop null; end loop; {TAKE} end"), "held"),
            (&format!("begin loop null; end loop; {TAKE} end"), "held"),
            (&format!("begin if current_user = 'ci' then {TAKE} end if; end"), "fault"),
            (&format!("begin if true then null; else {TAKE} end if; end"), "fault"),
            (&format!("begin case when current_user = 'ci' then {TAKE} end case; end"), "fault"),
            (&format!("begin for i in 1..0 loop {TAKE} end loop; end"), "fault"),
            (&format!("begin loop {TAKE} end loop; end"), "fault"),
            (&format!("begin return; {TAKE} end"), "fault"),
            (&format!("begin {TAKE} rollback; end"), "fault"),
            (&format!("begin {TAKE} exception when others then null; end"), "fault"),
            (&format!("begin raise notice '{TAKE}'; end"), "fault"),
            (&format!("begin if current_user = 'ci' then return; end if; {TAKE} end"), "fault"),
            (&format!("begin if true then {TAKE} end if; {TAKE} end"), "held"),
            (&format!("begin execute case when current_user = 'ci' then '{TAKE}' end; end"), "fault"),
            // A comment ends where PostgreSQL ends it.
            (&format!("begin /* one */ {TAKE} end"), "held"),
            (&format!("begin /* one /* two */ {TAKE} */ end"), "fault"),
            // A name without a schema is found through the search path.
            ("begin revoke execute on function f(uuid, text) from public, anon, authenticated; end", "held"),
            ("begin set search_path = app; revoke execute on function f(uuid, text) from public, anon, authenticated; end", "fault"),
            (&format!("begin set search_path = app; {TAKE} end"), "held"),
        ],
    );
    let undone = format!("{}begin; do $x$ begin {TAKE} end $x$; rollback;", f());
    assert_eq!(sql_says(&undone), "fault");
    let after = format!(
        "{}do $x$ begin if true then {TAKE} end if; end $x$;\n{TAKE}",
        f()
    );
    assert_eq!(sql_says(&after), "quiet");
}

/// A default that a block sets, for the functions made after it.
#[test]
fn a_default_that_a_block_takes_away_is_held() {
    const NONE: &str = "alter default privileges revoke execute on functions from public; \
                        alter default privileges in schema public revoke execute on functions \
                        from anon, authenticated;";
    let f = f();
    all(
        sql_says,
        &[
            (&format!("{NONE}\n{f}"), "quiet"),
            (&format!("do $x$ begin {NONE} end $x$;\n{f}"), "held"),
            (
                &format!("do $x$ begin if true then {NONE} end if; end $x$;\n{f}"),
                "fault",
            ),
            (&format!("{f}do $x$ begin {NONE} end $x$;"), "fault"),
            (
                &format!("do $x$ begin null; end $x$;\n{NONE}\n{f}"),
                "quiet",
            ),
        ],
    );
}

#[test]
fn a_function_with_a_new_name_is_the_same_function() {
    let g = f().replace("public.f(", "public.g(");
    let f = f();
    let rename = "alter function public.g(uuid, text) rename to f;";
    let take_g = TAKE.replace("public.f(", "public.g(");
    all(
        sql_says,
        &[
            (&g, "quiet"),
            (&format!("{g}{rename}"), "fault"),
            (&format!("{g}{take_g}{rename}"), "quiet"),
            (
                &format!("{g}do $x$ begin if true then {rename} end if; end $x$;"),
                "fault",
            ),
            (
                &format!("{f}alter function public.f(uuid, text) rename to g;"),
                "quiet",
            ),
            (
                &format!("{f}begin; alter function public.f(uuid, text) rename to g; rollback;"),
                "fault",
            ),
            (&format!("{f}drop function public.f(uuid, text);"), "quiet"),
            (
                &format!("{f}drop function if exists public.f(uuid, text);"),
                "quiet",
            ),
            (
                &format!("{f}begin; drop function public.f(uuid, text); rollback;"),
                "fault",
            ),
        ],
    );
}

#[test]
fn a_right_reaches_people_through_a_group() {
    let given = format!(
        "{}{TAKE} create role web; grant execute on function public.f(uuid, text) to web;",
        f()
    );
    all(
        sql_says,
        &[
            (&given, "quiet"),
            (&format!("{given} grant web to anon;"), "fault"),
            (&format!("{given} alter group web add user anon;"), "fault"),
            (
                &format!("{given} alter group web add user postgres;"),
                "quiet",
            ),
        ],
    );
    // A block closed it, but somebody else holds the right, and no file says who that is.
    let block = format!("do $x$ begin {TAKE} end $x$;");
    let role = "create role web; grant execute on function public.f(uuid, text) to web;";
    assert_eq!(sql_says(&format!("{}{block}", f())), "held");
    assert_eq!(sql_says(&format!("{}{role}{block}", f())), "fault");
}

/// Outside a Supabase project a function is for everybody only with an API on top of the database.
#[test]
fn a_plain_database_needs_a_sign_of_an_api() {
    let sql = f();
    let with = |path: &str, text: &str| files_say(&[("db/migrations/1.sql", &sql), (path, text)]);
    let compose = |image: &str| {
        let text = format!("services:\n  api:\n    image: {image}\n");
        with("docker-compose.yml", &text)
    };
    assert_eq!(compose("postgres:16"), "quiet");
    assert_eq!(compose("postgrest/postgrest:v12"), "fault");
    assert_eq!(compose("hasura/graphql-engine:v2"), "fault");
    let more = |text: &str| with("db/migrations/2.sql", text);
    for sign in [
        "grant select on notes to anon;",
        "grant select on notes to authenticated;",
        "create policy p on notes for select to public, authenticated using (true);",
        "create policy p on notes for select using (auth.uid() = id);",
        "alter role service_role set statement_timeout = '5s';",
    ] {
        assert_eq!(more(sign), "fault", "{sign}");
    }
    for no_sign in [
        "create table notes (authenticated boolean);",
        "select * from sessions where authenticated;",
        "select id from authenticated;",
        "grant select on authenticated to reports;",
        "-- grant select on notes to anon;\nselect 1;",
        "select 'someone';",
    ] {
        assert_eq!(more(no_sign), "quiet", "{no_sign}");
    }
}

/// Why a row about a function that only a side file holds calls it correct.
#[test]
fn a_side_file_is_named_for_what_it_is() {
    let sql = f();
    let drop = "drop function public.f(uuid, text);";
    let message = |files: &[(&str, &str)]| {
        let rows = rows(&SupabaseFnSearchPathChecker, files);
        assert_eq!(word(&rows), "held", "{files:?}");
        rows[0].message.clone()
    };
    let side = "production does not run this statement";
    let order = "another order of the numbered migrations";
    let both = format!("-- migrate:up\nselect 1;\n-- migrate:down\n{sql}");
    for (path, text) in [
        ("supabase/tests/f_test.sql", sql.as_str()),
        ("supabase/migrations/1_a.down.sql", sql.as_str()),
        ("supabase/migrations/1_a.rollback.sql", sql.as_str()),
        ("db/migrations/1_a.sql", both.as_str()),
    ] {
        let message = message(&[(path, text)]);
        assert!(
            message.contains(side) && !message.contains(order),
            "{path}: {message}"
        );
    }
    // By their numbers the function is gone, by their names it is there.
    let files = [
        ("db/migrations/10_drop.sql", drop),
        ("db/migrations/2_make.sql", sql.as_str()),
    ];
    let message = message(&files);
    assert!(
        message.contains(order) && !message.contains(side),
        "{message}"
    );
}

/// The three rules on what a function does leave the usual undo files out, and keep the others.
#[test]
fn an_undo_file_shows_no_function_that_runs() {
    let sql = f();
    assert_eq!(
        files_say(&[("supabase/migrations/1_a.down.sql", &sql)]),
        "quiet"
    );
    assert_eq!(
        files_say(&[("supabase/migrations/1_a.rollback.sql", &sql)]),
        "held"
    );
    assert_eq!(files_say(&[("supabase/tests/a.sql", &sql)]), "held");
}

/// A file of no series runs beside each of two: the row about it is the gravest answer.
#[test]
fn a_function_for_two_databases_is_judged_by_the_open_one() {
    let sql = f();
    let from_public = "revoke execute on function public.f(uuid, text) from public;";
    // By its name it comes before both.
    let api = ("0_functions.sql", sql.as_str());
    let compose = "services:\n  api:\n    image: postgrest/postgrest:v12\n";
    let say = |a: &str, b: &str| {
        files_say(&[
            api,
            ("docker-compose.yml", compose),
            ("a/migrations/1.sql", a),
            ("b/migrations/1.sql", b),
        ])
    };
    assert_eq!(say("select 1;", "select 1;"), "fault");
    assert_eq!(say(TAKE, TAKE), "quiet");
    assert_eq!(say(from_public, "select 1;"), "fault");
    assert_eq!(say("select 1;", from_public), "fault");
    assert_ne!(say(from_public, from_public), "fault");
}

/// A fixed search path belongs to the definition that has it.
#[test]
fn a_path_that_is_fixed_later_is_lost_with_a_new_definition() {
    let path = |sql: &str| {
        word(&rows(
            &SupabaseFnSearchPathChecker,
            &[("supabase/migrations/1_a.sql", sql)],
        ))
    };
    let f = f();
    let again = f.replace("create function", "create or replace function");
    let fixed = "alter function public.f(uuid, text) set search_path = '';";
    let reset = "alter function public.f(uuid, text) reset search_path;";
    let in_it = f.replace("security definer", "security definer set search_path = ''");
    all(
        path,
        &[
            (&f, "fault"),
            (&in_it, "quiet"),
            (&format!("{f}{fixed}"), "held"),
            (&format!("{f}{fixed}{fixed}"), "held"),
            (&format!("{f}{fixed}{again}"), "fault"),
            (&format!("{f}{fixed}{reset}"), "fault"),
            (&format!("{in_it}{reset}"), "fault"),
            (&format!("{f}begin; {fixed} rollback;"), "fault"),
        ],
    );
}
