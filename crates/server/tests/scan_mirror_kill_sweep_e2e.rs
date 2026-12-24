#![allow(clippy::unwrap_used)]
//! A scan killed while its tools run leaves a private copy of the repository's source on disk (the
//! scan mirror). The server removes it when it next starts, and leaves alone a mirror a live run
//! still holds (found in the review of the crash-resume work, #1188).
//!
//! The scan is real: a separate process (this test binary, started again on the helper test below)
//! runs the real dependency audit, which builds a real mirror and runs the pinned osv-scanner on
//! it. The osv-scanner is a stand-in that says it began and then waits, so the kill lands while
//! the tool runs. The kill is a real SIGKILL, so no destructor runs. The restart is the real
//! `camerata-server` binary.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use camerata_server::pinned_tools::{fixtures, Artifact, Platform, ToolEnv};

/// Set on the helper test's process; without it the helper does nothing.
const VICTIM_ENV: &str = "CAMERATA_KILL_SWEEP_VICTIM";
const VICTIM_REPO_ENV: &str = "CAMERATA_KILL_SWEEP_REPO";
const VICTIM_TOOLING_ENV: &str = "CAMERATA_KILL_SWEEP_TOOLING";
const VICTIM_TEST: &str = "the_helper_that_runs_the_scan_the_parent_kills";

/// In place of the pinned osv-scanner: answers `--version`; a scan says it began, then waits while
/// the process that started it (the scan) is alive, so the tool does not outlive a killed scan.
fn waiting_osv(mark: &Path) -> String {
    format!(
        r#"#!/bin/sh
if [ "$1" = "--version" ]; then echo "osv-scanner version: 1.9.2"; exit 0; fi
touch "{}"
n=0
while kill -0 "$PPID" 2>/dev/null && [ "$n" -lt 600 ]; do sleep 0.1; n=$((n+1)); done
echo '{{"results":[]}}'
"#,
        mark.display()
    )
}

/// The helper: in the scan's own process, run the real dependency audit on the repository named by
/// the environment. Not a test of anything on its own: it returns at once unless the parent test
/// started it with [`VICTIM_ENV`], and then it blocks until the parent kills it.
#[test]
fn the_helper_that_runs_the_scan_the_parent_kills() {
    if std::env::var_os(VICTIM_ENV).is_none() {
        return;
    }
    let repo = PathBuf::from(std::env::var_os(VICTIM_REPO_ENV).unwrap());
    let tooling = PathBuf::from(std::env::var_os(VICTIM_TOOLING_ENV).unwrap());
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let tools = ToolEnv::new(
            tooling,
            Platform::current(),
            std::sync::Arc::new(fixtures::FakeSource::default()),
        );
        let _ = camerata_server::dep_audit::run_dep_audit_listed(
            "acme/web",
            &repo,
            &camerata_server::onboard::scope::RepoScope::none(),
            &tools,
        )
        .await;
    });
}

struct World {
    _root: tempfile::TempDir,
    state: PathBuf,
    repo: PathBuf,
    tooling: PathBuf,
    mark: PathBuf,
}

fn world() -> World {
    let root = tempfile::tempdir().unwrap();
    let state = root.path().join("state");
    let repo = root.path().join("repo");
    let tooling = root.path().join("tooling");
    for d in [&state, &repo, &tooling] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(repo.join("package.json"), "{\"name\":\"acme\"}\n").unwrap();
    std::fs::write(repo.join("package-lock.json"), "{}\n").unwrap();
    let seeded = tooling.clone();
    std::thread::spawn(move || {
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(fixtures::seed_fakes_under_the_real_pins(&seeded));
    })
    .join()
    .unwrap();
    let mark = root.path().join("osv-began");
    fixtures::replace_installed_program(&tooling, Artifact::OsvScanner, &waiting_osv(&mark));
    World {
        _root: root,
        state,
        repo,
        tooling,
        mark,
    }
}

fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
    let started = Instant::now();
    while !ready() {
        assert!(
            started.elapsed() < Duration::from_secs(90),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The scan: this test binary again, running only the helper.
fn start_scan(w: &World) -> Child {
    camerata_test_env::offline_command(std::env::current_exe().unwrap())
        .args(["--exact", VICTIM_TEST, "--nocapture", "--test-threads=1"])
        .env("CAMERATA_STATE_DIR", &w.state)
        .env(VICTIM_ENV, "1")
        .env(VICTIM_REPO_ENV, &w.repo)
        .env(VICTIM_TOOLING_ENV, &w.tooling)
        .env_remove(camerata_server::dep_audit::DISABLE_ENV_VAR)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

/// What the server wrote to its error output, kept to say why it did not start.
fn server_errors(w: &World) -> PathBuf {
    w.mark.with_file_name("server-stderr.txt")
}

/// The real server binary, its stdout read line by line on a thread.
fn start_server(w: &World) -> (Child, Receiver<String>) {
    let mut child = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata-server"))
        .env("CAMERATA_STATE_DIR", &w.state)
        // Its own data folder: a server refuses to start beside another one on the same folder,
        // and the default is the folder of the app on this machine.
        .env("CAMERATA_DATA_DIR", w.mark.with_file_name("data"))
        .env("CAMERATA_TOOLING_DIR", &w.tooling)
        .env("CAMERATA_SERVER_ADDR", "127.0.0.1:0")
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(server_errors(w)).unwrap())
        .spawn()
        .unwrap();
    let out = child.stdout.take().unwrap();
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    (child, rx)
}

/// Read the server's lines until one contains `needle`; the lines read so far on a timeout.
fn lines_until(rx: &Receiver<String>, needle: &str) -> Result<Vec<String>, Vec<String>> {
    let started = Instant::now();
    let mut seen = Vec::new();
    while started.elapsed() < Duration::from_secs(60) {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => {
                let hit = line.contains(needle);
                seen.push(line);
                if hit {
                    return Ok(seen);
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    Err(seen)
}

/// The server's lines up to the one that says it listens; the server is stopped either way. A
/// server that did not start is told with how long it took, how it ended (`None`: it still ran)
/// and its error output.
fn until_it_listens(w: &World, server: &mut Child, lines: &Receiver<String>) -> Vec<String> {
    let started = Instant::now();
    let seen = lines_until(lines, "camerata-server listening");
    if seen.is_err() {
        // Its output is closed just before it ends, so give the end a moment.
        std::thread::sleep(Duration::from_millis(500));
    }
    let ended = server.try_wait();
    stop(server);
    seen.unwrap_or_else(|seen| {
        panic!(
            "the server did not start in {:?}. How it ended: {ended:?}. Its lines: {seen:?}. Its \
             error output:\n{}",
            started.elapsed(),
            std::fs::read_to_string(server_errors(w)).unwrap_or_default()
        )
    })
}

/// The run folders under the mirrors folder of the state folder `state`.
fn mirror_runs(state: &Path) -> Vec<PathBuf> {
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state);
    let root = camerata_server::scan_mirror::mirrors_root();
    let mut runs: Vec<PathBuf> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    runs.sort();
    runs
}

fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// SIGKILL while the tool runs on the mirror; restart the server: no mirror is left.
#[cfg(unix)]
#[test]
#[serial_test::serial(process_env)]
fn a_scan_killed_while_its_tools_run_leaves_no_mirror_after_the_server_starts() {
    let w = world();
    let mut scan = start_scan(&w);
    wait_for("the tool to begin on the mirror", || w.mark.exists());
    // The tool is running, so the mirror exists and holds the repository's dependency files.
    let runs = mirror_runs(&w.state);
    assert_eq!(runs.len(), 1, "one scan, one mirror: {runs:?}");
    assert!(
        runs[0].join("mirror/acme_web/package-lock.json").exists(),
        "the mirror holds a copy of the source"
    );

    scan.kill().unwrap(); // SIGKILL: no destructor runs, the mirror stays behind
    scan.wait().unwrap();
    assert_eq!(
        mirror_runs(&w.state),
        runs,
        "the kill left the mirror on disk: that is the state this test starts from"
    );

    let (mut server, lines) = start_server(&w);
    // The start-up sweeps run before the server binds, so once it listens they are done.
    let seen = until_it_listens(&w, &mut server, &lines);
    assert!(
        seen.iter()
            .any(|l| l.contains("removed 1 leftover scan mirror folder")),
        "the server did not say it swept the mirror: {seen:?}"
    );
    let left = mirror_runs(&w.state);
    assert!(left.is_empty(), "a mirror is left after start: {left:?}");
}

/// The mirror of a scan that is still running is not touched by a server that starts meanwhile.
#[cfg(unix)]
#[test]
#[serial_test::serial(process_env)]
fn a_server_start_leaves_the_mirror_of_a_live_scan_alone() {
    let w = world();
    let mut scan = start_scan(&w);
    wait_for("the tool to begin on the mirror", || w.mark.exists());
    let runs = mirror_runs(&w.state);
    assert_eq!(runs.len(), 1, "{runs:?}");

    let (mut server, lines) = start_server(&w);
    // The sweeps run before the server binds, so once it listens the start-up is over.
    let seen = until_it_listens(&w, &mut server, &lines);
    assert!(
        !seen.iter().any(|l| l.contains("leftover scan mirror")),
        "the server swept a live scan's mirror: {seen:?}"
    );
    let still = mirror_runs(&w.state);
    stop(&mut scan);
    assert_eq!(still, runs, "a live scan's mirror was removed");
}
