use super::*;

// ─── tool execution ───────────────────────────────────────────────────────────

/// Execute one tool invocation. Returns `(result_text, Option<denial_message>)`.
///
/// - For `gated_write`: evaluate via the gateway library; if allowed, write the file.
/// - For read tools (`Read`, `Glob`, `Grep`, `LS`): execute directly on the filesystem.
/// - For `delegate` / `fan_out`: only reachable when `orchestrator = true`; dispatched
///   through the gated `run_delegated`/`run_fan_out` primitives (per-model child provider
///   coupling) when an `OrchestratorConfig` (with factory) is attached, else an honest
///   "not configured" message and NO spawn.
/// - For anything else (including `shell`, `Task`, `Write`, `Edit`, `Bash`): deny.
///
/// Phase H2: records one routine `agent_step` governance event per call (when a governance
/// log is wired), plus a `gate_allow`/`gate_deny` event specifically for `gated_write` — the
/// only mutation path this driver has. Fail-soft throughout: a `None` governance log (no
/// `with_governance` call) makes every record a no-op, identical to `AppState::record_governance`.
pub(super) async fn execute_tool(
    driver: &ApiAgentDriver,
    role: &Role,
    inv: &ToolInvocation,
) -> (String, Option<String>) {
    record_agent_step(driver, &inv.name).await;
    match inv.name.as_str() {
        GATED_WRITE => {
            let (text, denial) = execute_gated_write(driver, role, inv);
            match &denial {
                Some(d) => record_gate_deny(driver, d).await,
                None => record_gate_allow(driver, &inv.input).await,
            }
            (text, denial.map(|d| d.message))
        }
        TOOL_READ | TOOL_GLOB | TOOL_GREP | TOOL_LS => {
            let jail = read_jail(driver);
            let result = match inv.name.as_str() {
                TOOL_READ => execute_read(inv, &jail),
                TOOL_GLOB => execute_glob(inv, &jail),
                TOOL_GREP => execute_grep(inv, &jail),
                _ => execute_ls(inv, &jail),
            };
            // `Err` is a refusal by the jail; `Ok` is a read that ran (whatever its text says).
            let allowed = result.is_ok();
            let text = result.unwrap_or_else(|refusal| refusal);
            record_read(driver, &jail, inv, &text, allowed).await;
            (text, None)
        }
        TOOL_DELEGATE if driver.orchestrator => {
            // Native orchestrator delegation. The gate is NOT reimplemented here: we
            // dispatch through the SAME gated `run_delegated` primitive the CLI
            // orchestrator uses. The `OrchestratorConfig` carries a per-model
            // `ServerChildDriverFactory`, so the child resolves to ITS OWN model's
            // provider (Claude CLI / Anthropic API / OpenRouter) — gated_write-only,
            // worktree-jailed, depth-1/non-orchestrator by the factory's contract.
            execute_delegate(driver, inv).await
        }
        TOOL_FAN_OUT if driver.orchestrator => {
            // Native fan-out dispatch through the gated `run_fan_out` primitive, which
            // already enforces the depth guard + per-repo jail + (via `run_delegated`)
            // the gate. Each worker is built per-model via the injected factory.
            execute_fan_out(driver, inv).await
        }
        other => {
            // Any unlisted tool (including shell, Task, Write, Edit, Bash,
            // delegate/fan_out for non-orchestrators) is denied hard.
            let msg = format!(
                "DENIED: tool `{other}` is not in the ApiAgentDriver allowlist. \
                 Only gated_write + read-only tools are permitted."
            );
            (msg.clone(), Some(msg))
        }
    }
}

/// Structured detail behind a `gated_write` denial, carried alongside the plain-text
/// message every caller/test already matches on. `rule_id` is `Some` only for a Layer-1
/// (`evaluate_call`) deny; the size-guard and worktree-jail denials are validation, not a
/// named rule, so they carry `None` there and the readable `reason` alone.
pub(super) struct GateDenial {
    /// The exact text handed back to the model as the tool result (and, historically, what
    /// callers matched on via `Option<String>`).
    message: String,
    /// The Layer-1 rule id, when the denial came from `evaluate_call`.
    rule_id: Option<String>,
    /// Human-readable reason, independent of the tool-facing `message` wording.
    reason: String,
    /// The write path in question, when known at the point of denial.
    path: Option<String>,
}

/// Record one routine `agent_step` info event: one per tool call, not per token or per
/// provider turn (LIFECYCLE-tasteful — see module docs). No-op when no governance log is
/// wired.
async fn record_agent_step(driver: &ApiAgentDriver, tool_name: &str) {
    let (Some(log), Some(run_id)) = (driver.governance_log.as_ref(), driver.run_id.as_ref()) else {
        return;
    };
    let event = camerata_persistence::GovernanceEvent::info(run_id.clone(), "agent_step", "agent")
        .with_reason(format!("called tool `{tool_name}`"));
    if let Err(e) = log.record(event).await {
        tracing::warn!(error = %e, run_id = %run_id, "failed to record agent_step governance event");
    }
}

/// The path (or pattern) a read tool call asked for, as the model wrote it.
fn requested_read_path(inv: &ToolInvocation) -> String {
    let input = &inv.input;
    let first = |keys: &[&str], default: &str| {
        keys.iter()
            .find_map(|k| input[*k].as_str())
            .unwrap_or(default)
            .to_string()
    };
    match inv.name.as_str() {
        TOOL_READ => first(&["file_path", "path"], ""),
        TOOL_GLOB => first(&["pattern", "glob"], ""),
        _ => first(&["path", "directory"], "."),
    }
}

/// Log one read tool call: into the run's read log, and into the governance log when one is
/// wired (a refused read is a warning). The path is relative to the worktree when the read was
/// allowed and as asked when it was refused, so the trail never claims a place the read did not
/// reach.
async fn record_read(
    driver: &ApiAgentDriver,
    jail: &ReadJail,
    inv: &ToolInvocation,
    text: &str,
    allowed: bool,
) {
    let asked = requested_read_path(inv);
    let path = if allowed {
        jail.logged_path(&asked)
    } else {
        asked
    };
    let entry = ReadLogEntry {
        agent: driver.agent_label.clone(),
        tool: inv.name.clone(),
        path,
        bytes: text.len(),
        allowed,
    };
    driver.read_log.record(entry.clone());
    let (Some(log), Some(run_id)) = (driver.governance_log.as_ref(), driver.run_id.as_ref()) else {
        return;
    };
    let reason = format!(
        "{} {} ({} bytes, {})",
        entry.tool,
        entry.path,
        entry.bytes,
        if allowed { "allowed" } else { "refused" }
    );
    let detail = serde_json::json!({
        "agent": entry.agent,
        "tool": entry.tool,
        "path": entry.path,
        "bytes": entry.bytes,
        "allowed": allowed,
    })
    .to_string();
    let event = if allowed {
        camerata_persistence::GovernanceEvent::info(run_id.clone(), "read", "agent")
    } else {
        camerata_persistence::GovernanceEvent::warn(run_id.clone(), "read", "agent")
    }
    .with_reason(reason)
    .with_detail(detail);
    if let Err(e) = log.record(event).await {
        tracing::warn!(error = %e, run_id = %run_id, "failed to record read governance event");
    }
}

/// Record a `gate_allow` info event for a `gated_write` that passed Layer-1 + the worktree
/// jail and was actually written. No-op when no governance log is wired.
async fn record_gate_allow(driver: &ApiAgentDriver, input: &Value) {
    let (Some(log), Some(run_id)) = (driver.governance_log.as_ref(), driver.run_id.as_ref()) else {
        return;
    };
    let path = input["path"].as_str().unwrap_or("<unknown>");
    let event = camerata_persistence::GovernanceEvent::info(run_id.clone(), "gate_allow", "agent")
        .with_reason(format!("gated_write allowed: {path}"));
    if let Err(e) = log.record(event).await {
        tracing::warn!(error = %e, run_id = %run_id, "failed to record gate_allow governance event");
    }
}

/// Record a `gate_deny` warn event at the moment a `gated_write` is denied — the HIGHEST
/// PRIORITY Phase H2 site. Emits a `tracing::warn!` alongside the durable row (both keyed on
/// `run_id`) so the deny is visible in both the live log and the readable audit trail. The
/// `reason` recorded is the human-readable denial text (rule reason, size-guard message, or
/// jail-violation message) — never a hash or opaque code. No-op when no governance log is
/// wired (tests, or a driver built without `with_governance`).
async fn record_gate_deny(driver: &ApiAgentDriver, denial: &GateDenial) {
    tracing::warn!(
        rule = denial.rule_id.as_deref().unwrap_or("<none>"),
        path = denial.path.as_deref().unwrap_or("<unknown>"),
        run_id = driver.run_id.as_deref().unwrap_or("<none>"),
        reason = %denial.reason,
        "gate denied write"
    );
    let (Some(log), Some(run_id)) = (driver.governance_log.as_ref(), driver.run_id.as_ref()) else {
        return;
    };
    let mut event =
        camerata_persistence::GovernanceEvent::warn(run_id.clone(), "gate_deny", "agent")
            .with_reason(denial.reason.clone());
    if let Some(rule) = &denial.rule_id {
        event = event.with_rule_id(rule.clone());
    }
    if let Some(path) = &denial.path {
        event = event.with_detail(serde_json::json!({ "path": path }).to_string());
    }
    if let Err(e) = log.record(event).await {
        tracing::warn!(error = %e, run_id = %run_id, "failed to record gate_deny governance event");
    }
}

/// Native `delegate`: dispatch one subtask through the gated `run_delegated` primitive.
///
/// Reuses the gateway's gated child-spawn (gated_write-only, jailed, depth-1,
/// non-orchestrator), with the child's provider resolved per-model by the factory carried
/// on the attached [`camerata_gateway::delegate::OrchestratorConfig`]. The gate is never
/// reimplemented here. When no config is attached (no factory), returns honestly and does
/// NOT spawn.
async fn execute_delegate(
    driver: &ApiAgentDriver,
    inv: &ToolInvocation,
) -> (String, Option<String>) {
    let Some(config) = driver.orchestrator_config.as_ref() else {
        return (
            "delegate: this orchestrator has no OrchestratorConfig attached (no child \
             driver factory), so delegation is unavailable; do the work yourself."
                .to_string(),
            None,
        );
    };
    let subtask = inv.input["subtask"]
        .as_str()
        .or_else(|| inv.input["task"].as_str())
        .unwrap_or("");
    let tier = inv.input["tier"].as_str().unwrap_or("balanced");
    if subtask.trim().is_empty() {
        let msg = "DENIED: delegate requires a non-empty `subtask` string".to_string();
        return (msg.clone(), Some(msg));
    }
    let output = camerata_gateway::delegate::run_delegated(
        config,
        driver.rule_subset.clone(),
        subtask,
        tier,
    )
    .await
    .unwrap_or_else(|e| e.to_string());
    (output, None)
}

/// Native `fan_out`: dispatch a multi-repo work set through the gated `run_fan_out`
/// primitive (depth guard + per-repo jail + per-entry gate via `run_delegated`). Each
/// worker's provider is resolved per-model by the factory on the attached config. Returns
/// a per-repo assembled summary. No-spawn + honest message when no config is attached.
async fn execute_fan_out(
    driver: &ApiAgentDriver,
    inv: &ToolInvocation,
) -> (String, Option<String>) {
    let Some(config) = driver.orchestrator_config.as_ref() else {
        return (
            "fan_out: this orchestrator has no OrchestratorConfig attached (no child \
             driver factory), so fan-out is unavailable; do the work yourself."
                .to_string(),
            None,
        );
    };
    // Accept `entries` (canonical) or `tasks` (schema alias).
    let raw = if !inv.input["entries"].is_null() {
        inv.input["entries"].clone()
    } else {
        inv.input["tasks"].clone()
    };
    let entries: Vec<camerata_gateway::fan_out::FanOutEntry> = match serde_json::from_value(raw) {
        Ok(e) => e,
        Err(e) => {
            let msg = format!(
                "DENIED: fan_out `entries` must be an array of {{repo, domain, subtask}}: {e}"
            );
            return (msg.clone(), Some(msg));
        }
    };
    match camerata_gateway::fan_out::run_fan_out(config, driver.rule_subset.clone(), entries).await
    {
        Ok(results) => {
            let by_repo = camerata_gateway::fan_out::assemble_by_repo(&results);
            let mut summary = format!("fan_out complete: {} worker(s).\n", results.len());
            for (repo, r) in &by_repo {
                let marker = if r.incomplete { "INCOMPLETE" } else { "OK" };
                summary.push_str(&format!(
                    "\n── repo={repo} domain={} [{marker}] ──\n{}\n",
                    r.domain, r.output
                ));
            }
            (summary, None)
        }
        Err(e) => (e.to_string(), None),
    }
}

/// Execute a `gated_write` invocation.
///
/// 1. Extract `path` + `content` from `input`.
/// 2. Enforce size guard.
/// 3. Evaluate against the role's rule subset via `evaluate_call`.
/// 4. Enforce worktree jail (path must be under `driver.worktree`).
/// 5. If everything passes: write the file, returning an allow message.
/// 6. If denied: return the denial reason without writing.
///
/// Returns `(result_text, Option<GateDenial>)` — the structured [`GateDenial`] (rather than
/// just the plain-text message) is what lets [`execute_tool`] record a `gate_deny`
/// governance event with the real rule id + readable reason, not a re-parse of the message.
pub(super) fn execute_gated_write(
    driver: &ApiAgentDriver,
    _role: &Role,
    inv: &ToolInvocation,
) -> (String, Option<GateDenial>) {
    let path = match inv.input["path"].as_str() {
        Some(p) => p.to_string(),
        None => {
            let msg = "DENIED: gated_write requires a `path` string field in input".to_string();
            let denial = GateDenial {
                message: msg.clone(),
                rule_id: None,
                reason: "gated_write called without a `path` field".to_string(),
                path: None,
            };
            return (msg, Some(denial));
        }
    };
    let content = match inv.input["content"].as_str() {
        Some(c) => c.to_string(),
        None => {
            let msg = "DENIED: gated_write requires a `content` string field in input".to_string();
            let denial = GateDenial {
                message: msg.clone(),
                rule_id: None,
                reason: "gated_write called without a `content` field".to_string(),
                path: Some(path),
            };
            return (msg, Some(denial));
        }
    };

    // ── Size guard ─────────────────────────────────────────────────────────
    if content.len() > MAX_WRITE_BYTES {
        let msg = format!(
            "DENIED: gated_write content exceeds {} bytes ({} bytes); split the write.",
            MAX_WRITE_BYTES,
            content.len()
        );
        let denial = GateDenial {
            message: msg.clone(),
            rule_id: None,
            reason: format!(
                "content exceeds the {MAX_WRITE_BYTES}-byte size guard ({} bytes)",
                content.len()
            ),
            path: Some(path),
        };
        return (msg, Some(denial));
    }

    // ── Gateway rule evaluation (Layer-1) ──────────────────────────────────
    let call = ToolCall {
        tool: GATED_WRITE.to_string(),
        input: inv.input.clone(),
    };
    let decision = evaluate_call(&driver.rule_subset, &call);
    match decision {
        Decision::Deny { rule, reason } => {
            let msg = format!("DENIED by {} — {}", rule.0, reason);
            let denial = GateDenial {
                message: msg.clone(),
                rule_id: Some(rule.0),
                reason,
                path: Some(path),
            };
            return (msg, Some(denial));
        }
        Decision::Allow => {}
    }

    // ── Worktree jail ──────────────────────────────────────────────────────
    // The jail check RETURNS the resolved absolute write path, so the CHECK and the
    // write EFFECT are the same path: no `wt.join(trim)` path-doubling (GATE-F3) and no
    // check-here/write-there divergence (GATE-F4).
    let write_path = {
        let wt = &driver.worktree;
        // The jail root must still exist: a write creates missing parents, so into a worktree
        // whose checkout was deleted mid-run it would quietly recreate the deleted folder.
        if !wt.is_dir() {
            let msg = format!(
                "DENIED: the worktree {} no longer exists (its checkout may have been deleted); nothing was written.",
                wt.display()
            );
            let denial = GateDenial {
                message: msg.clone(),
                rule_id: None,
                reason: "the worktree no longer exists".to_string(),
                path: Some(path),
            };
            return (msg, Some(denial));
        }
        match assert_in_worktree(wt, &path) {
            Ok(resolved) => resolved,
            Err(e) => {
                let msg = format!("DENIED: worktree jail violation — {e}");
                let denial = GateDenial {
                    message: msg.clone(),
                    rule_id: None,
                    reason: format!("worktree jail violation — {e}"),
                    path: Some(path),
                };
                return (msg, Some(denial));
            }
        }
    };

    // ── The same rules on the place the write reaches ──────────────────────
    // A link in the repository can lead a harmless-looking path to a protected folder.
    if let Decision::Deny { rule, reason } = camerata_gateway::write_jail::evaluate_write(
        &driver.rule_subset,
        &call,
        &driver.worktree,
        &write_path,
    ) {
        let msg = format!("DENIED by {} \u{2014} {}", rule.0, reason);
        let denial = GateDenial {
            message: msg.clone(),
            rule_id: Some(rule.0),
            reason,
            path: Some(path),
        };
        return (msg, Some(denial));
    }

    if let Some(parent) = write_path.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            let msg = format!("ERROR: could not create parent directories for `{path}`: {e}");
            return (msg, None);
        }
    }

    match std::fs::write(&write_path, &content) {
        Ok(()) => {
            let msg = format!("OK: wrote {} bytes to `{path}`", content.len());
            (msg, None)
        }
        Err(e) => {
            let msg = format!("ERROR: write failed for `{path}`: {e}");
            (msg, None)
        }
    }
}

// ─── read-tool implementations ────────────────────────────────────────────────

/// Execute a `Read` tool call: read the content of a file.
///
/// Expected input: `{file_path: "..."}` (Claude Code convention).
fn execute_read(inv: &ToolInvocation, jail: &ReadJail) -> Result<String, String> {
    let raw_path = match inv.input["file_path"]
        .as_str()
        .or_else(|| inv.input["path"].as_str())
    {
        Some(p) => p,
        None => return Ok("ERROR: Read requires `file_path` in input".to_string()),
    };
    let resolved = jail.resolve(raw_path)?;
    Ok(match std::fs::read_to_string(&resolved) {
        // Redact the whole file BEFORE the byte budget cuts it: a cut through a pretty-printed
        // keypair leaves numbers no redactor can recognise as one (#856 story 3).
        Ok(content) => truncate_output(redacted_whole(content), MAX_READ_OUTPUT_BYTES),
        Err(e) => format!("ERROR reading `{raw_path}`: {e}"),
    })
}

/// The part of a glob pattern before its first wildcard, cut back to a whole folder.
fn glob_static_prefix(pattern: &str) -> &str {
    let end = pattern.find(['*', '?', '[', '{']).unwrap_or(pattern.len());
    let head = &pattern[..end];
    if end == pattern.len() {
        return head;
    }
    match head.rfind('/') {
        Some(i) => &head[..=i],
        None => "",
    }
}

/// Execute a `Glob` tool call: list files matching a glob pattern.
///
/// Expected input: `{pattern: "..."}` or `{glob: "..."}`.
fn execute_glob(inv: &ToolInvocation, jail: &ReadJail) -> Result<String, String> {
    let pattern = match inv.input["pattern"]
        .as_str()
        .or_else(|| inv.input["glob"].as_str())
    {
        Some(p) => p,
        None => return Ok("ERROR: Glob requires `pattern` in input".to_string()),
    };
    if Path::new(pattern)
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(jail.refusal(pattern, "contains `..`, which can leave the jail"));
    }

    let full_pattern = if pattern.starts_with('/') {
        // An absolute pattern is allowed only when the folder it starts from is in the jail.
        let prefix = glob_static_prefix(pattern);
        if prefix.is_empty() || jail.resolve(prefix).is_err() {
            return Err(jail.refusal(pattern, "starts outside the places this run may read"));
        }
        pattern.to_string()
    } else {
        match &jail.base {
            Some(base) => format!(
                "{}/{}",
                glob::Pattern::escape(&base.display().to_string()),
                pattern
            ),
            None => {
                return Err(jail.refusal(pattern, "cannot be resolved because no worktree is set"))
            }
        }
    };

    Ok(match glob::glob(&full_pattern) {
        Ok(paths) => {
            // Every match is checked again after symlinks are resolved: a link inside the
            // jail can lead a pattern that started inside it out of it.
            let entries: Vec<String> = paths
                .filter_map(|p| p.ok())
                .filter(|p| jail.contains(&canonicalize_existing_prefix(p)))
                .map(|p| p.display().to_string())
                .collect();
            if entries.is_empty() {
                format!("No files matched pattern `{pattern}`")
            } else {
                truncate_output(entries.join("\n"), MAX_READ_OUTPUT_BYTES)
            }
        }
        Err(e) => format!("ERROR: Glob pattern error `{pattern}`: {e}"),
    })
}

/// Execute a `Grep` tool call: search files for a pattern.
///
/// Expected input: `{pattern: "...", path: "..."}` or `{regex: "...", directory: "..."}`.
fn execute_grep(inv: &ToolInvocation, jail: &ReadJail) -> Result<String, String> {
    let search_pattern = match inv.input["pattern"]
        .as_str()
        .or_else(|| inv.input["regex"].as_str())
    {
        Some(p) => p,
        None => return Ok("ERROR: Grep requires `pattern` in input".to_string()),
    };

    let search_dir = inv.input["path"]
        .as_str()
        .or_else(|| inv.input["directory"].as_str())
        .unwrap_or(".");
    let resolved_dir = jail.resolve(search_dir)?;

    // Compile the regex.
    let re = match regex::Regex::new(search_pattern) {
        Ok(r) => r,
        Err(e) => {
            return Ok(format!(
                "ERROR: invalid grep pattern `{search_pattern}`: {e}"
            ))
        }
    };

    let mut findings: Vec<String> = Vec::new();
    if resolved_dir.is_file() {
        // The schema says `path` is a file or a directory: a file is searched on its own.
        grep_file(&resolved_dir, &re, &mut findings);
    } else {
        grep_dir(&resolved_dir, &re, &mut findings, 0);
    }
    Ok(if findings.is_empty() {
        format!("No matches for `{search_pattern}` in `{search_dir}`")
    } else {
        truncate_output(findings.join("\n"), MAX_READ_OUTPUT_BYTES)
    })
}

/// Recursive grep helper: walks `dir` and collects `file:line:text` entries. Symlinks are
/// never followed (a link committed in a repository can lead out of the jail).
fn grep_dir(dir: &Path, re: &regex::Regex, out: &mut Vec<String>, depth: usize) {
    if depth > 8 {
        return; // depth limit
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        // Skip hidden directories (e.g. .git)
        if path
            .file_name()
            .map(|n| n.to_str().unwrap_or("").starts_with('.'))
            .unwrap_or(false)
        {
            continue;
        }
        // `file_type` does not follow a symlink, so a link reads as a link here.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            grep_dir(&path, re, out, depth + 1);
        } else if kind.is_file() {
            grep_file(&path, re, out);
            if out.len() > 2000 {
                return;
            }
        }
    }
}

/// `content` as a model may see it, redacted as a WHOLE file while the model input switch is on
/// (the same switch as the wire). A key known only by its context (a 64-hex wallet key whose
/// wallet word is on the line above, a keypair printed one number per line) is recognisable only
/// in the whole file, so each read tool redacts before it cuts a line or a budget out of it (#856
/// story 3, review round 2). The `\n` count is kept, so line numbers hold.
fn redacted_whole(content: String) -> String {
    match camerata_llm::model_input::redact_for_model(&content) {
        std::borrow::Cow::Borrowed(_) => content,
        std::borrow::Cow::Owned(redacted) => redacted,
    }
}

/// Collect the `file:line:text` entries of one file's matching lines, capped as the directory
/// walk is. The lines are matched and shown from the file redacted as a whole
/// ([`redacted_whole`]): a hit never carries a key and a pattern cannot probe one.
fn grep_file(path: &Path, re: &regex::Regex, out: &mut Vec<String>) {
    if let Ok(text) = std::fs::read_to_string(path) {
        let text = redacted_whole(text);
        for (lineno, line) in text.lines().enumerate() {
            if re.is_match(line) {
                out.push(format!("{}:{}:{}", path.display(), lineno + 1, line));
                if out.len() > 2000 {
                    // Safety cap: avoid unbounded output.
                    out.push("... (truncated at 2000 matches)".to_string());
                    return;
                }
            }
        }
    }
}

/// Execute an `LS` tool call: list directory contents.
///
/// Expected input: `{path: "..."}` or `{directory: "..."}`.
fn execute_ls(inv: &ToolInvocation, jail: &ReadJail) -> Result<String, String> {
    let dir_path = inv.input["path"]
        .as_str()
        .or_else(|| inv.input["directory"].as_str())
        .unwrap_or(".");
    let resolved = jail.resolve(dir_path)?;
    Ok(match std::fs::read_dir(&resolved) {
        Ok(entries) => {
            let mut names: Vec<String> = entries
                .flatten()
                .map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    if e.path().is_dir() {
                        format!("{name}/")
                    } else {
                        name
                    }
                })
                .collect();
            names.sort();
            truncate_output(names.join("\n"), MAX_READ_OUTPUT_BYTES)
        }
        Err(e) => format!("ERROR listing `{dir_path}`: {e}"),
    })
}

// ─── path helpers ─────────────────────────────────────────────────────────────

/// Truncate a string to at most `max_bytes`, appending a note when truncated.
pub(super) fn truncate_output(s: String, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        s
    } else {
        // Back up to a character boundary: a byte budget can land inside a multi-byte
        // character, and slicing there would panic and kill the run.
        let mut cut = max_bytes;
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        let truncated = &s[..cut];
        format!("{truncated}\n... (output truncated at {max_bytes} bytes)")
    }
}

// ─── tool schema definitions ──────────────────────────────────────────────────

/// Build the JSON tool schemas to include in the chat-completions request.
///
/// The schemas follow the OpenAI function-calling convention (also accepted by
/// Anthropic's API with minor differences). Only the safe, allowlisted tools are
/// included; `shell`, `Task`, `Bash`, `Write`, `Edit`, `MultiEdit` are never present.
///
/// When `orchestrator = true`, `delegate` and `fan_out` schemas are appended.
/// Workers (`orchestrator = false`) never receive them, enforcing depth-1.
pub(super) fn build_tool_schemas(orchestrator: bool) -> Vec<Value> {
    let mut schemas = vec![
        serde_json::json!({
            "type": "function",
            "function": {
                "name": GATED_WRITE,
                "description": "Write content to a file in the worktree. \
                    Every write is evaluated by the Layer-1 governance gate before \
                    the file is written. This is the ONLY way to modify files.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {
                            "type": "string",
                            "description": "File path to write (relative to worktree root)."
                        },
                        "content": {
                            "type": "string",
                            "description": "Complete file content to write."
                        }
                    },
                    "required": ["path", "content"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": TOOL_READ,
                "description": "Read the content of a file.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "file_path": {
                            "type": "string",
                            "description": "Path to the file to read."
                        }
                    },
                    "required": ["file_path"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": TOOL_GLOB,
                "description": "List files matching a glob pattern.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "pattern": {
                            "type": "string",
                            "description": "Glob pattern (e.g. `src/**/*.rs`)."
                        }
                    },
                    "required": ["pattern"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": TOOL_GREP,
                "description": "Search files for a regex pattern.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "pattern": {
                            "type": "string",
                            "description": "Regex pattern to search for."
                        },
                        "path": {
                            "type": "string",
                            "description": "Directory or file to search (defaults to worktree root)."
                        }
                    },
                    "required": ["pattern"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": TOOL_LS,
                "description": "List the contents of a directory.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {
                            "type": "string",
                            "description": "Directory to list (defaults to worktree root)."
                        }
                    },
                    "required": []
                }
            }
        }),
    ];

    // Orchestrator-only tools: only appended when `orchestrator = true`.
    // Workers structurally cannot request these.
    if orchestrator {
        schemas.push(serde_json::json!({
            "type": "function",
            "function": {
                "name": TOOL_DELEGATE,
                "description": "Delegate a task to a child governed agent (orchestrator only).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "subtask": {
                            "type": "string",
                            "description": "The work for the child agent to do."
                        },
                        "tier": {
                            "type": "string",
                            "description": "Which model tier runs it: fast, balanced (default) or strongest."
                        }
                    },
                    "required": ["subtask"],
                    "additionalProperties": false
                }
            }
        }));
        schemas.push(serde_json::json!({
            "type": "function",
            "function": {
                "name": TOOL_FAN_OUT,
                "description": "Fan out a task concurrently across multiple repos (orchestrator only).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "tasks": {
                            "type": "array",
                            "items": { "type": "object" }
                        }
                    },
                    "required": ["tasks"]
                }
            }
        }));
    }

    schemas
}

/// Build the tool schemas in the wire shape `shape` requires.
///
/// The allowlist (which tools are present, gated by `orchestrator`) is identical across
/// shapes — only the JSON envelope differs:
/// - [`ApiShape::OpenRouter`]: the OpenAI function-calling shape from [`build_tool_schemas`].
/// - [`ApiShape::Anthropic`]: each schema converted to Anthropic's tool format
///   (`{name, description, input_schema}`) via [`openai_tool_to_anthropic`].
///
/// Producing Anthropic schemas by CONVERTING the single source-of-truth OpenAI schemas
/// (rather than maintaining a second hand-written list) guarantees the two shapes always
/// expose exactly the same tool set — a worker can never gain a tool on one shape that it
/// lacks on the other.
pub(super) fn build_tool_schemas_for(orchestrator: bool, shape: ApiShape) -> Vec<Value> {
    let openai = build_tool_schemas(orchestrator);
    match shape {
        ApiShape::OpenRouter => openai,
        ApiShape::Anthropic => openai.iter().filter_map(openai_tool_to_anthropic).collect(),
    }
}

/// Convert one OpenAI-shaped tool schema (`{type:"function", function:{name, description,
/// parameters}}`) into Anthropic's tool format (`{name, description, input_schema}`).
///
/// Returns `None` if the input isn't a well-formed function tool (shouldn't happen for our
/// own statically-built schemas; defensive so a malformed entry is dropped rather than sent
/// in a shape the API would reject).
pub(super) fn openai_tool_to_anthropic(tool: &Value) -> Option<Value> {
    let func = tool.get("function")?;
    let name = func.get("name")?.clone();
    let description = func.get("description").cloned().unwrap_or(Value::Null);
    // OpenAI calls the JSON-Schema field `parameters`; Anthropic calls it `input_schema`.
    // The schema body itself is identical.
    let input_schema = func
        .get("parameters")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({"type": "object", "properties": {}}));
    Some(serde_json::json!({
        "name": name,
        "description": description,
        "input_schema": input_schema,
    }))
}

// ─── system prompt ────────────────────────────────────────────────────────────

/// Build the system prompt for the agent, embedding the shared governance kernel + the role's
/// tool constraints. This is THE system prompt for every OpenRouter/API in-process loop — the
/// path open-weight models arrive through — so it is the single highest-impact insertion point
/// for the operating protocol. See the hardened rewrite 3.5 in
/// the prompt-hardening and governance-kernel notes.
///
/// `model` pins the kernel's per-tier addendum (`kernel_for(model)`); an empty model falls back
/// to the base [`camerata_app_core::GOVERNANCE_KERNEL`] with no addendum.
///
/// LAYERING: this system prompt IS Layer 1 (global immutable) of the geological prompt layering —
/// identical across every turn for a given role + model tier. `build_anthropic_request_body`
/// places a `cache_control` breakpoint on it (the end-of-Layer-1 boundary). Layer 2 (grounding)
/// and Layer 3 (the volatile task) travel in the user message. See
/// `camerata_app_core::prompt_layers`.
pub(super) fn build_system_prompt(role: &Role, model: &str) -> Option<String> {
    let kernel = if model.trim().is_empty() {
        camerata_app_core::GOVERNANCE_KERNEL.to_string()
    } else {
        camerata_app_core::kernel_for(model)
    };
    let paths = if role.allowed_paths.is_empty() {
        // The jail limits every read and write to the worktree (and, for reads, the declared
        // read folders), so "no list" means the worktree and nothing else.
        "only the worktree".to_string()
    } else {
        role.allowed_paths.join(", ")
    };
    Some(format!(
        "You are a governed software engineering agent in the `{role}` role under Camerata.\n\n\
         {kernel}\n\n\
         CONSTRAINTS: write files ONLY via gated_write (denied writes are information, not an \
         obstacle to route around); Read/Glob/Grep/LS to read (read before you write; never guess \
         contents/locations); NO Bash/Task/Edit/Write/MultiEdit or unlisted tools.\n\
         WORKING DISCIPLINE (in order): (1) read relevant code; (2) plan the minimal complete \
         change; (3) write tests with any behavior change; (4) implement defensively (explicit \
         error/empty handling, boundary validation, follow file conventions); (5) before finishing, \
         re-read every file you wrote and fix any incompleteness/syntax/import/rule issue. Not done \
         until this self-review finds nothing.\n\
         IF UNSURE: do not guess/invent. Prefer: read more; take the most conservative compliant \
         action; or state precisely what is unknown. Never fabricate file contents, APIs, or facts.\n\
         COMPLETION: final text message with CHANGES / TESTS / CONCERNS.\n\
         Role: `{role}`   Allowed paths: {paths}",
        role = role.name,
        kernel = kernel,
        paths = paths,
    ))
}
