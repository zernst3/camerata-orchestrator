#![allow(clippy::unwrap_used)]
//! END-TO-END (#370, option 2 of the reader question): a dependency file the inspection does not
//! read is opened for AI detection alone. Through the real audit
//! (`onboard::audit_repos_with_llm_controlled`, the default finder, a stand-in model that records
//! every request), a repo with a `Gemfile` naming `ruby-openai` (and one with a `go.mod` naming an
//! AI module) sends the model exactly the requests and bills exactly the lines of the same repo
//! without that file. Coverage lists a file of a type the inspection does not read by name, as it
//! did before #370, so its baseline is the same repo with that file naming no AI library: Coverage
//! is the same, field for field, except the file's own listed size (its AI line makes it longer).
//! Each request's random delimiter token is masked before requests are compared. Only the
//! report's stack changes: it shows `AI app`, which proves
//! the file was really seen. No model is called.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use async_trait::async_trait;
use camerata_server::ai_audit::ScanMode;
use camerata_server::cost_cap::RunControls;
use camerata_server::llm::{BackendResolution, LlmPort, LlmRequest, LlmResponse};
use camerata_server::onboard::count::count_repo;
use camerata_server::onboard::scope::ScanScope;
use camerata_server::onboard::{self, SelectedRule};

const SPEC: &str = "acme/shop";
const RULE: &str = "ARCH-NO-DIRECT-DB-1";

/// Records the system text and prompt of every request and answers each with no findings.
#[derive(Default)]
struct RecordsRequests {
    requests: Mutex<Vec<String>>,
}

#[async_trait]
impl LlmPort for RecordsRequests {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        let mut recorded = format!("{:?}\n{}", req.system, req.prompt);
        // Each request frames client content under its own random delimiter token (the
        // prompt-injection defence), so two audits never send byte-equal text: mask it.
        if let Some(token) = delimiter_token(&req) {
            recorded = recorded.replace(&token, "<token>");
        }
        self.requests.lock().unwrap().push(recorded);
        // The rule fit judge (#616) is answered "no listed rule fits".
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            return Ok(reply);
        }
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: r#"{"findings":[],"verdicts":[]}"#.to_string(),
            model: "stub".to_string(),
            backend: "stub".to_string(),
            cost_usd: None,
            input_tokens: None,
            output_tokens: None,
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
        })
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// The delimiter token a system prompt names, if it names one.
fn delimiter_token(req: &LlmRequest) -> Option<String> {
    let system = req.system.as_deref()?;
    let (_, after) = system.split_once("delimiter token is ")?;
    let token: String = after.chars().take_while(char::is_ascii_hexdigit).collect();
    (!token.is_empty()).then_some(token)
}

fn git(dest: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .current_dir(dest)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

/// A small repo, committed. With `manifest`, that file is in it too.
fn repo(manifest: Option<(&str, &str)>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "src/a.rs", "fn handler() { db.execute(query); }\n");
    write(
        root,
        "app/chat.rb",
        "class Chat\n  def reply(text)\n    text\n  end\nend\n",
    );
    write(root, "README.md", "# acme-shop\n\nThe shop.\n");
    if let Some((path, content)) = manifest {
        write(root, path, content);
    }
    git(root, &["init", "-q", "-b", "main"]);
    git(
        root,
        &["config", "user.email", "ai-manifest-e2e@example.test"],
    );
    git(root, &["config", "user.name", "AI Manifest E2E"]);
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "fixture"]);
    dir
}

/// What one audit of `root` sent, billed and stated.
struct Audit {
    /// Every request the model got, sorted (passes run concurrently).
    requests: Vec<String>,
    report: onboard::ScanReport,
    /// The counted lines `camerata count` and the plan price.
    counted_lines: usize,
}

async fn audit(root: &Path, corpus: &camerata_rules::RuleSet) -> Audit {
    let llm = RecordsRequests::default();
    let selected = vec![SelectedRule {
        id: RULE.to_string(),
        directive: "controllers must not call the database directly".to_string(),
        repos: Vec::new(),
    }];
    let (report, _manifest) = onboard::audit_repos_with_llm_controlled(
        &llm,
        &[(SPEC.to_string(), root.to_path_buf())],
        &selected,
        Vec::new(),
        None,
        None,
        ScanMode::Sequential,
        false,
        None,
        None,
        None,
        false,
        false,
        true, // run_ai_review: the model is asked
        true, // run_deterministic
        BackendResolution::Api,
        Some(corpus),
        &HashMap::new(),
        RunControls::default(),
    )
    .await;
    let counted_lines = count_repo(root, &ScanScope::none().for_repo(SPEC))
        .unwrap()
        .total_lines;
    let mut requests = llm.requests.into_inner().unwrap();
    requests.sort();
    Audit {
        requests,
        report,
        counted_lines,
    }
}

/// The Coverage the export states for this audit. The listed size of `manifest` is masked: the
/// AI version of the file is longer by its AI line, so its size differs by design, and only the
/// size may differ.
fn coverage(audit: &Audit, manifest: &str) -> serde_json::Value {
    let mut value = serde_json::to_value(
        camerata_server::report_export::coverage_gaps::coverage_gaps(&audit.report),
    )
    .unwrap();
    if let Some(skipped) = value
        .get_mut("skipped_files")
        .and_then(serde_json::Value::as_array_mut)
    {
        for entry in skipped.iter_mut().filter(|e| e["path"] == manifest) {
            entry["size_bytes"] = serde_json::Value::Null;
            entry["size"] = serde_json::Value::Null;
        }
    }
    value
}

/// The requests with the repo's own temp path (which differs between audits) masked.
fn requests_without_root(audit: &Audit, root: &Path) -> Vec<String> {
    let root = root.display().to_string();
    audit
        .requests
        .iter()
        .map(|r| r.replace(&root, "<root>"))
        .collect()
}

async fn the_unread_manifest_changes_nothing_the_audit_sends_bills_or_states(
    path: &str,
    plain: &str,
    ai_line: &str,
    library: &str,
) {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    let with_ai = format!("{plain}{ai_line}");
    let none_dir = repo(None);
    let plain_dir = repo(Some((path, plain)));
    let ai_dir = repo(Some((path, &with_ai)));
    let none = audit(none_dir.path(), &corpus).await;
    let plain = audit(plain_dir.path(), &corpus).await;
    let ai = audit(ai_dir.path(), &corpus).await;

    // The file was seen: the report's stack names it as AI evidence, and only there.
    let stack = &ai.report.stacks[0];
    assert!(stack.frameworks.iter().any(|f| f == "AI app"), "{stack:?}");
    assert!(
        stack
            .ai_signals
            .iter()
            .any(|s| s.file == path && s.library == library),
        "{stack:?}"
    );
    assert!(none.report.stacks[0].ai_signals.is_empty());
    assert!(plain.report.stacks[0].ai_signals.is_empty());

    // What is sent to the model: the same requests, and none holds the file's library.
    assert!(!ai.requests.is_empty(), "the model must be asked");
    let sent = requests_without_root(&ai, ai_dir.path());
    assert_eq!(
        sent,
        requests_without_root(&none, none_dir.path()),
        "{path} changed what the model was sent"
    );
    assert_eq!(sent, requests_without_root(&plain, plain_dir.path()));
    for request in &ai.requests {
        assert!(!request.contains(library), "{path} reached the model");
    }

    // What is billed: the same counted lines, files and characters as without the file.
    for other in [&none, &plain] {
        assert_eq!(ai.counted_lines, other.counted_lines, "camerata count");
        assert_eq!(ai.report.code_lines, other.report.code_lines);
        assert_eq!(
            ai.report.code_lines_by_language,
            other.report.code_lines_by_language
        );
        assert_eq!(ai.report.files_scanned, other.report.files_scanned);
        assert_eq!(ai.report.code_chars, other.report.code_chars);
    }

    // What Coverage states: the same, field for field (the file's own size aside), as when the
    // file names no AI library, but for the one line the AI app label adds (#855): the repo was
    // read under the general rules only, because the ai-app domain has no rules yet.
    let mut ai_coverage = coverage(&ai, path);
    let ai_line = ai_coverage
        .as_object_mut()
        .and_then(|c| c.remove("general_rules_only"));
    assert_eq!(
        ai_line,
        Some(serde_json::json!([{
            "repo": ai.report.stacks[0].repo,
            "text": "AI app: read under the general rules only; no AI app rules yet."
        }])),
        "{path}: the AI app line"
    );
    assert_eq!(
        ai_coverage,
        coverage(&plain, path),
        "{path} changed Coverage"
    );
}

#[tokio::test]
async fn a_gemfile_naming_ruby_openai_changes_nothing_the_audit_sends_bills_or_states() {
    the_unread_manifest_changes_nothing_the_audit_sends_bills_or_states(
        "Gemfile",
        "source \"https://rubygems.org\"\ngem \"rails\"\n",
        "gem \"ruby-openai\"\n",
        "ruby-openai",
    )
    .await;
}

#[tokio::test]
async fn a_go_mod_naming_an_ai_module_changes_nothing_the_audit_sends_bills_or_states() {
    the_unread_manifest_changes_nothing_the_audit_sends_bills_or_states(
        "go.mod",
        "module acme/shop\n\ngo 1.22\n\nrequire github.com/gin-gonic/gin v1.9.1\n",
        "require github.com/sashabaranov/go-openai v1.20.0\n",
        "github.com/sashabaranov/go-openai",
    )
    .await;
}
