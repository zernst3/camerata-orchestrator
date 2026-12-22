//! From a part to everything its code uses: the code of the part itself, the functions it calls and
//! the components it shows, through every import.

use std::collections::{BTreeMap, HashSet, VecDeque};

use super::scan::FileUses;
use crate::client_server::syntax::{At, FileId, Program};

/// Code that belongs to a part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Root {
    pub at: At,
    /// Whether it is the part's own code, and not a frame around it.
    pub own: bool,
}

/// One use, by its file and its position in the list of the file.
pub(super) type UseId = (FileId, usize);

pub(super) struct Walk<'w, 's> {
    pub program: &'w Program<'s>,
    /// By file.
    pub files: &'w BTreeMap<FileId, FileUses>,
    pub steps: u64,
    /// Steps of all walks together. Past it a part is said to be not read whole.
    pub limit: u64,
}

impl Walk<'_, '_> {
    /// What the code at `roots` uses, each with whether it stands in the part's own code. The
    /// second is false when the limit was reached first.
    pub(super) fn from(&mut self, roots: &[Root]) -> (BTreeMap<UseId, bool>, bool) {
        let mut found: BTreeMap<UseId, bool> = BTreeMap::new();
        let mut seen: HashSet<At> = HashSet::new();
        let mut open: VecDeque<Root> = roots.iter().copied().collect();
        while let Some(root) = open.pop_front() {
            // A frame of the page may be its own code as well: own code comes first in `roots`.
            if !seen.insert(root.at) {
                continue;
            }
            let (Some(module), Some(file)) = (
                self.program.module(root.at.file),
                self.files.get(&root.at.file),
            ) else {
                continue;
            };
            let tree = &module.tree;
            // A job that is registered inside other code is not part of that code.
            let of_a_job = |node| {
                file.tasks
                    .iter()
                    .any(|t| tree.holds(t.call, node) && !tree.holds(t.call, root.at.node))
            };
            // Each look at a place asks about every job of the file.
            let step = 1 + file.tasks.len() as u64;
            let start = file.uses.partition_point(|u| u.node < root.at.node);
            for (i, one) in file.uses.iter().enumerate().skip(start) {
                if !tree.holds(root.at.node, one.node) {
                    break;
                }
                self.steps += step;
                if !of_a_job(one.node) {
                    *found.entry((root.at.file, i)).or_default() |= root.own;
                }
            }
            let start = file.next.partition_point(|(n, _)| *n < root.at.node);
            for (node, to) in &file.next[start..] {
                if !tree.holds(root.at.node, *node) {
                    break;
                }
                self.steps += step;
                // Code inside this part is read with it.
                let inside = to.file == root.at.file && tree.holds(root.at.node, to.node);
                if !inside && !of_a_job(*node) && !seen.contains(to) {
                    open.push_back(Root {
                        at: *to,
                        own: false,
                    });
                }
            }
            self.steps += 1;
            if self.steps > self.limit {
                return (found, false);
            }
        }
        (found, true)
    }
}
