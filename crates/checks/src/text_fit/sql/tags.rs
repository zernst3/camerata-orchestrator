//! Template tags (`sql\`...\``): does the tag bind its values or write them into the text?

use tree_sitter::Node;

use super::super::{collect, last_part, named_children, Fit};
use super::{Scope, DEPTH};

const TAG_OPEN: &str = "what the template tag does with its values is not shown";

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
        // The tag binds a value. A raw piece inside it is text again.
        let raw: Vec<Node> = pieces
            .iter()
            .flat_map(|p| self.raw_parts(*p, DEPTH))
            .collect();
        self.heaviest_piece(built, &raw)
    }

    fn tag_kind(&self, tag: Node<'a>, text: &str) -> Tag {
        let name = last_part(text);
        // Prisma's own names; nothing else has them.
        if matches!(name, "$queryRaw" | "$executeRaw") || text == "Prisma.sql" {
            return Tag::Binds;
        }
        let lower = name.to_ascii_lowercase();
        if text == "String.raw" || lower.contains("raw") {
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
            "sql-template-strings",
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

    /// The first name in `import { sql as other }`: here it means nothing.
    fn is_renamed_away(&self, name: Node<'a>) -> bool {
        name.parent().is_some_and(|p| {
            p.kind() == "import_specifier"
                && p.child_by_field_name("alias").is_some()
                && p.child_by_field_name("name").map(|n| n.id()) == Some(name.id())
        })
    }

    /// The arguments of `sql.raw(...)`, `sql.lit(...)` and the like in a piece, also behind a
    /// name of the file.
    fn raw_parts(&self, piece: Node<'a>, depth: usize) -> Vec<Node<'a>> {
        let mut parts: Vec<Node<'a>> = collect(piece, &|n| n.kind() == "call_expression")
            .into_iter()
            .filter(|call| {
                let name = last_part(self.field(*call, "function")).to_ascii_lowercase();
                ["raw", "unsafe", "dangerous"]
                    .iter()
                    .any(|w| name.contains(w))
                    || matches!(name.as_str(), "lit" | "literal")
            })
            .flat_map(|call| self.call_values(call))
            .collect();
        if piece.kind() == "identifier" && depth > 0 {
            for value in self.values_of(self.file.text(piece)).unwrap_or_default() {
                parts.extend(self.raw_parts(value, depth - 1));
            }
        }
        parts
    }
}
