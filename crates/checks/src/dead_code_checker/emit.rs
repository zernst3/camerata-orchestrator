//! Turning the dead set into findings: the per-file message forms, the directory roll-up and
//! the stable ordering. Messages are in the client's voice: they name no product and state a
//! fact the reader can confirm with one `grep`.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use crate::arch_checker::{ArchViolation, ViolationGrade, SEVERITY_MEDIUM};

use super::{Family, RULE_DEAD_CODE};

/// How many paths a message names before saying "and N more".
const SHOWN: usize = 3;

/// The same for a group of files that import each other, which the reader deletes as one.
const SHOWN_IN_GROUP: usize = 12;

/// How a project records a load the repository does not show. Any comment will do.
const SAY_SO: &str =
    "say how in a comment at the top of the file (for example `keep-file:` and the reason), \
                      so that the reason travels with the code";

/// One file the scan proved unreachable, with the evidence the message needs.
#[derive(Debug, Clone)]
pub(super) struct DeadFile {
    pub(super) path: String,
    pub(super) family: Family,
    /// What a `grep` for the file's name would search for (see `mentions::key_of`).
    pub(super) key: String,
    /// Files that import it (every one is itself unreachable).
    pub(super) importers: Vec<String>,
    /// Other files whose text mentions its name but do not import it (all unreachable).
    pub(super) mentioners: Vec<String>,
}

/// Findings for `dead`, rolled up by directory where a whole folder is dead, and one finding for
/// files that only import each other. `sources` is every
/// source-language file in the scan (emitted twins excluded): a folder is rolled up only when
/// ALL of its source files are in `dead`, so "every source file under it is unreachable" is
/// literally true, and `live_assets` (non-source files, such as a stylesheet or a data file, that
/// a live file names) are all outside it, so "delete the folder" is never said about a folder
/// holding something in use.
pub(super) fn findings(
    dead: &[DeadFile],
    sources: &BTreeSet<String>,
    live_assets: &BTreeSet<String>,
) -> Vec<ArchViolation> {
    let by_path: BTreeMap<&str, &DeadFile> = dead.iter().map(|d| (d.path.as_str(), d)).collect();
    let mut out = Vec::new();
    let mut rolled: BTreeSet<&str> = BTreeSet::new();

    // Shallowest folder first, so the outermost fully dead folder wins and a nested one is
    // already claimed. The repository root is never rolled up.
    let mut dirs: BTreeSet<&str> = BTreeSet::new();
    for d in dead {
        let mut dir = d.path.as_str();
        while let Some(i) = dir.rfind('/') {
            dir = &dir[..i];
            dirs.insert(dir);
        }
    }
    let mut ordered: Vec<&str> = dirs.into_iter().collect();
    ordered.sort_by_key(|d| (d.matches('/').count(), *d));
    for dir in ordered {
        let prefix = format!("{dir}/");
        let under: Vec<&str> = sources
            .range::<str, _>((Bound::Included(prefix.as_str()), Bound::Unbounded))
            .take_while(|p| p.starts_with(&prefix))
            .map(String::as_str)
            .collect();
        if under.len() < 2
            || under.iter().any(|p| rolled.contains(p))
            || !under.iter().all(|p| by_path.contains_key(p))
            || live_assets.iter().any(|a| a.starts_with(&prefix))
        {
            continue;
        }
        rolled.extend(under.iter().copied());
        out.push(roll_up(dir, &under));
    }
    let folders: Vec<String> = out
        .iter()
        .filter_map(|v: &ArchViolation| v.object.clone())
        .collect();
    let single: Vec<&DeadFile> = dead
        .iter()
        .filter(|d| !rolled.contains(d.path.as_str()))
        .collect();
    for group in groups(dead, &single, &folders) {
        out.retain(|v| !v.object.as_ref().is_some_and(|o| group.folders.contains(o)));
        out.push(if group.folders.is_empty() && group.files.len() == 1 {
            per_file(group.files[0])
        } else {
            per_group(&group)
        });
    }
    out.sort_by(|a, b| {
        (a.file.as_str(), a.line, a.message.as_str()).cmp(&(
            b.file.as_str(),
            b.line,
            b.message.as_str(),
        ))
    });
    out
}

/// Unreachable files and wholly unreachable folders that only import each other: one problem.
struct Group<'a> {
    /// The file the finding is placed at: one that nothing imports, when there is one.
    head: &'a DeadFile,
    /// The files that are not part of one of the folders, the one nothing imports first.
    files: Vec<&'a DeadFile>,
    folders: Vec<String>,
}

/// The connected parts of the import edges among the dead files, for every part that holds a
/// file outside the rolled-up `folders`, or more than one of them.
fn groups<'a>(dead: &'a [DeadFile], single: &[&'a DeadFile], folders: &[String]) -> Vec<Group<'a>> {
    // A unit is a folder (named by its path with the slash) or a single file.
    let unit_of = |path: &str| -> String {
        folders
            .iter()
            .find(|f| path.starts_with(f.as_str()))
            .cloned()
            .unwrap_or_else(|| path.to_string())
    };
    let mut links: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for d in dead {
        let to = unit_of(&d.path);
        for importer in &d.importers {
            let from = unit_of(importer);
            links.entry(from.clone()).or_default().insert(to.clone());
            links.entry(to.clone()).or_default().insert(from);
        }
    }
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    let starts = single.iter().map(|d| &d.path).chain(folders);
    for start in starts {
        if !seen.insert(start.clone()) {
            continue;
        }
        let mut units = vec![start.clone()];
        let mut next = 0;
        while let Some(unit) = units.get(next).cloned() {
            next += 1;
            for linked in links.get(&unit).into_iter().flatten() {
                if seen.insert(linked.clone()) {
                    units.push(linked.clone());
                }
            }
        }
        let mut files: Vec<&DeadFile> = single
            .iter()
            .filter(|d| units.contains(&d.path))
            .copied()
            .collect();
        files.sort_by_key(|d| (!d.importers.is_empty(), d.path.as_str()));
        units.retain(|u| folders.contains(u));
        units.sort();
        let in_folder = || {
            dead.iter()
                .find(|d| units.iter().any(|u| d.path.starts_with(u)))
        };
        let Some(head) = files.first().copied().or_else(in_folder) else {
            continue;
        };
        if files.is_empty() && units.len() == 1 {
            continue; // a folder that stands alone is already reported as one
        }
        out.push(Group {
            head,
            files,
            folders: units,
        });
    }
    out
}

fn per_group(group: &Group<'_>) -> ArchViolation {
    let head = group.head;
    let mut names: Vec<&str> = group.files.iter().map(|d| d.path.as_str()).collect();
    names.extend(group.folders.iter().map(String::as_str));
    let list = quoted_list(&names, SHOWN_IN_GROUP);
    let message = match head.family {
        Family::Rust => format!(
            "`cargo` never compiles these files: {list}. Only they declare each other with \
             `mod`; no other file, `#[path]` attribute, `include!` or Cargo target names them. \
             Delete them together, or add the `mod` declaration that was meant to bring them \
             into the build."
        ),
        Family::Ecma | Family::Python => format!(
            "These files are imported only by each other: {list}. No other file in the repo \
             imports them, none is an entry point that a framework, build tool, manifest or test loads by \
             convention, and their names appear in no file \
             that is in use. Delete them together. If they are loaded in a way the repo does \
             not show, {SAY_SO}."
        ),
    };
    violation(&head.path, 1, head.path.clone(), message)
}

fn violation(file: &str, line: usize, object: String, message: String) -> ArchViolation {
    ArchViolation {
        grade: ViolationGrade::Defect,
        rule_id: RULE_DEAD_CODE.to_string(),
        file: file.to_string(),
        line,
        object: Some(object),
        message,
        // The corpus rule's `max_severity = "low"` clamps this at report time; the checker
        // contract forbids emitting `low` directly.
        severity: SEVERITY_MEDIUM,
    }
}

fn roll_up(dir: &str, under: &[&str]) -> ArchViolation {
    let message = format!(
        "Every source file under `{dir}/` ({} files: {}) is unreachable: nothing imports into \
         the folder, no framework, build tool, manifest or test loads it, and no reachable file \
         mentions any of their names. Delete the folder. If a file in it is loaded in a way the \
         repo does not show, {SAY_SO}.",
        under.len(),
        quoted_list(under, SHOWN),
    );
    violation(under[0], 0, format!("{dir}/"), message)
}

fn per_file(d: &DeadFile) -> ArchViolation {
    let message = match d.family {
        Family::Rust => rust_message(d),
        Family::Ecma | Family::Python => source_message(d),
    };
    violation(&d.path, 1, d.path.clone(), message)
}

const NOT_AN_ENTRY_POINT: &str = "is not an entry point that a framework, build tool, manifest \
                                  or test loads by convention";

fn source_message(d: &DeadFile) -> String {
    let (f, key) = (&d.path, &d.key);
    if !d.mentioners.is_empty() {
        let verb = if d.mentioners.len() == 1 { "is" } else { "are" };
        return format!(
            "`{f}` is not imported by any file in the repo, {NOT_AN_ENTRY_POINT}, and \
             its name `{key}` appears only in {}, which {verb} itself unreachable. Delete the \
             file. If it is loaded in a way the repo does not show, {SAY_SO}.",
            quoted_list(&refs(&d.mentioners), SHOWN),
        );
    }
    format!(
        "`{f}` is not imported by any file in the repo, {NOT_AN_ENTRY_POINT}, and its \
         name `{key}` appears nowhere else in the repo. Delete the file. If it is loaded \
         in a way the repo does not show, {SAY_SO}."
    )
}

fn rust_message(d: &DeadFile) -> String {
    let (f, key) = (&d.path, &d.key);
    let name_clause = if d.mentioners.is_empty() {
        format!("Its name `{key}` appears nowhere else in the repo.")
    } else {
        format!(
            "Its name `{key}` appears only in {}, which is not compiled either.",
            quoted_list(&refs(&d.mentioners), SHOWN),
        )
    };
    format!(
        "`{f}` is not declared by any `mod` statement in its crate, and no `#[path]` \
         attribute, `include!` or Cargo target names it, so `cargo` never compiles it. \
         {name_clause} Delete the file, or add the `mod` declaration that was meant to bring \
         it into the build."
    )
}

fn refs(items: &[String]) -> Vec<&str> {
    items.iter().map(String::as_str).collect()
}

/// `` `a`, `b`, `c` and 2 more `` (everything, comma-separated, when there are few).
fn quoted_list(items: &[&str], cap: usize) -> String {
    let shown: Vec<String> = items.iter().take(cap).map(|i| format!("`{i}`")).collect();
    let mut text = shown.join(", ");
    let more = items.len().saturating_sub(cap);
    if more > 0 {
        text.push_str(&format!(" and {more} more"));
    }
    text
}
