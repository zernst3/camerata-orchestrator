//! How the Tree lane reads its sites: a few requests at a time, never all at once (#1137).
//!
//! The review table needs the first page of every sub-group before it can draw a group header
//! (a group with no rows has no header), and the 30,000-site set has about 2,300 of them. Asking
//! for all of them together is 2,300 connections in flight from a desktop process with a low
//! file limit, so the reads go through this queue: at most `FEED_WIDTH` out at once, each
//! request sent once, and a read that failed is counted so the lane can say so and offer Retry.

use std::collections::{BTreeSet, VecDeque};

use super::state::SitesRequest;

/// How many first-page reads are out at once. The design's number; it was not measured against
/// another one.
pub const FEED_WIDTH: usize = 3;

/// How long one read may take before it counts as failed, in seconds.
pub const READ_TIMEOUT_SECONDS: u64 = 30;

/// The reads waiting and the reads out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Feed {
    waiting: VecDeque<SitesRequest>,
    out: BTreeSet<String>,
}

impl Feed {
    /// Whether a read of the node is already waiting or out.
    pub fn holds(&self, node: &str) -> bool {
        self.out.contains(node) || self.waiting.iter().any(|r| r.node == node)
    }

    /// Put a read in line. A node already waiting or out is not put in twice: the answer says
    /// whether this read was taken, so a caller does not change the node for a read that is not
    /// coming.
    pub fn enqueue(&mut self, request: SitesRequest) -> bool {
        if self.holds(&request.node) {
            return false;
        }
        self.waiting.push_back(request);
        true
    }

    /// The reads to send now: as many as keep `FEED_WIDTH` out. Each is sent once.
    pub fn take_ready(&mut self) -> Vec<SitesRequest> {
        let mut sent = Vec::new();
        while self.out.len() < FEED_WIDTH {
            let Some(request) = self.waiting.pop_front() else {
                break;
            };
            self.out.insert(request.node.clone());
            sent.push(request);
        }
        sent
    }

    /// A read came back, well or not: its place is free.
    pub fn finished(&mut self, node: &str) {
        self.out.remove(node);
    }

    /// Reads waiting plus reads out.
    pub fn pending(&self) -> usize {
        self.waiting.len() + self.out.len()
    }

    /// Reads out right now.
    pub fn in_flight(&self) -> usize {
        self.out.len()
    }
}

/// A feed the state and the readers share. A reader frees its place and takes the next read
/// without writing the state (a write redraws the lane), so the feed lives behind a lock the
/// state holds a handle to. Two handles are equal: the feed is bookkeeping, not what is drawn.
#[derive(Debug, Clone, Default)]
pub struct SharedFeed(std::sync::Arc<std::sync::Mutex<Feed>>);

impl PartialEq for SharedFeed {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl SharedFeed {
    fn with<T>(&self, f: impl FnOnce(&mut Feed) -> T) -> T {
        // A poisoned lock means a reader panicked; the bookkeeping is still usable.
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut guard)
    }

    pub fn enqueue(&self, request: SitesRequest) -> bool {
        self.with(|f| f.enqueue(request))
    }

    /// Whether a read of the node is already waiting or out.
    pub fn holds(&self, node: &str) -> bool {
        self.with(|f| f.holds(node))
    }

    pub fn take_ready(&self) -> Vec<SitesRequest> {
        self.with(Feed::take_ready)
    }

    pub fn finished(&self, node: &str) {
        self.with(|f| f.finished(node));
    }

    pub fn pending(&self) -> usize {
        self.with(|f| f.pending())
    }

    pub fn in_flight(&self) -> usize {
        self.with(|f| f.in_flight())
    }
}

/// What the lane says about the reading, from the tree's own totals.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FeedStatus {
    pub sites_read: usize,
    pub sites_total: usize,
    /// Sub-groups whose first read failed and is not in line again.
    pub groups_failed: usize,
    /// Reads waiting or out.
    pub pending: usize,
}

impl FeedStatus {
    /// "Loaded 12,500 of 30,112 sites", while reads are still coming in.
    pub fn progress_line(&self) -> Option<String> {
        (self.pending > 0).then(|| {
            format!(
                "Loaded {} of {} sites",
                super::thousands(self.sites_read),
                super::thousands(self.sites_total)
            )
        })
    }

    /// Sites the tree counts that no read has brought in yet.
    pub fn unread(&self) -> usize {
        self.sites_total.saturating_sub(self.sites_read)
    }

    /// The sentence under the toolbar when some sites are not read: a search, a tab or a chip
    /// only sees what was read (#1137).
    pub fn unread_line(&self) -> Option<String> {
        match self.unread() {
            0 => None,
            1 => Some("1 site is not read yet and is not searched".to_string()),
            n => Some(format!(
                "{} sites are not read yet and are not searched",
                super::thousands(n)
            )),
        }
    }

    /// "3 groups could not be read", when any first read failed.
    pub fn failure_line(&self) -> Option<String> {
        match self.groups_failed {
            0 => None,
            1 => Some("1 group could not be read".to_string()),
            n => Some(format!("{} groups could not be read", super::thousands(n))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::state::SitesRequest;

    fn request(node: &str) -> SitesRequest {
        SitesRequest {
            node: node.to_string(),
            cursor: None,
            limit: 500,
            epoch: 0,
        }
    }

    #[test]
    fn never_more_than_the_width_is_out_and_every_read_is_sent_once() {
        let mut feed = Feed::default();
        for n in 0..40 {
            feed.enqueue(request(&format!("sub:{n}")));
        }
        let mut sent = Vec::new();
        let mut max_out = 0;
        loop {
            let batch = feed.take_ready();
            max_out = max_out.max(feed.in_flight());
            if batch.is_empty() && feed.in_flight() == 0 {
                break;
            }
            // One read comes back each turn.
            let done = batch.first().cloned().or_else(|| {
                sent.iter()
                    .rev()
                    .find(|r: &&SitesRequest| feed.out.contains(&r.node))
                    .cloned()
            });
            sent.extend(batch);
            if let Some(done) = done {
                feed.finished(&done.node);
            }
        }
        assert!(max_out <= FEED_WIDTH, "{max_out} out at once");
        assert_eq!(sent.len(), 40, "every read sent");
        let unique: BTreeSet<&String> = sent.iter().map(|r| &r.node).collect();
        assert_eq!(unique.len(), 40, "each read sent once");
    }

    #[test]
    fn a_read_already_waiting_or_out_is_not_put_in_line_again() {
        let mut feed = Feed::default();
        feed.enqueue(request("a"));
        feed.enqueue(request("a"));
        assert_eq!(feed.pending(), 1);
        assert_eq!(feed.take_ready().len(), 1);
        feed.enqueue(request("a"));
        assert_eq!(feed.pending(), 1, "out, so not queued again");
        feed.finished("a");
        assert_eq!(feed.pending(), 0);
    }

    #[test]
    fn the_unread_remainder_is_named_from_the_trees_totals() {
        let one_group = FeedStatus {
            sites_read: 500,
            sites_total: 1_200,
            groups_failed: 0,
            pending: 0,
        };
        assert_eq!(one_group.unread(), 700);
        assert_eq!(
            one_group.unread_line().as_deref(),
            Some("700 sites are not read yet and are not searched")
        );
        let whole = FeedStatus {
            sites_read: 1_200,
            ..one_group
        };
        assert_eq!(whole.unread_line(), None);
        let many = FeedStatus {
            sites_total: 30_112,
            sites_read: 28_000,
            ..one_group
        };
        assert_eq!(
            many.unread_line().as_deref(),
            Some("2,112 sites are not read yet and are not searched")
        );
    }

    #[test]
    fn the_lane_lines_say_the_progress_while_reading_and_the_failures_when_there_are_any() {
        let reading = FeedStatus {
            sites_read: 12_500,
            sites_total: 30_112,
            groups_failed: 0,
            pending: 4,
        };
        assert_eq!(
            reading.progress_line().as_deref(),
            Some("Loaded 12,500 of 30,112 sites")
        );
        assert_eq!(reading.failure_line(), None);
        let done = FeedStatus {
            pending: 0,
            groups_failed: 3,
            ..reading
        };
        assert_eq!(done.progress_line(), None);
        assert_eq!(
            done.failure_line().as_deref(),
            Some("3 groups could not be read")
        );
        let one = FeedStatus {
            groups_failed: 1,
            ..done
        };
        assert_eq!(
            one.failure_line().as_deref(),
            Some("1 group could not be read")
        );
    }
}
