//! What one place writes under a key: the fields of an object, or a text.

use std::collections::BTreeSet;

use super::inside::{field, Values, MAX_CALLERS, MAX_DEPTH};
use crate::client_server::app::kept::is_changed;
use crate::client_server::syntax::module::{is_function, Binding, Module, Scoped};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Value};
use crate::client_server::text::{given, plain, Given, ParamRef, Reader};
use crate::client_server::Place;
use crate::stored_ends::form::{Inside, ITEM};
use crate::tool_ends::{fields_of_schema, fields_of_type};

/// Methods that give a list with the items of the first one.
const SAME_ITEMS: &[&str] = &[
    "filter",
    "slice",
    "sort",
    "toSorted",
    "reverse",
    "toReversed",
];

impl<'s> Values<'_, '_, 's> {
    /// What `value` puts into the store. `calls` are the calls that led here, the innermost one
    /// first.
    pub(super) fn written(&self, value: At, calls: &[At]) -> Inside {
        self.written_in(value, calls, MAX_DEPTH)
    }

    fn written_in(&self, value: At, calls: &[At], left: usize) -> Inside {
        let Some(left) = self.step(left) else {
            return Inside::unknown();
        };
        let texts = Reader::new(self.program).read(value);
        let texts: Option<BTreeSet<String>> = texts.iter().map(|text| plain(text)).collect();
        if let Some(texts) = texts.filter(|texts| !texts.is_empty()) {
            return Inside {
                texts,
                ..Inside::default()
            };
        }
        if self.is_a_flag(value) {
            return Inside {
                texts: ["true", "false"].map(str::to_string).into(),
                ..Inside::default()
            };
        }
        match self.program.value(value) {
            Value::Code(code) if self.called(code) == "JSON.stringify" => {
                match self.arguments(code).first() {
                    Some(object) => self.object(*object, calls, left),
                    None => Inside::unknown(),
                }
            }
            Value::Param(file, param) => {
                let param = ParamRef::new(file, &param);
                self.given(&param, calls, &|at| self.written_in(at, calls, left))
            }
            _ => Inside::unknown(),
        }
    }

    /// What the code of this key gives for `value`: a helper of its own takes it as a parameter.
    pub(super) fn given_as(&self, value: At, calls: &[At]) -> At {
        let mut at = value;
        for call in calls {
            // `JSON.stringify(value)` is the same value.
            let whole = match self.called(at) {
                "JSON.stringify" | "String" => self.arguments(at).first().copied(),
                _ => Some(at),
            };
            let Some(Value::Param(file, param)) = whole.map(|at| self.program.value(at)) else {
                break;
            };
            let param = ParamRef::new(file, &param);
            if self.program.callee(*call) != Some(param.function) {
                continue;
            }
            match given(self.program, &param, &self.arguments(*call)) {
                Given::Code(given) => at = given,
                _ => break,
            }
        }
        at
    }

    /// `isOpen.toString()` or `String(isOpen)`, where the code says that it is true or false.
    fn is_a_flag(&self, value: At) -> bool {
        let Value::Code(call) = self.program.value(value) else {
            return false;
        };
        let flag = match self.called(call) {
            "String" => self.arguments(call).first().copied(),
            called if called.ends_with(".toString") => self.module(call).and_then(|module| {
                let callee = module.tree.child(call.node, "function")?;
                let node = module.tree.child(module.bare(callee), "object")?;
                Some(At { node, ..call })
            }),
            _ => None,
        };
        let typed = flag.and_then(|flag| self.type_of(flag));
        let text = typed.and_then(|at| Some(self.module(at)?.tree.text(at.node)));
        text.is_some_and(|text| text.trim_start_matches(':').trim() == "boolean")
    }

    /// What the callers give for a parameter, read with `read`. Without a caller nothing is
    /// known.
    fn given(&self, param: &ParamRef<'s>, calls: &[At], read: &dyn Fn(At) -> Inside) -> Inside {
        let known = calls
            .iter()
            .find(|call| self.program.callee(**call) == Some(param.function));
        let calls = match known {
            Some(call) => std::slice::from_ref(call),
            None => self.callers(param.function),
        };
        if calls.is_empty() || calls.len() > MAX_CALLERS {
            return Inside::unknown();
        }
        let each =
            calls.iter().map(
                |call| match given(self.program, param, &self.arguments(*call)) {
                    Given::Code(at) => read(at),
                    _ => Inside::unknown(),
                },
            );
        each.reduce(Inside::or).unwrap_or_else(Inside::unknown)
    }

    /// The fields of the object, or of the items of the list, at `at`.
    fn object(&self, at: At, calls: &[At], left: usize) -> Inside {
        let Some(left) = self.step(left) else {
            return Inside::unknown();
        };
        let shown = self.shown(at, calls, left);
        if shown.shows("") {
            return shown;
        }
        // What the code calls it says which fields it has.
        self.said(at, calls, left).unwrap_or(shown)
    }

    fn shown(&self, at: At, calls: &[At], left: usize) -> Inside {
        let program = self.program;
        match program.value(at) {
            Value::Param(file, param) => {
                let param = ParamRef::new(file, &param);
                self.given(&param, calls, &|at| self.object(at, calls, left))
            }
            Value::Code(code) => match program.kind(code) {
                "object" | "array" if is_changed(program, at, None) => Inside::unknown(),
                "object" => self.members(code, calls, left),
                "array" => self.items(code, calls, left),
                "string" | "number" | "true" | "false" | "null" | "template_string"
                | "binary_expression" | "unary_expression" => Inside::default(),
                // Any of them may be written.
                "ternary_expression" => {
                    let parts = ["consequence", "alternative"];
                    self.either(code, &parts, calls, left)
                }
                "call_expression" => self.made(code, calls, left),
                _ => Inside::unknown(),
            },
            _ => Inside::unknown(),
        }
    }

    fn either(&self, at: At, parts: &[&str], calls: &[At], left: usize) -> Inside {
        let tree = self.module(at).map(|m| &m.tree);
        let parts = parts.iter().filter_map(|part| tree?.child(at.node, part));
        let each = parts.map(|node| self.object(At { node, ..at }, calls, left));
        each.reduce(Inside::or).unwrap_or_else(Inside::unknown)
    }

    /// What a call gives.
    fn made(&self, call: At, calls: &[At], left: usize) -> Inside {
        // What was read before is written again.
        if self.is_loaded(call, left) {
            return Inside::default();
        }
        if let Some(function) = self.program.callee(call) {
            let returns = self.program.returns(function);
            let each = returns.iter().map(|at| self.object(*at, &[call], left));
            return each.reduce(Inside::or).unwrap_or_else(Inside::unknown);
        }
        let Some(module) = self.module(call) else {
            return Inside::unknown();
        };
        let tree = &module.tree;
        let here = |node| At { node, ..call };
        let callee = tree.child(call.node, "function").map(|c| module.bare(c));
        let parts =
            callee.and_then(|c| Some((tree.child(c, "object")?, tree.child(c, "property")?)));
        let Some((object, method)) = parts else {
            return Inside::unknown();
        };
        match tree.text(method) {
            name if SAME_ITEMS.contains(&name) => self.object(here(object), calls, left),
            "concat" => {
                let own = self.object(here(object), calls, left);
                let more = self.arguments(call);
                let more = more.iter().map(|at| self.object(*at, calls, left));
                more.fold(own, Inside::or)
            }
            "map" => {
                let function = self
                    .arguments(call)
                    .first()
                    .map(|at| self.program.value(*at));
                let Some(Value::Code(function)) = function else {
                    return Inside::unknown().below(ITEM);
                };
                if !is_function(self.program.kind(function)) {
                    return Inside::unknown().below(ITEM);
                }
                let returns = self.program.returns(function);
                let each = returns.iter().map(|at| self.object(*at, calls, left));
                let item = each.reduce(Inside::or).unwrap_or_else(Inside::unknown);
                item.below(ITEM)
            }
            // `Settings.parse(value)` lets nothing through but its fields.
            "parse" => {
                let known = fields_of_schema(self.program, here(object));
                let Some(known) = known.filter(|known| known.whole) else {
                    return Inside::unknown();
                };
                let names = known.needed.into_keys().map(|name| (name, None));
                self.with(names, call, left)
            }
            _ => Inside::unknown(),
        }
    }

    fn members(&self, object: At, calls: &[At], left: usize) -> Inside {
        let Some(module) = self.module(object) else {
            return Inside::unknown();
        };
        let tree = &module.tree;
        let here = |node| At { node, ..object };
        let mut found = Inside::default();
        for member in tree.children(object.node) {
            let (name, value) = match tree.kind(member) {
                "pair" => (
                    tree.child(member, "key")
                        .filter(|key| !tree.is(*key, "computed_property_name")),
                    tree.child(member, "value"),
                ),
                "shorthand_property_identifier" => (Some(member), Some(member)),
                "comment" => continue,
                "spread_element" => {
                    let from = tree.children(member).next();
                    let more = match from {
                        Some(from) => self.object(here(from), calls, left),
                        None => Inside::unknown(),
                    };
                    found = found.or(more);
                    continue;
                }
                _ => (None, None),
            };
            let name = name.map(|name| (name, plain_key(tree.text(name))));
            let Some((node, name)) = name.filter(|(_, name)| !name.contains(['.', '['])) else {
                found = found.or(Inside::unknown());
                continue;
            };
            let place = Place::of(self.program, here(node));
            found.fields.insert(name.to_string(), field(place));
            let inner = match value {
                Some(value) => self.object(here(value), calls, left),
                None => Inside::unknown(),
            };
            found = found.or(inner.below(name));
        }
        found
    }

    fn items(&self, list: At, calls: &[At], left: usize) -> Inside {
        let Some(module) = self.module(list) else {
            return Inside::unknown();
        };
        let tree = &module.tree;
        let here = |node| At { node, ..list };
        let mut found = Inside::default();
        for item in tree.children(list.node) {
            let more = match tree.kind(item) {
                "comment" => continue,
                "spread_element" => match tree.children(item).next() {
                    Some(from) => self.object(here(from), calls, left),
                    None => Inside::unknown(),
                },
                _ => self.object(here(item), calls, left).below(ITEM),
            };
            found = found.or(more);
        }
        found
    }

    // --- What a type says.

    /// What the type of a name says.
    fn said(&self, at: At, calls: &[At], left: usize) -> Option<Inside> {
        let module = self.module(at)?;
        let tree = &module.tree;
        let node = module.bare(at.node);
        let here = |node| At { node, ..at };
        let name = module.key_of(tree.text(node), node)?;
        // The type stands beside the place where the name is declared.
        let written = match module.binding_at(name)? {
            Binding::Param(_) | Binding::Value(_) => self.type_of(at)?,
            // `const [items, setItems] = useState<Item[]>([])`.
            Binding::Other => {
                let state = state_of(module, name)?;
                match tree.child(state, "type_arguments") {
                    Some(given) => here(tree.children(given).next()?),
                    // TypeScript takes the type of the first value.
                    None => {
                        let path = self.program.path(at.file);
                        let is_typed = path.ends_with(".ts") || path.ends_with(".tsx");
                        let first = self.arguments(here(state)).first().copied();
                        let first = first.filter(|f| is_typed && self.program.kind(*f) == "object");
                        return Some(self.object(first?, calls, left));
                    }
                }
            }
            _ => return None,
        };
        Some(self.of_type(written, left)).filter(|found| found.shows(""))
    }

    /// The type that is written where the name at `at` is declared.
    fn type_of(&self, at: At) -> Option<At> {
        let module = self.module(at)?;
        let tree = &module.tree;
        let node = module.bare(at.node);
        let here = |node| At { node, ..at };
        match module.binding_at(module.key_of(tree.text(node), node)?)? {
            Binding::Param(param) => {
                let parameters = tree.child(param.function, "parameters")?;
                let parameter = tree.children(parameters).nth(param.index)?;
                let written = here(tree.child(parameter, "type")?);
                // `({ items }: Props)` takes a field of it.
                param.path.iter().try_fold(written, |at, key| {
                    fields_of_type(self.program, at)?.remove(*key).flatten()
                })
            }
            Binding::Value(value) => tree.child(tree.parent(*value), "type").map(here),
            _ => None,
        }
    }

    fn of_type(&self, written: At, left: usize) -> Inside {
        let Some((left, module)) = self.step(left).zip(self.module(written)) else {
            return Inside::unknown();
        };
        let tree = &module.tree;
        let here = |node| At { node, ..written };
        let first = |node| tree.children(node).next();
        match tree.kind(written.node) {
            "type_annotation" | "parenthesized_type" | "readonly_type" => {
                let own = first(written.node);
                own.map_or_else(Inside::unknown, |node| self.of_type(here(node), left))
            }
            "array_type" => {
                let own = first(written.node);
                let item = own.map_or_else(Inside::unknown, |n| self.of_type(here(n), left));
                item.below(ITEM)
            }
            "generic_type"
                if tree
                    .child(written.node, "name")
                    .is_some_and(|n| matches!(tree.text(n), "Array" | "ReadonlyArray")) =>
            {
                let own = tree.child(written.node, "type_arguments").and_then(first);
                let item = own.map_or_else(Inside::unknown, |n| self.of_type(here(n), left));
                item.below(ITEM)
            }
            "union_type" => {
                let parts = tree.children(written.node);
                let each = parts.map(|node| self.of_type(here(node), left));
                each.reduce(Inside::or).unwrap_or_else(Inside::unknown)
            }
            "predefined_type"
                if !matches!(tree.text(written.node), "any" | "unknown" | "object") =>
            {
                Inside::default()
            }
            "literal_type" | "undefined" | "null" => Inside::default(),
            _ => match fields_of_type(self.program, written) {
                Some(fields) => self.with(fields, written, left),
                None => Inside::unknown(),
            },
        }
    }

    fn with(
        &self,
        fields: impl IntoIterator<Item = (String, Option<At>)>,
        at: At,
        left: usize,
    ) -> Inside {
        let mut found = Inside::default();
        for (name, own) in fields {
            if name.contains(['.', '[']) {
                found = found.or(Inside::unknown());
                continue;
            }
            let place = Place::of(self.program, own.unwrap_or(at));
            found.fields.insert(name.clone(), field(place));
            let inner = own.map_or_else(Inside::unknown, |own| self.of_type(own, left));
            found = found.or(inner.below(&name));
        }
        found
    }
}

/// The call of `useState` whose value is behind `name`.
fn state_of<'s>(module: &Module<'s>, name: Scoped<'s>) -> Option<NodeId> {
    let tree = &module.tree;
    let mut declared = tree
        .subtree(tree.root())
        .filter(|n| tree.is(*n, "variable_declarator"));
    declared.find_map(|node| {
        let pattern = tree.child(node, "name")?;
        let first = tree.children(pattern).next()?;
        let is_first = tree.is(pattern, "array_pattern")
            && module.key_of(tree.text(first), first) == Some(name);
        let call = module.bare(tree.child(node, "value")?);
        let called = tree.child(call, "function").map(|f| tree.text(f));
        (is_first && matches!(called, Some("useState" | "React.useState"))).then_some(call)
    })
}
