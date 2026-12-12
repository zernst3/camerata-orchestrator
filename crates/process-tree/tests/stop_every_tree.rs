#![allow(clippy::unwrap_used)]
//! [`stop_every_tree`] reaches every live tree at once and refuses every start after it (#867).
//! Its own test binary: the refusal after it is for the whole process.
#![cfg(unix)]

use std::process::Stdio;

use camerata_process_tree::{stop_every_tree, TreeCommand, STOP_GRACE};
use camerata_test_env::planted::PlantedGrandchild;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

#[tokio::test(flavor = "multi_thread")]
async fn the_exit_path_kills_every_live_tree_and_refuses_new_starts() {
    // A tree that already ended is off the list: neither counted nor signalled again.
    let ended = Command::new("sh")
        .args(["-c", "exit 0"])
        .status_tree()
        .await
        .unwrap();
    assert!(ended.success());

    let mut first = PlantedGrandchild::new("exit-first");
    let mut second = PlantedGrandchild::new("exit-second");
    // Two live trees whose owners are never dropped: `std::process::exit` runs no destructors.
    let a = Command::new("sh")
        .args(["-c", &first.script()])
        .spawn_tree()
        .unwrap();
    let b = Command::new("sh")
        .args(["-c", &second.script()])
        .spawn_tree()
        .unwrap();
    let pids = tokio::task::block_in_place(|| (first.wait_up(), second.wait_up()));
    // A third tree whose member needs a moment to shut down: on SIGTERM it waits 0.2 s, writes
    // `cleaned` to a file and exits. An exit path that gave no grace would kill it first.
    let cleaned = std::env::temp_dir().join(format!("cam-exit-cleaned-{}", std::process::id()));
    let _ = std::fs::remove_file(&cleaned);
    let mut slow = Command::new("sh")
        .args(["-c", r#"sh -c "$MEMBER" "$0" & wait"#])
        .arg(&cleaned)
        .env(
            "MEMBER",
            r#"trap 'sleep 0.2; echo cleaned > "$0"; exit 0' TERM; echo up; while :; do sleep 1; done"#,
        )
        .stdout(Stdio::piped())
        .spawn_tree()
        .unwrap();
    let mut lines = BufReader::new(slow.take_stdout().unwrap()).lines();
    assert_eq!(lines.next_line().await.unwrap().as_deref(), Some("up"));

    assert_eq!(stop_every_tree(STOP_GRACE), 3);
    assert!(
        tokio::task::block_in_place(|| first.gone() && second.gone()),
        "grandchildren {pids:?} survived the exit path"
    );
    assert_eq!(
        std::fs::read_to_string(&cleaned).unwrap_or_default().trim(),
        "cleaned",
        "the exit path killed a member without its grace"
    );
    let _ = std::fs::remove_file(&cleaned);

    let refused = Command::new("sh")
        .args(["-c", "exit 0"])
        .spawn_tree()
        .unwrap_err();
    assert!(
        refused.to_string().contains("the app is stopping"),
        "{refused}"
    );
    drop((a, b, slow));
}
