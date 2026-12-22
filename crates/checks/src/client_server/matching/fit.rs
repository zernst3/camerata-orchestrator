//! Which addresses of a server a call fits. The patterns of a server sit in a tree by segment,
//! so a call never walks the whole list, and each question has a fixed number of steps.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::client_server::address::Segment;
use crate::client_server::limits::{MAX_FIT_STEPS, MAX_MATCH_STEPS};
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::server::Route;

/// How a hole in a call is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Hole {
    /// `/orders/${id}` has one segment there.
    One,
    /// It may be several segments, and nothing at the end of the address. For the question whether
    /// an address is missing.
    AnyNumber,
}

/// More than the steps one question may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TooMany;

#[derive(Debug, Default)]
struct Node {
    /// By the text in lower case: the texts as written, each with its node.
    texts: HashMap<String, Vec<(String, usize)>>,
    one: Option<usize>,
    optional: Option<usize>,
    many: Option<usize>,
    many_or_none: Option<usize>,
    /// The routes that end here, by their place in the list of the service.
    routes: Vec<usize>,
}

/// The addresses of one service.
#[derive(Debug)]
pub(super) struct Tree {
    nodes: Vec<Node>,
    /// Texts that only differ in case are the same word.
    ignores_case: bool,
}

impl Tree {
    pub(super) fn new(routes: &[Route], ignores_case: bool) -> Self {
        let mut tree = Tree {
            nodes: vec![Node::default()],
            ignores_case,
        };
        for (i, route) in routes.iter().enumerate() {
            let end = tree.add(&route.pattern);
            tree.nodes[end].routes.push(i);
        }
        tree
    }

    fn add(&mut self, pattern: &Pattern) -> usize {
        let mut at = 0;
        for part in &pattern.0 {
            let next = self.nodes.len();
            let node = &mut self.nodes[at];
            let known = match part {
                Part::Text(text) => {
                    let all = node.texts.entry(text.to_lowercase()).or_default();
                    match all.iter().find(|(t, _)| t == text) {
                        Some((_, known)) => *known,
                        None => {
                            all.push((text.clone(), next));
                            next
                        }
                    }
                }
                Part::One => *node.one.get_or_insert(next),
                Part::Optional => *node.optional.get_or_insert(next),
                Part::Many => *node.many.get_or_insert(next),
                Part::ManyOrNone => *node.many_or_none.get_or_insert(next),
            };
            if known == next {
                self.nodes.push(Node::default());
            }
            at = known;
        }
        at
    }

    /// Whether some address starts with this word.
    pub(super) fn starts_with(&self, word: &str) -> bool {
        self.nodes[0].texts.contains_key(&word.to_lowercase())
    }

    /// Every route the path fits. `any_case` also takes texts that only differ in case.
    pub(super) fn routes(
        &self,
        path: &[Segment],
        hole: Hole,
        any_case: bool,
        steps: &mut u64,
    ) -> Result<BTreeSet<usize>, TooMany> {
        let any_case = any_case || self.ignores_case;
        let mut found = BTreeSet::new();
        // A node, the segment that is next and whether a hole there has begun.
        let mut open = vec![(0usize, 0usize, false)];
        let mut seen = HashSet::new();
        while let Some(state) = open.pop() {
            if !seen.insert(state) {
                continue;
            }
            *steps += 1;
            let is_long = seen.len() > MAX_FIT_STEPS || open.len() > MAX_FIT_STEPS;
            if is_long || *steps > MAX_MATCH_STEPS {
                return Err(TooMany);
            }
            let (at, i, inside) = state;
            let node = &self.nodes[at];
            if inside {
                open.push((at, i + 1, false));
            } else {
                // Parts that may be missing.
                open.extend(node.optional.map(|n| (n, i, false)));
                open.extend(node.many_or_none.map(|n| (n, i, false)));
            }
            let Some(segment) = path.get(i) else {
                found.extend(node.routes.iter().copied());
                continue;
            };
            if !inside {
                // One segment or more for a part that takes many.
                for many in [node.many, node.many_or_none].into_iter().flatten() {
                    open.extend((i + 1..=path.len()).map(|next| (many, next, false)));
                }
            }
            let one = [node.one, node.optional];
            match segment {
                Segment::Text(text) => {
                    open.extend(one.into_iter().flatten().map(|n| (n, i + 1, false)));
                    let same = node.texts.get(&text.to_lowercase());
                    open.extend(
                        same.into_iter()
                            .flatten()
                            .filter(|(t, _)| any_case || t == text)
                            .map(|(_, n)| (*n, i + 1, false)),
                    );
                }
                Segment::Hole { before } => {
                    let start = before.to_lowercase();
                    let texts = node
                        .texts
                        .iter()
                        .filter(|(text, _)| inside || text.starts_with(&start))
                        .flat_map(|(_, all)| all.iter().map(|(_, n)| *n));
                    let next: Vec<usize> = one.into_iter().flatten().chain(texts).collect();
                    *steps += next.len() as u64;
                    if hole == Hole::AnyNumber {
                        // Only at the end can the value be empty: in the middle that would leave
                        // two slashes.
                        if before.is_empty() && !inside && i + 1 == path.len() {
                            open.push((at, i + 1, false));
                        }
                        let many = [node.many, node.many_or_none].into_iter().flatten();
                        open.extend(next.iter().copied().chain(many).map(|n| (n, i, true)));
                    } else {
                        open.extend(next.into_iter().map(|n| (n, i + 1, false)));
                    }
                }
            }
        }
        Ok(found)
    }
}

/// The path of a call as a pattern, for the question what may lie below what.
pub(super) fn as_pattern(path: &[Segment]) -> Pattern {
    let mut parts = Vec::new();
    for segment in path {
        match segment {
            Segment::Text(text) => parts.push(Part::Text(text.clone())),
            Segment::Hole { .. } => {
                parts.push(Part::ManyOrNone);
                break;
            }
        }
    }
    Pattern(parts)
}
