#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Fix tier click-through (#789): the whole owner flow of the Fix tier in one test, on the
//! whole-app harness of #757.
//!
//! The Fix tier's lane has its own test binary, so the Fix stories add their steps here and never
//! edit `clickthrough.rs`. It links the same harness (`support.rs`, `app_server.rs` and the
//! command line's zero-token rehearsal kit) and none of the other lanes' tests. Run it with
//! `scripts/clickthrough.sh`, which runs every click-through binary.
//!
//! - `fix_tier/shop_planted.rs`: the made-up sample `acme-shop-planted`;
//! - `fix_tier/script.rs`: the stub script builder (its unit tests run in CI, in the
//!   `fix_tier_script` binary);
//! - `fix_tier/seed.rs`: [`Seed::ShopPlanted`](support::Seed), the sealed starting point;
//! - `fix_tier/flow.rs`: the walk, steps 1 to 11 of section 2 of the Fix tier flow on #247.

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

#[path = "clickthrough/fix_tier/shop_planted.rs"]
mod shop_planted;

// The walk reads part of the script; its unit tests (fix_tier_script) read the rest.
#[allow(dead_code)]
#[path = "clickthrough/fix_tier/script.rs"]
mod script;

#[path = "clickthrough/fix_tier/seed.rs"]
mod seed;

#[path = "clickthrough/fix_tier/flow.rs"]
mod flow;
