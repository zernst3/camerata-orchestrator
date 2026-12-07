#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Click-through tests of the Agent Pack (epic #387), on the whole-app harness of #757.
//!
//! The pack's lane has its own test binary, so its stories add their files here and never edit
//! `clickthrough.rs`. It links the same harness (`support.rs`, `app_server.rs` and the command
//! line's zero-token rehearsal kit) and none of the other lanes' tests. Run it with
//! `scripts/clickthrough.sh`, which runs every click-through binary.
//!
//! `pack.rs` is the pack's seed ([`Seed::Pack`](support::Seed)) and the hook that advances its
//! sample; `pack_mount.rs` holds the tests of the mount and the seed (#773).

// The shared harness: this binary uses part of it, the other lanes use the rest.
#[allow(dead_code)]
#[path = "clickthrough/support.rs"]
mod support;

/// The whole-app server: the router in this process, with the recorded judgments in scope.
#[allow(dead_code)]
#[path = "clickthrough/app_server.rs"]
mod app_server;

/// The command line's zero-token rehearsal kit (#568), shared, not copied.
#[path = "../../cli/tests/rehearsal/mod.rs"]
mod rehearsal;

#[path = "clickthrough/pack.rs"]
mod pack;

#[path = "clickthrough/pack_mount.rs"]
mod pack_mount;
