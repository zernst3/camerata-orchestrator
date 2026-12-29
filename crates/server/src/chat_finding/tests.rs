//! #454: the focused context of one finding, the wide code window and the scoped, redacted
//! repository read.

use camerata_api_types::audit::FindingKind;
use camerata_secrets::fixtures::planted;
use camerata_secrets::SecretShape;

use super::*;
use crate::onboard::{Finding, ScanReport};

fn plain_file(lines: usize) -> String {
    (1..=lines).map(|n| format!("let v{n} = {n};\n")).collect()
}

/// A Rust file with one function spanning lines `from..=to` (1-based) in `total` lines.
fn rust_file(total: usize, from: usize, to: usize) -> String {
    let mut out = String::new();
    for n in 1..=total {
        let line = if n == from {
            "fn long_handler() {".to_string()
        } else if n == to {
            "}".to_string()
        } else if n > from && n < to {
            format!("    let v{n} = {n};")
        } else {
            format!("const C{n}: u32 = {n};")
        };
        out.push_str(&line);
        out.push('\n');
    }
    out
}

#[test]
fn the_window_is_eighty_lines_either_side_when_no_function_is_larger() {
    let w = wide_window("notes.txt", &plain_file(1000), 500).unwrap();
    assert_eq!((w.start, w.end), (420, 580));
    assert!(!w.function);
    assert!(
        w.text.contains("> 500: let v500 = 500;"),
        "the cited line is marked"
    );
    // Clamped at the top of the file.
    let top = wide_window("notes.txt", &plain_file(1000), 10).unwrap();
    assert_eq!((top.start, top.end), (1, 90));
    // A line past the end: the file changed.
    assert!(wide_window("notes.txt", &plain_file(10), 11).is_none());
}

#[test]
fn the_window_is_the_enclosing_function_when_it_is_larger() {
    let source = rust_file(600, 100, 399);
    let w = wide_window("src/handler.rs", &source, 150).unwrap();
    assert!(w.function, "{w:?}");
    assert_eq!((w.start, w.end), (100, 399), "the whole function");
}

#[test]
fn the_window_is_capped_at_four_hundred_lines_around_the_cited_line() {
    let source = rust_file(1200, 10, 1100);
    let w = wide_window("src/handler.rs", &source, 900).unwrap();
    assert_eq!(w.end - w.start + 1, WINDOW_CAP);
    assert!(w.start <= 900 && 900 <= w.end, "{w:?}");
    assert_eq!(w.start, 700, "the cited line sits in the middle");
}

#[test]
fn a_read_is_scoped_to_the_projects_clone() {
    let repos = vec!["acme/app".to_string()];
    assert_eq!(read_refusal(&repos, "acme/app", "src/a.rs"), None);
    assert_eq!(
        read_refusal(&repos, "acme/other", "src/a.rs"),
        Some("not_in_project")
    );
    for outside in [
        "../secret.env",
        "src/../../etc/passwd",
        "/etc/passwd",
        "\\\\server\\share",
        "C:\\Users\\auditor\\key",
        "C:/Users/auditor/key",
        "src/../../etc:passwd",
        "./src/a.rs",
        "",
        "src/a\0.rs",
    ] {
        assert_eq!(
            read_refusal(&repos, "acme/app", outside),
            Some("outside_the_clone"),
            "{outside:?}"
        );
    }
    // A `:` inside a relative path is an ordinary file-name character.
    for inside in ["src/routes/[id:int].rs", "docs/a:b.md", "src/x.rs:"] {
        assert_eq!(read_refusal(&repos, "acme/app", inside), None, "{inside:?}");
    }
}

/// The text the window is built from has gone through the model-input checkpoint: a secret value
/// in the file is not in the window.
#[test]
fn the_code_window_is_redacted_before_it_reaches_the_model() {
    let p = planted(SecretShape::SupabaseSecretKey);
    let raw = format!("fn config() {{\n    let key = \"{}\";\n}}\n", p.value);
    let redacted =
        crate::onboard::redact::files_for_model_with(&[("src/config.rs".to_string(), raw)], true);
    let w = wide_window("src/config.rs", &redacted[0].1, 2).unwrap();
    assert!(
        !w.text.contains(&p.value),
        "the secret reached the window: {}",
        w.text
    );
    assert!(w.text.contains("> 2:"), "{}", w.text);
}

fn reviewed_with(rule_id: &str) -> (ReviewedReport, String) {
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = vec![Finding {
        repo: "acme/app".to_string(),
        path: "src/handler.rs".to_string(),
        line: 150,
        rule_id: rule_id.to_string(),
        severity: "high".to_string(),
        snippet: "db.query(input)".to_string(),
        detail: "The query is built from the caller's input.".to_string(),
        fix_specific: Some("Bind the input as a parameter.".to_string()),
        kind: Some(FindingKind::Defect),
        ..Finding::default()
    }];
    let sealed = report.seal();
    let key = sealed.findings[0].site_key.clone();
    let reviewed = crate::report_export::apply_overlay(&sealed, &[], &[], &[]);
    (reviewed, key)
}

#[tokio::test]
async fn the_focused_context_carries_the_rule_text_and_the_wide_code_window() {
    let (corpus, errs) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errs.is_empty(), "the shipped rule corpus reads: {errs:?}");
    let rule = corpus
        .iter()
        .find(|r| !r.options.is_empty() && !r.sources.is_empty() && r.decision_why.is_some())
        .expect("a rule with options, sources and a why");
    let (reviewed, key) = reviewed_with(rule.id.0.as_str());
    let source = rust_file(600, 100, 399);
    let window = wide_window("src/handler.rs", &source, 150).unwrap();
    let text = focused_context(&reviewed, &key, Some(rule), &[], Some(&window)).unwrap();
    assert!(
        text.contains(&format!("Rule {}: {}", rule.id.0, rule.title)),
        "{text}"
    );
    assert!(text.contains(rule.summary.trim()), "the directive: {text}");
    assert!(
        text.contains(&format!(
            "Kind (how it is enforced): {}",
            rule.enforcement.as_str()
        )),
        "the enforcement kind: {text}"
    );
    assert!(
        text.contains(rule.decision_why.as_deref().unwrap().trim()),
        "the why: {text}"
    );
    for o in &rule.options {
        assert!(text.contains(&o.label), "option {}: {text}", o.label);
    }
    for s in &rule.sources {
        assert!(text.contains(&s.url), "source {}: {text}", s.url);
    }
    assert!(
        text.contains("Evidence (the code the finding cites): db.query(input)"),
        "{text}"
    );
    assert!(
        text.contains("Suggested fix: Bind the input as a parameter."),
        "{text}"
    );
    assert!(text.contains("Why it is held:"), "{text}");
    assert!(
        text.contains("Earlier decisions on this rule: none."),
        "{text}"
    );
    assert!(
        text.contains("The code, lines 100 to 399 of src/handler.rs (the enclosing function)"),
        "{text}"
    );
    assert!(
        text.contains("> 150:"),
        "the cited line in the window: {text}"
    );
    // A key the report does not hold has no context.
    assert!(focused_context(&reviewed, "no-such-key", Some(rule), &[], None).is_none());
}

// ── The route itself: `GET /api/projects/:id/chat/finding` ─────────────────────────────────

mod route {
    use std::path::PathBuf;
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use camerata_api_types::audit::FindingKind;
    use camerata_secrets::fixtures::planted;
    use camerata_secrets::SecretShape;
    use camerata_worktracker::InMemoryStoryStore;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use crate::inspections::{InspectionEntry, InspectionKind};
    use crate::onboard::redact::RedactionOffOnThisThread;
    use crate::onboard::{AuditedRef, Finding, ScanReport};
    use crate::{router, AppState};

    const RULE: &str = "ACME-RULE-1";

    /// A project on `acme/app` whose clone is a folder on disk, and an inspection of it (and of
    /// `acme/other`, which the project's repository list does not name).
    struct Rig {
        dir: tempfile::TempDir,
        state: AppState,
        pid: String,
    }

    impl Rig {
        fn folder(&self, repo: &str) -> PathBuf {
            self.dir.path().join(repo.replace('/', "-"))
        }

        /// Write `text` at `rel` in `repo`'s folder.
        fn file(&self, repo: &str, rel: &str, text: &str) {
            let at = self.folder(repo).join(rel);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }

        /// The inspection: one row of [`RULE`] per `(repo, path, line)`. Returns their site keys.
        fn inspect(&self, rows: &[(&str, &str, usize)]) -> Vec<String> {
            let repos = vec!["acme/app".to_string(), "acme/other".to_string()];
            let mut report = ScanReport::gated(&repos);
            report.gated = false;
            report.findings = rows
                .iter()
                .map(|(repo, path, line)| Finding {
                    repo: repo.to_string(),
                    path: path.to_string(),
                    line: *line,
                    rule_id: RULE.to_string(),
                    severity: "high".to_string(),
                    snippet: format!("row at {path}:{line}"),
                    detail: "d".to_string(),
                    kind: Some(FindingKind::Defect),
                    ..Finding::default()
                })
                .collect();
            report.provenance.audited_refs = repos
                .iter()
                .map(|repo| AuditedRef {
                    repo: repo.clone(),
                    sha: None,
                    branch: None,
                    origin_url: None,
                    default_branch: None,
                    dirty: false,
                })
                .collect();
            report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
            report.provenance.finished_at = "2026-11-02T10:00:00Z".to_string();
            let entry = self
                .state
                .inspections
                .append(InspectionEntry::from_report(
                    &self.pid,
                    report,
                    InspectionKind::Full,
                ))
                .unwrap();
            rows.iter()
                .map(|(repo, path, line)| {
                    entry
                        .report
                        .findings
                        .iter()
                        .find(|f| f.repo == *repo && f.path == *path && f.line == *line)
                        .expect("the row is in the inspection")
                        .site_key
                        .clone()
                })
                .collect()
        }

        /// `GET` the focused context of the row `key`.
        async fn focus(&self, key: &str) -> (StatusCode, serde_json::Value) {
            let uri = format!(
                "/api/projects/{}/chat/finding?key={}",
                self.pid,
                percent(key)
            );
            let resp = router(self.state.clone())
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            let status = resp.status();
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            (status, serde_json::from_slice(&bytes).unwrap())
        }
    }

    fn rig() -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
        let pid = state
            .projects
            .create("Acme", vec!["acme/app".to_string()])
            .unwrap()
            .id;
        let rig = Rig { dir, state, pid };
        for repo in ["acme/app", "acme/other"] {
            std::fs::create_dir_all(rig.folder(repo)).unwrap();
            rig.state
                .settings
                .set_repo_path(repo, Some(rig.folder(repo).to_string_lossy().into_owned()));
        }
        rig
    }

    /// A site decision with every optional field at its default.
    fn site_decision() -> crate::decisions::NewDecisionReq {
        serde_json::from_value(serde_json::json!({ "scope": "site", "state": "confirmed" }))
            .expect("a site decision")
    }

    fn percent(text: &str) -> String {
        text.bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect()
    }

    fn text_of(body: &serde_json::Value) -> &str {
        body["text"].as_str().unwrap_or_default()
    }

    /// The route's text says what each word on the row means and names the flags of its group, so
    /// "what does ? low mean" and "what is this flag" have an answer.
    #[tokio::test(flavor = "current_thread")]
    async fn the_words_on_the_row_are_in_the_text() {
        use camerata_api_types::triage_words::{kind_word, Stage1Answer};
        let rig = rig();
        let keys = rig.inspect(&[("acme/app", "src/a.rs", 1)]);
        let (status, body) = rig.focus(&keys[0]).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let text = text_of(&body);
        assert!(
            text.contains(Stage1Answer::Unread.sentence()),
            "Stage 1 did not read the row: {text}"
        );
        assert!(text.contains(kind_word("defect").1), "{text}");
        assert!(
            text.contains("Flags on the texts of the row's group"),
            "{text}"
        );
    }

    /// With the operator's redaction flag OFF, a secret value in the cited file is still not in
    /// the code window the route answers.
    #[tokio::test(flavor = "current_thread")]
    async fn a_secret_in_the_code_window_is_redacted_with_the_flag_off() {
        let p = planted(SecretShape::SupabaseSecretKey);
        let rig = rig();
        rig.file(
            "acme/app",
            "src/config.rs",
            &format!("fn config() {{\n    let key = \"{}\";\n}}\n", p.value),
        );
        let keys = rig.inspect(&[("acme/app", "src/config.rs", 2)]);
        let _off = RedactionOffOnThisThread::hold();
        let raw = vec![("a.rs".to_string(), p.value.clone())];
        assert_eq!(
            crate::onboard::redact::files_for_model(&raw),
            raw,
            "the flag is off for this test"
        );
        let (status, body) = rig.focus(&keys[0]).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["code_read"], true, "{body}");
        let text = text_of(&body);
        assert!(text.contains("> 2:"), "the window: {text}");
        assert!(
            !text.contains(&p.value),
            "the secret reached the chat: {text}"
        );
    }

    /// A file the project's exclusion list names is not read.
    #[tokio::test(flavor = "current_thread")]
    async fn an_excluded_file_is_not_read() {
        let rig = rig();
        rig.file(
            "acme/app",
            "vendor/lib.rs",
            "fn vendored() {}\n// EXCLUDED-MARK\n",
        );
        let keys = rig.inspect(&[("acme/app", "vendor/lib.rs", 1)]);
        rig.state
            .projects
            .set_scan_exclusions(&rig.pid, &["app/vendor/**".to_string()])
            .unwrap();
        let (status, body) = rig.focus(&keys[0]).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["code_read"], false, "{body}");
        assert!(!text_of(&body).contains("EXCLUDED-MARK"), "{body}");
    }

    /// A symlink inside the clone that points out of it is not followed.
    #[tokio::test(flavor = "current_thread")]
    async fn a_symlink_out_of_the_clone_is_not_read() {
        let rig = rig();
        let outside = rig.dir.path().join("outside").join("secret.rs");
        std::fs::create_dir_all(outside.parent().unwrap()).unwrap();
        std::fs::write(&outside, "// OUTSIDE-THE-CLONE-MARK\n").unwrap();
        let link = rig.folder("acme/app").join("src").join("link.rs");
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        assert!(
            std::fs::read_to_string(&link).is_ok(),
            "the link resolves on disk"
        );
        let keys = rig.inspect(&[("acme/app", "src/link.rs", 1)]);
        let (status, body) = rig.focus(&keys[0]).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["code_read"], false, "{body}");
        assert!(!text_of(&body).contains("OUTSIDE-THE-CLONE-MARK"), "{body}");
    }

    /// A row in a repository the project does not name is not read, even though its folder is
    /// on disk and the inspection covered it.
    #[tokio::test(flavor = "current_thread")]
    async fn a_repo_that_is_not_the_projects_is_not_read() {
        let rig = rig();
        rig.file("acme/other", "src/a.rs", "// OTHER-REPO-MARK\n");
        let keys = rig.inspect(&[("acme/other", "src/a.rs", 1)]);
        let (status, body) = rig.focus(&keys[0]).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["code_read"], false, "{body}");
        assert!(!text_of(&body).contains("OTHER-REPO-MARK"), "{body}");
    }

    /// A file whose relative path holds a `:` is read: the path jail still holds.
    #[tokio::test(flavor = "current_thread")]
    async fn a_path_with_a_colon_is_read_inside_the_clone() {
        let rig = rig();
        rig.file(
            "acme/app",
            "src/routes/[id:int].rs",
            "fn show() {}\n// COLON-PATH-MARK\n",
        );
        let keys = rig.inspect(&[("acme/app", "src/routes/[id:int].rs", 2)]);
        let (status, body) = rig.focus(&keys[0]).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["code_read"], true, "{body}");
        assert!(text_of(&body).contains("COLON-PATH-MARK"), "{body}");
    }

    /// The whole focused text is redacted, not only the code window: with the flag OFF, a secret
    /// in a reviewer-added finding's snippet and in an earlier decision's reason does not reach
    /// the chat.
    #[tokio::test(flavor = "current_thread")]
    async fn a_secret_the_reviewer_typed_is_redacted_with_the_flag_off() {
        let p = planted(SecretShape::SupabaseSecretKey);
        let rig = rig();
        rig.file("acme/app", "src/a.rs", "fn a() {}\n");
        let keys = rig.inspect(&[("acme/app", "src/a.rs", 1)]);
        let _off = RedactionOffOnThisThread::hold();
        // An earlier decision on another row of the rule, its reason quoting the value.
        rig.state
            .decisions
            .record_site(
                &rig.pid,
                &crate::decisions::NewDecisionReq {
                    key: keys[0].clone(),
                    state: camerata_api_types::decisions::DecisionState::FalsePositive,
                    reason: format!("a test key, {} is not live", p.value),
                    decided_by: "auditor".to_string(),
                    ..site_decision()
                },
                crate::decisions::DecisionCtx {
                    run_id: "insp-1",
                    engine_version: "0.0.0-test",
                    now: "2026-11-04T09:00:00Z",
                },
            )
            .expect("decision recorded");
        // A reviewer-added row of the same rule, its snippet quoting the value.
        let resp = router(rig.state.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/projects/{}/added-findings", rig.pid))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({
                            "repo": "acme/app", "path": "src/b.rs", "line": 3,
                            "rule_id": RULE, "severity": "high",
                            "snippet": format!("let key = \"{}\";", p.value),
                            "headline": "h", "detail": "d",
                            "kind": { "kind": "defect" }, "reason": "r"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let added: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let key = added["key"]
            .as_str()
            .expect("the added row's key")
            .to_string();

        let (status, body) = rig.focus(&key).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let text = text_of(&body);
        assert!(
            text.contains("Earlier decisions on this rule (another row each)"),
            "the earlier decision is in the text: {text}"
        );
        assert!(
            text.contains("Evidence (the code the finding cites)"),
            "{text}"
        );
        assert!(
            !text.contains(&p.value),
            "the secret reached the chat: {text}"
        );
    }
}

/// A linter's row holds the linter's message where other rows hold code. The assistant is told
/// the line of code is what the finding cites.
#[test]
fn the_focused_context_of_a_linters_row_cites_the_line_of_code() {
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = vec![Finding {
        repo: "acme/app".to_string(),
        path: "src/cart.ts".to_string(),
        line: 2,
        rule_id: "no-explicit-any".to_string(),
        severity: "low".to_string(),
        snippet: "Unexpected any. Specify a different type".to_string(),
        detail: "The total has no type.".to_string(),
        preview: true,
        preview_tool: Some("eslint".to_string()),
        kind: Some(FindingKind::Defect),
        captures: [(
            crate::scan_tools::code_line::CODE_LINE_CAPTURE.to_string(),
            "const total: any = load(cart);".to_string(),
        )]
        .into(),
        ..Finding::default()
    }];
    let sealed = report.seal();
    let key = sealed.findings[0].site_key.clone();
    let reviewed = crate::report_export::apply_overlay(&sealed, &[], &[], &[]);
    let text = focused_context(&reviewed, &key, None, &[], None).expect("the row");
    assert!(
        text.contains("Evidence (the code the finding cites): const total: any = load(cart);"),
        "{text}"
    );
    assert!(!text.contains("Unexpected any"), "{text}");
}
