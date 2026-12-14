use super::*;
use std::cell::Cell;
use std::pin::Pin;

use camerata_ui_core::tree::feed::FEED_WIDTH;

type ReadFuture = Pin<Box<dyn Future<Output = Result<SitesPage, ReviewSourceError>>>>;

struct Ctx {
    read: Box<dyn Fn(SitesRequest) -> ReadFuture>,
    feed: SharedFeed,
    held: Held,
    write: Box<dyn Fn(Vec<Arrived>) -> Vec<SitesRequest>>,
    limit: Duration,
}

fn launch(ctx: Rc<Ctx>, requests: Vec<SitesRequest>) {
    for req in requests {
        let ctx = ctx.clone();
        tokio::task::spawn_local(async move {
            let more_ctx = ctx.clone();
            run_reader(
                &|r| (ctx.read)(r),
                ctx.limit,
                &ctx.feed,
                &ctx.held,
                req,
                &|items| (ctx.write)(items),
                &move |rest| launch(more_ctx.clone(), rest),
            )
            .await;
        });
    }
}

fn page(node: &str, offset: usize, next: Option<String>) -> SitesPage {
    SitesPage {
        run_id: "r".to_string(),
        node: node.to_string(),
        total: 30,
        offset,
        rows: Vec::new(),
        next_cursor: next,
    }
}

fn request(node: &str, cursor: Option<&str>) -> SitesRequest {
    SitesRequest {
        epoch: 0,
        node: node.to_string(),
        cursor: cursor.map(str::to_string),
        limit: 500,
    }
}

/// #1137 round 3: a read that never answers is stopped after the limit and counts as failed;
/// the other reads go on. Without `tokio::time::timeout` this test never ends.
#[tokio::test(start_paused = true)]
async fn a_read_that_never_answers_is_stopped_at_the_limit_and_counts_as_failed() {
    let local = tokio::task::LocalSet::new();
    local
        .run_until(async {
            let feed = SharedFeed::default();
            let seen: Rc<RefCell<Vec<Arrived>>> = Rc::default();
            let sink = seen.clone();
            let f2 = feed.clone();
            let ctx = Rc::new(Ctx {
                read: Box::new(|req| {
                    Box::pin(async move {
                        if req.node == "hangs" {
                            std::future::pending::<()>().await;
                        }
                        Ok(page(&req.node, 0, None))
                    })
                }),
                feed: feed.clone(),
                held: new_held(),
                write: Box::new(move |items| {
                    sink.borrow_mut().extend(items);
                    f2.take_ready()
                }),
                limit: Duration::from_secs(30),
            });
            for n in ["a", "hangs", "b", "c"] {
                feed.enqueue(request(n, None));
            }
            launch(ctx.clone(), feed.take_ready());
            tokio::time::sleep(Duration::from_secs(40)).await;
            let seen = seen.borrow();
            assert_eq!(seen.len(), 4, "every read ended: {seen:?}");
            let failed: Vec<_> = seen.iter().filter_map(|a| a.as_ref().err()).collect();
            assert_eq!(failed.len(), 1);
            assert_eq!(failed[0].0, "hangs");
            assert!(failed[0].1.contains("too long"), "{failed:?}");
            assert_eq!(feed.pending(), 0, "nothing left out or waiting");
        })
        .await;
}

/// #1137 round 3: "Read them" gives each sub-group a second and a third page. The reads in flight
/// reach the feed's width and never pass it, and every page is applied once.
#[tokio::test(start_paused = true)]
async fn the_readers_run_the_feeds_width_in_parallel_and_apply_every_page_once() {
    let local = tokio::task::LocalSet::new();
    local
        .run_until(async {
            let feed = SharedFeed::default();
            let in_flight = Rc::new(Cell::new(0usize));
            let most = Rc::new(Cell::new(0usize));
            // The most in flight while later pages (a cursor) are read: after the first pages
            // are in, one reader writes them and gets every later page in line at once.
            let most_later = Rc::new(Cell::new(0usize));
            let ml = most_later.clone();
            let applied: Rc<RefCell<Vec<(String, usize)>>> = Rc::default();
            let (inf, mo) = (in_flight.clone(), most.clone());
            let (sink, f2) = (applied.clone(), feed.clone());
            let later: Rc<RefCell<std::collections::BTreeMap<String, Option<String>>>> =
                Rc::default();
            let ctx = Rc::new(Ctx {
                read: Box::new(move |req| {
                    let (inf, mo, ml) = (inf.clone(), mo.clone(), ml.clone());
                    Box::pin(async move {
                        inf.set(inf.get() + 1);
                        mo.set(mo.get().max(inf.get()));
                        if req.cursor.is_some() {
                            ml.set(ml.get().max(inf.get()));
                        }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        inf.set(inf.get() - 1);
                        let at: usize = req.cursor.as_deref().map_or(0, |c| c.parse().unwrap());
                        let next = (at < 2).then(|| (at + 1).to_string());
                        Ok(page(&req.node, at * 500, next))
                    })
                }),
                feed: feed.clone(),
                held: new_held(),
                write: Box::new(move |items| {
                    for item in items {
                        let (p, _epoch) = item.expect("a page");
                        sink.borrow_mut().push((p.node.clone(), p.offset));
                        later.borrow_mut().insert(p.node.clone(), p.next_cursor);
                    }
                    // "Read them": when nothing is left in line, the next page of every
                    // sub-group goes in line together (`first_pages_to_read`).
                    if f2.pending() == 0 {
                        let mut later = later.borrow_mut();
                        for (node, next) in later.iter_mut() {
                            if let Some(c) = next.take() {
                                f2.enqueue(request(node, Some(&c)));
                            }
                        }
                    }
                    f2.take_ready()
                }),
                limit: Duration::from_secs(30),
            });
            for i in 0..12 {
                feed.enqueue(request(&format!("n{i}"), None));
            }
            launch(ctx.clone(), feed.take_ready());
            tokio::time::sleep(Duration::from_secs(30)).await;
            assert_eq!(most.get(), FEED_WIDTH, "never more than the width");
            assert_eq!(
                most_later.get(),
                FEED_WIDTH,
                "the later pages are read the width at a time, not one by one"
            );
            let mut got = applied.borrow().clone();
            got.sort();
            let mut want: Vec<(String, usize)> = (0..12)
                .flat_map(|i| (0..3).map(move |p| (format!("n{i}"), p * 500)))
                .collect();
            want.sort();
            assert_eq!(got, want, "every page applied once");
        })
        .await;
}

/// #1137 round 7: the stamp of a request comes back with its page and with its failure (the
/// state tells a page asked for before a write from the refresh's own by it).
#[tokio::test(start_paused = true)]
async fn the_stamp_of_a_request_comes_back_with_its_page_and_with_its_failure() {
    let mut req = request("n", None);
    req.epoch = 7;
    let ok = read_with_limit(
        &|r: SitesRequest| async move { Ok(page(&r.node, 0, None)) },
        Duration::from_secs(30),
        &req,
    )
    .await;
    assert_eq!(ok.expect("a page").1, 7, "the page carries the stamp");
    let bad = read_with_limit(
        &|_r: SitesRequest| async move {
            Err(ReviewSourceError {
                message: "down".into(),
            })
        },
        Duration::from_secs(30),
        &req,
    )
    .await;
    assert_eq!(bad.expect_err("a failure").2, 7, "the failure carries it");
    let slow = read_with_limit(
        &|_r: SitesRequest| async move {
            std::future::pending::<Result<SitesPage, ReviewSourceError>>().await
        },
        Duration::from_secs(30),
        &req,
    )
    .await;
    assert_eq!(slow.expect_err("a timeout").2, 7, "so does the time limit");
}
