//! `SUPABASE-FUNC-SEARCH-PATH-1` against its own text: a definition that fixes the path is quiet,
//! what another statement makes correct is held for a reviewer with the reason, and the hostile
//! look-alikes of each case still fire.

use super::search_path_checker::SupabaseFnSearchPathChecker;
use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade};

const MIGRATION: &str = "supabase/migrations/20240101000000_init.sql";
const LATER: &str = "supabase/migrations/20240201000000_later.sql";
const OPEN: &str = "create function public.promote(p_id uuid) returns void language plpgsql \
    security definer as $$ begin update t set a = 1; end; $$;\n";

fn check(files: &[(&str, &str)]) -> Vec<ArchViolation> {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(path, text)| ((*path).to_string(), (*text).to_string()))
        .collect();
    SupabaseFnSearchPathChecker.check(&RepoView {
        spec: "acme/app",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

/// `quiet`, `held` (a reviewer sees why the text calls it correct), `review` or `defect` for one
/// migration.
fn said(sql: &str) -> &'static str {
    let found = check(&[(MIGRATION, sql)]);
    assert!(found.len() < 2, "{sql}: {found:#?}");
    let correct = "The rule text calls this correct because";
    match found.first() {
        None => "quiet",
        Some(v) if v.grade == ViolationGrade::Defect => "defect",
        Some(v) if v.message.contains(correct) => "held",
        Some(_) => "review",
    }
}

#[test]
fn the_planted_function_is_a_defect_and_the_message_asks_for_no_more_than_the_rule() {
    assert_eq!(said(OPEN), "defect");
    let message = &check(&[(MIGRATION, OPEN)])[0].message;
    for too_much in ["Prefer SECURITY INVOKER", "pg_temp"] {
        assert!(!message.contains(too_much), "{message}");
    }
    let procedure = OPEN
        .replace("create function", "create or replace procedure")
        .replace("returns void ", "");
    assert_eq!(said(&procedure), "defect");
}

#[test]
fn a_function_that_is_gone_is_quiet() {
    for later in [
        "drop function public.promote(uuid);",
        "drop function if exists public.other(), public.promote(uuid);",
        "do $$ begin drop function public.promote(uuid); end $$;",
    ] {
        assert_eq!(said(&format!("{OPEN}{later}")), "quiet", "{later}");
    }
    for later in [
        "drop function public.promote(uuid, text);",
        "drop function private.promote(uuid);",
        "-- drop function public.promote(uuid);",
        "do $$ begin if current_setting('app.env') = 'test' then \
         drop function public.promote(uuid); end if; end $$;",
    ] {
        assert_eq!(said(&format!("{OPEN}{later}")), "defect", "{later}");
    }
}

#[test]
fn a_path_set_later_is_held() {
    for later in [
        "alter function public.promote(uuid) set search_path = '';",
        "alter function public.promote(uuid) set search_path to public, pg_temp;",
        "alter function promote set search_path = public;",
        "alter function public.promote(p_id uuid) security definer set search_path = '';",
        "alter routine public.promote(uuid) set \"search_path\" to 'public';",
        "alter function public.promote(uuid) security invoker;",
        "do $$ begin alter function public.promote(uuid) set search_path = ''; end $$;",
        "do $$ begin execute 'alter function public.promote(uuid) set search_path = public'; end $$;",
    ] {
        assert_eq!(said(&format!("{OPEN}{later}")), "held", "{later}");
    }
}

#[test]
fn a_later_statement_that_sets_no_path_changes_nothing() {
    for later in [
        "alter function public.promote(uuid) owner to postgres;",
        "alter function public.promote(uuid) set statement_timeout = '5s';",
        "alter function public.other(uuid) set search_path = '';",
        "alter function private.promote(uuid) set search_path = '';",
        "alter function public.promote(uuid) set search_path = ''; \
         alter function public.promote(uuid) reset search_path;",
        "alter function public.promote(uuid) set search_path = ''; \
         alter function public.promote(uuid) reset all;",
        "alter function public.promote(uuid) set search_path to default;",
        "-- alter function public.promote(uuid) set search_path = '';",
        "comment on function public.promote(uuid) is 'set search_path = public';",
        "set search_path = public;",
        "do $$ begin raise notice 'alter function public.promote(uuid) set search_path = x'; end $$;",
        "drop function if exists public.promote(uuid, text);",
    ] {
        assert_eq!(said(&format!("{OPEN}{later}")), "defect", "{later}");
    }
    // The last definition counts: written again without the setting, it is gone.
    let fixed = OPEN.replace("security definer", "security definer set search_path = ''");
    let again = OPEN.replace("create function", "create or replace function");
    assert_eq!(said(&format!("{fixed}{again}")), "defect");
    assert_eq!(
        said(&format!(
            "{OPEN}{}",
            fixed.replace("create", "create or replace")
        )),
        "quiet"
    );
}

#[test]
fn an_overload_does_not_hide_the_other_one() {
    let fixed = OPEN
        .replace("p_id uuid", "p_id uuid, p_role text")
        .replace("security definer", "security definer set search_path = ''");
    assert_eq!(said(&format!("{OPEN}{fixed}")), "defect");
    assert_eq!(said(&format!("{fixed}{OPEN}")), "defect");
}

#[test]
fn a_dump_that_quotes_the_setting_is_read() {
    let dump =
        "CREATE OR REPLACE FUNCTION \"public\".\"promote\"(\"p_id\" \"uuid\") RETURNS \"void\"\n\
        LANGUAGE \"plpgsql\" SECURITY DEFINER\n    SET \"search_path\" TO 'public', 'pg_temp'\n\
        AS $$ begin null; end; $$;\n";
    assert_eq!(said(dump), "quiet");
    assert_eq!(
        said(&dump.replace("search_path", "statement_timeout")),
        "defect"
    );
}

#[test]
fn a_setting_inside_the_body_or_a_text_is_no_setting_of_the_function() {
    for sql in [
        "create function f() returns void language plpgsql security definer as \
         'begin set search_path = public; end';",
        "create function f() returns void language plpgsql security definer as \
         $$ begin set search_path = public; end $$;",
        "create function f(a text default 'set search_path = x') returns void language plpgsql \
         security definer as $$ begin null; end $$;",
    ] {
        assert_eq!(said(sql), "defect", "{sql}");
    }
    let invoker = "create function f() returns text language sql as 'select ''security definer''';";
    assert_eq!(said(invoker), "quiet");
}

#[test]
fn a_loop_over_the_functions_is_for_a_reviewer() {
    let block = |filter: &str| {
        format!(
            "{OPEN}do $$ declare r record; begin for r in select p.oid::regprocedure as f from \
             pg_proc p join pg_namespace n on n.oid = p.pronamespace where {filter} loop \
             execute format('alter function %s set search_path = public', r.f); \
             end loop; end $$;"
        )
    };
    assert_eq!(
        said(&block("n.nspname = 'public' and p.prosecdef")),
        "review"
    );
    assert_eq!(said(&block("n.nspname = 'private'")), "defect");
    let before = block("n.nspname = 'public'").replace(OPEN, "") + OPEN;
    assert_eq!(
        said(&before),
        "defect",
        "the loop ran before the function was made"
    );
}

#[test]
fn helpers_of_tests_and_undo_files_are_not_part_of_the_database() {
    for path in [
        "supabase/tests/helpers.sql",
        "supabase/seed.sql",
        "db/rollback/1.sql",
    ] {
        let found = check(&[(path, OPEN)]);
        assert_eq!(found.len(), 1, "{path}");
        assert_eq!(found[0].grade, ViolationGrade::Review, "{path}");
        assert!(
            found[0].message.contains("production does not run"),
            "{path}"
        );
        // It hides no function that a migration makes.
        let found = check(&[(MIGRATION, OPEN), (path, OPEN)]);
        assert_eq!(found.len(), 1, "{path}");
        assert_eq!(found[0].grade, ViolationGrade::Defect, "{path}");
    }
    let drop = "drop function public.promote(uuid);";
    let undone = [
        (MIGRATION, OPEN),
        ("supabase/migrations/20240201000000_x.down.sql", drop),
    ];
    assert_eq!(check(&undone).len(), 1);
    assert!(check(&[(MIGRATION, OPEN), (LATER, drop)]).is_empty());
}

#[test]
fn two_projects_do_not_fix_each_others_function() {
    let fix = "alter function public.promote(uuid) set search_path = '';";
    let found = check(&[
        ("apps/a/supabase/migrations/1.sql", OPEN),
        ("apps/b/supabase/migrations/1.sql", OPEN),
        ("apps/b/supabase/migrations/2.sql", fix),
    ]);
    let defects: Vec<_> = found
        .iter()
        .filter(|v| v.grade == ViolationGrade::Defect)
        .collect();
    assert_eq!(defects.len(), 1, "{found:#?}");
    assert_eq!(defects[0].file, "apps/a/supabase/migrations/1.sql");
    assert_eq!(found.len(), 2, "the other one is held: {found:#?}");
}
