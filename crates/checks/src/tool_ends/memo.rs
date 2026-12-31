//! Answers to questions that lead to more questions, some of them back to one that is still open.
//!
//! An answer found on the way round lacks something. Kept as it is, it would say "nothing" or not
//! by which file is read first. So all that hangs together is answered in rounds: each takes the
//! answers of the last one where it runs into itself, until none of them changes.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use super::quick::ByPlace;
use crate::client_server::syntax::At;

/// Questions open at one time. What stands deeper is asked for by itself in the same round.
const MAX_DEPTH: usize = 40;
/// Rounds until the answers are taken as they are.
const MAX_ROUNDS: usize = 6;

pub(super) struct Memo<T> {
    /// Answers that lack nothing.
    known: RefCell<ByPlace<Option<T>>>,
    /// Answers of this round that hang on one of the last round.
    unfinished: RefCell<ByPlace<Option<T>>>,
    /// The answers of the last round.
    assumed: RefCell<ByPlace<Option<T>>>,
    open: RefCell<HashSet<At>>,
    /// Whether what is asked now used an answer that is not finished.
    lacks: Cell<bool>,
    /// Places that stood too deep in this round.
    deep: RefCell<Vec<At>>,
    /// Places whose answer of the last round was taken.
    taken: RefCell<HashSet<At>>,
}

impl<T> Default for Memo<T> {
    fn default() -> Self {
        Memo {
            known: RefCell::default(),
            unfinished: RefCell::default(),
            assumed: RefCell::default(),
            open: RefCell::default(),
            lacks: Cell::new(false),
            deep: RefCell::default(),
            taken: RefCell::default(),
        }
    }
}

impl<T: Clone + PartialEq> Memo<T> {
    /// Whether no question is open.
    pub(super) fn is_idle(&self) -> bool {
        self.open.borrow().is_empty()
    }

    /// Whether everything that the open question asked so far has its last answer.
    pub(super) fn is_sure(&self) -> bool {
        !self.lacks.get()
    }

    /// Forget every answer.
    pub(super) fn clear(&self) {
        self.known.borrow_mut().clear();
    }

    /// The answer for `at`, which `look` finds when it is not known yet.
    pub(super) fn ask(&self, at: At, look: &dyn Fn(At) -> Option<T>) -> Option<T> {
        if !self.is_idle() {
            return self.answer(at, look);
        }
        if let Some(known) = self.known.borrow().get(&at) {
            return known.clone();
        }
        // Those that stood too deep, the deepest last. The next round starts with that one.
        let mut deepest: Vec<At> = Vec::new();
        for round in 1.. {
            for at in deepest.iter().rev() {
                self.answer(*at, look);
            }
            let found = self.answer(at, look);
            loop {
                let deep = self.deep.take();
                if deep.is_empty() {
                    break;
                }
                for at in deep {
                    if !deepest.contains(&at) {
                        deepest.push(at);
                    }
                    self.answer(at, look);
                }
            }
            self.lacks.set(false);
            let unfinished = self.unfinished.take();
            let is_settled = round == MAX_ROUNDS || {
                let (known, assumed) = (self.known.borrow(), self.assumed.borrow());
                self.taken.borrow().iter().all(|at| {
                    let now = known.get(at).or_else(|| unfinished.get(at));
                    now.unwrap_or(&None) == assumed.get(at).unwrap_or(&None)
                })
            };
            self.taken.borrow_mut().clear();
            if is_settled {
                self.assumed.borrow_mut().clear();
                self.known.borrow_mut().extend(unfinished);
                return found;
            }
            self.assumed.replace(unfinished);
        }
        None
    }

    fn answer(&self, at: At, look: &dyn Fn(At) -> Option<T>) -> Option<T> {
        if let Some(known) = self.known.borrow().get(&at) {
            return known.clone();
        }
        if let Some(found) = self.unfinished.borrow().get(&at) {
            self.lacks.set(true);
            return found.clone();
        }
        let is_deep = self.open.borrow().len() >= MAX_DEPTH;
        if is_deep || self.open.borrow().contains(&at) {
            if is_deep {
                self.deep.borrow_mut().push(at);
            }
            self.lacks.set(true);
            self.taken.borrow_mut().insert(at);
            return self.assumed.borrow().get(&at).cloned().flatten();
        }
        self.open.borrow_mut().insert(at);
        let before = self.lacks.replace(false);
        let found = look(at);
        self.open.borrow_mut().remove(&at);
        let answers = match self.lacks.get() {
            true => &self.unfinished,
            false => &self.known,
        };
        answers.borrow_mut().insert(at, found.clone());
        self.lacks.set(self.lacks.get() || before);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client_server::syntax::tree::ROOT;
    use crate::client_server::syntax::FileId;

    /// Every place is a file here.
    fn at(place: usize) -> At {
        At {
            file: FileId(u32::try_from(place).unwrap()),
            node: ROOT,
        }
    }

    /// Each place leads to others, and some say something themselves. A place is what all it leads
    /// to say together.
    fn all(leads: &[(usize, &[usize])], says: &[usize], first: usize) -> Vec<Option<Vec<usize>>> {
        let memo: Memo<Vec<usize>> = Memo::default();
        let look = |memo: &Memo<Vec<usize>>, here: At| {
            fn look(
                memo: &Memo<Vec<usize>>,
                leads: &[(usize, &[usize])],
                says: &[usize],
                here: At,
            ) -> Option<Vec<usize>> {
                let own = says.iter().filter(|n| at(**n) == here).copied();
                let mut found: Vec<usize> = own.collect();
                let next = leads.iter().filter(|(from, _)| at(*from) == here);
                for to in next.flat_map(|(_, to)| to.iter()) {
                    let answer = memo.ask(at(*to), &|at| look(memo, leads, says, at));
                    found.extend(answer.into_iter().flatten());
                }
                found.sort_unstable();
                found.dedup();
                (!found.is_empty()).then_some(found)
            }
            look(memo, leads, says, here)
        };
        let ask = |node: usize| memo.ask(at(node), &|here| look(&memo, here));
        ask(first);
        let nodes = 0..leads.len();
        nodes.map(ask).collect()
    }

    #[test]
    fn places_that_lead_to_each_other_say_the_same_whichever_is_asked_first() {
        let leads: &[(usize, &[usize])] = &[(0, &[1]), (1, &[2, 0]), (2, &[1, 3]), (3, &[])];
        for first in 0..4 {
            let found = all(leads, &[3], first);
            assert_eq!(found, vec![Some(vec![3]); 4], "{first}");
        }
        let leads: &[(usize, &[usize])] = &[(0, &[1]), (1, &[0]), (2, &[])];
        for first in 0..3 {
            assert_eq!(all(leads, &[], first), [None, None, None], "{first}");
        }
    }

    #[test]
    fn a_long_way_is_followed_to_its_end() {
        let to: Vec<[usize; 1]> = (1..200).map(|n| [n]).collect();
        let mut leads: Vec<(usize, &[usize])> = Vec::new();
        for (from, to) in to.iter().enumerate() {
            leads.push((from, to));
        }
        leads.push((199, &[]));
        for first in [0, 100, 199] {
            let found = all(&leads, &[199], first);
            assert!(found.iter().all(|one| *one == Some(vec![199])), "{first}");
        }
    }
}
