//! "SQL text built from values" rows against the text of SEC-NO-RAW-SQL-CONCAT-1.
//!
//! The checks find a statement with a value joined into it; they do not know the value. Here each
//! joined piece is followed to where it is made, inside the file. A piece whose origin the file does
//! not show goes to a reader, everything else keeps the fault. That is so for fixed parts as well:
//! what is put into the text later is not followed.

mod listed;
mod tags;
mod values;

use tree_sitter::Node;

use super::{
    ancestors, collect, first_line, last_line, last_part, named_children, words, FileText, Fit,
};
use crate::extract::SourceLang;

const ORIGIN_OPEN: &str = "the file does not show where the joined value comes from";
const FILLED_LATER: &str = "the file does not show whether a value is put into the text later";
const LIST_CHECKED: &str = "the value is compared with a list before it is joined";

pub(super) fn fit(file: &FileText, lang: SourceLang, root: Node, line: usize) -> Fit {
    let scope = Scope {
        in_sql: true,
        ..Scope::new(file, lang, root)
    };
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
    Fit::heaviest(plain.iter().map(|n| scope.unfilled(*n))).unwrap_or(Fit::Fault)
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
    /// The row is about SQL, where the second parameter of a callback numbers placeholders.
    /// Elsewhere it can be a key that a request chose.
    in_sql: bool,
}

/// How far a name is followed through other names.
pub(super) const DEPTH: usize = 6;

impl<'a, 's> Scope<'a, 's> {
    pub(super) fn new(file: &'a FileText<'s>, lang: SourceLang, root: Node<'a>) -> Self {
        Scope {
            file,
            root,
            python: lang == SourceLang::Python,
            in_sql: false,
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

    /// A plain text: correct when it goes straight to the call that runs it. What only prepares it
    /// (`SQL(...)`, `text(...)`) can get values later, a method of the text (`.replace`) or
    /// another call may put one into it.
    fn unfilled(&self, text: Node<'a>) -> Fit {
        const RUN: &[&str] = &["execute", "executemany", "query", "exec"];
        let Some(parent) = text.parent() else {
            return Fit::Fault;
        };
        match parent.kind() {
            "arguments" | "argument_list" => {
                let runs = parent
                    .parent()
                    .is_some_and(|call| RUN.contains(&last_part(self.field(call, "function"))));
                let prepares = parent.parent().is_some_and(|call| {
                    matches!(
                        last_part(self.field(call, "function")),
                        "SQL" | "text" | "prepare"
                    )
                });
                if runs {
                    Fit::Correct("nothing is put into the text")
                } else if prepares {
                    Fit::Unclear(FILLED_LATER)
                } else {
                    Fit::Fault
                }
            }
            "member_expression" | "attribute" => Fit::Fault,
            _ => Fit::Unclear(FILLED_LATER),
        }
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
        // Fixed parts say nothing about what is done with the text afterwards.
        if open.is_empty() {
            return Fit::Fault;
        }
        if open.iter().all(|p| self.is_list_checked(*p, built)) {
            return Fit::Unclear(LIST_CHECKED);
        }
        if open.iter().any(|p| self.reads_outside(*p, built)) {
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
                        && self.composer(self.field(text, "function")) == Some("SQL") =>
                {
                    let mut all = self.call_values(text);
                    for value in self.call_values(node) {
                        all.extend(self.composed(value, DEPTH));
                    }
                    all
                }
                _ => vec![node],
            },
            _ => vec![node],
        }
    }

    /// The class of Psycopg's `sql` module that `name` stands for: `Identifier` in
    /// `sql.Identifier`. In a file with `AsIs` a "literal" can be raw text.
    fn composer<'n>(&self, name: &'n str) -> Option<&'n str> {
        let from = |name: &str, modules: [&str; 2]| {
            modules
                .iter()
                .any(|module| self.is_from_module(name, module, true))
        };
        let class = match name.strip_prefix("sql.") {
            Some(class) => from("sql", ["psycopg", "psycopg2"]).then_some(class),
            None => from(name, ["psycopg.sql", "psycopg2.sql"]).then_some(name),
        };
        class
            .filter(|c| matches!(*c, "SQL" | "Identifier" | "Literal" | "Placeholder"))
            .filter(|_| !self.file.source.contains("AsIs"))
    }

    /// The parts of a value for Psycopg's composer that are neither quoted nor bound: the text
    /// inside another `sql.SQL(...)`, and a name that the file does not show.
    fn composed(&self, node: Node<'a>, depth: usize) -> Vec<Node<'a>> {
        if depth == 0 {
            return vec![node];
        }
        let each = |nodes: Vec<Node<'a>>| -> Vec<Node<'a>> {
            nodes
                .into_iter()
                .flat_map(|n| self.composed(n, depth - 1))
                .collect()
        };
        match node.kind() {
            "call" => {
                let function = node.child_by_field_name("function");
                let holder = function.and_then(|f| f.child_by_field_name("object"));
                let called = self.field(node, "function");
                match self.composer(called).unwrap_or(last_part(called)) {
                    "Identifier" | "Literal" | "Placeholder" if self.composer(called).is_some() => {
                        Vec::new()
                    }
                    "SQL" => self.call_values(node),
                    "join" | "format" => {
                        let mut all = each(holder.into_iter().collect());
                        all.extend(each(self.call_values(node)));
                        all
                    }
                    // `map(sql.Identifier, names)`
                    "map"
                        if self.call_values(node).first().is_some_and(|f| {
                            matches!(
                                self.composer(self.file.text(*f)),
                                Some("Identifier" | "Literal")
                            )
                        }) =>
                    {
                        Vec::new()
                    }
                    _ => vec![node],
                }
            }
            "list" | "tuple" => each(named_children(node)),
            "list_comprehension" | "generator_expression" => {
                each(node.child_by_field_name("body").into_iter().collect())
            }
            "identifier" => match self.values_of(self.file.text(node)) {
                Some(values) if !values.is_empty() => each(values),
                _ => vec![node],
            },
            _ => vec![node],
        }
    }

    pub(super) fn call_values(&self, call: Node<'a>) -> Vec<Node<'a>> {
        call.child_by_field_name("arguments")
            // `join(x for x in xs)`: the loop is the one argument.
            .map(|args| match args.kind() {
                "generator_expression" => vec![args],
                _ => named_children(args),
            })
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
                    matches!(n.kind(), "string" | "list" | "tuple") && self.is_safe(n, depth)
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
            return !self.is_written_anywhere(text.split('.').next().unwrap_or(text));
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
        // A function of the language, unless the file gives its name to something else.
        let own = !self.is_declared_here(function.split('.').next().unwrap_or(function));
        if self.python {
            if matches!(function, "int" | "float" | "len" | "bool" | "round" | "ord") {
                return own;
            }
            match function {
                "uuid.UUID" => return self.is_from_module("uuid", "uuid", false),
                "UUID" => return self.is_from_module("UUID", "uuid", true),
                "decimal.Decimal" => return self.is_from_module("decimal", "decimal", false),
                "Decimal" => return self.is_from_module("Decimal", "decimal", true),
                "date.fromisoformat" => return self.is_from_module("date", "datetime", true),
                "datetime.fromisoformat" => {
                    return self.is_from_module("datetime", "datetime", true)
                }
                _ => {}
            }
            if matches!(
                function,
                "str" | "sorted" | "list" | "tuple" | "set" | "reversed" | "range" | "enumerate"
            ) {
                return own && args_safe();
            }
        } else {
            if matches!(
                function,
                "Number"
                    | "parseInt"
                    | "parseFloat"
                    | "BigInt"
                    | "Number.parseInt"
                    | "Number.parseFloat"
            ) || function.starts_with("Math.")
            {
                return own;
            }
            if function == "String" {
                return own && args_safe();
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
        if self.in_sql
            && !position.is_empty()
            && !names.is_empty()
            && names.iter().all(|n| self.file.text(*n) == position)
        {
            return self.only_adds_to_position(body, position);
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

    // ── what the code around says ────────────────────────────────────────────

    /// The functions around `node`, innermost first, each with its decorators.
    fn functions_around(&self, node: Node<'a>) -> Vec<Node<'a>> {
        ancestors(node)
            .filter(|n| is_function(*n))
            .map(|f| {
                f.parent()
                    .filter(|p| p.kind() == "decorated_definition")
                    .unwrap_or(f)
            })
            .collect()
    }

    /// The text in which the values used at `node` are made: the outermost function around it (a
    /// callback uses what the functions around it hold), or `None` at the top level.
    pub(super) fn code_around(&self, node: Node<'a>) -> Option<&'s str> {
        self.functions_around(node)
            .last()
            .map(|f| self.file.text(*f))
    }

    /// Whether a value from a request, a command line or a message is in play at `place`.
    pub(super) fn reads_outside(&self, piece: Node<'a>, place: Node<'a>) -> bool {
        // At the top level only the piece itself says something: the file holds other functions.
        mentions_outside(
            self.code_around(place)
                .unwrap_or_else(|| self.file.text(piece)),
        )
    }
}

fn is_function(node: Node) -> bool {
    matches!(
        node.kind(),
        "function_definition"
            | "function_declaration"
            | "method_definition"
            | "arrow_function"
            | "function_expression"
            | "generator_function_declaration"
    )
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
