//! #1587: every finding loads by itself. The order the pages are read in, what a failure says and
//! what Retry asks for, a late page after a decision, and #1428 (a page asked for before a
//! decision never passes for the group read again after it).

use std::collections::BTreeSet;

use camerata_api_types::review_view::{SiteRow, SitesPage, SITES_PAGE_SIZE};

use super::feed::FEED_WIDTH;
use super::state::{Load, SitesRequest, TreeIndex, TreeState};
use super::table::{feed_status, pages_to_read, retry_failed};
use crate::test_support::review_fixtures::{dataset_30k, ReviewDataSet};

fn subs(index: &TreeIndex) -> Vec<String> {
    index
        .roots()
        .flat_map(|r| index.subgroups_under(&r.id))
        .collect()
}

/// The sub-groups that take more than one page, biggest first.
fn big_ones(index: &TreeIndex) -> Vec<String> {
    let sites = |s: &String| index.node(s).map_or(0, |n| n.counts.sites);
    let mut big: Vec<String> = subs(index)
        .into_iter()
        .filter(|s| sites(s) > SITES_PAGE_SIZE)
        .collect();
    big.sort_by_key(|s| std::cmp::Reverse(sites(s)));
    big
}

fn answer(ds: &ReviewDataSet, state: &mut TreeState, r: &SitesRequest) {
    state.feed.finished(&r.node);
    let page = ds
        .sites_page(&r.node, r.cursor.as_deref(), r.limit)
        .expect("the node exists");
    state.apply_page_for(&page, r.epoch);
}

/// Read until nothing is asked for; the requests in the order they were sent.
fn read_all(ds: &ReviewDataSet, index: &TreeIndex, state: &mut TreeState) -> Vec<SitesRequest> {
    let mut sent = Vec::new();
    loop {
        let batch = pages_to_read(index, state);
        assert!(state.feed.in_flight() <= FEED_WIDTH);
        if batch.is_empty() {
            return sent;
        }
        for r in &batch {
            answer(ds, state, r);
        }
        sent.extend(batch);
    }
}

#[test]
fn every_page_of_every_group_is_read_by_itself_the_first_pages_before_the_later_ones() {
    let ds = dataset_30k();
    let index = TreeIndex::new(&ds.tree);
    let mut state = TreeState::default();
    assert!(
        !big_ones(&index).is_empty(),
        "the set has a group past one page"
    );
    let total: usize = subs(&index)
        .iter()
        .map(|s| index.node(s).unwrap().counts.sites)
        .sum();
    let before = feed_status(&index, &state);
    assert!(before.loading);
    assert_eq!(
        before.count_line(),
        format!("Loaded 0 of {}", crate::tree::thousands(total))
    );
    let sent = read_all(&ds, &index, &mut state);
    let held: usize = state.loaded.values().map(|l| l.rows.len()).sum();
    assert_eq!(held, total, "every finding is held");
    for (node, l) in &state.loaded {
        assert!(l.next_cursor.is_none() && l.rows.len() == l.total, "{node}");
    }
    let status = feed_status(&index, &state);
    assert!(status.whole());
    assert_eq!(
        status.count_line(),
        format!("{} findings", crate::tree::thousands(total))
    );
    // The first page of every group stands before any later page.
    let last_first = sent.iter().rposition(|r| r.cursor.is_none()).unwrap();
    let first_later = sent.iter().position(|r| r.cursor.is_some()).unwrap();
    assert!(
        first_later + FEED_WIDTH > last_first,
        "a later page went out at {first_later}, a first one at {last_first}"
    );
    let mut asked = BTreeSet::new();
    for r in &sent {
        assert!(
            asked.insert((r.node.clone(), r.cursor.clone())),
            "{r:?} was sent twice"
        );
        assert_eq!(r.limit, SITES_PAGE_SIZE);
    }
}

#[test]
fn the_group_under_the_cursor_and_a_group_a_jump_opens_are_read_before_the_others() {
    let ds = dataset_30k();
    let index = TreeIndex::new(&ds.tree);
    let mut state = TreeState::default();
    let all = subs(&index);
    for r in pages_to_read(&index, &mut state) {
        answer(&ds, &mut state, &r);
    }
    let (at, jump) = (all[all.len() - 1].clone(), all[all.len() - 40].clone());
    state.focus_node(&at);
    // The jump's group is in line already, so opening it asks for nothing: its read moves up.
    assert!(state.open_path(&index, &jump).is_empty());
    let next: Vec<String> = pages_to_read(&index, &mut state)
        .into_iter()
        .map(|r| r.node)
        .collect();
    assert_eq!(&next[..2], [at, jump]);
}

#[test]
fn a_later_page_that_failed_is_counted_and_retry_asks_for_that_page_again() {
    let ds = dataset_30k();
    let index = TreeIndex::new(&ds.tree);
    let mut state = TreeState::default();
    let big = big_ones(&index)[0].clone();
    let mut failed_once = None;
    loop {
        let batch = pages_to_read(&index, &mut state);
        if batch.is_empty() {
            break;
        }
        for r in &batch {
            if r.node == big && r.cursor.is_some() {
                assert!(
                    failed_once.is_none(),
                    "a failed read is not asked for by itself"
                );
                failed_once = Some(r.clone());
                state.feed.finished(&r.node);
                state.apply_failure_for(&r.node, "down", r.epoch);
            } else {
                answer(&ds, &mut state, r);
            }
        }
    }
    let failed = failed_once.expect("the second page of the big group was asked for");
    let missing = index.node(&big).unwrap().counts.sites - SITES_PAGE_SIZE;
    let status = feed_status(&index, &state);
    assert!(!status.loading && !status.whole());
    assert_eq!(status.sites_failed, missing);
    assert_eq!(
        status.failure_line().unwrap(),
        format!("{} could not be read", super::feed::findings(missing))
    );
    // Retry asks for the page that failed, and the rest of the group follows by itself.
    let again = retry_failed(&index, &mut state);
    assert_eq!(again, [failed]);
    assert!(feed_status(&index, &state).loading);
    for r in &again {
        answer(&ds, &mut state, r);
    }
    read_all(&ds, &index, &mut state);
    assert!(feed_status(&index, &state).whole());
}

#[test]
fn a_refresh_that_failed_counts_the_rows_it_left_as_they_were() {
    let ds = dataset_30k();
    let index = TreeIndex::new(&ds.tree);
    let mut state = TreeState::default();
    read_all(&ds, &index, &mut state);
    let sub = subs(&index)[0].clone();
    let held = state.loaded[&sub].rows.len();
    state.open.insert(sub.clone());
    let asked = state.reload_under(&index, &sub);
    assert!(
        feed_status(&index, &state).whole(),
        "reading rows again after a decision is not loading: every finding is on screen"
    );
    state.apply_failure_for(&sub, "down", asked[0].epoch);
    assert_eq!(feed_status(&index, &state).sites_failed, held);
    let again = retry_failed(&index, &mut state);
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].cursor, None, "it starts from the first page");
}

/// The rows of a page with every decision taken off: the page as it was before the decision.
fn undecided(page: &SitesPage) -> SitesPage {
    let mut page = page.clone();
    for r in &mut page.rows {
        r.decision = None;
    }
    page
}

fn decided_row(row: &SiteRow, state: &TreeState, node: &str) -> bool {
    state
        .site(node, &row.site_key)
        .is_some_and(|r| r.decision.is_some())
}

/// A page with a decision on its first row, as the server answers after the write.
fn with_decision(ds: &ReviewDataSet, page: &SitesPage) -> SitesPage {
    let decision = ds
        .rows
        .iter()
        .find_map(|r| r.decision.clone())
        .expect("the set has a decided row");
    let mut page = undecided(page);
    page.rows[0].decision = Some(decision);
    page
}

#[test]
fn a_later_page_sent_before_a_decision_and_landing_after_it_does_not_undo_the_decision() {
    let ds = dataset_30k();
    let index = TreeIndex::new(&ds.tree);
    let mut state = TreeState::default();
    let big = big_ones(&index)[0].clone();
    let first = ds.sites_page(&big, None, SITES_PAGE_SIZE).unwrap();
    state.open_path(&index, &big);
    state.apply_page(&undecided(&first));
    let second = state.request_more(&big).expect("a second page");
    // The reviewer decides the first row while the second page is out; the group is read again.
    let after = state.reload_under(&index, &big);
    let written = with_decision(&ds, &first);
    state.apply_page_for(&written, after[0].epoch);
    // The late page repeats the decided row as it was before.
    let mut late = ds
        .sites_page(&big, second.cursor.as_deref(), SITES_PAGE_SIZE)
        .unwrap();
    late = undecided(&late);
    late.rows.push(undecided(&first).rows[0].clone());
    state.apply_page_for(&late, second.epoch);
    assert!(
        decided_row(&written.rows[0], &state, &big),
        "the decision stands"
    );
    // And the reading goes on to the end from where the refresh stands.
    let next = state.request_more(&big).expect("the refresh reads on");
    assert_eq!(next.cursor, first.next_cursor);
}

/// #1428: a closed group's read is out while the reviewer decides a row; the tree is read again
/// and marks the group; then the old page lands. It must not pass for the group read again.
#[test]
fn a_page_sent_before_a_decision_does_not_clear_the_mark_that_the_group_must_be_read_again() {
    let ds = dataset_30k();
    let index = TreeIndex::new(&ds.tree);
    let mut state = TreeState::default();
    let sub = subs(&index)[0].clone();
    let page = ds.sites_page(&sub, None, SITES_PAGE_SIZE).unwrap();
    let out = pages_to_read(&index, &mut state)
        .into_iter()
        .find(|r| r.node == sub)
        .expect("the first group is read first");
    // The decision, and the tree read again: the group's node changed.
    let mut tree = ds.tree.clone();
    tree.nodes
        .iter_mut()
        .find(|n| n.id == sub)
        .unwrap()
        .counts
        .decided += 1;
    let after = TreeIndex::new(&tree);
    state.mark_changed_stale(&index, &after);
    assert!(state.loaded[&sub].stale, "marked while its read was out");
    // The page asked for before the decision lands.
    state.feed.finished(&sub);
    state.apply_page_for(&undecided(&page), out.epoch);
    assert!(
        state.loaded[&sub].stale,
        "the old page does not clear the mark"
    );
    assert_eq!(
        state.loaded[&sub].load,
        Load::Idle,
        "the group is not stuck on loading"
    );
    // The group is read again, and only that page clears the mark and brings the decision.
    let again = loop {
        let batch = pages_to_read(&after, &mut state);
        assert!(!batch.is_empty(), "the group is asked for again");
        if let Some(r) = batch.iter().find(|r| r.node == sub) {
            break r.clone();
        }
        for r in &batch {
            state.feed.finished(&r.node);
        }
    };
    assert!(again.epoch > out.epoch);
    assert_eq!(again.cursor, None);
    let written = with_decision(&ds, &page);
    state.apply_page_for(&written, again.epoch);
    assert!(!state.loaded[&sub].stale);
    assert!(decided_row(&written.rows[0], &state, &sub));
}

/// A closed group whose first read is out has no rows to compare with the places a decision
/// changed, so it is read again whatever its node says; one still in line is not (its read is
/// sent after the decision).
#[test]
fn a_decision_marks_the_groups_whose_read_is_out_and_not_the_ones_still_in_line() {
    let ds = dataset_30k();
    let index = TreeIndex::new(&ds.tree);
    let mut state = TreeState::default();
    let out: BTreeSet<String> = pages_to_read(&index, &mut state)
        .into_iter()
        .map(|r| r.node)
        .collect();
    assert_eq!(out.len(), FEED_WIDTH);
    state.mark_changed_stale(&index, &index);
    let marked: BTreeSet<String> = state
        .loaded
        .iter()
        .filter(|(_, l)| l.stale)
        .map(|(n, _)| n.clone())
        .collect();
    assert_eq!(marked, out);
}

/// A jump reads the pages of a group while the queue reads the same group: the queue's page,
/// landing last, does not send the reading back to a page that is in already.
#[test]
fn a_page_that_is_in_already_does_not_take_the_next_page_back() {
    let ds = dataset_30k();
    let index = TreeIndex::new(&ds.tree);
    let mut state = TreeState::default();
    let big = big_ones(&index)[0].clone();
    let total = index.node(&big).unwrap().counts.sites;
    let mut pages = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        // Pages of 100, so the group has several whatever its size.
        let page = ds.sites_page(&big, cursor.as_deref(), 100).unwrap();
        cursor = page.next_cursor.clone();
        pages.push(page);
        if cursor.is_none() {
            break;
        }
    }
    assert!(pages.len() > 3);
    state.apply_page(&pages[0]);
    let queued = state.request_more(&big).unwrap();
    assert_eq!(queued.cursor, pages[0].next_cursor);
    // The jump reads two pages past the first.
    state.apply_page_for(&pages[1], 0);
    state.apply_page_for(&pages[2], 0);
    // The queue's own second page lands.
    state.apply_page_for(&pages[1], queued.epoch);
    assert_eq!(state.loaded[&big].next_cursor, pages[2].next_cursor);
    for page in &pages[3..] {
        state.apply_page(page);
    }
    // Every page is in: a page landing late now does not open the reading again.
    state.apply_page(&pages[1]);
    assert_eq!(state.loaded[&big].next_cursor, None);
    assert_eq!(state.loaded[&big].rows.len(), total);
}
