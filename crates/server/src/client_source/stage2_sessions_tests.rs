//! #831: every Claude Code session an inspection creates on the command line backend is on the
//! saved inspection, and source deletion removes its file, stage 2 included.
//!
//! Stage 2 (the rule fit judge, the group reviewer and the possible-duplicate check) reads the
//! final row set and runs after stage 1. Its prompts carry the client's file paths, the finding
//! headlines and details the finder wrote about the client's code and, for the duplicate check,
//! code excerpts, so Claude Code's session file of each of those calls holds client data. Source
//! deletion removes exactly the session files whose ids the inspection recorded
//! (`purge::plan`), so a stage 2 id that never reaches the report is a client file that survives
//! "delete".
//!
//! Both scan entry points are driven end to end over a stand-in `claude` (no network, no spend):
//! the app's scan job ([`crate::start_audit_job`]) and the synchronous audit route
//! (`POST /api/onboard/audit`). The stand-in persists every call's session the way Claude Code
//! does, under `<projects>/<cwd with "/" and "." as "-">/<session id>.jsonl`, inside the
//! fixture's sandboxed projects folder: no real session folder is read or written.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use camerata_test_env::EnvGuard;
use tempfile::TempDir;

use super::delete::{delete_source, DeleteOutcome, DeleteRequest};
use super::records::PurgedKind;
use super::test_support::{fixture, Fx, REPO};
use crate::test_git::{commit_all, write_file};
use crate::{start_audit_job, AuditJobOptions};

/// The rule the stand-in's audit answer flags (`cockpit_resume_tests::FAKE_CLAUDE`).
const RULE: &str = "unchecked-input";
/// A line of the group reviewer's prompt (`group_review::chunk_prompt`): a session holding it is
/// a stage 2 call.
const GROUP_REVIEWER: &str = "Rule group node:";
/// The made-up client file the stand-in flags.
const CLIENT_FILE: &str = "src/leak.ts";

pub(super) struct Rig {
    pub(super) fx: Fx,
    /// The sandboxed Claude Code projects folder the stand-in writes its session files into.
    pub(super) projects_dir: PathBuf,
    _tools: TempDir,
    _guards: Vec<EnvGuard>,
}

/// Put a stand-in `claude` in `dir`: the cockpit's stand-in answers every stage (audit,
/// calibration, fix, group reviewer), and a wrapper around it persists each call's session file
/// (its arguments, its system prompt and its prompt) the way Claude Code does, named by the id
/// the call was given with `--session-id`.
fn install_session_writing_claude(dir: &Path, projects_dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let answers = dir.join("claude-answers");
    std::fs::write(&answers, crate::cockpit_resume_tests::FAKE_CLAUDE).unwrap();
    std::fs::set_permissions(&answers, std::fs::Permissions::from_mode(0o755)).unwrap();
    let projects = projects_dir.display();
    let script = format!(
        "#!/bin/sh\n\
         D=\"$(dirname \"$0\")\"\n\
         [ \"$*\" = --version ] && exec \"$D/claude-answers\" --version\n\
         P=\"$(cat)\"\n\
         ID=\"\"; SYS=\"\"; PREV=\"\"\n\
         for A in \"$@\"; do\n\
         \x20 [ \"$PREV\" = --session-id ] && ID=\"$A\"\n\
         \x20 [ \"$PREV\" = --system-prompt-file ] && SYS=\"$A\"\n\
         \x20 PREV=\"$A\"\n\
         done\n\
         if [ -n \"$ID\" ]; then\n\
         \x20 S=\"{projects}/$(pwd | tr '/.' '--')\"\n\
         \x20 mkdir -p \"$S\"\n\
         \x20 {{ printf '%s\\n' \"$@\"; [ -n \"$SYS\" ] && cat \"$SYS\"; printf '%s\\n' \"$P\"; }} > \"$S/$ID.jsonl\"\n\
         fi\n\
         printf '%s\\n' \"$P\" | \"$D/claude-answers\" \"$@\"\n"
    );
    let bin = dir.join("claude");
    std::fs::write(&bin, script).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A project of one repo with a made-up client file, on the command line backend with the
/// engine's finder, and the stand-in first on PATH.
pub(super) fn rig() -> Rig {
    let fx = fixture();
    let projects_dir = fx
        .roots()
        .claude_projects_dir
        .expect("the sandboxed roots name a Claude Code projects folder");
    assert!(
        projects_dir.starts_with(&fx.root),
        "the projects folder is inside the test's sandbox: {}",
        projects_dir.display()
    );
    let tools = TempDir::new().unwrap();
    install_session_writing_claude(tools.path(), &projects_dir);
    let path = format!(
        "{}:{}",
        tools.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let guards = vec![
        EnvGuard::set("PATH", path),
        EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1"),
        EnvGuard::set(crate::scan_tools::DISABLE_SEMGREP_ENV_VAR, "1"),
        EnvGuard::set("CAMERATA_STATE_DIR", fx.root.join("cli-state")),
        EnvGuard::set(
            crate::efficiency::EFFICIENCY_ENV,
            "terse_output=off,warm_schedule=off",
        ),
        // The stand-in's failure switches stay off: every stage answers.
        EnvGuard::remove("FAKE_GROUP_REVIEW_DOWN"),
        EnvGuard::remove("FAKE_503_STAGE_FILE"),
        EnvGuard::remove("FAKE_DROP_STAGE_FILE"),
        EnvGuard::remove("FAKE_CALIBRATION_DOWN"),
        EnvGuard::remove("FAKE_CALIBRATION_HANG"),
        // Anything that would leave the machine goes to a closed local port instead.
        EnvGuard::set("HTTPS_PROXY", "http://127.0.0.1:9"),
        EnvGuard::set("ALL_PROXY", "http://127.0.0.1:9"),
    ];
    write_file(
        &fx.checkout,
        CLIENT_FILE,
        "export function leakyTotal(order: Order): number {\n  return order.subtotal + order.shippingCents;\n}\n",
    );
    commit_all(&fx.checkout, "typescript sources");
    // Pushed, so the delete guard's "work GitHub does not have" refusal stands aside.
    fx.mark_head_pushed();
    fx.state
        .projects
        .update(&fx.project_id, |p| {
            p.review.finder = camerata_api_types::project::ProjectFinder::Engine;
        })
        .unwrap();
    fx.state.projects.set_active(&fx.project_id);
    Rig {
        fx,
        projects_dir,
        _tools: tools,
        _guards: guards,
    }
}

/// The inspection both entry points run: the fixture's repository, the stand-in's rule, the AI
/// review on.
pub(super) fn scan_request() -> crate::AuditReq {
    serde_json::from_value(serde_json::json!({
        "repos": [REPO],
        "rules": [{
            "id": RULE,
            "directive": "Every input must be checked before it is used.",
        }],
        "mode": "parallel",
        "incremental": false,
        "run_ai_review": true,
        "run_deterministic": false,
    }))
    .unwrap()
}

/// Inspect through the job the scan button starts, and wait for it to finish.
pub(super) async fn inspect_with_job(fx: &Fx) {
    let job = start_audit_job(
        &fx.state,
        scan_request(),
        AuditJobOptions {
            project_id: Some(fx.project_id.clone()),
            ..AuditJobOptions::default()
        },
    )
    .await;
    let job = crate::cockpit_resume_tests::finished(&fx.state, &job).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
}

/// Inspect through the synchronous audit route.
pub(super) async fn inspect_synchronously(fx: &Fx) {
    let axum::Json(report) = crate::onboard_audit(
        axum::extract::State(fx.state.clone()),
        axum::Json(scan_request()),
    )
    .await;
    assert!(
        report.ai_error.is_none(),
        "the synchronous inspection finished: {:?}",
        report.ai_error
    );
}

/// Every session file under `projects_dir`: session id to the file's path and text.
pub(super) fn session_files(projects_dir: &Path) -> BTreeMap<String, (PathBuf, String)> {
    let mut out = BTreeMap::new();
    let Ok(folders) = std::fs::read_dir(projects_dir) else {
        return out;
    };
    for folder in folders.filter_map(Result::ok) {
        let Ok(files) = std::fs::read_dir(folder.path()) else {
            continue;
        };
        for file in files.filter_map(Result::ok) {
            let path = file.path();
            if let Some(id) = path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(".jsonl"))
            {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                out.insert(id.to_string(), (path.clone(), text));
            }
        }
    }
    out
}

/// After an inspection: stage 2 ran on the command line backend, its prompts carry the client's
/// data, every session the inspection created is on the saved inspection and deleting the
/// source leaves no session file behind.
async fn assert_every_session_recorded_and_deleted(rig: &Rig) {
    let fx = &rig.fx;
    let written = session_files(&rig.projects_dir);
    let stage2: Vec<&String> = written
        .iter()
        .filter(|(_, (_, text))| text.contains(GROUP_REVIEWER))
        .map(|(id, _)| id)
        .collect();
    assert!(
        !stage2.is_empty(),
        "stage 2 (the group reviewer) ran on the command line backend; sessions: {:?}",
        written.keys().collect::<Vec<_>>()
    );
    for id in &stage2 {
        let text = &written[*id].1;
        assert!(
            text.contains(&format!("{CLIENT_FILE}:"))
                && text.contains(&format!("Input is not checked in {CLIENT_FILE}")),
            "a stage 2 prompt carries the client's file path and line and the finding written \
             about its code: session {id}"
        );
    }

    let entry = fx
        .state
        .inspections
        .latest(&fx.project_id)
        .expect("the inspection was saved");
    let recorded: Vec<&str> = entry
        .model_sessions
        .iter()
        .map(|s| s.session_id.as_str())
        .collect();
    let missing_from_report: Vec<String> = written
        .keys()
        .filter(|id| !recorded.contains(&id.as_str()))
        .map(|id| {
            let stage = if stage2.contains(&id) {
                "stage 2"
            } else {
                "stage 1"
            };
            format!("{id} ({stage})")
        })
        .collect();

    let outcome = delete_source(
        &fx.state,
        &fx.project_id,
        REPO,
        &DeleteRequest {
            confirm: REPO.to_string(),
            include_uncommitted: false,
        },
    )
    .await
    .unwrap_or_else(|r| panic!("the deletion ran: {r:?}"));
    let DeleteOutcome::Done { record, .. } = outcome else {
        panic!("the source was not deleted before");
    };
    assert!(
        record
            .items
            .iter()
            .filter(|i| i.kind == PurgedKind::ModelSessionFile)
            .all(|i| i.outcome.is_clear()),
        "every recorded session file was removed: {:?}",
        record.items
    );
    let left_after_delete: Vec<String> = session_files(&rig.projects_dir)
        .into_iter()
        .map(|(id, (path, _))| {
            let stage = if stage2.contains(&&id) {
                "stage 2"
            } else {
                "stage 1"
            };
            format!("{} ({stage})", path.display())
        })
        .collect();

    assert!(
        missing_from_report.is_empty() && left_after_delete.is_empty(),
        "every session the inspection created is on the saved inspection and is removed with \
         the source.\n  not on the saved inspection: {missing_from_report:?}\n  left after \
         delete: {left_after_delete:?}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn job_path_records_and_deletes_stage_two_sessions() {
    if !camerata_test_env::python3_on_path_for("job_path_records_and_deletes_stage_two_sessions") {
        return;
    }
    let rig = rig();
    inspect_with_job(&rig.fx).await;
    assert_every_session_recorded_and_deleted(&rig).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn synchronous_route_records_and_deletes_stage_two_sessions() {
    if !camerata_test_env::python3_on_path_for(
        "synchronous_route_records_and_deletes_stage_two_sessions",
    ) {
        return;
    }
    let rig = rig();
    inspect_synchronously(&rig.fx).await;
    assert_every_session_recorded_and_deleted(&rig).await;
}
