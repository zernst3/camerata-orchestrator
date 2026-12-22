//! `SupabaseRlsChecker`: the flagship checker (design memo §3) — replays the
//! `supabase/migrations/*.sql` (+ `supabase/schemas/*.sql`) timeline and answers the three
//! RLS rule ids over the FINAL state per table, scoped by the exposed schemas of the Supabase
//! settings file in force (`supabase/config.toml`, `config.jsonc` or `config.json`).

use std::collections::{BTreeMap, BTreeSet};

use super::config::{read_settings_in, Settings, Unreadable, CONFIG_TOML};
use super::timeline::{
    build_timeline_from_globs, find_wrong_table_reenable, is_platform_managed_schema,
    ProtectionEvent, ProtectionKind, TableState,
};
use crate::arch_checker::{
    ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_CRITICAL, SEVERITY_INFO,
    SEVERITY_MEDIUM,
};

/// A table whose Row Level Security is off at the end of the migrations. Three facts lead here, and
/// each has its own check below: it was never switched on ([`check_table`], only for schemas the API
/// exposes), it has policies that are therefore ignored ([`check_table`]), or it was switched off
/// explicitly and not on again ([`check_disabled_not_restored`], in any PostgreSQL project).
pub const RULE_RLS_ENABLED: &str = "SUPABASE-RLS-ENABLED-1";
pub const RULE_RLS_NO_POLICY: &str = "SUPABASE-RLS-NO-POLICY-1";

const RULE_IDS: &[&str] = &[RULE_RLS_ENABLED, RULE_RLS_NO_POLICY];

/// The Supabase settings file is still needed (it drives `exposed_schemas` for the three
/// PostgREST-exposure-scoped rules above), but SQL discovery itself is `**/*.sql` — NOT
/// scoped to `supabase/`. [`check_disabled_not_restored`]'s defect (an explicit RLS
/// disable that is never correctly restored) is general Postgres, not a Supabase/PostgREST
/// concept, exactly like `SUPABASE-FUNC-SEARCH-PATH-1`'s own breadth widening (see
/// `search_path_checker.rs` and the cycle-2 queue-hardening notes §W1) — a
/// hand-rolled `db/migrations/*.sql` layout with no Supabase project at all can still disable
/// RLS mid-migration and never turn it back on.
const INTEREST_GLOBS: &[&str] = &[
    "**/*.sql",
    "**/supabase/config.toml",
    "**/supabase/config.jsonc",
    "**/supabase/config.json",
];

/// The honesty caveat every RLS finding carries (design memo §3 step 7 / spec §4): a repo
/// scan can only prove what the migration HISTORY says, never what the live database
/// currently enforces (dashboard-applied changes never land in a migration).
const HONESTY_CAVEAT: &str =
    "This reflects the migration history in this repo only — it is not a live-database check. \
Changes made through the Supabase dashboard never land in a migration, so confirm against the \
production database before treating this as settled.";

pub struct SupabaseRlsChecker;

impl ArchChecker for SupabaseRlsChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        INTEREST_GLOBS
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        let mut violations = Vec::new();

        // The exposure-scoped rules read the settings NEAREST each Supabase project's migrations,
        // so a project in a subfolder (`apps/web/supabase/`) is read with its own config, not the
        // one at the repo root. Where a project's migrations have no settings file beside them
        // while one exists elsewhere in the repo, the schemas it exposes are not known: that is
        // named under coverage ("Not checked"), never assumed.
        let config_exists = any_supabase_config(repo.files);
        for dir in supabase_projects(repo.files) {
            let mut settings = read_settings_in(repo.files, &dir);
            if settings.file.is_none() && config_exists {
                settings.unreadable = Some(Unreadable {
                    file: format!("{dir}config.toml"),
                    line: 0,
                    reason: format!(
                        "no Supabase settings file was found next to the migrations in `{dir}`, \
                         though a settings file exists elsewhere in the repo"
                    ),
                });
            }
            let (migrations, schemas) = (
                format!("{dir}migrations/*.sql"),
                format!("{dir}schemas/*.sql"),
            );
            let timeline = build_timeline_from_globs(repo, &[&migrations], &[&schemas]);
            violations.extend(settings_not_read(&settings));
            for state in timeline.tables.values() {
                violations.extend(check_table(state, &settings, &timeline.events_by_file));
            }
        }

        // RULE_RLS_ENABLED replays over a SEPARATE, general-SQL timeline
        // (`**/*.sql`, not just `supabase/migrations|schemas/*.sql`) — its defect is general
        // Postgres, not Supabase/PostgREST-exposure-specific, so it must see migration
        // layouts the Supabase-scoped `timeline` above never looks at. A single migration
        // glob (no separate schema pass) is enough: a real Supabase repo's
        // `supabase/schemas/*.sql` still naturally sorts after `supabase/migrations/*.sql`
        // ('m' < 's'), preserving the "declarative snapshot overrides migration history" fold
        // order — see `search_path_checker.rs`'s identical precedent.
        let general_timeline = build_timeline_from_globs(repo, &["**/*.sql"], &[]);
        for state in general_timeline.tables.values() {
            if let Some(v) = check_disabled_not_restored(state, &general_timeline.events_by_file) {
                violations.push(v);
            }
        }

        one_finding_per_table(violations)
    }
}

/// Keep one finding of [`RULE_RLS_ENABLED`] for each table: the most severe, and among equals the
/// one that says most. Policies that are ignored come before an explicit disable (that text names
/// the statement as well), and both before "never switched on". A table is known by its name inside
/// one Supabase project, because two projects in a repository can each have a table of that name.
fn one_finding_per_table(violations: Vec<ArchViolation>) -> Vec<ArchViolation> {
    fn rank(v: &ArchViolation) -> (usize, usize) {
        let severity = [SEVERITY_CRITICAL, SEVERITY_MEDIUM, SEVERITY_INFO];
        let says_most = ["You wrote access rules", "was explicitly disabled"];
        let place = |list: &[&str], hit: &dyn Fn(&str) -> bool| {
            list.iter().position(|x| hit(x)).unwrap_or(list.len())
        };
        (
            place(&severity, &|s| v.severity == s),
            place(&says_most, &|text| v.message.contains(text)),
        )
    }
    let mut out: Vec<ArchViolation> = Vec::new();
    for v in violations {
        let same_table = out.iter_mut().find(|o| {
            v.rule_id == RULE_RLS_ENABLED
                && o.rule_id == v.rule_id
                && v.object.is_some()
                && o.object == v.object
                && project_of(&o.file) == project_of(&v.file)
        });
        match same_table {
            Some(kept) if rank(&v) < rank(kept) => *kept = v,
            Some(_) => {}
            None => out.push(v),
        }
    }
    out
}

/// The Supabase project a `.sql` file belongs to, or `None` outside every project.
fn project_of(path: &str) -> Option<String> {
    ["supabase/migrations/", "supabase/schemas/"]
        .iter()
        .find_map(|marker| project_dir(path, marker))
}

/// The distinct Supabase project directories in the repo: each is the `…supabase/` directory of a
/// `migrations/*.sql` or `schemas/*.sql` file, so `supabase/` at the root and `apps/web/supabase/`
/// for a project in a subfolder are each returned once, in sorted order.
fn supabase_projects(files: &[(String, String)]) -> Vec<String> {
    let mut dirs = BTreeSet::new();
    for (path, _) in files {
        for marker in ["supabase/migrations/", "supabase/schemas/"] {
            if let Some(dir) = project_dir(path, marker) {
                dirs.insert(dir);
            }
        }
    }
    dirs.into_iter().collect()
}

/// The `…supabase/` directory of a `.sql` file under `marker` (`supabase/migrations/` or
/// `supabase/schemas/`), when `marker` sits at a path-component boundary; `None` otherwise.
fn project_dir(path: &str, marker: &str) -> Option<String> {
    if !path.ends_with(".sql") {
        return None;
    }
    let at = path.find(marker)?;
    if at != 0 && !path[..at].ends_with('/') {
        return None;
    }
    Some(format!("{}supabase/", &path[..at]))
}

/// Whether any Supabase settings file (`supabase/config.{toml,jsonc,json}`) exists anywhere in the
/// repo, at the root or in a subfolder.
fn any_supabase_config(files: &[(String, String)]) -> bool {
    files.iter().any(|(path, _)| {
        [
            "supabase/config.toml",
            "supabase/config.jsonc",
            "supabase/config.json",
        ]
        .iter()
        .any(|name| {
            path.strip_suffix(name)
                .is_some_and(|prefix| prefix.is_empty() || prefix.ends_with('/'))
        })
    })
}

/// The coverage row for settings that are there and could not be read: which schemas the API
/// exposes is then unknown, and the report says so instead of assuming the default list.
fn settings_not_read(settings: &Settings) -> Option<ArchViolation> {
    let unreadable = settings.unreadable.as_ref()?;
    Some(ArchViolation {
        grade: ViolationGrade::NotAssessed,
        rule_id: RULE_RLS_ENABLED.to_string(),
        file: unreadable.file.clone(),
        line: unreadable.line,
        object: None,
        severity: SEVERITY_INFO,
        message: format!(
            "Supabase settings could not be read: {}. Which schemas the API exposes is therefore not \
             known, so a table outside the `public` schema could not be judged as reachable or not.",
            unreadable.reason
        ),
    })
}

/// The buyer-friendly display name for a table: bare name in the (overwhelmingly common)
/// `public` schema, schema-qualified otherwise — matches the corpus rules' own framing
/// ("your `profiles` table") while staying unambiguous for non-default schemas.
fn display_name(schema: &str, table: &str) -> String {
    if schema == "public" {
        format!("`{table}`")
    } else {
        format!("`{schema}.{table}`")
    }
}

/// D4: when `(schema, table)`'s current RLS-disabled state traces to an explicit `ALTER
/// TABLE ... DISABLE ROW LEVEL SECURITY` at `est_file:est_line`, and that same migration file
/// LATER re-enables RLS on a DIFFERENT table, build the extra sentence naming both tables and
/// both locations — the "meant to turn it back on, turned it on for the wrong table" causal
/// story. Returns `""` when there is nothing to add: the table was never explicitly disabled
/// (its established-at line is a `CREATE TABLE` default, not a disable statement), it was
/// correctly re-enabled in the same file, or no re-enable was attempted at all anywhere in the
/// file — in every one of those cases the plain "never re-enabled" framing already stands and
/// must not be embellished with an unearned wrong-table claim.
fn wrong_table_narrative(
    events_by_file: &BTreeMap<String, Vec<ProtectionEvent>>,
    est_file: &str,
    est_line: usize,
    schema: &str,
    table: &str,
) -> String {
    let Some(hit) = find_wrong_table_reenable(
        events_by_file,
        est_file,
        est_line,
        ProtectionKind::Rls,
        None,
        schema,
        table,
    ) else {
        return String::new();
    };
    let this_name = display_name(schema, table);
    let other_name = display_name(&hit.wrong_schema, &hit.wrong_object);
    format!(
        " This migration disabled RLS on {this_name} at {est_file}:{est_line}, and the next RLS-enabling \
         statement in that same file — {est_file}:{} — turned RLS back on for {other_name} instead of \
         {this_name}. That reads like a wrong-table typo in the re-enable: {this_name} was never actually \
         re-protected.",
        hit.line
    )
}

/// C4-R1: whether `(state.schema, state.table)` is a PLATFORM-OWNED table — one Supabase
/// itself creates and manages the lifecycle of, that this repo never `CREATE TABLE`s and only
/// ever adds policies to (`storage.objects`, `auth.users`, ...). A platform-owned table's
/// baseline RLS posture is "enabled by the platform," not "disabled" — Postgres's own "RLS is
/// off until a CREATE TABLE's implicit default is overridden" reasoning only holds when the
/// repo is the one that issued that CREATE TABLE. See [`has_positive_disable_evidence`], which
/// is what actually gates severity; this is just the ownership test it builds on.
fn is_platform_owned(state: &TableState) -> bool {
    !state.repo_created && is_platform_managed_schema(&state.schema)
}

/// C4-R1 (BLOCKING regression fix): whether `state`'s current `!rls_enabled` reading is
/// POSITIVE evidence of an actual disable, as opposed to merely "nothing in this repo's
/// migration history ever turned it on" for a table this repo doesn't own the lifecycle of.
///
/// For every table OTHER than a platform-owned one, this is unconditionally `true` — i.e. no
/// behavior change from before this fix: a repo-created table that's never been enabled, or an
/// unknown-origin table in some ordinary (non-managed) schema, is read exactly as it always
/// was (see `RULE_RLS_ENABLED`'s own long-standing severity
/// rules, and the `policy_on_a_non_exposed_schema_table_does_not_crash_and_is_scoped_correctly`
/// test, which deliberately keeps `internal.audit_log` — a NON-managed, non-repo-created schema
/// — at full CRITICAL severity).
///
/// For a platform-owned table (see [`is_platform_owned`]), the bar is higher: ONLY an explicit
/// `ALTER TABLE ... DISABLE ROW LEVEL SECURITY` anywhere in the fold for this exact
/// `(schema, table)` counts. "We never saw an ENABLE statement" is not evidence of anything —
/// the platform may have already turned RLS on before this repo's first migration ever ran, and
/// this repo's migrations simply never needed to touch the toggle.
fn has_positive_disable_evidence(
    state: &TableState,
    events_by_file: &BTreeMap<String, Vec<ProtectionEvent>>,
) -> bool {
    if !is_platform_owned(state) {
        return true;
    }
    events_by_file.values().flatten().any(|ev| {
        ev.kind == ProtectionKind::Rls
            && ev.schema == state.schema
            && ev.object == state.table
            && !ev.enabled
    })
}

/// C4-R1: the capped, informational finding for a platform-owned table this repo adds
/// policies to but never `CREATE TABLE`s or explicitly disables — the SAFE counterpart to
/// `RULE_RLS_ENABLED`'s critical finding. Cites the first policy's own location
/// (never an empty path/line 0 — see `report_export::build_report_json`'s null-location
/// invariant, which this also satisfies directly rather than relying on as a backstop) so the
/// finding still points somewhere concrete even though nothing was "established" about RLS
/// itself in this repo's history.
fn platform_owned_info_finding(state: &TableState, name: &str) -> ArchViolation {
    let (file, line, policy_note) = match state.policies.first() {
        Some(p) => (
            p.established_at.file.clone(),
            p.established_at.line,
            format!(
                " (for example, the `{}` policy at {}:{})",
                p.name, p.established_at.file, p.established_at.line
            ),
        ),
        // Defensive fallback: in practice a platform-owned, non-repo-created table only ever
        // enters the timeline via a CREATE POLICY (see `TableState::repo_created`'s doc
        // comment), so `policies` is non-empty whenever this function is called. If that ever
        // stops being true, stay informational rather than ever shipping this as a security
        // finding with an invented location.
        None => (String::new(), 0, String::new()),
    };
    ArchViolation {
        grade: ViolationGrade::Defect,
        rule_id: RULE_RLS_ENABLED.to_string(),
        file,
        line,
        object: Some(format!("{}.{}", state.schema, state.table)),
        severity: SEVERITY_INFO,
        message: format!(
            "{name} has at least one access policy, but nothing in this repo's migration history ever \
             created this table or explicitly enabled or disabled Row Level Security on it — it looks like a \
             platform-managed table (an auth/storage-style system table Supabase itself creates), which already \
             ships with RLS enabled by default.{policy_note} This inspection cannot confirm the live RLS state for a \
             table it never saw created, so this is informational only: confirm RLS is still enabled for {name} \
             directly in the Supabase dashboard before treating this as settled. {HONESTY_CAVEAT}"
        ),
    }
}

fn check_table(
    state: &TableState,
    settings: &Settings,
    events_by_file: &BTreeMap<String, Vec<ProtectionEvent>>,
) -> Vec<ArchViolation> {
    let mut out = Vec::new();
    let name = display_name(&state.schema, &state.table);
    let (est_file, est_line) = state
        .rls_established_at
        .as_ref()
        .map(|l| (l.file.clone(), l.line))
        .unwrap_or_default();
    // Computed once — both `!rls_enabled` branches below (the exposed/critical finding and
    // the non-exposed/info one) and the policy-disabled finding further down all share the
    // exact same "is this table's current disabled state a wrong-table typo victim" fact.
    let narrative = if !state.rls_enabled {
        wrong_table_narrative(
            events_by_file,
            &est_file,
            est_line,
            &state.schema,
            &state.table,
        )
    } else {
        String::new()
    };
    // C4-R1: gate every "RLS disabled" conclusion below on POSITIVE evidence — see
    // `has_positive_disable_evidence`'s doc comment. `true` for everything except a
    // platform-owned table (a managed schema this repo never `CREATE TABLE`s) with no explicit
    // disable statement anywhere, so this changes nothing for the overwhelming majority of
    // tables this checker has always handled correctly.
    let evidence = has_positive_disable_evidence(state, events_by_file);

    if !state.rls_enabled && !evidence {
        // Platform-owned, no CREATE TABLE, no explicit disable, no ENABLE either — "disabled"
        // is not an earned conclusion here (see the module-level C4-R1 doc comments). Emit ONE
        // capped informational finding instead of the critical/info split below, citing a real
        // policy location rather than the empty `est_file`/`est_line` this table never actually
        // established anything at.
        out.push(platform_owned_info_finding(state, &name));
    } else if !state.rls_enabled {
        let exposed = settings.exposed_schemas.contains(&state.schema);
        if exposed {
            out.push(ArchViolation {
                grade: ViolationGrade::Defect,
                rule_id: RULE_RLS_ENABLED.to_string(),
                file: est_file.clone(),
                line: est_line,
                object: Some(format!("{}.{}", state.schema, state.table)),
                severity: SEVERITY_CRITICAL,
                message: format!(
                    "Your {name} table has no Row Level Security. Anyone holding your public API key — which \
                     ships in your frontend — can read and write every row. No evidence of RLS being enabled for \
                     {name} was found anywhere in the migration history (last relevant statement: \
                     {est_file}:{est_line}).{narrative} {HONESTY_CAVEAT}"
                ),
            });
        } else if let Some(unreadable) = &settings.unreadable {
            // The settings that would answer it did not parse: neither "exposed" nor "not
            // exposed" is known, so the fact is held for review with that said.
            out.push(ArchViolation {
                grade: ViolationGrade::Review,
                rule_id: RULE_RLS_ENABLED.to_string(),
                file: est_file.clone(),
                line: est_line,
                object: Some(format!("{}.{}", state.schema, state.table)),
                severity: SEVERITY_CRITICAL,
                message: format!(
                    "Your {name} table has no Row Level Security. Whether the API serves the `{}` schema could \
                     not be confirmed, because `{}` could not be read ({}). If it does, anyone holding your \
                     public API key may reach every row (last relevant statement: \
                     {est_file}:{est_line}).{narrative} {HONESTY_CAVEAT}",
                    state.schema, unreadable.file, unreadable.reason
                ),
            });
        } else {
            // Exposed-schema membership is a REACHABILITY precondition for
            // `SUPABASE-RLS-ENABLED-1`, not a severity modifier: PostgREST cannot serve a
            // schema absent from `[api].schemas`, so a no-RLS table there cannot be reached
            // with the shipped anon key and is not a live defect. We do NOT drop the
            // observation (over-tell) — we emit it as `info`, honestly bucketed as a
            // defense-in-depth suggestion rather than a critical/medium finding, so the
            // report shows it in the informational channel and never in do_now/do_next/plan.
            // NB: this exposure gate is scoped to MISSING-RLS only; NO-POLICY and
            // POLICY-DISABLED below signal broken INTENT independent of reachability and stay
            // ungated.
            out.push(ArchViolation {
                grade: ViolationGrade::Defect,
                rule_id: RULE_RLS_ENABLED.to_string(),
                file: est_file.clone(),
                line: est_line,
                object: Some(format!("{}.{}", state.schema, state.table)),
                severity: SEVERITY_INFO,
                message: format!(
                    "Defense-in-depth note: your {name} table has no Row Level Security, but the `{}` schema is \
                     not listed as API-exposed in {}, so this is not directly reachable through \
                     PostgREST today. Still worth enabling RLS in case the schema is exposed later (last relevant \
                     statement: {est_file}:{est_line}).{narrative} {HONESTY_CAVEAT}",
                    state.schema,
                    settings.file.as_deref().unwrap_or(CONFIG_TOML)
                ),
            });
        }
    }

    if state.rls_enabled && state.policies.is_empty() {
        out.push(ArchViolation {
            grade: ViolationGrade::Defect,
            rule_id: RULE_RLS_NO_POLICY.to_string(),
            file: est_file.clone(),
            line: est_line,
            object: Some(format!("{}.{}", state.schema, state.table)),
            severity: SEVERITY_MEDIUM,
            message: format!(
                "{name} is locked to everyone. Either a feature is broken, or your app is reading it with the \
                 master (service_role) key — which skips RLS entirely. RLS was enabled at {est_file}:{est_line} \
                 with zero CREATE POLICY statements found anywhere in the migration history. {HONESTY_CAVEAT}"
            ),
        });
    }

    if !state.policies.is_empty() && !state.rls_enabled && evidence {
        // `evidence` guards this too: when it's `false` (platform-owned, no positive proof of
        // a disable), `platform_owned_info_finding` above already emitted the single
        // informational finding for this table — this critical branch must not ALSO fire for
        // the same underlying fact.
        let policy_locs: Vec<String> = state
            .policies
            .iter()
            .map(|p| {
                format!(
                    "`{}` at {}:{}",
                    p.name, p.established_at.file, p.established_at.line
                )
            })
            .collect();
        out.push(ArchViolation {
            grade: ViolationGrade::Defect,
            rule_id: RULE_RLS_ENABLED.to_string(),
            file: est_file.clone(),
            line: est_line,
            object: Some(format!("{}.{}", state.schema, state.table)),
            severity: SEVERITY_CRITICAL,
            message: format!(
                "You wrote access rules for {name}, but they are switched off. The table looks protected in your \
                 code and is fully open in production. Policies found: {}. RLS state last established at \
                 {est_file}:{est_line} (disabled).{narrative} {HONESTY_CAVEAT}",
                policy_locs.join(", ")
            ),
        });
    }

    out
}

/// `RULE_RLS_ENABLED`: mint a security-tier finding, independent of
/// exposed-schema scoping and independent of any other rule that happens to
/// touch the same lines, when a table's replayed end-state is RLS-disabled AND that disabled
/// state traces to an EXPLICIT `ALTER TABLE ... DISABLE ROW LEVEL SECURITY` statement (not
/// merely a table that was never touched by RLS at all — `RULE_RLS_ENABLED` already covers
/// that plain case, gated by exposure).
///
/// Two sub-shapes both count, and both mint the SAME rule at the SAME severity:
/// - **(a) never restored**: the disable statement was never followed by a matching re-enable
///   anywhere the D4 same-file search (`find_wrong_table_reenable`) or the timeline replay's
///   own cross-file fold could find one.
/// - **(b) wrong-table re-enable**: the migration's own subsequent re-enable statement in the
///   SAME file targeted a DIFFERENT object — the classic copy-paste typo — so this table was
///   never actually re-protected even though an `ENABLE ROW LEVEL SECURITY` statement exists
///   right there in the diff.
///
/// Severity is always `SEVERITY_CRITICAL` — a security conclusion this deterministic must
/// never be downgraded by PostgREST-exposure scoping (unlike `RULE_RLS_ENABLED`) and must
/// never inherit a co-located rule's severity (a schema-hygiene or architecture rule matching
/// the same disable/enable lines does not change what THIS rule concludes). This is also what
/// lets a later cross-tier merge treat this rule as primary over an unrelated same-line hit
/// without the merge itself having to reason about severity provenance.
fn check_disabled_not_restored(
    state: &TableState,
    events_by_file: &BTreeMap<String, Vec<ProtectionEvent>>,
) -> Option<ArchViolation> {
    if state.rls_enabled {
        return None; // Currently protected (possibly re-enabled in a later migration) — clean.
    }
    let loc = state.rls_established_at.as_ref()?;

    // Precondition: the CURRENT disabled state must trace to an explicit DISABLE statement at
    // exactly this file:line, not a `CREATE TABLE` default (a table simply never touched by
    // RLS is `RULE_RLS_ENABLED`'s plain case, not this rule's concern).
    let was_explicit_disable = events_by_file.get(&loc.file).is_some_and(|events| {
        events.iter().any(|ev| {
            ev.kind == ProtectionKind::Rls
                && ev.schema == state.schema
                && ev.object == state.table
                && !ev.enabled
                && ev.line == loc.line
        })
    });
    if !was_explicit_disable {
        return None;
    }

    let name = display_name(&state.schema, &state.table);
    let hit = find_wrong_table_reenable(
        events_by_file,
        &loc.file,
        loc.line,
        ProtectionKind::Rls,
        None,
        &state.schema,
        &state.table,
    );

    let message = match &hit {
        Some(wrong) => {
            let wrong_name = display_name(&wrong.wrong_schema, &wrong.wrong_object);
            format!(
                "Row Level Security was explicitly disabled on {name} at {}:{}, and the next RLS-enabling \
                 statement in that same migration file — {}:{} — turned protection back on for {wrong_name} \
                 instead of {name}. That is a wrong-table copy-paste in the re-enable statement: {name} was \
                 never actually re-protected. {HONESTY_CAVEAT}",
                loc.file, loc.line, loc.file, wrong.line
            )
        }
        None => format!(
            "Row Level Security was explicitly disabled on {name} at {}:{} and never re-enabled anywhere in \
             the migration history. A disable that is never restored is a stronger signal than a table that \
             simply never had RLS in the first place — something intentionally turned protection off (a \
             backfill, a hotfix, a debugging session) and the matching re-enable was never written. \
             {HONESTY_CAVEAT}",
            loc.file, loc.line
        ),
    };

    Some(ArchViolation {
        grade: ViolationGrade::Defect,
        rule_id: RULE_RLS_ENABLED.to_string(),
        file: loc.file.clone(),
        line: loc.line,
        object: Some(format!("{}.{}", state.schema, state.table)),
        severity: SEVERITY_CRITICAL,
        message,
    })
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

    /// One table is one problem: the three checks behind the rule can all be true for a table, and
    /// the report then has one row, the one that names the policies and the statement.
    #[test]
    fn a_table_with_policies_that_was_switched_off_gives_one_finding() {
        let f = files(vec![(
            "supabase/migrations/20240101000000_init.sql",
            "create table public.notes (id uuid primary key);\n\
             alter table public.notes enable row level security;\n\
             create policy own on public.notes for select using (true);\n\
             alter table public.notes disable row level security;\n",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_CRITICAL);
        assert_eq!(vs[0].line, 4);
        assert!(
            vs[0].message.contains("You wrote access rules"),
            "{}",
            vs[0].message
        );
    }

    /// Two Supabase projects in one repository can each have a table of the same name.
    #[test]
    fn tables_of_one_name_in_two_projects_stay_two_findings() {
        let sql = "create table public.notes (id uuid primary key);\n\
                   alter table public.notes disable row level security;\n";
        let f = files(vec![
            ("apps/a/supabase/migrations/1_init.sql", sql),
            ("apps/b/supabase/migrations/1_init.sql", sql),
        ]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert_eq!(vs.len(), 2, "{vs:#?}");
    }

    #[test]
    fn exposed_table_with_no_rls_fires_critical_enabled_finding() {
        let f = files(vec![(
            "supabase/migrations/20240101000000_init.sql",
            "create table public.profiles (id uuid primary key);",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].rule_id, RULE_RLS_ENABLED);
        assert_eq!(vs[0].severity, SEVERITY_CRITICAL);
        assert_eq!(vs[0].object.as_deref(), Some("public.profiles"));
        assert_eq!(vs[0].file, "supabase/migrations/20240101000000_init.sql");
        assert!(vs[0].message.contains("profiles"));
        assert!(vs[0].message.to_lowercase().contains("confirm against"));
    }

    #[test]
    fn table_with_rls_and_a_policy_is_clean() {
        let f = files(vec![(
            "supabase/migrations/20240101000000_init.sql",
            "create table public.profiles (id uuid primary key);\n\
             alter table public.profiles enable row level security;\n\
             create policy p1 on public.profiles for select using (true);",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert!(vs.is_empty(), "{vs:#?}");
    }

    #[test]
    fn non_exposed_schema_emits_info_not_a_defect() {
        // A no-RLS table in a schema NOT listed in `[api].schemas` is unreachable via
        // PostgREST, so it is not a live defect. The observation is still emitted (over-tell)
        // — but as `info`, the informational channel, never as a critical/medium finding.
        let f = files(vec![
            ("supabase/config.toml", "[api]\nschemas = [\"public\"]\n"),
            (
                "supabase/migrations/20240101000000_init.sql",
                "create table internal.audit_log (id uuid primary key);",
            ),
        ]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].rule_id, RULE_RLS_ENABLED);
        assert_eq!(
            vs[0].severity, SEVERITY_INFO,
            "non-exposed schema is an informational suggestion, not a defect"
        );
        assert!(
            vs[0].message.contains("Defense-in-depth"),
            "the informational note text is preserved: {vs:#?}"
        );
    }

    #[test]
    fn config_toml_multi_schema_widens_exposure_scope() {
        let f = files(vec![
            (
                "supabase/config.toml",
                "[api]\nschemas = [\"public\", \"app\"]\n",
            ),
            (
                "supabase/migrations/20240101000000_init.sql",
                "create table app.orders (id uuid primary key);",
            ),
        ]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert_eq!(vs.len(), 1);
        assert_eq!(
            vs[0].severity, SEVERITY_CRITICAL,
            "app schema is exposed via config.toml"
        );
    }

    #[test]
    fn rls_enabled_zero_policies_fires_no_policy_medium() {
        let f = files(vec![(
            "supabase/migrations/20240101000000_init.sql",
            "create table public.invoices (id uuid primary key);\n\
             alter table public.invoices enable row level security;",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].rule_id, RULE_RLS_NO_POLICY);
        assert_eq!(vs[0].severity, SEVERITY_MEDIUM);
    }

    #[test]
    fn policy_without_rls_fires_policy_disabled_critical() {
        let f = files(vec![(
            "supabase/migrations/20240101000000_init.sql",
            "create table public.orders (id uuid primary key);\n\
             create policy p1 on public.orders for select using (true);",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        // The table has no Row Level Security and its policies are ignored: one problem, told with
        // the policies' names.
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].rule_id, RULE_RLS_ENABLED);
        assert_eq!(vs[0].severity, SEVERITY_CRITICAL);
        assert!(vs[0].message.contains("p1"));
    }

    #[test]
    fn declarative_schema_shortcut_overrides_migration_history() {
        let f = files(vec![
            (
                "supabase/migrations/20240101000000_init.sql",
                "create table public.profiles (id uuid primary key);",
            ),
            (
                "supabase/schemas/public.sql",
                "create table public.profiles (id uuid primary key);\n\
                 alter table public.profiles enable row level security;\n\
                 create policy p1 on public.profiles for select using (true);",
            ),
        ]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert!(
            vs.is_empty(),
            "declarative snapshot must be authoritative: {vs:#?}"
        );
    }

    #[test]
    fn no_supabase_files_yields_no_findings_zero_matching_files_never_a_false_clean() {
        let f = files(vec![("README.md", "hello")]);
        assert!(!crate::arch_checker::checker_applies(
            &SupabaseRlsChecker,
            &f
        ));
        // check() itself is also safe to call and returns nothing to fold over.
        assert!(SupabaseRlsChecker.check(&view(&f)).is_empty());
    }

    #[test]
    fn empty_migrations_dir_and_non_sql_junk_do_not_panic_or_find_anything() {
        let f = files(vec![
            ("supabase/migrations/README.md", "not sql"),
            ("supabase/migrations/.gitkeep", ""),
        ]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert!(vs.is_empty(), "{vs:#?}");
    }

    #[test]
    fn empty_migrations_files_slice_yields_no_findings() {
        let f: Vec<(String, String)> = Vec::new();
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert!(vs.is_empty());
    }

    #[test]
    fn rename_crossing_an_enable_then_disable_ends_disabled_under_new_name() {
        // enable RLS -> rename -> disable RLS (under the NEW name): the final state must be
        // DISABLED, attributed to the new table name, proving rename doesn't let a later
        // disable "miss" the table because the key changed.
        let f = files(vec![(
            "supabase/migrations/20240101000000_init.sql",
            "create table public.profiles (id uuid primary key);\n\
             alter table public.profiles enable row level security;\n\
             alter table public.profiles rename to accounts;\n\
             alter table public.accounts disable row level security;",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].rule_id, RULE_RLS_ENABLED);
        assert_eq!(vs[0].object.as_deref(), Some("public.accounts"));
        assert_eq!(vs[0].severity, SEVERITY_CRITICAL);
        assert!(
            vs[0].message.contains("explicitly disabled"),
            "{}",
            vs[0].message
        );
    }

    #[test]
    fn policy_on_a_non_exposed_schema_table_does_not_crash_and_is_scoped_correctly() {
        let f = files(vec![
            ("supabase/config.toml", "[api]\nschemas = [\"public\"]\n"),
            (
                "supabase/migrations/20240101000000_init.sql",
                "create table internal.audit_log (id uuid primary key);\n\
                 create policy p1 on internal.audit_log for select using (true);",
            ),
        ]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        // Policies that are ignored say that the protection was meant, so the finding is critical
        // although the API doesn't expose `internal`. The milder note about the schema gives way.
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_CRITICAL);
        assert!(vs[0].message.contains("p1"));
    }

    // ── D4: wrong-table re-enable narrative ─────────────────────────────────────────

    #[test]
    fn wrong_table_reenable_is_narrated_on_the_exposed_critical_finding() {
        // The canonical D4 bug: this migration disables RLS on `profiles` for a backfill,
        // and its own re-enable statement typos the table — turning RLS on for `accounts`
        // instead. `profiles` stays exposed, and the finding must say WHY.
        let f = files(vec![(
            "supabase/migrations/20240101000000_init.sql",
            "create table public.profiles (id uuid primary key);\n\
             alter table public.profiles enable row level security;\n\
             create table public.accounts (id uuid primary key);\n\
             alter table public.profiles disable row level security;\n\
             alter table public.accounts enable row level security;",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        let profiles = vs
            .iter()
            .find(|v| {
                v.rule_id == RULE_RLS_ENABLED && v.object.as_deref() == Some("public.profiles")
            })
            .expect("profiles must still be flagged — it was never actually re-enabled");
        assert_eq!(profiles.severity, SEVERITY_CRITICAL);
        assert!(
            profiles.message.contains("profiles") && profiles.message.contains("accounts"),
            "narrative must name both the exposed table and the wrong table it re-enabled instead: {}",
            profiles.message
        );
        assert!(
            profiles.message.to_lowercase().contains("wrong-table"),
            "narrative must explicitly call out the wrong-table typo: {}",
            profiles.message
        );
        // `accounts` itself is now correctly protected (just no policy yet — a separate,
        // already-covered finding) and must NOT carry any wrong-table claim about itself.
        let accounts_findings: Vec<_> = vs
            .iter()
            .filter(|v| v.object.as_deref() == Some("public.accounts"))
            .collect();
        for v in accounts_findings {
            assert!(!v.message.to_lowercase().contains("wrong-table"), "{v:#?}");
        }
    }

    #[test]
    fn correct_reenable_in_same_file_yields_no_finding_and_no_narrative() {
        // Disabled for a backfill, then correctly re-enabled on the SAME table in the same
        // file, policy still present — fully clean, nothing to flag at all.
        let f = files(vec![(
            "supabase/migrations/20240101000000_init.sql",
            "create table public.profiles (id uuid primary key);\n\
             alter table public.profiles enable row level security;\n\
             create policy p1 on public.profiles for select using (true);\n\
             alter table public.profiles disable row level security;\n\
             alter table public.profiles enable row level security;",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert!(
            vs.is_empty(),
            "correctly re-enabled with a policy in place must be fully clean: {vs:#?}"
        );
    }

    #[test]
    fn never_reenabled_anywhere_keeps_the_plain_narrative_with_no_wrong_table_claim() {
        let f = files(vec![(
            "supabase/migrations/20240101000000_init.sql",
            "create table public.profiles (id uuid primary key);\n\
             alter table public.profiles enable row level security;\n\
             alter table public.profiles disable row level security;",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_CRITICAL);
        assert_eq!(vs[0].object.as_deref(), Some("public.profiles"));
        // The table was protected once, so the row must not say that nothing was ever enabled.
        assert!(
            !vs[0].message.contains("No evidence of RLS being enabled"),
            "{}",
            vs[0].message
        );
        assert!(
            !vs[0].message.to_lowercase().contains("wrong-table"),
            "no re-enable was attempted anywhere: {}",
            vs[0].message
        );
    }

    #[test]
    fn a_table_never_touched_by_rls_is_not_mistaken_for_a_wrong_table_victim() {
        // The critical false-positive guard at the checker level: a migration creates two
        // tables and enables RLS on only one of them (ordinary, extremely common migration
        // shape) — the untouched table's finding must read as the plain "no RLS" case, never
        // as if some OTHER statement's enable was "meant for it."
        let f = files(vec![(
            "supabase/migrations/20240101000000_init.sql",
            "create table public.audit_log (id uuid primary key);\n\
             create table public.accounts (id uuid primary key);\n\
             alter table public.accounts enable row level security;\n\
             create policy p1 on public.accounts for select using (true);",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        let audit = vs
            .iter()
            .find(|v| v.object.as_deref() == Some("public.audit_log"))
            .expect("audit_log must still be flagged for missing RLS");
        assert!(
            !audit.message.to_lowercase().contains("wrong-table"),
            "a table that was never explicitly disabled must not borrow an unrelated enable: {}",
            audit.message
        );
    }

    #[test]
    fn wrong_table_reenable_is_narrated_on_the_policy_disabled_finding_too() {
        // Same wrong-table shape, but this time `profiles` also has a policy written for it —
        // the message about ignored policies tells it as well.
        let f = files(vec![(
            "supabase/migrations/20240101000000_init.sql",
            "create table public.profiles (id uuid primary key);\n\
             alter table public.profiles enable row level security;\n\
             create policy p1 on public.profiles for select using (true);\n\
             create table public.accounts (id uuid primary key);\n\
             alter table public.profiles disable row level security;\n\
             alter table public.accounts enable row level security;",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        let disabled = vs
            .iter()
            .find(|v| v.rule_id == RULE_RLS_ENABLED)
            .expect("policy-disabled finding must still fire");
        assert!(
            disabled.message.to_lowercase().contains("wrong-table")
                && disabled.message.contains("accounts"),
            "{}",
            disabled.message
        );
    }

    #[test]
    fn wrong_table_reenable_is_narrated_in_a_schema_the_api_does_not_expose_too() {
        let f = files(vec![
            ("supabase/config.toml", "[api]\nschemas = [\"public\"]\n"),
            (
                "supabase/migrations/20240101000000_init.sql",
                "create table internal.secrets (id uuid primary key);\n\
                 alter table internal.secrets enable row level security;\n\
                 create table internal.other (id uuid primary key);\n\
                 alter table internal.secrets disable row level security;\n\
                 alter table internal.other enable row level security;",
            ),
        ]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        let finding = vs
            .iter()
            .find(|v| v.object.as_deref() == Some("internal.secrets"))
            .expect("secrets must still be flagged");
        // Switched off explicitly and left off: critical in any schema (see
        // `an_explicit_disable_stays_critical_in_a_schema_the_api_does_not_expose`).
        assert_eq!(finding.severity, SEVERITY_CRITICAL);
        assert!(
            finding.message.to_lowercase().contains("wrong-table")
                && finding.message.contains("other"),
            "{}",
            finding.message
        );
    }

    // ── C3-2: an explicit disable that is never restored — deterministic, security-tier, independent of
    // exposure scoping and of any co-located rule's own severity ─────────────────────────────
    //
    // A migration that disables row-level protection and never restores it must mint a
    // top-severity SECURITY finding deterministically — it must never depend on the
    // non-deterministic AI-advisory tier, and must never inherit an unrelated (or merely
    // co-located) rule's severity.

    fn restored_findings(vs: &[ArchViolation]) -> Vec<&ArchViolation> {
        vs.iter()
            .filter(|v| v.rule_id == RULE_RLS_ENABLED)
            .collect()
    }

    #[test]
    fn positive_a_disabled_with_no_reenable_anywhere_fires_one_critical_finding() {
        let f = files(vec![(
            "supabase/migrations/20240101000000_init.sql",
            "create table public.profiles (id uuid primary key);\n\
             alter table public.profiles enable row level security;\n\
             alter table public.profiles disable row level security;",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        let restored = restored_findings(&vs);
        assert_eq!(restored.len(), 1, "{vs:#?}");
        assert_eq!(restored[0].severity, SEVERITY_CRITICAL);
        assert_eq!(restored[0].object.as_deref(), Some("public.profiles"));
        assert!(
            restored[0].message.contains("profiles"),
            "{}",
            restored[0].message
        );
        assert!(
            !restored[0].message.to_lowercase().contains("wrong-table"),
            "case (a) has no wrong-table claim to make: {}",
            restored[0].message
        );
    }

    #[test]
    fn positive_b_disabled_then_wrong_table_reenable_fires_one_critical_finding_naming_both() {
        let f = files(vec![(
            "supabase/migrations/20240101000000_init.sql",
            "create table public.profiles (id uuid primary key);\n\
             alter table public.profiles enable row level security;\n\
             create table public.accounts (id uuid primary key);\n\
             alter table public.profiles disable row level security;\n\
             alter table public.accounts enable row level security;",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        let restored = restored_findings(&vs);
        assert_eq!(restored.len(), 1, "{vs:#?}");
        assert_eq!(restored[0].severity, SEVERITY_CRITICAL);
        assert_eq!(
            restored[0].object.as_deref(),
            Some("public.profiles"),
            "the affected (still-unprotected) object is profiles, not the mismatched accounts"
        );
        assert!(
            restored[0].message.contains("profiles") && restored[0].message.contains("accounts"),
            "message must name both the affected object and the mismatched object: {}",
            restored[0].message
        );
        assert!(
            restored[0].message.to_lowercase().contains("wrong-table")
                || restored[0].message.to_lowercase().contains("copy-paste"),
            "message must explicitly call out the wrong-table/copy-paste mismatch: {}",
            restored[0].message
        );
    }

    #[test]
    fn safe_twin_disable_then_correct_same_object_reenable_fires_zero_findings() {
        let f = files(vec![(
            "supabase/migrations/20240101000000_init.sql",
            "create table public.profiles (id uuid primary key);\n\
             alter table public.profiles enable row level security;\n\
             alter table public.profiles disable row level security;\n\
             alter table public.profiles enable row level security;",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert!(
            restored_findings(&vs).is_empty(),
            "a disable correctly restored on the SAME object must mint nothing: {vs:#?}"
        );
    }

    #[test]
    fn an_explicit_disable_stays_critical_in_a_schema_the_api_does_not_expose() {
        // A table in `internal` that never had protection is only a note (see
        // `non_exposed_schema_emits_info_not_a_defect`). Switching protection off and leaving it
        // off is critical there too, and the milder note must not win.
        let f = files(vec![
            ("supabase/config.toml", "[api]\nschemas = [\"public\"]\n"),
            (
                "supabase/migrations/20240101000000_init.sql",
                "create table internal.secrets (id uuid primary key);\n\
                 alter table internal.secrets enable row level security;\n\
                 alter table internal.secrets disable row level security;",
            ),
        ]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        let restored = restored_findings(&vs);
        assert_eq!(restored.len(), 1, "{vs:#?}");
        assert_eq!(
            restored[0].severity, SEVERITY_CRITICAL,
            "the milder note about the schema must not win"
        );
        assert_eq!(restored[0].object.as_deref(), Some("internal.secrets"));
    }

    #[test]
    fn fires_outside_the_supabase_folder_convention_general_postgres_layout() {
        // The defect (explicit disable, never restored) is general Postgres, not a
        // Supabase/PostgREST-exposure concept — a hand-rolled `db/migrations/` layout with no
        // `supabase/` directory at all must still be inspected, mirroring
        // `SUPABASE-FUNC-SEARCH-PATH-1`'s own breadth widening.
        let f = files(vec![(
            "db/migrations/0001_init.sql",
            "create table public.widgets (id uuid primary key);\n\
             alter table public.widgets enable row level security;\n\
             alter table public.widgets disable row level security;",
        )]);
        assert!(
            crate::arch_checker::checker_applies(&SupabaseRlsChecker, &f),
            "a plain db/migrations/*.sql layout must arm the checker via the **/*.sql glob"
        );
        let vs = SupabaseRlsChecker.check(&view(&f));
        let restored = restored_findings(&vs);
        assert_eq!(restored.len(), 1, "{vs:#?}");
        assert_eq!(restored[0].severity, SEVERITY_CRITICAL);
        assert_eq!(restored[0].file, "db/migrations/0001_init.sql");
    }

    // ── C4-R1: platform-owned tables must never be read as "RLS disabled" on absence alone ──
    //
    // Regression: a repo that only ADDS POLICIES to a table it never `CREATE TABLE`s (the
    // normal shape for `storage.objects`/`auth.users`) was being read as "RLS disabled" purely
    // because no CREATE TABLE and no ENABLE statement existed anywhere in the repo — firing
    // `RULE_RLS_ENABLED` at CRITICAL with an EMPTY path and line 0 as the "established
    // at" evidence. A platform-managed table's baseline is "enabled by the platform," not
    // "disabled," absent POSITIVE evidence (an explicit DISABLE statement, or — for a table the
    // repo itself created — a CREATE TABLE with no subsequent ENABLE).

    fn any_above_informational(vs: &[ArchViolation]) -> bool {
        vs.iter().any(|v| v.severity != SEVERITY_INFO)
    }

    fn any_empty_location(vs: &[ArchViolation]) -> bool {
        vs.iter().any(|v| v.file.is_empty() && v.line == 0)
    }

    #[test]
    fn positive_repo_created_table_never_enabled_fires_at_full_severity_citing_create_table() {
        // POSITIVE case: the repo itself creates the table, adds a policy, and never enables
        // RLS at all — Postgres's own "off by default" IS positive evidence here because the
        // repo owns the table's entire lifecycle. Must fire at the normal (security) severity,
        // citing the CREATE TABLE location — completely unaffected by the platform-owned carve
        // out, which only applies when the repo never created the table.
        let f = files(vec![(
            "supabase/migrations/20240101000000_init.sql",
            "create table public.orders (id uuid primary key);\n\
             create policy p1 on public.orders for select using (true);",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        let disabled = vs
            .iter()
            .find(|v| v.rule_id == RULE_RLS_ENABLED)
            .expect("a repo-created table with a policy and no enable must still fire critical");
        assert_eq!(disabled.severity, SEVERITY_CRITICAL);
        assert_eq!(disabled.file, "supabase/migrations/20240101000000_init.sql");
        assert_eq!(disabled.line, 1, "must cite the CREATE TABLE location");
        assert!(!any_empty_location(&vs), "{vs:#?}");
    }

    #[test]
    fn safe_twin_platform_managed_table_only_gets_policies_never_fires_above_informational() {
        // SAFE TWIN: the repo never creates `storage.objects` (a Supabase-managed table) — it
        // only adds a policy to it, exactly the real-world shape for Supabase Storage access
        // rules. No CREATE TABLE, no ALTER TABLE ... {ENABLE|DISABLE} ROW LEVEL SECURITY
        // anywhere. This must NOT read as "RLS disabled": nothing above `info`, and no finding
        // with an empty path AND line 0 (the exact C4-R1 regression shape).
        let f = files(vec![(
            "supabase/migrations/20240101000000_storage_policy.sql",
            "create policy \"avatar access\" on storage.objects for select using (bucket_id = 'avatars');",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert!(
            !any_above_informational(&vs),
            "a platform-managed table with only policies must never fire above informational: {vs:#?}"
        );
        assert!(
            !any_empty_location(&vs),
            "no finding may ship with an empty path AND line 0: {vs:#?}"
        );
        // Still over-tells (never silently drops the observation) — exactly one informational
        // finding, citing the policy's own location.
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_INFO);
        assert_eq!(
            vs[0].file,
            "supabase/migrations/20240101000000_storage_policy.sql"
        );
        assert_eq!(
            vs[0].line, 1,
            "must cite the policy's own location, not an empty/0 one"
        );
        assert!(vs[0].message.to_lowercase().contains("dashboard"));
    }

    #[test]
    fn safe_twin_platform_managed_table_created_enabled_then_policies_added_is_silent() {
        // SAFE TWIN: a repo that (unusually, but validly) DOES create the managed-schema table
        // itself, enables RLS, and adds policies — fully clean, same as any ordinary table.
        let f = files(vec![(
            "supabase/migrations/20240101000000_init.sql",
            "create table auth.my_custom_table (id uuid primary key);\n\
             alter table auth.my_custom_table enable row level security;\n\
             create policy p1 on auth.my_custom_table for select using (true);",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert!(vs.is_empty(), "{vs:#?}");
    }

    /// PR 1123 round 5: the platform-managed table's message becomes the row's detail word for
    /// word, and the workbook, CSV and JSON print it to the client. It names the work an
    /// inspection, never a scan.
    #[test]
    fn the_platform_managed_table_message_says_this_inspection_cannot_confirm() {
        let f = files(vec![(
            "supabase/migrations/20240101000000_storage_policy.sql",
            "create policy \"avatar access\" on storage.objects for select using (bucket_id = 'avatars');",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        let info = vs
            .iter()
            .find(|v| v.rule_id == RULE_RLS_ENABLED)
            .expect("the platform-managed table gets its informational finding");
        assert!(
            info.message.contains(
                " This inspection cannot confirm the live RLS state for a table it never saw created, \
                 so this is informational only: "
            ),
            "{}",
            info.message
        );
        assert!(
            !info.message.to_lowercase().contains("scan"),
            "{}",
            info.message
        );
    }

    #[test]
    fn platform_owned_table_with_an_explicit_disable_still_fires_critical() {
        // Positive evidence via an EXPLICIT disable statement still counts even for a
        // platform-owned table the repo never created: the repo took a deliberate, visible
        // action here, so "no finding" would be the wrong call. Must still cite a real
        // location (the disable statement itself), never an empty one.
        let f = files(vec![(
            "supabase/migrations/20240101000000_storage.sql",
            "create policy p1 on storage.objects for select using (true);\n\
             alter table storage.objects disable row level security;",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        let disabled = vs
            .iter()
            .find(|v| v.rule_id == RULE_RLS_ENABLED)
            .expect("an explicit disable on a platform table is positive evidence — must fire");
        assert_eq!(disabled.severity, SEVERITY_CRITICAL);
        assert!(!disabled.file.is_empty());
    }

    #[test]
    fn non_platform_schema_table_the_repo_never_created_is_unaffected_by_the_carve_out() {
        // The platform-owned carve-out is scoped to Supabase's OWN managed schemas — an
        // ordinary app schema (`internal`, `app`, ...) the repo didn't create a table in is NOT
        // "platform-owned," so it keeps its pre-existing (correctly alarming) behavior: a
        // policy on a table nobody ever saw created or enabled is still exactly as suspicious
        // as before this fix. Regression guard against over-widening the carve-out.
        let f = files(vec![(
            "supabase/migrations/20240101000000_init.sql",
            "create policy p1 on internal.mystery_table for select using (true);",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        let disabled = vs
            .iter()
            .find(|v| v.rule_id == RULE_RLS_ENABLED)
            .expect("a non-platform-schema table must keep its existing critical behavior");
        assert_eq!(disabled.severity, SEVERITY_CRITICAL);
    }

    // ── #1638: the settings live in config.toml, config.jsonc or config.json ─────────────────

    /// The same three settings in each format the Supabase command line reads.
    fn settings_files(schemas: &[&str]) -> [(&'static str, String); 3] {
        let list = schemas
            .iter()
            .map(|s| format!("\"{s}\""))
            .collect::<Vec<_>>()
            .join(", ");
        [
            (
                "supabase/config.toml",
                format!("[api]\nschemas = [{list}]\n"),
            ),
            (
                "supabase/config.jsonc",
                format!("{{\n  // served\n  \"api\": {{ \"schemas\": [{list},], }},\n}}\n"),
            ),
            (
                "supabase/config.json",
                format!("{{\"api\": {{\"schemas\": [{list}]}}}}"),
            ),
        ]
    }

    #[test]
    fn the_same_settings_give_the_same_findings_in_every_format() {
        // The SQL of every settings test above, with the schemas it lists. Whether the API serves
        // the schema decides the first two; ignored policies and an explicit disable are critical
        // in any schema.
        for (schemas, sql, critical) in [
            (
                vec!["public"],
                "create table internal.audit_log (id uuid primary key);",
                false,
            ),
            (
                vec!["public", "app"],
                "create table app.widgets (id uuid primary key);",
                true,
            ),
            (
                vec!["public"],
                "create policy p1 on internal.audit_log for select using (true);",
                true,
            ),
            (
                vec!["public"],
                "alter table internal.a disable row level security;\n\
                 alter table internal.b enable row level security;",
                true,
            ),
        ] {
            let mut answers = Vec::new();
            for (path, text) in settings_files(&schemas) {
                let f = files(vec![
                    (path, text.as_str()),
                    ("supabase/migrations/20240101000000_init.sql", sql),
                ]);
                let vs = SupabaseRlsChecker.check(&view(&f));
                assert_eq!(
                    vs.iter()
                        .any(|v| v.rule_id == RULE_RLS_ENABLED && v.severity == SEVERITY_CRITICAL),
                    critical,
                    "{path}: {vs:#?}"
                );
                answers.push(
                    vs.into_iter()
                        .map(|mut v| {
                            v.message = v.message.replace(path, "SETTINGS");
                            v
                        })
                        .collect::<Vec<_>>(),
                );
            }
            assert_eq!(
                answers[0], answers[1],
                "config.jsonc reads like config.toml"
            );
            assert_eq!(answers[0], answers[2], "config.json reads like config.toml");
        }
    }

    #[test]
    fn a_json_settings_file_alone_makes_the_checker_apply() {
        for (path, _) in settings_files(&["public"]) {
            let f = files(vec![(path, "")]);
            assert!(
                crate::arch_checker::checker_applies(&SupabaseRlsChecker, &f),
                "{path}"
            );
        }
    }

    #[test]
    fn settings_that_cannot_be_read_are_said_and_nothing_is_reported_as_fine() {
        for (path, broken) in [
            ("supabase/config.toml", "not valid [[[ toml"),
            ("supabase/config.jsonc", "{ \"api\": "),
            ("supabase/config.json", "{ \"api\": "),
        ] {
            let f = files(vec![
                (path, broken),
                (
                    "supabase/migrations/20240101000000_init.sql",
                    "create table app.widgets (id uuid primary key);\n\
                     create table public.profiles (id uuid primary key);",
                ),
            ]);
            let vs = SupabaseRlsChecker.check(&view(&f));
            let said: Vec<_> = vs
                .iter()
                .filter(|v| v.grade == ViolationGrade::NotAssessed)
                .collect();
            assert_eq!(said.len(), 1, "{vs:#?}");
            assert_eq!(said[0].file, path);
            assert!(
                said[0]
                    .message
                    .starts_with("Supabase settings could not be read: "),
                "{}",
                said[0].message
            );
            // `public` is served by default, so its table stays an asserted defect.
            assert!(vs
                .iter()
                .any(|v| v.object.as_deref() == Some("public.profiles")
                    && v.grade == ViolationGrade::Defect
                    && v.severity == SEVERITY_CRITICAL));
            // For the other schema the answer is not known: held, never "not reachable".
            let app = vs
                .iter()
                .find(|v| v.object.as_deref() == Some("app.widgets"))
                .expect("the table is still mentioned");
            assert_eq!(app.grade, ViolationGrade::Review);
            assert!(
                app.message.contains("could not be confirmed"),
                "{}",
                app.message
            );
            assert!(!app.message.contains("not listed as API-exposed"));
        }
    }

    #[test]
    fn a_supabase_project_in_a_subfolder_is_read_with_its_own_settings() {
        // The project is under `apps/web/`, with its own config and migrations. The settings
        // nearest the migrations expose `app`, so the no-RLS `app.widgets` table is a live defect.
        let f = files(vec![
            (
                "apps/web/supabase/config.jsonc",
                "{\"api\": {\"schemas\": [\"public\", \"app\"]}}",
            ),
            (
                "apps/web/supabase/migrations/20240101000000_init.sql",
                "create table app.widgets (id uuid primary key);",
            ),
        ]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        let hit = vs
            .iter()
            .find(|v| v.object.as_deref() == Some("app.widgets"))
            .unwrap_or_else(|| panic!("the subfolder table is judged: {vs:#?}"));
        assert_eq!(hit.grade, ViolationGrade::Defect);
        assert_eq!(hit.severity, SEVERITY_CRITICAL);
        assert_eq!(hit.rule_id, RULE_RLS_ENABLED);
    }

    #[test]
    fn migrations_whose_settings_are_not_nearest_are_named_not_checked() {
        // Root migrations, but the only settings file sits in a subfolder project. The root
        // project's schemas are then not known: a coverage row says so, and its non-`public`
        // table is held, never assumed unreachable.
        let f = files(vec![
            (
                "supabase/migrations/20240101000000_init.sql",
                "create table app.widgets (id uuid primary key);",
            ),
            (
                "apps/web/supabase/config.jsonc",
                "{\"api\": {\"schemas\": [\"public\", \"app\"]}}",
            ),
            (
                "apps/web/supabase/migrations/20240101000000_init.sql",
                "create table public.profiles (id uuid primary key);",
            ),
        ]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        let coverage = vs
            .iter()
            .find(|v| {
                v.grade == ViolationGrade::NotAssessed && v.file.starts_with("supabase/config")
            })
            .unwrap_or_else(|| panic!("a coverage row for the root project: {vs:#?}"));
        assert!(
            coverage.message.contains("next to the migrations"),
            "{}",
            coverage.message
        );
        let app = vs
            .iter()
            .find(|v| v.object.as_deref() == Some("app.widgets"))
            .expect("the root table is mentioned");
        assert_eq!(app.grade, ViolationGrade::Review);
        // The subfolder project is read with its own settings: `public.profiles` is a live defect.
        assert!(vs
            .iter()
            .any(|v| v.object.as_deref() == Some("public.profiles")
                && v.grade == ViolationGrade::Defect
                && v.severity == SEVERITY_CRITICAL));
    }

    #[test]
    fn a_json_settings_file_wins_over_the_toml_file() {
        let f = files(vec![
            ("supabase/config.toml", "[api]\nschemas = [\"public\"]\n"),
            (
                "supabase/config.jsonc",
                "{\"api\": {\"schemas\": [\"public\", \"app\"]}}",
            ),
            (
                "supabase/migrations/20240101000000_init.sql",
                "create table app.widgets (id uuid primary key);",
            ),
        ]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_CRITICAL, "{vs:#?}");
    }
}
