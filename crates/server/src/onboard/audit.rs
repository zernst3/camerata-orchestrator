//! Content-audit functions: run gate rule arms over file content and classify
//! findings against suppressions.

use camerata_gateway::{
    is_in_test_scope, is_test_or_fixture_path, test_scope_line_ranges, TEST_PATH_NOTE,
    TEST_PATH_SEVERITY,
};

use super::{default_status, Finding, AUDIT_RULES};

/// Severity for a rule id (for grouping/sorting in the table).
pub(crate) fn severity_for(_rule_id: &str) -> &'static str {
    // Deterministic floor findings are ACTUAL exploitable bugs (a hardcoded credential, a
    // secret in a URL, SQL built by string concatenation) — not "doesn't follow a preferred
    // pattern." They rank CRITICAL so they float above the architectural conformance
    // findings (high/medium/low) and can never be buried under "no mappers crate." Every
    // rule that reaches the gate's deterministic arm is, by construction, a real defect.
    "critical"
}

/// The note appended to a floor row held as a sample value in an API description file.
const API_DESCRIPTION_NOTE: &str =
    " (possibly a sample value in an API description file; a reviewer should confirm)";

/// The note appended to a floor row held because a UUID sits on an id field of a credential word.
const ENTITY_ID_NOTE: &str =
    " (a UUID on an id field, possibly an entity id and not a credential; a reviewer should confirm)";

/// Whether `content` is an API description (an OpenAPI or Swagger document, or a request
/// collection): a top-level `openapi` or `swagger` key WITH a version value, or a request
/// collection marker. A bare `swagger:` section (Spring configuration) is not one.
fn is_api_description(content: &str) -> bool {
    static VERSIONED: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let versioned = VERSIONED.get_or_init(|| {
        regex::Regex::new(r#"^\{?\s*["']?(?:openapi|swagger)["']?\s*:\s*["']?[0-9]"#)
            .expect("api description version regex must compile")
    });
    content.lines().any(|line| {
        let line = line.trim_end();
        (versioned.is_match(line) && !line.starts_with([' ', '\t']))
            || line.contains("schema.getpostman.com")
            || line.contains("\"_postman_id\"")
    })
}

/// Whether `line` assigns a canonical UUID to a field named exactly `token` (not `api_token`,
/// not `access-token`, not `refresh.token`, not `token_id`).
fn is_bare_token_uuid(line: &str) -> bool {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(
            r#"(?i)(?:^|[^A-Za-z0-9_.-])token["']?\s*[:=]\s*["']?[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}["']?\s*,?\s*$"#,
        )
        .expect("bare token uuid regex must compile")
    })
    .is_match(line)
}

/// Whether `line` assigns a canonical UUID to an id field of a credential word (`token_id`,
/// `apiKeyId`). Only key and token: a `secret_id` (a Vault AppRole one) IS the credential.
fn is_credential_id_uuid(line: &str) -> bool {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(
            r#"([A-Za-z0-9_.-]*(?i:key|token)[A-Za-z0-9_.-]*(?:[_.-][iI][dD]|Id))["']?\s*[:=]\s*["']?[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}["']?\s*,?\s*$"#,
        )
        .expect("credential id uuid regex must compile")
    });
    // A name that also holds a password-like word (`key_secret_id`) names the credential itself.
    re.captures(line).is_some_and(|c| {
        let name = c[1].to_ascii_lowercase();
        !["secret", "password", "passwd", "pwd"]
            .iter()
            .any(|w| name.contains(w))
    })
}

/// The gate's description for a rule id, or the id if unknown.
///
/// This is INTERNAL/enforcement prose (the same directive text the agent reads when the gate
/// denies a write) — it is stored on `Finding::detail` for backward compatibility and for the
/// P2 fix-generation prompt (which benefits from the precise defect description), but it is
/// NEVER the client-facing text a report renders. See `report_export::resolve_floor_finding_text`
/// / `client_headline_and_detail` (P4), which substitute an AUTHORED corpus template for the
/// headline/detail a client actually sees, so the gate's own "Deny…" phrasing never reaches
/// the report.
pub(crate) fn title_for(rule_id: &str) -> String {
    camerata_gateway::RULE_REGISTRY
        .iter()
        .find(|e| e.id == rule_id)
        .map(|e| e.description.to_string())
        .unwrap_or_else(|| rule_id.to_string())
}

/// Sensible default estimated-effort TIER for a deterministic floor finding (P4 — floor
/// findings get finding-level treatment: a curated finding must never render "not yet
/// estimated" — see `report_export::effort_hours_bounds`). Floor findings are never seen by
/// the AI calibration pass (`Finding::effort`'s doc comment), so without this default they'd
/// carry `None` forever; this is the FLOOR under that gap, not a replacement for real
/// calibration where it exists. Two tiers only, matching the report's low/medium/high scale:
/// `"low"` for a fix that removes/rotates/toggles a single artifact with no logic change
/// (delete a committed secret, flip a TLS flag), `"medium"` for a fix that rewrites query or
/// deserialization logic and its tests (raw-SQL concatenation, unsafe deserialization).
pub(crate) fn default_effort_for(rule_id: &str) -> &'static str {
    match rule_id {
        "SEC-NO-RAW-SQL-CONCAT-1" | "SEC-NO-UNSAFE-DESERIALIZATION-1" => "medium",
        _ => "low",
    }
}

// ── P4 (2026-09-29): cheap, local context facts for a committed-secret finding ──────────
//
// A secret's headline is far more useful when it says WHAT kind of secret was found (a
// Stripe key vs. a generic "hardcoded credential") and whether the repo's own `.gitignore`
// already tried (and failed) to keep it out. Both facts are computed here, at detection
// time, from data this module already has in hand — the ALREADY-FETCHED file set — and
// carried on `Finding::captures` for `report_export::resolve_floor_finding_text` to
// substitute into the corpus's authored `finding_headline`/`finding_detail` templates (the
// SAME placeholder mechanism `resolve_fix` uses for `remediation`). This stays pure (no
// filesystem/git access) — see `crate::onboard::attach_secret_history_capture` in the
// impure orchestration layer for the one context fact (git history) that genuinely needs
// git plumbing and therefore can't live here.

/// The floor rule about committed secret-bearing files (`.env.production`, key stores such as a
/// `.p12`): it flags a file by its name alone, never by a value read from it, so it also runs over
/// files the run does not read (`audit_unread_paths`). Its rows carry a `secret-kind` like the
/// other secret-shaped rules, but no key value can come from one.
pub(crate) const SECRET_FILE_RULE: &str = "SEC-NO-SECRET-FILE-1";

/// The rule ids this enrichment treats as "secret-shaped": the finding IS a literal
/// credential/secret-bearing artifact, so naming its KIND and `.gitignore` coverage is
/// meaningful. Structural rules (raw-SQL, disabled TLS, unsafe deserialization,
/// secrets-in-URL) have no "kind of secret" to name, so they're deliberately excluded —
/// their authored corpus templates don't reference the tokens this fills.
pub(crate) const SECRET_SHAPED_RULES: &[&str] = &[
    SECRET_FILE_RULE,
    "SEC-NO-VENDOR-TOKEN-1",
    "SEC-NO-PRIVATE-KEY-1",
    "SEC-NO-HARDCODED-SECRETS-1",
];

/// Populate `<secret-kind>`/`<gitignore-status>` captures on every SECRET-SHAPED finding in
/// `findings`, from the already-fetched `files` set. Pure — never touches the filesystem or
/// git; see the module comment above. Never overwrites a capture the caller already set.
pub(crate) fn enrich_secret_context(findings: &mut [Finding], files: &[(String, String)]) {
    // The `.gitignore` matcher is built once for the whole call, not once per row.
    let mut matcher: Option<Option<ignore::gitignore::Gitignore>> = None;
    for f in findings.iter_mut() {
        if !SECRET_SHAPED_RULES.contains(&f.rule_id.as_str()) {
            continue;
        }
        f.captures
            .entry("secret-kind".to_string())
            .or_insert_with(|| classify_secret_kind(&f.rule_id, &f.snippet, &f.path).to_string());
        f.captures
            .entry("gitignore-status".to_string())
            .or_insert_with(|| {
                let gi = matcher.get_or_insert_with(|| gitignore_matcher(files));
                gitignore_phrase(gi.as_ref(), &f.path).to_string()
            });
    }
}

/// Human phrase for whether `path` is covered by any `.gitignore` present in `files` — built
/// IN-MEMORY from those files' own content (the same globbing engine
/// `onboard::files::read_local_repo_files` already trusts for the scan's own walk), never
/// touching the filesystem again. General: works whether the `.gitignore` lives at the repo
/// root or nested in a subdirectory, and for a repo fetched via an API (no local `.git`
/// checkout) exactly as well as a local clone, since it only reads already-fetched content.
fn gitignore_matcher(files: &[(String, String)]) -> Option<ignore::gitignore::Gitignore> {
    #[cfg(test)]
    GITIGNORE_BUILDS.with(|c| c.set(c.get() + 1));
    let mut builder = ignore::gitignore::GitignoreBuilder::new(".");
    for (p, content) in files {
        let name = p.rsplit('/').next().unwrap_or(p.as_str());
        if name != ".gitignore" {
            continue;
        }
        let dir = p.strip_suffix(".gitignore").unwrap_or("");
        let dir = dir.strip_suffix('/').unwrap_or(dir);
        let from = if dir.is_empty() {
            std::path::PathBuf::from(".")
        } else {
            std::path::PathBuf::from(dir)
        };
        for line in content.lines() {
            let _ = builder.add_line(Some(from.clone()), line);
        }
    }
    builder.build().ok()
}

#[cfg(test)]
thread_local! {
    /// How many `.gitignore` matchers this thread built (tests only).
    pub(crate) static GITIGNORE_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn gitignore_phrase(matcher: Option<&ignore::gitignore::Gitignore>, path: &str) -> &'static str {
    let covered = matcher.is_some_and(|gi| gi.matched(path, false).is_ignore());
    if covered {
        "already listed in this repo's `.gitignore`: it was committed before that rule was \
         added, or with `git add -f`, which overrides `.gitignore`"
    } else {
        "not covered by any `.gitignore` rule in this repo"
    }
}

/// Classify what KIND of secret a finding is, from the rule that fired plus the matched
/// evidence (`snippet`/`path`) — general vendor-prefix / file-extension / PEM-header
/// vocabulary (never a fixture-specific string), so it generalizes to any repo the scan
/// meets. Falls back to an honest generic noun when the evidence doesn't match a known
/// vocabulary word (a bare hardcoded-secret literal has no further shape to classify).
///
/// # Bare noun phrases — NO leading article (W4, 2026-09-30)
/// Every value returned here (and the `"hardcoded credential"` fallback in
/// `report_export::generic_placeholder_filler`) is a BARE noun phrase with no leading "a"/"an".
/// The corpus's authored `finding_headline` templates that splice this in either supply their
/// OWN fixed article before an adjective (`"a live <secret-kind>"`, `"a committed
/// <secret-kind>"` — grammatically correct regardless of the noun's own initial sound, since
/// the article agrees with the ADJECTIVE that follows it, not the noun) or request one dynamically
/// via the `<a:secret-kind>` token syntax (`report_export::instantiate_remediation`), which
/// computes "a" vs "an" from the resolved value at substitution time
/// (`report_export::indefinite_article`). A value that carried its own article here would
/// double up with either mechanism — see the W4 bug this shape fixes
/// (the cycle-2 queue-hardening notes).
pub(crate) fn classify_secret_kind(rule_id: &str, snippet: &str, path: &str) -> &'static str {
    match rule_id {
        "SEC-NO-SECRET-FILE-1" => secret_file_kind(path),
        "SEC-NO-VENDOR-TOKEN-1" => vendor_token_kind(snippet),
        "SEC-NO-PRIVATE-KEY-1" => private_key_kind(snippet),
        _ => "hardcoded credential",
    }
}

fn secret_file_kind(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(lower.as_str());
    if name == ".env" || name.starts_with(".env.") {
        "live `.env` file"
    } else if name.ends_with(".pem") || name.ends_with(".key") {
        "private-key file"
    } else if name.ends_with(".p12") || name.ends_with(".pfx") {
        "PKCS#12 key store"
    } else if name.ends_with(".jks") || name.ends_with(".keystore") {
        "Java key store"
    } else if matches!(name, "id_rsa" | "id_dsa" | "id_ecdsa" | "id_ed25519") {
        "SSH private key"
    } else {
        "secret-bearing file"
    }
}

fn vendor_token_kind(snippet: &str) -> &'static str {
    const GITHUB_PREFIXES: &[&str] = &["ghp_", "gho_", "ghu_", "ghr_", "ghs_", "github_pat_"];
    const SLACK_PREFIXES: &[&str] = &["xoxb-", "xoxp-", "xoxa-", "xoxr-", "xoxs-"];
    if snippet.contains("AKIA") || snippet.contains("ASIA") {
        "AWS access key"
    } else if GITHUB_PREFIXES.iter().any(|p| snippet.contains(p)) {
        "GitHub access token"
    } else if SLACK_PREFIXES.iter().any(|p| snippet.contains(p)) {
        "Slack token"
    } else if snippet.contains("sk_live_") {
        "live Stripe secret key"
    } else if snippet.contains("AIza") {
        "Google API key"
    } else if snippet.contains("sk-ant-") {
        "Anthropic API key"
    } else if snippet.contains("sb_secret_") {
        "Supabase secret key"
    } else {
        "vendor credential token"
    }
}

fn private_key_kind(snippet: &str) -> &'static str {
    if snippet.contains("OPENSSH") {
        "OpenSSH private key"
    } else if snippet.contains("EC PRIVATE KEY") {
        "EC private key"
    } else if snippet.contains("DSA PRIVATE KEY") {
        "DSA private key"
    } else if snippet.contains("PGP PRIVATE KEY") {
        "PGP private key"
    } else {
        "private key"
    }
}

/// Audit one file's content against the content rules, line by line, reusing the
/// gate's own arms. A line the gate would deny becomes a finding tagged with `repo`.
///
/// Findings in test/fixture paths (see `is_test_or_fixture_path`) are down-ranked
/// from `critical` to `low` and annotated with a note so the architect can verify
/// without being alarmed by fake credentials in unit-test fixtures. The finding
/// is still surfaced — a real secret in a test file still merits a look.
pub fn audit_content(repo: &str, path: &str, content: &str) -> Vec<Finding> {
    audit_content_with(repo, path, content, AUDIT_RULES)
}

/// [`audit_content`] over `rules` only, in `rules` order. The long-line and over-limit files use
/// the secret-shaped set, so no other rule runs over text that is not read.
pub(crate) fn audit_content_with(
    repo: &str,
    path: &str,
    content: &str,
    rules: &[&str],
) -> Vec<Finding> {
    let mut findings = Vec::new();
    let lines: Vec<&str> = content.lines().collect();
    let in_test_path = is_test_or_fixture_path(path);
    let api_description = is_api_description(content);
    let test_ranges = test_scope_line_ranges(path, content);
    // The file redacted AS A WHOLE, built the first time a row needs a snippet. A secret whose
    // shape needs context is not recognisable in its line alone (a 64-hex wallet key whose wallet
    // word is on the line above, one line of a pretty-printed keypair), so a snippet cut from the
    // raw line and redacted alone would carry it. That holds for the row of ANY rule on the key's
    // line, not only a secret-shaped one (#856 story 3, review round 2).
    let redacted_text: std::cell::OnceCell<String> = std::cell::OnceCell::new();
    let redacted_lines: std::cell::OnceCell<Vec<&str>> = std::cell::OnceCell::new();
    // Whole-content matching (not line-by-line) so MULTI-LINE constructs are caught —
    // e.g. a `format!` SQL whose keyword and interpolation are on different lines. Each
    // match is attributed to the line where it starts.
    for rule_id in rules {
        let content_lines = camerata_gateway::content_match_lines_in_file(rule_id, path, content);
        if content_lines.is_empty() {
            // Path-based rule: fire the arm with the real path and empty content to
            // check whether this file's PATH marks it as secret-bearing. A path-based
            // finding is attributed to line 0 (no line-numbered content match). This is
            // intentional and documented (SEC-NO-SECRET-FILE-1's primary home is the gate;
            // the scan entry is informational at the path level).
            if let Some(arm) = camerata_gateway::lookup_arm(rule_id) {
                if arm(path, "").is_err() {
                    let detail = format!(
                        "{} (path-based: the file path itself marks this as a secret-bearing file)",
                        title_for(rule_id)
                    );
                    findings.push(Finding {
                        could_be_intentional: false,
                        site_key: String::new(),
                        group_path: Vec::new(),
                        group_role: crate::review_tree::GroupRole::Primary,
                        review: Default::default(),
                        flagged_by: Vec::new(),
                        possible_duplicate_of: None,
                        repo: repo.to_string(),
                        path: path.to_string(),
                        line: 0,
                        rule_id: rule_id.to_string(),
                        severity: severity_for(rule_id).to_string(),
                        snippet: path.to_string(),
                        detail,
                        status: default_status(),
                        also_matches: Vec::new(),
                        preview: false,
                        preview_tool: None,
                        tool_fixable: None,
                        in_test: false,
                        needs_review: false,
                        confidence: None,
                        // P4: a sensible default estimate — a curated floor finding must
                        // never render "not yet estimated" (see `default_effort_for`).
                        effort: Some(default_effort_for(rule_id).to_string()),
                        category: None,
                        located: true,
                        // These universal (non-Supabase) rules have no domain object (table/
                        // function/bucket) for a capture to name — the finding's own `path` is
                        // already the only object-identifying detail, and `resolve_fix` reads
                        // that straight off `Finding.path` for `<path>`/`<file>` tokens.
                        captures: Default::default(),
                        // Deterministic floor rules are never multi-option.
                        evaluated_option_id: None,
                        also_locations: Vec::new(),
                        compared_with: None,
                        all_calls: None,
                        fix_specific: None,
                        // The deterministic floor never runs through calibration.
                        calibration_rationale: None,
                        // A5.6: a deterministic content-rule hit is an objective fault.
                        kind: Some(camerata_api_types::audit::FindingKind::Defect),
                    });
                }
            }
            continue;
        }
        let key_kinds = if *rule_id == "SEC-NO-HARDCODED-SECRETS-1" {
            key_material_kinds(path, content)
        } else {
            std::collections::BTreeMap::new()
        };
        for line_no in content_lines {
            // Trim, REDACT, then cap: the floor reads the RAW line (it must find the secret),
            // but the snippet it records is the client-visible text, so a secret value never
            // lands in it (and a cap can never cut a secret in half). Every row cuts its line
            // from the file redacted as a whole (see `redacted_text`); the line is redacted
            // again on its own, which changes nothing that is already masked.
            let masked_lines: &[&str] = redacted_lines.get_or_init(|| {
                redacted_text
                    .get_or_init(|| super::redact::redact_visible_for_client(content).into_owned())
                    .lines()
                    .collect()
            });
            let raw_line = lines.get(line_no.saturating_sub(1)).copied();
            let snippet: String = match (masked_lines.get(line_no.saturating_sub(1)), raw_line) {
                (Some(masked), Some(raw)) => super::redact::snippet_around_masked(raw, masked, 160),
                (Some(masked), None) => super::redact::snippet_around_secret(masked, 160),
                (None, _) => String::new(),
            };
            // Wallet key material names its kind on the row (#856 story 3).
            let key_kind = key_kinds.get(&line_no).copied();
            let kind_note = key_kind.map_or_else(String::new, |kind| {
                format!(" Kind found: {}.", kind.display_name())
            });
            // Per-finding classification: in_test_path covers whole test-path files;
            // is_in_test_scope covers inline #[cfg(test)] blocks in production-path files.
            // This is per-finding-by-line: a production secret in a file that also has a
            // test block stays Critical; only findings inside a test scope are downgraded.
            let is_test = in_test_path || is_in_test_scope(line_no, &test_ranges);
            // A bare `token` holding a UUID in an API description is most often a sample value.
            // The row stays, held at low for a reviewer, the way a test path's row is.
            let held_sample = !is_test
                && api_description
                && *rule_id == "SEC-NO-HARDCODED-SECRETS-1"
                && lines
                    .get(line_no.saturating_sub(1))
                    .is_some_and(|l| is_bare_token_uuid(l));
            let held_entity_id = !is_test
                && *rule_id == "SEC-NO-HARDCODED-SECRETS-1"
                && lines
                    .get(line_no.saturating_sub(1))
                    .is_some_and(|l| is_credential_id_uuid(l));
            let (severity, mut detail, in_test, needs_review) = if held_entity_id {
                (
                    TEST_PATH_SEVERITY.to_string(),
                    format!("{}{}", title_for(rule_id), ENTITY_ID_NOTE),
                    false,
                    true,
                )
            } else if held_sample {
                (
                    TEST_PATH_SEVERITY.to_string(),
                    format!("{}{}", title_for(rule_id), API_DESCRIPTION_NOTE),
                    false,
                    true,
                )
            } else if is_test {
                (
                    TEST_PATH_SEVERITY.to_string(),
                    format!("{}{}", title_for(rule_id), TEST_PATH_NOTE),
                    true,
                    true,
                )
            } else {
                (
                    severity_for(rule_id).to_string(),
                    title_for(rule_id),
                    false,
                    false,
                )
            };
            detail.push_str(&kind_note);
            let mut captures: std::collections::BTreeMap<String, String> = Default::default();
            if let Some(kind) = key_kind {
                captures.insert("secret-kind".to_string(), kind.display_name().to_string());
            }
            findings.push(Finding {
                could_be_intentional: false,
                site_key: String::new(),
                group_path: Vec::new(),
                group_role: crate::review_tree::GroupRole::Primary,
                review: Default::default(),
                flagged_by: Vec::new(),
                possible_duplicate_of: None,
                repo: repo.to_string(),
                path: path.to_string(),
                line: line_no,
                rule_id: rule_id.to_string(),
                severity,
                snippet,
                detail,
                status: default_status(),
                also_matches: Vec::new(),
                preview: false,
                preview_tool: None,
                tool_fixable: None,
                in_test,
                needs_review,
                confidence: None,
                // P4: a sensible default estimate — a curated floor finding must never
                // render "not yet estimated" (see `default_effort_for`).
                effort: Some(default_effort_for(rule_id).to_string()),
                category: None,
                located: true,
                captures,
                evaluated_option_id: None,
                also_locations: Vec::new(),
                compared_with: None,
                all_calls: None,
                fix_specific: None,
                // The deterministic floor never runs through calibration.
                calibration_rationale: None,
                // A5.6: a deterministic content-rule hit is an objective fault.
                kind: Some(camerata_api_types::audit::FindingKind::Defect),
            });
        }
    }
    let mut findings = fit_floor_rows(path, content, findings);
    // Construction-time redaction (docs/design/2026-10-23): every row this function built is
    // complete here, so this is the one place the floor's rows stop being able to carry a value.
    super::redact::redact_findings(&mut findings);
    findings
}

/// The floor's rows against the texts of their rules. Every floor rule is about security, so no
/// row is left out: a place that the text calls correct or leaves open is held for a reviewer.
/// Wallet key material and a row that is held already keep what they have.
fn fit_floor_rows(path: &str, content: &str, rows: Vec<Finding>) -> Vec<Finding> {
    if rows.is_empty() {
        return rows;
    }
    let file = camerata_checks::text_fit::FileText::new(path, content);
    rows.into_iter()
        .map(|row| {
            if row.needs_review || row.captures.contains_key("secret-kind") {
                return row;
            }
            let fit = file.floor_row(&row.rule_id, row.line);
            crate::scan_tools::apply_fit(row, fit)
        })
        .collect()
}

/// The wallet key material (#856 story 3) the `SEC-NO-HARDCODED-SECRETS-1` shapes find in
/// `content`, by the 1-based line each match starts on (the line the floor reports). The first
/// kind on a line wins. Empty for a file with none.
fn key_material_kinds(
    path: &str,
    content: &str,
) -> std::collections::BTreeMap<usize, camerata_secrets::SecretShape> {
    let mut kinds = std::collections::BTreeMap::new();
    for m in camerata_secrets::detect_for_rule_in_file(content, "SEC-NO-HARDCODED-SECRETS-1", path)
    {
        if m.shape.is_key_material() && m.counts_as_finding_in(content) {
            let line = content[..m.start].bytes().filter(|&b| b == b'\n').count() + 1;
            kinds.entry(line).or_insert(m.shape);
        }
    }
    kinds
}

/// Audit one repo's already-fetched files into a flat finding list (each tagged
/// with `repo`). Pure.
pub fn audit_files(repo: &str, files: &[(String, String)]) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (path, content) in files {
        findings.extend(audit_content(repo, path, content));
    }
    // P4: cheap, local context facts (secret kind + `.gitignore` coverage) need the WHOLE
    // file set, not just the one file `audit_content` sees — a second pass over the
    // now-complete `findings` list, not threaded into `audit_content` itself.
    enrich_secret_context(&mut findings, files);
    findings
}

/// H9: the path-only floor rules over files the walk named but could not read (over the size
/// limit, past the file limit, or not decodable as text). A rule whose verdict comes from the
/// path alone (`SEC-NO-SECRET-FILE-1`: a `.p12`, a `.pem`, an `id_rsa`) needs no content, so
/// skipping the read must not skip the rule. Content rules see an empty file and report nothing.
/// `files` is the audited set, used only for the `.gitignore` coverage context.
pub fn audit_unread_paths(
    repo: &str,
    paths: &[String],
    files: &[(String, String)],
) -> Vec<Finding> {
    let mut findings: Vec<Finding> = paths
        .iter()
        .flat_map(|path| audit_content(repo, path, ""))
        .collect();
    enrich_secret_context(&mut findings, files);
    findings
}

/// The secret-shaped floor rules over ONE file's text, without the context step: what the floor
/// runs over a file that is not read for the inspection. Pure, so it can run in a blocking task.
pub(crate) fn secret_findings_in(repo: &str, path: &str, content: &str) -> Vec<Finding> {
    audit_content_with(repo, path, content, SECRET_SHAPED_RULES)
}

/// The secret-shaped floor rules ([`SECRET_SHAPED_RULES`]) over files that are not read because a
/// line is longer than the room's read page. The file stays out of the read, the billed count and
/// the room, but a vendor token, private key or hardcoded secret inside it must still be found,
/// so its content is scanned here. Rules that are not secret-shaped (raw SQL and the like) do not
/// run: the file is not read. Findings go through the same construction-time redaction and
/// `enrich_secret_context` as `audit_files`; the snippet is one redacted line capped at 160
/// characters, so a minified line never travels whole. `files` is the audited set, used only
/// for the `.gitignore` coverage context. Pure.
pub fn audit_long_line_secrets(
    repo: &str,
    long_line_files: &[(String, String)],
    files: &[(String, String)],
) -> Vec<Finding> {
    let mut findings: Vec<Finding> = long_line_files
        .iter()
        .flat_map(|(path, content)| secret_findings_in(repo, path, content))
        .collect();
    enrich_secret_context(&mut findings, files);
    findings
}

/// Whether a rule describes what CODE should look like (audit it against source) vs how
/// the FLEET/TEAM operates (governance/process — arm it, but don't code-audit). The
/// orchestration (`ORCH-`), meta-principle (`SPIRIT-`), and process (`PROC-`) families
/// are governance/process; everything else (ARCH-/RUST-/SQL-/UI-/SEC-/…) is code.
pub(crate) fn is_code_auditable_rule(id: &str) -> bool {
    !camerata_rules::rule_names::is_about_way_of_working(id)
}

/// Whether `id` is a CI-tier (mechanical or architectural) corpus rule — i.e. one that DECLARES
/// deterministic CI enforcement (lint pattern or AST/static-analysis pass) as its enforcement
/// tier. `unwrap_or(false)` for an id the corpus doesn't know about — an unrecognized id
/// defaults to "not CI-tier" rather than silently excluded from anything that branches on this.
///
/// W4 (root-cause fix): this predicate used to ALSO mean "never shown to the LLM" — `audit_repos`
/// filtered its semantic/AI prompt on `!is_ci_tier_rule(...)`, on the theory that a CI-tier
/// declaration meant a deterministic gate already covered it. That conflated "deterministically
/// checkable IN PRINCIPLE" with "actually checked on this repo" — a rule like strict layering
/// needs a repo-specific layer map no generic detector ships with, so on a repo Camerata has
/// never seen, declaring it `mechanical` bought it NO detector and NO LLM coverage either: it was
/// checked by nothing, while the report called it clean. `audit_repos` no longer excludes
/// CI-tier rules from its semantic prompt at all — see that function's per-repo `semantic`
/// construction. This predicate is kept for what is still genuinely true about a CI-tier rule:
/// which [`crate::mechanical_gate::detector_channel`] (if any) answers it deterministically, for
/// the pipeline-integrity ledger's per-rule accounting and the scan-time linter preview.
pub(crate) fn is_ci_tier_rule(id: &str, corpus: Option<&camerata_rules::RuleSet>) -> bool {
    corpus
        .and_then(|c| c.get_by_id(id))
        .map(|r| r.enforcement.is_ci_enforced())
        .unwrap_or(false)
}

/// Whether `rule` is a MULTI-OPTION SEMANTIC rule eligible for the audit-integrated
/// alternative-recommendation feature (see
/// `docs/design/2026-09-22_audit-integrated-alternatives.md`): NOT gate-armed (a deterministic
/// detector already answers it exactly, so offering the model a choice between directive
/// WORDINGS would be moot — the detector enforces the one behavior regardless of phrasing),
/// NOT CI-tier mechanical/architectural for the same reason (a registered architectural checker
/// answers one specific behavior, not a chosen wording), code-auditable (not a
/// governance/process rule), and offers two or more `[[option]]` alternatives — a single-option
/// rule keeps today's one-directive behavior untouched. This is UNRELATED to whether the rule
/// reaches the model's code-audit prompt (as of W4, every code-auditable selected rule does,
/// CI-tier or not — see `is_ci_tier_rule`'s doc comment); it is specifically about whether the
/// model is asked to pick AMONG DIRECTIVE WORDINGS for a rule that doesn't have one fixed, exact
/// answer. Shared by the main scan's per-repo alternative-set construction
/// ([`build_rule_alternatives`]) and the `rescan-alternatives` endpoint, so the two paths can
/// never drift on which rules are eligible.
///
/// Pass-1 W2 (A5.4): a [`camerata_rules::RuleKind::Defect`]-kind rule is ALSO excluded here,
/// regardless of its option count — "no acceptable alternative anywhere" means there is nothing
/// to decide among; a defect-kind rule's directive must never be rewritten to one of its own
/// options (one of which, by construction, describes the defect itself). This is a SEPARATE
/// exclusion from the three above (gate-armed / CI-tier / governance): those exist because a
/// deterministic detector or the fixed `[[option]]` shape itself makes offering a wording choice
/// moot; this one exists because the rule's own semantics say there is no legitimate choice.
///
/// #1706: a rule that describes a choice ([`crate::choice_rules::is_choice`]) is eligible whatever
/// its enforcement tier or family. Those two exclusions assume one fixed behaviour, which such a
/// rule does not have: left out, it reached the model with its default option alone and an answer
/// that called another accepted option wrong became a finding.
pub(crate) fn is_semantic_multi_option_rule(rule: &camerata_rules::Rule) -> bool {
    let id = rule.id.0.as_str();
    rule.options.len() >= 2
        && camerata_gateway::lookup_arm(id).is_none()
        && (crate::choice_rules::is_choice(rule)
            || (!rule.enforcement.is_ci_enforced()
                && !rule.is_defect_kind()
                && is_code_auditable_rule(id)))
}

/// Build the [`crate::ai_audit::RuleAlternatives`] set for every id in `ids` that resolves, in
/// `corpus`, to a [`is_semantic_multi_option_rule`]. Ids that don't resolve (unknown to the
/// corpus, or not eligible) are simply skipped — this is a best-effort JOIN, never a hard
/// requirement that every selected id have alternatives. Duplicate ids collapse to one entry.
///
/// `chosen_options` supplies each rule's PROJECT-level chosen option (uppercased rule id ->
/// option id, as persisted on `RuleSelection.chosen_option`); a rule absent from that map (or
/// with no persisted choice) falls back to the corpus rule's own `default_option` — matching
/// `Rule::resolved_option`'s own fallback order, just computed ahead of the LLM call so the
/// prompt can mark "currently selected" honestly. A choice that names an option the rule no longer
/// has is read as no choice (#1642): nothing in the code can follow an option that is gone, so
/// taking it as the standard would make every place a departure. [`saved_choice_notes`] tells the
/// operator.
pub(crate) fn build_rule_alternatives<'a>(
    corpus: &camerata_rules::RuleSet,
    ids: impl Iterator<Item = &'a str>,
    chosen_options: &std::collections::HashMap<String, String>,
) -> Vec<crate::ai_audit::RuleAlternatives> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for id in ids {
        let upper = id.trim().to_ascii_uppercase();
        if upper.is_empty() || !seen.insert(upper.clone()) {
            continue;
        }
        let Some(rule) = corpus.get_by_id(id) else {
            continue;
        };
        if !is_semantic_multi_option_rule(rule) {
            continue;
        }
        let options: Vec<crate::onboard::RuleOptionView> = rule
            .options
            .iter()
            .map(|o| crate::onboard::RuleOptionView {
                id: o.id.clone(),
                label: o.label.clone(),
                directive: o.directive.clone(),
                why: o.why.clone(),
                violates: crate::choice_rules::is_fault(id, &o.id, o.violates),
            })
            .collect();
        let selected_option_id = chosen_options
            .get(&upper)
            .filter(|id| rule.options.iter().any(|o| &o.id == *id))
            .cloned()
            .or_else(|| rule.default_option.clone());
        out.push(crate::ai_audit::RuleAlternatives {
            rule_id: upper,
            options,
            selected_option_id,
            // A5.3: the corpus kind rides along so the alternatives pass can offer (and the
            // parser honor) the no-convention outcome for pure decision rules only.
            kind: rule.kind(),
        });
    }
    out
}

/// One line for the operator for each of `ids` whose saved choice (`chosen_options`, as in
/// [`build_rule_alternatives`]) no longer means what it did when it was made (#1642): the rule no
/// longer has the option, or now counts it as a problem. Sorted by rule id. A rule the library does
/// not hold is not this function's to report.
pub(crate) fn saved_choice_notes<'a>(
    corpus: &camerata_rules::RuleSet,
    ids: impl Iterator<Item = &'a str>,
    chosen_options: &std::collections::HashMap<String, String>,
) -> Vec<String> {
    let ids: std::collections::BTreeSet<String> =
        ids.map(|id| id.trim().to_ascii_uppercase()).collect();
    ids.iter()
        .filter_map(|id| {
            let chosen = chosen_options.get(id)?;
            let rule = corpus.get_by_id(id)?;
            let label = |option: &str| {
                rule.options
                    .iter()
                    .find(|o| o.id == option)
                    .map(|o| o.label.clone())
            };
            match rule.options.iter().find(|o| &o.id == chosen) {
                Some(o) if o.violates => Some(format!(
                    "{id}: this project chose \"{}\", which the rule counts as a problem. Choose \
                     again in Rules.",
                    o.label
                )),
                Some(_) => None,
                None => Some(match rule.default_option.as_deref().and_then(label) {
                    Some(default) => format!(
                        "{id}: this project chose the option {chosen}, which the rule no longer \
                         has. The rule's default is used instead: \"{default}\". Choose again in \
                         Rules."
                    ),
                    None => format!(
                        "{id}: this project chose the option {chosen}, which the rule no longer \
                         has. Choose again in Rules."
                    ),
                }),
            }
        })
        .collect()
}

/// A first inspection of a client repository. The baseline file and the waiver comments in that
/// repository were written by someone else, so nothing in them closes a problem here: every row
/// stays open (`active`) and the waivers and baseline entries are only counted, for the package
/// to print. A baseline is honoured only on a re-inspection, and only one Cantus wrote; the
/// engine puts no mark on a baseline it wrote (`suppression::baseline_entry` stamps the same
/// fields a person's file has), so no baseline is honoured today. A waiver without a reason is
/// not reported as a problem of its own: no waiver is read as one. The same holds for the tools'
/// own comments and settings files ([`crate::client_suppressions`]): the tools were started so
/// that they do not obey them, and they are counted and named with the rest.
pub(crate) fn open_every_row_on_first_inspection(
    findings: &mut [Finding],
    repo: &str,
    files: &[(String, String)],
) -> Vec<crate::client_suppressions::SuppressionPlace> {
    for f in findings.iter_mut() {
        f.status = crate::finding_status::ACTIVE.to_string();
    }
    crate::client_suppressions::find(repo, files)
}

/// The first inspection of one repository: [`open_every_row_on_first_inspection`], and what it
/// found written to the scan ledger, which the package counts and names.
pub(crate) fn record_first_inspection(
    findings: &mut [Finding],
    repo: &str,
    files: &[(String, String)],
    ledger: &mut crate::scan_ledger::ScanLedger,
) {
    let found = open_every_row_on_first_inspection(findings, repo, files);
    ledger.record_client_suppressions(repo, found);
}

/// Classify a repo's findings against its suppressions (inline `camerata:allow` waivers
/// parsed from the files + the committed `.camerata/baseline.json`), setting each
/// finding's `status`. Also appends a `CAM-WAIVER-NEEDS-REASON` finding for every
/// reason-less waiver (the require-reason invariant). REPORT everything; the `status`
/// is what lets enforcement act on the delta only.
#[cfg(test)]
pub(crate) fn classify_repo_findings(
    findings: &mut Vec<Finding>,
    repo: &str,
    files: &[(String, String)],
) {
    use crate::suppression::{
        classify_one, parse_inline_waivers, reasonless_waivers, Baseline, FindingRef, Status,
        REASONLESS_RULE_ID,
    };

    let mut inline = Vec::new();
    for (path, content) in files {
        inline.extend(parse_inline_waivers(path, content));
    }
    let baseline = files
        .iter()
        .find(|(p, _)| p == ".camerata/baseline.json")
        .and_then(|(_, c)| serde_json::from_str::<Baseline>(c).ok())
        .unwrap_or_default();

    for f in findings.iter_mut() {
        let fr = FindingRef {
            rule_id: f.rule_id.clone(),
            path: f.path.clone(),
            line: f.line,
            snippet: f.snippet.clone(),
        };
        let mut status = classify_one(&fr, &inline, &baseline);
        // A merged finding carries the sibling rule ids it also matches (`also_matches`).
        // A waiver written against ANY of those ids must suppress the merged row — otherwise
        // deduplication (which picks one primary) would silently defeat a legitimate waiver
        // aimed at a demoted sibling. Only an inline waiver can hinge on rule-id like this
        // (baseline matches by content fingerprint, which is identical across the group), so
        // we only escalate the inline case.
        if status == Status::Active && !f.also_matches.is_empty() {
            for alt in &f.also_matches {
                let alt_fr = FindingRef {
                    rule_id: alt.clone(),
                    ..fr.clone()
                };
                if classify_one(&alt_fr, &inline, &baseline) == Status::SuppressedInline {
                    status = Status::SuppressedInline;
                    break;
                }
            }
        }
        f.status = match status {
            Status::Active => "active",
            Status::SuppressedInline => crate::finding_status::WAIVED_INLINE,
            Status::SuppressedBaseline => crate::finding_status::CARRIED_BASELINE,
        }
        .to_string();
    }

    // A reason-less waiver is itself a violation (the un-auditable hole this prevents).
    for w in reasonless_waivers(&inline) {
        findings.push(Finding {
            could_be_intentional: false,
            site_key: String::new(),
            group_path: Vec::new(),
            group_role: crate::review_tree::GroupRole::Primary,
            review: Default::default(),
            flagged_by: Vec::new(),
            possible_duplicate_of: None,
            repo: repo.to_string(),
            path: w.path.clone(),
            line: w.line,
            rule_id: REASONLESS_RULE_ID.to_string(),
            severity: "high".to_string(),
            snippet: "camerata:allow without a reason".to_string(),
            detail: "A waiver must carry a justification (`-- reason`); a reason-less \
                     suppression is itself a violation."
                .to_string(),
            status: "active".to_string(),
            also_matches: Vec::new(),
            preview: false,
            preview_tool: None,
            tool_fixable: None,
            in_test: false,
            needs_review: false,
            confidence: None,
            effort: None,
            category: None,
            located: true,
            captures: Default::default(),
            evaluated_option_id: None,
            also_locations: Vec::new(),
            compared_with: None,
            all_calls: None,
            fix_specific: None,
            calibration_rationale: None,
            // A5.6: a reason-less waiver is an objective fault (the un-auditable hole).
            kind: Some(camerata_api_types::audit::FindingKind::Defect),
        });
    }
}

#[cfg(test)]
mod api_description_tests {
    use super::*;
    use camerata_secrets::fixtures::body;

    fn uuid() -> String {
        [
            body(8, "0123456789abcdef", 31),
            body(4, "0123456789abcdef", 32),
            body(4, "0123456789abcdef", 33),
            body(4, "0123456789abcdef", 34),
            body(12, "0123456789abcdef", 35),
        ]
        .join("-")
    }

    fn secret_row(rows: &[Finding]) -> &Finding {
        rows.iter()
            .find(|f| f.rule_id == "SEC-NO-HARDCODED-SECRETS-1")
            .expect("still a row")
    }

    #[test]
    fn a_uuid_token_in_an_api_description_is_held_not_urgent() {
        let id = uuid();
        let spec = format!(
            "openapi: 3.0.0\ncomponents:\n  examples:\n    transfer:\n      value:\n        token: {id}\n"
        );
        let rows = audit_content("r", "docs/api/spec.yaml", &spec);
        let row = secret_row(&rows);
        assert_eq!(row.severity, "low");
        assert!(row.needs_review);
        let rows = audit_content(
            "r",
            "config/service.yaml",
            &format!("service:\n  token: {id}\n"),
        );
        assert_eq!(secret_row(&rows).severity, "critical");
        // Only a bare `token` is held: another name in the same description stays urgent.
        let spec = format!("openapi: 3.0.0\nexample:\n  api_token: {id}\n");
        let rows = audit_content("r", "docs/api/spec.yaml", &spec);
        assert_eq!(secret_row(&rows).severity, "critical");
        // A dash or dot before `token` is a different field name.
        let spec =
            format!("openapi: 3.0.0\nexample:\n  access-token: {id}\n  refresh.token: {id}\n");
        let rows = audit_content("r", "docs/api/spec.yaml", &spec);
        assert!(rows
            .iter()
            .filter(|f| f.rule_id == "SEC-NO-HARDCODED-SECRETS-1")
            .all(|f| f.severity == "critical"));
        // An opaque value on `token` in an API description is not a sample UUID.
        let opaque = body(
            36,
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
            36,
        );
        let spec = format!("openapi: 3.0.0\nexample:\n  token: {opaque}\n");
        let rows = audit_content("r", "docs/api/spec.yaml", &spec);
        assert_eq!(secret_row(&rows).severity, "critical");
    }
}

#[cfg(test)]
mod classify_tests {
    use super::*;

    fn finding(rule_id: &str, path: &str, line: usize, also: &[&str]) -> Finding {
        Finding {
            rule_id: rule_id.to_string(),
            path: path.to_string(),
            line,
            also_matches: also.iter().map(|s| s.to_string()).collect(),
            snippet: "x".to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn waiver_against_a_demoted_sibling_suppresses_the_merged_row() {
        // A merged finding's PRIMARY rule is R-PRIMARY, but the same site also matched
        // R-SIBLING (demoted into also_matches by dedup). A waiver written for R-SIBLING must
        // still suppress the merged row — otherwise dedup silently defeats a valid waiver.
        let files = vec![(
            "src/a.rs".to_string(),
            "risky(); // camerata:allow R-SIBLING -- accepted here\n".to_string(),
        )];
        let mut findings = vec![finding("R-PRIMARY", "src/a.rs", 1, &["R-SIBLING"])];
        classify_repo_findings(&mut findings, "o/r", &files);
        assert_eq!(
            findings[0].status, "waived-inline",
            "waiver on a demoted sibling rule id must suppress the merged finding"
        );
    }

    #[test]
    fn waiver_matching_neither_primary_nor_sibling_leaves_finding_active() {
        let files = vec![(
            "src/a.rs".to_string(),
            "risky(); // camerata:allow R-UNRELATED -- for something else\n".to_string(),
        )];
        let mut findings = vec![finding("R-PRIMARY", "src/a.rs", 1, &["R-SIBLING"])];
        classify_repo_findings(&mut findings, "o/r", &files);
        assert_eq!(findings[0].status, "active");
    }

    #[test]
    fn primary_rule_waiver_still_suppresses_without_relying_on_siblings() {
        let files = vec![(
            "src/a.rs".to_string(),
            "risky(); // camerata:allow R-PRIMARY -- accepted\n".to_string(),
        )];
        let mut findings = vec![finding("R-PRIMARY", "src/a.rs", 1, &[])];
        classify_repo_findings(&mut findings, "o/r", &files);
        assert_eq!(findings[0].status, "waived-inline");
    }

    #[test]
    fn a_first_inspection_keeps_client_baseline_and_waiver_rows_open_and_counts_them() {
        let baseline = r#"{"entries":[{"rule_id":"R-ONE","path":"a.rs","fingerprint":"x","reason":"old","accepted_by":"someone","accepted_at":"2020-01-01","kind":"baseline"}]}"#;
        let files = vec![
            (".camerata/baseline.json".to_string(), baseline.to_string()),
            (
                "a.rs".to_string(),
                "// camerata:allow R-TWO -- we know\nlet x = 1;\n".to_string(),
            ),
        ];
        let mut rows = vec![
            finding("R-ONE", "a.rs", 1, &[]),
            finding("R-TWO", "a.rs", 2, &[]),
        ];
        // Anti-vacuity: the rows start closed by the client's files, so the assertion below can
        // only pass when the function itself reopens them.
        rows[0].status = crate::finding_status::CARRIED_BASELINE.to_string();
        rows[1].status = crate::finding_status::WAIVED_INLINE.to_string();
        let found = open_every_row_on_first_inspection(&mut rows, "o/r", &files);
        let entries = |kind| -> usize {
            let of_kind = found.iter().filter(|p| p.kind == kind);
            of_kind.map(|p| p.entries).sum()
        };
        use crate::client_suppressions::SuppressionKind;
        assert_eq!(
            entries(SuppressionKind::Waiver),
            1,
            "anti-vacuity: the waiver was parsed"
        );
        assert_eq!(entries(SuppressionKind::Baseline), 1);
        assert_eq!(found.len(), 2);
        assert!(
            rows.iter().all(|r| r.status == "active"),
            "no client file closes a row on a first inspection: {rows:?}"
        );
        assert_eq!(rows.len(), 2, "no problem of its own is added");
    }

    #[test]
    fn the_ledger_carries_the_count_of_client_suppressions_found() {
        let files = vec![(
            "a.rs".to_string(),
            "// camerata:allow R-TWO -- we know\nlet x = 1;\n".to_string(),
        )];
        let mut rows = vec![finding("R-TWO", "a.rs", 2, &[])];
        let mut ledger = crate::scan_ledger::ScanLedger::new();
        assert_eq!(ledger.client_suppressions_found(), 0);
        record_first_inspection(&mut rows, "o/r", &files, &mut ledger);
        assert_eq!(ledger.client_suppressions_found(), 1);
        let named: Vec<String> = ledger
            .client_suppression_places()
            .map(|p| p.named(false))
            .collect();
        assert_eq!(named, ["a.rs line 1 (camerata:allow)"]);
    }

    fn tools_ran_on(ledger: &mut crate::scan_ledger::ScanLedger, repo: &str, tools: &[&str]) {
        let ran = tools.iter().map(|tool| crate::scan_ledger::PreviewToolRan {
            repo: repo.to_string(),
            tool: (*tool).to_string(),
        });
        ledger.record_preview_tools_ran(ran.collect());
    }

    fn audited(ledger: &mut crate::scan_ledger::ScanLedger, repo: &str) {
        ledger.record_audited_dependency_files(vec![crate::scan_ledger::AuditedDependencyFile {
            repo: repo.to_string(),
            path: "package-lock.json".to_string(),
            vendored: false,
        }]);
    }

    /// "This inspection did not honour them" is only true of a check that ran on that repository.
    #[test]
    fn only_the_exceptions_of_checks_that_ran_are_counted() {
        let files = |of: &[(&str, &str)]| -> Vec<(String, String)> {
            of.iter()
                .map(|(p, t)| ((*p).to_string(), (*t).to_string()))
                .collect()
        };
        let held = files(&[
            (
                "a.rs",
                "#![allow(clippy::all)]\n// camerata:allow R-ONE -- known\n",
            ),
            ("clippy.toml", ""),
            ("a.py", "import os  # noqa\nrun(x)  # nosemgrep\n"),
            (".semgrepignore", "src/\n"),
            ("a.ts", "// eslint-disable-next-line\n"),
            ("osv-scanner.toml", ""),
        ]);
        let mut ledger = crate::scan_ledger::ScanLedger::new();
        for repo in ["o/api", "o/web"] {
            record_first_inspection(&mut Vec::new(), repo, &held, &mut ledger);
        }
        let named = |ledger: &crate::scan_ledger::ScanLedger| -> Vec<String> {
            ledger
                .client_suppression_places()
                .map(|p| p.named(true))
                .collect()
        };
        // No tool ran: only the inspection's own waivers were overruled.
        assert_eq!(ledger.client_suppressions_found(), 2);
        assert_eq!(
            named(&ledger),
            [
                "o/api: a.rs line 2 (camerata:allow)",
                "o/web: a.rs line 2 (camerata:allow)"
            ]
        );
        for (tool, more) in [("ruff", 1), ("semgrep", 2), ("eslint", 1), ("clippy", 2)] {
            tools_ran_on(&mut ledger, "o/api", &[tool]);
            assert_eq!(ledger.client_suppressions_found(), 2 + more, "{tool}");
            assert_eq!(named(&ledger).len(), 2 + more, "{tool}");
        }
        audited(&mut ledger, "o/web");
        assert_eq!(ledger.client_suppressions_found(), 5);
        assert_eq!(
            named(&ledger).last().unwrap(),
            "o/web: osv-scanner.toml (tool settings file)"
        );
    }

    /// A part done again replaces its own record and leaves the other repositories alone.
    #[test]
    fn a_repository_looked_at_again_is_not_counted_twice() {
        let of = |text: &str| vec![("a.rs".to_string(), text.to_string())];
        let mut ledger = crate::scan_ledger::ScanLedger::new();
        let two = "// camerata:allow R-ONE -- a\nx();\n// camerata:allow R-TWO -- b\n";
        record_first_inspection(&mut Vec::new(), "o/api", &of(two), &mut ledger);
        record_first_inspection(&mut Vec::new(), "o/web", &of(two), &mut ledger);
        record_first_inspection(&mut Vec::new(), "o/api", &of(two), &mut ledger);
        assert_eq!(ledger.client_suppressions_found(), 4);
        assert_eq!(ledger.client_suppression_places_found(), 4);
        record_first_inspection(&mut Vec::new(), "o/api", &of("x();\n"), &mut ledger);
        assert_eq!(ledger.client_suppressions_found(), 2);
        assert!(ledger
            .client_suppression_places()
            .all(|p| p.repo == "o/web"));
    }

    /// A tool's own comment and a file that steers a tool are counted and named too, over all the
    /// repositories of the inspection.
    #[test]
    fn the_ledger_counts_the_tools_own_comments_and_files_too() {
        let of = |path: &str, text: &str| vec![(path.to_string(), text.to_string())];
        let mut ledger = crate::scan_ledger::ScanLedger::new();
        for (repo, files) in [
            (
                "o/api",
                of("app.py", "import os\nx = eval(y)  # noqa: S307\n"),
            ),
            (
                "o/web",
                of("osv-scanner.toml", "[[IgnoredVulns]]\nid = \"X\"\n"),
            ),
        ] {
            record_first_inspection(&mut Vec::new(), repo, &files, &mut ledger);
        }
        tools_ran_on(&mut ledger, "o/api", &["ruff"]);
        audited(&mut ledger, "o/web");
        assert_eq!(ledger.client_suppressions_found(), 2);
        let places: Vec<_> = ledger.client_suppression_places().collect();
        assert_eq!(places.len(), 2);
        assert!(
            places[0].named(true).starts_with("o/api: app.py line 2 ("),
            "{places:?}"
        );
        assert!(
            places[1].named(true).starts_with("o/web: osv-scanner.toml"),
            "{places:?}"
        );
    }
}

#[cfg(test)]
mod p4_context_tests {
    use super::*;

    // ── default_effort_for ──────────────────────────────────────────────────────

    #[test]
    fn every_audit_rule_gets_a_low_or_medium_default_effort() {
        for rule_id in AUDIT_RULES {
            let effort = default_effort_for(rule_id);
            assert!(
                effort == "low" || effort == "medium",
                "{rule_id} must default to low or medium, got {effort:?}"
            );
        }
    }

    #[test]
    fn audit_content_never_leaves_effort_none_for_a_floor_finding() {
        // Every finding `audit_content` produces (path-based or line-based) must carry SOME
        // effort — a curated floor finding must never render "not yet estimated"
        // (`report_export::effort_hours_bounds`).
        let secret_py = "API_KEY = \"hardcoded-not-a-real-secret-abcdefgh\"\n";
        for f in audit_content("o/r", "app/config.py", secret_py) {
            assert!(f.effort.is_some(), "{}: effort must be set", f.rule_id);
        }
        for f in audit_content("o/r", ".env", "SECRET=1\n") {
            assert!(
                f.effort.is_some(),
                "{}: effort must be set (path-based)",
                f.rule_id
            );
        }
    }

    // ── classify_secret_kind ─────────────────────────────────────────────────────

    // W4 (2026-09-30): every `classify_secret_kind` value is now a BARE noun phrase (no
    // leading "a"/"an") — see that function's doc comment. The article is supplied either by
    // the authored template's own fixed adjective phrase ("a live <secret-kind>") or, where the
    // template has nothing of its own to supply one, dynamically via `<a:secret-kind>`
    // (`report_export::indefinite_article`). A bare value here can never double an article a
    // template already provides.

    #[test]
    fn classifies_known_vendor_token_shapes_by_prefix() {
        assert_eq!(
            classify_secret_kind(
                "SEC-NO-VENDOR-TOKEN-1",
                concat!("key = \"AK", "IAABCDEFGHIJKLMNOP\""),
                "a.py"
            ),
            "AWS access key"
        );
        assert_eq!(
            classify_secret_kind(
                "SEC-NO-VENDOR-TOKEN-1",
                concat!("token = \"sk_li", "ve_abcdefghijklmnopqrstuvwx\""),
                "a.py"
            ),
            "live Stripe secret key"
        );
        assert_eq!(
            classify_secret_kind(
                "SEC-NO-VENDOR-TOKEN-1",
                concat!("key = \"sb_sec", "ret_abcdef123456\""),
                "a.py"
            ),
            "Supabase secret key"
        );
        assert_eq!(
            classify_secret_kind("SEC-NO-VENDOR-TOKEN-1", "nothing recognizable here", "a.py"),
            "vendor credential token",
            "an unrecognized shape must still get an honest generic label, never panic"
        );
    }

    #[test]
    fn classifies_secret_file_kind_by_name_and_extension() {
        assert_eq!(
            classify_secret_kind("SEC-NO-SECRET-FILE-1", "", ".env"),
            "live `.env` file"
        );
        assert_eq!(
            classify_secret_kind("SEC-NO-SECRET-FILE-1", "", "certs/prod.pem"),
            "private-key file"
        );
        assert_eq!(
            classify_secret_kind("SEC-NO-SECRET-FILE-1", "", "id_rsa"),
            "SSH private key"
        );
    }

    #[test]
    fn classifies_private_key_kind_from_the_pem_header() {
        assert_eq!(
            classify_secret_kind(
                "SEC-NO-PRIVATE-KEY-1",
                concat!("-----BEGIN OPENSSH PRIV", "ATE KEY-----"),
                "a.pem"
            ),
            "OpenSSH private key"
        );
        assert_eq!(
            classify_secret_kind(
                "SEC-NO-PRIVATE-KEY-1",
                concat!("-----BEGIN RSA PRIV", "ATE KEY-----"),
                "a.pem"
            ),
            "private key"
        );
    }

    // ── gitignore coverage (via enrich_secret_context / audit_files) ────────────

    #[test]
    fn committed_secret_file_not_covered_by_gitignore_is_flagged_as_such() {
        let files = vec![
            (".gitignore".to_string(), "node_modules/\n".to_string()),
            (".env".to_string(), "SERVICE_ROLE_KEY=abc\n".to_string()),
        ];
        let findings = audit_files("o/r", &files);
        let f = findings
            .iter()
            .find(|f| f.rule_id == "SEC-NO-SECRET-FILE-1" && f.path == ".env")
            .expect("SEC-NO-SECRET-FILE-1 must fire on a real committed .env");
        assert_eq!(
            f.captures.get("gitignore-status").map(String::as_str),
            Some("not covered by any `.gitignore` rule in this repo")
        );
        assert_eq!(
            f.captures.get("secret-kind").map(String::as_str),
            Some("live `.env` file")
        );
    }

    #[test]
    fn committed_secret_file_already_gitignored_is_flagged_as_such() {
        // The highest-value case: `.env` WAS committed, and someone later added it to
        // `.gitignore` without ever removing it from the index — the file is still tracked
        // (and still scanned; see `onboard::files::read_local_repo_files`'s `git ls-files`
        // union), and the fix must say so rather than implying `.gitignore` will save it.
        let files = vec![
            (".gitignore".to_string(), ".env\n".to_string()),
            (".env".to_string(), "SERVICE_ROLE_KEY=abc\n".to_string()),
        ];
        let findings = audit_files("o/r", &files);
        let f = findings
            .iter()
            .find(|f| f.rule_id == "SEC-NO-SECRET-FILE-1" && f.path == ".env")
            .expect("SEC-NO-SECRET-FILE-1 must fire even when later gitignored");
        let status = f
            .captures
            .get("gitignore-status")
            .expect("gitignore-status must be set");
        assert!(
            status.contains("already listed"),
            "expected the already-ignored phrasing, got: {status:?}"
        );
    }

    #[test]
    fn structural_rules_never_get_secret_shaped_captures() {
        // ARCH-NO-SECRETS-IN-URL-1 has no "kind of secret" to name — enrichment must leave it
        // alone rather than inventing a nonsense classification.
        let files = vec![(
            "a.py".to_string(),
            "url = f\"https://api.example.com/x?api_key={key}\"\n".to_string(),
        )];
        let findings = audit_files("o/r", &files);
        let f = findings
            .iter()
            .find(|f| f.rule_id == "ARCH-NO-SECRETS-IN-URL-1")
            .expect("ARCH-NO-SECRETS-IN-URL-1 must fire");
        assert!(!f.captures.contains_key("secret-kind"));
        assert!(!f.captures.contains_key("gitignore-status"));
    }

    fn firebase_key() -> String {
        format!(
            "AIza{}",
            camerata_secrets::fixtures::body(
                35,
                "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
                77
            )
        )
    }

    /// The Firebase web `apiKey` is public by design: it must not produce a critical floor row in
    /// any of the five places Firebase puts it (item 24, the apiKey twin).
    #[test]
    fn a_firebase_web_config_in_client_code_produces_no_floor_finding() {
        let key = firebase_key();
        let files: Vec<(String, String)> = vec![
            (
                "src/firebase.ts".into(),
                format!(
                    "export const firebaseConfig = {{\n  apiKey: \"{key}\",\n  authDomain: \"x.firebaseapp.com\",\n  projectId: \"x\",\n  appId: \"1:2:web:3\"\n}};\n"
                ),
            ),
            (
                "lib/firebase_options.dart".into(),
                format!(
                    "static const FirebaseOptions web = FirebaseOptions(\n  apiKey: '{key}',\n  appId: '1:2:web:3',\n  messagingSenderId: '1',\n  projectId: 'x',\n);\n"
                ),
            ),
            (
                "android/app/google-services.json".into(),
                format!(
                    "{{\n  \"project_info\": {{ \"project_id\": \"x\" }},\n  \"client\": [{{\n    \"client_info\": {{ \"mobilesdk_app_id\": \"1:2:android:3\" }},\n    \"api_key\": [{{ \"current_key\": \"{key}\" }}]\n  }}]\n}}\n"
                ),
            ),
            (
                "ios/Runner/GoogleService-Info.plist".into(),
                format!(
                    "<dict>\n\t<key>API_KEY</key>\n\t<string>{key}</string>\n\t<key>GOOGLE_APP_ID</key>\n\t<string>1:2:ios:3</string>\n\t<key>PROJECT_ID</key>\n\t<string>x</string>\n</dict>\n"
                ),
            ),
            // `.env` itself is a secret-file finding of its own; the example file isolates the key.
            // A Firebase-named key needs a Firebase sibling beside it, as a real `.env` has.
            (
                ".env.example".into(),
                format!("VITE_FIREBASE_API_KEY={key}\nVITE_FIREBASE_PROJECT_ID=x\n"),
            ),
        ];
        let findings = audit_files("o/r", &files);
        let sec: Vec<_> = findings
            .iter()
            .filter(|f| f.rule_id.starts_with("SEC-"))
            .collect();
        assert!(sec.is_empty(), "{sec:#?}");
    }

    /// The floor is unchanged for a Google key outside a Firebase configuration (owner decision
    /// 2026-10-25: it keeps today's critical finding).
    #[test]
    fn a_google_key_outside_a_firebase_config_keeps_the_critical_floor_finding() {
        let files = vec![(
            "src/maps.ts".to_string(),
            format!("export const MAPS_KEY = \"{}\";\n", firebase_key()),
        )];
        let findings = audit_files("o/r", &files);
        let hit = findings
            .iter()
            .find(|f| f.rule_id == "SEC-NO-VENDOR-TOKEN-1")
            .expect("a bare Google key is still a floor finding");
        assert_eq!(hit.severity, "critical");
    }
}

#[cfg(test)]
mod hold_scope_tests {
    use super::*;
    use camerata_secrets::fixtures::body;

    fn uuid() -> String {
        [
            body(8, "0123456789abcdef", 41),
            body(4, "0123456789abcdef", 42),
            body(4, "0123456789abcdef", 43),
            body(4, "0123456789abcdef", 44),
            body(12, "0123456789abcdef", 45),
        ]
        .join("-")
    }

    fn secret_rows(rows: &[Finding]) -> Vec<&Finding> {
        rows.iter()
            .filter(|f| f.rule_id == "SEC-NO-HARDCODED-SECRETS-1")
            .collect()
    }

    #[test]
    fn a_spring_swagger_section_is_not_an_api_description() {
        let id = uuid();
        let yml = format!("swagger:\n  enabled: true\nservice:\n  token: {id}\n");
        let rows = audit_content("r", "src/main/resources/application.yml", &yml);
        let rows = secret_rows(&rows);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].severity, "critical");
        // A versioned key does make it one.
        let spec = format!("swagger: \"2.0\"\nexample:\n  token: {id}\n");
        let found = audit_content("r", "docs/api/spec.yaml", &spec);
        assert_eq!(secret_rows(&found)[0].severity, "low");
    }

    #[test]
    fn a_uuid_on_a_token_id_field_is_held_at_low_not_removed() {
        let id = uuid();
        let rows = audit_content("r", "config/service.yaml", &format!("token_id: {id}\n"));
        let rows = secret_rows(&rows);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].severity, "low");
        assert!(rows[0].needs_review);
        // The name without `_id` stays urgent.
        let rows = audit_content("r", "config/service.yaml", &format!("token: {id}\n"));
        assert_eq!(secret_rows(&rows)[0].severity, "critical");
    }

    #[test]
    fn a_secret_word_in_a_key_id_name_keeps_it_critical() {
        let id = uuid();
        for name in ["key_secret_id", "api_key_secret_id"] {
            let rows = audit_content("r", "config/service.yaml", &format!("{name}: {id}\n"));
            let rows = secret_rows(&rows);
            assert_eq!(rows.len(), 1, "{name}");
            assert_eq!(rows[0].severity, "critical", "{name}");
            assert!(!rows[0].needs_review, "{name}");
        }
        let rows = audit_content("r", "config/service.yaml", &format!("token_id: {id}\n"));
        let rows = secret_rows(&rows);
        assert_eq!(rows[0].severity, "low");
        assert!(rows[0].needs_review);
    }

    #[test]
    fn a_uuid_on_a_secret_id_field_stays_critical() {
        let id = uuid();
        for name in ["secret_id", "client_secret_id"] {
            let rows = audit_content("r", "config/service.yaml", &format!("{name}: {id}\n"));
            let rows = secret_rows(&rows);
            assert_eq!(rows.len(), 1, "{name}");
            assert_eq!(rows[0].severity, "critical", "{name}");
        }
        let rows = audit_content("r", "config/service.yaml", &format!("token_id: {id}\n"));
        assert_eq!(secret_rows(&rows)[0].severity, "low");
    }

    /// Only the secret-shaped rules run over text that is not read for the inspection: a line that
    /// breaks a non-secret floor rule gives no finding there, though the full floor reports it.
    #[test]
    fn the_secret_pass_runs_no_other_floor_rule() {
        let content = "const agent = { rejectUnauthorized: false };\n";
        let full = audit_content("o/r", "lib/a.js", content);
        assert!(
            full.iter().any(|f| f.rule_id == "SEC-NO-DISABLED-TLS-1"),
            "precondition: the full floor reports it: {full:?}"
        );
        let secret_only =
            audit_long_line_secrets("o/r", &[("lib/a.js".to_string(), content.to_string())], &[]);
        assert!(secret_only.is_empty(), "{secret_only:?}");
    }

    /// The snippet of a hit on a long line is a window around the (masked) secret, not the first
    /// 160 characters of the line: a key past character 5,000 is still shown, masked, and the
    /// finding's line locates it.
    #[test]
    fn the_snippet_of_a_hit_on_a_long_line_shows_the_masked_key() {
        let token = "ghp_0123456789012345678901234567890123456";
        let line = format!(
            "{}var t=\"{token}\";{}",
            "x".repeat(5_000),
            "y".repeat(5_000)
        );
        let content = format!("var first = 1;\n{line}\n");
        let found = audit_content("o/r", "lib/wide.js", &content);
        let hit = found
            .iter()
            .find(|f| f.rule_id == "SEC-NO-VENDOR-TOKEN-1")
            .expect("a vendor token finding");
        assert_eq!(hit.line, 2, "the line locates it");
        let masked = super::super::redact::redact_visible_for_client(token).into_owned();
        assert_ne!(masked, token);
        assert!(hit.snippet.contains(&masked), "snippet: {}", hit.snippet);
        assert!(!hit.snippet.contains(token));
        assert!(hit.snippet.chars().count() <= 160);
        // A short line is unchanged.
        let short = audit_content("o/r", "a.js", &format!("var t=\"{token}\";\n"));
        assert!(
            short[0].snippet.starts_with("var t="),
            "{}",
            short[0].snippet
        );
    }

    /// A wallet key known only from the line above it (#856 story 3), on a line longer than the
    /// snippet: its row is the key's line, its snippet the masked form and never the value.
    #[test]
    fn a_wallet_key_on_a_long_line_named_by_the_line_above_is_masked_in_its_snippet() {
        let key = camerata_secrets::fixtures::wallet_hex_key(74);
        let content = format!(
            "const signerWallet = {{\n  k: \"{key}\", pad: \"{}\"\n}};\n",
            "y".repeat(5_000)
        );
        let found = audit_content("o/r", "src/payout.ts", &content);
        let hit = found
            .iter()
            .find(|f| f.rule_id == "SEC-NO-HARDCODED-SECRETS-1")
            .expect("a hardcoded secret finding");
        assert_eq!(hit.line, 2, "the line locates it");
        assert!(
            hit.snippet
                .contains("(64 hex chars, private signing material)"),
            "the masked form is in the snippet"
        );
        assert!(
            !hit.snippet.contains(&key[2..]),
            "the key is in the snippet"
        );
        assert!(hit.snippet.chars().count() <= 160);
    }

    /// A row of a floor rule that is NOT secret-shaped, on the line of a wallet key whose wallet
    /// word is on the line above (#856 story 3, review round 2): its snippet is cut from the file
    /// redacted as a whole too, so the key never shows in it.
    #[test]
    fn a_non_secret_row_on_a_key_line_named_by_the_line_above_shows_no_key() {
        let key = camerata_secrets::fixtures::wallet_hex_key(430);
        let content = format!(
            "// payout signer\nconst agent = {{ rejectUnauthorized: false, k: \"{key}\" }};\n"
        );
        let found = audit_content("o/r", "lib/payout.js", &content);
        let tls = found
            .iter()
            .find(|f| f.rule_id == "SEC-NO-DISABLED-TLS-1")
            .expect("the disabled TLS row");
        assert_eq!(tls.line, 2);
        assert!(
            !tls.snippet.contains(&key[2..]),
            "the key is in the snippet"
        );
        assert!(
            tls.snippet.contains("rejectUnauthorized"),
            "the head of the line is still shown"
        );
        for f in &found {
            assert!(!f.snippet.contains(&key[2..]), "{}", f.rule_id);
        }
    }
}

#[cfg(test)]
mod docs_secret_tests {
    use super::*;

    /// V1 item 32: the floor runs over admitted documents. A key pasted into a README is a
    /// finding, masked; the placeholders a docs page shows stay twins and are no finding.
    #[test]
    fn a_key_pasted_into_a_readme_is_flagged_and_masked() {
        let key = "ghp_0123456789012345678901234567890123456";
        let readme = format!("# Setup\n\nExport your token:\n\n    GITHUB_TOKEN={key}\n");
        let findings = audit_files("o/r", &[("README.md".to_string(), readme)]);
        assert!(!findings.is_empty(), "the README key must be a finding");
        for f in &findings {
            assert_eq!(f.path, "README.md");
            assert!(!format!("{f:?}").contains(key), "masked: {f:?}");
        }
    }

    #[test]
    fn a_docs_placeholder_in_a_readme_stays_a_twin_and_is_no_finding() {
        let readme = "# Setup\n\n    GITHUB_TOKEN=ghp_your_token_here\n    ANTHROPIC_API_KEY=<your-api-key>\n";
        let findings = audit_files("o/r", &[("README.md".to_string(), readme.to_string())]);
        assert!(findings.is_empty(), "{findings:#?}");
        // The labeled twin is not masked on its way to the model either: the model sees the
        // placeholder as written, so it cannot mistake a masked value for a real one.
        let model = crate::onboard::redact::files_for_model_with(
            &[("README.md".to_string(), readme.to_string())],
            true,
        );
        assert_eq!(model[0].1, readme, "the placeholder stays as written");
    }

    #[test]
    fn a_clean_doc_and_a_clean_stylesheet_produce_no_row() {
        let files = vec![
            (
                "docs/guide.md".to_string(),
                "# Guide\n\nRun `make test`. See the API reference.\n".to_string(),
            ),
            (
                "styles/site.css".to_string(),
                "body { color: #333; background: url(\"/img/bg.png\"); }\n".to_string(),
            ),
        ];
        assert!(audit_files("o/r", &files).is_empty());
    }
}
