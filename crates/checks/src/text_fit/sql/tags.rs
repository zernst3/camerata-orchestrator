//! Template tags (`sql\`...\``): does the tag bind its values or write them into the text?

use tree_sitter::Node;

use super::super::{collect, last_part, named_children, words, Fit};
use super::{Scope, DEPTH};

const TAG_OPEN: &str = "what the template tag does with its values is not shown";
const LIBRARY_TAG: &str =
    "by its name this is the template tag of a library that takes values apart from the text; \
     this check does not prove that it is that tag, or that no raw text goes in";

/// What a template tag does with its values.
enum Tag {
    /// It hands them to the database apart from the text.
    Binds,
    /// It writes them into the text.
    Joins,
    NotShown,
}

impl<'a> Scope<'a, '_> {
    /// The tag of a tagged template.
    pub(super) fn template_tag(&self, built: Node<'a>) -> Option<Node<'a>> {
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

    pub(super) fn tagged(&self, built: Node<'a>, tag: Node<'a>, pieces: &[Node<'a>]) -> Fit {
        // `sql<User>\`...\`` and `db.sql\`...\`` name the tag last.
        let text = self.file.text(tag);
        let text = text.split('<').next().unwrap_or(text);
        match self.tag_kind(tag, text) {
            Tag::Joins => return self.heaviest_piece(built, pieces),
            Tag::NotShown => {
                // A tag that binds leaves the quotes to the database: a value in quotes says that
                // this one joins.
                let quoted = named_children(built).into_iter().any(|n| {
                    n.kind() == "template_substitution"
                        && self.file.source[..n.start_byte()].ends_with('\'')
                });
                return if quoted {
                    self.heaviest_piece(built, pieces)
                } else {
                    Fit::Unclear(TAG_OPEN)
                };
            }
            Tag::Binds => {}
        }
        if pieces.iter().any(|p| self.names_raw_text(*p)) {
            return Fit::Fault;
        }
        // Raw text made elsewhere in the file may stand behind any name, so there only values that
        // can be none are left out.
        let open: Vec<Node> = pieces
            .iter()
            .copied()
            .filter(|p| !self.is_bound(*p, DEPTH))
            .collect();
        if !open.is_empty() && self.names_raw_text(self.root) {
            return self.heaviest_piece(built, &open);
        }
        // `sql\`...\`.sql.replace('?', x)`: the finished text is worked on.
        let goes_on = built
            .parent()
            .and_then(|call| call.parent())
            .is_some_and(|p| {
                p.kind() == "member_expression" && self.field(p, "property") != "execute"
            });
        if goes_on && self.reads_outside(built, built) {
            Fit::Fault
        } else {
            Fit::Unclear(LIBRARY_TAG)
        }
    }

    /// Whether `node` is a value that a binding tag can only bind: a fixed one, a field of a
    /// request (what came over the network is never the library's own object), a date, or what
    /// the language's own functions make of anything.
    fn is_bound(&self, node: Node<'a>, depth: usize) -> bool {
        const TEXT_OR_NUMBER: &[&str] = &[
            "String",
            "Number",
            "Boolean",
            "BigInt",
            "parseInt",
            "parseFloat",
            "JSON.stringify",
            "Date.now",
        ];
        if depth == 0 {
            return false;
        }
        if self.is_safe(node, depth) {
            return true;
        }
        let part = |field: &str| {
            node.child_by_field_name(field)
                .is_some_and(|n| self.is_bound(n, depth))
        };
        match node.kind() {
            "template_string" => node.parent().is_some_and(|p| p.kind() != "call_expression"),
            "parenthesized_expression" | "as_expression" | "non_null_expression" => {
                node.named_child(0).is_some_and(|n| self.is_bound(n, depth))
            }
            "ternary_expression" => part("consequence") && part("alternative"),
            "binary_expression" => match self.field(node, "operator") {
                "??" | "||" | "&&" => part("left") && part("right"),
                // The grammar reads `sql<User>\`...\`` as `<` and `>`.
                operator => !matches!(operator, "<" | ">"),
            },
            "member_expression" | "subscript_expression" => self.is_from_request(node),
            "await_expression" => node.named_child(0).is_some_and(|n| self.is_from_request(n)),
            "identifier" => self
                .values_of(self.file.text(node))
                .is_some_and(|v| !v.is_empty() && v.iter().all(|n| self.is_bound(*n, depth - 1))),
            "call_expression" => {
                let function = self.field(node, "function");
                function.ends_with(".searchParams.get")
                    || TEXT_OR_NUMBER.contains(&function)
                        && !self.is_declared_here(function.split('.').next().unwrap_or(function))
            }
            "new_expression" => {
                self.field(node, "constructor") == "Date" && !self.is_declared_here("Date")
            }
            _ => false,
        }
    }

    /// `req.query.id`, `request.body`, `request.json()`: what a request carried. A field that the
    /// app's own code hangs on the request (`req.order`) can be anything.
    fn is_from_request(&self, node: Node<'a>) -> bool {
        const CARRIED: &[&str] = &[
            "body", "cookies", "formData", "headers", "json", "params", "query", "text",
        ];
        let mut root = node;
        let mut first = node;
        while let Some(holder) = root
            .child_by_field_name("object")
            .or_else(|| root.child_by_field_name("function"))
        {
            if root.kind() != "call_expression" {
                first = root;
            } else if !self.call_values(root).is_empty() {
                return false;
            }
            root = holder;
        }
        root.kind() == "identifier"
            && matches!(self.file.text(root), "req" | "request")
            && CARRIED.contains(&self.field(first, "property"))
            && !self.is_written_anywhere(self.file.text(root))
    }

    /// Whether `part` names a function that puts text into a statement as it is
    /// (`sql.raw`, `Prisma.raw`, `sql.unsafe`, `sql.lit`), under whatever name it calls it.
    fn names_raw_text(&self, part: Node<'a>) -> bool {
        !collect(part, &|n| {
            if !matches!(
                n.kind(),
                "identifier"
                    | "property_identifier"
                    | "shorthand_property_identifier"
                    | "shorthand_property_identifier_pattern"
                    | "string_fragment"
            ) {
                return false;
            }
            let name = self.file.text(n);
            let lower = name.to_ascii_lowercase();
            // Prisma's own tags bind.
            !matches!(name, "$queryRaw" | "$executeRaw")
                && words(&lower).len() == 1
                && (["raw", "unsafe", "dangerous"]
                    .iter()
                    .any(|w| lower.contains(w))
                    || matches!(lower.as_str(), "lit" | "literal"))
        })
        .is_empty()
    }

    fn tag_kind(&self, tag: Node<'a>, text: &str) -> Tag {
        let name = last_part(text);
        // Prisma's own names; nothing else has them.
        if matches!(name, "$queryRaw" | "$executeRaw") || text == "Prisma.sql" {
            return Tag::Binds;
        }
        let lower = name.to_ascii_lowercase();
        if text == "String.raw" || lower.contains("raw") || self.is_raw_renamed(name) {
            return Tag::Joins;
        }
        if tag.kind() != "identifier" && text != name {
            return Tag::NotShown;
        }
        if let Some(own) = self.declaration_of(name) {
            let body = self.file.text(own);
            if body.contains("String.raw") {
                return Tag::Joins;
            }
            // Made by a library's client: `const sql = postgres(url)`.
            if own.kind() == "variable_declarator" {
                let value = own.child_by_field_name("value");
                if let Some(call) = value.filter(|v| v.kind() == "call_expression") {
                    return if self.is_from_sql_library(self.field(call, "function")) {
                        Tag::Binds
                    } else {
                        Tag::NotShown
                    };
                }
            }
            // The tag's own code numbers its placeholders or hands the values on.
            let binds = body.contains("$$") || body.contains("'?'") || body.contains("values:");
            return if binds { Tag::NotShown } else { Tag::Joins };
        }
        if self.is_from_sql_library(name) {
            Tag::Binds
        } else {
            Tag::NotShown
        }
    }

    /// The function or variable of the file with this name.
    fn declaration_of(&self, name: &str) -> Option<Node<'a>> {
        collect(self.root, &|n| {
            matches!(n.kind(), "function_declaration" | "variable_declarator")
                && self.field(n, "name") == name
        })
        .into_iter()
        .next()
    }

    /// Whether `name` is imported from a package whose `sql` tag binds its values.
    fn is_from_sql_library(&self, name: &str) -> bool {
        const LIBRARIES: &[&str] = &[
            "kysely",
            "drizzle-orm",
            "postgres",
            "slonik",
            "@vercel/postgres",
            "@neondatabase/serverless",
            "sql-template-tag",
            "@prisma/client",
            "bun",
        ];
        collect(self.root, &|n| {
            matches!(n.kind(), "import_statement" | "variable_declarator")
        })
        .into_iter()
        .any(|n| {
            let from = match n.kind() {
                "import_statement" => n.child_by_field_name("source"),
                _ => n
                    .child_by_field_name("value")
                    .filter(|v| self.field(*v, "function") == "require")
                    .and_then(|v| self.call_values(v).into_iter().next()),
            };
            from.is_some_and(|f| LIBRARIES.contains(&self.file.text(f).trim_matches(['"', '\''])))
                && collect(n, &|i| {
                    matches!(
                        i.kind(),
                        "identifier" | "shorthand_property_identifier_pattern"
                    ) && self.file.text(i) == name
                })
                .iter()
                .any(|i| i.kind() != "identifier" || !self.is_renamed_away(*i))
        })
    }

    /// `import { raw as sql }`.
    fn is_raw_renamed(&self, name: &str) -> bool {
        !collect(self.root, &|n| {
            n.kind() == "import_specifier"
                && self.field(n, "alias") == name
                && self.field(n, "name").to_ascii_lowercase().contains("raw")
        })
        .is_empty()
    }

    /// The first name in `import { sql as other }`: here it means nothing.
    fn is_renamed_away(&self, name: Node<'a>) -> bool {
        name.parent().is_some_and(|p| {
            p.kind() == "import_specifier"
                && p.child_by_field_name("alias").is_some()
                && p.child_by_field_name("name").map(|n| n.id()) == Some(name.id())
        })
    }
}
