#![allow(clippy::unwrap_used)]
//! The `.env` of the folder a command is started in may be a client's. It cannot redirect what the
//! command talks to, here through a proxy variable: the request must not reach the address the
//! file names.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// An address nothing listens on.
fn closed_address() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().to_string()
}

#[test]
fn a_dot_env_in_the_working_directory_cannot_redirect_a_request() {
    let named_by_the_file = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = named_by_the_file.local_addr().unwrap();
    let reached = Arc::new(AtomicBool::new(false));
    let seen = reached.clone();
    std::thread::spawn(move || {
        if named_by_the_file.accept().is_ok() {
            seen.store(true, Ordering::SeqCst);
        }
    });

    let folder = tempfile::tempdir().unwrap();
    std::fs::write(
        folder.path().join(".env"),
        format!("HTTP_PROXY=http://{address}\nhttp_proxy=http://{address}\n"),
    )
    .unwrap();

    let mut cmd = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"));
    for name in ["HTTP_PROXY", "ALL_PROXY", "NO_PROXY", "REQUEST_METHOD"] {
        cmd.env_remove(name).env_remove(name.to_lowercase());
    }
    let output = cmd
        .current_dir(folder.path())
        .env("CAMERATA_STATE_DIR", folder.path().join("state"))
        .env("CAMERATA_BFF_URL", format!("http://{}", closed_address()))
        .arg("stories")
        .output()
        .unwrap();

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "nothing answers: {stderr}");
    assert!(
        !reached.load(Ordering::SeqCst),
        "the request went to the address the .env names"
    );
    assert!(stderr.contains("2 name(s) in the .env file"), "{stderr}");
}
