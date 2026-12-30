//! Supabase-stack architectural checkers: the first consumers of the
//! [`crate::arch_checker::ArchChecker`] seam. See
//! `docs/design/2026-07-26_architectural-executor-feasibility.md` §3 and
//! `docs/design/2026-07-26_supabase-stack-rules.md` §4 for the design rationale.
//!
//! # Module layout
//!
//! - [`splitter`]: the dollar-quote/comment-aware SQL statement splitter — the "genuinely
//!   careful part" per the design memo.
//! - [`sql_parse`]: a panic-free, shallow DDL statement classifier over already-split
//!   statement text (`CREATE/DROP/RENAME TABLE`, `ALTER ... ROW LEVEL SECURITY`,
//!   `CREATE/DROP POLICY`, `CREATE [OR REPLACE] FUNCTION`).
//! - [`timeline`]: the shared migration-timeline replay fold both checkers below build on.
//! - `replay_files`, `do_block`: which files run and in which order, and the text of a `DO` block.
//! - `parameter_types`, `role_members`: which overload a statement means, and which roles stand
//!   behind `anon` and `authenticated`.
//! - `rls_blocks`, `rls_loops`, `rls_replay`, `table_rights`: what the timeline also reads for the
//!   table rules: blocks and one plain loop that switch protection on, and who has rights on a table.
//! - [`config`]: the exposed schemas (`api.schemas`) from the Supabase settings file in force:
//!   `config.jsonc`, `config.json` or `config.toml`.
//! - [`function_access`]: who can call each function, replayed from the statements that grant and
//!   revoke that right. The three function checkers below read it.
//! - [`caller_check`]: whether a function's body writes, and whether anything in it checks the
//!   caller. The two reachability rules share it.
//! - `caller_flow`: whether the caller's id decides what a body does or is only named in it.
//! - [`fixed_values`]: names in a function's body that only hold text nobody outside chose.
//! - [`query_text`]: whether the caller sends the statement an `EXECUTE` runs, and whether every
//!   value put into it is quoted.
//! - [`rls_checker`]: [`rls_checker::SupabaseRlsChecker`] — the three RLS rule ids.
//! - [`search_path_checker`]: [`search_path_checker::SupabaseFnSearchPathChecker`] —
//!   `SUPABASE-FUNC-SEARCH-PATH-1`.
//! - [`service_role_client_checker`]:
//!   [`service_role_client_checker::SupabaseServiceRoleClientChecker`] —
//!   `SUPABASE-KEY-SERVICE-ROLE-CLIENT-1` (a service-role / secret key behind a client-bundled
//!   variable in `.env*` and build configuration files).
//! - [`dynamic_sql_exec_checker`]: [`dynamic_sql_exec_checker::DynamicSqlExecInjectionChecker`]
//!   — `SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1` (a function body `EXECUTE`-ing a
//!   dynamically-assembled, non-quoted query string or SQL its caller sends, including the
//!   build-then-EXECUTE two-statement idiom, tracked via intra-function dataflow).
//! - [`privileged_no_authz_checker`]:
//!   [`privileged_no_authz_checker::PrivilegedFunctionNoAuthzChecker`] —
//!   `SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1` (a `SECURITY DEFINER`, mutating function that any
//!   caller can reach and whose body never checks who the caller is: the WRITE shape).
//! - [`cross_tenant_definer_read_checker`]:
//!   [`cross_tenant_definer_read_checker::CrossTenantDefinerReadChecker`] —
//!   `SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1` (the READ shape of the same missing-
//!   authorization defect: a `SECURITY DEFINER` function returning rows filtered only by a
//!   caller-supplied parameter, with no predicate tying them to the caller's own identity).

mod caller_check;
mod caller_flow;
pub mod config;
pub mod cross_tenant_definer_read_checker;
pub(crate) mod do_block;
pub mod dynamic_sql_exec_checker;
mod fixed_values;
mod function_access;
mod harmless_types;
mod last_values;
pub(crate) mod parameter_types;
pub mod privileged_no_authz_checker;
mod query_text;
pub(crate) mod replay_files;
mod rls_blocks;
pub mod rls_checker;
mod rls_loops;
mod rls_replay;
mod role_members;
pub mod search_path_checker;
pub mod service_role_client_checker;
pub mod splitter;
pub mod sql_parse;
pub(crate) mod sql_quotes;
mod table_rights;
pub mod timeline;

#[cfg(test)]
mod caller_check_tests;
#[cfg(test)]
mod dynamic_sql_text_tests;
mod error_codes;
#[cfg(test)]
mod function_flow_tests;
#[cfg(test)]
mod function_rights_tests;
#[cfg(test)]
mod function_rules_tests;
#[cfg(test)]
mod read_in_full_tests;
#[cfg(test)]
mod rls_loop_tests;
#[cfg(test)]
mod rls_replay_tests;
#[cfg(test)]
mod rls_text_tests;
#[cfg(test)]
mod search_path_text_tests;
#[cfg(test)]
mod service_role_text_tests;
#[cfg(test)]
mod table_rights_tests;
#[cfg(test)]
mod whole_reason_tests;
