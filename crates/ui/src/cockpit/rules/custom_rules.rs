use super::*;

/// What one Emit came to (#814): the delivery notice to show under the control when a push or a
/// pull request was refused, and the one line to toast about everything else.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::cockpit) struct EmitAnswer {
    /// The notice, when the server refused the push or pull request on a client engagement:
    /// for the whole request, or for one repository of it.
    pub notice: Option<String>,
    /// `(ok, line)` for the toast. `None` when the refusal is all there is to say.
    pub summary: Option<(bool, String)>,
}

impl EmitAnswer {
    fn summary(ok: bool, line: impl Into<String>) -> Self {
        Self {
            notice: None,
            summary: Some((ok, line.into())),
        }
    }

    /// The answer as one `(ok, line)`, for a caller that asked for a local-only write (which
    /// sends nothing, so it is never refused) and reports the outcome in its own words. Should a
    /// notice come back anyway, it fails with the notice's words.
    pub(in crate::cockpit) fn into_line(self) -> (bool, String) {
        match (self.notice, self.summary) {
            (Some(notice), _) => (false, notice),
            (None, Some(line)) => line,
            (None, None) => (false, String::new()),
        }
    }
}

/// Emit the project's ruleset into its repos' LOCAL working copies (POST
/// /api/projects/:id/emit-local). Writes AGENTS.md + CONVENTIONS.md + the gate config. The
/// cascade flags escalate (each requires the previous): `branch` commits onto the managed
/// branch, `push` pushes it to origin, `open_pr` opens a PR. All false = write the files in
/// place for the architect to review. A refused push or pull request comes back as the notice
/// (shown under the control); the rest is summarized into one line for a single toast.
pub(in crate::cockpit) async fn emit_project_local(
    folder: &AppFolder,
    project_id: &str,
    branch: bool,
    push: bool,
    open_pr: bool,
) -> EmitAnswer {
    let body = serde_json::json!({ "branch": branch, "push": push, "open_pr": open_pr });
    let resp = sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/emit-local",
                crate::bff_base(),
                project_id
            ))
            .json(&body),
    )
    .await;
    let v: serde_json::Value = match resp {
        Ok(r) => r.json().await.unwrap_or_default(),
        Err(e) => return EmitAnswer::summary(false, format!("Network error: {e}")),
    };
    // The whole request refused on a client engagement (#785): the notice, nothing else.
    if let Some(notice) = crate::delivery_notice::refusal_notice(&v) {
        return EmitAnswer {
            notice: Some(notice),
            summary: None,
        };
    }
    let ok = v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false);
    // A top-level message means an early return (no such project / token required / no local path).
    if let Some(msg) = v.get("message").and_then(|m| m.as_str()) {
        return EmitAnswer::summary(ok, msg);
    }
    // Otherwise summarize the per-repo results into one line.
    let results = v
        .get("results")
        .and_then(|r| r.as_array())
        .cloned()
        .unwrap_or_default();
    if results.is_empty() {
        return EmitAnswer::summary(
            false,
            "Nothing emitted (no repo-local or custom rules for the configured repos).",
        );
    }
    let mut all_ok = true;
    let mut lines = Vec::new();
    let mut notice = None;
    for r in &results {
        let repo = r.get("repo").and_then(|s| s.as_str()).unwrap_or("?");
        let rok = r.get("ok").and_then(|b| b.as_bool()).unwrap_or(false);
        // One repository refused on a client engagement (#814): it goes under the control as
        // the notice, not into the toast as a failure. It does not count against the others.
        if let Some(n) = crate::delivery_notice::refusal_notice(r) {
            notice.get_or_insert(n);
            continue;
        }
        all_ok &= rok;
        if !rok {
            let m = r
                .get("message")
                .and_then(|s| s.as_str())
                .unwrap_or("failed");
            lines.push(format!("{repo}: {m}"));
        } else if let Some(pr) = r.get("pr_url").and_then(|s| s.as_str()) {
            lines.push(format!("{repo}: PR \u{2192} {pr}"));
        } else if r.get("branch").is_some() {
            lines.push(format!("{repo}: committed to branch"));
        } else {
            lines.push(format!("{repo}: emitted locally"));
        }
    }
    EmitAnswer {
        notice,
        summary: (!lines.is_empty()).then(|| (all_ok, lines.join(" · "))),
    }
}

/// Add or edit (by name) a custom rule on a project, scoped to `repos` (empty = all repos).
pub(in crate::cockpit) async fn add_custom_rule(
    folder: &AppFolder,
    project_id: &str,
    name: &str,
    body: &str,
    repos: &[String],
) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/custom",
                crate::bff_base(),
                project_id
            ))
            .json(&serde_json::json!({ "name": name, "body": body, "repos": repos })),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// Pop a native save dialog and write `content` to disk. Returns true on success, false if the
/// user cancelled or the write failed.
pub(in crate::cockpit) async fn save_json_file(default_name: &str, content: String) -> bool {
    camerata_ui::platform::current()
        .save_file(default_name, content.as_bytes())
        .await
        == camerata_ui::platform::SaveOutcome::Saved
}

/// Rewrite a ruleset JSON so every base selection and custom rule targets `repos`. Used by import
/// so the architect can re-scope an imported ruleset to the repos they pick. On any parse problem
/// the original text is returned unchanged (the server still validates it).
pub(in crate::cockpit) fn apply_repos_to_ruleset(json: &str, repos: &[String]) -> String {
    let Ok(mut v) = serde_json::from_str::<serde_json::Value>(json) else {
        return json.to_string();
    };
    let repos_json = serde_json::json!(repos);
    for key in ["selections", "cross_repo", "process"] {
        if let Some(arr) = v.get_mut(key).and_then(|x| x.as_array_mut()) {
            for item in arr.iter_mut() {
                if let Some(obj) = item.as_object_mut() {
                    obj.insert("repos".to_string(), repos_json.clone());
                }
            }
        }
    }
    if let Some(arr) = v.get_mut("custom").and_then(|x| x.as_array_mut()) {
        for item in arr.iter_mut() {
            if let Some(obj) = item.as_object_mut() {
                obj.insert("repos".to_string(), repos_json.clone());
            }
        }
    }
    serde_json::to_string_pretty(&v).unwrap_or_else(|_| json.to_string())
}

/// Delete a custom rule by name (the only way a custom rule leaves a project).
pub(in crate::cockpit) async fn delete_custom_rule(
    folder: &AppFolder,
    project_id: &str,
    name: &str,
) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/custom/delete",
                crate::bff_base(),
                project_id
            ))
            .json(&serde_json::json!({ "name": name })),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

pub(in crate::cockpit) fn custom_columns() -> Vec<ColumnDef<CustomRuleView>> {
    vec![
        ColumnDef::new(ColumnId("name"), "Name", |c: &CustomRuleView| {
            CellValue::Text(c.name.clone())
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(200.0),
        ColumnDef::new(ColumnId("domain"), "Domain", |c: &CustomRuleView| {
            CellValue::Text(if c.domain.is_empty() {
                "*".to_string()
            } else {
                c.domain.clone()
            })
        })
        .sortable()
        .initial_width(150.0),
        ColumnDef::new(ColumnId("body"), "Directive", |c: &CustomRuleView| {
            CellValue::Text(c.body.clone())
        })
        .initial_width(460.0),
        // Type: custom rules are free-text directives with no formal enforcement
        // classification. They are prose or structured in practice (prose when
        // written as a principle; structured when they express a concrete contract),
        // but cannot be mechanical or architectural without a dev task to build a
        // checker. We show "prose / structured" honestly rather than fabricating a
        // single modality. No per-cell tooltip is wired here because the value is
        // constant across all rows; see the legend below the table for definitions.
        ColumnDef::new(ColumnId("enf_type"), "Type", |_c: &CustomRuleView| {
            CellValue::Text("prose / structured".to_string())
        })
        .initial_width(140.0),
    ]
}

/// The custom-rules editor: a chorale table of the project's custom rules grouped
/// by domain, with selection -> delete. The add/edit form lives in the parent.
#[component]
pub(in crate::cockpit) fn CustomRulesTable(
    custom: Vec<CustomRuleView>,
    project_id: String,
    refresh: Signal<u32>,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    // Mint row ids ONCE per mount (see ProposedRulesTable): minting in the render body
    // re-ids every render and desyncs selection. The call site keys this component on the
    // ruleset's refresh tick + count, so any add/edit/delete remounts it with fresh rows.
    let rows: Vec<(RowId, CustomRuleView)> = use_hook({
        let custom = custom;
        move || custom.iter().map(|c| (RowId::new(), c.clone())).collect()
    });
    let id_map: std::collections::HashMap<RowId, CustomRuleView> =
        rows.iter().map(|(r, c)| (*r, c.clone())).collect();
    let handle = use_table(move || TableState::new(rows.clone(), custom_columns()));

    rsx! {
        // Group by domain so custom rules cluster by where they apply; the wrapper
        // collapses every group on mount (consistent with the rest of the rules tables).
        CamerataTable { handle, sort_enabled: true, selection_enabled: true, group_by: vec![ColumnId("domain")], empty_text: "No custom rules yet." }
        div { class: "findings-toolbar",
            button {
                class: "btn-restart",
                onclick: move |_| {
                    let sel = handle.selected_ids();
                    let names: Vec<String> = sel.iter().filter_map(|id| id_map.get(id).map(|c| c.name.clone())).collect();
                    if names.is_empty() { return; }
                    let pid = project_id.clone();
                    let mut refresh = refresh;
                    spawn(async move {
                        let mut n = 0;
                        for name in &names {
                            if delete_custom_rule(&app_folder(), &pid, name).await { n += 1; }
                        }
                        if n > 0 {
                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, format!("Deleted {n} custom rule(s)."));
                            refresh += 1;
                        } else {
                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Could not delete the selected custom rule(s).");
                        }
                    });
                },
                "Delete selected custom rules"
            }
        }
        // Type modality legend: custom rules are always "prose / structured" (free-text
        // directives). The four modalities are defined here so the architect understands
        // what they mean without hovering each row (all rows show the same value).
        details { class: "modality-legend",
            summary { class: "modality-legend-summary", "Type modality key" }
            dl { class: "modality-legend-list",
                dt { "Prose" }
                dd { "A principle or idiom a human judges \u{2014} a matter of degree (rendered to AGENTS.md)." }
                dt { "Structured" }
                dd { "A concrete design contract with a clear conform/violate answer; human-verified, not lint-able (CONVENTIONS.md)." }
                dt { "Mechanical" }
                dd { "An existing off-the-shelf linter decides it (clippy, eslint, ruff, golangci-lint, \u{2026})." }
                dt { "Architectural" }
                dd { "Deterministic, but needs a bespoke custom checker \u{2014} no off-the-shelf linter expresses it." }
            }
        }
    }
}
