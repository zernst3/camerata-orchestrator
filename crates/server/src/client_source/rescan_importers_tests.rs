//! #791: "Rescan changes" with **Also read files that import a changed file**. Off (the default
//! and every caller that does not say otherwise), the rescan reads the changed files only, as
//! before. Ticked, a file that did not change and imports a changed file is read too, the result
//! names it with its reason, the report's cover says so, and past the Importer files limit the
//! rescan refuses before anything starts.
//!
//! The model is the fake `claude` of the rescan tests: it logs every prompt, so the tests assert
//! exactly which file bodies reached it.

use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_test_env::EnvGuard;
use http_body_util::BodyExt;
use tempfile::TempDir;
use tower::ServiceExt;

use super::rescan::{rescan_changes, rescan_changes_with, RescanOutcome, RescanRequest};
use super::test_support::{fixture, install_fake_claude, Fx, REPO};
use crate::test_git::{commit_all, write_file};
use crate::{start_audit_job, AuditJobOptions};

const RULE: &str = "ARCH-CURRENCY-CONSISTENCY-1";
const MONEY_OLD: &str = "UNIQUE-MONEY-BODY-OLD-5120";
const MONEY_NEW: &str = "UNIQUE-MONEY-BODY-NEW-6234";
/// In the file that imports the changed one.
const CART_MARKER: &str = "UNIQUE-CART-IMPORTER-BODY-7345";
/// In a file that neither changed nor imports a changed file.
const OTHER_MARKER: &str = "UNIQUE-OTHER-BODY-8456";
const CART_FINDING_CODE: &str = "const due = total(order) + order.shippingCents;";

fn money_ts(marker: &str) -> String {
    format!(
        "export function total(order: Order): number {{\n  const tag = \"{marker}\";\n  return order.subtotal;\n}}\n"
    )
}

fn cart_ts() -> String {
    format!(
        "import {{ total }} from './money';\n\nexport function due(order: Order): number {{\n  {CART_FINDING_CODE}\n  return due;\n}}\n// {CART_MARKER}\n"
    )
}

fn other_ts() -> String {
    format!("export const other = 1;\n// {OTHER_MARKER}\n")
}

struct Rig {
    fx: Fx,
    tools: TempDir,
    _guards: Vec<EnvGuard>,
}

impl Rig {
    fn prompts(&self) -> String {
        std::fs::read_to_string(self.tools.path().join("prompts.log")).unwrap_or_default()
    }
}

/// A project of one repository whose `src/cart.ts` imports `src/money.ts`, with `src/other.ts`
/// beside them, the rule selected and the fake model on PATH. The model "finds" a problem in the
/// cart file whenever its body is in the prompt.
fn rig() -> Rig {
    let tools = TempDir::new().unwrap();
    let finding = serde_json::json!({
        "findings": [{
            "path": "src/cart.ts", "line": 4, "severity": "high", "rule": RULE,
            "title": "currency mixed with a shipping amount", "code": CART_FINDING_CODE,
            "detail": "the shipping amount is in another currency",
        }],
        "proposed_rules": [], "needs_files": []
    });
    let fix = serde_json::json!({
        "fixes": [{ "index": 0, "fix": "Convert the shipping amount into the order's currency before adding it." }]
    });
    install_fake_claude(tools.path(), CART_MARKER, &finding, &fix);
    let path = format!(
        "{}:{}",
        tools.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let guards = vec![
        EnvGuard::set("PATH", path),
        EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1"),
        EnvGuard::set(crate::scan_tools::DISABLE_SEMGREP_ENV_VAR, "1"),
    ];
    let fx = fixture();
    write_file(&fx.checkout, "package.json", "{\"private\":true}\n");
    write_file(&fx.checkout, "src/money.ts", &money_ts(MONEY_OLD));
    write_file(&fx.checkout, "src/cart.ts", &cart_ts());
    write_file(&fx.checkout, "src/other.ts", &other_ts());
    commit_all(&fx.checkout, "typescript sources");
    fx.state
        .projects
        .update(&fx.project_id, |p| {
            p.review.finder = camerata_api_types::project::ProjectFinder::Engine;
            p.ruleset.selections.push(crate::project::RuleSelection {
                rule_id: RULE.to_string(),
                chosen_option: None,
                repos: Vec::new(),
                ..Default::default()
            });
        })
        .unwrap();
    Rig {
        fx,
        tools,
        _guards: guards,
    }
}

async fn wait_for_job(fx: &Fx, job_id: &str) -> String {
    for _ in 0..1_200 {
        if let Some(job) = fx.state.jobs.get(job_id) {
            if job.status != "running" {
                return job.status;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("job {job_id} did not finish");
}

/// The first, full inspection, then an edit of `src/money.ts` committed. The prompt log is
/// cleared so it holds only what the rescan sends.
async fn inspect_then_change_money(rig: &Rig) {
    let project = rig.fx.state.projects.get(&rig.fx.project_id).unwrap();
    let request = super::rescan::project_scan_request(&project, &[REPO.to_string()])
        .await
        .unwrap();
    let job = start_audit_job(
        &rig.fx.state,
        request,
        AuditJobOptions {
            project_id: Some(rig.fx.project_id.clone()),
            ..AuditJobOptions::default()
        },
    )
    .await;
    assert_eq!(wait_for_job(&rig.fx, &job).await, "done");
    assert!(
        rig.prompts().contains(CART_MARKER),
        "the full scan read all"
    );
    write_file(&rig.fx.checkout, "src/money.ts", &money_ts(MONEY_NEW));
    commit_all(&rig.fx.checkout, "edit the money file");
    let _ = std::fs::remove_file(rig.tools.path().join("prompts.log"));
}

const TICKED: RescanRequest = RescanRequest {
    read_importers: true,
};

#[tokio::test]
#[serial_test::serial(process_env)]
async fn off_the_rescan_reads_the_changed_files_only_as_before() {
    let rig = rig();
    inspect_then_change_money(&rig).await;

    let outcome = rescan_changes(&rig.fx.state, &rig.fx.project_id, REPO)
        .await
        .expect("the delta starts");
    let RescanOutcome::Started {
        job_id,
        notes,
        importers,
        ..
    } = outcome
    else {
        panic!("expected a job, got {outcome:?}");
    };
    assert_eq!(importers, None, "nothing about importers when not ticked");
    assert!(
        !notes.iter().any(|n| n.contains("import")),
        "no importer note: {notes:?}"
    );
    assert_eq!(wait_for_job(&rig.fx, &job_id).await, "done");

    let prompts = rig.prompts();
    assert!(prompts.contains(MONEY_NEW), "the changed file was read");
    assert!(!prompts.contains(CART_MARKER), "the importer was not read");
    assert!(!prompts.contains(OTHER_MARKER));

    let latest = rig.fx.state.inspections.latest(&rig.fx.project_id).unwrap();
    let carry = latest.report.ledger.incremental().expect("a delta carries");
    assert_eq!(carry.importers_read, 0);
    let cover = crate::report_export::incremental_cover_note(carry);
    assert!(!cover.contains("import"), "{cover}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn ticked_the_rescan_also_reads_the_importer_and_says_so() {
    let rig = rig();
    inspect_then_change_money(&rig).await;

    let outcome = rescan_changes_with(&rig.fx.state, &rig.fx.project_id, REPO, &TICKED)
        .await
        .expect("the delta starts");
    let RescanOutcome::Started {
        job_id,
        notes,
        changed_files,
        importers,
        ..
    } = outcome
    else {
        panic!("expected a job, got {outcome:?}");
    };
    assert_eq!(changed_files, 1, "the importer is not counted as changed");
    let importers = importers.expect("ticked: the importers are named");
    assert_eq!(importers.files, 1);
    assert_eq!(importers.lines, 6, "the cart file's counted lines");
    assert_eq!(importers.list.len(), 1);
    assert_eq!(importers.list[0].repo, REPO);
    assert_eq!(importers.list[0].importer.path, "src/cart.ts");
    assert_eq!(importers.list[0].importer.imports, ["src/money.ts"]);
    assert!(
        notes.contains(
            &"acme/app: also read 1 file that imports a changed file (6 lines), because Also \
              read files that import a changed file was ticked. The search follows imports inside one crate or package: Rust crate::, self:: and \
              super:: paths; TypeScript and JavaScript relative paths and tsconfig.json aliases, \
              extends included; Python imports that exactly one file matches. It follows an import \
              through another crate's or package's name when the name leads to one file the \
              inspection reads: a Rust crate that the importing crate's Cargo.toml lists with a \
              path, or an npm, pnpm or yarn workspace package. An import through a name that leads \
              outside the repository, to a built file or to more than one file is not followed, and \
              neither is a Python import more than one file could match. An import through a name \
              defined in a manifest the inspection does not read or cannot parse is not followed \
              either."
                .to_string()
        ),
        "{notes:?}"
    );
    assert_eq!(wait_for_job(&rig.fx, &job_id).await, "done");

    let prompts = rig.prompts();
    assert!(prompts.contains(MONEY_NEW), "the changed file was read");
    assert!(prompts.contains(CART_MARKER), "the importer was read");
    assert!(
        !prompts.contains(OTHER_MARKER),
        "a file that neither changed nor imports one is not read"
    );

    let latest = rig.fx.state.inspections.latest(&rig.fx.project_id).unwrap();
    // The importer's problem was found again, not carried as well.
    let cart: Vec<_> = latest
        .report
        .findings
        .iter()
        .filter(|f| f.path == "src/cart.ts" && f.rule_id.ends_with(RULE))
        .collect();
    assert_eq!(cart.len(), 1, "{cart:?}");
    let message = latest.report.message.clone().unwrap_or_default();
    assert!(
        message.contains("acme/app: also read 1 file that imports a changed file (6 lines)"),
        "the report's message says so: {message}"
    );
    let carry = latest.report.ledger.incremental().expect("a delta carries");
    assert_eq!(carry.importers_read, 1);
    assert_eq!(
        carry.changed, 2,
        "the changed file and its importer were read"
    );
    let cover = crate::report_export::incremental_cover_note(carry);
    assert!(
        cover.contains(
            "2 files inspected again in this run. 1 of them did not change and was read because it \
             imports a changed file."
        ),
        "{cover}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn ticked_past_the_importer_files_limit_the_rescan_refuses_and_starts_nothing() {
    let rig = rig();
    // A second importer of the changed file, and a limit of one.
    write_file(
        &rig.fx.checkout,
        "src/invoice.ts",
        "import { total } from './money';\nexport const invoice = total;\n",
    );
    commit_all(&rig.fx.checkout, "a second importer");
    rig.fx
        .state
        .projects
        .update(&rig.fx.project_id, |p| {
            p.limits
                .run
                .insert("importer_files".to_string(), serde_json::json!(1));
        })
        .unwrap();
    inspect_then_change_money(&rig).await;
    let inspections = rig.fx.state.inspections.list(&rig.fx.project_id).len();

    let refused = rescan_changes_with(&rig.fx.state, &rig.fx.project_id, REPO, &TICKED)
        .await
        .expect_err("two importers are over a limit of one");
    assert_eq!(refused.code, "importer_files_over_limit");
    assert_eq!(
        refused.message,
        "Not started: 2 files import a changed file, more than the Importer files limit of 1 \
         (Settings, This project, Limits). Raise the limit, or untick Also read files that \
         import a changed file."
    );
    assert!(!rig
        .fx
        .state
        .jobs
        .has_running_for_project(&rig.fx.project_id));
    assert_eq!(
        rig.fx.state.inspections.list(&rig.fx.project_id).len(),
        inspections,
        "nothing ran"
    );
    assert!(rig.prompts().is_empty(), "no model was asked");

    // The same limit does not touch a rescan that is not ticked.
    let RescanOutcome::Started { job_id, .. } =
        rescan_changes(&rig.fx.state, &rig.fx.project_id, REPO)
            .await
            .expect("unticked, the limit does not apply")
    else {
        panic!("expected a job");
    };
    assert_eq!(wait_for_job(&rig.fx, &job_id).await, "done");
}

async fn post(state: &crate::AppState, uri: &str, body: &str) -> (StatusCode, serde_json::Value) {
    let resp = crate::router(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

/// The route reads the setting from the request: a body it cannot read refuses by name and starts
/// nothing (never a silent "not ticked"), and a ticked request answers with the importers.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_route_reads_the_setting_and_refuses_a_body_it_cannot_read() {
    let rig = rig();
    inspect_then_change_money(&rig).await;
    let uri = format!(
        "/api/projects/{}/repos/acme%2Fapp/rescan-changes",
        rig.fx.project_id
    );
    for bad in [
        r#"{"read_importers": "yes"}"#,
        r#"{"read_importer": true}"#,
        "not json",
    ] {
        let (status, body) = post(&rig.fx.state, &uri, bad).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {body}");
        assert_eq!(body["code"], "bad_rescan_request", "{bad}: {body}");
        assert!(
            body["message"]
                .as_str()
                .unwrap()
                .starts_with("The rescan was not started: the request could not be read"),
            "{body}"
        );
        assert!(!rig
            .fx
            .state
            .jobs
            .has_running_for_project(&rig.fx.project_id));
    }

    let (status, body) = post(&rig.fx.state, &uri, r#"{"read_importers": true}"#).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["importers"]["files"], 1, "{body}");
    assert_eq!(body["importers"]["lines"], 6, "{body}");
    assert_eq!(
        body["importers"]["list"][0],
        serde_json::json!({
            "repo": REPO, "path": "src/cart.ts", "lines": 6,
            "reason": "imports a changed file", "imports": ["src/money.ts"],
        }),
        "{body}"
    );
    let job = body["job_id"].as_str().unwrap().to_string();
    assert_eq!(wait_for_job(&rig.fx, &job).await, "done");

    // An empty body, as older callers send, is a rescan that is not ticked.
    write_file(
        &rig.fx.checkout,
        "src/money.ts",
        &money_ts("ANOTHER-EDIT-9"),
    );
    commit_all(&rig.fx.checkout, "edit again");
    let (status, body) = post(&rig.fx.state, &uri, "").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["importers"].is_null(), "{body}");
    let job = body["job_id"].as_str().unwrap().to_string();
    assert_eq!(wait_for_job(&rig.fx, &job).await, "done");
}
