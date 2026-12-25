//! #1137, round 2: the review table's bounded reading, its keys after a decision, the jump into a
//! collapsed group under another tab, the row click after the tabs, and Enter on a toolbar
//! button, clicked through in a real browser. The scale test reads a Tree of 10,000 more sites.

use std::time::{Duration, Instant};

use super::support::{self, Seed, Stack};
use super::{node_path_of, open_subgroup, place_of, token, Model};

#[allow(non_upper_case_globals)]
impl Seed {
    /// The base project and 10,000 generated sites in 40 rules (`seed-review --variant scale`).
    pub const Scale: Seed = Seed::variant("scale");
}

/// How long the scale Tree has to load, open a group, search, switch a tab and take twenty key
/// presses. Generous for a loaded machine; a read that is not bounded takes far longer.
const SCALE_BUDGET: Duration = Duration::from_secs(420);

/// What the work after the load (open a group, search, a tab, twenty Down presses) may take.
///
/// Measured at 11.5 s on a loaded machine; the budget is about three times that.
const AFTER_LOAD_BUDGET: Duration = Duration::from_secs(35);

fn shown_line(stack: &Stack) -> String {
    stack.js_string("(document.querySelector('.review-shown') || {textContent: ''}).textContent")
}

/// The number before " of " in "N of M rows shown".
fn shown_of(line: &str) -> (u64, u64) {
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let (a, rest) = line.split_once(" of ").expect("N of M rows shown");
    let (b, _) = rest.split_once(" rows").expect("rows shown");
    (digits(a).parse().unwrap(), digits(b).parse().unwrap())
}

#[test]
fn the_tree_at_ten_thousand_more_sites_loads_says_its_size_and_answers_keys() {
    let started = Instant::now();
    let stack = Stack::open_streaming(Seed::Scale);
    // The lane reads about 10,000 sites through three readers: wait on it as long as the budget
    // allows, saying how far it got (the page's own lane line) if it does not finish.
    while started.elapsed() < SCALE_BUDGET
        && !stack
            .js_bool("T.count('.review-feed-progress') === 0 && T.count('.review-table') === 1")
    {
        std::thread::sleep(Duration::from_millis(500));
    }
    eprintln!("scale lane finished reading after {:?}", started.elapsed());
    stack.wait_for(
        "the lane finished reading and says its size",
        "T.count('.review-feed-progress') === 0 && T.count('.review-table') === 1 \
         && /rows shown/.test((document.querySelector('.review-shown')||{textContent:''}).textContent)",
    );
    let after_load = Instant::now();
    let (shown, loaded) = shown_of(&shown_line(&stack));
    assert!(
        loaded >= 10_000,
        "{loaded} rows read, expected 10,000 or more"
    );
    assert_eq!(shown, loaded, "the All tab shows every row read");
    // A group opens.
    stack.click(".chorale-group-toggle", "");
    stack.wait_for(
        "a level 2 header after the first group opened",
        "T.count('tr.chorale-group-header[aria-level=\"2\"]') >= 1",
    );
    // And the area with the most rules, so there are more than twenty stops.
    let tree = support::get_json(&format!("{}/review/tree", stack.api));
    let nodes = tree["nodes"].as_array().expect("nodes");
    let rules_in = |area: &serde_json::Value| {
        let under = nodes.iter().filter(|n| n["parent"] == area["id"]);
        under.count()
    };
    let areas = nodes.iter().filter(|n| n["level"] == "category");
    let most = areas.max_by_key(|n| rules_in(n)).expect("an area");
    assert!(rules_in(most) > 15, "{}", rules_in(most));
    let id = most["id"].as_str().expect("an id");
    let header = format!("tr:has(.tree-node[data-node=\"{}\"])", token(id));
    stack.click(&format!("{header} .chorale-group-toggle"), "");
    stack.wait_for("its rules", "T.count('.tree-node') > 21");
    // Search narrows.
    stack.type_into(".review-search", "", "file042");
    stack.wait_for(
        "the search narrowed the table",
        &format!("/^[0-9,]+ of [0-9,]+ rows shown/.test(document.querySelector('.review-shown').textContent) && parseInt(document.querySelector('.review-shown').textContent.replace(/,/g, ''), 10) < {loaded}"),
    );
    stack.type_into(".review-search", "", "");
    // One tab narrows.
    stack.click("[data-tab=\"confirmed\"]", "");
    stack.wait_for(
        "the Confirmed tab narrowed the table",
        &format!("parseInt(document.querySelector('.review-shown').textContent.replace(/,/g, ''), 10) < {loaded}"),
    );
    stack.click("[data-tab=\"all\"]", "");
    stack.wait_for(
        "every row again on the All tab",
        &format!("parseInt(document.querySelector('.review-shown').textContent.replace(/,/g, ''), 10) === {loaded}"),
    );
    // Twenty stops below the first need more than twenty rows. The generated sites use the first
    // rules of the library, so how many rules the first group holds changes with the library:
    // open one more group at a time until there are enough.
    let stop_count = "[...document.querySelectorAll('.review-table tr')].filter(tr => tr.querySelector('.tree-node') || tr.classList.contains('site-row')).length";
    let closed = "[...document.querySelectorAll('tr.chorale-group-header[aria-level=\"1\"] .chorale-group-toggle[aria-expanded=\"false\"]')]";
    loop {
        // read at once: every pass starts after a wait that saw the rows drawn.
        let stops = stack.js(stop_count).as_u64().expect("a number of stops");
        if stops > 20 {
            break;
        }
        stack.wait_for("one more group to open", &format!("{closed}.length > 0"));
        stack.js(&format!("{closed}.at(-1).click()"));
        stack.wait_for(
            "the rows of one more group",
            &format!("{stop_count} > {stops}"),
        );
    }
    // A run of Down presses moves the cursor twenty stops.
    stack.click(".tree-node .tree-label", "");
    stack.wait_for(
        "the cursor on the first area and the keys to arm",
        "T.count('.tree-node.focused') === 1 && T.has('.pane-keys.armed', '')",
    );
    let stop_index = "(() => { const stops = [...document.querySelectorAll('.review-table tr')].filter(tr => tr.querySelector('.tree-node') || tr.classList.contains('site-row')); return stops.findIndex(tr => tr.querySelector('.tree-node.focused') || tr.classList.contains('focused')); })()";
    let begin = stack
        .js(stop_index)
        .as_i64()
        .expect("a stop with the cursor");
    for _ in 0..20 {
        stack.key("ArrowDown");
    }
    stack.wait_for(
        "the cursor twenty stops down",
        &format!("{stop_index} === {}", begin + 20),
    );
    eprintln!("scale: after the load, {:?}", after_load.elapsed());
    assert!(
        after_load.elapsed() < AFTER_LOAD_BUDGET,
        "opening a group, the search, a tab and twenty keys took {:?}",
        after_load.elapsed()
    );
    assert!(
        started.elapsed() < SCALE_BUDGET,
        "the scale Tree took {:?}",
        started.elapsed()
    );
}

#[test]
fn a_group_that_fails_its_first_read_is_named_and_retry_brings_it_in() {
    let stack = Stack::open_failing_once(Seed::Base, "/review/sites?");
    stack.wait_for(
        "the lane names the group it could not read",
        "/1 group could not be read/.test((document.querySelector('.review-feed-failed')||{textContent:''}).textContent)",
    );
    assert_eq!(stack.js("T.count('.review-feed-retry')").as_u64(), Some(1));
    stack.click(".review-feed-retry", "Retry");
    stack.wait_for(
        "the line gone and every group read",
        "T.count('.review-feed-failed') === 0 && T.count('.review-feed-progress') === 0",
    );
    // The group that failed is read: its rows are in the table once its place opens.
    let model = Model::load();
    let site = model.site("sql-02");
    let (cat, rule, sub, rows) = node_path_of(
        &stack,
        site["rule_id"].as_str().unwrap(),
        site["path"].as_str().unwrap(),
        site["line"].as_u64().unwrap(),
    );
    open_subgroup(&stack, &cat, &rule, &sub, rows);
    stack.wait_for(
        "the rows of the group that failed",
        &format!("T.count('.site-row') >= {rows}"),
    );
}

#[test]
fn after_confirming_a_row_on_the_unresolved_tab_down_goes_to_the_next_row_not_the_top() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    let site = model.site("sql-02");
    let (cat, rule, sub, rows) = node_path_of(
        &stack,
        site["rule_id"].as_str().unwrap(),
        site["path"].as_str().unwrap(),
        site["line"].as_u64().unwrap(),
    );
    open_subgroup(&stack, &cat, &rule, &sub, rows);
    stack.click("[data-tab=\"unresolved\"]", "");
    stack.wait_for("six unresolved rows", "T.count('.site-row') >= 6");
    // A table that scrolls: held to 220 px tall, with the cursor row near its end.
    stack.js("(() => { const t = document.querySelector('.review-table'); t.style.maxHeight = '220px'; t.style.overflow = 'auto'; return 1; })()");
    let places = stack
        .js_string("JSON.stringify(T.all('.site-row .col-loc').map(e => e.textContent.trim()))");
    let places: Vec<String> = serde_json::from_str(&places).unwrap();
    let at = places.len() - 3;
    // The row at `at` is the cursor; the one after it is where Down lands once it is gone.
    stack.click(".site-row .col-loc", &places[at]);
    stack.wait_for("the key scope armed", "T.has('.pane-keys.armed', '')");
    let scroll_top = |s: &Stack| {
        s.js("document.querySelector('.review-table').scrollTop")
            .as_f64()
            .unwrap_or(0.0)
    };
    let top_before = scroll_top(&stack);
    assert!(
        top_before > 20.0,
        "the table is scrolled down before the decision ({top_before})"
    );
    stack.key("c");
    stack.wait_for(
        "the confirmed row left the Unresolved tab",
        &format!(
            "!T.has('.site-row .col-loc', {})",
            support::js_str(&places[at])
        ),
    );
    // The decision itself left the scroll where it was, give or take a row.
    let top_after = scroll_top(&stack);
    assert!(
        top_after > 20.0 && (top_after - top_before).abs() < 80.0,
        "the decision moved the scroll from {top_before} to {top_after}"
    );
    stack.key("ArrowDown");
    stack.wait_for(
        "the cursor on the row after the confirmed one",
        &format!(
            "T.has('.site-row.focused .col-loc', {})",
            support::js_str(&places[at + 1])
        ),
    );
}

#[test]
fn a_row_still_opens_its_pane_after_confirmed_then_all() {
    let model = Model::load();
    let stack = Stack::open(Seed::Base);
    let site = model.site("sql-02");
    let place = place_of(&model, "sql-02");
    let (cat, rule, sub, rows) = node_path_of(
        &stack,
        site["rule_id"].as_str().unwrap(),
        site["path"].as_str().unwrap(),
        site["line"].as_u64().unwrap(),
    );
    open_subgroup(&stack, &cat, &rule, &sub, rows);
    stack.click("[data-tab=\"confirmed\"]", "");
    stack.wait_for(
        "the Confirmed tab active",
        "T.count('.review-tab.active[data-tab=\"confirmed\"]') === 1",
    );
    stack.click("[data-tab=\"all\"]", "");
    stack.wait_for(
        "every row back",
        &format!("T.has('.site-row .col-loc', {})", support::js_str(&place)),
    );
    stack.click(".site-row .col-loc", &place);
    stack.wait_for(
        "its pane open",
        &format!(
            "T.has('.site-detail .site-detail-where', {})",
            support::js_str(&place)
        ),
    );
}

#[test]
fn enter_on_a_tab_presses_the_tab_and_a_group_arrow_leaves_the_keys_working() {
    let stack = Stack::open(Seed::Base);
    // The cursor on a group (one click on its label), then a tab focused and Enter pressed.
    stack.click(".tree-node .tree-label", "");
    stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
    stack.js("document.querySelector('[data-tab=\"confirmed\"]').focus()");
    stack.key("Enter");
    stack.wait_for(
        "the Confirmed tab active and the group still closed",
        "T.count('.review-tab.active[data-tab=\"confirmed\"]') === 1 \
         && T.count('.chorale-group-toggle[aria-expanded=\"true\"]') === 0",
    );
    // Click a group's arrow, then Down, Right and C work on the cursor.
    stack.click("[data-tab=\"all\"]", "");
    stack.click(".chorale-group-toggle", "");
    stack.wait_for(
        "the group open",
        "T.count('.chorale-group-toggle[aria-expanded=\"true\"]') >= 1",
    );
    let focused = || {
        stack.js_string("(document.querySelector('.tree-node.focused')||{getAttribute:()=>''}).getAttribute('data-node')")
    };
    let at = focused();
    stack.key("ArrowDown");
    stack.wait_for(
        "the cursor moved on Down",
        &format!("(document.querySelector('.tree-node.focused')||{{getAttribute:()=>''}}).getAttribute('data-node') !== {}", support::js_str(&at)),
    );
    let at = focused();
    stack.key("ArrowRight");
    stack.wait_for(
        "Right opened the node under the cursor",
        &format!("T.count('tr:has(.tree-node[data-node={}]) .chorale-group-toggle[aria-expanded=\"true\"]') === 1", support::js_str(&at)),
    );
    stack.key("c");
    stack.wait_for(
        "the batch prompt for the node",
        "T.count('.batch-sentence, .batch-read') >= 1",
    );
}

#[allow(non_upper_case_globals)]
impl Seed {
    /// The base project with the order lookup finding `sql-02` merged into `sec-01`, a finding
    /// of another rule in another group.
    pub const MergedAcross: Seed = Seed::variant("base").then(merge_across_groups);
}

/// The site key of the fixture site `id`, read from the server's own sites route.
fn key_of_site(project: &support::SeededProject, id: &str) -> String {
    let run: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(support::fixture_dir().join("run.json")).unwrap(),
    )
    .unwrap();
    let site = run["sites"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id)
        .unwrap();
    let (rule, path, line) = (
        site["rule_id"].as_str().unwrap(),
        site["path"].as_str().unwrap(),
        site["line"].as_u64().unwrap(),
    );
    let tree = support::get_json(&format!("{}/review/tree", project.api));
    for node in tree["nodes"].as_array().unwrap() {
        if node["parent"] != format!("rule:{rule}").as_str() {
            continue;
        }
        let page = support::get_json(&format!(
            "{}/review/sites?node={}&limit=500",
            project.api,
            node["id"].as_str().unwrap()
        ));
        if let Some(row) = page["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["path"] == path && r["line"] == line)
        {
            return row["site_key"].as_str().unwrap().to_string();
        }
    }
    panic!("no row for {id}");
}

fn merge_across_groups(project: &support::SeededProject) {
    let (from, into) = (
        key_of_site(project, "sql-02"),
        key_of_site(project, "sec-01"),
    );
    project.post(
        &format!("/api/projects/{}/merge", project.project),
        &serde_json::json!({
            "key": from, "target": into,
            "reason": "the same defect found under another rule", "by": "zach"
        }),
    );
}

/// A merged row whose target sits in another group, closed, with the view on a tab that hides the
/// target: the jump opens the group, switches the tab, selects the row, and Back returns. The
/// target's own group must be closed before the jump.
#[test]
fn a_jump_to_a_row_in_a_closed_group_under_a_tab_that_hides_it_opens_it_and_back_returns() {
    let model = Model::load();
    let stack = Stack::open(Seed::MergedAcross);
    let (from, to) = ("sql-02", "sec-01");
    let (f, t) = (model.site(from), model.site(to));
    let (cat, rule, sub, rows) = node_path_of(
        &stack,
        f["rule_id"].as_str().unwrap(),
        f["path"].as_str().unwrap(),
        f["line"].as_u64().unwrap(),
    );
    let target_path = node_path_of(
        &stack,
        t["rule_id"].as_str().unwrap(),
        t["path"].as_str().unwrap(),
        t["line"].as_u64().unwrap(),
    );
    assert_ne!(target_path.2, sub, "two sub-groups");
    open_subgroup(&stack, &cat, &rule, &sub, rows);
    let (from_place, to_place) = (place_of(&model, from), place_of(&model, to));
    // The target's group (its rule) is closed before the jump. Its area is the first row's too.
    let toggle = format!(
        "tr:has(.tree-node[data-node=\"{}\"]) .chorale-group-toggle",
        token(&target_path.1)
    );
    stack.wait_reads(
        "the target's group closed before the jump",
        &format!(
            "(document.querySelector({}) || {{getAttribute: () => 'absent'}}).getAttribute('aria-expanded')",
            support::js_str(&toggle)
        ),
        "false",
    );
    // The Merged tab holds the row on screen and hides the target (it is not merged).
    stack.click("[data-tab=\"merged\"]", "");
    stack.wait_for(
        "the merged row shown",
        &format!(
            "T.has('.site-row .col-loc', {})",
            support::js_str(&from_place)
        ),
    );
    stack.click(".site-row .col-loc", &from_place);
    stack.wait_for(
        "the Go to it link",
        "T.count('.site-detail .site-detail-merged-link') === 1",
    );
    stack.click(".site-detail .site-detail-merged-link", "Go to it");
    stack.wait_for(
        "the target selected in its opened group",
        &format!(
            "T.has('.site-row.focused .col-loc', {})",
            support::js_str(&to_place)
        ),
    );
    stack.wait_for(
        "the tab switched to the one that shows the target",
        "T.count('.review-tab.active[data-tab=\"merged\"]') === 0",
    );
    stack.click("#tree-jump-back", "Back to");
    stack.wait_for(
        "the first row selected again",
        &format!(
            "T.has('.site-row.focused .col-loc', {})",
            support::js_str(&from_place)
        ),
    );
}
