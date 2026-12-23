//! Every value that a file gives to a name, or that a part of them is not visible.
//!
//! Each place in which the name stands has to be of a known kind: it gives a value, or it only
//! reads. A place of any other kind (a pattern, a second holder, a function that gets the list)
//! hides what the name holds.

use tree_sitter::Node;

use super::super::{ancestors, collect, last_part, named_children};
use super::Scope;

/// What a place does to the name that stands there.
enum Place<'a> {
    Gives(Node<'a>),
    /// A declaration without a value, `x++`.
    Declares,
    Reads,
    Hides,
}

const LISTS: &[&str] = &["object", "dictionary", "array", "list", "tuple", "set"];

/// Marks around an expression that do nothing to it.
const WRAPPERS: &[&str] = &[
    "parenthesized_expression",
    "as_expression",
    "satisfies_expression",
    "non_null_expression",
];

impl<'a> Scope<'a, '_> {
    /// Whether `name` only ever is a list written in this file, whatever stands in it.
    pub(super) fn is_list_made_here(&self, name: &str) -> bool {
        self.bound_values(name, false)
            .is_some_and(|v| !v.is_empty() && v.iter().all(|n| n.kind() == "array"))
    }

    /// Whether the file gives `name` a meaning of its own (a value, a parameter, an import, a
    /// function), so that it is not the language's.
    pub(in crate::text_fit) fn is_declared_here(&self, name: &str) -> bool {
        self.places_of(name)
            .into_iter()
            .any(|n| !matches!(self.place(n), Place::Reads))
    }

    /// Every value the file gives to `name`, or `None` when a part of them is not visible: the
    /// name is a parameter, an import, a caught error, or its content may be changed in place.
    pub(in crate::text_fit) fn values_of(&self, name: &str) -> Option<Vec<Node<'a>>> {
        self.bound_values(name, true)
    }

    pub(super) fn bound_values(&self, name: &str, with_entries: bool) -> Option<Vec<Node<'a>>> {
        if self.sets_names_unseen() {
            return None;
        }
        let places = self.places_of(name);
        let mut values = Vec::new();
        for node in &places {
            match self.place(*node) {
                Place::Gives(value) => values.push(value),
                Place::Declares | Place::Reads => {}
                Place::Hides => return None,
            }
        }
        if with_entries && values.iter().any(|v| self.can_be_changed(*v)) {
            // An entry that is a list itself can be changed under another name.
            let nested = values.iter().any(|v| {
                LISTS.contains(&v.kind())
                    && collect(*v, &|n| LISTS.contains(&n.kind()) && n.id() != v.id())
                        .iter()
                        .any(|n| !self.is_inside_call(*n, *v))
            });
            if nested {
                return None;
            }
            for node in places {
                if matches!(self.place(node), Place::Reads) {
                    values.extend(self.entries_given(node)?);
                }
            }
        }
        Some(values)
    }

    /// Whether `name` stands for the module `module` (or, with `part`, for that part of it) at
    /// every place of the file, and nothing is written into it. A name that the file does not
    /// declare at all passes for the module itself.
    pub(in crate::text_fit) fn is_from_module(&self, name: &str, module: &str, part: bool) -> bool {
        if self.sets_names_unseen() {
            return false;
        }
        let mut imported = !part;
        for node in self.places_of(name) {
            if !matches!(self.place(node), Place::Reads) {
                let Some(import) =
                    ancestors(node).find(|n| n.kind().starts_with("import") && self.python)
                else {
                    return false;
                };
                let source = self.field(import, "module_name");
                let plain = named_children(import)
                    .iter()
                    .all(|n| n.kind() == "dotted_name");
                let fits = if part {
                    source == module
                } else {
                    source.is_empty()
                };
                if !fits || !plain {
                    return false;
                }
                imported = true;
            } else if self.is_written_into(node) {
                return false;
            }
        }
        imported
    }

    /// `globals()['COLS'] = x`, `setattr(yaml, 'SafeLoader', x)`, `with (req.body) {`: any name of
    /// the file can stand for something else.
    fn sets_names_unseen(&self) -> bool {
        let ways: &[&str] = if self.python {
            &["globals(", "setattr(", "vars(", "__dict__"]
        } else {
            &["with (", "with("]
        };
        ways.iter().any(|w| {
            self.file.source.match_indices(w).any(|(at, _)| {
                let before = self.file.source[..at].chars().next_back();
                !before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '#'))
                    || *w == "__dict__"
            })
        })
    }

    /// Whether the file gives `name` nothing itself: it imports it or only uses it.
    pub(in crate::text_fit) fn is_only_imported(&self, name: &str) -> bool {
        self.places_of(name).into_iter().all(|n| {
            matches!(self.place(n), Place::Reads) && !self.is_written_into(n)
                || ancestors(n).any(|a| a.kind().starts_with("import"))
        })
    }

    /// Whether the file sets a part of what `name` holds (`req.order = x`).
    pub(in crate::text_fit) fn is_written_anywhere(&self, name: &str) -> bool {
        self.places_of(name)
            .into_iter()
            .any(|n| self.is_written_into(n))
    }

    fn places_of(&self, name: &str) -> Vec<Node<'a>> {
        collect(self.root, &|n| {
            matches!(
                n.kind(),
                "identifier"
                    | "shorthand_property_identifier"
                    | "shorthand_property_identifier_pattern"
            ) && self.file.text(n) == name
                && !self.is_name_of_a_part(n)
        })
    }

    /// `x` in `a.x`, in `f(x=1)` and in `from x import y` (Python): another thing with the same
    /// name.
    fn is_name_of_a_part(&self, node: Node<'a>) -> bool {
        node.parent().is_some_and(|p| {
            let field = match p.kind() {
                "attribute" => "attribute",
                "keyword_argument" => "name",
                "dotted_name" => {
                    return p.parent().is_some_and(|import| {
                        import.child_by_field_name("module_name").map(|n| n.id()) == Some(p.id())
                    })
                }
                _ => return false,
            };
            p.child_by_field_name(field).map(|n| n.id()) == Some(node.id())
        })
    }

    fn place(&self, node: Node<'a>) -> Place<'a> {
        let Some(parent) = node.parent() else {
            return Place::Hides;
        };
        let is = |field: &str| parent.child_by_field_name(field).map(|n| n.id()) == Some(node.id());
        match parent.kind() {
            "variable_declarator" if is("name") => match parent.child_by_field_name("value") {
                Some(value) => Place::Gives(value),
                None if ancestors(parent)
                    .nth(1)
                    .is_some_and(|p| p.kind() == "for_in_statement") =>
                {
                    Place::Hides
                }
                None => Place::Declares,
            },
            "assignment"
            | "assignment_expression"
            | "augmented_assignment"
            | "augmented_assignment_expression"
                if is("left") =>
            {
                match parent.child_by_field_name("right") {
                    Some(value) => Place::Gives(value),
                    // `name: str` alone.
                    None if self.python => Place::Declares,
                    None => Place::Hides,
                }
            }
            // `for column in COLUMNS`, `for (const column of COLUMNS)`.
            "for_statement" | "for_in_clause" | "for_in_statement" if is("left") => parent
                .child_by_field_name("right")
                .map_or(Place::Hides, Place::Gives),
            "update_expression" => Place::Declares,
            // `const { id, name: n } = req.body`: a part of what stands on the right.
            "object_pattern" | "pair_pattern" => {
                let pattern = if parent.kind() == "pair_pattern" {
                    parent.parent()
                } else {
                    Some(parent)
                };
                pattern
                    .and_then(|p| p.parent().map(|d| (p, d)))
                    .filter(|(p, d)| {
                        d.kind() == "variable_declarator"
                            && d.child_by_field_name("name").map(|n| n.id()) == Some(p.id())
                    })
                    .and_then(|(_, d)| d.child_by_field_name("value"))
                    .map_or(Place::Hides, Place::Gives)
            }
            _ if self.is_read(node) => Place::Reads,
            _ => Place::Hides,
        }
    }

    /// Whether `node` (a name, or a part of it such as `COLS.a`) stands where its value is used
    /// and nothing is written to it.
    fn is_read(&self, node: Node<'a>) -> bool {
        const READERS: &[&str] = &[
            "template_substitution",
            "interpolation",
            "binary_expression",
            "binary_operator",
            "boolean_operator",
            "not_operator",
            "unary_operator",
            "comparison_operator",
            "ternary_expression",
            "conditional_expression",
            "arguments",
            "argument_list",
            "generator_expression",
            "list_comprehension",
            "set_comprehension",
            "dictionary_comprehension",
            "if_clause",
            "return_statement",
            "await_expression",
            "await",
            "spread_element",
            "list_splat",
            "dictionary_splat",
            "array",
            "list",
            "tuple",
            "set",
            "object",
            "pair",
            "expression_statement",
            "if_statement",
            "elif_clause",
            "while_statement",
            "throw_statement",
            "raise_statement",
            "call",
            "call_expression",
            "new_expression",
            "keyword_argument",
            "type_query",
            "export_specifier",
            "jsx_expression",
            // A walk over it, a use as holder or as key.
            "member_expression",
            "attribute",
            "subscript",
            "subscript_expression",
        ];
        let mut at = node;
        while let Some(up) = at.parent().filter(|p| WRAPPERS.contains(&p.kind())) {
            at = up;
        }
        let Some(parent) = at.parent() else {
            return false;
        };
        match parent.kind() {
            "variable_declarator"
            | "public_field_definition"
            | "default_parameter"
            | "typed_default_parameter" => {
                parent.child_by_field_name("value").map(|n| n.id()) == Some(at.id())
            }
            "assignment"
            | "assignment_expression"
            | "augmented_assignment"
            | "augmented_assignment_expression"
            | "for_statement"
            | "for_in_clause"
            | "for_in_statement" => {
                parent.child_by_field_name("right").map(|n| n.id()) == Some(at.id())
            }
            "unary_expression" => self.field(parent, "operator") != "delete",
            "arrow_function" => parent.child_by_field_name("body").map(|n| n.id()) == Some(at.id()),
            kind => READERS.contains(&kind),
        }
    }

    /// Whether what `node` holds is set or changed through it: `node.a = x`, `node.b.push(x)`.
    fn is_written_into(&self, node: Node<'a>) -> bool {
        let top = self.whole_access(node);
        top.id() != node.id() && !self.is_read(top)
    }

    /// `name.a[0].b` around `name`, without the call at its end.
    fn whole_access(&self, node: Node<'a>) -> Node<'a> {
        let mut at = node;
        while let Some(up) = at.parent().filter(|p| {
            matches!(
                p.kind(),
                "attribute" | "member_expression" | "subscript" | "subscript_expression"
            ) && p.named_child(0).map(|n| n.id()) == Some(at.id())
        }) {
            at = up;
        }
        at
    }

    /// The entries that a place gives to the list or object that stands there: none when it only
    /// reads. `None` when the list may be changed out of sight.
    fn entries_given(&self, node: Node<'a>) -> Option<Vec<Node<'a>>> {
        let top = self.whole_access(node);
        if top.id() == node.id() {
            return self.hands_nothing_on(node).then(Vec::new);
        }
        let parent = top.parent()?;
        let direct = node.parent().map(|p| p.id()) == Some(top.id());
        if parent.child_by_field_name("function").map(|n| n.id()) == Some(top.id()) {
            let method = last_part(self.file.text(top));
            return match method {
                "append" | "push" | "unshift" | "extend" | "add" if direct => {
                    Some(self.call_values(parent))
                }
                "insert" if direct => Some(self.call_values(parent).into_iter().skip(1).collect()),
                _ => self.only_looks(method, parent).then(Vec::new),
            };
        }
        // `name[x] = y`, `name.x = y`.
        let is_target = parent.kind().contains("assignment")
            && parent.child_by_field_name("left").map(|n| n.id()) == Some(top.id());
        if is_target && direct {
            // The key counts too: a walk over the name yields it.
            let key = top
                .child_by_field_name("subscript")
                .or_else(|| top.child_by_field_name("index"));
            let value = parent.child_by_field_name("right")?;
            return Some(key.into_iter().chain([value]).collect());
        }
        self.is_read(top).then(Vec::new)
    }

    /// Methods that leave the list as it is. A function written into the call gets at most the
    /// entry and its position, not the list.
    fn only_looks(&self, method: &str, call: Node<'a>) -> bool {
        const LOOKS: &[&str] = &[
            "join",
            "includes",
            "has",
            "get",
            "keys",
            "values",
            "items",
            "entries",
            "index",
            "indexOf",
            "count",
            "map",
            "filter",
            "some",
            "every",
            "find",
            "forEach",
            "slice",
            "copy",
            // Methods of a text.
            "upper",
            "lower",
            "strip",
            "split",
            "trim",
            "toUpperCase",
            "toLowerCase",
            "toString",
            "startswith",
            "endswith",
            "startsWith",
            "endsWith",
        ];
        LOOKS.contains(&method)
            && self.call_values(call).iter().all(|a| {
                !matches!(
                    a.kind(),
                    "arrow_function" | "function_expression" | "lambda"
                ) || a
                    .child_by_field_name("parameters")
                    .is_none_or(|p| named_children(p).len() <= 2)
            })
    }

    /// The bare name of a list: read here, and given to nobody who could write into it.
    fn hands_nothing_on(&self, node: Node<'a>) -> bool {
        let mut at = node;
        while let Some(up) = at.parent().filter(|p| WRAPPERS.contains(&p.kind())) {
            at = up;
        }
        let Some(parent) = at.parent() else {
            return false;
        };
        match parent.kind() {
            "arguments" | "argument_list" => self.only_reads(parent),
            // `const { a } = COLS`.
            "variable_declarator" => parent
                .child_by_field_name("name")
                .is_some_and(|n| n.kind() == "object_pattern"),
            "for_statement"
            | "for_in_clause"
            | "for_in_statement"
            | "comparison_operator"
            | "binary_expression"
            | "binary_operator"
            | "boolean_operator"
            | "not_operator"
            | "unary_expression"
            | "spread_element"
            | "list_splat"
            | "dictionary_splat"
            | "template_substitution"
            | "interpolation"
            | "if_statement"
            | "type_query"
            | "export_specifier" => !matches!(self.field(parent, "operator"), "||" | "&&" | "??"),
            // `x[NAME]`: a key.
            "subscript" | "subscript_expression" => true,
            _ => false,
        }
    }

    /// Whether a value could be changed by the one who gets it: a text or a number can't.
    fn can_be_changed(&self, value: Node<'a>) -> bool {
        !matches!(
            value.kind(),
            "string" | "template_string" | "concatenated_string" | "number" | "integer" | "float"
        ) && !self.is_number_call(value)
    }

    fn is_inside_call(&self, node: Node<'a>, below: Node<'a>) -> bool {
        ancestors(node)
            .take_while(|n| n.id() != below.id())
            .any(|n| matches!(n.kind(), "call" | "call_expression"))
    }

    /// `int(x)`, `Number(x)` and the like, where the file uses that name for nothing else than to
    /// call it or hand it on (`map(int, xs)`).
    fn is_number_call(&self, value: Node<'a>) -> bool {
        const NUMBERS: &[&str] = &["int", "float", "len", "Number", "parseInt", "parseFloat"];
        let function = self.field(value, "function");
        matches!(value.kind(), "call" | "call_expression")
            && NUMBERS.contains(&function)
            && !self.is_declared_here(function)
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
                    // A database call binds what it is handed; the others copy or compare.
                    "join" | "includes" | "query" | "execute" | "executemany" | "extend"
                )
        })
    }
}
