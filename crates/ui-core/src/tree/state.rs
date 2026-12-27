//! Which nodes are open, which sites are loaded, and where the cursor is (spec section 5).
//!
//! Sites load per node, [`SITES_PAGE_SIZE`] at a time, through the sites page cursor (spec U1).
//! Opening a sub-group asks for exactly one page; "Show next 500" asks for the next one. A node
//! is never asked for twice while its first page is in flight or loaded, and the state never
//! holds a site it has not been given.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use camerata_api_types::review_view::{
    NodeCountsView, SiteRow, SitesPage, TreeLevel, TreeNodeView, TreeView, SITES_PAGE_SIZE,
};

use crate::triage::FocusMove;

use super::is_outlier;

// ── The tree's shape ──────────────────────────────────────────────────────────────────────

/// A [`TreeView`] indexed for walking: children by parent, nodes by id.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TreeIndex {
    nodes: Vec<TreeNodeView>,
    by_id: HashMap<String, usize>,
    children: HashMap<String, Vec<usize>>,
    roots: Vec<usize>,
}

impl TreeIndex {
    pub fn new(view: &TreeView) -> Self {
        let nodes = view.nodes.clone();
        let mut by_id = HashMap::with_capacity(nodes.len());
        let mut children: HashMap<String, Vec<usize>> = HashMap::new();
        let mut roots = Vec::new();
        for (i, n) in nodes.iter().enumerate() {
            by_id.insert(n.id.clone(), i);
        }
        for (i, n) in nodes.iter().enumerate() {
            match n.parent.as_ref().filter(|p| by_id.contains_key(*p)) {
                Some(parent) => children.entry(parent.clone()).or_default().push(i),
                None => roots.push(i),
            }
        }
        Self {
            nodes,
            by_id,
            children,
            roots,
        }
    }

    /// The same tree with `less` taken off the counts of the nodes it names. A node whose sites
    /// come down to none is left out, with what is under it.
    pub fn with_counts_less(&self, less: &BTreeMap<String, NodeCountsView>) -> Self {
        let nodes = self
            .nodes
            .iter()
            .filter_map(|node| {
                let Some(l) = less.get(&node.id) else {
                    return Some(node.clone());
                };
                if node.counts.sites <= l.sites {
                    return None;
                }
                let mut node = node.clone();
                let c = &mut node.counts;
                c.sites = c.sites.saturating_sub(l.sites);
                c.escalated = c.escalated.saturating_sub(l.escalated);
                c.below_the_line = c.below_the_line.saturating_sub(l.below_the_line);
                c.outliers = c.outliers.saturating_sub(l.outliers);
                c.new_since_decision = c.new_since_decision.saturating_sub(l.new_since_decision);
                c.stale = c.stale.saturating_sub(l.stale);
                c.held = c.held.saturating_sub(l.held);
                c.decided = c.decided.saturating_sub(l.decided);
                c.open = c.open.saturating_sub(l.open);
                Some(node)
            })
            .collect::<Vec<_>>();
        // A node whose parent is gone would become a top level node of its own.
        let ids: BTreeSet<String> = nodes.iter().map(|n| n.id.clone()).collect();
        let nodes = nodes
            .into_iter()
            .filter(|n| {
                n.parent
                    .as_ref()
                    .is_none_or(|p| ids.contains(p) || !self.by_id.contains_key(p))
            })
            .collect();
        Self::new(&TreeView {
            run_id: String::new(),
            group_reviewed: true,
            nodes,
            fix_names: Default::default(),
        })
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn node(&self, id: &str) -> Option<&TreeNodeView> {
        self.by_id.get(id).map(|&i| &self.nodes[i])
    }

    /// The group whose decision in force is the record `decision_id`.
    pub fn decided_by(&self, decision_id: &str) -> Option<&TreeNodeView> {
        self.nodes
            .iter()
            .find(|n| n.decision.as_ref().is_some_and(|d| d.id == decision_id))
    }

    /// The top level nodes, in tree order.
    pub fn roots(&self) -> impl Iterator<Item = &TreeNodeView> {
        self.roots.iter().map(|&i| &self.nodes[i])
    }

    /// The nodes directly under `id`, in tree order.
    pub fn children(&self, id: &str) -> impl Iterator<Item = &TreeNodeView> {
        self.children
            .get(id)
            .into_iter()
            .flatten()
            .map(|&i| &self.nodes[i])
    }

    pub fn parent_of(&self, id: &str) -> Option<&str> {
        self.node(id)
            .and_then(|n| n.parent.as_deref())
            .filter(|p| self.by_id.contains_key(*p))
    }

    /// Whether the node holds sites directly (a sub-group) and not other nodes.
    pub fn holds_sites(&self, id: &str) -> bool {
        self.node(id)
            .is_some_and(|n| n.level == TreeLevel::Subgroup)
    }

    /// The labels from the top level node down to `id`, as `(id, label)`, for the breadcrumb.
    pub fn breadcrumb(&self, id: &str) -> Vec<(String, String)> {
        self.path_to(id)
            .into_iter()
            .map(|node| {
                let label = self
                    .node(&node)
                    .map_or_else(String::new, |n| n.label.clone());
                (node, label)
            })
            .collect()
    }

    /// `id` and every node above it, root first.
    pub fn path_to(&self, id: &str) -> Vec<String> {
        let mut chain = vec![id.to_string()];
        let mut at = id;
        while let Some(parent) = self.parent_of(at) {
            chain.push(parent.to_string());
            at = parent;
        }
        chain.reverse();
        chain
    }

    /// Whether `node` is `ancestor` or sits under it.
    pub fn is_under(&self, node: &str, ancestor: &str) -> bool {
        self.path_to(node).iter().any(|n| n == ancestor)
    }

    /// Every sub-group at or under `id`, in tree order.
    pub fn subgroups_under(&self, id: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![id.to_string()];
        while let Some(at) = stack.pop() {
            if self.holds_sites(&at) {
                out.push(at.clone());
            }
            let kids: Vec<String> = self.children(&at).map(|n| n.id.clone()).collect();
            stack.extend(kids.into_iter().rev());
        }
        out
    }
}

// ── What is loaded ────────────────────────────────────────────────────────────────────────

/// Where a node's sites stand.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Load {
    #[default]
    Idle,
    /// A page was asked for and has not come back.
    Loading,
    /// The last page failed, with the server's reason. The sites that did load stay.
    Failed(String),
}

/// The sites of one node that have been loaded so far.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LoadedSites {
    /// Shared, so a table that holds the same rows takes a pointer and not a copy (#1137).
    pub rows: Vec<std::sync::Arc<SiteRow>>,
    /// Sites under the node in all, as the last page said.
    pub total: usize,
    /// Pass back for the next page; `None` once the last page is in (or before the first).
    pub next_cursor: Option<String>,
    pub load: Load,
    /// The first page has arrived at least once.
    pub first_page_in: bool,
    /// The first page is being read again after a write. The rows already loaded stay on screen
    /// until it lands (#799): emptied, the table and the detail of the row under the cursor left
    /// and came back, the page grew short for a moment and the browser clamped its scroll, so
    /// everything under the pointer moved.
    pub refreshing: bool,
    /// A decision changed rows under a closed sub-group after these were read (#1137). The
    /// table holds the rows of closed groups too, so they are kept; the lane reads the first page
    /// again in line. Only a read that starts after the mark clears it (`begin_refresh`): a page
    /// that was already on its way when the mark came may be from before the decision.
    pub stale: bool,
    /// A write was answered while a read of this closed group was out, so that read may be from
    /// before the write. The page it brings adds rows but replaces none, and the group is read
    /// again. (An open group is read again at once and its old read is told by `epoch`.)
    pub overtaken: bool,
    /// After a write: how many of the rows held before are still to be read again, so a reload
    /// keeps what was read past the first page (a jump's target, what "Read them" read).
    pub reread_left: usize,
    /// After a write: the keys held before that the re-read has not named yet. A row the server
    /// moved (a severity edit changes its place) is never named; once the pages end, or all are
    /// named, what is left here is dropped.
    pub unnamed: BTreeSet<String>,
    /// Raised by each `begin_refresh`; stamped on the reads made from the entry. A page whose
    /// stamp is older was asked for before the last write: it only adds rows.
    pub epoch: u64,
}

impl LoadedSites {
    /// Start reading the sub-group again after a write: the rows stay, and as many are read
    /// again as are held.
    pub fn begin_refresh(&mut self) {
        self.load = Load::Loading;
        self.refreshing = true;
        self.stale = false;
        self.overtaken = false;
        self.reread_left = self.rows.len();
        self.unnamed = self.rows.iter().map(|r| r.site_key.clone()).collect();
        self.epoch += 1;
    }

    /// A refresh is still reading.
    pub fn rereading(&self) -> bool {
        self.reread_left > 0 || !self.unnamed.is_empty()
    }

    /// How many more sites the node has than are loaded.
    pub fn remaining(&self) -> usize {
        self.total.saturating_sub(self.rows.len())
    }

    /// The label of the "Show next 500" row, when there is a next page.
    pub fn show_more_label(&self) -> Option<String> {
        self.next_cursor.as_ref()?;
        let next = self.remaining().min(SITES_PAGE_SIZE);
        Some(format!(
            "Show next {} of {} remaining",
            super::thousands(next),
            super::thousands(self.remaining())
        ))
    }
}

/// One read of a node's sites a host must make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SitesRequest {
    pub node: String,
    pub cursor: Option<String>,
    pub limit: usize,
    /// The entry's `epoch` when the read was made. The page that comes back carries it, so a page
    /// asked for before a write is told from the refresh's own (client side only, not the wire).
    pub epoch: u64,
}

// ── The cursor ────────────────────────────────────────────────────────────────────────────

/// One stop of the keyboard cursor.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TreeRef {
    Node(String),
    Site { node: String, key: String },
}

impl TreeRef {
    /// The node the stop is at, or the node a site is under.
    pub fn node_id(&self) -> &str {
        match self {
            Self::Node(id) | Self::Site { node: id, .. } => id,
        }
    }
}

// ── The state ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TreeState {
    /// Node ids that are open, ancestors included.
    pub open: BTreeSet<String>,
    pub loaded: super::loaded::LoadedGroups,
    pub cursor: Option<TreeRef>,
    /// Outlier site keys the reviewer ticked into a batch (spec section 5, "Tick an outlier").
    pub ticked: BTreeSet<String>,
    /// Rows decided and not read again since: see [`super::after_decision`].
    pub settling: BTreeSet<String>,
    /// Rows whose last decision, or its undo, the server has not taken yet, each with the reason
    /// when the server refused it.
    pub waiting: BTreeMap<String, Option<String>>,
    /// Carried rules the reviewer unticked out of the next place decision (D2).
    pub place_unticked: BTreeSet<String>,
    /// A sub-group the reviewer asked to enter with Enter before its first page was in: the
    /// cursor moves to its first site when the page arrives.
    pub enter_when_loaded: Option<String>,
    /// The state tab, chips and search the table shows (#1137). A row the view hides is no stop of
    /// the cursor and no row of the table.
    pub view: super::views::ViewState,
    /// The first-page reads in line and out (#1137).
    pub feed: super::feed::SharedFeed,
    /// The reviewer asked to read every page that is left (not only each sub-group's first).
    pub read_rest: bool,
    /// The table's order (#1588): under the groups, or one flat list whose stops are its rows.
    pub order: super::order::ReviewOrder,
    /// How often a door asked for the marked row to be shown, wherever the page is: the row may be
    /// the one that was marked before.
    pub looks: u32,
}

impl TreeState {
    /// The stops of the cursor, top to bottom: every top level node, and under an open node its
    /// children (or, for a sub-group, its loaded sites). In the flat order: every loaded row the
    /// view shows, and no node.
    pub fn visible(&self, index: &TreeIndex) -> Vec<TreeRef> {
        self.stops(index, true)
    }

    /// The stops with or without the view's filter (the second is where a hidden row was).
    fn stops(&self, index: &TreeIndex, filtered: bool) -> Vec<TreeRef> {
        if !self.order.grouped() {
            return self.flat_stops(index, filtered);
        }
        let mut out = Vec::new();
        // A group the view shows no row of has no line on the table: the arrows pass it by.
        let on_table = filtered.then(|| self.groups_on_table(index));
        let mut stack: Vec<String> = index.roots().map(|n| n.id.clone()).collect();
        stack.reverse();
        while let Some(id) = stack.pop() {
            if on_table.as_ref().is_some_and(|on| !on.contains(&id)) {
                continue;
            }
            out.push(TreeRef::Node(id.clone()));
            if !self.open.contains(&id) {
                continue;
            }
            if index.holds_sites(&id) {
                if let Some(loaded) = self.loaded.get(&id) {
                    out.extend(
                        loaded
                            .rows
                            .iter()
                            .filter(|r| !filtered || super::views::visible_in(&self.view, r))
                            .map(|r| TreeRef::Site {
                                node: id.clone(),
                                key: r.site_key.clone(),
                            }),
                    );
                }
            } else {
                let kids: Vec<String> = index.children(&id).map(|n| n.id.clone()).collect();
                stack.extend(kids.into_iter().rev());
            }
        }
        out
    }

    /// The groups with a row the view shows, and the ones not read yet.
    fn groups_on_table(&self, index: &TreeIndex) -> BTreeSet<String> {
        let roots: Vec<String> = index.roots().map(|n| n.id.clone()).collect();
        let subs = roots.iter().flat_map(|root| index.subgroups_under(root));
        subs.filter(|sub| self.shows_a_row_of(sub) || self.is_unread(sub))
            .flat_map(|sub| index.path_to(&sub))
            .collect()
    }

    /// Show another view. A cursor on a row the new view hides is on nothing: its group is no
    /// stand-in for one row, and may not be on the table either.
    pub fn set_view(&mut self, view: super::views::ViewState) {
        self.view = view;
        self.untick_hidden();
        if let Some(TreeRef::Site { node, key }) = self.cursor.clone() {
            let hidden = self
                .site(&node, &key)
                .is_some_and(|r| !super::views::visible_in(&self.view, r));
            if hidden {
                self.cursor = None;
            }
        }
    }

    /// Lay the table out in `order` (#1588). In the flat order a cursor on a group goes to the
    /// group's first row shown (the flat table draws no group row to stand on); a cursor on a row
    /// stays on it either way, and its groups open so that the table draws it.
    pub fn set_order(&mut self, index: &TreeIndex, order: super::order::ReviewOrder) {
        let on_row = match self.in_hand(index) {
            Some(TreeRef::Site { node, .. }) => Some(node.clone()),
            _ => None,
        };
        self.order = order;
        if order.grouped() {
            self.open
                .extend(on_row.iter().flat_map(|node| index.path_to(node)));
            return;
        }
        if let Some(TreeRef::Node(id)) = self.cursor.clone() {
            self.cursor = self.first_row_under(index, &id);
        }
    }

    /// The first row shown under `node` in the flat order, if there is one.
    fn first_row_under(&self, index: &TreeIndex, node: &str) -> Option<TreeRef> {
        self.flat_stops(index, true)
            .into_iter()
            .find(|s| matches!(s, TreeRef::Site { node: n, .. } if index.is_under(n, node)))
    }

    /// The stops of an order without group rows: every loaded row in that order, whether its group
    /// is open or not (the rows the table draws).
    pub(super) fn flat_stops(&self, index: &TreeIndex, filtered: bool) -> Vec<TreeRef> {
        let mut out: Vec<(String, &std::sync::Arc<SiteRow>)> = Vec::new();
        let mut stack: Vec<String> = index.roots().map(|n| n.id.clone()).collect();
        stack.reverse();
        while let Some(id) = stack.pop() {
            if index.holds_sites(&id) {
                if let Some(loaded) = self.loaded.get(&id) {
                    out.extend(
                        loaded
                            .rows
                            .iter()
                            .filter(|r| !filtered || super::views::visible_in(&self.view, r))
                            .map(|r| (id.clone(), r)),
                    );
                }
            } else {
                let kids: Vec<String> = index.children(&id).map(|n| n.id.clone()).collect();
                stack.extend(kids.into_iter().rev());
            }
        }
        self.order.sort_rows(&mut out, |(_, r)| &***r);
        out.into_iter()
            .map(|(node, r)| TreeRef::Site {
                node,
                key: r.site_key.clone(),
            })
            .collect()
    }

    pub fn is_open(&self, id: &str) -> bool {
        self.open.contains(id)
    }

    /// The loaded site with `key` under `node`.
    pub fn site(&self, node: &str, key: &str) -> Option<&SiteRow> {
        self.loaded
            .get(node)?
            .rows
            .iter()
            .find(|r| r.site_key == key)
            .map(|r| &**r)
    }

    /// The site the cursor is on, when it is on one.
    pub fn cursor_site(&self) -> Option<&SiteRow> {
        match self.cursor.as_ref()? {
            TreeRef::Site { node, key } => self.site(node, key),
            TreeRef::Node(_) => None,
        }
    }

    /// What kind of stop is in hand, for the key map: a cursor on nothing the table draws is no
    /// target. A row that has just left is one still, so that a key can say so.
    pub fn cursor_kind(&self, index: &TreeIndex) -> super::keys::CursorKind {
        use super::keys::CursorKind;
        match self.cursor.as_ref() {
            Some(TreeRef::Site { .. }) if self.cursor_row_left() => CursorKind::LeftSite,
            _ if self.in_hand(index).is_none() => CursorKind::None,
            None => CursorKind::None,
            Some(TreeRef::Node(_)) => CursorKind::Node,
            Some(TreeRef::Site { .. }) => {
                if self.cursor_site().is_some_and(is_outlier) {
                    CursorKind::OutlierSite
                } else {
                    CursorKind::Site
                }
            }
        }
    }

    // ── open and close ────────────────────────────────────────────────────────────────────

    /// Open `id`. A sub-group with nothing loaded asks for exactly one page (spec U1); one that
    /// is loaded or loading asks for nothing; one whose last read failed asks again.
    pub fn open_node(&mut self, index: &TreeIndex, id: &str) -> Vec<SitesRequest> {
        if index.node(id).is_none() {
            return Vec::new();
        }
        self.open.insert(id.to_string());
        if !index.holds_sites(id) {
            return Vec::new();
        }
        match self.loaded.get_mut(id) {
            None => {
                self.loaded.insert(
                    id.to_string(),
                    LoadedSites {
                        load: Load::Loading,
                        ..LoadedSites::default()
                    },
                );
                vec![SitesRequest {
                    node: id.to_string(),
                    cursor: None,
                    limit: SITES_PAGE_SIZE,
                    epoch: 0,
                }]
            }
            Some(entry) if matches!(entry.load, Load::Failed(_)) => {
                // A refresh that did not finish starts again from the first page: the cursor
                // held is from before the write, so it is not the refresh's to go on from.
                let cursor = if entry.rereading() {
                    entry.begin_refresh();
                    None
                } else {
                    entry.load = Load::Loading;
                    entry.next_cursor.clone()
                };
                vec![SitesRequest {
                    node: id.to_string(),
                    cursor,
                    limit: SITES_PAGE_SIZE,
                    epoch: entry.epoch,
                }]
            }
            // Rows read before a decision: keep them on screen and read the first page again.
            Some(entry) if entry.stale && entry.load != Load::Loading => {
                entry.begin_refresh();
                vec![SitesRequest {
                    node: id.to_string(),
                    cursor: None,
                    limit: SITES_PAGE_SIZE,
                    epoch: entry.epoch,
                }]
            }
            Some(_) => Vec::new(),
        }
    }

    /// Open every node above `id` and `id` itself (to reach a site a door names).
    pub fn open_path(&mut self, index: &TreeIndex, id: &str) -> Vec<SitesRequest> {
        let mut requests = Vec::new();
        for node in index.path_to(id) {
            requests.extend(self.open_node(index, &node));
        }
        requests
    }

    /// Close `id`. A cursor on something under it moves to `id`. What was loaded stays, so
    /// opening it again asks for nothing.
    pub fn close_node(&mut self, index: &TreeIndex, id: &str) {
        self.open.remove(id);
        let under = self
            .cursor
            .as_ref()
            .is_some_and(|c| c.node_id() != id && index.is_under(c.node_id(), id))
            || matches!(&self.cursor, Some(TreeRef::Site { node, .. }) if node == id);
        if under {
            self.cursor = Some(TreeRef::Node(id.to_string()));
        }
    }

    /// Close everything (`Shift Left`). The cursor goes to the top level node it was under.
    ///
    /// A list without groups has none to close, and no group for the cursor to go to.
    pub fn collapse_all(&mut self, index: &TreeIndex) {
        if !self.order.grouped() {
            return;
        }
        let top = self
            .cursor
            .as_ref()
            .and_then(|c| index.path_to(c.node_id()).into_iter().next());
        self.open.clear();
        if let Some(top) = top {
            self.cursor = Some(TreeRef::Node(top));
        }
    }

    // ── paging ────────────────────────────────────────────────────────────────────────────

    /// "Show next 500": the next page of `node`, when there is one and none is in flight.
    pub fn request_more(&mut self, node: &str) -> Option<SitesRequest> {
        let entry = self.loaded.get_mut(node)?;
        if entry.load == Load::Loading {
            return None;
        }
        let cursor = if matches!(entry.load, Load::Failed(_)) && entry.rereading() {
            // Same as `open_node`: a failed refresh starts again from its first page.
            entry.begin_refresh();
            None
        } else {
            let cursor = entry.next_cursor.clone()?;
            entry.load = Load::Loading;
            Some(cursor)
        };
        Some(SitesRequest {
            node: node.to_string(),
            cursor,
            limit: SITES_PAGE_SIZE,
            epoch: entry.epoch,
        })
    }

    /// A page came back. The first page replaces what was there; a later page is appended
    /// (a row already held is not added twice).
    pub fn apply_page(&mut self, page: &SitesPage) {
        let epoch = self.loaded.get(&page.node).map_or(0, |l| l.epoch);
        self.apply_page_for(page, epoch);
    }

    /// A page that came back for a read made at `epoch` (the stamp of its request).
    pub fn apply_page_for(&mut self, page: &SitesPage, epoch: u64) {
        let entry = self.loaded.entry(page.node.clone()).or_default();
        let at: std::collections::HashMap<String, usize> = entry
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| (r.site_key.clone(), i))
            .collect();
        if epoch < entry.epoch {
            // Asked for before the last write (Read them, Show next, a jump): the rows it brings
            // that are not held are added, and nothing else moves. It is not the refresh's own,
            // so it cannot end it, take from `unnamed`, replace a row a newer page brought or
            // leave the cursor at `None`.
            for row in &page.rows {
                if !at.contains_key(&row.site_key) {
                    entry.rows.push(std::sync::Arc::new(row.clone()));
                }
            }
            return;
        }
        if entry.overtaken && page.rows.iter().any(|r| at.contains_key(&r.site_key)) {
            // The first page again, perhaps read before a decision that is saved by now: it would
            // put a decided row back to undecided. The rows held stay as they are, what is new is
            // added, and the group is read again. A later page of a long group names no row that
            // is held: it goes the normal way and starts nothing again.
            for row in &page.rows {
                if !at.contains_key(&row.site_key) {
                    entry.rows.push(std::sync::Arc::new(row.clone()));
                }
            }
            entry.load = Load::Idle;
            entry.refreshing = false;
            entry.overtaken = false;
            entry.stale = true;
            return;
        }
        // A page replaces the rows it names and adds the ones it brings; it never drops a row
        // read past it (a late first page must not undo a jump, a reload keeps the rows read
        // past the first page).
        for row in &page.rows {
            let fresh = std::sync::Arc::new(row.clone());
            match at.get(&row.site_key) {
                Some(&i) => entry.rows[i] = fresh,
                None => entry.rows.push(fresh),
            }
        }
        entry.total = page.total;
        let in_refresh = entry.rereading();
        // A first page that arrives behind rows already held (late) leaves the cursor where it is.
        let behind = page.offset == 0
            && entry.rows.len() > page.rows.len()
            && !entry.refreshing
            && entry.reread_left == 0
            && !in_refresh;
        if !behind {
            entry.next_cursor.clone_from(&page.next_cursor);
        }
        entry.reread_left = entry.reread_left.saturating_sub(page.rows.len());
        for row in &page.rows {
            entry.unnamed.remove(&row.site_key);
        }
        if page.next_cursor.is_none() {
            entry.reread_left = 0;
            // The pages ended: a held row the re-read never named is not in the group any more
            // at that place (a severity edit moved it), so it must not stay with its old values.
            let never = std::mem::take(&mut entry.unnamed);
            // A cursor on one of them stays on its key: `follow_the_rows` finds it in its new group.
            entry.rows.retain(|r| !never.contains(&r.site_key));
        }
        entry.load = Load::Idle;
        entry.refreshing = false;
        entry.overtaken = false;
        entry.first_page_in = true;
        if self.enter_when_loaded.as_deref() == Some(page.node.as_str()) {
            self.enter_when_loaded = None;
            let shown = |r: &&SiteRow| super::views::visible_in(&self.view, r);
            if let Some(first) = page.rows.iter().find(shown) {
                self.cursor = Some(TreeRef::Site {
                    node: page.node.clone(),
                    key: first.site_key.clone(),
                });
            }
        }
        self.settled(page.rows.iter().map(|r| &r.site_key));
        self.untick_hidden();
    }

    /// A read failed. The sites that did load stay; the node shows the reason and a Retry.
    pub fn apply_failure(&mut self, node: &str, message: &str) {
        let epoch = self.loaded.get(node).map_or(0, |l| l.epoch);
        self.apply_failure_for(node, message, epoch);
    }

    /// A read made at `epoch` failed. A read asked for before the last write that fails says
    /// nothing about the refresh, whose own read is still out.
    pub fn apply_failure_for(&mut self, node: &str, message: &str, epoch: u64) {
        if self.loaded.get(node).is_some_and(|l| epoch < l.epoch) {
            return;
        }
        let entry = self.loaded.entry(node.to_string()).or_default();
        entry.load = Load::Failed(message.to_string());
        entry.refreshing = false;
        entry.overtaken = false;
        self.settle_group(node);
        if self.enter_when_loaded.as_deref() == Some(node) {
            self.enter_when_loaded = None;
        }
    }

    /// A decision changed rows at and under `id`: ask again for each sub-group that is open (the
    /// first page; the later ones follow while `reread_left` says so). Closed sub-groups are
    /// marked by `mark_changed_stale` once the tree is read again; a read of one that is out now
    /// is marked as overtaken by the write.
    pub fn reload_under(&mut self, index: &TreeIndex, id: &str) -> Vec<SitesRequest> {
        let mut requests = Vec::new();
        for sub in index.subgroups_under(id) {
            let Some(kept) = self.loaded.get_mut(&sub) else {
                continue;
            };
            if self.open.contains(&sub) {
                // The rows stay on screen and are replaced as the pages come back.
                kept.begin_refresh();
                requests.push(SitesRequest {
                    node: sub,
                    cursor: None,
                    limit: SITES_PAGE_SIZE,
                    epoch: kept.epoch,
                });
            } else if kept.load == Load::Loading {
                kept.overtaken = true;
            }
        }
        requests
    }

    /// Whether some sub-group has rows from before a write to read again, or is reading them.
    pub fn rereading(&self) -> bool {
        self.loaded.values().any(|l| l.stale || l.rereading())
    }

    /// The tree was read again after a write: mark stale each closed sub-group whose node changed
    /// (and only those), so the lane reads it again in line.
    pub fn mark_changed_stale(&mut self, old: &TreeIndex, new: &TreeIndex) {
        let subs: Vec<String> = new
            .roots()
            .map(|n| n.id.clone())
            .collect::<Vec<_>>()
            .iter()
            .flat_map(|root| new.subgroups_under(root))
            .collect();
        let changed: BTreeSet<&String> = subs
            .iter()
            .filter(|sub| old.node(sub.as_str()) != new.node(sub.as_str()))
            .collect();
        // A decision on a row changes the rows of other rules at its place (a carried row is
        // promoted), in groups whose own node did not move. The places are those of the held rows
        // of the groups the decision changed, open or closed. Partial: a changed group with more
        // sites than are held has rows at places that are not held, so a group sharing one of
        // those is not found until the node counts say so.
        let places: BTreeSet<(String, String, usize)> = changed
            .iter()
            .filter_map(|id| self.loaded.get(id.as_str()))
            .flat_map(|l| l.rows.iter())
            .map(|r| (r.repo.clone(), r.path.clone(), r.line))
            .collect();
        for sub in &subs {
            if self.open.contains(sub) {
                continue;
            }
            let Some(kept) = self.loaded.get_mut(sub) else {
                continue;
            };
            let at_a_place = kept
                .rows
                .iter()
                .any(|r| places.contains(&(r.repo.clone(), r.path.clone(), r.line)));
            if changed.contains(sub) || at_a_place {
                kept.stale = true;
            }
        }
    }

    // ── the cursor ────────────────────────────────────────────────────────────────────────

    /// Where the cursor is among `visible`: its index, or the first stop when it is on nothing
    /// that shows.
    pub fn resolve_cursor(&self, visible: &[TreeRef]) -> usize {
        self.cursor
            .as_ref()
            .and_then(|c| visible.iter().position(|v| v == c))
            .unwrap_or(0)
    }

    /// Move the cursor one stop. No wrap-around (the Queue's rule: a held key must not restart
    /// at the top and read as if it were still making progress).
    pub fn move_cursor(&mut self, index: &TreeIndex, dir: FocusMove) {
        let visible = self.visible(index);
        if visible.is_empty() {
            return;
        }
        // With no cursor, or one on something that no longer shows, the first press lands on the
        // first stop in either direction.
        let on_screen = self
            .cursor
            .as_ref()
            .and_then(|c| visible.iter().position(|v| v == c));
        let Some(at) = on_screen else {
            // A row a decision just hid (the cursor still names it): go to the next shown stop
            // after where it was, or the one before it, or its group; never to the top.
            if let Some(near) = self.stop_near_hidden_cursor(index, &visible, dir) {
                self.cursor = Some(near);
            } else {
                self.cursor = Some(visible[0].clone());
            }
            return;
        };
        let to = match dir {
            FocusMove::Up => at.saturating_sub(1),
            FocusMove::Down => (at + 1).min(visible.len() - 1),
        };
        self.cursor = Some(visible[to].clone());
    }

    /// Where the cursor goes from a row or a group the table does not draw any more: the next stop
    /// after it (Down) or the one before it (Up), else the group of the row, else the nearest stop
    /// on the other side. `None` when the cursor is on nothing the tree knows.
    fn stop_near_hidden_cursor(
        &self,
        index: &TreeIndex,
        visible: &[TreeRef],
        dir: FocusMove,
    ) -> Option<TreeRef> {
        let cursor = self.cursor.as_ref()?;
        // The flat order draws no group: from one, to its first row, never to the top of the table.
        if let (TreeRef::Node(id), false) = (cursor, self.order.grouped()) {
            return self.first_row_under(index, id);
        }
        let on_view: std::collections::HashSet<&TreeRef> = visible.iter().collect();
        let shown = |s: &&TreeRef| on_view.contains(*s);
        let group = TreeRef::Node(cursor.node_id().to_string());
        let group = Some(&group).filter(shown).cloned();
        let all = self.stops(index, false);
        // The row is no longer held at all: its group, or the top when that has gone too.
        let Some(was) = all.iter().position(|s| s == cursor) else {
            return group;
        };
        let after = all[was + 1..].iter().find(shown);
        let before = all[..was].iter().rev().find(shown);
        match dir {
            FocusMove::Down => after.cloned().or(group).or_else(|| before.cloned()),
            FocusMove::Up => before.cloned().or(group).or_else(|| after.cloned()),
        }
    }

    /// Put the cursor on `node`.
    pub fn focus_node(&mut self, node: &str) {
        self.cursor = Some(TreeRef::Node(node.to_string()));
    }

    /// Put the cursor on a site.
    pub fn focus_site(&mut self, node: &str, key: &str) {
        self.cursor = Some(TreeRef::Site {
            node: node.to_string(),
            key: key.to_string(),
        });
    }

    /// The cursor, when an arrow or Enter may start from it.
    fn standing_on(&self, index: &TreeIndex) -> Option<TreeRef> {
        self.cursor
            .as_ref()
            .filter(|c| self.can_stand_on(index, c))
            .cloned()
    }

    /// `Right`: open a closed node; on an open node, step into its first child (its first node,
    /// or for a sub-group its first site).
    pub fn press_right(&mut self, index: &TreeIndex) -> Vec<SitesRequest> {
        let Some(TreeRef::Node(id)) = self.standing_on(index) else {
            return Vec::new();
        };
        if !self.is_open(&id) {
            return self.open_node(index, &id);
        }
        self.step_into(index, &id);
        Vec::new()
    }

    /// `Left`: close an open node; on a closed node go to its parent; on a site go to its node.
    pub fn press_left(&mut self, index: &TreeIndex) {
        // The flat order has no group to step out to.
        if !self.order.grouped() && matches!(self.cursor, Some(TreeRef::Site { .. })) {
            return;
        }
        match self.standing_on(index) {
            Some(TreeRef::Site { node, .. }) => self.focus_node(&node),
            Some(TreeRef::Node(id)) => {
                if self.is_open(&id) {
                    self.close_node(index, &id);
                } else if let Some(parent) = index.parent_of(&id) {
                    let parent = parent.to_string();
                    self.focus_node(&parent);
                }
            }
            None => {}
        }
    }

    /// `Enter` on a node: open it when closed, then move to its first child. A sub-group whose
    /// page has not come back moves in when it does.
    pub fn press_enter(&mut self, index: &TreeIndex) -> Vec<SitesRequest> {
        let Some(TreeRef::Node(id)) = self.standing_on(index) else {
            return Vec::new();
        };
        let mut requests = Vec::new();
        if !self.is_open(&id) {
            requests = self.open_node(index, &id);
        }
        if index.holds_sites(&id)
            && self
                .loaded
                .get(&id)
                .is_none_or(|l| l.rows.is_empty() && l.load != Load::Idle)
        {
            self.enter_when_loaded = Some(id);
        } else {
            self.step_into(index, &id);
        }
        requests
    }

    fn step_into(&mut self, index: &TreeIndex, id: &str) {
        let visible = self.visible(index);
        let Some(at) = visible
            .iter()
            .position(|v| matches!(v, TreeRef::Node(n) if n == id))
        else {
            return;
        };
        if let Some(next) = visible.get(at + 1) {
            let child = match next {
                TreeRef::Node(n) => index.parent_of(n) == Some(id),
                TreeRef::Site { node, .. } => node == id,
            };
            if child {
                self.cursor = Some(next.clone());
            }
        }
    }

    // ── ticks ─────────────────────────────────────────────────────────────────────────────

    /// Tick or untick a carried rule into the next place decision. A held rule is locked out.
    pub fn toggle_carried(
        &mut self,
        rule: &camerata_api_types::review_view::CarriedRuleView,
    ) -> bool {
        let mut ticks = super::place::PlaceTicks {
            unticked: std::mem::take(&mut self.place_unticked),
        };
        let changed = ticks.toggle(rule);
        self.place_unticked = ticks.unticked;
        changed
    }

    /// Tick or untick an outlier into the batch. A site that is not an outlier is not ticked.
    pub fn toggle_tick(&mut self, key: &str, row: &SiteRow) -> bool {
        if !is_outlier(row) {
            return false;
        }
        if !self.ticked.remove(key) {
            self.ticked.insert(key.to_string());
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::review_fixtures::dataset_30k;
    use crate::tree::tests::data;
    use camerata_api_types::review_view::Marker;

    fn index() -> TreeIndex {
        TreeIndex::new(&data().tree)
    }

    fn first_subgroup() -> String {
        data()
            .tree
            .nodes
            .iter()
            .find(|n| n.level == TreeLevel::Subgroup && !n.thrown_out && n.counts.sites > 3)
            .map(|n| n.id.clone())
            .expect("a rule group")
    }

    fn fulfil(state: &mut TreeState, req: &SitesRequest) {
        let page = data()
            .sites_page(&req.node, req.cursor.as_deref(), req.limit)
            .expect("the node exists");
        state.apply_page(&page);
    }

    /// #1137: the view (state tab, chips, search) hides rows from the keyboard cursor too, so a
    /// key never lands on a row the table does not show.
    #[test]
    fn a_row_the_view_hides_is_not_a_stop_of_the_cursor() {
        use super::super::views::{StateTab, ViewState};
        let idx = index();
        let sub = first_subgroup();
        let mut st = TreeState::default();
        let reqs = st.open_path(&idx, &sub);
        fulfil(&mut st, &reqs[0]);
        let all_stops = st.visible(&idx).len();
        let rows = st.loaded[&sub].rows.clone();
        let decided: Vec<_> = rows.iter().filter(|r| r.decision.is_some()).collect();
        assert!(
            !decided.is_empty() && decided.len() < rows.len(),
            "a mixed sub-group"
        );

        st.set_view(ViewState {
            tab: StateTab::Unresolved,
            ..ViewState::default()
        });
        let stops = st.visible(&idx);
        assert_eq!(stops.len(), all_stops - decided.len());
        for r in &decided {
            assert!(!stops.contains(&TreeRef::Site {
                node: sub.clone(),
                key: r.site_key.clone()
            }));
        }
    }

    /// #1137: an outlier ticked into the next batch is unticked when a view hides its row.
    #[test]
    fn a_view_that_hides_a_ticked_outlier_unticks_it() {
        use super::super::views::{StateTab, ViewState};
        let idx = index();
        let sub = first_subgroup();
        let mut st = TreeState::default();
        let reqs = st.open_path(&idx, &sub);
        fulfil(&mut st, &reqs[0]);
        let decided = st.loaded[&sub]
            .rows
            .iter()
            .find(|r| r.decision.is_some())
            .unwrap()
            .site_key
            .clone();
        let open_row = st.loaded[&sub]
            .rows
            .iter()
            .find(|r| r.decision.is_none())
            .unwrap()
            .site_key
            .clone();
        st.ticked.insert(decided.clone());
        st.ticked.insert(open_row.clone());
        st.set_view(ViewState {
            tab: StateTab::Unresolved,
            ..ViewState::default()
        });
        assert!(!st.ticked.contains(&decided), "hidden, so unticked");
        assert!(st.ticked.contains(&open_row), "shown, so still ticked");
    }

    #[test]
    fn a_view_that_hides_the_cursor_row_leaves_the_cursor_on_nothing() {
        use super::super::views::{StateTab, ViewState};
        let idx = index();
        let sub = first_subgroup();
        let mut st = TreeState::default();
        let reqs = st.open_path(&idx, &sub);
        fulfil(&mut st, &reqs[0]);
        let decided = st.loaded[&sub]
            .rows
            .iter()
            .find(|r| r.decision.is_some())
            .unwrap()
            .site_key
            .clone();
        st.focus_site(&sub, &decided);
        st.set_view(ViewState {
            tab: StateTab::Unresolved,
            ..ViewState::default()
        });
        assert_eq!(st.cursor, None);
        // A view that still shows the row leaves the cursor where it is.
        st.set_view(ViewState::default());
        let key = st.loaded.values().next().unwrap().rows[0].site_key.clone();
        let node = st.loaded.keys().next().unwrap().clone();
        st.focus_site(&node, &key);
        st.set_view(ViewState::default());
        assert_eq!(st.cursor, Some(TreeRef::Site { node, key }));
    }

    fn st_decision_for_test() -> camerata_api_types::review_view::DecisionView {
        let row = crate::test_support::review_fixtures::dataset_base()
            .rows
            .iter()
            .find_map(|r| r.decision.clone())
            .expect("the base set has a decided row");
        row
    }

    /// #1137: working down the Unresolved tab, a decision hides the row the cursor is on; the
    /// next Down goes to the next shown row after it, not to the top of the table.
    #[test]
    fn after_a_decision_hides_the_cursor_row_down_goes_to_the_next_shown_row() {
        use super::super::views::{StateTab, ViewState};
        let idx = index();
        let sub = first_subgroup();
        let mut st = TreeState::default();
        let reqs = st.open_path(&idx, &sub);
        fulfil(&mut st, &reqs[0]);
        st.set_view(ViewState {
            tab: StateTab::Unresolved,
            ..ViewState::default()
        });
        let shown: Vec<String> = st
            .visible(&idx)
            .into_iter()
            .filter_map(|r| match r {
                TreeRef::Site { key, .. } => Some(key),
                TreeRef::Node(_) => None,
            })
            .collect();
        assert!(shown.len() >= 4, "{} undecided rows", shown.len());
        st.focus_site(&sub, &shown[2]);
        // The decision lands: the row is decided and the Unresolved tab hides it.
        let decided = st.loaded.get_mut(&sub).unwrap();
        let row = decided
            .rows
            .iter_mut()
            .find(|r| r.site_key == shown[2])
            .unwrap();
        let template = std::sync::Arc::make_mut(row);
        template.decision = Some(st_decision_for_test());
        assert!(!st.visible(&idx).contains(&TreeRef::Site {
            node: sub.clone(),
            key: shown[2].clone()
        }));
        st.move_cursor(&idx, FocusMove::Down);
        assert_eq!(
            st.cursor,
            Some(TreeRef::Site {
                node: sub.clone(),
                key: shown[3].clone()
            }),
            "the row after the decided one"
        );
        // Up from a hidden cursor row goes to the row before it.
        st.focus_site(&sub, &shown[3]);
        let row = st
            .loaded
            .get_mut(&sub)
            .unwrap()
            .rows
            .iter_mut()
            .find(|r| r.site_key == shown[3])
            .unwrap();
        std::sync::Arc::make_mut(row).decision = Some(st_decision_for_test());
        st.move_cursor(&idx, FocusMove::Up);
        assert_eq!(
            st.cursor,
            Some(TreeRef::Site {
                node: sub,
                key: shown[1].clone()
            })
        );
    }

    #[test]
    fn opening_a_category_or_a_rule_asks_for_no_sites() {
        let idx = index();
        let mut st = TreeState::default();
        let cat = idx.roots().next().unwrap().id.clone();
        assert!(st.open_node(&idx, &cat).is_empty());
        let rule = idx.children(&cat).next().unwrap().id.clone();
        assert!(st.open_node(&idx, &rule).is_empty());
        assert!(
            st.loaded.is_empty(),
            "nothing is loaded until a rule group opens"
        );
    }

    #[test]
    fn tree_never_requests_more_than_one_sites_page_per_open() {
        // The biggest node of the 30,000 site set: far more than one page of sites.
        let ds = dataset_30k();
        let idx = TreeIndex::new(&ds.tree);
        let big = ds
            .tree
            .nodes
            .iter()
            .filter(|n| n.level == TreeLevel::Subgroup)
            .max_by_key(|n| n.counts.sites)
            .unwrap()
            .id
            .clone();
        let total = ds
            .tree
            .nodes
            .iter()
            .find(|n| n.id == big)
            .unwrap()
            .counts
            .sites;
        let mut st = TreeState::default();
        let reqs = st.open_node(&idx, &big);
        assert_eq!(reqs.len(), 1, "one page per open");
        assert_eq!(reqs[0].limit, SITES_PAGE_SIZE);
        assert_eq!(reqs[0].cursor, None, "the first page");
        // While the page is in flight, opening again asks for nothing.
        assert!(st.open_node(&idx, &big).is_empty());
        assert!(
            st.request_more(&big).is_none(),
            "no second page while one is in flight"
        );
        let page = ds.sites_page(&big, None, SITES_PAGE_SIZE).unwrap();
        st.apply_page(&page);
        assert!(st.loaded[&big].rows.len() <= SITES_PAGE_SIZE);
        if total > SITES_PAGE_SIZE {
            // Loaded: opening again, closing and opening again ask for nothing.
            assert!(st.open_node(&idx, &big).is_empty());
            st.close_node(&idx, &big);
            assert!(st.open_node(&idx, &big).is_empty());
            // "Show next 500" asks for exactly the next page.
            let more = st.request_more(&big).expect("a next page");
            assert_eq!(more.cursor, page.next_cursor);
            assert!(st.request_more(&big).is_none(), "and not twice");
        }
    }

    #[test]
    fn the_show_more_row_counts_what_is_left() {
        let ds = dataset_30k();
        let idx = TreeIndex::new(&ds.tree);
        let big = ds
            .tree
            .nodes
            .iter()
            .filter(|n| n.level == TreeLevel::Subgroup)
            .max_by_key(|n| n.counts.sites)
            .unwrap()
            .id
            .clone();
        let mut st = TreeState::default();
        st.open_node(&idx, &big);
        // A node of 600 sites, standing in for a big one.
        let mut page = ds.sites_page(&big, None, 5).unwrap();
        page.total = 600;
        page.next_cursor = Some("c".to_string());
        st.apply_page(&page);
        let label = st.loaded[&big].show_more_label().unwrap();
        assert_eq!(label, "Show next 500 of 595 remaining");
    }

    #[test]
    fn a_failed_page_keeps_what_loaded_and_asks_again_on_the_next_open() {
        let idx = index();
        let sub = first_subgroup();
        let mut st = TreeState::default();
        let req = st.open_node(&idx, &sub).remove(0);
        fulfil(&mut st, &req);
        let loaded = st.loaded[&sub].rows.len();
        assert!(loaded > 0);
        st.apply_failure(&sub, "The request failed with status 500.");
        assert_eq!(st.loaded[&sub].rows.len(), loaded, "the sites stay");
        assert!(matches!(st.loaded[&sub].load, Load::Failed(_)));
        assert_eq!(st.open_node(&idx, &sub).len(), 1, "a Retry asks once");
        assert!(st.open_node(&idx, &sub).is_empty());
    }

    #[test]
    fn only_the_top_level_shows_until_a_node_opens_and_a_sub_group_shows_its_loaded_sites() {
        let idx = index();
        let sub = first_subgroup();
        let mut st = TreeState::default();
        let collapsed = st.visible(&idx);
        assert_eq!(collapsed.len(), idx.roots().count());
        assert!(collapsed.iter().all(|r| matches!(r, TreeRef::Node(_))));

        let reqs = st.open_path(&idx, &sub);
        assert_eq!(reqs.len(), 1);
        fulfil(&mut st, &reqs[0]);
        let visible = st.visible(&idx);
        let sites = visible
            .iter()
            .filter(|r| matches!(r, TreeRef::Site { .. }))
            .count();
        assert_eq!(sites, st.loaded[&sub].rows.len());
        // The sub-group's sites sit right under it.
        let at = visible
            .iter()
            .position(|r| *r == TreeRef::Node(sub.clone()))
            .unwrap();
        assert!(matches!(&visible[at + 1], TreeRef::Site { node, .. } if *node == sub));
    }

    #[test]
    fn the_cursor_moves_one_stop_and_does_not_wrap() {
        let idx = index();
        let mut st = TreeState::default();
        st.move_cursor(&idx, FocusMove::Down);
        let first = idx.roots().next().unwrap().id.clone();
        let second = idx.roots().nth(1).unwrap().id.clone();
        assert_eq!(
            st.cursor,
            Some(TreeRef::Node(first.clone())),
            "from nothing: the first stop"
        );
        st.move_cursor(&idx, FocusMove::Down);
        assert_eq!(st.cursor, Some(TreeRef::Node(second)));
        st.move_cursor(&idx, FocusMove::Up);
        st.move_cursor(&idx, FocusMove::Up);
        assert_eq!(
            st.cursor,
            Some(TreeRef::Node(first)),
            "no wrap past the top"
        );
        let last = st.visible(&idx).last().cloned().unwrap();
        st.cursor = Some(last.clone());
        st.move_cursor(&idx, FocusMove::Down);
        assert_eq!(st.cursor, Some(last), "no wrap past the bottom");
    }

    #[test]
    fn right_opens_then_steps_in_and_left_steps_out_then_closes_then_goes_up() {
        let idx = index();
        let sub = first_subgroup();
        let rule = idx.parent_of(&sub).unwrap().to_string();
        let cat = idx.parent_of(&rule).unwrap().to_string();
        let mut st = TreeState::default();
        st.focus_node(&cat);
        assert!(
            st.press_right(&idx).is_empty(),
            "a category opens with no read"
        );
        assert!(st.is_open(&cat));
        st.press_right(&idx);
        let first_child = idx.children(&cat).next().unwrap().id.clone();
        assert_eq!(
            st.cursor,
            Some(TreeRef::Node(first_child)),
            "steps into the first rule"
        );
        // Left on that closed rule goes to its category; Left on the open category closes it.
        st.press_left(&idx);
        assert_eq!(st.cursor, Some(TreeRef::Node(cat.clone())));
        st.press_left(&idx);
        assert!(!st.is_open(&cat));

        // A sub-group's Right asks for one page; Left on a site goes to its sub-group.
        let reqs = st.open_path(&idx, &sub);
        fulfil(&mut st, &reqs[0]);
        st.focus_node(&sub);
        st.press_right(&idx);
        let TreeRef::Site { node, key } = st.cursor.clone().unwrap() else {
            panic!("the cursor steps onto the first site");
        };
        assert_eq!(node, sub);
        assert_eq!(key, st.loaded[&sub].rows[0].site_key);
        st.press_left(&idx);
        assert_eq!(st.cursor, Some(TreeRef::Node(sub)));
    }

    #[test]
    fn enter_on_a_sub_group_whose_page_is_in_flight_moves_in_when_it_arrives() {
        let idx = index();
        let sub = first_subgroup();
        let mut st = TreeState::default();
        st.open_path(&idx, idx.parent_of(&sub).unwrap());
        st.focus_node(&sub);
        let reqs = st.press_enter(&idx);
        assert_eq!(reqs.len(), 1);
        assert_eq!(
            st.cursor,
            Some(TreeRef::Node(sub.clone())),
            "nothing to enter yet"
        );
        fulfil(&mut st, &reqs[0]);
        assert!(
            matches!(st.cursor, Some(TreeRef::Site { .. })),
            "the first site is focused"
        );
        assert_eq!(st.enter_when_loaded, None);
    }

    #[test]
    fn closing_a_node_pulls_the_cursor_up_from_what_it_hid_and_keeps_what_loaded() {
        let idx = index();
        let sub = first_subgroup();
        let rule = idx.parent_of(&sub).unwrap().to_string();
        let mut st = TreeState::default();
        let reqs = st.open_path(&idx, &sub);
        fulfil(&mut st, &reqs[0]);
        let key = st.loaded[&sub].rows[0].site_key.clone();
        st.focus_site(&sub, &key);
        st.close_node(&idx, &rule);
        assert_eq!(st.cursor, Some(TreeRef::Node(rule.clone())));
        assert!(st.loaded.contains_key(&sub), "the page is kept");
        assert!(st.open_node(&idx, &rule).is_empty());
    }

    #[test]
    fn shift_left_closes_everything_and_lands_on_the_category() {
        let idx = index();
        let sub = first_subgroup();
        let cat = idx.path_to(&sub)[0].clone();
        let mut st = TreeState::default();
        let reqs = st.open_path(&idx, &sub);
        fulfil(&mut st, &reqs[0]);
        st.focus_node(&sub);
        st.collapse_all(&idx);
        assert!(st.open.is_empty());
        assert_eq!(st.cursor, Some(TreeRef::Node(cat)));
    }

    #[test]
    fn a_decision_reloads_only_the_open_sub_groups_under_the_node() {
        let idx = index();
        let sub = first_subgroup();
        let rule = idx.parent_of(&sub).unwrap().to_string();
        let mut st = TreeState::default();
        let reqs = st.open_path(&idx, &sub);
        fulfil(&mut st, &reqs[0]);
        let again = st.reload_under(&idx, &rule);
        assert_eq!(again.len(), 1, "the one open rule group asks again");
        assert_eq!(again[0].node, sub);
        assert_eq!(again[0].cursor, None);
        st.close_node(&idx, &sub);
        let mut st2 = TreeState::default();
        let reqs = st2.open_path(&idx, &sub);
        fulfil(&mut st2, &reqs[0]);
        st2.close_node(&idx, &sub);
        assert!(
            st2.reload_under(&idx, &rule).is_empty(),
            "a closed rule group asks for nothing"
        );
        // Marked stale only when the tree says the node changed (`mark_changed_stale`).
        let mut tree = data().tree.clone();
        tree.nodes
            .iter_mut()
            .find(|n| n.id == sub)
            .unwrap()
            .counts
            .outliers += 1;
        st2.mark_changed_stale(&idx, &TreeIndex::new(&tree));
        assert!(
            st2.loaded[&sub].stale,
            "and keeps its rows, marked stale (the table holds closed groups too, #1137)"
        );
        // Opening it reads the first page again; a group that is not stale asks for nothing.
        let on_open = st2.open_node(&idx, &sub);
        assert_eq!(on_open.len(), 1, "a stale group is read again when opened");
        assert_eq!(on_open[0].cursor, None);
        assert!(!st2.loaded[&sub].stale);
        assert!(
            st2.open_node(&idx, &sub).is_empty(),
            "and then it is current"
        );
    }

    /// #799: a reload after a write keeps the loaded rows on screen until the new first page
    /// replaces them, so neither the table nor the detail of the row under the cursor leaves and
    /// comes back under the pointer.
    #[test]
    fn a_reload_keeps_the_rows_on_screen_until_the_new_page_lands() {
        let idx = index();
        let sub = first_subgroup();
        let rule = idx.parent_of(&sub).unwrap().to_string();
        let mut st = TreeState::default();
        let reqs = st.open_path(&idx, &sub);
        fulfil(&mut st, &reqs[0]);
        let before = st.loaded[&sub].rows.clone();
        assert!(!before.is_empty());

        let again = st.reload_under(&idx, &rule);
        let during = &st.loaded[&sub];
        assert_eq!(
            during.rows, before,
            "the rows stay while the page is read again"
        );
        assert_eq!(during.load, Load::Loading);
        assert!(during.refreshing);

        fulfil(&mut st, &again[0]);
        let after = &st.loaded[&sub];
        assert!(!after.refreshing);
        assert_eq!(after.load, Load::Idle);
        assert_eq!(
            after.rows.len(),
            before.len(),
            "the new page replaced the rows, once"
        );

        // A failed reload keeps the rows and stops refreshing.
        let _ = st.reload_under(&idx, &rule);
        st.apply_failure(&sub, "the server did not answer");
        assert_eq!(st.loaded[&sub].rows.len(), before.len());
        assert!(!st.loaded[&sub].refreshing);
    }

    /// The biggest sub-group of the 30k fixture, with every page of it read.
    fn big_subgroup_held_whole() -> (
        crate::test_support::review_fixtures::ReviewDataSet,
        TreeIndex,
        TreeState,
        String,
    ) {
        use crate::test_support::review_fixtures::dataset_30k;
        let ds = dataset_30k();
        let idx = TreeIndex::new(&ds.tree);
        let sub = idx
            .roots()
            .flat_map(|r| idx.subgroups_under(&r.id))
            .max_by_key(|s| idx.node(s).map_or(0, |n| n.counts.sites))
            .unwrap();
        let mut st = TreeState::default();
        let mut cursor: Option<String> = None;
        let _ = st.open_path(&idx, &sub);
        loop {
            let page = ds
                .sites_page(&sub, cursor.as_deref(), SITES_PAGE_SIZE)
                .unwrap();
            let next = page.next_cursor.clone();
            st.apply_page(&page);
            match next {
                Some(c) => cursor = Some(c),
                None => break,
            }
        }
        assert!(st.loaded[&sub].rows.len() > SITES_PAGE_SIZE + 100);
        (ds, idx, st, sub)
    }

    /// #1137 round 3: a decision reloads the first page of an open sub-group, and the rows read
    /// past it (the row a jump landed on, everything "Read them" read) stay, and so does the
    /// cursor on one of them.
    #[test]
    fn a_reload_keeps_the_rows_read_past_the_first_page_and_the_cursor_on_one() {
        let (ds, idx, mut st, sub) = big_subgroup_held_whole();
        // Every other sub-group has had its first read, so only this one is asked for below.
        crate::test_support::review_fixtures::read_first_pages(&ds, &idx, &mut st);
        let held = st.loaded[&sub].rows.len();
        let key = st.loaded[&sub].rows[SITES_PAGE_SIZE + 50].site_key.clone();
        st.focus_site(&sub, &key);
        let root = idx.path_to(&sub)[0].clone();
        // The write asks for the first page again, and only the first page is back yet.
        let mut asked = st.reload_under(&idx, &root);
        assert_eq!(asked.len(), 1);
        let first = ds.sites_page(&sub, None, SITES_PAGE_SIZE).unwrap();
        st.apply_page(&first);
        assert!(
            st.site(&sub, &key).is_some(),
            "the row past the first page is still held"
        );
        assert_eq!(
            st.cursor,
            Some(TreeRef::Site {
                node: sub.clone(),
                key: key.clone()
            })
        );
        // Down from there does not land on the top of the table.
        st.move_cursor(&idx, FocusMove::Down);
        assert_ne!(
            st.cursor,
            st.visible(&idx).first().cloned(),
            "Down went to the top"
        );
        // The reload then asks for the pages it had, until it holds as many as before.
        let mut rounds = 0;
        loop {
            let more = crate::tree::table::first_pages_to_read(&idx, &mut st);
            asked.extend(more.clone());
            if more.is_empty() {
                break;
            }
            for r in more {
                st.feed.finished(&r.node);
                st.apply_page(
                    &ds.sites_page(&r.node, r.cursor.as_deref(), r.limit)
                        .unwrap(),
                );
            }
            rounds += 1;
            assert!(rounds < 50, "the reload does not end");
        }
        assert_eq!(st.loaded[&sub].rows.len(), held, "as many rows as before");
        assert!(
            asked.len() >= 2,
            "the later pages were asked for again: {asked:?}"
        );
    }

    #[test]
    fn only_an_outlier_can_be_ticked_and_ticking_twice_unticks() {
        let outlier = data()
            .rows
            .iter()
            .find(|r| r.markers.contains(&Marker::Outlier))
            .unwrap();
        let plain = data().rows.iter().find(|r| r.markers.is_empty()).unwrap();
        let mut st = TreeState::default();
        assert!(!st.toggle_tick(&plain.site_key, plain));
        assert!(st.ticked.is_empty());
        assert!(st.toggle_tick(&outlier.site_key, outlier));
        assert!(st.ticked.contains(&outlier.site_key));
        assert!(st.toggle_tick(&outlier.site_key, outlier));
        assert!(st.ticked.is_empty());
    }

    #[test]
    fn the_cursor_kind_tells_a_node_a_site_and_an_outlier_apart() {
        use crate::tree::keys::CursorKind;
        let idx = index();
        let st = TreeState::default();
        assert_eq!(st.cursor_kind(&idx), CursorKind::None);
        let mut st = TreeState::default();
        // A sub-group that holds an outlier on its first page.
        let (sub, outlier) = data()
            .tree
            .nodes
            .iter()
            .filter(|n| n.level == TreeLevel::Subgroup && n.counts.outliers > 0)
            .find_map(|n| {
                let page = data().sites_page(&n.id, None, SITES_PAGE_SIZE)?;
                let r = page
                    .rows
                    .iter()
                    .find(|r| r.markers.contains(&Marker::Outlier))?;
                Some((n.id.clone(), r.site_key.clone()))
            })
            .expect("an outlier on a first page");
        let reqs = st.open_path(&idx, &sub);
        let cat = idx.path_to(&sub)[0].clone();
        st.focus_node(&cat);
        assert_eq!(st.cursor_kind(&idx), CursorKind::None, "no line yet");
        fulfil(&mut st, &reqs[0]);
        assert_eq!(st.cursor_kind(&idx), CursorKind::Node);
        st.focus_site(&sub, &outlier);
        assert_eq!(st.cursor_kind(&idx), CursorKind::OutlierSite);
        let plain = st.loaded[&sub]
            .rows
            .iter()
            .find(|r| !r.markers.contains(&Marker::Outlier))
            .map(|r| r.site_key.clone());
        if let Some(plain) = plain {
            st.focus_site(&sub, &plain);
            assert_eq!(st.cursor_kind(&idx), CursorKind::Site);
        }
    }
    /// #1137 round 4: a severity edit moves a row on the server, so a re-read of a partly read
    /// sub-group no longer names it. The row must not stay on screen with its old severity.
    #[test]
    fn a_refresh_drops_a_held_row_the_re_read_never_named() {
        let (ds, _idx, st0, sub) = big_subgroup_held_whole();
        let rows: Vec<SiteRow> = st0.loaded[&sub]
            .rows
            .iter()
            .take(4)
            .map(|r| (**r).clone())
            .collect();
        let page = |offset: usize, keep: &[usize], next: Option<&str>| SitesPage {
            run_id: "r".into(),
            node: sub.clone(),
            total: 10,
            offset,
            rows: keep.iter().map(|&i| rows[i].clone()).collect(),
            next_cursor: next.map(str::to_string),
        };
        let mut st = TreeState::default();
        st.apply_page(&page(0, &[0, 1, 2, 3], Some("c1")));
        let gone = rows[1].site_key.clone();
        st.loaded.get_mut(&sub).unwrap().begin_refresh();
        // The re-read: row 1 moved away (its severity changed), rows 0 and 2 are named.
        st.apply_page(&page(0, &[0, 2], Some("c2")));
        assert!(
            st.loaded[&sub].rereading(),
            "two held rows are still not named, so the refresh reads on"
        );
        // The last page names row 3 and ends; row 1 was never named.
        st.apply_page(&page(2, &[3], None));
        assert!(!st.loaded[&sub].rereading());
        assert!(
            st.site(&sub, &gone).is_none(),
            "the row the re-read never named is dropped"
        );
        assert_eq!(st.loaded[&sub].rows.len(), 3, "the named rows stay");
        let _ = ds;
    }
    /// The hand-made rows and pages of the refresh tests: five rows of one sub-group.
    fn hand_rows() -> (TreeIndex, String, Vec<SiteRow>) {
        let (_ds, idx, st0, sub) = big_subgroup_held_whole();
        let rows = st0.loaded[&sub]
            .rows
            .iter()
            .take(5)
            .map(|r| (**r).clone())
            .collect();
        (idx, sub, rows)
    }

    fn hand_page(
        sub: &str,
        rows: &[SiteRow],
        offset: usize,
        keep: &[usize],
        next: Option<&str>,
    ) -> SitesPage {
        SitesPage {
            run_id: "r".into(),
            node: sub.to_string(),
            total: 10,
            offset,
            rows: keep.iter().map(|&i| rows[i].clone()).collect(),
            next_cursor: next.map(str::to_string),
        }
    }

    /// #1137 round 5: the first page of the refresh brings as many rows as were held (so
    /// `reread_left` is 0) but not the row a severity edit moved; the refresh must go on and take
    /// that row, with its new severity, from a later page.
    #[test]
    fn a_refresh_reads_on_until_the_edited_row_is_named_and_it_carries_the_new_severity() {
        let (idx, sub, rows) = hand_rows();
        let mut st = TreeState::default();
        st.open.insert(sub.clone());
        st.apply_page(&hand_page(&sub, &rows, 0, &[0, 1, 2, 3], Some("c1")));
        st.loaded.get_mut(&sub).unwrap().begin_refresh();
        // Page 0 of the refresh: rows 0, 2, 3 and a new row 4; row 1 sorts later now.
        st.apply_page(&hand_page(&sub, &rows, 0, &[0, 2, 3, 4], Some("c2")));
        assert_eq!(
            st.loaded[&sub].reread_left, 0,
            "as many rows came as were held"
        );
        assert!(st.loaded[&sub].rereading(), "row 1 is not named yet");
        // The reads go out in line with the other groups' first pages (this state holds only
        // `sub`, the biggest sub-group, picked by `hand_rows`): drain the line and keep ours.
        let mut mine: Vec<SitesRequest> = Vec::new();
        loop {
            let batch = crate::tree::table::first_pages_to_read(&idx, &mut st);
            if batch.is_empty() {
                break;
            }
            for r in batch {
                st.feed.finished(&r.node);
                if r.node == sub {
                    mine.push(r);
                }
            }
        }
        assert_eq!(mine.len(), 1, "the next page of the refresh is asked for");
        assert_eq!(mine[0].cursor.as_deref(), Some("c2"));
        // The page that names it, with the new severity.
        let mut moved = rows.clone();
        moved[1].severity = "low".into();
        st.apply_page(&hand_page(&sub, &moved, 4, &[1], Some("c3")));
        assert!(!st.loaded[&sub].rereading());
        assert_eq!(st.loaded[&sub].rows.len(), 5, "held once");
        assert_eq!(st.site(&sub, &rows[1].site_key).unwrap().severity, "low");
        st.feed.finished(&sub);
        let more = crate::tree::table::first_pages_to_read(&idx, &mut st);
        assert!(
            more.iter().all(|r| r.node != sub),
            "nothing more is asked for it"
        );
    }

    /// #1137 round 5: when the row under the cursor is dropped, the cursor waits on it for the
    /// group that has it now, with nothing in hand; an arrow goes to its old group.
    #[test]
    fn nothing_is_in_hand_when_the_cursor_row_is_dropped_by_a_refresh() {
        let (idx, sub, rows) = hand_rows();
        let mut st = TreeState::default();
        st.open.insert(sub.clone());
        st.apply_page(&hand_page(&sub, &rows, 0, &[0, 1, 2, 3], Some("c1")));
        st.cursor = Some(TreeRef::Site {
            node: sub.clone(),
            key: rows[1].site_key.clone(),
        });
        st.loaded.get_mut(&sub).unwrap().begin_refresh();
        st.apply_page(&hand_page(&sub, &rows, 0, &[0, 2, 3], None));
        assert!(st.site(&sub, &rows[1].site_key).is_none());
        assert_eq!(st.in_hand(&idx), None);
        assert!(st.follow_the_rows(&idx).is_empty());
        st.open.extend(idx.path_to(&sub));
        st.move_cursor(&idx, FocusMove::Down);
        assert_eq!(st.in_hand(&idx), Some(&TreeRef::Node(sub)));
    }

    /// #1137 round 5: a page asked for before the write (Read them, Show next) that lands during
    /// the refresh must not end it, drop held rows or leave the cursor at `None`.
    #[test]
    fn an_old_page_landing_during_a_refresh_changes_nothing_of_the_refresh() {
        let (_idx, sub, rows) = hand_rows();
        let mut st = TreeState::default();
        st.open.insert(sub.clone());
        st.apply_page(&hand_page(&sub, &rows, 0, &[0, 1, 2, 3], Some("c1")));
        st.loaded.get_mut(&sub).unwrap().begin_refresh();
        // The old last page (offset 4) lands first: one new key, no next cursor.
        st.apply_page_for(&hand_page(&sub, &rows, 4, &[4], None), 0);
        for (i, row) in rows.iter().take(4).enumerate() {
            assert!(
                st.site(&sub, &row.site_key).is_some(),
                "row {i} is still held"
            );
        }
        assert!(st.loaded[&sub].rereading(), "the refresh is still on");
        // Then page 0 of the refresh: its cursor is kept.
        st.apply_page(&hand_page(&sub, &rows, 0, &[0, 1], Some("c9")));
        assert_eq!(st.loaded[&sub].next_cursor.as_deref(), Some("c9"));
    }
    /// #1137 round 6: the first page of a refresh failed and the reviewer pressed Retry. The
    /// cursor held is from before the write, so Retry starts the refresh again from the first
    /// page, and the group leaves `Loading` whatever the offsets of the pages say.
    #[test]
    fn retry_after_the_refreshs_first_page_failed_starts_it_again_and_the_group_leaves_loading() {
        let (idx, sub, rows) = hand_rows();
        let mut st = TreeState::default();
        st.apply_page(&hand_page(&sub, &rows, 0, &[0, 1, 2, 3], Some("c1")));
        st.loaded.get_mut(&sub).unwrap().begin_refresh();
        st.apply_failure(&sub, "down");
        let asked = st.open_node(&idx, &sub);
        assert_eq!(asked.len(), 1);
        assert_eq!(
            asked[0].cursor, None,
            "the refresh starts from its first page"
        );
        // Its answer, whatever offset the server counted.
        st.apply_page_for(
            &hand_page(&sub, &rows, 0, &[0, 1, 2, 3], None),
            asked[0].epoch,
        );
        assert_eq!(st.loaded[&sub].load, Load::Idle);
        assert!(!st.loaded[&sub].rereading());
        assert_eq!(st.loaded[&sub].rows.len(), 4);
    }

    /// #1137 round 6: a page whose offset is not "the rows before it" (a row moved between two
    /// reads) is still the refresh's own: the group does not stay on `Loading`.
    #[test]
    fn a_refresh_page_whose_offset_drifted_still_ends_the_refresh() {
        let (idx, sub, rows) = hand_rows();
        let mut st = TreeState::default();
        st.open.insert(sub.clone());
        st.apply_page(&hand_page(&sub, &rows, 0, &[0, 1, 2, 3], Some("c1")));
        let asked = st.reload_under(&idx, &idx.path_to(&sub)[0].clone());
        let epoch = asked.iter().find(|r| r.node == sub).unwrap().epoch;
        st.apply_page_for(&hand_page(&sub, &rows, 0, &[0, 1], Some("c2")), epoch);
        st.feed.finished(&sub);
        let next = st
            .request_more(&sub)
            .expect("the refresh asks for its next page");
        // One row moved up between the reads: the page starts at 3, not 2.
        st.apply_page_for(&hand_page(&sub, &rows, 3, &[2, 3], None), next.epoch);
        assert_eq!(st.loaded[&sub].load, Load::Idle);
        assert!(!st.loaded[&sub].rereading());
        assert_eq!(st.loaded[&sub].rows.len(), 4);
    }

    /// #1137 round 6: two refreshes back to back (a severity edit between them). The first one's
    /// page lands after the second began: it only adds rows; the second's pages carry the refresh,
    /// and a row the first did not name but the second does is held.
    #[test]
    fn two_refreshes_back_to_back_end_cleanly_and_drop_no_live_row() {
        let (idx, sub, rows) = hand_rows();
        let root = idx.path_to(&sub)[0].clone();
        let mut st = TreeState::default();
        st.open.insert(sub.clone());
        st.apply_page(&hand_page(&sub, &rows, 0, &[0, 1, 2, 3], Some("c1")));
        let first = st.reload_under(&idx, &root);
        let epoch_a = first.iter().find(|r| r.node == sub).unwrap().epoch;
        // The second write, before the first read lands.
        let second = st.reload_under(&idx, &root);
        let epoch_b = second.iter().find(|r| r.node == sub).unwrap().epoch;
        assert_ne!(epoch_a, epoch_b);
        // The first read fails after the second began: that says nothing about the second.
        st.apply_failure_for(&sub, "down", epoch_a);
        assert_eq!(
            st.loaded[&sub].load,
            Load::Loading,
            "an older failure is ignored"
        );
        // The first read lands: it names rows 0, 2, 3 (row 1 had moved down at that time).
        st.apply_page_for(&hand_page(&sub, &rows, 0, &[0, 2, 3], Some("c2")), epoch_a);
        assert!(
            st.loaded[&sub].rereading(),
            "still waiting for its own first page"
        );
        assert_eq!(
            st.loaded[&sub].load,
            Load::Loading,
            "the second read is still out"
        );
        // The second read lands: row 1 is back near the top and the pages end.
        st.apply_page_for(&hand_page(&sub, &rows, 0, &[0, 1, 2, 3], None), epoch_b);
        assert_eq!(st.loaded[&sub].load, Load::Idle);
        assert!(!st.loaded[&sub].rereading());
        assert!(
            st.site(&sub, &rows[1].site_key).is_some(),
            "no live row is dropped"
        );
        assert_eq!(st.loaded[&sub].rows.len(), 4);
        // A failure of the current stamp does count.
        st.apply_failure_for(&sub, "down", epoch_b);
        assert!(matches!(st.loaded[&sub].load, Load::Failed(_)));
    }

    /// #1137 round 6: a jump reads pages across a write. They carry the epoch it read under, so
    /// they only add rows: the refresh's state is not moved by them.
    #[test]
    fn a_jump_read_across_a_write_only_adds_rows() {
        let (idx, sub, rows) = hand_rows();
        let root = idx.path_to(&sub)[0].clone();
        let mut st = TreeState::default();
        st.open.insert(sub.clone());
        st.apply_page(&hand_page(&sub, &rows, 0, &[0, 1, 2, 3], Some("c1")));
        let before_write = st.loaded[&sub].epoch;
        st.reload_under(&idx, &root);
        // The jump's page, read under the epoch before the write: the last page. The server
        // counted its offset as 0 (every row before it had moved), which is where the refresh's
        // own first page starts: only the stamp tells them apart.
        st.apply_page_for(&hand_page(&sub, &rows, 0, &[4], None), before_write);
        assert!(st.site(&sub, &rows[4].site_key).is_some(), "its row is in");
        for (i, row) in rows.iter().take(4).enumerate() {
            assert!(
                st.site(&sub, &row.site_key).is_some(),
                "row {i} is still held"
            );
        }
        assert!(st.loaded[&sub].rereading(), "the refresh is still on");
        assert_eq!(
            st.loaded[&sub].load,
            Load::Loading,
            "its own first page is still out"
        );
        assert_eq!(st.loaded[&sub].next_cursor.as_deref(), Some("c1"));
    }
    /// #1137 round 7: a group opened before its first page arrived, a write, then Read them. The
    /// refresh's next read is refused by the feed while the first read of the group is still in
    /// line; the group must not be left on `Loading` with no read out.
    #[test]
    fn a_next_page_the_feed_refuses_is_asked_for_again_and_the_group_does_not_stay_loading() {
        let (idx, sub, rows) = hand_rows();
        let root = idx.path_to(&sub)[0].clone();
        let mut st = TreeState::default();
        // The lane's first read of the group is in line (stamp 0); the group is Loading.
        st.loaded.insert(
            sub.clone(),
            LoadedSites {
                load: Load::Loading,
                ..LoadedSites::default()
            },
        );
        st.feed.enqueue(SitesRequest {
            node: sub.clone(),
            cursor: None,
            limit: SITES_PAGE_SIZE,
            epoch: 0,
        });
        // The reviewer opens it (nothing to ask for: it is loading), then decides a row.
        assert!(st.open_node(&idx, &sub).is_empty());
        let direct = st.reload_under(&idx, &root);
        let epoch = direct.iter().find(|r| r.node == sub).unwrap().epoch;
        assert_eq!(epoch, 1);
        st.apply_page_for(&hand_page(&sub, &rows, 0, &[0, 1, 2, 3], Some("c1")), epoch);
        st.read_rest = true;
        // Drain the line: the old stamp 0 read comes out and lands; the group's next page
        // (cursor c1) must come out too.
        let mut next_pages: Vec<SitesRequest> = Vec::new();
        for _ in 0..3_000 {
            let batch = crate::tree::table::first_pages_to_read(&idx, &mut st);
            if batch.is_empty() {
                break;
            }
            for r in batch {
                st.feed.finished(&r.node);
                if r.node != sub {
                    continue;
                }
                if r.cursor.is_none() {
                    // The old read lands: older than the refresh, it only adds rows.
                    st.apply_page_for(
                        &hand_page(&sub, &rows, 0, &[0, 1, 2, 3], Some("c1")),
                        r.epoch,
                    );
                } else {
                    next_pages.push(r);
                }
            }
        }
        assert_eq!(next_pages.len(), 1, "the group's next page is asked for");
        assert_eq!(next_pages[0].cursor.as_deref(), Some("c1"));
        st.apply_page_for(&hand_page(&sub, &rows, 4, &[4], None), next_pages[0].epoch);
        assert_eq!(st.loaded[&sub].load, Load::Idle);
    }
}
