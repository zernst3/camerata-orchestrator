//! Settings a newer version turns on by default (#1639).
//!
//! Some rules ask for a line that a newer version of the tool no longer needs. TypeScript has
//! `strict` on since 6.0, Angular has standalone components since 19 and `OnPush` since 22. A
//! project on such a version that leaves the line out is correct, and one on an older version is
//! not. [`on_by_default`] is the one place that answers "is this on by default here": from the
//! version in the lockfile, else from the range in `package.json`. A range that allows both sides
//! and a project with no version it can read are "not determined".
//!
//! [`settle`] uses the answer on the rows of the three rules. It looks only at a row that says the
//! line is missing: a row on a TypeScript config that sets nothing, or on the decorator of an
//! Angular class that sets nothing. There, "on by default" and "not determined" set the row aside
//! (kept and marked, see [`crate::engine_discard`]), and "not determined" also gives a coverage
//! line. Every other row goes on as before, above all one where the project turns the default off.
//!
//! The React half of #1639 needs no version: the pinned `eslint-plugin-react-hooks` knows
//! `useEffectEvent`, and a project without that function cannot call it.

use std::path::{Component, Path};

use regex::Regex;

use crate::dep_upgrade_groups::npm_range::all_at_or_after;
use crate::dep_upgrade_groups::read_inside;
use crate::onboard::{CoverageNote, Finding};

mod angular;
mod tsconfig;

/// The `tool` of the coverage note for a setting whose default could not be determined. Stable: a
/// persisted report carries it.
pub const VERSION_DEFAULT_NOTE_TOOL: &str = "version-default";

/// The ledger stage the set-aside rows are recorded under.
const STAGE: &str = "version-default-filter";

/// Whether a setting is on by default in the version a project uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DefaultOn {
    Yes,
    No,
    NotDetermined,
}

/// A setting that is on by default from a version of an npm package on.
#[derive(Debug, Clone, Copy)]
pub(crate) struct VersionDefault {
    package: &'static str,
    since: (u64, u64, u64),
}

/// `strict` in TypeScript: <https://www.typescriptlang.org/tsconfig#strict>, opened 2026-12-22.
const TYPESCRIPT_STRICT: VersionDefault = VersionDefault {
    package: "typescript",
    since: (6, 0, 0),
};
/// Standalone in Angular: <https://angular.dev/guide/components>, opened 2026-12-22.
const ANGULAR_STANDALONE: VersionDefault = VersionDefault {
    package: "@angular/core",
    since: (19, 0, 0),
};
/// `OnPush` in Angular: <https://angular.dev/best-practices/skipping-subtrees>, opened 2026-12-22.
const ANGULAR_ON_PUSH: VersionDefault = VersionDefault {
    package: "@angular/core",
    since: (22, 0, 0),
};

/// What the place a row points at says about the setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Written {
    /// The line is there, on or off, or the row is about something else.
    Stated,
    /// The line is missing.
    Missing,
    /// The line is not in the file, and a file that could hold it cannot be read here.
    Unread,
}

/// One rule whose row can be about a line a newer version no longer needs.
struct DefaultRule {
    rule_id: &'static str,
    default: VersionDefault,
    /// The option the line belongs to. A row judged against the other option of the rule is not
    /// about a missing line. `None` for a rule with one good option.
    option_id: Option<&'static str>,
    written: fn(&Path, &Finding) -> Written,
    /// What a client reads when the answer is not determined.
    not_determined: &'static str,
}

const RULES: &[DefaultRule] = &[
    DefaultRule {
        rule_id: "JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1",
        default: TYPESCRIPT_STRICT,
        option_id: None,
        written: tsconfig::strict_written,
        not_determined: "The inspection could not determine whether TypeScript strict mode is on \
                         where the project's configuration does not set it. Strict mode is on by \
                         default from TypeScript 6.0. The project's TypeScript version or a shared \
                         configuration it extends could not be read, so nothing is reported about \
                         it.",
    },
    DefaultRule {
        rule_id: "JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1",
        default: ANGULAR_ON_PUSH,
        option_id: Some("components-use-onpush-change-detection-by-default"),
        written: angular::change_detection_written,
        not_determined: "The inspection could not determine which Angular version the project \
                         uses. OnPush change detection is the default from Angular 22, so nothing \
                         is reported about components that do not set it.",
    },
    DefaultRule {
        rule_id: "JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1",
        default: ANGULAR_STANDALONE,
        option_id: Some("components-are-standalone-with-explicit-dependenc"),
        written: angular::standalone_written,
        not_determined: "The inspection could not determine which Angular version the project \
                         uses. Components are standalone by default from Angular 19, so nothing is \
                         reported about components that do not set it.",
    },
];

/// Set aside the rows of `rows` that report a missing line the project's version does not need,
/// or may not need. They go to `discarded`, their count to `ledger`, and each "not determined"
/// rule gives one coverage note. The rows that go on are returned in their order.
pub(crate) fn settle(
    rows: Vec<Finding>,
    repo: &str,
    root: &Path,
    ledger: &mut crate::scan_ledger::ScanLedger,
    discarded: &mut Vec<Finding>,
    notes: &mut Vec<CoverageNote>,
) -> Vec<Finding> {
    let rows_in = rows.len();
    let marked: Vec<Finding> = rows
        .into_iter()
        .map(|mut row| {
            let Some((rule, answer)) = answer_for(root, &row) else {
                return row;
            };
            match answer {
                DefaultOn::No => {}
                DefaultOn::Yes => {
                    crate::engine_discard::mark(&mut row, crate::engine_discard::VERSION_DEFAULT);
                }
                DefaultOn::NotDetermined => {
                    crate::engine_discard::mark(
                        &mut row,
                        crate::engine_discard::VERSION_NOT_DETERMINED,
                    );
                    let known = notes.iter().any(|n| {
                        n.tool == VERSION_DEFAULT_NOTE_TOOL
                            && n.repo.as_deref() == Some(repo)
                            && n.message == rule.not_determined
                    });
                    if !known {
                        notes.push(CoverageNote {
                            tool: VERSION_DEFAULT_NOTE_TOOL.to_string(),
                            message: rule.not_determined.to_string(),
                            repo: Some(repo.to_string()),
                            tool_failed: false,
                        });
                    }
                }
            }
            row
        })
        .collect();
    let (aside, kept) = crate::engine_discard::split_discarded(marked);
    if !aside.is_empty() {
        ledger.record_discarded(&aside);
        let mut acc = crate::scan_ledger::StageAccounting::default();
        acc.other
            .push(("version_default_excluded".to_string(), aside.len()));
        ledger.record_stage_for_repo(repo, STAGE, rows_in, kept.len(), acc);
        discarded.extend(aside);
    }
    kept
}

/// The rule and its answer for a row that says a line is missing. `None` for every other row.
fn answer_for(root: &Path, row: &Finding) -> Option<(&'static DefaultRule, DefaultOn)> {
    if crate::engine_discard::is_discarded(row) {
        return None;
    }
    let id = crate::rule_fit::unmarked_rule_id(&row.rule_id);
    let rule = RULES.iter().find(|r| r.rule_id == id)?;
    let other_option = matches!(
        (rule.option_id, row.evaluated_option_id.as_deref()),
        (Some(ours), Some(judged)) if ours != judged
    );
    if other_option {
        return None;
    }
    let written = (rule.written)(root, row);
    if written == Written::Stated {
        return None;
    }
    let answer = match (on_by_default(root, &row.path, &rule.default), written) {
        // The version has it on, but a shared configuration nobody could read may turn it off.
        (DefaultOn::Yes, Written::Unread) => DefaultOn::NotDetermined,
        (answer, _) => answer,
    };
    Some((rule, answer))
}

/// Whether `default` is on in the project the file at `path` belongs to.
///
/// The project is the nearest folder at or above the file whose `package.json` names the package.
/// Its version comes from the nearest lockfile at or above that folder. When the lockfiles there
/// do not settle it (none, not readable, or versions on both sides), the range in that
/// `package.json` does.
pub(crate) fn on_by_default(root: &Path, path: &str, default: &VersionDefault) -> DefaultOn {
    let Ok(root_real) = std::fs::canonicalize(root) else {
        return DefaultOn::NotDetermined;
    };
    let Some(folders) = folders_above(path) else {
        return DefaultOn::NotDetermined;
    };
    for (i, folder) in folders.iter().enumerate() {
        let Some(range) = read_inside(&root.join(folder).join("package.json"), &root_real)
            .and_then(|text| declared_range(&text, default.package))
        else {
            continue;
        };
        let locked = folders[i..]
            .iter()
            .find_map(|lock_folder| locked_side(root, &root_real, lock_folder, folder, default));
        return match locked.or_else(|| all_at_or_after(&range, default.since)) {
            Some(true) => DefaultOn::Yes,
            Some(false) => DefaultOn::No,
            None => DefaultOn::NotDetermined,
        };
    }
    DefaultOn::NotDetermined
}

/// The folder of `path` and every folder above it, up to the repository root (`""`), nearest
/// first. `None` for a path that is not a plain path inside the repository.
fn folders_above(path: &str) -> Option<Vec<String>> {
    let rel = Path::new(path);
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return None;
    }
    rel.ancestors()
        .skip(1)
        .map(|a| a.to_str().map(str::to_string))
        .collect()
}

/// The range a `package.json` gives `package`, in any of its dependency lists.
fn declared_range(manifest: &str, package: &str) -> Option<String> {
    let manifest: serde_json::Value = serde_json::from_str(manifest).ok()?;
    [
        "dependencies",
        "devDependencies",
        "peerDependencies",
        "optionalDependencies",
    ]
    .iter()
    .find_map(|list| manifest.get(list)?.get(package)?.as_str())
    .map(str::to_string)
}

/// The side of `default.since` the lockfiles in `lock_folder` put the package on, for the project
/// in `project`. `None` when they hold no version of it or versions on both sides.
fn locked_side(
    root: &Path,
    root_real: &Path,
    lock_folder: &str,
    project: &str,
    default: &VersionDefault,
) -> Option<bool> {
    let mut versions: Vec<String> = Vec::new();
    for name in [
        "package-lock.json",
        "npm-shrinkwrap.json",
        "yarn.lock",
        "pnpm-lock.yaml",
        "bun.lock",
    ] {
        let Some(text) = read_inside(&root.join(lock_folder).join(name), root_real) else {
            continue;
        };
        if name.ends_with(".json") {
            let member = Path::new(project).strip_prefix(lock_folder).ok()?;
            versions.extend(npm_locked(&text, member, default.package));
        } else {
            versions.extend(listed_versions(&text, name, default.package));
        }
    }
    let mut sides = versions.iter().map(|v| version_side(v, default.since));
    let first = sides.next()??;
    sides.all(|s| s == Some(first)).then_some(first)
}

/// The version npm installs `package` at for the workspace folder `member`: the copy nearest to
/// it, else the one entry of a version 1 lockfile.
fn npm_locked(lock: &str, member: &Path, package: &str) -> Option<String> {
    let lock: serde_json::Value = serde_json::from_str(lock).ok()?;
    let version = |entry: &serde_json::Value| entry.get("version")?.as_str().map(str::to_string);
    if let Some(packages) = lock.get("packages") {
        return member.ancestors().find_map(|folder| {
            let folder = folder.to_str()?;
            let key = if folder.is_empty() {
                format!("node_modules/{package}")
            } else {
                format!("{folder}/node_modules/{package}")
            };
            version(packages.get(key)?)
        });
    }
    version(lock.get("dependencies")?.get(package)?)
}

/// Every version of `package` a Yarn, pnpm or Bun lockfile lists.
fn listed_versions(lock: &str, name: &str, package: &str) -> Vec<String> {
    let package = regex::escape(package);
    let pattern = match name {
        // `typescript@^5.0.0:` or `"typescript@npm:^5.0.0":`, then its `version` line.
        "yarn.lock" => {
            format!(r#"(?m)^"?{package}@[^\n]*:[ \t]*\r?\n[ \t]+version:?[ \t]+"?([^"\s]+)"#)
        }
        // `/typescript@5.9.3:`, `'@angular/core@21.0.0(rxjs@7.8.2)':` or `/typescript/4.9.5:`.
        "pnpm-lock.yaml" => format!(r#"(?m)^[ \t]+['"]?/?{package}[@/](\d[^:'"(\s]*)"#),
        // `"typescript": ["typescript@5.9.3", ...]`.
        _ => format!(r#"\["{package}@(\d[^"]*)""#),
    };
    let Ok(pattern) = Regex::new(&pattern) else {
        return Vec::new();
    };
    pattern
        .captures_iter(lock)
        .map(|c| c[1].to_string())
        .collect()
}

/// The side of `since` one exact version is on. A prerelease of `since` itself may be from before
/// the default changed, so it is not known.
fn version_side(version: &str, since: (u64, u64, u64)) -> Option<bool> {
    let version = version.split_once('+').map_or(version, |(v, _)| v);
    let (core, prerelease) = match version.split_once('-') {
        Some((core, _)) => (core, true),
        None => (version, false),
    };
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    let core = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() || (prerelease && core == since) {
        return None;
    }
    Some(core >= since)
}

#[cfg(test)]
mod tests;
