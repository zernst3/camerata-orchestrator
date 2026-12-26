use super::*;

// ─── output parsers (pure, fixture-tested) ───────────────────────────────────

/// Severity normalized to the `Finding.severity` vocabulary (`high`/`medium`/
/// `low`/`info`), from a tool's own severity string. Conservative default:
/// `medium` (a preview is advisory; don't over- or under-state it).
/// W24 — normalise a tool's raw level, then cap it by what that tool's severity MEANS.
///
/// `norm_severity` maps "error" to `high`. For Semgrep that is correct: it is a security
/// scanner and its error level is a security judgement. For a STYLE LINTER it is not —
/// ESLint and Clippy "error" means the project chose to fail its build on that lint, which
/// is a strictness preference and says nothing about exploitability.
///
/// The 2026-10-18 hearth export shipped 31 ESLint preview rows at HIGH, outranking every
/// planted security finding in the queue. The rules were `no-non-null-assertion`,
/// `no-explicit-any`, `react-hooks/exhaustive-deps` and `no-console` — all real code-quality
/// signals, none of them a HIGH, and all of them sitting above a live exposure.
///
/// Ruff and Semgrep are deliberately NOT capped. Semgrep is a security scanner outright, and
/// Ruff carries the bandit-derived S-prefix family (S608 hardcoded SQL and friends), so
/// neither is a pure style linter and a blanket cap would bury real security findings. The
/// line is drawn on what the tool's severity is ABOUT, not on whether it is a "linter".
fn capped_preview_severity(tool: ScanTool, raw: &str) -> String {
    let normalised = norm_severity(raw);
    match tool {
        ScanTool::Eslint | ScanTool::Clippy if normalised == "high" => "medium".to_string(),
        _ => normalised,
    }
}

fn norm_severity(s: &str) -> String {
    match s.trim().to_ascii_lowercase().as_str() {
        "error" | "high" | "critical" | "blocker" => "high",
        "warning" | "warn" | "medium" | "moderate" => "medium",
        "note" | "info" | "information" | "low" | "hint" => "low",
        _ => "medium",
    }
    .to_string()
}

/// Normalize a raw semgrep rule id emitted by `semgrep --sarif` into the clean,
/// portable id stored in security.yml.
///
/// When semgrep is invoked with an absolute `--config` path (as Camerata does when
/// scanning an external repository), it prefixes every rule id with the config path,
/// dotted. For example, scanning `/repos/myrepo` with
/// `--config /Users/auditor/camerata/tooling/semgrep-rules` produces:
///
/// ```text
/// Users.alice.camerata.tooling.semgrep-rules.camerata.security.sql-string-concat-rust
/// ```
///
/// The portable id we register in `finding_security_category` and display in the UI is
/// `camerata.security.sql-string-concat-rust` — the suffix starting at `camerata.security.`.
///
/// This function strips the path prefix: if the raw id contains the sentinel
/// `camerata.security.` it returns everything from that sentinel onward. Otherwise the id
/// is returned unchanged (non-Camerata semgrep rules, already-clean ids).
///
/// # Examples (as unit tests — see `#[cfg(test)]` block below)
///
/// - `"Users.alice.camerata.tooling.semgrep-rules.camerata.security.sql-string-concat-rust"`
///   → `"camerata.security.sql-string-concat-rust"`
/// - `"camerata.security.hardcoded-secret"` → unchanged
/// - `"python.lang.security.audit.exec-detected"` → unchanged
pub fn normalize_semgrep_rule_id(raw: &str) -> String {
    const SENTINEL: &str = "camerata.security.";
    if let Some(pos) = raw.find(SENTINEL) {
        raw[pos..].to_string()
    } else {
        raw.to_string()
    }
}

/// Parse a SARIF 2.x document (semgrep `--sarif`, eslint via a SARIF formatter)
/// into preview [`Finding`]s. SARIF is the preferred format: stable rule ids in
/// `result.ruleId`, location in `physicalLocation.region.startLine`.
///
/// Best-effort: a malformed doc yields `Ok(vec![])` from the caller's view (we
/// return `Err` only on unparseable JSON, which the caller turns into a note).
pub fn parse_sarif(repo: &str, tool: ScanTool, json: &str) -> anyhow::Result<Vec<Finding>> {
    let v: serde_json::Value = serde_json::from_str(json)?;
    let mut out = Vec::new();
    let Some(runs) = v.get("runs").and_then(|r| r.as_array()) else {
        return Ok(out);
    };
    for run in runs {
        let Some(results) = run.get("results").and_then(|r| r.as_array()) else {
            continue;
        };
        for res in results {
            let rule_id_raw = res
                .get("ruleId")
                .and_then(|r| r.as_str())
                .unwrap_or("(unknown)");
            // Semgrep prefixes rule ids with the (absolute) --config path when
            // the config is given as an absolute directory.  Strip the prefix so
            // the stored id is always the clean portable form
            // (`camerata.security.<name>`). Non-semgrep tools and already-clean
            // ids are returned unchanged.
            let rule_id = if matches!(tool, ScanTool::Semgrep) {
                normalize_semgrep_rule_id(rule_id_raw)
            } else {
                rule_id_raw.to_string()
            };
            let message = res
                .get("message")
                .and_then(|m| m.get("text"))
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string();
            let level = res
                .get("level")
                .and_then(|l| l.as_str())
                .unwrap_or("warning");
            // First physical location.
            let (path, line) = res
                .get("locations")
                .and_then(|l| l.as_array())
                .and_then(|a| a.first())
                .and_then(|loc| loc.get("physicalLocation"))
                .map(|pl| {
                    let path = pl
                        .get("artifactLocation")
                        .and_then(|al| al.get("uri"))
                        .and_then(|u| u.as_str())
                        .unwrap_or(crate::onboard::placeholder_paths::REPO_PATH)
                        .to_string();
                    let line = pl
                        .get("region")
                        .and_then(|r| r.get("startLine"))
                        .and_then(|n| n.as_u64())
                        .unwrap_or(0) as usize;
                    (path, line)
                })
                .unwrap_or_else(|| (crate::onboard::placeholder_paths::REPO_PATH.to_string(), 0));
            out.push(preview_finding(
                repo, tool, &path, line, &rule_id, level, &message,
            ));
        }
    }
    Ok(out)
}

/// How many files eslint reported, and how many of them it could not PARSE —
/// returned alongside the findings by [`parse_eslint_json`] so the caller can tell
/// "ran and found nothing" apart from "ran, but could not read a single file".
///
/// The second case is a real silent-degradation shape: with the TypeScript parser
/// missing (see `assets/eslint/camerata.config.mjs`'s note 2 for the path bug that
/// caused exactly this), eslint happily processes every `.ts` file and reports a
/// `fatal` parse error for each, with ZERO rule findings. Exit status, stdout
/// validity and finding count are all indistinguishable from a genuinely clean
/// TypeScript repo. Counting it is the only way to notice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EslintRunShape {
    pub files_reported: usize,
    pub files_unparseable: usize,
}

impl EslintRunShape {
    /// `true` when eslint reported at least one file and could not parse ANY of
    /// them — the "ran but read nothing" shape described on the struct. A run with
    /// zero files reported is NOT this shape (that is an ordinary "no matching
    /// files", already disclosed elsewhere).
    pub fn read_nothing(&self) -> bool {
        self.files_reported > 0 && self.files_unparseable == self.files_reported
    }
}

/// The tool's own fix word recorded on a row: whether the tool offered a fix its auto-fix
/// applies, except that a linter's security check is never tool-fixable, even when the tool
/// offered a safe fix.
fn tool_fixable_word(tool: ScanTool, rule_id: &str, offered: bool) -> Option<bool> {
    Some(offered && !crate::lint_rule_is_security(tool.name(), rule_id))
}

/// Parse `eslint --format json` into preview [`Finding`]s.
///
/// # Why the BUILT-IN json formatter and not SARIF (W6 / C11)
///
/// The eslint arm used to request `--format @microsoft/eslint-formatter-sarif` and
/// feed the result to [`parse_sarif`]. That formatter is an npm package, and eslint
/// resolves a non-built-in `--format` name relative to its own **cwd** — which, for
/// a scan, is the SCANNED REPO, not Camerata's provisioned tooling workspace where
/// the package actually lives. Resolution therefore failed on every repo, eslint
/// fell back to its built-in formatter directory, the import failed there too, and
/// it exited 2 having written the explanation to stderr and NOTHING to stdout. The
/// resulting `serde_json` error — `EOF while parsing a value at line 1 column 0` —
/// is the C11 symptom, and it was never an eslint-config problem at all.
///
/// `json` is one of eslint's BUILT-IN formatters, shipped inside the eslint package
/// itself. It needs no module resolution from any cwd, so the entire failure class
/// is gone rather than worked around. It also carries two things SARIF drops: the
/// per-file `fatal` flag (see [`EslintRunShape`]) and the full file list, including
/// files with no findings.
///
/// Shape: a flat array of per-file objects, `{ filePath, messages: [ { ruleId,
/// severity, message, line } ] }`, where `severity` is `2` (error) or `1` (warning)
/// and a `ruleId` of `null` marks a message eslint produced on its own behalf (a
/// parse error, or an unused-disable-directive report) rather than a rule firing.
/// Those are counted, never emitted as findings — a parse error is not a finding
/// about the client's code, and attributing one to a rule id would be a fabrication.
pub fn parse_eslint_json(repo: &str, json: &str) -> anyhow::Result<(Vec<Finding>, EslintRunShape)> {
    let v: serde_json::Value = serde_json::from_str(json)?;
    let mut out = Vec::new();
    let mut shape = EslintRunShape::default();
    let Some(files) = v.as_array() else {
        return Ok((out, shape));
    };
    for file in files {
        shape.files_reported += 1;
        let path = file
            .get("filePath")
            .and_then(|p| p.as_str())
            .unwrap_or(crate::onboard::placeholder_paths::REPO_PATH);
        let messages = file
            .get("messages")
            .and_then(|m| m.as_array())
            .map(|a| a.as_slice())
            .unwrap_or(&[]);
        let mut fatal_here = false;
        for msg in messages {
            // `fatal: true` is eslint's own parse failure for this file.
            if msg.get("fatal").and_then(|f| f.as_bool()).unwrap_or(false) {
                fatal_here = true;
                continue;
            }
            // A null/absent ruleId is eslint speaking for itself, not a rule
            // finding — never fabricate a rule id for it.
            let Some(rule_id) = msg.get("ruleId").and_then(|r| r.as_str()) else {
                continue;
            };
            let severity = match msg.get("severity").and_then(|s| s.as_u64()) {
                Some(2) => "error",
                Some(1) => "warning",
                _ => "warning",
            };
            let message = msg
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("")
                .to_string();
            let line = msg.get("line").and_then(|l| l.as_u64()).unwrap_or(0) as usize;
            let mut finding = preview_finding(
                repo,
                ScanTool::Eslint,
                path,
                line,
                rule_id,
                severity,
                &message,
            );
            // ESLint's own `fix` object is the fix `--fix` applies; a suggestion alone is not.
            finding.tool_fixable = tool_fixable_word(
                ScanTool::Eslint,
                rule_id,
                msg.get("fix").is_some_and(|f| f.is_object()),
            );
            out.push(finding);
        }
        if fatal_here {
            shape.files_unparseable += 1;
        }
    }
    Ok((out, shape))
}

/// Every file eslint read, as it names them (absolute paths), with or without a message.
pub(super) fn eslint_file_paths(json: &str) -> Vec<String> {
    let files: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    files
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f.get("filePath")?.as_str().map(str::to_string))
        .collect()
}

/// Parse `ruff check --output-format json` into preview [`Finding`]s. Ruff emits a
/// flat JSON array of diagnostics: `code`, `message`, `filename`, `location.row`.
pub fn parse_ruff_json(repo: &str, json: &str) -> anyhow::Result<Vec<Finding>> {
    let v: serde_json::Value = serde_json::from_str(json)?;
    let mut out = Vec::new();
    let Some(arr) = v.as_array() else {
        return Ok(out);
    };
    for d in arr {
        let code = d.get("code").and_then(|c| c.as_str()).unwrap_or("(ruff)");
        let message = d.get("message").and_then(|m| m.as_str()).unwrap_or("");
        let path = d
            .get("filename")
            .and_then(|f| f.as_str())
            .unwrap_or(crate::onboard::placeholder_paths::REPO_PATH);
        let line = d
            .get("location")
            .and_then(|l| l.get("row"))
            .and_then(|r| r.as_u64())
            .unwrap_or(0) as usize;
        // Ruff's `S*` (flake8-bandit) are security; treat as medium by default —
        // the preview is advisory, severity is indicative.
        let mut finding =
            preview_finding(repo, ScanTool::Ruff, path, line, code, "medium", message);
        // `ruff check --fix` applies only the fixes Ruff marks safe.
        finding.tool_fixable = tool_fixable_word(
            ScanTool::Ruff,
            code,
            d.get("fix")
                .and_then(|fix| fix.get("applicability"))
                .and_then(|a| a.as_str())
                .is_some_and(|a| a.eq_ignore_ascii_case("safe")),
        );
        out.push(finding);
    }
    Ok(out)
}

/// Whether a rustc diagnostic message carries a suggestion marked `MachineApplicable` with a
/// replacement text, in its own spans or in any child diagnostic's spans.
fn has_machine_applicable_suggestion(msg: &serde_json::Value) -> bool {
    let span_is_machine_applicable = |span: &serde_json::Value| {
        span.get("suggestion_applicability")
            .and_then(|a| a.as_str())
            == Some("MachineApplicable")
            && span
                .get("suggested_replacement")
                .and_then(|r| r.as_str())
                .is_some()
    };
    if msg
        .get("spans")
        .and_then(|s| s.as_array())
        .is_some_and(|spans| spans.iter().any(span_is_machine_applicable))
    {
        return true;
    }
    msg.get("children")
        .and_then(|c| c.as_array())
        .is_some_and(|children| children.iter().any(has_machine_applicable_suggestion))
}

/// Parse `cargo clippy --message-format=json` into preview [`Finding`]s. Clippy
/// emits NDJSON (one JSON object per line); the relevant ones are
/// `{"reason":"compiler-message","message":{...}}` whose `code.code` is the lint
/// id (`clippy::unwrap_used`), with `level` and a primary span.
pub fn parse_clippy_json(repo: &str, ndjson: &str) -> anyhow::Result<Vec<Finding>> {
    let mut out = Vec::new();
    for raw in ndjson.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let v: serde_json::Value = match serde_json::from_str(line) {
            Ok(v) => v,
            // Skip non-JSON lines (cargo prints human status lines too); a single
            // bad line must not abort the whole parse.
            Err(_) => continue,
        };
        if v.get("reason").and_then(|r| r.as_str()) != Some("compiler-message") {
            continue;
        }
        let Some(msg) = v.get("message") else {
            continue;
        };
        let code = msg
            .get("code")
            .and_then(|c| c.get("code"))
            .and_then(|c| c.as_str());
        // Only surface lints with a code (skip codeless notes/help).
        let Some(code) = code else { continue };
        let level = msg
            .get("level")
            .and_then(|l| l.as_str())
            .unwrap_or("warning");
        let text = msg
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("")
            .to_string();
        // The primary span (is_primary) carries the file + line.
        let (path, line_no) = msg
            .get("spans")
            .and_then(|s| s.as_array())
            .and_then(|spans| {
                spans
                    .iter()
                    .find(|s| {
                        s.get("is_primary")
                            .and_then(|p| p.as_bool())
                            .unwrap_or(false)
                    })
                    .or_else(|| spans.first())
            })
            .map(|sp| {
                let path = sp
                    .get("file_name")
                    .and_then(|f| f.as_str())
                    .unwrap_or(crate::onboard::placeholder_paths::REPO_PATH)
                    .to_string();
                let line = sp.get("line_start").and_then(|n| n.as_u64()).unwrap_or(0) as usize;
                (path, line)
            })
            .unwrap_or_else(|| (crate::onboard::placeholder_paths::REPO_PATH.to_string(), 0));
        let mut finding =
            preview_finding(repo, ScanTool::Clippy, &path, line_no, code, level, &text);
        // `cargo clippy --fix` applies only a suggestion rustc marks machine applicable.
        finding.tool_fixable = tool_fixable_word(
            ScanTool::Clippy,
            code,
            has_machine_applicable_suggestion(msg),
        );
        out.push(finding);
    }
    Ok(out)
}

/// `message` with a full stop, when it does not end a sentence itself.
fn as_a_sentence(message: &str) -> String {
    let message = message.trim_end();
    if message.ends_with(['.', '!', '?']) {
        message.to_string()
    } else {
        format!("{message}.")
    }
}

/// Build one preview [`Finding`] with the shared shape: `preview = true`, the
/// tool recorded, a snippet that names the tool/rule honestly, and a client-readable
/// detail (never internal gate vocabulary) so it is honest wherever it surfaces.
///
/// `status`: `active`. That a row came from a tool in preview is carried by `preview = true`
/// (and `preview_tool`), never by the status word, so a preview row can not read as "a prior
/// run accepted this into a baseline". Consumers that tally enforced against not enforced read
/// `preview`. `report_export::classify` also refuses `BaselineAccepted` for a preview row.
pub(super) fn preview_finding(
    repo: &str,
    tool: ScanTool,
    path: &str,
    line: usize,
    rule_id: &str,
    severity: &str,
    message: &str,
) -> Finding {
    let tool_name = tool.name();
    // W24 — the ONE place a preview row's severity is decided, normalisation and tool cap
    // together. It used to be `norm_severity` applied at each of the three parser call
    // sites, which left no single point that knew both the raw level AND which tool produced
    // it; the cap below needs both.
    let severity = capped_preview_severity(tool, severity);
    let severity = severity.as_str();
    let detail = if message.is_empty() {
        format!(
            "Found by {tool_name} during this inspection: {}.",
            crate::client_text::plain_rule_name(rule_id)
        )
    } else {
        // Who found it is the row's `preview_tool`, which the Source column prints.
        as_a_sentence(&crate::client_text::without_engine_words(message))
    };
    let mut finding = Finding {
        repo: repo.to_string(),
        path: path.to_string(),
        line,
        rule_id: rule_id.to_string(),
        severity: severity.to_string(),
        snippet: crate::onboard::redact::snippet_from_line(message, 160),
        detail,
        // The row's `preview` field (the Source column in the workbook) says it came from a
        // tool in preview; the status is the plain word and never a baseline claim.
        status: crate::finding_status::ACTIVE.to_string(),
        preview: true,
        preview_tool: Some(tool.name().to_string()),
        // A5.6: an external tool's reported violation is an objective fault.
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..Finding::default()
    };
    // semgrep and eslint messages interpolate the matched text, which can be a secret literal.
    crate::onboard::redact::redact_finding(&mut finding);
    finding
}

// ─── repo-scope filter ───────────────────────────────────────────────────────

/// Return `true` when `finding_path` belongs to the scanned repo's OWN source
/// tree and should be included in the preview results.  Return `false` to DROP
/// the finding.
///
/// Rules (applied in order; first match wins):
///
/// 1. **Special / synthetic placeholder** — paths like `"(repo)"` or
///    `"(scan preview)"` that our own parsers inject when no real path was
///    present are always kept.
/// 2. **Relative path** — resolved against `repo_root`.  A linter that runs
///    with `current_dir = repo_root` emits repo-relative paths, so any
///    relative path is by definition inside the repo. Kept (subject to the
///    generated-file rules below).
/// 3. **Absolute outside the repo** — dropped.  Covers `/rustc/<hash>/…`,
///    `~/.cargo/…`, `~/.rustup/…`, `/usr/…`, and any other system path.
/// 4. **Build output** — `<repo_root>/target/` (Cargo), dropped.
/// 5. **Generated files** — any path component matching `out` directly under
///    a `build/…` segment (Cargo `OUT_DIR` pattern), or a file whose name
///    ends with `_generated.rs` / `.generated.<ext>`, dropped.
/// 6. **Bundled dist** — paths containing `/dist/` or `/dist-server/`
///    components (bundled JS/CSS, server bundles), dropped.
/// 7. Everything else within the repo: kept.
///
/// Rewrite an external tool's reported path to be REPO-RELATIVE, with forward slashes.
///
/// # The defect this exists to fix (W21)
///
/// External linters are invoked with absolute paths and report absolute paths back. Nothing
/// rewrote them, so every ESLint-preview row shipped the auditor's own filesystem layout to
/// the client. Measured on the 2026-10-18 hearth export: **32 of 237 rows** carried a path
/// like `/Users/auditor/Documents/Repos/client fixtures/hearth/app/admin/page.tsx`, in the
/// PDF and the workbook both. Every one of them was `Preview: eslint`; no other tier leaked.
///
/// Two things are wrong with that beyond untidiness. It tells the client the auditor's
/// username, directory habits and where else their work lives, none of which is theirs to
/// know. And it makes the path useless to them: they cannot open it, search for it, or paste
/// it into their own tooling, because the prefix describes a machine they have no access to.
///
/// [`is_in_repo_scope`] already computed exactly this relative path in order to make its
/// keep/drop decision and then threw it away. This returns it instead.
///
/// A path that is already relative, or that is a synthetic placeholder like `"(repo)"`, or
/// that lies outside `repo_root` (which [`is_in_repo_scope`] drops anyway) is returned
/// unchanged — this function narrows paths, it never invents one.
///
/// Like [`is_in_repo_scope`], it compares real (canonical) paths when the plain prefix does not
/// match ([`relative_to_root`]): on macOS a tool reports `/private/var/...` for a root given as
/// `/var/...`, and a row the scope check keeps must not then carry the auditor's absolute path
/// into the report.
pub fn repo_relative_path(repo_root: &Path, finding_path: &str) -> String {
    if finding_path.starts_with('(') {
        return finding_path.to_string();
    }
    let p = Path::new(finding_path);
    if !p.is_absolute() {
        return finding_path.replace('\\', "/");
    }
    match relative_to_root(p, repo_root) {
        Some(rel) => rel,
        // Outside the repo: left alone deliberately. `is_in_repo_scope` is the component that
        // decides such a row has no business in the results; silently reshaping it here would
        // hide that decision from whoever reads the filter.
        None => finding_path.replace('\\', "/"),
    }
}

/// `path` relative to `root`, forward-slashed: directly, else through the root's real
/// (canonical) path, else through both real paths. `None` when it is not under the root either
/// way.
///
/// Only the last step resolves the path itself, so it applies only when the path reaches the
/// root through a link the root's real path does not share. A link inside the repository met
/// that way comes back as its target's relative path, which is still inside the repository.
pub fn relative_to_root(path: &Path, root: &Path) -> Option<String> {
    let under = |p: &Path, r: &Path| {
        p.strip_prefix(r)
            .ok()
            .map(|rel| rel.to_string_lossy().replace('\\', "/"))
    };
    under(path, root).or_else(|| {
        let root_c = root.canonicalize().ok()?;
        under(path, &root_c).or_else(|| under(&path.canonicalize().ok()?, &root_c))
    })
}

/// Pure and side-effect-free; all filtering decisions are deterministic.
pub fn is_in_repo_scope(repo_root: &Path, finding_path: &str) -> bool {
    // Rule 1: synthetic placeholders — always keep.
    if finding_path.starts_with('(') {
        return true;
    }

    let p = std::path::Path::new(finding_path);

    // Rule 2: relative paths are repo-relative by construction → resolve, then
    // apply the generated-file / dist rules below.
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        repo_root.join(p)
    };

    // Resolve symlinks on BOTH sides before the containment check. A tool (eslint, semgrep)
    // canonicalizes the paths it reports, so on macOS it emits `/private/var/folders/…` while
    // `repo_root` passed in is the symlinked `/var/folders/…` (the OS tempdir, and any repo under
    // a symlinked mount). A raw textual `starts_with` then judges every finding "outside the
    // repo" and drops ALL of them — silently zeroing a tool tier. Compare canonical forms,
    // falling back to the raw path whenever canonicalization fails (a synthetic test path, or a
    // file that no longer exists), so existing behaviour is preserved where there is no symlink.
    let root_c = repo_root
        .canonicalize()
        .unwrap_or_else(|_| repo_root.to_path_buf());
    let abs_c = abs.canonicalize().unwrap_or_else(|_| abs.clone());

    // Rule 3: absolute path outside the repo → drop.
    if !abs_c.starts_with(&root_c) {
        return false;
    }

    // The remainder of the rules apply to the path RELATIVE to repo_root.
    let rel = abs_c.strip_prefix(&root_c).unwrap_or(&abs_c);

    // Rule 4: Cargo build output directory `target/`.
    if rel.starts_with("target") {
        return false;
    }

    // Rules 5 & 6: inspect individual path components and the filename.
    let path_str = rel.to_string_lossy();

    // Rule 5a: Cargo OUT_DIR pattern — `build/<pkg>/out/`.
    // Matches any segment sequence `…/out/…` that sits under a `build/` dir.
    if path_str.contains("/out/") || path_str.starts_with("out/") {
        return false;
    }

    // Rule 5b: generated file by name suffix.
    if let Some(fname) = rel.file_name().and_then(|n| n.to_str()) {
        if fname.ends_with("_generated.rs") {
            return false;
        }
        // `foo.generated.ts`, `foo.generated.js`, etc.
        if let Some(stem) = std::path::Path::new(fname)
            .file_stem()
            .and_then(|s| s.to_str())
        {
            if stem.ends_with(".generated") {
                return false;
            }
        }
    }

    // Rule 6: bundled dist directories.
    if path_str.contains("/dist/")
        || path_str.starts_with("dist/")
        || path_str.contains("/dist-server/")
        || path_str.starts_with("dist-server/")
    {
        return false;
    }

    // Rule 7: within the repo and not excluded → keep.
    true
}
