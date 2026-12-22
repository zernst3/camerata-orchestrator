//! Nothing a click-through run starts outlives it, and one run never touches another's (#775,
//! #1105). The run's one Chrome and its scratch folder (the profile and the kept seeds) are
//! removed by a watchdog once the test process is gone. These tests run the test binary itself
//! as a child process and look for what it leaves behind, after a normal exit and after
//! `kill -9`, and drive the watchdog directly with decoy processes to show it spares a run whose
//! folder name only begins like its own.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use crate::support::wait::wait_on;
use crate::support::watchdog::{watchdog_for, Killed};
use crate::support::{kill_9, scratch_prefix, serial};

/// The scratch folders the process `pid` made in the temp folder.
fn scratch_of(pid: u32) -> Vec<PathBuf> {
    let prefix = scratch_prefix(pid);
    std::fs::read_dir(std::env::temp_dir())
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with(&prefix))
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default()
}

/// Whether `command_line` (the arguments joined by spaces) has `dir` after one of the flags that
/// give a process a folder (`--user-data-dir=` for a Chrome's profile, `--data-dir ` for the seed
/// command's data folder), and then the end of the text, a space or a `/`: the folder itself or
/// one inside it, never a folder whose name only begins with it (run 123 and run 1234).
fn uses_folder(command_line: &str, dir: &Path) -> bool {
    let dir = dir.display().to_string();
    ["--user-data-dir=", "--data-dir "].iter().any(|flag| {
        let wanted = format!("{flag}{dir}");
        command_line.match_indices(&wanted).any(|(at, _)| {
            matches!(
                command_line[at + wanted.len()..].chars().next(),
                None | Some('/' | ' ')
            )
        })
    })
}

/// The ids of the processes using `dir` (see [`uses_folder`]). Read from `/proc` where there is
/// one (so the tests do not depend on `procps`) and from `pgrep` where there is not (a Mac).
fn users_of(dir: &Path) -> Vec<u32> {
    if Path::new("/proc/self/cmdline").exists() {
        let mut ids = Vec::new();
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return ids;
        };
        for entry in entries.flatten() {
            let Ok(id) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            let Ok(raw) = std::fs::read(entry.path().join("cmdline")) else {
                continue; // it ended while we looked
            };
            let line = String::from_utf8_lossy(&raw).replace('\0', " ");
            if id != std::process::id() && uses_folder(&line, dir) {
                ids.push(id);
            }
        }
        return ids;
    }
    // not a Camerata binary: pgrep.
    let out = Command::new("pgrep")
        .arg("-f")
        .arg("--")
        .arg(format!(
            "(--user-data-dir=|--data-dir ){}(/| |$)",
            dir.display()
        ))
        .output()
        .expect("pgrep runs");
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .filter_map(|id| id.parse().ok())
        .collect()
}

/// How many child runs these tests have started.
static CHILD_RUNS: AtomicUsize = AtomicUsize::new(0);

/// This test binary, run as a child that runs only `test`.
fn run_child(test: &str) -> Child {
    CHILD_RUNS.fetch_add(1, Ordering::SeqCst);
    Command::new(std::env::current_exe().expect("the test binary"))
        // No test downloads (#587): every spawn that may be a Camerata binary runs offline.
        .env("CAMERATA_OFFLINE", "1")
        .args(["--exact", test, "--test-threads=1"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the child test run starts")
}

/// Run `test` in a child until `seen` says what it was waiting for has appeared (`kill` it then
/// with `kill -9`) or until it exits on its own, then say what the child left behind once its
/// watchdog has had its time: every scratch folder it made and every process still using one (the
/// seed command the child had running when it was killed is one).
/// Fails if the child never showed what `seen` looks for.
/// The child seeds and opens a stack of its own, so it takes the turn a stack takes (`serial`).
fn left_after(
    test: &str,
    kill: bool,
    seen: impl Fn(&Path) -> bool,
) -> (bool, Vec<PathBuf>, Vec<u32>) {
    let _turn = serial();
    let mut child = run_child(test);
    let pid = child.id();
    let mut folders: Vec<PathBuf> = Vec::new();
    let mut appeared = false;
    let waited = wait_on(
        "the child run to show its scratch folder and what it starts",
        Duration::from_secs(240),
        Duration::from_millis(50),
        || {
            for folder in scratch_of(pid) {
                if !folders.contains(&folder) {
                    folders.push(folder);
                }
            }
            appeared |= folders.iter().any(|f| seen(f));
            let ended = child.try_wait().expect("the child can be asked").is_some();
            ended || (kill && appeared)
        },
    );
    if let Err(timed_out) = waited {
        let _ = child.kill();
        let _ = child.wait();
        panic!("{timed_out} (folders so far: {folders:?})");
    }
    if kill && appeared {
        child.kill().expect("kill -9 the child");
    }
    let status = child.wait().expect("the child ends");
    assert!(
        appeared || !kill,
        "the child run of {test} ended ({status}) before it could be killed"
    );
    if !kill {
        assert!(status.success(), "the child run failed: {status}");
    }
    // The watchdog notices the test process is gone within a second or so.
    let _ = wait_on(
        "the child's leftovers to go",
        Duration::from_secs(30),
        Duration::from_millis(100),
        || scratch_of(pid).is_empty() && folders.iter().all(|f| users_of(f).is_empty()),
    );
    // A process the watchdog left running could make its folder again: look once more after a
    // moment in which nothing is using one.
    let _ = wait_on(
        "nothing to use the child's scratch folders",
        Duration::from_secs(30),
        Duration::from_millis(100),
        || folders.iter().all(|f| users_of(f).is_empty()),
    );
    std::thread::sleep(Duration::from_secs(2));
    let left_folders = scratch_of(pid);
    let left_chromes: Vec<u32> = folders.iter().flat_map(|f| users_of(f)).collect();
    // Whatever is left is cleared here so a failure does not leave it for the next run.
    for id in &left_chromes {
        kill_9(*id);
    }
    for folder in &left_folders {
        let _ = std::fs::remove_dir_all(folder);
    }
    (appeared, left_folders, left_chromes)
}

/// A test that starts the run's Chrome (and so its scratch folder with a profile inside).
const OPENS_CHROME: &str =
    "waits::a_page_in_the_shared_chrome_gets_the_viewport_every_page_had_before";
/// A test that only seeds: it makes the scratch folder and never starts Chrome.
const ONLY_SEEDS: &str = "seed_copies::a_seed_runs_once_and_each_test_gets_a_folder_of_its_own";
/// A test that makes no scratch folder and starts nothing.
const NEEDS_NOTHING: &str =
    "waits::a_wait_that_never_comes_true_fails_at_its_deadline_naming_what_it_waited_for";

fn has_chrome(folder: &Path) -> bool {
    !users_of(folder).is_empty()
}

/// Whether a test of the run has its work, data and log folders (in `tests/`).
fn has_test_folders(folder: &Path) -> bool {
    let names: Vec<String> = std::fs::read_dir(folder.join("tests"))
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    ["work-", "data-", "logs-"]
        .iter()
        .all(|kind| names.iter().any(|n| n.starts_with(kind)))
}

fn has_seeds(folder: &Path) -> bool {
    folder.join("seeds").is_dir()
}

#[test]
#[serial_test::serial(process_env)]
fn a_run_that_ends_normally_leaves_no_chrome_and_no_scratch_folder() {
    let (appeared, folders, chromes) = left_after(OPENS_CHROME, false, has_chrome);
    assert!(appeared, "the child run never started a Chrome");
    assert_eq!((folders, chromes), (vec![], vec![]));
}

#[test]
#[serial_test::serial(process_env)]
fn a_run_killed_with_kill_9_leaves_no_chrome_and_no_scratch_folder() {
    let (appeared, folders, chromes) = left_after(OPENS_CHROME, true, has_chrome);
    assert!(appeared, "the child run never started a Chrome");
    assert_eq!((folders, chromes), (vec![], vec![]));
}

#[test]
#[serial_test::serial(process_env)]
fn a_run_that_only_seeds_leaves_no_scratch_folder_after_a_normal_exit() {
    let (appeared, folders, chromes) = left_after(ONLY_SEEDS, false, has_seeds);
    assert!(appeared, "the child run never kept a seed");
    assert_eq!((folders, chromes), (vec![], vec![]));
}

#[test]
#[serial_test::serial(process_env)]
fn a_run_that_only_seeds_leaves_no_scratch_folder_after_kill_9() {
    let (appeared, folders, chromes) = left_after(ONLY_SEEDS, true, has_seeds);
    assert!(appeared, "the child run never kept a seed");
    assert_eq!((folders, chromes), (vec![], vec![]));
}

#[test]
#[serial_test::serial(process_env)]
fn a_run_killed_with_kill_9_leaves_none_of_its_tests_work_data_or_log_folders() {
    // The folders of the test that is running are inside the run's scratch folder when the kill
    // comes, so the watchdog that removes the scratch folder removes them too.
    let (appeared, folders, chromes) = left_after(OPENS_CHROME, true, has_test_folders);
    assert!(
        appeared,
        "the child run never made the work, data and log folders of its test inside its scratch folder"
    );
    assert_eq!((folders, chromes), (vec![], vec![]));
}

/// A process whose command line carries `--user-data-dir=<profile>`, as a Chrome's does, killed
/// when dropped.
fn decoy_chrome(profile: &Path) -> Killed {
    // not a Camerata binary: a shell that only sleeps, with a Chrome's flag on its command line.
    // The script is a loop and not a lone command: a shell that is given one command (`sh -c
    // "sleep 300"`) replaces itself with it on some systems (macOS), and the flag on the shell's
    // command line goes with it.
    Killed(
        Command::new("/bin/sh")
            .args(["-c", "while :; do sleep 1; done", "decoy-chrome"])
            .arg(format!("--user-data-dir={}", profile.display()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("the decoy starts"),
    )
}

#[test]
#[serial_test::serial(process_env)]
fn a_runs_watchdog_leaves_the_chrome_of_a_run_whose_folder_name_begins_the_same() {
    let base = tempfile::tempdir().expect("a folder");
    // Run 123 and run 1234: the first folder's name is the beginning of the second's.
    let (short, long) = (
        base.path().join("camerata-clickthrough-123"),
        base.path().join("camerata-clickthrough-1234"),
    );
    for run in [&short, &long] {
        std::fs::create_dir_all(run.join("chrome")).expect("a profile folder");
    }
    let mut chrome_of_short = decoy_chrome(&short.join("chrome"));
    let mut chrome_of_long = decoy_chrome(&long.join("chrome"));
    // Both decoys show with their flag, as a Chrome does, before the watchdog is asked anything:
    // a decoy that lost its flag would be spared by any pattern and prove nothing.
    for (decoy, profile) in [
        (&chrome_of_short, short.join("chrome")),
        (&chrome_of_long, long.join("chrome")),
    ] {
        wait_on(
            &format!("a decoy with --user-data-dir={} to show", profile.display()),
            Duration::from_secs(30),
            Duration::from_millis(50),
            || users_of(&profile) == vec![decoy.0.id()],
        )
        .expect("the decoy shows with its flag");
    }
    // The test process of run 123, stood in for by a process this test ends.
    let mut parent = Command::new("sleep").arg("300").spawn().expect("a parent");
    let _watch = watchdog_for(parent.id(), "click-through-watchdog-test", &[], &short);
    parent.kill().expect("the parent ends");
    let _ = parent.wait();
    wait_on(
        "run 123's watchdog to remove its scratch folder",
        Duration::from_secs(30),
        Duration::from_millis(50),
        || !short.exists(),
    )
    .expect("the watchdog ran");
    // Its own Chrome is gone; the other run's is not, nor is its folder.
    wait_on(
        "run 123's Chrome to be killed",
        Duration::from_secs(30),
        Duration::from_millis(50),
        || chrome_of_short.0.try_wait().expect("asked").is_some(),
    )
    .expect("run 123's Chrome is killed");
    assert!(
        chrome_of_long.0.try_wait().expect("asked").is_none(),
        "run 123's watchdog killed the Chrome of run 1234"
    );
    assert!(
        long.exists(),
        "run 123's watchdog removed run 1234's folder"
    );
}

/// The system's own program `name` (not a wrapper some environment puts earlier on the `PATH`).
#[cfg(target_os = "linux")]
fn program(name: &str) -> PathBuf {
    ["/usr/bin", "/bin"]
        .iter()
        .map(|dir| Path::new(dir).join(name))
        .find(|path| path.exists())
        .unwrap_or_else(|| panic!("{name} is not in /usr/bin or /bin"))
}

// Only where there is a `/proc` to read: elsewhere `pkill` is there to use.
#[cfg(target_os = "linux")]
#[test]
#[serial_test::serial(process_env)]
fn a_watchdog_on_a_machine_without_pkill_still_stops_what_uses_its_folder() {
    let base = tempfile::tempdir().expect("a folder");
    // A `PATH` of what the watchdog's shell needs and no `pkill` (the test image has it, but the
    // watchdog must not depend on it).
    let bin = base.path().join("bin");
    std::fs::create_dir_all(&bin).expect("a bin folder");
    for tool in ["sleep", "tr", "grep", "rm"] {
        std::os::unix::fs::symlink(program(tool), bin.join(tool)).expect("a link");
    }
    let (run, other) = (
        base.path().join("camerata-clickthrough-12"),
        base.path().join("camerata-clickthrough-123"),
    );
    for folder in [&run, &other] {
        std::fs::create_dir_all(folder.join("chrome")).expect("a profile folder");
    }
    let mut using_run = decoy_chrome(&run.join("chrome"));
    let mut using_other = decoy_chrome(&other.join("chrome"));
    let mut parent = Command::new("sleep").arg("300").spawn().expect("a parent");
    let _watch = crate::support::watchdog::spawn_watchdog(
        parent.id(),
        "click-through-watchdog-test",
        &[],
        &run,
        Some(bin.as_os_str()),
    );
    parent.kill().expect("the parent ends");
    let _ = parent.wait();
    wait_on(
        "the watchdog to remove the folder of the run that ended",
        Duration::from_secs(30),
        Duration::from_millis(50),
        || !run.exists(),
    )
    .expect("the watchdog ran");
    wait_on(
        "the process that used the folder to be stopped",
        Duration::from_secs(30),
        Duration::from_millis(50),
        || using_run.0.try_wait().expect("asked").is_some(),
    )
    .expect("the process is stopped without pkill");
    assert!(
        using_other.0.try_wait().expect("asked").is_none(),
        "the watchdog stopped a process of a folder whose name only begins like its own"
    );
    assert!(other.exists(), "the watchdog removed another run's folder");
}

#[test]
#[serial_test::serial(process_env)]
fn a_child_run_waits_until_no_other_test_has_a_stack_open() {
    let anothers_turn = serial();
    let before = CHILD_RUNS.load(Ordering::SeqCst);
    let child_run = std::thread::spawn(|| left_after(NEEDS_NOTHING, false, |_| false));
    let started = wait_on(
        "a child run to start during another test's turn",
        Duration::from_secs(1),
        Duration::from_millis(10),
        || CHILD_RUNS.load(Ordering::SeqCst) > before,
    );
    drop(anothers_turn);
    let (_, folders, chromes) = child_run.join().expect("the child run ends");
    assert!(
        started.is_err(),
        "a child run started while another test had its turn"
    );
    assert!(
        CHILD_RUNS.load(Ordering::SeqCst) > before,
        "the child run never started once the turn was free"
    );
    assert_eq!((folders, chromes), (vec![], vec![]));
}
