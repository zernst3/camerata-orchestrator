//! "SQL text built from values" rows against the text of SEC-NO-RAW-SQL-CONCAT-1.
//!
//! The checks find a statement with a value joined into it; they do not know the value. Here each
//! joined piece is followed to where it is made, inside the file. A row is dropped only when
//! EVERY piece is shown to be safe: a constant, a number, a generated placeholder list, a name
//! the code itself owns. A piece that reads the request keeps the fault, and one whose origin
//! the file does not show goes to a reader.

use tree_sitter::Node;

use super::{
    ancestors, collect, first_line, last_line, last_part, named_children, words, FileText, Fit,
};
use crate::extract::SourceLang;

const ORIGIN_OPEN: &str = "the file does not show where the joined value comes from";
const TAG_OPEN: &str = "what the template tag does with its values is not shown";
const LIST_CHECKED: &str = "the value is compared with a list before it is joined";

pub(super) fn fit(file: &FileText, lang: SourceLang, root: Node, line: usize) -> Fit {
    let scope = Scope::new(file, lang, root);
    let built: Vec<Node> = collect(root, &|n| {
        first_line(n) <= line && line <= last_line(n) && scope.builds_text(n)
    })
    .into_iter()
    .filter(|n| is_statement(file.text(*n)))
    .collect();
    // Only the outermost expression of each statement: `"a" + b + "c"` nests.
    let outermost: Vec<Node> = built
        .iter()
        .filter(|n| {
            !built.iter().any(|other| {
                other.id() != n.id()
                    && other.start_byte() <= n.start_byte()
                    && n.end_byte() <= other.end_byte()
            })
        })
        .copied()
        .collect();
    if let Some(fit) = Fit::heaviest(outermost.iter().map(|n| scope.statement(*n))) {
        return fit;
    }
    // A plain text with `{}` in it (a JSON default) and nothing that fills it.
    let plain = collect(root, &|n| {
        matches!(n.kind(), "string" | "template_string")
            && first_line(n) <= line
            && line <= last_line(n)
            && is_statement(file.text(n))
    });
    if !plain.is_empty() && plain.iter().all(|n| scope.is_never_filled(*n)) {
        return Fit::Correct("nothing is put into the text");
    }
    Fit::Fault
}

/// A verb of SQL with one of its clause words after it.
fn is_statement(text: &str) -> bool {
    const VERBS: &[&str] = &[
        "select", "insert", "update", "delete", "with", "create", "drop", "alter", "truncate",
        "merge", "replace",
    ];
    const CLAUSES: &[&str] = &[
        "from", "into", "set", "values", "join", "where", "table", "index",
    ];
    let words = words(text);
    words
        .iter()
        .position(|w| VERBS.contains(&w.as_str()))
        .is_some_and(|verb| {
            words[verb + 1..]
                .iter()
                .any(|w| CLAUSES.contains(&w.as_str()))
        })
}

/// One file's tree, asked where a value comes from.
pub(super) struct Scope<'a, 's> {
    pub(super) file: &'a FileText<'s>,
    pub(super) root: Node<'a>,
    pub(super) python: bool,
}

/// How far a name is followed through other names.
pub(super) const DEPTH: usize = 6;

impl<'a, 's> Scope<'a, 's> {
    pub(super) fn new(file: &'a FileText<'s>, lang: SourceLang, root: Node<'a>) -> Self {
        Scope {
            file,
            root,
            python: lang == SourceLang::Python,
        }
    }

    pub(super) fn field(&self, node: Node<'a>, field: &str) -> &str {
        node.child_by_field_name(field)
            .map_or("", |n| self.file.text(n))
    }

    /// Whether `node` is an expression that puts values into a text.
    fn builds_text(&self, node: Node<'a>) -> bool {
        match node.kind() {
            "template_string" => has_child(node, "template_substitution"),
            "string" => has_child(node, "interpolation"),
            "concatenated_string" => named_children(node)
                .into_iter()
                .any(|n| has_child(n, "interpolation")),
            "binary_expression" => self.field(node, "operator") == "+",
            "binary_operator" => matches!(self.field(node, "operator"), "+" | "%"),
            "call" => self.format_receiver(node).is_some(),
            _ => false,
        }
    }

    /// The text of `"...".format(...)`.
    fn format_receiver(&self, call: Node<'a>) -> Option<Node<'a>> {
        let function = call.child_by_field_name("function")?;
        (function.kind() == "attribute" && self.field(function, "attribute") == "format")
            .then(|| function.child_by_field_name("object"))
            .flatten()
    }

    /// A plain text that no `.format`, `%` or `+` ever fills.
    fn is_never_filled(&self, text: Node<'a>) -> bool {
        if has_child(text, "interpolation") || has_child(text, "template_substitution") {
            return false;
        }
        if !self.python {
            return true;
        }
        // Handed straight to a call that is not `.format` (`execute("... '{}'")`), or fixed text
        // for Psycopg's composer.
        text.parent()
            .is_some_and(|args| args.kind() == "argument_list")
            && !self.file.source.contains(".format_map(")
    }

    fn statement(&self, built: Node<'a>) -> Fit {
        let pieces = self.pieces(built);
        if let Some(tag) = self.template_tag(built) {
            return self.tagged(built, tag, &pieces);
        }
        self.heaviest_piece(built, &pieces)
    }

    fn heaviest_piece(&self, built: Node<'a>, pieces: &[Node<'a>]) -> Fit {
        let open: Vec<Node> = pieces
            .iter()
            .copied()
            .filter(|p| !self.is_safe(*p, DEPTH))
            .collect();
        if open.is_empty() {
            return Fit::Correct("every joined part is fixed, a number, a placeholder list or a name from a fixed list");
        }
        let around = self.function_of(built);
        if open.iter().all(|p| self.is_list_checked(*p, built, around)) {
            return Fit::Unclear(LIST_CHECKED);
        }
        if open.iter().any(|p| self.reads_outside(*p, around)) {
            return Fit::Fault;
        }
        Fit::Unclear(ORIGIN_OPEN)
    }

    /// The values joined into the text, the fixed texts left out.
    pub(super) fn pieces(&self, node: Node<'a>) -> Vec<Node<'a>> {
        match node.kind() {
            "template_string" | "string" => named_children(node)
                .into_iter()
                .filter(|n| matches!(n.kind(), "template_substitution" | "interpolation"))
                .filter(|n| !self.is_number_format(*n))
                .flat_map(|n| {
                    named_children(n)
                        .into_iter()
                        .filter(|c| !matches!(c.kind(), "format_specifier" | "type_conversion"))
                        .collect::<Vec<_>>()
                })
                .collect(),
            "concatenated_string" => named_children(node)
                .into_iter()
                .flat_map(|n| self.pieces(n))
                .collect(),
            "parenthesized_expression" => named_children(node)
                .into_iter()
                .flat_map(|n| self.pieces(n))
                .collect(),
            "binary_expression" | "binary_operator" => {
                let sides = [
                    node.child_by_field_name("left"),
                    node.child_by_field_name("right"),
                ];
                if self.field(node, "operator") == "%" {
                    if let [Some(text), Some(values)] = sides {
                        if self.only_number_verbs(text) {
                            return self.pieces(text);
                        }
                        let mut all = self.pieces(text);
                        all.extend(if values.kind() == "tuple" {
                            named_children(values)
                        } else {
                            vec![values]
                        });
                        return all;
                    }
                }
                sides
                    .into_iter()
                    .flatten()
                    .flat_map(|n| self.pieces(n))
                    .collect()
            }
            "call" => match self.format_receiver(node) {
                Some(text) if matches!(text.kind(), "string" | "concatenated_string") => {
                    let mut all = self.pieces(text);
                    all.extend(self.call_values(node));
                    all
                }
                // Psycopg's `sql.SQL("...").format(sql.Identifier(x))`: whatever is handed to the
                // composer is quoted or bound. Its fixed text must be fixed.
                Some(text)
                    if text.kind() == "call"
                        && last_part(self.field(text, "function")) == "SQL" =>
                {
                    self.call_values(text)
                }
                _ => vec![node],
            },
            _ => vec![node],
        }
    }

    pub(super) fn call_values(&self, call: Node<'a>) -> Vec<Node<'a>> {
        call.child_by_field_name("arguments")
            .map(named_children)
            .unwrap_or_default()
            .into_iter()
            .map(|arg| {
                if arg.kind() == "keyword_argument" {
                    arg.child_by_field_name("value").unwrap_or(arg)
                } else {
                    arg
                }
            })
            .collect()
    }

    /// `{n:d}`: Python raises for anything that is not a whole number.
    fn is_number_format(&self, piece: Node<'a>) -> bool {
        self.python
            && named_children(piece).into_iter().any(|n| {
                n.kind() == "format_specifier"
                    && self
                        .file
                        .text(n)
                        .trim_start_matches(':')
                        .trim_start_matches(|c: char| c.is_ascii_digit() || c == ',')
                        == "d"
            })
    }

    /// A `%` text whose every verb is `%d`.
    fn only_number_verbs(&self, text: Node<'a>) -> bool {
        let mut found = false;
        let mut parts = self.file.text(text).split('%').skip(1);
        while let Some(part) = parts.next() {
            if part.is_empty() {
                // `%%` is a percent sign; the text after it is no verb.
                parts.next();
                continue;
            }
            let named = part.strip_prefix('(').and_then(|p| p.split_once(')'));
            let verb = named
                .map_or(part, |(_, rest)| rest)
                .trim_start_matches(|c: char| c.is_ascii_digit() || "-+ #.".contains(c));
            if !verb.starts_with('d') {
                return false;
            }
            found = true;
        }
        found
    }

    /// The tag of a tagged template.
    fn template_tag(&self, built: Node<'a>) -> Option<Node<'a>> {
        if built.kind() != "template_string" {
            return None;
        }
        let call = built.parent()?;
        // The grammar reads `sql<User>\`...\`` as two comparisons.
        if call.kind() == "binary_expression" && self.field(call, "operator") == ">" {
            let left = call.child_by_field_name("left")?;
            return (left.kind() == "binary_expression" && self.field(left, "operator") == "<")
                .then(|| left.child_by_field_name("left"))
                .flatten();
        }
        (call.kind() == "call_expression"
            && call.child_by_field_name("arguments").map(|n| n.id()) == Some(built.id()))
        .then(|| call.child_by_field_name("function"))
        .flatten()
    }

    fn tagged(&self, built: Node<'a>, tag: Node<'a>, pieces: &[Node<'a>]) -> Fit {
        // `sql<User>\`...\`` and `db.sql\`...\`` name the tag last.
        let text = self.file.text(tag);
        let name = last_part(text.split('<').next().unwrap_or(text));
        if text == "String.raw" {
            return self.heaviest_piece(built, pieces);
        }
        let own_tag = !collect(self.root, &|n| {
            matches!(n.kind(), "function_declaration" | "variable_declarator")
                && self.field(n, "name") == name
                && self.makes_tag(n)
        })
        .is_empty();
        if own_tag || !matches!(name, "sql" | "SQL" | "$queryRaw" | "$executeRaw") {
            return Fit::Unclear(TAG_OPEN);
        }
        // The tag binds a value. A raw piece inside it is text again.
        let raw: Vec<Node> = pieces
            .iter()
            .flat_map(|p| {
                collect(*p, &|n| {
                    n.kind() == "call_expression"
                        && matches!(
                            last_part(self.field(n, "function")),
                            "raw" | "unsafe" | "$queryRawUnsafe"
                        )
                })
            })
            .flat_map(|call| {
                self.call_values(call)
                    .into_iter()
                    .take(1)
                    .collect::<Vec<_>>()
            })
            .collect();
        self.heaviest_piece(built, &raw)
    }

    /// Whether a declaration writes the tag itself (`function sql(strings, ...values)`), rather
    /// than taking it from a library's client (`const sql = postgres(url)`).
    fn makes_tag(&self, declaration: Node<'a>) -> bool {
        declaration.kind() == "function_declaration"
            || declaration
                .child_by_field_name("value")
                .is_some_and(|v| matches!(v.kind(), "arrow_function" | "function_expression"))
    }

    // ── where a piece comes from ─────────────────────────────────────────────

    /// Whether `node` can only hold text the code owns or a number, followed at most `depth`
    /// names deep.
    pub(super) fn is_safe(&self, node: Node<'a>, depth: usize) -> bool {
        if depth == 0 {
            return false;
        }
        let all_safe = |nodes: Vec<Node<'a>>| nodes.into_iter().all(|n| self.is_safe(n, depth));
        match node.kind() {
            "number" | "integer" | "float" | "true" | "false" | "null" | "none" | "comment"
            | "string_fragment" | "string_content" => true,
            "string" | "template_string" | "concatenated_string" => self
                .pieces(node)
                .into_iter()
                .all(|n| self.is_safe(n, depth)),
            "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression" => named_children(node)
                .first()
                .is_some_and(|n| self.is_safe(*n, depth)),
            "array" | "list" | "tuple" | "set" | "expression_list" => {
                all_safe(named_children(node))
            }
            "object" | "dictionary" => named_children(node).into_iter().all(|pair| {
                pair.kind() == "comment"
                    || (pair.kind() == "pair"
                        // A walk over the object or dictionary yields its keys.
                        && pair.child_by_field_name("key").is_some_and(|k| {
                            k.kind() == "property_identifier" || self.is_safe(k, depth)
                        })
                        && pair
                            .child_by_field_name("value")
                            .is_some_and(|v| self.is_safe(v, depth)))
            }),
            "ternary_expression" => ["consequence", "alternative"].iter().all(|f| {
                node.child_by_field_name(f)
                    .is_some_and(|n| self.is_safe(n, depth))
            }),
            // `a if test else b`: the test is the second child.
            "conditional_expression" => {
                let parts = named_children(node);
                parts.len() == 3 && self.is_safe(parts[0], depth) && self.is_safe(parts[2], depth)
            }
            "unary_expression" => {
                matches!(
                    self.field(node, "operator"),
                    "+" | "-" | "~" | "!" | "typeof"
                )
            }
            "binary_expression" | "binary_operator" => self.is_safe_math(node, depth),
            "boolean_operator" => all_safe(named_children(node)),
            "list_comprehension" | "generator_expression" => node
                .child_by_field_name("body")
                .is_some_and(|body| self.is_safe(body, depth)),
            "subscript" | "subscript_expression" => self.is_choice_of_fixed(node, depth),
            "member_expression" | "attribute" => self.is_owned_name(node, depth),
            "call" | "call_expression" => self.is_safe_call(node, depth),
            "identifier" => self.is_safe_name(node, depth),
            _ => false,
        }
    }

    fn is_safe_math(&self, node: Node<'a>, depth: usize) -> bool {
        let left = node.child_by_field_name("left");
        let right = node.child_by_field_name("right");
        let (Some(left), Some(right)) = (left, right) else {
            return false;
        };
        match self.field(node, "operator") {
            // JavaScript turns both sides into numbers.
            "-" | "*" | "/" | "%" if !self.python => true,
            // `["%s"] * n` and `"?," * n`: the other side can only be a count.
            "*" => {
                let text = |n: Node<'a>| {
                    matches!(
                        n.kind(),
                        "string" | "list" | "tuple" | "parenthesized_expression"
                    ) && self.is_safe(n, depth)
                };
                text(left)
                    || text(right)
                    || (self.is_safe(left, depth) && self.is_safe(right, depth))
            }
            _ => self.is_safe(left, depth) && self.is_safe(right, depth),
        }
    }

    /// `COLUMNS[key]` on a fixed object, list or dictionary.
    fn is_choice_of_fixed(&self, node: Node<'a>, depth: usize) -> bool {
        let holder = node
            .child_by_field_name("object")
            .or_else(|| node.child_by_field_name("value"));
        holder.is_some_and(|h| {
            h.kind() == "identifier"
                && self.is_safe_name(h, depth)
                && self.is_fixed_container(self.file.text(h))
        })
    }

    fn is_fixed_container(&self, name: &str) -> bool {
        self.values_of(name).is_some_and(|values| {
            !values.is_empty()
                && values.iter().all(|v| {
                    matches!(
                        v.kind(),
                        "object" | "dictionary" | "array" | "list" | "tuple"
                    ) || (v.kind() == "as_expression"
                        && named_children(*v)
                            .first()
                            .is_some_and(|n| matches!(n.kind(), "object" | "array")))
                })
        })
    }

    /// `Model._meta.db_table`, `User.__tablename__`, and a count of a local list.
    fn is_owned_name(&self, node: Node<'a>, depth: usize) -> bool {
        let text = self.file.text(node);
        const MODEL_NAMES: &[&str] = &[
            "._meta.db_table",
            "._meta.pk.column",
            "._meta.pk.name",
            ".__tablename__",
            ".__table__.name",
            ".__table__.fullname",
        ];
        let is_dotted = text
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.'));
        if self.python && is_dotted && MODEL_NAMES.iter().any(|end| text.ends_with(end)) {
            return true;
        }
        let holder = node.child_by_field_name("object");
        let last = node
            .child_by_field_name("property")
            .or_else(|| node.child_by_field_name("attribute"))
            .map_or("", |n| self.file.text(n));
        holder.is_some_and(|h| {
            h.kind() == "identifier"
                && if last == "length" {
                    // Only a list made here: a request body can carry its own `length`.
                    self.is_list_made_here(self.file.text(h))
                } else {
                    self.is_fixed_container(self.file.text(h)) && self.is_safe_name(h, depth)
                }
        })
    }

    fn is_safe_call(&self, call: Node<'a>, depth: usize) -> bool {
        let function = self.field(call, "function");
        let args = self.call_values(call);
        let args_safe = || args.iter().all(|a| self.is_safe(*a, depth));
        let last = last_part(function);
        if self.python {
            if matches!(function, "int" | "float" | "len" | "bool" | "round" | "ord") {
                return !self.is_declared_here(function);
            }
            if matches!(
                function,
                "uuid.UUID"
                    | "UUID"
                    | "Decimal"
                    | "decimal.Decimal"
                    | "date.fromisoformat"
                    | "datetime.fromisoformat"
                    | "datetime.date.fromisoformat"
                    | "ipaddress.ip_address"
            ) || matches!(last, "quote_name" | "quote_ident")
            {
                return true;
            }
            if matches!(
                function,
                "str" | "sorted" | "list" | "tuple" | "set" | "reversed" | "range" | "enumerate"
            ) {
                return args_safe();
            }
        } else {
            if matches!(function, "Number" | "parseInt" | "parseFloat" | "BigInt")
                || function.starts_with("Math.")
                || matches!(function, "Number.parseInt" | "Number.parseFloat")
            {
                return !self.is_declared_here(function);
            }
            if function == "String" {
                return args_safe();
            }
        }
        let holder = call
            .child_by_field_name("function")
            .and_then(|f| f.child_by_field_name("object"));
        match last {
            "join" => {
                holder.is_some_and(|h| self.is_safe_list(h, depth)) && args_safe()
                    // `", ".join(parts)`: the parts are the argument.
                    || self.python
                        && holder.is_some_and(|h| self.is_safe(h, depth))
                        && args.first().is_some_and(|a| self.is_safe(*a, depth))
            }
            "upper" | "lower" | "strip" | "toUpperCase" | "toLowerCase" | "trim" | "toString"
            | "slice" | "keys" | "values" => holder.is_some_and(|h| self.is_safe(h, depth)),
            // `$${params.push(value)}` is the new length of a list made here.
            "push" => holder.is_some_and(|h| {
                h.kind() == "identifier" && self.is_list_made_here(self.file.text(h))
            }),
            _ => false,
        }
    }

    /// A list whose every entry is safe text: a fixed one, `ids.map(() => '?')`,
    /// `Array(n).fill('?')`.
    fn is_safe_list(&self, node: Node<'a>, depth: usize) -> bool {
        if node.kind() != "call_expression" {
            return self.is_safe(node, depth);
        }
        let function = self.field(node, "function");
        let args = self.call_values(node);
        match last_part(function) {
            "map" => args
                .first()
                .is_some_and(|f| self.is_safe_callback(*f, depth)),
            "from" if function == "Array.from" => args
                .get(1)
                .is_some_and(|f| self.is_safe_callback(*f, depth)),
            "fill" => args.first().is_some_and(|v| self.is_safe(*v, depth)),
            "filter" => node
                .child_by_field_name("function")
                .and_then(|f| f.child_by_field_name("object"))
                .is_some_and(|h| self.is_safe_list(h, depth)),
            _ => false,
        }
    }

    /// `() => '?'`, `(_, i) => \`$${i + 1}\``: the entry itself is a parameter and so is not safe,
    /// its position is a number.
    fn is_safe_callback(&self, function: Node<'a>, depth: usize) -> bool {
        if function.kind() != "arrow_function" {
            return false;
        }
        let Some(body) = function.child_by_field_name("body") else {
            return false;
        };
        let position = function
            .child_by_field_name("parameters")
            .and_then(|p| named_children(p).into_iter().nth(1))
            .map(|p| p.child_by_field_name("pattern").unwrap_or(p))
            .map_or("", |p| self.file.text(p));
        let names = collect(body, &|n| n.kind() == "identifier");
        if !position.is_empty() && names.iter().all(|n| self.file.text(*n) == position) {
            return names.is_empty() || self.only_adds_to_position(body, position);
        }
        self.is_safe(body, depth)
    }

    fn only_adds_to_position(&self, body: Node<'a>, position: &str) -> bool {
        self.pieces(body).into_iter().all(|piece| {
            let text = self.file.text(piece);
            text == position
                || (piece.kind() == "binary_expression"
                    && named_children(piece)
                        .iter()
                        .all(|n| n.kind() == "number" || self.file.text(*n) == position))
                || self.is_safe(piece, 1)
        })
    }

    /// A name that the file gives only safe values.
    fn is_safe_name(&self, node: Node<'a>, depth: usize) -> bool {
        self.values_of(self.file.text(node)).is_some_and(|values| {
            !values.is_empty()
                && values
                    .iter()
                    .all(|v| v.kind() == "undefined" || self.is_safe(*v, depth - 1))
        })
    }

    /// Whether `name` only ever is a list written in this file, whatever stands in it.
    fn is_list_made_here(&self, name: &str) -> bool {
        self.bound_values(name, false)
            .is_some_and(|v| !v.is_empty() && v.iter().all(|n| n.kind() == "array"))
    }

    fn is_declared_here(&self, name: &str) -> bool {
        self.values_of(name).is_none_or(|v| !v.is_empty())
            || !collect(self.root, &|n| {
                matches!(n.kind(), "function_definition" | "function_declaration")
                    && self.field(n, "name") == name
            })
            .is_empty()
    }

    /// Every value the file gives to `name`, or `None` when a part of them is not visible: the
    /// name is a parameter, an import, a caught error, or its content is changed in place.
    pub(super) fn values_of(&self, name: &str) -> Option<Vec<Node<'a>>> {
        self.bound_values(name, true)
    }

    fn bound_values(&self, name: &str, with_entries: bool) -> Option<Vec<Node<'a>>> {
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
                // `name.append(x)`, `name.push(x)`: the entry counts too.
                "attribute" | "member_expression" if with_entries && is("object") => {
                    if let Some(entries) = self.entries_added(parent) {
                        values.extend(entries?);
                    }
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
                "dotted_name" if self.is_import(parent) => return None,
                "aliased_import" => return None,
                _ => {}
            }
        }
        // `from x import name` stands in a dotted_name with no identifier hit of its own.
        Some(values)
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
            "update" | "splice" | "setdefault" | "concat" => Some(None),
            _ => None,
        }
    }

    // ── what the code around says ────────────────────────────────────────────

    pub(super) fn function_of(&self, node: Node<'a>) -> Node<'a> {
        ancestors(node)
            .find(|n| {
                matches!(
                    n.kind(),
                    "function_definition"
                        | "function_declaration"
                        | "method_definition"
                        | "arrow_function"
                        | "function_expression"
                        | "generator_function_declaration"
                )
            })
            .unwrap_or(self.root)
    }

    /// Whether a value from a request, a command line or a message is in play where the text is
    /// built.
    pub(super) fn reads_outside(&self, piece: Node<'a>, around: Node<'a>) -> bool {
        let decorated = around
            .parent()
            .filter(|p| p.kind() == "decorated_definition")
            .unwrap_or(around);
        // At the top level only the piece itself says something: the file holds other functions.
        let text = if around.id() == self.root.id() {
            self.file.text(piece)
        } else {
            self.file.text(decorated)
        };
        mentions_outside(text)
    }

    /// `if column not in ALLOWED: raise`, `if (!ALLOWED.includes(column)) throw`.
    pub(super) fn is_list_checked(
        &self,
        piece: Node<'a>,
        built: Node<'a>,
        around: Node<'a>,
    ) -> bool {
        let name = self.file.text(piece);
        if name.contains(char::is_whitespace) {
            return false;
        }
        let before = self
            .file
            .source
            .get(around.start_byte()..built.start_byte())
            .unwrap_or("");
        before.contains(&format!("{name} not in "))
            || before.contains(&format!("{name} in "))
            || before.contains(&format!(".includes({name}"))
            || before.contains(&format!(".has({name})"))
    }
}

/// The names under which frameworks hand over a request, a command line or a message.
fn mentions_outside(text: &str) -> bool {
    const NAMES: &[&str] = &[
        "request",
        "req",
        "searchparams",
        "formdata",
        "argv",
        "cookies",
        "websocket",
        "useparams",
        "querystringparameters",
        "pathparameters",
    ];
    // FastAPI's parameter kinds, a prompt on the terminal, a route's decorator, a handler's
    // context.
    const PIECES: &[&str] = &[
        "Query(",
        "Path(",
        "Body(",
        "Form(",
        "Header(",
        " input(",
        "=input(",
        "(input(",
        ".route(",
        ".get(\"/",
        ".get('/",
        ".post(\"/",
        ".post('/",
        ".put(\"/",
        ".put('/",
        ".patch(\"/",
        ".patch('/",
        ".delete(\"/",
        ".delete('/",
        "ctx.query",
        "ctx.params",
        "ctx.body",
        "ctx.request",
        "event.body",
    ];
    words(text).iter().any(|w| NAMES.contains(&w.as_str()))
        || PIECES.iter().any(|p| text.contains(p))
}

fn has_child(node: Node, kind: &str) -> bool {
    named_children(node).iter().any(|n| n.kind() == kind)
}
