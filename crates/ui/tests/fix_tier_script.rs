#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The stub script builder of the Fix tier click-through (#789), unit tested with no browser.
//!
//! The click-through itself (`clickthrough_fix_tier.rs`) needs Google Chrome and runs on the Mac
//! gate; the script it walks on is built and checked here, in plain `cargo test -p camerata-ui`,
//! so CI holds it too.

// The sample: the walk uses all of it, the script builder part.
#[allow(dead_code)]
#[path = "clickthrough/fix_tier/shop_planted.rs"]
mod shop_planted;

#[path = "clickthrough/fix_tier/script.rs"]
mod script;

#[path = "clickthrough/fix_tier/script_tests.rs"]
mod script_tests;
