//! Work items: table rows, the pulled-issues chat section, pull and UoW list calls, story authoring
//! calls, assignment, comments, and @-mentions.

use super::*;

/// The normalized work item the BFF returns (`POST /api/workitems/pull`,
/// `POST /api/workitems/refresh`). The wire-mirror struct itself now lives in the
/// pure-serde leaf crate (`camerata_api_types::workitems`, moved in Phase C of the
/// UI-core extraction so `camerata_ui_core::govdev::GovDevState` can hold pulled items
/// renderer-free); re-exported here so existing cockpit call sites resolve unchanged.
pub(in crate::cockpit) use camerata_api_types::workitems::WorkItem;

/// A work item augmented with N-level hierarchy grouping columns for the Chorale table.
///
/// `hierarchy_cols[L]` holds the group label for depth level L (0 = root ancestor).
/// Chorale's multi-column grouping produces genuinely nested subgroups when
/// `set_grouping(vec![ColumnId("lvl0"), ColumnId("lvl1"), ...])` is called.
///
/// Derivation (see `build_work_item_rows` / `ancestor_path`):
///   - Level 0 = the root ancestor's label (`"#N: <title>"`), or `"(no parent)"` for
///     standalone issues.
///   - Level 1..max_depth = intermediate / direct-parent labels.
///   - If an item is shallower than the table's max depth, the deepest column repeats
///     the item's own level-0 label so it renders directly under its parent group
///     rather than floating in an empty subgroup.
///
/// This is a VIEW-layer concern; nothing here is stored on the server `WorkItem`.
#[derive(Clone, PartialEq, Debug)]
pub(in crate::cockpit) struct WorkItemRow {
    pub work_item: WorkItem,
    /// Per-depth group labels for Chorale: `hierarchy_cols[0]` = root level,
    /// `hierarchy_cols[1]` = one level down, and so on. Length = `max_depth + 1`
    /// across the whole table (padded with the item's own deepest label for shallow items).
    pub hierarchy_cols: Vec<String>,
}

/// Walk `parent_number` links within `by_number` and return the chain of ancestor
/// issue numbers from the **root down to (but not including) `item` itself**.
///
/// The walk stops when:
/// - `parent_number` is `None` (root reached), or
/// - the parent number is absent from `by_number` (parent not pulled / filtered), or
/// - 8 hops have been taken (GitHub's native sub-issue depth ceiling).
///
/// A visited-number set guards against malformed cycles: if the same number
/// is seen twice the walk stops immediately, treating the last known node as root.
///
/// Returns root-first. An item with no parent returns an empty `Vec`.
pub(in crate::cockpit) fn ancestor_path(
    by_number: &std::collections::HashMap<u64, &WorkItem>,
    item: &WorkItem,
) -> Vec<u64> {
    let mut path: Vec<u64> = Vec::with_capacity(8);
    let mut visited: std::collections::HashSet<u64> = std::collections::HashSet::new();
    visited.insert(item.number);
    let mut current = item;
    // Walk upward; cap at 8 hops (GitHub sub-issue depth ceiling).
    for _ in 0..8 {
        let Some(pn) = current.parent_number else {
            break;
        };
        if !visited.insert(pn) {
            // Cycle detected — stop.
            break;
        }
        path.push(pn);
        let Some(parent) = by_number.get(&pn) else {
            break;
        };
        current = parent;
    }
    path.reverse(); // root-first
    path
}

/// Format a `WorkItem` reference as a group-header label: `"#N: <title>"`.
pub(in crate::cockpit) fn issue_group_label(item: &WorkItem) -> String {
    format!("#{}: {}", item.number, item.title)
}

/// Build the table rows for the work-item table, computing per-depth hierarchy
/// columns from the full item list. Pure (no I/O) so it is unit-testable.
///
/// Grouping uses one Chorale column per depth level (`lvl0`, `lvl1`, …) so that
/// `set_grouping(vec![ColumnId("lvl0"), ColumnId("lvl1"), …])` produces genuinely
/// nested subgroups at arbitrary depth (GitHub caps at 8).
///
/// Column derivation per item:
/// - `lvl0` = root ancestor label (`"#N: <title>"`), or `"(no parent)"` if the
///   item has no ancestor in the pulled set (standalone or orphan).
/// - `lvl1..lvlK` = intermediate / direct-parent labels.
/// - Items shallower than `max_depth` repeat their deepest label in the remaining
///   columns so Chorale places them directly under their parent group.
///
/// Also returns the `max_depth` discovered across all items (0 = all standalone).
pub(in crate::cockpit) fn build_work_item_rows(items: &[WorkItem]) -> Vec<WorkItemRow> {
    use std::collections::HashMap;
    // O(1) parent-title lookups.
    let by_number: HashMap<u64, &WorkItem> = items.iter().map(|it| (it.number, it)).collect();

    // Phase 1: compute each item's ancestor path and its own label.
    struct ItemMeta<'a> {
        item: &'a WorkItem,
        ancestors: Vec<u64>, // root-first ancestor numbers
    }
    let metas: Vec<ItemMeta<'_>> = items
        .iter()
        .map(|it| ItemMeta {
            item: it,
            ancestors: ancestor_path(&by_number, it),
        })
        .collect();

    // Phase 2: determine max ancestor depth (root=0, child=1, grandchild=2, …).
    let max_depth = metas.iter().map(|m| m.ancestors.len()).max().unwrap_or(0);
    // One grouping tier per real ancestor level; at least one so the table always has
    // a group column (the "(no parent)" bucket when everything is standalone). Using
    // `max_depth` (not `max_depth + 1`) is what stops a flat epic→children tree from
    // rendering an extra phantom tier.
    let tiers = max_depth.max(1);

    // Issues that are themselves the parent of something in the pulled set.
    let parents: std::collections::HashSet<u64> =
        items.iter().filter_map(|it| it.parent_number).collect();

    // Phase 3: build rows — `hierarchy_cols` length = `tiers` for every row.
    metas
        .into_iter()
        .map(|m| {
            let depth = m.ancestors.len(); // 0 for root / standalone
            let mut cols: Vec<String> = Vec::with_capacity(tiers);
            if depth == 0 {
                // Root parent, standalone, or orphan (its parent wasn't pulled).
                let label = if parents.contains(&m.item.number) || m.item.parent_number.is_some() {
                    issue_group_label(m.item)
                } else {
                    "(no parent)".to_string()
                };
                for _ in 0..tiers {
                    cols.push(label.clone());
                }
            } else {
                // One column per ancestor (root-first).
                for ancestor_num in &m.ancestors {
                    let label = by_number
                        .get(ancestor_num)
                        .copied()
                        .map(issue_group_label)
                        .unwrap_or_else(|| format!("#{ancestor_num}: (not pulled)"));
                    cols.push(label);
                }
                // Pad shallow items to `tiers`. A PARENT repeats its OWN label so its
                // descendants nest under it (it heads its own subgroup). A LEAF repeats
                // its DIRECT PARENT's label (the last ancestor) so it stays a ROW in the
                // parent's group instead of forming a phantom one-item subgroup named
                // after itself — the bug that made every leaf look like its own child.
                let pad = if parents.contains(&m.item.number) {
                    issue_group_label(m.item)
                } else {
                    cols.last()
                        .cloned()
                        .unwrap_or_else(|| issue_group_label(m.item))
                };
                while cols.len() < tiers {
                    cols.push(pad.clone());
                }
                cols.truncate(tiers);
            }
            WorkItemRow {
                work_item: m.item.clone(),
                hierarchy_cols: cols,
            }
        })
        .collect()
}

/// Render a compact issue-spine section for the chat system prompt (Layer 3b).
/// Produces a depth-indented tree (two spaces per level) so the model understands
/// the full N-level hierarchy. Capped at 200 issues to keep the prompt bounded.
/// Pure (no I/O).
///
/// Rendering order: roots first (recursively with their subtrees), then items
/// whose parent was not pulled (orphan children), then standalone issues.
/// Depth indentation: 2 spaces per ancestor level.
pub(in crate::cockpit) fn render_pulled_issues_for_chat(items: &[WorkItem]) -> String {
    if items.is_empty() {
        return String::new();
    }
    use std::collections::HashMap;

    let by_number: HashMap<u64, &WorkItem> = items.iter().map(|it| (it.number, it)).collect();
    // Map each parent number to its direct children (sorted for stable output).
    let mut children_of: HashMap<u64, Vec<&WorkItem>> = HashMap::new();
    for it in items {
        if let Some(pn) = it.parent_number {
            children_of.entry(pn).or_default().push(it);
        }
    }
    for v in children_of.values_mut() {
        v.sort_by_key(|it| it.number);
    }

    let mut s = String::new();
    s.push_str(&format!("{} issue(s):\n", items.len().min(200)));
    let mut count = 0usize;

    // Recursively render an item and all of its descendants.
    fn render_item(
        item: &WorkItem,
        depth: usize,
        children_of: &HashMap<u64, Vec<&WorkItem>>,
        s: &mut String,
        count: &mut usize,
    ) {
        if *count >= 200 {
            return;
        }
        *count += 1;
        let indent = "  ".repeat(depth);
        s.push_str(&format!(
            "{}- #{} [{}]: {}\n",
            indent, item.number, item.state, item.title
        ));
        if let Some(kids) = children_of.get(&item.number) {
            for kid in kids {
                render_item(kid, depth + 1, children_of, s, count);
            }
        }
    }

    // Roots: items with no parent at all. (An item whose parent was not pulled is an orphan,
    // rendered separately below.)
    let roots: Vec<&WorkItem> = {
        let mut v: Vec<&WorkItem> = items
            .iter()
            .filter(|it| it.parent_number.is_none())
            .collect();
        v.sort_by_key(|it| it.number);
        v
    };
    for root in &roots {
        render_item(root, 0, &children_of, &mut s, &mut count);
    }

    // Orphan children: parent was not pulled.
    let orphans: Vec<&WorkItem> = {
        let mut v: Vec<&WorkItem> = items
            .iter()
            .filter(|it| {
                it.parent_number
                    .map(|pn| !by_number.contains_key(&pn))
                    .unwrap_or(false)
            })
            .collect();
        v.sort_by_key(|it| it.number);
        v
    };
    for orphan in &orphans {
        // Render as a subtree from the orphan; its own children are still renderable.
        render_item(orphan, 0, &children_of, &mut s, &mut count);
    }

    s
}

/// The ONE app-lifetime Governed-Development state: the last work-item pull (keyed by
/// project id), the per-work-item last-seen `updated_at` baselines, and the set of ids
/// currently flagged CHANGED. The state machine itself is the renderer-free
/// `camerata_ui_core::govdev::GovDevState` (RUST-HEADLESS-CORE-1); this adapter drives
/// it exclusively through `GOV_DEV_STATE.write().apply(GovDevMsg::…)` and renders from
/// its selectors. A `GlobalSignal` persists for the lifetime of the process, so
/// navigating away from Governed Development and back does NOT require a re-pull — the
/// pull is held in memory until Camerata closes or the user pulls again.
pub(in crate::cockpit) static GOV_DEV_STATE: GlobalSignal<GovDevState> =
    Signal::global(GovDevState::new);

/// Returns the pre-rendered issue spine for the chat system prompt (Layer 3b), reading
/// from the app-lifetime `GOV_DEV_STATE` pull cache. Returns `None` when no pull has
/// happened this session (the chat caller omits the layer entirely in that case).
/// Called from `main.rs` to pass the section into `ChatBubble` without exposing the
/// `GOV_DEV_STATE` signal or `WorkItem` type outside this module.
pub(crate) fn pulled_issues_chat_section_for(project_id: &str) -> Option<String> {
    let guard = GOV_DEV_STATE.read();
    // The pull cache is keyed by project id: only the project's own pull is ever returned.
    let items = guard.pulled_for(project_id)?;
    let section = render_pulled_issues_for_chat(items);
    if section.is_empty() {
        None
    } else {
        Some(section)
    }
}

/// Test seam: record a pull of one open issue for `project_id` in the app-lifetime cache the chat
/// reads. Must run inside a Dioxus runtime (the cache is a global signal).
#[cfg(test)]
pub(crate) fn seed_pulled_issue_for_chat_tests(project_id: &str, number: u64, title: &str) {
    GOV_DEV_STATE.write().apply(GovDevMsg::WorkItemsPulled {
        project_id: project_id.to_string(),
        items: vec![WorkItem {
            id: format!("github:me/api#{number}"),
            repo: "me/api".to_string(),
            number,
            title: title.to_string(),
            state: "open".to_string(),
            ..WorkItem::default()
        }],
    });
}

/// The `POST /api/workitems/pull` envelope.
#[derive(Clone, PartialEq, serde::Deserialize, Default)]
pub(in crate::cockpit) struct PullWorkItemsResult {
    #[serde(default)]
    pub items: Vec<WorkItem>,
}

/// One Unit of Work as `GET /api/uows` reports it: the UoW id, the WorkItem it
/// references, and its lifecycle stage. The `id` doubles as the key the existing
/// governed-dev endpoints are keyed by (the server reconciles UoW id ↔ story id), so
/// the reused dev controls below address this UoW through it.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Debug)]
pub(in crate::cockpit) struct UowListEntry {
    pub id: String,
    /// The work item this UoW references, or `None` for a blank/authoring DRAFT UoW that
    /// has not been published to the board yet.
    #[serde(default)]
    pub work_item: Option<WorkItem>,
    #[serde(default)]
    pub stage: UowStage,
    /// `true` when this is a blank/authoring DRAFT UoW (render the authoring panel).
    #[serde(default)]
    pub authoring: bool,
    /// `"findings"` for a unit made from an inspection's findings (a small badge in the list).
    #[serde(default)]
    pub source_kind: Option<String>,
}

/// The `GET /api/uows` envelope.
#[derive(Clone, PartialEq, serde::Deserialize, Default)]
pub(in crate::cockpit) struct UowsResult {
    #[serde(default)]
    pub uows: Vec<UowListEntry>,
}

/// The `POST /api/uow/from-workitem` result. `created=false` means a UoW already
/// existed for that work item (dedup by external ref) and was returned as-is.
#[derive(Clone, PartialEq, serde::Deserialize, Default)]
pub(in crate::cockpit) struct FromWorkItemResult {
    #[serde(default)]
    pub uow_id: String,
    #[serde(default)]
    pub created: bool,
}

/// One comment on a work item (`POST /api/workitems/comments`), flattened for the
/// modal. Mirrors the server's `IssueComment` shape.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Debug, Default)]
pub(in crate::cockpit) struct WorkItemComment {
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub body: String,
    /// ISO-8601 created-at as the tracker returns it; the UI shows it as-is.
    #[serde(default)]
    pub created_at: String,
}

/// The `POST /api/workitems/comments` envelope.
#[derive(Clone, PartialEq, serde::Deserialize, Default)]
pub(in crate::cockpit) struct WorkItemCommentsResult {
    #[serde(default)]
    pub comments: Vec<WorkItemComment>,
}

/// The `POST /api/workitems/assignees` envelope: the repo's assignable user logins
/// (the practical @-mention set).
#[derive(Clone, PartialEq, serde::Deserialize, Default)]
pub(in crate::cockpit) struct WorkItemAssigneesResult {
    #[serde(default)]
    pub users: Vec<String>,
}

/// The `GET /api/me` envelope: the authenticated GitHub login, or `None` when there is no
/// token / the lookup failed (the UI then hides/disables "Assign to me").
#[derive(Clone, PartialEq, serde::Deserialize, Default)]
pub(in crate::cockpit) struct MeResult {
    #[serde(default)]
    pub login: Option<String>,
}

/// The `POST /api/workitems/assign` envelope: the item's UPDATED assignee logins, and the
/// issue's `updated_at` from the same response. On a successful assign the caller
/// re-baselines the change-poll last-seen value to `updated_at` (when non-empty) so
/// assigning does not itself flag the item CHANGED on the next background poll.
#[derive(Clone, PartialEq, serde::Deserialize, Default)]
pub(in crate::cockpit) struct AssignResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub assignees: Vec<String>,
    #[serde(default)]
    pub updated_at: String,
}

/// One row from `POST /api/workitems/updated-check`: the work item's id, its freshly
/// polled updated-at timestamp, and its open/closed state.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Debug, Default)]
pub(in crate::cockpit) struct WorkItemUpdateRow {
    #[serde(default)]
    pub work_item_id: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub state: String,
}

/// The `POST /api/workitems/updated-check` envelope.
#[derive(Clone, PartialEq, serde::Deserialize, Default)]
pub(in crate::cockpit) struct UpdatedCheckResult {
    #[serde(default)]
    pub updates: Vec<WorkItemUpdateRow>,
}

// NOTE (Phase C, RUST-HEADLESS-CORE-1): the poll / change-detection state that used to
// live here as three process-global signals (`UOW_LAST_SEEN`, `UOW_CHANGED`,
// `PULLED_WORK_ITEMS`) plus the pure helpers (`fold_poll_update`,
// `clear_changed_and_bump`, `assignee_label`) moved into the renderer-free
// `camerata_ui_core::govdev` module (its unit tests moved with it). This adapter now
// holds the single `GOV_DEV_STATE` signal above and applies `GovDevMsg`s.

/// The label a work item's State badge shows. Pure mapping over the wire string so
/// any casing / unknown value still renders sensibly. Returns (display, css-modifier).
pub(in crate::cockpit) fn work_item_state_badge(state: &str) -> (&'static str, &'static str) {
    match state.to_ascii_lowercase().as_str() {
        "open" => ("OPEN", "active"),
        "closed" => ("CLOSED", "done"),
        _ => ("UNKNOWN", "neutral"),
    }
}

/// The compact label one work item's row shows in the table's Labels column. Joins
/// with commas; empty -> an em-dash placeholder. Pure so it is unit-testable.
pub(in crate::cockpit) fn labels_summary(labels: &[String]) -> String {
    if labels.is_empty() {
        "—".to_string()
    } else {
        labels.join(", ")
    }
}

/// Whether a work item already has a UoW (dedup display logic). When true, the detail
/// view shows "Open Unit of Work" (and the existing UoW id) instead of a Create button.
/// Matching is by the work item's stable id against each UoW's referenced work item id.
pub(in crate::cockpit) fn existing_uow_for<'a>(
    uows: &'a [UowListEntry],
    work_item_id: &str,
) -> Option<&'a UowListEntry> {
    uows.iter()
        .find(|u| u.work_item.as_ref().is_some_and(|wi| wi.id == work_item_id))
}

/// The button label for the create/open affordance, given whether a UoW already exists.
/// Pure: drives both the table-row action and the detail view consistently.
pub(in crate::cockpit) fn create_or_open_label(has_uow: bool) -> &'static str {
    if has_uow {
        "Open Unit of Work"
    } else {
        "Create Unit of Work from this issue"
    }
}

/// Pull ALL open issues across ALL the active project's repos (`POST /api/workitems/pull`).
/// Manual / user-triggered; no cache. Body is empty (the server uses the active project).
pub(in crate::cockpit) async fn pull_work_items() -> Option<Vec<WorkItem>> {
    reqwest::Client::new()
        .post(format!("{}/api/workitems/pull", crate::bff_base()))
        .json(&serde_json::json!({}))
        .send()
        .await
        .ok()?
        .json::<PullWorkItemsResult>()
        .await
        .ok()
        .map(|r| r.items)
}

/// List all Units of Work with their referenced WorkItem + lifecycle stage
/// (`GET /api/uows`).
pub(in crate::cockpit) async fn fetch_uows() -> Option<Vec<UowListEntry>> {
    reqwest::get(format!("{}/api/uows", crate::bff_base()))
        .await
        .ok()?
        .json::<UowsResult>()
        .await
        .ok()
        .map(|r| r.uows)
}

/// Create a UoW referencing a work item (`POST /api/uow/from-workitem`). Dedups by
/// external ref server-side: an existing UoW comes back with `created=false`.
pub(in crate::cockpit) async fn create_uow_from_work_item(
    work_item_id: &str,
) -> Option<FromWorkItemResult> {
    reqwest::Client::new()
        .post(format!("{}/api/uow/from-workitem", crate::bff_base()))
        .json(&serde_json::json!({ "work_item_id": work_item_id }))
        .send()
        .await
        .ok()?
        .json::<FromWorkItemResult>()
        .await
        .ok()
}

/// One message in the story-authoring clarification chat (mirrors the server's
/// `AuthorChatMessage`). `role` is `"user"` or `"ai"`.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Debug, Default)]
pub(in crate::cockpit) struct AuthorChatMessageView {
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub text: String,
}

/// The story-authoring state of a draft UoW (mirrors the server's `AuthoringState`).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Debug, Default)]
pub(in crate::cockpit) struct AuthoringStateView {
    #[serde(default)]
    pub requirements_prompt: String,
    #[serde(default)]
    pub chat: Vec<AuthorChatMessageView>,
    #[serde(default)]
    pub draft_title: String,
    #[serde(default)]
    pub draft_body: String,
}

/// The subset of the server's `UnitOfWork` the authoring panel reads back from the
/// `POST /api/uow/:id/author` and `GET /api/uow/:id` endpoints.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Debug, Default)]
pub(in crate::cockpit) struct AuthoringUowView {
    #[serde(default)]
    pub story_id: String,
    #[serde(default)]
    pub authoring: Option<AuthoringStateView>,
    #[serde(default)]
    pub work_item: Option<String>,
    /// The normalized parent issue number stored on the draft (set from the authoring
    /// screen). `None` → no parent link will be created at publish time.
    #[serde(default)]
    pub parent_id: Option<String>,
}

/// Create a blank draft UoW to author a story (`POST /api/uow/blank`). When
/// `parent_id` is `Some` and non-empty, it is sent as the `parent_id` field so the
/// server can create a native GitHub sub-issue link at publish time. An empty string
/// or `None` both produce `{ "parent_id": null }` (no parent). Returns the new draft
/// id on success.
pub(in crate::cockpit) async fn create_blank_uow(parent_id: Option<String>) -> Option<String> {
    // Normalize empty → None so the server receives null (not "").
    let pid = parent_id.filter(|s| !s.trim().is_empty());
    let v: serde_json::Value = reqwest::Client::new()
        .post(format!("{}/api/uow/blank", crate::bff_base()))
        .json(&serde_json::json!({ "parent_id": pid }))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    v.get("uow_id").and_then(|x| x.as_str()).map(String::from)
}

/// Delete a UoW entirely (`DELETE /api/uow/:id`). Returns `true` on a 2xx. The UI gates
/// this behind an "are you sure?" confirmation before calling it.
pub(in crate::cockpit) async fn delete_uow(story_id: &str) -> bool {
    reqwest::Client::new()
        .delete(format!(
            "{}/api/uow/{}",
            crate::bff_base(),
            enc_seg(story_id)
        ))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

/// Set (or clear) a draft UoW's parent issue (`POST /api/uow/:id/set-draft-parent`). An
/// empty / whitespace-only `parent_id` clears the parent (sent as null). Returns `true`
/// on a 2xx. The parent is picked on the authoring screen; the publish step consumes the
/// stored value to create a native GitHub sub-issue link.
pub(in crate::cockpit) async fn set_draft_parent(story_id: &str, parent_id: &str) -> bool {
    let pid = parent_id.trim();
    let body = if pid.is_empty() {
        serde_json::json!({ "parent_id": null })
    } else {
        serde_json::json!({ "parent_id": pid })
    };
    reqwest::Client::new()
        .post(format!(
            "{}/api/uow/{}/set-draft-parent",
            crate::bff_base(),
            enc_seg(story_id)
        ))
        .json(&body)
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

/// Fetch a draft UoW's current authoring state (`GET /api/uow/:id`).
pub(in crate::cockpit) async fn fetch_authoring_uow(story_id: &str) -> Option<AuthoringUowView> {
    reqwest::get(format!(
        "{}/api/uow/{}",
        crate::bff_base(),
        enc_seg(story_id)
    ))
    .await
    .ok()?
    .json::<AuthoringUowView>()
    .await
    .ok()
}

/// Send a message to the story-authoring assistant (`POST /api/uow/:id/author`). Returns
/// the updated authoring UoW (with the refreshed draft + chat). `model` is the per-turn
/// model override from the UI selector; an empty string defers to the server's project
/// StoryAuthoring step model (back-compat).
pub(in crate::cockpit) async fn post_author_message(
    story_id: &str,
    message: &str,
    model: &str,
) -> Option<AuthoringUowView> {
    let mut body = serde_json::json!({ "message": message });
    if !model.trim().is_empty() {
        body["model"] = serde_json::Value::String(model.trim().to_string());
    }
    reqwest::Client::new()
        .post(format!(
            "{}/api/uow/{}/author",
            crate::bff_base(),
            enc_seg(story_id)
        ))
        .json(&body)
        .send()
        .await
        .ok()?
        .json::<AuthoringUowView>()
        .await
        .ok()
}

/// The outcome of publishing a drafted story to the board when the server answered
/// (`POST /api/uow/:id/publish`). A delivery refusal and a transport failure are told apart by
/// `delivery_notice::Delivery` (#1097).
pub(in crate::cockpit) enum PublishOutcome {
    /// Published + linked; the UoW is now a normal linked UoW.
    Ok,
    /// The server rejected the publish (4xx) with a human-readable reason.
    Rejected(String),
}

/// Publish a drafted story to the board and link the UoW (`POST /api/uow/:id/publish`).
///
/// A delivery refusal on a client engagement (#785) is `Delivery::Refused` with the notice to
/// show under the button (#1097); a transport failure is `Delivery::Failed`.
pub(in crate::cockpit) async fn post_publish(
    story_id: &str,
    repo: &str,
) -> crate::delivery_notice::Delivery<PublishOutcome> {
    use crate::delivery_notice::Delivery;
    let url = format!(
        "{}/api/uow/{}/publish",
        crate::bff_base(),
        enc_seg(story_id)
    );
    let resp = match reqwest::Client::new()
        .post(url)
        .json(&serde_json::json!({ "repo": repo }))
        .send()
        .await
    {
        Ok(r) => r,
        Err(_) => return Delivery::Failed,
    };
    if resp.status().is_success() {
        return Delivery::Done(PublishOutcome::Ok);
    }
    // The server returns { "error": "<why>" } for an AppError 4xx/5xx, or the refusal body on a
    // client engagement.
    let v = resp.json::<serde_json::Value>().await.unwrap_or_default();
    Delivery::from_answer(&v, |v| {
        let reason = v
            .get("error")
            .or_else(|| v.get("message"))
            .and_then(|r| r.as_str().map(String::from))
            .unwrap_or_else(|| "Could not publish the story.".to_string());
        Some(PublishOutcome::Rejected(reason))
    })
}

/// Re-pull a single work item (`POST /api/workitems/refresh`).
pub(in crate::cockpit) async fn refresh_work_item(work_item_id: &str) -> Option<WorkItem> {
    let v: serde_json::Value = reqwest::Client::new()
        .post(format!("{}/api/workitems/refresh", crate::bff_base()))
        .json(&serde_json::json!({ "work_item_id": work_item_id }))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    serde_json::from_value(v.get("item")?.clone()).ok()
}

/// Resolve the authenticated GitHub login (`GET /api/me`). `None` when there is no token
/// or the lookup failed, in which case the caller hides / disables "Assign to me".
pub(in crate::cockpit) async fn fetch_me_login() -> Option<String> {
    reqwest::get(format!("{}/api/me", crate::bff_base()))
        .await
        .ok()?
        .json::<MeResult>()
        .await
        .ok()
        .and_then(|r| r.login)
        .filter(|l| !l.is_empty())
}

/// Assign `assignee` (a login) to a work item's source issue (`POST /api/workitems/assign`).
/// Returns the full [`AssignResult`] (updated assignee logins + `updated_at`) on success, a
/// delivery refusal with the notice to show under the control on a client engagement (#1282)
/// or a failure for any other reason (the caller toasts). The UI passes the current user's
/// login for "assign to me", and uses `updated_at` to re-baseline the change-poll last-seen
/// value so the assign itself does not flag the item CHANGED on the next poll.
pub(in crate::cockpit) async fn assign_work_item(
    work_item_id: &str,
    assignee: &str,
) -> crate::delivery_notice::Delivery<AssignResult> {
    use crate::delivery_notice::Delivery;
    let answer: Option<serde_json::Value> = async {
        reqwest::Client::new()
            .post(format!("{}/api/workitems/assign", crate::bff_base()))
            .json(&serde_json::json!({ "work_item_id": work_item_id, "assignee": assignee }))
            .send()
            .await
            .ok()?
            .json()
            .await
            .ok()
    }
    .await;
    let Some(v) = answer else {
        return Delivery::Failed;
    };
    Delivery::from_answer(&v, |v| {
        if v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false) {
            serde_json::from_value::<AssignResult>(v.clone()).ok()
        } else {
            None
        }
    })
}

/// Background "has anything changed?" probe (`POST /api/workitems/updated-check`). Takes
/// `(work_item_id, repo, number)` triples so the server can batch ONE list call per repo.
/// Returns the update rows, or `None` on any failure (a failed poll is silent: the caller
/// retains prior state and never toasts).
pub(in crate::cockpit) async fn check_work_items_updated(
    items: &[(String, String, u64)],
) -> Option<Vec<WorkItemUpdateRow>> {
    let payload: Vec<serde_json::Value> = items
        .iter()
        .map(|(id, repo, number)| {
            serde_json::json!({ "work_item_id": id, "repo": repo, "number": number })
        })
        .collect();
    reqwest::Client::new()
        .post(format!("{}/api/workitems/updated-check", crate::bff_base()))
        .json(&serde_json::json!({ "items": payload }))
        .send()
        .await
        .ok()?
        .json::<UpdatedCheckResult>()
        .await
        .ok()
        .map(|r| r.updates)
}

/// Comment back onto the source issue (`POST /api/workitems/comment`). Returns the
/// comment url on success.
pub(in crate::cockpit) async fn comment_on_work_item(
    work_item_id: &str,
    body: &str,
) -> crate::delivery_notice::Delivery<String> {
    use crate::delivery_notice::Delivery;
    let answer: Option<serde_json::Value> = async {
        reqwest::Client::new()
            .post(format!("{}/api/workitems/comment", crate::bff_base()))
            .json(&serde_json::json!({ "work_item_id": work_item_id, "body": body }))
            .send()
            .await
            .ok()?
            .json()
            .await
            .ok()
    }
    .await;
    let Some(v) = answer else {
        return Delivery::Failed;
    };
    Delivery::from_answer(&v, |v| {
        // `ok` must be truthy; surface the url it returns.
        if v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false) {
            Some(
                v.get("url")
                    .and_then(|u| u.as_str())
                    .unwrap_or_default()
                    .to_string(),
            )
        } else {
            None
        }
    })
}

/// Set (link) a parent issue for a work item (`POST /api/workitems/set-parent`). The number
/// is sent as a string; the server normalizes `"42"` / `"#42"`. A delivery refusal on a client
/// engagement is `Delivery::Refused` with the notice to show under the control (#1097); any
/// other answer is `Done(Ok(()))` on success or `Done(Err(message))` with the server's reason;
/// a transport or parse failure is `Failed`.
pub(in crate::cockpit) async fn set_work_item_parent(
    work_item_id: &str,
    parent_number: &str,
) -> crate::delivery_notice::Delivery<Result<(), String>> {
    use crate::delivery_notice::Delivery;
    let Ok(res) = reqwest::Client::new()
        .post(format!("{}/api/workitems/set-parent", crate::bff_base()))
        .json(&serde_json::json!({
            "work_item_id": work_item_id,
            "parent_number": parent_number,
        }))
        .send()
        .await
    else {
        return Delivery::Failed;
    };
    let Ok(v) = res.json::<serde_json::Value>().await else {
        return Delivery::Failed;
    };
    Delivery::from_answer(&v, |v| {
        if v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false) {
            Some(Ok(()))
        } else {
            Some(Err(v
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("could not set parent")
                .to_string()))
        }
    })
}

/// Read the COMMENTS on a work item (`POST /api/workitems/comments`). Degrades to an
/// empty list (server returns `{ comments: [] }` token-less / on error).
pub(in crate::cockpit) async fn fetch_work_item_comments(
    work_item_id: &str,
) -> Vec<WorkItemComment> {
    let res = reqwest::Client::new()
        .post(format!("{}/api/workitems/comments", crate::bff_base()))
        .json(&serde_json::json!({ "work_item_id": work_item_id }))
        .send()
        .await
        .ok();
    match res {
        Some(r) => r
            .json::<WorkItemCommentsResult>()
            .await
            .ok()
            .map(|r| r.comments)
            .unwrap_or_default(),
        None => Vec::new(),
    }
}

/// Read the assignable users for a work item's repo (`POST /api/workitems/assignees`).
/// Degrades to an empty list (server returns `{ users: [] }` token-less / on error).
pub(in crate::cockpit) async fn fetch_work_item_assignees(work_item_id: &str) -> Vec<String> {
    let res = reqwest::Client::new()
        .post(format!("{}/api/workitems/assignees", crate::bff_base()))
        .json(&serde_json::json!({ "work_item_id": work_item_id }))
        .send()
        .await
        .ok();
    match res {
        Some(r) => r
            .json::<WorkItemAssigneesResult>()
            .await
            .ok()
            .map(|r| r.users)
            .unwrap_or_default(),
        None => Vec::new(),
    }
}

/// Detect an ACTIVE `@<partial>` mention token at the END of the comment text, for the
/// autocomplete dropdown. Pragmatic approach: we look only at the LAST whitespace-
/// separated token of the whole value. If it starts with `@` and contains no further
/// `@`, the part after the `@` is the active partial (possibly empty, right after
/// typing `@`). Returns `None` when there is no active token (the dropdown stays hidden).
///
/// KNOWN LIMITATION: this tracks the tail of the value, not the caret. Editing a mention
/// in the MIDDLE of already-typed text does not re-open the dropdown. Full mid-text caret
/// tracking is a follow-up; the tail case covers the overwhelming common path (type then
/// mention).
pub(in crate::cockpit) fn active_mention_partial(value: &str) -> Option<&str> {
    // A trailing whitespace means the user just finished a token (e.g. a completed
    // mention + space): there is no ACTIVE token, so the dropdown closes.
    if value.is_empty() || value.ends_with(char::is_whitespace) {
        return None;
    }
    // The last whitespace-delimited token is the active one.
    let last = value.rsplit(char::is_whitespace).next()?;
    let partial = last.strip_prefix('@')?;
    // A second `@` inside the token (e.g. an email-ish `a@b`) is not a mention token.
    if partial.contains('@') {
        return None;
    }
    Some(partial)
}

/// Replace the trailing active `@<partial>` token in `value` with `@<login> ` (trailing
/// space so the user keeps typing after the completed mention). Pure; used when the user
/// clicks a dropdown suggestion. If there is no active token, appends `@<login> `.
pub(in crate::cockpit) fn apply_mention_selection(value: &str, login: &str) -> String {
    match active_mention_partial(value) {
        Some(partial) => {
            // Trim exactly the trailing `@partial` (its byte length) off the value.
            let token_len = 1 + partial.len(); // the `@` plus the partial
            let keep = &value[..value.len() - token_len];
            format!("{keep}@{login} ")
        }
        None => {
            let mut out = value.to_string();
            if !out.is_empty() && !out.ends_with(' ') && !out.ends_with('\n') {
                out.push(' ');
            }
            out.push('@');
            out.push_str(login);
            out.push(' ');
            out
        }
    }
}

/// Filter the assignable logins by the active partial (case-insensitive prefix-ish
/// `contains` match), capped to a short dropdown. An empty partial returns the first
/// few (so typing a bare `@` shows the set). Pure; unit-tested.
pub(in crate::cockpit) fn filter_mention_candidates(
    users: &[String],
    partial: &str,
) -> Vec<String> {
    let needle = partial.to_lowercase();
    users
        .iter()
        .filter(|u| needle.is_empty() || u.to_lowercase().contains(&needle))
        .take(8)
        .cloned()
        .collect()
}
