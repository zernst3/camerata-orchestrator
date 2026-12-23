//! Each sample holds a statement that a reader could take for a protection, with one part that the
//! check does not read or can't know: a savepoint, a condition, another role, a helper. The fault
//! under it is asserted as if that statement were not there.

use super::privileged_no_authz_checker::PrivilegedFunctionNoAuthzChecker;
use super::rls_checker::SupabaseRlsChecker;
use super::search_path_checker::SupabaseFnSearchPathChecker;
use super::whole_reason_tests::{all, all_files, BIKES, LATER, LOOSE, MIGRATION, REMOVE};

const ON: &str = "alter table public.bikes enable row level security;";

/// Each `sql` after `first`, in the same migration.
fn after(first: &str, cases: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    let cases = cases.iter();
    cases
        .map(|(name, sql)| (*name, format!("{first}{sql}\n")))
        .collect()
}

// ── Undone back to a savepoint ─────────────────────────────────────────────────────────────

#[test]
fn what_is_undone_back_to_a_savepoint_does_not_stay() {
    let undone = [
        ("to savepoint", "begin; savepoint a; S rollback to savepoint a; commit;"),
        ("to", "begin; savepoint a; S rollback to a; commit;"),
        ("work to", "begin; savepoint a; S rollback work to a; commit;"),
        ("over two lines", "begin; savepoint a; S rollback\ntransaction\nto savepoint \"A b\"; commit;"),
        ("an inner one", "begin; savepoint a; savepoint b; S rollback to savepoint a; commit;"),
        ("released", "begin; savepoint a; savepoint b; S release savepoint b; rollback to a; commit;"),
        ("the name again", "begin; savepoint a; S savepoint a; select 1; rollback to a; release a; rollback to a; commit;"),
    ];
    let with = |statement: &str| undone.map(|(name, sql)| (name, sql.replace('S', statement)));
    let cases = |first: &str, statement: &str| {
        let later = with(statement).into_iter();
        later
            .map(|(name, sql)| (name, first.to_string(), sql))
            .collect::<Vec<_>>()
    };
    let run = |checker: &dyn crate::arch_checker::ArchChecker, expected, first, statement| {
        let cases = cases(first, statement);
        let files: Vec<(&str, Vec<(&str, &str)>)> = cases
            .iter()
            .map(|(name, first, sql)| {
                (
                    *name,
                    vec![(MIGRATION, first.as_str()), (LATER, sql.as_str())],
                )
            })
            .collect();
        all_files(checker, expected, &files);
    };
    run(&SupabaseRlsChecker, "defect/critical", BIKES, ON);
    run(
        &SupabaseRlsChecker,
        "defect/critical",
        BIKES,
        "drop table public.bikes;",
    );
    let path = &SupabaseFnSearchPathChecker;
    run(
        path,
        "defect/high",
        LOOSE,
        "drop function public.tidy(text);",
    );
    let revoke =
        "revoke all on function public.remove_order(uuid) from public, anon, authenticated;";
    run(
        &PrivilegedFunctionNoAuthzChecker,
        "defect/high",
        REMOVE,
        revoke,
    );
    // Before the first savepoint and after the last way back, a statement stays.
    let kept = [
        (
            "before",
            "begin; drop table public.bikes; savepoint a; select 1; rollback to a; commit;",
        ),
        (
            "after",
            "begin; savepoint a; select 1; rollback to a; drop table public.bikes; commit;",
        ),
    ];
    all(&SupabaseRlsChecker, "quiet", &after(BIKES, &kept));
}
