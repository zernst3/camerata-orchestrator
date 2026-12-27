//! A repository outside GitHub is named without the owner that is ours.

use super::*;

#[test]
fn only_a_repository_outside_github_is_shortened() {
    assert_eq!(client_repo_name("non_github/orders"), "orders");
    assert_eq!(client_repo_name("acme/orders"), "acme/orders");
    assert_eq!(client_repo_name("orders"), "orders");
    assert_eq!(client_repo_name("non_github/"), "non_github/");
}

#[test]
fn every_text_of_a_saved_value_reads_the_short_name_and_no_key_changes() {
    let key = "non_github/orders\u{0}src/a.ts\u{0}SEC-1";
    let saved = serde_json::json!({
        "repo": "non_github/orders",
        "detail": "In non_github/orders and non_github/billing: two calls.",
        "path": "src/non_github/orders.ts",
        "site_key": key,
        "by_repo": {"non_github/orders": 3, "acme/api": 1},
    });
    let short: Value = renamed(&saved, &ClientPaths::default()).expect("a value");
    assert_eq!(
        short,
        serde_json::json!({
            "repo": "orders",
            "detail": "In orders and billing: two calls.",
            "path": "src/non_github/orders.ts",
            "site_key": key,
            "by_repo": {"orders": 3, "acme/api": 1},
        })
    );
}

/// A folder of the client's at the top of the repository may have the name of our owner.
#[test]
fn a_folder_with_the_name_of_our_owner_stays_in_the_clients_paths() {
    let paths = ClientPaths::of(["non_github/a.ts"]);
    let saved = serde_json::json!({
        "repo": "non_github/orders",
        "path": "non_github/a.ts",
        "detail": "non_github/a.ts of non_github/orders reads it.",
    });
    let short: Value = renamed(&saved, &paths).expect("a value");
    assert_eq!(
        short,
        serde_json::json!({
            "repo": "orders",
            "path": "non_github/a.ts",
            "detail": "non_github/a.ts of orders reads it.",
        })
    );
}
