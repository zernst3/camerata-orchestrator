//! A client export re-checks where each finding's evidence is, against the clone at the commit the
//! inspection read (#559).
//!
//! The evidence check (`onboard::evidence_check`) runs at scan time and on a reviewer's edit. A
//! report written by an older build, or one whose scan did not hold a file the model cited, would
//! reach a client with whatever that scan decided. This re-check runs again at every CLIENT export
//! (the server's two export routes and the CLI export) over the stored rows:
//!
//! * A row whose cited file (or an absorbed place's file) is absent at the inspected commit is
//!   HELD: it gets the same `evidence_unverified` mark the scan gives, so the release gate refuses
//!   the export until a reviewer decides the row. A finding that is itself about a missing file
//!   (no lockfile, no CI config) is held too, with a reason that says so, so the reviewer can clear
//!   it quickly.
//! * A model-written row on a file the agent finder left not reviewed is held, with a reason that
//!   says this is an approximation: the admitted file list is not stored, only the not-reviewed
//!   list is. A deterministic row on the same file keeps today's behavior.
//! * The clone is a precondition, never a skip. A repository with no recorded commit, whose
//!   inspected tree had uncommitted changes, with no clone on this machine, or whose clone is at a
//!   different commit than the one inspected, refuses the export with a named reason.
//!
//! A row is never dropped and its line, quote and text are never changed: the only thing added is
//! the hold mark. Files are read at the commit (`git ls-tree`), never from the working tree, so a
//! clone with uncommitted changes NOW does not change the answer. Only a tree that was dirty AT
//! SCAN TIME refuses (the scan read files the commit does not hold). An internal export (the
//! operator's own review) is not re-checked: its callers skip this module.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use crate::onboard::evidence_check::{
    EVIDENCE_UNVERIFIED_CAPTURE, EVIDENCE_UNVERIFIED_SITES_CAPTURE,
};
use crate::onboard::{Finding, SealedReport};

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

/// The hold reason of a row on a file that is absent at the commit.
fn absent_reason(path: &str, sha: &str) -> String {
    format!(
        "the cited file {path} does not exist at the inspected commit {}",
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

/// The hold reason of a row whose own place is fine but an absorbed place is on an absent file.
const ABSORBED_ABSENT_REASON: &str =
    "an absorbed site cites a file that does not exist at the inspected commit";

fn short(sha: &str) -> &str {
    sha.get(..12).unwrap_or(sha)
}

/// Whether `path` names no file: empty, or a parenthesised placeholder such as `(repo)`.
fn is_placeholder(path: &str) -> bool {
    let p = path.trim();
    p.is_empty() || (p.starts_with('(') && p.ends_with(')'))
}

/// `path` with leading `./` segments and doubled slashes removed. `None` when it is absolute or
/// climbs out of the repository: such a path names no file of the repository.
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

/// The rule ids the ledger records under a deterministic tier, plus the rows deterministic by their
/// own shape. Every other row is treated as model-written, so a row nothing identifies fails
/// closed.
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

fn is_deterministic(f: &Finding, rules: &BTreeSet<String>) -> bool {
    // (a) Structural cases: the row's own shape says a non-model producer made it.
    if (f.preview && f.preview_tool.is_some())
        || f.rule_id == crate::dep_audit::DEP_AUDIT_RULE_ID
        || f.rule_id == crate::runtime_audit::EOL_RULE_ID
        || f.rule_id == crate::runtime_audit::VULN_RULE_ID
        || f.captures
            .get(crate::report_export::overlay::PROVENANCE_CAPTURE)
            .is_some_and(|v| v == crate::report_export::overlay::REVIEWER_PROVENANCE)
    {
        return true;
    }
    // (b) Who produced the row beats the tier its rule id was recorded under: the model can
    // report under a floor rule id. A stored `semantic` producer, or any agent-finder row, is
    // model-written. Confidence is never read.
    if f.captures
        .get(crate::onboard::PRODUCED_TIER_CAPTURE)
        .is_some_and(|v| v == "semantic")
        || f.captures
            .contains_key(crate::ai_audit::agent_finder::reply::FINDER_PIECE_CAPTURE)
        || f.captures
            .contains_key(crate::ai_audit::agent_finder::reply::FINDER_PROBLEM_CAPTURE)
    {
        return false;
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

/// Whether `path` is an entry of the tree at `sha`.
async fn exists_at_commit(ready: &ReadyRepo, path: &str) -> Result<bool, String> {
    let Some(clean) = clean_path(path) else {
        return Ok(false);
    };
    let out = git_out(
        &ready.dir,
        &["ls-tree", "-z", "--name-only", &ready.sha, "--", &clean],
    )
    .await?;
    Ok(out.split('\0').any(|entry| entry == clean))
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

/// The files the finder left not reviewed, by repository.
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

/// Re-check the evidence of every row of `sealed` against the clones, for a CLIENT export. Returns
/// the report with the hold marks added (nothing else changed), or the refusal when a repository
/// could not be read. Never called for an internal export.
pub async fn recheck_for_client_export(
    sealed: &SealedReport,
    clones: &RepoClones,
) -> Result<SealedReport, RecheckRefusal> {
    // Every repository a row cites needs a readable clone at the inspected commit.
    let mut repos: BTreeSet<&str> = BTreeSet::new();
    for f in &sealed.findings {
        repos.extend(primary_place(f).map(|p| p.repo));
        repos.extend(site_places(f).into_iter().map(|(_, p)| p.repo));
    }
    let mut ready: HashMap<&str, ReadyRepo> = HashMap::new();
    let mut reasons: Vec<String> = Vec::new();
    for repo in repos {
        match prepare_repo(sealed, clones, repo).await {
            Ok(r) => {
                ready.insert(repo, r);
            }
            Err(reason) => reasons.push(reason),
        }
    }
    if !reasons.is_empty() {
        return Err(RecheckRefusal { reasons });
    }

    let det_rules = deterministic_rules(sealed);
    let not_reviewed = not_reviewed_by_repo(sealed);
    let mut seen: HashMap<(String, String), bool> = HashMap::new();
    let mut holds: Vec<Hold> = Vec::new();
    for (index, f) in sealed.findings.iter().enumerate() {
        let mut hold = Hold {
            index,
            reason: None,
            sites: Vec::new(),
        };
        if let Some(place) = primary_place(f) {
            let repo_ready = &ready[place.repo];
            let present = present_cached(&mut seen, repo_ready, place.repo, place.path)
                .await
                .map_err(|e| RecheckRefusal {
                    reasons: vec![format!(
                        "{}: could not read the inspected commit ({e})",
                        place.repo
                    )],
                })?;
            if !present {
                hold.reason = Some(if reads_as_absence_finding(f) {
                    absence_finding_reason(place.path, &repo_ready.sha)
                } else {
                    absent_reason(place.path, &repo_ready.sha)
                });
            } else if !is_deterministic(f, &det_rules)
                && clean_path(place.path).is_some_and(|c| {
                    not_reviewed
                        .get(place.repo)
                        .is_some_and(|set| set.contains(&c))
                })
            {
                hold.reason = Some(not_reviewed_reason(place.path));
            }
        }
        for (i, place) in site_places(f) {
            let repo_ready = &ready[place.repo];
            let present = present_cached(&mut seen, repo_ready, place.repo, place.path)
                .await
                .map_err(|e| RecheckRefusal {
                    reasons: vec![format!(
                        "{}: could not read the inspected commit ({e})",
                        place.repo
                    )],
                })?;
            let site = &f.also_locations[i];
            let outside = present
                && !is_deterministic(f, &det_rules)
                && clean_path(place.path).is_some_and(|c| {
                    not_reviewed
                        .get(place.repo)
                        .is_some_and(|set| set.contains(&c))
                });
            if !present || outside {
                hold.sites.push(format!("{}:{}", site.path, site.line));
                if outside && hold.reason.is_none() {
                    hold.reason = Some(not_reviewed_reason(place.path));
                }
            }
        }
        if hold.reason.is_none() && !hold.sites.is_empty() {
            hold.reason = Some(ABSORBED_ABSENT_REASON.to_string());
        }
        if hold.reason.is_some() || !hold.sites.is_empty() {
            holds.push(hold);
        }
    }
    Ok(sealed.overlaid(|report| apply_holds(&mut report.findings, &holds)))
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

/// What to add to one row.
struct Hold {
    index: usize,
    reason: Option<String>,
    sites: Vec<String>,
}

/// Add the hold marks. A mark the stored row already carries is kept as it is; no other field of
/// any row is touched.
fn apply_holds(findings: &mut [Finding], holds: &[Hold]) {
    for hold in holds {
        let Some(f) = findings.get_mut(hold.index) else {
            continue;
        };
        if let Some(reason) = &hold.reason {
            f.captures
                .entry(EVIDENCE_UNVERIFIED_CAPTURE.to_string())
                .or_insert_with(|| reason.clone());
        }
        if !hold.sites.is_empty() {
            f.captures
                .entry(EVIDENCE_UNVERIFIED_SITES_CAPTURE.to_string())
                .or_insert_with(|| hold.sites.join("\n"));
        }
    }
}

#[cfg(test)]
mod tests;
