//! What a call does with a dictionary that it gets: a function of the repository that only reads
//! it, or a database that puts in a number.

use tree_sitter::Node;

use super::callers::In;
use super::changes::is_quiet;
use super::{descendants, named_children, Arguments, Walk};
use crate::message_ends::fields::Shape;

/// Functions that hand it on, one to the next.
const MAX_FUNCTIONS: usize = 4;
const FUNCTIONS: &[&str] = &["function_definition", "lambda"];

impl<'t> Walk<'t> {
    /// The fields that something else puts into the dictionary that stands at `place`, or takes out
    /// of it: a call that gets it, or code that has it under another name. `None` when it may be
    /// any.
    pub(super) fn put_in_elsewhere(&self, at: usize, place: Node<'t>) -> Option<Vec<String>> {
        self.done_at((at, place), MAX_FUNCTIONS)
    }

    fn done_by(&self, (at, place): In<'t>, left: usize) -> Option<Vec<String>> {
        let left = left.checked_sub(1)?;
        let file = &self.files[at];
        let up = file.up(place)?;
        // `save(note=m)`
        let is_named = up.kind() == "keyword_argument";
        let list = if is_named { file.up(up)? } else { up };
        let call = file.up(list).filter(|call| call.kind() == "call")?;
        let called = call.child_by_field_name("function")?;
        let name = file.text(called).rsplit('.').next().unwrap_or_default();
        if is_quiet(name) {
            return Some(Vec::new());
        }
        // MongoDB gives what it stores a number. No other package has this one.
        if name == "insert_one" && self.functions_named(name).is_empty() {
            return Some(vec!["_id".to_string()]);
        }
        let (of, function) = self.function_behind(at, called)?;
        let given = Arguments::of(file, call);
        (!given.has_list).then_some(())?;
        let home = &self.files[of];
        // `@fills def save(m)`
        let is_wrapped = home
            .up(function)
            .is_some_and(|up| up.kind() == "decorated_definition");
        (!is_wrapped).then_some(())?;
        let parameters = named_children(function.child_by_field_name("parameters")?);
        let mut parameters = parameters.into_iter().filter(|p| p.kind() != "comment");
        let first = parameters.clone().next();
        let first = first.and_then(|p| home.name_of_parameter(p));
        let own = usize::from(matches!(first, Some("self" | "cls")));
        let index = given.plain.iter().position(|one| *one == place);
        let named = given.named.iter().find(|(_, value)| *value == place);
        let parameter = match (index, named) {
            (Some(index), _) => parameters.nth(index + own),
            (None, Some((name, _))) => {
                parameters.find(|p| home.name_of_parameter(*p) == Some(name))
            }
            (None, None) => None,
        };
        let parameter = home.name_of_parameter(parameter?)?;
        self.done_under((of, function), parameter, left)
    }

    /// The same for every place of a name in `function`, that belongs to `scope`.
    fn done_under(
        &self,
        (of, scope): In<'t>,
        parameter: &'t str,
        left: usize,
    ) -> Option<Vec<String>> {
        let home = &self.files[of];
        let mut found = Vec::new();
        for node in descendants(scope) {
            let is_it = node.kind() == "identifier"
                && home.text(node) == parameter
                && home.is_name(node)
                && home.scopes.around(node, parameter) == Some(scope);
            if is_it {
                found.extend(self.done_at((of, node), left)?);
            }
        }
        Some(found)
    }

    /// The same for one place of a name.
    fn done_at(&self, (at, node): In<'t>, left: usize) -> Option<Vec<String>> {
        let file = &self.files[at];
        let nothing = Some(Vec::new());
        let up = file.up(node)?;
        let is = |field: &str| up.child_by_field_name(field) == Some(node);
        let outer = file.up(up);
        let key = |of: Option<Node<'t>>| {
            let key = of.and_then(|key| file.plain_text(key))?;
            Some(vec![key])
        };
        match up.kind() {
            "subscript" if is("value") => {
                let is_read = outer.is_none_or(|outer| {
                    let is_set = matches!(outer.kind(), "assignment" | "augmented_assignment")
                        && outer.child_by_field_name("left") == Some(up);
                    !is_set
                        && matches!(
                            outer.kind(),
                            "argument_list"
                                | "tuple"
                                | "list"
                                | "pair"
                                | "comparison_operator"
                                | "not_operator"
                                | "if_statement"
                                | "interpolation"
                                | "binary_operator"
                                | "return_statement"
                        )
                });
                if is_read {
                    return nothing;
                }
                key(up.child_by_field_name("subscript"))
            }
            "attribute" if is("object") => {
                let method = up.child_by_field_name("attribute");
                match method.map_or("", |method| file.text(method)) {
                    "get" | "items" | "keys" | "values" | "copy" => nothing,
                    "pop" | "setdefault" => {
                        let call = outer.filter(|call| call.kind() == "call")?;
                        key(Arguments::of(file, call).plain.first().copied())
                    }
                    "update" => self.put_in_by(at, outer?),
                    _ => None,
                }
            }
            "argument_list" => self.done_by((at, node), left),
            "keyword_argument" if is("value") => self.done_by((at, node), left),
            // `n = m`
            "assignment" if is("right") => {
                let name = up.child_by_field_name("left")?;
                (name.kind() == "identifier").then_some(())?;
                let left = left.checked_sub(1)?;
                let text = file.text(name);
                let function = file.scopes.around(name, text)?;
                self.done_under((at, function), text, left)
            }
            // The name gets another value, and this one is left as it is.
            "assignment" if is("left") => nothing,
            "for_statement" | "for_in_clause" if is("right") => nothing,
            "comparison_operator"
            | "not_operator"
            | "if_statement"
            | "interpolation"
            | "dictionary_splat" => nothing,
            "boolean_operator" => outer
                .is_some_and(|outer| outer.kind() == "if_statement")
                .then(Vec::new),
            // Its own parameter, `m` and `m: dict`
            "parameters" | "typed_parameter" => nothing,
            _ => None,
        }
    }

    /// `m` after `m = clean(m)`, for a name that its function gets: the value, when the function
    /// sets it once, in front of `node` and in every case.
    pub(super) fn set_anew(&self, (at, node): In<'t>) -> Option<Node<'t>> {
        let file = &self.files[at];
        let name = file.text(node);
        let function = file.scopes.around(node, name)?;
        (function.kind() == "function_definition").then_some(())?;
        (file.above(node, FUNCTIONS) == Some(function)).then_some(())?;
        let mut set = file.names.get(name)?.iter().filter_map(|place| {
            let up = file.up(*place)?;
            let is_it = file.scopes.around(*place, name) == Some(function)
                && ["left", "name"]
                    .iter()
                    .any(|field| up.child_by_field_name(field) == Some(*place))
                && matches!(
                    up.kind(),
                    "assignment" | "augmented_assignment" | "named_expression" | "for_statement"
                );
            is_it.then_some(up)
        });
        let (only, None) = (set.next()?, set.next()) else {
            return None;
        };
        let body = function.child_by_field_name("body");
        let is_always = only.kind() == "assignment"
            && file.up(only).and_then(|statement| file.up(statement)) == body;
        (is_always && only.end_byte() <= node.start_byte()).then_some(())?;
        only.child_by_field_name("right")
    }

    /// What such a name is where it is sent.
    pub(super) fn shape_set_anew(
        &self,
        (at, node): In<'t>,
        by: Option<In<'t>>,
        left: usize,
    ) -> Option<Shape> {
        let value = self.set_anew((at, node))?;
        Some(match self.shape((at, value), by, left) {
            Shape::Fields(fields) => Shape::Fields(self.changed(at, node, value, fields)),
            Shape::Got(got) => self.after((at, node), value, got),
            _ => Shape::Unknown,
        })
    }
}
