#![allow(clippy::unwrap_used)]
//! [`stop_every_tree`] reaches every live tree at once and refuses every start after it (#867).
//! Its own test binary: the refusal after it is for the whole process.
#![cfg(unix)]

use camerata_process_tree::{stop_every_tree, TreeCommand};
use camerata_test_env::planted::PlantedGrandchild;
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

    assert_eq!(stop_every_tree(), 2);
    assert!(
        tokio::task::block_in_place(|| first.gone() && second.gone()),
        "grandchildren {pids:?} survived the exit path"
    );

    let refused = Command::new("sh")
        .args(["-c", "exit 0"])
        .spawn_tree()
        .unwrap_err();
    assert!(
        refused.to_string().contains("the app is stopping"),
        "{refused}"
    );
    drop((a, b));
}
