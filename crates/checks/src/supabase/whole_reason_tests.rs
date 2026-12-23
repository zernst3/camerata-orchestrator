//! A finding is dropped, or held as correct, only for a reason that the files show in full. Each
//! sample here is a real fault next to something that only looks like such a reason: a name, a
//! folder, another overload, a statement under a condition. All of them are asserted.

use super::cross_tenant_definer_read_checker::CrossTenantDefinerReadChecker;
use super::privileged_no_authz_checker::PrivilegedFunctionNoAuthzChecker;
use super::rls_checker::SupabaseRlsChecker;
use super::search_path_checker::SupabaseFnSearchPathChecker;
use super::service_role_client_checker::SupabaseServiceRoleClientChecker;
use crate::arch_checker::{ArchChecker, RepoView, ViolationGrade};

pub(super) const MIGRATION: &str = "supabase/migrations/20240101000000_init.sql";
pub(super) const LATER: &str = "supabase/migrations/20240201000000_later.sql";

type Files<'a> = &'a [(&'a str, &'a str)];

/// What `checker` says, one part for each row: `defect/high`, `held/high` for code that is called
/// correct, `review/high`, or `quiet`.
fn said(checker: &dyn ArchChecker, files: Files<'_>) -> String {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(path, text)| ((*path).to_string(), (*text).to_string()))
        .collect();
    let rows = checker.check(&RepoView {
        spec: "test/repo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    });
    let rows: Vec<String> = rows
        .iter()
        .filter(|v| v.rule_id != "SUPABASE-RLS-NO-POLICY-1")
        .map(|v| {
            let grade = match v.grade {
                ViolationGrade::Defect => "defect",
                ViolationGrade::Review if v.message.contains("calls this correct") => "held",
                ViolationGrade::Review => "review",
                ViolationGrade::NotAssessed => "not assessed",
            };
            format!("{grade}/{}", v.severity)
        })
        .collect();
    if rows.is_empty() {
        "quiet".to_string()
    } else {
        rows.join(" ")
    }
}

/// Every sample in `cases` gets `expected`. All that do not are named at once.
pub(super) fn all(checker: &dyn ArchChecker, expected: &str, cases: &[(&str, String)]) {
    let cases: Vec<(&str, Vec<(&str, &str)>)> = cases
        .iter()
        .map(|(name, sql)| (*name, vec![(MIGRATION, sql.as_str())]))
        .collect();
    all_files(checker, expected, &cases);
}

pub(super) fn all_files(
    checker: &dyn ArchChecker,
    expected: &str,
    cases: &[(&str, Vec<(&str, &str)>)],
) {
    let wrong: Vec<String> = cases
        .iter()
        .map(|(name, files)| (name, said(checker, files)))
        .filter(|(_, got)| got != expected)
        .map(|(name, got)| format!("{name}: {got}"))
        .collect();
    assert!(wrong.is_empty(), "not {expected}:\n{}", wrong.join("\n"));
}

/// Deletes any order its caller names.
pub(super) const REMOVE: &str =
    "create function public.remove_order(p_id uuid) returns void language plpgsql \
                      security definer set search_path = '' as $$ begin delete from public.orders \
                      where id = p_id; end; $$;\n";
/// Finds its tables through the path of its caller.
pub(super) const LOOSE: &str =
    "create function public.tidy(p text) returns void language plpgsql security \
                     definer as $$ begin perform 1; end; $$;\n";
pub(super) const BIKES: &str = "create table public.bikes (id uuid primary key, rider uuid);\n";

/// `security definer` with `body` for `public.act(<parameters>)`.
pub(super) fn act(parameters: &str, returns: &str, body: &str) -> String {
    format!(
        "create function public.act({parameters}) returns {returns} language plpgsql security \
         definer set search_path = '' as $$ {body} $$;\n"
    )
}

// ── The schema `public` is no word about who sees a row ────────────────────────────────────

pub(super) fn read(query: &str) -> String {
    format!(
        "create function public.act(p_id uuid) returns setof record language sql security definer \
         set search_path = '' as $$ {query} $$;\ngrant execute on function public.act(uuid) to \
         authenticated;\n"
    )
}

#[test]
fn the_name_of_a_schema_or_a_column_says_nothing_about_its_rows() {
    let cases = [
        ("plain", "select iban, salary from public.staff where staff_id = p_id"),
        ("quoted", "select * from \"public\".\"invoices\" where org_id = p_id"),
        ("spaced", "select * from public . invoices where org_id = p_id"),
        ("joined", "select i.* from public.invoices i join public.orgs o on o.id = i.org_id where o.id = p_id"),
        ("as a text", "select * from invoices where org_id = p_id and 'public' = 'public'"),
        ("a column that is only shown", "select published_at, iban from public.staff where staff_id = p_id"),
        ("the drafts", "select * from public.invoices where org_id = p_id and is_published = false"),
        ("the drafts, short", "select * from public.invoices where org_id = p_id and not is_published"),
        ("hidden rows", "select * from public.invoices where org_id = p_id and visibility = 'private'"),
        ("published or not", "select * from public.invoices where is_published or org_id = p_id"),
        ("one of two queries", "select * from public.invoices where org_id = p_id union all select * from public.invoices where is_published"),
    ]
    .map(|(name, query)| (name, read(query)));
    all(&CrossTenantDefinerReadChecker, "defect/high", &cases);

    let shown = [
        (
            "flag",
            "select * from public.posts where author_id = p_id and is_published",
        ),
        (
            "true",
            "select * from public.posts p where p.author_id = p_id and p.published = true",
        ),
        (
            "date",
            "select * from public.posts where published_at <= now() and author_id = p_id",
        ),
        (
            "word",
            "select * from public.posts where author_id = p_id and visibility = 'public'",
        ),
    ]
    .map(|(name, query)| (name, read(query)));
    all(&CrossTenantDefinerReadChecker, "review/high", &shown);
}

// ── Which overload a statement means ───────────────────────────────────────────────────────

#[test]
fn a_statement_about_another_overload_changes_nothing() {
    let other =
        "create function public.tidy(p uuid) returns void language sql as $$ select 1 $$;\n";
    let cases = [
        (
            "drop",
            "drop function if exists public.tidy(uuid);".to_string(),
        ),
        (
            "drop of a known one",
            format!("{other}drop function public.tidy(uuid);"),
        ),
        (
            "list or not",
            "drop function if exists public.tidy(text[]);".to_string(),
        ),
        (
            "a type of the project",
            "drop function if exists public.tidy(public.mood);".to_string(),
        ),
        (
            "quoted type",
            "drop function if exists public.tidy(\"Text\");".to_string(),
        ),
        (
            "the path",
            format!("{other}alter function public.tidy(uuid) set search_path = '';"),
        ),
        (
            "the path, no such one",
            "alter function public.tidy(uuid) set search_path = '';".to_string(),
        ),
        (
            "the caller's rights",
            format!("{other}alter function public.tidy(uuid) security invoker;"),
        ),
        (
            "another schema",
            "drop function if exists other.tidy(text);".to_string(),
        ),
        (
            "the second of two",
            "drop function if exists public.wash(text), public.tidy(int);".to_string(),
        ),
        (
            "a new one beside it",
            "create or replace function public.tidy(p int) returns void language sql \
          security definer set search_path = '' as $$ select 1 $$;"
                .to_string(),
        ),
    ]
    .map(|(name, sql)| (name, format!("{LOOSE}{sql}\n")));
    all(&SupabaseFnSearchPathChecker, "defect/high", &cases);

    let other = "create function public.remove_order(p text) returns void language sql as $$ select 1 $$;\n";
    let cases = [
        ("revoke", format!("{other}revoke all on function public.remove_order(text) from public, anon, authenticated;")),
        ("revoke of one that is not there", "revoke all on function public.remove_order(text) from public, anon, authenticated;".to_string()),
        ("a new schema for it", format!("{other}alter function public.remove_order(text) set schema private;")),
        ("a new schema, not there", "alter function public.remove_order(text) set schema private;".to_string()),
        ("invoker", format!("{other}alter function public.remove_order(text) security invoker;")),
        ("grant that fits none", "revoke all on function public.remove_order(uuid) from public, anon, authenticated;\n\
          grant execute on function public.remove_order(text) to anon;".to_string()),
    ]
    .map(|(name, sql)| (name, format!("{REMOVE}{sql}\n")));
    all(&PrivilegedFunctionNoAuthzChecker, "defect/high", &cases);
}

#[test]
fn a_type_has_more_than_one_spelling() {
    let pairs = [
        ("p int", "integer"),
        ("p integer", "int4"),
        ("p bigint", "pg_catalog.int8"),
        ("p smallint", "int2"),
        ("p varchar(20)", "character varying"),
        ("p character varying (20)", "varchar"),
        ("p boolean default true", "bool"),
        ("p double precision", "float8"),
        ("p real = 1", "float4"),
        ("p numeric(10, 2)", "decimal"),
        ("p timestamptz", "timestamp with time zone"),
        ("p timestamp(3)", "timestamp without time zone"),
        ("p time with time zone", "timetz"),
        ("p text[]", "text array"),
        ("p int[]", "integer[][]"),
        ("variadic p text[]", "variadic text[]"),
        ("p public.mood", "mood"),
        ("p \"uuid\"", "UUID"),
        ("p uuid", "p_other uuid"),
        ("p uuid, out q text", "uuid"),
        ("in p uuid, q int default 3", "uuid, integer"),
        ("p char(2)", "character"),
        ("", ""),
    ];
    let cases = pairs.map(|(made, dropped)| {
        let made_as = LOOSE.replace("(p text)", &format!("({made})"));
        (
            made,
            format!("{made_as}drop function public.tidy({dropped});\n"),
        )
    });
    all(&SupabaseFnSearchPathChecker, "quiet", &cases);
    let no_list = format!("{LOOSE}drop function public.tidy;\n");
    all(
        &SupabaseFnSearchPathChecker,
        "quiet",
        &[("no list", no_list)],
    );
}

// ── Files that nobody shows to run ─────────────────────────────────────────────────────────

#[test]
fn a_file_that_may_never_run_takes_nothing_away() {
    let drop = "drop function if exists public.tidy(text);\n";
    let fixed =
        "create or replace function public.tidy(p text) returns void language sql security \
                 definer set search_path = '' as $$ select 1 $$;\n";
    let alter = "alter function public.tidy(text) set search_path = '';\n";
    let invoker = "alter function public.tidy(text) security invoker;\n";
    let paths = [
        "supabase/teardown.sql",
        "supabase/uninstall.sql",
        "supabase/cleanup.sql",
        "scripts/wipe_all.sql",
        "tools/nuke.sql",
        "sql/99_remove.sql",
        "supabase/rollback/0001.sql",
        "supabase/tests/a.sql",
        "supabase/migrations/archive/1.sql",
        "services/other/migrations/3_x.sql",
    ];
    let mut cases = Vec::new();
    for path in paths {
        for text in [drop, fixed, alter, invoker] {
            cases.push((path, vec![(MIGRATION, LOOSE), (path, text)]));
        }
    }
    all_files(&SupabaseFnSearchPathChecker, "defect/high", &cases);
    let drop = "drop function if exists public.remove_order(uuid);\n";
    let cases = paths.map(|path| (path, vec![(MIGRATION, REMOVE), (path, drop)]));
    all_files(&PrivilegedFunctionNoAuthzChecker, "defect/high", &cases);
    // In the series of the function's own file each of them counts.
    let files = [(MIGRATION, REMOVE), (LATER, drop)];
    assert_eq!(said(&PrivilegedFunctionNoAuthzChecker, &files), "quiet");
}

#[test]
fn a_revoke_or_an_enable_in_such_a_file_is_a_question_at_most() {
    let closes =
        "revoke all on function public.remove_order(uuid) from public, anon, authenticated;\n";
    for path in ["db/rights.sql", "scripts/lock.sql", "sql/2_rights.sql"] {
        let files = [(MIGRATION, REMOVE), (path, closes)];
        let got = said(&PrivilegedFunctionNoAuthzChecker, &files);
        assert_eq!(got, "review/high", "{path}");
    }
    let off = format!("{BIKES}alter table public.bikes disable row level security;\ngrant all on public.bikes to anon;\n");
    let on = "alter table public.bikes enable row level security;\n";
    let gone = "drop table public.bikes;\n";
    let taken = "revoke all on public.bikes from anon, authenticated, public;\n";
    let again = BIKES;
    let first = "db/migrations/1_a.sql";
    for (path, text, expected) in [
        ("scripts/fix.sql", on, "review/critical"),
        ("scripts/teardown.sql", gone, "defect/critical"),
        ("scripts/lock.sql", taken, "defect/critical"),
        (
            "services/other/db/migrations/9_b.sql",
            on,
            "defect/critical",
        ),
        (
            "services/other/db/migrations/9_b.sql",
            gone,
            "defect/critical",
        ),
        (
            "services/other/db/migrations/9_b.sql",
            again,
            "defect/critical",
        ),
        ("db/migrations/2_b.sql", on, "quiet"),
        ("db/migrations/2_b.sql", gone, "quiet"),
    ] {
        let files = [(first, off.as_str()), (path, text)];
        assert_eq!(said(&SupabaseRlsChecker, &files), expected, "{path} {text}");
    }
}

#[test]
fn a_word_of_the_business_in_a_file_name_marks_no_side_file() {
    for path in [
        "supabase/functions/undo_payment.sql",
        "db/functions/revert_invoice.sql",
        "supabase/schemas/down_payment.sql",
        "supabase/schemas/local_delivery.sql",
        "supabase/schemas/test_results.sql",
        "supabase/schemas/seed_orders.sql",
        "db/dev/functions.sql",
        "db/local/functions.sql",
        "sql/tests/functions.sql",
        "sql/undo/functions.sql",
        "sql/spec/functions.sql",
    ] {
        let write = [(path, REMOVE), (MIGRATION, "select auth.uid();")];
        assert_eq!(
            said(&PrivilegedFunctionNoAuthzChecker, &write),
            "defect/high",
            "{path}"
        );
        assert_eq!(
            said(&SupabaseFnSearchPathChecker, &[(path, LOOSE)]),
            "defect/high",
            "{path}"
        );
    }
    for path in [
        "supabase/schemas/undo_requests.sql",
        "supabase/migrations/20240101_local_shops.sql",
    ] {
        assert_eq!(
            said(&SupabaseRlsChecker, &[(path, BIKES)]),
            "defect/critical",
            "{path}"
        );
    }
}

// ── Statements that may not run ────────────────────────────────────────────────────────────

/// `statement` in a `DO` block, in each of the ways in which it may not run.
fn may_not_run(statement: &str) -> Vec<(&'static str, String)> {
    [
        ("a setting", "if current_setting('app.env') = 'test' then S; end if;"),
        ("a setting and the catalog", "if exists (select 1 from pg_roles where rolname = 'anon') and current_setting('app.env') = 'test' then S; end if;"),
        ("another function", "if exists (select 1 from pg_proc where proname = 'nope') then S; end if;"),
        ("another table", "if exists (select 1 from pg_tables where tablename = 'nope') then S; end if;"),
        ("to_regclass of another", "if to_regclass('public.nope') is not null then S; end if;"),
        ("a role of the project", "if exists (select 1 from pg_roles where rolname = 'ci') then S; end if;"),
        ("not", "if not exists (select 1 from pg_roles where rolname = 'anon') then S; end if;"),
        ("else", "if exists (select 1 from pg_roles where rolname = 'anon') then null; else S; end if;"),
        ("elsif", "if false then null; elsif current_user = 'ci' then S; end if;"),
        ("nested", "if exists (select 1 from pg_roles where rolname = 'anon') then if inet_server_addr() is null then S; end if; end if;"),
        ("case", "case current_database() when 'ci' then S; else null; end case;"),
        ("an early end", "if current_database() <> 'ci' then return; end if; S;"),
        ("a handler", "S; perform 1 / 0; exception when others then null;"),
        ("in a handler", "perform 1; exception when others then S;"),
        ("a loop", "for r in select 1 from pg_extension where extname = 'x' loop S; end loop;"),
        ("while", "while false loop S; end loop;"),
        ("as a text", "if current_database() = 'ci' then execute 'S'; end if;"),
    ]
    .map(|(name, body)| {
        let body = body.replace('S', statement);
        (name, format!("do $$ declare r record; begin {body} end $$;\n"))
    })
    .into()
}

#[test]
fn a_statement_under_a_condition_takes_nothing_away() {
    let after = |first: &str, statement: &str| -> Vec<(&'static str, String)> {
        let blocks = may_not_run(statement).into_iter();
        blocks
            .map(|(name, block)| (name, format!("{first}{block}")))
            .collect()
    };
    let drop = "drop function public.remove_order(uuid)";
    let revoke =
        "revoke all on function public.remove_order(uuid) from public, anon, authenticated";
    let private = "alter function public.remove_order(uuid) set schema private";
    let invoker = "alter function public.remove_order(uuid) security invoker";
    for statement in [drop, revoke, private, invoker] {
        all(
            &PrivilegedFunctionNoAuthzChecker,
            "defect/high",
            &after(REMOVE, statement),
        );
    }
    let drop = "drop function public.tidy(text)";
    let path = "alter function public.tidy(text) set search_path to public";
    for statement in [
        drop,
        path,
        "alter function public.tidy(text) security invoker",
    ] {
        all(
            &SupabaseFnSearchPathChecker,
            "defect/high",
            &after(LOOSE, statement),
        );
    }
    let on = "alter table public.bikes enable row level security";
    let taken = "revoke all on public.bikes from anon, authenticated, public";
    for statement in [on, taken] {
        all(
            &SupabaseRlsChecker,
            "defect/critical",
            &after(BIKES, statement),
        );
    }
}

#[test]
fn a_statement_that_surely_runs_still_counts() {
    let runs = |statement: &str| {
        [
            ("plain", "S;"),
            ("as a text", "execute 'S';"),
            (
                "the role is Supabase's own",
                "if exists (select 1 from pg_roles where rolname = 'anon') then S; end if;",
            ),
            ("after a message", "raise notice 'x'; S;"),
            ("in a block of its own", "begin S; end;"),
        ]
        .map(|(name, body)| {
            let body = body.replace('S', statement);
            (name, format!("do $$ begin {body} end $$;\n"))
        })
    };
    let after = |first: &str, statement: &str| {
        runs(statement).map(|(name, block)| (name, format!("{first}{block}")))
    };
    let revoke =
        "revoke all on function public.remove_order(uuid) from public, anon, authenticated";
    all(
        &PrivilegedFunctionNoAuthzChecker,
        "held/high",
        &after(REMOVE, revoke),
    );
    all(
        &SupabaseFnSearchPathChecker,
        "quiet",
        &after(LOOSE, "drop function public.tidy(text)"),
    );
    let on = "alter table public.bikes enable row level security";
    all(&SupabaseRlsChecker, "held/critical", &after(BIKES, on));
    // The condition asks for the very thing that the migrations made.
    let own = [
        ("proname", "if exists (select 1 from pg_proc where proname = 'tidy') then drop function public.tidy(text); end if;"),
        ("with its schema", "if exists (select from pg_proc p join pg_namespace n on n.oid = p.pronamespace where n.nspname = 'public' and p.proname = 'tidy') then drop function public.tidy(text); end if;"),
        ("to_regprocedure", "if to_regprocedure('public.tidy(text)') is not null then drop function public.tidy(text); end if;"),
    ]
    .map(|(name, body)| (name, format!("{LOOSE}do $$ begin {body} end $$;\n")));
    all(&SupabaseFnSearchPathChecker, "quiet", &own);
    let own = [
        ("pg_tables", "if exists (select 1 from pg_tables where schemaname = 'public' and tablename = 'bikes') then S; end if;"),
        ("information_schema", "if exists (select 1 from information_schema.tables where table_schema = 'public' and table_name = 'bikes') then S; end if;"),
        ("to_regclass", "if to_regclass('public.bikes') is not null then S; end if;"),
    ]
    .map(|(name, body)| (name, format!("{BIKES}do $$ begin {} end $$;\n", body.replace('S', on))));
    all(&SupabaseRlsChecker, "held/critical", &own);
}

#[test]
fn a_loop_that_stops_early_or_may_not_run_protects_no_table() {
    let each = "execute format('alter table public.%I enable row level security', r.tablename);";
    let query = "select tablename from pg_tables where schemaname = 'public'";
    let looped = |query: &str, body: &str| {
        format!(
            "{BIKES}do $$ declare r record; begin for r in {query} loop {body} end loop; end $$;\n"
        )
    };
    let cases = [
        ("limit", looped(&format!("{query} limit 1"), each)),
        ("limit after an order", looped(&format!("{query} order by tablename limit 3"), each)),
        ("fetch first", looped(&format!("{query} fetch first 1 rows only"), each)),
        ("offset", looped(&format!("{query} offset 1"), each)),
        ("stops", looped(query, &format!("{each} exit;"))),
        ("a setting", looped(query, &format!("if current_setting('app.env') = 'test' then {each} end if;"))),
        ("around it", format!("{BIKES}do $$ declare r record; begin if current_database() = 'ci' then for r in {query} loop {each} end loop; end if; end $$;\n")),
    ];
    all(&SupabaseRlsChecker, "defect/critical", &cases);
    all(
        &SupabaseRlsChecker,
        "held/critical",
        &[("whole", looped(query, each))],
    );

    let each = "execute format('revoke all on function %s from public, anon, authenticated', r.oid::regprocedure);";
    let query = "select oid from pg_proc where pronamespace = 'public'::regnamespace";
    let looped = |query: &str, body: &str| {
        format!("{REMOVE}do $$ declare r record; begin for r in {query} loop {body} end loop; end $$;\n")
    };
    let cases = [
        ("limit", looped(&format!("{query} limit 1"), each)),
        (
            "a setting",
            looped(
                query,
                &format!("if current_setting('app.env') = 'test' then {each} end if;"),
            ),
        ),
        ("whole", looped(query, each)),
    ];
    all(&PrivilegedFunctionNoAuthzChecker, "defect/high", &cases);
}

// ── Rights given back ──────────────────────────────────────────────────────────────────────

/// `S` is the object: `public.bikes` or `function public.remove_order(uuid)`.
const GIVEN_BACK: &[(&str, &str)] = &[
    ("plain", "grant all on S to anon;"),
    ("to everyone", "grant all on S to public;"),
    ("with the word group", "grant all on S to group anon;"),
    ("in a block", "do $$ begin grant all on S to anon; end $$;"),
    ("under a condition", "do $$ begin if current_database() = 'x' then grant all on S to anon; end if; end $$;"),
    ("as a text", "do $$ begin execute 'grant all on S to anon'; end $$;"),
    ("as the second of a text", "do $$ begin execute 'select 1; grant all on S to anon'; end $$;"),
    ("built", "do $$ begin execute format('grant all on S to %I', 'anon'); end $$;"),
    ("built for a list of roles", "do $$ declare r text; begin foreach r in array array['anon', 'authenticated'] loop execute 'grant all on S to ' || r; end loop; end $$;"),
    ("through a role", "grant all on S to web_user; grant web_user to anon;"),
    ("the other order", "grant web_user to anon; grant all on S to web_user;"),
    ("two steps", "grant all on S to writers; grant writers to web_user; grant web_user to authenticated;"),
    ("a list of roles", "grant all on S to web_user; grant readers, web_user to anon, authenticated;"),
    ("the role at its birth", "create role web_user nologin role anon; grant all on S to web_user;"),
    ("the visitor's role at its birth", "grant all on S to web_user; create role visitor in role web_user; grant visitor to anon;"),
    ("a role in a block", "do $$ begin grant web_user to anon; end $$; grant all on S to web_user;"),
];

#[test]
fn rights_that_come_back_are_there() {
    let object = "function public.remove_order(uuid)";
    let closed = format!("{REMOVE}revoke all on {object} from public, anon, authenticated;\n");
    let cases: Vec<(&str, String)> = GIVEN_BACK
        .iter()
        .map(|(name, sql)| (*name, format!("{closed}{}\n", sql.replace('S', object))))
        .collect();
    all(&PrivilegedFunctionNoAuthzChecker, "defect/high", &cases);
    let more = [
        ("all of a schema", "grant execute on all functions in schema public to anon;"),
        ("all of a schema, in a block", "do $$ begin execute 'grant execute on all functions in schema public to anon'; end $$;"),
        ("a loop", "do $$ declare r record; begin for r in select oid from pg_proc loop execute format('grant execute on function %s to anon', r.oid::regprocedure); end loop; end $$;"),
    ]
    .map(|(name, sql)| (name, format!("{closed}{sql}\n")));
    all(&PrivilegedFunctionNoAuthzChecker, "defect/high", &more);
    let nobody = [
        (
            "a role nobody has",
            format!("grant all on {object} to web_user;"),
        ),
        (
            "the server's role",
            format!("grant all on {object} to service_role; grant service_role to postgres;"),
        ),
        (
            "the wrong way round",
            format!("grant all on {object} to web_user; grant anon to web_user;"),
        ),
    ]
    .map(|(name, sql)| (name, format!("{closed}{sql}\n")));
    all(&PrivilegedFunctionNoAuthzChecker, "quiet", &nobody);
}

#[test]
fn rights_on_a_table_that_come_back_are_there() {
    let closed = format!("{BIKES}revoke all on public.bikes from public, anon, authenticated;\n");
    let cases: Vec<(&str, String)> = GIVEN_BACK
        .iter()
        .map(|(name, sql)| {
            (
                *name,
                format!("{closed}{}\n", sql.replace('S', "public.bikes")),
            )
        })
        .collect();
    all(&SupabaseRlsChecker, "defect/critical", &cases);
    let more = [
        ("a role that may have members", "grant all on public.bikes to web_user;"),
        ("reads on all tables", "grant select on all tables in schema public to anon;"),
        ("reads on all tables, in a block", "do $$ begin grant select on all tables in schema public to anon; end $$;"),
        ("a loop", "do $$ declare r record; begin for r in select tablename from pg_tables loop execute format('grant all on public.%I to anon', r.tablename); end loop; end $$;"),
        ("a loop that reads", "do $$ declare r record; begin for r in select tablename from pg_tables loop execute format('grant select on public.%I to anon', r.tablename); end loop; end $$;"),
    ]
    .map(|(name, sql)| (name, format!("{closed}{sql}\n")));
    all(&SupabaseRlsChecker, "defect/critical", &more);
    let held = [
        ("nobody", ""),
        (
            "the server's role",
            "grant all on public.bikes to service_role;",
        ),
    ]
    .map(|(name, sql)| (name, format!("{closed}{sql}\n")));
    all(&SupabaseRlsChecker, "held/critical", &held);
    let shown = format!("{closed}grant select on public.bikes to anon;\n");
    all(
        &SupabaseRlsChecker,
        "review/critical",
        &[("this table, to read", shown)],
    );
}

#[test]
fn the_schema_of_another_app_switches_nothing_on() {
    let on = "export const bikes = pgTable('bikes', { id: uuid('id') }).enableRLS();\n";
    let off = "export const bikes = pgTable('bikes', { id: uuid('id') });\n";
    let web = "apps/web/supabase/migrations/20240101000000_init.sql";
    for (files, expected) in [
        (
            vec![(MIGRATION, BIKES), ("apps/other/schema.ts", on)],
            "defect/critical",
        ),
        (
            vec![(MIGRATION, BIKES), ("packages/shop/src/schema.ts", on)],
            "defect/critical",
        ),
        (
            vec![(MIGRATION, BIKES), ("examples/demo/schema.ts", on)],
            "defect/critical",
        ),
        (
            vec![(web, BIKES), ("apps/other/src/schema.ts", on)],
            "defect/critical",
        ),
        (
            vec![(web, BIKES), ("src/db/schema.ts", on)],
            "defect/critical",
        ),
        (
            vec![
                (MIGRATION, BIKES),
                ("src/db/schema.ts", on),
                ("src/db/old.ts", off),
            ],
            "defect/critical",
        ),
        (
            vec![(MIGRATION, BIKES), ("src/db/schema.ts", on)],
            "held/critical",
        ),
        (
            vec![(web, BIKES), ("apps/web/src/db/schema.ts", on)],
            "held/critical",
        ),
    ] {
        assert_eq!(said(&SupabaseRlsChecker, &files), expected, "{files:?}");
    }
}

// ── What a called function does ────────────────────────────────────────────────────────────

#[test]
fn a_called_function_that_only_names_the_caller_checks_nothing() {
    let helpers = [
        ("a log", "create function public.note(p text) returns void language sql as $$ insert into public.log(who, what) values (auth.uid(), p) $$;", "perform public.note('x');"),
        ("a log that looks", "create function public.note(p text) returns void language plpgsql as $$ begin if auth.uid() is not null then insert into public.log(who) values (auth.uid()); end if; end $$;", "perform public.note('x');"),
        ("a warning", "create function public.note(p text) returns void language plpgsql as $$ begin if auth.uid() is null then raise warning 'nobody'; end if; end $$;", "perform public.note('x');"),
        ("it only ends itself", "create function public.note(p text) returns void language plpgsql as $$ begin if auth.uid() is null then return; end if; insert into public.log(who) values (auth.uid()); end $$;", "perform public.note('x');"),
        ("a fallback", "create function public.who(p uuid) returns uuid language sql as $$ select coalesce(p, auth.uid()) $$;", "update public.orders set buyer = public.who(p_id) where id = p_id;"),
        ("a fallback in a filter", "create function public.who(p uuid) returns uuid language sql as $$ select coalesce(p, auth.uid()) $$;", "delete from public.orders where buyer = public.who(p_id);"),
        ("the id, unused", "create function public.me() returns uuid language sql as $$ select auth.uid() $$;", "insert into public.log(who) values (public.me());"),
        ("an answer nobody reads", "create function public.is_mine(p uuid) returns boolean language sql as $$ select exists (select 1 from public.orders where id = p and buyer = auth.uid()) $$;", "perform public.is_mine(p_id);"),
    ]
    .map(|(name, helper, call)| {
        let body = format!("begin {call} delete from public.orders where id = p_id; end");
        (name, format!("{helper}\n{}", act("p_id uuid", "void", &body)))
    });
    all(&PrivilegedFunctionNoAuthzChecker, "defect/high", &helpers);

    let log = "create function public.note(p text) returns void language sql as $$ insert into public.log(who, what) values (auth.uid(), p) $$;\n";
    let body = "begin perform public.note('x'); return query select * from public.invoices where org_id = p_id; end";
    let reads = format!("{log}{}", act("p_id uuid", "setof public.invoices", body));
    all(
        &CrossTenantDefinerReadChecker,
        "defect/high",
        &[("a log", reads)],
    );

    let checks = [
        ("it stops", "create function public.need_admin() returns void language plpgsql as $$ begin if not exists (select 1 from public.admins where id = auth.uid()) then raise exception 'no'; end if; end $$;", "perform public.need_admin(); S"),
        ("an answer that decides", "create function public.is_mine(p uuid) returns boolean language sql as $$ select exists (select 1 from public.orders where id = p and buyer = auth.uid()) $$;", "if not public.is_mine(p_id) then raise exception 'no'; end if; S"),
        ("an answer in the filter", "create function public.is_mine(p uuid) returns boolean language sql as $$ select exists (select 1 from public.orders where id = p and buyer = auth.uid()) $$;", "delete from public.orders where id = p_id and public.is_mine(id);"),
        ("the id in the filter", "create function public.me() returns uuid language sql as $$ select auth.uid() $$;", "delete from public.orders where id = p_id and buyer = public.me();"),
    ]
    .map(|(name, helper, body)| {
        let body = body.replace('S', "delete from public.orders where id = p_id;");
        (name, format!("{helper}\n{}", act("p_id uuid", "void", &format!("begin {body} end"))))
    });
    // Whom the other function refuses is not read. Only a name like a check makes it a question.
    all(
        &PrivilegedFunctionNoAuthzChecker,
        "review/high",
        &checks[..1],
    );
    all(
        &PrivilegedFunctionNoAuthzChecker,
        "defect/high",
        &checks[1..],
    );
}

#[test]
fn a_function_that_only_names_the_caller_itself_is_not_quiet() {
    let bodies = [
        ("a log", "begin delete from public.orders where id = p_id; insert into public.log(who) values (auth.uid()); end"),
        ("a variable for the log", "declare me uuid := auth.uid(); begin delete from public.orders where id = p_id; insert into public.log(who) values (me); end"),
        ("a filter of something else", "begin update public.seen set at = now() where who = auth.uid(); delete from public.orders where id = p_id; end"),
        ("only a warning", "begin if auth.uid() is null then raise warning 'nobody'; end if; delete from public.orders where id = p_id; end"),
        ("beside the condition", "begin if auth.uid() is not null then insert into public.log(who) values (auth.uid()); end if; delete from public.orders where id = p_id; end"),
        ("a call that no file defines", "begin perform public.notify_admin(p_id); delete from public.orders where id = p_id; end"),
        ("or the row that was asked for", "begin delete from public.orders where buyer = auth.uid() or id = p_id; end"),
        ("the same in brackets", "begin delete from public.orders where not done and (id = p_id or buyer = auth.uid()); end"),
        ("in a query", "begin if not exists (select 1 from public.staff where who = auth.uid() or who = p_id) then raise exception 'no'; end if; delete from public.orders where id = p_id; end"),
        ("only when the caller wants it", "begin if p_id is not null and auth.uid() is null then raise exception 'no'; end if; delete from public.orders where id = p_id; end"),
        ("behind a not", "begin if not (auth.uid() is not null or p_id is null) then raise exception 'no'; end if; delete from public.orders where id = p_id; end"),
        ("on one branch only", "begin if p_id is null then if auth.uid() is null then raise exception 'no'; end if; end if; delete from public.orders where id = p_id; end"),
        ("a text that is run", "declare q text; begin q := 'delete from public.orders where id = ' || quote_literal(p_id); execute q; insert into public.log(who) values (auth.uid()); end"),
        ("an error for something else", "begin if auth.uid() is not null then if p_id is null then raise exception 'no id'; end if; end if; delete from public.orders where id = p_id; end"),
        ("a secret in the filter", "begin delete from public.orders where token = p_id; end"),
        ("a check that no file defines", "begin if not public.is_admin() then raise exception 'no'; end if; delete from public.orders where id = p_id; end"),
    ]
    .map(|(name, body)| (name, act("p_id uuid", "void", body)));
    all(&PrivilegedFunctionNoAuthzChecker, "review/high", &bodies);

    let setting = act("p_id uuid", "void", "begin perform set_config('a.b', current_setting('a.c'), true); delete from public.orders where id = p_id; end");
    let fallback = act(
        "p_id uuid",
        "void",
        "begin delete from public.orders where buyer = coalesce(p_id, auth.uid()); end",
    );
    let by_id = act(
        "p_id uuid",
        "void",
        "begin delete from public.orders where token_id = p_id; end",
    );
    let own = act("p_token text, p_id uuid", "void", "begin if p_token <> p_token then raise exception 'no'; end if; delete from public.orders where id = p_id; end");
    let cases = [
        ("a fallback", fallback),
        ("the id of a token", by_id),
        ("a secret and itself", own),
        ("a setting", setting),
    ];
    all(&PrivilegedFunctionNoAuthzChecker, "defect/high", &cases);

    let checked = [
        ("in the write", "begin delete from public.orders where id = p_id and buyer = auth.uid(); end"),
        ("in a subquery", "begin delete from public.orders where id = p_id and buyer = (select auth.uid()); end"),
        ("through a variable", "declare me uuid := auth.uid(); begin delete from public.orders where id = p_id and buyer = me; end"),
        ("the caller's own row", "begin insert into public.orders(id, buyer) values (p_id, auth.uid()); end"),
        ("it stops", "begin if not exists (select 1 from public.admins where id = auth.uid()) then raise exception 'no'; end if; delete from public.orders where id = p_id; end"),
        ("a member of what was asked for", "begin if not exists (select 1 from public.members where org = p_id and who = auth.uid()) then raise exception 'no'; end if; delete from public.orders where id = p_id; end"),
        ("two ways to be allowed", "begin delete from public.orders where id = p_id and (buyer = auth.uid() or seller = auth.uid()); end"),
        ("a filter that may be left out", "begin delete from public.orders where buyer = auth.uid() and (p_id is null or id = p_id); end"),
        ("two reasons to stop", "begin if p_id is null or auth.uid() is null then raise exception 'no'; end if; delete from public.orders where id = p_id; end"),
        ("the same in brackets", "begin if (p_id is null or auth.uid() is null) then raise exception 'no'; end if; delete from public.orders where id = p_id; end"),
        ("it ends", "begin if auth.role() <> 'service_role' then return; end if; delete from public.orders where id = p_id; end"),
        ("inside the condition", "begin if exists (select 1 from public.admins where id = auth.uid()) then delete from public.orders where id = p_id; end if; end"),
        ("found", "begin perform 1 from public.admins where id = auth.uid(); if not found then raise exception 'no'; end if; delete from public.orders where id = p_id; end"),
        ("a role from a table", "declare v text; begin select role into v from public.staff where id = auth.uid(); if v is distinct from 'admin' then raise exception 'no'; end if; delete from public.orders where id = p_id; end"),
        ("the org of the caller", "declare v uuid; begin select org into v from public.staff where id = auth.uid(); delete from public.orders where id = p_id and org = v; end"),
        ("a loop over the caller's rows", "declare r record; begin for r in select id from public.orders where buyer = auth.uid() loop delete from public.orders where id = r.id; end loop; end"),
    ]
    .map(|(name, body)| (name, act("p_id uuid", "void", body)));
    all(&PrivilegedFunctionNoAuthzChecker, "quiet", &checked);

    let secret = |condition: &str| {
        let body = format!(
            "begin if {condition} then raise exception 'no'; end if; \
             delete from public.orders where id = p_id; end"
        );
        act("p_token text, p_strict boolean, p_id uuid", "void", &body)
    };
    let stops = [
        "p_token <> current_setting('app.hook')",
        "p_token is null or p_token <> current_setting('app.hook')",
        "not exists (select 1 from public.hooks where id = p_id and token = p_token)",
    ]
    .map(|condition| (condition, secret(condition)));
    all(&PrivilegedFunctionNoAuthzChecker, "quiet", &stops);
    let avoided = [
        "p_strict and p_token <> current_setting('app.hook')",
        "p_token is not null and p_token <> current_setting('app.hook')",
    ]
    .map(|condition| (condition, secret(condition)));
    all(&PrivilegedFunctionNoAuthzChecker, "review/high", &avoided);
}

// ── The smaller guesses ────────────────────────────────────────────────────────────────────

#[test]
fn a_gift_a_counter_and_a_form_are_writes_like_any_other() {
    let bodies = [
        "update public.wallets set coins = coins + 1000 where id = p_id;",
        "update public.players set lives = lives + 1 where id = p_id;",
        "update public.players set gems = gems + 1 where id = p_id;",
        "update public.posts set views = views + 1000 where id = p_id;",
        "insert into public.coupons(code, percent) values (p_id, 100);",
        "insert into public.vouchers(code) values (p_id);",
        "insert into public.gift_cards(code, worth) values (p_id, 50);",
    ]
    .map(|body| (body, act("p_id uuid", "void", &format!("begin {body} end"))));
    all(&PrivilegedFunctionNoAuthzChecker, "defect/high", &bodies);
    let bodies = [
        "update public.posts set views = views + 1 where id = p_id;",
        "update public.posts set view_count = coalesce(view_count, 0) + 1, seen_at = now() where id = p_id;",
        "insert into public.contact_messages(email, body) values ('a', p_id);",
        "insert into public.newsletter(email) values (p_id);",
        "insert into public.votes(choice) values (p_id);",
    ]
    .map(|body| (body, act("p_id uuid", "void", &format!("begin {body} end"))));
    all(&PrivilegedFunctionNoAuthzChecker, "defect/high", &bodies);
}

#[test]
fn a_grant_to_authenticated_shows_supabase() {
    let path = "db/migrations/001.sql";
    let write =
        format!("{REMOVE}grant execute on function public.remove_order(uuid) to authenticated;\n");
    assert_eq!(
        said(&PrivilegedFunctionNoAuthzChecker, &[(path, &write)]),
        "defect/high"
    );
    // The word alone, as a value or a column, does not.
    let word = format!("{REMOVE}grant execute on function public.remove_order(uuid) to public;\nupdate s set state = 'authenticated' where authenticated;\n");
    assert_eq!(
        said(&PrivilegedFunctionNoAuthzChecker, &[(path, &word)]),
        "review/high"
    );
    let off = format!("{BIKES}grant all on public.bikes to authenticated;\nalter table public.bikes disable row level security;\n");
    assert_eq!(
        said(&SupabaseRlsChecker, &[(path, &off)]),
        "defect/critical"
    );
}

#[test]
fn a_folder_of_scripts_in_the_app_is_for_the_browser() {
    let env = (".env", "NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY=abc\n");
    let vite = (".env", "VITE_SUPABASE_SERVICE_ROLE_KEY=abc\n");
    let read = "const k = process.env.NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY;\n";
    let vite_read = "const k = import.meta.env.VITE_SUPABASE_SERVICE_ROLE_KEY;\n";
    let mut cases: Vec<(&str, Vec<(&str, &str)>)> = Vec::new();
    for path in [
        "src/scripts/main.ts",
        "public/scripts/app.js",
        "static/js/scripts/app.js",
        "app/scripts/main.ts",
        "apps/web/src/scripts/main.ts",
        "apps/web/public/scripts/main.js",
    ] {
        cases.push((path, vec![env, (path, read)]));
    }
    for path in [
        "src/pages/api/client.ts",
        "src/app/shop/route.ts",
        "src/lib/key.server.ts",
    ] {
        cases.push((path, vec![vite, (path, vite_read)]));
    }
    let page = (
        "index.html",
        "<script type=\"module\" src=\"/scripts/app.js\"></script>",
    );
    cases.push(("a page loads it", vec![env, ("scripts/app.js", read), page]));
    let app = ("src/App.tsx", "import { k } from '../scripts/key';");
    cases.push((
        "the app imports it",
        vec![env, ("scripts/key.ts", read), app],
    ));
    all_files(&SupabaseServiceRoleClientChecker, "defect/critical", &cases);
    for path in [
        "scripts/seed.ts",
        "apps/web/scripts/seed.ts",
        "app/api/x/route.ts",
        "src/pages/api/x.ts",
    ] {
        assert_eq!(
            said(&SupabaseServiceRoleClientChecker, &[env, (path, read)]),
            "defect/high",
            "{path}"
        );
    }
}

#[test]
fn a_path_through_the_users_own_schema_is_not_fixed() {
    let open = [
        "alter function public.tidy(text) set search_path = \"$user\", public;",
        "alter function public.tidy(text) set search_path to '$user', 'public';",
        "alter function public.tidy(text) set search_path = ''; alter function public.tidy(text) set search_path = \"$user\";",
    ]
    .map(|sql| (sql, format!("{LOOSE}{sql}\n")));
    all(&SupabaseFnSearchPathChecker, "defect/high", &open);
    let fixed = [
        "alter function public.tidy(text) set search_path = public;",
        "alter function public.tidy(text) set search_path = '';",
        "alter function public.tidy(text) set search_path = public, pg_temp;",
    ]
    .map(|sql| (sql, format!("{LOOSE}{sql}\n")));
    all(&SupabaseFnSearchPathChecker, "held/high", &fixed);
}

// ── What the checks don't see ──────────────────────────────────────────────────────────────

/// Every form that is known to stay without a row although it is, or can be, a fault. A form that a
/// check learns to see moves out of this list.
#[test]
fn faults_that_no_row_shows() {
    let write = |body: &str| act("p_id uuid", "void", body);
    let last = "delete from public.orders where id = p_id;";
    let gate = "if auth.uid() is null then raise exception 'no'; end if;";
    let closed = format!(
        "{REMOVE}revoke all on function public.remove_order(uuid) from public, anon, authenticated;\n"
    );
    let writes = [
        ("anyone who is signed in", write(&format!("begin {gate} {last} end"))),
        ("the same in the filter", write("begin delete from public.orders where id = p_id and auth.uid() is not null; end")),
        ("a null passes", write(&format!("declare o uuid; begin select buyer into o from public.orders where id = p_id; if o <> auth.uid() then raise exception 'no'; end if; {last} end"))),
        ("the id with itself", write("begin delete from public.orders where id = p_id and auth.uid() = auth.uid(); end")),
        ("a condition that is always true", write("begin delete from public.orders where buyer = auth.uid() or 1 = 1; end")),
        ("an owner from a parameter beside the caller", write("begin insert into public.orders(buyer, made_by) values (p_id, auth.uid()); end")),
        ("the caller's own role", act("p_role text", "void", "begin update public.members set role = p_role where who = auth.uid(); end")),
        ("an error that is swallowed", write(&format!("begin begin {gate} exception when others then null; end; {last} end"))),
        ("a gate in a loop without rows", write(&format!("declare r record; begin for r in select 1 where false loop {gate} end loop; {last} end"))),
        ("another function deletes", write("begin insert into public.log(who) values (auth.uid()); perform public.really_remove(p_id); end")),
        ("made in a block", format!("do $x$ begin {REMOVE} end $x$;")),
        ("made by a text", format!("do $x$ begin execute '{}'; end $x$;", REMOVE.replace('\'', "''"))),
        ("a body in plain quotes", "create function public.f(p_id uuid) returns void language sql security definer as 'delete from public.orders where id = p_id';".to_string()),
        ("a body without quotes", "create function public.f(p_id uuid) returns void language sql security definer begin atomic delete from public.orders where id = p_id; end;".to_string()),
        ("rights from a function that is called", format!("{closed}create function public.open_up() returns void language plpgsql as $$ begin grant execute on function public.remove_order(uuid) to anon; end $$; select public.open_up();")),
        ("a role that a loop puts in", format!("{closed}grant execute on function public.remove_order(uuid) to web_user; do $$ declare g text; begin foreach g in array array['web_user'] loop execute format('grant %I to anon', g); end loop; end $$;")),
        ("the owner's role", format!("{closed}grant postgres to authenticated;")),
    ];
    all(&PrivilegedFunctionNoAuthzChecker, "quiet", &writes);
    let plain = [("db/migrations/001.sql", REMOVE)];
    assert_eq!(said(&PrivilegedFunctionNoAuthzChecker, &plain), "quiet");

    let read = |body: &str| act("p_id uuid", "setof public.invoices", body);
    let reads = [
        ("anyone who is signed in", read(&format!("begin {gate} return query select * from public.invoices where org_id = p_id; end"))),
        ("every row", read("begin return query select * from public.invoices; end")),
        ("in a text", read("begin return query execute 'select * from public.invoices where org_id = $1' using p_id; end")),
        ("a yes or no", act("p_id uuid", "boolean", "begin return exists (select 1 from public.invoices where org_id = p_id); end")),
    ];
    all(&CrossTenantDefinerReadChecker, "quiet", &reads);

    let locked = format!("{BIKES}alter table public.bikes enable row level security;\n");
    let tables = [
        ("unlogged", "create unlogged table public.bikes (id int);".to_string()),
        ("foreign", "create foreign table public.bikes (id int) server s;".to_string()),
        ("a stored view", "create materialized view public.bikes as select * from public.orders;".to_string()),
        ("made in a block", "do $$ begin create table public.bikes (id int); end $$;".to_string()),
        ("made by a text", "do $$ begin execute 'create table public.bikes (id int)'; end $$;".to_string()),
        ("made by a query", "select * into public.bikes from public.orders;".to_string()),
        ("switched off by a function", format!("{locked}create function public.off() returns void language plpgsql as $$ begin alter table public.bikes disable row level security; end $$; select public.off();")),
    ];
    all(&SupabaseRlsChecker, "quiet", &tables);
    let granted = format!("{BIKES}grant all on public.bikes to authenticated;");
    for sql in [BIKES, &granted] {
        let plain = [("db/migrations/001.sql", sql)];
        assert_eq!(said(&SupabaseRlsChecker, &plain), "quiet");
    }

    let made = format!("do $x$ begin {LOOSE} end $x$;");
    let own = LOOSE.replace("security", "set search_path = \"$user\", public security");
    let paths = [("made in a block", made), ("the user's own schema", own)];
    all(&SupabaseFnSearchPathChecker, "quiet", &paths);
}
