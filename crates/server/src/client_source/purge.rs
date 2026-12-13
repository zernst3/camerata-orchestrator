//! The purge: every on-disk or in-memory copy of a repository's code that Camerata made, listed
//! first (the plan, shown to the operator) and then removed (the execution, recorded as proof).
//!
//! Order matters (design, section 5): worktrees are removed BEFORE the checkout (their admin
//! records live inside `<checkout>/.git/worktrees/`), the checkout next, then the copies outside
//! it, and the record is written last by the caller.
//!
//! | Location | Found by | Removed by |
//! |---|---|---|
//! | registered git worktrees | `git worktree list --porcelain` | `git worktree remove --force`, then the directory, then `git worktree prune` |
//! | the checkout | the resolved folder, canonicalised | `remove_dir_all`, then an emptied `<owner>` parent under the workspace root |
//! | server incremental-scan cache | `ScanCacheStore` | `remove_repo` (this repo's slice only) |
//! | CLI scan cache and ledger | `repo_state_key(checkout)` in the CLI state dir | `remove_file` |
//! | CLI cache, ledger and folder list of a multi-repo run | every `project-*.repos.json` that lists the checkout | `remove_file` |
//! | scan mirrors (issue 717) | every `scan-mirrors/scan-*/` whose `source-path` names the checkout or a worktree (or names nothing: an earlier version's), in every state folder and in a `scan-mirrors` old copy waiting for removal | `remove_dir_all`; never through a link, never outside the state folder, never a mirror whose scan is alive |
//! | old copies the state folder move was removing (issue 342) | every `.state-removing-*` in every state folder: each was verified in the new folder before it was renamed, and a part of one cannot be told apart by client, so all go; with the unnamed mirrors they are one count in the record | `remove_dir_all` / `remove_file` |
//! | Claude Code session files (removed BEFORE the saved runs below, #889) | the ids recorded on the project's inspection entries, on the list in each saved run that covered the checkout and on the project's own list of calls with no run folder | `remove_file` / `remove_dir_all` on `<claude dir>/*/<id>.jsonl` and `<id>/` |
//! | in-memory copies | scan transcripts, finished jobs of the project | cleared |
//!
//! Every removal first passes [`ensure_not_real_location_in_test`], and every path is derived
//! from the injected [`StorageRoots`], so no test can reach a real location.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use camerata_llm::session_sink::{
    calls_in_flight, list_hooks, DeleteLocks, ListPoint, CALLS_RUNNING_REFUSAL,
};

use super::guard::GuardedTarget;
use super::records::{DeletionRecord, PurgeOutcome, PurgedItem, PurgedKind};
use super::storage::ensure_not_real_location_in_test;
use crate::run_store::{lock_for_delete, DeleteLock, RunLock, RunStoreError, DELETING_RECORD_FILE};
use crate::scan_cache::state_dir::{project_files_covering, repo_state_files_in};
use crate::scan_mirror::{mirror_runs_of, owner_is_alive, MIRRORS_DIR};
use crate::workspace;
use crate::AppState;

/// What one step does when executed.
#[derive(Debug, Clone)]
enum Action {
    /// A registered worktree directory.
    Worktree(PathBuf),
    /// The checkout (and, once it is gone, its `<owner>` folder if that is now empty).
    Checkout(PathBuf),
    /// This repo's slice of the server's incremental-scan cache.
    ServerScanCache,
    /// A single file (a CLI cache or ledger).
    File(PathBuf),
    /// A saved run folder or a session list, removed only when every Claude Code session it
    /// names is gone (#889): the list is what lets a retry find a session file a failed removal
    /// left, so it stays until none is left. `unreadable` is why the list could not be read.
    AfterSessions {
        path: PathBuf,
        ids: Vec<String>,
        unreadable: Option<String>,
    },
    /// A saved run folder (`runs/<id>/`): removed like [`Action::AfterSessions`], and only under
    /// the run's lock, taken before anything was removed ([`HeldRuns`], #815).
    SavedRun {
        path: PathBuf,
        ids: Vec<String>,
        unreadable: Option<String>,
    },
    /// A Claude Code session file.
    Session(PathBuf),
    /// Claude Code's sidecar directory for a session.
    SessionDir(PathBuf),
    /// A session id that was recorded but whose file is not there.
    SessionAbsent,
    /// The scan transcripts held in memory.
    Transcripts,
    /// The finished scan jobs of the project held in memory.
    Jobs,
    /// A path the purge must not touch (a link, or outside the state folder): recorded as failed.
    Refused(String),
    /// A path left in place on purpose (a live scan's mirror): recorded as skipped.
    Skipped(String),
}

/// One planned removal.
#[derive(Debug, Clone)]
pub struct PurgeStep {
    pub item: PurgedItem,
    action: Action,
}

/// Everything a deletion will remove, in order.
#[derive(Debug, Clone)]
pub struct PurgePlan {
    pub steps: Vec<PurgeStep>,
}

impl PurgePlan {
    /// The items as the preview and the record show them.
    pub fn items(&self) -> Vec<PurgedItem> {
        self.steps.iter().map(|s| s.item.clone()).collect()
    }
}

/// A Claude Code session id as a path component: exactly a 36-character UUID. Anything else
/// (a corrupted record, `../..`) never reaches a path.
pub(crate) fn is_session_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
        && id.matches('-').count() == 4
}

/// `(files, bytes)` under `path` (a file counts as one), not following symbolic links, skipping
/// anything under one of `skip`. Blocking.
pub fn walk_totals(path: &Path, skip: &[PathBuf]) -> (u64, u64) {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return (0, 0);
    };
    if !meta.is_dir() {
        return (1, meta.len());
    }
    let Ok(read) = std::fs::read_dir(path) else {
        return (0, 0);
    };
    let mut totals = (0u64, 0u64);
    for entry in read.filter_map(Result::ok) {
        let p = entry.path();
        if skip.iter().any(|s| p.starts_with(s)) {
            continue;
        }
        let (f, b) = walk_totals(&p, skip);
        totals.0 += f;
        totals.1 += b;
    }
    totals
}

/// The registered worktrees that live inside `checkout`, as canonical paths, for the checkout's
/// walk to skip (each is counted by its own step). Compared canonically: git reports worktrees
/// by the spelling it was given and the checkout is canonical, so a raw prefix test misses an
/// alias such as macOS's `/var` for `/private/var` and counts the files twice.
fn worktrees_inside(checkout: &Path, worktrees: &[PathBuf]) -> Vec<PathBuf> {
    let checkout = crate::onboard::finding_context::canonicalize_existing_prefix(checkout);
    worktrees
        .iter()
        .map(|w| crate::onboard::finding_context::canonicalize_existing_prefix(w))
        .filter(|w| w.starts_with(&checkout))
        .collect()
}

/// Session files recorded for deletion: for each id, every `<claude dir>/*/<id>.jsonl` file and
/// `<claude dir>/*/<id>/` directory that exists, in the order of their folder names (so a record
/// lists them the same way on every machine and every attempt). Blocking.
pub(super) fn find_session_paths(claude_dir: &Path, id: &str) -> Vec<(PathBuf, bool)> {
    let mut out = Vec::new();
    let Ok(read) = std::fs::read_dir(claude_dir) else {
        return out;
    };
    let mut project_dirs: Vec<PathBuf> = read.filter_map(Result::ok).map(|e| e.path()).collect();
    project_dirs.sort();
    for project_dir in project_dirs {
        let Ok(meta) = std::fs::symlink_metadata(&project_dir) else {
            continue;
        };
        // Only real directories: a symlink in here is not Camerata's to follow.
        if !meta.is_dir() {
            continue;
        }
        let file = project_dir.join(format!("{id}.jsonl"));
        if std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file()) {
            out.push((file, false));
        }
        let sidecar = project_dir.join(id);
        if std::fs::symlink_metadata(&sidecar).is_ok_and(|m| m.is_dir()) {
            out.push((sidecar, true));
        }
    }
    out
}

/// The plan for finishing a deletion that left Claude Code session files, session lists or saved
/// runs behind (#889), built from the STANDING RECORD alone: its uncleared saved-run, list and
/// session items, plus the ids on the project's own inspections. Nothing is keyed on the repo's
/// folder setting of today, so a folder that now stands at the old path, a changed path or an
/// unresolvable one changes nothing, and no checkout, worktree, cache, mirror or old copy is
/// planned. Each run folder or list is rechecked as inside a state folder; it is removed only once
/// every session it names is clear.
pub async fn plan_leftovers(
    state: &AppState,
    target: &GuardedTarget,
    record: &DeletionRecord,
) -> PurgePlan {
    struct Guarded {
        kind: PurgedKind,
        removes: PathBuf,
        state_dir: PathBuf,
        ids: Vec<String>,
        unreadable: Option<String>,
    }
    let mut steps = Vec::new();
    let state_dirs = checked_state_dirs(state.storage_roots.state_dirs(), &mut steps);
    let mut ids: Vec<String> = state
        .inspections
        .list(&target.project_id)
        .into_iter()
        .flat_map(|e| e.model_sessions)
        .map(|s| s.session_id)
        .collect();
    let mut guards: Vec<Guarded> = Vec::new();
    for item in record.items.iter().filter(|i| !i.outcome.is_clear()) {
        let path = PathBuf::from(&item.path);
        match item.kind {
            PurgedKind::ModelSessionFile => {
                // A session file the first attempt could not remove: its id is the file's name.
                // (An unreadable list is a refused item of this kind too; its saved run or list
                // item is what retries it.)
                if let Some(id) = path
                    .file_stem()
                    .and_then(|n| n.to_str())
                    .filter(|n| is_session_id(n))
                {
                    ids.push(id.to_string());
                }
            }
            PurgedKind::SavedRun | PurgedKind::ModelSessionList => {
                let list = if item.kind == PurgedKind::SavedRun {
                    crate::session_lists::run_list_path(&path)
                } else {
                    path.clone()
                };
                let Some(state_dir) = state_dirs.iter().find(|d| path.starts_with(d)) else {
                    steps.push(refused_step(
                        item.kind,
                        &path,
                        "it is not inside a Camerata state folder".to_string(),
                    ));
                    continue;
                };
                match crate::session_lists::read_list(&list) {
                    Ok(sessions) => {
                        let named: Vec<String> =
                            sessions.into_iter().map(|s| s.session_id).collect();
                        ids.extend(named.iter().cloned());
                        guards.push(Guarded {
                            kind: item.kind,
                            removes: path,
                            state_dir: state_dir.clone(),
                            ids: named,
                            unreadable: None,
                        });
                    }
                    Err(why) => {
                        steps.push(refused_step(
                            PurgedKind::ModelSessionFile,
                            &list,
                            why.clone(),
                        ));
                        guards.push(Guarded {
                            kind: item.kind,
                            removes: path,
                            state_dir: state_dir.clone(),
                            ids: Vec::new(),
                            unreadable: Some(why),
                        });
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(claude_dir) = &state.storage_roots.claude_projects_dir {
        session_steps(claude_dir, ids, &mut steps).await;
    }
    for g in guards {
        steps.push(guarded_file_step(
            g.kind,
            g.removes,
            &g.state_dir,
            g.ids,
            g.unreadable,
        ));
    }
    PurgePlan { steps }
}

/// Build the plan for a guarded target. Reads the disk and the stores; removes nothing.
pub async fn plan(state: &AppState, target: &GuardedTarget) -> PurgePlan {
    let mut steps = Vec::new();

    // Worktrees, then the checkout. A worktree that lives inside the checkout is counted by its
    // own step and skipped by the checkout's walk, so no file is counted twice.
    let worktrees = target.worktrees.clone();
    for wt in &worktrees {
        let wt = wt.clone();
        let totals = tokio::task::spawn_blocking({
            let wt = wt.clone();
            move || walk_totals(&wt, &[])
        })
        .await
        .unwrap_or((0, 0));
        steps.push(PurgeStep {
            item: PurgedItem {
                kind: PurgedKind::Worktree,
                path: wt.to_string_lossy().into_owned(),
                files: totals.0,
                bytes: totals.1,
                outcome: PurgeOutcome::Planned,
            },
            action: Action::Worktree(wt),
        });
    }
    let inside = worktrees_inside(&target.path, &worktrees);
    let checkout = target.path.clone();
    let totals = tokio::task::spawn_blocking({
        let checkout = checkout.clone();
        move || walk_totals(&checkout, &inside)
    })
    .await
    .unwrap_or((0, 0));
    steps.push(PurgeStep {
        item: PurgedItem {
            kind: PurgedKind::Checkout,
            path: checkout.to_string_lossy().into_owned(),
            files: totals.0,
            bytes: totals.1,
            outcome: PurgeOutcome::Planned,
        },
        action: Action::Checkout(checkout.clone()),
    });

    // The server's incremental-scan cache.
    let cached = state.scan_cache.peek_repo(&target.project_id, &target.repo);
    steps.push(PurgeStep {
        item: PurgedItem {
            kind: PurgedKind::ServerScanCache,
            path: format!("scan-cache.json#{}/{}", target.project_id, target.repo),
            files: 0,
            bytes: cached.bytes,
            outcome: PurgeOutcome::Planned,
        },
        action: Action::ServerScanCache,
    });

    // Every folder that may hold run state: the one in use, the other default folder and the
    // move's staging folder (issue 342), so nothing an interrupted move left is missed.
    let state_dirs = checked_state_dirs(state.storage_roots.state_dirs(), &mut steps);

    // The CLI's cache and ledger, keyed by the canonical checkout path (computed now, while the
    // checkout still exists).
    for (i, cli_dir) in state_dirs.iter().enumerate() {
        let [cache, ledger, report] = repo_state_files_in(cli_dir, &checkout);
        for (kind, path) in [
            (PurgedKind::CliScanCache, cache),
            (PurgedKind::CliLedger, ledger),
            (PurgedKind::CliSavedReport, report),
        ] {
            // The folder in use lists all three; another folder only what is there.
            if i > 0 && std::fs::symlink_metadata(&path).is_err() {
                continue;
            }
            steps.push(file_step(kind, path, cli_dir));
        }
    }

    // A `camerata inspect` run over several repos keeps one cache and one ledger for the whole
    // set (`project-<n>-<hash>`), with a `.repos.json` listing the folders it covers. Any such
    // set that includes this checkout holds this repo's findings, so it goes too.
    for cli_dir in &state_dirs {
        for path in project_files_covering(cli_dir, &checkout) {
            let name = path.to_string_lossy().into_owned();
            let kind = if name.ends_with(".cache.json") {
                PurgedKind::CliScanCache
            } else if name.ends_with(".report.json") {
                PurgedKind::CliSavedReport
            } else {
                PurgedKind::CliLedger
            };
            steps.push(file_step(kind, path, cli_dir));
        }
    }

    // Claude Code session files (#889): every session on a saved inspection of the project AND
    // every session on the list of a run that covered this checkout or of a call the project
    // made with no run folder. The lists are what reaches a run that failed, was killed or never
    // saved an inspection, and the earlier attempt of a resumed run. The session files go
    // FIRST; a run folder or list is removed only when every session it names is clear, so a
    // failed removal leaves the ids a retry needs.
    struct Guarded {
        kind: PurgedKind,
        removes: PathBuf,
        state_dir: PathBuf,
        ids: Vec<String>,
        unreadable: Option<String>,
    }
    let mut guards: Vec<Guarded> = Vec::new();
    {
        let mut ids: Vec<String> = state
            .inspections
            .list(&target.project_id)
            .into_iter()
            .flat_map(|e| e.model_sessions)
            .map(|s| s.session_id)
            .collect();
        for cli_dir in &state_dirs {
            let mut lists: Vec<(PurgedKind, PathBuf, PathBuf)> = Vec::new();
            for run in crate::run_store::runs_covering(&cli_dir.join("runs"), &checkout) {
                lists.push((
                    PurgedKind::SavedRun,
                    run.clone(),
                    crate::session_lists::run_list_path(&run),
                ));
            }
            for list in crate::session_lists::loose_lists_for(cli_dir, &target.project_id) {
                lists.push((PurgedKind::ModelSessionList, list.clone(), list));
            }
            for (kind, removes, list) in lists {
                match crate::session_lists::read_list(&list) {
                    Ok(sessions) => {
                        let named: Vec<String> =
                            sessions.into_iter().map(|s| s.session_id).collect();
                        ids.extend(named.iter().cloned());
                        guards.push(Guarded {
                            kind,
                            removes,
                            state_dir: cli_dir.clone(),
                            ids: named,
                            unreadable: None,
                        });
                    }
                    // Never read as empty: an unreadable list is a refused step, so the record
                    // says sessions may remain, and the run folder that holds it stays.
                    Err(why) => {
                        steps.push(refused_step(
                            PurgedKind::ModelSessionFile,
                            &list,
                            why.clone(),
                        ));
                        guards.push(Guarded {
                            kind,
                            removes,
                            state_dir: cli_dir.clone(),
                            ids: Vec::new(),
                            unreadable: Some(why),
                        });
                    }
                }
            }
        }
        if let Some(claude_dir) = &state.storage_roots.claude_projects_dir {
            session_steps(claude_dir, ids, &mut steps).await;
        }
    }

    // Saved runs (`runs/<id>/`): the model answers of every run that inspected this checkout, and
    // the lists of calls that had no run folder, each once its sessions are removed.
    for g in guards {
        steps.push(guarded_file_step(
            g.kind,
            g.removes,
            &g.state_dir,
            g.ids,
            g.unreadable,
        ));
    }

    // Scan mirrors (issue 717): the private copies a killed scan left. Each run folder names the
    // repository it copies; an old copy of `scan-mirrors/` waiting for removal is searched too.
    // Then every old copy the state folder move was removing: each was verified in the new
    // folder first, so removing it loses nothing, and a part of one cannot be told apart by client.
    let owners: Vec<PathBuf> = std::iter::once(&checkout)
        .chain(worktrees.iter())
        .map(|p| p.canonicalize().unwrap_or_else(|_| p.clone()))
        .collect();
    for cli_dir in &state_dirs {
        let leftovers = camerata_api_types::state_dir::removal_leftovers(cli_dir);
        let mirror_dirs = std::iter::once(cli_dir.join(MIRRORS_DIR)).chain(
            leftovers
                .iter()
                .filter(|(_, entry)| entry == MIRRORS_DIR)
                .map(|(path, _)| path.clone()),
        );
        for dir in mirror_dirs {
            for run in mirror_runs_of(&dir, &owners, cli_dir) {
                let kind = if run.named {
                    PurgedKind::ScanMirror
                } else {
                    PurgedKind::UntraceableCopy
                };
                let name = run
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if let Some(why) = run.refused {
                    steps.push(refused_step(PurgedKind::ScanMirror, &run.path, why));
                } else if owner_is_alive(&name) {
                    let totals = walk_totals(&run.path, &[]);
                    steps.push(PurgeStep {
                        item: PurgedItem {
                            kind,
                            path: run.path.to_string_lossy().into_owned(),
                            files: totals.0,
                            bytes: totals.1,
                            outcome: PurgeOutcome::Planned,
                        },
                        action: Action::Skipped(
                            "the scan that made this copy is still running".to_string(),
                        ),
                    });
                } else {
                    steps.push(file_step(kind, run.path, cli_dir));
                }
            }
        }
        for (path, _) in &leftovers {
            steps.push(file_step(
                PurgedKind::UntraceableCopy,
                path.clone(),
                cli_dir,
            ));
        }
    }

    // In-memory copies.
    steps.push(PurgeStep {
        item: PurgedItem {
            kind: PurgedKind::InMemory,
            path: "memory:scan transcripts".to_string(),
            files: 0,
            bytes: 0,
            outcome: PurgeOutcome::Planned,
        },
        action: Action::Transcripts,
    });
    steps.push(PurgeStep {
        item: PurgedItem {
            kind: PurgedKind::InMemory,
            path: format!("memory:finished scan jobs of {}", target.project_id),
            files: 0,
            bytes: 0,
            outcome: PurgeOutcome::Planned,
        },
        action: Action::Jobs,
    });

    PurgePlan { steps }
}

/// A step that removes `path`, a path found inside the state folder `root`, once it is checked:
/// the real location of its parent must be inside the real state folder, so a link in the way
/// (a linked `runs` or `scan-mirrors` folder) can never carry the removal outside. A path that
/// fails the check becomes a refused step, recorded as failed with nothing removed.
/// The steps that remove the Claude Code session files of `ids` (each id once, malformed ids
/// skipped), or note that a recorded session is already gone.
pub(super) async fn session_steps(
    claude_dir: &Path,
    mut ids: Vec<String>,
    steps: &mut Vec<PurgeStep>,
) {
    ids.sort();
    ids.dedup();
    for id in ids.into_iter().filter(|id| is_session_id(id)) {
        let claude_dir = claude_dir.to_path_buf();
        let id_for_walk = id.clone();
        let dir_for_walk = claude_dir.clone();
        let found =
            tokio::task::spawn_blocking(move || find_session_paths(&dir_for_walk, &id_for_walk))
                .await
                .unwrap_or_default();
        if found.is_empty() {
            steps.push(PurgeStep {
                item: PurgedItem {
                    kind: PurgedKind::ModelSessionFile,
                    path: claude_dir
                        .join("*")
                        .join(format!("{id}.jsonl"))
                        .to_string_lossy()
                        .into_owned(),
                    files: 0,
                    bytes: 0,
                    outcome: PurgeOutcome::Planned,
                },
                action: Action::SessionAbsent,
            });
            continue;
        }
        for (path, is_dir) in found {
            let totals = walk_totals(&path, &[]);
            steps.push(PurgeStep {
                item: PurgedItem {
                    kind: PurgedKind::ModelSessionFile,
                    path: path.to_string_lossy().into_owned(),
                    files: totals.0,
                    bytes: totals.1,
                    outcome: PurgeOutcome::Planned,
                },
                action: if is_dir {
                    Action::SessionDir(path)
                } else {
                    Action::Session(path)
                },
            });
        }
    }
}

/// Why a saved run or a session list must stay for now (#889): the list could not be read, or a
/// session it names still has a file under the Claude Code folder (or there is no folder to
/// check). `None` when every session it names is clear, so the list may go.
pub(super) fn sessions_still_named(
    claude_dir: Option<&Path>,
    ids: &[String],
    unreadable: Option<&str>,
) -> Option<String> {
    if let Some(why) = unreadable {
        return Some(format!(
            "the session list {why}, so it is kept; fix it or check the Claude Code sessions by \
             hand"
        ));
    }
    let ids: Vec<&String> = ids.iter().filter(|id| is_session_id(id)).collect();
    if ids.is_empty() {
        return None;
    }
    let Some(claude_dir) = claude_dir else {
        return Some(
            "it names Claude Code sessions and there is no Claude Code session folder to check \
             them in, so it is kept"
                .to_string(),
        );
    };
    let left = ids
        .iter()
        .filter(|id| !find_session_paths(claude_dir, id).is_empty())
        .count();
    (left > 0).then(|| {
        format!(
            "{left} Claude Code session file(s) it names could not be removed, so it is kept; \
             delete again to retry"
        )
    })
}

/// Why the saved run folder or session list at `path` must stay, checked just before it is removed
/// (EM ruling on PR 930): [`sessions_still_named`] for the ids the plan read, and first the list
/// read again. Since #902 a project's own list has live writers (the project chat, development
/// console steps) that a delete does not stop, so a session can be listed after the plan read the
/// list; removing the list then would lose its id while its file remains. A list that now names an
/// id the plan did not read, or that can no longer be read, is kept and the item reads failed, so
/// deleting again finds the id. `path` is the list itself, or a run folder holding one.
pub(super) fn list_still_needed(
    claude_dir: Option<&Path>,
    path: &Path,
    ids: &[String],
    unreadable: Option<&str>,
) -> Option<String> {
    if unreadable.is_none() {
        let list = if path.is_dir() {
            crate::session_lists::run_list_path(path)
        } else {
            path.to_path_buf()
        };
        match crate::session_lists::read_list(&list) {
            Ok(now) => {
                let new = now
                    .iter()
                    .filter(|s| is_session_id(&s.session_id) && !ids.contains(&s.session_id))
                    .count();
                if new > 0 {
                    return Some(format!(
                        "it names {new} Claude Code session(s) started after this delete was \
                         planned, so it is kept; delete again to remove them"
                    ));
                }
            }
            Err(why) => {
                return Some(format!(
                    "the session list {why} just before it was to be removed, so it is kept; fix \
                     it or check the Claude Code sessions by hand"
                ))
            }
        }
    }
    sessions_still_named(claude_dir, ids, unreadable)
}

/// Remove the saved run folder or session list at `path` unless it must stay ([`list_still_needed`]),
/// all under the list's lock (#940) and with no model call of the list in flight (#1000). Every
/// writer of the list takes the same lock, so no write lands between the re-read and the removal:
/// a write that was under way when the deletion reached this step finishes first and the re-read
/// sees its id (the list is kept, the item reads failed), and a write that starts while the
/// deletion holds the lock waits and then starts a new list. A model call running when the
/// deletion reaches this step refuses it at once (#1042): the item reads failed with
/// [`CALLS_RUNNING_REFUSAL`], nothing is removed, and deleting again once the call has finished
/// removes the session file and then the list. The lock and calls files go with the list. A list
/// whose lock cannot be taken is kept. Blocking, but never for a call.
pub(super) fn remove_after_sessions(
    claude_dir: Option<&Path>,
    path: &Path,
    ids: &[String],
    unreadable: Option<&str>,
) -> PurgeOutcome {
    remove_after_sessions_with(claude_dir, path, ids, unreadable, remove_path)
}

/// [`remove_after_sessions`] with the removal itself given: the saved-run cleanup removes a run's
/// record before its folder.
pub(crate) fn remove_after_sessions_with(
    claude_dir: Option<&Path>,
    path: &Path,
    ids: &[String],
    unreadable: Option<&str>,
    remove: impl FnOnce(&Path) -> PurgeOutcome,
) -> PurgeOutcome {
    let list = if path.is_dir() {
        crate::session_lists::run_list_path(path)
    } else {
        path.to_path_buf()
    };
    // The list's lock, and no model call of the list in flight (#1000, #1042): a call running now
    // writes its session file until its process is gone, so the list that names it is never
    // removed under it. The delete does not wait for the call: it refuses at once.
    let held = match DeleteLocks::take(&list) {
        Ok(held) => held,
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
            return PurgeOutcome::Failed {
                error: CALLS_RUNNING_REFUSAL.to_string(),
            }
        }
        Err(e) => {
            return PurgeOutcome::Failed {
                error: format!(
                    "{}: the lock of its session list could not be taken ({e}), so it is kept; \
                     delete again to retry",
                    path.display()
                ),
            }
        }
    };
    if let Some(why) = list_still_needed(claude_dir, path, ids, unreadable) {
        return PurgeOutcome::Failed {
            error: format!("{}: {why}", path.display()),
        };
    }
    list_hooks::fire(&list, ListPoint::Removing);
    let outcome = remove(path);
    if outcome.is_clear() {
        if let Some(held) = &held {
            // Nothing of the list is left; a writer waiting on the lock file takes a new one.
            let _ = held.remove_files();
        }
    }
    outcome
}

/// The session list a saved run folder or a session list at `path` stands for.
fn list_at(path: &Path) -> PathBuf {
    if path.is_dir() {
        crate::session_lists::run_list_path(path)
    } else {
        path.to_path_buf()
    }
}

/// Whether a model call is in flight on the list `path` stands for (#1042). An unreadable calls
/// file counts as a call in flight: the delete is refused rather than risk the list of a running
/// call (fail closed).
pub(crate) fn call_in_flight_on(path: &Path) -> bool {
    calls_in_flight(&list_at(path)).unwrap_or(true)
}

/// The refusal of a whole delete when a model call is in flight on any list it would remove
/// (#1042): looked for before anything is removed, so the refusal changes nothing on disk. Every
/// session file the delete would remove first belongs to a list, so one call in flight keeps the
/// session files, the list and the records all as they were. The sentence is
/// [`CALLS_RUNNING_REFUSAL`], word for word. A call that starts after this look is on its list
/// before it starts, so the delete's own re-read of the list under its lock keeps the list.
pub(super) fn calls_running_refusal<'a>(
    lists: impl IntoIterator<Item = &'a Path>,
) -> Option<super::Refusal> {
    lists
        .into_iter()
        .any(call_in_flight_on)
        .then(|| super::Refusal::conflict("model_call_running", CALLS_RUNNING_REFUSAL))
}

/// The lists `plan` would remove: its saved runs' lists and its session lists.
pub(super) fn plan_lists(plan: &PurgePlan) -> Vec<&Path> {
    plan.steps
        .iter()
        .filter_map(|s| match &s.action {
            Action::SavedRun { path, .. } | Action::AfterSessions { path, .. } => {
                Some(path.as_path())
            }
            _ => None,
        })
        .collect()
}

/// The step that removes `path` (a saved run folder or a session list) once the sessions it names
/// are clear, in place of a plain [`file_step`].
pub(super) fn guarded_file_step(
    kind: PurgedKind,
    path: PathBuf,
    root: &Path,
    ids: Vec<String>,
    unreadable: Option<String>,
) -> PurgeStep {
    let mut step = file_step(kind, path, root);
    if let Action::File(path) = step.action {
        step.action = if kind == PurgedKind::SavedRun {
            Action::SavedRun {
                path,
                ids,
                unreadable,
            }
        } else {
            Action::AfterSessions {
                path,
                ids,
                unreadable,
            }
        };
    }
    step
}

/// The saved run folders `plan` removes: the folders whose locks [`HeldRuns::take`] must hold
/// before the plan is executed.
pub fn saved_runs(plan: &PurgePlan) -> Vec<PathBuf> {
    plan.steps
        .iter()
        .filter_map(|s| match &s.action {
            Action::SavedRun { path, .. } => Some(path.clone()),
            _ => None,
        })
        .collect()
}

/// The locks of the saved runs a delete removes (#815): taken after the plan and before anything
/// is removed, and held until each run's folder is gone, so no run can start, resume or be
/// rechecked on a folder the delete is removing. A run folder is never removed without its lock
/// ([`remove_saved_run`]).
#[derive(Default)]
pub struct HeldRuns {
    locks: HashMap<PathBuf, RunLock>,
    /// Folders whose lock could not be taken for a reason other than a live run, with the reason:
    /// kept by the delete, their items read failed.
    not_locked: HashMap<PathBuf, String>,
}

impl HeldRuns {
    /// Take the lock of every run folder in `dirs` ([`lock_for_delete`]). When a live process
    /// holds any of them, every lock taken is let go and the live runs are returned, each named
    /// (`<run id> (process <pid>)`): the caller refuses the whole delete before anything is
    /// removed. A folder that is not there needs no lock.
    pub fn take(dirs: impl IntoIterator<Item = PathBuf>) -> Result<Self, Vec<String>> {
        let mut held = Self::default();
        let mut live = Vec::new();
        for dir in dirs {
            if held.locks.contains_key(&dir) || held.not_locked.contains_key(&dir) {
                continue;
            }
            match lock_for_delete(&dir) {
                Ok(DeleteLock::Held(lock)) => {
                    held.locks.insert(dir, lock);
                }
                Ok(DeleteLock::Absent) => {}
                Err(RunStoreError::Busy(run)) => live.push(run),
                Err(e) => {
                    held.not_locked.insert(dir, e.to_string());
                }
            }
        }
        if live.is_empty() {
            Ok(held)
        } else {
            Err(live)
        }
    }

    /// The outcome for the run folder at `path` when no lock for it is held: kept, unless there
    /// is nothing there.
    fn unlocked(&mut self, path: &Path) -> PurgeOutcome {
        if let Some(why) = self.not_locked.remove(path) {
            return PurgeOutcome::Failed {
                error: format!(
                    "{}: the run's lock could not be taken ({why}), so it is kept; delete again \
                     to retry",
                    path.display()
                ),
            };
        }
        match std::fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => PurgeOutcome::AlreadyAbsent,
            _ => PurgeOutcome::Failed {
                error: format!(
                    "{}: the run's lock was not taken, so it is kept; delete again to retry",
                    path.display()
                ),
            },
        }
    }
}

/// The refusal of a whole delete while saved runs it would remove are live (#815): `live` names
/// each run, `of` is what the runs belong to ("repository", "project").
pub(super) fn live_runs_refusal(of: &str, live: &[String]) -> super::Refusal {
    super::Refusal::conflict(
        "scan_in_progress",
        format!(
            "A saved run of this {of} is being worked on right now: {}. Wait for it to finish or \
             stop it, then delete again. Nothing was deleted.",
            live.join(", ")
        ),
    )
}

/// Remove the saved run folder at `path` under the lock `held` holds for it (#815) and its session
/// list's lock ([`remove_after_sessions_with`], #940), once every session it names is clear
/// ([`list_still_needed`]): `run.json` marked first and then the folder. The run lock is let go
/// only after. A folder whose lock is not held is kept.
pub(super) async fn remove_saved_run(
    held: &mut HeldRuns,
    claude_dir: Option<PathBuf>,
    path: PathBuf,
    ids: Vec<String>,
    unreadable: Option<String>,
) -> PurgeOutcome {
    let Some(lock) = held.locks.remove(&path) else {
        return held.unlocked(&path);
    };
    // The session list's lock too (#940), taken after the run's own lock as the saved-run cleanup
    // takes them, so no session id listed since the plan is lost with the folder.
    let outcome = run_blocking(move || {
        remove_after_sessions_with(
            claude_dir.as_deref(),
            &path,
            &ids,
            unreadable.as_deref(),
            remove_run_folder,
        )
    })
    .await;
    // Let go only now: the folder is gone, or kept as it was.
    drop(lock);
    outcome
}

/// Remove a run folder: `run.json` is first renamed to [`DELETING_RECORD_FILE`], so from then on
/// nothing can open or list the run even if the rest cannot be removed, while the next delete
/// still finds the folder by its marked record and removes the rest; then the folder with
/// `lock.json`. A link is removed as a link: what it points to is not followed.
pub(crate) fn remove_run_folder(path: &Path) -> PurgeOutcome {
    let is_link = std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
    if !is_link {
        let record = path.join("run.json");
        // Already marked by an earlier delete, or never written: nothing to rename.
        if std::fs::symlink_metadata(&record).is_ok() {
            if let Err(e) = std::fs::rename(&record, path.join(DELETING_RECORD_FILE)) {
                return PurgeOutcome::Failed {
                    error: format!("{}: {e}", record.display()),
                };
            }
        }
    }
    if folder_removal_fails(path) {
        return PurgeOutcome::Failed {
            error: format!("{}: the folder could not be removed", path.display()),
        };
    }
    remove_path(path)
}

/// Run folders whose removal a test makes fail once, after the record step: a folder that cannot
/// be removed part way, for every user, root included.
#[cfg(test)]
pub(crate) static FAIL_FOLDER_REMOVAL: std::sync::Mutex<Vec<PathBuf>> =
    std::sync::Mutex::new(Vec::new());

/// Whether a test made the removal of the folder at `path` fail (once). Outside tests, never.
pub(crate) fn folder_removal_fails(path: &Path) -> bool {
    #[cfg(test)]
    {
        let mut fail = FAIL_FOLDER_REMOVAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(at) = fail.iter().position(|p| p == path) {
            fail.remove(at);
            return true;
        }
    }
    let _ = path;
    false
}

fn file_step(kind: PurgedKind, path: PathBuf, root: &Path) -> PurgeStep {
    if let Some(why) = outside_state_folder(&path, root) {
        return refused_step(kind, &path, why);
    }
    let totals = walk_totals(&path, &[]);
    PurgeStep {
        item: PurgedItem {
            kind,
            path: path.to_string_lossy().into_owned(),
            files: totals.0,
            bytes: totals.1,
            outcome: PurgeOutcome::Planned,
        },
        action: Action::File(path),
    }
}

/// The state folders the purge may read and remove under. The first (the one in use) is always
/// kept. Another folder that is a link, or that sits inside the first by name (the move's staging
/// folder) but resolves outside it, is its own root: every later check would compare against the
/// link's target and pass. It is dropped and recorded as a refused step, so nothing under it is
/// removed and the record says so.
fn checked_state_dirs(dirs: Vec<PathBuf>, steps: &mut Vec<PurgeStep>) -> Vec<PathBuf> {
    let first = dirs.first().cloned();
    let real_first = first.as_ref().and_then(|f| f.canonicalize().ok());
    let mut kept = Vec::with_capacity(dirs.len());
    for (i, dir) in dirs.into_iter().enumerate() {
        if i > 0 {
            let is_link = std::fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_symlink());
            let inside_by_name = first.as_ref().is_some_and(|f| dir.starts_with(f));
            let escapes = inside_by_name
                && match (dir.canonicalize().ok(), &real_first) {
                    (Some(real), Some(root)) => !real.starts_with(root),
                    _ => false,
                };
            if is_link || escapes {
                let why = if is_link {
                    "a link, not a folder: not followed"
                } else {
                    "resolves outside the state folder: not removed"
                };
                steps.push(refused_step(PurgedKind::ScanMirror, &dir, why.to_string()));
                continue;
            }
        }
        kept.push(dir);
    }
    kept
}

fn refused_step(kind: PurgedKind, path: &Path, why: String) -> PurgeStep {
    PurgeStep {
        item: PurgedItem {
            kind,
            path: path.to_string_lossy().into_owned(),
            files: 0,
            bytes: 0,
            outcome: PurgeOutcome::Planned,
        },
        action: Action::Refused(why),
    }
}

/// `Some(why)` when removing `path` could reach outside the state folder `root`. A path that is
/// itself a link is fine (removing it removes the link only); the folder it sits in must be real
/// and inside `root`. Nothing that cannot be resolved can be removed, so those pass.
fn outside_state_folder(path: &Path, root: &Path) -> Option<String> {
    let (Some(parent), Ok(real_root)) = (path.parent(), root.canonicalize()) else {
        return None;
    };
    match parent.canonicalize() {
        Ok(real) if !real.starts_with(&real_root) => {
            Some("resolves outside the state folder: not removed".to_string())
        }
        _ => None,
    }
}

/// Remove one file or directory tree, mapping "was not there" to `AlreadyAbsent`.
pub(super) fn remove_path(path: &Path) -> PurgeOutcome {
    if let Err(blocked) = ensure_not_real_location_in_test(path) {
        return PurgeOutcome::Failed {
            error: blocked.to_string(),
        };
    }
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return PurgeOutcome::AlreadyAbsent,
        Err(e) => {
            return PurgeOutcome::Failed {
                error: e.to_string(),
            }
        }
    };
    let result = if meta.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    match result {
        Ok(()) => PurgeOutcome::Removed,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => PurgeOutcome::AlreadyAbsent,
        Err(e) => PurgeOutcome::Failed {
            error: format!("{}: {e}", path.display()),
        },
    }
}

/// Execute `plan` against `target`, returning every item with its real outcome. Every step runs
/// even after a failure (the record must be the truth about what remains), in plan order. `held`
/// holds the locks of the plan's saved runs ([`HeldRuns::take`] of [`saved_runs`]): a run folder
/// whose lock it does not hold is kept.
pub async fn execute(
    state: &AppState,
    target: &GuardedTarget,
    plan: PurgePlan,
    held: &mut HeldRuns,
) -> Vec<PurgedItem> {
    let mut done = Vec::with_capacity(plan.steps.len());
    for PurgeStep { mut item, action } in plan.steps {
        item.outcome = match action {
            Action::Worktree(path) => {
                // Let git unregister it first (it removes the directory too); whatever it leaves
                // is removed directly. "Already absent" only if it was not there to begin with.
                let existed = std::fs::symlink_metadata(&path).is_ok();
                if existed {
                    let p = path.to_string_lossy().into_owned();
                    let _ = workspace::git(
                        Some(&target.path),
                        &["worktree", "remove", "--force", "--force", &p],
                    )
                    .await;
                }
                match run_blocking(move || remove_path(&path)).await {
                    PurgeOutcome::AlreadyAbsent if existed => PurgeOutcome::Removed,
                    other => other,
                }
            }
            Action::Checkout(path) => {
                // Unregister every worktree record before the checkout (and its .git) goes.
                let _ = workspace::git(Some(&path), &["worktree", "prune"]).await;
                let owner = path.parent().map(Path::to_path_buf);
                let ws_root = state.settings.workspace_root().map(|w| {
                    crate::onboard::finding_context::canonicalize_existing_prefix(Path::new(&w))
                });
                let outcome = run_blocking(move || remove_path(&path)).await;
                if outcome.is_clear() {
                    if let (Some(owner), Some(ws_root)) = (owner, ws_root) {
                        remove_empty_owner_dir(&owner, &ws_root);
                    }
                }
                outcome
            }
            Action::ServerScanCache => {
                state
                    .scan_cache
                    .remove_repo(&target.project_id, &target.repo);
                // The slice is gone either way; "absent" only when there was nothing to take.
                if item.bytes == 0 {
                    PurgeOutcome::AlreadyAbsent
                } else {
                    PurgeOutcome::Removed
                }
            }
            Action::File(path) | Action::Session(path) | Action::SessionDir(path) => {
                run_blocking(move || remove_path(&path)).await
            }
            Action::AfterSessions {
                path,
                ids,
                unreadable,
            } => {
                let claude = state.storage_roots.claude_projects_dir.clone();
                run_blocking(move || {
                    remove_after_sessions(claude.as_deref(), &path, &ids, unreadable.as_deref())
                })
                .await
            }
            Action::SavedRun {
                path,
                ids,
                unreadable,
            } => {
                let claude = state.storage_roots.claude_projects_dir.clone();
                remove_saved_run(held, claude, path, ids, unreadable).await
            }
            Action::SessionAbsent => PurgeOutcome::AlreadyAbsent,
            Action::Refused(why) => PurgeOutcome::Failed {
                error: format!("{}: {why}", item.path),
            },
            Action::Skipped(reason) => PurgeOutcome::Skipped { reason },
            Action::Transcripts => {
                state.transcripts.clear(crate::SCAN_AUDIT_KEY);
                PurgeOutcome::Removed
            }
            Action::Jobs => {
                let n = state.jobs.remove_finished_for_project(&target.project_id);
                if n == 0 {
                    PurgeOutcome::AlreadyAbsent
                } else {
                    PurgeOutcome::Removed
                }
            }
        };
        if item.kind == PurgedKind::UntraceableCopy {
            // Their folder names belong to the operator's log, never to a client's record.
            tracing::info!(path = %item.path, outcome = ?item.outcome, "untraceable copy purged");
        }
        done.push(item);
    }
    collapse_untraceable(done)
}

/// One record item for all the untraceable copies, holding a count only (PO ruling, #717): the
/// record is the client's, and these copies may hold another client's files.
fn collapse_untraceable(items: Vec<PurgedItem>) -> Vec<PurgedItem> {
    let (copies, mut rest): (Vec<_>, Vec<_>) = items
        .into_iter()
        .partition(|i| i.kind == PurgedKind::UntraceableCopy);
    if copies.is_empty() {
        return rest;
    }
    let files = copies.iter().map(|i| i.files).sum();
    let bytes = copies.iter().map(|i| i.bytes).sum();
    let all_clear = copies.iter().all(|i| i.outcome.is_clear());
    let count = copies.len();
    let (path, outcome) = if all_clear {
        (
            format!(
                "{count} untraceable working cop{} also removed",
                if count == 1 { "y" } else { "ies" }
            ),
            PurgeOutcome::Removed,
        )
    } else if copies.iter().all(|i| i.outcome == PurgeOutcome::Planned) {
        (
            format!(
                "{count} untraceable working cop{} will also be removed",
                if count == 1 { "y" } else { "ies" }
            ),
            PurgeOutcome::Planned,
        )
    } else {
        let left = copies.iter().filter(|i| !i.outcome.is_clear()).count();
        // Only live scans left: skipped on purpose, not a failure.
        let only_live = copies
            .iter()
            .all(|i| i.outcome.is_clear() || matches!(i.outcome, PurgeOutcome::Skipped { .. }));
        let outcome = if only_live {
            PurgeOutcome::Skipped {
                reason: "the scan that made a copy is still running".to_string(),
            }
        } else {
            PurgeOutcome::Failed {
                error: "see the operator's log".to_string(),
            }
        };
        (
            format!("{count} untraceable working copies, {left} not removed"),
            outcome,
        )
    };
    rest.push(PurgedItem {
        kind: PurgedKind::UntraceableCopy,
        path,
        files,
        bytes,
        outcome,
    });
    rest
}

async fn run_blocking(f: impl FnOnce() -> PurgeOutcome + Send + 'static) -> PurgeOutcome {
    tokio::task::spawn_blocking(f)
        .await
        .unwrap_or_else(|e| PurgeOutcome::Failed {
            error: format!("removal task failed: {e}"),
        })
}

/// Remove the `<owner>` folder of a checkout once it is EMPTY, and only when it sits strictly
/// inside the workspace root. `remove_dir` fails on a non-empty directory, which is the check.
fn remove_empty_owner_dir(owner: &Path, workspace_root: &Path) {
    let owner = crate::onboard::finding_context::canonicalize_existing_prefix(owner);
    if owner != workspace_root && owner.starts_with(workspace_root) {
        let _ = std::fs::remove_dir(&owner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_uuid_shaped_ids_may_become_path_components() {
        assert!(is_session_id("6f1d2c3a-1111-4222-8333-444455556666"));
        assert!(!is_session_id("../../etc/passwd"));
        assert!(!is_session_id(""));
        assert!(!is_session_id("6f1d2c3a11114222833344445555666677"));
        assert!(!is_session_id("6f1d2c3a-1111-4222-8333-44445555666/"));
        assert!(!is_session_id("zzzzzzzz-1111-4222-8333-444455556666"));
    }

    #[test]
    fn walk_totals_counts_files_and_bytes_and_honours_skips() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::write(root.join("a/one"), "12345").unwrap();
        std::fs::write(root.join("a/b/two"), "123").unwrap();
        std::fs::create_dir_all(root.join("skipme")).unwrap();
        std::fs::write(root.join("skipme/three"), "1234567890").unwrap();

        assert_eq!(walk_totals(root, &[]), (3, 18));
        assert_eq!(walk_totals(root, &[root.join("skipme")]), (2, 8));
        assert_eq!(walk_totals(&root.join("a/one"), &[]), (1, 5));
        assert_eq!(walk_totals(&root.join("missing"), &[]), (0, 0));
    }

    /// A worktree reported through an alias of the checkout's real path is still recognised as
    /// inside it, so the checkout's walk skips it and no file is counted twice.
    #[cfg(unix)]
    #[test]
    fn worktrees_inside_compares_canonical_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().canonicalize().unwrap().join("real");
        std::fs::create_dir_all(real.join("checkout/.camerata-worktrees/wt")).unwrap();
        std::fs::create_dir_all(real.join("elsewhere/wt")).unwrap();
        let alias = tmp.path().canonicalize().unwrap().join("alias");
        std::os::unix::fs::symlink(&real, &alias).unwrap();

        let inside = worktrees_inside(
            &real.join("checkout"),
            &[
                alias.join("checkout/.camerata-worktrees/wt"),
                alias.join("elsewhere/wt"),
            ],
        );

        assert_eq!(inside, vec![real.join("checkout/.camerata-worktrees/wt")]);
        // And the checkout's walk then skips it.
        std::fs::write(real.join("checkout/.camerata-worktrees/wt/f"), "12345").unwrap();
        std::fs::write(real.join("checkout/g"), "123").unwrap();
        assert_eq!(walk_totals(&real.join("checkout"), &inside), (1, 3));
    }

    #[cfg(unix)]
    #[test]
    fn walk_totals_does_not_follow_symbolic_links() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::create_dir_all(root.join("real")).unwrap();
        std::fs::write(root.join("real/f"), "abcd").unwrap();
        std::fs::create_dir_all(root.join("tree")).unwrap();
        std::os::unix::fs::symlink(root.join("real"), root.join("tree/link")).unwrap();
        // The link counts as one entry; the real directory behind it is not walked through it.
        assert_eq!(walk_totals(&root.join("tree"), &[]).0, 1);
    }

    #[test]
    fn session_paths_are_found_in_every_project_folder_by_id_only() {
        let tmp = tempfile::tempdir().unwrap();
        let claude = tmp.path();
        let id = "6f1d2c3a-1111-4222-8333-444455556666";
        let other = "9d1c0000-0000-4000-8000-000000000000";
        for dir in ["-work-a", "-work-b"] {
            std::fs::create_dir_all(claude.join(dir)).unwrap();
        }
        std::fs::write(claude.join(format!("-work-a/{id}.jsonl")), "x").unwrap();
        std::fs::create_dir_all(claude.join(format!("-work-b/{id}"))).unwrap();
        std::fs::write(claude.join(format!("-work-b/{other}.jsonl")), "x").unwrap();
        std::fs::write(claude.join("loose.jsonl"), "x").unwrap();

        let mut found = find_session_paths(claude, id);
        found.sort();
        assert_eq!(found.len(), 2);
        assert!(found
            .iter()
            .any(|(p, dir)| !dir && p.ends_with(format!("{id}.jsonl"))));
        assert!(found.iter().any(|(p, dir)| *dir && p.ends_with(id)));
        assert!(find_session_paths(claude, "11111111-1111-4111-8111-111111111111").is_empty());
    }

    #[test]
    fn remove_path_maps_absent_removed_and_blocked() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("f");
        std::fs::write(&file, "x").unwrap();
        assert_eq!(remove_path(&file), PurgeOutcome::Removed);
        assert_eq!(remove_path(&file), PurgeOutcome::AlreadyAbsent);
        let dir = tmp.path().join("d/e");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("g"), "x").unwrap();
        assert_eq!(remove_path(&tmp.path().join("d")), PurgeOutcome::Removed);
        assert!(!tmp.path().join("d").exists());
    }

    /// The execution-level proof that no test can delete a real location: even handed a path
    /// under the real home directly (bypassing the guard and the injected roots), `remove_path`
    /// refuses. The path does not exist, and nothing is created by asking.
    #[test]
    fn remove_path_refuses_a_real_user_location_from_a_test_process() {
        let Some(home) = dirs::home_dir() else {
            return;
        };
        for probe in [
            home.join("camerata-purge-probe-that-does-not-exist"),
            home.join(".claude")
                .join("projects")
                .join("-probe")
                .join("6f1d2c3a-1111-4222-8333-444455556666.jsonl"),
        ] {
            let outcome = remove_path(&probe);
            assert!(
                matches!(&outcome, PurgeOutcome::Failed { error } if error.contains("test process")),
                "{outcome:?}"
            );
            assert!(!probe.exists());
        }
    }

    #[test]
    fn an_owner_folder_is_removed_only_when_empty_and_inside_the_workspace() {
        let tmp = tempfile::tempdir().unwrap();
        let ws = tmp.path().canonicalize().unwrap().join("work");
        let owner = ws.join("acme");
        std::fs::create_dir_all(&owner).unwrap();
        // Not empty: stays.
        std::fs::create_dir_all(owner.join("other-repo")).unwrap();
        remove_empty_owner_dir(&owner, &ws);
        assert!(owner.exists());
        // Empty: goes.
        std::fs::remove_dir(owner.join("other-repo")).unwrap();
        remove_empty_owner_dir(&owner, &ws);
        assert!(!owner.exists());
        // The workspace root itself is never removed, even when empty.
        remove_empty_owner_dir(&ws, &ws);
        assert!(ws.exists());
        // Outside the workspace root: untouched.
        let elsewhere = tmp.path().canonicalize().unwrap().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        remove_empty_owner_dir(&elsewhere, &ws);
        assert!(elsewhere.exists());
    }
}
