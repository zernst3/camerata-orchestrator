#![allow(clippy::unwrap_used)]
//! #907: `camerata repeatability` on the Claude Code backend keeps a saved run per pass, so every
//! Claude Code session a pass creates is on that run's own list in its folder, and
//! `camerata run delete-source --run <id>` removes them like any run's.
//!
//! The model is a fake `claude` on PATH that persists each call's session the way Claude Code
//! does, in the projects folder under a temporary home; the REAL `camerata` binary runs it with no
//! network and no spend.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const NO_KEYCHAIN: &str = camerata_server::credentials::NO_KEYCHAIN_ENV;

const FAKE_CLAUDE: &str = r#"#!/usr/bin/env python3
import hashlib, json, os, re, sys, time
args = sys.argv[1:]
# The run's pre-flight reads the Claude Code version before any model call; it is not a call.
if args == ["--version"]:
    print("2.1.321 (Claude Code)")
    sys.exit(0)
# The system prompt is a private file named by --system-prompt-file (it is too big for argv).
system = ""
if "--system-prompt-file" in args:
    with open(args[args.index("--system-prompt-file") + 1]) as f:
        system = f.read()
if os.environ.get("CAMERATA_FAKE_WARM"):
    sys.exit(0)
# The prompt arrives on stdin (`claude -p` with no prompt argument). Read after the warm-up exit: a
# warm-up run has the test harness's stdin, which never ends.
prompt = sys.stdin.read() if "-p" in args else ""
# Persist the call's session the way Claude Code does: `<projects>/<cwd, "/" and "." as "-">/<id>.jsonl`.
if "--session-id" in args and os.environ.get("FAKE_PROJECTS"):
    sid = args[args.index("--session-id") + 1]
    folder = os.path.join(os.environ["FAKE_PROJECTS"], os.getcwd().replace("/", "-").replace(".", "-"))
    os.makedirs(folder, exist_ok=True)
    with open(os.path.join(folder, sid + ".jsonl"), "w") as f:
        f.write(system + "\n" + prompt + "\n")
digest = hashlib.sha256((system + "\n" + prompt).encode()).hexdigest()[:16]
log = os.environ.get("FAKE_LOG")
def note(what):
    if log:
        with open(log, "a") as f:
            f.write(what + "\t" + digest + "\n")
note("start")
time.sleep(float(os.environ.get("FAKE_DELAY", "0")))
labels = re.findall(r'^<<<UNTRUSTED \S+ "([^"]*)">>>$', prompt, re.M)
# The engine checks that quoted evidence exists, so each finding quotes the real first line of the
# file the request frames: a file is `<<<UNTRUSTED token "path">>>`, then lines as `   N| text`.
first = {}
current = None
for l in prompt.splitlines():
    m = re.match(r'^<<<UNTRUSTED \S+ "([^"]*)">>>$', l)
    if m:
        current = m.group(1)
        continue
    if l.startswith("<<<END UNTRUSTED"):
        current = None
        continue
    if current is not None and current not in first:
        m = re.match(r'^\s*(\d+)\| (.*)$', l)
        if m and m.group(2).strip():
            first[current] = (int(m.group(1)), m.group(2).strip())
if "CONFORMANCE audit" in system:
    findings = [
        {"path": p, "line": first.get(p, (1, ""))[0], "severity": "medium",
         "rule": "unchecked-input",
         "title": "Input is not checked in " + p, "code": first.get(p, (1, "// FIXTURE"))[1],
         "detail": p + " passes input on without checking it."}
        for p in labels if p != "repo map"
    ]
    out = {"findings": findings, "proposed_rules": [], "needs_files": []}
elif "first reviewer of an automated audit" in system:
    out = {"severity": "medium", "real": "yes", "reason": "checked", "effort": "low"}
elif "architect's first reader of this rule group" in system:
    idx = [int(m) for m in re.findall(r'^(\d+): ', prompt, re.M)]
    out = {"summary": "The fixture's sites share one cause.",
           "subgroups": [{"label": "All", "cause": "one shared cause", "summary": "One cause.", "members": idx}],
           "outliers": [], "escalations": [], "disagreements": []}
elif "You sort findings from a code audit" in system:
    # The rule fit judge (#616): no listed rule fits any item.
    out = {"items": [{"n": int(n), "rule": None, "reason": "no listed rule fits"}
                     for n in re.findall(r'^Item (\d+)$', prompt, re.M)]}
elif "ONE concrete, codebase-specific fix" in system:
    out = {"fixes": [{"id": l[len("finding "):], "fix": "Check the input before it is used."}
                     for l in labels if l.startswith("finding ")]}
else:
    out = {"findings": [], "proposed_rules": [], "needs_files": [], "verdicts": [],
           "fixes": [], "recommendations": []}
note("done")
print(json.dumps({"type": "result", "is_error": False, "result": json.dumps(out),
                  "total_cost_usd": 0.01,
                  "usage": {"input_tokens": 1000, "output_tokens": 100}}))
"#;

fn write_script(dir: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn stage_fixture(dest: &Path) {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../server/tests/fixtures/e2e_report_repo");
    fn copy(src: &Path, dest: &Path) {
        std::fs::create_dir_all(dest).unwrap();
        for entry in std::fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            let to = dest.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy(&entry.path(), &to);
            } else {
                std::fs::copy(entry.path(), to).unwrap();
            }
        }
    }
    copy(&root, dest);
    let g = |args: &[&str]| {
        let out = Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dest)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    g(&["init", "-q", "-b", "main"]);
    g(&[
        "config",
        "user.email",
        "repeatability-sessions@camerata.local",
    ]);
    g(&["config", "user.name", "Repeatability Sessions"]);
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "fixture"]);
}

struct World {
    _root: tempfile::TempDir,
    bin_dir: PathBuf,
    state: PathBuf,
    data: PathBuf,
    home: PathBuf,
    repo: PathBuf,
}

impl World {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let w = World {
            bin_dir: root.path().join("bin"),
            state: root.path().join("state"),
            data: root.path().join("data"),
            home: root.path().join("home"),
            repo: root.path().join("repo"),
            _root: root,
        };
        for d in [&w.bin_dir, &w.state, &w.data, &w.home, &w.repo] {
            std::fs::create_dir_all(d).unwrap();
        }
        write_script(&w.bin_dir, "claude", FAKE_CLAUDE);
        stage_fixture(&w.repo);
        w
    }

    /// Claude Code's projects folder under the temporary home: where the fake persists each
    /// session and where "Delete source" looks for them.
    fn projects(&self) -> PathBuf {
        self.home.join(".claude").join("projects")
    }

    fn camerata(&self, args: &[&str]) -> Output {
        self.camerata_in(self.repo.parent().unwrap(), args)
    }

    /// The binary started in the folder `cwd`, as an operator starts it from a terminal.
    fn camerata_in(&self, cwd: &Path, args: &[&str]) -> Output {
        let path = format!(
            "{}:{}",
            self.bin_dir.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
            .current_dir(cwd)
            .args(args)
            .env("PATH", path)
            .env("CAMERATA_STATE_DIR", &self.state)
            .env("CAMERATA_DATA_DIR", &self.data)
            .env("HOME", &self.home)
            .env(NO_KEYCHAIN, "1")
            .env("CAMERATA_OFFLINE", "1")
            .env("FAKE_PROJECTS", self.projects())
            .output()
            .expect("the binary runs")
    }

    fn repeatability(&self) -> Output {
        let repo = self.repo.to_string_lossy().into_owned();
        self.repeatability_in(self.repo.parent().unwrap(), &repo)
    }

    /// `camerata repeatability` started in `cwd` with `--repo` as typed (`repo` may be relative).
    fn repeatability_in(&self, cwd: &Path, repo: &str) -> Output {
        self.camerata_in(
            cwd,
            &[
                "repeatability",
                "--internal",
                "--backend",
                "cli",
                "--max-cost-usd",
                "100",
                "--efficiency",
                "warm_schedule=off",
                "--efficiency",
                "terse_output=off",
                "--format",
                "json",
                "--repo",
                repo,
            ],
        )
    }

    /// Every session file the fake wrote: its id.
    fn session_ids_on_disk(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for folder in std::fs::read_dir(self.projects())
            .into_iter()
            .flatten()
            .flatten()
        {
            for file in std::fs::read_dir(folder.path())
                .into_iter()
                .flatten()
                .flatten()
            {
                if let Some(id) = file
                    .file_name()
                    .to_str()
                    .and_then(|n| n.strip_suffix(".jsonl"))
                {
                    out.insert(id.to_string());
                }
            }
        }
        out
    }

    fn run_dir(&self, run_id: &str) -> PathBuf {
        self.state.join("camerata").join("runs").join(run_id)
    }

    /// The ids on the saved run's own list.
    fn listed_ids(&self, run_id: &str) -> BTreeSet<String> {
        let list = camerata_server::session_lists::run_list_path(&self.run_dir(run_id));
        camerata_server::session_lists::read_list(&list)
            .unwrap()
            .into_iter()
            .map(|s| s.session_id)
            .collect()
    }
}

/// The saved run of each pass, from the JSON report (the estimate is printed before it).
fn pass_run_ids(out: &Output) -> Vec<String> {
    let said = text(out);
    assert!(
        matches!(out.status.code(), Some(0) | Some(4)),
        "the command ran both passes: {said}"
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let report = stdout
        .find("\n{")
        .map(|at| &stdout[at + 1..])
        .unwrap_or_else(|| panic!("no JSON report: {said}"));
    let json: serde_json::Value =
        serde_json::from_str(report).unwrap_or_else(|e| panic!("{e}: {said}"));
    json["runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            r["run_id"]
                .as_str()
                .unwrap_or_else(|| panic!("each pass names its saved run: {r}"))
                .to_string()
        })
        .collect()
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// Both passes run on the Claude Code backend. Each one is a saved run of its own whose list names
/// exactly the sessions that pass created, so together the two lists name every session file on
/// disk. `camerata run delete-source` on the first run removes its sessions and leaves the
/// second's; on the second it removes the rest.
#[test]
#[serial_test::serial(process_env)]
fn each_pass_keeps_its_sessions_on_its_own_saved_run_and_delete_source_removes_them() {
    if !camerata_test_env::python3_on_path_for(
        "each_pass_keeps_its_sessions_on_its_own_saved_run_and_delete_source_removes_them",
    ) {
        return;
    }
    let w = World::new();
    let out = w.repeatability();
    let said = text(&out);
    // Both passes ran (0) or ran and one was incomplete (4): either way it was not refused.
    assert!(
        matches!(out.status.code(), Some(0) | Some(4)),
        "the command ran both passes: {said}"
    );
    // The estimate is printed first; the JSON report follows it.
    let stdout = String::from_utf8_lossy(&out.stdout);
    let report = stdout
        .find("\n{")
        .map(|at| &stdout[at + 1..])
        .unwrap_or_else(|| panic!("no JSON report: {said}"));
    let json: serde_json::Value =
        serde_json::from_str(report).unwrap_or_else(|e| panic!("{e}: {said}"));
    let runs: Vec<String> = json["runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            r["run_id"]
                .as_str()
                .unwrap_or_else(|| panic!("each pass names its saved run: {r}"))
                .to_string()
        })
        .collect();
    assert_eq!(runs.len(), 2);
    assert_ne!(runs[0], runs[1], "one saved run per pass");

    let on_disk = w.session_ids_on_disk();
    let (first, second) = (w.listed_ids(&runs[0]), w.listed_ids(&runs[1]));
    assert!(
        !first.is_empty() && !second.is_empty(),
        "both passes made calls"
    );
    assert!(
        first.is_disjoint(&second),
        "a session is on the list of the pass that made it, and no other"
    );
    let listed: BTreeSet<String> = first.union(&second).cloned().collect();
    assert_eq!(listed, on_disk, "every session file is on a pass's list");
    let record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(w.run_dir(&runs[0]).join("run.json")).unwrap())
            .unwrap();
    assert_eq!(record["origin"], "repeatability", "{record}");

    let out = w.camerata(&["run", "delete-source", "--run", &runs[0]]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        text(&out).contains("were removed from this machine."),
        "{}",
        text(&out)
    );
    assert_eq!(
        w.session_ids_on_disk(),
        second,
        "the first pass's sessions are gone and the second pass's stay"
    );

    let out = w.camerata(&["run", "delete-source", "--run", &runs[1]]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        w.session_ids_on_disk().is_empty(),
        "no session file of either pass is left"
    );
}

/// A relative `--repo` (an operator in the repo's parent folder typing `--repo repo`) is saved as
/// the absolute folder it names, so the project's "Delete source" and "Delete project", which find
/// the runs that covered a checkout with `runs_covering` and `runs_of_project`, find both passes
/// and remove their Claude Code session files.
#[test]
#[serial_test::serial(process_env)]
fn a_relative_repo_is_saved_as_its_absolute_folder_so_deletion_finds_both_passes() {
    if !camerata_test_env::python3_on_path_for(
        "a_relative_repo_is_saved_as_its_absolute_folder_so_deletion_finds_both_passes",
    ) {
        return;
    }
    let w = World::new();
    let parent = w.repo.parent().unwrap().to_path_buf();
    let typed = w.repo.file_name().unwrap().to_string_lossy().into_owned();
    let runs = pass_run_ids(&w.repeatability_in(&parent, &typed));
    assert_eq!(runs.len(), 2);

    for run in &runs {
        let record: serde_json::Value =
            serde_json::from_slice(&std::fs::read(w.run_dir(run).join("run.json")).unwrap())
                .unwrap();
        let dir = PathBuf::from(record["repos"][0]["dir"].as_str().unwrap());
        assert!(
            dir.is_absolute(),
            "run {run} saved its folder as {}",
            dir.display()
        );
        assert_eq!(
            dir.canonicalize().unwrap(),
            w.repo.canonicalize().unwrap(),
            "run {run} saved the folder the operator named"
        );
        assert_eq!(
            record["repos"][0]["name"], typed,
            "named for the folder it names"
        );
    }

    let runs_root = w.state.join("camerata").join("runs");
    let covering = camerata_server::run_store::runs_covering(&runs_root, &w.repo);
    let mut expected: Vec<PathBuf> = runs.iter().map(|r| w.run_dir(r)).collect();
    expected.sort();
    assert_eq!(
        covering, expected,
        "the checkout's deletion finds both passes"
    );
    let project = camerata_server::run_store::ownership::ProjectRepos {
        id: "proj-acme".to_string(),
        names: Default::default(),
        dirs: vec![w.repo.clone()],
    };
    let owned = camerata_server::run_store::runs_of_project(&runs_root, &project, &[]);
    assert_eq!(owned.mine, expected, "so does the project's own delete");
    let listed: BTreeSet<String> = runs.iter().flat_map(|r| w.listed_ids(r)).collect();
    assert!(!listed.is_empty(), "both passes made calls");
    assert_eq!(
        listed,
        w.session_ids_on_disk(),
        "and every session is listed"
    );
}
