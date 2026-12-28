use std::path::PathBuf;
use std::time::Instant;

use super::*;
use crate::scan_tools::semgrep_reach::record_file;

/// A program in the place of Semgrep. It notes the size it may read up to and its folder for
/// temporary files, writes the size as its
/// output, and is never done where `case` fits its arguments: then a process that it started
/// itself sleeps, whose id it notes.
struct Slow {
    dir: tempfile::TempDir,
    program: PathBuf,
}

impl Slow {
    fn on(case: &str) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tempdir");
        let program = dir.path().join("semgrep");
        let text = format!(
            "#!/bin/sh\nwhile [ \"$1\" != --max-target-bytes ]; do shift; done\n\
             echo \"$2\" >> ../sizes\necho \"$TMPDIR\" >> ../temps\ncase \"$2\" in {case}) sleep 600 & echo $! >> ../pids; \
             wait;; esac\necho \"up to $2\"\n"
        );
        std::fs::write(&program, text).expect("write");
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(&program, mode).expect("mode");
        std::fs::create_dir(dir.path().join("app")).expect("folder");
        Self { dir, program }
    }

    async fn run(&self, limit: u64) -> anyhow::Result<Finished> {
        let program = self.program.to_str().expect("UTF-8");
        let app = self.dir.path().join("app");
        let limit = Duration::from_secs(limit);
        let record = record_file(&app).expect("a place");
        run_within(limit, &app, program, "/rules", &record, &[], None).await
    }

    fn lines(&self, name: &str) -> Vec<String> {
        let text = std::fs::read_to_string(self.dir.path().join(name)).unwrap_or_default();
        text.lines().map(String::from).collect()
    }

    /// The processes it started are gone, at once or within the time they get to end.
    async fn left_nothing_running(&self, started: usize) {
        let pids = self.lines("pids");
        assert_eq!(pids.len(), started);
        let is_there = |pid: &String| {
            let mut ps = std::process::Command::new("ps");
            let out = ps.args(["-o", "stat=", "-p", pid]).output().expect("ps");
            let state = String::from_utf8_lossy(&out.stdout).trim().to_string();
            !state.is_empty() && !state.starts_with('Z')
        };
        let start = Instant::now();
        while pids.iter().any(is_there) {
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "{pids:?} still run"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}

#[tokio::test]
async fn a_run_that_is_done_in_time_reads_every_file_once() {
    let slow = Slow::on("none");
    let done = slow.run(60).await.expect("done");
    assert_eq!(done.stdout.trim(), "up to 1048576");
    assert_eq!(done.read_up_to, MAX_FILE_BYTES as u64);
    assert_eq!(slow.lines("sizes"), ["1048576"]);
}

/// Both runs write their temporary files into the folder of the record, which is removed.
#[tokio::test]
async fn no_run_writes_into_the_folder_for_everybodys_temporary_files() {
    let slow = Slow::on("1048576");
    slow.run(5).await.expect("the second run is done");
    let temps = slow.lines("temps");
    assert_eq!(temps.len(), 2, "{temps:?}");
    for temp in temps {
        let temp = Path::new(&temp);
        assert!(temp.ends_with("semgrep-temp"), "{temp:?}");
        assert!(!temp.parent().expect("a folder").exists(), "{temp:?}");
    }
}

/// The first run is ended with what it started, and the second one leaves the large files out.
#[tokio::test]
async fn a_run_over_its_limit_is_ended_and_repeated_without_the_large_files() {
    let slow = Slow::on("1048576");
    let done = slow.run(5).await.expect("the second run is done");
    assert_eq!(done.stdout.trim(), "up to 65536");
    assert_eq!(done.read_up_to, SMALL);
    assert_eq!(slow.lines("sizes"), ["1048576", "65536"]);
    slow.left_nothing_running(1).await;
}

#[tokio::test]
async fn a_second_run_over_the_limit_is_an_error_and_leaves_nothing_running() {
    let slow = Slow::on("*");
    let Err(error) = slow.run(2).await else {
        panic!("it was never done");
    };
    let told = error.to_string();
    assert!(told.contains("not done after 2 seconds"), "{told}");
    assert!(told.contains("over 64 KB. Try again when"), "{told}");
    let list = "the list \"Excluded by agreement\" in the inspection settings";
    assert!(told.ends_with(list), "{told}");
    assert_eq!(slow.lines("sizes"), ["1048576", "65536"]);
    slow.left_nothing_running(2).await;
}

#[test]
fn a_large_repository_gets_more_time() {
    assert_eq!(time_for(0), Duration::from_secs(600));
    assert_eq!(time_for(2_000_000), Duration::from_secs(720));
    assert_eq!(time_for(100_000_000), Duration::from_secs(6_600));
}
