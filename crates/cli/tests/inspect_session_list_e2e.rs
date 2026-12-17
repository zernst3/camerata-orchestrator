#![allow(clippy::unwrap_used)]
//! #889: every Claude Code session a command line run creates is on the run's list on disk, in
//! the run's folder, before its call is made. A run killed part way and then resumed keeps the
//! earlier attempt's ids, so "Delete source" (which reads the list as well as the saved
//! inspection) reaches every session file of a run that has no project and was never imported.
//!
//! The model is a fake `claude` on PATH that persists each call's session the way Claude Code
//! does; the REAL `camerata inspect` binary runs it with no network and no spend.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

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

/// Fails the test under CI when python or typst is missing, so a broken CI image can never turn it into a
/// quiet skip.
fn python_and_typst_available(test: &str) -> bool {
    camerata_test_env::python3_on_path_for(test) && camerata_test_env::typst_on_path_for(test)
}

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
    // As a real repository ignores its build output: the scan's own build step leaves it behind.
    std::fs::write(dest.join(".gitignore"), "target/\nCargo.lock\n").unwrap();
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
    g(&["config", "user.email", "kill-e2e@camerata.local"]);
    g(&["config", "user.name", "Kill E2E"]);
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "fixture"]);
}

struct World {
    _root: tempfile::TempDir,
    bin_dir: PathBuf,
    state: PathBuf,
    repo: PathBuf,
    log: PathBuf,
    /// Where the fake `claude` persists each call's session (Claude Code's projects folder).
    projects: PathBuf,
    /// A tooling folder seeded with fake tools under the real pins (#587): with
    /// `CAMERATA_OFFLINE=1` the binary finds every tool ready and downloads nothing.
    tooling: PathBuf,
}

/// Seed `tooling` with the fake tools, on a runtime of its own (callers may be inside one).
fn seed_tooling(tooling: &Path) {
    let tooling = tooling.to_path_buf();
    std::thread::spawn(move || {
        tokio::runtime::Runtime::new().unwrap().block_on(
            camerata_server::pinned_tools::fixtures::seed_fakes_under_the_real_pins(&tooling),
        );
    })
    .join()
    .unwrap();
}

fn world(root: &tempfile::TempDir, name: &str) -> World {
    let base = root.path().join(name);
    let bin_dir = base.join("bin");
    let state = base.join("state");
    let repo = base.join("repo");
    let tooling = base.join("tooling");
    seed_tooling(&tooling);
    for d in [&bin_dir, &state, &repo] {
        std::fs::create_dir_all(d).unwrap();
    }
    write_script(&bin_dir, "claude", FAKE_CLAUDE);
    // Warm both fakes once: the OS checks a new executable the first time it runs.
    // not a Camerata binary: the fake model CLI.
    let _ = Command::new(bin_dir.join("claude"))
        .env("CAMERATA_FAKE_WARM", "1")
        .status();
    stage_fixture(&repo);
    World {
        _root: tempfile::tempdir().unwrap(),
        log: base.join("calls.log"),
        projects: base.join("claude-projects"),
        bin_dir,
        state,
        repo,
        tooling,
    }
}

fn inspect(w: &World, export: &Path, extra: &[&str], envs: &[(&str, &str)]) -> Command {
    let mut cmd = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"));
    cmd.args([
        "inspect",
        "--internal",
        "--backend",
        "cli",
        "--realtime",
        "--full",
        "--finder",
        "engine",
    ])
    .args(["--client", "Example Client Ltd", "--repo-name", "acme/one"])
    .args([
        "--efficiency",
        "warm_schedule=off",
        "--efficiency",
        "terse_output=off",
    ])
    .arg("--repo")
    .arg(&w.repo)
    .arg("--export")
    .arg(export)
    .args(extra);
    let path = format!(
        "{}:{}",
        w.bin_dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    cmd.env("PATH", path)
        .env("CAMERATA_STATE_DIR", &w.state)
        .env("CAMERATA_DATA_DIR", w.state.join("app-data"))
        .env(NO_KEYCHAIN, "1")
        .env("CAMERATA_DISABLE_DEP_AUDIT", "1")
        .env("CAMERATA_OFFLINE", "1")
        .env("CAMERATA_TOOLING_DIR", &w.tooling)
        .env("FAKE_LOG", &w.log)
        .env("FAKE_PROJECTS", &w.projects)
        .stdout(std::fs::File::create(w.log.with_extension("out")).unwrap())
        .stderr(std::fs::File::create(w.log.with_extension("err")).unwrap());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd
}

fn resume_cmd(w: &World, export: &Path, envs: &[(&str, &str)]) -> Command {
    let mut cmd = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"));
    cmd.args(["inspect", "--resume", "latest", "--export"])
        .arg(export);
    let path = format!(
        "{}:{}",
        w.bin_dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    cmd.env("PATH", path)
        .env("CAMERATA_STATE_DIR", &w.state)
        .env("CAMERATA_DATA_DIR", w.state.join("app-data"))
        .env(NO_KEYCHAIN, "1")
        .env("CAMERATA_DISABLE_DEP_AUDIT", "1")
        .env("CAMERATA_OFFLINE", "1")
        .env("CAMERATA_TOOLING_DIR", &w.tooling)
        .env("FAKE_LOG", &w.log)
        .env("FAKE_PROJECTS", &w.projects)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd
}

fn calls_stored(state: &Path) -> usize {
    std::fs::read_dir(state.join("camerata/runs"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|run| {
            std::fs::read_dir(run.path().join("calls"))
                .map(|d| d.count())
                .unwrap_or(0)
        })
        .sum()
}

fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
    let started = std::time::Instant::now();
    while !ready() {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(90),
            "timed out waiting for {what}"
        );
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Every session file the fake wrote: its id.
fn session_ids_on_disk(projects: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for folder in std::fs::read_dir(projects).into_iter().flatten().flatten() {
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

/// The ids on the run folder's list.
fn listed_ids(state: &Path) -> BTreeSet<String> {
    let runs = state.join("camerata/runs");
    let run = std::fs::read_dir(&runs)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_dir())
        .expect("one saved run");
    camerata_server::session_lists::read_list(&camerata_server::session_lists::run_list_path(&run))
        .unwrap()
        .into_iter()
        .map(|s| s.session_id)
        .collect()
}

/// A command line run with no project lists every session it creates in its run folder, through a
/// kill (SIGKILL: nothing is saved at the end) and the resume that finishes it, so source
/// deletion, which reads the list, reaches every session file of both attempts.
#[test]
#[serial_test::serial(process_env)]
fn a_command_line_run_lists_every_session_it_creates_through_a_kill_and_a_resume() {
    if !python_and_typst_available("a_command_line_run_lists_every_session_it_creates") {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let w = world(&root, "listed");
    let export = root.path().join("listed.zip");
    let mut child = inspect(&w, &export, &[], &[("FAKE_DELAY", "0.6")])
        .spawn()
        .unwrap();
    wait_for("some model calls to be stored", || {
        assert!(
            child.try_wait().unwrap().is_none(),
            "the run ended before it made calls: {}{}",
            std::fs::read_to_string(w.log.with_extension("out")).unwrap_or_default(),
            std::fs::read_to_string(w.log.with_extension("err")).unwrap_or_default()
        );
        calls_stored(&w.state) >= 3
    });
    child.kill().unwrap();
    child.wait().unwrap();

    let written_before = session_ids_on_disk(&w.projects);
    assert!(!written_before.is_empty(), "the killed attempt made calls");
    let listed_before = listed_ids(&w.state);
    assert!(
        written_before.is_subset(&listed_before),
        "every session of the killed attempt is on the run's list: written {written_before:?}, \
         listed {listed_before:?}"
    );

    let out = resume_cmd(&w, &export, &[]).output().unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let written = session_ids_on_disk(&w.projects);
    let listed = listed_ids(&w.state);
    assert!(
        written.len() > written_before.len(),
        "the resume made calls of its own"
    );
    assert!(
        written.is_subset(&listed),
        "every session of both attempts, stage 2's included, is on the run's list: not listed \
         {:?}",
        written.difference(&listed).collect::<Vec<_>>()
    );
    assert!(
        listed_before.is_subset(&listed),
        "the resume kept the earlier attempt's ids"
    );
}

/// A run on the Claude Code backend whose run folder cannot be made has no place for its session
/// list, so it does not start: nothing is sent to the model (the stand-in `claude` never runs) and
/// the refusal says why in plain words (#889).
#[test]
#[serial_test::serial(process_env)]
fn a_cli_run_whose_run_folder_cannot_be_made_does_not_start() {
    if !python_and_typst_available("a_cli_run_whose_run_folder_cannot_be_made_does_not_start") {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let w = world(&root, "no-folder");
    // The state folder is a plain file, so no run folder can be made in it.
    let blocked = root.path().join("no-folder").join("state-is-a-file");
    std::fs::write(&blocked, "not a folder").unwrap();
    let export = root.path().join("none.zip");
    let blocked_text = blocked.to_string_lossy().into_owned();
    let out = inspect(&w, &export, &[], &[("CAMERATA_STATE_DIR", &blocked_text)])
        .status()
        .unwrap();
    assert!(!out.success(), "the run is refused");
    let said = std::fs::read_to_string(w.log.with_extension("err")).unwrap_or_default()
        + &std::fs::read_to_string(w.log.with_extension("out")).unwrap_or_default();
    assert!(
        said.contains("cannot start on the Claude Code backend")
            && said.contains("Nothing was sent to the model"),
        "{said}"
    );
    assert!(
        !w.log.exists(),
        "the stand-in claude was never called: {:?}",
        std::fs::read_to_string(&w.log)
    );
    assert!(session_ids_on_disk(&w.projects).is_empty());
}

/// The ids the run's saved report records (`report.json` in the run folder).
fn reported_ids(state: &Path) -> BTreeSet<String> {
    let runs = state.join("camerata/runs");
    let run = std::fs::read_dir(&runs)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_dir())
        .expect("one saved run");
    let report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(run.join("report.json")).unwrap()).unwrap();
    report["provenance"]["model_sessions"]
        .as_array()
        .expect("the report records its sessions")
        .iter()
        .filter_map(|s| s["session_id"].as_str().map(str::to_string))
        .collect()
}

/// The ids of the session files whose prompt is stage 2's (the group reviewer's).
fn stage_two_ids(projects: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for folder in std::fs::read_dir(projects).into_iter().flatten().flatten() {
        for file in std::fs::read_dir(folder.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            let text = std::fs::read_to_string(file.path()).unwrap_or_default();
            if let Some(id) = file
                .file_name()
                .to_str()
                .and_then(|n| n.strip_suffix(".jsonl"))
                .filter(|_| text.contains("architect's first reader of this rule group"))
            {
                out.insert(id.to_string());
            }
        }
    }
    out
}

/// #890: a finished `camerata inspect` records every session it created on its saved report,
/// stage 2's (the rule fit judge, the group reviewer, the duplicate check) included. The report was
/// snapshotted after stage 1 only, so the saved report named no stage 2 session.
#[test]
#[serial_test::serial(process_env)]
fn a_finished_command_line_run_records_its_stage_two_sessions_on_the_report() {
    if !python_and_typst_available(
        "a_finished_command_line_run_records_its_stage_two_sessions_on_the_report",
    ) {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let w = world(&root, "stage-two");
    let export = root.path().join("stage-two.zip");
    let status = inspect(&w, &export, &[], &[]).status().unwrap();
    assert!(
        status.success(),
        "{}{}",
        std::fs::read_to_string(w.log.with_extension("out")).unwrap_or_default(),
        std::fs::read_to_string(w.log.with_extension("err")).unwrap_or_default()
    );

    let written = session_ids_on_disk(&w.projects);
    let stage_two = stage_two_ids(&w.projects);
    assert!(
        !stage_two.is_empty(),
        "stage 2 ran on the Claude Code backend: {written:?}"
    );
    let reported = reported_ids(&w.state);
    let missing: Vec<&String> = written.difference(&reported).collect();
    assert!(
        missing.is_empty(),
        "every session of the run is on its report, stage 2's included: missing {missing:?} \
         (stage 2: {stage_two:?})"
    );
    assert!(
        written.is_subset(&listed_ids(&w.state)),
        "and on the run's list"
    );
}
