//! The Agent Pack's lane of the whole-app harness (#773, feature #538): its seed, its sample and the
//! hook that advances the sample, on the shared whole-app mount of #757.
//!
//! There is no second mount. The pack is served by `camerata-ui liveview --app`, whose nav is the
//! route slot: once the cockpit has the Agent Pack's `CockpitView` and nav tab (#765), the
//! whole-app mount serves it with no change to the mount (PO ruling on #387, "Harness (PO)").
//!
//! - [`Seed::Pack`] is `camerata seed-review --variant pack`: the made-up client project
//!   [`PROJECT`] on a client engagement, its one repository [`SAMPLE_REPO`] linked to a real git
//!   clone that holds the files a coding tool reads and one sealed inspection of it with every
//!   held row released. It is deterministic: two seeds give the same commit and the same stores.
//! - [`PackSample`] is the hook: [`PackSample::commit_client_edit`] commits an edit to the clone
//!   as the client would, and [`PackSample::check_at_head`] runs the token-free re-inspection at
//!   the current commit through the server's own start route (the deterministic checks only, so
//!   no model can be asked). Each re-inspection is where the pack's check runs (#554), so the
//!   hook re-runs it with no change here once the check exists.
//!
//! The project is a client engagement, and the app refuses to start a client inspection on a build
//! with uncommitted changes: a test that calls the hook needs a committed build (the Mac gate's).

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::support::{get_json, post_json, Seed, Stack};

/// The seeded client project, as the Projects home lists it.
pub const PROJECT: &str = "Acme";

/// The sample repository the project's inspection read.
pub const SAMPLE_REPO: &str = "acme/agent-pack-sample";

/// How long the token-free re-inspection may take: the deterministic checks of a handful of small
/// files. The same as the harness's patience with a page or a server.
const CHECK_PATIENCE: Duration = Duration::from_secs(30);

// The pack's seed, declared in the pack's own file (`docs/UI_TESTING.md`, Tier 4).
#[allow(non_upper_case_globals)]
impl Seed {
    /// The Agent Pack's client project (`camerata seed-review --variant pack`), as it is.
    pub const Pack: Seed = Seed::variant("pack");
}

/// One re-inspection the hook ran: the inspection it recorded and the commit it read.
#[derive(Debug, Clone)]
pub struct Checked {
    /// The inspection's id in the server's inspection store.
    pub inspection: String,
    /// The commit of the sample it read.
    pub sha: String,
    /// The finished job, as the server reports it (its report included).
    pub job: Value,
}

/// The pack seed's sample: its clone and the hook that advances it. Get one with
/// [`Stack::pack_sample`].
pub struct PackSample<'a> {
    stack: &'a Stack,
}

impl Stack {
    /// The pack seed's sample in this stack (open the stack with [`Seed::Pack`]).
    pub fn pack_sample(&self) -> PackSample<'_> {
        assert!(
            self.clone.ends_with("clones/acme-agent-pack-sample"),
            "the stack was not seeded with Seed::Pack: its clone is {}",
            self.clone.display()
        );
        PackSample { stack: self }
    }
}

// The hook's API: each story of the pack uses the part it needs.
#[allow(dead_code)]
impl PackSample<'_> {
    /// The sample's clone on disk (the project's linked checkout).
    pub fn dir(&self) -> &Path {
        &self.stack.clone
    }

    /// The commit the clone is at.
    pub fn head(&self) -> String {
        git(self.dir(), &["rev-parse", "HEAD"], None)
    }

    /// Commit an edit to the sample as the client would: each `(path, Some(text))` writes the file,
    /// each `(path, None)` removes it. The commit carries a made-up client identity and a date
    /// that only depends on how many commits the clone has, so the same edits give the same
    /// commit ids in every run. Returns the new commit.
    pub fn commit_client_edit(&self, files: &[(&str, Option<&str>)], message: &str) -> String {
        let dir = self.dir();
        for (path, text) in files {
            let full = dir.join(path);
            match text {
                Some(text) => {
                    std::fs::create_dir_all(full.parent().expect("a parent")).expect("a folder");
                    std::fs::write(&full, text).expect("the edit is written");
                }
                None => std::fs::remove_file(&full)
                    .unwrap_or_else(|e| panic!("{path} cannot be removed: {e}")),
            }
        }
        let count: u32 = git(dir, &["rev-list", "--count", "HEAD"], None)
            .parse()
            .expect("a commit count");
        let when = format!("2026-11-03T{:02}:00:00Z", 10 + count.min(13));
        git(dir, &["add", "-A"], None);
        git(dir, &["commit", "-q", "-m", message], Some(&when));
        self.head()
    }

    /// Run the token-free re-inspection of the sample at the current commit, through the server's
    /// own start route as the app starts one: the project made active, then
    /// `POST /api/onboard/audit/start` with the deterministic checks only, so no model can be
    /// asked. Waits for the job to finish and for the server's inspection store to hold the new
    /// inspection, which must name the commit the clone is at.
    pub fn check_at_head(&self) -> Checked {
        let stack = self.stack;
        let sha = self.head();
        let before = self.inspections().len();
        let (status, body) = post_json(
            &format!("{}/api/projects/active", stack.server),
            &json!({ "id": stack.project }),
        );
        assert_eq!(status, 200, "the project is made active: {body}");
        let (status, body) = post_json(
            &format!("{}/api/onboard/audit/start", stack.server),
            &json!({
                "repos": [SAMPLE_REPO],
                "rules": [],
                "run_ai_review": false,
                "run_deterministic": true,
                "incremental": false,
                // A client engagement needs a spend limit above zero to start; the deterministic
                // checks spend nothing against it.
                "max_cost_usd": 1.0,
            }),
        );
        assert_eq!(status, 200, "the re-inspection starts: {body}");
        let started: Value = serde_json::from_str(&body).expect("JSON");
        let job_id = started["job_id"].as_str().expect("a job id").to_string();

        let start = Instant::now();
        let job = loop {
            let job = get_json(&format!("{}/api/onboard/audit/job/{job_id}", stack.server));
            let status = job["job"]["status"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            if status == "done" {
                break job;
            }
            assert!(
                status != "failed" && status != "cancelled",
                "the re-inspection at {sha} ended {status}: {job}"
            );
            assert!(
                start.elapsed() < CHECK_PATIENCE,
                "the re-inspection at {sha} did not finish in {CHECK_PATIENCE:?}: {job}"
            );
            std::thread::sleep(Duration::from_millis(100));
        };

        let inspections = self.inspections();
        assert_eq!(
            inspections.len(),
            before + 1,
            "the re-inspection recorded one inspection: {job}"
        );
        let latest = inspections.last().expect("an inspection").clone();
        let read = audited_sha(&latest)
            .unwrap_or_else(|| panic!("the new inspection names no commit of {SAMPLE_REPO}"));
        assert_eq!(
            read, sha,
            "the re-inspection read the commit the clone is at"
        );
        Checked {
            inspection: latest["id"].as_str().unwrap_or_default().to_string(),
            sha,
            job,
        }
    }

    /// Advance the sample: commit the client's edit, then re-run the check at the new commit.
    pub fn advance(&self, files: &[(&str, Option<&str>)], message: &str) -> Checked {
        self.commit_client_edit(files, message);
        self.check_at_head()
    }

    /// The project's inspections, oldest first, as the server's inspection store holds them.
    pub fn inspections(&self) -> Vec<Value> {
        let store = self.stack.store("inspections");
        let entries = store
            .get("entries")
            .or_else(|| store.get("inspections"))
            .unwrap_or(&store);
        entries.as_array().cloned().unwrap_or_default()
    }
}

/// The commit of the sample an inspection read, as its report's provenance records it.
fn audited_sha(inspection: &Value) -> Option<String> {
    inspection["report"]["provenance"]["audited_refs"]
        .as_array()?
        .iter()
        .find(|r| r["repo"] == SAMPLE_REPO)?["sha"]
        .as_str()
        .map(str::to_string)
}

/// `git <args>` in `dir` with no user or system configuration, its trimmed output. A commit
/// (`when` set) carries the made-up client's identity and that date.
fn git(dir: &Path, args: &[&str], when: Option<&str>) -> String {
    let mut cmd = Command::new("git");
    cmd.args(camerata_server::test_git::DETERMINISTIC_GIT)
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null");
    if let Some(when) = when {
        cmd.env("GIT_AUTHOR_NAME", "Acme developer")
            .env("GIT_AUTHOR_EMAIL", "developer@example.com")
            .env("GIT_COMMITTER_NAME", "Acme developer")
            .env("GIT_COMMITTER_EMAIL", "developer@example.com")
            .env("GIT_AUTHOR_DATE", when)
            .env("GIT_COMMITTER_DATE", when);
    }
    let out = cmd.output().expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}
