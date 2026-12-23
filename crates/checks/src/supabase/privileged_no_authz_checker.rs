//! `PrivilegedFunctionNoAuthzChecker` (`SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1`): a `SECURITY DEFINER`
//! function that changes data, that an anonymous or any signed-in caller can call, and whose body
//! never checks who the caller is.
//!
//! A finding needs all of these:
//!
//! 1. The function runs with its owner's rights at the end of the migrations.
//! 2. `anon`, `authenticated` or `public` can call it ([`super::function_access`]).
//! 3. Its body writes ([`super::caller_check`]). A word in a message or a row lock is no write, a
//!    write in the text of an `EXECUTE` is one.
//! 4. Nothing in it, or in a function of the repository it calls, checks the caller.
//!
//! What only a reader can judge goes to a reviewer: a check no file shows, a function that does one
//! narrow thing for visitors, and a right to call that the files leave open. So does what the rule's
//! text calls correct for a reason outside the function ([`correct_because`]): nothing that would be
//! a fault without that reason is left out.

use super::caller_check::{
    correct_because, doubt_about_reach, held, is_in_reach, parse_routine, Callees, Check, Routine,
    Surroundings,
};
use super::function_access::{
    functions_of, without_repeats, FunctionFacts, UndoFiles, FUNCTION_RULE_GLOBS,
};
use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_HIGH};

pub const RULE_PRIVILEGED_NO_AUTHZ: &str = "SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1";

const RULE_IDS: &[&str] = &[RULE_PRIVILEGED_NO_AUTHZ];

pub struct PrivilegedFunctionNoAuthzChecker;

impl ArchChecker for PrivilegedFunctionNoAuthzChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        FUNCTION_RULE_GLOBS
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        let functions = functions_of(repo, parse_routine, UndoFiles::Skip);
        let callees = Callees::of(&functions);
        let around = Surroundings::read(repo.files);
        let found = functions
            .iter()
            .filter(|(f, facts)| is_in_reach(facts) && (f.is_mutating() || f.names_a_write()))
            .filter_map(|(f, facts)| {
                let check = f.check(&callees);
                (check != Check::Found)
                    .then(|| (facts.side.is_some(), finding(f, facts, &check, &around)))
            });
        without_repeats(found.collect())
    }
}

fn finding(
    f: &Routine,
    facts: &FunctionFacts,
    check: &Check,
    around: &Surroundings,
) -> ArchViolation {
    let correct = correct_because(facts, around).or_else(|| match check {
        Check::Elsewhere(why) => Some(why.clone()),
        _ => None,
    });
    let doubt = match (correct, check) {
        (Some(why), _) => Some(held(&why)),
        (_, Check::Perhaps(why)) => {
            Some(format!("{why}, so check whether that guards the write."))
        }
        _ if !f.is_mutating() => Some(
            "The word for a write stands only in a quoted text here. That is no write unless a \
             function it is handed to runs the text, so check that."
                .to_string(),
        ),
        _ if f.is_narrow_write() => Some(
            "It may be made for visitors and do one narrow thing, such as a contact form or a view \
             counter, which needs no check of the caller."
                .to_string(),
        ),
        _ => doubt_about_reach(facts).map(str::to_string),
    };
    let (schema, function) = &facts.name;
    let name = if schema == "public" {
        format!("`{function}`")
    } else {
        format!("`{schema}.{function}`")
    };
    let checks = match check {
        Check::Perhaps(_) => "and its body shows no certain check of the caller",
        Check::Elsewhere(_) => "and its own body shows no `auth.uid()` or role check",
        _ => "but its body never checks who the caller is",
    };
    ArchViolation {
        grade: if doubt.is_some() {
            ViolationGrade::Review
        } else {
            ViolationGrade::Defect
        },
        rule_id: RULE_PRIVILEGED_NO_AUTHZ.to_string(),
        file: facts.file.clone(),
        line: facts.line,
        object: Some(format!("{schema}.{function}")),
        severity: SEVERITY_HIGH,
        message: format!(
            "One of your database functions ({name}) is `SECURITY DEFINER` (runs with the \
             function owner's privileges regardless of caller) and changes data \
             (INSERT/UPDATE/DELETE/TRUNCATE/MERGE), {checks}. {reach} {doubt} Without a check this \
             is CWE-862 (Missing Authorization): whoever can call the function can trigger the \
             write, whether or not the rows are theirs. Defined at {}:{}. Fix: put the check in the \
             write itself (`... and owner_id = (select auth.uid())`), or before it in a form that \
             also refuses a visitor without a user id: `if v_owner is distinct from auth.uid() or \
             auth.uid() is null then raise exception ...`. A check on `current_user` is not one: \
             inside this function it is the function's owner. If no caller should invoke it \
             directly, revoke EXECUTE from public, anon and authenticated. Hiding a button in the app \
             is no check. This reflects the migration history in this repo only. Confirm the deployed \
             function definition and its grants match before treating this as settled.",
            facts.file,
            facts.line,
            reach = facts.reach.sentence(),
            doubt = doubt.unwrap_or_default(),
        )
        .replace("  ", " "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view<'a>(files: &'a [(String, String)]) -> RepoView<'a> {
        RepoView {
            spec: "test/repo",
            files,
            highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
        }
    }

    fn files(pairs: Vec<(&str, &str)>) -> Vec<(String, String)> {
        pairs
            .into_iter()
            .map(|(p, c)| (p.to_string(), c.to_string()))
            .collect()
    }

    fn rule_hits(vs: &[ArchViolation]) -> Vec<&ArchViolation> {
        vs.iter()
            .filter(|v| v.rule_id == RULE_PRIVILEGED_NO_AUTHZ)
            .collect()
    }

    // ── positives ────────────────────────────────────────────────────────────────────

    #[test]
    fn definer_mutating_broad_grant_no_predicate_fires_high() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.promote_user(p_user_id uuid, p_new_role text) \
             returns void as $$ \
             begin \
             update users set role = p_new_role where id = p_user_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.promote_user(uuid, text) to authenticated;\n",
        )]);
        let violations = PrivilegedFunctionNoAuthzChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_HIGH);
        assert_eq!(vs[0].object.as_deref(), Some("public.promote_user"));
        assert!(
            vs[0].message.contains("authenticated")
                || vs[0].message.contains("anon")
                || vs[0].message.contains("public")
        );
    }

    #[test]
    fn create_or_replace_dialect_variant_fires() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create or replace function public.delete_account(p_id uuid) \
             returns void as $$ \
             begin \
             delete from accounts where id = p_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.delete_account(uuid) to anon;\n",
        )]);
        let violations = PrivilegedFunctionNoAuthzChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn clauses_after_the_dollar_quoted_body_dialect_variant_still_fires() {
        // SECURITY DEFINER placed AFTER the body (Supabase's own recommended style) must
        // still be detected — mirrors `sql_parse`'s own two-sided scan.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.grant_credit(p_user_id uuid, p_amount numeric) \
             returns void as $$ \
             begin \
             insert into ledger (user_id, amount) values (p_user_id, p_amount); \
             end; \
             $$ language plpgsql security definer set search_path = public, pg_temp;\n\
             grant execute on function public.grant_credit(uuid, numeric) to authenticated;\n",
        )]);
        let violations = PrivilegedFunctionNoAuthzChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn truncate_and_merge_keyword_variants_fire() {
        let f = files(vec![
            (
                "supabase/migrations/0001_fn.sql",
                "create function public.reset_sessions() returns void as $$ \
                 begin truncate table sessions; end; \
                 $$ language plpgsql security definer;\n\
                 grant execute on function public.reset_sessions() to anon;\n",
            ),
            (
                "supabase/migrations/0002_fn.sql",
                "create function public.sync_balance(p_id uuid, p_amount numeric) \
                 returns void as $$ \
                 begin \
                 merge into balances b using (select p_id as id, p_amount as amount) s \
                 on b.id = s.id \
                 when matched then update set b.amount = s.amount \
                 when not matched then insert (id, amount) values (s.id, s.amount); \
                 end; \
                 $$ language plpgsql security definer;\n\
                 grant execute on function public.sync_balance(uuid, numeric) to public;\n",
            ),
        ]);
        let violations = PrivilegedFunctionNoAuthzChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 2, "{vs:#?}");
    }

    // ── safe twins (do-not-break list) ──────────────────────────────────────────────

    #[test]
    fn same_function_with_auth_uid_ownership_predicate_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.update_profile(p_id uuid, p_bio text) \
             returns void as $$ \
             begin \
             if auth.uid() <> (select owner_id from profiles where id = p_id) then \
               raise exception 'not authorized'; \
             end if; \
             update profiles set bio = p_bio where id = p_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.update_profile(uuid, text) to authenticated;\n",
        )]);
        assert!(rule_hits(&PrivilegedFunctionNoAuthzChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn same_function_with_has_role_call_predicate_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.ban_user(p_id uuid) returns void as $$ \
             begin \
             if not public.has_role(auth.uid(), 'admin') then \
               raise exception 'not authorized'; \
             end if; \
             update users set banned = true where id = p_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.ban_user(uuid) to authenticated;\n",
        )]);
        assert!(rule_hits(&PrivilegedFunctionNoAuthzChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn granted_only_to_privileged_service_role_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.adjust_ledger(p_id uuid, p_amount numeric) \
             returns void as $$ \
             begin \
             update ledger set amount = amount + p_amount where id = p_id; \
             end; \
             $$ language plpgsql security definer;\n\
             revoke execute on function public.adjust_ledger(uuid, numeric) from public, anon, authenticated;\n\
             grant execute on function public.adjust_ledger(uuid, numeric) to service_role_internal;\n",
        )]);
        assert!(rule_hits(&PrivilegedFunctionNoAuthzChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn security_definer_read_only_body_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.get_report(p_id uuid) returns text as $$ \
             begin \
             return (select contents from reports where id = p_id); \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.get_report(uuid) to authenticated;\n",
        )]);
        assert!(rule_hits(&PrivilegedFunctionNoAuthzChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn invoker_rights_function_even_if_broadly_granted_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.update_self(p_id uuid, p_bio text) \
             returns void as $$ \
             begin \
             update profiles set bio = p_bio where id = p_id; \
             end; \
             $$ language plpgsql;\n\
             grant execute on function public.update_self(uuid, text) to authenticated;\n",
        )]);
        assert!(rule_hits(&PrivilegedFunctionNoAuthzChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn shared_secret_compensating_control_is_never_flagged() {
        // The hold-out's do-not-break case: a webhook-style handler gated by a caller-supplied
        // shared secret compared against a stored config value — a legitimate server-side
        // authorization control even though it isn't a role/ownership check.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.handle_webhook(p_secret text, p_order_id uuid) \
             returns void as $$ \
             declare v_expected text; \
             begin \
             v_expected := current_setting('app.settings.webhook_secret'); \
             if p_secret <> v_expected then \
               raise exception 'invalid secret'; \
             end if; \
             update orders set status = 'paid' where id = p_order_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.handle_webhook(text, uuid) to anon;\n",
        )]);
        assert!(rule_hits(&PrivilegedFunctionNoAuthzChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn a_signature_check_that_no_file_defines_is_for_a_reviewer() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.handle_stripe_event(p_payload text, p_signature text) \
             returns void as $$ \
             begin \
             if not public.verify_signature(p_payload, p_signature) then \
               raise exception 'bad signature'; \
             end if; \
             insert into payment_events (payload) values (p_payload); \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.handle_stripe_event(text, text) to anon;\n",
        )]);
        let violations = PrivilegedFunctionNoAuthzChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].grade, ViolationGrade::Review);
    }

    #[test]
    fn bare_role_column_assignment_without_a_real_check_still_fires() {
        // Regression guard for the exact false-exemption risk the module doc calls out: the
        // word "role" appearing only as an UPDATE target-list column (not a function CALL)
        // must NOT be treated as an authorization predicate.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.set_role(p_user_id uuid, p_role text) \
             returns void as $$ \
             begin \
             update users set role = p_role where id = p_user_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.set_role(uuid, text) to authenticated;\n",
        )]);
        let violations = PrivilegedFunctionNoAuthzChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(
            vs.len(),
            1,
            "a bare 'role' column reference must not exempt an otherwise-unguarded write: {vs:#?}"
        );
    }

    // ── signal-3 regression: the secret-substring false exemption (item 2) ────────────

    #[test]
    fn bare_secret_column_assignment_without_a_real_check_still_fires() {
        // The EXACT false-exemption this fix closes: a mutating, broadly-granted function that
        // merely WRITES a column named like a secret (revoking a token) has zero actual
        // authorization check anywhere in its body — the old "any identifier anywhere
        // containing 'secret'/'token'/'signature'" signal silently exempted this.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.revoke_token(p_user_id uuid) \
             returns void as $$ \
             begin \
             update users set api_token = null where id = p_user_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.revoke_token(uuid) to authenticated;\n",
        )]);
        let violations = PrivilegedFunctionNoAuthzChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(
            vs.len(),
            1,
            "a bare secret-named column assignment must not exempt an otherwise-unguarded write: {vs:#?}"
        );
    }

    #[test]
    fn secret_named_column_in_insert_list_without_a_real_check_still_fires() {
        // Shape variant: the secret-named identifier is an INSERT column (logging a webhook
        // signature), not an UPDATE assignment target — still incidental use, not a check.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.log_webhook(p_signature text, p_payload text) \
             returns void as $$ \
             begin \
             insert into webhook_log (signature, payload) values (p_signature, p_payload); \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.log_webhook(text, text) to anon;\n",
        )]);
        let violations = PrivilegedFunctionNoAuthzChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(
            vs.len(),
            1,
            "an INSERT column named like a secret must not exempt an otherwise-unguarded write: {vs:#?}"
        );
    }

    #[test]
    fn secret_named_identifier_in_raise_argument_without_a_real_check_still_fires() {
        // Shape variant: the secret-named identifier is only a RAISE NOTICE argument.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.delete_session(p_token text, p_id uuid) \
             returns void as $$ \
             begin \
             raise notice 'deleting session for token %', p_token; \
             delete from sessions where id = p_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.delete_session(text, uuid) to anon;\n",
        )]);
        let violations = PrivilegedFunctionNoAuthzChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(
            vs.len(),
            1,
            "a RAISE-only mention of a secret-named identifier must not exempt the write: {vs:#?}"
        );
    }

    #[test]
    fn where_clause_bare_equals_token_guard_is_never_flagged() {
        // Shape variant on the COMPARISON half of the fix: a bare `=` (not `<>`) used as a
        // genuine WHERE-clause guard, proving `is_guard_context` recognizes WHERE as well as
        // IF, not just the `<>`/`!=` operators that never need the ambiguity check at all.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.handle_webhook(p_token text, p_order_id uuid) \
             returns void as $$ \
             begin \
             if not exists (select 1 from webhook_secrets where token = p_token) then \
               raise exception 'invalid token'; \
             end if; \
             update orders set status = 'paid' where id = p_order_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.handle_webhook(text, uuid) to anon;\n",
        )]);
        assert!(rule_hits(&PrivilegedFunctionNoAuthzChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn not_equals_spelling_of_a_secret_comparison_guard_is_never_flagged() {
        // Shape variant: `!=` instead of `<>` for the same inequality-comparison guard shape.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.handle_webhook(p_secret text, p_order_id uuid) \
             returns void as $$ \
             begin \
             if p_secret != current_setting('app.settings.webhook_secret') then \
               raise exception 'invalid secret'; \
             end if; \
             update orders set status = 'paid' where id = p_order_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.handle_webhook(text, uuid) to anon;\n",
        )]);
        assert!(rule_hits(&PrivilegedFunctionNoAuthzChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn bare_secret_assignment_plus_genuine_guard_in_one_file_discriminates_correctly() {
        // One file: the vulnerable bare-assignment function from the regression test above,
        // next to the genuine WHERE-guard safe twin — proves the fix discriminates by
        // MECHANISM within the same scan, not just in isolation.
        let f = files(vec![(
            "supabase/migrations/0001_fns.sql",
            "create function public.revoke_token(p_user_id uuid) returns void as $$ \
             begin update users set api_token = null where id = p_user_id; end; \
             $$ language plpgsql security definer;\n\
             create function public.handle_webhook(p_token text, p_order_id uuid) \
             returns void as $$ \
             begin \
             if not exists (select 1 from webhook_secrets where token = p_token) then \
               raise exception 'invalid token'; \
             end if; \
             update orders set status = 'paid' where id = p_order_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.revoke_token(uuid) to authenticated;\n\
             grant execute on function public.handle_webhook(text, uuid) to anon;\n",
        )]);
        let violations = PrivilegedFunctionNoAuthzChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(
            vs.len(),
            1,
            "expected exactly the bare-assignment function to fire: {vs:#?}"
        );
        assert_eq!(vs[0].object.as_deref(), Some("public.revoke_token"));
    }

    #[test]
    fn all_safe_twins_plus_one_unsafe_in_one_file_discriminate_correctly() {
        let f = files(vec![(
            "supabase/migrations/0001_fns.sql",
            "create function public.unsafe_fn(p_id uuid) returns void as $$ \
             begin update accounts set balance = 0 where id = p_id; end; \
             $$ language plpgsql security definer;\n\
             create function public.safe_predicate(p_id uuid) returns void as $$ \
             begin \
             if auth.uid() <> p_id then raise exception 'no'; end if; \
             update accounts set balance = 0 where id = p_id; \
             end; \
             $$ language plpgsql security definer;\n\
             create function public.safe_service_role(p_id uuid) returns void as $$ \
             begin update accounts set balance = 0 where id = p_id; end; \
             $$ language plpgsql security definer;\n\
             create function public.safe_readonly(p_id uuid) returns numeric as $$ \
             begin return (select balance from accounts where id = p_id); end; \
             $$ language plpgsql security definer;\n\
             create function public.safe_invoker(p_id uuid) returns void as $$ \
             begin update accounts set balance = 0 where id = p_id; end; \
             $$ language plpgsql;\n\
             grant execute on function public.unsafe_fn(uuid) to anon;\n\
             grant execute on function public.safe_predicate(uuid) to anon;\n\
             revoke execute on function public.safe_service_role(uuid) from public, anon, authenticated;\n\
             grant execute on function public.safe_service_role(uuid) to service_role_internal;\n\
             grant execute on function public.safe_readonly(uuid) to anon;\n\
             grant execute on function public.safe_invoker(uuid) to anon;\n",
        )]);
        let violations = PrivilegedFunctionNoAuthzChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(
            vs.len(),
            1,
            "expected exactly the one unsafe function: {vs:#?}"
        );
        assert_eq!(vs[0].object.as_deref(), Some("public.unsafe_fn"));
    }

    // ── GRANT correlation across files ──────────────────────────────────────────────

    #[test]
    fn grant_in_a_different_file_in_the_same_scan_still_fires() {
        let f = files(vec![
            (
                "supabase/migrations/0001_fn.sql",
                "create function public.delete_record(p_id uuid) returns void as $$ \
                 begin delete from records where id = p_id; end; \
                 $$ language plpgsql security definer;\n",
            ),
            (
                "supabase/migrations/0002_grants.sql",
                "grant execute on function public.delete_record(uuid) to authenticated;\n",
            ),
        ]);
        let violations = PrivilegedFunctionNoAuthzChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn grant_on_an_unrelated_function_does_not_cause_a_false_positive() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.delete_record(p_id uuid) returns void as $$ \
             begin delete from records where id = p_id; end; \
             $$ language plpgsql security definer;\n\
             create function public.other_fn() returns void as $$ begin null; end; $$ language plpgsql;\n\
             revoke execute on function public.delete_record(uuid) from public, anon, authenticated;\n\
             grant execute on function public.other_fn() to anon;\n",
        )]);
        assert!(rule_hits(&PrivilegedFunctionNoAuthzChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn no_grant_at_all_still_fires() {
        // PostgreSQL lets every role call a new function until that right is revoked.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.delete_record(p_id uuid) returns void as $$ \
             begin delete from records where id = p_id; end; \
             $$ language plpgsql security definer;\n",
        )]);
        let violations = PrivilegedFunctionNoAuthzChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "every role may call a new function: {vs:#?}");
    }

    #[test]
    fn revoked_from_every_broad_role_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.delete_record(p_id uuid) returns void as $$ \
             begin delete from records where id = p_id; end; \
             $$ language plpgsql security definer;\n\
             revoke execute on function public.delete_record(uuid) from public, anon, authenticated;\n",
        )]);
        assert!(rule_hits(&PrivilegedFunctionNoAuthzChecker.check(&view(&f))).is_empty());
    }

    // ── scoping / hygiene ────────────────────────────────────────────────────────────

    #[test]
    fn no_supabase_files_never_applies() {
        let f = files(vec![("README.md", "hello")]);
        assert!(!crate::arch_checker::checker_applies(
            &PrivilegedFunctionNoAuthzChecker,
            &f
        ));
    }

    #[test]
    fn plain_postgres_layout_outside_supabase_folder_is_inspected() {
        let f = files(vec![(
            "db/migrations/0001_fn.sql",
            "create function public.delete_record(p_id uuid) returns void as $$ \
             begin delete from records where id = p_id; end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.delete_record(uuid) to anon;\n",
        )]);
        assert!(crate::arch_checker::checker_applies(
            &PrivilegedFunctionNoAuthzChecker,
            &f
        ));
        let violations = PrivilegedFunctionNoAuthzChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn mutating_keyword_mentioned_only_inside_a_comment_is_not_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.f(p_id uuid) returns void as $$ \
             begin \
             -- delete from records where id = p_id; \
             null; end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.f(uuid) to anon;\n",
        )]);
        assert!(rule_hits(&PrivilegedFunctionNoAuthzChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn empty_file_does_not_panic() {
        let f = files(vec![("a.sql", "")]);
        assert!(rule_hits(&PrivilegedFunctionNoAuthzChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn unterminated_function_body_does_not_panic() {
        let f = files(vec![(
            "a.sql",
            "create function public.f(p_id uuid) returns void as $$ begin delete from t where id = p_id",
        )]);
        let _ = PrivilegedFunctionNoAuthzChecker.check(&view(&f)); // must not panic
    }

    #[test]
    fn create_or_replace_supersedes_prior_definition_last_write_wins() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.f(p_id uuid) returns void as $$ \
             begin delete from t where id = p_id; end; \
             $$ language plpgsql security definer;\n\
             create or replace function public.f(p_id uuid) returns void as $$ \
             begin \
             if auth.uid() <> p_id then raise exception 'no'; end if; \
             delete from t where id = p_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.f(uuid) to anon;\n",
        )]);
        assert!(
            rule_hits(&PrivilegedFunctionNoAuthzChecker.check(&view(&f))).is_empty(),
            "the LATER (safe) definition must win, mirroring timeline's CREATE OR REPLACE semantics"
        );
    }

    #[test]
    fn stored_procedure_variant_fires() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create procedure public.delete_record(p_id uuid) as $$ \
             begin delete from records where id = p_id; end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.delete_record(uuid) to anon;\n",
        )]);
        let violations = PrivilegedFunctionNoAuthzChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }
}
