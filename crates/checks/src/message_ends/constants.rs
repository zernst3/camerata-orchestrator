//! Constants that an end is read from and that also go somewhere else: `EVENTS.paid` is sent here
//! and handed to another package there. The text itself stands only once, so each such use counts
//! as if the text stood in its place.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};

use super::code::Code;
use crate::client_server::syntax::module::{is_function, Scoped};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Value};

/// A text inside of something: the keys that lead to it, and the text.
type Inner<'s> = (Vec<&'s str>, At);

/// A use of a text that no end was read from.
pub(super) struct Used {
    pub(super) text: At,
    pub(super) by: By,
}

pub(super) enum By {
    Read(At),
    /// A file that isn't read, by its number, and the place in it.
    Unread(usize, usize),
}

/// What was found for the places of an expression, so that a long one is climbed only once.
pub(super) type Climbed = RefCell<HashMap<At, bool>>;

struct Walk<'c, 'p, 's> {
    code: &'c Code<'p, 's>,
    /// Whether the name of an end was read from the expression that a place stands in.
    parts_of_ends: Climbed,
    /// The names that stand for a text or for something that holds texts.
    names: HashMap<At, Vec<(FileId, Scoped<'s>)>>,
    /// Where code that isn't read uses a name, by the key that follows.
    elsewhere: HashMap<&'s str, BTreeMap<Option<&'s str>, (usize, usize)>>,
    open: Vec<(At, Inner<'s>)>,
    seen: HashSet<(At, Inner<'s>)>,
    found: Vec<Used>,
}

pub(super) fn uses(code: &Code<'_, '_>) -> Vec<Used> {
    let mut texts = code.read_texts();
    texts.sort();
    if texts.is_empty() {
        return Vec::new();
    }
    let mut names: HashMap<At, Vec<(FileId, Scoped<'_>)>> = HashMap::new();
    for (file, module) in code.program.files() {
        for (name, _) in module.bindings() {
            if let Value::Code(target) = code.program.named(file, name) {
                names.entry(target).or_default().push((file, name));
            }
        }
    }
    let mut walk = Walk {
        code,
        parts_of_ends: Climbed::default(),
        names,
        elsewhere: HashMap::new(),
        open: Vec::new(),
        seen: HashSet::new(),
        found: Vec::new(),
    };
    for text in texts {
        walk.goes_into(text, Vec::new(), text, false);
    }
    while let Some((holder, inner)) = walk.open.pop() {
        walk.follow(holder, &inner);
    }
    walk.found
}

impl<'s> Walk<'_, '_, 's> {
    fn is_part_of_an_end(&self, at: At) -> bool {
        let code = self.code;
        code.up_to_its_call(at, &self.parts_of_ends, |at| code.is_read_as_an_end(at))
    }

    fn hold(&mut self, holder: At, keys: Vec<&'s str>, text: At) {
        if self.seen.insert((holder, (keys.clone(), text))) {
            self.open.push((holder, (keys, text)));
        }
    }

    /// Every use of the names that stand for `holder`.
    fn follow(&mut self, holder: At, (keys, text): &Inner<'s>) {
        for (file, name) in self.names.get(&holder).cloned().unwrap_or_default() {
            let Some(module) = self.code.program.module(file) else {
                continue;
            };
            self.look_elsewhere(name.1, keys, *text);
            for place in module.places_of(name) {
                self.used(At { file, node: *place }, keys.clone(), *text);
            }
        }
    }

    fn look_elsewhere(&mut self, name: &'s str, keys: &[&'s str], text: At) {
        let code = self.code;
        let uses = self.elsewhere.entry(name);
        let uses = uses.or_insert_with(|| code.elsewhere.uses_of_constant(name));
        let first = match keys.first() {
            Some(key) => [None, Some(*key)].iter().filter_map(|k| uses.get(k)).min(),
            None => uses.values().min(),
        };
        if let Some((file, at)) = first.copied() {
            let by = By::Unread(file, at);
            self.found.push(Used { text, by });
        }
    }

    /// The name at `place` stands for what holds the text behind `keys`.
    fn used(&mut self, mut place: At, mut keys: Vec<&'s str>, text: At) {
        let Some(module) = self.code.program.module(place.file) else {
            return;
        };
        let tree = &module.tree;
        loop {
            let up = tree.parent(place.node);
            let is_object = tree.child(up, "object") == Some(place.node);
            let key = match tree.kind(up) {
                "member_expression" if is_object => tree.child(up, "property").map(|k| (k, true)),
                "subscript_expression" if is_object => {
                    tree.child(up, "index").map(|k| (k, tree.is(k, "string")))
                }
                "as_expression"
                | "satisfies_expression"
                | "non_null_expression"
                | "parenthesized_expression" => {
                    place.node = up;
                    continue;
                }
                _ => None,
            };
            let Some((key, is_shown)) = key.filter(|_| !keys.is_empty()) else {
                break;
            };
            if !is_shown {
                // `EVENTS[kind]` may be any of them.
                keys.clear();
            } else if keys[0] == plain_key(tree.text(key)) {
                keys.remove(0);
            } else {
                return;
            }
            place.node = up;
        }
        let up = tree.parent(place.node);
        if tree.is(up, "export_specifier") {
            if let Some(other) = tree.child(up, "alias") {
                self.look_elsewhere(tree.text(other), &keys, text);
            }
            return;
        }
        let is_no_use = matches!(
            tree.kind(up),
            "import_specifier" | "import_clause" | "namespace_import" | "type_query"
        ) || tree.child(up, "name") == Some(place.node)
            || self.code.is_in_type(place);
        if !is_no_use && !self.is_part_of_an_end(place) && !self.code.is_only_logged(place) {
            self.goes_into(place, keys, text, true);
        }
    }

    /// Where the expression at `place` goes: into an object or a list, to a name, or to code that
    /// does something else with it.
    fn goes_into(&mut self, mut place: At, mut keys: Vec<&'s str>, text: At, is_use: bool) {
        let Some(module) = self.code.program.module(place.file) else {
            return;
        };
        let tree = &module.tree;
        self.hold(place, keys.clone(), text);
        let is_its_name = |name: NodeId| {
            let key = module.key_of(tree.text(name), name);
            let value = key.map(|key| self.code.program.named(place.file, key));
            matches!(value, Some(Value::Code(_)))
        };
        let from = place;
        loop {
            let up = tree.parent(place.node);
            let holder = At { node: up, ..place };
            match tree.kind(up) {
                "as_expression"
                | "satisfies_expression"
                | "non_null_expression"
                | "parenthesized_expression"
                | "spread_element" => {}
                "pair" if tree.child(up, "value") == Some(place.node) => {
                    let key = tree
                        .child(up, "key")
                        .filter(|k| !tree.is(*k, "computed_property_name"));
                    match key {
                        Some(key) => keys.insert(0, plain_key(tree.text(key))),
                        None => keys.clear(),
                    }
                }
                "enum_assignment" | "public_field_definition" | "field_definition" => {
                    match tree
                        .child(up, "name")
                        .or_else(|| tree.child(up, "property"))
                    {
                        Some(key) if key != place.node => {
                            keys.insert(0, plain_key(tree.text(key)));
                        }
                        _ => break,
                    }
                }
                "object" => {
                    if tree.is(place.node, "shorthand_property_identifier") {
                        keys.insert(0, tree.text(place.node));
                    }
                    self.hold(holder, keys.clone(), text);
                }
                "enum_body" | "class_body" => {}
                "enum_declaration" | "class_declaration" => {
                    return self.hold(holder, keys, text);
                }
                "array" | "template_substitution" | "template_string" => {
                    keys.clear();
                    self.hold(holder, Vec::new(), text);
                }
                "ternary_expression" if tree.child(up, "condition") != Some(place.node) => {
                    self.hold(holder, keys.clone(), text);
                }
                // `Object.freeze({ ... })`
                "arguments" if tree.text(tree.parent(up)).starts_with("Object.freeze(") => {
                    place.node = up;
                    self.hold(
                        At {
                            node: tree.parent(up),
                            ..place
                        },
                        keys.clone(),
                        text,
                    );
                }
                "variable_declarator" => {
                    let name = tree.child(up, "name");
                    let is_followed = name.is_some_and(|name| match tree.kind(name) {
                        "identifier" => is_its_name(name),
                        "object_pattern" => tree.children(name).all(|part| {
                            tree.is(part, "shorthand_property_identifier_pattern")
                                || tree.is(part, "pair_pattern")
                                    && tree
                                        .child(part, "key")
                                        .is_some_and(|k| !tree.is(k, "computed_property_name"))
                        }),
                        _ => false,
                    });
                    if is_followed {
                        return;
                    }
                    break;
                }
                "export_statement" => {
                    if let Some((file, at)) = self
                        .code
                        .elsewhere
                        .uses_file(self.code.program.path(place.file))
                    {
                        let by = By::Unread(file, at);
                        self.found.push(Used { text, by });
                    }
                    return;
                }
                _ => break,
            }
            place.node = tree.parent(place.node);
            if self.code.is_read_as_an_end(place) {
                return;
            }
        }
        if is_use {
            let by = By::Read(from);
            self.found.push(Used { text, by });
        }
    }
}

impl Code<'_, '_> {
    /// `console.log(EVENTS.paid)` sends nothing.
    pub(super) fn is_only_logged(&self, at: At) -> bool {
        let Some(module) = self.program.module(at.file) else {
            return false;
        };
        self.up_to_its_call(at, &self.only_logged, |at| {
            let up = module.tree.parent(at.node);
            let call = At {
                node: module.tree.parent(up),
                ..at
            };
            module.tree.is(up, "arguments")
                && self.called_from(call).is_some_and(|(package, path)| {
                    package.is_empty() && path.first() == Some(&"console")
                })
        })
    }

    fn is_in_type(&self, at: At) -> bool {
        self.up_to_its_call(at, &self.in_types, |at| {
            matches!(self.program.kind(at), "type_query" | "type_annotation")
        })
    }

    /// Whether `is` holds for the place or for an expression around it, up to the argument it is
    /// part of.
    pub(super) fn up_to_its_call(
        &self,
        mut at: At,
        known: &Climbed,
        is: impl Fn(At) -> bool,
    ) -> bool {
        let Some(tree) = self.program.module(at.file).map(|m| &m.tree) else {
            return false;
        };
        let mut climbed = Vec::new();
        let found = loop {
            if let Some(known) = known.borrow().get(&at) {
                break *known;
            }
            climbed.push(at);
            if is(at) {
                break true;
            }
            let up = tree.parent(at.node);
            let kind = tree.kind(up);
            if up == at.node
                || kind == "arguments"
                || kind.ends_with("statement")
                || is_function(kind)
            {
                break false;
            }
            at.node = up;
        };
        // What holds around a place holds for it as well.
        known
            .borrow_mut()
            .extend(climbed.into_iter().map(|at| (at, found)));
        found
    }
}
