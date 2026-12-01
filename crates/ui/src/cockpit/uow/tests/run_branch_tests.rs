//! Tests for deriving a run branch from the Intake repo scope.

use super::{run_branch_from_scope, RepoScopeView};

fn scope(repo: &str, branch: serde_json::Value) -> RepoScopeView {
    RepoScopeView {
        repo: repo.to_string(),
        branch,
    }
}

#[test]
fn a_single_new_from_base_repo_works_on_the_story_branch() {
    let repos = [scope(
        "acme/api",
        serde_json::json!({ "mode": "new_from_base", "base": "main", "new_name": "" }),
    )];
    assert_eq!(
        run_branch_from_scope("acme/api#7", Some("acme/api"), &repos).as_deref(),
        Some("camerata/acme/api#7")
    );
}

#[test]
fn a_single_existing_branch_repo_works_on_that_branch() {
    let repos = [scope(
        "acme/api",
        serde_json::json!({ "mode": "existing", "branch_name": "feature/x" }),
    )];
    assert_eq!(
        run_branch_from_scope("acme/api#7", Some("acme/api"), &repos).as_deref(),
        Some("feature/x")
    );
}

#[test]
fn with_several_repos_the_issue_repo_decides_and_a_missing_one_gives_none() {
    let repos = [
        scope(
            "acme/web",
            serde_json::json!({ "mode": "existing", "branch_name": "web-branch" }),
        ),
        scope(
            "acme/api",
            serde_json::json!({ "mode": "existing", "branch_name": "api-branch" }),
        ),
    ];
    assert_eq!(
        run_branch_from_scope("acme/api#7", Some("acme/api"), &repos).as_deref(),
        Some("api-branch")
    );
    assert_eq!(
        run_branch_from_scope("acme/other#7", Some("acme/other"), &repos),
        None
    );
    assert_eq!(run_branch_from_scope("draft-1", None, &repos), None);
}

/// The repo that decides is the unit's own, whatever its key looks like: a native unit
/// (`uow-3`) and a key that merely contains a `#` behave the same.
#[test]
fn the_unit_repo_decides_whatever_the_key_looks_like() {
    let repos = [
        scope(
            "acme/web",
            serde_json::json!({ "mode": "existing", "branch_name": "web-branch" }),
        ),
        scope(
            "acme/api",
            serde_json::json!({ "mode": "existing", "branch_name": "api-branch" }),
        ),
    ];
    for key in ["uow-3", "other/repo#9", "no-separator"] {
        assert_eq!(
            run_branch_from_scope(key, Some("acme/web"), &repos).as_deref(),
            Some("web-branch"),
            "key {key:?}"
        );
    }
    assert_eq!(run_branch_from_scope("uow-3", None, &repos), None);
}

#[test]
fn no_repo_in_scope_gives_none() {
    assert_eq!(
        run_branch_from_scope("acme/api#7", Some("acme/api"), &[]),
        None
    );
}

#[test]
fn a_malformed_mode_reads_as_the_default_new_branch() {
    let repos = [scope("acme/api", serde_json::json!("bogus"))];
    assert_eq!(
        run_branch_from_scope("acme/api#7", Some("acme/api"), &repos).as_deref(),
        Some("camerata/acme/api#7")
    );
}
