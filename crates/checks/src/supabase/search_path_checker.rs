//! `SupabaseFnSearchPathChecker`: a `SECURITY DEFINER` function without a fixed `search_path` at the
//! end of the migrations. [`super::function_access`] replays every definition and every `ALTER
//! FUNCTION`, one database at a time; this only asks for the result.
//!
//! Despite the module's name (kept for its corpus-folder home, `supabase/database-functions/`), the
//! vulnerability is GENERAL Postgres, not Supabase-specific: a hand-rolled `db/migrations/*.sql`
//! layout with no Supabase project at all is just as exploitable, so [`INTEREST_GLOBS`] covers
//! `.sql` anywhere in the repo.

use super::caller_check::held;
use super::function_access::{functions_of, without_repeats, FunctionFacts, Path, UndoFiles};
use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_HIGH};

pub const RULE_FUNC_SEARCH_PATH: &str = "SUPABASE-FUNC-SEARCH-PATH-1";

const RULE_IDS: &[&str] = &[RULE_FUNC_SEARCH_PATH];
/// `.sql` anywhere in the repo, NOT scoped to `supabase/` (see the module doc).
const INTEREST_GLOBS: &[&str] = &["**/*.sql"];

pub struct SupabaseFnSearchPathChecker;

impl ArchChecker for SupabaseFnSearchPathChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        INTEREST_GLOBS
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        let functions = functions_of(repo, |_, _| Some(()), UndoFiles::Read);
        let found = functions
            .into_iter()
            .map(|((), facts)| facts)
            .filter(|f| {
                (f.definer || f.invoker_by.is_some())
                    && (f.path != Path::Fixed || f.path_by.is_some())
            })
            .map(|f| {
                let (schema, function) = &f.name;
                let name = if schema == "public" {
                    format!("`{function}`")
                } else {
                    format!("`{schema}.{function}`")
                };
                let (grade, more) = if let Some(why) = correct_because(&f) {
                    (ViolationGrade::Review, held(&why))
                } else if f.path == Path::Unsure {
                    (
                        ViolationGrade::Review,
                        "A `DO` block sets one for functions it picks at run time, so check that this \
                         function is among them."
                            .to_string(),
                    )
                } else {
                    (
                        ViolationGrade::Defect,
                        "Add one in the definition or with `ALTER FUNCTION`: `SET search_path = ''` or a \
                         list of schemas you trust."
                            .to_string(),
                    )
                };
                let v = ArchViolation {
                    grade,
                    rule_id: RULE_FUNC_SEARCH_PATH.to_string(),
                    file: f.file.clone(),
                    line: f.line,
                    object: Some(format!("{schema}.{function}")),
                    severity: SEVERITY_HIGH,
                    message: format!(
                        "One of your database functions ({name}) runs with its owner's rights (SECURITY \
                         DEFINER) but finds tables and functions through the path of whoever calls it: \
                         someone who can create an object in a schema on that path can have it used \
                         instead of the real one. Defined at {}:{} without a fixed `search_path` in the \
                         definition itself. {more} This reflects the migration history in this repo \
                         only — confirm the deployed function definition matches before treating this as \
                         settled.",
                        f.file, f.line
                    ),
                };
                (f.side.is_some(), v)
            });
        without_repeats(found.collect())
    }
}

/// Why the rule's text calls the function correct although its definition fixes no path. A reviewer
/// sees it all the same.
fn correct_because(f: &FunctionFacts) -> Option<String> {
    let invoker = f.invoker_by.as_ref().map(|place| {
        format!("the statement at {place} switches the function to `SECURITY INVOKER`")
    });
    let fixed = f
        .path_by
        .as_ref()
        .map(|place| format!("the statement at {place} fixes the function's `search_path`"));
    f.side.clone().or(invoker).or(fixed)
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

    #[test]
    fn definer_without_search_path_fires() {
        let f = files(vec![(
            "supabase/migrations/20240101000000_fn.sql",
            "create function public.promote_admin() returns void security definer as $$ begin end; $$ language plpgsql;",
        )]);
        let vs = SupabaseFnSearchPathChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].rule_id, RULE_FUNC_SEARCH_PATH);
        assert_eq!(vs[0].severity, SEVERITY_HIGH);
        assert!(vs[0].message.contains("promote_admin"));
    }

    #[test]
    fn definer_with_search_path_is_clean() {
        let f = files(vec![(
            "supabase/migrations/20240101000000_fn.sql",
            "create function public.promote_admin() returns void security definer set search_path = public, \
             pg_temp as $$ begin end; $$ language plpgsql;",
        )]);
        let vs = SupabaseFnSearchPathChecker.check(&view(&f));
        assert!(vs.is_empty(), "{vs:#?}");
    }

    /// The form Supabase recommends: an empty path, with every relation written with its schema.
    #[test]
    fn definer_with_an_empty_search_path_is_clean() {
        for clause in [
            "set search_path = ''",
            "set search_path to ''",
            "SET search_path = \"\"",
        ] {
            let sql = format!(
                "create function private.is_member() returns boolean language sql security definer \
                 {clause} as $$ select exists (select 1 from public.members) $$;"
            );
            let f = files(vec![(
                "supabase/migrations/20240101000000_fn.sql",
                sql.as_str(),
            )]);
            let vs = SupabaseFnSearchPathChecker.check(&view(&f));
            assert!(vs.is_empty(), "{clause}: {vs:#?}");
        }
    }

    #[test]
    fn invoker_function_is_never_flagged() {
        let f = files(vec![(
            "supabase/migrations/20240101000000_fn.sql",
            "create function public.helper() returns void as $$ begin end; $$ language plpgsql;",
        )]);
        let vs = SupabaseFnSearchPathChecker.check(&view(&f));
        assert!(vs.is_empty(), "{vs:#?}");
    }

    #[test]
    fn no_supabase_files_never_applies() {
        let f = files(vec![("README.md", "hello")]);
        assert!(!crate::arch_checker::checker_applies(
            &SupabaseFnSearchPathChecker,
            &f
        ));
    }

    // ── W1 breadth hardening: general Postgres, not just Supabase ──────────────────────
    // See the cycle-2 queue-hardening notes §W1 — the vulnerability (a
    // SECURITY DEFINER function with no pinned search_path) is general Postgres, so the
    // checker must inspect `.sql` wherever it lives, not only `supabase/migrations/*.sql`.

    #[test]
    fn plain_postgres_definer_without_search_path_fires_outside_supabase_layout() {
        // A repo with NO `supabase/` layout at all (a plain `db/migrations/` convention) must
        // still be inspected and fire exactly one finding — the general-Postgres regression
        // guard for the arming/glob gap.
        let f = files(vec![(
            "db/migrations/0001_fn.sql",
            "create function public.promote_admin() returns void security definer as $$ begin end; $$ language plpgsql;",
        )]);
        let vs = SupabaseFnSearchPathChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].rule_id, RULE_FUNC_SEARCH_PATH);
        assert_eq!(vs[0].file, "db/migrations/0001_fn.sql");
    }

    #[test]
    fn safe_twin_sibling_functions_never_leak_search_path_state() {
        // Per-function attribution proof: an invoker-rights function, a definer function WITH
        // search_path pinned, and a definer function WITHOUT it, all in the SAME file — exactly
        // the guilty one (and only it) must fire. A sibling's `SET search_path` clause must
        // never be attributed to a different function.
        let f = files(vec![(
            "db/migrations/0001_fns.sql",
            "create function public.helper() returns void as $$ begin end; $$ language plpgsql;\n\
             create function public.rotate_share_link() returns void security definer set search_path = public, pg_temp \
             as $$ begin end; $$ language plpgsql;\n\
             create function public.grant_temporary_access() returns void security definer as $$ begin end; $$ language plpgsql;",
        )]);
        let vs = SupabaseFnSearchPathChecker.check(&view(&f));
        assert_eq!(
            vs.len(),
            1,
            "expected exactly the one guilty function: {vs:#?}"
        );
        assert_eq!(
            vs[0].object.as_deref(),
            Some("public.grant_temporary_access"),
            "the wrong function fired — sibling search_path state leaked: {vs:#?}"
        );
    }

    #[test]
    fn nested_non_supabase_sql_path_is_inspected() {
        // Breadth guard: the checker must apply to SQL wherever it lives, not just a
        // Supabase-shaped path — a deeply nested, generic layout must still count.
        let f = files(vec![(
            "services/billing/sql/migrations/v3/0007_add_fn.sql",
            "create function public.f() returns void security definer as $$ begin end; $$ language plpgsql;",
        )]);
        assert!(crate::arch_checker::checker_applies(
            &SupabaseFnSearchPathChecker,
            &f
        ));
        let vs = SupabaseFnSearchPathChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
    }
}
