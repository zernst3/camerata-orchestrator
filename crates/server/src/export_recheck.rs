//! A client export re-checks where each finding's evidence is, against the clone at the commit the
//! inspection read (#559).
//!
//! The evidence check (`onboard::evidence_check`) runs at scan time and on a reviewer's edit. A
//! report written by an older build, or one whose scan did not hold a file the model cited, would
//! reach a client with whatever that scan decided. This re-check runs again at every CLIENT export
//! (the server's two export routes and the CLI export) over the rows as the reviewer's overlay
//! leaves them, so an added finding is checked too:
//!
//! * A row whose cited file (or an absorbed place's file) is not a regular file at the inspected
//!   commit is HELD: it gets the same `evidence_unverified` mark the scan gives, so the release
//!   gate refuses the export until a reviewer decides the row. A finding that is itself about a
//!   missing file (no lockfile, no CI config) is held too, with a reason that says so, so the
//!   reviewer can clear it quickly. A directory, a link or a submodule is not a file.
//! * A model-written row on a file the agent finder left not reviewed, or any model-written row of
//!   a repository whose report holds no finder coverage at all, is held with a reason that says
//!   this is an approximation: the admitted file list is not stored, only the not-reviewed list
//!   is. A deterministic row on the same file keeps today's behavior.
//! * The clone is a precondition, never a skip. A repository with no recorded commit, whose
//!   inspected tree had uncommitted changes, with no clone on this machine, or whose clone is at a
//!   different commit than the one inspected, refuses the export with a named reason.
//!
//! A row is never dropped and its line, quote and text are never changed: the only thing added is
//! the hold mark. Files are read at the commit (`git ls-tree`), never from the working tree, so a
//! clone with uncommitted changes NOW does not change the answer. Only a tree that was dirty AT
//! SCAN TIME refuses (the scan read files the commit does not hold). An internal export (the
//! operator's own review) is not re-checked: its callers skip this module.
//!
//! # A hold outlives the export that found it
//!
//! A hold found at export is recorded with the time it was first found ([`store`]). The review
//! screens, the export panel and the batch exclusion read the recorded holds, not this module, so
//! the reviewer sees the hold without a clone. A hold is released only by a reviewer decision made
//! AFTER that time ([`crate::release_gate::evidence`]): a decision made earlier was made without
//! knowing the file is not in the code. An export attempt that records a NEW hold refuses, so the
//! reviewer sees it, decides, and exports again.
//!
//! # Model-written rows
//!
//! "Model-written" decides which rows the not-reviewed approximation applies to. The order, fail
//! closed: structural cases first (a tool preview, a reviewer's own row), then a row the model
//! wrote (a stored `produced_tier` of `semantic`, or an agent-finder row), then the dependency and
//! runtime rule ids, then the tier the ledger records for the rule, and anything else is
//! model-written. Confidence is never read. The model-row birth mark (`model_written`, #546), an
//! `AI-` rule id and an agent row count in the second step, so this and the scan's evidence check
//! (#546) read a row the same way. A row the scan already marked is not marked again: one rule,
//! one hold, released by the same decision.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use crate::onboard::evidence_check::{
    EVIDENCE_UNVERIFIED_CAPTURE, EVIDENCE_UNVERIFIED_SITES_CAPTURE,
};
use crate::onboard::{Finding, SealedReport};
use crate::report_export::finding_key;

pub mod store;

pub use store::{HoldRecord, RecheckHoldStore, SyncOutcome};

/// The `captures` key that marks a row held by the export re-check and says when the hold was
/// first recorded (an RFC 3339 time). Present exactly on a row whose hold came from a recorded
/// re-check hold; the row also carries [`EVIDENCE_UNVERIFIED_CAPTURE`]. A bookkeeping key
/// (`ai_audit::BOOKKEEPING_CAPTURE_KEYS`).
pub const RECHECK_SINCE_CAPTURE: &str = "evidence_recheck_since";

/// Where each repository's clone is on this machine, for the repositories that have one, and why
/// the others do not.
#[derive(Debug, Default, Clone)]
pub struct RepoClones {
    dirs: BTreeMap<String, PathBuf>,
    missing: BTreeMap<String, String>,
}

impl RepoClones {
    /// No clone is known for any repository: every repository the rows cite refuses the export.
    pub fn none() -> Self {
        Self::default()
    }

    /// `(owner/repo, folder)` for each repository that has a local clone.
    pub fn from_sources<I>(sources: I) -> Self
    where
        I: IntoIterator<Item = (String, PathBuf)>,
    {
        Self {
            dirs: sources.into_iter().collect(),
            missing: BTreeMap::new(),
        }
    }

    /// Also record why `repo` has no clone, so the refusal says so.
    #[must_use]
    pub fn with_missing(mut self, repo: &str, why: &str) -> Self {
        self.missing.insert(repo.to_string(), why.to_string());
        self
    }

    fn dir(&self, repo: &str) -> Option<&Path> {
        self.dirs.get(repo).map(PathBuf::as_path)
    }
}

/// Why a client export was refused before anything was built: one reason for each repository the
/// re-check could not read. Every reason names the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecheckRefusal {
    pub reasons: Vec<String>,
}

impl std::fmt::Display for RecheckRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the export was refused because the evidence in the findings could not be re-checked \
             against the inspected code: {}",
            self.reasons.join("; ")
        )
    }
}

impl std::error::Error for RecheckRefusal {}

/// One row the re-check holds, by site key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundHold {
    pub key: String,
    /// The cited file, for the refusal message.
    pub path: String,
    pub reason: String,
    /// `path:line` of each absorbed place that is on an absent file.
    pub sites: Vec<String>,
}

/// The hold reason of a row on a file that is not a regular file at the commit.
fn absent_reason(path: &str, sha: &str) -> String {
    format!(
        "the cited file {path} is not a regular file at the inspected commit {}",
        short(sha)
    )
}

/// The hold reason of an absent file when the row reads as a finding about a missing file.
fn absence_finding_reason(path: &str, sha: &str) -> String {
    format!(
        "this finding is about a missing file or setting, so the cited file {path} not existing \
         at the inspected commit {} may be the point; confirm the absence is what the finding \
         says",
        short(sha)
    )
}

/// The hold reason of a model-written row on a file the finder left not reviewed.
fn not_reviewed_reason(path: &str) -> String {
    format!(
        "the finder left {path} not reviewed, so this model-written row cites a file outside the \
         admitted set (approximate: taken from the finder's not-reviewed list, because the \
         admitted list is not stored)"
    )
}

/// The hold reason of a model-written row in a repository whose report has no finder coverage.
fn no_coverage_reason(path: &str) -> String {
    format!(
        "the report holds no record of which files the finder reviewed, so the file {path} of \
         this model-written row cannot be placed in the admitted set (approximate: the admitted \
         list is not stored)"
    )
}

/// The hold reason of a row whose own place is fine but an absorbed place is on an absent file.
const ABSORBED_ABSENT_REASON: &str =
    "an absorbed site cites a file that is not a regular file at the inspected commit";

fn short(sha: &str) -> &str {
    sha.get(..12).unwrap_or(sha)
}

/// Whether `path` names no file: empty, or one of the defined placeholders.
fn is_placeholder(path: &str) -> bool {
    crate::onboard::placeholder_paths::is_placeholder(path)
}

/// `path` with leading `./` segments, doubled and trailing slashes removed. `None` when it is
/// absolute or climbs out of the repository: such a path names no file of the repository.
fn clean_path(path: &str) -> Option<String> {
    let mut rest = path.trim();
    while let Some(r) = rest.strip_prefix("./") {
        rest = r;
    }
    if rest.is_empty() || rest.starts_with('/') || rest.contains('\\') {
        return None;
    }
    let parts: Vec<&str> = rest.split('/').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() || parts.iter().any(|p| *p == ".." || *p == ".") {
        return None;
    }
    Some(parts.join("/"))
}

/// The rule ids the ledger records under a deterministic tier. The ledger is consulted only after
/// the row's own producer: the model can report under a floor rule id.
fn deterministic_rules(sealed: &SealedReport) -> BTreeSet<String> {
    use crate::scan_ledger::RuleTier;
    sealed
        .ledger
        .rules()
        .filter(|e| {
            matches!(
                e.tier,
                RuleTier::Deterministic | RuleTier::Architectural | RuleTier::ExternalTool
            )
        })
        .map(|e| e.rule_id.clone())
        .collect()
}

/// Whether the model (the semantic tier or the agent finder) wrote the row, from what the row
/// itself carries.
fn model_marked(f: &Finding) -> bool {
    f.captures
        .contains_key(crate::onboard::evidence_check::MODEL_WRITTEN_CAPTURE)
        || f.rule_id.starts_with("AI-")
        || crate::possible_false_positive::is_agent_row(f)
        || f.captures
            .get(crate::onboard::PRODUCED_TIER_CAPTURE)
            .is_some_and(|v| v == "semantic")
        || f.captures
            .contains_key(crate::ai_audit::agent_finder::reply::FINDER_PIECE_CAPTURE)
        || f.captures
            .contains_key(crate::ai_audit::agent_finder::reply::FINDER_PROBLEM_CAPTURE)
}

fn is_deterministic(f: &Finding, rules: &BTreeSet<String>) -> bool {
    // (a) Structural cases: the row's own shape says a non-model producer made it.
    if (f.preview && f.preview_tool.is_some())
        || f.captures
            .get(crate::report_export::overlay::PROVENANCE_CAPTURE)
            .is_some_and(|v| v == crate::report_export::overlay::REVIEWER_PROVENANCE)
    {
        return true;
    }
    // (b) Who produced the row beats the rule id it carries: a finder row or a row the model
    // wrote is model-written even under the dependency or runtime rule id or a floor rule id.
    // Confidence is never read.
    if model_marked(f) {
        return false;
    }
    // (a, continued) The dependency and runtime rules are emitted only by their own passes.
    if f.rule_id == crate::dep_audit::DEP_AUDIT_RULE_ID
        || f.rule_id == crate::runtime_audit::EOL_RULE_ID
        || f.rule_id == crate::runtime_audit::VULN_RULE_ID
    {
        return true;
    }
    // (c) Only then the ledger tier. (d) Anything else is model-written (fail closed).
    rules.contains(&f.rule_id)
}

/// Whether the row reads as a finding about a missing file, from stored fields only: a row the
/// engine did not locate at a real line of code, or one that cites no line.
fn reads_as_absence_finding(f: &Finding) -> bool {
    !f.located || f.line == 0
}

/// A repository whose clone passed every precondition: where it is and the commit to read.
struct ReadyRepo {
    dir: PathBuf,
    sha: String,
}

/// Check one repository's preconditions. `Err` is the refusal reason for it.
async fn prepare_repo(
    sealed: &SealedReport,
    clones: &RepoClones,
    repo: &str,
) -> Result<ReadyRepo, String> {
    let audited = sealed
        .provenance
        .audited_refs
        .iter()
        .find(|r| r.repo == repo);
    let Some(sha) = audited
        .and_then(|r| r.sha.clone())
        .filter(|s| !s.is_empty())
    else {
        return Err(format!(
            "{repo}: the report records no inspected commit, so its evidence cannot be re-checked"
        ));
    };
    if audited.is_some_and(|r| r.dirty) {
        return Err(format!(
            "{repo}: the inspected tree had uncommitted changes, so the commit {} does not hold \
             what the inspection read",
            short(&sha)
        ));
    }
    let Some(dir) = clones.dir(repo) else {
        let why = clones
            .missing
            .get(repo)
            .map_or("no local clone is known".to_string(), Clone::clone);
        return Err(format!(
            "{repo}: there is no clone to check against ({why})"
        ));
    };
    if !dir.join(".git").exists() {
        return Err(format!(
            "{repo}: {} is not a git clone, so its evidence cannot be re-checked",
            dir.display()
        ));
    }
    let head = git_out(dir, &["rev-parse", "HEAD"]).await.map_err(|e| {
        format!(
            "{repo}: could not read the commit of the clone at {} ({e})",
            dir.display()
        )
    })?;
    let head = head.trim();
    if head != sha {
        return Err(format!(
            "{repo}: the clone is at {} and the inspection read {}",
            short(head),
            short(&sha)
        ));
    }
    Ok(ReadyRepo {
        dir: dir.to_path_buf(),
        sha,
    })
}

/// Run `git <args>` in `dir`, isolated from the operator's git configuration; stdout on success.
async fn git_out(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = crate::workspace::git_command(Some(dir), crate::workspace::GitEnv::Isolated);
    cmd.env("GIT_LITERAL_PATHSPECS", "1").args(args);
    let out = cmd.output().await.map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Whether `path` is a regular file (a blob that is not a link) in the tree at the commit. A
/// directory, a symbolic link and a submodule are not.
async fn exists_at_commit(ready: &ReadyRepo, path: &str) -> Result<bool, String> {
    let Some(clean) = clean_path(path) else {
        return Ok(false);
    };
    let out = git_out(&ready.dir, &["ls-tree", "-z", &ready.sha, "--", &clean]).await?;
    Ok(out.split('\0').any(|entry| {
        // `<mode> SP <type> SP <object> TAB <path>`
        let Some((meta, name)) = entry.split_once('\t') else {
            return false;
        };
        let mut parts = meta.split(' ');
        let (mode, kind) = (parts.next(), parts.next());
        name == clean && kind == Some("blob") && mode != Some("120000")
    }))
}

/// One place a row cites.
struct Place<'a> {
    repo: &'a str,
    path: &'a str,
}

/// The primary place of `f`, when it names a file.
fn primary_place(f: &Finding) -> Option<Place<'_>> {
    (!is_placeholder(&f.path)).then_some(Place {
        repo: &f.repo,
        path: &f.path,
    })
}

/// Every absorbed place of `f` that names a file.
fn site_places(f: &Finding) -> Vec<(usize, Place<'_>)> {
    f.also_locations
        .iter()
        .enumerate()
        .filter(|(_, s)| !is_placeholder(&s.path))
        .map(|(i, s)| {
            (
                i,
                Place {
                    repo: if s.repo.is_empty() { &f.repo } else { &s.repo },
                    path: &s.path,
                },
            )
        })
        .collect()
}

/// The files the finder left not reviewed, by repository. A repository has an entry exactly when
/// the report holds finder coverage for it.
fn not_reviewed_by_repo(sealed: &SealedReport) -> HashMap<&str, BTreeSet<String>> {
    let mut out: HashMap<&str, BTreeSet<String>> = HashMap::new();
    for repo in sealed.ledger.finder_coverage() {
        let set = out.entry(repo.repo.as_str()).or_default();
        for piece in &repo.pieces {
            set.extend(
                piece
                    .not_reviewed_files
                    .iter()
                    .filter_map(|p| clean_path(p)),
            );
        }
    }
    out
}

/// What the not-reviewed approximation says about a model-written row's place, if anything.
fn outside_admitted(
    coverage: &HashMap<&str, BTreeSet<String>>,
    f: &Finding,
    repo: &str,
    path: &str,
) -> Option<String> {
    match coverage.get(repo) {
        // A row the model run marked at birth (#546) went through the scan's own admitted-file
        // check, which holds an unadmitted file with its own mark; with no finder coverage there
        // is nothing more to approximate from. Older rows carry no mark, so they are held.
        None if f
            .captures
            .contains_key(crate::onboard::evidence_check::MODEL_WRITTEN_CAPTURE) =>
        {
            None
        }
        None => Some(no_coverage_reason(path)),
        Some(set) => clean_path(path)
            .is_some_and(|c| set.contains(&c))
            .then(|| not_reviewed_reason(path)),
    }
}

/// Re-check `findings` (the rows as the reviewer's overlay leaves them) against the clones, for a
/// CLIENT export. `context` is the sealed report they come from: it holds the recorded commits and
/// the ledger. Returns the rows to hold, or the refusal when a repository could not be read. Never
/// called for an internal export.
pub async fn find_holds(
    context: &SealedReport,
    findings: &[Finding],
    clones: &RepoClones,
) -> Result<Vec<FoundHold>, RecheckRefusal> {
    // Every repository a row cites needs a readable clone at the inspected commit.
    let mut repos: BTreeSet<&str> = BTreeSet::new();
    for f in findings {
        repos.extend(primary_place(f).map(|p| p.repo));
        repos.extend(site_places(f).into_iter().map(|(_, p)| p.repo));
    }
    let mut ready: HashMap<&str, ReadyRepo> = HashMap::new();
    let mut reasons: Vec<String> = Vec::new();
    for repo in repos {
        match prepare_repo(context, clones, repo).await {
            Ok(r) => {
                ready.insert(repo, r);
            }
            Err(reason) => reasons.push(reason),
        }
    }
    if !reasons.is_empty() {
        return Err(RecheckRefusal { reasons });
    }

    let det_rules = deterministic_rules(context);
    let coverage = not_reviewed_by_repo(context);
    let mut seen: HashMap<(String, String), bool> = HashMap::new();
    let mut found: Vec<FoundHold> = Vec::new();
    let read_failed = |repo: &str, e: String| RecheckRefusal {
        reasons: vec![format!("{repo}: could not read the inspected commit ({e})")],
    };
    for f in findings {
        let model_written = !is_deterministic(f, &det_rules);
        let mut reason: Option<String> = None;
        let mut sites: Vec<String> = Vec::new();
        if let Some(place) = primary_place(f) {
            let repo_ready = &ready[place.repo];
            let present = present_cached(&mut seen, repo_ready, place.repo, place.path)
                .await
                .map_err(|e| read_failed(place.repo, e))?;
            if !present {
                reason = Some(if reads_as_absence_finding(f) {
                    absence_finding_reason(place.path, &repo_ready.sha)
                } else {
                    absent_reason(place.path, &repo_ready.sha)
                });
            } else if model_written {
                reason = outside_admitted(&coverage, f, place.repo, place.path);
            }
        }
        for (i, place) in site_places(f) {
            let repo_ready = &ready[place.repo];
            let present = present_cached(&mut seen, repo_ready, place.repo, place.path)
                .await
                .map_err(|e| read_failed(place.repo, e))?;
            let outside = present
                && model_written
                && outside_admitted(&coverage, f, place.repo, place.path).is_some();
            if !present || outside {
                let site = &f.also_locations[i];
                sites.push(format!("{}:{}", site.path, site.line));
                if reason.is_none() {
                    reason = Some(if outside {
                        outside_admitted(&coverage, f, place.repo, place.path)
                            .unwrap_or_else(|| ABSORBED_ABSENT_REASON.to_string())
                    } else {
                        ABSORBED_ABSENT_REASON.to_string()
                    });
                }
            }
        }
        // One rule with the scan's own mark (#546): a row the scan already holds for the same
        // file problem (marked, and not by an earlier re-check) is released by any reviewer
        // decision, so the re-check adds no second hold on it. A row the scan marked for another
        // reason (a snippet that did not match) says nothing about the file: it is held here
        // when the file is missing or outside the admitted set. The same goes for an absorbed
        // place the scan's mark does not list.
        let scan_marked = !f.captures.contains_key(RECHECK_SINCE_CAPTURE)
            && f.captures
                .get(EVIDENCE_UNVERIFIED_CAPTURE)
                .is_some_and(|r| {
                    reason.is_none() || crate::onboard::evidence_check::is_file_reason(r, &f.path)
                });
        let sites_listed = {
            let listed = f
                .captures
                .get(EVIDENCE_UNVERIFIED_SITES_CAPTURE)
                .map(String::as_str)
                .unwrap_or("");
            sites.iter().all(|s| listed.lines().any(|l| l == s))
        };
        if scan_marked && sites_listed {
            continue;
        }
        if let Some(reason) = reason {
            found.push(FoundHold {
                key: finding_key(f),
                path: f.path.clone(),
                reason,
                sites,
            });
        }
    }
    Ok(found)
}

async fn present_cached(
    seen: &mut HashMap<(String, String), bool>,
    ready: &ReadyRepo,
    repo: &str,
    path: &str,
) -> Result<bool, String> {
    let key = (repo.to_string(), path.to_string());
    if let Some(known) = seen.get(&key) {
        return Ok(*known);
    }
    let present = exists_at_commit(ready, path).await?;
    seen.insert(key, present);
    Ok(present)
}

/// The records for `found`, every one first recorded at `now`. For a caller that keeps no store
/// (the headless export, where no reviewer decision can follow).
pub fn records_at(found: &[FoundHold], now: &str) -> BTreeMap<String, HoldRecord> {
    found
        .iter()
        .map(|h| {
            (
                h.key.clone(),
                HoldRecord {
                    since: now.to_string(),
                    path: h.path.clone(),
                    reason: h.reason.clone(),
                    sites: h.sites.clone(),
                },
            )
        })
        .collect()
}

/// Mark the rows `holds` names (by site key). A reason the row already carries is kept; absorbed
/// places already marked stay and the held ones are added; the time the hold was first recorded is
/// always set. No other field of any row is touched.
pub fn mark_rows(findings: &mut [Finding], holds: &BTreeMap<String, HoldRecord>) {
    for f in findings {
        let Some(hold) = holds.get(&finding_key(f)) else {
            continue;
        };
        f.captures
            .entry(EVIDENCE_UNVERIFIED_CAPTURE.to_string())
            .or_insert_with(|| hold.reason.clone());
        if !hold.sites.is_empty() {
            let mut lines: Vec<String> = f
                .captures
                .get(EVIDENCE_UNVERIFIED_SITES_CAPTURE)
                .map(|existing| existing.lines().map(str::to_string).collect())
                .unwrap_or_default();
            for site in &hold.sites {
                if !lines.contains(site) {
                    lines.push(site.clone());
                }
            }
            f.captures.insert(
                EVIDENCE_UNVERIFIED_SITES_CAPTURE.to_string(),
                lines.join("\n"),
            );
        }
        f.captures
            .insert(RECHECK_SINCE_CAPTURE.to_string(), hold.since.clone());
    }
}

#[cfg(test)]
mod tests;
