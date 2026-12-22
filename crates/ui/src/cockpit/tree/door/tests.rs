use super::*;
use std::cell::RefCell;
use std::rc::Rc;

use camerata_ui::review_source::FixtureReviewSource;
use camerata_ui_core::test_support::review_fixtures::dataset_30k;

/// The largest sub-group of the 30k fixture and the site key at `at` in it.
fn big(
    ds: &camerata_ui_core::test_support::review_fixtures::ReviewDataSet,
    at: usize,
) -> (TreeIndex, String, String) {
    let index = TreeIndex::new(&ds.tree);
    let sub = index
        .roots()
        .flat_map(|r| index.subgroups_under(&r.id))
        .max_by_key(|s| index.node(s).map_or(0, |n| n.counts.sites))
        .unwrap();
    let mut keys = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = ds
            .sites_page(&sub, cursor.as_deref(), SITES_PAGE_SIZE)
            .unwrap();
        keys.extend(page.rows.iter().map(|r| r.site_key.clone()));
        match page.next_cursor {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    let key = keys[at.min(keys.len() - 1)].clone();
    (index, sub, key)
}

fn rule_of(
    ds: &camerata_ui_core::test_support::review_fixtures::ReviewDataSet,
    sub: &str,
    key: &str,
) -> String {
    let page = ds.sites_page(sub, None, SITES_PAGE_SIZE);
    let _ = page;
    ds.rows
        .iter()
        .find(|r| r.site_key == key)
        .unwrap()
        .rule_id
        .clone()
}

/// #1137 round 3, through the door: the target at row 550 of the largest sub-group, the first
/// page read by the feed's reader (it arrives after a delay), then the later pages by the door.
/// Afterwards the row is held and the cursor is on it, and a first page that lands late does not
/// take it away.
#[tokio::test(start_paused = true)]
async fn the_door_reads_to_a_row_past_the_first_page_and_a_late_first_page_does_not_undo_it() {
    let local = tokio::task::LocalSet::new();
    local
        .run_until(async {
            let ds = dataset_30k();
            let (index, sub, key) = big(&ds, SITES_PAGE_SIZE + 50);
            let rule = rule_of(&ds, &sub, &key);
            let source = FixtureReviewSource::new(ds.clone());
            let state = Rc::new(RefCell::new(TreeState::default()));
            let (st, st2, st3) = (state.clone(), state.clone(), state.clone());
            let ds2 = ds.clone();
            let fetched: Rc<RefCell<Vec<SitesRequest>>> = Rc::default();
            let log = fetched.clone();
            let host = JumpHost {
                source: &source,
                index: &index,
                snapshot: &move || st.borrow().clone(),
                edit: &move |f| f(&mut st2.borrow_mut()),
                fetch: &move |requests| {
                    log.borrow_mut().extend(requests.clone());
                    // The feed's reader answers the first page a little later.
                    let (state, ds) = (st3.clone(), ds2.clone());
                    tokio::task::spawn_local(async move {
                        tokio::time::sleep(Duration::from_millis(120)).await;
                        for r in requests {
                            let page = ds
                                .sites_page(&r.node, r.cursor.as_deref(), r.limit)
                                .unwrap();
                            state.borrow_mut().apply_page(&page);
                        }
                    });
                },
                limit: Duration::from_secs(30),
            };
            let done = jump_to_site(&host, &key, &rule, &sub).await;
            assert!(done.is_ok(), "the jump failed");
            let held = state.borrow();
            assert!(held.site(&sub, &key).is_some(), "the row is held");
            assert_eq!(
                held.cursor,
                Some(camerata_ui_core::tree::state::TreeRef::Site {
                    node: sub.clone(),
                    key: key.clone()
                })
            );
            assert_eq!(
                fetched.borrow().len(),
                1,
                "the first page was asked for once, by the feed's reader"
            );
            drop(held);
            // A first page that lands again (a reader that was slow) leaves the rows read.
            let first = ds.sites_page(&sub, None, SITES_PAGE_SIZE).unwrap();
            state.borrow_mut().apply_page(&first);
            assert!(
                state.borrow().site(&sub, &key).is_some(),
                "still held after a late first page"
            );
        })
        .await;
}

/// A row that is not in the sub-group: the door says so (the lane then drops "Back to").
#[tokio::test(start_paused = true)]
async fn the_door_fails_for_a_row_that_cannot_be_loaded() {
    let local = tokio::task::LocalSet::new();
    local
        .run_until(async {
            let ds = dataset_30k();
            let (index, sub, key) = big(&ds, 3);
            let rule = rule_of(&ds, &sub, &key);
            let source = FixtureReviewSource::new(ds.clone());
            let state = Rc::new(RefCell::new(TreeState::default()));
            let (st, st2, st3) = (state.clone(), state.clone(), state.clone());
            let ds2 = ds.clone();
            let host = JumpHost {
                source: &source,
                index: &index,
                snapshot: &move || st.borrow().clone(),
                edit: &move |f| f(&mut st2.borrow_mut()),
                fetch: &move |requests| {
                    for r in requests {
                        let page = ds2
                            .sites_page(&r.node, r.cursor.as_deref(), r.limit)
                            .unwrap();
                        st3.borrow_mut().apply_page(&page);
                    }
                },
                limit: Duration::from_secs(30),
            };
            let nothing = jump_to_site(&host, "no-such-site", &rule, &sub).await;
            let fail = nothing.expect_err("a missing row fails");
            assert!(fail.message.contains("not in the tree"), "{}", fail.message);
            // A first page that never comes: the wait ends at the limit, with words.
            let empty = Rc::new(RefCell::new(TreeState::default()));
            let (e1, e2) = (empty.clone(), empty.clone());
            let never = JumpHost {
                source: &source,
                index: &index,
                snapshot: &move || e1.borrow().clone(),
                edit: &move |f| f(&mut e2.borrow_mut()),
                fetch: &|_| {},
                limit: Duration::from_secs(2),
            };
            let slow = jump_to_site(&never, &key, &rule, &sub).await;
            let fail = slow.expect_err("no first page, no jump");
            assert!(fail.message.contains("took too long"), "{}", fail.message);
        })
        .await;
}

/// A state that holds the first page of the largest sub-group and has begun a refresh of it (a
/// decision was just made), with the sub-group, the key of a row past the first page and the
/// data set.
fn refreshing_state() -> (
    camerata_ui_core::test_support::review_fixtures::ReviewDataSet,
    TreeIndex,
    String,
    String,
    TreeState,
) {
    let ds = dataset_30k();
    let (index, sub, key) = big(&ds, usize::MAX);
    let mut st = TreeState::default();
    let _ = st.open_path(&index, &sub);
    let first = ds.sites_page(&sub, None, SITES_PAGE_SIZE).unwrap();
    st.apply_page(&first);
    st.loaded.get_mut(&sub).unwrap().begin_refresh();
    (ds, index, sub, key, st)
}

/// #1137 round 7: a jump that starts while a refresh is on waits for it. Its pages would be
/// taken as the refresh's own and end it early, dropping the rows it has not named yet.
#[tokio::test(start_paused = true)]
async fn a_jump_waits_for_a_refresh_that_is_on_before_it_reads() {
    let local = tokio::task::LocalSet::new();
    local
        .run_until(async {
            let (ds, index, sub, key, st) = refreshing_state();
            let rule = rule_of(&ds, &sub, &key);
            let first_row = st.loaded[&sub].rows[0].site_key.clone();
            let epoch = st.loaded[&sub].epoch;
            let source = FixtureReviewSource::new(ds.clone());
            let state = Rc::new(RefCell::new(st));
            let (s1, s2, s3) = (state.clone(), state.clone(), state.clone());
            // The refresh's own first page lands a little later.
            let (ds2, sub2) = (ds.clone(), sub.clone());
            tokio::task::spawn_local(async move {
                tokio::time::sleep(Duration::from_millis(120)).await;
                let page = ds2.sites_page(&sub2, None, SITES_PAGE_SIZE).unwrap();
                s3.borrow_mut().apply_page_for(&page, epoch);
            });
            let host = JumpHost {
                source: &source,
                index: &index,
                snapshot: &move || s1.borrow().clone(),
                edit: &move |f| f(&mut s2.borrow_mut()),
                fetch: &|_| {},
                limit: Duration::from_secs(30),
            };
            let done = jump_to_site(&host, &key, &rule, &sub).await;
            assert!(done.is_ok(), "the jump failed");
            let held = state.borrow();
            assert!(held.site(&sub, &key).is_some(), "the row is held");
            assert!(
                held.site(&sub, &first_row).is_some(),
                "a row the refresh had not named yet was not dropped by the jump"
            );
        })
        .await;
}

/// #1137 round 7: the door applies the pages under the epoch it read under, so a write that
/// begins a refresh while it reads only has its rows added.
#[tokio::test(start_paused = true)]
async fn a_write_while_the_door_reads_leaves_the_rows_held_and_the_refresh_on() {
    let local = tokio::task::LocalSet::new();
    local
        .run_until(async {
            let ds = dataset_30k();
            // The last row of the group: the pages the door reads end the group's pages.
            let (index, sub, key) = big(&ds, usize::MAX);
            let rule = rule_of(&ds, &sub, &key);
            let mut st = TreeState::default();
            let _ = st.open_path(&index, &sub);
            let first = ds.sites_page(&sub, None, SITES_PAGE_SIZE).unwrap();
            st.apply_page(&first);
            let first_row = st.loaded[&sub].rows[0].site_key.clone();
            let source = FixtureReviewSource::new(ds.clone());
            let state = Rc::new(RefCell::new(st));
            let (s1, s2) = (state.clone(), state.clone());
            let edits = Rc::new(std::cell::Cell::new(0));
            let sub2 = sub.clone();
            let host = JumpHost {
                source: &source,
                index: &index,
                snapshot: &move || s1.borrow().clone(),
                edit: &move |f| {
                    edits.set(edits.get() + 1);
                    // The second edit is the door applying what it read: a decision was made
                    // while it read, so a refresh begins first.
                    if edits.get() == 2 {
                        s2.borrow_mut()
                            .loaded
                            .get_mut(&sub2)
                            .unwrap()
                            .begin_refresh();
                    }
                    f(&mut s2.borrow_mut());
                },
                fetch: &|_| {},
                limit: Duration::from_secs(30),
            };
            let done = jump_to_site(&host, &key, &rule, &sub).await;
            assert!(done.is_ok(), "the jump failed");
            let held = state.borrow();
            assert!(held.site(&sub, &key).is_some(), "the row is held");
            assert!(
                held.site(&sub, &first_row).is_some(),
                "the rows held before are still held"
            );
            assert!(
                held.loaded[&sub].rereading(),
                "the refresh the write began is still on"
            );
        })
        .await;
}

/// #1429: the group a jump goes to cannot be read. The door ends when the read fails, not at the
/// limit, and its message gives the reason. The paused clock tells how long it waited.
#[tokio::test(start_paused = true)]
async fn a_jump_into_a_group_that_fails_to_load_says_so_at_once() {
    let local = tokio::task::LocalSet::new();
    local
        .run_until(async {
            let ds = dataset_30k();
            let (index, sub, key) = big(&ds, 3);
            let rule = rule_of(&ds, &sub, &key);
            let source = FixtureReviewSource::new(ds.clone());
            // The group's first read failed before the jump; the jump's own read fails too.
            let mut st = TreeState::default();
            let _ = st.open_path(&index, &sub);
            st.apply_failure(&sub, "the first answer");
            let state = Rc::new(RefCell::new(st));
            let (s1, s2, s3) = (state.clone(), state.clone(), state.clone());
            let asked = Rc::new(std::cell::Cell::new(0));
            let asked2 = asked.clone();
            let host = JumpHost {
                source: &source,
                index: &index,
                snapshot: &move || s1.borrow().clone(),
                edit: &move |f| f(&mut s2.borrow_mut()),
                fetch: &move |requests| {
                    asked2.set(asked2.get() + requests.len());
                    let s3 = s3.clone();
                    tokio::task::spawn_local(async move {
                        tokio::time::sleep(Duration::from_millis(120)).await;
                        for r in requests {
                            s3.borrow_mut().apply_failure_for(
                                &r.node,
                                "the server did not answer",
                                r.epoch,
                            );
                        }
                    });
                },
                limit: Duration::from_secs(30),
            };
            let began = tokio::time::Instant::now();
            let fail = jump_to_site(&host, &key, &rule, &sub)
                .await
                .expect_err("the group cannot be read");
            assert!(
                began.elapsed() < Duration::from_secs(1),
                "the reviewer waited {:?}",
                began.elapsed()
            );
            assert_eq!(asked.get(), 1, "the jump asks once more before it gives up");
            assert_eq!(
                fail.message,
                "Could not open that row: its group could not be read: the server did not answer"
            );
        })
        .await;
}
