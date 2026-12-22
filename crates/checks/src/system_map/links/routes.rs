//! The addresses of one server as a tree, so a call finds the one that answers it without looking
//! at the others.

use std::collections::BTreeMap;

use camerata_api_types::system_map::PartId;

use crate::client_server::address::Segment;
use crate::client_server::server::pattern::{Part, Pattern};

/// Branches looked at for one call. The tree of a real server needs one for each segment.
const MAX_BRANCHES: usize = 2_000;
/// Segments of a pattern that may be missing: each doubles the ways to write it.
const MAX_OPTIONAL: usize = 4;

/// The methods a part answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Answers {
    One(String),
    Every,
    NotShown,
}

#[derive(Debug, Default)]
struct Node {
    texts: BTreeMap<String, Node>,
    one: Option<Box<Node>>,
    /// The addresses that end here, those that take one segment or more from here and those that
    /// take any number.
    here: Vec<usize>,
    many: Vec<usize>,
    any: Vec<usize>,
}

#[derive(Debug, Default)]
pub(super) struct Routes {
    root: Node,
    list: Vec<(PartId, Answers)>,
}

/// What a server says about a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Answer {
    Part(PartId),
    /// The address is there, and which of its methods is called is not shown.
    MethodNotShown,
    /// The address may be one of several: a part of it is only known while the app runs.
    MayBe,
    None,
}

impl Routes {
    pub(super) fn add(&mut self, pattern: &Pattern, part: PartId, answers: Answers) {
        let index = self.list.len();
        self.list.push((part, answers));
        for parts in ways(&pattern.0) {
            let mut node = &mut self.root;
            let mut open = None;
            for part in parts {
                node = match part {
                    Part::Text(text) => node.texts.entry(text.clone()).or_default(),
                    Part::One | Part::Optional => node.one.get_or_insert_default(),
                    Part::Many | Part::ManyOrNone => {
                        open = Some(part);
                        break;
                    }
                };
            }
            match open {
                Some(Part::Many) => node.many.push(index),
                Some(_) => node.any.push(index),
                None => node.here.push(index),
            }
        }
    }

    /// Who answers `path`. `method` is `None` when the call does not show it.
    pub(super) fn answer(&self, path: &[Segment], method: Option<&str>) -> Answer {
        // `/orders${query}`: what follows the last word is often a query and no part of the path.
        if let Some((Segment::Hole { before }, above)) = path.split_last() {
            if !before.is_empty() {
                let mut whole = above.to_vec();
                whole.push(Segment::Text(before.clone()));
                let found = self.exactly(&whole, method);
                if found != Answer::None {
                    return found;
                }
            }
        }
        self.exactly(path, method)
    }

    fn exactly(&self, path: &[Segment], method: Option<&str>) -> Answer {
        let mut found = Vec::new();
        self.root
            .find(path, false, &mut MAX_BRANCHES.clone(), &mut found);
        let picked = self.pick(&found, method);
        if picked != Answer::None {
            return picked;
        }
        // Nothing takes any value where the call has one. It may still be one of the words there.
        let mut found = Vec::new();
        self.root
            .find(path, true, &mut MAX_BRANCHES.clone(), &mut found);
        let fits = |i: &&usize| method.is_none_or(|m| self.list[**i].1.may_be(m));
        if found.iter().any(|i| fits(&i)) {
            Answer::MayBe
        } else {
            Answer::None
        }
    }

    /// The first of `found`, which come with the most exact one in front, that answers `method`.
    fn pick(&self, found: &[usize], method: Option<&str>) -> Answer {
        let Some(method) = method else {
            return match found {
                [] => Answer::None,
                [only] => Answer::Part(self.list[*only].0.clone()),
                _ => Answer::MethodNotShown,
            };
        };
        let of = |fits: fn(&Answers, &str) -> bool| {
            found.iter().find(|i| fits(&self.list[**i].1, method))
        };
        of(|a, m| matches!(a, Answers::One(one) if one == m))
            .or_else(|| of(Answers::may_be))
            .map_or(Answer::None, |i| Answer::Part(self.list[*i].0.clone()))
    }
}

impl Answers {
    fn may_be(&self, method: &str) -> bool {
        match self {
            Answers::One(one) => one == method || (method == "HEAD" && one == "GET"),
            Answers::Every | Answers::NotShown => true,
        }
    }
}

impl Node {
    /// The addresses that fit `path`, a word before a value and a value before the rest. With
    /// `loose` a value of the call also fits a word of the pattern.
    fn find(&self, path: &[Segment], loose: bool, left: &mut usize, out: &mut Vec<usize>) {
        let Some(rest) = left.checked_sub(1) else {
            return;
        };
        *left = rest;
        let Some((first, below)) = path.split_first() else {
            out.extend(self.here.iter().chain(&self.any));
            return;
        };
        match first {
            Segment::Text(text) => {
                if let Some(node) = self.texts.get(text) {
                    node.find(below, loose, left, out);
                }
            }
            Segment::Hole { before } if loose => {
                for (text, node) in &self.texts {
                    if text.starts_with(before.as_str()) {
                        node.find(below, loose, left, out);
                    }
                }
            }
            Segment::Hole { .. } => {}
        }
        if let Some(node) = &self.one {
            node.find(below, loose, left, out);
        }
        out.extend(self.many.iter().chain(&self.any));
    }
}

/// Every way to write a pattern, with and without its optional segments.
fn ways(parts: &[Part]) -> Vec<Vec<&Part>> {
    let optional = parts.iter().filter(|p| **p == Part::Optional).count();
    let optional = optional.min(MAX_OPTIONAL);
    (0..1_usize << optional)
        .map(|left_out| {
            let mut seen = 0;
            let kept = parts.iter().filter(|p| {
                if **p != Part::Optional || seen >= optional {
                    return true;
                }
                seen += 1;
                left_out & (1 << (seen - 1)) == 0
            });
            kept.collect()
        })
        .collect()
}
