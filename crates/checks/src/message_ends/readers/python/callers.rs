//! What a function gets from those who call it: `emit_to_users("paid", data)` for a helper that
//! sends `event`.

use super::*;
use crate::message_ends::pattern::Piece;

/// Helpers followed from the library to the code that writes the name.
const MAX_HELPERS: usize = 3;
/// Names of one place. Past them it counts as put together at run time.
const MAX_NAMES: usize = 200;
/// Methods that many classes have. A call of one says nothing about whose it is.
const COMMON: &[&str] = &[
    "emit", "send", "call", "on", "get", "set", "add", "run", "publish", "update", "push", "write",
];

/// An expression in a file.
pub(super) type In<'t> = (usize, Node<'t>);

/// A name, and the call of a helper that gives it.
pub(super) type Named<'t> = (Pattern, Option<In<'t>>);

/// What the callers of a function give one of its parameters.
pub(super) struct GivenBy<'t> {
    /// The argument and the call. The default of the parameter stands for one that is not given.
    pub(super) all: Vec<(In<'t>, In<'t>)>,
    /// Whether nothing else may call it.
    pub(super) complete: bool,
}

impl<'t> Walk<'t> {
    /// Every name an expression may be.
    pub(super) fn names_of(&mut self, file: usize, node: Node<'t>) -> Vec<Named<'t>> {
        let mut found = Vec::new();
        self.names_in_helpers(file, node, None, MAX_HELPERS, &mut found);
        if found.is_empty() || found.len() > MAX_NAMES {
            return vec![(Pattern::open(), None)];
        }
        found.sort_by_key(|(name, by)| {
            (
                by.map(|(file, call)| (file, call.start_byte())),
                name.clone(),
            )
        });
        found.dedup();
        found
    }

    fn names_in_helpers(
        &mut self,
        file: usize,
        node: Node<'t>,
        by: Option<In<'t>>,
        left: usize,
        found: &mut Vec<Named<'t>>,
    ) {
        if found.len() > MAX_NAMES {
            return;
        }
        let plain = self.name_of(file, node);
        if !plain.pieces().contains(&Piece::Open) {
            return found.push((plain, by));
        }
        match node.kind() {
            "conditional_expression" => {
                let parts = named_children(node);
                if let [yes, _, no] = parts.as_slice() {
                    self.names_in_helpers(file, *yes, by, left, found);
                    self.names_in_helpers(file, *no, by, left, found);
                    return;
                }
            }
            // `f"room:{action}"` with a name that is known.
            "string" => {
                let parts = named_children(node).into_iter();
                let mut parts = parts.filter(|part| part.kind() == "interpolation");
                let inner = parts
                    .next()
                    .and_then(|part| named_children(part).first().copied());
                if let (Some(inner), None) = (inner, parts.next()) {
                    let mut names = Vec::new();
                    self.names_in_helpers(file, inner, by, left, &mut names);
                    let filled = names.into_iter().map(|(name, by)| {
                        let pieces = plain.pieces().iter().flat_map(|piece| match piece {
                            Piece::Open => name.pieces().to_vec(),
                            other => vec![other.clone()],
                        });
                        (Pattern::new(pieces), by)
                    });
                    found.extend(filled);
                    return;
                }
            }
            "identifier" => {
                if let Some(values) = self.local_values(file, node) {
                    // `name = name.lower()` leads back to itself.
                    let is_its_own = values.iter().any(|value| self.holds(file, *value, node));
                    match left.checked_sub(1).filter(|_| !is_its_own) {
                        Some(left) => {
                            for value in values {
                                self.names_in_helpers(file, value, by, left, found);
                            }
                        }
                        None => found.push((plain, by)),
                    }
                    return;
                }
                if let Some(items) = self.items_of_a_loop(file, node) {
                    for item in items {
                        self.names_in_helpers(file, item, by, left, found);
                    }
                    return;
                }
                let given = left.checked_sub(1);
                let given = given.and_then(|left| Some((left, self.given_by_callers(file, node)?)));
                if let Some((left, given)) = given {
                    for ((at, argument), call) in given.all {
                        self.names_in_helpers(at, argument, by.or(Some(call)), left, found);
                    }
                    if !given.complete {
                        found.push((plain, by));
                    }
                    return;
                }
            }
            _ => {}
        }
        found.push((plain, by));
    }

    /// The values that a function gives a name of its own.
    pub(super) fn local_values(&self, file: usize, node: Node<'t>) -> Option<Vec<Node<'t>>> {
        let file = &self.files[file];
        let name = file.text(node);
        let scope = file.scopes.around(node, name)?;
        file.scopes.values_in(Some(scope.start_byte()), name)
    }

    /// Whether an expression uses the name `name`.
    fn holds(&self, file: usize, value: Node<'t>, name: Node<'t>) -> bool {
        let file = &self.files[file];
        let name = file.text(name);
        let mut parts = descendants(value).into_iter();
        parts.any(|part| part.kind() == "identifier" && file.text(part) == name)
    }

    /// `for action in ("join", "leave"):`
    fn items_of_a_loop(&self, file: usize, node: Node<'t>) -> Option<Vec<Node<'t>>> {
        let of = &self.files[file];
        let name = of.text(node);
        let mut at = of.above(node, &["for_statement"]);
        while let Some(around) = at {
            let left = around.child_by_field_name("left")?;
            if left.kind() == "identifier" && of.text(left) == name {
                let mut over = around.child_by_field_name("right")?;
                if over.kind() == "identifier" {
                    let scope = of.scopes.around(over, of.text(over));
                    let scope = scope.map(|scope| scope.start_byte());
                    over = of.scopes.value_in(scope, of.text(over))?;
                }
                let is_list = matches!(over.kind(), "tuple" | "list" | "set");
                return is_list.then(|| named_children(over));
            }
            at = of
                .up(around)
                .and_then(|up| of.above(up, &["for_statement"]));
        }
        None
    }

    /// What the callers give the parameter that `node` is a name for. `None` when it is none.
    pub(super) fn given_by_callers(&self, file: usize, node: Node<'t>) -> Option<GivenBy<'t>> {
        let of = &self.files[file];
        let name = of.text(node);
        let function = of.scopes.around(node, name)?;
        if function.kind() != "function_definition" {
            return None;
        }
        let parameters = named_children(function.child_by_field_name("parameters")?);
        let index = parameters
            .iter()
            .position(|p| of.name_of_parameter(*p) == Some(name))?;
        let default = parameters[index].child_by_field_name("value");
        let calls = self.calls_of(file, function)?;
        let first = usize::from(calls.of_object);
        let mut found = GivenBy {
            all: Vec::new(),
            complete: calls.complete && !calls.all.is_empty(),
        };
        let is_named_only = parameters[..index]
            .iter()
            .any(|p| matches!(p.kind(), "keyword_separator" | "list_splat_pattern"));
        for (at, call) in calls.all {
            let arguments = Arguments::of(&self.files[at], call);
            let place = match is_named_only {
                true => usize::MAX,
                false => index.checked_sub(first)?,
            };
            match (arguments.get(place, name), default) {
                (Some(argument), _) if !arguments.is_open => {
                    found.all.push(((at, argument), (at, call)));
                }
                (None, Some(default)) if !arguments.is_open => {
                    found.all.push(((file, default), (at, call)));
                }
                _ => found.complete = false,
            }
        }
        Some(found)
    }

    /// Every call of a function of the repository.
    pub(super) fn calls_of(&self, file: usize, function: Node<'t>) -> Option<Calls<'t>> {
        let of = &self.files[file];
        let name = of.text(function.child_by_field_name("name")?);
        let up = of.up(function)?;
        let is_started_elsewhere = up.kind() == "decorated_definition"
            && named_children(up).iter().any(|part| {
                part.kind() == "decorator"
                    && !matches!(of.text(*part), "@staticmethod" | "@classmethod")
            });
        let around = of.above(up, &["class_definition", "function_definition"]);
        let class = around.filter(|around| around.kind() == "class_definition");
        let mut found = Calls {
            all: Vec::new(),
            complete: !is_started_elsewhere,
            of_object: false,
        };
        if class.is_some() {
            let first = named_children(function.child_by_field_name("parameters")?);
            let first = first.first().and_then(|p| of.name_of_parameter(*p));
            found.of_object = matches!(first, Some("self" | "cls"));
        } else if around.is_some() {
            return None;
        }
        let is_one_of_many = class.is_some() && self.is_defined_twice(name);
        let importers = self.importers.get(&file).into_iter().flatten().copied();
        let files: Vec<usize> = match class {
            None => std::iter::once(file).chain(importers).collect(),
            Some(_) => (0..self.files.len()).collect(),
        };
        for at in files {
            let here = &self.files[at];
            for node in here.names.get(name).into_iter().flatten() {
                let Some(up) = here.up(*node) else {
                    continue;
                };
                let is_key =
                    up.kind() == "attribute" && up.child_by_field_name("attribute") == Some(*node);
                let whole = if is_key { up } else { *node };
                if !is_key && (!here.is_name(*node) || up.kind() == "function_definition") {
                    continue;
                }
                let is_it = match class {
                    None => self.names_in(at, whole) == Some((file, name)),
                    Some(class) => {
                        let object = whole.child_by_field_name("object");
                        let object = object.map(|o| here.text(o));
                        let is_own = matches!(object, Some("self" | "cls"))
                            && at == file
                            && here.above(whole, &["class_definition"]) == Some(class);
                        is_own || is_key && !is_one_of_many && !COMMON.contains(&name)
                    }
                };
                if !is_it {
                    // Another object may have a method of this name, and it may be this one.
                    found.complete &= !(is_key && class.is_some());
                    continue;
                }
                let call = here.up(whole).filter(|call| {
                    call.kind() == "call" && call.child_by_field_name("function") == Some(whole)
                });
                match call {
                    Some(call) => found.all.push((at, call)),
                    None => found.complete = false,
                }
            }
        }
        Some(found)
    }

    fn is_defined_twice(&self, name: &str) -> bool {
        let all = self.files.iter().flat_map(|file| {
            let named = file.names.get(name).into_iter().flatten();
            named.filter(|node| {
                let up = file.up(**node);
                up.is_some_and(|up| {
                    up.kind() == "function_definition"
                        && up.child_by_field_name("name") == Some(**node)
                })
            })
        });
        all.count() > 1
    }
}

/// The calls of a function.
pub(super) struct Calls<'t> {
    pub(super) all: Vec<In<'t>>,
    pub(super) complete: bool,
    /// Whether its first parameter is the object it is called on.
    pub(super) of_object: bool,
}

impl<'t> File<'t> {
    pub(super) fn name_of_parameter(&self, node: Node<'t>) -> Option<&'t str> {
        match node.kind() {
            "identifier" => Some(self.text(node)),
            "typed_parameter" => named_children(node).first().map(|n| self.text(*n)),
            "default_parameter" | "typed_default_parameter" => {
                node.child_by_field_name("name").map(|n| self.text(n))
            }
            _ => None,
        }
    }
}
