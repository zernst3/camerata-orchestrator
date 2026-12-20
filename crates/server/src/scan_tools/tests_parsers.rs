use super::tests_routing::{HOOKS_LINT_RULE, HOOKS_OWNERS};
use super::*;

// ── SARIF + per-tool JSON parsing ────────────────────────────────────────

// ── normalize_semgrep_rule_id ─────────────────────────────────────────────

#[test]
fn normalize_strips_absolute_path_prefix() {
    // Real example from scanning an external repo with an absolute --config path.
    let raw = "Users.auditor.Documents.Repos.camerata-orchestrator.crates.server.assets.semgrep-rules.camerata.security.sql-string-concat-rust";
    assert_eq!(
        normalize_semgrep_rule_id(raw),
        "camerata.security.sql-string-concat-rust"
    );
}

#[test]
fn normalize_already_clean_id_unchanged() {
    let clean = "camerata.security.hardcoded-secret";
    assert_eq!(normalize_semgrep_rule_id(clean), clean);
}

#[test]
fn normalize_non_camerata_id_unchanged() {
    let other = "python.lang.security.audit.exec-detected";
    assert_eq!(normalize_semgrep_rule_id(other), other);
}

#[test]
fn normalize_all_camerata_rule_ids() {
    // All rule ids that appear in security.yml: confirm they survive normalization
    // unchanged (already clean) and that path-prefixed variants strip correctly.
    let clean_ids = [
        "camerata.security.hardcoded-secret",
        "camerata.security.hardcoded-secret-dquote",
        "camerata.security.exec-injection",
        "camerata.security.exec-injection-js",
        "camerata.security.sql-string-concat-python",
        "camerata.security.sql-string-concat-js",
        "camerata.security.sql-string-concat-rust",
        "camerata.security.sql-string-concat-csharp",
        "camerata.security.weak-hash-python",
        "camerata.security.weak-hash-js",
        "camerata.security.weak-hash-rust",
        "camerata.security.weak-hash-csharp",
        "camerata.security.path-traversal-python",
        "camerata.security.subprocess-shell-true",
        "camerata.security.yaml-unsafe-load",
        "camerata.security.disabled-tls-rust",
        "camerata.security.disabled-tls-csharp",
    ];
    for id in &clean_ids {
        assert_eq!(normalize_semgrep_rule_id(id), *id, "clean id mutated: {id}");
        // Simulate path-prefixed form (mimics absolute --config path).
        let prefixed = format!("some.path.prefix.{id}");
        assert_eq!(
            normalize_semgrep_rule_id(&prefixed),
            *id,
            "path-prefixed form not stripped for: {id}"
        );
    }
}

#[test]
fn parse_sarif_into_findings() {
    let sarif = r#"{
          "version": "2.1.0",
          "runs": [{
            "results": [{
              "ruleId": "python.lang.security.audit.exec-detected",
              "level": "error",
              "message": { "text": "Detected use of exec" },
              "locations": [{
                "physicalLocation": {
                  "artifactLocation": { "uri": "src/app.py" },
                  "region": { "startLine": 42 }
                }
              }]
            }]
          }]
        }"#;
    let f = parse_sarif("me/api", ScanTool::Semgrep, sarif).unwrap();
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].rule_id, "python.lang.security.audit.exec-detected");
    assert_eq!(f[0].path, "src/app.py");
    assert_eq!(f[0].line, 42);
    assert_eq!(f[0].severity, "high");
    assert!(f[0].preview);
    assert_eq!(f[0].preview_tool.as_deref(), Some("semgrep"));
}

/// W3 (commodity-class taint layer): a SYNTHETIC semgrep SARIF payload for one of the new
/// taint rule ids — exactly the shape semgrep emits with an absolute `--config` path —
/// parses into a preview `Finding` with the clean, portable rule id and external-tool
/// provenance. No semgrep binary required; this is the ingestion/mapping unit test the W3
/// plan calls for.
#[test]
fn parse_sarif_ingests_a_synthetic_taint_sqli_finding() {
    let sarif = r#"{
          "version": "2.1.0",
          "runs": [{
            "results": [{
              "ruleId": "Users.alice.camerata.tooling.semgrep-rules.camerata.security.taint-sql-injection-go",
              "level": "error",
              "message": { "text": "Possible SQL injection (taint)." },
              "locations": [{
                "physicalLocation": {
                  "artifactLocation": { "uri": "internal/db.go" },
                  "region": { "startLine": 88 }
                }
              }]
            }]
          }]
        }"#;
    let f = parse_sarif("me/svc", ScanTool::Semgrep, sarif).unwrap();
    assert_eq!(f.len(), 1);
    assert_eq!(
        f[0].rule_id, "camerata.security.taint-sql-injection-go",
        "path prefix must be stripped"
    );
    assert_eq!(f[0].path, "internal/db.go");
    assert_eq!(f[0].line, 88);
    assert_eq!(f[0].severity, "high");
    // External-tool provenance — never our own deterministic tier.
    assert!(
        f[0].preview,
        "must carry preview=true (external-tool), never our own tier"
    );
    assert_eq!(f[0].preview_tool.as_deref(), Some("semgrep"));
}

/// Sensitive-data-in-logs taint class, secret/credential family: a SYNTHETIC semgrep SARIF
/// payload for `camerata.security.taint-log-secret-js` (the real id's absolute-`--config`-
/// path-prefixed form) parses into a preview `Finding` with the clean rule id and `"high"`
/// severity — `severity: ERROR` in the bundled YAML maps through `norm_severity` to
/// `"high"`, confirming this class's secret/credential severity is set by the detector
/// itself, not inflated or calibrated afterward.
#[test]
fn parse_sarif_ingests_a_synthetic_taint_log_secret_finding() {
    let sarif = r#"{
          "version": "2.1.0",
          "runs": [{
            "results": [{
              "ruleId": "Users.ci.camerata.tooling.semgrep-rules.camerata.security.taint-log-secret-js",
              "level": "error",
              "message": { "text": "Possible sensitive-data logging (taint)." },
              "locations": [{
                "physicalLocation": {
                  "artifactLocation": { "uri": "src/auth.ts" },
                  "region": { "startLine": 17 }
                }
              }]
            }]
          }]
        }"#;
    let f = parse_sarif("me/svc", ScanTool::Semgrep, sarif).unwrap();
    assert_eq!(f.len(), 1);
    assert_eq!(
        f[0].rule_id, "camerata.security.taint-log-secret-js",
        "path prefix must be stripped"
    );
    assert_eq!(f[0].path, "src/auth.ts");
    assert_eq!(f[0].line, 17);
    assert_eq!(
        f[0].severity, "high",
        "a secret/credential value reaching a log sink must be HIGH, not inflated or deflated"
    );
    assert!(f[0].preview);
    assert_eq!(f[0].preview_tool.as_deref(), Some("semgrep"));
}

/// Sensitive-data-in-logs taint class, PII family: the SAME synthetic ingestion as above,
/// but for `camerata.security.taint-log-pii-python` with `level: "warning"` — confirming
/// the PII family's `severity: WARNING` maps through `norm_severity` to `"medium"`, the
/// deliberately LOWER severity than the secret/credential family above (a PII value is a
/// real exposure but not itself a reusable credential — see
/// `SEC-NO-SENSITIVE-DATA-IN-LOGS-1`'s `[decision].why`). Pinned as its own test (not just
/// an assertion added to the secret-family test) because the entire point is that the TWO
/// severities must differ, which only a side-by-side pair of tests makes obvious.
#[test]
fn parse_sarif_ingests_a_synthetic_taint_log_pii_finding_at_medium_not_high() {
    let sarif = r#"{
          "version": "2.1.0",
          "runs": [{
            "results": [{
              "ruleId": "Users.ci.camerata.tooling.semgrep-rules.camerata.security.taint-log-pii-python",
              "level": "warning",
              "message": { "text": "Possible sensitive-data logging (taint)." },
              "locations": [{
                "physicalLocation": {
                  "artifactLocation": { "uri": "app/billing.py" },
                  "region": { "startLine": 9 }
                }
              }]
            }]
          }]
        }"#;
    let f = parse_sarif("me/svc", ScanTool::Semgrep, sarif).unwrap();
    assert_eq!(f.len(), 1);
    assert_eq!(
        f[0].rule_id, "camerata.security.taint-log-pii-python",
        "path prefix must be stripped"
    );
    assert_eq!(f[0].path, "app/billing.py");
    assert_eq!(f[0].line, 9);
    assert_eq!(
            f[0].severity, "medium",
            "PII reaching a log sink must be MEDIUM — never inflated to HIGH alongside a real credential"
        );
    assert!(f[0].preview);
    assert_eq!(f[0].preview_tool.as_deref(), Some("semgrep"));
}

/// Shape-variant coverage for the hooks rules: a SYNTHETIC eslint SARIF payload with one
/// `react-hooks/exhaustive-deps` result in a `.tsx` file, one in a plain `.jsx` file, and
/// one `react-hooks/rules-of-hooks` result in a `.ts` custom-hook file — covering the
/// realistic range of file extensions eslint's `ruleId`/location fields take no notice
/// of (eslint reports the SAME rule ids regardless of `.jsx` vs `.tsx`, unlike semgrep's
/// per-language rule id suffixes). No eslint binary required; this is the ingestion/
/// mapping unit test the task calls for, exercising `parse_sarif` exactly as the live
/// pass's ingestion path does.
#[test]
fn parse_sarif_ingests_synthetic_react_hooks_shape_variants() {
    let sarif = r#"{
          "version": "2.1.0",
          "runs": [{
            "results": [
              {
                "ruleId": "react-hooks/exhaustive-deps",
                "level": "warning",
                "message": { "text": "React Hook useEffect has a missing dependency: 'id'." },
                "locations": [{
                  "physicalLocation": {
                    "artifactLocation": { "uri": "src/components/Thing.tsx" },
                    "region": { "startLine": 12 }
                  }
                }]
              },
              {
                "ruleId": "react-hooks/exhaustive-deps",
                "level": "warning",
                "message": { "text": "React Hook useMemo has a missing dependency: 'value'." },
                "locations": [{
                  "physicalLocation": {
                    "artifactLocation": { "uri": "src/components/Other.jsx" },
                    "region": { "startLine": 7 }
                  }
                }]
              },
              {
                "ruleId": "react-hooks/rules-of-hooks",
                "level": "error",
                "message": {
                  "text": "React Hook \"useState\" is called conditionally. React Hooks must be called in the exact same order in every component render."
                },
                "locations": [{
                  "physicalLocation": {
                    "artifactLocation": { "uri": "src/hooks/useThing.ts" },
                    "region": { "startLine": 5 }
                  }
                }]
              }
            ]
          }]
        }"#;
    let f = parse_sarif("me/web", ScanTool::Eslint, sarif).unwrap();
    assert_eq!(f.len(), 3);

    let tsx = f
        .iter()
        .find(|x| x.path == "src/components/Thing.tsx")
        .unwrap();
    assert_eq!(tsx.rule_id, "react-hooks/exhaustive-deps");
    assert_eq!(tsx.line, 12);
    assert_eq!(
        tsx.severity, "medium",
        "SARIF 'warning' level normalizes to medium"
    );

    let jsx = f
        .iter()
        .find(|x| x.path == "src/components/Other.jsx")
        .unwrap();
    assert_eq!(jsx.rule_id, "react-hooks/exhaustive-deps");
    assert_eq!(jsx.line, 7);

    let hook = f
        .iter()
        .find(|x| x.path == "src/hooks/useThing.ts")
        .unwrap();
    assert_eq!(hook.rule_id, "react-hooks/rules-of-hooks");
    assert_eq!(hook.line, 5);
    // W24 (2026-10-20): was `"high"`. This fixture is parsed as `ScanTool::Eslint`, so
    // the style-linter cap applies - a SARIF "error" from eslint still means the project
    // chose to fail its build on that lint, not that the finding is a security high. The
    // same SARIF path carries Semgrep, which is NOT capped; see
    // `capped_preview_severity` for why the line is drawn on what a tool's severity is
    // about rather than on the file format it arrives in.
    assert_eq!(
        hook.severity, "medium",
        "an eslint SARIF 'error' is capped at medium like any other style-linter error"
    );

    // External-tool provenance on every variant — never our own deterministic tier,
    // regardless of file extension or SARIF level.
    for finding in &f {
        assert!(finding.preview, "must carry preview=true: {finding:?}");
        assert_eq!(finding.preview_tool.as_deref(), Some("eslint"));
    }
}

/// End-to-end ingestion + grounding, from raw SARIF all the way to OUR citation,
/// severity, and authored remediation — the exact chain the task calls for ("an eslint
/// finding maps to the right corpus rule with our citation/severity/fix and preview
/// provenance"), starting from `parse_sarif` (not a hand-built `Finding`) and ending at
/// `report_export::resolve_citation`/`resolve_fix` against the REAL loaded corpus.
#[tokio::test]
async fn eslint_sarif_finding_grounds_to_corpus_citation_severity_and_fix() {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(
        errors.is_empty(),
        "corpus must load cleanly, got: {errors:?}"
    );

    let sarif = r#"{
          "version": "2.1.0",
          "runs": [{
            "results": [{
              "ruleId": "react-hooks/rules-of-hooks",
              "level": "error",
              "message": { "text": "React Hook \"useState\" is called conditionally." },
              "locations": [{
                "physicalLocation": {
                  "artifactLocation": { "uri": "src/hooks/useThing.ts" },
                  "region": { "startLine": 5 }
                }
              }]
            }]
          }]
        }"#;
    let findings = parse_sarif("me/web", ScanTool::Eslint, sarif).expect("must parse SARIF");
    assert_eq!(findings.len(), 1);
    let f = &findings[0];
    assert_eq!(f.rule_id, "react-hooks/rules-of-hooks");
    assert!(f.preview && f.preview_tool.as_deref() == Some("eslint"));

    let citation = crate::report_export::resolve_citation(
        &f.rule_id,
        f.preview_tool.as_deref(),
        Some(&corpus),
    );
    assert_eq!(
        citation.kind, "grounded",
        "must resolve to OUR corpus citation, not a generic preview label: {citation:?}"
    );
    assert!(
        citation.sources.iter().any(|s| s
            .url
            .contains("react.dev/reference/eslint-plugin-react-hooks")),
        "must cite the SAME React docs source JAVASCRIPT-REACT-RULES-OF-HOOKS-1 cites: \
             {citation:?}"
    );

    let fix = crate::report_export::resolve_fix(&f.rule_id, Some(&corpus), f, None);
    assert!(
        fix.as_deref()
            .is_some_and(|s| s.to_ascii_lowercase().contains("top level")),
        "must resolve OUR authored remediation (moving the hook to the top level), got: \
             {fix:?}"
    );
}

#[test]
fn parse_sarif_normalizes_path_prefixed_semgrep_rule_id() {
    // When semgrep is invoked with an absolute --config path, it prefixes
    // the rule id with the dotted path.  parse_sarif must strip this prefix.
    let sarif = r#"{
          "version": "2.1.0",
          "runs": [{
            "results": [{
              "ruleId": "Users.alice.camerata.tooling.semgrep-rules.camerata.security.sql-string-concat-rust",
              "level": "error",
              "message": { "text": "Possible SQL injection" },
              "locations": [{
                "physicalLocation": {
                  "artifactLocation": { "uri": "src/db.rs" },
                  "region": { "startLine": 17 }
                }
              }]
            }]
          }]
        }"#;
    let f = parse_sarif("owner/repo", ScanTool::Semgrep, sarif).unwrap();
    assert_eq!(f.len(), 1);
    // Must be the clean id, NOT the path-prefixed form.
    assert_eq!(f[0].rule_id, "camerata.security.sql-string-concat-rust");
}

#[test]
fn parse_ruff_json_into_findings() {
    let json = r#"[
          {"code":"S608","message":"Possible SQL injection","filename":"q.py","location":{"row":12,"column":5}},
          {"code":"S105","message":"Hardcoded password","filename":"c.py","location":{"row":3,"column":1}}
        ]"#;
    let f = parse_ruff_json("me/api", json).unwrap();
    assert_eq!(f.len(), 2);
    assert_eq!(f[0].rule_id, "S608");
    assert_eq!(f[0].path, "q.py");
    assert_eq!(f[0].line, 12);
    assert!(f[0].preview);
    assert_eq!(f[1].preview_tool.as_deref(), Some("ruff"));
}

#[test]
fn parse_clippy_ndjson_into_findings() {
    // Two NDJSON lines: a human status line (skipped) + a compiler-message.
    let ndjson = r#"{"reason":"build-script-executed"}
{"reason":"compiler-message","message":{"code":{"code":"clippy::unwrap_used"},"level":"warning","message":"used unwrap","spans":[{"is_primary":true,"file_name":"src/main.rs","line_start":7}]}}"#;
    let f = parse_clippy_json("me/svc", ndjson).unwrap();
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].rule_id, "clippy::unwrap_used");
    assert_eq!(f[0].path, "src/main.rs");
    assert_eq!(f[0].line, 7);
    assert_eq!(f[0].severity, "medium");
    assert!(f[0].preview);
    assert_eq!(f[0].preview_tool.as_deref(), Some("clippy"));
}

#[test]
fn parse_eslint_json_records_the_tools_own_fix_word() {
    let raw = r#"[
          {"filePath":"/repo/a.js","messages":[
            {"ruleId":"semi","severity":2,"message":"Missing semicolon.","line":1,"fix":{"range":[1,1],"text":";"}},
            {"ruleId":"no-eval","severity":2,"message":"Unexpected eval.","line":2},
            {"ruleId":"no-var","severity":2,"message":"Unexpected var.","line":3,"fix":null}
          ]}
        ]"#;
    let (findings, _) = parse_eslint_json("me/web", raw).expect("must parse");
    let value = |rule: &str| {
        let f = findings
            .iter()
            .find(|f| f.rule_id == rule)
            .unwrap_or_else(|| panic!("no finding for {rule}"));
        serde_json::to_value(f).unwrap()
    };
    assert_eq!(
        value("semi")["tool_fixable"],
        serde_json::json!(true),
        "an eslint message carrying its own fix object says the tool offered a fix"
    );
    assert_eq!(
        value("no-eval")["tool_fixable"],
        serde_json::json!(false),
        "an eslint message with no fix object says the tool offered no fix"
    );
    assert_eq!(
        value("no-var")["tool_fixable"],
        serde_json::json!(false),
        "a null fix object says the tool offered no fix"
    );
}

#[test]
fn parse_ruff_json_records_the_fix_applicability() {
    let json = r#"[
          {"code":"F401","message":"unused import","filename":"a.py","location":{"row":1,"column":1},"fix":{"applicability":"safe","edits":[],"message":"Remove unused import"}},
          {"code":"S608","message":"possible SQL injection","filename":"b.py","location":{"row":2,"column":1},"fix":{"applicability":"unsafe","edits":[],"message":"Rewrite query"}},
          {"code":"E501","message":"line too long","filename":"c.py","location":{"row":3,"column":1}},
          {"code":"F841","message":"unused variable","filename":"d.py","location":{"row":4,"column":1},"fix":{"applicability":"display-only","edits":[],"message":"Remove it"}},
          {"code":"F811","message":"redefinition","filename":"e.py","location":{"row":5,"column":1},"fix":{"edits":[],"message":"Remove it"}}
        ]"#;
    let findings = parse_ruff_json("me/api", json).unwrap();
    let value = |rule: &str| {
        let f = findings
            .iter()
            .find(|f| f.rule_id == rule)
            .unwrap_or_else(|| panic!("no finding for {rule}"));
        serde_json::to_value(f).unwrap()
    };
    assert_eq!(
        value("F401")["tool_fixable"],
        serde_json::json!(true),
        "a fix ruff marks safe is one its auto-fix applies"
    );
    assert_eq!(
        value("S608")["tool_fixable"],
        serde_json::json!(false),
        "a fix ruff marks unsafe is not applied by ruff check --fix"
    );
    assert_eq!(
        value("E501")["tool_fixable"],
        serde_json::json!(false),
        "a diagnostic with no fix object says the tool offered no fix"
    );
    assert_eq!(
        value("F841")["tool_fixable"],
        serde_json::json!(false),
        "a fix whose applicability is not safe is not applied by ruff check --fix"
    );
    assert_eq!(
        value("F811")["tool_fixable"],
        serde_json::json!(false),
        "a fix with no applicability word is not treated as safe"
    );
}

#[test]
fn parse_ruff_json_never_marks_a_security_rule_tool_fixable() {
    let json = r#"[
          {"code":"S105","message":"hardcoded password","filename":"a.py","location":{"row":1,"column":1},"fix":{"applicability":"safe","edits":[],"message":"Replace password"}}
        ]"#;
    let findings = parse_ruff_json("me/api", json).unwrap();
    assert_eq!(findings.len(), 1);
    assert_eq!(
        serde_json::to_value(&findings[0]).unwrap()["tool_fixable"],
        serde_json::json!(false),
        "a security rule is never tool-fixable even when ruff marks its fix safe"
    );
}

#[test]
fn parse_clippy_json_records_a_machine_applicable_suggestion() {
    let ndjson = r#"{"reason":"compiler-message","message":{"code":{"code":"clippy::needless_return"},"level":"warning","message":"unneeded return","spans":[{"is_primary":true,"file_name":"src/a.rs","line_start":7}],"children":[{"level":"help","message":"remove it","spans":[{"file_name":"src/a.rs","line_start":7,"suggested_replacement":"","suggestion_applicability":"MachineApplicable"}]}]}}
{"reason":"compiler-message","message":{"code":{"code":"clippy::unwrap_used"},"level":"warning","message":"used unwrap","spans":[{"is_primary":true,"file_name":"src/b.rs","line_start":9}],"children":[{"level":"help","message":"consider","spans":[{"file_name":"src/b.rs","line_start":9,"suggested_replacement":"?","suggestion_applicability":"MaybeIncorrect"}]}]}}
{"reason":"compiler-message","message":{"code":{"code":"clippy::manual_strip"},"level":"warning","message":"manual strip","spans":[{"is_primary":true,"file_name":"src/c.rs","line_start":11}],"children":[]}}
{"reason":"compiler-message","message":{"code":{"code":"clippy::manual_let_else"},"level":"warning","message":"manual let else","spans":[{"is_primary":true,"file_name":"src/d.rs","line_start":13}],"children":[{"level":"help","message":"rewrite","spans":[{"file_name":"src/d.rs","line_start":13,"suggested_replacement":null,"suggestion_applicability":"MachineApplicable"}]}]}}"#;
    let findings = parse_clippy_json("me/svc", ndjson).unwrap();
    let value = |rule: &str| {
        let f = findings
            .iter()
            .find(|f| f.rule_id == rule)
            .unwrap_or_else(|| panic!("no finding for {rule}"));
        serde_json::to_value(f).unwrap()
    };
    assert_eq!(
        value("clippy::needless_return")["tool_fixable"],
        serde_json::json!(true),
        "a machine applicable suggestion is one cargo clippy --fix applies"
    );
    assert_eq!(
        value("clippy::unwrap_used")["tool_fixable"],
        serde_json::json!(false),
        "a suggestion clippy does not mark machine applicable is not auto-fixed"
    );
    assert_eq!(
        value("clippy::manual_strip")["tool_fixable"],
        serde_json::json!(false),
        "a lint with no suggestion says the tool offered no fix"
    );
    assert_eq!(
        value("clippy::manual_let_else")["tool_fixable"],
        serde_json::json!(false),
        "a machine applicable span with no replacement text is not a fix"
    );
}

#[test]
fn malformed_json_is_err_not_clean() {
    assert!(parse_sarif("r", ScanTool::Semgrep, "not json").is_err());
    assert!(parse_ruff_json("r", "{not json").is_err());
    // clippy NDJSON skips bad lines rather than erroring (it interleaves text).
    let ok = parse_clippy_json("r", "garbage line\nmore garbage").unwrap();
    assert!(ok.is_empty());
}

#[test]
fn a_saved_row_without_the_tool_word_reads_as_none_and_keeps_it_through_serde() {
    let old: Finding = serde_json::from_value(serde_json::json!({
        "repo": "me/web",
        "path": "src/a.js",
        "line": 1,
        "rule_id": "semi",
        "severity": "medium",
        "snippet": "let x = 1",
        "detail": "detail"
    }))
    .expect("a row saved before the field existed deserializes");
    assert_eq!(old.tool_fixable, None);
    let mut with_word = old.clone();
    with_word.tool_fixable = Some(false);
    let value = serde_json::to_value(&with_word).unwrap();
    assert_eq!(value["tool_fixable"], serde_json::json!(false));
    let back: Finding = serde_json::from_value(value).unwrap();
    assert_eq!(back.tool_fixable, Some(false));
}

// ── preview flag round-trips through serde ───────────────────────────────

#[test]
fn preview_flag_round_trips() {
    let f = preview_finding("me/api", ScanTool::Ruff, "a.py", 1, "S608", "medium", "msg");
    let json = serde_json::to_string(&f).unwrap();
    let back: Finding = serde_json::from_str(&json).unwrap();
    assert!(back.preview);
    assert_eq!(back.preview_tool.as_deref(), Some("ruff"));

    // Back-compat: a finding serialized WITHOUT the preview fields deserializes
    // with preview = false (the #[serde(default)] contract).
    let legacy = r#"{"repo":"r","path":"p","line":1,"rule_id":"X","severity":"high","snippet":"s","detail":"d"}"#;
    let f2: Finding = serde_json::from_str(legacy).unwrap();
    assert!(!f2.preview);
    assert_eq!(f2.preview_tool, None);
}

/// Defect 1 (2026-10-07 grading pass): a preview finding's `detail` text is rendered
/// VERBATIM in the client PDF/xlsx whenever the rule has no authored floor-finding
/// template (`client_headline_and_detail`'s fallback) — so this text must never carry
/// internal engineering phrasing like "NOT enforced until wired into CI" or raw gate
/// jargon. The message-present and message-absent branches both get a client-readable
/// rewrite.
/// W24 — a STYLE LINTER's severity is a project config choice, not a security verdict.
///
/// `norm_severity` maps a tool's "error" to `high`. For Semgrep that is right: it is a
/// security scanner and its error level is a security judgement. For ESLint and Clippy it
/// is not — "error" there means the project chose to fail its build on that lint, which
/// says nothing about exploitability.
///
/// The 2026-10-18 hearth export shipped 31 ESLint preview rows at HIGH, outranking every
/// planted security HIGH in the queue. The rules were `no-non-null-assertion`,
/// `no-explicit-any`, `react-hooks/exhaustive-deps` and `no-console`. Each is a real
/// code-quality signal and none is remotely a HIGH, and putting them above a genuine
/// exposure spends the reader's attention in the wrong order.
#[test]
fn req_w24_style_linter_errors_do_not_outrank_security_findings() {
    let sev = |tool: ScanTool, raw: &str| {
        preview_finding("me/api", tool, "a.ts", 1, "some-rule", raw, "msg").severity
    };

    // The two pure style linters cap at medium however strict the project's config is.
    for tool in [ScanTool::Eslint, ScanTool::Clippy] {
        assert_eq!(
            sev(tool, "error"),
            "medium",
            "{tool:?} 'error' is the project's own strictness setting, not a security \
                 verdict - it must not outrank a real exposure"
        );
        // Below the cap is untouched: a warning is still a warning.
        assert_eq!(sev(tool, "warning"), "medium");
        assert_eq!(sev(tool, "note"), "low");
    }

    // Semgrep IS a security scanner; its error level is a security judgement and keeps
    // its mapping. Ruff likewise carries bandit-derived security rules (the S-prefix
    // family, e.g. S608 hardcoded SQL), so it is not a pure style linter either.
    assert_eq!(sev(ScanTool::Semgrep, "error"), "high");
    assert_eq!(sev(ScanTool::Ruff, "error"), "high");
}

#[test]
fn preview_finding_detail_has_no_engineering_phrasing() {
    let no_message = preview_finding("me/api", ScanTool::Ruff, "a.py", 1, "S608", "medium", "");
    for banned in ["NOT enforced until wired into CI", "wired into CI"] {
        assert!(
            !no_message.detail.contains(banned),
            "preview detail (no message) must not leak engineering phrasing {banned:?}: \
                 {}",
            no_message.detail
        );
    }
    assert!(
        no_message.detail.contains("Ruff")
            || no_message.detail.to_ascii_lowercase().contains("ruff")
    );

    let with_message = preview_finding(
        "me/api",
        ScanTool::Ruff,
        "a.py",
        1,
        "S608",
        "medium",
        "raw msg",
    );
    for banned in ["NOT enforced until wired into CI", "wired into CI"] {
        assert!(
            !with_message.detail.contains(banned),
            "preview detail (with message) must not leak engineering phrasing {banned:?}: \
                 {}",
            with_message.detail
        );
    }
    assert!(with_message.detail.contains("raw msg"));
}

#[test]
fn note_finding_is_preview_and_never_reads_as_enforced_or_as_a_baseline() {
    let n = note_finding("me/api", "ruff", "could not run");
    assert!(
        n.preview,
        "a note is not an enforced hit: the preview field says so"
    );
    assert_eq!(n.preview_tool.as_deref(), Some("ruff"));
    assert_eq!(n.status, "active", "the status never claims a baseline");
}

// ── is_in_repo_scope ─────────────────────────────────────────────────────

/// Helper: build a repo root path for scoping tests.
fn repo(path: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(path)
}

/// The symlink fix, against a REAL symlinked root (not a synthetic path): a tool reports the
/// canonical path while the caller passes the symlinked root (macOS `/var` vs
/// `/private/var`), or the other way round. Both must be kept, the path-shape exclusions must
/// still apply after resolution, and a symlink inside the repo that points OUT of it must not
/// smuggle an outside file in.
#[cfg(unix)]
#[test]
fn scope_compares_canonical_forms_under_a_real_symlinked_root() {
    let tmp = tempfile::tempdir().unwrap();
    let real = tmp.path().join("real-repo");
    let outside = tmp.path().join("outside");
    std::fs::create_dir_all(real.join("src")).unwrap();
    std::fs::create_dir_all(real.join("target/debug")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(real.join("src/a.rs"), "fn a() {}\n").unwrap();
    std::fs::write(real.join("target/debug/b.rs"), "fn b() {}\n").unwrap();
    std::fs::write(outside.join("c.rs"), "fn c() {}\n").unwrap();
    let link = tmp.path().join("linked-repo");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    std::os::unix::fs::symlink(&outside, real.join("escape")).unwrap();
    let real_c = real.canonicalize().unwrap();

    // Symlinked root, canonical finding path: the case that used to drop a whole tool tier.
    let canonical_file = real_c.join("src/a.rs");
    assert!(is_in_repo_scope(&link, &canonical_file.to_string_lossy()));
    // Canonical root, finding reported through the symlink.
    assert!(is_in_repo_scope(
        &real_c,
        &link.join("src/a.rs").to_string_lossy()
    ));
    // A repo-relative path under a symlinked root.
    assert!(is_in_repo_scope(&link, "src/a.rs"));
    // The exclusions still apply to the resolved path.
    assert!(!is_in_repo_scope(
        &link,
        &real_c.join("target/debug/b.rs").to_string_lossy()
    ));
    // A link inside the repo that resolves outside it is outside the repo.
    assert!(!is_in_repo_scope(
        &link,
        &link.join("escape/c.rs").to_string_lossy()
    ));
    assert!(!is_in_repo_scope(
        &link,
        &outside
            .canonicalize()
            .unwrap()
            .join("c.rs")
            .to_string_lossy()
    ));
}

/// The same symlinked root for the path a finding carries: a row that
/// [`is_in_repo_scope`] keeps because its canonical path is inside the repo must also be made
/// repo-relative, or the auditor's own folder (`/private/var/...` on macOS) reaches the report.
#[cfg(unix)]
#[test]
fn repo_relative_path_compares_canonical_forms_under_a_real_symlinked_root() {
    let tmp = tempfile::tempdir().unwrap();
    let real = tmp.path().join("real-repo");
    let outside = tmp.path().join("outside");
    std::fs::create_dir_all(real.join("src")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(real.join("src/a.rs"), "fn a() {}\n").unwrap();
    std::fs::write(outside.join("c.rs"), "fn c() {}\n").unwrap();
    let link = tmp.path().join("linked-repo");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let real_c = real.canonicalize().unwrap();

    // Symlinked root, canonical finding path (a tool that reports `/private/var/...`).
    assert_eq!(
        repo_relative_path(&link, &real_c.join("src/a.rs").to_string_lossy()),
        "src/a.rs"
    );
    // Canonical root, finding reported through the symlink.
    assert_eq!(
        repo_relative_path(&real_c, &link.join("src/a.rs").to_string_lossy()),
        "src/a.rs"
    );
    // Outside the repo either way: left alone, for `is_in_repo_scope` to drop.
    let outside_c = outside.canonicalize().unwrap().join("c.rs");
    assert_eq!(
        repo_relative_path(&link, &outside_c.to_string_lossy()),
        outside_c.to_string_lossy()
    );
}

/// Rust stdlib paths emitted by clippy (absolute, outside any repo) are dropped.
#[test]
fn scope_excludes_rustc_stdlib_path() {
    let root = repo("/home/user/myproject");
    assert!(
        !is_in_repo_scope(
            &root,
            "/rustc/abcdef1234567890/library/core/src/macros/mod.rs"
        ),
        "rustc stdlib path must be excluded"
    );
    assert!(
        !is_in_repo_scope(&root, "/rustc/abcdef1234567890/library/std/src/lib.rs"),
        "rustc std lib path must be excluded"
    );
}

/// Cargo build output under `target/` is dropped (generated, not user source).
#[test]
fn scope_excludes_target_directory() {
    let root = repo("/home/user/myproject");
    assert!(
        !is_in_repo_scope(
            &root,
            "/home/user/myproject/target/debug/build/pkg/out/v2_generated.rs"
        ),
        "target/debug/build path must be excluded"
    );
    assert!(
        !is_in_repo_scope(&root, "/home/user/myproject/target/release/libfoo.rlib"),
        "target/release build artifact must be excluded"
    );
}

/// Files inside the `target/` tree are excluded even with relative paths.
#[test]
fn scope_excludes_target_relative() {
    let root = repo("/home/user/myproject");
    assert!(
        !is_in_repo_scope(&root, "target/debug/build/pkg/out/v2_generated.rs"),
        "relative target/ path must be excluded"
    );
}

/// W21 — an external tool's absolute path becomes repo-relative before it can reach an
/// artifact.
///
/// The 2026-10-18 hearth export shipped 32 of 237 rows carrying the auditor's own
/// filesystem layout, all of them `Preview: eslint`. That discloses the auditor's
/// username and directory habits to the client, and it makes the path useless to them:
/// they cannot open or search a path rooted on a machine they have no access to.
#[test]
fn external_tool_absolute_paths_become_repo_relative() {
    let root = repo("/Users/auditor/Documents/Repos/clients/acme");

    // The exact shape that leaked, modulo the name.
    assert_eq!(
        repo_relative_path(
            &root,
            "/Users/auditor/Documents/Repos/clients/acme/app/admin/page.tsx"
        ),
        "app/admin/page.tsx"
    );
    // A path that is already relative is untouched.
    assert_eq!(
        repo_relative_path(&root, "app/api/checkout/route.ts"),
        "app/api/checkout/route.ts"
    );
    // Synthetic placeholders our own parsers inject must survive verbatim, since
    // `is_in_repo_scope` deliberately keeps them.
    assert_eq!(repo_relative_path(&root, "(repo)"), "(repo)");
    assert_eq!(
        repo_relative_path(&root, "(scan preview)"),
        "(scan preview)"
    );
    // Nested deeply, and a repo whose own path contains a space (the real fixture did).
    let spaced = repo("/Users/auditor/client fixtures/hearth");
    assert_eq!(
        repo_relative_path(
            &spaced,
            "/Users/auditor/client fixtures/hearth/app/listings/[id]/page.tsx"
        ),
        "app/listings/[id]/page.tsx"
    );
    // Outside the repo: left alone on purpose. `is_in_repo_scope` is what drops these,
    // and quietly reshaping one here would hide that decision.
    assert_eq!(
        repo_relative_path(&root, "/rustc/abcdef/library/core/src/macros/mod.rs"),
        "/rustc/abcdef/library/core/src/macros/mod.rs"
    );
}

/// The normalisation must never produce a path that still names the auditor's machine.
/// Asserted as its own property rather than folded into the case above, because this is
/// the client-facing consequence and it should fail loudly and by name.
#[test]
fn no_normalised_path_retains_the_auditor_prefix() {
    let root = repo("/Users/auditor/Documents/Repos/clients/acme");
    for raw in [
        "/Users/auditor/Documents/Repos/clients/acme/app/admin/page.tsx",
        "/Users/auditor/Documents/Repos/clients/acme/supabase/migrations/0001_init.sql",
        "/Users/auditor/Documents/Repos/clients/acme/components/Btn.tsx",
    ] {
        let out = repo_relative_path(&root, raw);
        assert!(
            !out.contains("/Users") && !out.contains("auditor"),
            "`{out}` still discloses the auditor's filesystem"
        );
        assert!(
            !out.starts_with('/'),
            "`{out}` must be relative, not absolute"
        );
    }
}

/// User source files in `src/` are always kept.
#[test]
fn scope_keeps_src_main_rs() {
    let root = repo("/home/user/myproject");
    assert!(
        is_in_repo_scope(&root, "/home/user/myproject/src/main.rs"),
        "src/main.rs (absolute) must be kept"
    );
    assert!(
        is_in_repo_scope(&root, "src/lib.rs"),
        "src/lib.rs (relative) must be kept"
    );
    assert!(
        is_in_repo_scope(&root, "src/main.rs"),
        "src/main.rs (relative) must be kept"
    );
}

/// `dist-server/server.mjs` — bundled server output — is excluded.
#[test]
fn scope_excludes_dist_server() {
    let root = repo("/home/user/myproject");
    assert!(
        !is_in_repo_scope(&root, "/home/user/myproject/dist-server/server.mjs"),
        "dist-server/ bundle must be excluded"
    );
    assert!(
        !is_in_repo_scope(&root, "dist-server/worker.js"),
        "relative dist-server/ path must be excluded"
    );
}

/// Files under `dist/` (JS/CSS bundles) are excluded.
#[test]
fn scope_excludes_dist() {
    let root = repo("/home/user/myproject");
    assert!(
        !is_in_repo_scope(&root, "/home/user/myproject/dist/app.js"),
        "dist/ bundle must be excluded"
    );
    assert!(
        !is_in_repo_scope(&root, "dist/index.css"),
        "relative dist/ path must be excluded"
    );
}

/// Files whose name ends with `_generated.rs` are excluded (Cargo OUT_DIR
/// convention: proto/codegen emits these via build scripts).
#[test]
fn scope_excludes_generated_rs_suffix() {
    let root = repo("/home/user/myproject");
    assert!(
        !is_in_repo_scope(&root, "src/v2_generated.rs"),
        "file ending _generated.rs must be excluded"
    );
    assert!(
        !is_in_repo_scope(&root, "/home/user/myproject/src/proto_generated.rs"),
        "absolute _generated.rs must be excluded"
    );
}

/// Files whose name ends with `.generated.<ext>` are excluded.
#[test]
fn scope_excludes_dot_generated_ext() {
    let root = repo("/home/user/myproject");
    assert!(
        !is_in_repo_scope(&root, "src/schema.generated.ts"),
        "file with .generated.ts suffix must be excluded"
    );
    assert!(
        !is_in_repo_scope(&root, "src/api.generated.js"),
        "file with .generated.js suffix must be excluded"
    );
}

/// Files inside an `out/` segment under a build-script path are excluded.
#[test]
fn scope_excludes_out_dir_segment() {
    let root = repo("/home/user/myproject");
    assert!(
        !is_in_repo_scope(
            &root,
            "/home/user/myproject/target/debug/build/somepackage/out/bindings.rs"
        ),
        "OUT_DIR (build/.../out/) path must be excluded"
    );
}

/// Synthetic placeholder paths that our parsers produce (`"(repo)"`,
/// `"(scan preview)"`) are always kept even if they look unusual.
#[test]
fn scope_keeps_synthetic_placeholders() {
    let root = repo("/home/user/myproject");
    assert!(
        is_in_repo_scope(&root, "(repo)"),
        "synthetic (repo) placeholder must be kept"
    );
    assert!(
        is_in_repo_scope(&root, "(scan preview)"),
        "synthetic (scan preview) placeholder must be kept"
    );
}

/// A file from a completely different repo / home directory is dropped.
#[test]
fn scope_excludes_different_repo() {
    let root = repo("/home/user/myproject");
    assert!(
        !is_in_repo_scope(&root, "/home/user/otherproject/src/lib.rs"),
        "path from a different repo must be excluded"
    );
    assert!(
        !is_in_repo_scope(&root, "/home/user/.cargo/registry/src/foo/src/lib.rs"),
        "cargo registry path must be excluded"
    );
}

/// req_c11: an EMPTY stdout must be reported as "the tool produced no output", with the
/// tool's own stderr as the evidence — never as a bare JSON parse position.
///
/// FAILS BEFORE THE FIX: the `Err` arm formatted the raw `serde_json` error, producing
/// exactly `Could not preview 10 rule(s) with eslint: EOF while parsing a value at line 1
/// column 0`, and stderr had already been dropped by `run_capture_stdout`, so the real
/// cause was unrecoverable from the note. This test asserts the inverse of that string.
#[test]
fn req_c11_an_empty_stdout_error_names_the_tool_stderr_not_a_parse_position() {
    let parse_err = serde_json::from_str::<serde_json::Value>("")
        .err()
        .map(anyhow::Error::from)
        .expect("the empty string must be a serde_json error");
    assert!(
        parse_err.to_string().contains("EOF while parsing"),
        "sanity: this is the C11 symptom string: {parse_err}"
    );

    let stderr = "There was a problem loading formatter: \
                      /x/node_modules/eslint/lib/cli-engine/formatters/@microsoft/\
                      eslint-formatter-sarif.js";
    let err = tool_output_error(ScanTool::Eslint, "", stderr, Some(&parse_err));
    let msg = err.to_string();

    assert!(
        !msg.contains("EOF while parsing"),
        "an empty stdout must not be reported as a JSON parse position — that is a \
             tautology that hides the cause: {msg}"
    );
    assert!(
        msg.contains("produced NO output"),
        "must state plainly that the tool emitted nothing: {msg}"
    );
    assert!(
        msg.contains("problem loading formatter"),
        "must carry the tool's own stderr as the evidence: {msg}"
    );
    assert!(msg.contains("eslint"), "must name the tool: {msg}");
}

/// req_c11 companion: a NON-empty stdout that will not parse keeps the parse error (it is
/// genuinely informative there) and still appends the stderr evidence.
#[test]
fn req_c11_an_unparseable_non_empty_stdout_keeps_the_parse_error_and_adds_stderr() {
    let parse_err = serde_json::from_str::<serde_json::Value>("{\"truncated\":")
        .err()
        .map(anyhow::Error::from)
        .expect("truncated JSON must be a serde_json error");
    let err = tool_output_error(
        ScanTool::Eslint,
        "{\"truncated\":",
        "warning: heap limit reached",
        Some(&parse_err),
    );
    let msg = err.to_string();
    assert!(msg.contains("could not parse"), "{msg}");
    assert!(msg.contains("heap limit reached"), "{msg}");
}

/// req_c11: `parse_eslint_json` over REAL `eslint --format json` output (captured verbatim
/// from eslint 9.39.4 driving the bundled config over a two-violation fixture): both rule
/// findings are ingested with the right path, line, rule id and severity mapping, and the
/// run shape reports a fully-parseable repo.
#[test]
fn req_c11_parse_eslint_json_ingests_real_eslint_output() {
    let raw = r#"[
          {
            "filePath": "/repo/app.js",
            "messages": [
              {"ruleId":"eqeqeq","severity":2,"message":"Expected '===' and instead saw '=='.","line":2,"column":9},
              {"ruleId":"no-console","severity":1,"message":"Unexpected console statement.","line":2,"column":18},
              {"ruleId":"no-var","severity":2,"message":"Unexpected var, use let or const instead.","line":3,"column":3}
            ],
            "errorCount":2,"fatalErrorCount":0,"warningCount":1
          },
          {
            "filePath": "/repo/clean.js",
            "messages": [],
            "errorCount":0,"fatalErrorCount":0,"warningCount":0
          }
        ]"#;
    let (findings, shape) = parse_eslint_json("me/web", raw).expect("must parse");

    assert_eq!(findings.len(), 3, "{findings:?}");
    assert_eq!(shape.files_reported, 2);
    assert_eq!(shape.files_unparseable, 0);
    assert!(!shape.read_nothing());

    let eq = findings
        .iter()
        .find(|f| f.rule_id == "eqeqeq")
        .expect("eqeqeq finding");
    assert_eq!(eq.path, "/repo/app.js");
    assert_eq!(eq.line, 2);
    assert_eq!(eq.repo, "me/web");
    // W24 (2026-10-20): was `"high"`, asserting that eslint severity 2 maps straight
    // through. That mapping was the defect, not the contract. An eslint "error" is the
    // scanned PROJECT's own strictness setting - it means they chose to fail their build
    // on that lint - and reading it as a security severity put 31 style rows above every
    // planted exposure on the 2026-10-18 hearth export. `capped_preview_severity` now
    // caps the two pure style linters at medium; Semgrep and Ruff are untouched because
    // their severities genuinely are security judgements.
    assert_eq!(
        eq.severity, "medium",
        "a style linter's 'error' is the project's strictness choice, capped at medium"
    );
    assert!(eq.preview);
    assert_eq!(eq.preview_tool.as_deref(), Some("eslint"));

    let console = findings
        .iter()
        .find(|f| f.rule_id == "no-console")
        .expect("no-console finding");
    assert_eq!(
        console.severity, "medium",
        "eslint severity 1 (warning) maps to medium"
    );

    // The parser is faithful to eslint's output: it does not know which rules the project
    // selected. The selection filter is a separate step (`keep_selected_eslint_findings`),
    // and THAT is what stops the bundled baseline (`no-console`, `eqeqeq`, ...) from
    // reaching the report as findings nobody asked for. Only `no-var` was selected here.
    let kept = keep_selected_eslint_findings(findings, &["no-var".to_string()]);
    let ids: Vec<&str> = kept.iter().map(|f| f.rule_id.as_str()).collect();
    assert_eq!(ids, ["no-var"], "{kept:?}");
}

/// req_c11: a `fatal` parse error is NEVER emitted as a finding (it is not a statement
/// about the client's code, and attributing it to a rule id would be a fabrication), and
/// a run where EVERY file failed to parse is reported as `read_nothing` — a zero-coverage
/// run that is otherwise indistinguishable from a clean one (exit 0, valid JSON, no
/// findings). This is the shape the broken TypeScript-parser path produced.
#[test]
fn req_c11_a_run_that_could_not_parse_any_file_is_read_nothing_and_emits_no_findings() {
    let raw = r#"[
          {"filePath":"/repo/a.ts","messages":[{"ruleId":null,"fatal":true,"severity":2,"message":"Parsing error: Unexpected token :","line":1,"column":12}],"errorCount":1,"fatalErrorCount":1},
          {"filePath":"/repo/b.ts","messages":[{"ruleId":null,"fatal":true,"severity":2,"message":"Parsing error: Unexpected token :","line":3,"column":4}],"errorCount":1,"fatalErrorCount":1}
        ]"#;
    let (findings, shape) = parse_eslint_json("me/web", raw).expect("must parse");
    assert!(
        findings.is_empty(),
        "a parse error is not a finding about the client's code: {findings:?}"
    );
    assert_eq!(shape.files_reported, 2);
    assert_eq!(shape.files_unparseable, 2);
    assert!(
        shape.read_nothing(),
        "every file unreadable must be reported as a zero-coverage run"
    );
}

/// req_c11: a PARTIALLY unparseable repo is NOT `read_nothing` — the rules that did
/// evaluate genuinely evaluated, so claiming total failure would be its own false
/// statement. Guards against the obvious over-correction.
#[test]
fn req_c11_a_partially_unparseable_run_is_not_read_nothing() {
    let raw = r#"[
          {"filePath":"/repo/a.ts","messages":[{"ruleId":null,"fatal":true,"severity":2,"message":"Parsing error"}]},
          {"filePath":"/repo/b.js","messages":[{"ruleId":"no-var","severity":2,"message":"Unexpected var.","line":1}]}
        ]"#;
    let (findings, shape) = parse_eslint_json("me/web", raw).expect("must parse");
    assert_eq!(findings.len(), 1);
    assert_eq!(shape.files_reported, 2);
    assert_eq!(shape.files_unparseable, 1);
    assert!(!shape.read_nothing());
}

/// req_c11: eslint's "nothing matched / clean" output is the literal `[]`, which must
/// parse to zero findings and a zero-file shape — explicitly NOT `read_nothing` (there
/// was nothing to read, which is an ordinary disclosed outcome, not a degradation).
#[test]
fn req_c11_an_empty_eslint_result_array_is_clean_not_a_degradation() {
    let (findings, shape) = parse_eslint_json("me/web", "[]").expect("must parse");
    assert!(findings.is_empty());
    assert_eq!(shape.files_reported, 0);
    assert!(!shape.read_nothing());
}

#[test]
fn req_c11_empty_eslint_stdout_is_an_error_never_a_clean_preview() {
    assert!(
        parse_eslint_json("me/web", "").is_err(),
        "empty stdout must never be ingested as a clean result"
    );
}

/// Synthetic SARIF fixtures standing in for what a real semgrep run over the bundled
/// taint-security.yml would emit for the shape-variant SQLi corpus — one entry per
/// syntax shape, plus three safe twins that must NEVER appear in real semgrep output
/// (asserted by the live test below, when it runs). Exercises `parse_sarif` +
/// `normalize_semgrep_rule_id` exactly as the live pass's ingestion path does, with NO
/// semgrep binary required — this always runs.
#[test]
fn synthetic_shape_variant_sqli_fixtures_ingest_correctly() {
    fn sarif_result(rule_id: &str, path: &str, line: usize) -> serde_json::Value {
        serde_json::json!({
            "ruleId": rule_id,
            "level": "error",
            "message": { "text": "Possible SQL injection (taint)." },
            "locations": [{
                "physicalLocation": {
                    "artifactLocation": { "uri": path },
                    "region": { "startLine": line }
                }
            }]
        })
    }
    // 7 distinct unsafe shapes (single-quoted, double-quoted, f-string/template literal,
    // %-format, multi-segment concat, intermediate-variable-then-execute, driver raw
    // method) — the exact shapes the old double-quote-only regex could never cover.
    let unsafe_shapes = [
        ("src/a.py", 2, "double-quoted concatenation"),
        ("src/b.py", 2, "single-quoted concatenation"),
        ("src/c.py", 2, "f-string interpolation"),
        ("src/d.py", 2, "%-format interpolation"),
        ("src/e.py", 3, "intermediate variable then execute"),
        ("src/f.py", 4, "multi-segment concatenation"),
        ("src/g.py", 2, "driver .raw() unsafe method"),
    ];
    let results: Vec<serde_json::Value> = unsafe_shapes
            .iter()
            .map(|(path, line, _desc)| {
                sarif_result(
                    "Users.ci.camerata.tooling.semgrep-rules.camerata.security.taint-sql-injection-python",
                    path,
                    *line,
                )
            })
            .collect();
    let sarif = serde_json::json!({
        "version": "2.1.0",
        "runs": [{ "results": results }]
    })
    .to_string();

    let findings = parse_sarif("me/svc", ScanTool::Semgrep, &sarif).expect("must parse");
    assert_eq!(
        findings.len(),
        unsafe_shapes.len(),
        "every unsafe shape must ingest as its own finding"
    );
    for (f, (path, line, desc)) in findings.iter().zip(unsafe_shapes.iter()) {
        assert_eq!(
            f.rule_id, "camerata.security.taint-sql-injection-python",
            "{desc}: id must normalize"
        );
        assert_eq!(&f.path, path, "{desc}");
        assert_eq!(f.line, *line, "{desc}");
        assert!(
            f.preview && f.preview_tool.as_deref() == Some("semgrep"),
            "{desc}: external-tool provenance"
        );
    }
    // Safe twins (parameterized query, tagged template / constant string) are simply
    // ABSENT from a real tool's output — nothing to parse, nothing to assert beyond "the
    // ingestion path doesn't invent findings that aren't in the input", which the exact
    // `findings.len()` assertion above already proves.
}

/// The real shape of eslint's own JSON output for the two hooks rules: each report is a
/// finding at its line, carrying the lint message (the fix, instantiated for that hook and
/// that variable), under the raw eslint rule id the two owner rules ground.
#[test]
fn eslint_json_hooks_reports_become_findings_at_their_line_with_the_lint_message() {
    let json = r#"[{
          "filePath": "/work/web/src/Bad.jsx",
          "messages": [
            { "ruleId": "react-hooks/rules-of-hooks", "severity": 2, "line": 5,
              "message": "React Hook \"useState\" is called conditionally. React Hooks must be called in the exact same order in every component render." },
            { "ruleId": "react-hooks/exhaustive-deps", "severity": 1, "line": 9,
              "message": "React Hook useEffect has a missing dependency: 'id'. Either include it or remove the dependency array." },
            { "ruleId": null, "severity": 2, "line": 1, "message": "eslint speaking for itself" }
          ]
        }]"#;
    let (findings, shape) = parse_eslint_json("me/web", json).expect("parses");
    assert_eq!(shape.files_reported, 1);
    assert_eq!(findings.len(), 2, "{findings:#?}");

    let hook = &findings[0];
    assert_eq!(hook.rule_id, "react-hooks/rules-of-hooks");
    assert_eq!(hook.line, 5);
    assert!(
        hook.detail.contains("is called conditionally"),
        "{}",
        hook.detail
    );

    let deps = &findings[1];
    assert_eq!(deps.rule_id, "react-hooks/exhaustive-deps");
    assert_eq!(deps.line, 9);
    assert!(
        deps.detail.contains("missing dependency: 'id'"),
        "the instantiated fix names the variable: {}",
        deps.detail
    );

    for f in &findings {
        assert_eq!(
            f.severity, "medium",
            "an eslint error/warning caps at medium"
        );
        assert_eq!(f.kind, Some(camerata_api_types::audit::FindingKind::Defect));
        assert!(f.preview && f.preview_tool.as_deref() == Some("eslint"));
        assert_eq!(
            crate::eslint_floor_category(&f.rule_id).map(|id| HOOKS_OWNERS.contains(&id)),
            Some(true),
            "grounds to one of the two owner rules, never to {HOOKS_LINT_RULE}"
        );
    }
}

/// A clippy build that failed is a failed tool, never a clean run.
#[test]
fn a_failed_clippy_build_is_never_reported_clean() {
    let not_finished = |s: ClippyBuild| matches!(s, ClippyBuild::NotFinished(_));
    // Exit status alone.
    assert!(not_finished(clippy_build_state("", false, Some(101))));
    // Exit 0 but cargo says the build did not succeed.
    let failed = r#"{"reason":"build-finished","success":false}"#;
    assert!(not_finished(clippy_build_state(failed, true, Some(0))));
    // The parser alone sees nothing wrong in either case: this is the silent clean.
    assert!(parse_clippy_json("acme/api", failed).unwrap().is_empty());
    // A finished build is not a failure.
    let ok = r#"{"reason":"build-finished","success":true}"#;
    assert_eq!(clippy_build_state(ok, true, Some(0)), ClippyBuild::Finished);
    let err = clippy_not_finished("cargo exited with an error", "error: could not compile");
    assert!(err.to_string().contains("checked none of the rules"));
    // A build that did not finish is a disclosed limit (rules not run, never clean), not a
    // failed part: no resume can clear a missing library or a path dependency.
    assert!(!tool_invoked_and_failed(&err));
}

/// #1129: a preview row's detail is client text, and the report calls the work an inspection.
#[test]
fn a_preview_row_says_it_was_found_during_this_inspection() {
    let with_message = super::parsers::preview_finding(
        "me/api",
        ScanTool::Ruff,
        "q.py",
        12,
        "S608",
        "warning",
        "Possible SQL injection",
    );
    assert_eq!(
        with_message.detail,
        "Possible SQL injection (found by ruff during this inspection; not yet part of the CI \
         pipeline)."
    );
    let bare = super::parsers::preview_finding(
        "me/api",
        ScanTool::Ruff,
        "q.py",
        12,
        "S608",
        "warning",
        "",
    );
    assert_eq!(
        bare.detail,
        "Found by ruff during this inspection (S608). This check has not yet been added to the CI \
         pipeline, so it does not block builds on its own yet."
    );
}
