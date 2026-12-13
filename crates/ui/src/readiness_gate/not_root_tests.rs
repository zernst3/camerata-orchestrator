//! #834, real-component tests on the readiness gate's modal (`ResolveModal`): a project whose saved
//! local folder is inside its repository, not its root, is paused, and the modal says so, naming
//! the saved folder and the root, instead of claiming no local match exists.

use super::*;

const SUB: &str = "/work/acme-widgets/src/api";
const ROOT: &str = "/work/acme-widgets";

#[component]
fn Harness() -> Element {
    rsx! {
        ResolveModal {
            project_id: "proj-7".to_string(),
            readiness: Readiness {
                state: ProjectReadiness::Unlinked,
                repos: vec![RepoResolution {
                    repo: "acme/widgets".to_string(),
                    resolved: false,
                    path: SUB.to_string(),
                    reason: "the saved folder is inside the repository".to_string(),
                    source_deleted: false,
                    deleted_at: None,
                    root: Some(ROOT.to_string()),
                }],
            },
            on_resolved: move |_| {},
            on_close: move |_| {},
        }
    }
}

#[test]
fn the_modal_names_the_saved_folder_and_the_root() {
    let mut vdom = VirtualDom::new(Harness);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains(
            "The saved folder /work/acme-widgets/src/api is inside the repository at \
             /work/acme-widgets, not its root. Select existing clone\u{2026} and pick \
             /work/acme-widgets."
        ),
        "the modal names the root and the fix: {html}"
    );
    assert!(
        html.contains("readiness-repo-not-root"),
        "the line is marked: {html}"
    );
    assert!(
        !html.contains("no local match exists"),
        "a saved folder that is there is not \"no local match\": {html}"
    );
}

#[test]
fn the_readiness_body_carries_the_root() {
    let v = serde_json::json!({
        "ok": true, "readiness": "unlinked",
        "repos": [{ "repo": "acme/widgets", "resolved": false, "path": SUB, "root": ROOT,
                    "code": "not_repo_root", "reason": "inside" }],
    });
    let parsed = parse_readiness(&v);
    assert_eq!(parsed.repos[0].root.as_deref(), Some(ROOT));
}
