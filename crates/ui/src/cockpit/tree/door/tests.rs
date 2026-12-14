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
    let key = keys[at].clone();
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
            let fail = nothing.err().expect("a missing row fails");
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
            let fail = slow.err().expect("no first page, no jump");
            assert!(fail.message.contains("took too long"), "{}", fail.message);
        })
        .await;
}
