//! Add a repository by its GitHub address (#1186): what the screen makes of the server's answers.
//!
//! The server (`POST /api/git/clone`, `GET /api/git/clone/:id`) answers in JSON; this module turns
//! each answer into the one thing the screen does next. No dioxus here, so every branch is a unit
//! test. The screen never shows a word the server did not choose: refusals arrive as sentences.

use serde_json::Value;

/// What starting a clone answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Started {
    /// The clone runs; poll for `id`.
    Running { id: String },
    /// No workspace folder is set. `suggested` is the folder to offer (nothing is made yet).
    NeedsFolder {
        suggested: Option<String>,
        message: String,
    },
    /// Refused, in the server's sentence.
    Refused { message: String },
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|s| !s.is_empty())
}

/// The sentence shown when the server's answer cannot be read at all.
pub const UNREADABLE: &str =
    "The local server's answer could not be read, so the clone may not have started.";

/// Read the answer to `POST /api/git/clone`.
pub fn read_started(answer: Option<&Value>) -> Started {
    let Some(v) = answer else {
        return Started::Refused {
            message: UNREADABLE.to_string(),
        };
    };
    if v.get("ok").and_then(Value::as_bool) == Some(true) {
        return match text(v, "id") {
            Some(id) => Started::Running { id },
            None => Started::Refused {
                message: UNREADABLE.to_string(),
            },
        };
    }
    let message = text(v, "error").unwrap_or_else(|| UNREADABLE.to_string());
    if text(v, "code").as_deref() == Some("needs_folder") {
        return Started::NeedsFolder {
            suggested: text(v, "suggested_folder"),
            message,
        };
    }
    Started::Refused { message }
}

/// What reading a running clone answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reading {
    /// Still running: the line to show.
    Running { line: String },
    /// Finished: `repo` is `owner/repository`, `path` the folder it is in.
    Done { repo: String, path: String },
    /// Ended without a clone, in the server's sentence.
    /// `code` is the server's short name for the failure (`no_token`, `network`...), when it gave one.
    Failed {
        message: String,
        code: Option<String>,
    },
}

/// "Downloading the repository (120 of 300)", or the stage alone when git gave no total.
pub fn progress_line(label: &str, done: u64, total: Option<u64>) -> String {
    match total {
        Some(total) if total > 0 => format!("{label} ({done} of {total})"),
        _ => format!("{label}\u{2026}"),
    }
}

/// Read the answer to `GET /api/git/clone/:id`. `None` (no answer, or one that is not JSON) is a
/// failure the operator can act on, never a silent stop.
pub fn read_progress(answer: Option<&Value>) -> Reading {
    let Some(v) = answer else {
        return Reading::Failed {
            message: UNREADABLE.to_string(),
            code: None,
        };
    };
    match v.get("state").and_then(Value::as_str) {
        Some("running") => Reading::Running {
            line: progress_line(
                &text(v, "label").unwrap_or_else(|| "Cloning".to_string()),
                v.get("done").and_then(Value::as_u64).unwrap_or(0),
                v.get("total").and_then(Value::as_u64),
            ),
        },
        Some("done") => match (text(v, "repo"), text(v, "path")) {
            (Some(repo), Some(path)) => Reading::Done { repo, path },
            _ => Reading::Failed {
                message: UNREADABLE.to_string(),
                code: None,
            },
        },
        Some("failed") => Reading::Failed {
            message: text(v, "error").unwrap_or_else(|| UNREADABLE.to_string()),
            code: text(v, "code"),
        },
        // `unknown_clone` and anything else: the clone is not listed any more.
        _ => Reading::Failed {
            message: text(v, "error").unwrap_or_else(|| UNREADABLE.to_string()),
            code: None,
        },
    }
}

/// True when a failure is fixed on the GitHub Token row in Settings: no token is saved (`no_token`)
/// or GitHub did not accept the saved one (`token_rejected`). The screen then offers a button that
/// opens that row.
pub fn fixed_in_settings(code: Option<&str>) -> bool {
    matches!(code, Some("no_token" | "token_rejected"))
}

/// The toast after a clone is added.
pub fn added_toast(repo: &str, path: &str) -> String {
    format!("Cloned {repo} into {path}.")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_started_clone_is_polled_by_its_id() {
        let started = read_started(Some(
            &json!({ "ok": true, "id": "clone-3", "repo": "acme/portal" }),
        ));
        assert_eq!(
            started,
            Started::Running {
                id: "clone-3".into()
            }
        );
    }

    #[test]
    fn no_workspace_folder_offers_the_suggestion_and_makes_nothing() {
        let started = read_started(Some(&json!({
            "ok": false, "code": "needs_folder", "error": "No workspace folder is set yet.",
            "suggested_folder": "/home/pat/Camerata/repos",
        })));
        assert_eq!(
            started,
            Started::NeedsFolder {
                suggested: Some("/home/pat/Camerata/repos".into()),
                message: "No workspace folder is set yet.".into(),
            }
        );
        let none = read_started(Some(&json!({
            "ok": false, "code": "needs_folder", "error": "No workspace folder is set yet.",
            "suggested_folder": null,
        })));
        assert!(
            matches!(
                none,
                Started::NeedsFolder {
                    suggested: None,
                    ..
                }
            ),
            "{none:?}"
        );
    }

    #[test]
    fn every_other_refusal_is_the_servers_sentence() {
        for code in [
            "bad_address",
            "already_onboarded",
            "bad_folder",
            "already_running",
        ] {
            let started = read_started(Some(
                &json!({ "ok": false, "code": code, "error": "A sentence." }),
            ));
            assert_eq!(
                started,
                Started::Refused {
                    message: "A sentence.".into()
                },
                "{code}"
            );
        }
    }

    #[test]
    fn an_answer_that_cannot_be_read_says_so_instead_of_going_quiet() {
        for answer in [
            None,
            Some(json!({})),
            Some(json!({ "ok": true })),
            Some(json!("x")),
        ] {
            let started = read_started(answer.as_ref());
            assert_eq!(
                started,
                Started::Refused {
                    message: UNREADABLE.into()
                },
                "{answer:?}"
            );
        }
        assert_eq!(
            read_progress(None),
            Reading::Failed {
                message: UNREADABLE.into(),
                code: None
            }
        );
    }

    #[test]
    fn progress_reads_as_the_stage_and_how_far_when_git_says() {
        assert_eq!(
            progress_line("Downloading the repository", 120, Some(300)),
            "Downloading the repository (120 of 300)"
        );
        assert_eq!(
            progress_line("Contacting GitHub", 0, None),
            "Contacting GitHub\u{2026}"
        );
        assert_eq!(progress_line("Unpacking", 5, Some(0)), "Unpacking\u{2026}");
        let running = read_progress(Some(&json!({
            "state": "running", "label": "Writing the files", "done": 4, "total": 9,
        })));
        assert_eq!(
            running,
            Reading::Running {
                line: "Writing the files (4 of 9)".into()
            }
        );
    }

    #[test]
    fn a_finished_clone_names_the_repository_and_its_folder() {
        let done = read_progress(Some(&json!({
            "state": "done", "repo": "acme/portal", "path": "/work/acme/portal", "branch": "main",
        })));
        assert_eq!(
            done,
            Reading::Done {
                repo: "acme/portal".into(),
                path: "/work/acme/portal".into()
            }
        );
        assert_eq!(
            added_toast("acme/portal", "/work/acme/portal"),
            "Cloned acme/portal into /work/acme/portal."
        );
        // A done answer without its folder is not trusted.
        assert!(matches!(
            read_progress(Some(&json!({ "state": "done", "repo": "acme/portal" }))),
            Reading::Failed { .. }
        ));
    }

    #[test]
    fn a_failed_or_vanished_clone_is_the_servers_sentence() {
        let failed = read_progress(Some(
            &json!({ "state": "failed", "code": "network", "error": "The connection to GitHub failed." }),
        ));
        assert_eq!(
            failed,
            Reading::Failed {
                message: "The connection to GitHub failed.".into(),
                code: Some("network".into())
            }
        );
        let gone = read_progress(Some(
            &json!({ "ok": false, "code": "unknown_clone", "error": "That clone is not running any more." }),
        ));
        assert_eq!(
            gone,
            Reading::Failed {
                message: "That clone is not running any more.".into(),
                code: None
            }
        );
    }

    #[test]
    fn only_a_missing_or_refused_token_is_fixed_on_the_settings_row() {
        let failed = read_progress(Some(
            &json!({ "state": "failed", "code": "no_token", "error": "no GitHub token is saved." }),
        ));
        let Reading::Failed { code, .. } = failed else {
            panic!("a failed clone reads as failed");
        };
        assert!(fixed_in_settings(code.as_deref()));
        assert!(fixed_in_settings(Some("token_rejected")));
        for other in [
            "network",
            "not_found",
            "already_exists",
            "empty",
            "local",
            "stopped",
        ] {
            assert!(!fixed_in_settings(Some(other)), "{other}");
        }
        assert!(!fixed_in_settings(None));
    }
}
