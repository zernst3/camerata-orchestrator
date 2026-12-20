//! The re-inspection sample repository (#426): a made-up `acme-shop` with a fix history, built
//! fresh in a temp folder from text in this tree (no checked-in `.git`, no binary objects).
//!
//! Three commits, oldest first ([`FixtureCommit`]):
//! 1. **Inspected**: the state the first inspection read.
//! 2. **Fixed**: the client's fixes.
//! 3. **Later**: a month on; one fixed problem comes back.
//!
//! Alongside the repository, [`build_acme_shop`] returns the manifest the tests read: one
//! [`FixtureProblem`] per problem. Each is tagged with the [`CaseKind`] it exemplifies and says
//! where the stand-in finder reports it at each commit. It also holds the status a re-inspection is
//! expected to give it ([`Expected`]). Every case of the issue exists exactly once; "two identical
//! lines" is one case with two problems. The markers are the manifest's own: the repository's code carries no
//! comment that names a case, so nothing in the code under test can key on one.
//!
//! The scripted stand-in replies are here too. [`AcmeShop::finder_reply`] is the scan reply (in
//! the engine's reply shape) the model would give for a full read of each commit. Each
//! [`Expected::direct`] is the scripted answer to the direct question about an original critical or
//! high problem (#424).
//!
//! **The expected statuses are a draft.** They apply the definitions #429 drafted (Fixed,
//! Still open, Moved, New, Returned, Not re-inspected, plus the holds that need the owner) and the
//! scope rule of #264 (a re-inspection reads the changed files and the files that hold an original
//! critical or high problem). #428 and #429 closed as not planned, so #394, the first caller of
//! the diff map, owns those rules now; when it settles a case differently, it corrects the
//! manifest here in the same change.
//!
//! Every git command runs with the ambient variables that redirect git removed and no system or
//! global git configuration read, so a developer's own settings (`diff.renames`, `core.autocrlf`,
//! commit signing) cannot change what is committed or what a diff of it reports. The commits carry
//! fixed dates a month apart. git is not a Camerata binary, so the spawn is a plain
//! `std::process::Command`: the offline switches of `camerata_test_env::offline_command` are read
//! only by Camerata's own binaries, and the server's product dependencies stay free of the test
//! crate.

use std::path::Path;

use tempfile::TempDir;

mod acme_shop;
#[cfg(test)]
mod tests;

/// One of the three commits of the sample repository, oldest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FixtureCommit {
    /// Commit 1: the state the first inspection read.
    Inspected,
    /// Commit 2: the fixes.
    Fixed,
    /// Commit 3: a later month, where one fixed problem returns.
    Later,
}

impl FixtureCommit {
    /// The three commits, oldest first.
    pub const ALL: [FixtureCommit; 3] = [Self::Inspected, Self::Fixed, Self::Later];

    fn index(self) -> usize {
        match self {
            Self::Inspected => 0,
            Self::Fixed => 1,
            Self::Later => 2,
        }
    }
}

/// The full commit ids of the three commits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixtureCommits {
    pub inspected: String,
    pub fixed: String,
    pub later: String,
}

impl FixtureCommits {
    /// The id of `at`.
    pub fn id(&self, at: FixtureCommit) -> &str {
        match at {
            FixtureCommit::Inspected => &self.inspected,
            FixtureCommit::Fixed => &self.fixed,
            FixtureCommit::Later => &self.later,
        }
    }
}

/// The hard cases a re-inspection must get right. Each names one scenario of #426.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CaseKind {
    /// The offending line is changed in place and the problem is gone.
    FixedInPlace,
    /// Nothing near the problem changes in any commit.
    Untouched,
    /// Lines are added above the problem, so its line number moves down.
    LineMoved,
    /// The file is renamed with no edit.
    Renamed,
    /// The file is renamed and edited in the same commit (git still sees a rename).
    RenamedAndEdited,
    /// The offending code is cut from one file and pasted into another.
    MovedToAnotherFile,
    /// The file holding the problem is deleted.
    FileDeleted,
    /// The line is rewritten, but the problem is still there in the new text.
    RewrittenStillBad,
    /// A change in another file fixes the problem; its own lines do not change.
    FixedInAnotherFile,
    /// A new problem in code the fix commit changed.
    NewInChangedCode,
    /// A new problem in a file that did not change: the first inspection missed it.
    NewInUnchangedFile,
    /// Fixed in commit 2, back in commit 3.
    FixedThenReturns,
    /// Two identical lines with the same problem; commit 2 fixes only the first.
    IdenticalLines,
    /// A problem reported for a file with no line (line 0).
    NoLine,
    /// A dependency with an advisory, fixed by bumping its version.
    DependencyBump,
}

impl CaseKind {
    /// Every case, in the order of the issue's list.
    pub const ALL: [CaseKind; 15] = [
        Self::FixedInPlace,
        Self::Untouched,
        Self::LineMoved,
        Self::Renamed,
        Self::RenamedAndEdited,
        Self::MovedToAnotherFile,
        Self::FileDeleted,
        Self::RewrittenStillBad,
        Self::FixedInAnotherFile,
        Self::NewInChangedCode,
        Self::NewInUnchangedFile,
        Self::FixedThenReturns,
        Self::IdenticalLines,
        Self::NoLine,
        Self::DependencyBump,
    ];
}

/// A problem's severity, as the engine's reply schema spells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Critical,
    High,
    Medium,
    Low,
}

impl Severity {
    /// The reply schema's word for it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Critical => "critical",
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }

    /// Critical and high problems get a direct question on a re-inspection (#424).
    pub fn is_critical_or_high(self) -> bool {
        matches!(self, Self::Critical | Self::High)
    }
}

/// What reports a problem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProblemSource {
    /// The model's finder; it appears in [`AcmeShop::finder_reply`].
    Model,
    /// The token-free dependency audit (`DEP-AUDIT-1`). It is repeatable, so it gets no direct
    /// question; it is not part of the finder reply.
    DependencyAudit,
}

/// Where a problem is reported at one commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// Path in the repository.
    pub path: &'static str,
    /// 1-based line; 0 for a problem with no line.
    pub line: usize,
    /// The offending line, trimmed, as the finder quotes it; empty when there is no line.
    pub code: &'static str,
}

/// A status a re-inspection gives a problem, in the vocabulary #429 drafted and #394 now owns
/// ("Returned" is the PO's word for "regressed").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExpectedStatus {
    Fixed,
    StillOpen,
    /// Still open, now at another path (shown to the client as "Still open, now at <path>").
    Moved,
    New,
    /// A new problem that links to one recorded as fixed earlier in the chain.
    Returned,
    /// The problem's file was not read in this re-inspection, so it cannot be called fixed.
    NotReinspected,
}

/// Why the engine cannot settle a status alone and holds it for the owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldReason {
    /// "The code here did not change and the problem was not reported again."
    UnchangedNotReported,
    /// "Found in code that did not change. The earlier inspection missed it."
    MissedBefore,
}

/// A held status: why it is held and what the owner decides in the #264 click-through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hold {
    pub reason: HoldReason,
    pub owner_decides: ExpectedStatus,
}

/// The answer to a direct question (#424).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DirectVerdict {
    StillPresent,
    NoLongerPresent,
    CannotTell,
}

/// The scripted stand-in answer to the direct question about one problem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirectAnswer {
    pub verdict: DirectVerdict,
    /// The current code the answer quotes; it is in the file at the newer commit.
    pub quote: &'static str,
    /// One sentence on what changed.
    pub says: &'static str,
}

/// What a re-inspection of the newer commit, compared with the older one, gives a problem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Expected {
    /// The engine's status (provisional when held).
    pub status: ExpectedStatus,
    /// Set when the status needs the owner's decision.
    pub held: Option<Hold>,
    /// The scripted answer to the direct question, for an original critical or high problem the
    /// model found whose file is still there.
    pub direct: Option<DirectAnswer>,
}

/// One problem of the manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixtureProblem {
    pub case: CaseKind,
    pub rule: &'static str,
    pub severity: Severity,
    pub source: ProblemSource,
    pub title: &'static str,
    pub detail: &'static str,
    /// Where the stand-in finder reports it at each commit (indexed like [`FixtureCommit::ALL`]);
    /// `None` where it is not reported, which for a missed problem is not the same as absent.
    pub reported: [Option<Place>; 3],
    /// Re-inspecting commit 2 against commit 1. Every problem has one.
    pub after_fixes: Expected,
    /// Re-inspecting commit 3 against commit 2; `None` for a problem that is a row of neither
    /// (fixed in commit 2 and not back).
    pub after_later: Option<Expected>,
}

impl FixtureProblem {
    /// Where the finder reports it at `at`, if it does.
    pub fn at(&self, at: FixtureCommit) -> Option<&Place> {
        self.reported[at.index()].as_ref()
    }
}

/// The built sample repository and its manifest. The temp folder is removed when this is dropped.
pub struct AcmeShop {
    dir: TempDir,
    pub commits: FixtureCommits,
    pub problems: Vec<FixtureProblem>,
}

impl AcmeShop {
    /// The repository's working folder. Its tree is at commit 3 ([`FixtureCommit::Later`]) until
    /// [`AcmeShop::checkout`] moves it.
    pub fn repo(&self) -> &Path {
        self.dir.path()
    }

    /// The problems of one case (two for [`CaseKind::IdenticalLines`], one for every other).
    pub fn case(&self, kind: CaseKind) -> Vec<&FixtureProblem> {
        self.problems.iter().filter(|p| p.case == kind).collect()
    }

    /// Move the working tree to `at` (a detached checkout).
    pub fn checkout(&self, at: FixtureCommit) {
        git(
            self.repo(),
            None,
            &["checkout", "-q", "--detach", self.commits.id(at)],
        );
    }

    /// The scripted scan reply the stand-in model gives for a full read of `at`, in the engine's
    /// reply shape (`findings`, `proposed_rules`, `needs_files`): every model-found problem
    /// reported at that commit. A scoped re-inspection keeps the rows of the files it reads.
    pub fn finder_reply(&self, at: FixtureCommit) -> serde_json::Value {
        let findings: Vec<serde_json::Value> = self
            .problems
            .iter()
            .filter(|p| p.source == ProblemSource::Model)
            .filter_map(|p| p.at(at).map(|place| (p, place)))
            .map(|(p, place)| {
                serde_json::json!({
                    "path": place.path,
                    "line": place.line,
                    "severity": p.severity.as_str(),
                    "rule": p.rule,
                    "title": p.title,
                    "code": place.code,
                    "detail": p.detail,
                })
            })
            .collect();
        serde_json::json!({ "findings": findings, "proposed_rules": [], "needs_files": [] })
    }

    /// The scripted direct answers of the re-inspection that ends at `to`, with their problems.
    /// Empty for commit 1: a first inspection asks no direct question.
    pub fn direct_answers(&self, to: FixtureCommit) -> Vec<(&FixtureProblem, &DirectAnswer)> {
        self.problems
            .iter()
            .filter_map(|p| {
                let expected = match to {
                    FixtureCommit::Inspected => None,
                    FixtureCommit::Fixed => Some(&p.after_fixes),
                    FixtureCommit::Later => p.after_later.as_ref(),
                };
                expected.and_then(|e| e.direct.as_ref()).map(|d| (p, d))
            })
            .collect()
    }
}

/// Build `acme-shop` in a new temp folder: three commits and the manifest. The working tree is
/// left at commit 3.
pub fn build_acme_shop() -> AcmeShop {
    let dir = tempfile::Builder::new()
        .prefix("acme-shop-")
        .tempdir()
        .expect("create the acme-shop temp folder");
    let repo = dir.path();
    git(repo, None, &["init", "-q", "-b", "main"]);
    let mut ids = Vec::with_capacity(3);
    for at in FixtureCommit::ALL {
        clear_working_tree(repo);
        for (path, text) in acme_shop::tree(at) {
            let file = repo.join(path);
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent).expect("create a fixture folder");
            }
            std::fs::write(file, text).expect("write a fixture file");
        }
        let (message, date) = acme_shop::commit_meta(at);
        git(repo, None, &["add", "-A"]);
        git(repo, Some(date), &["commit", "-q", "-m", message]);
        ids.push(git(repo, None, &["rev-parse", "HEAD"]));
    }
    let [inspected, fixed, later]: [String; 3] = ids.try_into().expect("one id per fixture commit");
    let problems = acme_shop::problems().into_iter().map(resolve).collect();
    AcmeShop {
        dir,
        commits: FixtureCommits {
            inspected,
            fixed,
            later,
        },
        problems,
    }
}

/// Remove everything but `.git`, so the next commit's tree is exactly the files written for it
/// (a file it leaves out is deleted, a file under a new path is a rename).
fn clear_working_tree(repo: &Path) {
    for entry in std::fs::read_dir(repo).expect("read the fixture folder") {
        let path = entry.expect("read a fixture entry").path();
        if path.file_name().is_some_and(|n| n == ".git") {
            continue;
        }
        if path.is_dir() {
            std::fs::remove_dir_all(&path).expect("clear a fixture folder");
        } else {
            std::fs::remove_file(&path).expect("clear a fixture file");
        }
    }
}

/// Turn a table row's spots into places with line numbers, read from the text of each commit.
fn resolve(spec: acme_shop::ProblemSpec) -> FixtureProblem {
    let mut reported = [None; 3];
    for at in FixtureCommit::ALL {
        reported[at.index()] = spec.reported[at.index()].map(|spot| place_of(at, spot));
    }
    FixtureProblem {
        case: spec.case,
        rule: spec.rule,
        severity: spec.severity,
        source: spec.source,
        title: spec.title,
        detail: spec.detail,
        reported,
        after_fixes: spec.after_fixes,
        after_later: spec.after_later,
    }
}

fn place_of(at: FixtureCommit, spot: acme_shop::Spot) -> Place {
    let (path, code, nth) = match spot {
        acme_shop::Spot::NoLine { path } => {
            return Place {
                path,
                line: 0,
                code: "",
            }
        }
        acme_shop::Spot::Line { path, code, nth } => (path, code, nth),
    };
    let text = acme_shop::tree(at)
        .into_iter()
        .find(|(p, _)| *p == path)
        .map(|(_, text)| text)
        .unwrap_or_else(|| panic!("{path} is not in the tree at {at:?}"));
    let line = text
        .lines()
        .enumerate()
        .filter(|(_, l)| l.trim() == code)
        .nth(nth)
        .map(|(i, _)| i + 1)
        .unwrap_or_else(|| panic!("{path} at {at:?} has no line {nth} reading {code}"));
    Place { path, line, code }
}

/// Run `git <args>` in `repo`, isolated from the ambient git environment and configuration, with
/// `date` as the author and committer date when given. Panics with git's stderr on failure;
/// returns trimmed stdout.
pub(crate) fn git(repo: &Path, date: Option<&str>, args: &[&str]) -> String {
    // not a Camerata binary
    let mut cmd = std::process::Command::new("git");
    cmd.args(crate::test_git::DETERMINISTIC_GIT);
    let ambient = std::env::vars_os().filter_map(|(k, _)| k.into_string().ok());
    for var in crate::workspace::git_vars_to_remove(crate::workspace::GitEnv::Isolated, ambient) {
        cmd.env_remove(var);
    }
    cmd.env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", null_device())
        .current_dir(repo)
        .args(["-c", "user.name=Acme Developer"])
        .args(["-c", "user.email=dev@acme-shop.example"])
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args);
    if let Some(date) = date {
        cmd.env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_DATE", date);
    }
    let out = cmd.output().expect("git is installed");
    assert!(
        out.status.success(),
        "git {args:?} failed in {}: {}",
        repo.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn null_device() -> &'static str {
    if cfg!(windows) {
        "NUL"
    } else {
        "/dev/null"
    }
}
