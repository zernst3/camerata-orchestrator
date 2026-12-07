//! Whether a governed run pushes its branch on its own after the server's local commit (#415).
//!
//! Two governed runs end with a server commit in the unit's worktree: the dev implement run
//! ([`crate::dev_implement_run`]) and the PR-resolve run ([`crate::pr_resolve_run`]). Both ask
//! [`governed_run_push`] what to do next, and nothing else, so the two cannot drift.
//!
//! # The rule
//!
//! Nothing reaches a client repository without the operator's explicit approval. The approval
//! record and the client restriction on the operator's push and pull request actions are built
//! in #408.
//!
//! - **Client engagement.** On a client engagement (`Project::client_engagement`, the same flag
//!   the client-engagement lock in [`crate::client_lock`] and
//!   `dev_implement_run::dev_loop_client_lock_refusal` read), a governed run never pushes on its
//!   own, whatever tokens are set. It stops at the local commit, and its result says the push
//!   waits for the operator.
//! - **Unknown engagement kind.** When the run's project cannot be read (no active project, or
//!   the project was removed while the run worked), the engagement kind is unknown. The run
//!   fails closed: it treats the project as a client engagement and does not push.
//! - **Non-client project.** On the owner's own projects, the run pushes when a GitHub token is
//!   set, exactly as before. With no token, the commit stays local for the operator to push.
//!
//! The guarded push to a client repository, which pushes only the exact commit the operator
//! approved, is #408 and is not built yet. Until it is, the operator pushes a client branch
//! themselves.

use std::future::Future;

use crate::project::{Project, ProjectStore};

/// What a governed run does with its local commit, as [`governed_run_push`] decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GovernedPush<'a> {
    /// A non-client project with a GitHub token: push the branch with this token.
    Push(&'a str),
    /// A non-client project with no GitHub token: the commit stays local.
    NoToken,
    /// The commit stays local and the push waits for the operator.
    WaitForOperator(HoldReason),
}

/// Why a governed run holds its push for the operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldReason {
    /// The project is a client engagement.
    ClientEngagement,
    /// The run's project could not be read, so its engagement kind is unknown.
    EngagementUnknown,
}

impl HoldReason {
    /// The sentence a run's trail shows when it holds the push of `branch`.
    pub fn explain(self, branch: &str) -> String {
        match self {
            HoldReason::ClientEngagement => format!(
                "This is a client engagement, so the run does not push on its own: pushing \
                 `{branch}` waits for the operator: push it yourself when ready."
            ),
            HoldReason::EngagementUnknown => format!(
                "The project's engagement kind could not be read, so the run treats it as a \
                 client engagement and does not push: pushing `{branch}` waits for the operator."
            ),
        }
    }
}

/// The run's project as read from `projects` just before the push: the project with id
/// `project_id`, or `None` when the run has no project id or no project with that id is in the
/// store (removed while the run worked). Both governed runs read their project through this, so
/// [`governed_run_push`] sees exactly what the store holds at the push.
pub fn run_project(projects: &ProjectStore, project_id: Option<&str>) -> Option<Project> {
    projects.get(project_id?)
}

/// THE engagement check, shared by the governed runs ([`governed_run_push`]) and the operator's
/// own delivery routes ([`crate::client_delivery`], #785): why delivery to the repository of
/// `project` is held, or `None` when it is not. A client engagement is held; a project that could
/// not be read is held too (the engagement kind is unknown, so it fails closed). There is one
/// check, so the runs and the routes cannot drift apart.
pub fn engagement_hold(project: Option<&Project>) -> Option<HoldReason> {
    match project {
        None => Some(HoldReason::EngagementUnknown),
        Some(p) if p.client_engagement => Some(HoldReason::ClientEngagement),
        Some(_) => None,
    }
}

/// THE decision: may a governed run on `project` push its branch on its own with `token`?
///
/// `project` is the run's project as read when the run reaches the push, `None` when it could
/// not be read. A client engagement or an unreadable project never pushes (fail closed); a
/// non-client project pushes exactly when a token is set.
pub fn governed_run_push<'a>(
    project: Option<&Project>,
    token: Option<&'a str>,
) -> GovernedPush<'a> {
    if let Some(reason) = engagement_hold(project) {
        return GovernedPush::WaitForOperator(reason);
    }
    match token {
        Some(t) => GovernedPush::Push(t),
        None => GovernedPush::NoToken,
    }
}

/// What came of a governed run's push step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushOutcome {
    /// The branch was pushed.
    Pushed,
    /// The push was tried and failed; the commit is still local.
    PushFailed(String),
    /// No token: the commit stays local.
    NoToken,
    /// The commit stays local and the push waits for the operator.
    WaitingForOperator(HoldReason),
}

/// Ask [`governed_run_push`], and call `push` with the token only when it says
/// [`GovernedPush::Push`]. `push` is `workspace::push_branch` in a run and a recording fake in
/// tests; it is never called otherwise.
pub async fn push_unless_held<F, Fut>(
    project: Option<&Project>,
    token: Option<&str>,
    push: F,
) -> PushOutcome
where
    F: FnOnce(String) -> Fut,
    Fut: Future<Output = anyhow::Result<()>>,
{
    match governed_run_push(project, token) {
        GovernedPush::Push(t) => match push(t.to_string()).await {
            Ok(()) => PushOutcome::Pushed,
            Err(e) => PushOutcome::PushFailed(e.to_string()),
        },
        GovernedPush::NoToken => PushOutcome::NoToken,
        GovernedPush::WaitForOperator(reason) => PushOutcome::WaitingForOperator(reason),
    }
}

/// A recording stand-in for `workspace::push_branch`, for the governed-run push tests. It never
/// touches git or the network; it only records each token it was called with.
#[cfg(test)]
pub(crate) mod fake {
    use std::sync::{Arc, Mutex};

    /// Records every push a test's governed run asked for.
    #[derive(Clone, Default)]
    pub(crate) struct RecordingPusher {
        calls: Arc<Mutex<Vec<String>>>,
        fail_with: Option<String>,
    }

    impl RecordingPusher {
        /// A pusher whose every push fails with `msg`.
        pub(crate) fn failing(msg: &str) -> Self {
            Self {
                fail_with: Some(msg.to_string()),
                ..Self::default()
            }
        }

        /// The tokens each push was called with, in order.
        pub(crate) fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }

        /// The push closure a governed run's push step takes.
        pub(crate) fn push(
            &self,
        ) -> impl FnOnce(String) -> std::future::Ready<anyhow::Result<()>> + '_ {
            move |token| {
                self.calls.lock().unwrap().push(token);
                std::future::ready(match &self.fail_with {
                    Some(msg) => Err(anyhow::anyhow!(msg.clone())),
                    None => Ok(()),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::RecordingPusher;
    use super::*;

    fn project(client_engagement: bool) -> Project {
        serde_json::from_value(serde_json::json!({
            "id": "proj-1",
            "name": "Acme",
            "backend": "api",
            "client_engagement": client_engagement,
        }))
        .unwrap()
    }

    #[test]
    fn a_client_engagement_never_pushes_whatever_the_token() {
        let client = project(true);
        assert_eq!(
            governed_run_push(Some(&client), Some("tok")),
            GovernedPush::WaitForOperator(HoldReason::ClientEngagement)
        );
        assert_eq!(
            governed_run_push(Some(&client), None),
            GovernedPush::WaitForOperator(HoldReason::ClientEngagement)
        );
    }

    /// #415: both runs read their project through `run_project`, against the real store. It
    /// finds the run's own project (not the active one), and reads a removed project or a run
    /// with no project id as `None`, which holds the push.
    #[test]
    fn the_run_project_is_read_from_the_store_by_the_runs_id() {
        let projects = ProjectStore::new();
        let client = projects.create("Acme", Vec::new()).unwrap();
        let own = projects.create("Acme tools", Vec::new()).unwrap();
        projects
            .set_client_engagement(&own.id, false, false)
            .unwrap();
        assert_eq!(
            projects.active().unwrap().id,
            own.id,
            "the second project is active"
        );

        let read = run_project(&projects, Some(&client.id)).expect("the client project is found");
        assert_eq!(read.id, client.id);
        assert!(read.client_engagement);
        assert_eq!(
            governed_run_push(Some(&read), Some("tok")),
            GovernedPush::WaitForOperator(HoldReason::ClientEngagement)
        );

        let read = run_project(&projects, Some(&own.id)).expect("the own project is found");
        assert_eq!(read.id, own.id);
        assert!(!read.client_engagement);
        assert_eq!(
            governed_run_push(Some(&read), Some("tok")),
            GovernedPush::Push("tok")
        );

        let missing = run_project(&projects, Some("proj-gone"));
        assert!(
            missing.is_none(),
            "an id missing from the store reads as unknown"
        );
        assert_eq!(
            governed_run_push(missing.as_ref(), Some("tok")),
            GovernedPush::WaitForOperator(HoldReason::EngagementUnknown)
        );

        let none = run_project(&projects, None);
        assert!(none.is_none(), "a run with no project id reads as unknown");
        assert_eq!(
            governed_run_push(none.as_ref(), Some("tok")),
            GovernedPush::WaitForOperator(HoldReason::EngagementUnknown)
        );
    }

    #[test]
    fn an_unreadable_project_fails_closed() {
        assert_eq!(
            governed_run_push(None, Some("tok")),
            GovernedPush::WaitForOperator(HoldReason::EngagementUnknown)
        );
        assert_eq!(
            governed_run_push(None, None),
            GovernedPush::WaitForOperator(HoldReason::EngagementUnknown)
        );
    }

    #[test]
    fn a_non_client_project_pushes_exactly_when_a_token_is_set() {
        let own = project(false);
        assert_eq!(
            governed_run_push(Some(&own), Some("tok")),
            GovernedPush::Push("tok")
        );
        assert_eq!(governed_run_push(Some(&own), None), GovernedPush::NoToken);
    }

    #[tokio::test]
    async fn the_push_is_called_only_when_the_decision_is_push() {
        let pusher = RecordingPusher::default();
        let client = project(true);
        let out = push_unless_held(Some(&client), Some("tok"), pusher.push()).await;
        assert_eq!(
            out,
            PushOutcome::WaitingForOperator(HoldReason::ClientEngagement)
        );
        let out = push_unless_held(None, Some("tok"), pusher.push()).await;
        assert_eq!(
            out,
            PushOutcome::WaitingForOperator(HoldReason::EngagementUnknown)
        );
        let own = project(false);
        let out = push_unless_held(Some(&own), None, pusher.push()).await;
        assert_eq!(out, PushOutcome::NoToken);
        assert!(pusher.calls().is_empty(), "no push may happen above");

        let out = push_unless_held(Some(&own), Some("tok"), pusher.push()).await;
        assert_eq!(out, PushOutcome::Pushed);
        assert_eq!(pusher.calls(), vec!["tok".to_string()]);
    }

    #[tokio::test]
    async fn a_failed_push_reports_its_error() {
        let pusher = RecordingPusher::failing("remote said no");
        let own = project(false);
        let out = push_unless_held(Some(&own), Some("tok"), pusher.push()).await;
        assert_eq!(out, PushOutcome::PushFailed("remote said no".to_string()));
        assert_eq!(pusher.calls(), vec!["tok".to_string()]);
    }

    /// Every `.rs` file under `dir`, with its path relative to `root` (forward slashes).
    fn rust_files(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                rust_files(root, &path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((rel, std::fs::read_to_string(&path).unwrap()));
            }
        }
    }

    /// #415 pins `workspace::push_branch`'s doc comment to what the code does: it names every
    /// file that calls it, says the governed runs never push on a client engagement, and points
    /// at #408. The two governed runs call it in exactly one place each, inside the closure they
    /// hand to their guarded push step.
    #[test]
    fn the_push_branch_doc_comment_states_what_the_code_does() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let workspace = std::fs::read_to_string(src.join("workspace.rs")).unwrap();
        let sig = "pub async fn push_branch(";
        let at = workspace.find(sig).expect("push_branch exists");
        let doc: Vec<&str> = workspace[..at]
            .lines()
            .rev()
            .take_while(|l| l.trim_start().starts_with("///"))
            .collect();
        let doc = doc
            .into_iter()
            .rev()
            .map(|l| l.trim_start().trim_start_matches("///").trim())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            !doc.contains("never calls this on its own"),
            "the old, false claim is back: {doc}"
        );
        for claim in [
            "`governed_push::governed_run_push`",
            "never on a client engagement or when the project cannot be read",
            "whatever tokens are set",
            "on a non-client project only when a GitHub token is set",
            "#408",
        ] {
            assert!(doc.contains(claim), "the doc must say {claim:?}: {doc}");
        }

        let mut files = Vec::new();
        rust_files(&src, &src, &mut files);
        let callers: Vec<&(String, String)> = files
            .iter()
            .filter(|(rel, text)| {
                rel != "workspace.rs" && rel != "governed_push.rs" && text.contains("push_branch(")
            })
            .collect();
        assert!(!callers.is_empty());
        for (rel, _) in &callers {
            assert!(
                doc.contains(&format!("`{rel}`")),
                "`{rel}` calls push_branch but the doc comment does not name it: {doc}"
            );
        }

        for (rel, step) in [
            ("dev_implement_run.rs", "publish_implementation("),
            ("pr_resolve_run.rs", "publish_resolution("),
        ] {
            let (_, text) = files.iter().find(|(r, _)| r == rel).expect(rel);
            assert_eq!(
                text.matches("push_branch(").count(),
                1,
                "{rel} must call push_branch in exactly one place"
            );
            let call = text.find("push_branch(").unwrap();
            let step_call = text[..call]
                .rfind(step)
                .unwrap_or_else(|| panic!("{rel}: push_branch is not inside {step}"));
            assert!(
                text[step_call..call].lines().count() <= 15,
                "{rel}: push_branch must be the push closure handed to {step}"
            );
        }
    }

    #[test]
    fn each_hold_reason_says_the_push_waits_for_the_operator() {
        for reason in [HoldReason::ClientEngagement, HoldReason::EngagementUnknown] {
            let text = reason.explain("camerata/story-1");
            assert!(text.contains("`camerata/story-1`"), "{text}");
            assert!(text.contains("waits for the operator"), "{text}");
        }
        assert!(HoldReason::ClientEngagement
            .explain("b")
            .contains("client engagement"));
        assert!(HoldReason::EngagementUnknown
            .explain("b")
            .contains("could not be read"));
    }
}
