#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Click-through tests of the review lanes (review UI spec sections 13 and 14).
//!
//! Each test starts a fresh `camerata seed-review` server on a free port, the liveview build in
//! front of it and a headless Chrome on the page, then clicks and types like a reviewer and reads
//! what the screen and the server's own files say. Each ends by asserting the shell counts.
//!
//! Run them with `scripts/clickthrough.sh`. They need Google Chrome (a missing Chrome fails, never
//! skips) and the `liveview-review` feature.
//!
//! The whole-app tests (`full_app.rs`, #757) open the whole app from the Projects home instead of
//! the review lanes, against the server in this process, and can start an inspection that calls no
//! model. A story's own seed and screen live in its own file (`story_extension.rs` is the worked
//! example); see `docs/UI_TESTING.md`.

#[path = "clickthrough/support.rs"]
mod support;

#[path = "clickthrough/place_ruling.rs"]
mod place_ruling;

#[path = "clickthrough/waits.rs"]
mod waits;

#[path = "clickthrough/seed_copies.rs"]
mod seed_copies;

#[path = "clickthrough/shared_chrome.rs"]
mod shared_chrome;

#[path = "clickthrough/cleanup.rs"]
mod cleanup;

#[path = "clickthrough/held_tree.rs"]
mod held_tree;

/// Words that sound like a certificate: a warning before the export, and a window to change them.
#[path = "clickthrough/export_words.rs"]
mod export_words;
/// #1133: an undecided high blocks the export until it is decided.
#[path = "clickthrough/major_held.rs"]
mod major_held;

/// #559: a client export holds a decided row whose quoted code is not in the inspected commit.
#[path = "clickthrough/recheck_hold.rs"]
mod recheck_hold;

/// #785: delivery controls refuse on a client engagement.
#[path = "clickthrough/client_delivery.rs"]
mod client_delivery;

/// #913: PR-resolve, update-branch and investigation runs refuse on a client engagement.
#[path = "clickthrough/client_run_hold.rs"]
mod client_run_hold;

/// The whole-app server: the router in this process, with the recorded judgments in scope.
#[path = "clickthrough/app_server.rs"]
mod app_server;

/// The command line's zero-token rehearsal kit (#568), shared, not copied: its recorded judgments
/// answer every model pass of an inspection a whole-app test starts.
#[path = "../../cli/tests/rehearsal/mod.rs"]
mod rehearsal;

#[path = "clickthrough/full_app.rs"]
mod full_app;

#[path = "clickthrough/story_extension.rs"]
mod story_extension;

/// #1186: add a repository by its GitHub address; the app clones it with the token saved in
/// Settings, and each way it can fail says so and leaves nothing behind.
#[path = "clickthrough/add_by_url.rs"]
mod add_by_url;

/// #788: a folder inside a repository is refused; a saved folder never changes silently.
#[path = "clickthrough/subfolder_refuse.rs"]
mod subfolder_refuse;

/// #834: a local folder saved before #788 that is not its repository's root needs attention.
#[path = "clickthrough/saved_subfolder.rs"]
mod saved_subfolder;

/// #673: Settings, This project, Limits: change a limit, save, reload, see it kept.
#[path = "clickthrough/limits_settings.rs"]
mod limits_settings;

/// #1609: a dependency upgrade in Review names its versions, its advisories and a major version.
#[path = "clickthrough/dependency_upgrade.rs"]
mod dependency_upgrade;

/// A project with an inspection says so on its card, with its number of repositories.
#[path = "clickthrough/project_card.rs"]
mod project_card;

/// The Inspection screen's rules before a run, the Rules screen and a rule's details.
#[path = "clickthrough/rule_screens.rs"]
mod rule_screens;

/// No text stays under the two floating buttons at the end of a page; the search hint fits.
#[path = "clickthrough/floating_buttons.rs"]
mod floating_buttons;

/// A part of the AI review that failed is no part of the coverage and is named.
#[path = "clickthrough/failed_part.rs"]
mod failed_part;

/// A rule listed on more than one tab is explained in plain words.
#[path = "clickthrough/rule_on_two_tabs.rs"]
mod rule_on_two_tabs;

/// #487: the app names the deep tier "Deep security review", as the client package does.
#[path = "clickthrough/deep_tier_label.rs"]
mod deep_tier_label;
/// #790: an earlier inspection opened by its id is read only; Open latest shows the latest.
#[path = "clickthrough/earlier_inspection.rs"]
mod earlier_inspection;
// #1189: the saved inspections of a project, opened after the app was quit and opened again.
#[path = "clickthrough/inspection_history.rs"]
mod inspection_history;

/// #1005: a saved inspection with no key-value record, checked from the export refusal.
#[path = "clickthrough/key_value_check.rs"]
mod key_value_check;

#[path = "clickthrough/not_read_groups.rs"]
mod not_read_groups;
/// #800: the Queue's group headers, the Rule options view and the G / Esc keys.
#[path = "clickthrough/queue_headers.rs"]
mod queue_headers;

/// #1137: the review surface's duplicate jump, kept column widths and header fit.
#[path = "clickthrough/review_one_table.rs"]
mod review_one_table;

// #1714: a rule's own text as the headline leaves the table readable on a laptop.
#[path = "clickthrough/headline_room.rs"]
mod headline_room;
// #1588: the old Queue's controls in the one table.
#[path = "clickthrough/review_queue_parity.rs"]
mod review_queue_parity;

/// A press just after the next row or card has come up by itself decides nothing.
#[path = "clickthrough/decide_now.rs"]
mod decide_now;
/// #1624, #1592: the Inspection page's one table and its row of buttons.
#[path = "clickthrough/one_table.rs"]
mod one_table;
/// #1624: what the headers of the old Queue did, on the one table.
#[path = "clickthrough/one_table_groups.rs"]
mod one_table_groups;

/// The page and the keys stay where they are, and the doors lead where they say.
#[path = "clickthrough/page_stays.rs"]
mod page_stays;
/// What is marked is what the keys decide, and a button's number is the rows that come up.
#[path = "clickthrough/table_in_hand.rs"]
mod table_in_hand;
/// Another filter starts at the first row, and a decision leaves the list where it was.
#[path = "clickthrough/table_scroll.rs"]
mod table_scroll;

/// #877: an export and import carries every travelling Run limit and no budget.
#[path = "clickthrough/project_import_limits.rs"]
mod project_import_limits;

/// #1010: the changed-limits toast after an overwrite stays until dismissed.
#[path = "clickthrough/import_overwrite_toast.rs"]
mod import_overwrite_toast;

/// #1558: the chat panel's context list stays bounded; a new chat uses the router.
#[path = "clickthrough/chat_panel.rs"]
mod chat_panel;

/// Fast typing while the app redraws a field late keeps every letter.
#[path = "clickthrough/fast_typing.rs"]
mod fast_typing;
/// #1509: every place of the Inspection page opens through `Stack::open_inspection`.
#[path = "clickthrough/inspection_nav.rs"]
mod inspection_nav;

#[path = "clickthrough/inspection_places.rs"]
mod inspection_places;
/// #791: Rescan changes with Also read files that import a changed file ticked.
#[path = "clickthrough/read_importers.rs"]
mod read_importers;
/// #787: the agent finder's Rule index row in Inspection settings.
#[path = "clickthrough/rule_index.rs"]
mod rule_index;
/// #794: the Scheduler entry row of Schedule health: install, show and remove on the owner's clicks.
#[path = "clickthrough/scheduler_entry.rs"]
mod scheduler_entry;

// #703: the review strip's headline counts Tasks.
#[path = "clickthrough/task_headline.rs"]
mod task_headline;

/// #1789: each of the nine areas from the filter above the table to the exported package.
#[path = "clickthrough/nine_areas.rs"]
mod nine_areas;

/// Long texts from data: closed, open, by keyboard, and the rules they name.
#[path = "clickthrough/long_texts.rs"]
mod long_texts;

/// What a row says of itself: who found it, its code, its headline and its review flags.
#[path = "clickthrough/result_texts.rs"]
mod result_texts;

#[path = "clickthrough/package_same_as_table.rs"]
mod package_same_as_table;

/// #894: the scan results panel names the repository on each coverage note.
#[path = "clickthrough/coverage_note_repos.rs"]
mod coverage_note_repos;

/// #866 and #891: the Inspection estimate prices each stage at its effort, group review included.
#[path = "clickthrough/estimate_effort.rs"]
mod estimate_effort;

/// The pre-flight, the Inspection estimate, the saved offer and the resume plan show one number.
#[path = "clickthrough/estimate_agreement.rs"]
mod estimate_agreement;

/// #798 and #799: a fresh decision names the stale one it replaces; nothing that arrives or
/// leaves after a round trip moves a control under the pointer.
#[path = "clickthrough/anchor.rs"]
mod anchor;

#[path = "clickthrough/anthropic_key.rs"]
mod anthropic_key;

/// #1591: Start is held and released as before from its own panel; ticks come back per repository.
#[path = "clickthrough/start_panel.rs"]
mod start_panel;

/// The spend limit field: a limit that was deleted stays deleted, and a changed one asks for the
/// pre-flight again without closing it.
#[path = "clickthrough/spend_limit.rs"]
mod spend_limit;

#[path = "clickthrough/framework_items.rs"]
mod framework_items;
/// #488: framework references on each finding, read from the package the Export button saves.
#[path = "clickthrough/framework_refs.rs"]
mod framework_refs;

/// #762: the finding detail's Framework references block, per finding, as the export prints it.
#[path = "clickthrough/framework_refs_detail.rs"]
mod framework_refs_detail;

/// #1007: the Queue table's undo bar says a decision replaced an earlier one.
#[path = "clickthrough/queue_replaced.rs"]
mod queue_replaced;

/// #1187: a failed Propose rules says why and offers Retry; the rules chosen before it are kept.
#[path = "clickthrough/propose_retry.rs"]
mod propose_retry;

/// #1193: the Inspection ready click-throughs, steps A2 to A9 (epic #1190).
#[path = "clickthrough/inspection_ready.rs"]
mod inspection_ready;

/// #1550: the key hint under Escalations and Engine Check keeps one height, armed or off.
#[path = "clickthrough/key_hint_height.rs"]
mod key_hint_height;

/// The Queue and Review over one decision store: a visit to Review, a server that goes away, a
/// restart with a decision waiting.
#[path = "clickthrough/queue_store.rs"]
mod queue_store;

/// #1713, #1805: a decision made in another window stays and is named, and one the server does not
/// take waits on the screen.
#[path = "clickthrough/edited_text.rs"]
mod edited_text;
#[path = "clickthrough/no_decision_lost.rs"]
mod no_decision_lost;

/// Story B4 of the navigation plan: the table and half a reason after another screen.
#[path = "clickthrough/review_state_kept.rs"]
mod review_state_kept;

/// #559 with #1730: a client export is refused while a decision waits to be stored.
#[path = "clickthrough/recheck_unsent.rs"]
mod recheck_unsent;

/// #1137, round 2: bounded reading, keys after a decision, the jump into a closed group, Enter on
/// a toolbar button, and the Tree at 10,000 more sites.
#[path = "clickthrough/review_round2.rs"]
mod review_round2;

/// Decision keys pressed one after another under each tab, in both orders: each decides the row
/// that shows the cursor and no other.
#[path = "clickthrough/decision_keys.rs"]
mod decision_keys;

/// #1544: the internal review timer runs in the Tree lane: a row and a group decided there are
/// read back from the saved draft with their decision time, Undo takes them out, the Queue feeds
/// the same log, and idle minutes are not counted.
#[path = "clickthrough/tree_review_timer.rs"]
mod tree_review_timer;

/// Markdown a person or a model wrote shows as text and links, and builds nothing else.
#[path = "clickthrough/markdown_text.rs"]
mod markdown_text;
/// #927: Start again on this build takes a new spend limit.
#[path = "clickthrough/restart_limit.rs"]
mod restart_limit;

use support::{Seed, Stack};

use std::collections::BTreeSet;

use serde_json::Value;
use support::{fixture_dir, Strip};

/// A node id as the DOM names it: the hex of its bytes (`camerata_ui_core::tree::dom_token`).
fn token(id: &str) -> String {
    id.bytes().map(|b| format!("{b:02x}")).collect()
}

/// The seeded fixture, read from its own files, so what a test expects is worked out from the
/// data and not from a number someone typed once.
struct Model {
    run: Value,
    overlays: Value,
    clean: Value,
}

impl Model {
    fn load() -> Self {
        let read = |f: &str| -> Value {
            let text = std::fs::read_to_string(fixture_dir().join(f)).expect("fixture file");
            serde_json::from_str(&text).expect("fixture json")
        };
        Self {
            run: read("run.json"),
            overlays: read("overlays.json"),
            clean: read("clean.json"),
        }
    }

    fn sites(&self) -> Vec<&Value> {
        let kept = self.run["sites"].as_array().expect("sites");
        let thrown = self.run["thrown_out"].as_array().expect("thrown_out");
        kept.iter().chain(thrown).collect()
    }

    fn site(&self, id: &str) -> &Value {
        self.sites()
            .into_iter()
            .find(|s| s["id"] == id)
            .unwrap_or_else(|| panic!("no fixture site {id}"))
    }

    /// The rows the release gate refuses in the base variant.
    fn held(&self) -> BTreeSet<String> {
        self.overlays["expected_held"]["base"]
            .as_array()
            .expect("held list")
            .iter()
            .map(|h| h["site"].as_str().expect("a site").to_string())
            .collect()
    }

    /// The held rows of the base variant whose only hold is a decision of their own (a major
    /// or unsure row with no decision): a Fix or rule group decision covers them (#611, #1133).
    fn held_for_own_decision(&self) -> BTreeSet<String> {
        self.overlays["expected_held"]["base"]
            .as_array()
            .expect("held list")
            .iter()
            .filter(|h| {
                matches!(
                    h["reason"].as_str(),
                    Some(
                        "critical_without_decision"
                            | "high_without_decision"
                            | "unsure_without_decision"
                    )
                )
            })
            .map(|h| h["site"].as_str().expect("a site").to_string())
            .collect()
    }

    /// The site decisions the base overlays make, as (site, state).
    fn decisions(&self) -> Vec<(String, String)> {
        self.overlays["decisions"]
            .as_array()
            .expect("decisions")
            .iter()
            .filter_map(|d| {
                Some((
                    d["site"].as_str()?.to_string(),
                    d["state"].as_str()?.to_string(),
                ))
            })
            .collect()
    }

    /// What each site's decision says before the test touches it: the state of its site
    /// decision in the base overlays, `merged` for a reviewer's merge, nothing for no decision.
    fn prior_states(&self) -> std::collections::BTreeMap<String, String> {
        let mut out: std::collections::BTreeMap<String, String> = self
            .decisions()
            .into_iter()
            .filter(|(_, state)| state != "engine_restored")
            .collect();
        for m in self.overlays["merges"].as_array().expect("merges") {
            out.insert(
                m["site"].as_str().expect("a site").to_string(),
                "merged".to_string(),
            );
        }
        for e in self.overlays["engine_check"]
            .as_array()
            .expect("engine_check")
        {
            if let Some(c) = e["correct_with"].as_object() {
                out.insert(
                    e["site"].as_str().expect("a site").to_string(),
                    c["state"].as_str().expect("a state").to_string(),
                );
            }
        }
        out
    }

    /// The sites the group reviewer or the evidence check marks as outliers.
    fn outliers(&self) -> BTreeSet<String> {
        self.run["stage2"]["outliers"]
            .as_array()
            .expect("outliers")
            .iter()
            .map(|o| o["site"].as_str().expect("a site").to_string())
            .chain(
                self.sites()
                    .into_iter()
                    .filter(|s| s["evidence_unverified"].is_string())
                    .map(|s| s["id"].as_str().expect("an id").to_string()),
            )
            .collect()
    }

    /// A decision state as the server writes it: a word, or `{"merged_into": key}`.
    fn state_name(state: &Value) -> String {
        match state {
            Value::String(s) => s.clone(),
            Value::Object(o) if o.contains_key("merged_into") => "merged".to_string(),
            _ => String::new(),
        }
    }

    /// The counts the clean variant opens with: the base counts, with every site the clean
    /// overlay decides, merges or corrects moved out of Undecided and into its new bucket.
    fn clean_strip(&self) -> Strip {
        let mut strip = BASE;
        let prior = self.prior_states();
        let mut moved: Vec<(String, String)> = Vec::new();
        for d in self.clean["decisions"].as_array().expect("decisions") {
            let state = d["state"].as_str().expect("a state");
            moved.push((
                d["site"].as_str().expect("a site").to_string(),
                state.to_string(),
            ));
        }
        for m in self.clean["merges"].as_array().expect("merges") {
            moved.push((
                m["site"].as_str().expect("a site").to_string(),
                "merged".to_string(),
            ));
        }
        for v in self.clean["engine_check"].as_array().expect("engine_check") {
            if let Some(c) = v["correct_with"].as_object() {
                moved.push((
                    v["site"].as_str().expect("a site").to_string(),
                    c["state"].as_str().expect("a state").to_string(),
                ));
            }
        }
        for (site, to) in moved {
            // The base counts the held sites as undecided; the restored thrown-out site is not
            // among the 31 and keeps its own bucket.
            strip.shift(prior.get(&site).map(String::as_str), &to);
        }
        strip.held = 0;
        strip
    }

    /// The sites of the rule's one sub-group: its kept sites and the sites the engine threw out
    /// that the reviewer put back.
    fn subgroup_of_rule(&self, rule: &str) -> Vec<String> {
        let restored: BTreeSet<String> = self
            .decisions()
            .into_iter()
            .filter(|(_, state)| state == "engine_restored")
            .map(|(site, _)| site)
            .collect();
        self.sites()
            .into_iter()
            .filter(|s| s["rule_id"] == rule)
            .map(|s| s["id"].as_str().expect("an id").to_string())
            .filter(|id| {
                let thrown = self.site(id)["reason"].is_string();
                !thrown || restored.contains(id)
            })
            .collect()
    }
}

#[test]
fn liveview_serves_only_the_review_lanes() {
    let stack = Stack::open(Seed::Base);
    // The review's one table, and nothing of the cockpit around it. The lanes are filters of it
    // (#1592), so there is no row of tabs over it.
    stack.wait_reads(
        "the one table",
        "document.querySelectorAll('table').length",
        1,
    );
    stack.wait_reads("no lane tabs", "T.count('.triage-tab')", 0);
    stack.wait_reads("the review shell", "T.count('.review-shell')", 1);
    for foreign in [
        support::SCREEN_BAR,
        support::SCREEN_BUTTON,
        ".chat-bubble",
        ".terminal-bubble",
        ".onboard-panel",
    ] {
        assert_eq!(
            stack.js(&format!("T.count({})", support::js_str(foreign))),
            0,
            "{foreign} is a cockpit screen, and this build serves only the review lanes"
        );
    }
    let page = stack.page_text();
    for screen in ["Routines", "Workspace", "Governed Development", "Rules"] {
        assert!(
            !page.contains(screen),
            "the page names the {screen} screen of the cockpit:\n{page}"
        );
    }
    // The routes: the page and its live connection, the platform's two and nothing else.
    assert_eq!(support::get_status(&stack.page).0, 200);
    for other in ["/api/projects", "/cockpit", "/chat", "/assets/app.js"] {
        assert_eq!(
            support::get_status(&format!("{}{other}", stack.page)).0,
            404,
            "{other} must not be served"
        );
    }
    stack.assert_shell_counts(&Strip {
        unresolved: 16,
        total: 32,
        confirmed: 11,
        ignored: 1,
        false_positive: 2,
        tech_debt: 1,
        merged: 1,
        held: 11,
    });
    stack.assert_no_model_calls();
}

/// The chevron of a tree node: the table's own (chorale's group toggle), on the node's header row.
fn node_chevron(node: &str) -> String {
    format!(
        "tr:has(.tree-node[data-node=\"{}\"]) .chorale-group-toggle",
        token(node)
    )
}

/// Open `node` with a click on its chevron, unless an earlier step already opened it: a second
/// click would close it. Two rules can stand in one area, so an area is often open already.
fn open_node(stack: &Stack, node: &str) {
    let sel = node_chevron(node);
    stack.wait_for(
        &format!("{node} in the table"),
        &format!("T.count({}) === 1", support::js_str(&sel)),
    );
    let open = format!("{sel}[aria-expanded=\"true\"]");
    if !stack.js_bool(&format!("T.count({}) === 1", support::js_str(&open))) {
        stack.click(&sel, "");
    }
}

/// Open the tree down to the sub-group of `rule` under `category`, with a real click on each
/// chevron, and wait for its sites.
fn open_subgroup(stack: &Stack, category: &str, rule: &str, subgroup: &str, sites: usize) {
    for node in [category, rule, subgroup] {
        open_node(stack, node);
    }
    stack.wait_for(
        "the sub-group's sites",
        &format!("T.count('.site-row') >= {sites}"),
    );
}

#[test]
fn tree_descend_and_batch_confirm_with_two_outliers_ticked() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    let rule = "SEC-NO-RAW-SQL-CONCAT-1";
    let subgroup = format!("sub:{rule}/0");

    // What the batch covers, worked out from the fixture: the sub-group's sites, less the held
    // rows (excluded, except a major row held only for a decision of its own, which the group
    // decision covers: #611, #1133), the row a merge took out of play (a batch never overwrites
    // a merge) and every row the reviewer already decided on the row itself, whatever its state
    // (#611: a group decision never changes such a row; it says how many kept their own
    // decision). The two outliers are ticked; one of them is held, so it stays out and the other
    // goes in.
    let members = model.subgroup_of_rule(rule);
    let own_decision = model.held_for_own_decision();
    let held: BTreeSet<String> = model.held().difference(&own_decision).cloned().collect();
    let majors_covered = members.iter().filter(|m| own_decision.contains(*m)).count();
    let prior = model.prior_states();
    let outliers: BTreeSet<String> = model
        .outliers()
        .into_iter()
        .filter(|o| members.contains(o))
        .collect();
    assert_eq!(
        outliers.len(),
        2,
        "the fixture has two outliers in the sub-group: {outliers:?}"
    );
    let covered: Vec<&String> = members
        .iter()
        .filter(|m| !held.contains(*m) && !prior.contains_key(*m))
        .collect();
    let held_here = members.iter().filter(|m| held.contains(*m)).count();
    let merged_here = members
        .iter()
        .filter(|m| !held.contains(*m) && prior.get(*m).map(String::as_str) == Some("merged"))
        .count();
    let kept_own = members
        .iter()
        .filter(|m| {
            !held.contains(*m)
                && prior
                    .get(*m)
                    .is_some_and(|state| state.as_str() != "merged")
        })
        .count();
    assert_eq!(
        (
            members.len(),
            held_here,
            merged_here,
            kept_own,
            majors_covered,
            covered.len()
        ),
        (13, 5, 1, 4, 2, 3),
        "the fixture's arithmetic: two confirmed, one false positive and one tech debt row were \
         decided on the row itself and keep their own decision; of the three rows the group \
         decision writes, two are highs nobody decided, held until a decision covers them"
    );

    open_subgroup(
        &stack,
        "cat:security",
        &format!("rule:{rule}"),
        &subgroup,
        members.len(),
    );
    stack.wait_reads(
        "a tick on each outlier row",
        "T.count('.site-row .col-tick input')",
        2,
    );

    // Tick both outliers, then put the cursor on the sub-group and ask to confirm all of it.
    for _ in 0..2 {
        stack.click(".site-row .col-tick input:not(:checked)", "");
    }
    stack.wait_for(
        "both ticks to stick",
        "T.count('.site-row .col-tick input:checked') === 2",
    );
    let before = stack.store("decisions")["decisions"]
        .as_array()
        .expect("decisions")
        .len();
    let strip_before = stack.strip();
    stack.click(
        &format!(".tree-node[data-node=\"{}\"] .tree-label", token(&subgroup)),
        "",
    );
    stack.click(".tree-right .pane-dispose", "Confirm all");
    stack.wait_for("the plan", "T.has('.batch-sentence', 'This writes')");
    let sentence = stack.text(".batch-sentence");
    // The prompt says what the server will write, and names what stays out by count.
    assert!(
        sentence.starts_with(&format!("This writes {} site records.", covered.len())),
        "{sentence}"
    );
    assert!(
        sentence.contains("1 ticked outlier is included."),
        "{sentence}"
    );
    assert!(
        sentence.contains(&format!("{held_here} held rows are excluded.")),
        "{sentence}"
    );
    assert!(
        sentence.contains(&format!("{merged_here} merged row is excluded.")),
        "{sentence}"
    );
    assert!(
        sentence.contains(&format!("{kept_own} rows kept their own decision.")),
        "{sentence}"
    );
    assert!(
        sentence.contains(&format!(
            "{majors_covered} major or unsure rows are covered by this decision."
        )),
        "{sentence}"
    );

    // The reason, and commit.
    let reason = "every query here concatenates a request value into the SQL text";
    stack.type_into(".queue-reason-input", "", reason);
    stack.click(".queue-prompt-commit", "");
    stack.wait_for("the undo bar", "T.has('.tree-undo-dock', 'Undo')");

    // The decisions file: the node record (Confirmed, with the reason, covering exactly the sites
    // worked out above) and one site record for each of them, derived from it.
    let decisions = stack.store("decisions");
    let all = decisions["decisions"].as_array().expect("decisions");
    assert_eq!(
        all.len(),
        before + 1 + covered.len(),
        "a node record and a site record each"
    );
    let node_rec = &all[before];
    assert_eq!(node_rec["state"], "confirmed", "{node_rec}");
    assert_eq!(node_rec["reason"], reason, "{node_rec}");
    assert_eq!(node_rec["scope"]["node"], subgroup.as_str(), "{node_rec}");
    // The plan's count is the number of site records the server wrote.
    let written = all[before + 1..].len();
    assert_eq!(
        sentence
            .split_whitespace()
            .nth(2)
            .and_then(|n| n.parse::<usize>().ok()),
        Some(written),
        "the plan said {sentence:?}, the server wrote {written} site records"
    );
    assert_eq!(
        node_rec["applies_to"].as_array().expect("applies_to").len(),
        covered.len(),
        "{node_rec}"
    );
    for rec in &all[before + 1..] {
        assert_eq!(rec["state"], "confirmed", "{rec}");
        assert_eq!(rec["scope"], "site", "{rec}");
        assert_eq!(rec["inherited_from"], node_rec["id"], "{rec}");
    }

    // ... and the server's own sites read says each of those sites is now Confirmed and no
    // other site changed state.
    let page = support::get_json(&format!(
        "{}/review/sites?node={}&limit=50",
        stack.api, subgroup
    ));
    let rows = page["rows"].as_array().expect("rows");
    assert_eq!(rows.len(), members.len());
    for site in &members {
        let spec = model.site(site);
        let row = rows
            .iter()
            .find(|r| r["path"] == spec["path"] && r["line"] == spec["line"])
            .unwrap_or_else(|| panic!("{site} is on the page"));
        let state_now = Model::state_name(&row["decision"]["state"]);
        let expected = if covered.contains(&site) {
            "confirmed".to_string()
        } else {
            prior.get(site).cloned().unwrap_or_default()
        };
        assert_eq!(state_now, expected, "{site} ({})", row["headline"]);
    }

    // The shell counts: each covered site left the bucket it was in and became Confirmed.
    // A covered high was held only for want of a decision, so it leaves the held count too.
    let mut after = strip_before;
    for site in &covered {
        after.shift_to_confirmed(prior.get(*site).map(String::as_str));
    }
    after.held -= majors_covered;
    assert_eq!(
        after.confirmed,
        strip_before.confirmed + covered.len(),
        "every covered site joined Confirmed (none was there already)"
    );
    stack.assert_shell_counts(&after);
    stack.assert_no_model_calls();
}

/// The counts the base seed opens with.
const BASE: Strip = Strip {
    unresolved: 16,
    total: 32,
    confirmed: 11,
    ignored: 1,
    false_positive: 2,
    tech_debt: 1,
    merged: 1,
    held: 11,
};

/// The rows of the table that the escalation line put above or below it, by the filter for each.
const BELOW_CHIP: &str = "[data-chip='below-the-line']";

/// Press the filter `chip` of the table and wait for it to be on (or off).
fn press_chip(stack: &Stack, chip: &str, on: bool) {
    stack.click(chip, "");
    stack.wait_text(&format!("{chip}[aria-pressed='{on}']"), "");
}

/// Show the table without groups, so a filter's rows are on the screen as soon as it is pressed.
fn show_flat(stack: &Stack) {
    review_queue_parity::pick_order(stack, "flat");
    review_queue_parity::wait_flat(stack);
}

#[test]
fn lowering_the_line_sends_nothing_but_the_queue_reload() {
    let stack = Stack::open(Seed::Base);
    show_flat(&stack);
    let files = stack.data_fingerprint();

    // The Escalated filter reads the queue, once. That is the reload.
    let opened = stack.mark();
    press_chip(&stack, support::ESCALATED_CHIP, true);
    stack.wait_text(
        ".review-queue-budget",
        "Budget 2 of 10,000 lines at 0.0 per 1,000 (floor 2)",
    );
    let reads = stack.requests_since(opened);
    assert!(
        reads
            .iter()
            .any(|r| r.method == "GET" && r.path().ends_with("/review/queue")),
        "the filter reads the queue: {reads:?}"
    );
    assert!(
        reads
            .iter()
            .all(|r| r.method == "GET" && r.path().ends_with("/review/queue")),
        "the filter reads the queue and nothing else: {reads:?}"
    );
    assert_eq!(
        stack.js("T.count('.mark-cand')"),
        0,
        "the candidates are hidden"
    );

    // Lowering the line is a look: two candidates appear, and no request leaves.
    let before_look = stack.mark();
    press_chip(&stack, BELOW_CHIP, true);
    press_chip(&stack, support::ESCALATED_CHIP, false);
    stack.wait_for("the candidates", "T.count('.site-row') === 2");
    // A quiet stretch of the page's own frames (about 600 ms of them at 60 a second), in which a
    // request the look should not send would have gone out.
    stack.wait_frames(36);
    assert_eq!(
        stack.requests_since(before_look),
        vec![],
        "showing the candidates below the line must send nothing"
    );
    // The budget sentence did not move: this was not a change of rate.
    assert_eq!(
        stack.text(".review-queue-budget"),
        "Budget 2 of 10,000 lines at 0.0 per 1,000 (floor 2)"
    );
    press_chip(&stack, BELOW_CHIP, false);
    stack.wait_for("every row again", "T.count('.site-row') > 2");
    stack.wait_frames(18);
    assert!(
        stack.requests_since(before_look).is_empty(),
        "hiding them sends nothing either"
    );

    // Nothing was written: every file the server holds is as the seed left it, and the shell
    // counts are the seed's.
    assert_eq!(
        stack.data_fingerprint(),
        files,
        "the server's files are untouched"
    );
    stack.assert_shell_counts(&BASE);
    stack.assert_no_model_calls();
}

#[test]
fn a_secret_escalated_from_a_test_fixture_is_not_flagged_as_a_possible_false_positive() {
    // The seed's queue holds sec-05: a hardcoded secret in tests/fixtures/keys.rs, escalated as a
    // rule misfit. A real secret committed in a test is still a secret, so the engine does not
    // flag it for test scope, and nothing else in the queue gives it a reason to doubt a row.
    let stack = Stack::open(Seed::Base);
    show_flat(&stack);
    // The budget is 2, so sec-05 is a candidate below the line: show those (a look only).
    press_chip(&stack, BELOW_CHIP, true);
    stack.wait_for("the candidates", "T.count('.site-row') === 2");
    stack.click(".site-row .col-loc", "keys.rs");
    stack.wait_text(".site-detail .site-detail-where", "keys.rs");
    assert_eq!(
        stack.js("T.count('.site-row .mark-fp') + T.all('.site-row .mark-fold').filter(e => /false positive/i.test(e.title)).length"),
        0,
        "no candidate carries the Possible false positive chip, folded or not"
    );
    assert_eq!(stack.js("T.count('.site-detail .mark-fp')"), 0);
    // Nor does a row above the line.
    press_chip(&stack, BELOW_CHIP, false);
    press_chip(&stack, support::ESCALATED_CHIP, true);
    press_chip(&stack, "[data-chip='false-positive']", true);
    stack.wait_for("no escalated row is one", "T.count('.site-row') === 0");
    stack.assert_shell_counts(&BASE);
    stack.assert_no_model_calls();
}

/// Go to the Engine Check card that shows `place` (a `path:line`), with real clicks on Next.
fn go_to_card(stack: &Stack, place: &str) {
    stack.engine_check(true);
    stack.wait_for("the first card", "T.count('.engine-card') === 1");
    for _ in 0..40 {
        if stack.text(".engine-card .site-pane-code").trim() == place {
            return;
        }
        let at = stack.text(".engine-card-pos");
        stack.click(".engine-card-keys button", "Next");
        stack.wait_for(
            "the next card",
            &format!("T.text('.engine-card-pos') !== {}", support::js_str(&at)),
        );
    }
    panic!("no Engine Check card shows {place}:\n{}", stack.page_text());
}

#[test]
fn engine_check_no_wrong_severity_change_it_and_the_row_is_no_longer_held() {
    let stack = Stack::open(Seed::Base);
    let model = Model::load();
    // The row the base seed holds because its No has no correction: sql-11.
    let site = model.site("sql-11");
    let place = format!("{}:{}", site["path"].as_str().unwrap(), site["line"]);
    let key = stack
        .gate_held()
        .into_iter()
        .find(|h| h["reason"] == "engine_check_no_without_correction")
        .map(|h| h["key"].as_str().unwrap().to_string())
        .expect("the gate holds the row for its uncorrected No");

    go_to_card(&stack, &place);
    stack.wait_text(
        ".engine-state-text",
        "held from export until corrected (wrong severity)",
    );
    assert_eq!(stack.strip().held, 11);

    // Correct it: it was wrong about the severity, and the right one is critical.
    stack.click(".engine-card button", "Correct it");
    stack.wait_for("the correction form", "T.count('.engine-correction') === 1");
    assert!(
        stack
            .text(".engine-correction .rule-modal-label")
            .to_lowercase()
            .starts_with("no: wrong severity."),
        "{}",
        stack.text(".engine-correction")
    );
    assert_eq!(
        stack.js_string("T.find('.engine-correction select').value"),
        "high",
        "the form starts on the row's own severity"
    );
    stack.js("(() => { const s = T.find('.engine-correction select'); s.value = 'critical'; s.dispatchEvent(new Event('change', { bubbles: true })); return s.value; })()");
    let reason = "the key lets anyone read every customer record, which is critical";
    stack.type_into(".engine-correction .queue-reason-input", "", reason);
    stack.click(".engine-correction .queue-prompt-commit", "");

    // The card says corrected.
    // "No, corrected": the held states say "until corrected" too, so the bare word would match a card that is still held.
    stack.wait_text(".engine-state-text", "No, corrected");
    stack.wait_for("no correction form", "T.count('.engine-correction') === 0");
    assert!(stack
        .page_text()
        .contains("The corrected version is what ships."));
    // The correction answered the Engine Check's No: that hold is gone. It also raised the row to
    // critical, and a severity edit the reviewer made on the row is their decision (Zach,
    // 2026-11-20: "If I manually update the severity at all, that is my decision regardless."), so
    // the critical check is met too: the gate holds nothing on the row.
    assert!(
        !stack.gate_held().iter().any(|h| h["key"] == key.as_str()),
        "the severity correction releases the row from both holds: {:?}",
        stack.gate_held()
    );
    assert_eq!(
        stack.gate_held().len(),
        10,
        "the row left the gate's holds: one fewer than before"
    );

    // The correction is a real severity edit on that row, with the reason, and the verdict names it.
    let edits = stack.store("edits");
    let edit = edits["edits"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(edit["key"], key.as_str(), "{edit}");
    assert_eq!(edit["field"], "severity", "{edit}");
    assert_eq!(edit["new"], "critical", "{edit}");
    assert_eq!(edit["reason"], reason, "{edit}");
    let verdicts = stack.store("engine-check");
    // The store appends: the latest verdict on the row is the one that counts.
    let verdict = verdicts["verdicts"]
        .as_array()
        .unwrap()
        .iter()
        .rfind(|v| v["key"] == key.as_str())
        .unwrap_or_else(|| panic!("no verdict for the row in {verdicts}"))
        .clone();
    assert_eq!(verdict["right"], false, "{verdict}");
    assert_eq!(verdict["wrong"], "wrong_severity", "{verdict}");
    assert_eq!(verdict["correction"]["edit"], edit["id"], "{verdict}");

    // Review shows the row as decided by the edit: no held line, and the export panel counts it out.
    stack.engine_check(false);
    open_site(&stack, "cat:security", "SEC-NO-RAW-SQL-CONCAT-1", &place);
    stack.wait_for(
        "Review no longer to hold the row after its severity edit",
        &format!(
            "T.has('.site-detail .site-detail-where', {}) && \
             !T.text('.site-detail').includes('Held from export')",
            support::js_str(&place)
        ),
    );
    stack.wait_for(
        "the export panel to count the row out",
        "T.text('.export-blocked-head').includes('10 held rows')",
    );
    let gate_text = stack.js_string("T.text('.export-blocked-head')");
    assert!(gate_text.contains("10 held rows"), "{gate_text}");

    // A severity edit is not a decision record: the strip's decision counts do not move, only the
    // held count does.
    let mut after = BASE;
    after.held = 10;
    stack.assert_shell_counts(&after);
    stack.assert_no_model_calls();
}

/// Open the tree on a rule's one sub-group and put the cursor on the site at `place`
/// (`path:line`), so the detail pane shows it.
fn open_site(stack: &Stack, category: &str, rule: &str, place: &str) {
    let subgroup = format!("sub:{rule}/0");
    open_subgroup(stack, category, &format!("rule:{rule}"), &subgroup, 1);
    stack.click(".site-row .col-loc", place);
    stack.wait_for(
        "the detail pane",
        &format!(
            "T.has('.site-detail .site-detail-where', {})",
            support::js_str(place)
        ),
    );
}

/// Click Export (the gate must be clear), script the save dialog, and return the zip the app
/// saved through the platform.
fn export_zip(stack: &Stack) -> Vec<u8> {
    let export = start_export(stack);
    finish_export(stack, export)
}

/// An export that was pressed: where the save dialog writes, and how many platform calls came
/// before it.
struct Export {
    path: std::path::PathBuf,
    calls_before: usize,
}

/// Script the save dialog and press Export.
fn start_export(stack: &Stack) -> Export {
    let calls_before = stack.platform_calls().len();
    let path = stack.data.path().join(format!("export-{calls_before}.zip"));
    stack.script_platform(&serde_json::json!({ "saves": [path] }));
    stack.click(".export-clear .btn-run", "Export product");
    Export { path, calls_before }
}

/// Wait for the pressed export to be saved and return the zip. The platform's record of the
/// save is waited on, not the saved toast: the toast leaves after a few seconds.
fn finish_export(stack: &Stack, export: Export) -> Vec<u8> {
    let save = stack.wait_for_platform_call(
        "the save dialog to have been asked",
        export.calls_before,
        "save_file",
    );
    assert_eq!(save["outcome"], "Saved", "{save}");
    assert_eq!(save["path"], serde_json::json!(export.path), "{save}");
    // The button is back before the next step presses anything.
    stack.wait_for(
        "the Export button to be back",
        "T.has('.export-clear .btn-run', 'Export product')",
    );
    std::fs::read(&export.path)
        .unwrap_or_else(|e| panic!("the app saved nothing at {}: {e}", export.path.display()))
}

/// The names of the files in a zip.
fn zip_names<R: std::io::Read + std::io::Seek>(archive: &zip::ZipArchive<R>) -> Vec<String> {
    archive
        .file_names()
        .filter_map(Result::ok)
        .map(|n| n.to_string())
        .collect()
}

/// Every text part of an xlsx inside the export zip (shared strings and sheets), as one string.
fn workbook_text(zip_bytes: &[u8]) -> String {
    use std::io::Read;
    let mut outer = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).expect("a zip");
    let name = zip_names(&outer)
        .into_iter()
        .find(|n| n.ends_with(".xlsx"))
        .expect("the export holds a workbook");
    let mut book = Vec::new();
    outer
        .by_name(&name)
        .expect("the workbook")
        .read_to_end(&mut book)
        .expect("readable");
    let mut inner = zip::ZipArchive::new(std::io::Cursor::new(book)).expect("an xlsx is a zip");
    let mut text = String::new();
    for i in 0..inner.len() {
        let mut part = inner.by_index(i).expect("a part");
        if part.name().is_ok_and(|n| n.ends_with(".xml")) {
            let mut xml = String::new();
            let _ = part.read_to_string(&mut xml);
            text.push_str(&xml);
        }
    }
    text
}

/// The rows of the workbook sheet `sheet_name` in the export zip, each as its cells by column
/// (A is index 0): the sheet is found by its name in `xl/workbook.xml`, and a shared-string cell
/// is read through `xl/sharedStrings.xml`, so a test can say which column a value landed in.
fn workbook_sheet_rows(zip_bytes: &[u8], sheet_name: &str) -> Vec<Vec<String>> {
    use std::io::Read;
    let mut outer = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).expect("a zip");
    let name = zip_names(&outer)
        .into_iter()
        .find(|n| n.ends_with(".xlsx"))
        .expect("the export holds a workbook");
    let mut book = Vec::new();
    outer
        .by_name(&name)
        .expect("the workbook")
        .read_to_end(&mut book)
        .expect("readable");
    let mut inner = zip::ZipArchive::new(std::io::Cursor::new(book)).expect("an xlsx is a zip");
    let mut part = |name: &str| {
        let mut text = String::new();
        inner
            .by_name(name)
            .unwrap_or_else(|e| panic!("the workbook has no {name}: {e}"))
            .read_to_string(&mut text)
            .expect("xml text");
        text
    };
    let book_xml = part("xl/workbook.xml");
    let names: Vec<&str> = book_xml
        .split("<sheet name=\"")
        .skip(1)
        .map(|c| &c[..c.find('"').expect("a quoted sheet name")])
        .collect();
    let at = names
        .iter()
        .position(|n| *n == sheet_name)
        .unwrap_or_else(|| panic!("no {sheet_name} sheet in {names:?}"));
    let sheet = part(&format!("xl/worksheets/sheet{}.xml", at + 1));
    let unescape = |s: &str| {
        s.replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&amp;", "&")
    };
    let pool: Vec<String> = part("xl/sharedStrings.xml")
        .split("<si>")
        .skip(1)
        .filter_map(|si| {
            let start = si.find('>')? + 1;
            let end = si[start..].find("</t>")? + start;
            Some(unescape(&si[start..end]))
        })
        .collect();
    let mut rows = Vec::new();
    for row in sheet.split("<row ").skip(1) {
        let row = &row[..row.find("</row>").unwrap_or(row.len())];
        let mut cells: Vec<String> = Vec::new();
        for cell in row.split("<c ").skip(1) {
            let head = &cell[..cell.find('>').expect("a cell tag")];
            let column = head
                .split("r=\"")
                .nth(1)
                .expect("a cell reference")
                .chars()
                .take_while(char::is_ascii_alphabetic)
                .fold(0usize, |n, c| n * 26 + (c as usize - 'A' as usize + 1))
                - 1;
            let value = cell
                .split("<v>")
                .nth(1)
                .and_then(|v| v.split("</v>").next())
                .filter(|_| !head.ends_with('/'))
                .map(|v| {
                    if head.contains("t=\"s\"") {
                        pool[v.parse::<usize>().expect("a shared-string index")].clone()
                    } else {
                        v.to_string()
                    }
                })
                .unwrap_or_default();
            if cells.len() <= column {
                cells.resize(column + 1, String::new());
            }
            cells[column] = value;
        }
        rows.push(cells);
    }
    rows
}

/// The saved toast is gone after a few seconds and a burst of other toasts pushes it out
/// sooner, so a loaded machine can look for it too late. The export is waited on through the
/// save itself.
#[test]
fn an_export_is_seen_saved_after_its_toast_has_gone() {
    let stack = Stack::open(Seed::Clean);
    let export = start_export(&stack);
    stack.wait_toast("Product export saved.");
    stack.wait_for(
        "the saved toast to go",
        "!T.has('.toast-host', 'Product export saved.')",
    );
    let zip_bytes = finish_export(&stack, export);
    assert!(zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).is_ok());
}

#[test]
fn edit_a_headline_and_the_workbook_export_carries_it() {
    let model = Model::load();
    let stack = Stack::open(Seed::Clean);
    let clean = model.clean_strip();
    stack.assert_shell_counts(&clean);
    // The gate is clear: the Export button is there and no blocked panel.
    stack.wait_reads("the Export button", "T.count('.export-clear .btn-run')", 1);
    assert_eq!(stack.js("T.count('.export-blocked')"), 0);

    // Edit the headline of sql-05 in the tree.
    let site = model.site("sql-05");
    let place = format!("{}:{}", site["path"].as_str().unwrap(), site["line"]);
    let old = site["title"].as_str().unwrap().to_string();
    open_site(&stack, "cat:security", "SEC-NO-RAW-SQL-CONCAT-1", &place);
    let new = "Export builds a table name from a deployment setting, never from a request";
    stack.click_in(".site-detail-line", "Headline", ".site-detail-edit");
    stack.wait_for(
        "the headline form",
        "T.has('.site-detail-form .rule-modal-label', 'Edit the headline')",
    );
    stack.type_into(".site-detail-form .site-detail-input", "", new);
    let reason = "the table name comes from the deployment, not from the caller";
    stack.type_into(".site-detail-form .queue-reason-input", "", reason);
    stack.click(".site-detail-form .queue-prompt-commit", "");
    stack.wait_text(".site-detail", new);

    // The edit is on file, on that row, with the reason.
    let edits = stack.store("edits");
    let edit = edits["edits"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(edit["field"], "headline", "{edit}");
    assert_eq!(edit["old"], old.as_str(), "{edit}");
    assert_eq!(edit["new"], new, "{edit}");
    assert_eq!(edit["reason"], reason, "{edit}");

    // The export carries it: the workbook's text has the new headline, and the data.json too.
    let zip_bytes = export_zip(&stack);
    let sheets = workbook_text(&zip_bytes);
    assert!(
        sheets.contains(new),
        "the workbook does not carry the edited headline"
    );
    {
        use std::io::Read;
        let mut outer = zip::ZipArchive::new(std::io::Cursor::new(&zip_bytes)).unwrap();
        let names = zip_names(&outer);
        let name = names
            .iter()
            .find(|n| n.ends_with(".json") && !n.contains("manifest"))
            .unwrap_or_else(|| panic!("no json in the export: {names:?}"))
            .clone();
        let mut data = String::new();
        outer
            .by_name(&name)
            .unwrap()
            .read_to_string(&mut data)
            .unwrap();
        assert!(
            data.contains(new),
            "data.json does not carry the edited headline"
        );
    }
    // The save went through the platform's dialog, once, and wrote what the server sent.
    let calls = stack.platform_calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(calls[0]["call"], "save_file", "{calls:?}");
    assert_eq!(calls[0]["outcome"], "Saved", "{calls:?}");
    assert!(
        calls[0]["default_name"].as_str().unwrap().ends_with(".zip"),
        "{calls:?}"
    );
    assert_eq!(calls[0]["bytes"], zip_bytes.len(), "{calls:?}");

    stack.assert_shell_counts(&clean);
    stack.assert_no_model_calls();
}

/// The place (`path:line`) of a fixture site.
fn place_of(model: &Model, id: &str) -> String {
    let site = model.site(id);
    format!("{}:{}", site["path"].as_str().unwrap(), site["line"])
}

#[test]
fn merge_into_a_target_and_the_row_remains() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    let rule = "SEC-NO-RAW-SQL-CONCAT-1";
    let (source, target) = (place_of(&model, "sql-04"), place_of(&model, "sql-03"));
    open_site(&stack, "cat:security", rule, &source);
    let rows_before = 13;
    stack.wait_reads("the sub-group's rows", "T.count('.site-row')", rows_before);

    stack.click(".site-detail-merge", "");
    stack.wait_for("the merge form", "T.count('.site-detail-merge-form') === 1");
    // Search for the target, pick it, say why.
    stack.type_into(".site-detail-merge-form .site-detail-input", "", &target);
    stack.click(".site-detail-candidate", &target);
    stack.wait_for("the pick", "T.count('.site-detail-candidate.picked') === 1");
    let reason = "the same status value reaches both filters";
    stack.type_into(".site-detail-merge-form .queue-reason-input", "", reason);
    stack.click(".site-detail-merge-form .queue-prompt-commit", "");

    // The row is still in the tree, now reading Merged into its target.
    stack.wait_for(
        "the merge on the row",
        &format!(
            "T.has('.site-row', {}) && T.find('.site-row', {}).querySelector('.col-dec').textContent.includes('Merged into')",
            support::js_str(&source),
            support::js_str(&source)
        ),
    );
    assert_eq!(
        stack.js("T.count('.site-row')").as_u64().unwrap(),
        rows_before,
        "no row left the tree"
    );
    let page = support::get_json(&format!(
        "{}/review/sites?node=sub:{rule}/0&limit=50",
        stack.api
    ));
    let rows = page["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 13);
    let row_of = |id: &str| {
        let spec = model.site(id);
        rows.iter()
            .find(|r| r["path"] == spec["path"] && r["line"] == spec["line"])
            .unwrap_or_else(|| panic!("{id} is on the page"))
            .clone()
    };
    let (merged, into) = (row_of("sql-04"), row_of("sql-03"));
    assert_eq!(
        merged["decision"]["state"]["merged_into"], into["site_key"],
        "the record names the target: {merged}"
    );
    assert_eq!(merged["decision"]["reason"], reason);
    // The target is untouched.
    assert_eq!(into["decision"]["state"], "confirmed");

    // The decisions file holds the merge as a site decision on the source, with the reason.
    let decisions = stack.store("decisions");
    let rec = decisions["decisions"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(rec["key"], merged["site_key"], "{rec}");
    assert_eq!(rec["state"]["merged_into"], into["site_key"], "{rec}");
    assert_eq!(rec["reason"], reason, "{rec}");

    // sql-04 was undecided and is now merged. It is high, so it was held for a decision of its
    // own (#1133); the merge is that decision, so it is held no more.
    let mut expected = BASE;
    expected.shift(None, "merged");
    expected.held -= 1;
    stack.assert_shell_counts(&expected);
    stack.assert_no_model_calls();
}

#[test]
fn a_rerun_with_a_moved_line_shows_the_stale_chip_and_reapply_clears_it() {
    let model = Model::load();
    let stack = Stack::open(Seed::Moved);
    let rule = "SEC-NO-RAW-SQL-CONCAT-1";
    let stale_of = |stack: &Stack| {
        let shell = support::get_json(&format!("{}/review", stack.api));
        (
            shell["stale"]["stale_decisions"].as_u64().unwrap(),
            shell["stale"]["stale_edits"].as_u64().unwrap(),
            shell["stale"]["moved"].as_u64().unwrap(),
            shell["stale"]["new_since_decision"].as_u64().unwrap(),
        )
    };
    // The rerun moved two rows and left one decision and one edit behind on their old keys.
    assert_eq!(stale_of(&stack), (1, 1, 2, 1));
    // The first run's 32 rows and the new one.
    stack.wait_for(
        "the strip to count 33 rows",
        "/\\bof 33\\b/.test(T.text('.review-strip'))",
    );
    let opening = stack.strip();
    assert_eq!(opening.total, 33, "the first run's 32 rows and the new one");

    // The moved rows are in the tree with their chips.
    let (decided, edited) = (moved_place(&model, "sql-03"), moved_place(&model, "sql-04"));
    open_subgroup(
        &stack,
        "cat:security",
        &format!("rule:{rule}"),
        &format!("sub:{rule}/0"),
        1,
    );
    stack.wait_reads("the two stale chips", "T.count('.site-row .mark-stale')", 2);
    // The cell shows at most two chips and folds the rest into `+N`, whose tooltip lists them
    // (the noise rule), so read both. The decided row is high and its decision stayed on the old
    // key, so it is held for a decision of its own (#1133) and the held chip comes first.
    let row_chips = |place: &str| {
        stack.js_string(&format!(
            "(() => {{ const r = T.find('.site-row', {}); if (!r) return ''; const f = r.querySelector('.mark-fold'); return r.querySelector('.col-markers').textContent + ' ' + (f ? f.title : ''); }})()",
            support::js_str(place)
        ))
    };
    assert!(
        row_chips(&decided).contains("held"),
        "{}",
        row_chips(&decided)
    );
    assert!(
        row_chips(&decided).contains("stale: was Confirmed"),
        "{}",
        row_chips(&decided)
    );
    assert!(
        row_chips(&decided).contains("moved, was line 19"),
        "{}",
        row_chips(&decided)
    );
    assert!(
        row_chips(&edited).contains("stale edit"),
        "{}",
        row_chips(&edited)
    );
    assert!(
        row_chips(&edited).contains("moved, was line 58"),
        "{}",
        row_chips(&edited)
    );
    assert_eq!(stack.js("T.count('.site-row .mark-stale')"), 2);

    // Reapply the stale edit: it is posted again as a new edit on the row's new key, and the
    // chip goes.
    let before = stack.mark();
    stack.click(".site-row .col-loc", &edited);
    stack.wait_for("the stale edit", "T.count('.site-detail-stale') === 1");
    stack.click(".site-detail-stale .site-detail-line-action", "Reapply");
    stack.wait_for(
        "the stale edit to clear",
        "T.count('.site-detail-stale') === 0",
    );
    // One write. The code around the row is read with a POST too (its body names the row), if the
    // cursor rests there long enough before the press: it writes nothing.
    let posts: Vec<_> = stack
        .requests_since(before)
        .into_iter()
        .filter(|r| r.method == "POST" && r.path() != "/api/onboard/finding-context/batch")
        .collect();
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert!(
        posts[0].path().contains("/edits/") && posts[0].path().ends_with("/reapply"),
        "{posts:?}"
    );
    let edits = stack.store("edits");
    let latest = edits["edits"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(latest["field"], "headline", "{latest}");
    assert_eq!(
        latest["new"], "Search sort builds SQL from the sort column of the request",
        "{latest}"
    );
    assert!(
        latest["reapplied_from"].is_string(),
        "the new edit says what it reapplies: {latest}"
    );
    stack.wait_for("the row's chip", "T.count('.site-row .mark-stale') === 1");
    assert!(
        row_chips(&edited).contains("edited"),
        "{}",
        row_chips(&edited)
    );
    assert_eq!(
        stale_of(&stack),
        (1, 0, 2, 1),
        "the edit is no longer stale"
    );

    // Reapply the stale decision: the row is Confirmed again, as it was, on the new key.
    stack.click(".site-row .col-loc", &decided);
    stack.wait_for(
        "the stale decision",
        "T.count('.site-detail-decision .site-detail-line-action') === 2",
    );
    stack.click(".site-detail-decision .site-detail-line-action", "Reapply");
    stack.wait_for(
        "the stale chip to go",
        "T.count('.site-row .mark-stale') === 0",
    );
    stack.wait_for(
        "the bar to say the decision was reapplied",
        "T.text('.site-detail-undo').includes('Confirmed reapplied.')",
    );
    let decisions = stack.store("decisions");
    let rec = decisions["decisions"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(rec["state"], "confirmed", "{rec}");
    assert_eq!(
        rec["reason"], "the status comes straight from the query string",
        "{rec}"
    );
    assert_eq!(
        stale_of(&stack),
        (0, 0, 2, 1),
        "nothing is stale any more; two rows are still moved"
    );

    // One row went from Undecided to Confirmed. It is high, so it was held for a decision of its
    // own until the decision was reapplied (#1133).
    let mut expected = opening;
    expected.shift(None, "confirmed");
    expected.held -= 1;
    stack.assert_shell_counts(&expected);
    stack.assert_no_model_calls();
}

/// A live undo bar in the detail: its window is still open.
const LIVE_UNDO: &str = "T.count('.site-detail-undo .pane-undo-btn:not([disabled])')";

/// #779: the undo window closing never moves the pane under the pointer. The bar sits above the
/// fields; when it went away, the Reapply a reviewer was pressing moved up by its height and the
/// press landed on Confirmed, which saved the row as Confirmed with no reason. The closed bar now
/// keeps its place, with no live button, until the pane moves to another site.
#[test]
fn the_undo_window_closing_does_not_move_the_pane_under_the_pointer() {
    let model = Model::load();
    let stack = Stack::open(Seed::Moved);
    let rule = "SEC-NO-RAW-SQL-CONCAT-1";
    let (decided, edited) = (moved_place(&model, "sql-03"), moved_place(&model, "sql-04"));
    open_subgroup(
        &stack,
        "cat:security",
        &format!("rule:{rule}"),
        &format!("sub:{rule}/0"),
        1,
    );
    let top_of_confirmed = |stack: &Stack| {
        stack.js(
            "T.find('.site-detail-actions .pane-dispose', 'Confirmed').getBoundingClientRect().top",
        )
    };

    // Reapply the stale edit: the undo bar is live above the fields.
    stack.click(".site-row .col-loc", &edited);
    stack.wait_for("the stale edit", "T.count('.site-detail-stale') === 1");
    stack.click(".site-detail-stale .site-detail-line-action", "Reapply");
    stack.wait_for("the live undo bar", &format!("{LIVE_UNDO} === 1"));
    // The reload that follows the write removes the stale line and moves the buttons up: measure
    // only once it has landed, or the close below would be blamed for a move that is not its own.
    stack.wait_for(
        "the stale line to go",
        "T.count('.site-detail-stale') === 0",
    );
    let before = top_of_confirmed(&stack);

    // The window closes: nothing below the bar moves, and the bar still says what was done.
    stack.close_undo_windows();
    stack.wait_for("the undo window to close", &format!("{LIVE_UNDO} === 0"));
    assert_eq!(
        top_of_confirmed(&stack),
        before,
        "the decision buttons moved when the undo window closed"
    );
    assert!(
        stack.text(".site-detail-undo").contains("Edit reapplied."),
        "{}",
        stack.text(".site-detail-undo")
    );

    // Another site: the closed bar is gone from its pane.
    stack.click(".site-row .col-loc", &decided);
    stack.wait_for(
        "the stale decision",
        "T.count('.site-detail-decision .site-detail-line-action') === 2",
    );
    assert_eq!(stack.js("T.count('.site-detail-undo')"), 0);
    stack.assert_no_model_calls();
}

/// The code around a row is read after its detail is open. Its place is kept, so the decision
/// buttons stand still when it comes: a button that moves under the pointer decides the row wrongly.
#[test]
fn the_code_arriving_in_the_pane_does_not_move_the_decision_buttons() {
    let model = Model::load();
    // The code is held back on its way, so the buttons are measured before and after it.
    let stack = Stack::open_holding(
        Seed::Moved,
        "/api/onboard/finding-context/batch",
        std::time::Duration::from_secs(4),
    );
    let rule = "SEC-NO-RAW-SQL-CONCAT-1";
    open_subgroup(
        &stack,
        "cat:security",
        &format!("rule:{rule}"),
        &format!("sub:{rule}/0"),
        1,
    );
    stack.click(".site-row .col-loc", &moved_place(&model, "sql-03"));
    stack.wait_for(
        "the detail",
        "T.count('.site-detail-actions .pane-dispose') > 0",
    );
    let top = "T.count('[data-pane-context]') + ':' + (e => e.getBoundingClientRect().top - e.closest('.tree-right').getBoundingClientRect().top)(T.find('.site-detail-actions .pane-dispose', 'Confirmed'))";
    let before = stack.js_string(top);
    let before = before
        .strip_prefix("0:")
        .expect("measured before the code came");
    stack.wait_for("the code", "T.count('[data-pane-context]') === 1");
    assert_eq!(
        stack.js_string(top),
        format!("1:{before}"),
        "the code moved the decision buttons"
    );
}

/// The button of a live undo dock above the columns.
const LIVE_DOCK_UNDO: &str = ".tree-undo-dock .pane-undo-btn:not([disabled])";

/// A live undo dock above the columns: its window is still open.
const LIVE_DOCK: &str = "T.count('.tree-undo-dock .pane-undo-btn:not([disabled])')";

/// #779, one level up: the Tree's undo dock sits above both columns, so when its window closed it
/// went away and the whole detail pane moved up by its height. Press Confirmed on one row (it arms
/// the dock), open a row with a stale decision, and the Reapply under the pointer became Confirmed
/// when the dock closed: the row was saved as Confirmed with no reason. The closed dock now keeps
/// its place, spent, so nothing moves.
#[test]
fn the_tree_undo_dock_closing_does_not_move_the_detail_under_the_pointer() {
    let model = Model::load();
    let stack = Stack::open(Seed::Moved);
    let rule = "SEC-NO-RAW-SQL-CONCAT-1";
    let (other, decided) = (moved_place(&model, "sql-01"), moved_place(&model, "sql-03"));
    open_subgroup(
        &stack,
        "cat:security",
        &format!("rule:{rule}"),
        &format!("sub:{rule}/0"),
        1,
    );
    // The two buttons' tops, with whether the dock is still live in the same read, so a slow
    // click cannot let the window close between the two.
    let tops = |stack: &Stack| {
        stack.js(&format!(
            "{LIVE_DOCK} + ':' + [T.find('.site-detail-actions .pane-dispose', 'Confirmed'), T.find('.site-detail-decision .site-detail-line-action', 'Reapply')].map(e => e.getBoundingClientRect().top).join()"
        ))
    };

    // Confirm one row: the dock is live above the columns.
    stack.click(".site-row .col-loc", &other);
    stack.wait_for(
        "the detail",
        "T.count('.site-detail-actions .pane-dispose') > 0",
    );
    stack.click(".site-detail-actions .pane-dispose", "Confirmed");
    stack.wait_for("the live dock", &format!("{LIVE_DOCK} === 1"));

    // Open the row with the stale decision, and wait for the reloads to settle.
    stack.click(".site-row .col-loc", &decided);
    stack.wait_for(
        "the stale decision",
        "T.count('.site-detail-decision .site-detail-line-action') === 2",
    );
    // A reviewer reads the pane from the top of the page; scrolled down, the browser would
    // anchor the content and hide the move, so scroll every ancestor to the top first.
    stack.js(
        "(() => { for (let e = document.querySelector('.site-detail-actions'); e; e = e.parentElement) e.scrollTop = 0; window.scrollTo(0, 0); })()",
    );
    let before = tops(&stack);
    assert!(
        before.as_str().is_some_and(|b| b.starts_with("1:")),
        "the dock closed before the buttons were measured: {before}"
    );

    // The window closes: nothing moves, and the dock still says what was done.
    stack.close_undo_windows();
    stack.wait_for("the dock's window to close", &format!("{LIVE_DOCK} === 0"));
    let after = tops(&stack);
    assert_eq!(
        after.as_str().map(|a| a.trim_start_matches("0:")),
        before.as_str().map(|b| b.trim_start_matches("1:")),
        "the detail moved when the undo dock closed"
    );
    assert_eq!(stack.js("T.count('.tree-undo-dock .pane-undo.spent')"), 1);
    assert!(
        stack.text(".tree-undo-dock").contains("confirmed"),
        "{}",
        stack.text(".tree-undo-dock")
    );

    // Reapply, where it was: the decision comes back with its reason, not an empty one. The
    // decided row's stale chip goes; the moved row with the stale edit keeps its own. (The reload
    // keeps the rows on screen until the new page is in, #799, so a wait for no stale chip at all
    // never ends here: it was met only while the table was empty for a moment.)
    stack.click(".site-detail-decision .site-detail-line-action", "Reapply");
    stack.wait_for(
        "the decided row's stale chip to go",
        &format!(
            "T.has('.site-row', {0}) && !T.find('.site-row', {0}).querySelector('.mark-stale')",
            support::js_str(&decided)
        ),
    );
    let decisions = stack.store("decisions");
    let rec = decisions["decisions"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(
        rec["reason"], "the status comes straight from the query string",
        "{rec}"
    );
    stack.assert_no_model_calls();
}

/// #779: pressing Undo edit leaves the bar in place, spent, instead of removing it at once: a
/// double click on the button would otherwise land on the Headline row's edit pencil that moved up
/// under it.
#[test]
fn pressing_undo_edit_leaves_a_spent_bar_so_a_double_click_cannot_land_elsewhere() {
    let model = Model::load();
    let stack = Stack::open(Seed::Moved);
    let rule = "SEC-NO-RAW-SQL-CONCAT-1";
    let edited = moved_place(&model, "sql-04");
    open_subgroup(
        &stack,
        "cat:security",
        &format!("rule:{rule}"),
        &format!("sub:{rule}/0"),
        1,
    );
    stack.click(".site-row .col-loc", &edited);
    stack.wait_for("the stale edit", "T.count('.site-detail-stale') === 1");
    stack.click(".site-detail-stale .site-detail-line-action", "Reapply");
    stack.wait_for("the live undo bar", &format!("{LIVE_UNDO} === 1"));

    // The reload after the Reapply must have landed before anything is measured.
    stack.wait_for(
        "the stale line to go",
        "T.count('.site-detail-stale') === 0",
    );
    let discarded = |stack: &Stack| {
        stack.store("edits")["edits"]
            .as_array()
            .map(|all| all.iter().filter(|e| !e["discarded_at"].is_null()).count())
            .unwrap_or(0)
    };
    // The bar's place: a double click on Undo edit lands here twice. (The head loses its
    // "edited" chip when the edit goes and can wrap onto one line less, so the fields below move;
    // the bar, first in the pane, does not.)
    let bar_top = |stack: &Stack| {
        stack.js("document.querySelector('.site-detail-undo').getBoundingClientRect().top")
    };
    let discarded_before = discarded(&stack);

    // Undo edit: the bar stays, spent, and reads "Undone."; no live button is left, so a second
    // click of a double click meets the inert bar and not whatever moved up under it.
    stack.click(".site-detail-undo .pane-undo-btn", "Undo edit");
    stack.wait_for("the spent bar", "T.count('.site-detail-undo.spent') === 1");
    assert_eq!(stack.js(LIVE_UNDO), 0);
    // Read the bar's place once the press has landed: the click scrolls its target to the middle
    // of the view before it presses, so the place under the pointer is the one after that
    // scroll. The write has not come back yet (it is waited for below).
    let bar_before = bar_top(&stack);

    // Wait for the discard write to land (the edits file holds one more discarded edit) and the
    // reload after it, then check the bar: it still reads "Undone." and is
    // where it was.
    stack.wait_on_state(
        "the discard to land in the edits store",
        || discarded(&stack) > discarded_before,
        || stack.store("edits").to_string(),
    );
    // The reload after the write is what drops the head's "edited" chip: wait for that, not for
    // a fixed time, so the checks below read the page after it.
    stack.wait_for(
        "the edited chip to leave the head",
        "T.count('.site-detail-head .mark-edited') === 0",
    );
    let bar = stack.text(".site-detail-undo");
    assert!(bar.contains("Undone."), "{bar}");
    assert!(!bar.contains("Edit reapplied."), "{bar}");
    assert_eq!(
        bar_top(&stack),
        bar_before,
        "the spent bar moved after Undo edit, so a second click would land elsewhere"
    );
    assert_eq!(stack.js("T.count('.site-detail-undo.spent')"), 1);
    stack.assert_no_model_calls();
}

/// The first escalated row decided, with the table without groups under its undo dock.
fn decide_an_escalated_row() -> Stack {
    let stack = Stack::open(Seed::Moved);
    show_flat(&stack);
    press_chip(&stack, support::ESCALATED_CHIP, true);
    stack.click(".site-row .col-loc", "");
    stack.click(".site-detail-actions .pane-dispose", "Confirmed");
    stack.wait_for("the live dock", &format!("{LIVE_DOCK} === 1"));
    stack.js(
        "(() => { for (let e = document.querySelector('.review-table'); e; e = e.parentElement) e.scrollTop = 0; window.scrollTo(0, 0); })()",
    );
    stack
}

/// #779, the escalated rows: the undo dock sits above the table, so it must keep its place when its
/// window closes too. It needs no stale row: it pins the table's own top edge, which is what a
/// closing dock moved, rather than a Reapply button.
#[test]
fn the_undo_dock_closing_does_not_move_the_escalated_rows() {
    let stack = decide_an_escalated_row();
    let table_top = |stack: &Stack| {
        stack.js(&format!(
            "{LIVE_DOCK} + ':' + document.querySelector('.review-table').getBoundingClientRect().top"
        ))
    };
    let before = table_top(&stack);
    assert!(
        before.as_str().is_some_and(|b| b.starts_with("1:")),
        "the dock closed before the table was measured: {before}"
    );
    stack.close_undo_windows();
    stack.wait_for("the dock's window to close", &format!("{LIVE_DOCK} === 0"));
    let after = table_top(&stack);
    assert_eq!(
        after.as_str().map(|a| a.trim_start_matches("0:")),
        before.as_str().map(|b| b.trim_start_matches("1:")),
        "the table moved when the undo dock closed"
    );
    assert_eq!(stack.js("T.count('.tree-undo-dock .pane-undo.spent')"), 1);
    stack.assert_no_model_calls();
}

/// #779: pressing the dock's own Undo leaves the bar in place, reading "Undone.", and the table does
/// not move: the dock is not removed at once, so nothing slides up under a second click.
#[test]
fn pressing_the_docks_undo_leaves_an_undone_bar_and_the_table_does_not_move() {
    let stack = decide_an_escalated_row();
    let revoked = |stack: &Stack| {
        stack.store("decisions")["decisions"]
            .as_array()
            .map(|all| all.iter().filter(|d| !d["revoked_at"].is_null()).count())
            .unwrap_or(0)
    };
    // The decision is written before the dock arrives, so the store is settled; count what is
    // already revoked, then wait for Undo to revoke one more.
    let revoked_before = revoked(&stack);
    let table_top = |stack: &Stack| {
        stack.js("document.querySelector('.review-table').getBoundingClientRect().top")
    };
    let before = table_top(&stack);

    let reads = stack.requests().len();
    stack.click(".tree-undo-dock .pane-undo-btn", "Undo");
    stack.wait_for(
        "the dock to read Undone.",
        "T.text('.tree-undo-dock').includes('Undone.')",
    );
    assert_eq!(stack.js(LIVE_DOCK), 0);
    assert_eq!(stack.js("T.count('.tree-undo-dock .pane-undo.spent')"), 1);
    // Wait for the revoke to land in the decisions file; the dock still reads "Undone." and the
    // table is where it was.
    stack.wait_on_state(
        "the revoke to land in the decisions store",
        || revoked(&stack) > revoked_before,
        || stack.store("decisions").to_string(),
    );
    // The revoke's reload of the table has landed and nothing is in flight: only now is the table
    // measured, so a slow reload cannot hide a late move.
    stack.settle(reads, &["/review/tree"]);
    assert!(
        stack.text(".tree-undo-dock").contains("Undone."),
        "{}",
        stack.text(".tree-undo-dock")
    );
    assert_eq!(
        table_top(&stack),
        before,
        "the table moved after the dock's Undo"
    );
    stack.assert_no_model_calls();
}

/// The place of a fixture site in the moved variant's second run.
fn moved_place(model: &Model, id: &str) -> String {
    let moved: Value = serde_json::from_str(
        &std::fs::read_to_string(fixture_dir().join("moved.json")).expect("moved.json"),
    )
    .expect("moved json");
    let site = model.site(id);
    let line = moved["moves"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["site"] == id)
        .and_then(|m| m["line"].as_u64())
        .unwrap_or_else(|| site["line"].as_u64().unwrap());
    format!("{}:{line}", site["path"].as_str().unwrap())
}

/// The text of the export's PDF, where the methodology prints the ledger's escalation block.
fn pdf_text(zip_bytes: &[u8]) -> String {
    use std::io::Read;
    let mut outer = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).expect("a zip");
    let name = zip_names(&outer)
        .into_iter()
        .find(|n| n.ends_with(".pdf"))
        .expect("the export holds a PDF");
    let mut pdf = Vec::new();
    outer
        .by_name(&name)
        .expect("the PDF")
        .read_to_end(&mut pdf)
        .expect("readable");
    pdf_extract::extract_text_from_mem(&pdf).expect("the PDF's text extracts")
}

#[test]
fn changing_the_rate_moves_the_budget_sentence_and_the_ledger_block() {
    let model = Model::load();
    let stack = Stack::open(Seed::Clean);
    let clean = model.clean_strip();
    stack.assert_shell_counts(&clean);

    // What the new line must be, from the fixture's own numbers: rate 2.0 per 1,000 lines over
    // the run's counted lines, never under the floor; all six candidates then sit inside it.
    let lines = model.run["run"]["code_lines"].as_u64().unwrap();
    let floor = model.overlays["settings"]["floor"].as_u64().unwrap();
    let candidates = model.run["stage2"]["candidates"].as_array().unwrap().len() as u64;
    let rate = 2.0_f64;
    let budget = (rate * lines as f64 / 1000.0).round() as u64;
    let budget = budget.max(floor);
    let escalated = candidates.min(budget);
    assert_eq!((budget, escalated), (20, 6), "the fixture's arithmetic");

    // Settings: type the rate, see the preview, apply, read the toast.
    stack.open_review_settings();
    stack.type_into("#rs-rate", "", "2.0");
    stack.wait_text(".review-settings-budget", &format!("budget {budget}"));
    let mark = stack.mark();
    stack.click(".review-settings-apply", "");
    stack.wait_toast("No model call was made.");
    let posts: Vec<_> = stack
        .requests_since(mark)
        .into_iter()
        .filter(|r| r.method == "POST")
        .collect();
    assert_eq!(posts.len(), 1, "one write: {posts:?}");
    assert!(posts[0].path().ends_with("/escalation-budget"), "{posts:?}");
    let toast = stack.toasts().join("\n");
    assert!(
        toast.contains(&format!(
            "{} candidates moved above the line.",
            candidates - 4
        )),
        "two candidates were below the line and now are not: {toast}"
    );
    stack.close_review_settings();

    // The queue's budget sentence and counts follow.
    stack.click(support::ESCALATED_CHIP, "");
    stack.wait_text(
        ".review-queue-budget",
        &format!("Budget {budget} of 10,000 lines at 2.0 per 1,000 (floor {floor})"),
    );
    let counts = stack.text(".review-queue-counts");
    assert!(
        counts.starts_with(&format!("{escalated} places escalated")),
        "{counts}"
    );
    assert!(
        !counts.contains("over budget"),
        "nothing is over a budget of {budget}: {counts}"
    );
    stack.wait_text(support::ESCALATED_CHIP, &escalated.to_string());

    // The export follows the line as it stands now. The PDF is a summary and states no budget (the
    // sentence is for the operator), but it prints one entry in "The most serious problems" for
    // each place above the line, derived when the export is made: six now, not the two the old
    // line (a budget of 2) put above it.
    let zip_bytes = export_zip(&stack);
    let text = pdf_text(&zip_bytes)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(
        text.matches("Rules: ").count() as u64,
        escalated,
        "the PDF does not name one entry for each of the {escalated} places above the line"
    );
    assert!(
        !text.contains("of a budget of"),
        "the PDF states the escalation budget, which is an operator line"
    );

    // Changing the line changes no decision: the counts are the clean variant's.
    stack.assert_shell_counts(&clean);
    stack.assert_no_model_calls();
}

#[test]
fn adding_a_finding_with_a_stale_snippet_is_held_and_the_gate_refuses_the_export() {
    let model = Model::load();
    let stack = Stack::open_without_commit(Seed::Clean);
    let clean = model.clean_strip();
    stack.assert_shell_counts(&clean);
    stack.wait_reads(
        "the Export button: the gate starts clear",
        "T.count('.export-clear .btn-run')",
        1,
    );
    assert_eq!(
        stack.js("T.count('.export-blocked')"),
        0,
        "the gate starts clear"
    );

    // The code the reviewer will quote, on disk where the app reads it from.
    let first = "pub fn delete_session(token: &str) {\n";
    let offending = "    let q = format!(\"DELETE FROM sessions WHERE token = '{}'\", token);\n";
    let clone = stack.link_repo(
        "acme/portal",
        &[(
            "src/orders/repo.rs",
            &format!("// sessions\nuse std::fmt;\n\n{first}{offending}}}\n"),
        )],
    );

    // Open a site (the Add button lives in the detail pane) and open the form.
    open_site(
        &stack,
        "cat:security",
        "SEC-NO-RAW-SQL-CONCAT-1",
        &place_of(&model, "sql-01"),
    );
    stack.click(".site-detail-add", "");
    stack.wait_for("the add form", "T.count('.site-detail-add-form') === 1");

    // Fill it in: the repo, the file, the line the code is on, the rule, the words.
    let fill = |nth: usize, value: &str| {
        stack.js(&format!(
            "(() => {{ const e = T.all('.site-detail-add-form input.addressee-input, .site-detail-add-form textarea.addressee-input')[{nth}]; e.focus(); e.select && e.select(); return true; }})()"
        ));
        stack.tab.send_character(value).expect("typing");
    };
    // Repo, File, Line, Rule, (Kind and Severity are selects), Headline; Detail, Fix and the reason are text areas.
    fill(0, "acme/portal");
    fill(1, "src/orders/repo.rs");
    fill(2, "5");
    fill(3, "SEC-NO-RAW-SQL-CONCAT-1");
    fill(4, "Session delete builds SQL from the token");
    fill(
        5,
        "The token is pasted into the DELETE statement between quotes.",
    );
    let reason = "found reading the session code";
    stack.type_into(".site-detail-add-form .queue-reason-input", "", reason);

    // Without the code loaded the form refuses, and nothing is sent.
    let before = stack.mark();
    stack.click(".site-detail-add-form .queue-prompt-commit", "");
    stack.wait_text(
        ".site-detail-add-form .site-detail-error",
        "Load the code at that line first",
    );
    assert!(
        stack
            .requests_since(before)
            .iter()
            .all(|r| r.method == "GET"),
        "a refused form posts nothing: {:?}",
        stack.requests_since(before)
    );

    // Load the code at the line: it is the quote the finding will carry.
    stack.click(".site-detail-add-form button", "Load code");
    stack.wait_text(".site-detail-snippet", "DELETE FROM sessions WHERE token");

    // The code changes on disk before the reviewer presses Add: the quoted line is gone.
    std::fs::write(
        clone.join("src/orders/repo.rs"),
        format!("// sessions\nuse std::fmt;\n\n{first}    let q = sqlx::query(\"DELETE FROM sessions WHERE token = $1\");\n}}\n"),
    )
    .expect("the file changes");
    stack.click(".site-detail-add-form .queue-prompt-commit", "");

    // The row was added, and the evidence check could not find the quote near the line: the
    // gate now refuses the export and names the row.
    stack.wait_for("the gate's refusal", "T.count('.export-blocked') === 1");
    let held = stack.gate_held();
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0]["reason"], "evidence_unverified", "{held:?}");
    assert_eq!(held[0]["path"], "src/orders/repo.rs", "{held:?}");
    assert_eq!(held[0]["line"], 5, "{held:?}");
    // The panel is now one line and a door (deliberate design, export_panel.rs and the held-rows
    // work): the row itself, its place and its reason are shown in Review, not in the panel.
    let panel = stack.text(".export-blocked-head");
    assert_eq!(
        panel, "Export blocked: 1 held row needs a decision (it is in Review).",
        "{panel}"
    );
    assert_eq!(
        stack.js("T.count('.export-clear .btn-run')"),
        0,
        "the Export button is gone"
    );
    // Follow the door with a real click: Review shows that row, at that place, held for the reason.
    assert!(
        stack.js_bool("(() => { const w = document.querySelector('.site-detail .site-detail-where'); return !w || !w.textContent.includes('src/orders/repo.rs:5'); })()"),
        "Review does not already show the held row before the door is used"
    );
    stack.click(".export-blocked .export-open-review", "Open Review");
    stack.wait_for(
        "the held row in Review",
        "T.has('.site-detail .site-detail-where', 'src/orders/repo.rs:5')",
    );
    assert_eq!(
        stack.text(".site-detail .site-detail-where").trim(),
        "Where\nacme/portal src/orders/repo.rs:5"
    );
    let detail = stack.text(".site-detail");
    assert!(
        detail.contains("Held from export: evidence unverified. Decide it to release."),
        "{detail}"
    );
    let added = stack.store("edits");
    let rows = added["added"].as_array().expect("added");
    assert_eq!(rows.len(), 1, "{added}");
    assert_eq!(rows[0]["reason"], reason, "{}", rows[0]);

    stack.assert_shell_counts(&Strip {
        unresolved: clean.unresolved + 1,
        total: clean.total + 1,
        held: 1,
        ..clean
    });
    stack.assert_no_model_calls();
}

#[test]
fn keyboard_descend_opens_the_sub_group_and_focuses_its_first_site() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    let rule = "SEC-NO-RAW-SQL-CONCAT-1";
    // Put the cursor on the tree (one click, as a reviewer does), then use only the keyboard:
    // Up to Security, Right to open it, Down past its first rule to this one, Right, Down to the
    // sub-group, Right, then Enter to go into its sites.
    stack.click(".tree-node .tree-label", "Sign-in and permissions");
    stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
    let node_is = |id: &str| {
        format!("T.find('.tree-node.focused', '') && T.find('.tree-node.focused', '').getAttribute('data-node') === {}", support::js_str(&token(id)))
    };
    for (key, then_on) in [
        ("ArrowUp", "cat:security"),
        ("ArrowRight", ""),
        ("ArrowDown", "rule:SEC-NO-HARDCODED-SECRETS-1"),
        ("ArrowDown", &format!("rule:{rule}")),
        ("ArrowRight", ""),
        ("ArrowDown", &format!("sub:{rule}/0")),
    ] {
        stack.key(key);
        if !then_on.is_empty() {
            stack.wait_for(&format!("the cursor on {then_on}"), &node_is(then_on));
        } else {
            // Right on a closed node opens it: the cursor stays, its chevron (the table's own, on
            // the node's header row) reads open.
            stack.wait_for(
                "the node under the cursor to open",
                "T.count('tr:has(.tree-node.focused) .chorale-group-toggle[aria-expanded=\"true\"]') === 1",
            );
        }
    }
    stack.key("ArrowRight");
    stack.wait_for("the sub-group's sites", "T.count('.site-row') === 13");
    stack.key("Enter");

    // The first site is focused (the first row the server returns) and the right pane shows it.
    stack.wait_for("a focused site", "T.count('.site-row.focused') === 1");
    let focused_place = stack.text(".site-row.focused .col-loc");
    let first_place = stack.text(".site-row .col-loc");
    assert_eq!(
        focused_place, first_place,
        "the first site is the focused one"
    );
    stack.wait_text(".site-detail .site-detail-where", &focused_place);
    // It is one of the sub-group's own sites.
    let members: Vec<String> = model
        .subgroup_of_rule(rule)
        .iter()
        .map(|id| place_of(&model, id))
        .collect();
    assert!(
        members.contains(&focused_place),
        "{focused_place} is not in {members:?}"
    );

    // Navigating by keys changed nothing on the server.
    stack.assert_shell_counts(&BASE);
    stack.assert_no_model_calls();
}

#[test]
fn held_count_rises_and_falls_through_the_engine_check_and_the_export_panel_doors() {
    let model = Model::load();
    let stack = Stack::open(Seed::Clean);
    let clean = model.clean_strip();
    assert_eq!(clean.held, 0);
    stack.assert_shell_counts(&clean);
    stack.wait_reads("the Export button", "T.count('.export-clear .btn-run')", 1);

    // Engine Check, card 1: press N, pick "wrong severity" with its digit, change it to high,
    // commit. The Held count stays where it was and the card says corrected.
    stack.engine_check(true);
    stack.wait_for("the first card", "T.count('.engine-card') === 1");
    stack.click(".engine-card-pos", "");
    stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
    let first = stack.text(".engine-card .site-pane-code");
    stack.key("n");
    stack.wait_for(
        "the list of what was wrong",
        "T.count('.engine-wrong') === 1",
    );
    stack.key("2");
    stack.wait_for("the correction form", "T.count('.engine-correction') === 1");
    stack.js("(() => { const s = T.find('.engine-correction select'); s.value = 'high'; s.dispatchEvent(new Event('change', { bubbles: true })); return s.value; })()");
    stack.type_into(
        ".engine-correction .queue-reason-input",
        "",
        "this one is reachable without signing in",
    );
    stack.click(".engine-correction .queue-prompt-commit", "");
    // "No, corrected": the held states say "until corrected" too, so the bare word would match a card that is still held.
    stack.wait_text(".engine-state-text", "No, corrected");
    assert_eq!(stack.strip().held, 0, "a corrected No holds nothing");

    // Card 2: press N, start the correction, then go Next without finishing it. The No is
    // stored uncorrected, so Held rises by one and the export panel lists the row.
    stack.click(".engine-card-keys button", "Next");
    stack.wait_for(
        "card 2",
        "T.text('.engine-card-pos').startsWith('Card 2 of')",
    );
    let second = stack.text(".engine-card .site-pane-code");
    assert_ne!(first, second);
    stack.click(".engine-card-pos", "");
    stack.key("n");
    stack.wait_for("the list", "T.count('.engine-wrong') === 1");
    stack.key("2");
    stack.wait_for("the correction form", "T.count('.engine-correction') === 1");
    stack.click(".engine-card-keys button", "Next");
    stack.wait_for(
        "card 3",
        "T.text('.engine-card-pos').startsWith('Card 3 of')",
    );
    let mut held_one = clean;
    held_one.held = 1;
    stack.assert_shell_counts(&held_one);
    stack.wait_for("the export panel", "T.count('.export-blocked') === 1");
    // The panel is one line and a door (deliberate design, export_panel.rs): the row is named
    // where the door leads, not in the panel.
    let panel = stack.text(".export-blocked-head");
    assert_eq!(
        panel, "Export blocked: 1 held row needs a decision (it is in Review).",
        "{panel}"
    );
    assert_eq!(
        stack.js("T.count('.export-clear .btn-run')"),
        0,
        "the Export button is gone"
    );

    // The panel's door takes the reviewer to that row's card in the Engine Check lane.
    stack.click(".export-blocked .export-open-review", "Open Review");
    stack.wait_for(
        "card 2 again",
        "T.text('.engine-card-pos').startsWith('Card 2 of')",
    );
    assert_eq!(stack.text(".engine-card .site-pane-code"), second);
    // The gate names that same row, at that place, for the Engine Check's uncorrected No.
    let held = stack.gate_held();
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(
        held[0]["reason"], "engine_check_no_without_correction",
        "{held:?}"
    );
    assert_eq!(
        format!("{}:{}", held[0]["path"].as_str().unwrap(), held[0]["line"]),
        second,
        "{held:?}"
    );
    stack.wait_text(".engine-state-text", "held from export until corrected");
    stack.engine_check(true);

    // Correct it: the Held count falls and the Export button is back.
    stack.click(".engine-card button", "Correct it");
    stack.wait_for("the correction form", "T.count('.engine-correction') === 1");
    // The correction picks a severity the row does not already have, below critical (the row's
    // own severity is read from the form). Any severity edit is the reviewer's decision on the
    // row, so this test is about the Engine Check hold falling whichever way it goes.
    let current = stack.js_string("T.find('.engine-correction select').value");
    stack.type_into(
        ".engine-correction .queue-reason-input",
        "",
        "this one is a real finding, just a medium one",
    );
    let chosen = if current == "medium" { "low" } else { "medium" };
    stack.js(&format!("(() => {{ const s = T.find('.engine-correction select'); s.value = '{chosen}'; s.dispatchEvent(new Event('change', {{ bubbles: true }})); return s.value; }})()"));
    stack.click(".engine-correction .queue-prompt-commit", "");
    stack.wait_for(
        "the Export button",
        "T.count('.export-clear .btn-run') === 1",
    );
    stack.assert_shell_counts(&clean);

    // Export: the save dialog goes through the platform, and the package carries the severity
    // edited on card 1.
    let zip_bytes = export_zip(&stack);
    let calls = stack.platform_calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(
        (calls[0]["call"].as_str(), calls[0]["outcome"].as_str()),
        (Some("save_file"), Some("Saved"))
    );
    let (path, line) = first.rsplit_once(':').expect("path:line");
    let all = {
        use std::io::Read;
        let mut outer = zip::ZipArchive::new(std::io::Cursor::new(&zip_bytes)).unwrap();
        let mut text = String::new();
        outer
            .by_name("json/all-findings.json")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        serde_json::from_str::<Value>(&text).unwrap()
    };
    let row = all
        .as_array()
        .expect("a list")
        .iter()
        .find(|f| f["path"] == path && f["line"].as_u64() == line.parse::<u64>().ok())
        .unwrap_or_else(|| panic!("{first} is in the export"));
    assert_eq!(
        row["severity"], "high",
        "the edit made on card 1 ships: {row}"
    );
    // The workbook's complete record carries it too: every row for that path and line, its
    // Severity column reading High (spec section 14 step 12). The sheet lists every source row,
    // so this checks the edit reached each of them; columns are found by their header names.
    let sheet = "All source rows";
    let rows = workbook_sheet_rows(&zip_bytes, sheet);
    let header_at = rows
        .iter()
        .position(|r| r.iter().any(|c| c == "Severity") && r.iter().any(|c| c == "File"))
        .unwrap_or_else(|| panic!("no header row on the {sheet} sheet: {rows:?}"));
    let col = |name: &str| {
        rows[header_at]
            .iter()
            .position(|c| c == name)
            .unwrap_or_else(|| panic!("no {name} column on the {sheet} sheet"))
    };
    let (file_col, line_col, severity_col) = (col("File"), col("Line"), col("Severity"));
    let on_sheet: Vec<&Vec<String>> = rows[header_at + 1..]
        .iter()
        .filter(|r| {
            r.get(file_col).map(String::as_str) == Some(path)
                && r.get(line_col).map(String::as_str) == Some(line)
        })
        .collect();
    assert!(
        !on_sheet.is_empty(),
        "{first} is not on the {sheet} sheet: {rows:?}"
    );
    assert!(
        on_sheet
            .iter()
            .all(|r| r.get(severity_col).map(String::as_str) == Some("High")),
        "the {sheet} sheet's rows for {first} do not carry the edited severity: {on_sheet:?}"
    );
    stack.assert_no_model_calls();
}

#[test]
fn the_add_forms_file_picker_goes_through_the_platform_and_fills_the_path() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    open_site(
        &stack,
        "cat:security",
        "SEC-NO-RAW-SQL-CONCAT-1",
        &place_of(&model, "sql-01"),
    );
    stack.click(".site-detail-add", "");
    stack.wait_for("the add form", "T.count('.site-detail-add-form') === 1");
    stack.type_into(".site-detail-add-form input", "", "acme/portal");
    let file_field = "T.all('.site-detail-add-form input.addressee-input')[1].value";
    stack.wait_reads(
        "the form to start on the open site's own file",
        file_field,
        "src/orders/repo.rs",
    );

    // The dialog answers a path inside a clone of the repo; the field takes the part inside it.
    let picked = stack
        .data
        .path()
        .join("clones/portal/src/reports/weekly.rs");
    stack.script_platform(&serde_json::json!({ "paths": [picked, null] }));
    stack.click(".site-detail-add-form .site-detail-pick-path", "");
    stack.wait_for(
        "the path in the field",
        &format!("{file_field} === 'src/reports/weekly.rs'"),
    );

    // A cancelled dialog changes nothing.
    stack.click(".site-detail-add-form .site-detail-pick-path", "");
    stack.wait_for("the second dialog", "true");
    stack.wait_on_state(
        "the platform to have been asked for two paths",
        || stack.platform_calls().len() == 2,
        || format!("{:?}", stack.platform_calls()),
    );
    let calls = stack.platform_calls();
    assert_eq!(stack.js_string(file_field), "src/reports/weekly.rs");
    assert!(calls.iter().all(|c| c["call"] == "pick_path"), "{calls:?}");
    assert_eq!(calls[0]["answer"], serde_json::json!(picked), "{calls:?}");
    assert!(calls[1]["answer"].is_null(), "{calls:?}");

    stack.assert_shell_counts(&BASE);
    stack.assert_no_model_calls();
}

#[test]
fn the_command_palette_opens_from_the_review_shell_and_needed_lands_on_the_first_row() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    let prior = model.prior_states();

    // The row the palette must land on: the first escalated candidate no decision covers yet.
    let escalated = model.run["stage2"]["candidates"].as_array().unwrap()[..4]
        .iter()
        .map(|c| c["site"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    let first = escalated
        .iter()
        .find(|site| !prior.contains_key(*site))
        .expect("an escalated row needs a decision");
    let place = place_of(&model, first);

    // Ctrl K from the table: the palette opens with the table's own lines. The lanes are gone, so
    // no line goes to one.
    let mark = stack.mark();
    stack.ctrl_key("k");
    stack.wait_for("the palette", "T.count('.pal-overlay') === 1");
    assert!(
        !stack.text(".pal-list").contains("Go to Escalations"),
        "{}",
        stack.text(".pal-list")
    );
    // "needed" narrows it to the line that finds the rows that need a decision; Enter runs it.
    stack.type_into(".pal-input", "", "needed");
    stack.wait_for("one line", "T.count('.pal-row') === 1");
    assert!(
        stack.text(".pal-row").contains("needs a decision"),
        "{}",
        stack.text(".pal-row")
    );
    stack.key("Enter");
    stack.wait_for("the palette to close", "T.count('.pal-overlay') === 0");
    stack.wait_for(
        "the Escalated filter",
        "document.querySelector(\"[data-chip='escalated']\").getAttribute('aria-pressed') === 'true'",
    );
    stack.wait_for("the cursor on a row", "T.count('.site-row.focused') === 1");
    // The first row that needs a decision.
    stack.wait_text(".site-detail .site-detail-where", &place);
    assert!(
        stack.js_bool(
            "document.activeElement && document.activeElement.id === 'camerata-tree-region'"
        ),
        "the keyboard is on the table"
    );

    // The settings' line works the same way, and Esc closes the palette and writes nothing.
    stack.ctrl_key("k");
    stack.wait_for("the palette", "T.count('.pal-overlay') === 1");
    stack.type_into(".pal-input", "", "settings");
    stack.wait_for("one line", "T.count('.pal-row') === 1");
    stack.key("Enter");
    // They lie over the table, and like over every dialog the palette stays shut until they close.
    stack.wait_for("the settings", "T.count('#rs-rate') === 1");
    stack.ctrl_key("k");
    stack.wait_text(".toast", "Close the open dialog first");
    assert!(stack.js_bool("T.count('.pal-overlay') === 0"));
    // The app's shell, which hears Esc, isn't around this page.
    stack.close_settings();
    stack.ctrl_key("k");
    stack.wait_for("the palette", "T.count('.pal-overlay') === 1");
    stack.key("Escape");
    stack.wait_for("the palette to close", "T.count('.pal-overlay') === 0");
    assert!(
        // The code around the rows is read with a POST; it writes nothing.
        stack
            .requests_since(mark)
            .iter()
            .all(|r| r.method == "GET" || r.path().starts_with("/api/onboard/finding-context")),
        "the palette sends no write: {:?}",
        stack.requests_since(mark)
    );

    stack.assert_shell_counts(&BASE);
    stack.assert_no_model_calls();
}

#[test]
fn o_opens_real_code_and_y_copies_the_permalink_through_the_platform() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    let site = model.site("sql-01");
    let place = place_of(&model, "sql-01");
    let snippet = site["snippet"].as_str().unwrap().to_string();
    let sha = support::get_json(&format!("{}/review", stack.api))["audited_shas"]["acme/portal"]
        .as_str()
        .expect("the seeded inspection recorded the commit it read")
        .to_string();
    assert_eq!(sha.len(), 40, "{sha}");

    // O on the open site: the viewer shows the real file at the inspected commit, the finding's
    // own line among them.
    open_site(&stack, "cat:security", "SEC-NO-RAW-SQL-CONCAT-1", &place);
    stack.key("o");
    stack.wait_for("the viewer", "T.count('.cv-lines') === 1");
    stack.wait_text(".cv-lines", &snippet);
    let shown = stack.text(".cv-lines");
    assert!(
        shown.contains("src/orders/repo.rs line 41"),
        "the lines around it are the file's: {shown}"
    );

    // Y copies the permalink: the request goes to the platform, not to the page.
    stack.key("y");
    stack.wait_toast("Copied the permalink.");
    let calls = stack.platform_calls();
    let copies: Vec<_> = calls.iter().filter(|c| c["call"] == "copy_text").collect();
    assert_eq!(copies.len(), 1, "{calls:?}");
    let copied = copies[0]["text"].as_str().unwrap();
    assert_eq!(copies[0]["taken"], true, "{calls:?}");
    assert!(
        copied.contains(&sha[..7]),
        "the permalink names the inspected commit: {copied}"
    );
    assert!(copied.contains("src/orders/repo.rs"), "{copied}");
    assert!(copied.contains("42"), "{copied}");

    // Paste into the viewer's own search box: what was copied arrives in the field.
    stack.key("/");
    stack.wait_for("the search box", "T.count('.cv-search-input') === 1");
    let first_line = copied.lines().next().unwrap();
    stack.type_into(".cv-search-input", "", first_line);
    stack.wait_reads(
        "the pasted line in the search box",
        "T.find('.cv-search-input').value",
        first_line,
    );

    stack.key("Escape");
    stack.assert_shell_counts(&BASE);
    stack.assert_no_model_calls();
}

/// WO16b made every desktop page-script copy try the clipboard bridge first. In a page with no
/// bridge (this one), the bridge script must say it did not take the text, and the page-script
/// copy that follows must select the text in a textarea and ask the webview to copy it: the
/// `execCommand` path that puts it on the system clipboard in the desktop webview. The order of
/// the two is pinned in `platform::tests`.
#[test]
fn a_copy_without_the_clipboard_bridge_selects_the_text_and_asks_the_webview_to_copy() {
    use camerata_ui::platform::{bridge_copy_script, copy_script};
    let stack = Stack::open(Seed::Clean);
    let text = "acme/app@abc1234:src/a.rs:3\nhttps://x/y#L3";
    assert!(
        !stack.js_bool("typeof window.__camerataClipboardBridgeSend === 'function'"),
        "this page has no clipboard bridge"
    );
    let bridge = bridge_copy_script(text).expect("encodes");
    assert_eq!(
        // read at once: the script's own answer, nothing the app draws
        stack.js(&format!("(function () {{ {bridge} }})()")),
        Value::Bool(false),
        "with no bridge, the bridge script does not claim the copy"
    );
    // Watch what the page-script copy asks of the webview.
    stack.js(
        "(() => { window.__asked = null; document.execCommand = (command) => { \
         const a = document.activeElement; \
         window.__asked = { command, value: a && a.value, \
           selected: a && a.value.substring(a.selectionStart, a.selectionEnd) }; \
         return true; }; return true; })()",
    );
    let copy = copy_script(text).expect("encodes");
    assert_eq!(
        // read at once: the script's own answer, nothing the app draws
        stack.js(&format!("(function () {{ {copy} }})()")),
        Value::Bool(true),
        "the page-script copy reports the copy"
    );
    let asked: Value = serde_json::from_str(&stack.js_string("JSON.stringify(window.__asked)"))
        .expect("the spy recorded the call");
    assert_eq!(asked["command"], "copy", "{asked}");
    assert_eq!(asked["selected"], text, "the text was selected: {asked}");
    stack.assert_no_model_calls();
}

/// The tree path to the sub-group that holds the row at `path:line`: the category, the rule node
/// and the sub-group, read from the server's own tree and sites (the seed names no node ids).
fn node_path_of(
    stack: &Stack,
    rule: &str,
    path: &str,
    line: u64,
) -> (String, String, String, usize) {
    let tree = support::get_json(&format!("{}/review/tree", stack.api));
    let nodes = tree["nodes"].as_array().expect("nodes");
    let rule_node = format!("rule:{rule}");
    let category = nodes
        .iter()
        .find(|n| n["id"] == rule_node.as_str())
        .and_then(|n| n["parent"].as_str())
        .expect("the rule has a category")
        .to_string();
    for sub in nodes.iter().filter(|n| n["parent"] == rule_node.as_str()) {
        let id = sub["id"].as_str().unwrap();
        let page = support::get_json(&format!("{}/review/sites?node={id}&limit=500", stack.api));
        let rows = page["rows"].as_array().unwrap();
        if rows.iter().any(|r| r["path"] == path && r["line"] == line) {
            return (category, rule_node, id.to_string(), rows.len());
        }
    }
    panic!("no sub-group of {rule} holds {path}:{line}");
}

#[test]
fn a_place_with_two_rules_is_decided_once_a_rule_decided_alone_wins_and_the_gate_accepts_it() {
    let model = Model::load();
    let stack = Stack::open(Seed::Clean);
    let mut expected = model.clean_strip();
    stack.assert_shell_counts(&expected);
    let carrier = model.site("auth-05");
    let carried = model.site("sec-07");
    let (path, line) = (
        carrier["path"].as_str().unwrap().to_string(),
        carrier["line"].as_u64().unwrap(),
    );
    assert_eq!(
        (
            carried["path"].as_str().unwrap(),
            carried["line"].as_u64().unwrap()
        ),
        (path.as_str(), line)
    );
    let place = format!("{path}:{line}");
    let carrier_rule = carrier["rule_id"].as_str().unwrap();
    let carried_rule = carried["rule_id"].as_str().unwrap();

    // The carrier's sub-group: the carrier row has the "+1" chip.
    let (cat, rule_node, sub, rows) = node_path_of(&stack, carrier_rule, &path, line);
    open_subgroup(&stack, &cat, &rule_node, &sub, rows);
    stack.wait_for(
        "the also-match chip on the carrier",
        &format!(
            "T.has('.site-row .mark-also', '+1 also match') && T.has('.site-row .col-loc', {})",
            support::js_str(&place)
        ),
    );
    // Open the carrier: the pane lists the rule it carries.
    stack.click(".site-row .col-loc", &place);
    stack.wait_for(
        "the pane of the carrier",
        "T.has('.site-detail .site-detail-label', 'Also matches at this place')",
    );
    assert_eq!(stack.js("T.count('.site-detail-carried-rule')"), 1);
    assert!(stack
        .text(".site-detail-carried-rule")
        .contains(carried_rule));

    // Decide the place: Confirm needs a reason, and the sentence names both rules.
    stack.click(".site-detail-actions .pane-dispose", "Confirmed");
    stack.wait_for("the place prompt", "T.count('.batch-sentence') === 1");
    let sentence = stack.text(".batch-sentence");
    assert!(
        sentence.contains("This writes 2 rule records at this place")
            && sentence.contains(carrier_rule)
            && sentence.contains(carried_rule),
        "{sentence}"
    );
    let reason = "one request field is trusted and a fixed seed rides along with it";
    stack.type_into(".queue-reason-prompt .queue-reason-input", "", reason);
    stack.click(".queue-reason-prompt .queue-prompt-commit", "");
    expected.shift(None, "confirmed");
    expected.shift(None, "confirmed");
    stack.assert_shell_counts(&expected);

    // The decisions file holds the place's node record and one site record for each rule.
    let decisions = stack.store("decisions");
    let records = decisions["decisions"].as_array().unwrap();
    let node = records
        .iter()
        .rev()
        .find(|d| d["scope"].get("node").is_some())
        .expect("a node record")
        .clone();
    assert!(
        node["scope"]["node"]
            .as_str()
            .unwrap()
            .starts_with("place:"),
        "{node}"
    );
    assert_eq!(node["applies_to"].as_array().unwrap().len(), 2, "{node}");
    assert_eq!(node["reason"], reason);
    let inherited: Vec<&Value> = records
        .iter()
        .filter(|d| d["inherited_from"] == node["id"])
        .collect();
    assert_eq!(inherited.len(), 2, "one record for each rule");

    // The carried row, under its own sub-group, reads the decision as inherited.
    let (cat2, rule_node2, sub2, rows2) = node_path_of(&stack, carried_rule, &path, line);
    open_subgroup(&stack, &cat2, &rule_node2, &sub2, rows2);
    let carried_place = format!("{}:{}", carried["path"].as_str().unwrap(), carried["line"]);
    stack.wait_for(
        "the carried row's inherited decision",
        &format!(
            "T.has('.site-row.row-carried', {})",
            support::js_str(&carried_place)
        ),
    );
    // The group was closed when the decision was written; opening it reads it again, so wait for
    // the row to show the decision (the stale rows are kept until the page arrives).
    stack.wait_for(
        "the carried row to read the decision",
        "T.has('.site-row.row-carried .col-dec', 'inherited')",
    );
    let carried_row = stack.js_string(
        "(document.querySelector('.site-row.row-carried .col-dec')||{textContent:''}).textContent",
    );
    assert!(
        carried_row.contains("Confirmed") && carried_row.contains("inherited"),
        "{carried_row}"
    );
    assert!(stack
        .text(".site-row.row-carried .carried-pointer")
        .contains("carried by"));

    // The gate accepts the package with the carried pair, and the machine file names the carrier.
    let zip_bytes = export_zip(&stack);
    {
        use std::io::Read;
        let mut outer = zip::ZipArchive::new(std::io::Cursor::new(&zip_bytes)).unwrap();
        let mut data = String::new();
        outer
            .by_name("json/inspection.json")
            .unwrap()
            .read_to_string(&mut data)
            .unwrap();
        let findings: Value = serde_json::from_str(&data).unwrap();
        let rows = findings["findings"].as_array().unwrap();
        let at: Vec<&Value> = rows
            .iter()
            .filter(|r| r["path"] == path.as_str() && r["line"] == line)
            .collect();
        assert_eq!(at.len(), 2, "both rows stay");
        assert_eq!(
            at.iter().filter(|r| r["carried_by"] != "").count(),
            1,
            "one row is carried"
        );
    }

    // Decide the carried rule alone: it wins for that key, the carrier keeps the place's decision.
    stack.click(".site-row.row-carried .col-loc", "");
    stack.wait_for(
        "the pane of the carried row",
        "T.has('.site-detail .site-detail-carried-by', 'Carried by')",
    );
    stack.click(".site-detail-actions .pane-dispose", "False positive");
    stack.wait_for("the reason prompt", "T.count('.queue-reason-prompt') === 1");
    let own = "the seed is a test value, not a credential";
    stack.type_into(".queue-reason-prompt .queue-reason-input", "", own);
    stack.click(".queue-reason-prompt .queue-prompt-commit", "");
    expected.shift(Some("confirmed"), "false_positive");
    stack.assert_shell_counts(&expected);
    stack.wait_for(
        "the carried row reads its own decision",
        "(document.querySelector('.site-row.row-carried .col-dec')||{textContent:''}).textContent.includes('False positive')",
    );
    let after = stack.js_string(
        "(document.querySelector('.site-row.row-carried .col-dec')||{textContent:''}).textContent",
    );
    assert!(!after.contains("inherited"), "{after}");
    let decisions = stack.store("decisions");
    let last = decisions["decisions"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(last["state"], "false_positive", "{last}");
    assert!(last["inherited_from"].is_null(), "{last}");
    assert_eq!(last["reason"], own);
    stack.assert_no_model_calls();
}

#[test]
fn open_returns_only_after_the_first_tree_read_has_landed() {
    // The proxy holds the tree read for a while. A test that marks the request log right after
    // open must not see that boot read arrive as its own request.
    let stack = Stack::open_holding(
        Seed::Base,
        "/review/tree",
        std::time::Duration::from_millis(1500),
    );
    let tree_reads = stack
        .requests()
        .iter()
        .filter(|r| r.method == "GET" && r.path().ends_with("/review/tree"))
        .count();
    // The base seed holds rows, so the app reads the tree twice at boot: once for the export gate
    // panel and once for the tree lane. A third read is a duplicate and fails here.
    assert_eq!(
        tree_reads,
        2,
        "open returns after exactly the two boot tree reads: {:?}",
        stack.requests()
    );
    let opened = stack.mark();
    // Two seconds of the page's own frames (120 at 60 a second): a boot read that was going to
    // land late has that long to show itself, and a loaded machine draws fewer frames a second.
    stack.wait_frames(120);
    assert_eq!(
        stack.requests_since(opened),
        vec![],
        "a boot read landed after open returned"
    );
}

#[test]
fn a_click_survives_the_target_being_redrawn_under_it() {
    let stack = Stack::open(Seed::Base);
    // Between the find and the press, the page replaces the node, as a re-render does.
    stack.click_with(support::ESCALATED_CHIP, "", |s| {
        assert!(s.js_bool(
            "(() => { const e = document.querySelector('[data-t-click]'); \
             e.replaceWith(e.cloneNode(true)); return true; })()"
        ));
    });
    stack.wait_text(".review-queue-budget", "Budget");
}

#[test]
fn a_click_survives_the_target_being_redrawn_before_it_is_found() {
    let stack = Stack::open(Seed::Base);
    // The app re-draws the node as soon as it is marked, before Chrome looks the mark up: the
    // copy has no mark, so Chrome finds nothing. Nothing was pressed yet: it is marked again.
    assert!(stack.js_bool(
        "(() => { window.tSwapped = 0; const seen = new MutationObserver(() => { \
           const e = document.querySelector('[data-t-click]'); if (!e) return; \
           seen.disconnect(); const copy = e.cloneNode(true); \
           copy.removeAttribute('data-t-click'); e.replaceWith(copy); window.tSwapped += 1; }); \
         seen.observe(document.body, { subtree: true, attributeFilter: ['data-t-click'] }); \
         return true; })()"
    ));
    stack.click(support::ESCALATED_CHIP, "");
    assert_eq!(stack.js("window.tSwapped").as_u64(), Some(1));
    stack.wait_text(".review-queue-budget", "Budget");
}

#[test]
fn a_press_that_lands_off_its_target_is_pressed_again() {
    let stack = Stack::open(Seed::Base);
    // While the press is down, something covers the page (a re-draw moves what is under the
    // pointer between the press and its release, #917): the release lands on the cover and the
    // click on the page around both, which nothing listens on, and the cover goes. The tab never
    // got the click, so it is pressed again.
    stack.click_with(support::ESCALATED_CHIP, "", |s| {
        assert!(s.js_bool(
            "(() => { document.addEventListener('pointerdown', () => { \
               const c = document.createElement('div'); c.id = 't-cover'; \
               c.style.cssText = 'position:fixed;inset:0;z-index:2147483647;'; \
               document.body.appendChild(c); \
               document.addEventListener('click', () => c.remove(), { once: true }); \
             }, { capture: true, once: true }); return true; })()"
        ));
    });
    stack.wait_reads("the cover to be gone", "T.count('#t-cover')", 0);
    stack.wait_text(".review-queue-budget", "Budget");
}

#[test]
fn a_press_on_the_redrawn_target_counts_and_is_not_pressed_again() {
    let stack = Stack::open(Seed::Base);
    // Between the find and the press, the app re-draws the tab: the pointer's arrival swaps the
    // marked node for a copy (the same element to the app, so the press on it acts). The copy had
    // the press, so the tab must not be pressed a second time.
    stack.click_with(support::ESCALATED_CHIP, "", |s| {
        assert!(s.js_bool(
            "(() => { window.tPresses = 0; window.tSwapped = false; \
             document.addEventListener('click', (ev) => { \
               if (ev.target.closest && ev.target.closest('[data-chip]')) window.tPresses += 1; \
             }, { capture: true }); \
             document.addEventListener('mousemove', () => { \
               const e = document.querySelector('[data-t-click]'); \
               if (!e) return; \
               const copy = e.cloneNode(true); copy.removeAttribute('data-t-click'); \
               e.replaceWith(copy); window.tSwapped = true; \
             }, { capture: true, once: true }); return true; })()"
        ));
    });
    assert!(
        stack.js_bool("window.tSwapped === true"),
        "the tab was not re-drawn"
    );
    stack.wait_text(".review-queue-budget", "Budget");
    assert_eq!(
        stack.js("window.tPresses").as_u64(),
        Some(1),
        "the re-drawn tab was pressed again"
    );
}

#[test]
#[should_panic(expected = "a control that acts")]
fn a_press_that_lands_on_another_control_fails_the_test() {
    let stack = Stack::open(Seed::Base);
    // Between the find and the press, another control moves under the pointer and takes the
    // press. The app may have acted on it, so the test cannot go on: it fails, naming the control,
    // instead of pressing the tab again.
    stack.click_with(support::ESCALATED_CHIP, "", |s| {
        assert!(s.js_bool(
            "(() => { const b = document.createElement('button'); b.id = 't-decoy'; \
             b.textContent = 'Decoy'; \
             b.style.cssText = 'position:fixed;inset:0;z-index:2147483647;'; \
             b.addEventListener('click', () => b.remove()); \
             document.body.appendChild(b); return true; })()"
        ));
    });
}

/// Put two rows on top of the page, each with a Tick button of the same kind, label and class,
/// as the outlier tick boxes and the per-card Prev and Next buttons are. `keyed` gives each row an
/// id, as the app does; without one the rows differ only by their text (a file and line). With
/// `aside`, the second row's Tick sits further right, and the row itself listens for clicks (the
/// liveview's own mark, `data-dioxus-id`), as a site row does.
fn add_twin_rows(stack: &Stack, keyed: bool, aside: bool) {
    assert!(stack.js_bool(&format!(
        "(() => {{ const keyed = {keyed}, aside = {aside}; \
         const box = document.createElement('div'); box.id = 't-rows'; \
         box.style.cssText = 'position:fixed;top:120px;left:120px;width:420px;\
           z-index:2147483647;background:#fff;'; \
         for (const [n, place] of [[1, 'src/a.rs:10'], [2, 'src/b.rs:20']]) {{ \
           const row = document.createElement('div'); row.className = 't-row'; \
           if (keyed) row.id = 't-row-' + n; \
           row.style.cssText = 'display:flex;height:40px;align-items:center;'; \
           const tick = document.createElement('button'); tick.className = 't-twin'; \
           tick.textContent = 'Tick'; \
           tick.addEventListener('click', () => {{ window.tTicked = n; }}); \
           const where = document.createElement('span'); where.textContent = place; \
           if (aside && n === 2) {{ \
             where.style.cssText = 'display:inline-block;width:240px;'; row.append(where, tick); \
             row.setAttribute('data-dioxus-id', '9999'); \
             row.addEventListener('click', () => {{ window.tRowPressed = n; }}); \
           }} else {{ row.append(tick, where); }} \
           box.appendChild(row); \
         }} \
         document.body.appendChild(box); return true; }})()"
    )));
}

/// Remove the first twin row when the pointer arrives, so the second slides under it.
fn remove_the_first_row_on_arrival(stack: &Stack) {
    assert!(stack.js_bool(
        "(() => { document.addEventListener('mousemove', () => { \
           const row = document.querySelector('#t-rows .t-row'); \
           if (row) row.remove(); \
         }, { capture: true, once: true }); return true; })()"
    ));
}

#[test]
#[should_panic(expected = "a control that acts")]
fn a_press_on_a_twin_in_another_row_fails_the_test() {
    let stack = Stack::open(Seed::Base);
    // Between the find and the press, the target's row is removed (a poll re-drew the list) and
    // the next row's Tick slides under the pointer. It is the same kind of control with the same
    // label, but in another row: ticking it acts on the wrong row, so the test cannot go on.
    add_twin_rows(&stack, true, false);
    stack.click_with("#t-rows .t-twin", "", remove_the_first_row_on_arrival);
}

#[test]
#[should_panic(expected = "a control that acts")]
fn a_press_on_a_twin_in_another_row_with_no_id_fails_the_test() {
    let stack = Stack::open(Seed::Base);
    // As above, with rows the app gives no id: the rows' own text (a file and line) tells them
    // apart.
    add_twin_rows(&stack, false, false);
    stack.click_with("#t-rows .t-twin", "", remove_the_first_row_on_arrival);
}

#[test]
#[should_panic(expected = "a node the app listens on")]
fn a_press_inside_another_row_that_listens_fails_the_test() {
    let stack = Stack::open(Seed::Base);
    // The liveview marks each node it listens on, as it does a tree node's click handler.
    stack.wait_for(
        "the liveview's mark on the nodes it listens on",
        "!!document.querySelector('.tree-node[data-dioxus-id]')",
    );
    // Between the find and the press, the target's row is removed and the press lands on the
    // next row's text. Nothing there is a control, but the row has a click handler (a site row
    // focuses its site): the app may have acted on it, so the test cannot go on.
    add_twin_rows(&stack, true, true);
    stack.click_with("#t-rows .t-twin", "", remove_the_first_row_on_arrival);
}
