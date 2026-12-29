//! "Rescan changes": the delta retest between the inspected commit and now.
//!
//! After a re-fetch (or any time the checkout has moved past the inspection) the operator wants to
//! know what changed in the code, not to pay for the whole audit again. The engine already audits
//! only the files that differ from a prior scan manifest and carries forward the prior findings
//! for the rest (`onboard::audit_repos`, `scan_cache::partition`); the deterministic floor always
//! runs over everything. This module builds that prior from facts instead of from a cache:
//!
//! - which files changed comes from the diff between the inspected commit and HEAD (plus whatever
//!   is uncommitted), read through gitoxide with no system git (#587), so the answer is correct
//!   even though the server's own cache was purged when the source was deleted. A diff that
//!   cannot be made rescans that repository in full and says so (the PO's ruling), never in part;
//! - what the unchanged files' findings were, and what was made of each rule there (#1798), comes
//!   from the persisted inspection entry.
//!
//! Every repo of the inspection is re-run together, because the result REPLACES the project's
//! current inspection: a delta that covered one repo of two would drop the other repo's findings
//! from the review and the exports. So every repo the inspection covered must have its source on
//! disk; if one does not, the operator is told which to re-fetch.
//!
//! The rules are compared too ([`super::rescan_rules`], #1635): when the code is the same and a
//! rule the inspection ran with is not, the answer says so and offers a full inspection.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use axum::extract::{Path as AxPath, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use camerata_api_types::audit::RuleConvention;
use camerata_api_types::rescan::{RescanRules, NOTHING_CHANGED};
use camerata_rules::rule_names::carries_made_up_mark;

use super::git::{self, commit_exists, head_sha};
use super::resolution::source_deleted_refusal;
use super::status::{deleted_record, project_and_repo, resolve_dir, source_status};
use super::{rescan_rules, Refusal};
use crate::ai_audit::RuleRecommendation;
use crate::inspections::InspectionEntry;
use crate::onboard::earlier_rules::judgments_of;
use crate::onboard::{Finding, ScanReport};
use crate::reinspection::importers::{self, ImporterSearch};
use crate::scan_cache::{content_fingerprint, RuleJudgments, ScanManifest, MANIFEST_VERSION};
use crate::scan_ledger::RuleTier;
use crate::AppState;

/// What a "Rescan changes" request produced.
#[derive(Debug)]
pub enum RescanOutcome {
    /// Nothing differs from the inspection, in the code of any repo or in the rules it ran with:
    /// no job was started.
    NothingChanged,
    /// The code is the same, but the rules the inspection ran with are not, or could not be
    /// compared (#1635): no job was started and the saved inspection is as it was.
    RulesDiffer(RescanRules),
    /// A delta job is running; poll it like any audit job.
    Started {
        job_id: String,
        notes: Vec<String>,
        /// Files that differ from the inspection, across every repo.
        changed_files: usize,
        /// The requested repo's commits, `from` the inspected one `to` HEAD.
        from_sha: String,
        to_sha: String,
        commits_newer: Option<u64>,
        /// #791: what was also read because it imports a changed file. `None` when the request
        /// did not tick **Also read files that import a changed file**.
        importers: Option<ImportersRead>,
        /// #1635: what to say about the rules, when they changed too or could not be compared.
        rules: Option<RescanRules>,
    },
}

/// What a "Rescan changes" request asks for beyond the changed files (#791). An empty body is
/// the default: the changed files only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RescanRequest {
    /// **Also read files that import a changed file**: off unless the request says so. A Fix
    /// verification never sends it.
    #[serde(default)]
    pub read_importers: bool,
}

/// One file read because it imports a changed file, and the repository it is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoImporter {
    pub repo: String,
    pub importer: crate::reinspection::importers::Importer,
}

/// Every file a ticked rescan also read because it imports a changed file (#791).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportersRead {
    /// How many files, across every repository.
    pub files: usize,
    /// Their counted lines.
    pub lines: usize,
    /// Each file, by repository then path.
    pub list: Vec<RepoImporter>,
}

/// Every path named by `git diff --name-status -z -M` output: both sides of a rename or copy,
/// the path of an add, modify, delete or type change. Pure.
pub fn parse_name_status_z(stdout: &[u8]) -> HashSet<String> {
    let mut parts = stdout
        .split(|b| *b == 0)
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .filter(|p| !p.is_empty());
    let mut paths = HashSet::new();
    while let Some(status) = parts.next() {
        // `R100` / `C75` carry two paths; everything else carries one.
        let takes = if status.starts_with(['R', 'C']) { 2 } else { 1 };
        for _ in 0..takes {
            if let Some(path) = parts.next() {
                paths.insert(path);
            }
        }
    }
    paths
}

/// Every path in `git status --porcelain -z --untracked-files=all` output (the uncommitted
/// changes), including the old side of a rename. Pure.
pub fn parse_porcelain_z(stdout: &[u8]) -> HashSet<String> {
    let mut entries = stdout
        .split(|b| *b == 0)
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .filter(|p| !p.is_empty());
    let mut paths = HashSet::new();
    while let Some(entry) = entries.next() {
        if entry.len() < 4 {
            continue;
        }
        let renamed = entry.starts_with(['R', 'C']) || entry[1..2].starts_with(['R', 'C']);
        paths.insert(entry[3..].to_string());
        if renamed {
            if let Some(old) = entries.next() {
                paths.insert(old);
            }
        }
    }
    paths
}

/// Whether the AI review ran and completed on the inspection that produced `report`. The same
/// meaning as `ScanManifest::ai_covered`: an AI-off, blocked or AI-errored run must never be
/// treated as "the AI looked and found nothing".
fn ai_covered(report: &ScanReport) -> bool {
    report.ai_review_ran_or_had_no_file_to_read()
        && report.ai_review_complete()
        && report.ai_blocked_reason.is_none()
        && !report.blocked
}

/// Whether `finding` came from the AI (semantic) review, which the delta carries forward for
/// unchanged files. The deterministic floor and the preview linters are recomputed over the
/// whole tree every run and must NOT be carried (they would duplicate).
///
/// H12: the finding's own producer decides, when it recorded one
/// ([`crate::onboard::PRODUCED_TIER_CAPTURE`]). The model can report under a floor rule id, such as
/// a hardcoded secret the floor's patterns missed; the ledger holds that id as a deterministic rule
/// (the tier is whichever ran first), so judging by the ledger dropped the model's finding from the
/// delta and the file's problem vanished from the next report. A finding saved before the producer
/// was recorded falls back to the tier its rule ran under, and an `AI-` id the ledger does not name
/// (a name the model invented, or a library rule that only the reviewer judges) is semantic: it is
/// carried, never lost. The checker's own `AI-` rule is in the ledger of every run it ran in.
fn is_ai_advisory(finding: &Finding, report: &ScanReport) -> bool {
    if finding.preview {
        return false;
    }
    if let Some(producer) = finding.captures.get(crate::onboard::PRODUCED_TIER_CAPTURE) {
        return producer == "semantic";
    }
    match report.ledger.rule(&finding.rule_id) {
        Some(entry) => entry.tier == RuleTier::Semantic,
        None => carries_made_up_mark(&finding.rule_id),
    }
}

/// One repo's contribution to the synthetic prior.
pub(super) struct RepoDelta {
    /// Fingerprints of every current file that did NOT change and need not be read again.
    pub(super) unchanged: BTreeMap<String, String>,
    /// How many current files differ from the inspection.
    pub(super) changed: usize,
    /// How many files did not change and are read again all the same ([`joined_with_the_reviewer`]),
    /// while others are not.
    pub(super) read_again: usize,
    /// The inspection's AI findings for the files in `unchanged`, and all that the comparison of the
    /// app with its server made.
    pub(super) carried: Vec<Finding>,
}

/// The rows of the reviewer in `repo` that a row of a check or a linter took in
/// (`review_tree::collapse`), and the files where nobody can say what such a row was. The check's
/// row is made again by its check alone. The reviewer's row is saved with the inspection
/// (`scan_ledger::JoinedRows`) and carried on; where it is not, as in an inspection from before
/// they were saved, its severity and its words come back only when the reviewer reads the file.
fn joined_with_the_reviewer(repo: &str, report: &ScanReport) -> (Vec<Finding>, HashSet<String>) {
    let mut rows: Vec<Finding> = Vec::new();
    let mut read_again = HashSet::new();
    let of_a_check = report
        .findings
        .iter()
        .filter(|f| f.repo.eq_ignore_ascii_case(repo) && !is_ai_advisory(f, report));
    for host in of_a_check {
        match report.ledger.joined().taken_in_by(host) {
            Some(taken) => rows.extend(taken.into_iter().cloned()),
            None => {
                read_again.insert(host.path.clone());
            }
        }
    }
    (rows, read_again)
}

/// Build the prior for one repo from the current tree and the set of changed paths.
pub(super) fn repo_delta(
    repo: &str,
    current: &[(String, String)],
    changed: &HashSet<String>,
    entry: &InspectionEntry,
) -> RepoDelta {
    let (taken_in, joined) = joined_with_the_reviewer(repo, &entry.report);
    let is_kept = |path: &String| !changed.contains(path) && !joined.contains(path);
    let unchanged: BTreeMap<String, String> = current
        .iter()
        .filter(|(path, _)| is_kept(path))
        .map(|(path, content)| (path.clone(), content_fingerprint(content)))
        .collect();
    let changed_count = current
        .iter()
        .filter(|(path, _)| changed.contains(path))
        .count();
    let carried = entry
        .report
        .findings
        .iter()
        .filter(|f| {
            // A row about an app and its server is about two places, so the engine decides it.
            f.repo.eq_ignore_ascii_case(repo)
                && (is_kept(&f.path) || crate::app_server::earlier::is_of_the_comparison(f))
                && is_ai_advisory(f, &entry.report)
        })
        .cloned()
        .chain(taken_in.into_iter().filter(|f| is_kept(&f.path)))
        .collect();
    RepoDelta {
        read_again: match unchanged.len() {
            0 => 0,
            kept => current.len() - changed_count - kept,
        },
        unchanged,
        changed: changed_count,
        carried,
    }
}

/// What the inspection's AI review made of each rule in `repo` (#1798). Empty for an inspection
/// that was itself made of an earlier one before the judgments came along: what it says of a rule
/// is not known to be true of the files it did not read.
pub(super) fn earlier_judgments(repo: &str, report: &ScanReport) -> RuleJudgments {
    let ledger = &report.ledger;
    if ledger.incremental().is_some_and(|c| !c.judgments_carried) {
        return RuleJudgments::new();
    }
    let rules = report.provenance.audited_rule_ids.iter();
    let rules = rules.map(String::as_str);
    // A row of the reviewer that a check's row took in is carried on by itself, so what the check's
    // row says of it hides nothing.
    let (taken_in, _) = joined_with_the_reviewer(repo, report);
    let own = report.findings.iter().map(|f| {
        let mut f = f.clone();
        if !is_ai_advisory(&f, report) && ledger.joined().taken_in_by(&f).is_some() {
            f.flagged_by.retain(|by| by.tool.is_some());
        }
        f
    });
    let rows: Vec<Finding> = own.chain(taken_in).collect();
    judgments_of(ledger, repo, rules, &rows, |f| is_ai_advisory(f, report))
}

/// The places the inspection counted for each way of a rule in `repo` (#1839). `None` when nobody
/// recorded them, or when they count a part of the files only: a rescan from before the earlier
/// counts came along.
pub(super) fn earlier_conventions(repo: &str, report: &ScanReport) -> Option<Vec<RuleConvention>> {
    let carried = report.ledger.incremental();
    if carried.is_some_and(|c| !c.conventions_carried) {
        return None;
    }
    let records: Vec<RuleConvention> = report
        .conventions
        .iter()
        .filter(|c| c.repo.eq_ignore_ascii_case(repo))
        .cloned()
        .collect();
    let recorded = records.iter().any(|c| c.places_recorded);
    recorded.then_some(records)
}

/// The way that the inspection chose for each rule with options in `repo`.
pub(super) fn earlier_recommendations(repo: &str, report: &ScanReport) -> Vec<RuleRecommendation> {
    let is_here = |r: &&RuleRecommendation| r.repo.is_empty() || r.repo.eq_ignore_ascii_case(repo);
    if report.recommendations_by_repo.is_empty() {
        // An older report keeps one for each rule.
        let mut by_rule: Vec<_> = report.recommendations.values().filter(is_here).collect();
        by_rule.sort_by(|a, b| a.rule_id.cmp(&b.rule_id));
        return by_rule.into_iter().cloned().collect();
    }
    let by_repo = report.recommendations_by_repo.iter();
    by_repo.filter(is_here).cloned().collect()
}

/// Every path that differs between the commit `from` and the working tree at `to`: what `git
/// diff --name-status -z -M <from> <to>` names (both sides of a rename) plus what `git status
/// --porcelain -z --untracked-files=all` names (staged and unstaged changes, every untracked
/// file), read in process through gitoxide (no system git is needed: #587).
///
/// Renames are not paired: a rename is its deletion plus its addition, which names the same two
/// paths `-M` does. `Err` when the diff cannot be made, or meets a case it does not handle: a
/// rewrite it was told not to track, a submodule that changed between the commits or is in the
/// index at all, or an untracked folder or nested repository (each is one folder path to git,
/// while the scan reads every file under it, so a list naming the folder would leave those files
/// counted as unchanged; and a repository's own settings can hide an edit inside a submodule
/// from any status). The caller then rescans the repository in full, never in part. A dropped future stops it at its next check.
pub(super) async fn changed_paths(
    dir: &Path,
    from: &str,
    to: &str,
) -> Result<HashSet<String>, String> {
    let (dir, from, to) = (dir.to_path_buf(), from.to_string(), to.to_string());
    git::blocking_until_dropped(move |stop| changed_paths_blocking(&dir, &from, &to, stop))
        .await
        .unwrap_or_else(|why| Err(format!("the comparison stopped: {why}")))
}

fn changed_paths_blocking(
    dir: &Path,
    from: &str,
    to: &str,
    stop: &std::sync::atomic::AtomicBool,
) -> Result<HashSet<String>, String> {
    use gix::object::tree::diff::ChangeDetached;
    use gix::status::index_worktree::Item as WorktreeItem;
    use gix::status::Item;
    let repo = git::open_trusted(dir)?;
    let tree_of = |sha: &str| -> Result<gix::Tree<'_>, String> {
        let id = gix::ObjectId::from_hex(sha.as_bytes()).map_err(|e| e.to_string())?;
        let commit =
            git::commit_of(&repo, id).ok_or_else(|| format!("{sha} is not a commit here"))?;
        repo.find_commit(commit)
            .and_then(|c| c.tree())
            .map_err(|e| format!("the tree of {sha} could not be read: {e}"))
    };
    let (old, new) = (tree_of(from)?, tree_of(to)?);
    let mut paths = HashSet::new();
    let changes = repo
        .diff_tree_to_tree(
            &old,
            &new,
            gix::diff::Options::default().with_rewrites(None),
        )
        .map_err(|e| format!("the commits could not be compared: {e:?}"))?;
    for change in changes {
        if matches!(change, ChangeDetached::Rewrite { .. }) {
            return Err("the comparison met a rename it was told not to pair".to_string());
        }
        // A submodule's pointer names one folder, while the scan reads the files under it: the
        // list cannot say which of them changed.
        let was_a_submodule = matches!(
            &change,
            ChangeDetached::Modification { previous_entry_mode, .. } if previous_entry_mode.is_commit()
        );
        if change.entry_mode().is_commit() || was_a_submodule {
            return Err(format!(
                "the submodule at {} changed, and the files in it cannot be listed one by one",
                change.location()
            ));
        }
        // Folders are not files: git names only what is under them.
        if change.entry_mode().is_tree() {
            continue;
        }
        paths.insert(path_text(change.location())?);
    }
    if stop.load(std::sync::atomic::Ordering::Relaxed) {
        return Err("the comparison stopped".to_string());
    }
    // A submodule in the index is refused before the status is read. The status follows the
    // repository's own settings (`ignore` in `.gitmodules`, `diff.ignoreSubmodules`), which can
    // hide an edit inside a submodule, and a nested submodule is read with its own settings, so
    // no status can vouch that a submodule's files are unchanged. The scan reads them all.
    let index = repo
        .index_or_empty()
        .map_err(|e| format!("the index could not be read: {e:?}"))?;
    if let Some(entry) = index.entries().iter().find(|e| e.mode.is_submodule()) {
        return Err(format!(
            "the repository has a submodule at {}, and the files in it cannot be listed one by \
             one",
            entry.path(&index)
        ));
    }
    // A tracked file the index marks assume-unchanged or skip-worktree is never looked at by the
    // status below (gix-status skips such an entry whatever is on disk), so an edit to it would
    // keep its old findings (#1154). Each one is named as changed and the scan reads it, which
    // costs one read and can only add work. A path in conflict has one entry per stage: it is one
    // file. A sparse folder (one entry for every file under it, which are not on disk) cannot be
    // listed file by file, so the delta is refused and the repository is scanned in full.
    let hidden = gix::index::entry::Flags::ASSUME_VALID | gix::index::entry::Flags::SKIP_WORKTREE;
    for entry in index
        .entries()
        .iter()
        .filter(|e| e.flags.intersects(hidden))
    {
        if entry.mode.is_sparse() {
            return Err(format!(
                "the index holds the sparse folder {}, and the files in it cannot be listed one \
                 by one",
                entry.path(&index)
            ));
        }
        paths.insert(path_text(entry.path(&index))?);
    }
    // Uncommitted edits and new files count as changed too: the scan reads the working tree.
    let status = repo
        .status(gix::progress::Discard)
        .map_err(|e| format!("the working tree could not be compared: {e:?}"))?
        .untracked_files(gix::status::UntrackedFiles::Files)
        .index_worktree_rewrites(None)
        .tree_index_track_renames(gix::status::tree_index::TrackRenames::Disabled)
        .into_iter(None)
        .map_err(|e| format!("the working tree could not be compared: {e:?}"))?;
    for item in status {
        let item = item.map_err(|e| format!("the working tree could not be compared: {e:?}"))?;
        match &item {
            Item::IndexWorktree(WorktreeItem::Rewrite { .. }) => {
                return Err("the comparison met a rename it was told not to pair".to_string());
            }
            Item::IndexWorktree(WorktreeItem::DirectoryContents { entry, .. })
                if entry.status != gix::dir::entry::Status::Untracked =>
            {
                continue;
            }
            // An untracked folder or repository is one entry, while the scan reads the files in
            // it: the list cannot say which of them are new.
            Item::IndexWorktree(WorktreeItem::DirectoryContents { entry, .. })
                if !matches!(
                    entry.disk_kind,
                    Some(gix::dir::entry::Kind::File | gix::dir::entry::Kind::Symlink)
                ) =>
            {
                return Err(format!(
                    "{} is an untracked folder or repository, and the files in it cannot be \
                     listed one by one",
                    entry.rela_path
                ));
            }
            // A submodule's working tree or pointer changed: its folder is one entry. The index
            // check above refuses any submodule first, so this arm and the submodule half of the
            // next are a backstop, not the main guard.
            Item::IndexWorktree(WorktreeItem::Modification { entry, status, .. })
                if entry.mode.is_submodule()
                    || matches!(
                        status,
                        gix::status::plumbing::index_as_worktree::EntryStatus::Change(
                            gix::status::plumbing::index_as_worktree::Change::SubmoduleModification(
                                _
                            )
                        )
                    ) =>
            {
                return Err(format!(
                    "the submodule at {} changed, and the files in it cannot be listed one by one",
                    item.location()
                ));
            }
            Item::TreeIndex(gix::diff::index::ChangeRef::Rewrite { .. }) => {
                return Err("the comparison met a rename it was told not to pair".to_string());
            }
            Item::TreeIndex(change)
                if change.entry_mode().is_submodule()
                    || matches!(
                        change,
                        gix::diff::index::ChangeRef::Modification { previous_entry_mode, .. }
                            if previous_entry_mode.is_submodule()
                    ) =>
            {
                return Err(format!(
                    "the submodule at {} changed, and the files in it cannot be listed one by one",
                    change.location()
                ));
            }
            _ => {}
        }
        paths.insert(path_text(item.location())?);
    }
    Ok(paths)
}

/// A repository path as text. A path that is not UTF-8 cannot be matched against the files the
/// scan reads by name, so the comparison refuses it (and the repository is rescanned in full).
fn path_text(path: &gix::bstr::BStr) -> Result<String, String> {
    std::str::from_utf8(path)
        .map(str::to_string)
        .map_err(|_| format!("a changed path is not UTF-8 text: {path}"))
}

/// Start the delta rescan for the project that owns `repo_param`, reading the changed files
/// only. See the module docs.
pub async fn rescan_changes(
    state: &AppState,
    project_id: &str,
    repo_param: &str,
) -> Result<RescanOutcome, Refusal> {
    rescan_changes_with(state, project_id, repo_param, &RescanRequest::default()).await
}

/// Start the delta rescan as `request` asks (#791). See the module docs.
pub async fn rescan_changes_with(
    state: &AppState,
    project_id: &str,
    repo_param: &str,
    request: &RescanRequest,
) -> Result<RescanOutcome, Refusal> {
    let (project, repo) = project_and_repo(state, project_id, repo_param)?;
    // #791: the Importer files limit is read only when the box is ticked, so an unticked rescan
    // is exactly what it was. A limit that cannot be read refuses by name.
    let importer_limit = if request.read_importers {
        let limits = project
            .limits()
            .map_err(|e| Refusal::conflict("limits_unreadable", format!("Cannot start: {e}")))?;
        Some(limits.importer_files())
    } else {
        None
    };
    if let Some(record) = deleted_record(state, &project.id, &repo) {
        return Err(source_deleted_refusal(&repo, &record.completed_at));
    }
    let Some(entry) = state.inspections.latest(&project.id) else {
        return Err(no_inspection(&repo));
    };
    if entry.sha_for(&repo).is_none() {
        return Err(no_inspection(&repo));
    }
    let running = |job: Option<String>| {
        let why = "A scan is running for this project. Wait for it to finish or cancel it first.";
        Refusal::conflict("scan_in_progress", why).with_running_job(job)
    };
    if state.jobs.has_running_for_project(&project.id) || state.source_ops.scan_running(&project.id)
    {
        return Err(running(state.jobs.running_job_of(&project.id)));
    }
    // From here on this rescan is the project's inspection, for as long as it takes to find out
    // what changed. Whatever way out is taken below lets go of it.
    let claim = state
        .jobs
        .claim_start(Some(project.id.clone()))
        .map_err(|there| running(Some(there.job_id)))?;
    let mut claim = Some(claim);
    let answer = start_delta(state, project, repo, entry, importer_limit, &mut claim).await;
    // Nothing was started. Another window may show the job of this rescan by now, and it says there
    // what the rescan answers here.
    if let Some(claim) = claim {
        claim.refuse(match &answer {
            Ok(RescanOutcome::RulesDiffer(rules)) => rules.message.clone(),
            Ok(_) => NOTHING_CHANGED.to_string(),
            Err(refusal) => refusal.message.clone(),
        });
    }
    answer
}

/// Find out what changed since `entry` and start the inspection of it, which takes `claim`. The
/// claim stays when nothing was started.
async fn start_delta(
    state: &AppState,
    project: crate::project::Project,
    repo: String,
    entry: crate::inspections::InspectionEntry,
    importer_limit: Option<u64>,
    claim: &mut Option<crate::jobs::StartClaim>,
) -> Result<RescanOutcome, Refusal> {
    // #816: a rule library that did not load in full starts no inspection, so the rescan checks it
    // first, before it claims the repository, reads a file or lists a change: a refused start
    // changes nothing. `start_audit_job` checks again at the start itself.
    let (corpus, load_failures) = crate::load_corpus_for_scan(&camerata_rules::corpus_path()).await;
    let corpus = corpus.map(|c| c.parked_by(state.feature_flags.language_parking()));
    crate::refuse_short_rule_library(&load_failures).map_err(|refusal| {
        Refusal::conflict("rule_library_not_loaded", refusal.message)
            .with_rule_file(refusal.rule_file)
    })?;
    let Some(_claim) = state.source_ops.try_begin(&project.id, &repo) else {
        return Err(Refusal::conflict(
            "scan_in_progress",
            format!("Another operation on {repo} is already running. Wait for it to finish."),
        ));
    };

    // Every repo the inspection covered must be on disk with its inspected commit reachable.
    let mut prior = ScanManifest {
        version: MANIFEST_VERSION,
        // The inspection's own fingerprint: if the rule selection changed since, the engine's
        // `matches_rules` fails and it does a full re-scan, which is the right answer.
        rules_fingerprint: entry.rules_fingerprint.clone(),
        ai_covered: ai_covered(&entry.report),
        // The question the inspection's AI findings answered. An inspection that predates the
        // key has none, so the engine re-scans in full rather than trust answers it cannot
        // place.
        ai_key: entry.report.ledger.ai_key().cloned().unwrap_or_default(),
        clone_verdicts: state
            .scan_cache
            .get(&project.id)
            .map(|m| m.clone_verdicts)
            .unwrap_or_default(),
        ..ScanManifest::default()
    };
    let mut notes = Vec::new();
    let mut kept_files_notes = Vec::new();
    let mut changed_files = 0usize;
    let mut anything_differs = false;
    let mut requested: Option<(String, String, Option<u64>)> = None;
    let mut repo_names = Vec::new();
    // #791: each repository's importer search, when the box is ticked and its changes could be
    // listed (a repository rescanned in full reads every file anyway).
    let mut searches: BTreeMap<String, ImporterSearch> = BTreeMap::new();

    // An unusable list refuses the delta with its reason: it must never run on zero files.
    let scan_scope = crate::onboard::scope::ScanScope::of_project(Some(&project)).map_err(|why| {
        Refusal::conflict(
            "excluded_by_agreement_unusable",
            format!("Cannot start: Excluded by agreement in the inspection settings cannot be used: {why}."),
        )
    })?;
    for covered in &entry.repos {
        let Some(inspected) = covered.sha.as_deref() else {
            continue;
        };
        let name = covered.repo.clone();
        let Some(dir) = resolve_dir(state, &name) else {
            return Err(not_present(&name));
        };
        if let Some(record) = deleted_record(state, &project.id, &name) {
            return Err(source_deleted_refusal(&name, &record.completed_at));
        }
        if !matches!(
            source_status(state, &project.id, &name).await,
            super::status::RepoSourceStatus::Present { .. }
        ) {
            return Err(not_present(&name));
        }
        if !commit_exists(&dir, inspected).await {
            return Err(Refusal::conflict(
                "inspected_commit_unreachable",
                format!(
                    "The inspected commit {inspected} of {name} is not in this clone (history was \
                     rewritten). Run a full re-inspection instead."
                ),
            ));
        }
        let Some(head) = head_sha(&dir).await else {
            return Err(not_present(&name));
        };
        // The PO's ruling on #587: a list that cannot be made rescans this repository in full
        // and says so, never in part.
        let changed = changed_paths(&dir, inspected, &head).await;
        // A file over the read limit is a warning in the notes, as on a first inspection.
        notes.extend(
            crate::onboard::scope::over_limit_warnings(
                &[(name.clone(), dir.clone())],
                &scan_scope,
                true,
            )
            .await,
        );
        let current = {
            let dir = dir.clone();
            let repo_scope = scan_scope.for_repo(&name);
            tokio::task::spawn_blocking(move || {
                crate::onboard::read_local_repo_files(&dir, &repo_scope)
            })
            .await
            .map_err(|e| {
                Refusal::conflict(
                    "scan_in_progress",
                    format!("read task failed: {}", crate::crash_text::of_join(&e)),
                )
            })?
            .map_err(|e| not_present_because(&name, &e.to_string()))?
            .files
        };
        let listed = changed.is_ok();
        let changed: HashSet<String> = match changed {
            Ok(changed) => changed,
            Err(why) => {
                notes.push(format!(
                    "{name}: the files changed since the inspected commit {inspected} could not \
                     be listed ({why}), so every file of {name} is rescanned in full and no \
                     finding is carried forward for it."
                ));
                current.iter().map(|(path, _)| path.clone()).collect()
            }
        };
        // #791: ticked, the files that did not change and import a changed one are read too:
        // they leave the carried set and are audited with the changed files.
        let search = (importer_limit.is_some() && listed)
            .then(|| importers::direct_importers(&current, &changed));
        let read = match &search {
            Some(search) => importers::widened(&changed, search),
            None => changed.clone(),
        };
        let delta = repo_delta(&name, &current, &read, &entry);
        if !changed.is_empty() || head != inspected {
            anything_differs = true;
        }
        let extra = search.as_ref().map_or(0, |s| s.importers.len());
        changed_files += delta.changed - extra;
        if let Some(search) = search {
            notes.push(importers::repo_note(&name, &search));
            searches.insert(name.clone(), search);
        }
        if delta.read_again > 0 {
            kept_files_notes.push(read_again_note(&name, delta.read_again));
        }
        kept_files_notes.extend(set_aside_note(
            &name,
            inspected,
            &delta.unchanged,
            &entry.report,
        ));
        prior.files.insert(name.clone(), delta.unchanged);
        // A file of a kind that no inspection reads, such as an image, held no place that was
        // counted. One that is there and is not read any more, such as a file over the size limit,
        // may have held some.
        let there: HashSet<&str> = current.iter().map(|(path, _)| path.as_str()).collect();
        let is_gone = |path: &String| {
            !there.contains(path.as_str()) && crate::onboard::is_admissible_text(path)
        };
        if changed.iter().any(is_gone) {
            prior.files_gone.insert(name.clone());
        }
        prior
            .judgments
            .insert(name.clone(), earlier_judgments(&name, &entry.report));
        if let Some(records) = earlier_conventions(&name, &entry.report) {
            prior.conventions.insert(name.clone(), records);
        }
        prior
            .recommendations
            .insert(name.clone(), earlier_recommendations(&name, &entry.report));
        prior.findings.extend(delta.carried);
        // H11: the carried findings come from this inspection, so the incremental run can say
        // which commit they were last found at. Not when the inspection ran on a dirty tree:
        // the commit would then name a state that was not what the findings describe.
        if !covered.dirty {
            prior.commits.insert(name.clone(), inspected.to_string());
        }
        if covered.dirty {
            notes.push(format!(
                "{name}: the inspection ran on a tree with uncommitted changes; the delta is \
                 computed from the committed state ({inspected}). Consider a full re-inspection."
            ));
        }
        if name.eq_ignore_ascii_case(&repo) {
            let newer = git::commits_between(&dir, inspected, &head).await;
            requested = Some((inspected.to_string(), head.clone(), newer));
        }
        repo_names.push(name);
    }
    let Some((from_sha, to_sha, commits_newer)) = requested else {
        return Err(no_inspection(&repo));
    };
    // #791: past the Importer files limit nothing starts; the operator chose to read them all.
    if let Some(limit) = importer_limit {
        importers::within_limit(&searches, limit)
            .map_err(|why| Refusal::conflict("importer_files_over_limit", why))?;
    }
    let importers_read = importer_limit.map(|_| importers_read(&searches));
    // #1635: the rules come before "nothing changed": findings under a rule that was corrected
    // since are not today's answer, whether or not the code moved.
    let corpus = corpus.unwrap_or_default();
    let compared = |code| {
        rescan_rules::compare(
            &entry.report,
            crate::export_rules::rules_for_export(state, &project.id, &entry.report),
            &corpus,
            code,
        )
    };
    if !anything_differs {
        return Ok(compared(rescan_rules::Code::Same)
            .map_or(RescanOutcome::NothingChanged, RescanOutcome::RulesDiffer));
    }

    let request = project_scan_request(&project, &repo_names)
        .await
        .map_err(|e| {
            Refusal::conflict("scan_in_progress", format!("could not build the scan: {e}"))
        })?;
    let unchanged = unchanged_files(state, &project, &request, &corpus, &prior);
    // Where every file is read again, a file read for a reason of its own is no news, and the notes
    // of the AI review are made again.
    if matches!(unchanged, rescan_rules::UnchangedFiles::Kept) {
        notes.extend(kept_files_notes);
    }
    let rules = compared(rescan_rules::Code::Changed(unchanged));

    let job_id = crate::start_audit_job(
        state,
        request,
        crate::AuditJobOptions {
            project_id: Some(project.id.clone()),
            prior_override: Some(prior),
            delta: Some(crate::DeltaRetest {
                base_inspection_id: entry.id.clone(),
                from_sha: from_sha.clone(),
                to_sha: to_sha.clone(),
                importers_read: importers_read.as_ref().map_or(0, |read| read.files),
                notes: notes.clone(),
            }),
            resume_run: None,
            // The delta rescan carries no spend limit of its own yet (a follow-up of #564).
            spend_checks: false,
            restarted_from: None,
            claim: claim.take(),
        },
    )
    .await;
    Ok(RescanOutcome::Started {
        job_id,
        notes,
        changed_files,
        from_sha,
        to_sha,
        commits_newer,
        importers: importers_read,
        rules,
    })
}

/// Why files that did not change are read again.
fn read_again_note(repo: &str, files: usize) -> String {
    let files = match files {
        1 => "1 file that did not change is".to_string(),
        n => format!("{n} files that did not change are"),
    };
    format!(
        "{repo}: {files} read again, because a check's finding there took in another one, which \
         may be the AI review's."
    )
}

/// Why notes that the AI review set aside are missing after the rescan: they are not carried on for
/// the files of `repo` in `unchanged`. `report` is the inspection of commit `inspected`. When that
/// was a rescan itself, nobody counted what it left out.
fn set_aside_note(
    repo: &str,
    inspected: &str,
    unchanged: &BTreeMap<String, String>,
    report: &ScanReport,
) -> Option<String> {
    if unchanged.is_empty() {
        return None;
    }
    if report.ledger.incremental().is_some() {
        return Some(format!(
            "{repo}: notes that the AI review set aside in files that did not change are not \
             carried on. The last full inspection may have them."
        ));
    }
    let set_aside = report.discarded.iter().filter(|f| {
        f.repo.eq_ignore_ascii_case(repo)
            && unchanged.contains_key(&f.path)
            && is_ai_advisory(f, report)
    });
    let (notes, them) = match set_aside.count() {
        0 => return None,
        1 => ("1 note".to_string(), "it"),
        n => (format!("{n} notes"), "them"),
    };
    let commit: String = inspected.chars().take(7).collect();
    let are = if them == "it" { "is" } else { "are" };
    Some(format!(
        "{repo}: {notes} that the AI review set aside in files that did not change {are} not carried \
         on. The inspection of commit {commit} has {them}."
    ))
}

/// What the job that `request` starts does with the files `prior` lists as unchanged: keep the
/// AI findings there or read every file again. The engine's own decision
/// ([`crate::onboard::reuse_keys`]) on the same rules, library, models and settings, so what
/// **Rescan changes** says is what the inspection does (#1635).
fn unchanged_files(
    state: &AppState,
    project: &crate::project::Project,
    request: &crate::AuditReq,
    corpus: &camerata_rules::RuleSet,
    prior: &ScanManifest,
) -> rescan_rules::UnchangedFiles {
    use crate::project::StepKind;
    use rescan_rules::UnchangedFiles;
    if matches!(
        crate::resolve_backend_for_project(state, Some(project)),
        crate::llm::BackendResolution::Blocked { .. }
    ) {
        return UnchangedFiles::NoReview;
    }
    let efficiency = request.run_controls_for_project(Some(project)).efficiency;
    let selected: Vec<crate::onboard::SelectedRule> = request
        .rules
        .iter()
        .filter(|r| !r.id.trim().is_empty())
        .map(|r| crate::onboard::SelectedRule {
            id: r.id.clone(),
            directive: r.directive.clone(),
            repos: r.repos.clone(),
        })
        .collect();
    let model =
        crate::project_step_model_or(Some(project), StepKind::Audit, request.model.as_deref());
    let calibration = crate::project_step_model_or(
        Some(project),
        StepKind::Calibration,
        request.calibration_model.as_deref(),
    );
    let (rules_fp, ai_key) = crate::onboard::reuse_keys(
        &crate::onboard::inspectable_rules_for_scan(&selected, Some(corpus)),
        Some(corpus),
        Some(&model),
        Some(&calibration),
        &efficiency,
    );
    let kept = efficiency.result_cache
        && prior.is_reusable_baseline(&rules_fp, &ai_key)
        && prior.files.values().any(|unchanged| !unchanged.is_empty());
    if kept {
        UnchangedFiles::Kept
    } else {
        UnchangedFiles::ReadAgain
    }
}

/// Every repository's importers as one list, by repository then path.
fn importers_read(searches: &BTreeMap<String, ImporterSearch>) -> ImportersRead {
    let list: Vec<RepoImporter> = searches
        .iter()
        .flat_map(|(repo, search)| {
            search.importers.iter().map(|importer| RepoImporter {
                repo: repo.clone(),
                importer: importer.clone(),
            })
        })
        .collect();
    ImportersRead {
        files: list.len(),
        lines: list.iter().map(|i| i.importer.lines).sum(),
        list,
    }
}

impl ImportersRead {
    /// The response's `importers` object: the totals and each file with its reason.
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "files": self.files,
            "lines": self.lines,
            "list": self.list.iter().map(|i| serde_json::json!({
                "repo": i.repo,
                "path": i.importer.path,
                "lines": i.importer.lines,
                "reason": importers::IMPORTS_A_CHANGED_FILE,
                "imports": i.importer.imports,
            })).collect::<Vec<_>>(),
        })
    }
}

/// The scan the project's own settings describe: its selected rules (each with its directive and
/// placement, resolved from the corpus exactly as Apply resolves them), AI review on, the
/// deterministic floor on, incremental. The project's own backend applies when the job runs.
///
/// The rules' placement is part of the incremental cache's rule fingerprint, so the request must
/// be built the same way every time; a delta and the inspection it is computed from only share a
/// fingerprint (and so only carry findings forward) if both came from this.
pub(super) async fn project_scan_request(
    project: &crate::project::Project,
    repos: &[String],
) -> Result<crate::AuditReq, serde_json::Error> {
    let rules: Vec<serde_json::Value> = crate::resolve_project_selection_rules(project)
        .await
        .into_iter()
        .map(|r| serde_json::json!({ "id": r.id, "directive": r.directive, "repos": r.repos }))
        .collect();
    serde_json::from_value(serde_json::json!({
        "repos": repos,
        "rules": rules,
        "incremental": true,
        "run_ai_review": true,
        "run_deterministic": true,
    }))
}

fn no_inspection(repo: &str) -> Refusal {
    Refusal::conflict(
        "no_inspection",
        format!("No inspection has run for {repo} yet; run a scan instead."),
    )
}

fn not_present(repo: &str) -> Refusal {
    Refusal::conflict(
        "source_not_present",
        format!(
            "{repo} has no usable local clone, and the delta rescan re-runs every repo of the \
             inspection. Link or re-fetch it first."
        ),
    )
}

fn not_present_because(repo: &str, why: &str) -> Refusal {
    Refusal::conflict(
        "source_not_present",
        format!("{repo} could not be read ({why}). Link or re-fetch it first."),
    )
}

/// The request body: empty (as older callers send) is the default; anything else must read as a
/// [`RescanRequest`], or the rescan refuses by name rather than run unticked (#791).
fn read_request(body: &[u8]) -> Result<RescanRequest, Refusal> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(RescanRequest::default());
    }
    serde_json::from_slice(body).map_err(|e| {
        Refusal::bad_request(
            "bad_rescan_request",
            format!("The rescan was not started: the request could not be read ({e})."),
        )
    })
}

/// `POST /api/projects/:id/repos/:repo/rescan-changes`, body `{ read_importers }` (optional).
pub async fn rescan_changes_handler(
    State(state): State<AppState>,
    AxPath((id, repo)): AxPath<(String, String)>,
    body: axum::body::Bytes,
) -> Response {
    let request = match read_request(&body) {
        Ok(request) => request,
        Err(refusal) => return refusal.into_response(),
    };
    match rescan_changes_with(&state, &id, &repo, &request).await {
        Err(refusal) => refusal.into_response(),
        Ok(RescanOutcome::NothingChanged) => Json(serde_json::json!({
            "ok": true,
            "nothing_changed": true,
        }))
        .into_response(),
        Ok(RescanOutcome::RulesDiffer(rules)) => Json(serde_json::json!({
            "ok": true,
            "nothing_changed": false,
            "rules": rules,
        }))
        .into_response(),
        Ok(RescanOutcome::Started {
            job_id,
            notes,
            changed_files,
            from_sha,
            to_sha,
            commits_newer,
            importers,
            rules,
        }) => Json(serde_json::json!({
            "ok": true,
            "job_id": job_id,
            "notes": notes,
            "changed_files": changed_files,
            "from_sha": from_sha,
            "to_sha": to_sha,
            "commits_newer": commits_newer,
            "importers": importers.as_ref().map(ImportersRead::to_json),
            "rules": rules,
        }))
        .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_status_z_names_every_path_including_both_sides_of_a_rename() {
        let out = b"M\0src/a.rs\0A\0src/new.rs\0D\0src/gone.rs\0R100\0old/name.rs\0new/name.rs\0C75\0orig.rs\0copy.rs\0T\0link\0";
        let paths = parse_name_status_z(out);
        let mut sorted: Vec<&str> = paths.iter().map(String::as_str).collect();
        sorted.sort_unstable();
        assert_eq!(
            sorted,
            [
                "copy.rs",
                "link",
                "new/name.rs",
                "old/name.rs",
                "orig.rs",
                "src/a.rs",
                "src/gone.rs",
                "src/new.rs"
            ]
        );
        assert!(parse_name_status_z(b"").is_empty());
    }

    /// An inspection with a failed scan pass over files is not a baseline: carrying its findings
    /// for "unchanged" files would present the files that pass never reviewed as reviewed and
    /// clean. The same predicate the scan's own manifest uses decides it.
    #[test]
    fn an_inspection_with_a_failed_chunk_is_not_an_ai_covered_baseline() {
        let mut report = super::super::test_support::report_at("acme/app", &"a".repeat(40));
        report.provenance.audit_model = Some("model-x".to_string());
        assert!(ai_covered(&report), "a complete inspection is a baseline");

        report.failed_passes.push(crate::ai_audit::FailedPass {
            repo: "acme/app".to_string(),
            pass: "scan".to_string(),
            reason: "scripted".to_string(),
            files_not_reviewed: 3,
            class: crate::ai_audit::FailureClass::Content,
            files: Vec::new(),
            attempts: Vec::new(),
            scope_note: false,
        });
        assert!(!ai_covered(&report), "a chunk of files was never reviewed");

        // A failed pass that is not over files leaves every file's review intact.
        report.failed_passes[0].files_not_reviewed = 0;
        assert!(ai_covered(&report));

        report.ai_error = Some("acme/app: AI audit skipped".to_string());
        assert!(!ai_covered(&report));
    }

    #[test]
    fn porcelain_z_names_edits_untracked_files_and_renames() {
        let out = b" M src/a.rs\0?? new.rs\0R  renamed.rs\0original.rs\0A  added.rs\0";
        let paths = parse_porcelain_z(out);
        let mut sorted: Vec<&str> = paths.iter().map(String::as_str).collect();
        sorted.sort_unstable();
        assert_eq!(
            sorted,
            [
                "added.rs",
                "new.rs",
                "original.rs",
                "renamed.rs",
                "src/a.rs"
            ]
        );
    }

    #[test]
    fn paths_with_spaces_and_unicode_survive_the_nul_separated_form() {
        let out = "M\0dir with space/файл.rs\0".as_bytes();
        assert!(parse_name_status_z(out).contains("dir with space/файл.rs"));
    }
}
