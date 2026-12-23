//! Closing the app leaves nothing its server started running (#867). The app ends its server
//! with SIGTERM and, after a wait, SIGKILL ([`super::terminate_with`]). The server gives its
//! children's process trees a grace and then kills what is left, so a tree that ignores SIGTERM
//! dies only if the app's wait is longer than the server's stop.
//!
//! The stand-in server is this test binary, run again with an environment variable holding the
//! shell line that plants the grandchild. It installs the server's own stop hook and starts that
//! line through the process tree, as the server starts its children.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use camerata_process_tree::TreeCommand;
use camerata_test_env::planted::PlantedGrandchild;

use super::{send_term, terminate_with};

const STAND_IN: &str = "CAMERATA_SERVER_STOP_STAND_IN";

/// The stand-in server's half. It returns at once unless the parent test set it up.
#[test]
fn server_stand_in() {
    let Ok(script) = std::env::var(STAND_IN) else {
        return;
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        camerata_server::stop_hook::install();
        let tree = tokio::process::Command::new("sh")
            .arg("-c")
            .arg(&script)
            .spawn_tree()
            .unwrap();
        println!("READY");
        std::io::stdout().flush().unwrap();
        // The hook ends the process; the tree's owner is never dropped.
        std::future::pending::<()>().await;
        drop(tree);
    });
}

#[test]
fn closing_the_app_leaves_no_process_that_ignores_sigterm() {
    if std::env::var_os(STAND_IN).is_some() {
        return;
    }
    let mut planted = PlantedGrandchild::new("app-close");
    // The shell and the grandchild both ignore SIGTERM (an ignored signal is inherited).
    let script = format!("trap '' TERM; {}", planted.script());
    let mut server = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "server_process::stop_tests::server_stand_in",
            "--nocapture",
            "--test-threads",
            "1",
        ])
        .env(STAND_IN, script)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(server.stdout.take().unwrap()).lines();
    while !lines
        .next()
        .expect("the stand-in said READY")
        .unwrap()
        .contains("READY")
    {}
    let pid = planted.wait_up();

    // What the app does when it closes.
    terminate_with(server, send_term);

    assert!(
        planted.gone(),
        "grandchild {pid} still runs after the app closed its server"
    );
}
