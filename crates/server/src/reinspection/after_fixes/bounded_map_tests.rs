use super::*;
use crate::reinspection::earlier::CommitId;
use crate::test_support::reinspection_fixture::{build_acme_shop, FixtureCommit};

#[tokio::test]
#[allow(clippy::disallowed_methods)] // Reviewed: a made-up repository, so no project and no saved limits (#673).
async fn a_comparison_that_takes_too_long_is_refused_in_one_sentence() {
    let shop = build_acme_shop();
    let pair = CommitPair {
        repo: "acme/shop".to_string(),
        from: CommitId::new(shop.commits.id(FixtureCommit::Inspected)).expect("a commit"),
        to: CommitId::new(shop.commits.id(FixtureCommit::Fixed)).expect("a commit"),
    };
    let limits = Limits::defaults();
    let refused = diff_map_within(shop.repo(), &pair, &limits, Duration::ZERO).await;
    assert_eq!(
        refused.expect_err("no time at all").to_string(),
        "Comparing the two commits of acme/shop took longer than 0 seconds and was stopped. No \
         status was given to any problem."
    );
    let map = diff_map_within(shop.repo(), &pair, &limits, TIME_LIMIT).await;
    let changed = map.expect("in time");
    let changed = changed.changed_paths();
    assert!(changed.contains("src/http/router.ts"), "{changed:?}");
    // Moved without an edit, and a file that is gone: neither has changed code to read.
    assert!(!changed.contains("src/lib/logging.ts"), "{changed:?}");
    assert!(!changed.contains("src/legacy/coupons.ts"), "{changed:?}");
}

#[tokio::test]
#[allow(clippy::disallowed_methods)] // Reviewed: a made-up repository, so no project and no saved limits (#673).
async fn commits_that_cannot_be_compared_are_refused_with_the_reason() {
    let shop = build_acme_shop();
    let pair = CommitPair {
        repo: "acme/shop".to_string(),
        from: CommitId::new(&"9".repeat(40)).expect("a commit id"),
        to: CommitId::new(shop.commits.id(FixtureCommit::Fixed)).expect("a commit"),
    };
    let refused = diff_map_within(shop.repo(), &pair, &Limits::defaults(), TIME_LIMIT).await;
    assert!(matches!(refused, Err(BoundedMapError::Failed { .. })));
}
