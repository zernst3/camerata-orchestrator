//! `SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1` and `SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1` against
//! their own texts: correct functions are held for a reviewer with the reason, what the code leaves
//! open goes to one too, and hostile look-alikes of each still fire. Only a function that shows by
//! itself that it can't be the fault is quiet.

use super::cross_tenant_definer_read_checker::CrossTenantDefinerReadChecker;
use super::privileged_no_authz_checker::PrivilegedFunctionNoAuthzChecker;
use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade};

const MIGRATION: &str = "supabase/migrations/0001_fn.sql";

fn check(checker: &dyn ArchChecker, files: &[(&str, &str)]) -> Vec<ArchViolation> {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(path, text)| ((*path).to_string(), (*text).to_string()))
        .collect();
    checker.check(&RepoView {
        spec: "acme/app",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

/// `quiet`, `held` (a reviewer sees why the text calls it correct), `review` or `defect` about the function `public.f`.
fn said(checker: &dyn ArchChecker, files: &[(&str, &str)]) -> &'static str {
    let found = check(checker, files);
    let mut hits = found
        .iter()
        .filter(|v| v.object.as_deref() == Some("public.f"));
    let correct = "The rule text calls this correct because";
    let answer = match hits.next() {
        None => "quiet",
        Some(v) if v.grade == ViolationGrade::Defect => "defect",
        Some(v) if v.message.contains(correct) => "held",
        Some(_) => "review",
    };
    assert!(hits.next().is_none(), "{found:#?}");
    answer
}

fn definer(params: &str, returns: &str, body: &str) -> String {
    format!(
        "create function public.f({params}) returns {returns} language plpgsql security definer \
         as $$ {body} $$;\n"
    )
}

/// The write rule on a function with this body, after `more` SQL.
fn write_with(more: &str, body: &str) -> &'static str {
    let sql = format!(
        "{more}\n{}",
        definer("p_id uuid, p_name text", "void", body)
    );
    said(&PrivilegedFunctionNoAuthzChecker, &[(MIGRATION, &sql)])
}

fn write(body: &str) -> &'static str {
    write_with("", body)
}

/// The read rule on a function with this body, after `more` SQL.
fn read_with(more: &str, returns: &str, body: &str) -> &'static str {
    let sql = format!(
        "{more}\n{}",
        definer("p_id uuid, p_org uuid", returns, body)
    );
    said(&CrossTenantDefinerReadChecker, &[(MIGRATION, &sql)])
}

fn read(body: &str) -> &'static str {
    read_with("", "setof invoices", body)
}

const DELETE: &str = "begin delete from invoices where id = p_id; end;";
const INVOICES: &str = "begin return query select * from invoices where org_id = p_org; end;";

#[test]
fn the_planted_functions_are_defects() {
    assert_eq!(write(DELETE), "defect");
    assert_eq!(read(INVOICES), "defect");
}

#[test]
fn the_advice_refuses_a_visitor_without_a_user_id() {
    // `if auth.uid() <> owner_id then raise` lets a visitor through, because null is not true.
    let sql = definer("p_id uuid", "void", DELETE);
    let found = check(&PrivilegedFunctionNoAuthzChecker, &[(MIGRATION, &sql)]);
    let read_sql = definer("p_org uuid", "setof invoices", INVOICES);
    let more = check(&CrossTenantDefinerReadChecker, &[(MIGRATION, &read_sql)]);
    for v in found.iter().chain(&more) {
        assert!(!v.message.contains("if auth.uid() <>"), "{}", v.message);
        assert!(v.message.contains("is distinct from"), "{}", v.message);
    }
    assert_eq!(found.len() + more.len(), 2);
}

// ── What counts as a write ──────────────────────────────────────────────────────────────────

#[test]
fn a_word_in_a_message_or_a_row_lock_is_no_write_and_in_any_other_text_it_is() {
    for body in [
        "begin raise exception 'You cannot delete this'; end;",
        "begin perform 1 from jobs where id = p_id for update; end;",
        "begin perform 1 from jobs for no key update skip locked; end;",
    ] {
        assert_eq!(write(body), "quiet", "{body}");
    }
    // A word in any other text may be handed to something that runs it.
    for body in [
        "begin if p_name = 'insert' then null; end if; end;",
        "begin perform run_sql('delete from invoices'); end;",
        "begin raise notice 'done: %', run_sql('delete from invoices'); end;",
        "begin raise exception using message = run_sql('delete from invoices'); end;",
    ] {
        assert_eq!(write(body), "defect", "{body}");
    }
}

#[test]
fn a_write_in_any_form_is_still_a_write() {
    for body in [
        "begin execute 'delete from invoices where id = $1' using p_id; end;",
        "begin execute format('update %I set a = 1', 'invoices'); end;",
        "begin perform dblink_exec('x', 'delete from invoices'); end;",
        "begin perform 1 from jobs for update; update invoices set paid = true where id = p_id; end;",
        "begin raise notice 'delete'; delete from invoices where id = p_id; end;",
        "begin insert into user_roles (user_id, role) values (p_id, p_name); end;",
        "begin insert into admins (user_id) values (p_id); end;",
    ] {
        assert_eq!(write(body), "defect", "{body}");
    }
}

// ── A check in a function that is called ────────────────────────────────────────────────────

const MEMBER: &str = "create function public.is_member(p_org uuid) returns boolean language sql \
    security definer as $$ select exists (select 1 from members where org_id = p_org \
    and user_id = auth.uid()) $$;";
const MEMBER_BY_ID: &str = "create function public.is_member(p_user uuid, p_org uuid) returns \
    boolean language sql security definer as $$ select exists (select 1 from members \
    where org_id = p_org and user_id = p_user) $$;";

#[test]
fn a_call_to_a_function_that_asks_for_the_caller_is_no_check_by_itself() {
    let write_body = "begin if not is_member(p_id) then raise exception 'no'; end if; \
        delete from invoices where id = p_id; end;";
    let read_body = "begin if not public.is_member(p_org) then raise exception 'no'; end if; \
        return query select * from invoices where org_id = p_org; end;";
    assert_eq!(write_with(MEMBER, write_body), "defect");
    assert_eq!(read_with(MEMBER, "setof invoices", read_body), "defect");
    // Named like a check, it is a question.
    let named = |sql: &str| sql.replace("is_member", "is_owner");
    assert_eq!(write_with(&named(MEMBER), &named(write_body)), "review");
    let by_name = read_with(&named(MEMBER), "setof invoices", &named(read_body));
    assert_eq!(by_name, "review");
    // The helper of a helper.
    let guard = format!(
        "{MEMBER} create function public.guard(p_org uuid) returns void language plpgsql as \
         $$ begin if not is_member(p_org) then raise exception 'no'; end if; end $$;"
    );
    let body = "begin perform guard(p_id); delete from invoices where id = p_id; end;";
    assert_eq!(write_with(&guard, body), "defect");
    let by_email = "begin if auth.email() <> 'a@example.com' then raise exception 'no'; end if; \
         delete from invoices where id = p_id; end;";
    assert_eq!(write(by_email), "defect");
    // Only a name says that this is a secret.
    let by_name = "begin delete from invoices i using links e where p_name = e.token; end;";
    assert_eq!(write(by_name), "review");
    // Nobody can see what a function from elsewhere does.
    assert_eq!(write(&named(write_body)), "review");
    assert_eq!(read(&named(read_body)), "review");
    assert_eq!(write(write_body), "defect");
    assert_eq!(read(read_body), "defect");
}

/// The reviewer is told that a check shows nothing only when its text was read.
#[test]
fn a_check_that_no_file_defines_is_not_called_empty() {
    let body = "begin if not is_owner(p_id) then raise exception 'no'; end if; \
        delete from invoices where id = p_id; end;";
    let empty = "create function public.is_owner(p_id uuid) returns boolean language sql \
        as $$ select true $$;";
    for (more, told, not_told) in [
        ("", "no file defines that one", "shows none"),
        (empty, "shows none", "no file defines that one"),
    ] {
        let sql = format!(
            "{more}\n{}",
            definer("p_id uuid, p_name text", "void", body)
        );
        let found = check(&PrivilegedFunctionNoAuthzChecker, &[(MIGRATION, &sql)]);
        let row = found
            .iter()
            .find(|v| v.object.as_deref() == Some("public.f"));
        let message = &row.expect("a row about the function").message;
        assert!(message.contains(told), "{message}");
        assert!(!message.contains(not_told), "{message}");
    }
}

#[test]
fn a_call_that_checks_nobody_does_not_count() {
    // The user id comes from the caller.
    let body = "begin if not is_member(p_id, p_id) then raise exception 'no'; end if; \
        delete from invoices where id = p_id; end;";
    assert_eq!(write_with(MEMBER_BY_ID, body), "defect");
    let body = "begin if not is_member(p_id, p_org) then raise exception 'no'; end if; \
        return query select * from invoices where org_id = p_org; end;";
    assert_eq!(read_with(MEMBER_BY_ID, "setof invoices", body), "defect");
    // An overload that checks nobody makes the name say nothing.
    let both = format!("{MEMBER}{MEMBER_BY_ID}");
    let body = "begin perform is_member(p_id, p_id); delete from invoices where id = p_id; end;";
    assert_eq!(write_with(&both, body), "defect");
    // Named like a check, and true for everyone or for whoever sends the right id.
    for helper in [
        "create function public.is_admin() returns boolean language sql as $$ select true $$;",
        "create function public.is_admin() returns boolean language sql as \
         $$ select exists (select 1 from admins) $$;",
    ] {
        let body = "begin if not is_admin() then raise exception 'no'; end if; \
            delete from invoices where id = p_id; end;";
        assert_eq!(write_with(helper, body), "review", "{helper}");
        let body = "begin if not is_admin() then raise exception 'no'; end if; \
            return query select * from invoices where org_id = p_org; end;";
        assert_eq!(read_with(helper, "setof invoices", body), "review");
    }
    for body in [
        "begin -- is_member(p_id)\n delete from invoices where id = p_id; end;",
        "begin raise notice 'is_member(p_id)'; delete from invoices where id = p_id; end;",
        "begin raise notice 'auth.uid()'; delete from invoices where id = p_id; end;",
        "begin insert into member_access (user_id, org_id) values (p_id, p_id); end;",
        "begin insert into user_roles (user_id, role) values (p_id, 'admin'); end;",
    ] {
        assert_eq!(write_with(MEMBER, body), "defect", "{body}");
    }
}

#[test]
fn the_function_the_api_runs_before_each_request_is_open_to_a_call_as_well() {
    let hook = "alter role authenticator set pgrst.db_pre_request = 'public.f';";
    assert_eq!(write_with(hook, DELETE), "defect");
}

// ── A secret ────────────────────────────────────────────────────────────────────────────────

#[test]
fn a_code_that_is_compared_is_no_check() {
    for body in [
        "begin update teams set joined = now() where invite_code = p_name; end;",
        "begin delete from holds where access_key = p_name; end;",
        "begin if crypt(p_name, v_pin_hash) <> v_pin_hash then raise exception 'no'; end if; \
         delete from holds where id = p_id; end;",
    ] {
        assert_eq!(write(body), "defect", "{body}");
    }
    assert_eq!(
        read("begin return query select * from invoices where share_code = p_org; end;"),
        "defect"
    );
}

#[test]
fn a_column_that_only_sounds_like_a_code_is_no_secret() {
    for body in [
        "begin delete from rates where country_code = p_name; end;",
        "begin update settings set value = p_name where key = p_name; end;",
        "begin update teams set invite_code = p_name where id = p_id; end;",
        "begin delete from pins where id = p_id; end;",
        "begin delete from rows where foreign_key = p_id; end;",
    ] {
        assert_eq!(write(body), "defect", "{body}");
    }
}

// ── Functions made for visitors ─────────────────────────────────────────────────────────────

#[test]
fn a_write_that_looks_narrow_fires_like_any_other() {
    for body in [
        "begin insert into contact_messages (email, message) values (p_name, p_name); end;",
        "begin insert into waitlist (email) values (p_name) on conflict do nothing; end;",
        "begin insert into poll_votes (poll_id, choice) values (p_id, p_name); end;",
        "begin update posts set view_count = view_count + 1 where id = p_id; end;",
        "begin update posts set views = coalesce(views, 0) + 1, updated_at = now() where id = p_id; end;",
    ] {
        assert_eq!(write(body), "defect", "{body}");
    }
}

#[test]
fn a_write_that_is_not_narrow_still_fires() {
    for body in [
        "begin insert into notes (user_id, body) values (p_id, p_name); end;",
        "begin insert into posts (author_id, body) values (p_id, p_name); end;",
        "begin insert into teams (name, plan) values (p_name, 'pro'); end;",
        "begin insert into messages values (p_id, p_name); end;",
        "begin insert into credits (label) values (p_name); end;",
        "begin insert into waitlist (email) values (p_name); delete from waitlist where id = p_id; end;",
        "begin insert into waitlist (email) values (p_name) on conflict (email) do update set admin = true; end;",
        "begin update accounts set balance = balance + 1 where id = p_id; end;",
        "begin update posts set views = p_id where id = p_id; end;",
        "begin update posts set views = views + p_id where id = p_id; end;",
        "begin update posts set views = views + 1, title = p_name where id = p_id; end;",
        "begin update posts set views = views + 1 where id = p_id; execute p_name; end;",
    ] {
        assert_eq!(write(body), "defect", "{body}");
    }
}

// ── Who can call it ─────────────────────────────────────────────────────────────────────────

/// Both rules on `more` rights statements after their planted function.
fn both(more: &str, files: &[(&str, &str)]) -> (&'static str, &'static str) {
    let sql = |f: String| format!("{f}{more}");
    let write = sql(definer("p_id uuid", "void", DELETE));
    let read = sql(definer(
        "p_id uuid",
        "setof invoices",
        &INVOICES.replace("p_org", "p_id"),
    ));
    let on = |checker: &dyn ArchChecker, text: &str| {
        let mut all = vec![(MIGRATION, text)];
        all.extend_from_slice(files);
        said(checker, &all)
    };
    (
        on(&PrivilegedFunctionNoAuthzChecker, &write),
        on(&CrossTenantDefinerReadChecker, &read),
    )
}

#[test]
fn a_revoke_from_public_alone_is_not_determined() {
    let public_only = "revoke execute on function public.f(uuid) from public;";
    assert_eq!(both(public_only, &[]), ("review", "review"));
    let and_given = format!("{public_only} grant execute on function public.f(uuid) to anon;");
    assert_eq!(both(&and_given, &[]), ("defect", "defect"));
    assert_eq!(both("", &[]), ("defect", "defect"));
    assert_eq!(
        both("revoke execute on function public.f(uuid) from anon;", &[]),
        ("defect", "defect")
    );
}

#[test]
fn a_revoke_in_a_block_counts_and_one_in_a_loop_does_not() {
    let plain = "do $$ begin \
        revoke execute on function public.f(uuid) from public, anon, authenticated; end $$;";
    assert_eq!(both(plain, &[]), ("held", "held"));
    let loop_of = |schema: &str| {
        format!(
            "do $$ declare r record; begin for r in select p.oid::regprocedure as f from pg_proc p \
             join pg_namespace n on n.oid = p.pronamespace where n.nspname = '{schema}' loop \
             execute format('revoke execute on function %s from public, anon, authenticated', r.f); \
             end loop; end $$;"
        )
    };
    for other in [
        loop_of("public"),
        loop_of("private"),
        "do $$ begin revoke execute on function public.g(uuid) from public, anon, authenticated; end $$;".into(),
        "do $$ begin raise notice 'revoke execute on function public.f(uuid) from public, anon, authenticated'; end $$;".into(),
        // A condition is not read: this one is about another version of the function.
        "do $$ begin if to_regprocedure('public.f(text)') is not null then revoke execute on \
         function public.f(uuid) from public, anon, authenticated; end if; end $$;".into(),
        "do $$ begin if exists (select 1 from pg_roles where rolname = 'anon') then revoke execute on \
         function public.f(uuid) from public, anon, authenticated; end if; end $$;".into(),
        "do $$ begin if current_setting('app.env') = 'test' then revoke execute on function \
         public.f(uuid) from public, anon, authenticated; end if; end $$;".into(),
    ] {
        assert_eq!(both(&other, &[]), ("defect", "defect"), "{other}");
    }
}

#[test]
fn a_function_altered_to_run_with_the_rights_of_its_caller_is_held() {
    assert_eq!(
        both("alter function public.f(uuid) security invoker;", &[]),
        ("held", "held")
    );
    for other in [
        "alter function public.g(uuid) security invoker;",
        "alter function public.f(uuid) security invoker; alter function public.f(uuid) security definer;",
        "alter function public.f(uuid) stable;",
    ] {
        assert_eq!(both(other, &[]), ("defect", "defect"), "{other}");
    }
}

#[test]
fn the_settings_in_json_and_an_api_that_is_off_are_read() {
    for (path, text) in [
        (
            "supabase/config.json",
            "{\"api\": {\"schemas\": [\"app\"]}}",
        ),
        (
            "supabase/config.jsonc",
            "{\"api\": {\"schemas\": [\"app\"],}, // served\n}",
        ),
        ("supabase/config.toml", "[api]\nenabled = false\n"),
    ] {
        assert_eq!(both("", &[(path, text)]), ("held", "held"), "{path}");
    }
    for (path, text) in [
        (
            "supabase/config.json",
            "{\"api\": {\"schemas\": [\"public\"]}}",
        ),
        ("supabase/config.json", "{\"studio\": {\"enabled\": false}}"),
        ("supabase/config.toml", "[api]\nenabled = true\n"),
    ] {
        assert_eq!(both("", &[(path, text)]), ("defect", "defect"), "{path}");
    }
}

#[test]
fn without_an_api_on_top_of_the_database_a_grant_is_a_question() {
    let sql = format!(
        "{}grant execute on function public.f(uuid) to public;",
        definer("p_id uuid", "void", DELETE)
    );
    let checker = &PrivilegedFunctionNoAuthzChecker;
    assert_eq!(said(checker, &[("db/schema.sql", &sql)]), "review");
    let compose = "services:\n  api:\n    image: postgrest/postgrest\n";
    let files = [("db/schema.sql", sql.as_str()), ("compose.yml", compose)];
    assert_eq!(said(checker, &files), "defect");
}

// ── Private or public rows ──────────────────────────────────────────────────────────────────

#[test]
fn rows_that_may_be_public_are_for_a_reviewer() {
    for body in [
        "begin return query select * from posts where slug = p_id; end;",
        "begin return query select * from posts where author_id = p_id and published; end;",
        "begin return query select * from posts where author_id = p_id and status = 'published'; end;",
        "begin return (select count(*) from likes where post_id = p_id); end;",
    ] {
        assert_eq!(read(body), "review", "{body}");
    }
}

#[test]
fn rows_that_are_private_still_fire() {
    for body in [
        "begin return query select * from things where user_id = p_id; end;",
        "begin return query select * from listings where owner_id = p_id and is_public = true; end;",
        "begin return query select * from things t where t.tenant_id = p_org; end;",
        "begin return query select email, phone from people where id = p_id; end;",
        "begin return query select * from payments where id = p_id; end;",
        // A comment or a message does not make them public.
        "begin -- published\n return query select * from things where user_id = p_id; end;",
        "begin raise notice 'published'; return query select * from things where user_id = p_id; end;",
    ] {
        assert_eq!(read(body), "defect", "{body}");
    }
    // The policy of the table says so.
    let policy = "create policy own on public.things for select using (owner = auth.uid());";
    let body = "begin return query select * from things where id = p_id; end;";
    assert_eq!(read(body), "review");
    assert_eq!(read_with(policy, "setof things", body), "defect");
    let open = format!("{policy} create policy all_of_them on things for select using (true);");
    assert_eq!(read_with(&open, "setof things", body), "review");
}

#[test]
fn an_answer_of_yes_or_no_is_no_private_row() {
    let body = "begin return exists (select 1 from user_roles where user_id = p_id); end;";
    let granted = "grant execute on function public.f(uuid, uuid) to authenticated;";
    let policy = "create policy p on public.notes using (public.f(id, id));";
    let sql = |more: &str| {
        let f = definer("p_id uuid, p_org uuid", "boolean", body);
        let sql = format!("{f}{more}");
        said(&CrossTenantDefinerReadChecker, &[(MIGRATION, &sql)])
    };
    assert_eq!(sql(""), "quiet");
    assert_eq!(sql(granted), "review");
    assert_eq!(sql(&format!("{granted}{policy}")), "review");
    // Without rows it can still hand them to something else.
    let nothing = "begin perform send_all(i) from invoices i where org_id = p_org; end;";
    assert_eq!(read_with("", "void", nothing), "defect");
}

// ── Versions that production does not run ───────────────────────────────────────────────────

#[test]
fn a_function_of_a_test_or_undo_file_is_held_and_hides_no_other() {
    let write = definer("p_id uuid", "void", DELETE);
    let read = definer("p_org uuid", "setof invoices", INVOICES);
    let write_rule = &PrivilegedFunctionNoAuthzChecker;
    let read_rule = &CrossTenantDefinerReadChecker;
    for path in [
        "supabase/tests/helpers.sql",
        "supabase/seed.sql",
        "supabase/rollbacks/1.sql",
    ] {
        assert_eq!(said(write_rule, &[(path, &write)]), "held", "{path}");
        assert_eq!(said(read_rule, &[(path, &read)]), "held", "{path}");
        // The same function in a migration is the fault, once.
        let files = [(MIGRATION, write.as_str()), (path, write.as_str())];
        assert_eq!(said(write_rule, &files), "defect", "{path}");
    }
    // A test that takes the right away does not close the function.
    let closes = "revoke execute on function public.f(uuid) from public, anon, authenticated;";
    let files = [
        (MIGRATION, write.as_str()),
        ("supabase/tests/a.sql", closes),
    ];
    assert_eq!(said(write_rule, &files), "defect");
}
