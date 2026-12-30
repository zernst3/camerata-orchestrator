//! A function that reaches the code that calls it through something else than its name: an
//! argument, an attribute of a React component, or a context of React. And an object that takes
//! over what a caller gives: `{ id, ...message }`.

use super::*;

/// Functions and components that hand a function on, one after the other.
const MAX_HANDED: usize = 4;

/// What React shares below a tag, by the call of `createContext`.
#[derive(Debug, Default)]
struct Shared {
    /// The values of its tags.
    given: Vec<At>,
    /// The calls of `useContext`.
    taken: Vec<At>,
}

/// The functions that contexts hand on: the key each has there, and the calls of `useContext`.
pub(super) type Contexts<'s> = HashMap<At, Vec<(Option<&'s str>, Vec<At>)>>;

/// The calls of a function that a context hands on.
#[derive(Debug, Default)]
pub(super) struct ThroughContexts {
    pub(super) calls: Vec<At>,
    /// The tags that hold the function.
    pub(super) tags: usize,
    pub(super) is_all: bool,
}

impl<'p, 's> Code<'p, 's> {
    /// Whether `at` surely is `function`, which its caller or its tag gives it.
    pub(super) fn is_handed(&self, at: At, function: At) -> bool {
        match self.program.value(at) {
            Value::Param(file, param) => {
                self.gives(&ParamRef::new(file, &param), function, MAX_HANDED)
            }
            _ => false,
        }
    }

    fn gives(&self, param: &ParamRef<'s>, function: At, left: usize) -> bool {
        let Some(left) = left.checked_sub(1) else {
            return false;
        };
        let is_it = |given: Given<'s>| match given {
            Given::Code(at) => self.is_or_gets(at, function, left),
            Given::Param(param) => self.gives(&param, function, left),
            Given::Nothing | Given::Unknown => false,
        };
        let mut calls = self.calls_of(param.function).iter();
        if calls.any(|call| is_it(given(self.program, param, &self.arguments(*call)))) {
            return true;
        }
        // `<Page send={send} />` for `function Page({ send })`
        let ([key], 0) = (param.path.as_slice(), param.index) else {
            return false;
        };
        let tags = self.tags_of(param.function).into_iter();
        let mut values = tags.filter_map(|tag| self.attribute(tag, key));
        values.any(|value| self.is_or_gets(value, function, left))
    }

    fn is_or_gets(&self, at: At, function: At, left: usize) -> bool {
        match self.program.value(at) {
            Value::Param(file, param) => self.gives(&ParamRef::new(file, &param), function, left),
            _ => self.kept_function(at) == Some(function),
        }
    }

    /// The function an expression stands for, also when React keeps it.
    pub(super) fn kept_function(&self, at: At) -> Option<At> {
        if let Some(function) = self.function(at) {
            return Some(function);
        }
        let Value::Code(kept) = self.program.value(at) else {
            return None;
        };
        self.is_of_react(kept, "useCallback").then_some(())?;
        self.function(self.argument(kept, 0)?)
    }

    pub(in crate::message_ends) fn is_of_react(&self, call: At, name: &str) -> bool {
        let from = self.called_from(call);
        from.is_some_and(|(package, path)| package == "react" && path.last() == Some(&name))
    }

    /// Every tag of a component.
    pub(super) fn tags_of(&self, component: At) -> Vec<At> {
        let tags = self.tags.get_or_init(|| self.all_tags());
        tags.get(&component).cloned().unwrap_or_default()
    }

    /// The tags of each component: `<Page />`, by the function of the component.
    fn all_tags(&self) -> HashMap<At, Vec<At>> {
        let mut found: HashMap<At, Vec<At>> = HashMap::new();
        for (file, module) in self.program.files() {
            let tree = &module.tree;
            for node in tree.subtree(tree.root()) {
                if !matches!(
                    tree.kind(node),
                    "jsx_self_closing_element" | "jsx_opening_element"
                ) {
                    continue;
                }
                let Some(name) = tree.child(node, "name") else {
                    continue;
                };
                if tree.text(name).starts_with(char::is_lowercase) {
                    continue;
                }
                let mut of = At { file, node: name };
                for _ in 0..MAX_HANDED {
                    let Value::Code(made) = self.program.value(of) else {
                        break;
                    };
                    if is_function(self.program.kind(made)) {
                        found.entry(made).or_default().push(At { file, node });
                        break;
                    }
                    let is_kept = ["memo", "forwardRef"]
                        .iter()
                        .any(|name| self.is_of_react(made, name));
                    match self.argument(made, 0).filter(|_| is_kept) {
                        Some(inner) => of = inner,
                        None => break,
                    }
                }
            }
        }
        found
    }

    /// The expression that a tag gives an attribute.
    pub(super) fn attribute(&self, tag: At, key: &str) -> Option<At> {
        let tree = &self.program.module(tag.file)?.tree;
        let attribute = tree.children(tag.node).find(|part| {
            tree.is(*part, "jsx_attribute")
                && tree.children(*part).next().map(|name| tree.text(name)) == Some(key)
        })?;
        let value = tree.children(attribute).nth(1)?;
        let node = match tree.kind(value) {
            "jsx_expression" => tree.children(value).next()?,
            _ => value,
        };
        Some(At { node, ..tag })
    }

    // ── contexts of React ────────────────────────────────────────────────────

    /// Every call of `function` through a context: `const { send } = useContext(Live)`.
    pub(super) fn through_contexts(&self, function: At) -> ThroughContexts {
        let mut found = ThroughContexts {
            is_all: true,
            ..ThroughContexts::default()
        };
        let shared = self.contexts.get_or_init(|| self.all_contexts());
        for (key, taken) in shared.get(&function).into_iter().flatten() {
            found.tags += 1;
            for taken in taken {
                let reach = Reach {
                    everywhere: true,
                    copies: false,
                    steps: MAX_STEPS,
                };
                let walked = flow::uses(self.program, &[Start::Made(*taken)], reach);
                for used in walked.uses {
                    let is_it = used.path.first() == key.as_ref() && used.path.len() < 2;
                    match used.act {
                        Act::Called(call) if is_it => found.calls.push(call),
                        Act::Leaves(_) if is_it || used.path.is_empty() => found.is_all = false,
                        _ => {}
                    }
                }
            }
        }
        found.calls.sort();
        found.calls.dedup();
        found
    }

    /// The functions in what a tag shares, each with its key. The value may be one itself.
    fn functions_in_a_context(&self, value: At) -> Vec<(Option<&'s str>, At)> {
        if let Some(function) = self.kept_function(value) {
            return vec![(None, function)];
        }
        let Value::Code(mut made) = self.program.value(value) else {
            return Vec::new();
        };
        // `useMemo(() => ({ send }), [send])`
        if self.program.kind(made) == "call_expression" && self.is_of_react(made, "useMemo") {
            let maker = self
                .argument(made, 0)
                .and_then(|maker| self.function(maker));
            let back = maker.map_or_else(Vec::new, |maker| self.program.returns(maker));
            let [only] = back.as_slice() else {
                return Vec::new();
            };
            let Value::Code(object) = self.program.value(*only) else {
                return Vec::new();
            };
            made = object;
        }
        let Some(module) = self.program.module(made.file) else {
            return Vec::new();
        };
        let tree = &module.tree;
        if !tree.is(made.node, "object") {
            return Vec::new();
        }
        let parts = tree.children(made.node).filter_map(|part| {
            let (key, node) = match tree.kind(part) {
                "shorthand_property_identifier" => (tree.text(part), part),
                "pair" => {
                    let key = plain_key(tree.text(tree.child(part, "key")?));
                    (key, tree.child(part, "value")?)
                }
                _ => return None,
            };
            let function = self.kept_function(At { node, ..made })?;
            Some((Some(key), function))
        });
        parts.collect()
    }

    fn all_contexts(&self) -> Contexts<'s> {
        let mut found: HashMap<At, Shared> = HashMap::new();
        for (file, module) in self.program.files() {
            let tree = &module.tree;
            if !module.specifiers().contains(&"react") {
                continue;
            }
            let context = |node| match self.program.value(At { file, node }) {
                Value::Code(made) => self.is_of_react(made, "createContext").then_some(made),
                _ => None,
            };
            for node in tree.subtree(tree.root()) {
                match tree.kind(node) {
                    "jsx_opening_element" | "jsx_self_closing_element" => {
                        let Some(name) = tree.child(node, "name") else {
                            continue;
                        };
                        // `<Live.Provider value={...}>`, and `<Live value={...}>`
                        let name = match tree.child(name, "property").map(|p| tree.text(p)) {
                            Some("Provider") => tree.child(name, "object").unwrap_or(name),
                            Some(_) => continue,
                            None => name,
                        };
                        let Some(made) = context(name) else {
                            continue;
                        };
                        let value = self.attribute(At { file, node }, "value");
                        found.entry(made).or_default().given.extend(value);
                    }
                    "call_expression" => {
                        let call = At { file, node };
                        let called = tree.child(node, "function").map_or("", |f| tree.text(f));
                        if !matches!(called.rsplit('.').next(), Some("useContext" | "use")) {
                            continue;
                        }
                        let first = self.argument(call, 0).filter(|first| first.file == file);
                        if let Some(made) = first.and_then(|first| context(first.node)) {
                            found.entry(made).or_default().taken.push(call);
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut found: Vec<(At, Shared)> = found.into_iter().collect();
        found.sort_by_key(|(at, _)| *at);
        let mut by_function = Contexts::new();
        for (_, shared) in found {
            for value in shared.given {
                for (key, function) in self.functions_in_a_context(value) {
                    let all = by_function.entry(function).or_default();
                    all.push((key, shared.taken.clone()));
                }
            }
        }
        by_function
    }

    // ── what a caller adds to an object ──────────────────────────────────────

    /// `message` of `{ id, ...message }`, when it is what the function around it gets.
    pub(super) fn spread_param(&self, object: At) -> Option<ParamRef<'s>> {
        let tree = &self.program.module(object.file)?.tree;
        let mut all = tree
            .children(object.node)
            .filter(|part| tree.is(*part, "spread_element"));
        all.find_map(|part| {
            let node = tree.children(part).next()?;
            match self.program.value(At { node, ..object }) {
                Value::Param(file, param) if param.path.is_empty() && param.default.is_none() => {
                    Some(ParamRef::new(file, &param))
                }
                _ => None,
            }
        })
    }

    /// The object that the caller `by` gives `{ id, ...message }`.
    pub(in crate::message_ends) fn spread_by(&self, object: At, by: By) -> Option<At> {
        let param = self.spread_param(object)?;
        match given(self.program, &param, &self.arguments(by.call)) {
            Given::Code(at) => match self.program.value(at) {
                Value::Code(made) if self.program.kind(made) == "object" => Some(made),
                _ => None,
            },
            _ => None,
        }
    }

    /// The object once for each caller that adds something to it.
    pub(super) fn object_by_callers(&self, object: At, by: Option<By>, found: &mut Vec<Item>) {
        let Some(param) = self.spread_param(object) else {
            return found.push(Item::Object(object, by));
        };
        let callers = self.callers(param.function);
        if by.is_some_and(|by| callers.calls.iter().any(|call| call.call == by.call)) {
            return found.push(Item::Object(object, by));
        }
        if !callers.complete {
            found.push(Item::NotShown);
        }
        let all = callers.calls.iter();
        found.extend(all.map(|call| Item::Object(object, Some(through(*call, by)))));
    }
}
