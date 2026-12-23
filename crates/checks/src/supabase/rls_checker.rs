//! `SupabaseRlsChecker`: the flagship checker (design memo §3) — replays the
//! `supabase/migrations/*.sql` (+ `supabase/schemas/*.sql`) timeline and answers the two table
//! rules over the FINAL state per table, scoped by the exposed schemas of the Supabase settings
//! file in force (`supabase/config.toml`, `config.jsonc` or `config.json`).
//!
//! A table is a defect only when the files show that people outside can reach it. When something
//! can't be told from the files (who has rights, which schemas the API serves, what a block does),
//! the table goes to a reviewer with that said, as the text of the rules asks.

use std::collections::{BTreeMap, BTreeSet};

use super::caller_check::held;
use super::config::{read_settings_in, Settings, Unreadable};
use super::drizzle;
use super::function_access::{has_data_api, side_reason};
use super::replay_files::{by_series, describes_the_database, run_order};
use super::rls_replay::switched_off_at;
use super::role_members::other_ways;
use super::table_rights::Outside;
use super::timeline::{
    find_wrong_table_reenable, is_platform_managed_schema, replay, Location, PolicyRecord,
    ProtectionEvent, ProtectionKind, TableState, Timeline,
};
use crate::arch_checker::{
    ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_CRITICAL, SEVERITY_HIGH,
    SEVERITY_INFO, SEVERITY_MEDIUM,
};

/// A table whose Row Level Security is off at the end of the migrations: never switched on, with
/// policies that are therefore ignored, or switched off explicitly and not on again (the last one
/// in any PostgreSQL project with an API on top).
pub const RULE_RLS_ENABLED: &str = "SUPABASE-RLS-ENABLED-1";
pub const RULE_RLS_NO_POLICY: &str = "SUPABASE-RLS-NO-POLICY-1";

const RULE_IDS: &[&str] = &[RULE_RLS_ENABLED, RULE_RLS_NO_POLICY];

/// SQL discovery is `**/*.sql`, NOT scoped to `supabase/`: a hand-rolled `db/migrations/*.sql`
/// layout can disable Row Level Security mid-migration and never turn it back on too. The settings
/// file says which schemas the API serves.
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

type File = (String, String);
type Name = (String, String);

impl ArchChecker for SupabaseRlsChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        INTEREST_GLOBS
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        let mut all: Vec<&File> = repo
            .files
            .iter()
            .filter(|(path, _)| path.ends_with(".sql"))
            .collect();
        let runs = all.iter().filter(|(path, _)| describes_the_database(path));
        let mut sql: Vec<&File> = runs.copied().collect();
        sql.sort_by(|a, b| run_order(&a.0, &b.0));
        all.sort_by(|a, b| a.0.cmp(&b.0));
        let mut violations = judge(repo, &sql, false);

        // The files that production does not run, and the numbered migrations in the order of their
        // names, can leave a table open that the replay above finds protected. The text calls that
        // correct, and a reviewer sees it all the same.
        let key = |v: &ArchViolation| (v.rule_id.clone(), v.object.clone(), project_of(&v.file));
        for mut v in judge(repo, &all, true) {
            // One row for a table under a rule: the more severe one.
            let known = violations.iter().position(|k| key(k) == key(&v));
            let milder = |i: usize| weight(violations[i].severity) < weight(v.severity);
            if v.grade == ViolationGrade::NotAssessed || known.is_some_and(|i| !milder(i)) {
                continue;
            }
            let why = side_reason(repo.files, &v.file, v.line);
            v.grade = ViolationGrade::Review;
            v.message = format!("{} {}", held(&why), v.message);
            match known {
                Some(i) => violations[i] = v,
                None => violations.push(v),
            }
        }
        violations
    }
}

/// How severe a row is, for the choice between two rows of one table. A name that is not known
/// counts as the most severe, so that no row goes because of it.
fn weight(severity: &str) -> u8 {
    match severity {
        SEVERITY_INFO => 0,
        "low" => 1,
        SEVERITY_MEDIUM => 2,
        SEVERITY_HIGH => 3,
        _ => 4,
    }
}

/// The findings of both rules for these files, in the order in which they ran. `undo`: with the
/// halves of them that only undo a migration.
fn judge(repo: &RepoView<'_>, sql: &[&File], undo: bool) -> Vec<ArchViolation> {
    let mut violations = Vec::new();
    let outside: Vec<&File> = sql
        .iter()
        .filter(|f| project_of(&f.0).is_none())
        .copied()
        .collect();
    let enabled = protected(&replay(&outside, undo));

    // The exposure-scoped rules read the settings NEAREST each Supabase project's migrations,
    // so a project in a subfolder (`apps/web/supabase/`) is read with its own config, not the
    // one at the repo root. Where a project's migrations have no settings file beside them
    // while one exists elsewhere in the repo, the schemas it exposes are not known: that is
    // named under coverage ("Not checked"), never assumed.
    let config_exists = any_supabase_config(repo.files);
    let mut protected_in_a_project = BTreeSet::new();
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
        // The declarative files come last: a table they hold is as they say, whatever the
        // migrations did before.
        let in_folder = |folder: &str| {
            let folder = format!("{dir}{folder}/");
            sql.iter()
                .filter(move |(path, _)| {
                    path.strip_prefix(folder.as_str())
                        .is_some_and(|name| !name.contains('/'))
                })
                .copied()
                .collect::<Vec<_>>()
        };
        let mut files = in_folder("migrations");
        files.extend(in_folder("schemas"));
        let mut timeline = replay(&files, undo);
        timeline.replay.rights.other_ways = other_ways(&files, &outside);
        let orm = drizzle::tables_with_rls(repo.files, dir.trim_end_matches("supabase/"));
        violations.extend(settings_not_read(&settings));
        for state in timeline.tables.values() {
            violations.extend(check_table(state, &settings, &timeline, &orm, &enabled));
            violations.extend(check_no_policy(state, &settings, &timeline));
        }
        protected_in_a_project.extend(protected(&timeline));
    }

    // A disable is a fault in any PostgreSQL project whose tables people reach through an API,
    // so every `.sql` file counts here, and only what a file outside the Supabase projects
    // switched off: the others are judged above.
    let data_api = has_data_api(repo.files);
    let mut disabled = Vec::new();
    for files in by_series(sql) {
        let mut whole = replay(&files, undo);
        whole.replay.rights.other_ways = other_ways(&files, &[]);
        for state in whole.tables.values() {
            let name = (state.schema.clone(), state.table.clone());
            let again = protected_in_a_project.contains(&name);
            disabled.extend(check_disabled_not_restored(state, &whole, data_api, again));
        }
    }
    for found in disabled {
        let object = found.object.clone();
        // One row for a table under the rule: the more severe one, and of two equal ones the row
        // of the project.
        let is_known = |v: &ArchViolation| v.rule_id == found.rule_id && v.object == object;
        if violations
            .iter()
            .any(|v| is_known(v) && weight(v.severity) >= weight(found.severity))
        {
            continue;
        }
        violations.retain(|v| !is_known(v));
        violations.push(found);
    }
    violations
}

fn protected(timeline: &Timeline) -> BTreeSet<Name> {
    let on = timeline.tables.iter().filter(|(_, t)| t.rls_enabled);
    on.map(|(name, _)| name.clone()).collect()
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

/// A table that Supabase itself creates and manages (`storage.objects`, `auth.users`, ...), to
/// which this repo at most adds policies. It has Row Level Security on from the start, so "nothing
/// here switches it on" says nothing about it.
fn is_platform_owned(state: &TableState) -> bool {
    !state.repo_created && is_platform_managed_schema(&state.schema)
}

fn object_of(state: &TableState) -> String {
    format!("{}.{}", state.schema, state.table)
}

/// Whether the API serves a table's schema.
enum Served {
    Yes,
    No,
    /// Not shown by the files, and why.
    Unknown(String),
}

fn served(state: &TableState, settings: &Settings, switched_off: bool) -> Served {
    if settings.api_off {
        return Served::No;
    }
    if settings.exposed_schemas.contains(&state.schema) {
        return Served::Yes;
    }
    if let Some(unreadable) = &settings.unreadable {
        return Served::Unknown(format!(
            "Whether the API serves the `{}` schema could not be confirmed, because `{}` could not be \
             read ({}).",
            state.schema, unreadable.file, unreadable.reason
        ));
    }
    // Without settings only `public` is known to be served. Rights for the API roles or policies on
    // a table elsewhere say that its schema may be served as well.
    let meant_for_outside = !state.policies.is_empty() || state.rights.given_by_a_statement();
    if settings.file.is_none() && (meant_for_outside || switched_off) {
        return Served::Unknown(format!(
            "No Supabase settings file shows whether the API serves the `{}` schema.",
            state.schema
        ));
    }
    Served::No
}

/// A table that is no fault for a reason that stands somewhere else in the files. It is held for a
/// reviewer: nothing that would be a fault without that reason is left out.
fn held_table(
    state: &TableState,
    rule: &str,
    severity: &'static str,
    at: &Location,
    why: &str,
) -> ArchViolation {
    let shown = display_name(&state.schema, &state.table);
    let fact = if rule == RULE_RLS_NO_POLICY {
        "has Row Level Security on and no policy in a plain statement of the migrations"
    } else {
        "has no Row Level Security that a plain statement of the migrations leaves on"
    };
    ArchViolation {
        grade: ViolationGrade::Review,
        rule_id: rule.to_string(),
        file: at.file.clone(),
        line: at.line,
        object: Some(object_of(state)),
        severity,
        message: format!("{shown} {fact}. {} {HONESTY_CAVEAT}", held(why)),
    }
}

/// A table that Supabase makes and this repo only adds policies to: a row of information. It is no
/// question for a reviewer, because the files can't answer it and the default is the safe one.
fn platform_table(state: &TableState, at: &Location) -> ArchViolation {
    let shown = display_name(&state.schema, &state.table);
    ArchViolation {
        grade: ViolationGrade::Defect,
        rule_id: RULE_RLS_ENABLED.to_string(),
        file: at.file.clone(),
        line: at.line,
        object: Some(object_of(state)),
        severity: SEVERITY_INFO,
        message: format!(
            "{shown} is a table that Supabase itself creates, with Row Level Security on from the \
             start. The migrations add policies to it and never switch Row Level Security off. This \
             inspection cannot confirm the live RLS state for a table that no file creates, so this \
             is for information only: check in the Supabase dashboard that it is still on. \
             {HONESTY_CAVEAT}"
        ),
    }
}

/// A table that a plain statement protects and a block may open again.
fn maybe_off(state: &TableState, by: &Location) -> ArchViolation {
    let shown = display_name(&state.schema, &state.table);
    ArchViolation {
        grade: ViolationGrade::Review,
        rule_id: RULE_RLS_ENABLED.to_string(),
        file: by.file.clone(),
        line: by.line,
        object: Some(object_of(state)),
        severity: SEVERITY_CRITICAL,
        message: format!(
            "The migrations switch Row Level Security on for {shown}, and the block at {}:{} may \
             switch it off again: under a condition, or for tables it picks at run time. Check \
             whether it reaches this table and whether a later statement repairs that. \
             {HONESTY_CAVEAT}",
            by.file, by.line
        ),
    }
}

/// Whether people outside may have rights on the table through a role that the files don't account
/// for. What `anon` and `authenticated` lost says nothing then.
fn has_another_way(state: &TableState, timeline: &Timeline) -> bool {
    timeline.replay.rights.other_ways || state.rights.held_by_another_role()
}

/// Why nobody outside reaches the table, whatever its Row Level Security says.
fn out_of_reach(state: &TableState, timeline: &Timeline) -> Option<&'static str> {
    if has_another_way(state, timeline) {
        None
    } else if timeline.replay.rights.is_closed(&state.schema) {
        Some("the migrations take the right to use its schema away from the API roles")
    } else if state.rights.outside() == Outside::Nothing {
        Some("the migrations leave the API roles no rights on it")
    } else {
        None
    }
}

const API_OFF: &str = "the Supabase settings switch the API off";
const NOT_SERVED: &str = "the API does not serve its schema";

/// `SUPABASE-RLS-ENABLED-1` for one table of a Supabase project.
fn check_table(
    state: &TableState,
    settings: &Settings,
    timeline: &Timeline,
    orm: &BTreeSet<String>,
    enabled: &BTreeSet<Name>,
) -> Option<ArchViolation> {
    let at = state.rls_established_at.as_ref();
    let place = at.unwrap_or(&state.created_at);
    let hold =
        |severity, why: &str| Some(held_table(state, RULE_RLS_ENABLED, severity, place, why));
    if state.rls_enabled {
        if let Some(by) = &state.rls_by {
            let why = format!("the block at {}:{} switches it on", by.file, by.line);
            return hold(SEVERITY_CRITICAL, &why);
        }
        return state.rls_maybe_off.as_ref().map(|by| maybe_off(state, by));
    }
    let switched_off = at.is_some_and(|at| switched_off_at(&timeline.events_by_file, state, at));
    if is_platform_owned(state) && !switched_off {
        return Some(platform_table(state, place));
    }
    let served = if is_platform_owned(state) {
        // Supabase's own services reach these tables, whatever the Data API serves.
        Served::Yes
    } else {
        served(state, settings, switched_off)
    };
    let narrative = wrong_table_narrative(
        &timeline.events_by_file,
        &place.file,
        place.line,
        &state.schema,
        &state.table,
    );
    if matches!(served, Served::No) {
        let mut row = if settings.api_off {
            held_table(state, RULE_RLS_ENABLED, SEVERITY_CRITICAL, place, API_OFF)
        } else if switched_off {
            held_table(
                state,
                RULE_RLS_ENABLED,
                SEVERITY_CRITICAL,
                place,
                NOT_SERVED,
            )
        } else {
            held_table(state, RULE_RLS_ENABLED, SEVERITY_INFO, place, NOT_SERVED)
        };
        row.message.push_str(&narrative);
        return Some(row);
    }
    // Whether Row Level Security is on can't be seen for a table that no file creates or switches.
    let severity = if state.repo_created || switched_off {
        SEVERITY_CRITICAL
    } else {
        SEVERITY_MEDIUM
    };
    if let Some(why) = out_of_reach(state, timeline) {
        return hold(severity, why);
    }
    let outside = state.rights.outside();
    let another_way = has_another_way(state, timeline);
    let name = (state.schema.clone(), state.table.clone());
    // A migration that switches it off runs after the ORM's schema.
    let in_orm = state.schema == "public" && orm.contains(&state.table);
    if in_orm && !switched_off && state.rls_unsure.is_none() {
        return hold(severity, "the Drizzle schema switches it on");
    }

    // What the files leave open. The first one is enough to ask instead of asserting.
    let doubt = if let Served::Unknown(why) = served {
        Some(why)
    } else if let Some(at) = &state.rls_unsure {
        Some(format!(
            "The statement at {}:{} switches it on, in a file that no migration tool is known to run, \
             so check that it ran.",
            at.file, at.line
        ))
    } else if !state.repo_created && !switched_off {
        Some(
            "No migration here creates the table. One made in the Supabase dashboard has Row Level \
             Security on from the start, so check the table itself."
                .to_string(),
        )
    } else if enabled.contains(&name) {
        Some(
            "A `.sql` file outside the migrations switches it on, so check that this file runs \
             against the production database."
                .to_string(),
        )
    } else if another_way || is_platform_owned(state) {
        None
    } else if outside == Outside::ReadOnly {
        Some(
            "The API roles can only read it here, which is correct when every row is public. Check \
             that it holds nothing private."
                .to_string(),
        )
    } else if outside == Outside::NotShown {
        Some(
            "The API roles get rights on a new table by default only in the schema `public`. This one \
             was made in another schema, and no migration here gives them any. Check the rights."
                .to_string(),
        )
    } else {
        None
    };

    let (file, line) = (&place.file, place.line);
    let shown = display_name(&state.schema, &state.table);
    let mut message = if !state.policies.is_empty() {
        let policies: Vec<String> = state
            .policies
            .iter()
            .map(|p| {
                format!(
                    "`{}` at {}:{}",
                    p.name, p.established_at.file, p.established_at.line
                )
            })
            .collect();
        let off = if switched_off {
            format!("explicitly disabled at {file}:{line}")
        } else {
            format!("last relevant statement: {file}:{line}")
        };
        format!(
            "You wrote access rules for {shown}, but they are switched off: PostgreSQL applies no \
             policy to a table while its Row Level Security is off ({off}). Policies found: {}.",
            policies.join(", ")
        )
    } else if switched_off {
        disabled_sentence(&shown, file, line)
    } else {
        format!(
            "Your {shown} table has no Row Level Security. No plain statement in the migration \
             history switches it on (last relevant statement: {file}:{line})."
        )
    };
    message.push_str(&narrative);
    message.push_str(&not_read(timeline));
    message.push(' ');
    match &doubt {
        Some(why) => message.push_str(why),
        None if another_way && outside != Outside::Change => message.push_str(
            "The files limit what `anon` and `authenticated` may do with it, but they also make, use or \
             give rights to another role, or give rights in a file beside the migrations. So they do \
             not show that people outside can't read or change every row.",
        ),
        None => message.push_str(
            "The API roles can reach the table, so anyone with your public API key, which ships in \
             your frontend, or anyone who signs in can read or change every row.",
        ),
    }
    message.push(' ');
    message.push_str(HONESTY_CAVEAT);
    Some(ArchViolation {
        grade: if doubt.is_some() {
            ViolationGrade::Review
        } else {
            ViolationGrade::Defect
        },
        rule_id: RULE_RLS_ENABLED.to_string(),
        file: file.clone(),
        line,
        object: Some(object_of(state)),
        severity,
        message,
    })
}

/// `SUPABASE-RLS-NO-POLICY-1`: Row Level Security on and no policy. That is a safe setup for a table
/// only the server uses, so it is a fault only when a migration gives `anon` or `authenticated`
/// rights on exactly this table. Otherwise nobody but a reviewer can tell how the app uses it.
fn check_no_policy(
    state: &TableState,
    settings: &Settings,
    timeline: &Timeline,
) -> Option<ArchViolation> {
    let by_block = |p: &PolicyRecord| state.policies_by_block.contains(&p.name);
    if !state.rls_enabled || !state.policies.iter().all(by_block) {
        return None;
    }
    let served = served(state, settings, false);
    let at = state
        .rls_established_at
        .as_ref()
        .unwrap_or(&state.created_at);
    let correct = if !state.policies.is_empty() {
        Some("a block of the migrations writes a policy for it")
    } else if is_platform_owned(state) {
        Some("Supabase itself makes this table and its services use it")
    } else if settings.api_off {
        Some(API_OFF)
    } else if matches!(served, Served::No) {
        Some(NOT_SERVED)
    } else {
        out_of_reach(state, timeline)
    };
    if let Some(why) = correct {
        let rule = RULE_RLS_NO_POLICY;
        return Some(held_table(state, rule, SEVERITY_MEDIUM, at, why));
    }
    let name = display_name(&state.schema, &state.table);
    let given = state
        .rights
        .given_by_name()
        .filter(|_| matches!(served, Served::Yes));
    let (grade, says) = match given {
        Some(given) => (
            ViolationGrade::Defect,
            format!(
                "The statement at {}:{} gives `anon` or `authenticated` rights on it, so the app is \
                 meant to use it as one of them, and PostgreSQL then refuses every row: reads come back \
                 empty without an error and writes fail.",
                given.file, given.line
            ),
        ),
        None => (
            ViolationGrade::Review,
            "This is correct when only the server uses it: with the secret key, through a direct \
             connection or in a SECURITY DEFINER function. Check whether the app reads or writes it as \
             `anon` or `authenticated`, because reads then come back empty without an error and writes \
             fail."
                .to_string(),
        ),
    };
    Some(ArchViolation {
        grade,
        rule_id: RULE_RLS_NO_POLICY.to_string(),
        file: at.file.clone(),
        line: at.line,
        object: Some(object_of(state)),
        severity: SEVERITY_MEDIUM,
        message: format!(
            "{name} has Row Level Security on (since {}:{}) and no policy in a plain statement of the \
             migration history.{} {says} {HONESTY_CAVEAT}",
            at.file,
            at.line,
            not_read(timeline)
        ),
    })
}

/// What a finding says about a block or an event trigger that may protect a table and counts for
/// nothing.
fn not_read(timeline: &Timeline) -> String {
    let Some(at) = &timeline.replay.not_read else {
        return String::new();
    };
    format!(
        " The block or event trigger at {}:{} may protect tables as well. It does not count here, \
         because the files do not show for which tables it runs.",
        at.file, at.line
    )
}

fn disabled_sentence(name: &str, file: &str, line: usize) -> String {
    format!(
        "Row Level Security was explicitly disabled on {name} at {file}:{line} and never re-enabled \
         anywhere in the migration history."
    )
}

/// `SUPABASE-RLS-ENABLED-1` for a table whose Row Level Security a file outside every Supabase
/// project switches off and nothing switches on again. Without a Supabase project that is a fault
/// only when people reach the table through an API on top of the database (`data_api`). `again`:
/// the migrations of a Supabase project leave it on.
fn check_disabled_not_restored(
    state: &TableState,
    timeline: &Timeline,
    data_api: bool,
    again: bool,
) -> Option<ArchViolation> {
    // A block may have switched it on again after the statement that switched it off.
    let switched = state.rls_by.as_ref().or(state.rls_unsure.as_ref());
    let off = |file: &String, ev: &ProtectionEvent| {
        let here = ev.schema == state.schema && ev.object == state.table;
        (here && ev.kind == ProtectionKind::Rls && !ev.enabled).then(|| Location {
            file: file.clone(),
            line: ev.line,
        })
    };
    let at = if switched.is_some() {
        let events = timeline.events_by_file.iter();
        let mut all = events.flat_map(|(f, evs)| evs.iter().filter_map(move |ev| off(f, ev)));
        all.next_back()?
    } else {
        let at = state.rls_established_at.as_ref()?;
        if state.rls_enabled || !switched_off_at(&timeline.events_by_file, state, at) {
            return None;
        }
        at.clone()
    };
    if project_of(&at.file).is_some() {
        return None;
    }
    let (file, line) = (&at.file, at.line);
    let outside = state.rights.outside();
    let correct = if state.rls_enabled {
        Some("a block switches it on again")
    } else {
        out_of_reach(state, timeline)
    };
    if let Some(why) = correct {
        return Some(held_table(
            state,
            RULE_RLS_ENABLED,
            SEVERITY_CRITICAL,
            &at,
            why,
        ));
    }
    let name = display_name(&state.schema, &state.table);
    let narrative = wrong_table_narrative(
        &timeline.events_by_file,
        file,
        line,
        &state.schema,
        &state.table,
    );
    let doubt = if state.rls_unsure.is_some() {
        Some("Another statement may switch it on again, so check whether that one runs against production.")
    } else if again {
        Some("The migrations leave it on, so check whether this file runs against production.")
    } else if !data_api {
        Some(
            "That is a fault only when people outside reach the table through an API on top of the \
             database, such as PostgREST or Hasura. Nothing in the files shows one, and a server that \
             filters the rows itself needs no Row Level Security.",
        )
    } else if outside != Outside::Change && !has_another_way(state, timeline) {
        Some(
            "The files do not show that people outside may change this table, so check its rights.",
        )
    } else {
        None
    };
    let (grade, says) = match doubt {
        Some(why) => (ViolationGrade::Review, why),
        None => (
            ViolationGrade::Defect,
            "Everyone who reaches it through the API can then read or change every row that their role \
             has rights on.",
        ),
    };
    Some(ArchViolation {
        grade,
        rule_id: RULE_RLS_ENABLED.to_string(),
        file: file.clone(),
        line,
        object: Some(object_of(state)),
        severity: SEVERITY_CRITICAL,
        message: format!(
            "{}{narrative} {says} {HONESTY_CAVEAT}",
            disabled_sentence(&name, file, line)
        ),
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
    fn a_schema_the_api_does_not_serve_is_held() {
        // `SUPABASE-RLS-ENABLED-1` calls all three correct: nobody outside reaches the table. An
        // explicit disable keeps its weight for the reviewer.
        for (more, severity) in [
            ("", SEVERITY_INFO),
            (
                "create policy p1 on internal.audit_log for select using (true);",
                SEVERITY_INFO,
            ),
            (
                "alter table internal.audit_log enable row level security;\n\
                 alter table internal.audit_log disable row level security;",
                SEVERITY_CRITICAL,
            ),
        ] {
            let sql = format!("create table internal.audit_log (id uuid primary key);\n{more}");
            let f = files(vec![
                ("supabase/config.toml", "[api]\nschemas = [\"public\"]\n"),
                ("supabase/migrations/20240101000000_init.sql", sql.as_str()),
            ]);
            let vs = SupabaseRlsChecker.check(&view(&f));
            assert_eq!(vs.len(), 1, "{more}: {vs:#?}");
            assert_eq!(vs[0].grade, ViolationGrade::Review, "{more}");
            assert_eq!(vs[0].severity, severity, "{more}");
        }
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
                "create table app.orders (id uuid primary key);\n\
                 grant all on app.orders to authenticated;",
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
    fn fires_outside_the_supabase_folder_convention_general_postgres_layout() {
        // A hand-rolled `db/migrations/` layout with no `supabase/` directory at all must still be
        // inspected. Without an API on top of the database it is a question, not a fault.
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
        assert_eq!(restored[0].grade, ViolationGrade::Review);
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
    fn safe_twin_platform_managed_table_that_only_gets_policies_is_only_information() {
        // SAFE TWIN: the repo never creates `storage.objects` (a Supabase-managed table) — it
        // only adds a policy to it, exactly the real-world shape for Supabase Storage access
        // rules. Row Level Security is on there from the start, so this is a row of information
        // and not a question that a reviewer has to settle before the export.
        let f = files(vec![(
            "supabase/migrations/20240101000000_storage_policy.sql",
            "create policy \"avatar access\" on storage.objects for select using (bucket_id = 'avatars');",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].grade, ViolationGrade::Defect);
        assert_eq!(vs[0].severity, SEVERITY_INFO);
        assert_eq!(vs[0].line, 1, "the policy's own place");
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
    fn a_table_in_an_ordinary_schema_the_repo_never_created_is_for_a_reviewer() {
        // Not one of Supabase's own schemas, so it stays in the report. But the rule answers "not
        // determined" when the statement that creates the table isn't in the code.
        let f = files(vec![(
            "supabase/migrations/20240101000000_init.sql",
            "create policy p1 on internal.mystery_table for select using (true);",
        )]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].rule_id, RULE_RLS_ENABLED);
        assert_eq!(vs[0].grade, ViolationGrade::Review);
        assert_eq!(vs[0].severity, SEVERITY_MEDIUM);
        assert_eq!((vs[0].file.as_str(), vs[0].line), (f[0].0.as_str(), 1));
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
        // the schema decides the first three; an explicit disable stays critical in any schema,
        // and is held where the API does not serve it.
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
                false,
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
                "create table app.widgets (id uuid primary key);\n\
                 grant all on app.widgets to anon;",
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
                "create table app.widgets (id uuid primary key);\n\
                 grant all on app.widgets to anon;",
            ),
        ]);
        let vs = SupabaseRlsChecker.check(&view(&f));
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].severity, SEVERITY_CRITICAL, "{vs:#?}");
    }
}
