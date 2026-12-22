//! How the Tree lane reads its sites: a few requests at a time, never all at once (#1137).
//!
//! The review table needs the first page of every sub-group before it can draw a group header
//! (a group with no rows has no header), and the 30,000-site set has about 2,300 of them. Asking
//! for all of them together is 2,300 connections in flight from a desktop process with a low
//! file limit, so the reads go through this queue: at most `FEED_WIDTH` out at once, each
//! request sent once, and a read that failed is counted so the lane can say so and offer Retry.
//!
//! The same queue then reads every later page by itself (#1587): the later pages stand behind
//! the first ones, and a group the reviewer needs now goes to the front (`Feed::prefer`).

use std::collections::{BTreeSet, VecDeque};

use super::state::SitesRequest;

/// How many reads are out at once. The design's number; it was not measured against
/// another one.
pub const FEED_WIDTH: usize = 3;

/// How long one read may take before it counts as failed, in seconds.
pub const READ_TIMEOUT_SECONDS: u64 = 30;

/// The reads waiting and the reads out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Feed {
    waiting: VecDeque<SitesRequest>,
    /// The nodes of `waiting`, so asking whether a node is in line does not walk the line.
    in_line: BTreeSet<String>,
    out: BTreeSet<String>,
}

impl Feed {
    /// Whether a read of the node is already waiting or out.
    pub fn holds(&self, node: &str) -> bool {
        self.out.contains(node) || self.in_line.contains(node)
    }

    /// Whether a read of the node was sent and has not come back.
    pub fn is_out(&self, node: &str) -> bool {
        self.out.contains(node)
    }

    /// Move the node's waiting read to the front of the line (the group under the cursor, a group
    /// a jump needs). A node with no read waiting changes nothing.
    pub fn prefer(&mut self, node: &str) {
        if !self.in_line.contains(node) || self.waiting.front().is_some_and(|r| r.node == node) {
            return;
        }
        if let Some(at) = self.waiting.iter().position(|r| r.node == node) {
            if let Some(request) = self.waiting.remove(at) {
                self.waiting.push_front(request);
            }
        }
    }

    /// Put a read in line. A node already waiting or out is not put in twice: the answer says
    /// whether this read was taken, so a caller does not change the node for a read that is not
    /// coming.
    pub fn enqueue(&mut self, request: SitesRequest) -> bool {
        if self.holds(&request.node) {
            return false;
        }
        self.in_line.insert(request.node.clone());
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
            self.in_line.remove(&request.node);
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

    /// Whether a read of the node was sent and has not come back.
    pub fn is_out(&self, node: &str) -> bool {
        self.with(|f| f.is_out(node))
    }

    /// Move the node's waiting read to the front of the line.
    pub fn prefer(&self, node: &str) {
        self.with(|f| f.prefer(node));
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

/// What the lane says about the reading (#1587).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FeedStatus {
    /// Findings the table holds.
    pub sites_read: usize,
    /// Findings there are: the ones held and the ones still to come, or that could not be read.
    pub sites_total: usize,
    /// Findings a failed read left out (or left as they were before a decision).
    pub sites_failed: usize,
    /// Some findings are still on their way.
    pub loading: bool,
}

impl FeedStatus {
    /// Every finding is held and none is waited for.
    pub fn whole(&self) -> bool {
        !self.loading && self.sites_failed == 0
    }

    /// The one line on the state of the reading: "Loaded 12,500 of 30,112" while findings are
    /// missing, "30,112 findings" once every one is held.
    pub fn count_line(&self) -> String {
        if self.whole() {
            return findings(self.sites_read);
        }
        format!(
            "Loaded {} of {}",
            super::thousands(self.sites_read),
            super::thousands(self.sites_total)
        )
    }

    /// "812 findings could not be read", when a read failed.
    pub fn failure_line(&self) -> Option<String> {
        (self.sites_failed > 0)
            .then(|| format!("{} could not be read", findings(self.sites_failed)))
    }

    /// What a failed read means for the reviewer's search and counts, beside the failure line.
    pub fn failure_note(&self) -> Option<&'static str> {
        (self.sites_failed > 0).then_some("The search and the counts leave them out")
    }
}

/// "1 finding", "2,112 findings".
pub fn findings(n: usize) -> String {
    match n {
        1 => "1 finding".to_string(),
        n => format!("{} findings", super::thousands(n)),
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

    /// #1587: the group under the cursor and a group a jump needs are read before the others, and
    /// the rest keep their order.
    #[test]
    fn a_preferred_node_is_read_next_and_the_others_keep_their_order() {
        let mut feed = Feed::default();
        for n in ["a", "b", "c", "d", "e"] {
            feed.enqueue(request(n));
        }
        feed.prefer("d");
        feed.prefer("not in line");
        let sent: Vec<String> = feed.take_ready().into_iter().map(|r| r.node).collect();
        assert_eq!(sent, ["d", "a", "b"]);
        assert!(feed.is_out("d") && !feed.is_out("c") && feed.holds("c"));
        // One that is out already is not put in line again.
        feed.prefer("a");
        assert_eq!(feed.pending(), 5);
        for n in ["d", "a", "b"] {
            feed.finished(n);
        }
        let sent: Vec<String> = feed.take_ready().into_iter().map(|r| r.node).collect();
        assert_eq!(sent, ["c", "e"]);
        assert!(!feed.holds("a"));
    }

    #[test]
    fn the_unread_remainder_is_named_from_the_trees_totals() {
        let loading = FeedStatus {
            sites_read: 500,
            sites_total: 1_200,
            sites_failed: 0,
            loading: true,
        };
        assert_eq!(loading.count_line(), "Loaded 500 of 1,200");
        assert!(!loading.whole());
        let whole = FeedStatus {
            sites_read: 1_200,
            loading: false,
            ..loading
        };
        assert!(whole.whole());
        assert_eq!(whole.count_line(), "1,200 findings");
        let one = FeedStatus {
            sites_read: 1,
            sites_total: 1,
            ..whole
        };
        assert_eq!(one.count_line(), "1 finding");
        // Some could not be read: the count never reads as if that were every finding.
        let many = FeedStatus {
            sites_total: 30_112,
            sites_read: 28_000,
            sites_failed: 2_112,
            loading: false,
        };
        assert!(!many.whole());
        assert_eq!(many.count_line(), "Loaded 28,000 of 30,112");
    }

    #[test]
    fn the_lane_lines_say_the_progress_while_reading_and_the_failures_when_there_are_any() {
        let reading = FeedStatus {
            sites_read: 12_500,
            sites_total: 30_112,
            sites_failed: 0,
            loading: true,
        };
        assert_eq!(reading.count_line(), "Loaded 12,500 of 30,112");
        assert_eq!(reading.failure_line(), None);
        assert_eq!(reading.failure_note(), None);
        let done = FeedStatus {
            loading: false,
            sites_failed: 1_500,
            ..reading
        };
        assert_eq!(
            done.failure_line().as_deref(),
            Some("1,500 findings could not be read")
        );
        assert_eq!(
            done.failure_note(),
            Some("The search and the counts leave them out")
        );
        let one = FeedStatus {
            sites_failed: 1,
            ..done
        };
        assert_eq!(
            one.failure_line().as_deref(),
            Some("1 finding could not be read")
        );
    }
}
