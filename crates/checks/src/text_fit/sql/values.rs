//! Every value that a file gives to a name, or that a part of them is not visible.

use tree_sitter::Node;

use super::super::{ancestors, collect, last_part};
use super::Scope;

impl<'a> Scope<'a, '_> {
    /// Whether `name` only ever is a list written in this file, whatever stands in it.
    pub(super) fn is_list_made_here(&self, name: &str) -> bool {
        self.bound_values(name, false)
            .is_some_and(|v| !v.is_empty() && v.iter().all(|n| n.kind() == "array"))
    }

    pub(super) fn is_declared_here(&self, name: &str) -> bool {
        self.values_of(name).is_none_or(|v| !v.is_empty())
            || !collect(self.root, &|n| {
                matches!(n.kind(), "function_definition" | "function_declaration")
                    && self.field(n, "name") == name
            })
            .is_empty()
    }

    /// Every value the file gives to `name`, or `None` when a part of them is not visible: the
    /// name is a parameter, an import, a caught error, or its content is changed in place.
    pub(in crate::text_fit) fn values_of(&self, name: &str) -> Option<Vec<Node<'a>>> {
        self.bound_values(name, true)
    }

    pub(super) fn bound_values(&self, name: &str, with_entries: bool) -> Option<Vec<Node<'a>>> {
        let mut values = Vec::new();
        for node in collect(self.root, &|n| {
            n.kind() == "identifier" && self.file.text(n) == name
                || n.kind() == "shorthand_property_identifier_pattern" && self.file.text(n) == name
        }) {
            let Some(parent) = node.parent() else {
                continue;
            };
            let is =
                |field: &str| parent.child_by_field_name(field).map(|n| n.id()) == Some(node.id());
            match parent.kind() {
                "variable_declarator" if is("name") => {
                    if let Some(value) = parent.child_by_field_name("value") {
                        values.push(value);
                    } else if parent
                        .parent()
                        .and_then(|p| p.parent())
                        .is_some_and(|p| p.kind() == "for_in_statement")
                    {
                        return None;
                    }
                }
                "assignment"
                | "assignment_expression"
                | "augmented_assignment"
                | "augmented_assignment_expression"
                    if is("left") =>
                {
                    match parent.child_by_field_name("right") {
                        Some(value) => values.push(value),
                        // `name: str` alone.
                        None if self.python => {}
                        None => return None,
                    }
                }
                // `for column in COLUMNS`, `for (const column of COLUMNS)`.
                "for_statement" | "for_in_clause" | "for_in_statement" if is("left") => {
                    values.push(parent.child_by_field_name("right")?);
                }
                "update_expression" => {}
                // A second name for the list: what is done to it there is not followed.
                "variable_declarator" | "assignment" | "assignment_expression"
                    if with_entries && self.is_container(name) =>
                {
                    let whole = parent
                        .child_by_field_name("value")
                        .or_else(|| parent.child_by_field_name("right"));
                    let takes_apart = parent
                        .child_by_field_name("name")
                        .is_some_and(|n| n.kind() == "object_pattern");
                    if whole.map(|n| n.id()) == Some(node.id()) && !takes_apart {
                        return None;
                    }
                }
                // `name.append(x)`, `name.push(x)`, `name.key = x`: the entry counts too.
                "attribute" | "member_expression" if with_entries && is("object") => {
                    if let Some(entries) = self.entries_added(parent) {
                        values.extend(entries?);
                    }
                    if let Some(entry) = self.assigned_to(parent) {
                        values.push(entry);
                    }
                    if self.changes_inside(parent) {
                        return None;
                    }
                }
                // Handed to a function that may write into it.
                "arguments" | "argument_list"
                    if with_entries && !self.only_reads(parent) && self.is_container(name) =>
                {
                    return None;
                }
                // `name[x] = y`.
                "subscript" | "subscript_expression"
                    if (is("value") || is("object"))
                        && parent.parent().is_some_and(|p| {
                            p.child_by_field_name("left").map(|n| n.id()) == Some(parent.id())
                                && p.kind().contains("assignment")
                        }) =>
                {
                    // The key counts too: a walk over the name yields it.
                    let key = parent
                        .child_by_field_name("subscript")
                        .or_else(|| parent.child_by_field_name("index"))?;
                    values.push(key);
                    values.push(parent.parent()?.child_by_field_name("right")?);
                }
                "subscript" | "subscript_expression"
                    if with_entries
                        && (is("value") || is("object"))
                        && self.changes_inside(parent) =>
                {
                    return None;
                }
                // Bound in a way that hides the value.
                "parameters"
                | "formal_parameters"
                | "required_parameter"
                | "optional_parameter"
                | "typed_parameter"
                | "lambda_parameters"
                | "import_specifier"
                | "import_clause"
                | "namespace_import"
                | "catch_clause"
                | "global_statement"
                | "nonlocal_statement"
                | "pattern_list"
                | "tuple_pattern"
                | "list_pattern"
                | "array_pattern"
                | "object_pattern"
                | "object_assignment_pattern"
                | "assignment_pattern"
                | "rest_pattern"
                | "list_splat_pattern"
                | "dictionary_splat_pattern"
                | "as_pattern_target"
                | "named_expression"
                | "pair_pattern" => return None,
                "default_parameter" | "typed_default_parameter" if is("name") => return None,
                "arrow_function" if is("parameter") => return None,
                "dotted_name"
                    if self.is_import(parent)
                        || ancestors(parent).any(|n| n.kind() == "case_pattern") =>
                {
                    return None
                }
                "aliased_import" => return None,
                _ => {}
            }
        }
        // `from x import name` stands in a dotted_name with no identifier hit of its own.
        Some(values)
    }

    /// The value that an assignment gives to `target`.
    fn assigned_to(&self, target: Node<'a>) -> Option<Node<'a>> {
        let up = target
            .parent()
            .filter(|p| p.kind().contains("assignment"))?;
        (up.child_by_field_name("left").map(|n| n.id()) == Some(target.id()))
            .then(|| up.child_by_field_name("right"))
            .flatten()
    }

    /// `name.a.push(x)`, `name['a'].b = x`: something below `member` is changed.
    fn changes_inside(&self, member: Node<'a>) -> bool {
        let mut at = member;
        while let Some(up) = at.parent().filter(|p| {
            matches!(
                p.kind(),
                "attribute" | "member_expression" | "subscript" | "subscript_expression"
            ) && p.named_child(0).map(|n| n.id()) == Some(at.id())
        }) {
            at = up;
        }
        at.id() != member.id()
            && (self.assigned_to(at).is_some() || self.entries_added(at).is_some())
    }

    /// Whether `name` is given a list or an object anywhere, or its second name (`all = COLS`):
    /// a text or a number can't be changed by the one who gets it.
    fn is_container(&self, name: &str) -> bool {
        collect(self.root, &|n| {
            matches!(n.kind(), "variable_declarator" | "assignment")
        })
        .into_iter()
        .filter(|n| self.field(*n, "name") == name || self.field(*n, "left") == name)
        .filter_map(|n| {
            n.child_by_field_name("value")
                .or_else(|| n.child_by_field_name("right"))
        })
        .any(|v| {
            !matches!(
                v.kind(),
                "string" | "template_string" | "number" | "integer" | "float"
            ) && !self.is_number_call(v)
        })
    }

    /// `int(x)`, `Number(x)` and the like, where the file uses that name for nothing else than to
    /// call it or hand it on (`map(int, xs)`).
    fn is_number_call(&self, value: Node<'a>) -> bool {
        const NUMBERS: &[&str] = &["int", "float", "len", "Number", "parseInt", "parseFloat"];
        let function = self.field(value, "function");
        matches!(value.kind(), "call" | "call_expression")
            && NUMBERS.contains(&function)
            && collect(self.root, &|n| {
                n.kind() == "identifier" && self.file.text(n) == function
            })
            .into_iter()
            .all(|n| {
                n.parent().is_some_and(|p| {
                    matches!(p.kind(), "arguments" | "argument_list")
                        || p.child_by_field_name("function").map(|f| f.id()) == Some(n.id())
                })
            })
    }

    /// Calls that leave their arguments as they are.
    fn only_reads(&self, arguments: Node<'a>) -> bool {
        const READERS: &[&str] = &[
            "Object.keys",
            "Object.values",
            "Object.entries",
            "Array.from",
            "Object.freeze",
            "String",
            "len",
            "str",
            "sorted",
            "list",
            "tuple",
            "set",
            "enumerate",
            "range",
            "reversed",
            "zip",
            "print",
            "console.log",
        ];
        arguments.parent().is_some_and(|call| {
            let function = self.field(call, "function");
            READERS.contains(&function)
                || matches!(
                    last_part(function),
                    // A database call binds what it is handed; `join` and `includes` read.
                    "join"
                        | "includes"
                        | "query"
                        | "execute"
                        | "executemany"
                        | "append"
                        | "push"
                        | "extend"
                )
        })
    }

    fn is_import(&self, node: Node<'a>) -> bool {
        ancestors(node).any(|n| n.kind().starts_with("import"))
    }

    /// The entries that `name.push(a, b)` adds; the inner `None` is a change that can't be read.
    #[allow(clippy::option_option)]
    fn entries_added(&self, member: Node<'a>) -> Option<Option<Vec<Node<'a>>>> {
        let call = member.parent()?;
        if call.child_by_field_name("function").map(|n| n.id()) != Some(member.id()) {
            return None;
        }
        let method = member
            .child_by_field_name("property")
            .or_else(|| member.child_by_field_name("attribute"))
            .map_or("", |n| self.file.text(n));
        match method {
            "append" | "push" | "unshift" | "extend" | "add" => Some(Some(self.call_values(call))),
            "insert" => Some(Some(self.call_values(call).into_iter().skip(1).collect())),
            "update" | "splice" | "setdefault" | "concat" | "fill" | "copyWithin" => Some(None),
            _ => None,
        }
    }
}
