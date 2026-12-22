//! `CrossTenantDefinerReadChecker` (`SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1`): a `SECURITY
//! DEFINER` function that returns private rows picked by one of its own parameters, that an
//! anonymous or any signed-in caller can call, and whose body never ties those rows to the caller.
//!
//! It is the read shape of what `privileged_no_authz_checker` finds for writes (CWE-639, an insecure
//! direct object reference): `SECURITY DEFINER` passes by Row Level Security, so whoever sends
//! another id reads another customer's rows.
//!
//! A finding needs all of these:
//!
//! 1. The function runs with its owner's rights at the end of the migrations.
//! 2. `anon`, `authenticated` or `public` can call it ([`super::function_access`]).
//! 3. Its body writes nothing (the write rule covers that) and compares something with one of the
//!    function's own parameters.
//! 4. Nothing in it, or in a function of the repository it calls, checks the caller
//!    ([`super::caller_check`]).
//!
//! It is a defect only when something shows that the rows are private: the filter or the selected
//! columns name a person or a customer, the table's name does, or its own policy asks who the caller
//! is. Otherwise a reviewer decides, and so for rows that look published and for what the rule's text
//! calls correct for a reason outside the function ([`correct_because`]).

use super::caller_check::{
    correct_because, doubt_about_reach, held, is_in_reach, parse_routine, Callees, Check, Routine,
    Surroundings,
};
use super::function_access::{
    functions_of, without_repeats, FunctionFacts, UndoFiles, FUNCTION_RULE_GLOBS,
};
use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_HIGH};

pub const RULE_DEFINER_CROSS_TENANT_READ: &str = "SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1";

const RULE_IDS: &[&str] = &[RULE_DEFINER_CROSS_TENANT_READ];

/// Parts of a filter column's name that stand for the one whose rows these are.
const WHOSE: &[&str] = &[
    "user_id",
    "owner",
    "org_id",
    "organization",
    "organisation",
    "tenant",
    "account_id",
    "customer",
    "client_id",
    "team_id",
    "workspace",
    "company",
    "member",
    "patient",
    "employee",
    "email",
    "phone",
];

/// Columns nobody shows to everyone.
const PRIVATE_COLUMNS: &[&str] = &[
    "email",
    "phone",
    "phone_number",
    "address",
    "street",
    "salary",
    "password",
    "password_hash",
    "ssn",
    "birth_date",
    "birthdate",
    "date_of_birth",
    "iban",
    "balance",
    "api_key",
    "secret",
];

/// Parts of a table's name that say the same.
const PRIVATE_TABLES: &[&str] = &[
    "invoice",
    "payment",
    "order",
    "customer",
    "patient",
    "medical",
    "salar",
    "payroll",
    "contact",
    "subscription",
    "bank",
    "credential",
    "api_key",
    "session",
    "audit",
    "private",
    "message",
];

/// Words that say that rows are shown to everyone.
const PUBLIC_WORDS: &[&str] = &[
    "published",
    "is_published",
    "published_at",
    "is_public",
    "public",
    "visibility",
    "listed",
    "is_listed",
];

pub struct CrossTenantDefinerReadChecker;

impl ArchChecker for CrossTenantDefinerReadChecker {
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
            .filter(|(f, facts)| {
                // Every project has a yes-or-no helper for its access policies, so only a grant by
                // name makes one worth a question.
                let helper = facts.returns_boolean && !facts.reach.is_granted_by_name();
                is_in_reach(facts) && !helper && !f.is_mutating() && !f.filters().is_empty()
            })
            .filter_map(|(f, facts)| {
                let check = f.check(&callees);
                (check != Check::Found)
                    .then(|| (facts.side.is_some(), finding(f, facts, &check, &around)))
            });
        without_repeats(found.collect())
    }
}

/// Whether something in the function or around its tables shows that the rows are private.
fn shows_private_rows(f: &Routine, around: &Surroundings) -> bool {
    let any = |name: &String, parts: &[&str]| parts.iter().any(|part| name.contains(part));
    let tables = f.tables_read();
    f.filters().iter().any(|column| any(column, WHOSE))
        || f.holds_word(PRIVATE_COLUMNS)
        || tables
            .iter()
            .any(|t| any(t, PRIVATE_TABLES) || around.private_tables.contains(t))
}

fn finding(
    f: &Routine,
    facts: &FunctionFacts,
    check: &Check,
    around: &Surroundings,
) -> ArchViolation {
    let correct = correct_because(facts, around).or_else(|| match check {
        Check::Elsewhere(why) => Some(why.clone()),
        _ if facts.returns_nothing => Some("it returns nothing".to_string()),
        _ if facts.returns_boolean && around.in_policies.contains(&facts.name.1) => {
            Some("it only answers yes or no, and an access policy calls it".to_string())
        }
        _ => None,
    });
    let doubt = if let Some(why) = correct {
        Some(held(&why))
    } else if let Check::Perhaps(why) = check {
        Some(format!("{why}, so check whether that guards the rows."))
    } else if facts.returns_boolean {
        Some(
            "It answers only yes or no, which is correct for a helper of access policies. Check \
             whether the answer itself gives something away."
                .to_string(),
        )
    } else if f.holds_word(PUBLIC_WORDS) {
        Some(
            "Its query looks at whether something is published, so the rows may be public. Check \
             that every row it returns is one that the app shows to everyone."
                .to_string(),
        )
    } else if !shows_private_rows(f, around) {
        Some(
            "The code does not show whether these rows are private. Rows that the app shows to \
             everyone need no check of the caller."
                .to_string(),
        )
    } else {
        doubt_about_reach(facts).map(str::to_string)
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
        rule_id: RULE_DEFINER_CROSS_TENANT_READ.to_string(),
        file: facts.file.clone(),
        line: facts.line,
        object: Some(format!("{schema}.{function}")),
        severity: SEVERITY_HIGH,
        message: format!(
            "One of your database functions ({name}) is `SECURITY DEFINER` (bypasses Row Level \
             Security regardless of caller) and returns what it finds for a value its caller sends, \
             {checks}. {reach} {doubt} For private rows this is CWE-639 (Authorization Bypass Through \
             User-Controlled Key): whoever sends another id reads another customer's data. Defined at \
             {}:{}. Fix: put the check in the query (`... and owner_id = (select auth.uid())`, or a \
             join with the caller's memberships), or before it in a form that also refuses a visitor \
             without a user id: `if v_owner is distinct from auth.uid() or auth.uid() is null then \
             raise exception ...`. A check on `current_user` is not one: inside this function it is \
             the function's owner. If nobody outside should call it, revoke EXECUTE from public, anon \
             and authenticated. This reflects the migration history in this repo only. Confirm the \
             deployed function definition and its grants match before treating this as settled.",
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
            .filter(|v| v.rule_id == RULE_DEFINER_CROSS_TENANT_READ)
            .collect()
    }

    // ── positives (shape variants) ─────────────────────────────────────────────────────

    #[test]
    fn definer_read_filtered_by_own_param_broad_grant_no_predicate_fires_high() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.get_org_invoices(p_org_id uuid) \
             returns setof invoices as $$ \
             begin \
             return query select * from invoices where org_id = p_org_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.get_org_invoices(uuid) to authenticated;\n",
        )]);
        let violations = CrossTenantDefinerReadChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_HIGH);
        assert_eq!(vs[0].object.as_deref(), Some("public.get_org_invoices"));
        assert!(vs[0].message.contains("CWE-639"), "{}", vs[0].message);
    }

    #[test]
    fn create_or_replace_dialect_variant_fires() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create or replace function public.get_tenant_records(p_tenant_id uuid) \
             returns setof records as $$ \
             begin \
             return query select * from records where tenant_id = p_tenant_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.get_tenant_records(uuid) to anon;\n",
        )]);
        let violations = CrossTenantDefinerReadChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn clauses_after_the_dollar_quoted_body_dialect_variant_still_fires() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.get_account_summary(p_account_id uuid) \
             returns text as $$ \
             begin \
             return (select summary from accounts where id = p_account_id); \
             end; \
             $$ language plpgsql security definer set search_path = public, pg_temp;\n\
             grant execute on function public.get_account_summary(uuid) to authenticated;\n",
        )]);
        let violations = CrossTenantDefinerReadChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn select_into_then_return_shape_variant_fires() {
        // Shape variant on the READ construct itself: `SELECT ... INTO ...; RETURN ...;`
        // instead of `RETURN QUERY SELECT ...` or `RETURN (SELECT ...)`.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.get_profile_bio(p_profile_id uuid) returns text as $$ \
             declare v_bio text; \
             begin \
             select bio into v_bio from profiles where id = p_profile_id; \
             return v_bio; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.get_profile_bio(uuid) to anon;\n",
        )]);
        let violations = CrossTenantDefinerReadChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn stored_procedure_variant_fires() {
        // Procedures can read too (e.g. via an OUT/INOUT parameter) — mirrors the sibling
        // WRITE rule's identical stored-procedure coverage.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create procedure public.fetch_org_name(p_org_id uuid, inout p_name text) as $$ \
             begin \
             select name into p_name from orgs where id = p_org_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.fetch_org_name(uuid, text) to authenticated;\n",
        )]);
        let violations = CrossTenantDefinerReadChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn reversed_operand_order_param_on_the_left_still_fires() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.get_org_invoices(p_org_id uuid) \
             returns setof invoices as $$ \
             begin \
             return query select * from invoices where p_org_id = org_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.get_org_invoices(uuid) to authenticated;\n",
        )]);
        let violations = CrossTenantDefinerReadChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    // ── safe twins (do-not-break list) ──────────────────────────────────────────────

    #[test]
    fn invoker_rights_sibling_filtering_on_caller_id_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.get_org_invoices(p_org_id uuid) \
             returns setof invoices as $$ \
             begin \
             return query select * from invoices where org_id = p_org_id; \
             end; \
             $$ language plpgsql;\n\
             grant execute on function public.get_org_invoices(uuid) to authenticated;\n",
        )]);
        assert!(rule_hits(&CrossTenantDefinerReadChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn definer_with_caller_identity_predicate_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.get_org_invoices(p_org_id uuid) \
             returns setof invoices as $$ \
             begin \
             if not exists ( \
               select 1 from org_members where org_id = p_org_id and user_id = auth.uid() \
             ) then \
               raise exception 'not authorized'; \
             end if; \
             return query select * from invoices where org_id = p_org_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.get_org_invoices(uuid) to authenticated;\n",
        )]);
        assert!(rule_hits(&CrossTenantDefinerReadChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn definer_with_role_check_call_predicate_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.get_org_invoices(p_org_id uuid) \
             returns setof invoices as $$ \
             begin \
             if not public.has_role(auth.uid(), 'admin') then \
               raise exception 'not authorized'; \
             end if; \
             return query select * from invoices where org_id = p_org_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.get_org_invoices(uuid) to authenticated;\n",
        )]);
        assert!(rule_hits(&CrossTenantDefinerReadChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn granted_only_to_privileged_service_role_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.get_org_invoices(p_org_id uuid) \
             returns setof invoices as $$ \
             begin \
             return query select * from invoices where org_id = p_org_id; \
             end; \
             $$ language plpgsql security definer;\n\
             revoke execute on function public.get_org_invoices(uuid) from public, anon, authenticated;\n\
             grant execute on function public.get_org_invoices(uuid) to service_role_internal;\n",
        )]);
        assert!(rule_hits(&CrossTenantDefinerReadChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn no_grant_at_all_still_fires() {
        // PostgreSQL lets every role call a new function until that right is revoked.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.get_org_invoices(p_org_id uuid) \
             returns setof invoices as $$ \
             begin \
             return query select * from invoices where org_id = p_org_id; \
             end; \
             $$ language plpgsql security definer;\n",
        )]);
        let violations = CrossTenantDefinerReadChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "every role may call a new function: {vs:#?}");
    }

    #[test]
    fn revoked_from_every_broad_role_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.get_org_invoices(p_org_id uuid) \
             returns setof invoices as $$ \
             begin \
             return query select * from invoices where org_id = p_org_id; \
             end; \
             $$ language plpgsql security definer;\n\
             revoke execute on function public.get_org_invoices(uuid) from public, anon, authenticated;\n",
        )]);
        assert!(rule_hits(&CrossTenantDefinerReadChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn mutating_body_is_out_of_scope_for_this_rule() {
        // The sibling WRITE rule's shape — not double-flagged here even though the body also
        // filters by a caller-supplied parameter.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.delete_org_invoices(p_org_id uuid) returns void as $$ \
             begin \
             delete from invoices where org_id = p_org_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.delete_org_invoices(uuid) to authenticated;\n",
        )]);
        assert!(rule_hits(&CrossTenantDefinerReadChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn read_with_a_declared_param_never_used_as_a_filter_is_never_flagged() {
        // A declared parameter exists, but the body never equates any column against it — the
        // query's filter is a hardcoded literal instead. Distinct from the
        // `no_parameters_at_all` twin below: this one exercises `has_param_filter` actually
        // returning false, not the earlier `params.is_empty()` short-circuit.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.get_active_invoice_count(p_org_id uuid) returns bigint as $$ \
             begin \
             return (select count(*) from invoices where status = 'active'); \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.get_active_invoice_count(uuid) to anon;\n",
        )]);
        assert!(rule_hits(&CrossTenantDefinerReadChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn read_filtered_by_a_non_parameter_value_is_never_flagged() {
        // The equality compares two ordinary columns, not a declared function parameter.
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.get_active_invoices(p_org_id uuid) \
             returns setof invoices as $$ \
             begin \
             return query select * from invoices where status = archived_status; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.get_active_invoices(uuid) to anon;\n",
        )]);
        assert!(rule_hits(&CrossTenantDefinerReadChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn no_parameters_at_all_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.get_latest_invoice() returns invoices as $$ \
             begin \
             return (select * from invoices order by created_at desc limit 1); \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.get_latest_invoice() to anon;\n",
        )]);
        assert!(rule_hits(&CrossTenantDefinerReadChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn all_safe_twins_plus_one_unsafe_in_one_file_discriminate_correctly() {
        let f = files(vec![(
            "supabase/migrations/0001_fns.sql",
            "create function public.unsafe_fn(p_org_id uuid) returns setof invoices as $$ \
             begin return query select * from invoices where org_id = p_org_id; end; \
             $$ language plpgsql security definer;\n\
             create function public.safe_predicate(p_org_id uuid) returns setof invoices as $$ \
             begin \
             if auth.uid() is null then raise exception 'no'; end if; \
             return query select * from invoices where org_id = p_org_id; \
             end; \
             $$ language plpgsql security definer;\n\
             create function public.safe_service_role(p_org_id uuid) returns setof invoices as $$ \
             begin return query select * from invoices where org_id = p_org_id; end; \
             $$ language plpgsql security definer;\n\
             create function public.safe_invoker(p_org_id uuid) returns setof invoices as $$ \
             begin return query select * from invoices where org_id = p_org_id; end; \
             $$ language plpgsql;\n\
             create function public.safe_no_filter() returns bigint as $$ \
             begin return (select count(*) from invoices); end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.unsafe_fn(uuid) to anon;\n\
             grant execute on function public.safe_predicate(uuid) to anon;\n\
             revoke execute on function public.safe_service_role(uuid) from public, anon, authenticated;\n\
             grant execute on function public.safe_service_role(uuid) to service_role_internal;\n\
             grant execute on function public.safe_invoker(uuid) to anon;\n\
             grant execute on function public.safe_no_filter() to anon;\n",
        )]);
        let violations = CrossTenantDefinerReadChecker.check(&view(&f));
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
                "create function public.get_org_invoices(p_org_id uuid) \
                 returns setof invoices as $$ \
                 begin \
                 return query select * from invoices where org_id = p_org_id; \
                 end; \
                 $$ language plpgsql security definer;\n",
            ),
            (
                "supabase/migrations/0002_grants.sql",
                "grant execute on function public.get_org_invoices(uuid) to authenticated;\n",
            ),
        ]);
        let violations = CrossTenantDefinerReadChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn grant_on_an_unrelated_function_does_not_cause_a_false_positive() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.get_org_invoices(p_org_id uuid) \
             returns setof invoices as $$ \
             begin \
             return query select * from invoices where org_id = p_org_id; \
             end; \
             $$ language plpgsql security definer;\n\
             create function public.other_fn() returns void as $$ begin null; end; $$ language plpgsql;\n\
             revoke execute on function public.get_org_invoices(uuid) from public, anon, authenticated;\n\
             grant execute on function public.other_fn() to anon;\n",
        )]);
        assert!(rule_hits(&CrossTenantDefinerReadChecker.check(&view(&f))).is_empty());
    }

    // ── scoping / hygiene ────────────────────────────────────────────────────────────

    #[test]
    fn no_supabase_files_never_applies() {
        let f = files(vec![("README.md", "hello")]);
        assert!(!crate::arch_checker::checker_applies(
            &CrossTenantDefinerReadChecker,
            &f
        ));
    }

    #[test]
    fn plain_postgres_layout_outside_supabase_folder_is_inspected() {
        let f = files(vec![(
            "db/migrations/0001_fn.sql",
            "create function public.get_org_invoices(p_org_id uuid) \
             returns setof invoices as $$ \
             begin \
             return query select * from invoices where org_id = p_org_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.get_org_invoices(uuid) to anon;\n",
        )]);
        assert!(crate::arch_checker::checker_applies(
            &CrossTenantDefinerReadChecker,
            &f
        ));
        let violations = CrossTenantDefinerReadChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }

    #[test]
    fn mutating_keyword_mentioned_only_inside_a_comment_still_fires_as_a_read() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.get_org_invoices(p_org_id uuid) \
             returns setof invoices as $$ \
             begin \
             -- update invoices set archived = true where org_id = p_org_id;\n\
             return query select * from invoices where org_id = p_org_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.get_org_invoices(uuid) to anon;\n",
        )]);
        let violations = CrossTenantDefinerReadChecker.check(&view(&f));
        let vs = rule_hits(&violations);
        assert_eq!(
            vs.len(),
            1,
            "a commented-out mutating keyword must not pull the body into the sibling WRITE \
             rule's scope: {vs:#?}"
        );
    }

    #[test]
    fn empty_file_does_not_panic() {
        let f = files(vec![("a.sql", "")]);
        assert!(rule_hits(&CrossTenantDefinerReadChecker.check(&view(&f))).is_empty());
    }

    #[test]
    fn unterminated_function_body_does_not_panic() {
        let f = files(vec![(
            "a.sql",
            "create function public.f(p_id uuid) returns setof t as $$ begin return query select * from t where id = p_id",
        )]);
        let _ = CrossTenantDefinerReadChecker.check(&view(&f)); // must not panic
    }

    #[test]
    fn create_or_replace_supersedes_prior_definition_last_write_wins() {
        let f = files(vec![(
            "supabase/migrations/0001_fn.sql",
            "create function public.get_org_invoices(p_org_id uuid) returns setof invoices as $$ \
             begin return query select * from invoices where org_id = p_org_id; end; \
             $$ language plpgsql security definer;\n\
             create or replace function public.get_org_invoices(p_org_id uuid) \
             returns setof invoices as $$ \
             begin \
             if auth.uid() is null then raise exception 'no'; end if; \
             return query select * from invoices where org_id = p_org_id; \
             end; \
             $$ language plpgsql security definer;\n\
             grant execute on function public.get_org_invoices(uuid) to anon;\n",
        )]);
        assert!(
            rule_hits(&CrossTenantDefinerReadChecker.check(&view(&f))).is_empty(),
            "the LATER (safe) definition must win, mirroring timeline's CREATE OR REPLACE semantics"
        );
    }
}
