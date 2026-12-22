use super::*;
use crate::cockpit::tree::{FOCUSED_ROW_SELECTOR, TREE_REGION_ID};
use crate::style::GLOBAL_CSS;
use camerata_ui_core::test_support::review_fixtures::{dataset_30k, dataset_base};
use camerata_ui_core::tree::shell::{NOT_GROUP_REVIEWED, NO_INSPECTION};
use camerata_ui_core::tree::{counts_line, from_dom_token};

fn page(id: &str) -> String {
    render(id).replace(GLOBAL_CSS, "")
}

/// Every value of `attr="..."` in `html`.
fn attr_values<'a>(html: &'a str, attr: &str) -> Vec<&'a str> {
    let needle = format!("{attr}=\"");
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find(&needle) {
        let after = &rest[at + needle.len()..];
        let end = after.find('"').unwrap_or(after.len());
        out.push(&after[..end]);
        rest = &after[end..];
    }
    out
}

#[test]
fn every_tree_state_renders_with_no_em_dash_and_no_raw_nul() {
    assert_eq!(states().len(), 12, "every tree state is built");
    for (id, render) in states() {
        let html = render().replace(GLOBAL_CSS, "");
        assert!(!html.contains('\u{2014}'), "{id} has an em dash");
        assert!(!html.contains('\0'), "{id} has a raw NUL");
        assert!(html.contains("tree-lane"), "{id}");
    }
}

#[test]
fn a_rendered_tree_page_has_no_raw_nul_and_each_key_round_trips_from_the_attribute() {
    let ds = dataset_base();
    let html = page("tree/markers");
    assert!(!html.contains('\0'), "no raw NUL anywhere in the page");
    let tokens = attr_values(&html, "data-site");
    assert!(tokens.len() > 20, "{} site rows", tokens.len());
    for token in &tokens {
        assert!(
            token.chars().all(|c| c.is_ascii_hexdigit()),
            "the attribute is a plain token: {token}"
        );
        let key = from_dom_token(token).unwrap_or_else(|| panic!("{token} did not decode"));
        assert!(key.contains('\0'), "decoded back to a real NUL key");
        assert!(ds.row(&key).is_some(), "the key names a site of the run");
    }
    // Element ids built from a key use the same token.
    for id in attr_values(&html, "id")
        .iter()
        .filter(|i| i.starts_with("site-"))
    {
        assert!(from_dom_token(&id["site-".len()..]).is_some(), "{id}");
    }
}

#[test]
fn tree_markers_draws_every_chip_the_indentation_and_the_counts_line() {
    let html = page("tree/markers");
    for class in [
        "mark-held",
        "mark-esc",
        "mark-outlier",
        "mark-new",
        "mark-stale",
        "mark-moved",
        "mark-dup",
        "mark-edited",
    ] {
        assert!(
            html.contains(&format!("class=\"{class}")) || html.contains(&format!("{class} ")),
            "no {class} chip on the markers page"
        );
    }
    // Category, rule and sub-group are three levels of group header (the table indents them).
    for level in 1..=3 {
        assert!(
            html.contains(&format!("aria-level=\"{level}\"")),
            "no group header at level {level}"
        );
    }
    // The counts line of a node: its sites, then its escalations, outliers and decisions.
    let ds = dataset_base();
    let some_node = ds
        .tree
        .nodes
        .iter()
        .find(|n| n.counts.escalated > 0)
        .unwrap();
    let line = counts_line(&some_node.counts);
    // The terms appear as separate spans, so look for each term.
    for term in line.split(" \u{b7} ") {
        assert!(html.contains(term), "no `{term}` in the page");
    }
    assert!(html.contains("count-amber"), "an escalation shows amber");
    assert!(html.contains("count-orange"), "an outlier shows orange");
    // The ticked outlier's checkbox is checked.
    assert!(html.contains("checked"), "{}", "an outlier is ticked");
    assert!(html.contains("pane-keys armed"), "the keys are armed");
}

/// #1587: the page holds all 30,000 findings, says so in one line, offers no control to load
/// more, and draws only the lines around the viewport.
#[test]
fn tree_30k_holds_every_finding_and_draws_only_the_lines_around_the_viewport() {
    use camerata_ui_core::tree::state::TreeIndex;
    let ds = dataset_30k();
    let html = page("tree/30k");
    let line = camerata_ui_core::tree::feed::findings(ds.rows.len());
    assert!(html.contains(&line), "{line}");
    assert!(!html.contains("Show next"), "nothing is left to load");
    let rows = html.matches("class=\"site-row").count();
    assert!(
        (5..=60).contains(&rows),
        "one screenful of sites, got {rows}"
    );
    // Every one of the set's 59 top-level categories has its line, drawn or not, and so has every
    // row of the open sub-group: the grid tells a screen reader how many lines there are.
    let categories = ds
        .tree
        .nodes
        .iter()
        .filter(|n| n.level == camerata_api_types::review_view::TreeLevel::Category)
        .count();
    assert_eq!(categories, 59);
    let index = TreeIndex::new(&ds.tree);
    let biggest = index
        .roots()
        .flat_map(|r| index.subgroups_under(&r.id))
        .filter_map(|s| index.node(&s).map(|n| n.counts.sites))
        .max()
        .unwrap();
    assert!(biggest > 500, "more than one page: {biggest}");
    let lines: usize = html
        .split("aria-rowcount=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .and_then(|n| n.parse().ok())
        .expect("the grid names its lines");
    assert!(
        lines >= categories + biggest,
        "{lines} lines for {categories} categories and {biggest} sites"
    );
    assert!(ds.tree.nodes.len() > 2_800);
    // The table never renders a closed node's children.
    let node_rows = html.matches("class=\"tree-node").count();
    assert!(node_rows < 100, "{node_rows} node rows on the page");
}

/// #1587: while pages come in the lane says how far it is, Export CSV says what it waits for, and
/// a group that could not be read is named with Retry, never passed over.
#[test]
fn the_loading_page_and_the_failed_page_say_so() {
    let loading = page("tree/loading-rest");
    assert!(loading.contains("review-feed-progress"), "still loading");
    assert!(loading.contains("Loaded 500 of "), "how far");
    assert!(
        loading.contains("Loading the rest first"),
        "the export waits"
    );
    assert!(!loading.contains("review-feed-failed"));

    let failed = page("tree/read-failed");
    assert!(failed.contains("could not be read"), "the failure is named");
    assert!(failed.contains("review-feed-retry"), "with Retry");
    assert!(
        !failed.contains("review-feed-progress"),
        "nothing is on its way"
    );
}

#[test]
fn tree_node_prompt_says_how_many_records_and_what_is_left_out() {
    let html = page("tree/node-prompt");
    assert!(html.contains("This writes "), "{html}");
    assert!(html.contains(" site records."));
    assert!(
        html.contains("excluded unless you tick"),
        "outliers are named"
    );
    assert!(html.contains("held row"), "held rows are named");
    assert!(html.contains("queue-reason-prompt"));
    assert!(html.contains("Commit"));
    assert!(html.contains("Keys are off while you type"));
    assert!(html.contains("(required)"));
}

#[test]
fn tree_node_decided_shows_the_decision_the_undo_bar_and_new_since() {
    let html = page("tree/node-decided");
    assert!(
        html.contains(" rows confirmed.") || html.contains("rows confirmed."),
        "{html}"
    );
    assert!(html.contains("pane-undo"));
    assert!(html.contains("Undo"));
    assert!(
        html.contains("new since"),
        "a member the decision did not cover"
    );
    assert!(
        html.contains("inherited"),
        "a site that took its group's decision"
    );
    assert!(
        html.contains("sites covered"),
        "the node's own decision line"
    );
}

#[test]
fn the_undo_bar_sits_above_both_columns_and_sticks_so_a_narrow_window_cannot_bury_it() {
    for id in ["tree/node-decided", "tree/narrow"] {
        let html = page(id);
        let Some(bar) = html.find("pane-undo\"") else {
            continue;
        };
        let lane = html.find("class=\"tree-lane").expect("the lane");
        assert!(
            bar < lane,
            "{id}: the undo bar is drawn before the lane, not inside the right column that drops under the table at 1000"
        );
        let dock = html.find("tree-undo-dock").expect("the dock");
        assert!(dock < bar, "{id}: the bar is inside the dock");
    }
    let html = page("tree/node-decided");
    assert!(
        html.contains("pane-undo"),
        "node-decided shows the five second undo"
    );
    let rule = GLOBAL_CSS
        .split('}')
        .find(|r| r.contains(".tree-undo-dock"))
        .expect("a rule for the dock");
    assert!(rule.contains("position: sticky"), "{rule}");
}

#[test]
fn the_decision_cell_is_not_cut_by_the_stylesheet_and_has_the_room_for_its_word() {
    // "Confirmed" over "inherited" must read whole: a pattern decision that clips to "Confirmed
    // i" looks like the reviewer's own.
    let rule = |sel: &str| -> String {
        GLOBAL_CSS
            .split('}')
            .find(|r| r.contains(sel))
            .unwrap_or_else(|| panic!("no rule for {sel}"))
            .to_string()
    };
    let cell = rule(".site-row .col-dec");
    // The cell wraps between words (a second line shows) and never ends in an ellipsis.
    assert!(cell.contains("white-space: normal"), "{cell}");
    assert!(cell.contains("overflow-wrap: break-word"), "{cell}");
    assert!(cell.contains("word-break: normal"), "{cell}");
    assert!(!cell.contains("ellipsis"), "{cell}");
    assert!(rule(".dec-inherited").contains("display: block"));
    // Stage 1 values read whole at 1440 ("Y medium", not "Y medi..."; wave 14 nit 2).
    assert!(rule(".site-row .col-s1 { white-space: normal").contains("normal"));

    let html = page("tree/markers");
    // #1137: eight columns have the pixel width their content needs; File:line and Headline have none (they take
    // what the box has left, so an ordinary headline has two lines at 1440 and more room in a wider
    // box). Read the header cells in order: the three hidden group columns are not drawn, then the
    // tick, Markers, Severity, Kind, File:line, Headline, Stage 1, Stage 2, Decision and Ask.
    let head = html
        .split("<thead>")
        .nth(1)
        .and_then(|h| h.split("</thead>").next())
        .unwrap();
    let widths: Vec<Option<u32>> = head
        .split("<th ")
        .skip(1)
        .map(|c| {
            c.split("min-width: ")
                .nth(1)?
                .split("px")
                .next()?
                .parse()
                .ok()
        })
        .collect();
    assert_eq!(widths.len(), 10, "ten drawn columns: {widths:?}");
    assert_eq!(widths[4], None, "File:line takes room: {widths:?}");
    assert_eq!(widths[5], None, "Headline takes the room left: {widths:?}");
    let fixed: Vec<u32> = widths.iter().flatten().copied().collect();
    assert_eq!(fixed.len(), 8, "the other eight have a width: {widths:?}");
    // The table's own minimum is read from the stylesheet: it holds the eight fixed columns and at
    // least 67px of File:line and 67px of Headline (its header), and it is no wider than the Tree lane has beside its pane at 1280
    // with classic scrollbars (686 less 15px), so the table does not scroll sideways from there.
    let min_width: u32 = rule(".review-table table")
        .split("min-width: var(--review-min-width, ")
        .nth(1)
        .and_then(|t| t.split("px").next())
        .and_then(|t| t.trim().parse().ok())
        .expect("the table has a min-width in px");
    let sum = fixed.iter().sum::<u32>();
    assert!(
        min_width >= sum + 67 + 67,
        "the minimum ({min_width}) holds the fixed columns ({sum}) and 67px of File:line and 67px of Headline"
    );
    assert!(
        min_width <= 671,
        "the minimum ({min_width}) fits the lane at 1280 with classic scrollbars"
    );
    // Decision holds "Unresolved" whole; Markers hold a chip whole; Kind holds "Unspecified" (the
    // widest chip word, with the table's 3px chip padding); Severity and the Stage columns hold their
    // headers; Stage 1 holds "N medium" on one line; Ask holds its button.
    assert!(
        widths[8] >= Some(74),
        "Decision holds its words whole: {widths:?}"
    );
    assert!(widths[1] >= Some(84), "a chip reads whole: {widths:?}");
    assert!(widths[3] >= Some(90), "Kind holds Unspecified: {widths:?}");
    assert!(
        widths[2] >= Some(72) && widths[6] >= Some(66) && widths[7] >= Some(66),
        "Severity and the Stage headers fit: {widths:?}"
    );
    assert_eq!(
        widths[6], widths[7],
        "Stage 1 and Stage 2 are equal: {widths:?}"
    );
    assert!(widths[9] >= Some(56), "the Ask button fits: {widths:?}");
    assert_eq!(
        html.matches("<thead>").count(),
        1,
        "one header for the whole table"
    );
}

#[test]
fn tree_markers_opens_the_node_carrying_the_markers_and_puts_it_near_the_top() {
    // The narrow page focuses a site, not a node: its row is the one the cursor is on.
    let narrow = page("tree/narrow");
    assert!(
        attr_values(&narrow, "class")
            .iter()
            .any(|c| c.starts_with("site-row") && c.split(' ').any(|w| w == "focused")),
        "the narrow page has a focused site row"
    );
    for id in ["tree/markers"] {
        let html = page(id);
        let head = html
            .find("class=\"tree-node focused\"")
            .unwrap_or_else(|| panic!("{id}: no focused node"));
        // Its sites are open: the focused node's header is followed by its rows before the next
        // node's header.
        let rest = &html[head + 10..];
        let next_node = rest.find("class=\"tree-node").unwrap_or(rest.len());
        let mine = &rest[..next_node];
        assert!(
            mine.contains("class=\"site-row"),
            "{id}: the focused node is open"
        );
        for chip in [
            "mark-held",
            "mark-stale",
            "mark-moved",
            "mark-outlier",
            "mark-esc",
        ] {
            assert!(mine.contains(chip), "{id}: the focused node shows {chip}");
        }
        // Near the top: a row is 30 to 45px, so twelve rows above it leave its own rows, and the
        // chips on them, inside the 1400px the screenshots are taken at.
        let rows_above = html[..head].matches("class=\"site-row").count();
        assert!(
            rows_above <= 12,
            "{id}: {rows_above} site rows sit above the focused node"
        );
    }
    // The live app scrolls the focused row into view; the selector names rows the tree draws.
    let html = page("tree/markers");
    for class in ["tree-node focused", "site-row"] {
        assert!(html.contains(class));
    }
    assert!(FOCUSED_ROW_SELECTOR.contains(".tree-node.focused"));
    assert!(FOCUSED_ROW_SELECTOR.contains(".site-row.focused"));
    assert!(FOCUSED_ROW_SELECTOR.contains(TREE_REGION_ID));
}

#[test]
fn tree_not_group_reviewed_says_so_and_shows_no_summary() {
    let html = page("tree/not-group-reviewed");
    assert!(html.contains(NOT_GROUP_REVIEWED));
    assert!(html.contains("review-note"));
    // The banner says there are no summaries; the node pane must not show one.
    assert!(html.contains("No summary for this node."), "{html}");
    assert!(
        !html.contains("Summary (model)"),
        "a model summary cannot exist when the group review did not run"
    );
}

#[test]
fn tree_empty_loading_and_error_are_the_three_states_of_the_left_column() {
    let empty = page("tree/empty");
    assert!(empty.contains(NO_INSPECTION), "{empty}");
    assert_eq!(
        empty.matches(NO_INSPECTION).count(),
        1,
        "the tree says it once; the shell leaves it to the lane"
    );
    assert!(!empty.contains("tree-region"), "nothing to move through");
    assert!(
        !empty.contains("Select a node or a site"),
        "the right pane is blank"
    );

    let loading = page("tree/loading");
    assert!(loading.contains("Loading the tree"));
    assert_eq!(
        loading.matches("tree-skel-row").count(),
        5,
        "five gray rows"
    );

    let error = page("tree/error");
    assert!(error.contains("review-banner"));
    assert!(error.contains("The tree request failed with status 500."));
    assert!(error.contains("Retry"));
}

#[test]
fn tree_narrow_stacks_the_pane_under_the_tree_with_a_site_focused() {
    let html = page("tree/narrow");
    assert!(html.contains("tree-lane narrow"), "{html}");
    // The site detail replaced the tree's read-only site pane (WO11c).
    assert!(html.contains("site-detail-head"), "a site is focused");
    assert!(html.contains("Include this outlier") || html.contains("Headline"));
}

#[test]
fn a_fully_decided_node_has_its_green_check_and_an_undecided_one_does_not() {
    let html = page("tree/node-decided");
    assert!(
        html.contains("tree-check"),
        "a fully decided node has its check"
    );
    // Counts only: a node with sites left undecided draws no check.
    let ds = dataset_base();
    let whole = ds
        .tree
        .nodes
        .iter()
        .filter(|n| camerata_ui_core::tree::is_fully_decided(&n.counts))
        .count();
    assert!(html.matches("tree-check").count() <= whole);
}

#[test]
fn a_decided_row_and_an_unresolved_row_read_differently() {
    let html = page("tree/node-decided");
    assert!(html.contains("dec-decided"));
    assert!(html.contains("dec-unresolved"));
}

/// The review tables' widths are sized for Inter (and the Mac's SF, which draws about the same).
/// Where neither is installed and DejaVu Sans is (the pinned Linux test image), the text falls back
/// to DejaVu faces scaled to Inter's widths, before `system-ui`, so a column holds the same words
/// there (#1137). The Mac has no DejaVu, so it skips the face and draws as before.
#[test]
fn without_inter_the_text_falls_back_to_dejavu_scaled_to_inter_before_system_ui() {
    // Read the rules only: a comment that names a font must not count as the rule naming it.
    let css: String = GLOBAL_CSS
        .split("/*")
        .enumerate()
        .map(|(i, part)| {
            if i == 0 {
                part
            } else {
                part.split_once("*/").map_or("", |(_, rest)| rest)
            }
        })
        .collect();
    let faces: Vec<&str> = css
        .split("@font-face")
        .skip(1)
        .map(|f| f.split('}').next().unwrap_or(""))
        .filter(|f| f.contains("\"Camerata Sans Fallback\""))
        .collect();
    for local in ["local(\"DejaVu Sans\")", "local(\"DejaVu Sans Bold\")"] {
        let face = faces
            .iter()
            .find(|f| f.contains(local))
            .unwrap_or_else(|| panic!("no fallback face reads {local}: {faces:?}"));
        assert!(face.contains("size-adjust:"), "{local} is scaled: {face}");
    }
    let order = |rule: &str, names: &[&str]| {
        let at: Vec<usize> = names
            .iter()
            .map(|n| {
                rule.find(n)
                    .unwrap_or_else(|| panic!("{n} is not in {rule}"))
            })
            .collect();
        assert!(
            at.windows(2).all(|w| w[0] < w[1]),
            "{names:?} in that order: {rule}"
        );
    };
    let body = css
        .split('}')
        .find(|r| r.contains("font-family: \"Inter\""))
        .expect("the body font");
    order(
        body,
        &["\"Inter\"", "\"Camerata Sans Fallback\"", "system-ui"],
    );
    // A button does not inherit the page's font (Chrome gives it system-ui): the review table's
    // buttons name SF first, then the fallback, then system-ui.
    let button = css
        .split('}')
        .find(|r| r.contains(".review-table button"))
        .expect("a rule for the review table's buttons");
    order(
        button,
        &["-apple-system", "\"Camerata Sans Fallback\"", "system-ui"],
    );
}
