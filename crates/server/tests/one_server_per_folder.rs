//! One server runs on a data folder, whatever address a second one is told to use.

#![allow(clippy::unwrap_used)]

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

use camerata_api_types::server_lock::{self, ALREADY_RUNNING_EXIT};

/// Ends the server when the test ends.
struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn command(folder: &std::path::Path) -> Command {
    let mut cmd = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata-server"));
    cmd.env("CAMERATA_SERVER_ADDR", "127.0.0.1:0")
        .env("HOME", folder)
        .env("CAMERATA_DATA_DIR", folder.join("data"))
        .env("CAMERATA_STATE_DIR", folder.join("state"))
        .env("CAMERATA_GITHUB_TOKEN", "")
        .stdout(Stdio::piped());
    cmd
}

fn started(folder: &std::path::Path) -> Server {
    listening(command(folder))
}

fn listening(mut command: Command) -> Server {
    let mut server = Server(command.spawn().unwrap());
    let mut lines = BufReader::new(server.0.stdout.take().unwrap()).lines();
    while !lines
        .next()
        .expect("the server listens")
        .unwrap()
        .contains("listening")
    {}
    server
}

#[test]
fn a_second_server_on_the_folder_ends_and_a_killed_one_leaves_it_free() {
    let folder = tempfile::tempdir().unwrap();
    let mut first = started(folder.path());
    let second = command(folder.path()).output().unwrap();
    assert_eq!(second.status.code(), Some(ALREADY_RUNNING_EXIT));
    let why = String::from_utf8_lossy(&second.stderr);
    assert!(why.contains("another server already runs"), "{why}");

    let other = tempfile::tempdir().unwrap();
    let _beside_it = started(other.path());

    first.0.kill().unwrap();
    first.0.wait().unwrap();
    let _next = started(folder.path());
}

/// The variable with the app's process id reaches what the server runs too, such as its terminal. A
/// server a person starts there is not the app's.
#[cfg(unix)]
#[test]
fn only_an_app_that_is_the_servers_parent_counts_as_its_starter() {
    let starter = |app: u32| {
        let folder = tempfile::tempdir().unwrap();
        let mut cmd = command(folder.path());
        cmd.env(server_lock::APP_PID_ENV, app.to_string());
        let _server = listening(cmd);
        server_lock::started_by(&folder.path().join("data/camerata/server.lock"))
    };
    assert_eq!(starter(std::process::id()), Some(std::process::id()));
    assert_eq!(starter(std::os::unix::process::parent_id()), None);
}

/// Asked for something it does not know, such as the `--list` of a test program, it does not start:
/// without a folder of its own it would run on the one of the app on this machine.
#[test]
fn an_argument_ends_it_before_it_touches_the_folder() {
    for argument in ["--list", "--help", "a_test_name"] {
        let folder = tempfile::tempdir().unwrap();
        let mut cmd = command(folder.path());
        cmd.arg(argument).stderr(Stdio::piped());
        let mut server = Server(cmd.spawn().unwrap());
        let since = std::time::Instant::now();
        let ended = loop {
            if let Some(status) = server.0.try_wait().unwrap() {
                break status;
            }
            assert!(since.elapsed().as_secs() < 20, "{argument}: it runs");
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_eq!(ended.code(), Some(2), "{argument}");
        let why = std::io::read_to_string(server.0.stderr.take().unwrap()).unwrap();
        assert!(why.contains(&format!("\"{argument}\"")), "{why}");
        assert_eq!(why.lines().count(), 1, "{why}");
        let left = std::fs::read_dir(folder.path()).unwrap().count();
        assert_eq!(left, 0, "{argument}: it touched the folder");
    }
}
