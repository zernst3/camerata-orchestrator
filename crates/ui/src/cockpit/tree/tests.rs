//! The tree host's reads and writes, and the screen's pieces that the gallery pages do not reach.

use std::collections::BTreeSet;
use std::rc::Rc;

use camerata_api_types::decisions::{DecisionState, Scope};
use camerata_api_types::edits::EditField;
use camerata_api_types::review_view::{HoldReason, Marker};
use camerata_ui_core::test_support::review_fixtures::{dataset_30k, dataset_base};
use camerata_ui_core::tree::state::{TreeIndex, TreeState};
use camerata_ui_core::triage::PaneFocus;
use dioxus::prelude::*;

use super::*;
use crate::style::GLOBAL_CSS;
use crate::test_harness;
use camerata_ui::review_io::{RecordingWrites, Written};
use camerata_ui::review_source::FixtureReviewSource;

/// A sub-group of the base set with an outlier and a held row on it, and what it holds.
fn node_with_outlier_and_held() -> String {
    let ds = dataset_base();
    ds.tree
        .nodes
        .iter()
        .find(|n| {
            n.level == camerata_api_types::review_view::TreeLevel::Subgroup
                && n.counts.outliers > 0
                && n.counts.held > 0
                && n.decision.is_none()
        })
        .map(|n| n.id.clone())
        .expect("a rule group with an outlier and a held row")
}

#[tokio::test]
async fn node_batch_excludes_outliers_unless_ticked() {
    let node = node_with_outlier_and_held();
    let reads = FixtureReviewSource::base();
    let writes = RecordingWrites::default();
    let ds = dataset_base();
    let members: Vec<_> = ds.node_rows[&node].iter().map(|&i| &ds.rows[i]).collect();
    let outliers: Vec<String> = members
        .iter()
        .filter(|r| r.markers.contains(&Marker::Outlier))
        .map(|r| r.site_key.clone())
        .collect();
    let held: Vec<String> = members
        .iter()
        .filter(|r| r.held.is_some())
        .map(|r| r.site_key.clone())
        .collect();
    assert!(!outliers.is_empty() && !held.is_empty());

    // Nothing ticked: the outliers and the held rows are left out of the one request.
    let plan = plan_batch(
        &reads,
        &node,
        &DecisionState::Confirmed,
        &BTreeSet::new(),
        |_, _| {},
    )
    .await
    .unwrap();
    let id = commit_batch(&writes, &plan, "same pattern across the group", "insp-1")
        .await
        .unwrap();
    assert!(!id.is_empty());
    {
        let log = writes.log.borrow();
        assert_eq!(log.len(), 1, "one decision for the whole node");
        let Written::Decision(req) = &log[0] else {
            panic!("not a decision: {:?}", log[0]);
        };
        assert_eq!(req.scope, Scope::Node(node.clone()));
        assert_eq!(req.state, DecisionState::Confirmed);
        assert_eq!(req.reason, "same pattern across the group");
        for k in outliers.iter().chain(&held) {
            assert!(req.except.contains(k), "{k} is left out");
        }
    }

    // One outlier ticked: it is in, the rest are still out.
    let ticked: BTreeSet<String> = outliers.iter().take(1).cloned().collect();
    let plan = plan_batch(&reads, &node, &DecisionState::Confirmed, &ticked, |_, _| {})
        .await
        .unwrap();
    let writes = RecordingWrites::default();
    commit_batch(&writes, &plan, "r", "insp-1").await.unwrap();
    let log = writes.log.borrow();
    let Written::Decision(req) = &log[0] else {
        panic!("not a decision");
    };
    assert!(
        !req.except.contains(&outliers[0]),
        "the ticked outlier is covered"
    );
    for k in &held {
        assert!(req.except.contains(k), "a held row is always out");
    }
}

#[tokio::test]
async fn a_batch_without_a_reason_writes_nothing_and_says_so() {
    let node = node_with_outlier_and_held();
    let reads = FixtureReviewSource::base();
    let writes = RecordingWrites::default();
    let plan = plan_batch(
        &reads,
        &node,
        &DecisionState::TechDebtLater,
        &BTreeSet::new(),
        |_, _| {},
    )
    .await
    .unwrap();
    let err = commit_batch(&writes, &plan, "   ", "insp-1")
        .await
        .unwrap_err();
    assert_eq!(
        err,
        camerata_ui_core::tree::batch::BatchError::ReasonRequired.message()
    );
    assert!(writes.log.borrow().is_empty());
}

/// Ruling out a batch that covers a row the engine flagged "possible false positive" needs a
/// reason, like every other batch: nothing is posted without one, and a reason goes through with
/// the flagged row covered.
#[tokio::test]
async fn ruling_out_a_batch_with_a_flagged_row_needs_a_reason() {
    let ds = dataset_base();
    let (node, flagged) = ds
        .tree
        .nodes
        .iter()
        .filter(|n| !n.thrown_out && n.counts.sites > 0)
        .find_map(|n| {
            let key = ds.node_rows.get(&n.id)?.iter().find_map(|&i| {
                let r = &ds.rows[i];
                (r.possible_false_positive.is_some() && r.held.is_none())
                    .then(|| r.site_key.clone())
            })?;
            Some((n.id.clone(), key))
        })
        .expect("a node with a flagged row that is not held");
    let reads = FixtureReviewSource::base();
    let writes = RecordingWrites::default();
    // The flagged row ticked, so it is covered and not left out as an unticked outlier.
    let ticked: BTreeSet<String> = std::iter::once(flagged.clone()).collect();
    let plan = plan_batch(
        &reads,
        &node,
        &DecisionState::FalsePositive,
        &ticked,
        |_, _| {},
    )
    .await
    .unwrap();
    assert!(
        plan.keys.contains(&flagged),
        "the flagged row is in the plan"
    );
    for blank in ["", "   "] {
        let err = commit_batch(&writes, &plan, blank, "insp-1")
            .await
            .unwrap_err();
        assert_eq!(
            err,
            camerata_ui_core::tree::batch::BatchError::ReasonRequired.message()
        );
    }
    assert!(writes.log.borrow().is_empty(), "nothing was posted");
    commit_batch(&writes, &plan, "it is test code", "insp-1")
        .await
        .unwrap();
    let log = writes.log.borrow();
    let Written::Decision(req) = &log[0] else {
        panic!("not a decision: {:?}", log[0]);
    };
    assert_eq!(req.state, DecisionState::FalsePositive);
    assert!(!req.except.contains(&flagged));
}

#[tokio::test]
async fn a_refused_batch_comes_back_in_the_servers_words_and_the_plan_stays() {
    let node = node_with_outlier_and_held();
    let reads = FixtureReviewSource::base();
    let writes = RecordingWrites::default();
    *writes.refuse.borrow_mut() = Some("The decision file is read only.".to_string());
    let plan = plan_batch(
        &reads,
        &node,
        &DecisionState::Ignored,
        &BTreeSet::new(),
        |_, _| {},
    )
    .await
    .unwrap();
    let err = commit_batch(&writes, &plan, "accepted risk", "insp-1")
        .await
        .unwrap_err();
    assert_eq!(err, "The decision file is read only.");
}

#[tokio::test]
async fn a_plan_that_cannot_read_the_sites_says_why() {
    let reads = FixtureReviewSource::failing("the server is down");
    let err = plan_batch(
        &reads,
        "cat:authorization",
        &DecisionState::Confirmed,
        &BTreeSet::new(),
        |_, _| {},
    )
    .await
    .unwrap_err();
    assert_eq!(err, "the server is down");
}

#[tokio::test]
async fn editing_a_summary_posts_to_the_edits_route_keyed_by_the_node() {
    let ds = dataset_base();
    let node = ds
        .tree
        .nodes
        .iter()
        .find(|n| n.summary.is_some())
        .unwrap()
        .clone();
    let writes = RecordingWrites::default();
    commit_summary(
        &writes,
        &node,
        "The reviewer's reading.",
        "the model missed the helper",
        "insp-1",
    )
    .await
    .unwrap();
    {
        let log = writes.log.borrow();
        let Written::Edit(req) = &log[0] else {
            panic!("not an edit");
        };
        assert_eq!(req.key, node.id);
        assert_eq!(req.field, EditField::Summary);
        assert_eq!(req.new, "The reviewer's reading.");
    }
    let err = commit_summary(&writes, &node, "Another.", "", "insp-1")
        .await
        .unwrap_err();
    assert!(err.message.contains("needs a reason"), "{err}");
    assert_eq!(writes.log.borrow().len(), 1, "the refusal wrote nothing");
}

#[tokio::test]
async fn a_held_row_is_found_under_its_sub_group_and_the_door_lands_on_it() {
    let ds = dataset_base();
    let reads = FixtureReviewSource::base();
    let index = TreeIndex::new(&ds.tree);
    let held = ds
        .rows
        .iter()
        .find(|r| r.held == Some(HoldReason::EvidenceUnverified))
        .unwrap();
    let node = held.group_path[2].clone();
    let sub = locate_site(&reads, &index, &node, &held.rule_id, &held.site_key)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(Some(&sub), held.group_path.get(2));
    assert!(index.holds_sites(&sub));
    // A row with no place of its own falls back to the rule node its id names.
    let by_rule = locate_site(&reads, &index, "", &held.rule_id, &held.site_key)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(Some(&by_rule), held.group_path.get(2));
    // A rule the tree does not have, a node it does not have, and a key it does not hold are
    // not found.
    assert_eq!(
        locate_site(&reads, &index, "", "NOPE-9", &held.site_key).await,
        Ok(None)
    );
    assert_eq!(
        locate_site(
            &reads,
            &index,
            "sub:NOPE-9/1",
            &held.rule_id,
            &held.site_key
        )
        .await,
        Ok(None)
    );
    assert_eq!(
        locate_site(&reads, &index, &node, &held.rule_id, "no\0such\0key\x01").await,
        Ok(None)
    );
}

#[tokio::test]
async fn a_model_named_row_and_a_tool_row_open_though_their_id_names_no_rule_node() {
    // The finding's own id is not its rule node: `AI-0042` sits under `rule:ai/<category>`, a
    // tool row under the tool's rule. Both rows keep the places the tree gave them.
    let mut ds = dataset_base();
    let mut picks = ds
        .rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.held.is_some() && r.thrown_out_reason.is_none())
        .map(|(i, _)| i);
    let (ai, tool) = (picks.next().unwrap(), picks.next().unwrap());
    ds.rows[ai].rule_id = "AI-0042".to_string();
    ds.rows[tool].rule_id = "no-eval".to_string();
    let index = TreeIndex::new(&ds.tree);
    let reads = FixtureReviewSource::new(ds.clone());
    for i in [ai, tool] {
        let row = &ds.rows[i];
        assert!(
            index.node(&format!("rule:{}", row.rule_id)).is_none(),
            "the id names no node ({})",
            row.rule_id
        );
        // What the server now sends: the row's own sub-group.
        let found = locate_site(
            &reads,
            &index,
            &row.group_path[2],
            &row.rule_id,
            &row.site_key,
        )
        .await
        .unwrap();
        assert_eq!(found.as_ref(), row.group_path.get(2), "{}", row.rule_id);
        // The old reading, built from the id, misses it.
        assert_eq!(
            locate_site(&reads, &index, "", &row.rule_id, &row.site_key).await,
            Ok(None),
            "{}",
            row.rule_id
        );
    }
}

#[tokio::test]
async fn a_failed_page_read_is_an_error_not_a_missing_row() {
    let ds = dataset_base();
    let index = TreeIndex::new(&ds.tree);
    let reads = FixtureReviewSource::failing("the server is down");
    let held = ds.rows.iter().find(|r| r.held.is_some()).unwrap();
    let err = locate_site(
        &reads,
        &index,
        &held.group_path[2],
        &held.rule_id,
        &held.site_key,
    )
    .await
    .unwrap_err();
    assert!(err.contains("the server is down"), "{err}");
}

/// The table's rows are the loaded sites, open group or not (a closed group's rows are in the
/// table so a jump has a row to land on), and only the row under the cursor is focused.
#[test]
fn the_table_rows_are_the_loaded_sites_and_only_the_cursor_row_is_focused() {
    use super::review_table::review_rows;
    let ds = dataset_base();
    let index = TreeIndex::new(&ds.tree);
    assert!(review_rows(&index, &TreeState::default()).is_empty());

    let mut state = TreeState::default();
    let sub = ds
        .tree
        .nodes
        .iter()
        .find(|n| n.level == camerata_api_types::review_view::TreeLevel::Subgroup && !n.thrown_out)
        .unwrap()
        .id
        .clone();
    let requests = state.open_path(&index, &sub);
    for r in &requests {
        let page = ds
            .sites_page(&r.node, r.cursor.as_deref(), r.limit)
            .unwrap();
        state.apply_page(&page);
    }
    let first = state.loaded[&sub].rows[0].site_key.clone();
    state.focus_site(&sub, &first);
    let rows = review_rows(&index, &state);
    assert_eq!(rows.len(), state.loaded[&sub].rows.len());
    assert!(rows.iter().all(|r| r.node == sub && r.path[2] == sub));
    assert_eq!(
        rows.iter().filter(|r| r.focused).count(),
        1,
        "one focused row"
    );
    assert!(rows.iter().find(|r| r.focused).unwrap().row.site_key == first);

    // Closing the group keeps its rows in the table.
    state.close_node(&index, &sub);
    assert_eq!(review_rows(&index, &state).len(), rows.len());
}

/// Scale (DEVELOPMENT_PROCESS section 16): the 30,000-site set, every sub-group's first page read.
/// The default view holds every row that was read (none cut), a search narrows them to the ones
/// that match, a state tab narrows them again, and the toolbar says how many of how many.
#[test]
fn thirty_thousand_sites_fill_the_table_and_search_and_a_tab_narrow_it() {
    use super::review_table::review_rows;
    use camerata_ui_core::test_support::review_fixtures::dataset_30k;
    use camerata_ui_core::tree::views::{matches_query, StateTab, ViewState};

    let ds = dataset_30k();
    let index = Rc::new(TreeIndex::new(&ds.tree));
    let mut state = TreeState::default();
    camerata_ui_core::test_support::review_fixtures::read_first_pages(&ds, &index, &mut state);
    let loaded: usize = state.loaded.values().map(|l| l.rows.len()).sum();
    assert!(loaded >= 10_000, "{loaded} sites read");
    for (node, l) in &state.loaded {
        if l.total <= camerata_api_types::review_view::SITES_PAGE_SIZE {
            assert_eq!(l.rows.len(), l.total, "{node} is whole: nothing is cut");
        } else {
            assert!(l.show_more_label().is_some(), "{node} says there is more");
        }
    }
    let rows = review_rows(&index, &state);
    assert_eq!(rows.len(), loaded, "the default view holds every row read");

    // One search: the rows that match, and only those.
    let rule = rows[rows.len() / 2].row.rule_id.clone();
    let want = rows.iter().filter(|r| matches_query(&r.row, &rule)).count();
    assert!(want > 0 && want < loaded);
    state.set_view(ViewState {
        query: rule.clone(),
        ..ViewState::default()
    });
    assert_eq!(review_rows(&index, &state).len(), want);

    // The page says how many of how many.
    let html = test_harness::render_props(
        ScreenHarness,
        ScreenProps {
            index: index.clone(),
            state: state.clone(),
            prompt: None,
            focus: PaneFocus::Elsewhere,
        },
    );
    assert!(
        html.contains(&format!(
            "{} of {} rows shown",
            camerata_ui_core::tree::thousands(want),
            camerata_ui_core::tree::thousands(loaded)
        )),
        "the toolbar names the counts"
    );

    // One tab on top of the search: fewer or the same, never more.
    state.set_view(ViewState {
        tab: StateTab::Unresolved,
        query: rule,
        ..ViewState::default()
    });
    let narrower = review_rows(&index, &state);
    assert!(narrower.len() <= want);
    assert!(narrower.iter().all(|r| r.row.decision.is_none()));
}

// ── Screens that the gallery pages do not reach ───────────────────────────────────────────

#[derive(Clone, PartialEq, Props)]
struct ScreenProps {
    index: Rc<TreeIndex>,
    state: TreeState,
    prompt: Option<TreePrompt>,
    focus: PaneFocus,
}

#[component]
fn ScreenHarness(props: ScreenProps) -> Element {
    rsx! {
        TreeScreen {
            index: props.index.clone(),
            state: props.state.clone(),
            status: TreeStatus::Ready,
            group_reviewed: true,
            focus: props.focus,
            prompt: props.prompt.clone(),
            undo: None,
        }
    }
}

fn screen(state: TreeState, prompt: Option<TreePrompt>, focus: PaneFocus) -> String {
    let ds = dataset_base();
    test_harness::render_props(
        ScreenHarness,
        ScreenProps {
            index: Rc::new(TreeIndex::new(&ds.tree)),
            state,
            prompt,
            focus,
        },
    )
    .replace(GLOBAL_CSS, "")
}

/// The screen of a tree the test changed, with the table in focus.
pub(super) fn screen_of(index: Rc<TreeIndex>, state: TreeState) -> String {
    test_harness::render_props(
        ScreenHarness,
        ScreenProps {
            index,
            state,
            prompt: None,
            focus: PaneFocus::Cursor,
        },
    )
    .replace(GLOBAL_CSS, "")
}

fn focused_on_a_node(with_edit: bool) -> (TreeState, String) {
    let ds = dataset_base();
    let node = ds
        .tree
        .nodes
        .iter()
        .find(|n| {
            n.summary.is_some()
                && !n.thrown_out
                && n.level == camerata_api_types::review_view::TreeLevel::Rule
        })
        .unwrap()
        .id
        .clone();
    let _ = with_edit;
    (on_the_group(&ds.tree, &node), node)
}

/// The table with every row of the group `node` read, its parents open, and the group in hand: a
/// group with no row on the table is not on it either.
pub(super) fn on_the_group(
    tree: &camerata_api_types::review_view::TreeView,
    node: &str,
) -> TreeState {
    let ds = dataset_base();
    let index = TreeIndex::new(tree);
    let mut state = TreeState::default();
    for sub in index.subgroups_under(node) {
        let rows: Vec<_> = ds.node_rows[&sub]
            .iter()
            .map(|&i| std::sync::Arc::new(ds.rows[i].clone()))
            .collect();
        state.loaded.insert(
            sub,
            camerata_ui_core::tree::state::LoadedSites {
                total: rows.len(),
                rows,
                first_page_in: true,
                ..Default::default()
            },
        );
    }
    state.open.extend(index.path_to(node));
    state.open.remove(node);
    state.focus_node(node);
    state
}

#[test]
fn the_summary_editor_shows_the_summary_a_reason_field_and_commit() {
    let (state, node) = focused_on_a_node(false);
    let html = screen(
        state,
        Some(TreePrompt::Summary {
            node,
            text: "The reviewer's draft.".to_string(),
            reason: String::new(),
            error: Some(
                "An edit needs a reason: say why the model's summary was wrong.".to_string(),
            ),
        }),
        PaneFocus::ReasonPrompt,
    );
    assert!(html.contains("Edit the summary of this node"));
    assert!(html.contains("The reviewer&#39;s draft.") || html.contains("The reviewer's draft."));
    assert!(
        html.contains("Why the model&#39;s summary was wrong")
            || html.contains("Why the model's summary was wrong")
    );
    assert!(html.contains("An edit needs a reason"), "the refusal shows");
    assert!(html.contains("Commit"));
    // The summary's Edit button gives way to the editor; the two client reasons keep theirs.
    assert_eq!(
        html.matches(">Edit</button>").count(),
        2,
        "the Edit button gives way to the editor"
    );
    assert!(!html.contains('\u{2014}'));
}

#[test]
fn a_node_pane_offers_the_four_batch_decisions_and_a_summary_edit() {
    let (state, _) = focused_on_a_node(false);
    let html = screen(state, None, PaneFocus::Cursor);
    for label in [
        "Confirm all",
        "Ignore all",
        "False positive all",
        "Tech debt all",
        "Summary (model)",
    ] {
        assert!(html.contains(label), "no {label}");
    }
    assert!(html.contains(">Edit</button>"));
}

#[test]
fn planning_a_batch_says_how_far_the_read_has_got() {
    let (state, node) = focused_on_a_node(false);
    let html = screen(
        state,
        Some(TreePrompt::Planning {
            node,
            state: TriageState::Confirmed,
            read: 500,
            total: 2_210,
        }),
        PaneFocus::ReasonPrompt,
    );
    assert!(
        html.contains("Reading the sites to plan the batch: 500 of 2,210."),
        "{html}"
    );
}

#[test]
fn a_plan_that_could_not_be_read_shows_the_reason() {
    let (state, node) = focused_on_a_node(false);
    let html = screen(
        state,
        Some(TreePrompt::PlanFailed {
            node,
            message: "the server is down".to_string(),
        }),
        PaneFocus::ReasonPrompt,
    );
    assert!(html.contains("the server is down"));
    assert!(html.contains("role=\"alert\""));
}

#[test]
fn a_thrown_out_node_takes_no_batch() {
    let ds = dataset_base();
    let node = ds
        .tree
        .nodes
        .iter()
        .find(|n| n.thrown_out)
        .unwrap()
        .id
        .clone();
    let state = on_the_group(&ds.tree, &node);
    let html = screen(state, None, PaneFocus::Cursor);
    assert!(html.contains("disabled"), "the batch buttons are off");
    assert!(
        html.contains("thrown out by the engine"),
        "and the tooltip says why"
    );
}

#[test]
fn a_stale_summary_edit_is_shown_beside_the_models_summary() {
    let ds = dataset_base();
    let mut tree = ds.tree.clone();
    let node = tree
        .nodes
        .iter_mut()
        .find(|n| n.summary.is_some() && !n.thrown_out)
        .unwrap();
    node.summary_edit = Some(camerata_api_types::review_view::EditView {
        id: "edit-000001".into(),
        field: EditField::Summary,
        old: "The old model summary.".into(),
        new: "My reading from before the rerun.".into(),
        reason: "r".into(),
        by: "zach".into(),
        at: "2026-11-04T09:00:00Z".into(),
        stale: true,
        current_value: node.summary.clone().unwrap_or_default(),
        reapplied_from: None,
    });
    let id = node.id.clone();
    let state = on_the_group(&tree, &id);
    let html = test_harness::render_props(
        ScreenHarness,
        ScreenProps {
            index: Rc::new(TreeIndex::new(&tree)),
            state,
            prompt: None,
            focus: PaneFocus::Cursor,
        },
    );
    assert!(
        html.contains(
            "Your edit (stale, the model&#39;s summary changed): My reading from before the rerun."
        ) || html.contains(
            "Your edit (stale, the model's summary changed): My reading from before the rerun."
        ),
        "{}",
        &html[html.len().saturating_sub(3000)..]
    );
    assert!(
        html.contains("Summary (model)"),
        "the summary is still the model's"
    );
}

#[test]
fn the_site_pane_shows_its_decision_buttons_and_a_site_prompt() {
    let ds = dataset_base();
    let index = TreeIndex::new(&ds.tree);
    let sub = ds
        .tree
        .nodes
        .iter()
        .find(|n| {
            n.level == camerata_api_types::review_view::TreeLevel::Subgroup
                && !n.thrown_out
                && n.counts.sites > 3
        })
        .unwrap()
        .id
        .clone();
    let mut state = TreeState::default();
    for r in state.open_path(&index, &sub) {
        let page = ds
            .sites_page(&r.node, r.cursor.as_deref(), r.limit)
            .unwrap();
        state.apply_page(&page);
    }
    let key = state.loaded[&sub].rows[0].site_key.clone();
    state.focus_site(&sub, &key);
    let html = screen(
        state.clone(),
        Some(TreePrompt::Site {
            node: sub.clone(),
            key: key.clone(),
            state: TriageState::Ignored,
            reason: String::new(),
            error: None,
        }),
        PaneFocus::ReasonPrompt,
    );
    for label in ["Confirmed", "Ignored", "Tech debt", "False positive"] {
        assert!(html.contains(label), "no {label}");
    }
    assert!(html.contains("Reason for \u{201c}Ignored\u{201d} on 1 site (required)"));
    assert!(!html.contains('\0'));
}

#[test]
fn a_carrier_row_shows_the_also_match_chip_a_carried_row_points_at_its_carrier_and_the_place_prompt_names_every_rule(
) {
    use camerata_api_types::review_view::{CarriedByView, CarriedRuleView};
    let ds = dataset_base();
    let index = TreeIndex::new(&ds.tree);
    let sub = ds
        .tree
        .nodes
        .iter()
        .find(|n| {
            n.level == camerata_api_types::review_view::TreeLevel::Subgroup
                && !n.thrown_out
                && n.counts.sites > 3
        })
        .unwrap()
        .id
        .clone();
    let mut state = TreeState::default();
    for r in state.open_path(&index, &sub) {
        let page = ds
            .sites_page(&r.node, r.cursor.as_deref(), r.limit)
            .unwrap();
        state.apply_page(&page);
    }
    {
        let rows = &mut state.loaded.get_mut(&sub).unwrap().rows;
        std::sync::Arc::make_mut(&mut rows[0]).place_id = "place:0123456789ab".to_string();
        std::sync::Arc::make_mut(&mut rows[0]).carries = vec![CarriedRuleView {
            rule_id: "SEC-OTHER-1".to_string(),
            site_key: "carried-key".to_string(),
            node_id: "sub:SEC-OTHER-1/0".to_string(),
            severity: "low".to_string(),
            kind: Some(camerata_api_types::audit::FindingKind::Defect),
            held: Some(HoldReason::EvidenceUnverified),
            stage1_real: "yes".to_string(),
            escalation_reason: None,
            escalation_rank: None,
            decision: None,
            needs_own_decision: false,
            decided_alone: false,
            severity_set_on: None,
            stopped_decision: None,
        }];
        std::sync::Arc::make_mut(&mut rows[1]).markers = vec![Marker::Carried];
        std::sync::Arc::make_mut(&mut rows[1]).carried_by = Some(CarriedByView {
            site_key: rows[0].site_key.clone(),
            node_id: sub.clone(),
            rule_id: rows[0].rule_id.clone(),
            path: "src/deep/carrier.rs".to_string(),
            line: 42,
            decided: false,
        });
    }
    let (carrier, carried) = {
        let rows = &state.loaded[&sub].rows;
        (rows[0].clone(), rows[1].clone())
    };
    state.focus_site(&sub, &carrier.site_key);
    let plan = camerata_ui_core::tree::place::place_plan(
        &carrier,
        &DecisionState::Confirmed,
        &BTreeSet::new(),
    );
    let html = screen(
        state,
        Some(TreePrompt::Batch {
            node: plan.node.clone(),
            state: TriageState::Confirmed,
            plan,
            reason: String::new(),
            error: None,
            ruling: None,
        }),
        PaneFocus::ReasonPrompt,
    );
    assert!(html.contains("+1 also match"), "the carrier's chip");
    assert!(html.contains("row-carried"), "the carried row is dimmed");
    assert!(
        html.contains(&format!(
            "carried by {} at carrier.rs:42",
            carried.carried_by.as_ref().unwrap().rule_id
        )),
        "the pointer names the carrier"
    );
    assert!(
        html.contains("Note for \u{201c}Confirmed\u{201d} on this place (optional)"),
        "{html}"
    );
    assert!(
        html.contains("This writes 1 rule record at this place"),
        "{html}"
    );
    assert!(
        html.contains("SEC-OTHER-1 (low, defect) (evidence unverified)"),
        "the held rule is named with its reason"
    );
    assert!(!html.contains('\0'));
}

// ── rows that kept their own decision, and the explicit action (PO ruling on #611) ────────────

mod kept_own {
    use super::*;
    use camerata_api_types::review_view::NodeDecisionSummary;
    use camerata_ui_core::tree::unshown::MajorRow;
    use dioxus::dioxus_core::{ElementId, Mutation, Mutations};
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        static APPLIED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        static DISMISSED: RefCell<u32> = const { RefCell::new(0) };
        static NODE: RefCell<Option<TreeNodeView>> = const { RefCell::new(None) };
        static OFFER: RefCell<Option<KeptOffer>> = const { RefCell::new(None) };
    }

    /// A sub-group of the base set carrying a group decision that left `kept` rows alone.
    fn node_with_kept(kept: usize) -> TreeNodeView {
        let ds = dataset_base();
        let mut node = ds
            .tree
            .nodes
            .iter()
            .find(|n| n.level == camerata_api_types::review_view::TreeLevel::Subgroup)
            .cloned()
            .expect("a rule group");
        node.decision = Some(NodeDecisionSummary {
            id: "dec-000007".to_string(),
            state: DecisionState::Confirmed,
            reason: "the pattern is real".to_string(),
            decided_at: "2026-11-04T09:00:00Z".to_string(),
            covered: 3,
            left_out: kept,
            kept_own: kept,
        });
        node
    }

    #[component]
    fn NodeApp() -> Element {
        let node = NODE.with(|n| n.borrow().clone().expect("a node"));
        rsx! {
            NodeSide {
                crumbs: Vec::<(String, String)>::new(),
                node,
                prompt: None,
                on_batch: Callback::new(|_: TriageState| {}),
                on_edit_summary: Callback::new(|()| {}),
                on_edit_why: Callback::new(|_: EditField| {}),
                on_prompt_reason: Callback::new(|_: String| {}),
                on_prompt_text: Callback::new(|_: String| {}),
                on_prompt_commit: Callback::new(|()| {}),
                on_prompt_cancel: Callback::new(|()| {}),
                on_apply_kept: Callback::new(|id: String| APPLIED.with(|a| a.borrow_mut().push(id))),
            }
        }
    }

    #[component]
    fn OfferApp() -> Element {
        let offer = OFFER.with(|o| o.borrow().clone());
        rsx! {
            KeptOfferBar {
                offer: offer.expect("an offer"),
                on_apply: Callback::new(|id: String| APPLIED.with(|a| a.borrow_mut().push(id))),
                on_dismiss: Callback::new(|()| DISMISSED.with(|d| *d.borrow_mut() += 1)),
            }
        }
    }

    /// The element each `id` attribute landed on.
    fn ids_of(mutations: &Mutations) -> HashMap<String, ElementId> {
        mutations
            .edits
            .iter()
            .filter_map(|m| match m {
                Mutation::SetAttribute {
                    name: "id",
                    value: dioxus::dioxus_core::AttributeValue::Text(text),
                    id,
                    ..
                } => Some((text.clone(), *id)),
                _ => None,
            })
            .collect()
    }

    fn click(vdom: &VirtualDom, id: ElementId) {
        dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        let data: Box<dyn std::any::Any> = Box::new(dioxus::html::SerializedMouseData::default());
        let platform: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
        vdom.runtime()
            .handle_event("click", dioxus::dioxus_core::Event::new(platform, true), id);
    }

    #[test]
    fn a_node_head_says_how_many_rows_kept_their_own_decision_and_the_button_applies() {
        NODE.with(|n| *n.borrow_mut() = Some(node_with_kept(2)));
        APPLIED.with(|a| a.borrow_mut().clear());
        let mut vdom = VirtualDom::new(NodeApp);
        let ids = ids_of(&vdom.rebuild_to_vec());
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("2 rows kept their own decision."), "{html}");
        let button = *ids.get(NODE_APPLY_KEPT_ID).expect("the apply button");
        click(&vdom, button);
        assert_eq!(
            APPLIED.with(|a| a.borrow().clone()),
            vec!["dec-000007".to_string()]
        );
    }

    #[test]
    fn the_apply_toast_never_says_zero_rows() {
        assert!(applied_message(0).starts_with("Nothing was applied"));
        assert!(applied_message(1).contains("1 row that kept its own decision"));
        assert!(applied_message(3).contains("3 rows that kept their own decision"));
    }

    #[test]
    fn a_node_head_with_no_kept_rows_offers_no_action() {
        NODE.with(|n| *n.borrow_mut() = Some(node_with_kept(0)));
        let mut vdom = VirtualDom::new(NodeApp);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(!html.contains("kept their own decision"), "{html}");
        assert!(!html.contains(NODE_APPLY_KEPT_ID), "{html}");
    }

    /// Cancel under the named rows takes the names away and leaves every decision and the offer.
    #[tokio::test]
    async fn cancel_puts_the_named_rows_away_and_applies_nothing() {
        OFFER.with(|o| {
            *o.borrow_mut() = Some(KeptOffer {
                seen: Vec::new(),
                decision_id: "dec-000009".to_string(),
                count: 1,
                major: vec![MajorRow {
                    site_key: "k".to_string(),
                    severity: "critical".to_string(),
                    rule_id: "SEC-1".to_string(),
                    place: "src/a.rs:3".to_string(),
                    headline: "A secret in the code".to_string(),
                }],
                rows: Vec::new(),
            })
        });
        APPLIED.with(|a| a.borrow_mut().clear());
        DISMISSED.with(|d| *d.borrow_mut() = 0);
        let mut page = crate::click_harness::Mounted::mount_app(|| rsx! { OfferApp {} });
        let before = page.listening("click");
        page.click(OFFER_APPLY_KEPT_ID);
        page.until("the row is named", |h| h.contains("SEC-1 at src/a.rs:3"))
            .await;
        assert_eq!(page.listening("click"), before + 2, "Replace and Cancel");
        page.send_nth("click", before + 1, "");
        page.until("the names are away", |h| !h.contains("SEC-1 at src/a.rs:3"))
            .await;
        assert!(APPLIED.with(|a| a.borrow().is_empty()));
        assert_eq!(DISMISSED.with(|d| *d.borrow()), 0, "the offer stays");
    }

    /// The bar about a row of its own: one button leads there, the other puts the bar away.
    #[test]
    fn the_two_buttons_of_the_bar_about_an_open_row_do_not_change_places() {
        thread_local! {
            static PRESSED: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
        }
        fn app() -> Element {
            rsx! {
                LeftOpenBar {
                    line: "One place is open.",
                    on_open: Callback::new(|()| PRESSED.with(|p| p.borrow_mut().push("open"))),
                    on_dismiss: Callback::new(|()| PRESSED.with(|p| p.borrow_mut().push("later"))),
                }
            }
        }
        let page = crate::click_harness::Mounted::mount_app(app);
        page.click(LEFT_OPEN_LATER);
        page.click(LEFT_OPEN_GO);
        assert_eq!(PRESSED.with(|p| p.borrow().clone()), vec!["later", "open"]);
    }

    #[test]
    fn the_offer_after_a_group_decision_applies_or_dismisses() {
        OFFER.with(|o| {
            *o.borrow_mut() = Some(KeptOffer {
                seen: Vec::new(),
                decision_id: "dec-000009".to_string(),
                count: 1,
                major: vec![MajorRow {
                    site_key: "k".to_string(),
                    severity: "critical".to_string(),
                    rule_id: "SEC-1".to_string(),
                    place: "src/a.rs:3".to_string(),
                    headline: "A secret in the code".to_string(),
                }],
                rows: Vec::new(),
            })
        });
        APPLIED.with(|a| a.borrow_mut().clear());
        DISMISSED.with(|d| *d.borrow_mut() = 0);
        let mut vdom = VirtualDom::new(OfferApp);
        let ids = ids_of(&vdom.rebuild_to_vec());
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("1 row kept its own decision."), "{html}");
        // The bar is one line high whatever it is about: the names come with the reviewer's press.
        assert!(!html.contains("SEC-1 at src/a.rs:3"), "{html}");
        click(&vdom, *ids.get(OFFER_DISMISS_KEPT_ID).expect("dismiss"));
        assert_eq!(DISMISSED.with(|d| *d.borrow()), 1);
        assert!(
            APPLIED.with(|a| a.borrow().is_empty()),
            "dismissing changes nothing"
        );
        click(&vdom, *ids.get(OFFER_APPLY_KEPT_ID).expect("apply"));
        assert!(
            APPLIED.with(|a| a.borrow().is_empty()),
            "a critical row is named before its decision is replaced"
        );
        let named = ids_of(&vdom.render_immediate_to_vec());
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("SEC-1 at src/a.rs:3"), "it is named: {html}");
        click(&vdom, *named.get(OFFER_APPLY_NAMED_ID).expect("replace"));
        assert_eq!(
            APPLIED.with(|a| a.borrow().clone()),
            vec!["dec-000009".to_string()]
        );
    }

    /// The write side: the commit answers which rows kept their own decision, and the explicit
    /// action is its own write that names the group decision.
    #[tokio::test]
    async fn committing_a_batch_reports_the_kept_rows_and_apply_is_its_own_write() {
        let node = node_with_outlier_and_held();
        let reads = FixtureReviewSource::base();
        let writes = RecordingWrites::default();
        *writes.kept_own.borrow_mut() = vec!["k1".to_string(), "k2".to_string()];
        let plan = plan_batch(
            &reads,
            &node,
            &DecisionState::Confirmed,
            &BTreeSet::new(),
            |_, _| {},
        )
        .await
        .unwrap();
        let (recorded, _) = commit_batch_recorded(&writes, &plan, "same pattern", "insp-1")
            .await
            .unwrap();
        assert_eq!(recorded.decision.kept_own.len(), 2);
        {
            let log = writes.log.borrow();
            assert_eq!(log.len(), 1, "a group decision writes only the decision");
        }
        let id = recorded.decision.id.as_str();
        let seen = camerata_ui_core::tree::batch::kept_as_seen(&plan, &recorded.decision.kept_own);
        let applied = camerata_ui::review_io::ReviewWrites::apply_to_kept(&writes, id, seen)
            .await
            .unwrap();
        assert_eq!(applied, 2);
        assert!(matches!(
            writes.log.borrow().last(),
            Some(Written::ApplyToKept(id, seen)) if *id == recorded.decision.id && seen.len() == 2
        ));
    }
}

// ── #1200: a Confirmed place decision that also rules on its held head ───────────────────

mod held_head_commit {
    use super::*;
    use camerata_api_types::review_view::{CarriedRuleView, HoldReason};
    use camerata_ui::review_io::Written;
    use camerata_ui_core::tree::batch::{committed_row_count, TreeUndo};
    use camerata_ui_core::tree::place::place_plan_ruling;

    /// A held critical carrier at `place:p` carrying one open Low rule.
    fn plan() -> BatchPlan {
        plan_of(true)
    }

    /// The same place; `held` false is the head after its own record was written (decided alone,
    /// no longer held).
    fn plan_of(held: bool) -> BatchPlan {
        plan_of_state(held, DecisionState::Confirmed)
    }

    fn plan_of_state(held: bool, state: DecisionState) -> BatchPlan {
        let mut head = dataset_base().rows[0].clone();
        head.site_key = "head".to_string();
        head.rule_id = "SEC-HEAD".to_string();
        head.severity = "critical".to_string();
        head.place_id = "place:p".to_string();
        head.held = held.then_some(HoldReason::EvidenceUnverified);
        head.needs_own_decision = true;
        head.decided_alone = !held;
        head.decision = None;
        head.carries = vec![CarriedRuleView {
            rule_id: "SEC-OPEN".to_string(),
            site_key: "open".to_string(),
            node_id: "sub:SEC-OPEN/0".to_string(),
            severity: "low".to_string(),
            kind: None,
            held: None,
            stage1_real: "yes".to_string(),
            escalation_reason: None,
            escalation_rank: None,
            decision: None,
            needs_own_decision: false,
            decided_alone: false,
            severity_set_on: None,
            stopped_decision: None,
        }];
        let plan = place_plan_ruling(&head, &state, &BTreeSet::new(), false);
        assert_eq!(plan.head_by_name.is_some(), held, "{plan:?}");
        plan
    }

    /// Undo after the mixed commit revokes the place record first, then the head's own decision:
    /// nothing is left behind.
    #[tokio::test]
    async fn undo_revokes_the_place_record_then_the_head() {
        let writes = RecordingWrites::default();
        let plan = plan();
        let (recorded, also) = commit_batch_recorded(&writes, &plan, "real", "insp-1")
            .await
            .unwrap();
        assert_eq!(also.len(), 1, "the head's own record");
        let undo = TreeUndo::for_batch(
            &recorded.decision.id,
            committed_row_count(&plan, &also),
            TriageState::Confirmed,
            0,
        )
        .with_also_revoke(also.clone(), "SEC-HEAD");
        assert_eq!(undo.message, "2 rows confirmed.", "the head counts too");
        revoke_undo(&writes, &undo).await.unwrap();
        let revoked: Vec<String> = writes
            .log
            .borrow()
            .iter()
            .filter_map(|w| match w {
                Written::Revoke(id) => Some(id.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(revoked, vec![recorded.decision.id.clone(), also[0].clone()]);
        let posted = writes
            .log
            .borrow()
            .iter()
            .filter(|w| matches!(w, Written::Decision(_)))
            .count();
        assert_eq!(
            posted,
            revoked.len(),
            "every record the commit wrote is revoked"
        );
    }

    /// The head's decision went through and the place record was refused: the error names both.
    #[tokio::test]
    async fn a_refused_place_record_says_the_head_was_ruled() {
        let writes = RecordingWrites::default();
        *writes.refuse_after.borrow_mut() = Some(1);
        let err = commit_batch_recorded(&writes, &plan(), "real", "insp-1")
            .await
            .unwrap_err();
        assert!(
            err.contains("The ruling on SEC-HEAD was written, but the place record was not"),
            "{err}"
        );
        assert!(err.contains("Press Confirmed again"), "{err}");
        assert!(err.contains("The place was refused."), "{err}");
    }

    /// The same without an answer: nobody knows whether the place record is stored, so the message
    /// does not say that it is not.
    #[tokio::test]
    async fn a_place_record_without_an_answer_is_not_known() {
        let writes = RecordingWrites::default();
        *writes.refuse_after.borrow_mut() = Some(1);
        writes.away_after.set(true);
        let failure = commit_batch_partial(&writes, &plan(), "real", "insp-1")
            .await
            .unwrap_err();
        assert!(failure.unanswered && failure.head_written.is_some());
        let said = &failure.message;
        assert!(
            said.starts_with("The ruling on SEC-HEAD was written."),
            "{said}"
        );
        assert!(
            said.contains("It is not known whether that was stored."),
            "{said}"
        );
        assert!(!said.contains("was not"), "{said}");
    }

    /// The place record is refused after the head was written: the failure carries the head's
    /// id, and a second commit from the refreshed row (the head now decided) writes the place
    /// record only, never a second head record.
    #[tokio::test]
    async fn a_second_press_after_a_refused_place_record_writes_no_second_head_record() {
        let writes = RecordingWrites::default();
        *writes.refuse_after.borrow_mut() = Some(1);
        let failure = commit_batch_partial(&writes, &plan(), "real", "insp-1")
            .await
            .unwrap_err();
        assert!(failure.head_written.is_some(), "{failure:?}");
        assert!(failure.message.contains("SEC-HEAD"), "{failure:?}");
        *writes.refuse_after.borrow_mut() = None;
        let (_, also) = commit_batch_partial(&writes, &plan_of(false), "real", "insp-1")
            .await
            .unwrap();
        assert!(also.is_empty(), "the head is not written again");
        let decisions: Vec<_> = writes
            .log
            .borrow()
            .iter()
            .filter_map(|w| match w {
                Written::Decision(r) => Some(r.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(decisions.len(), 2, "the head once, the place record once");
        assert_eq!(
            decisions.iter().filter(|r| r.key == "head").count(),
            1,
            "{decisions:?}"
        );
    }

    /// The held head's ruling is written first and stands; the place record is then refused as
    /// stale (#1215). The failure carries the head's id, so the screen takes the head-written arm,
    /// and its message still holds the members-changed words the screens look for.
    #[tokio::test]
    async fn a_stale_place_record_after_a_written_head_keeps_the_head_and_the_fragment() {
        let writes = RecordingWrites::default();
        *writes.refuse_after.borrow_mut() = Some(1);
        *writes.refuse_after_message.borrow_mut() = Some(
            "This place changed since you opened it: 1 row added. Look again and decide."
                .to_string(),
        );
        let failure = commit_batch_partial(&writes, &plan(), "real", "insp-1")
            .await
            .unwrap_err();
        let written: Vec<String> = writes
            .log
            .borrow()
            .iter()
            .filter_map(|w| match w {
                Written::Decision(r) => Some(r.key.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            written,
            vec!["head".to_string()],
            "only the head is written"
        );
        assert_eq!(failure.head_written.as_deref(), Some("dec-000001"));
        assert!(
            camerata_api_types::decisions::is_members_changed(&failure.message),
            "{failure:?}"
        );
        assert!(
            failure
                .message
                .contains("The ruling on SEC-HEAD was written"),
            "{failure:?}"
        );
    }

    /// The words after a refused place record name the button that was pressed.
    #[tokio::test]
    async fn the_refused_place_message_names_the_tech_debt_button_for_tech_debt() {
        let writes = RecordingWrites::default();
        *writes.refuse_after.borrow_mut() = Some(1);
        let failure = commit_batch_partial(
            &writes,
            &plan_of_state(true, DecisionState::TechDebtLater),
            "ticket PORTAL-1",
            "insp-1",
        )
        .await
        .unwrap_err();
        assert!(
            failure.message.contains("Press Tech debt again"),
            "{failure:?}"
        );
        assert!(!failure.message.contains("Confirmed"), "{failure:?}");
    }

    /// The place revoke went through and the head's was refused: the message says so plainly and
    /// the remaining undo entry targets the head's record.
    #[tokio::test]
    async fn a_half_done_undo_says_what_was_undone_and_leaves_the_head_to_retry() {
        let writes = RecordingWrites::default();
        let plan = plan();
        let (recorded, also) = commit_batch_recorded(&writes, &plan, "real", "insp-1")
            .await
            .unwrap();
        let undo = TreeUndo::for_batch(&recorded.decision.id, 2, TriageState::Confirmed, 0)
            .with_also_revoke(also.clone(), "SEC-HEAD");
        // Two posts and the place revoke are logged: the head's revoke is the fourth write.
        *writes.refuse_after.borrow_mut() = Some(3);
        let failure = revoke_undo(&writes, &undo).await.unwrap_err();
        assert!(
            failure
                .message
                .starts_with("The place record was undone. The ruling on SEC-HEAD was not: "),
            "{failure:?}"
        );
        assert_eq!(failure.left, also);
        let again = undo.left_after_partial_undo(&failure.left, 10).unwrap();
        assert_eq!(again.decision_id, also[0]);
        assert!(again.also_revoke.is_empty());
        assert!(!again.used, "Undo can be pressed again");
        // The retry revokes the head.
        *writes.refuse_after.borrow_mut() = None;
        revoke_undo(&writes, &again).await.unwrap();
    }
}

// ── The undo dock keeps its place (#779) ──────────────────────────────────────────────────

mod undo_dock {
    use super::*;
    use camerata_ui_core::tree::batch::TreeUndo;

    #[component]
    fn LiveBar() -> Element {
        let banner = dock_banner(
            Some(&TreeUndo::for_site("d", TriageState::Confirmed, 1_000)),
            2_000,
        )
        .unwrap();
        rsx! { TreeUndoBar { banner, on_undo: move |_| {} } }
    }

    #[component]
    fn SpentBar() -> Element {
        let banner = dock_banner(
            Some(&TreeUndo::for_site("d", TriageState::Confirmed, 1_000)),
            6_000,
        )
        .unwrap();
        rsx! { TreeUndoBar { banner, on_undo: move |_| {} } }
    }

    #[component]
    fn UsedBar() -> Element {
        let mut undo = TreeUndo::for_site("d", TriageState::Confirmed, 1_000);
        undo.spend();
        undo.mark_undone();
        let banner = dock_banner(Some(&undo), 2_000).unwrap();
        rsx! { TreeUndoBar { banner, on_undo: move |_| {} } }
    }

    /// The undo was pressed but its write failed: no `mark_undone`.
    #[component]
    fn FailedBar() -> Element {
        let mut undo = TreeUndo::for_site("d", TriageState::Confirmed, 1_000);
        undo.spend();
        let banner = dock_banner(Some(&undo), 2_000).unwrap();
        rsx! { TreeUndoBar { banner, on_undo: move |_| {} } }
    }

    /// The text the status region announces, and whether the countdown is outside it.
    fn announced(html: &str) -> String {
        let at = html.find(r#"role="status""#).expect("a status region");
        let region = &html[at..];
        let end = region.find("pane-undo-btn").expect("the button");
        let region = &region[..end];
        assert!(
            !region.contains("pane-undo-left"),
            "countdown inside: {html}"
        );
        let left = &html[html.find("pane-undo-left").unwrap()..];
        assert!(
            left[..left.find('>').unwrap()].contains(r#"aria-hidden="true""#),
            "the countdown is hidden from readers: {html}"
        );
        region.to_string()
    }

    fn render(app: fn() -> Element) -> String {
        let mut vdom = VirtualDom::new(app);
        vdom.rebuild_in_place();
        dioxus_ssr::render(&vdom)
    }

    #[test]
    fn a_closed_dock_bar_keeps_its_place_spent_with_a_disabled_button_and_a_status_role() {
        let live = render(LiveBar);
        assert!(live.contains(r#"role="status""#), "{live}");
        assert!(!live.contains("spent"), "{live}");
        assert!(!live.contains("Undo no longer available"), "{live}");
        announced(&live);

        let spent = render(SpentBar);
        assert!(spent.contains("pane-undo spent"), "{spent}");
        assert!(spent.contains(r#"role="status""#), "{spent}");
        assert!(spent.contains("Undo no longer available"), "{spent}");
        assert!(spent.contains("1 row confirmed."), "{spent}");
        assert!(announced(&spent).contains("Undo no longer available"));
        let button = &spent[spent.find("pane-undo-btn").unwrap()..];
        assert!(button[..button.find('>').unwrap()].contains("disabled"));
    }

    #[test]
    fn a_used_undo_is_spent_inside_its_window() {
        let mut undo = TreeUndo::for_site("d", TriageState::Confirmed, 1_000);
        assert_eq!(
            dock_banner(Some(&undo), 2_000).unwrap().seconds_left,
            Some(4)
        );
        undo.spend();
        // Pressed, write not yet answered: spent, and the words claim nothing.
        let pressed = dock_banner(Some(&undo), 2_000).unwrap();
        assert_eq!(pressed.seconds_left, None);
        assert!(!pressed.undone);
        assert_eq!(pressed.message, "1 row confirmed.");
        // The write succeeded.
        undo.mark_undone();
        let banner = dock_banner(Some(&undo), 2_000).unwrap();
        assert_eq!(banner.seconds_left, None);
        assert!(banner.undone);
        assert_eq!(banner.message, "Undone.");
    }

    /// A failed undo must not read "Undone.": the decision still stands.
    #[test]
    fn a_failed_undo_keeps_its_words_and_says_the_undo_is_no_longer_available() {
        let failed = render(FailedBar);
        assert!(!failed.contains("Undone"), "{failed}");
        assert!(failed.contains("1 row confirmed."), "{failed}");
        assert!(announced(&failed).contains("Undo no longer available"));
    }

    #[test]
    fn a_pressed_undo_reads_undone_and_announces_undone() {
        let used = render(UsedBar);
        assert!(used.contains("Undone."), "{used}");
        assert!(!used.contains("1 row confirmed."), "{used}");
        let said = announced(&used);
        assert!(said.contains("Undone."), "{said}");
        assert!(!said.contains("Undo no longer available"), "{said}");
        assert!(
            !said.contains("visually-hidden"),
            "no second, hidden Undone: {said}"
        );
    }
}

// ── #1137 round 2: the lane lines, the unread remainder, the one view past 5,000 rows ─────────

fn lane(state: TreeState) -> String {
    screen(state, None, PaneFocus::Cursor)
}

/// One sub-group failed its first read, and reads are still in line: the lane says so in two
/// lines, and has a Retry for the failed one.
#[test]
fn the_lane_says_how_far_the_reading_is_and_which_groups_could_not_be_read() {
    use camerata_ui_core::tree::table::first_pages_to_read;
    let ds = dataset_base();
    let index = TreeIndex::new(&ds.tree);
    let mut state = TreeState::default();
    // The first three reads go out; one of them fails; the rest are still in line.
    let out = first_pages_to_read(&index, &mut state);
    assert_eq!(out.len(), camerata_ui_core::tree::feed::FEED_WIDTH);
    for r in &out[1..] {
        state.feed.finished(&r.node);
        let page = ds.sites_page(&r.node, None, r.limit).unwrap();
        state.apply_page(&page);
    }
    state.feed.finished(&out[0].node);
    state.apply_failure(&out[0].node, "the server did not answer");
    let html = lane(state.clone());
    assert!(html.contains("review-feed-progress"), "a progress line");
    assert!(html.contains("Loaded "), "{html}");
    assert!(html.contains(" sites"), "the line names sites");
    assert!(html.contains("1 group could not be read"), "a failure line");
    assert!(html.contains("review-feed-retry"), "a Retry");
    // Nothing failed and nothing is in line: no lane line at all.
    let mut whole = TreeState::default();
    camerata_ui_core::test_support::review_fixtures::read_first_pages(&ds, &index, &mut whole);
    let quiet = lane(whole);
    assert!(!quiet.contains("review-feed-progress"));
    assert!(!quiet.contains("could not be read"));
}

/// A search or a tab sees only the sites read: the toolbar names the rest from the tree's totals.
#[test]
fn the_toolbar_names_the_sites_not_read_yet_and_a_control_to_read_them() {
    let ds = dataset_30k();
    let index = TreeIndex::new(&ds.tree);
    let mut state = TreeState::default();
    camerata_ui_core::test_support::review_fixtures::read_first_pages(&ds, &index, &mut state);
    let status = camerata_ui_core::tree::table::feed_status(&index, &state);
    assert!(
        status.unread() > 0,
        "the 30k set has sub-groups past one page"
    );
    let html = test_harness::render_props(
        ScreenHarness,
        ScreenProps {
            index: Rc::new(index),
            state,
            prompt: None,
            focus: PaneFocus::Cursor,
        },
    );
    assert!(
        html.contains(&format!(
            "{} sites are not read yet and are not searched",
            camerata_ui_core::tree::thousands(status.unread())
        )),
        "the unread count is named"
    );
    assert!(html.contains("review-read-rest"), "a control to read them");
}

/// The one view holds every row read: past 5,000 rows the view grows with them. Red without the
/// `set_page_size` call in the table's effect.
#[test]
fn the_table_view_grows_past_five_thousand_rows() {
    use super::review_table::TEST_HANDLE;
    let ds = dataset_30k();
    let index = Rc::new(TreeIndex::new(&ds.tree));
    let mut state = TreeState::default();
    camerata_ui_core::test_support::review_fixtures::read_first_pages(&ds, &index, &mut state);
    // Every sub-group open, so every row is in an open group.
    for root in index.roots().map(|n| n.id.clone()).collect::<Vec<_>>() {
        state.open.insert(root.clone());
        for sub in index.subgroups_under(&root) {
            for id in index.path_to(&sub) {
                state.open.insert(id);
            }
        }
    }
    let rows: usize = state.loaded.values().map(|l| l.rows.len()).sum();
    assert!(rows > 5_000, "{rows} rows read");
    let mut vdom = VirtualDom::new_with_props(
        ScreenHarness,
        ScreenProps {
            index,
            state,
            prompt: None,
            focus: PaneFocus::Cursor,
        },
    );
    vdom.rebuild_in_place();
    let handle = TEST_HANDLE.with(|h| h.borrow().expect("the table stored its handle"));
    vdom.in_scope(ScopeId::APP, || {
        let sig = handle.signal();
        let size = sig.read().page_size;
        assert!(size >= rows, "page size {size} holds {rows} rows");
    });
}
