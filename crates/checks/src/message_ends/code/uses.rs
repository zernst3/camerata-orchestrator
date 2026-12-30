//! Every place a value goes, and every call of a function.

use super::*;

impl<'p, 's> Code<'p, 's> {
    /// The uses of something that is made with one of `names`, each with the names it may have
    /// there. `queue("mail")` and `queue("stock")` run one helper and give two queues.
    pub(in crate::message_ends) fn uses_by_name(
        &self,
        made: At,
        names: &[Written],
    ) -> Vec<Used<'s>> {
        let mut found = Vec::new();
        let mut open = vec![(made, names.to_vec())];
        let mut seen = HashSet::new();
        while let Some((at, names)) = open.pop() {
            if !seen.insert(at) {
                continue;
            }
            let (uses, functions) = self.walked(Start::Made(at));
            found.extend(uses.into_iter().map(|(path, act)| Used {
                path,
                act,
                names: names.clone(),
            }));
            for function in functions {
                let calls = self.calls_of(function);
                let is_by_caller = |n: &Written| n.by.is_some_and(|by| calls.contains(&by.call));
                let is_by_caller = names.iter().any(is_by_caller);
                for call in calls {
                    let own = names
                        .iter()
                        .filter(|n| n.by.is_some_and(|by| by.call == *call));
                    let own: Vec<Written> = own.cloned().collect();
                    let names = match own.is_empty() {
                        false => own,
                        true if is_by_caller => vec![Written::open()],
                        true => names.clone(),
                    };
                    open.push((*call, names));
                }
            }
        }
        found
    }

    /// Which of the `channels` of something made at `made` a name belongs to, when the name is
    /// used at `used` and the call `by` gives it. Where the code doesn't show that, it is open.
    pub(in crate::message_ends) fn paired(
        &self,
        made: At,
        channels: &[Written],
        used: At,
        by: Option<By>,
    ) -> Vec<Pattern> {
        let unique = |all: Vec<&Written>| {
            let mut all: Vec<Pattern> = all.into_iter().map(|c| c.pattern.clone()).collect();
            all.sort();
            all.dedup();
            all
        };
        if let Some(by) = by {
            let same = channels
                .iter()
                .filter(|c| c.by.is_some_and(|b| b.call == by.call));
            let same = unique(same.collect());
            if !same.is_empty() {
                return same;
            }
        }
        let all = unique(channels.iter().collect());
        if all.len() <= 1 || channels.iter().all(|c| c.by.is_none()) {
            return all;
        }
        // Each call of the helper makes one and uses it there.
        let is_in_the_helper = by.is_none()
            && match (self.around(made).first(), self.around(used).first()) {
                (Some(one), Some(_)) => self.around(used).contains(one),
                _ => false,
            };
        if is_in_the_helper {
            all
        } else {
            vec![Pattern::open()]
        }
    }

    /// The functions a place stands in, the innermost first.
    pub(in crate::message_ends) fn around(&self, at: At) -> Vec<At> {
        let Some(module) = self.program.module(at.file) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        let mut node = at.node;
        loop {
            let up = module.tree.parent(node);
            if up == node {
                return found;
            }
            node = up;
            if is_function(module.tree.kind(node)) {
                found.push(At {
                    file: at.file,
                    node,
                });
            }
        }
    }

    /// Whether a place stands in a `catch` of its function.
    pub(in crate::message_ends) fn is_in_catch(&self, at: At) -> bool {
        let Some(tree) = self.program.module(at.file).map(|m| &m.tree) else {
            return false;
        };
        let mut node = at.node;
        while !is_function(tree.kind(node)) && tree.parent(node) != node {
            if tree.is(node, "catch_clause") {
                return true;
            }
            node = tree.parent(node);
        }
        false
    }

    /// Everything that starts a function.
    pub(in crate::message_ends) fn runs_of(&self, function: At) -> Vec<Run> {
        let reach = Reach {
            everywhere: true,
            copies: false,
            steps: MAX_STEPS,
        };
        let walked = flow::uses(self.program, &[self.start_of(function)], reach);
        let mut found: Vec<Run> = walked
            .uses
            .into_iter()
            .filter_map(|used| match used.act {
                Act::Called(call) if used.path.is_empty() => Some(Run::Called(call)),
                Act::Leaves(Some(call)) => Some(Run::Handed(call)),
                Act::Leaves(None) => Some(Run::NotShown),
                _ => None,
            })
            .collect();
        if self.is_named_elsewhere(function) {
            found.push(Run::NotShown);
        }
        found
    }

    /// The call that a function is written into as an argument.
    pub(in crate::message_ends) fn handed_to(&self, function: At) -> Option<At> {
        let tree = &self.program.module(function.file)?.tree;
        let arguments = tree.parent(function.node);
        tree.is(arguments, "arguments").then(|| At {
            file: function.file,
            node: tree.parent(arguments),
        })
    }

    /// Every use of a value that the code shows to be this very value: the keys that lead from it
    /// to what is used, and what is done there. Also what a function gives back is followed to
    /// the calls of that function.
    pub(in crate::message_ends) fn uses(&self, start: Start<'s>) -> Vec<(Vec<&'s str>, Act)> {
        let mut found = Vec::new();
        let mut open = vec![start];
        let mut functions: HashSet<At> = HashSet::new();
        while let Some(start) = open.pop() {
            let (uses, given_back_by) = self.walked(start);
            found.extend(uses);
            for function in given_back_by {
                if functions.insert(function) {
                    open.extend(self.calls_of(function).iter().map(|c| Start::Made(*c)));
                }
            }
        }
        in_order(&mut found);
        found
    }

    /// Whether there are uses, and each is like that. It ends at the first that isn't.
    pub(in crate::message_ends) fn is_only_used(
        &self,
        start: Start<'s>,
        is_it: impl Fn(&(Vec<&'s str>, Act)) -> bool,
    ) -> bool {
        let mut is_used = false;
        let mut open = vec![start];
        let mut functions: HashSet<At> = HashSet::new();
        while let Some(start) = open.pop() {
            let (uses, given_back_by) = self.walked(start);
            if !uses.iter().all(&is_it) {
                return false;
            }
            is_used |= !uses.is_empty();
            for function in given_back_by {
                if functions.insert(function) {
                    open.extend(self.calls_of(function).iter().map(|c| Start::Made(*c)));
                }
            }
        }
        is_used
    }

    /// The uses up to the end of the function that makes the value, and the functions that give
    /// it back.
    pub(super) fn walked(&self, start: Start<'s>) -> (Vec<(Vec<&'s str>, Act)>, Vec<At>) {
        let reach = Reach {
            everywhere: false,
            copies: true,
            steps: MAX_STEPS,
        };
        let walked = flow::uses(self.program, &[start], reach);
        let mut uses = walked.uses.into_iter().map(|u| (u.path, u.act)).collect();
        in_order(&mut uses);
        let whole = walked.places.iter().filter(|(_, path)| path.is_empty());
        let mut functions: Vec<At> = whole
            .filter_map(|(at, _)| self.given_back_by(*at))
            .collect();
        functions.sort();
        functions.dedup();
        (uses, functions)
    }

    /// The function whose result the expression is.
    pub(super) fn given_back_by(&self, at: At) -> Option<At> {
        let module = self.program.module(at.file)?;
        let tree = &module.tree;
        let up = tree.parent(at.node);
        let here = |node: NodeId| At {
            file: at.file,
            node,
        };
        match tree.kind(up) {
            "return_statement" => module.function_of(up).map(here),
            "arrow_function" if tree.child(up, "body") == Some(at.node) => Some(here(up)),
            _ => None,
        }
    }

    pub(super) fn calls_of(&self, function: At) -> &[At] {
        self.calls_of.of(self.program, function)
    }

    /// The function of the repository that a call runs, also when React keeps it:
    /// `const send = useCallback(f, [])`.
    pub(super) fn runs(&self, call: At) -> Option<At> {
        if let Some(function) = self.program.callee(call) {
            return Some(function);
        }
        let Value::Code(kept) = self.program.value(called(self.program, call)?) else {
            return None;
        };
        match self.called_from(kept)? {
            (package, path)
                if package == "react" && matches!(path.last(), Some(&"useCallback")) =>
            {
                self.function(self.argument(kept, 0)?)
            }
            _ => None,
        }
    }

    /// Where the uses of a function are followed from. `function tell(message) { ... }` inside
    /// another function is only found by its name.
    fn start_of(&self, function: At) -> Start<'s> {
        let named = || {
            let module = self.program.module(function.file)?;
            let tree = &module.tree;
            let up = tree.parent(function.node);
            let is_it = tree.kind(function.node).ends_with("function_declaration")
                && tree.is(up, "statement_block");
            let name = tree.child(function.node, "name").filter(|_| is_it)?;
            let name = module.key_of(tree.text(name), up)?;
            Some(Start::Name(function.file, name))
        };
        named().unwrap_or(Start::Made(function))
    }

    /// Every call that surely runs a function, and whether those are all.
    pub(in crate::message_ends) fn callers_of(&self, function: At) -> Option<(Vec<At>, bool)> {
        let callers = self.callers(function);
        let sure = callers.calls.iter().filter(|by| by.sure);
        let sure: Vec<At> = sure.map(|by| by.call).collect();
        let is_all = callers.complete && sure.len() == callers.calls.len();
        (!sure.is_empty()).then_some((sure, is_all))
    }

    /// Whether nothing runs a function that the code shows, and nothing gets it that may.
    pub(in crate::message_ends) fn is_never_called(&self, function: At) -> bool {
        let callers = self.callers(function);
        !callers.is_handed_on && callers.calls.is_empty()
    }

    /// Whether `call` is one of the calls of a function.
    pub(in crate::message_ends) fn is_called_by(&self, function: At, call: At) -> bool {
        let callers = self.callers(function);
        callers.calls.iter().any(|by| by.call == call)
    }

    /// Every call of a function, also of a method and of one that is handed on.
    pub(super) fn callers(&self, function: At) -> Rc<Callers> {
        if let Some(known) = self.callers.borrow().get(&function) {
            return Rc::clone(known);
        }
        let reach = Reach {
            everywhere: true,
            copies: false,
            steps: MAX_STEPS,
        };
        let walked = flow::uses(self.program, &[self.start_of(function)], reach);
        let mut calls: Vec<(At, bool)> = Vec::new();
        let mut complete = true;
        let mut lost = 0;
        for used in walked.uses {
            match used.act {
                Act::Called(call) if used.path.is_empty() => {
                    // A method is found by its name, which others may have too.
                    let runs = self.runs(call);
                    let runs_another = match runs {
                        Some(other) => other != function,
                        None => {
                            called(self.program, call).is_some_and(|c| !self.maker(c).is_open())
                        }
                    };
                    // `send(m) { this.socket.send(m); }` would never end if it ran itself.
                    let runs_itself = || runs.is_none() && self.around(call).contains(&function);
                    if !runs_another && !runs_itself() {
                        let is_handed = || {
                            let called = called(self.program, call);
                            called.is_some_and(|called| self.is_handed(called, function))
                        };
                        calls.push((call, runs.is_some() || is_handed()));
                    }
                }
                Act::Leaves(None) if used.path.is_empty() => lost += 1,
                Act::Leaves(_) => complete = false,
                _ => {}
            }
        }
        let is_handed_on = !complete || lost > 0;
        // `<Live.Provider value={{ send }}>`
        if lost > 0 {
            let through = self.through_contexts(function);
            complete &= through.is_all && lost <= through.tags;
            calls.extend(through.calls.into_iter().map(|call| (call, true)));
        }
        calls.sort_by_key(|(call, is_sure)| (*call, !is_sure));
        calls.dedup_by_key(|(call, _)| *call);
        let found = Rc::new(Callers {
            is_handed_on,
            // Nobody calls it: the framework does, or code that isn't here.
            complete: complete
                && !calls.is_empty()
                && self.elsewhere.reaches(self.program, function).is_none(),
            calls: calls
                .into_iter()
                .map(|(call, sure)| By { call, sure })
                .collect(),
        });
        self.callers
            .borrow_mut()
            .insert(function, Rc::clone(&found));
        found
    }
}
