use super::*;

// ── The host ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
thread_local! {
    /// Test seam: the DOM ids focus was sent to, in order. SSR has no focus, but it can prove
    /// which element the app asked to focus.
    pub(in crate::cockpit) static FOCUS_LOG: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Move real keyboard focus to the element with this DOM id (a no-op when there is none). THE
/// focus call: the viewer, the pane and the hub's return all go through it.
pub(in crate::cockpit) fn focus_element(id: &str) {
    #[cfg(test)]
    FOCUS_LOG.with(|l| l.borrow_mut().push(id.to_string()));
    dioxus::document::eval(&format!(
        "var el=document.getElementById('{id}');if(el)el.focus();"
    ));
}

/// [`focus_element`] on `id`, or on `other` when the page has no `id`.
fn focus_first_of(id: &str, other: &str) {
    #[cfg(test)]
    FOCUS_LOG.with(|l| l.borrow_mut().push(id.to_string()));
    dioxus::document::eval(&format!(
        "var el=document.getElementById('{id}')||document.getElementById('{other}');if(el)el.focus();"
    ));
}

/// [`focus_element`] that leaves the page where it is scrolled.
pub(in crate::cockpit) fn focus_element_in_place(id: &str) {
    #[cfg(test)]
    FOCUS_LOG.with(|l| l.borrow_mut().push(id.to_string()));
    dioxus::document::eval(&format!(
        "var el=document.getElementById('{id}');if(el)el.focus({{preventScroll:true}});"
    ));
}

/// [`focus_element`] on something that is drawn a moment later, for as long as the keyboard stays
/// where it is now. A field that is locked is no place for it; the page shows it all the same.
pub(in crate::cockpit) fn focus_when_there(id: &str) {
    #[cfg(test)]
    FOCUS_LOG.with(|l| l.borrow_mut().push(id.to_string()));
    dioxus::document::eval(&format!(
        "var from=null,tries=0;(function look(){{\
            if(tries===1)from=document.activeElement;\
            var el=document.getElementById('{id}');\
            if(tries>1&&document.activeElement!==from)return;\
            if(el&&tries>0){{el.scrollIntoView({{block:'center'}});el.focus({{preventScroll:true}});return;}}\
            if(tries++<100)setTimeout(look,50);\
        }})();"
    ));
}

/// [`focus_element_in_place`], when the keyboard is nowhere: the element that had it is gone, or
/// only the page around everything has it.
pub(in crate::cockpit) fn focus_when_nothing_has_it(id: &str) {
    #[cfg(test)]
    FOCUS_LOG.with(|l| l.borrow_mut().push(id.to_string()));
    let page = super::super::app::CONSOLE_PAGE;
    dioxus::document::eval(&format!(
        "var el=document.getElementById('{id}'),a=document.activeElement;\
         if(el&&(!a||a===document.body||a.id==='{page}'))el.focus({{preventScroll:true}});"
    ));
}

/// The keyboard goes to the first of `ids` that is on the page and takes it. When what had it goes
/// a moment later, because the same answer or change took it away, the next one gets it.
/// `only_if_lost`: nothing happens while something still has it.
pub(in crate::cockpit) fn focus_first_there(ids: &[&str], only_if_lost: bool) {
    #[cfg(test)]
    FOCUS_LOG.with(|l| l.borrow_mut().push(ids.join(" or ")));
    let page = super::super::app::CONSOLE_PAGE;
    let list = serde_json::json!(ids);
    dioxus::document::eval(&format!(
        "var go=function(){{{list}.some(function(id){{var el=document.getElementById(id);\
            if(!el)return false;el.focus({{preventScroll:true}});\
            return document.activeElement===el;}});}};\
         var look=function(){{var a=document.activeElement;\
            if(!a||a===document.body||a.id==='{page}')go();}};\
         if({only_if_lost})look();else go();\
         setTimeout(look,50);"
    ));
}

/// [`focus_element_in_place`], unless the reviewer has gone on to another field meanwhile: a form
/// that closes after a slow answer does not take the keyboard from what is typed now.
pub(in crate::cockpit) fn focus_unless_typing(id: &str) {
    #[cfg(test)]
    FOCUS_LOG.with(|l| l.borrow_mut().push(id.to_string()));
    dioxus::document::eval(&format!(
        "var el=document.getElementById('{id}'),a=document.activeElement;\
         if(el&&!(a&&a.matches('input,textarea,select')&&!a.closest('.tree-right')))\
         el.focus({{preventScroll:true}});"
    ));
}

/// The attribute of a button that takes the first click of a double click and not the second. A
/// decision changes what is under the pointer: the second click would decide the row, or accept
/// the text, that has just come up there.
pub(in crate::cockpit) const TAKES_ONE_CLICK: &str = "[data-one-click]";

/// Install, once per page, what [`TAKES_ONE_CLICK`] says.
pub(in crate::cockpit) fn stop_second_clicks() {
    dioxus::document::eval(&format!(
        "if(!window.__camerataOneClick){{window.__camerataOneClick=true;\
         window.addEventListener('click',(e)=>{{\
         if(e.detail>1&&e.target.closest&&e.target.closest('{TAKES_ONE_CLICK}'))\
         {{e.stopImmediatePropagation();e.preventDefault();}}}},true);}}"
    ));
}

/// Put the page's focus back on the viewer root (after a prompt closes).
fn focus_viewer() {
    focus_element(VIEWER_ID);
}

/// When the Rule Hub closes, give the keyboard back to where it was opened from: the viewer
/// (its own host does that, so this stays out of its way) or the detail pane, on the finding the
/// cursor is still on, so the pane's keys work without a click. Called once, at the results root,
/// beside the hub. `slot` is the viewer's registration, whose `open` says whether it is up.
pub(in crate::cockpit) fn use_hub_focus_return(
    hub: Signal<Option<RuleHubRequest>>,
    slot: Option<ViewerSlot>,
) {
    let mut was_open = use_signal(|| false);
    use_effect(move || {
        let now = hub.read().is_some();
        if *was_open.peek() && !now {
            let viewer_open =
                slot.is_some_and(|s| s.0.peek().as_ref().is_some_and(|l| *l.open.peek()));
            if hub_close_focus(viewer_open) == FocusReturn::Pane {
                focus_first_of(
                    super::super::scan::DETAIL_PANE_ID,
                    super::super::tree::TREE_REGION_ID,
                );
            }
        }
        was_open.set(now);
    });
}

/// Script that brings the element matching `selector` (the selected row of a list) into view with
/// the minimum scroll, so a selection already on screen does not jump. Two animation frames: the
/// first lets Dioxus apply the new selection class, the second runs after the browser has laid it
/// out. THE follow-scroll: the references list and the stacked view's cards both use it.
pub(in crate::cockpit) fn scroll_selected_js(selector: &str) -> String {
    format!(
        "requestAnimationFrame(function(){{requestAnimationFrame(function(){{\
var e=document.querySelector('{selector}');\
if(e){{e.scrollIntoView({{block:'nearest'}});}}}});}});"
    )
}

/// Keep the element matching `selector` on screen after a key moved the selection.
pub(in crate::cockpit) fn follow_selected(selector: &str) {
    dioxus::document::eval(&scroll_selected_js(selector));
}

/// The selector of the selected row in the references list.
pub(super) const SELECTED_REF: &str = ".cv-ref-sel";

/// Keep the selected reference on screen after an arrow key moved it.
fn follow_selected_ref() {
    follow_selected(SELECTED_REF);
}

/// Set the scroll container's `scrollTop`.
fn set_dom_scroll(px: f64) {
    dioxus::document::eval(&format!(
        "var e=document.getElementById('{SCROLL_ID}');if(e)e.scrollTop={px};"
    ));
}

/// How a finding's row relates to what the table shows.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::cockpit) enum Reach {
    /// On screen: the cursor can land on it.
    Visible,
    /// A row of the table, hidden only by these collapsed groups. Toggling them makes it visible.
    NeedsExpand(Vec<GroupKey>),
    /// Not a row of the table any more (it was decided and left, or the table was rebuilt).
    Gone,
    /// A row, but a column filter hides it.
    Filtered,
    /// The table is grouped by a column this code cannot read a value from.
    Unresolvable,
}

/// What a finding that has left the table (it was decided) is told. THE wording: the viewer's
/// status line and the stacked view's toast both show it, and only this case offers the way back.
pub(in crate::cockpit) const GONE_PROBLEM: &str =
    "That finding has left the table. Undo its decision to bring it back.";

impl Reach {
    /// The status line for a finding the cursor cannot be aimed at. `None` when it can.
    pub(in crate::cockpit) fn problem(&self) -> Option<&'static str> {
        match self {
            Reach::Visible | Reach::NeedsExpand(_) => None,
            Reach::Gone => Some(GONE_PROBLEM),
            Reach::Filtered => Some("That finding is hidden by a filter"),
            Reach::Unresolvable => Some("Could not open the group that holds that finding"),
        }
    }
}

/// Where `key`'s row stands, and which collapsed groups hide it.
///
/// The group keys come from the table's own `grouping`, one prefix per depth, so a different
/// grouping (an order preset) needs no change here. A cursor aimed at a row that is not visible
/// would clamp to row 0 without a word, so callers must check this first.
pub(in crate::cockpit) fn plan_reach(
    state: &chorale_core::TableState<FindingView>,
    key: &str,
) -> Reach {
    let Some((_, row)) = state.rows.iter().find(|(_, f)| finding_key(f) == key) else {
        return Reach::Gone;
    };
    if !chorale_core::filtered_sorted_rows(state)
        .iter()
        .any(|f| finding_key(f) == key)
    {
        return Reach::Filtered;
    }
    let mut values: Vec<String> = Vec::new();
    let mut hiding = Vec::new();
    for column in &state.grouping {
        let Some(def) = state.columns.iter().find(|c| c.id == *column) else {
            return Reach::Unresolvable;
        };
        values.push((def.accessor)(row).to_csv_string());
        let group = GroupKey::from_values(&values);
        if state.collapsed_groups.contains(&group) {
            hiding.push(group);
        }
    }
    if hiding.is_empty() {
        Reach::Visible
    } else {
        Reach::NeedsExpand(hiding)
    }
}

/// Make `key`'s row visible by opening the groups that hide it (and only those). `Err` carries
/// the status line when it cannot be reached; nothing is changed then.
pub(in crate::cockpit) fn reach_finding(
    handle: UseTableHandle<FindingView>,
    key: &str,
) -> Result<(), &'static str> {
    let plan = plan_reach(&handle.signal().peek(), key);
    match plan {
        Reach::Visible => Ok(()),
        Reach::NeedsExpand(groups) => {
            for group in groups {
                handle.toggle_group(group);
            }
            Ok(())
        }
        other => Err(other.problem().unwrap_or("That finding cannot be reached")),
    }
}

/// The rows the queue shows, in the order it shows them, filters applied.
fn ordered_rows(handle: UseTableHandle<FindingView>) -> Vec<FindingView> {
    chorale_core::filtered_sorted_rows(&handle.signal().peek())
}

pub(super) fn navigable_keys(rows: &[FindingView]) -> HashSet<String> {
    rows.iter().map(finding_key).collect()
}

/// Everything the viewer needs from the Queue's table, registered by `FindingsTable`.
///
/// The viewer is hosted at the results root ([`ViewerRoot`]) and not inside the table: every
/// overlay in this app is, because an overlay mounted as a sibling of a chorale table has left a
/// ghost node swallowing the next click in the desktop webview (`RuleDetailModal`). So the table
/// hands over this link instead. Every field is a Copy signal, a stable callback, or data frozen
/// for the table's lifetime, so a link registered once never goes stale: `apply_disposition` and
/// `on_undo` are `use_callback` handles, which always run the latest render's closure.
#[derive(Clone)]
pub(in crate::cockpit) struct ViewerLink {
    pub handle: UseTableHandle<FindingView>,
    /// THE cursor. The viewer reads and writes it; it has no other notion of "current".
    pub cursor: Signal<RowCursor>,
    pub visible_keys: Memo<Vec<String>>,
    pub dispositions: Signal<HashMap<String, Disposition>>,
    /// Every queue row, for the gutter (decided findings included).
    pub all_findings: Arc<Vec<FindingView>>,
    /// The inspected commit per repo, from the report's `audited_refs`.
    pub shas: Arc<HashMap<String, String>>,
    /// Repos whose scan and audit recorded different commits (the viewer says so).
    pub sha_conflicts: Arc<HashSet<String>>,
    pub project_id: String,
    pub open: Signal<bool>,
    pub undo_entry: Signal<Option<UndoEntry>>,
    pub now_ms: Signal<u64>,
    pub on_undo: Callback<()>,
    /// The pane's own disposition path. The viewer calls it; it has none of its own. Answers
    /// `true` only when a disposition was actually written.
    pub apply_disposition: Callback<(TriageState, String), bool>,
    /// Close the viewer and put DOM focus back on the pane.
    pub on_close: Callback<()>,
    /// Open the finding modal on the focused finding (the "too large" fallback surface).
    pub on_open_modal: Callback<()>,
    /// The origin remote the scan recorded per repo (tokenless), so `Y` can add a GitHub URL.
    pub origins: Arc<HashMap<String, String>>,
    /// The rule directive per rule id, for the popover. The same map the finding modal reads.
    pub descriptions: Arc<HashMap<String, String>>,
    /// Open the Rule Hub (`H`, and the rule id in the popover). The hub is hosted at the
    /// results root above the viewer; closing it leaves the viewer as it was.
    pub on_open_hub: Callback<RuleHubRequest>,
}

impl PartialEq for ViewerLink {
    fn eq(&self, other: &Self) -> bool {
        self.handle == other.handle
            && self.cursor == other.cursor
            && self.visible_keys == other.visible_keys
            && self.dispositions == other.dispositions
            && Arc::ptr_eq(&self.all_findings, &other.all_findings)
            && Arc::ptr_eq(&self.shas, &other.shas)
            && Arc::ptr_eq(&self.sha_conflicts, &other.sha_conflicts)
            && self.project_id == other.project_id
            && self.open == other.open
            && self.undo_entry == other.undo_entry
            && self.now_ms == other.now_ms
            && self.on_undo == other.on_undo
            && self.apply_disposition == other.apply_disposition
            && self.on_close == other.on_close
            && self.on_open_modal == other.on_open_modal
            && Arc::ptr_eq(&self.origins, &other.origins)
            && Arc::ptr_eq(&self.descriptions, &other.descriptions)
            && self.on_open_hub == other.on_open_hub
    }
}

/// Whether the Rule Hub is open, shared by the results root (which owns the hub) with the viewer
/// (which opens it with `H`, disarms its keys while it is up, and takes focus back when it
/// closes). Provided as context; a viewer mounted without it simply never sees the hub open.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::cockpit) struct ViewerHubOpen(pub Signal<Option<RuleHubRequest>>);

/// Where the Queue registers its [`ViewerLink`]. Provided by the results view.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::cockpit) struct ViewerSlot(pub Signal<Option<ViewerLink>>);

/// The live undo bar. It owns the ticker's subscription: `now_ms` changes four times a second
/// for five seconds after each decision, and only this small component re-renders for it.
#[component]
pub(in crate::cockpit) fn ViewerUndoBar(
    undo_entry: Signal<Option<UndoEntry>>,
    now_ms: Signal<u64>,
    on_undo: Callback<()>,
    /// A DOM id for the Undo button, so a surface that shows this bar beside the pane's own
    /// (which has an Undo too) can be told apart from it.
    #[props(default)]
    button_id: Option<String>,
) -> Element {
    let Some(u) = undo_banner_of(&undo_entry.read(), *now_ms.read()) else {
        return rsx! {};
    };
    rsx! {
        div { class: "pane-undo cv-undo",
            span { class: "pane-undo-msg", "{u.message}" }
            button {
                class: "btn-edit-sm pane-undo-btn",
                id: button_id,
                onclick: move |_| on_undo.call(()),
                "Undo"
            }
            span { class: "pane-undo-left", "{u.seconds_left}s" }
        }
    }
}

/// The viewer's host at the results root. Renders nothing until the Queue has registered a link
/// and opened the viewer; then it resolves the finding the cursor is on and mounts
/// [`CodeViewerHost`] on it, keyed by that finding inside a list of one (a lone `key` is
/// ignored by the differ).
#[component]
pub(in crate::cockpit) fn ViewerRoot() -> Element {
    let slot = try_use_context::<ViewerSlot>();
    let hub = try_use_context::<ViewerHubOpen>();
    let cache = try_use_context::<Signal<ViewerCache>>();
    let local_cache = use_signal(ViewerCache::new);
    let cache = cache.unwrap_or(local_cache);
    let mut history = use_signal(Vec::<HistoryEntry>::new);
    let mut status = use_signal(|| Option::<String>::None);
    let mut help = use_signal(|| false);
    // The last answer the LRU would not keep, for as long as this viewer stays open.
    let mut session = use_signal(SessionCopy::new);
    // The finding that came up by itself after a decision, by its key. It is kept here because the
    // host below is a new one for every finding.
    let guard = use_decide_guard::<String>(NEXT_FINDING_JUST_CAME);

    let Some(link) = slot.and_then(|s| s.0.read().clone()) else {
        return rsx! {};
    };
    if !*link.open.read() {
        return rsx! {};
    }
    // The ONE cursor, resolved the way the pane resolves it. Nothing here reads the undo clock:
    // that is the undo bar's subscription, not the viewer's.
    let resolved = link.cursor.read().resolve(&link.visible_keys.read());
    let finding = resolved.key().and_then(|k| {
        link.all_findings
            .iter()
            .find(|f| finding_key(f) == k)
            .cloned()
    });
    let close = link.on_close;
    let on_close = Callback::new(move |()| {
        // A new viewing starts with a clean history, no stale status line, and nothing kept
        // from this one.
        history.write().clear();
        status.set(None);
        help.set(false);
        session.write().clear();
        close.call(());
    });
    let Some(finding) = finding else {
        return rsx! {
            div { class: "rule-modal-overlay cv-overlay", onclick: move |_| on_close.call(()),
                div { class: "cv-panel cv-empty",
                    crate::cockpit::esc::EscLayer { on_close: move |()| on_close.call(()) }
                    p { class: "cv-note-text", "No finding focused. Click a row first." }
                    button { class: "btn-edit-sm", onclick: move |_| on_close.call(()), "Close" }
                }
            }
        };
    };
    // `key` is honoured only when the differ compares the children of a list, so the host is
    // rendered as a list of one: another finding is then a new host, not the old one re-run
    // with new props (which would keep the first finding's fetch, block and scroll).
    let host_key = dom_key(&finding_key(&finding));
    rsx! {
        for host_key in [host_key] {
            CodeViewerHost {
                key: "{host_key}",
                finding: finding.clone(),
                link: link.clone(),
                cache,
                session,
                history,
                status,
                help,
                hub,
                guard,
                on_close,
            }
        }
    }
}

/// How long a scroll must rest before the viewer asks for a new page of a windowed file.
const PAGE_DEBOUNCE_MS: u64 = 150;

/// How long the pointer must rest on the finding's line or a gutter dot before the popover shows.
const HOVER_DELAY_MS: u64 = 250;

/// How long after the pointer leaves before the popover goes, so it can be reached to click.
const HOVER_GRACE_MS: u64 = 200;

/// The in-file search while the host holds it.
#[derive(Clone, PartialEq, Default)]
struct SearchState {
    needle: String,
    /// The field is open. Closed with a needle left, the matches stay highlighted until the
    /// next navigation.
    field_open: bool,
    /// The match Enter steps from.
    current: Option<usize>,
    /// The last step wrapped past an end.
    wrapped: bool,
}

/// The references request while the host holds it.
#[derive(Clone, PartialEq)]
struct RefsState {
    symbol: String,
    load: RefsLoad,
    selected: usize,
}

/// The file whose view is a reference (not the finding's own), else `None`.
pub(super) fn reference_path(finding_path: &str, viewing: Option<&String>) -> Option<String> {
    viewing.filter(|p| p.as_str() != finding_path).cloned()
}

/// THE STATEFUL VIEWER. Mounted while the viewer is open, keyed by the focused finding's key in
/// a list of one (see `ViewerRoot`).
#[component]
#[allow(clippy::too_many_lines)]
pub(in crate::cockpit) fn CodeViewerHost(
    /// The finding the queue's cursor is on.
    finding: FindingView,
    link: ViewerLink,
    cache: Signal<ViewerCache>,
    session: Signal<SessionCopy>,
    history: Signal<Vec<HistoryEntry>>,
    status: Signal<Option<String>>,
    help: Signal<bool>,
    #[props(default)] hub: Option<ViewerHubOpen>,
    guard: DecideGuard<String>,
    on_close: Callback<()>,
) -> Element {
    let ViewerLink {
        handle,
        cursor,
        visible_keys,
        dispositions,
        all_findings,
        shas,
        sha_conflicts,
        project_id,
        undo_entry,
        now_ms,
        on_undo,
        apply_disposition,
        on_open_modal,
        origins,
        descriptions,
        on_open_hub,
        ..
    } = link;
    let key = finding_key(&finding);
    let sha = shas.get(&finding.repo).cloned().unwrap_or_default();
    let sha_conflict = sha_conflicts.contains(&finding.repo);
    let violation_line = finding.line;
    let mut cursor = cursor;
    let mut status = status;
    let mut help = help;
    let toasts = try_use_context::<Signal<Vec<crate::toast::Toast>>>();

    // Per-finding state. `ViewerRoot` mounts a new host (a keyed list of one) for each finding,
    // so all of this starts clean when the cursor moves.
    let initial_top = scroll_top_for_line(
        violation_line,
        CODE_LINE_H_PX,
        DEFAULT_VIEWPORT_PX,
        usize::MAX / 64,
    );
    let mut scroll_top = use_signal(|| initial_top);
    // The exact scroll position, written by the scroll handler and read only by the scroll
    // keys. Nothing reads it in render, so writing it re-renders nothing. (`scroll_top` is
    // quantised to 25 lines so a slow scroll does not re-render on every pixel.)
    let mut last_scroll = use_signal(|| initial_top);
    let mut viewport = use_signal(|| DEFAULT_VIEWPORT_PX);
    let mut line_cursor = use_signal(|| Option::<usize>::None);
    let mut goto = use_signal(|| Option::<String>::None);
    let mut goto_error = use_signal(|| Option::<String>::None);
    let mut prompt = use_signal(|| Option::<TriageState>::None);
    let mut prompt_reason = use_signal(String::new);
    // What is typed for this finding stays when the prompt, the viewer or the page goes.
    let texts = crate::cockpit::kept_texts::use_texts(&project_id);
    let text_of = {
        let key = key.clone();
        move |state: TriageState| TextOf::decision(key.clone(), state)
    };
    let text_place = format!("{}:{}", finding.path, finding.line);
    let mut around = use_signal(|| Option::<usize>::None);
    // The debounce for paging a windowed file; neither is read in render.
    let mut page_target = use_signal(|| Option::<usize>::None);
    let mut page_timer = use_signal(|| false);
    // THIS finding's enclosing block, decided once from the first answer that can be trusted
    // (see `block_for`) and never replaced by a page or a cached answer for another line.
    // `None` is "not decided yet"; `Some(None)` is "this file has no block".
    let mut block = use_signal(|| Option::<Option<BlockView>>::None);
    // A file other than the finding's own that a symbol reference opened. A reference is a code
    // location, not a finding: it never moves the cursor.
    let mut viewing = use_signal(|| Option::<String>::None);
    let mut search = use_signal(|| Option::<SearchState>::None);
    let mut symbol_prompt = use_signal(|| Option::<(String, Option<String>)>::None);
    let mut refs = use_signal(|| Option::<RefsState>::None);
    let mut pinned = use_signal(|| false);
    let mut hover_line = use_signal(|| Option::<usize>::None);
    let mut hover_gen = use_signal(|| 0_u64);

    let view_path = reference_path(&finding.path, (*viewing.read()).as_ref())
        .unwrap_or_else(|| finding.path.clone());
    let in_reference = view_path != finding.path;
    let hub_open = hub.is_some_and(|h| h.0.read().is_some());

    let file_key = FileKey {
        repo: finding.repo.clone(),
        sha: sha.clone(),
        path: view_path.clone(),
    };

    // The fetch. A cached file answers without a request; an answer the LRU will not keep is
    // held for this open only. Either way the finding's own block is settled once. The answer
    // carries the key it was fetched for, so a file that is still loading is never drawn under
    // the path of the one before it.
    let file_res = use_resource({
        let finding = finding.clone();
        let sha = sha.clone();
        let project_id = project_id.clone();
        move || {
            let shown = reference_path(&finding.path, (*viewing.read()).as_ref());
            let is_reference = shown.is_some();
            let path = shown.unwrap_or_else(|| finding.path.clone());
            let wanted = around().unwrap_or(finding.line);
            let (repo, line) = (finding.repo.clone(), finding.line);
            let (sha, project_id) = (sha.clone(), project_id.clone());
            let file_key = FileKey {
                repo: repo.clone(),
                sha: sha.clone(),
                path: path.clone(),
            };
            let mut cache = cache;
            let mut session = session;
            async move {
                let result = async {
                    let hit = cache.write().get(&file_key, wanted);
                    let held = session.peek().lookup(&file_key, wanted);
                    let view = if let Some(hit) = hit.or(held) {
                        hit
                    } else {
                        let got = fetch_source_file(
                            &repo,
                            &path,
                            Some(&sha),
                            Some(wanted),
                            Some(&project_id),
                        )
                        .await?;
                        let view = Arc::new(got);
                        let kept = cache.write().put(file_key.clone(), Arc::clone(&view));
                        if !kept {
                            session.write().put(file_key.clone(), Arc::clone(&view));
                        }
                        view
                    };
                    if !is_reference && block.peek().is_none() {
                        let decided = match block_for(&view, line) {
                            Some(b) => b,
                            None => {
                                fetch_block(&repo, &path, line, Some(&sha), Some(&project_id)).await
                            }
                        };
                        block.set(Some(decided));
                    }
                    Some(view)
                }
                .await;
                (file_key, result)
            }
        }
    });

    // Prefetch the next finding's file in this group, once, in the background.
    use_effect({
        let finding = finding.clone();
        let project_id = project_id.clone();
        move || {
            let ordered = ordered_rows(handle);
            let Some((repo, path, line)) =
                prefetch_target(&ordered, &dispositions.peek(), &finding)
            else {
                return;
            };
            let sha = shas.get(&repo).cloned().unwrap_or_default();
            if sha.is_empty() {
                return;
            }
            let fk = FileKey {
                repo: repo.clone(),
                sha: sha.clone(),
                path: path.clone(),
            };
            if cache.peek().lookup(&fk, line).is_some() {
                return;
            }
            let project_id = project_id.clone();
            let mut cache = cache;
            spawn(async move {
                if let Some(got) =
                    fetch_source_file(&repo, &path, Some(&sha), Some(line), Some(&project_id)).await
                {
                    cache.write().put(fk, Arc::new(got));
                }
            });
        }
    });

    // The Rule Hub sits above the viewer; when it closes, the keyboard comes back here.
    let mut hub_was_open = use_signal(|| false);
    use_effect(move || {
        let now = hub.is_some_and(|h| h.0.read().is_some());
        if *hub_was_open.peek() && !now {
            focus_viewer();
        }
        hub_was_open.set(now);
    });

    // What the render shows.
    let wanted = around().unwrap_or(violation_line);
    let kept = cache
        .peek()
        .lookup(&file_key, wanted)
        .or_else(|| session.peek().lookup(&file_key, wanted));
    let file_state = match kept {
        Some(v) => FileStateView::Loaded(v),
        None => match file_res.read().clone() {
            Some((k, Some(v))) if k == file_key => FileStateView::Loaded(v),
            Some((k, None)) if k == file_key => FileStateView::Failed,
            _ => FileStateView::Loading,
        },
    };
    let total_lines = match &file_state {
        FileStateView::Loaded(v) => v.total(),
        _ => 0,
    };

    // The rows, this file's findings and the gutter are memos: they recompute when the table or
    // the dispositions change, and not for anything else (the undo clock, a scroll).
    let table = handle.signal();
    let ordered = use_memo(move || {
        let guard = table.read();
        let rows = chorale_core::filtered_sorted_rows(&guard);
        drop(guard);
        rows
    });
    let items = use_memo({
        let all_findings = all_findings.clone();
        let (repo, own_path) = (finding.repo.clone(), finding.path.clone());
        move || {
            let shown = reference_path(&own_path, (*viewing.read()).as_ref())
                .unwrap_or_else(|| own_path.clone());
            file_findings(
                &all_findings,
                &dispositions.read(),
                &repo,
                &shown,
                &navigable_keys(&ordered.read()),
            )
        }
    });
    let marks = use_memo(move || gutter_marks(&items.read()));
    let position = use_memo({
        let key = key.clone();
        move || finding_position(&items.read(), &key)
    });

    // ── Actions ──

    // Aim the queue's cursor at a finding. The cursor is the only notion of "current". A
    // finding the table cannot show any more is refused with a status line: aiming the cursor
    // at it would clamp to row 0 and the viewer would silently open on something else.
    let goto_finding = Callback::new(move |target: String| -> bool {
        if let Err(why) = reach_finding(handle, &target) {
            status.set(Some(why.to_string()));
            return false;
        }
        cursor.set(RowCursor::focused_on(target));
        status.set(None);
        true
    });

    let scroll_to_line = Callback::new(move |line: usize| {
        let top = scroll_top_for_line(line, CODE_LINE_H_PX, *viewport.peek(), total_lines);
        scroll_top.set(top);
        last_scroll.set(top);
        set_dom_scroll(top);
    });

    // Show `line` of `path`: a scroll in the file on screen, else a switch of file. Never a
    // cursor move: `path` is a place in the code, not a finding.
    let show_location = Callback::new({
        let own_path = finding.path.clone();
        move |(path, line): (String, usize)| {
            let current = reference_path(&own_path, (*viewing.peek()).as_ref())
                .unwrap_or_else(|| own_path.clone());
            line_cursor.set(Some(line));
            match location_plan(&own_path, &current, &path) {
                LocationPlan::Scroll => {
                    let top =
                        scroll_top_for_line(line, CODE_LINE_H_PX, *viewport.peek(), total_lines);
                    scroll_top.set(top);
                    last_scroll.set(top);
                    set_dom_scroll(top);
                }
                // Another file: the scroll container is rebuilt for it (it is keyed by path)
                // and takes its position from the signal when it mounts.
                plan => {
                    let top = scroll_top_for_line(
                        line,
                        CODE_LINE_H_PX,
                        *viewport.peek(),
                        usize::MAX / 64,
                    );
                    scroll_top.set(top);
                    last_scroll.set(top);
                    match plan {
                        LocationPlan::ShowReference(other) => {
                            viewing.set(Some(other));
                            around.set(Some(line));
                        }
                        _ => {
                            viewing.set(None);
                            around.set(None);
                        }
                    }
                }
            }
        }
    });

    // The line the viewer stands on, for the back stack and the permalink.
    let here_line = Callback::new(move |()| -> usize {
        (*line_cursor.peek()).unwrap_or(if viewing.peek().is_some() {
            1
        } else {
            violation_line
        })
    });

    // One path: decide, and if it landed, move on within the file.
    let dispose = Callback::new({
        let key = key.clone();
        let all_findings = all_findings.clone();
        let finding = finding.clone();
        move |(_, state, reason): (MayDecide, TriageState, String)| {
            let nav = navigable_keys(&ordered_rows(handle));
            let before = file_findings(
                &all_findings,
                &dispositions.peek(),
                &finding.repo,
                &finding.path,
                &nav,
            );
            // The target is chosen BEFORE the write: the decided row leaves the table.
            let target = advance_after_disposition(&before, &key);
            // The pane path's own answer, not an inference from the disposition map.
            let landed = apply_disposition.call((state, reason));
            let outcome = finish_disposition(landed, target);
            if !outcome.close_prompt {
                return;
            }
            prompt.set(None);
            prompt_reason.set(String::new());
            if let Some(t) = outcome.goto {
                if goto_finding.call(t.clone()) {
                    guard.came_up(Some(t));
                }
            }
            focus_viewer();
        }
    });

    // The loaded file, for the search and the symbol pre-fill.
    let loaded_view = match &file_state {
        FileStateView::Loaded(v) => Some(Arc::clone(v)),
        _ => None,
    };

    // The search: matches over the lines the viewer has, and the step to the next one.
    let go_to_match = Callback::new({
        let loaded_view = loaded_view.clone();
        move |state: SearchState| {
            let Some(v) = loaded_view.as_ref() else {
                return;
            };
            let found = search_view(v, &state.needle);
            if let Some((line, _)) = state.current.and_then(|i| found.matches.get(i).copied()) {
                line_cursor.set(Some(line));
                let top = scroll_top_for_line(line, CODE_LINE_H_PX, *viewport.peek(), total_lines);
                scroll_top.set(top);
                last_scroll.set(top);
                set_dom_scroll(top);
            }
        }
    });
    let on_search_input = Callback::new({
        let loaded_view = loaded_view.clone();
        move |text: String| {
            let from = (*line_cursor.peek()).unwrap_or(if viewing.peek().is_some() {
                1
            } else {
                violation_line
            });
            let matches = loaded_view
                .as_ref()
                .map(|v| search_view(v, &text).matches)
                .unwrap_or_default();
            let next = SearchState {
                current: first_match_from(&matches, from),
                needle: text,
                field_open: true,
                wrapped: false,
            };
            search.set(Some(next.clone()));
            go_to_match.call(next);
        }
    });
    let on_search_key = Callback::new({
        let loaded_view = loaded_view.clone();
        move |k: SearchKey| {
            let Some(mut state) = search.peek().clone() else {
                return;
            };
            match k {
                SearchKey::Close => {
                    state.field_open = false;
                    // An empty needle has nothing to leave highlighted.
                    search.set((!state.needle.is_empty()).then_some(state));
                    focus_viewer();
                }
                SearchKey::Next | SearchKey::Previous => {
                    let total = loaded_view
                        .as_ref()
                        .map_or(0, |v| search_view(v, &state.needle).matches.len());
                    if let Some((i, wrapped)) =
                        cycle_match(state.current, total, k == SearchKey::Next)
                    {
                        state.current = Some(i);
                        state.wrapped = wrapped;
                        search.set(Some(state.clone()));
                        go_to_match.call(state);
                    }
                }
            }
        }
    });

    // Open the symbol prompt, pre-filled from what the detector captured or the violation line.
    let open_symbols = Callback::new({
        let finding = finding.clone();
        let loaded_view = loaded_view.clone();
        move |()| {
            let line_text = if viewing.peek().is_none() {
                loaded_view
                    .as_ref()
                    .and_then(|v| v.line(violation_line).map(|s| segments_text(s)))
            } else {
                None
            }
            .unwrap_or_else(|| finding.snippet.clone());
            let text = symbol_prefill(&finding.captures, &line_text).unwrap_or_default();
            symbol_prompt.set(Some((text, None)));
        }
    });
    let run_symbols = Callback::new({
        let (repo, project_id, sha) = (finding.repo.clone(), project_id, sha.clone());
        move |()| {
            let text = symbol_prompt
                .peek()
                .as_ref()
                .map(|(t, _)| t.trim().to_string())
                .unwrap_or_default();
            if !camerata_api_types::symbol::is_valid_symbol(&text) {
                symbol_prompt.set(Some((
                    text,
                    Some("Letters, digits and _ $ - . : only, up to 128".to_string()),
                )));
                return;
            }
            symbol_prompt.set(None);
            refs.set(Some(RefsState {
                symbol: text.clone(),
                load: RefsLoad::Loading,
                selected: 0,
            }));
            let (repo, project_id, sha) = (repo.clone(), project_id.clone(), sha.clone());
            spawn(async move {
                let got = fetch_symbol_refs(&repo, &text, Some(&sha), Some(&project_id)).await;
                let mut state = refs.peek().clone();
                // A newer search replaced this one, or the list was closed: drop the answer.
                if let Some(s) = state.as_mut().filter(|s| s.symbol == text) {
                    s.load = match got {
                        Some(v) => RefsLoad::Loaded(Arc::new(v)),
                        None => RefsLoad::Failed,
                    };
                    refs.set(state);
                }
            });
        }
    });
    // Open a hit: push where the curator is onto the back stack, then show the hit's place. The
    // list closes and the keys return to the code, so Backspace comes back.
    let open_hit = Callback::new({
        let (key, own_path) = (key.clone(), finding.path.clone());
        move |hit: RefHit| {
            let from_path = reference_path(&own_path, (*viewing.peek()).as_ref())
                .unwrap_or_else(|| own_path.clone());
            push_history(
                &mut history.write(),
                HistoryEntry {
                    key: key.clone(),
                    path: from_path,
                    line: here_line.call(()),
                },
            );
            refs.set(None);
            search.set(None);
            show_location.call((hit.path, hit.line));
            focus_viewer();
        }
    });

    // The permalink of the place on screen.
    let copy_permalink = Callback::new({
        let (repo, own_path, sha) = (finding.repo.clone(), finding.path.clone(), sha.clone());
        let loaded_view = loaded_view.clone();
        move |()| {
            let path = reference_path(&own_path, (*viewing.peek()).as_ref())
                .unwrap_or_else(|| own_path.clone());
            // A permalink names a place in a commit. When the code on screen is the working tree
            // (the commit is not in this clone, or none was recorded) its line numbers are not
            // that commit's, so there is nothing true to link to.
            let Some(read) = loaded_view.as_ref().filter(|v| v.source == "git") else {
                status.set(Some(
                    "No inspected commit was recorded, so there is no permalink.".to_string(),
                ));
                return;
            };
            // The commit the viewer actually read when it was not given one.
            let sha = if sha.is_empty() {
                read.commit.clone()
            } else {
                sha.clone()
            };
            let line = here_line.call(());
            let Some(link) = permalink(
                &repo,
                &sha,
                &path,
                line,
                origins.get(&repo).map(String::as_str),
            ) else {
                status.set(Some(
                    "No inspected commit was recorded, so there is no permalink.".to_string(),
                ));
                return;
            };
            let text = link.clipboard_text();
            spawn(async move {
                if copy_text(&text).await {
                    status.set(Some("Copied the permalink.".to_string()));
                    if let Some(t) = toasts {
                        crate::toast::push_toast(
                            t,
                            crate::toast::ToastKind::Info,
                            "Copied the permalink.",
                        );
                    }
                } else {
                    status.set(Some("Could not copy the permalink.".to_string()));
                    if let Some(t) = toasts {
                        crate::toast::push_toast(
                            t,
                            crate::toast::ToastKind::Error,
                            "Could not copy the permalink.",
                        );
                    }
                }
            });
        }
    });

    // CLOSE THE VIEWER'S REASON PROMPT: Cancel, Esc, and an undo. Only Cancel ends its text. An undo moves the Queue's cursor to the
    // restored row, and a prompt left open (possibly pre-filled by decision memory) would then be
    // one Enter from writing its reason onto whichever finding the viewer ends up on. One helper
    // so the two cannot differ.
    let close_prompt = use_callback({
        let text_of = text_of.clone();
        move |how: Closed| {
            let of = (*prompt.peek()).map(&text_of);
            texts.closed(how, of);
            prompt.set(None);
            prompt_reason.set(String::new());
            focus_viewer();
        }
    });
    let undo_here = use_callback(move |()| {
        if prompt.peek().is_some() {
            close_prompt.call(Closed::ByEsc);
        }
        on_undo.call(());
    });

    let on_key = Callback::new({
        let key = key.clone();
        let finding = finding.clone();
        let all_for_keys = all_findings.clone();
        let loaded_view = loaded_view.clone();
        let text_of = text_of.clone();
        move |(k, m): (String, KeyMods)| {
            let focus = viewer_focus(OpenSurfaces {
                reason_prompt: prompt.peek().is_some(),
                goto: goto.peek().is_some(),
                search: search.peek().as_ref().is_some_and(|s| s.field_open),
                symbol_prompt: symbol_prompt.peek().is_some(),
                refs_list: refs.peek().is_some(),
                rule_hub: hub.is_some_and(|h| h.0.peek().is_some()),
            });
            if camerata_ui_core::viewer::closes_hub(focus, &k, m) {
                if let Some(mut h) = hub {
                    h.0.set(None);
                }
                return;
            }
            let Some(cmd) = viewer_command(focus, &k, m) else {
                return;
            };
            if viewing.peek().is_some() && !allowed_in_reference_view(cmd) {
                status.set(Some(
                    "A reference is on screen, not the finding. Backspace returns to it."
                        .to_string(),
                ));
                return;
            }
            if clears_search(cmd) {
                search.set(None);
            }
            // The status line says it: a toast would be under the viewer.
            let yes = if cmd.decides() {
                match guard.ask(Some(&key), false) {
                    Ok(yes) => Some(yes),
                    Err(why) => {
                        status.set(why.map(str::to_string));
                        return;
                    }
                }
            } else {
                guard.stepped(Some(&key));
                None
            };
            match cmd {
                ViewerCommand::Close => {
                    let help_open = *help.peek();
                    match close_target(help_open) {
                        CloseTarget::Help => help.set(false),
                        CloseTarget::Viewer => on_close.call(()),
                    }
                }
                ViewerCommand::Dispose(state) => {
                    if let Some(yes) = yes {
                        dispose.call((yes, state, String::new()));
                    }
                }
                ViewerCommand::PromptFor(state) => {
                    // Decision memory (B.5): the prompt opens holding the reason this draft
                    // already gave for the same shape, if it has one. The reviewer still presses
                    // Enter, and what is stored is whatever the field holds then.
                    let prior = prior_decisions(&all_for_keys, &dispositions.peek(), &finding);
                    prompt.set(Some(state));
                    let filled_in = prefill_reason(prior.as_ref(), state);
                    prompt_reason.set(texts.reason_or(&text_of(state), filled_in));
                }
                ViewerCommand::MoveRow(dir) => {
                    let next = cursor.peek().moved(&visible_keys.peek(), dir);
                    cursor.set(next);
                    status.set(None);
                }
                ViewerCommand::FindingInFile(dir) => {
                    let nav = navigable_keys(&ordered_rows(handle));
                    let items = file_findings(
                        &all_for_keys,
                        &dispositions.peek(),
                        &finding.repo,
                        &finding.path,
                        &nav,
                    );
                    match step_in_file(&items, &key, dir) {
                        FileStep::Move(t) => {
                            goto_finding.call(t);
                        }
                        FileStep::Stay(msg) => status.set(Some(msg)),
                    }
                }
                ViewerCommand::FileInGroup(dir) => {
                    let ordered = ordered_rows(handle);
                    match step_file_in_group(&ordered, &dispositions.peek(), &finding, dir) {
                        FileStep::Move(t) => {
                            goto_finding.call(t);
                        }
                        FileStep::Stay(msg) => status.set(Some(msg)),
                    }
                }
                ViewerCommand::BackToFinding => {
                    line_cursor.set(None);
                    if viewing.peek().is_some() {
                        viewing.set(None);
                        around.set(None);
                        let top = scroll_top_for_line(
                            violation_line,
                            CODE_LINE_H_PX,
                            *viewport.peek(),
                            usize::MAX / 64,
                        );
                        scroll_top.set(top);
                        last_scroll.set(top);
                    } else {
                        scroll_to_line.call(violation_line);
                    }
                }
                ViewerCommand::OpenGoToLine => {
                    goto.set(Some(String::new()));
                    goto_error.set(None);
                }
                ViewerCommand::Back => {
                    let step = back_step(&mut history.write(), &key, &finding.path);
                    match step {
                        BackStep::Line(line) => {
                            show_location.call((finding.path.clone(), line));
                        }
                        BackStep::Location { path, line } => {
                            show_location.call((path, line));
                        }
                        BackStep::Finding(target) => {
                            goto_finding.call(target);
                        }
                        BackStep::Nothing => {
                            status.set(Some("Nothing to go back to.".to_string()));
                        }
                    }
                }
                ViewerCommand::Scroll(sk) => {
                    let top = scrolled(
                        *last_scroll.peek(),
                        sk,
                        *viewport.peek(),
                        total_lines,
                        CODE_LINE_H_PX,
                    );
                    scroll_top.set(top);
                    last_scroll.set(top);
                    set_dom_scroll(top);
                }
                ViewerCommand::ToggleHelp => {
                    let now = *help.peek();
                    help.set(!now);
                }
                ViewerCommand::OpenSearch => {
                    if loaded_view.is_none() {
                        status.set(Some("There is no code to search.".to_string()));
                    } else {
                        let mut state = search.peek().clone().unwrap_or_default();
                        state.field_open = true;
                        search.set(Some(state));
                    }
                }
                ViewerCommand::OpenSymbols => open_symbols.call(()),
                ViewerCommand::CopyPermalink => copy_permalink.call(()),
                ViewerCommand::TogglePopover => {
                    let now = *pinned.peek();
                    pinned.set(!now);
                }
                ViewerCommand::OpenHub => {
                    on_open_hub.call(RuleHubRequest {
                        repo: finding.repo.clone(),
                        rule_id: finding.rule_id.clone(),
                    });
                }
                ViewerCommand::RefsMove(dir) => {
                    let mut state = refs.peek().clone();
                    if let Some(s) = state.as_mut() {
                        if let RefsLoad::Loaded(v) = &s.load {
                            s.selected = move_selection(s.selected, v.hits.len(), dir);
                        }
                    }
                    refs.set(state);
                    follow_selected_ref();
                }
                ViewerCommand::RefsOpen => {
                    let hit = refs.peek().as_ref().and_then(|s| match &s.load {
                        RefsLoad::Loaded(v) if v.outcome() == RefsOutcome::List => {
                            v.hits.get(s.selected).cloned()
                        }
                        _ => None,
                    });
                    match hit {
                        Some(hit) => open_hit.call(hit),
                        None => status.set(Some("There is no reference to open.".to_string())),
                    }
                }
                ViewerCommand::RefsClose => {
                    refs.set(None);
                    focus_viewer();
                }
            }
        }
    });

    let on_scroll = Callback::new({
        let file_state = file_state.clone();
        move |(top, client_h): (f64, f64)| {
            last_scroll.set(top);
            // Re-render only when the first rendered line would change.
            let step = |t: f64| line_at_scroll(t, CODE_LINE_H_PX) / SCROLL_QUANTUM_LINES;
            if step(top) != step(*scroll_top.peek()) {
                scroll_top.set(top);
            }
            if client_h > 50.0 && (client_h - *viewport.peek()).abs() > 1.0 {
                viewport.set(client_h);
            }
            // A file delivered as a window: ask for a new one when the viewport nears an edge,
            // once the scroll has rested. Asking on every event would cancel the fetch in
            // flight each time.
            let FileStateView::Loaded(v) = &file_state else {
                return;
            };
            let Some(w) = v.window.as_ref() else {
                return;
            };
            match page_request(w, top, *viewport.peek(), CODE_LINE_H_PX) {
                Some(centre) => {
                    page_target.set(Some(centre));
                    if !*page_timer.peek() {
                        page_timer.set(true);
                        spawn(async move {
                            tokio::time::sleep(std::time::Duration::from_millis(PAGE_DEBOUNCE_MS))
                                .await;
                            page_timer.set(false);
                            let want = *page_target.peek();
                            if want.is_some() && *around.peek() != want {
                                around.set(want);
                            }
                        });
                    }
                }
                None => page_target.set(None),
            }
        }
    });

    // The scroll container just mounted: put it where the signal says, then refine with the
    // real viewport height so the violation line sits in the upper third.
    let on_scroll_ready = Callback::new(move |()| {
        set_dom_scroll(*scroll_top.peek());
        spawn(async move {
            let probe =
                format!("var e=document.getElementById('{SCROLL_ID}');return e?e.clientHeight:0;");
            let Ok(value) = dioxus::document::eval(&probe).await else {
                return;
            };
            let Some(h) = value.as_f64().filter(|h| *h > 100.0) else {
                return;
            };
            viewport.set(h);
            // Only re-aim at the finding if the curator has not moved within the file yet.
            if line_cursor.peek().is_none() && viewing.peek().is_none() {
                let top = scroll_top_for_line(violation_line, CODE_LINE_H_PX, h, total_lines);
                scroll_top.set(top);
                last_scroll.set(top);
                set_dom_scroll(top);
            }
        });
    });

    let commit_goto = Callback::new({
        let (key, own_path) = (key.clone(), finding.path.clone());
        move |()| {
            let text = goto.peek().clone().unwrap_or_default();
            match parse_goto_line(&text, total_lines) {
                Ok(line) => {
                    let from_path = reference_path(&own_path, (*viewing.peek()).as_ref())
                        .unwrap_or_else(|| own_path.clone());
                    push_history(
                        &mut history.write(),
                        HistoryEntry {
                            key: key.clone(),
                            path: from_path.clone(),
                            line: here_line.call(()),
                        },
                    );
                    show_location.call((from_path, line));
                    goto.set(None);
                    goto_error.set(None);
                    focus_viewer();
                }
                Err(msg) => goto_error.set(Some(msg)),
            }
        }
    });

    // The popover: for the finding on the hovered line, else (pinned) for this finding.
    let on_hover = Callback::new(move |line: Option<usize>| {
        let generation = *hover_gen.peek() + 1;
        hover_gen.set(generation);
        match line {
            Some(l) => {
                spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(HOVER_DELAY_MS)).await;
                    if *hover_gen.peek() == generation {
                        hover_line.set(Some(l));
                    }
                });
            }
            None => {
                spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(HOVER_GRACE_MS)).await;
                    if *hover_gen.peek() == generation {
                        hover_line.set(None);
                    }
                });
            }
        }
    });
    let popover_line = hover_line();
    let popover = (pinned() || popover_line.is_some())
        .then(|| {
            let items_now = items.read();
            let target_key = match popover_line {
                Some(l) if in_reference || l != violation_line => items_now
                    .iter()
                    .find(|i| i.line == l)
                    .map(|i| i.key.clone()),
                _ => Some(key.clone()),
            }?;
            let f = all_findings.iter().find(|f| finding_key(f) == target_key)?;
            // The "related in this file" list is the finding's own file's.
            let own_items;
            let related_from: &[camerata_ui_core::viewer::FileFinding] = if in_reference {
                own_items = file_findings(
                    &all_findings,
                    &dispositions.peek(),
                    &finding.repo,
                    &finding.path,
                    &navigable_keys(&ordered.peek()),
                );
                &own_items
            } else {
                &items_now
            };
            Some(popover_view(
                f,
                finding_state(&dispositions.peek(), f),
                descriptions.get(&f.rule_id).map(String::as_str),
                Authority::of(f, super::super::rules::is_enforced_floor(&f.rule_id)),
                related_from,
                // Decision memory (B.5): what this draft already decided about this shape.
                prior_decisions(&all_findings, &dispositions.peek(), f).map(|p| p.chip_text()),
            ))
        })
        .flatten();

    // The search as the component draws it.
    let search_props = search().map(|s| {
        let result = loaded_view
            .as_ref()
            .filter(|_| !s.needle.is_empty())
            .map(|v| search_view(v, &s.needle))
            .unwrap_or_default();
        SearchProps {
            status: search_status(&s.needle, &result, s.current, s.wrapped),
            needle_chars: result.needle_chars,
            matches: Arc::new(result.matches),
            current: s.current,
            field_open: s.field_open,
            needle: s.needle,
        }
    });

    rsx! {
        CodeViewer {
            finding: ViewerFinding::from_finding(&finding, &sha, sha_conflict),
            finding_key: key,
            file: file_state,
            block: if in_reference { None } else { block().flatten() },
            marks: marks(),
            position: position(),
            scroll_top: scroll_top(),
            viewport_px: viewport(),
            line_cursor: line_cursor(),
            viewing: in_reference.then(|| view_path.clone()),
            goto: goto(),
            goto_error: goto_error(),
            search: search_props,
            symbol_prompt: symbol_prompt()
                .map(|(text, error)| SymbolPromptProps { text, error }),
            refs: refs()
                .map(|r| RefsProps {
                    symbol: r.symbol,
                    load: r.load,
                    selected: r.selected,
                }),
            popover,
            pinned: pinned(),
            hub_open,
            prompt: prompt(),
            prompt_reason: prompt_reason(),
            status: status(),
            help: help(),
            on_key,
            on_close,
            on_scroll,
            on_scroll_ready,
            on_goto_input: Callback::new(move |v: String| goto.set(Some(v))),
            on_goto_commit: commit_goto,
            on_goto_cancel: Callback::new(move |()| {
                goto.set(None);
                goto_error.set(None);
                focus_viewer();
            }),
            on_search_input,
            on_search_key,
            on_symbol_input: Callback::new(move |v: String| symbol_prompt.set(Some((v, None)))),
            on_symbol_commit: run_symbols,
            on_symbol_cancel: Callback::new(move |()| {
                symbol_prompt.set(None);
                focus_viewer();
            }),
            on_ref_pick: Callback::new(move |i: usize| {
                let hit = refs.peek().as_ref().and_then(|s| match &s.load {
                    RefsLoad::Loaded(v) => v.hits.get(i).cloned(),
                    _ => None,
                });
                if let Some(hit) = hit {
                    open_hit.call(hit);
                }
            }),
            on_hover,
            on_popover_hub: Callback::new({
                let repo = finding.repo.clone();
                move |rule_id: String| {
                    on_open_hub.call(RuleHubRequest {
                        repo: repo.clone(),
                        rule_id,
                    });
                }
            }),
            popover_line,
            on_popover_goto: Callback::new(move |target: String| {
                goto_finding.call(target);
            }),
            on_prompt_reason: Callback::new({
                let text_of = text_of.clone();
                move |v: String| {
                    if let Some(state) = *prompt.peek() {
                        let typed = HalfTyped::reason(v.clone());
                        texts.note(text_of(state), typed, &text_place);
                    }
                    prompt_reason.set(v);
                }
            }),
            on_prompt_commit: Callback::new(move |()| {
                // Let go of both first: a decision that lands closes the prompt and empties it.
                let (state, reason) = (*prompt.peek(), prompt_reason.peek().clone());
                if let Some(state) = state {
                    dispose.call((MayDecide::by_its_form(), state, reason));
                }
            }),
            on_prompt_cancel: move |()| close_prompt.call(Closed::ByCancel),
            on_prompt_esc: move |()| close_prompt.call(Closed::ByEsc),
            on_mark: Callback::new(move |t: String| {
                guard.chosen();
                goto_finding.call(t);
            }),
            on_line: Callback::new(move |n: usize| line_cursor.set(Some(n))),
            on_open_modal,
            ViewerUndoBar {
                undo_entry,
                now_ms,
                on_undo: undo_here,
                button_id: VIEWER_UNDO_ID.to_string(),
            }
        }
    }
}
