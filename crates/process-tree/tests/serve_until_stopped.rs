#![allow(clippy::unwrap_used)]
//! A process inside another process's tree stops the trees it started when its serving ends
//! (#867). Its own test binary: the stop refuses every start after it, for the whole process.
//! The SIGTERM path is shown by `crates/gateway/tests/nested_tree_stop.rs` on the real gateway.
#![cfg(unix)]

use camerata_process_tree::{serve_until_stopped, TreeCommand};
use camerata_test_env::planted::PlantedGrandchild;
use tokio::process::Command;

#[tokio::test(flavor = "multi_thread")]
async fn the_end_of_serving_stops_every_tree_this_process_started() {
    let mut planted = PlantedGrandchild::new("serve-end");
    let tree = Command::new("sh")
        .args(["-c", &planted.script()])
        .spawn_tree()
        .unwrap();
    let pid = tokio::task::block_in_place(|| planted.wait_up());
    // The serving ends on its own (an MCP server's input reached its end).
    let ended = serve_until_stopped(async { "served" }).await.unwrap();
    assert_eq!(ended, Some("served"));
    assert!(
        tokio::task::block_in_place(|| planted.gone()),
        "grandchild {pid} survived the end of serving"
    );
    drop(tree);
}
