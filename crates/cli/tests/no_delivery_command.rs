#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The command line has no way to send code to a repository (#785).
//!
//! On a client engagement every push, ship and pull request route of the server refuses with the
//! owner's sentence (`camerata_server::client_delivery::NOTICE`). The command line is a thin client
//! of those routes (`camerata_client`) and has no command that calls one, so there is no command
//! line path to refuse. The one command that writes to a repository without the server is
//! `worktracker-live` (a comment on an issue through the tracker provider); it stops with the same
//! sentence before it builds a provider, and the tests below pin that. This test keeps it that way: a command or client call that
//! reaches a delivery route fails here until it prints the server's refusal sentence and exits non-zero, with
//! its own test.

use std::path::Path;

/// The paths of the routes that can send code to a repository
/// (`camerata_server::client_delivery::GUARDED_ROUTES`).
const DELIVERY_PATH_PIECES: &[&str] = &[
    "/ship",
    "/git/push",
    "/pr/open",
    "/intake/ship",
    "/onboard/apply",
    "/onboard/open-pr",
    "/onboard/arm",
    "/onboard/ignore",
    "/onboard/ticket",
    "/onboard/ci-rules",
    "/pr/comment",
    "/workitems/comment",
    "/workitems/assign",
    "/workitems/set-parent",
    "/publish",
    "/emit",
];

fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push((
                path.display().to_string(),
                std::fs::read_to_string(&path).unwrap(),
            ));
        }
    }
}

#[test]
fn no_command_line_or_client_code_calls_a_delivery_route() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    sources(&manifest.join("src"), &mut files);
    sources(&manifest.join("../client/src"), &mut files);
    sources(&manifest.join("../mcp/src"), &mut files);
    assert!(!files.is_empty());
    for (path, text) in files {
        // Only the code before a file's test module counts.
        let live = text.split("#[cfg(test)]").next().unwrap_or("");
        for piece in DELIVERY_PATH_PIECES {
            // `assign` is a real command (`camerata assign`, the MCP `assign_work_item` tool): the
            // server refuses it and each prints the refusal sentence and exits non-zero, with a
            // test (`http_cmd::tests::handle_assign_surfaces_the_servers_refusal_sentence`,
            // `camerata_mcp::tests::assign_work_item_tool_carries_the_refusal_sentence`).
            if *piece == "/workitems/assign"
                && path.replace('\\', "/").ends_with("client/src/lib.rs")
            {
                continue;
            }
            // A route path is quoted in the source: `"/api/projects/{id}/ship"`, `"/ship"` and so on.
            let hit = live
                .lines()
                .filter(|l| l.contains("/api/"))
                .any(|l| l.contains(&format!("{piece}\"")) || l.contains(&format!("{piece}?")));
            assert!(
                !hit,
                "{path} calls a delivery route ({piece}): it must print the server's refusal \
                 sentence and exit non-zero on a client engagement, with a test"
            );
        }
    }
}

/// `camerata worktracker-live` writes a comment on a GitHub issue, so it refuses a repository a
/// client engagement lists, and one no internal project lists, with the owner's sentence.
#[test]
fn worktracker_live_refuses_a_client_repository_and_an_unlisted_one() {
    use camerata_server::client_delivery::NOTICE;
    use camerata_server::project::ProjectStore;

    let store = ProjectStore::new();
    let client = store
        .create("Client", vec!["acme/client-api".to_string()])
        .unwrap();
    assert!(client.client_engagement);
    let own = store.create("Own", vec!["acme/own".to_string()]).unwrap();
    store
        .update(&own.id, |p| p.client_engagement = false)
        .unwrap();

    for repo in [
        "acme/client-api",
        "https://github.com/Acme/Client-Api.git",
        "acme/nobody",
    ] {
        let err = camerata::worktracker_live::refuse_unless_internal(&store, repo).expect_err(repo);
        assert_eq!(err.to_string(), NOTICE, "{repo}");
    }
    camerata::worktracker_live::refuse_unless_internal(&store, "acme/own").unwrap();
}

#[test]
fn worktracker_live_checks_the_repository_before_it_builds_a_provider() {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/worktracker_live.rs"),
    )
    .unwrap();
    let live = text.split("#[cfg(test)]").next().unwrap();
    let run = live.find("pub async fn run_worktracker_live").unwrap();
    let body = &live[run..];
    let guard = body
        .find("refuse_unless_internal(")
        .expect("the command checks the repository");
    let provider = body
        .find("GithubProvider::new")
        .expect("the command builds a provider");
    assert!(
        guard < provider,
        "the check must come before the provider is built"
    );
}
