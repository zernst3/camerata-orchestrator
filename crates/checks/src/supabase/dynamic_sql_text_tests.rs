//! `SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1` against its own text: SQL that nobody outside can shape
//! stays quiet or is held for a reviewer, a value of unknown origin goes to one too, and hostile
//! look-alikes still fire.

use super::dynamic_sql_exec_checker::DynamicSqlExecInjectionChecker;
use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade};

fn found(sql: &str) -> Vec<ArchViolation> {
    let files = [(
        "supabase/migrations/0001_fn.sql".to_string(),
        sql.to_string(),
    )];
    DynamicSqlExecInjectionChecker.check(&RepoView {
        spec: "acme/app",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

/// `quiet`, `held` (a reviewer sees it with the reason why the text calls it correct), `review` or
/// `defect` about a function with this body. `p` and `c` are text parameters,
/// `v` and `r` local variables.
fn said(body: &str) -> &'static str {
    let vs = found(&format!(
        "create function public.f(p text, c text) returns void language plpgsql security definer \
         as $body$ declare v text; r record; {body} $body$;"
    ));
    assert!(vs.len() < 2, "{body}: {vs:#?}");
    match vs.first().map(|v| v.grade) {
        None => "quiet",
        Some(ViolationGrade::Defect) => "defect",
        Some(_)
            if vs[0]
                .message
                .contains("The rule text calls this correct because") =>
        {
            "held"
        }
        Some(_) => "review",
    }
}

fn each(bodies: &[&str], expected: &str) {
    let wrong = bodies.iter().filter(|body| said(body) != expected);
    let wrong: Vec<String> = wrong.map(|b| format!("{}: {b}", said(b))).collect();
    assert!(wrong.is_empty(), "not {expected}:\n{}", wrong.join("\n"));
}

#[test]
fn text_that_a_case_chooses_is_the_functions_own() {
    each(
        &[
            "begin execute 'select * from t order by a ' || case when p = 'desc' then 'desc' else 'asc' end; end;",
            "begin execute 'select * from t order by a ' || (case p when 'd' then 'desc' else 'asc' end) || ' limit 5'; end;",
            "begin execute format('select * from t order by a %s', case when p = 'desc' then 'desc' else 'asc' end); end;",
            "begin execute 'select 1' || case when p is null then '' else ' and a = ' || quote_literal(p) end; end;",
            "begin execute 'select 1' || case when p is null then '' else ' and a = ' || quote_literal(p) end || ' limit 5'; end;",
            "begin execute 'select 1' || case when p = 'a' then case c when 'b' then 'x' else 'y' end else 'z' end; end;",
            "begin v := case when p = 'desc' then 'desc' else 'asc' end; execute 'select a from t order by a ' || v; end;",
        ],
        "quiet",
    );
}

#[test]
fn a_case_that_hands_a_parameter_on_still_fires() {
    each(
        &[
            "begin execute 'select 1 ' || case when p = 'desc' then 'desc' else p end; end;",
            "begin execute 'select 1 ' || case when c = 'x' then lower(p) else 'asc' end; end;",
            "begin execute 'select 1 ' || case when c = 'x' then 'asc' end || p; end;",
            "begin execute 'select 1 ' || case when c = 'x' then 'a' || quote_literal(c) else 'b' || p end || 'x'; end;",
            "begin execute 'select 1 ' || case when c = 'a' then case c when 'b' then p else 'y' end else 'z' end; end;",
            "begin execute format('select 1 %s', case when true then 'a' || p else 'b' end); end;",
        ],
        "defect",
    );
}

#[test]
fn a_value_compared_with_a_fixed_list_before_is_held() {
    each(
        &[
            "begin if p not in ('name', 'created_at') then raise exception 'no'; end if; execute 'select * from t order by ' || p; end;",
            "begin if p is null or p not in ('name', 'created_at') then raise 'no'; end if; execute 'select * from t order by ' || p; end;",
            "begin if lower(p) not in ('asc', 'desc') then raise exception using message = 'no'; end if; execute format('select 1 order by a %s', p); end;",
            "begin if not (p in ('asc', 'desc')) then return; end if; execute 'select 1 order by a ' || p; end;",
            "begin if p <> all (array['asc', 'desc']) then return; end if; execute 'select 1 order by a ' || p; end;",
            "begin if not p = any (array['asc', 'desc']::text[]) then return; end if; execute 'select 1 order by a ' || p; end;",
            "begin if p not in ('asc', 'desc') then p := 'asc'; end if; execute 'select 1 order by a ' || p; end;",
            "begin if p not in ('a', 'b') then raise exception 'no'; end if; v := 'select * from t order by ' || p; execute v; end;",
            // The list may stand in a constant.
            "ok constant text[] := array['asc', 'desc']; begin if not (p = any (ok)) then return; end if; execute 'select 1 order by a ' || p; end;",
            // A handler that ends the function runs nothing with the value.
            "begin if p not in ('a', 'b') then raise exception 'no'; end if; execute 'select ' || p; exception when others then raise; end;",
            "begin if p not in ('select 1', 'select 2') then raise exception 'no'; end if; execute p; end;",
        ],
        "held",
    );
}

#[test]
fn a_comparison_that_lets_other_values_through_still_fires() {
    each(
        &[
            // The message goes out and the function goes on.
            "begin if p not in ('a', 'b') then raise notice 'odd'; end if; execute 'select ' || p; end;",
            "begin if p not in ('a', 'b') then return next; end if; execute 'select ' || p; end;",
            // Another parameter, another value.
            "begin if c not in ('a', 'b') then raise exception 'no'; end if; execute 'select ' || p; end;",
            "begin if left(p, 1) not in ('a', 'b') then raise exception 'no'; end if; execute 'select ' || p; end;",
            // Too late.
            "begin execute 'select ' || p; if p not in ('a', 'b') then raise exception 'no'; end if; end;",
            // Only in a comment or in a text.
            "begin /* if p not in ('a') then raise exception 'no'; end if; */ execute 'select ' || p; end;",
            "begin v := 'if p not in (''a'') then raise exception; end if;'; execute 'select ' || p; end;",
            // Only when something else holds too, and only when nothing else held before.
            "begin if c = 'x' and p not in ('a', 'b') then raise exception 'no'; end if; execute 'select ' || p; end;",
            "begin if c = 'x' then null; elsif p not in ('a', 'b') then raise exception 'no'; end if; execute 'select ' || p; end;",
            // In a branch, and with a handler that swallows it.
            "begin if c = 'x' then if p not in ('a', 'b') then raise exception 'no'; end if; end if; execute 'select ' || p; end;",
            "begin begin if p not in ('a', 'b') then raise exception 'no'; end if; exception when others then null; end; execute 'select ' || p; end;",
            "begin if p not in ('a', 'b') then raise exception 'no'; end if; exception when others then execute 'select ' || p; end;",
            // The list is the caller's.
            "begin if p not in ('a', c) then raise exception 'no'; end if; execute 'select ' || p; end;",
            "ok text[] := string_to_array(c, ','); begin if not (p = any (ok)) then return; end if; execute 'select ' || p; end;",
            "ok text[] := array['a']; begin ok := ok || c; if not (p = any (ok)) then return; end if; execute 'select ' || p; end;",
            // It is changed afterwards.
            "begin if p not in ('a', 'b') then raise exception 'no'; end if; p := p || c; execute 'select ' || p; end;",
        ],
        "defect",
    );
}

#[test]
fn a_comparison_in_a_branch_or_a_case_still_fires() {
    each(
        &[
            "begin if p in ('a', 'b') then execute 'select ' || p; end if; end;",
            "begin execute 'select ' || case when p in ('a', 'b') then p else 'a' end; end;",
        ],
        "defect",
    );
}

#[test]
fn names_that_postgresql_supplies_are_held() {
    each(
        &[
            "begin execute 'select count(*) from ' || TG_TABLE_NAME; end;",
            "begin execute format('select count(*) from %s.%s', tg_table_schema, tg_relname); end;",
            "begin for r in select * from pg_event_trigger_ddl_commands() loop execute 'alter table ' || r.object_identity || ' enable row level security'; end loop; end;",
            "begin for r in select object_identity from pg_catalog.pg_event_trigger_dropped_objects() where true loop execute format('select %L, %s', r.object_identity, r.object_identity); end loop; end;",
        ],
        "held",
    );
}

#[test]
fn look_alikes_of_those_names_still_fire() {
    each(
        &[
            // A variable of that name, a field of another record, and a query of the caller's own.
            "tg_table_name text := p; begin execute 'select count(*) from ' || tg_table_name; end;",
            "begin for r in select p as object_identity loop execute 'alter table ' || r.object_identity; end loop; end;",
            "begin for r in select e.*, p as object_identity from pg_event_trigger_ddl_commands() e loop execute 'alter table ' || r.object_identity; end loop; end;",
            "begin execute 'select count(*) from ' || TG_TABLE_NAME || p; end;",
            "begin execute 'select ' || NEW.object_identity; end;",
        ],
        "defect",
    );
}

#[test]
fn a_value_of_unknown_origin_is_for_a_reviewer() {
    each(
        &[
            "begin for r in select tablename from pg_tables loop execute 'analyze ' || r.tablename; end loop; end;",
            "begin select body into v from jobs where name = p; execute 'select ' || v; end;",
            "begin execute 'select * from ' || partition_name(); end;",
        ],
        "review",
    );
    let vs = found(
        "create function public.f() returns void language plpgsql as $$ begin \
         execute 'select * from ' || partition_name(); end; $$;",
    );
    let message = &vs[0].message;
    assert!(message.contains("does not show where"), "{message}");
    assert!(!message.contains("attacker"), "{message}");
}

#[test]
fn a_value_from_outside_still_fires_on_every_way() {
    each(
        &[
            "begin v := p; execute 'select ' || v; end;",
            "begin select lower(p) into v; execute 'select ' || v; end;",
            "begin select x into v from unnest(string_to_array(p, ',')) as x; execute 'select ' || v; end;",
            "begin foreach v in array string_to_array(p, ',') loop execute 'select ' || v; end loop; end;",
            "begin for r in select unnest(string_to_array(p, ',')) as x loop execute 'select ' || r.x; end loop; end;",
            "begin execute 'select ' || build_filter(p); end;",
            "begin execute 'select ' || $1; end;",
            "begin execute 'select ' || f.p; end;",
            "begin execute 'select ' || new.title; end;",
            "begin execute 'select ' || current_setting('request.headers'); end;",
            "begin execute 'select ' || (auth.jwt() ->> 'name'); end;",
            // The unknown value comes first, the one from outside second.
            "begin execute 'select ' || partition_name(); execute 'select ' || p; end;",
        ],
        "defect",
    );
}

#[test]
fn a_placeholder_is_matched_with_its_own_argument() {
    each(
        &[
            "begin execute format('select * from %I order by a %s', p, case when c = 'd' then 'desc' else 'asc' end); end;",
            "begin execute format('select %s from %I where a = %L', 'count(*)', p, c); end;",
            "begin execute format('select %2$s from %1$I', p, 'a'); end;",
            "begin execute format('select 5 %% 2, %s from %I', 'a', p); end;",
            "begin v := ' where a = ' || quote_literal(c); execute format('select * from %I %s', p, v); end;",
        ],
        "quiet",
    );
    each(
        &[
            "begin execute format('select %s from %I', p, 'a'); end;",
            "begin execute format('select %2$s from %1$I', 'a', p); end;",
            "begin execute format('select %1$I, %s', 'a', p); end;",
            "begin execute format('select %%%s', p); end;",
            "begin execute format('select %-10s from %I', p, c); end;",
            "begin execute format('select %*s from t', 5, p); end;",
            "begin execute format('select ' || '%I, %s', 'a', p); end;",
            "begin execute format('select %s, %I', variadic array[p, c]); end;",
        ],
        "defect",
    );
}

#[test]
fn a_value_that_the_body_shows_to_be_the_callers_is_not_called_unknown() {
    each(
        &[
            // Compared in one branch and used again after it.
            "begin if p in ('a', 'b') then execute 'select ' || p; end if; execute 'drop table ' || p; end;",
            // Through a field of a record.
            "begin r.name := p; execute 'select ' || r.name; end;",
            "begin select p into r.name; execute 'select ' || r.name; end;",
            "begin for r in select * from pg_event_trigger_ddl_commands() loop r.object_identity := p; execute 'analyze ' || r.object_identity; end loop; end;",
            // Through a bound value, a cursor and the second half of a query.
            "begin execute 'select lower($1)' into v using p; execute 'select ' || v; end;",
            "cur refcursor; begin open cur for select p; fetch cur into v; execute 'select ' || v; end;",
            "cur cursor for select p as x; begin for r in cur loop execute 'select ' || r.x; end loop; end;",
            "begin select name into v from jobs where false union select p; execute 'select ' || v; end;",
            // A procedure may set what it is given.
            "begin if p not in ('a', 'b') then raise exception 'no'; end if; call shuffle(p); execute 'select ' || p; end;",
        ],
        "defect",
    );
}

/// The comparison ends the function on every way to the statement, whatever stands beside it.
#[test]
fn what_stands_beside_the_comparison_does_not_undo_it() {
    let gate = "if p not in ('a', 'b') then raise exception 'no'; end if;";
    let run = "execute 'select ' || p;";
    let held = [
        format!("begin if c = 'x' then null; end if; {gate} {run} end;"),
        format!("begin for r in select 1 loop null; end loop; {gate} {run} end;"),
        format!("begin perform case when c = 'x' then 1 else 2 end; {gate} {run} end;"),
        format!("begin {gate} v := c; {run} end;"),
        format!("begin {gate} p := 'a'; {run} end;"),
        format!("begin p := lower(p); {gate} {run} end;"),
        "begin v := p; if v not in ('a', 'b') then return; end if; execute 'select ' || v; end;"
            .to_string(),
    ];
    each(&held.each_ref().map(String::as_str), "held");
    let fires = [
        // In a branch, behind a `case` and another `if`.
        format!("begin if c = 'x' then v := case when true then 'a' end; if true then null; end if; {gate} end if; {run} end;"),
        // The text was built before the parameter got its fixed value.
        "begin v := 'select ' || p; if p not in ('a', 'b') then p := 'a'; end if; execute v; end;".to_string(),
        format!("begin {gate} p := c; {run} end;"),
        format!("begin while c = 'x' loop {gate} end loop; {run} end;"),
        format!("begin if p not in ('a', 'b') then v := 'a'; end if; {run} end;"),
        "begin execute ('select ' || p); end;".to_string(),
        "begin v := 'a'; v := p; execute 'select ' || v; end;".to_string(),
        "begin execute 'select ' || case when c = 'a' then 'x' else (case when c = 'b' then p end) end; end;".to_string(),
    ];
    each(&fires.each_ref().map(String::as_str), "defect");
}

/// The first argument of `format()` is the statement itself.
#[test]
fn a_template_is_read_like_the_statement_that_it_is() {
    each(
        &[
            "begin execute format(p); end;",
            "begin execute format(p, 'a'); end;",
            "begin execute format(lower(p), 'a'); end;",
            "begin execute format('select ' || p || ' from %I', 'a'); end;",
            "begin v := 'select ' || p; execute format(v, 'a'); end;",
            "begin v := format(p, 'a'); execute v; end;",
            "begin v := 'select %s'; execute format(v, p); end;",
            "begin v := 'select %I'; v := v || ', %s'; execute format(v, 'a', p); end;",
        ],
        "defect",
    );
    each(
        &[
            "begin execute format('select 1'); end;",
            "begin v := 'select * from %I where a = %L'; execute format(v, p, c); end;",
            "begin execute format('select a from ' || '%I', p); end;",
            "begin v := 'select %s'; execute format(v, 'a'); end;",
            "begin execute format(case when c = 'a' then 'select %I' else 'drop table %I' end, p); end;",
        ],
        "quiet",
    );
    each(
        &["begin select body into v from jobs; execute format(v, 'a'); end;"],
        "review",
    );
}

/// What the finding about a function with this body calls the fault.
fn named(body: &str) -> String {
    let vs = found(&format!(
        "create function public.f(p text, c text) returns void language plpgsql security definer \
         as $body$ declare v text; w text; {body} $body$;"
    ));
    let Some(row) = vs.first() else {
        return "nothing".to_string();
    };
    let built = row.message.split_once("`EXECUTE` built with ");
    let built = built.map(|(_, rest)| rest.split([',', '.']).next().unwrap_or_default());
    let built = built.map(|rest| rest.split(" rather than").next().unwrap_or_default());
    match built {
        Some(built) => built.to_string(),
        None if row.message.contains("runs any SQL its caller sends") => "caller".to_string(),
        None => row.message.clone(),
    }
}

/// A row that names a `%s` sends the reader to look for one, and says that quoting helps.
#[test]
fn a_row_about_a_template_names_what_is_in_the_code() {
    let percent = "a `format()` call using the non-escaping `%s` placeholder with a non-literal \
                   argument";
    let joined = "string concatenation (`||`)";
    let cases = [
        ("begin execute format(p); end;", "caller"),
        ("begin execute format(p, c); end;", "caller"),
        ("begin execute format((p)::text, 'a'); end;", "caller"),
        ("begin v := format(p, 'a'); execute v; end;", "caller"),
        ("begin v := p; execute format(v); end;", "caller"),
        ("begin execute format('select ' || p || ' from %I', 'a'); end;", joined),
        ("begin execute format('select ' || p || ' from t where a = %L', c); end;", joined),
        ("begin v := 'select ' || p; execute format(v, 'a'); end;", joined),
        ("begin execute 'select 1 ' || format(p); end;", joined),
        ("begin v := 'select ' || p; w := v; execute w; end;", joined),
        ("begin v := 'select ' || p; w := v; w := 'select 1'; execute w; end;", "nothing"),
        ("begin v := 'select ' || p; execute rtrim(v, ','); end;", joined),
        ("begin if c = 'x' then v := 'select ' || p; else v := 'select 1'; end if; execute v; end;", joined),
        ("begin if c = 'x' then v := 'select ' || p; else v := 'select 1'; end if; v := 'select 2'; execute v; end;", "nothing"),
        ("begin if p not in ('a', 'b') then raise exception 'no'; end if; v := 'select ' || p; execute rtrim(v, ','); end;", "nothing"),
        ("begin execute format('select %s', p); end;", percent),
        ("begin v := 'select %s'; execute format(v, p); end;", percent),
        ("begin execute format(format('select %s', p)); end;", percent),
        ("begin select body into v from jobs; execute format(v, 'a'); end;", "a `format()` call"),
        ("begin if p not in ('a', 'b') then raise exception 'no'; end if; execute format(p); end;", "a `format()` call"),
    ];
    let wrong = cases.iter().filter(|(body, says)| named(body) != *says);
    let wrong: Vec<String> = wrong.map(|(b, _)| format!("{}: {b}", named(b))).collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_statement_from_the_caller_stays_one_through_a_function() {
    let cases = [
        ("begin execute trim(p); end;", "caller"),
        ("begin execute rtrim(p, ';'); end;", "caller"),
        ("begin execute lower(p); end;", "caller"),
        ("begin execute replace(p, 'a', 'b'); end;", "caller"),
        ("begin execute coalesce(p, 'select 1'); end;", "caller"),
        ("begin execute coalesce(nullif(trim(p), ''), 'select 1'); end;", "caller"),
        ("begin v := ''; v := p; execute v; end;", "caller"),
        ("begin v := null; v := trim(p); w := v; execute w; end;", "caller"),
        ("begin p := trim(p); execute p; end;", "caller"),
        ("begin v := 'select 1'; if p is not null then v := p; end if; execute v; end;", "caller"),
        ("begin v := 'select 1'; v := p; w := v; execute w; end;", "caller"),
        ("begin v := p; v := 'select 1'; execute v; end;", "nothing"),
        ("begin v := p; select body into v from jobs where name = v; execute v; end;", "nothing"),
        ("begin v := 'select 1'; if p not in ('a', 'b') then raise exception 'no'; end if; v := p; execute v; end;", "nothing"),
        ("begin v := 'select 1'; v := p; w := trim(v); execute w; end;", "caller"),
        ("begin v := p; if p not in ('a', 'b') then p := 'a'; end if; execute v; end;", "caller"),
        ("begin if p is null then p := 'select 1'; end if; execute p; end;", "caller"),
        ("begin if c = 'x' then v := p; else v := 'select 1'; end if; execute v; end;", "caller"),
        ("begin if c = 'x' then v := p; elsif c = 'y' then v := 'select 1'; end if; execute v; end;", "caller"),
        ("begin case c when 'x' then v := p; when 'y' then v := 'select 1'; else v := 'select 2'; end case; execute v; end;", "caller"),
        ("begin v := p; for i in 1..2 loop v := 'select 1'; end loop; execute v; end;", "caller"),
        ("begin v := p; begin v := 'select 1'; exception when others then null; end; execute v; end;", "caller"),
        ("begin begin v := p; perform 1 / 0; exception when others then v := 'select 1'; end; execute v; end;", "caller"),
        ("begin if c = 'x' then if c = 'z' then null; end if; v := p; else begin v := 'select 1'; end; end if; execute v; end;", "caller"),
        ("begin if c = 'x' then v := p; else v := 'select ' || p; end if; execute v; end;", "caller"),
        ("begin if c = 'x' then v := 'select ' || p; else v := p; end if; execute v; end;", "caller"),
        ("begin v := p; begin drop table if exists t; v := 'select 1'; exception when others then null; end; execute v; end;", "caller"),
        ("begin v := p; begin null; end; if c = 'x' then v := 'select 1'; end if; execute v; end;", "caller"),
        // Every way sets something else.
        ("begin v := p; case c when 'x' then v := 'select 1'; when 'y' then v := 'select 2'; end case; execute v; end;", "nothing"),
        ("begin v := p; loop case c when 'x' then v := 'select 1'; exit when c is null; else v := 'select 2'; end case; execute v; end loop; end;", "nothing"),
        ("begin if p = 'a' then p := 'select 1'; else p := 'select 2'; end if; execute p; end;", "nothing"),
        ("begin v := p; case c when 'x' then v := 'select 1'; else v := 'select 2'; end case; execute v; end;", "nothing"),
        ("begin v := p; begin v := 'select 1'; end; execute v; end;", "nothing"),
        ("begin v := p; drop table if exists t; v := 'select 1'; execute v; end;", "nothing"),
        ("begin v := p; if c = 'x' then null; end if; v := 'select 1'; execute v; end;", "nothing"),
        // One of a fixed list, or no longer the caller's.
        ("begin if p not in ('a', 'b') then raise exception 'no'; end if; execute lower(p); end;", "nothing"),
        ("begin if p not in ('a', 'b') then raise exception 'no'; end if; v := trim(p); execute v; end;", "nothing"),
        ("begin p := trim(p); if p not in ('a', 'b') then raise exception 'no'; end if; execute p; end;", "nothing"),
        ("begin p := trim(p); if p not in ('a', 'b') then p := 'a'; end if; v := p; execute v; end;", "nothing"),
        ("begin p := 'select 1'; execute p; end;", "nothing"),
        ("n int; begin n := p; execute n; end;", "nothing"),
        ("begin v := ''; execute v; end;", "nothing"),
        ("begin v := 'select 1'; execute lower(v); end;", "nothing"),
        ("begin execute coalesce(v, 'select 1'); end;", "nothing"),
        ("begin execute md5(p); end;", "nothing"),
    ];
    let wrong = cases.iter().filter(|(body, says)| named(body) != *says);
    let wrong: Vec<String> = wrong.map(|(b, _)| format!("{}: {b}", named(b))).collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A fixed value for a parameter comes too late only for what gets into the statement as it was.
#[test]
fn a_value_that_reaches_no_statement_changes_nothing() {
    let list = "if p not in ('asc', 'desc') then p := 'asc'; end if;";
    let run = "execute 'select a from t order by a ' || p;";
    let with = |declared: &str, before: &str, run: &str| {
        let vs = found(&format!(
            "create function public.f(p text, c text) returns void language plpgsql security \
             definer as $body$ declare {declared} begin {before} {list} {run} end; $body$;"
        ));
        let row = vs.first().expect("a row");
        row.grade == ViolationGrade::Defect
    };
    for (declared, before, run) in [
        ("n int;", "n := length(p);", run),
        ("v text;", "v := p;", run),
        ("v text;", "v := 'x' || p; raise notice '%', v;", run),
        ("v text; w text;", "v := p; w := v;", run),
        (
            "v text;",
            "v := quote_literal(p);",
            "execute 'select ' || v || ' order by ' || p;",
        ),
        (
            "v text;",
            "v := p;",
            "execute 'select ' || quote_literal(v) || ' order by ' || p;",
        ),
        (
            "v text;",
            "v := p;",
            "execute 'select $1 order by ' || p using v;",
        ),
        (
            "n int;",
            "n := length(p);",
            "execute 'select ' || n || ' order by ' || p;",
        ),
    ] {
        assert!(!with(declared, before, run), "held: {before} {run}");
    }
    for (declared, before, run) in [
        ("v text;", "v := 'select ' || p;", "execute v;"),
        (
            "v text; w text;",
            "v := p;",
            "w := v; execute 'select 1 order by ' || w;",
        ),
        (
            "v text; w text;",
            "v := p; w := 'select ' || v;",
            "execute w;",
        ),
        ("v text;", "select p into v;", "execute 'select ' || v;"),
        ("v text;", "v := p;", "execute format('select %s', v);"),
    ] {
        assert!(with(declared, before, run), "a fault: {before} {run}");
    }
}

fn names_all(cases: &[(&str, &str)]) {
    let wrong = cases.iter().filter(|(body, says)| named(body) != *says);
    let wrong: Vec<String> = wrong
        .map(|(b, says)| format!("{} and not {says}: {b}", named(b)))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const JOINED: &str = "string concatenation (`||`)";

/// A query that fills a variable is one more value of it, in its place.
#[test]
fn a_query_sets_a_variable_like_an_assignment() {
    names_all(&[
        ("begin select body into v from jobs; if v is null then v := format(p, c); end if; execute v; end;", "caller"),
        ("begin select body into v from jobs; if v is null then v := p; end if; execute v; end;", "caller"),
        ("begin select body into v from jobs; if v is null then v := 'select ' || p; end if; execute v; end;", JOINED),
        ("begin select p into v; execute v; end;", "caller"),
        ("begin select 'a', p into w, v; execute v; end;", "caller"),
        ("begin select into v p; execute v; end;", "caller"),
        ("begin select into strict v trim(p) as text from jobs; execute v; end;", "caller"),
        ("begin select 'select ' || p into v; execute v; end;", JOINED),
        ("begin select format('select %L, x', c) || p into v from jobs where a = c; execute v; end;", JOINED),
        ("begin v := p; insert into jobs values (1); execute v; end;", "caller"),
        ("begin v := p; if c = 'x' then select body into v from jobs; end if; execute v; end;", "caller"),
        ("begin foreach v in array p loop execute v; end loop; end;", "caller"),
        ("begin foreach v slice 1 in array p::text[] loop execute v; end loop; end;", "caller"),
        ("begin foreach v in array array['select 1', 'select 2'] loop execute v; end loop; end;", "nothing"),
        ("begin v := p; foreach v in array array['select 1', 'select 2'] loop execute v; end loop; end;", "nothing"),
        ("begin v := 'select 1'; <<each>> foreach v in array p loop execute v; end loop; end;", "caller"),
        ("begin v := 'select 1'; loop select p into v; exit; end loop; execute v; end;", "caller"),
        ("begin v := p; fetch k into v; execute v; end;", "nothing"),
        ("begin foreach v in array string_to_array(p, ';') loop execute v; end loop; end;", "caller"),
        ("begin foreach v in array regexp_split_to_array(trim(p), ';') loop execute v; end loop; end;", "caller"),
        ("begin foreach v in array array['select 1', p] loop execute v; end loop; end;", "caller"),
        ("begin foreach v in array array['select 1', 'select ' || p]::text[] loop execute v; end loop; end;", JOINED),
        ("begin foreach v in array string_to_array('select 1;select 2', ';') loop execute v; end loop; end;", "nothing"),
        // A value out of a fixed list, and one that comes to the list too late.
        ("begin if p not in ('a', 'b') then raise exception 'no'; end if; v := p; execute v; end;", "a parameter"),
        ("begin if p not in ('a', 'b') then raise exception 'no'; end if; select p into v; execute v; end;", "a parameter"),
        ("begin if p not in ('a', 'b') then raise exception 'no'; end if; select p into v from jobs; execute v; end;", "nothing"),
        ("begin select p into v; if p not in ('a', 'b') then p := 'a'; end if; execute v; end;", "caller"),
        ("begin select 'select ' || p into v; if p not in ('a', 'b') then p := 'a'; end if; execute v; end;", JOINED),
        ("begin select 'select ' || quote_literal(p) into v; execute v; end;", "nothing"),
        ("begin select 'select ' || quote_literal(p) into w; v := w || c; execute v; end;", JOINED),
        // The query is the last to set it.
        ("begin v := p; select body into v from jobs; execute v; end;", "nothing"),
        ("begin v := p; select body, 1 into v, w from jobs; execute v; end;", "nothing"),
        ("begin v := p; select 'a', p into v, w; execute v; end;", "nothing"),
        ("begin v := p; execute 'select 1' into v; execute v; end;", "nothing"),
        ("begin v := p; insert into jobs values (1) returning body into v; execute v; end;", "nothing"),
        ("begin v := p; for v in select body from jobs loop execute v; end loop; end;", "nothing"),
    ]);
}

/// What a branch leaves counts only when the function goes on behind it.
#[test]
fn a_branch_that_ends_the_function_leaves_nothing() {
    let fixed = |other: &str| {
        format!("begin if p = 'a' then p := 'select 1'; elsif p = 'b' then p := 'select 2'; else {other} end if; execute p; end;")
    };
    let nothing = [
        fixed("raise exception 'no';"),
        fixed("raise 'no';"),
        fixed("raise using message = 'no';"),
        fixed("return;"),
        fixed("raise notice 'no'; raise exception 'no';"),
        fixed("if c = 'x' then raise exception 'no'; else return; end if;"),
        fixed("begin raise exception 'no'; end;"),
        "begin case p when 'a' then p := 'select 1'; else raise exception 'no'; end case; execute p; end;".to_string(),
        "begin v := lower(p); if v = 'a' then v := 'select 1'; else return; end if; execute v; end;".to_string(),
        "begin v := 'select ' || p; if c = 'a' then v := 'select 1'; else return; end if; execute v; end;".to_string(),
        "begin v := p; if c = 'x' then return; end if; v := 'select 1'; execute v; end;".to_string(),
        "begin if c = 'x' then v := p; return; end if; v := 'select 1'; execute v; end;".to_string(),
        "begin if c = 'x' then v := p; return; else v := 'select 1'; end if; execute v; end;".to_string(),
        "begin v := 'select 1'; begin perform 1; exception when no_data_found then v := p; return; end; execute v; end;".to_string(),
        "begin loop loop v := p; exit; end loop; v := 'select 1'; exit; end loop; execute v; end;".to_string(),
        "begin begin perform 1; v := p; exception when others then v := 'select 1'; end; v := 'select 2'; execute v; end;".to_string(),
        "begin begin v := 'select 1'; exception when others then v := p; raise; end; execute v; end;".to_string(),
        "begin loop v := 'select 1'; exit; v := p; end loop; execute v; end;".to_string(),
        "begin loop loop v := p; exit when c = 'x'; end loop; v := 'select 1'; exit; end loop; execute v; end;".to_string(),
        "begin begin v := p; perform 1; v := 'select 1'; exception when others then v := 'select 2'; end; execute v; end;".to_string(),
    ];
    names_all(
        &nothing
            .iter()
            .map(|body| (body.as_str(), "nothing"))
            .collect::<Vec<_>>(),
    );
    let sent = [
        fixed("raise notice 'no';"),
        fixed("raise warning 'no';"),
        fixed("return query select 1;"),
        fixed("return next 1;"),
        fixed("if c = 'x' then raise exception 'no'; end if;"),
        // The loop is over, and the function is not.
        "begin loop if p = 'a' then p := 'select 1'; else exit; end if; end loop; execute p; end;".to_string(),
        "begin loop if c = 'x' then v := p; exit; end if; v := 'select 1'; end loop; execute v; end;".to_string(),
        "begin loop v := p; exit when c = 'x'; v := 'select 1'; end loop; execute v; end;".to_string(),
        "begin for i in 1..2 loop if c = 'x' then v := p; continue; end if; v := 'select 1'; end loop; execute v; end;".to_string(),
        "begin <<outer>> loop loop if c = 'x' then v := p; exit outer; end if; v := 'select 1'; exit; end loop; v := 'select 1'; end loop; execute v; end;".to_string(),
        "begin loop loop v := p; exit when c = 'x'; end loop; exit; end loop; execute v; end;".to_string(),
        "begin begin v := p; perform 1; v := 'select 1'; exception when others then null; end; execute v; end;".to_string(),
        "begin begin v := p; insert into jobs values (1); v := 'select 1'; exception when others then null; end; execute v; end;".to_string(),
        "begin v := 'select 1'; loop exit when c = 'x'; v := p; end loop; execute v; end;".to_string(),
        "begin begin v := p; select 1 into n; v := 'select 1'; exception when others then null; end; execute v; end;".to_string(),
        "begin begin v := p; execute 'select 1'; v := 'select 1'; exception when others then null; end; execute v; end;".to_string(),
        "begin v := 'select 1'; v := p; n := 1 / 0; exception when others then execute v; end;".to_string(),
        "begin v := p; if c = 'x' then v := 'select 1'; elsif c = 'y' then v := 'select 2'; end if; execute v; end;".to_string(),
        // The handler gets what was there at the error.
        "begin begin if c = 'x' then v := p; raise exception 'no'; end if; v := 'select 1'; exception when others then null; end; execute v; end;".to_string(),
        "begin begin begin v := p; raise exception 'no'; end; exception when others then null; end; execute v; end;".to_string(),
        "begin begin perform 1; exception when no_data_found then return; when others then v := p; end; execute v; end;".to_string(),
        "begin begin perform 1; exception when no_data_found then v := p; when others then v := 'select 1'; end; execute v; end;".to_string(),
        // An assignment in the first branch and none in the other one.
        "begin v := p; if c = 'x' then v := 'select 1'; else null; end if; execute v; end;".to_string(),
    ];
    names_all(
        &sent
            .iter()
            .map(|body| (body.as_str(), "caller"))
            .collect::<Vec<_>>(),
    );
}

/// `declare v text := ...` sets a variable as `v := ...` does.
#[test]
fn a_start_value_in_the_declaration_counts() {
    let row = |declared: &str, body: &str| {
        let vs = found(&format!(
            "create function public.f(p text, c text) returns void language plpgsql security \
             definer as $body$ declare {declared} begin {body} end; $body$;"
        ));
        match vs.first() {
            None => "nothing",
            Some(v) if v.message.contains("runs any SQL its caller sends") => "caller",
            Some(v) if v.message.contains("calls this correct because") => "held",
            Some(v) if v.message.contains(JOINED) && v.grade == ViolationGrade::Defect => "joined",
            Some(_) => "other",
        }
    };
    let list = "if p not in ('a', 'b') then raise exception 'no'; end if;";
    for (declared, body, says) in [
        ("v text := 'select ' || p;", "execute v;", "joined"),
        ("v text default 'select ' || p;", "execute v;", "joined"),
        ("v text = 'select ' || p;", "execute v;", "joined"),
        (
            "v constant text not null := 'select ' || p;",
            "execute v;",
            "joined",
        ),
        (
            "n int; v varchar(200) := 'select ' || p; w text;",
            "execute v;",
            "joined",
        ),
        (
            "v text := 'select ' || p; w text := v;",
            "execute w;",
            "joined",
        ),
        (
            "v text := p;",
            "if c = 'x' then v := 'select 1'; end if; execute v;",
            "caller",
        ),
        ("v text := p;", "execute v;", "caller"),
        (
            "n int;",
            "declare v text := 'select ' || p; begin execute v; end;",
            "joined",
        ),
        (
            "v text := 'select ' || quote_literal(p);",
            "execute v;",
            "nothing",
        ),
        (
            "v text := 'select ' || p;",
            "v := 'select 1'; execute v;",
            "nothing",
        ),
        (
            "v text := 'select 1'; w text := p;",
            "execute v;",
            "nothing",
        ),
        ("p text := 'select 1';", "execute p;", "nothing"),
        (
            "k cursor for select body from jobs; v text;",
            "execute v;",
            "nothing",
        ),
    ] {
        assert_eq!(row(declared, body), says, "{declared} {body}");
    }
    let checked = format!("{list} v := 'select ' || p; execute v;");
    assert_eq!(row("v text;", &checked), "held");
    let checked = format!("{list} select 'select ' || p into v; execute v;");
    assert_eq!(row("v text;", &checked), "held");
    let checked = format!("{list} execute coalesce('select ' || p, 'select 1');");
    assert_eq!(row("v text;", &checked), "held");
}

#[test]
fn a_statement_from_the_caller_stays_one_through_a_choice() {
    names_all(&[
        (
            "begin execute coalesce('select ' || p, 'select 1'); end;",
            JOINED,
        ),
        ("begin execute left(p, 200); end;", "caller"),
        ("begin execute substr(p, 1, 200); end;", "caller"),
        (
            "begin v := case when c = 'x' then p else 'select 1' end; execute v; end;",
            "caller",
        ),
        (
            "begin execute case when c = 'x' then 'select 1' else trim(p) end; end;",
            "caller",
        ),
        (
            "begin v := case when c = 'x' then 'select ' || p else 'select 1' end; execute v; end;",
            JOINED,
        ),
        (
            "begin v := coalesce(format('select %L', p), 'select ' || c); execute v; end;",
            JOINED,
        ),
        (
            "begin v := case when p = 'x' then 'select 1' else 'select 2' end; execute v; end;",
            "nothing",
        ),
        (
            "begin v := coalesce('select ' || quote_literal(p), 'select 1'); execute v; end;",
            "nothing",
        ),
        (
            "begin execute coalesce('select ' || p::uuid, 'select 1'); end;",
            "nothing",
        ),
    ]);
}

/// Open for real, and without a row. A repair turns its line around.
#[test]
fn statements_from_the_caller_that_no_row_shows() {
    names_all(&[
        // The second time through the loop.
        ("begin v := 'select 1'; for i in 1..2 loop execute v; v := p; end loop; end;", "nothing"),
        // The sum fails, and the handler goes on with the value from before.
        ("begin begin v := p; n := 1 / length(c); v := 'select 1'; exception when others then null; end; execute v; end;", "nothing"),
        // A name of a query that stands inside another one.
        ("begin select q into v from (select p as q) as x; execute v; end;", "nothing"),
        ("begin select x into v from unnest(array[p]) as x; execute v; end;", "nothing"),
        ("begin for r in select p as q loop execute r.q; end loop; end;", "nothing"),
        ("begin for r in select 'drop table ' || tablename as q from pg_tables loop execute r.q; end loop; end;", "nothing"),
        ("begin for v in select regexp_split_to_table(p, ';') loop execute v; end loop; end;", "nothing"),
        ("begin execute (select p); end;", "nothing"),
        // The first call makes the template of the second one.
        ("begin select format('select %%s', p) into v; execute format(v, p); end;", "nothing"),
    ]);
}
