//! A made-up triaged project on disk, for the tests that hold the client package to the review
//! table: a real clone, an inspection kept with its own made-up rules, and helpers that read the
//! table and the package the way the app does. Public API only.

#![allow(dead_code)]

#[path = "seen_members.rs"]
mod seen_members;

use std::collections::BTreeMap;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_api_types::review_view::{ExportGateView, SiteRow, SitesPage};
use camerata_server::inspections::{InspectionEntry, InspectionKind};
use camerata_server::onboard::{Finding, ScanReport};
use camerata_server::{router, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

pub const REPO: &str = "acme/app";
/// A rule whose minimum severity is high.
pub const FLOOR_RULE: &str = "MADEUP-FLOOR-1";
/// A rule with a minimum severity of critical.
pub const CRITICAL_RULE: &str = "MADEUP-CRITICAL-1";
/// A rule with no limits.
pub const PLAIN_RULE: &str = "MADEUP-PLAIN-1";
/// A rule with a headline and an explanation of its own for the client, which stand in for the
/// words of our own check and never for the words of the AI or of the reviewer.
pub const WORDED_RULE: &str = "MADEUP-WORDED-1";

pub struct Triaged {
    pub data: tempfile::TempDir,
    pub clone: tempfile::TempDir,
    pub project_id: String,
    pub app: axum::Router,
    pub state: AppState,
}

/// A located defect row of `rule`, one per file.
pub fn row(rule: &str, path: &str, line: usize, severity: &str) -> Finding {
    Finding {
        repo: REPO.to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        snippet: format!("load(\"{path}\", {line})"),
        detail: format!(
            "The value read in {path} is not checked \u{2014} The caller passes it on as it came."
        ),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..Finding::default()
    }
}

/// [`row`] as the AI wrote it: it carries the number the AI gave the problem.
pub fn row_of_the_ai(rule: &str, path: &str, line: usize, severity: &str) -> Finding {
    let mut f = row(rule, path, line, severity);
    f.captures
        .insert("finder-problem".to_string(), "1".to_string());
    f
}

/// A dependency advisory row.
pub fn dependency(name: &str, version: &str, advisory: &str) -> Finding {
    Finding {
        repo: REPO.to_string(),
        path: "package-lock.json".to_string(),
        line: 0,
        rule_id: "DEP-AUDIT-1".to_string(),
        severity: "medium".to_string(),
        snippet: format!("{name}@{version}"),
        detail: format!("{advisory}: {name} {version} has a known weakness."),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..Finding::default()
    }
}

/// The made-up rules: one with a minimum severity of high, one of critical, one without limits, one with words of
/// its own for the client.
pub fn rules() -> camerata_rules::RuleSet {
    static RULES: std::sync::OnceLock<camerata_rules::RuleSet> = std::sync::OnceLock::new();
    RULES
        .get_or_init(|| {
            std::thread::spawn(|| {
                let dir = tempfile::tempdir().unwrap();
                for (file, id, title, more) in [
                    (
                        "floor.toml",
                        FLOOR_RULE,
                        "Check a value before it is used",
                        "min_severity = \"high\"\n",
                    ),
                    (
                        "critical.toml",
                        CRITICAL_RULE,
                        "Keep a secret out of the logs",
                        "min_severity = \"critical\"\n",
                    ),
                    ("plain.toml", PLAIN_RULE, "Name what a value is for", ""),
                    (
                        "worded.toml",
                        WORDED_RULE,
                        "Bind the values of a query",
                        "[decision]\nquestion = \"How is a value bound?\"\n\
                         default = \"bind\"\n[[option]]\nid = \"bind\"\n\
                         label = \"Bind them\"\ndirective = \"Bind them.\"\n\
                         remediation = \"Bind the values in `<path>`.\"\n\
                         finding_headline = \"The rule's own headline for `<path>`.\"\n\
                         finding_detail = \"The rule's own explanation for `<path>`.\"\n",
                    ),
                ] {
                    std::fs::write(
                        dir.path().join(file),
                        format!(
                            "id = \"{id}\"\ntitle = \"{title}\"\ndomain = \"universal\"\n\
                             enforcement = \"prose\"\ndirective = \"{title}.\"\n{more}"
                        ),
                    )
                    .unwrap();
                }
                let (set, errors) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap()
                    .block_on(camerata_rules::load_corpus_lenient(dir.path()));
                assert!(errors.is_empty(), "{errors:?}");
                set
            })
            .join()
            .unwrap()
        })
        .clone()
}

/// A project whose saved inspection has `rows`, each file holding its row's code.
pub fn triaged(rows: Vec<Finding>) -> Triaged {
    triaged_with(rows, |_| {})
}

/// [`triaged`], with the report changed by `change` before it is saved.
pub fn triaged_with(rows: Vec<Finding>, change: impl FnOnce(&mut ScanReport)) -> Triaged {
    triaged_beside(&[], rows, change)
}

/// [`triaged_with`] for a project that holds the repositories `others` too, which have no row.
pub fn triaged_beside(
    others: &[&str],
    rows: Vec<Finding>,
    change: impl FnOnce(&mut ScanReport),
) -> Triaged {
    let data = tempfile::tempdir().unwrap();
    let clone = tempfile::tempdir().unwrap();
    let mut files: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for f in &rows {
        let lines = files.entry(f.path.clone()).or_default();
        if f.line == 0 {
            // A whole-file row, such as an advisory on a lockfile: the file is there.
            lines.push(f.snippet.clone());
            continue;
        }
        if lines.len() < f.line {
            lines.resize(f.line, String::new());
        }
        lines[f.line - 1] = f.snippet.clone();
    }
    let texts: Vec<(String, String)> = files
        .into_iter()
        .map(|(path, lines)| (path, format!("{}\n", lines.join("\n"))))
        .collect();
    let listed: Vec<(&str, &str)> = texts
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    let sha = camerata_server::test_git::init_repo(clone.path(), &listed);

    let repos: Vec<String> = std::iter::once(&REPO)
        .chain(others)
        .map(ToString::to_string)
        .collect();
    let state = AppState::from_data_dir(data.path());
    let project = state.projects().create("Acme", repos.clone()).unwrap();
    state
        .settings()
        .set_repo_path(REPO, Some(clone.path().display().to_string()));
    let mut report = ScanReport::gated(&repos);
    report.gated = false;
    report.code_lines = 10_000;
    report.files_scanned = 10;
    report.findings = rows;
    report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-02T10:05:00Z".to_string();
    report.provenance.audited_refs = vec![camerata_server::onboard::AuditedRef {
        repo: REPO.to_string(),
        sha: Some(sha),
        ..Default::default()
    }];
    for repo in others {
        // Beside the data of the app, which goes with the test.
        let folder = data.path().join("other-repositories").join(repo);
        std::fs::create_dir_all(&folder).unwrap();
        let sha = camerata_server::test_git::init_repo(&folder, &[("README.md", "A shop.\n")]);
        state
            .settings()
            .set_repo_path(repo, Some(folder.display().to_string()));
        report
            .provenance
            .audited_refs
            .push(camerata_server::onboard::AuditedRef {
                repo: repo.to_string(),
                sha: Some(sha),
                ..Default::default()
            });
    }
    for repo in &repos {
        report
            .ledger
            .record_finder_coverage(repo, [Default::default()]);
    }
    change(&mut report);
    state
        .inspections()
        .append(InspectionEntry::from_report(
            &project.id,
            report,
            InspectionKind::Full,
        ))
        .unwrap();
    assert!(state
        .inspections()
        .attach_rule_snapshot(&project.id, &rules())
        .unwrap());
    let app = router(state.clone());
    Triaged {
        data,
        clone,
        project_id: project.id,
        app,
        state,
    }
}

impl Triaged {
    /// Close the app, change the saved inspection file with `edit`, and open the app again.
    pub fn reopened(self, edit: impl FnOnce(&mut Value)) -> Self {
        let file = self.state.inspections().file_for(&self.project_id).unwrap();
        drop((self.app, self.state));
        let mut saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        edit(&mut saved["entries"][0]["report"]);
        std::fs::write(&file, saved.to_string()).unwrap();
        let state = AppState::from_data_dir(self.data.path());
        state
            .settings()
            .set_repo_path(REPO, Some(self.clone.path().display().to_string()));
        Self {
            data: self.data,
            clone: self.clone,
            project_id: self.project_id,
            app: router(state.clone()),
            state,
        }
    }

    pub async fn bytes(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Vec<u8>) {
        let uri = format!("/api/projects/{}{path}", self.project_id);
        let body = match body {
            Some(b) => Some(seen_members::with_seen_members(&self.app, &uri, b).await),
            None => None,
        };
        let request = Request::builder()
            .method(method)
            .uri(&uri)
            .header("content-type", "application/json")
            .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
            .unwrap();
        let resp = self.app.clone().oneshot(request).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        (status, bytes.to_vec())
    }

    pub async fn post(&self, path: &str, body: Value) -> Value {
        let (status, bytes) = self.bytes("POST", path, Some(body)).await;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        assert_eq!(status, StatusCode::OK, "{path}: {text}");
        serde_json::from_str(&text).unwrap_or(Value::Null)
    }

    pub async fn get(&self, path: &str) -> Value {
        let (status, bytes) = self.bytes("GET", path, None).await;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        assert_eq!(status, StatusCode::OK, "{path}: {text}");
        serde_json::from_str(&text).unwrap()
    }

    /// Decide one row (`node` empty) or a whole node.
    pub async fn decide(&self, scope: Value, key: &str, state: &str, reason: &str) -> Value {
        self.post(
            "/decisions",
            json!({
                "scope": scope, "key": key, "state": state, "reason": reason,
                "decided_by": "reviewer", "except": [], "run_id": "", "decided_at": ""
            }),
        )
        .await
    }

    /// Every row the review table shows, read page by page from the rule nodes.
    pub async fn table(&self) -> Vec<SiteRow> {
        let report = self.get("/reviewed-report").await;
        let nodes: Vec<String> = report["tree"]["nodes"]
            .as_array()
            .expect("the report's tree")
            .iter()
            .map(|n| n["id"].as_str().unwrap().to_string())
            .filter(|id| id.starts_with("rule:"))
            .collect();
        let mut rows = Vec::new();
        for node in nodes {
            let node = node.replace(':', "%3A").replace('/', "%2F");
            let page: SitesPage = serde_json::from_value(
                self.get(&format!("/review/sites?node={node}&limit=500"))
                    .await,
            )
            .unwrap();
            rows.extend(page.rows);
        }
        rows
    }

    pub async fn row_at(&self, path: &str) -> SiteRow {
        self.table()
            .await
            .into_iter()
            .find(|r| r.path == path)
            .unwrap_or_else(|| panic!("no row at {path}"))
    }

    pub async fn gate(&self) -> ExportGateView {
        serde_json::from_value(self.get("/review/export-gate").await).unwrap()
    }

    /// The client package's files, or the refusal's text.
    pub async fn package(&self) -> Result<BTreeMap<String, Vec<u8>>, String> {
        self.post(
            "/client-name",
            json!({ "client_name": "Example Client Ltd" }),
        )
        .await;
        let (status, bytes) = self.bytes("POST", "/product-export", Some(json!({}))).await;
        if status != StatusCode::OK {
            return Err(String::from_utf8_lossy(&bytes).into_owned());
        }
        Ok(camerata_server::release_gate::read_zip_entries(&bytes).unwrap())
    }
}

/// The files of a package, by path.
pub type Files = BTreeMap<String, Vec<u8>>;

/// The text a reader of one file of the package sees.
pub fn text_of(files: &Files, name: &str) -> String {
    if name.ends_with(".pdf") {
        return pdf_text(files);
    }
    let bytes = &files[name];
    if !name.ends_with(".xlsx") {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    camerata_server::release_gate::read_zip_entries(bytes)
        .unwrap()
        .values()
        .map(|part| String::from_utf8_lossy(part).into_owned())
        .collect()
}

/// `json/inspection.json` of a package.
pub fn inspection_json(files: &BTreeMap<String, Vec<u8>>) -> Value {
    serde_json::from_slice(&files["json/inspection.json"]).unwrap()
}

/// The row of `json/inspection.json` at `path`.
pub fn json_row(files: &BTreeMap<String, Vec<u8>>, path: &str) -> Value {
    inspection_json(files)["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["path"] == path)
        .unwrap_or_else(|| panic!("{path} is not in the package"))
        .clone()
}

/// The rows of a sheet of the package's workbook, the header first.
pub fn sheet(files: &BTreeMap<String, Vec<u8>>, name: &str) -> Vec<Vec<String>> {
    let (_, book) = files.iter().find(|(p, _)| p.ends_with(".xlsx")).unwrap();
    camerata_server::release_gate::xlsx_sheet_grid(book, name).unwrap()
}

/// The text of the package's PDF.
pub fn pdf_text(files: &BTreeMap<String, Vec<u8>>) -> String {
    let (_, pdf) = files.iter().find(|(p, _)| p.ends_with(".pdf")).unwrap();
    let text = pdf_extract::extract_text_from_mem(pdf).unwrap();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
