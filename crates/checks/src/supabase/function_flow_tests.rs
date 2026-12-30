//! What a function's own body does with the caller's id, and what the statements around it leave of
//! its rights. Each case says what PostgreSQL does: `quiet` only where every way to the statement
//! goes past the caller's id.

use super::cross_tenant_definer_read_checker::CrossTenantDefinerReadChecker;
use super::privileged_no_authz_checker::PrivilegedFunctionNoAuthzChecker;
use super::search_path_checker::SupabaseFnSearchPathChecker;
use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade};

const MIGRATION: &str = "supabase/migrations/1_a.sql";

pub(super) fn rows(checker: &dyn ArchChecker, files: &[(&str, &str)]) -> Vec<ArchViolation> {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(path, text)| ((*path).to_string(), (*text).to_string()))
        .collect();
    let mut found = checker.check(&RepoView {
        spec: "acme/app",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    });
    found.retain(|v| v.object.as_deref() == Some("public.f"));
    assert!(found.len() < 2, "one row for a function: {found:#?}");
    found
}

/// The answer in one word. A question names its reason, because the reader acts on that.
pub(super) fn word(rows: &[ArchViolation]) -> &'static str {
    let Some(row) = rows.first() else {
        return "quiet";
    };
    if row.grade == ViolationGrade::Defect {
        return "fault";
    }
    let reasons = [
        ("calls this correct because", "held"),
        ("whom that one refuses is not read", "helper asks"),
        ("the body of that one shows none", "helper is hollow"),
        ("no file defines that one", "helper unknown"),
        ("names the caller, but nothing", "caller named"),
        ("something named like a secret", "secret named"),
    ];
    let mut hits = reasons
        .iter()
        .filter(|(text, _)| row.message.contains(text));
    hits.next()
        .map_or("another question", |(_, answer)| *answer)
}

pub(super) fn files_say(files: &[(&str, &str)]) -> &'static str {
    word(&rows(&PrivilegedFunctionNoAuthzChecker, files))
}

pub(super) fn sql_says(sql: &str) -> &'static str {
    files_say(&[(MIGRATION, sql)])
}

pub(super) fn made(body: &str) -> String {
    format!(
        "create function public.f(p_id uuid, p_name text) returns void language plpgsql \
         security definer as $$ {body} $$;\n"
    )
}

/// The rule about writes on `f(p_id uuid, p_name text)` with this body.
fn write(body: &str) -> &'static str {
    sql_says(&made(body))
}

pub(super) fn all(answers: impl Fn(&str) -> &'static str, cases: &[(&str, &'static str)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter(|(sql, expected)| answers(sql) != *expected)
        .map(|(sql, expected)| format!("{sql}\n    {} and not {expected}", answers(sql)))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const WIPE: &str = "delete from invoices where id = p_id;";
const REFUSE: &str = "if auth.uid() is null then raise exception 'no'; end if;";

#[test]
fn an_if_is_a_check_only_when_it_asks_who_calls() {
    let after = |check: &str| format!("begin {check} {WIPE} end;");
    all(
        write,
        &[
            (&after(REFUSE), "quiet"),
            (&after("if p_id is null then raise exception 'no'; elsif auth.uid() is null then raise exception 'no'; end if;"), "quiet"),
            (&after("perform log(auth.uid()); if p_name is null then raise exception 'no'; end if;"), "caller named"),
            (&after("perform log(auth.uid()); if not found then raise exception 'no'; end if;"), "caller named"),
            (&after("if auth.uid() is null then raise notice 'no'; end if;"), "caller named"),
            // Whoever sends the name goes around it.
            (&after("if p_name = 'x' then null; elsif auth.uid() is null then raise exception 'no'; end if;"), "caller named"),
            (&after("if p_name = 'x' then if auth.uid() is null then raise exception 'no'; end if; end if;"), "caller named"),
            // The error is swallowed before the row goes.
            (&after("begin if auth.uid() is null then raise exception 'no'; end if; exception when others then null; end;"), "caller named"),
        ],
    );
}

/// Only what stands behind the question is behind it.
#[test]
fn a_branch_before_the_question_is_done_without_it() {
    let after = |check: &str| format!("begin {check} {WIPE} end;");
    all(
        write,
        &[
            (&format!("begin if p_name = 'x' then {WIPE} elsif auth.uid() is null then raise exception 'no'; end if; end;"), "caller named"),
            (&format!("begin if auth.uid() is null then raise exception 'no'; elsif p_name = 'x' then {WIPE} end if; end;"), "quiet"),
            (&format!("begin if auth.uid() is null then raise exception 'no'; else {WIPE} end if; end;"), "quiet"),
            // The error is in the branch before it, and whoever has no id goes on.
            (&after("if p_id is null then raise exception 'no'; elsif auth.uid() is null then null; end if;"), "caller named"),
            (&after("if p_name = 'x' then return; elsif auth.uid() is null then raise exception 'no'; end if;"), "quiet"),
            (&after("if p_id is null then null; elsif p_name = 'x' and auth.uid() is null then raise exception 'no'; end if;"), "caller named"),
            (&after("if p_id is null then raise exception 'no'; elsif p_name = 'x' and auth.uid() is null then raise exception 'no'; end if;"), "caller named"),
        ],
    );
}

#[test]
fn an_error_that_a_handler_swallows_stops_nothing_outside_its_block() {
    let inner =
        |handler: &str| format!("begin begin {REFUSE} exception when {handler} end; {WIPE} end;");
    all(
        write,
        &[
            (&inner("raise_exception then null;"), "caller named"),
            (&inner("others then raise notice 'no';"), "caller named"),
            (&inner("others then raise;"), "quiet"),
            (&inner("others then return;"), "quiet"),
            (&inner("others then raise exception 'other';"), "quiet"),
            // It catches another error.
            (&inner("no_data_found then null;"), "quiet"),
            // The write is in the block too, so the error takes it back.
            (&format!("begin {REFUSE} {WIPE} exception when others then null; end;"), "quiet"),
            (&format!("begin {REFUSE} begin {WIPE} exception when others then null; end; end;"), "quiet"),
            (&format!("begin begin {REFUSE} perform case when true then 1 end; if true then null; end if; exception when others then null; end; {WIPE} end;"), "caller named"),
            (&format!("begin {REFUSE} begin perform 1; exception when others then null; end; {WIPE} end;"), "quiet"),
            (&format!("begin begin case when true then null; end case; {REFUSE} exception when others then null; end; {WIPE} end;"), "caller named"),
            (&format!("begin begin for i in 1..2 loop null; end loop; {REFUSE} exception when others then null; end; {WIPE} end;"), "caller named"),
            // What comes before the block stays as well.
            (&format!("begin {WIPE} begin {REFUSE} exception when others then null; end; end;"), "caller named"),
        ],
    );
}

/// `end; if` closes a block or a `case` and opens an `if`. It is no `end if`.
#[test]
fn an_if_behind_the_end_of_something_else_is_an_if() {
    let case = "p_name := case when p_id is null then 'a' else 'b' end;";
    all(
        write,
        &[
            (&format!("begin {case} {REFUSE} {WIPE} end;"), "quiet"),
            (&format!("begin begin null; end; {REFUSE} {WIPE} end;"), "quiet"),
            // The check stands in a branch, as it does without the `case`.
            (&format!("begin if p_name = 'x' then {case} if true then null; end if; {REFUSE} end if; {WIPE} end;"), "caller named"),
            (&format!("begin if p_name = 'x' then if true then null; end if; {REFUSE} end if; {WIPE} end;"), "caller named"),
        ],
    );
}

/// PostgreSQL lets comments nest. What stands behind the inner one is still a comment.
#[test]
fn a_check_in_a_comment_that_holds_a_comment_is_none() {
    all(
        write,
        &[
            (&format!("begin /* {REFUSE} */ {WIPE} end;"), "fault"),
            (
                &format!("begin /* /* old */ {REFUSE} */ {WIPE} end;"),
                "fault",
            ),
            (
                &format!("begin /* /* old */ */ {REFUSE} {WIPE} end;"),
                "quiet",
            ),
        ],
    );
    let f = made(&format!("begin {WIPE} end;"));
    let take = "revoke execute on function public.f(uuid, text) from public, anon, authenticated;";
    assert_eq!(sql_says(&format!("{f}/* /* old */ {take} */")), "fault");
    assert_eq!(sql_says(&format!("{f}/* /* old */ */ {take}")), "quiet");
}

#[test]
fn a_query_about_the_caller_is_a_check_when_its_answer_is_asked_for() {
    let mine = "perform 1 from invoices where id = p_id and owner = auth.uid();";
    let stop = "if not found then raise exception 'no'; end if;";
    let other = "perform 1 from invoices where id = p_id;";
    all(
        write,
        &[
            (&format!("begin {mine} {stop} {WIPE} end;"), "quiet"),
            (
                &format!("begin {mine} {other} {stop} {WIPE} end;"),
                "caller named",
            ),
            (&format!("begin {mine} {WIPE} end;"), "caller named"),
        ],
    );
}

/// A variable stands for the caller as long as nothing else was ever put into it.
#[test]
fn a_variable_counts_for_what_was_put_into_it() {
    let with = |declare: &str, body: &str| format!("declare {declare} begin {body} end;");
    let own = "delete from invoices where owner = v;";
    let found = "delete from invoices where id = v;";
    all(
        write,
        &[
            (&with("v uuid := auth.uid();", own), "quiet"),
            (&with("v uuid default auth.uid();", own), "quiet"),
            (&with("v uuid;", &format!("v := auth.uid(); {own}")), "quiet"),
            (&with("v uuid;", &format!("v = auth.uid(); {own}")), "quiet"),
            (&with("v uuid; w uuid;", &format!("w := auth.uid(); v := w; {own}")), "quiet"),
            (&with("v uuid;", &format!("select id into v from invoices where owner = auth.uid(); {found}")), "quiet"),
            (&with("v uuid;", &format!("select id into strict v from invoices where owner = auth.uid(); {found}")), "quiet"),
            (&with("w text; v uuid;", &format!("select name, id into w, v from invoices where owner = auth.uid(); {found}")), "quiet"),
            (&with("r record;", "for r in select id from invoices where owner = auth.uid() loop delete from lines where invoice = r.id; end loop;"), "quiet"),
            (&with("r record;", "for r in select id from invoices where owner = auth.uid() loop perform 1; delete from lines where invoice = r.id; end loop;"), "quiet"),
            (&with("v uuid := auth.uid();", &format!("v := p_id; {own}")), "caller named"),
            (&with("v uuid := auth.uid();", &format!("if p_name = 'x' then v := p_id; end if; {own}")), "caller named"),
            (&with("v uuid; w uuid := auth.uid();", &format!("select id into v from invoices where id = p_id; {found}")), "caller named"),
            (&with("v uuid;", "if p_id is null then p_id := auth.uid(); end if; delete from invoices where owner = p_id;"), "caller named"),
            // A choice that the caller makes.
            (&with("v uuid := coalesce(p_id, auth.uid());", own), "fault"),
            (&with("v uuid := case when p_id is null then auth.uid() else p_id end;", own), "fault"),
        ],
    );
}

#[test]
fn the_callers_id_in_what_is_written_protects_no_row() {
    all(
        write,
        &[
            ("begin update invoices set editor = auth.uid() where id = p_id; end;", "caller named"),
            ("begin update invoices set paid = true where id = p_id and auth.uid() = owner; end;", "quiet"),
            ("begin update invoices set paid = true where (select auth.uid()) = owner; end;", "quiet"),
            ("begin insert into notes (owner, text) values (auth.uid(), p_name); end;", "quiet"),
            ("begin insert into notes (owner) values (auth.uid()); delete from notes where id = p_id; end;", "caller named"),
            // The new row is the caller's, the changed one may be anybody's.
            ("begin insert into notes (id, owner) values (p_id, auth.uid()) on conflict (id) do update set text = p_name; end;", "caller named"),
        ],
    );
}

/// What the row says about another function that this one calls.
#[test]
fn a_question_about_a_called_function_says_what_that_one_does() {
    let with = |helper: &str, call: &str| {
        let helper = format!("create function public.{helper};\n");
        sql_says(&format!(
            "{helper}{}",
            made(&format!("begin {call} {WIPE} end;"))
        ))
    };
    let stops =
        |body: &str| format!("verify_caller() returns void language plpgsql as $$ {body} $$");
    let call = "perform verify_caller();";
    for (body, expected) in [
        (format!("begin {REFUSE} end;"), "helper asks"),
        (format!("begin perform verify_more(); {REFUSE} end;"), "helper asks"),
        (format!("begin drop table if exists t; {REFUSE} end;"), "helper asks"),
        // An error that it swallows, one on a condition, and one about something else.
        (format!("begin {REFUSE} exception when others then null; end;"), "helper is hollow"),
        ("begin perform log(auth.uid()); if now() is null then raise exception 'no'; end if; end;".to_string(), "helper is hollow"),
        ("begin perform log(auth.uid()); end;".to_string(), "helper is hollow"),
    ] {
        let used = format!("{call} if verify_caller() is null then null; end if;");
        assert_eq!(with(&stops(&body), &used), expected, "{body}");
    }
    let always = stops(&format!("begin {REFUSE} end;"));
    assert_eq!(with(&always, call), "helper asks");
    assert_ne!(
        with(&always, &format!("if p_name = 'x' then {call} end if;")),
        "helper asks"
    );
    let tells =
        |body: &str| format!("is_owner(p uuid) returns boolean language sql as $$ {body} $$");
    let used = "if not is_owner(p_id) then raise exception 'no'; end if;";
    let asked = "select exists (select 1 from invoices where id = p and owner = auth.uid())";
    assert_eq!(with(&tells(asked), used), "helper asks");
    assert_eq!(with(&tells("select true"), used), "helper is hollow");
    // Whoever sends another name is never asked.
    let skipped = "if p_name = 'x' and not is_owner(p_id) then raise exception 'no'; end if;";
    assert_ne!(with(&tells(asked), skipped), "helper asks");
    let shown = "role_of() returns text language sql as $$ select auth.role() $$";
    let used = "if role_of() <> 'admin' then raise exception 'no'; end if;";
    assert_eq!(with(shown, used), "helper asks");
    let logs = "role_of() returns void language sql as $$ select log(auth.uid()) $$";
    assert_eq!(with(logs, used), "helper is hollow");
    assert_eq!(
        with("other() returns int language sql as $$ select 1 $$", used),
        "helper unknown"
    );
}

/// Two functions of one name count only for what both of them do.
#[test]
fn an_overload_that_checks_nothing_makes_the_name_hollow() {
    let one = |params: &str, body: &str| {
        format!("create function public.is_owner({params}) returns boolean language sql as $$ {body} $$;\n")
    };
    let used = made(&format!(
        "begin if not is_owner(p_id) then raise exception 'no'; end if; {WIPE} end;"
    ));
    let asks = one("p uuid", "select auth.uid() = p");
    let hollow = one("p text", "select true");
    assert_eq!(sql_says(&format!("{asks}{used}")), "helper asks");
    assert_eq!(
        sql_says(&format!("{asks}{hollow}{used}")),
        "helper is hollow"
    );
    assert_eq!(
        sql_says(&format!("{hollow}{asks}{used}")),
        "helper is hollow"
    );
}

/// An empty text is no secret, so a comparison with it lets everybody in.
#[test]
fn a_token_that_is_only_not_empty_is_no_check() {
    let with = |condition: &str| {
        sql_says(&format!(
            "create function public.f(p_id uuid, p_token text) returns void language plpgsql \
             security definer as $$ begin if {condition} then raise exception 'no'; end if; {WIPE} \
             end; $$;"
        ))
    };
    assert_eq!(with("p_token <> (select token from keys)"), "quiet");
    assert_eq!(with("p_token = ''"), "secret named");
    assert_eq!(with("p_token is null"), "fault");
}

// ── What the statements around a function leave of it ───────────────────────────────────────

const BODY: &str = "begin delete from invoices where id = p_id; end;";
const TAKE: &str =
    "revoke execute on function public.f(uuid, text) from public, anon, authenticated;\n";

#[test]
fn what_happened_before_a_function_was_made_counts_only_for_the_same_one() {
    let new = made(BODY);
    let again = new.replace("create function", "create or replace function");
    all(
        sql_says,
        &[
            (&format!("{new}{TAKE}"), "quiet"),
            (&format!("{new}{TAKE}{again}"), "quiet"),
            // The function was there already: another file or a hand made it.
            (&format!("{TAKE}{again}"), "quiet"),
            // It was about one that is gone.
            (&format!("{TAKE}{new}"), "fault"),
            (
                &format!("{TAKE}drop function public.f(uuid, text);{again}"),
                "fault",
            ),
            (
                &format!("{new}{TAKE}drop function public.f(uuid, text);{new}"),
                "fault",
            ),
            (
                &format!("{new}{TAKE}grant execute on function public.f(uuid, text) to anon;"),
                "fault",
            ),
        ],
    );
}

#[test]
fn a_function_made_again_has_the_rights_of_its_owner_again() {
    let new = made(BODY);
    let again = new.replace("create function", "create or replace function");
    let invoker = "alter function public.f(uuid, text) security invoker;\n";
    let definer = "alter function public.f(uuid, text) security definer;\n";
    all(
        sql_says,
        &[
            (&format!("{new}{invoker}"), "held"),
            (&format!("{new}{invoker}{again}"), "fault"),
            (&format!("{new}{invoker}{definer}"), "fault"),
            (
                &format!("{}{definer}", new.replace("security definer", "")),
                "fault",
            ),
            (&new.replace("security definer", ""), "quiet"),
        ],
    );
}

#[test]
fn a_default_for_new_functions_counts_when_it_is_ours() {
    let new = made(BODY);
    let default = |how: &str| {
        format!("alter default privileges {how} revoke execute on functions from public, anon, authenticated;\n{new}")
    };
    all(
        sql_says,
        &[
            (&default(""), "another question"),
            (&default("for role other"), "fault"),
            (&format!("{}{TAKE}", default("for role other")), "quiet"),
        ],
    );
}

/// The same revoke in a file that no tool is known to run is a question, not the answer.
#[test]
fn a_revoke_beside_the_migrations_is_a_question() {
    let new = made(BODY);
    let files = |path: &'static str| files_say(&[(MIGRATION, &new), (path, TAKE)]);
    assert_eq!(files("supabase/migrations/2_b.sql"), "quiet");
    assert_eq!(files("db/rights.sql"), "another question");
    // Nobody knows whether it ran before the function was made again or after it.
    let again = format!(
        "drop function if exists public.f(uuid, text);{}",
        made(BODY)
    );
    let files = [("supabase/after.sql", TAKE), (MIGRATION, &*again)];
    assert_eq!(files_say(&files), "another question");
}

#[test]
fn a_function_that_returns_nothing_is_said_to_look_something_up() {
    let made = |returns: &str| {
        let sql = format!(
            "create function public.f(p_org uuid) returns {returns} language plpgsql security \
             definer as $$ begin perform 1 from invoices where org_id = p_org; end; $$;"
        );
        let rows = rows(&CrossTenantDefinerReadChecker, &[(MIGRATION, &sql)]);
        rows.first().expect("a row").message.clone()
    };
    assert!(
        made("void").contains("looks something up"),
        "{}",
        made("void")
    );
    assert!(made("setof invoices").contains("returns what it finds"));
}

/// What the row says that the function does, and what it calls it.
#[test]
fn a_row_says_what_the_function_does_by_its_name() {
    let message = |body: &str| {
        let rows = rows(
            &PrivilegedFunctionNoAuthzChecker,
            &[(MIGRATION, &made(body))],
        );
        rows.first().expect("a row").message.clone()
    };
    for (body, changes) in [
        (WIPE, true),
        (
            "execute 'delete from invoices where id = $1' using p_id;",
            true,
        ),
        ("perform dblink_exec('x', 'delete from invoices');", true),
        ("perform run_sql('delete from invoices');", false),
    ] {
        let message = message(&format!("begin {body} end;"));
        assert_eq!(message.contains("changes data"), changes, "{message}");
        assert_eq!(
            message.contains("in a text that something may run"),
            !changes,
            "{message}"
        );
        assert!(message.contains("(`f`)"), "{message}");
    }
    // In another schema that the API serves, the schema is a part of the name.
    let config = "[api]\nschemas = [\"public\", \"app\"]\n";
    let sql = "create function app.f(p_org uuid) returns setof invoices language plpgsql security \
               definer as $$ begin delete from lines where org_id = p_org; return query select * \
               from invoices where org_id = p_org; end; $$; \
               create function app.g(p_org uuid) returns setof invoices language plpgsql security \
               definer as $$ begin return query select * from invoices where org_id = p_org; end; $$; \
               grant execute on all functions in schema app to anon;";
    let files = [(MIGRATION, sql), ("supabase/config.toml", config)];
    let files = files.map(|(path, text)| (path.to_string(), text.to_string()));
    let repo = RepoView {
        spec: "acme/app",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let checkers: [(&dyn ArchChecker, &str); 3] = [
        (&PrivilegedFunctionNoAuthzChecker, "`app.f`"),
        (&CrossTenantDefinerReadChecker, "`app.g`"),
        (&SupabaseFnSearchPathChecker, "`app.f`"),
    ];
    for (checker, name) in checkers {
        let found = checker.check(&repo);
        let named = found.iter().any(|v| v.message.contains(name));
        assert!(named, "{name}: {found:#?}");
    }
}

/// A helper that does not stop everybody is not said to.
#[test]
fn a_helper_that_can_be_passed_by_is_hollow() {
    let with = |params: &str, body: &str, call: &str| {
        let helper = format!(
            "create function public.verify_caller({params}) returns void language plpgsql as $$ \
             begin {body} end; $$;\n"
        );
        let used = format!(
            "begin {call} if {} is null then null; end if; {WIPE} end;",
            call_of(call)
        );
        sql_says(&format!("{helper}{}", made(&used)))
    };
    let call = "perform verify_caller(p_name = 'x');";
    assert_eq!(with("p boolean", REFUSE, call), "helper asks");
    let strict = "if p and auth.uid() is null then raise exception 'no'; end if;";
    assert_eq!(with("p boolean", strict, call), "helper is hollow");
    let picked = "if p then null; elsif auth.uid() is null then raise exception 'no'; end if;";
    assert_eq!(with("p boolean", picked, call), "helper is hollow");
    // A loop may run no time at all.
    let looped = "for i in 1..0 loop perform verify_caller(true); end loop;";
    assert_ne!(with("p boolean", REFUSE, looped), "helper asks");
}

/// The call in a statement of its own.
fn call_of(statement: &str) -> &str {
    let start = statement.find("verify_caller(").expect("a call");
    let end = statement[start..].find(')').expect("its end");
    &statement[start..=start + end]
}

/// Forms of the same two faults: whoever picks another branch, or whose error is caught, writes.
#[test]
fn a_check_on_one_way_of_several_is_a_question() {
    let after = |text: &str| format!("begin {text} {WIPE} end;");
    let caught = |body: &str, handler: &str| {
        format!("begin begin {body} exception when {handler} end; {WIPE} end;")
    };
    let inner = format!("if p_name = 'x' then perform 1; {WIPE} elsif auth.uid() is null then raise exception 'no'; end if;");
    let cases = [
        (format!("begin {inner} end;"), "caller named"),
        (after(&format!("case when p_name = 'x' then null; else {REFUSE} end case;")), "caller named"),
        (after(&format!("case p_name when 'x' then {REFUSE} else null; end case;")), "caller named"),
        (format!("begin case p_name when 'x' then {REFUSE} else {WIPE} end case; end;"), "caller named"),
        (format!("begin if p_name = 'x' then {REFUSE} else {WIPE} end if; end;"), "caller named"),
        (format!("begin if p_name = 'x' then {REFUSE} else perform 1; {WIPE} end if; end;"), "caller named"),
        (format!("begin if p_name = 'x' or auth.uid() = p_id then perform 1; {WIPE} end if; end;"), "caller named"),
        (format!("begin if p_name = 'x' and auth.uid() is null then raise exception 'no'; else perform 1; {WIPE} end if; end;"), "caller named"),
        (format!("declare v text; begin v := p_name; if v = 'x' then null; elsif auth.uid() is null then raise exception 'no'; end if; {WIPE} end;"), "caller named"),
        (format!("declare v text; w text; begin v := lower(p_name); w := v; if w = 'x' then null; elsif auth.uid() is null then raise exception 'no'; end if; {WIPE} end;"), "caller named"),
        (format!("begin {REFUSE} exception when others then {WIPE} end;"), "caller named"),
        (format!("begin {REFUSE} exception when others then {WIPE} return; end;"), "caller named"),
        (caught(REFUSE, "sqlstate 'P0001' then null;"), "caller named"),
        (caught(REFUSE, "plpgsql_error then null;"), "caller named"),
        (caught("if auth.uid() is null then raise exception 'no'; elsif p_name = 'x' then return; end if;", "others then null;"), "caller named"),
        // An error behind the write takes it back, but not when the function is over before.
        (format!("begin if p_name = 'x' then {WIPE} return; end if; {REFUSE} end;"), "caller named"),
        (format!("begin {WIPE} if p_name = 'x' then return; end if; {REFUSE} end;"), "caller named"),
        (format!("begin {WIPE} {REFUSE} return; end;"), "quiet"),
        (format!("begin {WIPE} if p_name = 'x' then return; elsif auth.uid() is null then raise exception 'no'; end if; end;"), "caller named"),
        (format!("begin {WIPE} if p_name = 'x' then null; end if; if auth.uid() is null then raise exception 'no'; else return; end if; end;"), "quiet"),
        // What a handler inside the branch raises is no answer to the question.
        (format!("begin if auth.uid() is null then begin perform 1; exception when others then raise; end; end if; {WIPE} end;"), "caller named"),
        (format!("begin if auth.uid() is null then begin perform 1; exception when others then return; end; end if; {WIPE} end;"), "caller named"),
        // The handler takes back what its own block wrote, and nothing from before.
        (format!("begin {WIPE} begin {REFUSE} exception when others then return; end; end;"), "caller named"),
        (format!("begin {WIPE} begin {REFUSE} exception when others then raise; end; end;"), "quiet"),
        (caught("if auth.uid() is null then raise exception 'no'; elsif p_name = 'x' then raise insufficient_privilege; end if;", "raise_exception then null;"), "caller named"),
        // An error ahead of the check that the handler swallows goes past it.
        (caught("if p_name = 'x' then raise exception 'no'; end if; if auth.uid() is null then raise exception 'no' using errcode = '42501'; end if;", "raise_exception then null;"), "caller named"),
        (caught("if p_name = 'x' then raise notice 'no'; end if; if auth.uid() is null then raise exception 'no' using errcode = '42501'; end if;", "raise_exception then null;"), "quiet"),
        (caught("if auth.uid() is null then raise exception 'no' using errcode = '42501'; end if; if p_name = 'x' then raise exception 'no'; end if;", "raise_exception then null;"), "quiet"),
        (caught("if auth.uid() is null then raise exception 'no' using errcode = 'P0403'; end if;", "sqlstate 'P0403' then null;"), "caller named"),
        (caught("if auth.uid() is null then raise exception 'no' using errcode = 'P0403'; end if;", "raise_exception then null;"), "quiet"),
        // Any error may be raised again.
        (caught("begin perform 1; exception when others then raise; end; if auth.uid() is null then raise insufficient_privilege; end if;", "raise_exception then null;"), "caller named"),
        // A handler that raises or returns on a condition, or for another error.
        (caught(REFUSE, "others then if p_name = 'x' then raise; end if;"), "caller named"),
        (caught(REFUSE, "others then if p_name = 'x' then return; end if;"), "caller named"),
        (caught(REFUSE, "raise_exception then null; when others then raise;"), "caller named"),
        (caught(REFUSE, "insufficient_privilege then raise; when others then null;"), "caller named"),
        (caught(REFUSE, "no_data_found then null; when others then raise;"), "quiet"),
        (caught(REFUSE, "no_data_found then null; when others then return;"), "quiet"),
        (caught(REFUSE, "raise_exception then raise; when others then null;"), "quiet"),
        (caught(REFUSE, "others then if p_name = 'x' then null; end if; raise;"), "quiet"),
        (caught(REFUSE, "others then case p_name when 'x' then raise; else raise; end case;"), "quiet"),
        (caught(REFUSE, "others then begin perform 1; exception when no_data_found then null; end; raise;"), "quiet"),
        (caught(REFUSE, "others then loop exit when p_name = 'x'; end loop; raise;"), "quiet"),
        // Nobody gets to a handler when all goes well.
        (format!("begin {WIPE} exception when others then {REFUSE} raise; end;"), "caller named"),
        (format!("begin begin {WIPE} exception when no_data_found then {REFUSE} end; end;"), "caller named"),
        (caught("perform 1;", &format!("others then {REFUSE}")), "caller named"),
        // Every way goes past the check.
        (format!("begin {WIPE} return query select 1; {REFUSE} end;"), "quiet"),
        (format!("begin if p_name = 'x' then {WIPE} {REFUSE} end if; end;"), "quiet"),
        (format!("begin if p_name = 'y' then null; else if p_name = 'x' then {WIPE} {REFUSE} end if; end if; end;"), "quiet"),
        (format!("begin for i in 1..2 loop if p_name = 'x' then {WIPE} {REFUSE} end if; end loop; end;"), "quiet"),
        (format!("begin case when p_name = 'x' then {REFUSE} for i in 1..2 loop exit when i = 1; end loop; {WIPE} else null; end case; end;"), "quiet"),
        (format!("declare v text; begin v := (select role from members where id = p_id); if v = 'admin' then null; elsif auth.uid() is null then raise exception 'no'; end if; {WIPE} end;"), "quiet"),
        (format!("begin perform 1; exception when others then {REFUSE} {WIPE} end;"), "quiet"),
        (after(&format!("case when p_name = 'x' then null; else null; end case; {REFUSE}")), "quiet"),
        (format!("begin case when p_name = 'x' then {REFUSE} {WIPE} else null; end case; end;"), "quiet"),
        (format!("begin case when p_name = 'x' then null; else {REFUSE} {WIPE} end case; end;"), "quiet"),
        (format!("begin if p_name = 'x' then null; else {REFUSE} {WIPE} end if; end;"), "quiet"),
        (format!("begin if auth.uid() = p_id then perform 1; {WIPE} end if; end;"), "quiet"),
        (format!("begin if auth.uid() is null then raise exception 'no'; else perform 1; {WIPE} end if; end;"), "quiet"),
        (format!("begin if p_name = 'x' and auth.uid() = p_id then perform 1; {WIPE} end if; end;"), "quiet"),
        (format!("declare v text; begin v := 'a'; if v = 'x' then null; elsif auth.uid() is null then raise exception 'no'; end if; {WIPE} end;"), "quiet"),
        (format!("begin {REFUSE} exception when others then {WIPE} raise; end;"), "quiet"),
        (caught(REFUSE, "sqlstate '22012' then null;"), "quiet"),
        (caught(REFUSE, "others then return;"), "quiet"),
    ];
    let cases: Vec<(&str, &str)> = cases.iter().map(|(b, says)| (b.as_str(), *says)).collect();
    all(write, &cases);
}

/// Which handler gets an error, by its code or its name. PostgreSQL goes by the code: a name is one
/// code, and one that ends with three zeros stands for its class.
#[test]
fn a_handler_gets_the_errors_of_its_code() {
    let cases = [
        (
            "exception 'no' using errcode = 'P0001'",
            "raise_exception",
            "caller named",
        ),
        (
            "exception 'no' using errcode = 'raise_exception'",
            "raise_exception",
            "caller named",
        ),
        (
            "exception 'no' using errcode = 'raise_exception'",
            "sqlstate 'P0001'",
            "caller named",
        ),
        ("sqlstate 'P0001'", "raise_exception", "caller named"),
        (
            "exception 'no' using errcode = 'P0403'",
            "plpgsql_error",
            "caller named",
        ),
        (
            "exception 'no' using errcode = 'P0403'",
            "sqlstate 'P0000'",
            "caller named",
        ),
        (
            "exception 'no' using errcode = 'P0403'",
            "sqlstate 'P0403'",
            "caller named",
        ),
        (
            "exception 'no' using errcode = 'P0002'",
            "no_data_found",
            "caller named",
        ),
        ("no_data_found", "no_data_found", "caller named"),
        ("exception no_data_found", "no_data_found", "caller named"),
        (
            "exception 'no' using hint = 'x', errcode := '42501'",
            "insufficient_privilege",
            "caller named",
        ),
        (
            "insufficient_privilege",
            "syntax_error_or_access_rule_violation",
            "caller named",
        ),
        (
            "insufficient_privilege",
            "no_data_found or sqlstate '42501'",
            "caller named",
        ),
        // A name that the list of codes does not have, and a code from a variable.
        ("deadlock_detected", "deadlock_detected", "caller named"),
        (
            "exception 'no' using errcode = '40P01'",
            "deadlock_detected",
            "caller named",
        ),
        ("deadlock_detected", "sqlstate '40P01'", "caller named"),
        ("deadlock_detected", "transaction_rollback", "caller named"),
        (
            "exception 'no' using errcode = p_name",
            "no_data_found",
            "caller named",
        ),
        // The message names no code.
        (
            "exception 'errcode = ''42501'''",
            "raise_exception",
            "caller named",
        ),
        (
            "exception 'errcode = ''42501'''",
            "insufficient_privilege",
            "quiet",
        ),
        (
            "exception 'no' using errcode = '42501'",
            "raise_exception",
            "quiet",
        ),
        (
            "exception 'no' using errcode = '42501'",
            "plpgsql_error",
            "quiet",
        ),
        (
            "exception 'no' using errcode = 'P0403'",
            "raise_exception",
            "quiet",
        ),
        (
            "exception 'no' using errcode = 'P0403'",
            "deadlock_detected",
            "quiet",
        ),
        (
            "exception 'no' using errcode = 'P0001'",
            "no_data_found",
            "quiet",
        ),
        ("exception 'no'", "deadlock_detected", "quiet"),
        (
            "exception 'no'",
            "syntax_error_or_access_rule_violation",
            "quiet",
        ),
        ("deadlock_detected", "unique_violation", "quiet"),
        ("no_data_found", "raise_exception", "quiet"),
    ];
    let cases: Vec<(String, &str)> = cases
        .iter()
        .map(|(raise, when, says)| {
            let check = format!("if auth.uid() is null then raise {raise}; end if;");
            (format!("begin begin {check} exception when {when} then null; end; delete from invoices where id = p_id; end;"), *says)
        })
        .collect();
    let cases: Vec<(&str, &str)> = cases.iter().map(|(b, says)| (b.as_str(), *says)).collect();
    all(write, &cases);
}
