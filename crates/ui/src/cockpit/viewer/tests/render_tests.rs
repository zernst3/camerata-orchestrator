//! Tier-1 render tests (docs/UI_TESTING.md). `CodeViewer` is props-only, so each state is a
//! plain props value. SSR cannot press a key or scroll; what it CAN do is read which state
//! the viewer renders for a response, how many lines it puts in the DOM, and which finding
//! the viewer and the pane each say they are on.

use super::*;
use camerata_ui_core::viewer::WindowView;

/// Everything the viewer takes, with sensible defaults.
#[derive(Clone, PartialEq)]
struct Case {
    file: FileStateView,
    marks: Vec<GutterMark>,
    position: (usize, usize),
    scroll_top: f64,
    prompt: Option<TriageState>,
    goto: Option<String>,
    help: bool,
    status: Option<String>,
    line_cursor: Option<usize>,
    /// The finding's own block. `None` falls back to the loaded view's block.
    block: Option<BlockView>,
    sha_conflict: bool,
    viewing: Option<String>,
    search: Option<SearchProps>,
    symbol_prompt: Option<SymbolPromptProps>,
    refs: Option<RefsProps>,
    popover: Option<PopoverView>,
    pinned: bool,
    hub_open: bool,
}

impl Default for Case {
    fn default() -> Self {
        Self {
            file: FileStateView::Loading,
            marks: Vec::new(),
            position: (0, 0),
            scroll_top: 0.0,
            prompt: None,
            goto: None,
            help: false,
            status: None,
            line_cursor: None,
            block: None,
            sha_conflict: false,
            viewing: None,
            search: None,
            symbol_prompt: None,
            refs: None,
            popover: None,
            pinned: false,
            hub_open: false,
        }
    }
}

fn finding() -> ViewerFinding {
    ViewerFinding {
        repo: "acme/app".into(),
        path: "src/db.rs".into(),
        rule_id: "SQL-INJECTION-1".into(),
        severity: "high".into(),
        line: 3,
        snippet: "let q = format!(\"select {}\", id);".into(),
        sha7: "abc1234".into(),
        sha_conflict: false,
    }
}

fn harness(case: Case) -> Element {
    let block = case.block.clone().or_else(|| match &case.file {
        FileStateView::Loaded(v) => v.block.clone(),
        _ => None,
    });
    let mut f = finding();
    f.sha_conflict = case.sha_conflict;
    rsx! {
        CodeViewer {
            finding: f,
            finding_key: "the-key".to_string(),
            block,
            file: case.file,
            marks: case.marks,
            position: case.position,
            scroll_top: case.scroll_top,
            prompt: case.prompt,
            goto: case.goto,
            help: case.help,
            status: case.status,
            line_cursor: case.line_cursor,
            viewing: case.viewing,
            search: case.search,
            symbol_prompt: case.symbol_prompt,
            refs: case.refs,
            popover: case.popover,
            pinned: case.pinned,
            hub_open: case.hub_open,
        }
    }
}

fn render(case: Case) -> String {
    let mut vdom = VirtualDom::new_with_props(harness, case);
    vdom.rebuild_in_place();
    dioxus_ssr::render(&vdom)
}

/// A response the way the server shapes it, for a file of `lines` lines `line N`.
fn view(lines: usize, patch: impl FnOnce(&mut serde_json::Value)) -> Arc<SourceFileView> {
    let body: Vec<serde_json::Value> = (1..=lines)
        .map(|n| {
            if n == 1 {
                serde_json::json!([[0, "fn"], [null, " main() {"]])
            } else if n == 2 {
                serde_json::json!([[null, "    // note "], [2, "// c"]])
            } else {
                serde_json::json!([[null, format!("    line {n}")]])
            }
        })
        .collect();
    let mut v = serde_json::json!({
        "status": "ok", "source": "git", "commit": "abc1234def5678900000000000000000000000ff",
        "head_differs": false, "language": "rust", "total_lines": lines,
        "window": {"from": 1, "to": lines, "total_lines": lines},
        "highlight": "ok",
        "classes": ["keyword", "string", "comment", "number", "function", "type", "variable",
                    "property", "punctuation", "operator"],
        "block": {"start_line": 2, "end_line": 4, "kind": "function"},
        "lines": body,
    });
    patch(&mut v);
    Arc::new(serde_json::from_value(v).expect("response"))
}

fn refusal(json: serde_json::Value) -> FileStateView {
    FileStateView::Loaded(Arc::new(serde_json::from_value(json).expect("response")))
}

fn count(html: &str, needle: &str) -> usize {
    html.matches(needle).count()
}

/// The number of `.cv-line` nodes (not `.cv-lines`, the container).
fn line_nodes(html: &str) -> usize {
    count(html, "class=\"cv-line\"") + count(html, "class=\"cv-line ")
}

#[test]
fn loading_shows_the_header_and_no_code() {
    let html = render(Case::default());
    assert!(html.contains("acme/app"), "{html}");
    assert!(html.contains("@ abc1234"), "{html}");
    assert!(html.contains("src/db.rs"));
    assert!(html.contains("Loading"));
    assert_eq!(line_nodes(&html), 0);
}

#[test]
fn a_failed_request_says_so_and_keeps_the_stored_evidence() {
    let html = render(Case {
        file: FileStateView::Failed,
        ..Case::default()
    });
    assert!(html.contains("did not answer"));
    assert!(html.contains("select"), "the stored snippet is the floor");
    assert_eq!(line_nodes(&html), 0);
}

#[test]
fn code_renders_numbered_highlighted_lines_with_the_band_and_the_hit() {
    let html = render(Case {
        file: FileStateView::Loaded(view(6, |_| {})),
        position: (2, 4),
        ..Case::default()
    });
    assert_eq!(line_nodes(&html), 6);
    // Header: revision from the response, line label, finding position.
    assert!(html.contains("@ abc1234"));
    assert!(html.contains("line 3 of 6"), "{html}");
    assert!(html.contains("finding 2 of 4 in this file"));
    // Token classes come from the response's class list.
    assert!(html.contains("tok-keyword"));
    assert!(html.contains("tok-comment"));
    // The enclosing block (lines 2..=4) is banded; the violation line (3) is the hit with
    // the severity class; line 1 and 5 are neither.
    assert_eq!(count(&html, "cv-line-band"), 3);
    assert_eq!(count(&html, "cv-line-hit cv-sev-high"), 1);
    assert!(
        html.contains("class=\"cv-line\""),
        "an unbanded line exists"
    );
    // No banner for a clean read of the inspected commit.
    assert!(!html.contains("cv-banner"));
    // Gutter line numbers.
    assert!(html.contains(">1</span>") && html.contains(">6</span>"));
}

#[test]
fn the_working_tree_gets_the_amber_banner_with_the_responses_own_words() {
    // Commit not available in this clone.
    let html = render(Case {
        file: FileStateView::Loaded(view(4, |v| {
            v["status"] = "commit_unavailable".into();
            v["source"] = "working_tree".into();
            v["reason"] =
                "Inspected commit not available in this clone; showing the working tree".into();
        })),
        ..Case::default()
    });
    assert!(html.contains("cv-banner-amber"), "{html}");
    assert!(html.contains("Inspected commit not available in this clone; showing the working tree"));
    assert!(
        html.contains("@ working tree"),
        "the header must not claim a commit"
    );
    assert_eq!(line_nodes(&html), 4, "the working tree is shown");

    // No commit was recorded: status is a plain `ok`, the banner keys on `source`.
    let html = render(Case {
        file: FileStateView::Loaded(view(4, |v| {
            v["source"] = "working_tree".into();
            v["commit"] = "".into();
        })),
        ..Case::default()
    });
    assert!(html.contains("cv-banner-amber"));
    assert!(html.contains("No inspected commit was recorded"));
}

#[test]
fn a_checkout_that_moved_on_is_a_muted_note_not_the_amber_banner() {
    let html = render(Case {
        file: FileStateView::Loaded(view(4, |v| v["head_differs"] = true.into())),
        ..Case::default()
    });
    assert!(html.contains("cv-banner-muted"));
    assert!(!html.contains("cv-banner-amber"));
}

#[test]
fn a_deleted_source_says_so_with_the_date_and_shows_no_code() {
    let html = render(Case {
        file: refusal(serde_json::json!({
            "status": "source_deleted", "source": "git",
            "reason": "Source deleted on 24 Oct 2026, re-fetch to view",
            "deleted_at": "2026-10-24T17:40:19Z", "record_id": "r1"
        })),
        ..Case::default()
    });
    assert!(
        html.contains("Source deleted on 24 Oct 2026, re-fetch to view"),
        "{html}"
    );
    assert_eq!(line_nodes(&html), 0);
    assert!(
        !html.contains("select {}"),
        "not even the stored evidence line"
    );
    assert!(!html.contains("cv-banner"));
}

#[test]
fn a_file_too_large_to_view_offers_the_enclosing_block_instead() {
    let html = render(Case {
        file: refusal(serde_json::json!({
            "status": "too_large", "source": "git",
            "reason": "file is too large to view here (over 4 MB, or too slow to prepare)"
        })),
        ..Case::default()
    });
    assert!(html.contains("too large to view here"));
    assert!(html.contains("Show the enclosing block"));
    assert!(html.contains("select"), "the stored snippet is the floor");
    assert_eq!(line_nodes(&html), 0);
}

#[test]
fn a_missing_or_binary_file_gives_its_reason_and_the_floor_but_no_modal_offer() {
    for (status, reason) in [
        (
            "file_missing",
            "file not found \u{2014} changed since scan?",
        ),
        ("not_utf8", "file is not valid UTF-8 (binary?)"),
        (
            "path_traversal",
            "requested path escapes the repo directory",
        ),
    ] {
        let html = render(Case {
            file: refusal(serde_json::json!({"status": status, "reason": reason})),
            ..Case::default()
        });
        assert!(
            html.contains("select"),
            "{status}: the stored snippet is the floor"
        );
        assert!(!html.contains("Show the enclosing block"), "{status}");
        assert_eq!(line_nodes(&html), 0, "{status}");
    }
    let html = render(Case {
        file: refusal(serde_json::json!({"status": "file_missing", "reason": "file not found"})),
        ..Case::default()
    });
    assert!(html.contains("file not found"));
}

/// The opening tags of the gutter dots (`<button class="cv-mark ...>`), nothing else.
fn gutter_dots(html: &str) -> Vec<&str> {
    html.split("<button class=\"cv-mark ")
        .skip(1)
        .map(|rest| &rest[..rest.find('>').unwrap_or(rest.len())])
        .collect()
}

fn mark(line: usize, severity: &str, decided: bool, count: usize) -> GutterMark {
    GutterMark {
        line,
        count,
        severity: severity.into(),
        decided,
        target: (!decided).then(|| format!("k{line}")),
        title: format!("RULE-{line}"),
    }
}

#[test]
fn the_gutter_shows_every_finding_with_decided_ones_hollow() {
    let marks = vec![
        mark(10, "critical", false, 1),
        mark(25, "high", true, 1),
        mark(40, "medium", false, 2),
        mark(90, "low", true, 1),
    ];
    let html = render(Case {
        file: FileStateView::Loaded(view(120, |v| v["block"] = serde_json::Value::Null)),
        marks,
        ..Case::default()
    });
    // Four gutter dots in the code area, two of them hollow. (The minimap repeats them with
    // its own class.)
    assert_eq!(count(&html, "class=\"cv-mark cv-sev-"), 4, "{html}");
    assert_eq!(count(&html, "cv-mark cv-sev-high cv-mark-hollow"), 1);
    assert_eq!(count(&html, "cv-mark cv-sev-low cv-mark-hollow"), 1);
    assert_eq!(count(&html, "cv-mark cv-sev-critical\""), 1);
    // A line with two findings carries a count badge; the decided dots are not clickable.
    assert_eq!(count(&html, "class=\"cv-count\""), 1);
    // Exactly the two decided dots are disabled, and they are the hollow ones.
    let dots = gutter_dots(&html);
    assert_eq!(dots.len(), 4);
    let disabled: Vec<&&str> = dots.iter().filter(|d| d.contains("disabled")).collect();
    assert_eq!(disabled.len(), 2, "{dots:?}");
    assert!(
        disabled.iter().all(|d| d.contains("cv-mark-hollow")),
        "{dots:?}"
    );
    assert!(dots
        .iter()
        .filter(|d| !d.contains("cv-mark-hollow"))
        .all(|d| !d.contains("disabled")));
    // The minimap has the same four markers plus the current finding's tick.
    assert_eq!(count(&html, "class=\"cv-mini cv-sev-"), 4);
    assert_eq!(count(&html, "cv-mini-cur"), 1);
}

#[test]
fn a_25000_line_file_renders_under_500_lines_at_any_scroll_position() {
    let file = FileStateView::Loaded(view(25_000, |_| {}));
    let line_h = f64::from(CODE_LINE_H_PX);
    for top in [
        0.0,
        1_000.0,
        12_000.0 * line_h,
        24_000.0 * line_h,
        25_000.0 * line_h + 9_999.0,
    ] {
        let html = render(Case {
            file: file.clone(),
            scroll_top: top,
            ..Case::default()
        });
        let n = line_nodes(&html);
        assert!(n > 0 && n < 500, "{n} lines at scrollTop {top}");
        // The scroll height stays the whole file: padding stands in for what is not drawn.
        assert!(html.contains("padding-top:"), "{html}");
    }
}

#[test]
fn a_windowed_file_draws_only_the_lines_it_carries() {
    // 5,000-line file delivered as lines 1000..1799.
    let lines: Vec<serde_json::Value> = (1000..=1799)
        .map(|n| serde_json::json!([[null, format!("L{n}")]]))
        .collect();
    let file = FileStateView::Loaded(view(0, |v| {
        v["total_lines"] = 5000.into();
        v["window"] = serde_json::json!({"from": 1000, "to": 1799, "total_lines": 5000});
        v["block"] = serde_json::Value::Null;
        v["lines"] = lines.into();
    }));
    // Scrolled to line 4500's neighbourhood: nothing of the window is in range.
    let html = render(Case {
        file: file.clone(),
        scroll_top: 20.0 * 4500.0,
        ..Case::default()
    });
    assert_eq!(line_nodes(&html), 0);
    // Scrolled onto the window.
    let html = render(Case {
        file,
        scroll_top: 20.0 * 1300.0,
        ..Case::default()
    });
    let n = line_nodes(&html);
    assert!(n > 0 && n < 500, "{n}");
    assert!(html.contains("L1300"));
    assert!(!html.contains(">L999<") && !html.contains(">L1800<"));
}

#[test]
fn a_line_over_2000_chars_is_cut_with_its_remaining_count() {
    let file = FileStateView::Loaded(view(3, |v| {
        v["lines"][2] = serde_json::json!([[null, "z".repeat(2500)]]);
    }));
    let html = render(Case {
        file,
        ..Case::default()
    });
    assert!(html.contains("... (500 more chars)"), "{html}");
    assert!(!html.contains(&"z".repeat(2001)));
}

#[test]
fn an_open_reason_prompt_turns_the_keys_off_and_asks_for_the_reason() {
    let html = render(Case {
        file: FileStateView::Loaded(view(4, |_| {})),
        prompt: Some(TriageState::FalsePositive),
        ..Case::default()
    });
    assert!(html.contains("Reason for"));
    assert!(html.contains("False positive"));
    assert!(html.contains("<textarea"));
    assert!(html.contains("cv-keys off"));
    assert!(html.contains("Keys are off while you type"));
    // Without a prompt the keys are on and the strip lists them.
    let html = render(Case {
        file: FileStateView::Loaded(view(4, |_| {})),
        ..Case::default()
    });
    assert!(html.contains("cv-keys armed"));
    assert!(html.contains("C confirm"));
    assert!(!html.contains("<textarea"));
}

#[test]
fn go_to_line_help_and_status_render_when_asked() {
    let html = render(Case {
        file: FileStateView::Loaded(view(4, |_| {})),
        goto: Some("12".into()),
        help: true,
        status: Some("Last finding in this file. Press } for the next file.".into()),
        line_cursor: Some(2),
        ..Case::default()
    });
    assert!(html.contains("Go to line"));
    assert!(html.contains("cv-goto-input"));
    assert!(html.contains("cv-keys off"), "the goto field owns the keys");
    assert!(html.contains("cv-help"));
    for row in KEY_ROWS.iter() {
        assert!(html.contains(row.action), "{}", row.action);
    }
    assert!(html.contains("Last finding in this file"));
    assert!(html.contains("cv-line-cursor"));
    assert!(
        html.contains("line 2 of 4"),
        "the header follows the line cursor"
    );
}

/// The pane and the viewer are two views of ONE `RowCursor`: with the cursor on the second
/// row, both name the second row's finding. The harness mounts them the way `FindingsTable`
/// and the results root do: the pane from the cursor-resolved row, the viewer from a link
/// holding the same cursor and visible-key memo.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_viewer_and_the_pane_name_the_same_finding_as_the_queues_cursor() {
    use super::super::scan::{finding_table_state, DetailPaneRow, FindingDetailPane};
    use camerata_ui_core::triage::PaneFocus;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    // The mounted viewer asks for the file; answer, so nothing leaves the test.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/source-file"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            serde_json::json!({"status": "file_missing", "reason": "file not found"}),
        ))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    fn finding(rule: &str, line: usize) -> FindingView {
        serde_json::from_value(serde_json::json!({
            "repo": "me/api", "path": "src/x.rs", "line": line, "rule_id": rule,
            "severity": "high", "snippet": format!("s{line}"), "detail": "d",
            "status": "active", "kind": "defect"
        }))
        .expect("fixture")
    }
    fn rows() -> Vec<FindingView> {
        vec![
            finding("SQL-INJECTION-1", 4),
            finding("SQL-INJECTION-1", 9),
            finding("SQL-INJECTION-1", 30),
        ]
    }
    fn app() -> Element {
        let all = rows();
        let table_rows: Vec<_> = all
            .iter()
            .map(|f| (chorale_core::RowId::new(), f.clone()))
            .collect();
        let handle = chorale_dioxus::use_table({
            let table_rows = table_rows.clone();
            move || finding_table_state(table_rows.clone(), vec!["me/api".to_string()], false)
        });
        let dispositions = use_signal(HashMap::<String, Disposition>::new);
        // The cursor is on the SECOND row, not the first.
        let cursor = use_signal({
            let second = finding_key(&all[1]);
            move || RowCursor::focused_on(second.clone())
        });
        let table = handle.signal();
        let visible_keys = use_memo(move || {
            chorale_core::visible_grouped_view(&table.read())
                .into_iter()
                .filter_map(|r| match r {
                    chorale_core::GroupedRow::Data(_, f) => Some(finding_key(&f)),
                    _ => None,
                })
                .collect::<Vec<String>>()
        });
        let open = use_signal(|| true);
        let link = ViewerLink {
            handle,
            cursor,
            visible_keys,
            dispositions,
            all_findings: Arc::new(all.clone()),
            shas: Arc::new(HashMap::new()),
            sha_conflicts: Arc::new(HashSet::new()),
            project_id: String::new(),
            open,
            undo_entry: use_signal(|| None),
            now_ms: use_signal(|| 0),
            on_undo: Callback::default(),
            apply_disposition: Callback::default(),
            on_close: Callback::default(),
            on_open_modal: Callback::default(),
            origins: Arc::new(HashMap::new()),
            descriptions: Arc::new(HashMap::new()),
            on_open_hub: Callback::default(),
        };
        use_context_provider(|| ViewerSlot(Signal::new(Some(link))));
        let resolved = cursor.read().resolve(&visible_keys());
        let focused = resolved
            .key()
            .and_then(|k| all.iter().find(|f| finding_key(f) == k).cloned());
        let row = focused
            .as_ref()
            .map(|f| DetailPaneRow::from_finding(f, None, None, resolved.index(), 3));
        rsx! {
            FindingDetailPane {
                row,
                focus: PaneFocus::Elsewhere,
                prompt: None,
                prompt_reason: String::new(),
                undo: None,
                on_key: Callback::default(),
                on_focus: Callback::default(),
                on_prompt_reason: Callback::default(),
                on_prompt_commit: Callback::default(),
                on_prompt_cancel: Callback::default(),
                on_undo: Callback::default(),
                on_dispose: Callback::default(),
                on_open_detail: Callback::default(),
            }
            ViewerRoot {}
        }
    }
    let mut vdom = VirtualDom::new(app);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    let attr = "data-finding-key=\"";
    let keys: Vec<&str> = html
        .match_indices(attr)
        .map(|(i, _)| {
            let rest = &html[i + attr.len()..];
            &rest[..rest.find('"').expect("closing quote")]
        })
        .collect();
    // One on the pane, one on the viewer, and they are the same finding's key: the one the
    // cursor is on.
    assert_eq!(keys.len(), 2, "pane and viewer: {keys:?}");
    assert_eq!(keys[0], keys[1], "{html}");
    let second = dom_key(&finding_key(&finding("SQL-INJECTION-1", 9)));
    assert_eq!(keys[0], second, "the cursor is on the second row");
    // And the viewer's header is about that finding's file, with its position in the file.
    assert!(
        html.contains("cv-panel") && html.contains("src/x.rs"),
        "{html}"
    );
    assert!(html.contains("finding 2 of 3 in this file"), "{html}");
}

#[test]
fn the_band_marks_the_findings_own_block_not_the_one_the_answer_carries() {
    // The answer's block is lines 2..=4 (it was fetched for another line). The finding's own
    // block is lines 5..=6.
    let own = BlockView {
        start_line: 5,
        end_line: 6,
        kind: "function".into(),
    };
    let html = render(Case {
        file: FileStateView::Loaded(view(8, |_| {})),
        block: Some(own),
        ..Case::default()
    });
    assert_eq!(count(&html, "cv-line-band"), 2, "{html}");
    // And with no block decided yet nothing is banded, whatever the answer carries.
    let html = render(Case {
        file: FileStateView::Loaded(view(8, |v| v["block"] = serde_json::Value::Null)),
        ..Case::default()
    });
    assert_eq!(count(&html, "cv-line-band"), 0);
}

#[test]
fn a_repo_whose_runs_differ_in_commit_says_so_in_amber() {
    let html = render(Case {
        file: FileStateView::Loaded(view(4, |_| {})),
        sha_conflict: true,
        ..Case::default()
    });
    assert!(
        html.contains("The scan and the audit ran at different commits; line numbers may differ"),
        "{html}"
    );
    assert!(html.contains("cv-banner-amber"));
    let html = render(Case {
        file: FileStateView::Loaded(view(4, |_| {})),
        ..Case::default()
    });
    assert!(!html.contains("different commits"));
}

#[test]
fn the_undo_bar_shows_a_live_undo_and_nothing_otherwise() {
    use camerata_ui_core::triage::TriageModel;
    fn bar_live() -> Element {
        let f: FindingView = serde_json::from_value(serde_json::json!({
            "repo": "o/r", "path": "a.rs", "line": 1, "rule_id": "R", "severity": "high",
            "snippet": "s", "detail": "d"
        }))
        .expect("fixture");
        let entry = TriageModel::new().dispose_with_undo(&[f], TriageState::Confirmed, "", 0);
        let undo_entry = use_signal(move || entry.clone());
        let now_ms = use_signal(|| 1_000);
        rsx! { ViewerUndoBar { undo_entry, now_ms, on_undo: Callback::default() } }
    }
    fn bar_idle() -> Element {
        let undo_entry = use_signal(|| None);
        let now_ms = use_signal(|| 0);
        rsx! { ViewerUndoBar { undo_entry, now_ms, on_undo: Callback::default() } }
    }
    let mut vdom = VirtualDom::new(bar_live);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("cv-undo") && html.contains("Undo"), "{html}");
    assert!(html.contains("4s"), "{html}");
    let mut vdom = VirtualDom::new(bar_idle);
    vdom.rebuild_in_place();
    assert!(!dioxus_ssr::render(&vdom).contains("cv-undo"));
}

#[test]
fn a_response_the_viewer_does_not_recognise_renders_an_honest_note() {
    let html = render(Case {
        file: refusal(serde_json::json!({})),
        ..Case::default()
    });
    assert!(html.contains("could not be loaded"));
    let _ = (WindowView::default(), BlockView::default());
}

// ── step 3: search, symbols, popover, reference view, hub ──

fn search_props(needle: &str, matches: &[(usize, usize)], current: Option<usize>) -> SearchProps {
    SearchProps {
        needle: needle.to_string(),
        field_open: true,
        status: search_status(
            needle,
            &camerata_ui_core::viewer_find::SearchResult {
                matches: matches.to_vec(),
                needle_chars: needle.chars().count(),
                ..Default::default()
            },
            current,
            false,
        ),
        matches: Arc::new(matches.to_vec()),
        needle_chars: needle.chars().count(),
        current,
    }
}

#[test]
fn search_highlights_every_match_on_screen_marks_the_current_one_and_counts() {
    // `    line N` holds "line" at col 4 of each of lines 3..6.
    let matches = [(3, 4), (4, 4), (5, 4), (6, 4)];
    let html = render(Case {
        file: FileStateView::Loaded(view(6, |_| {})),
        search: Some(search_props("line", &matches, Some(1))),
        ..Case::default()
    });
    assert_eq!(count(&html, "cv-match-cur"), 1, "{html}");
    // Every match is marked (the current one carries both classes).
    assert_eq!(count(&html, "cv-match"), 4 + 1, "{html}");
    assert!(html.contains("cv-search"), "the field is open");
    assert!(html.contains("2 of 4"), "{html}");
    assert!(html.contains("cv-keys off"), "the field owns the keys");
    assert!(html.contains(">line</span>"), "{html}");
}

#[test]
fn a_closed_search_field_leaves_the_highlights_and_returns_the_keys() {
    let mut props = search_props("line", &[(3, 4)], Some(0));
    props.field_open = false;
    let html = render(Case {
        file: FileStateView::Loaded(view(6, |_| {})),
        search: Some(props),
        ..Case::default()
    });
    assert_eq!(count(&html, "cv-match-cur"), 1);
    assert!(!html.contains("class=\"cv-search\""), "{html}");
    assert!(html.contains("cv-keys armed"));
}

#[test]
fn no_matches_says_so_and_marks_nothing() {
    let html = render(Case {
        file: FileStateView::Loaded(view(6, |_| {})),
        search: Some(search_props("zzz", &[], None)),
        ..Case::default()
    });
    assert!(html.contains("No matches"));
    assert_eq!(count(&html, "cv-match"), 0);
}

#[test]
fn a_match_split_across_highlight_runs_is_marked_in_each_run() {
    // Line 1 is `fn` (a keyword run) then ` main() {`; a match for "n m" spans both runs.
    let html = render(Case {
        file: FileStateView::Loaded(view(2, |_| {})),
        search: Some(search_props("n m", &[(1, 1)], Some(0))),
        ..Case::default()
    });
    assert!(html.contains("tok-keyword cv-match cv-match-cur"), "{html}");
    assert!(html.contains("class=\"cv-match cv-match-cur\""), "{html}");
}

#[test]
fn the_symbol_prompt_is_prefilled_and_owns_the_keys() {
    let html = render(Case {
        file: FileStateView::Loaded(view(4, |_| {})),
        symbol_prompt: Some(SymbolPromptProps {
            text: "build_sql".into(),
            error: Some("Letters, digits and _ $ - . : only, up to 128".into()),
        }),
        ..Case::default()
    });
    assert!(html.contains("cv-symbol-input"));
    assert!(html.contains("value=\"build_sql\""), "{html}");
    assert!(html.contains("Letters, digits"));
    assert!(html.contains("cv-keys off"));
}

fn refs_view(json: serde_json::Value) -> Arc<SymbolRefsView> {
    Arc::new(serde_json::from_value(json).expect("response"))
}

#[test]
fn the_references_list_shows_hits_selection_and_its_own_keys() {
    let v = refs_view(serde_json::json!({
        "status": "ok", "source": "git", "symbol": "build_sql", "more": true,
        "hits": [
            {"path": "src/a.rs", "line": 3, "text": "build_sql(x)"},
            {"path": "src/b.rs", "line": 40, "text": "let q = build_sql(y);"},
        ]
    }));
    let html = render(Case {
        file: FileStateView::Loaded(view(4, |_| {})),
        refs: Some(RefsProps {
            symbol: "build_sql".into(),
            load: RefsLoad::Loaded(v),
            selected: 1,
        }),
        ..Case::default()
    });
    assert!(
        html.contains("2 references to build_sql (more not shown)"),
        "{html}"
    );
    assert!(html.contains("src/a.rs:3") && html.contains("src/b.rs:40"));
    assert_eq!(count(&html, "cv-ref-sel"), 1);
    // The selected row is the second one.
    let sel = html.find("cv-ref-sel").expect("selected row");
    assert!(html[sel..].contains("src/b.rs:40"));
    // The list owns the keys: the code's strip is off, the list's own is shown.
    assert!(html.contains("cv-keys armed"));
    assert!(html.contains("Up Down choose a reference"), "{html}");
    assert!(!html.contains("C confirm"));
}

#[test]
fn the_references_list_says_why_it_is_empty() {
    for (json, want) in [
        (
            serde_json::json!({"status": "ok", "source": "git", "symbol": "zzz", "hits": []}),
            "No references to zzz",
        ),
        (
            serde_json::json!({
                "status": "source_deleted",
                "reason": "Source deleted on 24 Oct 2026, re-fetch to view"
            }),
            "Source deleted on 24 Oct 2026",
        ),
        (
            serde_json::json!({
                "status": "commit_unavailable", "source": "working_tree", "symbol": "s",
                "reason": "Inspected commit not available in this clone; showing the working tree",
                "hits": [{"path": "a.rs", "line": 1, "text": "s"}]
            }),
            "Inspected commit not available",
        ),
    ] {
        let html = render(Case {
            file: FileStateView::Loaded(view(4, |_| {})),
            refs: Some(RefsProps {
                symbol: "zzz".into(),
                load: RefsLoad::Loaded(refs_view(json)),
                selected: 0,
            }),
            ..Case::default()
        });
        assert!(html.contains(want), "{want}: {html}");
    }
    let html = render(Case {
        file: FileStateView::Loaded(view(4, |_| {})),
        refs: Some(RefsProps {
            symbol: "foo".into(),
            load: RefsLoad::Loading,
            selected: 0,
        }),
        ..Case::default()
    });
    assert!(html.contains("Searching for foo"));
    let html = render(Case {
        file: FileStateView::Loaded(view(4, |_| {})),
        refs: Some(RefsProps {
            symbol: "foo".into(),
            load: RefsLoad::Failed,
            selected: 0,
        }),
        ..Case::default()
    });
    assert!(html.contains("The server did not answer"));
}

#[test]
fn a_search_that_did_not_run_is_a_failure_never_no_references() {
    for (status, reason) in [
        ("unavailable", "the search could not run"),
        (
            "too_large",
            "the search took too long; try a more specific symbol",
        ),
    ] {
        let html = render(Case {
            file: FileStateView::Loaded(view(4, |_| {})),
            refs: Some(RefsProps {
                symbol: "zzz".into(),
                load: RefsLoad::Loaded(refs_view(serde_json::json!({
                    "status": status, "reason": reason, "symbol": "zzz",
                    "hits": [], "more": false
                }))),
                selected: 0,
            }),
            ..Case::default()
        });
        assert!(
            html.contains("Could not search for zzz"),
            "{status}: {html}"
        );
        assert!(html.contains(reason), "{status}: {html}");
        assert!(!html.contains("No references"), "{status}: {html}");
        assert!(
            !html.contains("cv-banner-amber"),
            "no working-tree banner for a search that never ran"
        );
    }
    // Zero listed with the output cut short is not "none" either.
    let html = render(Case {
        file: FileStateView::Loaded(view(4, |_| {})),
        refs: Some(RefsProps {
            symbol: "zzz".into(),
            load: RefsLoad::Loaded(refs_view(serde_json::json!({
                "status": "ok", "source": "git", "symbol": "zzz", "hits": [], "more": true
            }))),
            selected: 0,
        }),
        ..Case::default()
    });
    assert!(html.contains("cut short"), "{html}");
}

fn popover(extra: impl FnOnce(&mut serde_json::Value)) -> PopoverView {
    let mut f = serde_json::json!({
        "repo": "acme/app", "path": "src/db.rs", "line": 3, "rule_id": "SQL-INJECTION-1",
        "severity": "high", "snippet": "let q = format!(\"select {}\", id);",
        "detail": "User input reaches the query. It is concatenated. [needs review: dynamic table]",
        "kind": "defect", "confidence": "needs-review", "effort": "low",
        "also_matches": ["ARCH-NO-RAW-SQL-1"]
    });
    extra(&mut f);
    let f: FindingView = serde_json::from_value(f).expect("fixture");
    let own_key = finding_key(&f);
    let mk = |rule: &str, line: usize, navigable: bool| camerata_ui_core::viewer::FileFinding {
        key: if line == 3 {
            own_key.clone()
        } else {
            format!("k{line}")
        },
        line,
        rule_id: rule.to_string(),
        severity: "low".into(),
        state: TriageState::Unresolved,
        navigable,
    };
    popover_view(
        &f,
        TriageState::Unresolved,
        Some("Never build SQL by concatenating input."),
        Authority::Advisory,
        &[
            mk("SQL-INJECTION-1", 3, true),
            mk("XSS-1", 88, true),
            mk("CSRF-1", 214, false),
        ],
        None,
    )
}

#[test]
fn the_popover_shows_up_to_eight_lines_and_no_fix() {
    let p = popover(|_| {});
    let html = render(Case {
        file: FileStateView::Loaded(view(6, |_| {})),
        popover: Some(p.clone()),
        ..Case::default()
    });
    assert_eq!(count(&html, "cv-pop-line"), p.line_count(), "{html}");
    assert!(p.line_count() <= 8);
    assert!(html.contains("cv-pop-rule"), "the rule id is the hub link");
    assert!(html.contains("kind-defect"), "{html}");
    assert!(html.contains("AI \u{b7} advisory"));
    assert!(html.contains("User input reaches the query."));
    assert!(!html.contains("It is concatenated."), "first sentence only");
    assert!(html.contains("Never build SQL by concatenating input."));
    assert!(html.contains("Needs review: dynamic table"));
    assert!(html.contains("effort low"));
    assert!(html.contains("Unresolved"));
    assert!(html.contains("2 more in this file"));
    assert!(html.contains("L88 XSS-1"));
    assert!(html.contains("Also violates here: ARCH-NO-RAW-SQL-1"));
    assert!(
        !html.contains("Previously"),
        "no chip when the caller has none"
    );
    assert!(!html.contains("Fix"), "no fix text in the popover");
    assert!(!html.contains("cv-popover-pinned"));
}

/// B.5: the popover's disposition line carries the decision-memory chip as TEXT (a reason is
/// the reviewer's own words and may contain markup), and it adds no line.
#[test]
fn the_popover_shows_the_previously_chip_on_the_disposition_line_as_text() {
    let mut p = popover(|_| {});
    let without = p.line_count();
    p.previously = Some("Previously on this shape: Ignored, '<b>fixture</b>' (3 rows)".to_string());
    let html = render(Case {
        file: FileStateView::Loaded(view(6, |_| {})),
        popover: Some(p.clone()),
        ..Case::default()
    });
    assert!(html.contains("cv-pop-prev"), "{html}");
    assert!(
        html.contains("Previously on this shape: Ignored,"),
        "{html}"
    );
    assert!(
        html.contains("&#60;b&#62;fixture&#60;/b&#62;"),
        "escaped text: {html}"
    );
    assert!(!html.contains("<b>fixture</b>"), "never markup: {html}");
    assert_eq!(p.line_count(), without, "it shares the disposition line");
    assert_eq!(count(&html, "cv-pop-line"), p.line_count(), "{html}");
}

#[test]
fn only_a_finding_the_cursor_can_reach_is_a_link_in_the_popover() {
    let html = render(Case {
        file: FileStateView::Loaded(view(6, |_| {})),
        popover: Some(popover(|_| {})),
        ..Case::default()
    });
    // L88 is reachable (a button); L214 was decided and left the table (plain text).
    assert_eq!(count(&html, "class=\"cv-pop-link\""), 1, "{html}");
    assert!(html.contains("cv-pop-dim"));
}

#[test]
fn a_pinned_popover_says_so_and_a_deviation_reads_its_claim() {
    let p = popover(|f| {
        f["rule_id"] = "API-VERSIONING-1".into();
        f["kind"] = "deviation".into();
        f["deviating_sites"] = 2.into();
        f["assessed_sites"] = 47.into();
        f["convention_option_id"] = "versioned".into();
        f["convention_label"] = "URI-versioned endpoints".into();
    });
    let html = render(Case {
        file: FileStateView::Loaded(view(6, |_| {})),
        popover: Some(p),
        pinned: true,
        ..Case::default()
    });
    assert!(html.contains("cv-popover-pinned"));
    assert!(html.contains("kind-deviation"));
    assert!(html.contains("URI-versioned endpoints"), "{html}");
    assert!(!html.contains("User input reaches the query"));
}

#[test]
fn a_reference_is_a_location_not_the_finding() {
    let html = render(Case {
        file: FileStateView::Loaded(view(6, |v| v["block"] = serde_json::Value::Null)),
        viewing: Some("src/other.rs".into()),
        line_cursor: Some(4),
        position: (0, 2),
        marks: vec![mark(5, "high", false, 1)],
        ..Case::default()
    });
    // The header names the file on screen and says it is a reference.
    assert!(html.contains("src/other.rs"), "{html}");
    assert!(!html.contains("src/db.rs"));
    assert!(html.contains("cv-refchip"));
    assert!(html.contains("line 4 of 6"));
    // The finding's line, band and minimap tick belong to its own file.
    assert_eq!(count(&html, "cv-line-hit"), 0, "{html}");
    assert_eq!(count(&html, "cv-line-band"), 0);
    assert_eq!(count(&html, "cv-mini-cur"), 0);
    assert!(!html.contains("in this file"));
    // The line the curator jumped to is marked.
    assert_eq!(count(&html, "cv-line-cursor"), 1);
    // The file's own findings are still marked.
    assert_eq!(count(&html, "class=\"cv-mark cv-sev-"), 1);
}

#[test]
fn the_finding_in_its_own_file_has_no_reference_chip() {
    let html = render(Case {
        file: FileStateView::Loaded(view(6, |_| {})),
        ..Case::default()
    });
    assert!(!html.contains("cv-refchip"));
    assert_eq!(count(&html, "cv-mini-cur"), 1);
}

#[test]
fn the_rule_hub_above_the_viewer_turns_the_keys_off_and_says_how_to_return() {
    let html = render(Case {
        file: FileStateView::Loaded(view(6, |_| {})),
        hub_open: true,
        ..Case::default()
    });
    assert!(html.contains("cv-keys off"));
    assert!(html.contains("The Rule Hub is open. Esc closes it and returns here."));
}

#[test]
fn the_key_strip_names_the_new_keys() {
    let html = render(Case {
        file: FileStateView::Loaded(view(6, |_| {})),
        ..Case::default()
    });
    for needle in ["/ find", "S symbol", "Y link", "H rule"] {
        assert!(html.contains(needle), "{needle}");
    }
}

#[test]
fn ranges_on_a_line_come_from_the_file_ordered_match_list() {
    let s = SearchProps {
        needle_chars: 3,
        matches: Arc::new(vec![(2, 5), (4, 0), (4, 9), (7, 1)]),
        ..SearchProps::default()
    };
    assert_eq!(ranges_on_line(Some(&s), 4), vec![(0, 3), (9, 3)]);
    assert_eq!(ranges_on_line(Some(&s), 3), Vec::<(usize, usize)>::new());
    assert_eq!(ranges_on_line(Some(&s), 7), vec![(1, 3)]);
    assert!(ranges_on_line(None, 4).is_empty());
    let empty = SearchProps::default();
    assert!(ranges_on_line(Some(&empty), 1).is_empty());
}

#[test]
fn a_reference_path_is_only_a_path_that_is_not_the_findings_own() {
    let own = "src/db.rs".to_string();
    let other = "src/x.rs".to_string();
    assert_eq!(
        reference_path("src/db.rs", Some(&other)),
        Some(other.clone())
    );
    assert_eq!(reference_path("src/db.rs", Some(&own)), None);
    assert_eq!(reference_path("src/db.rs", None), None);
}
