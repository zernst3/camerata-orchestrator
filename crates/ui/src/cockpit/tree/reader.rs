//! The readers of the Tree lane's feed (#1137): one reader takes a read, gives it a time limit,
//! frees its place in the feed, holds the page it got and writes the held pages to the state
//! together. The loop is here, apart from the component, so a test can drive it.

use std::cell::RefCell;
use std::future::Future;
use std::rc::Rc;
use std::time::{Duration, Instant};

use camerata_api_types::review_view::SitesPage;
use camerata_ui::review_source::ReviewSourceError;
use camerata_ui_core::tree::feed::SharedFeed;
use camerata_ui_core::tree::state::SitesRequest;

/// A page that arrived, or the node whose read failed and why, each with the stamp (`epoch`) of
/// the request it answers.
pub(crate) type Arrived = Result<(SitesPage, u64), (String, String, u64)>;

/// The pages held back before they are written to the state, and when they were last written.
pub(crate) type Held = Rc<RefCell<(Vec<Arrived>, Instant)>>;

pub(crate) fn new_held() -> Held {
    Rc::new(RefCell::new((Vec::new(), Instant::now())))
}

/// Twenty held pages, or this long since the last write.
const FLUSH_PAGES: usize = 20;
const FLUSH_AFTER: Duration = Duration::from_millis(300);

/// One read with its time limit: a read that never answers counts as failed.
pub(crate) async fn read_with_limit<F, Fut>(
    read: &F,
    limit: Duration,
    req: &SitesRequest,
) -> Arrived
where
    F: Fn(SitesRequest) -> Fut,
    Fut: Future<Output = Result<SitesPage, ReviewSourceError>>,
{
    match tokio::time::timeout(limit, read(req.clone())).await {
        Ok(Ok(page)) => Ok((page, req.epoch)),
        Ok(Err(e)) => Err((req.node.clone(), e.message, req.epoch)),
        Err(_) => Err((
            req.node.clone(),
            "The read took too long and was stopped.".to_string(),
            req.epoch,
        )),
    }
}

/// Run one reader from `first` until the feed has nothing for it. After each read it frees its
/// place, holds the page, and (when twenty are held, or 300 ms have passed, or nothing is left in
/// line) hands the held pages to `write`, which applies them and returns the reads that follow
/// (the later pages of "Read them" or of a reload). Of everything now ready the reader keeps one
/// read and gives the rest to `more`, which starts a reader for each: the feed's width is the
/// number of readers, not the number of reads one reader works through in series.
pub(crate) async fn run_reader<F, Fut>(
    read: &F,
    limit: Duration,
    feed: &SharedFeed,
    held: &Held,
    first: SitesRequest,
    write: &dyn Fn(Vec<Arrived>) -> Vec<SitesRequest>,
    more: &dyn Fn(Vec<SitesRequest>),
) where
    F: Fn(SitesRequest) -> Fut,
    Fut: Future<Output = Result<SitesPage, ReviewSourceError>>,
{
    let mut next = Some(first);
    while let Some(req) = next.take() {
        let item = read_with_limit(read, limit, &req).await;
        feed.finished(&req.node);
        let flush = {
            let mut h = held.borrow_mut();
            h.0.push(item);
            h.0.len() >= FLUSH_PAGES || h.1.elapsed() >= FLUSH_AFTER || feed.pending() == 0
        };
        let mut ready = Vec::new();
        if flush {
            let items = {
                let mut h = held.borrow_mut();
                h.1 = Instant::now();
                std::mem::take(&mut h.0)
            };
            ready.extend(write(items));
        }
        ready.extend(feed.take_ready());
        let mut ready = ready.into_iter();
        next = ready.next();
        let rest: Vec<SitesRequest> = ready.collect();
        if !rest.is_empty() {
            more(rest);
        }
    }
}

#[cfg(test)]
mod tests;
