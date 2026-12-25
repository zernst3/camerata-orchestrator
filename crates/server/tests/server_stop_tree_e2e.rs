#![allow(clippy::unwrap_used)]
//! The real `camerata-server` binary stops what it started when its terminal closes (#867).
//! Children lead process groups of their own, so a hangup sent to the server's group no longer
//! reaches them: the server has to hear it and stop them. The child here is the `claude` call of
//! a chat question, answered by a stand-in that plants a grandchild and ignores SIGTERM.
//! Nothing is sent to a model.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};

use camerata_test_env::planted::{PlantedGrandchild, CEILING};

struct Server {
    child: Child,
    lines: Receiver<String>,
    addr: String,
    _dir: tempfile::TempDir,
}

impl Server {
    /// Start the real binary in a process group of its own, on a free port and folders of its
    /// own, with `claude` as its `claude` program. `wrap` is a shell line run before the server
    /// takes the shell's place.
    fn start(claude: &str, wrap: &str) -> Self {
        assert_ne!(
            camerata_sighup_probe::sighup_ignored(),
            Some(true),
            "run this test with SIGHUP at its default"
        );
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("claude");
        std::fs::write(&program, format!("#!/bin/sh\n{claude}\n")).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        // A port that was free a moment ago: the server prints the address it was given, so it
        // cannot be asked to pick one.
        let addr = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .to_string();
        let mut child = camerata_test_env::offline_command("sh")
            .arg("-c")
            .arg(format!("{wrap} exec \"$0\""))
            .arg(env!("CARGO_BIN_EXE_camerata-server"))
            .env("HOME", dir.path().join("home"))
            .env("CAMERATA_STATE_DIR", dir.path().join("state"))
            .env("CAMERATA_DATA_DIR", dir.path().join("data"))
            .env("CAMERATA_TOOLING_DIR", dir.path().join("tooling"))
            .env("CAMERATA_SERVER_ADDR", &addr)
            .env("CAMERATA_CLAUDE_PROGRAM", &program)
            .current_dir(dir.path())
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let server = Self {
            child,
            lines,
            addr,
            _dir: dir,
        };
        server.line_with("listening on");
        server
    }

    /// The next line of the server's output that holds `needle`.
    fn line_with(&self, needle: &str) -> String {
        loop {
            let line = self
                .lines
                .recv_timeout(CEILING)
                .unwrap_or_else(|e| panic!("no server line with {needle:?}: {e}"));
            if line.contains(needle) {
                return line;
            }
        }
    }

    /// Send one request and give back the open connection.
    fn request(&self, method: &str, path: &str, body: &str) -> TcpStream {
        let mut stream = TcpStream::connect(&self.addr).unwrap();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.addr,
            body.len()
        )
        .unwrap();
        stream
    }

    /// Send `signal` to the server's whole process group, as a terminal does.
    fn signal_group(&self, signal: &str) {
        let group = format!("-{}", self.child.id());
        let sent = Command::new("kill")
            .args(["-s", signal, "--", &group])
            .status()
            .unwrap();
        assert!(sent.success(), "kill -s {signal} {group}");
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn closing_the_terminal_stops_the_model_call_the_server_started() {
    let mut planted = PlantedGrandchild::new("server-hangup");
    let server = Server::start(&format!("trap '' TERM\n{}", planted.script()), "");
    let _chat = server.request("POST", "/api/chat", r#"{"prompt":"hello"}"#);
    let pid = planted.wait_up();

    server.signal_group("HUP");

    assert!(
        planted.gone(),
        "grandchild {pid} still runs after the server's terminal closed"
    );
    server.line_with("stopped on SIGHUP");
}

#[test]
fn a_server_started_with_the_hangup_ignored_keeps_serving_through_it() {
    let server = Server::start("exit 1", "trap '' HUP;");

    server.signal_group("HUP");

    let mut answer = String::new();
    server
        .request("GET", "/api/health", "")
        .read_to_string(&mut answer)
        .unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    server.signal_group("TERM");
    let stopped = server.line_with("stopped on");
    assert!(stopped.ends_with("stopped on SIGTERM"), "{stopped}");
}
