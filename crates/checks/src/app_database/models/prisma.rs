//! The models of a Prisma schema, in one file or in many (`prisma/schema/*.prisma`).

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_database::{Name, Place, RepoDatabase, DEFAULT_SCHEMA};

use super::{nearest, Files, Model, ModelColumn, ModelTable};
use crate::app_database::Reader;
use crate::model_calls::skipped;
use crate::system_map::without_prisma_comments;

pub(in crate::app_database) struct Prisma;

const TWO: &str = "more than one Prisma schema stands beside the same migrations, and nothing \
                   shows which one they follow";

impl Reader for Prisma {
    fn read(&self, files: &Files) -> RepoDatabase {
        let mut found = RepoDatabase::default();
        for (folder, files_of) in folders(files) {
            found.add(read(folder, &files_of).told(files));
        }
        found
    }
}

/// The Prisma files by the folder that holds the migrations of their database. Without one it is
/// the folder of the file that says which database it is.
fn folders(files: &Files) -> BTreeMap<String, Vec<(&str, String)>> {
    let own = files.iter().filter(|(p, _)| p.ends_with(".prisma"));
    let own: Vec<(&str, String)> = own
        .filter(|(path, _)| !skipped(path))
        .map(|(path, text)| (path.as_str(), without_prisma_comments(text)))
        .collect();
    let with_migrations: BTreeSet<&str> = files
        .iter()
        .filter(|(path, _)| path.ends_with(".sql"))
        .filter_map(|(path, _)| path.find("migrations/").map(|at| &path[..at]))
        .collect();
    let mains = own.iter().filter(|(_, text)| is_main(text));
    let mains: BTreeSet<&str> = mains
        .filter_map(|(path, _)| nearest(path, |_| true))
        .collect();
    let mut found: BTreeMap<String, Vec<(&str, String)>> = BTreeMap::new();
    for (path, text) in own {
        let folder = nearest(path, |f| with_migrations.contains(f))
            .or_else(|| nearest(path, |f| mains.contains(f)))
            .or_else(|| nearest(path, |_| true));
        let folder = folder.unwrap_or_default().to_string();
        found.entry(folder).or_default().push((path, text));
    }
    found
}

/// Whether the file says which database it is about.
fn is_main(text: &str) -> bool {
    text.lines()
        .any(|l| l.trim_start().starts_with("datasource "))
}

fn read(folder: String, files: &[(&str, String)]) -> Model {
    let mut model = Model {
        folder,
        ..Model::default()
    };
    let mut mains = files.iter().filter(|(_, text)| is_main(text));
    if let (Some(_), Some((path, _))) = (mains.next(), mains.next()) {
        model.not_read.push((at(path, 1), TWO.to_string()));
        return model;
    }
    let has_no_keys = files.iter().any(|(_, text)| {
        let mut lines = text.lines().map(str::trim);
        lines.any(|l| l.starts_with("relationMode") && l.contains("\"prisma\""))
    });
    let is_document_store = files.iter().any(|(_, text)| {
        let mut lines = text.lines().map(str::trim);
        lines.any(|l| l.starts_with("provider") && l.contains("\"mongodb\""))
    });
    if is_document_store {
        return model;
    }
    let blocks: Vec<Block<'_>> = files
        .iter()
        .flat_map(|(path, text)| blocks(path, text))
        .collect();
    let tables: BTreeMap<&str, Name> = blocks.iter().map(|b| (b.name, b.table())).collect();
    for block in blocks.iter().filter(|b| b.is_table) {
        let columns = block.columns(&blocks, &tables, !has_no_keys);
        model.tables.push(ModelTable {
            unique: block.unique(),
            name: block.table(),
            place: at(block.path, block.line),
            columns,
            not_whole: None,
        });
    }
    model
}

fn at(path: &str, line: usize) -> Place {
    Place {
        path: path.to_string(),
        line,
        end_line: line,
    }
}

/// A `model` or a `view` with its lines.
struct Block<'t> {
    path: &'t str,
    name: &'t str,
    is_table: bool,
    line: usize,
    lines: Vec<(usize, String)>,
}

fn blocks<'t>(path: &'t str, text: &'t str) -> Vec<Block<'t>> {
    let mut found: Vec<Block<'t>> = Vec::new();
    let mut open = false;
    for (n, line) in (1..).zip(text.lines()) {
        let line = line.trim();
        let start = ["model ", "view "]
            .iter()
            .find_map(|w| line.strip_prefix(w));
        if let Some(rest) = start.filter(|_| !open) {
            open = !line.ends_with('}');
            found.push(Block {
                path,
                name: rest.split(['{', ' ']).next().unwrap_or_default(),
                is_table: line.starts_with("model "),
                line: n,
                lines: Vec::new(),
            });
        } else if line.starts_with('}') {
            open = false;
        } else if let (true, Some(block)) = (open && !line.is_empty(), found.last_mut()) {
            // What a bracket opens may go on below.
            let goes_on = |l: &String| l.matches('(').count() > l.matches(')').count();
            match block.lines.last_mut().filter(|(_, last)| goes_on(last)) {
                Some((_, last)) => {
                    last.push(' ');
                    last.push_str(line);
                }
                None => block.lines.push((n, line.to_string())),
            }
        }
    }
    found
}

/// A field of a model: `authorId String? @map("author_id")`.
struct Field<'t> {
    name: &'t str,
    of_type: &'t str,
    attributes: &'t str,
}

impl<'t> Field<'t> {
    fn read(line: &'t str) -> Option<Self> {
        if line.starts_with('@') {
            return None;
        }
        let (name, rest) = line.split_once(char::is_whitespace)?;
        let rest = rest.trim_start();
        // `Unsupported("tsvector")?`
        let from = rest.find(')').filter(|_| rest.starts_with("Unsupported("));
        let from = from.unwrap_or(0);
        let end = rest[from..]
            .find(char::is_whitespace)
            .map_or(rest.len(), |at| at + from);
        let (of_type, attributes) = rest.split_at(end);
        Some(Field {
            name,
            of_type,
            attributes,
        })
    }

    fn column(&self) -> &'t str {
        let map = argument(self.attributes, "@map(").and_then(text);
        map.unwrap_or(self.name)
    }

    fn has(&self, attribute: &str) -> bool {
        let mut found = self.attributes.match_indices(attribute);
        found.any(|(at, _)| {
            let next = self.attributes[at + attribute.len()..].chars().next();
            !next.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.')
        })
    }

    fn base(&self) -> &'t str {
        self.of_type
            .trim_end_matches(['?', '!'])
            .trim_end_matches("[]")
    }
}

impl Block<'_> {
    fn table(&self) -> Name {
        let all = || self.lines.iter().map(|(_, line)| line.as_str());
        let name = all().find_map(|l| argument(l, "@@map(").and_then(text));
        let schema = all().find_map(|l| argument(l, "@@schema(").and_then(text));
        Name::new(schema.unwrap_or(DEFAULT_SCHEMA), name.unwrap_or(self.name))
    }

    /// `@@unique([shopId, email])` and `@@id([shopId, email])`, by the names in the database.
    fn unique(&self) -> Vec<Vec<String>> {
        let fields = self.lines.iter().filter_map(|(_, line)| Field::read(line));
        let columns: BTreeMap<&str, &str> = fields.map(|f| (f.name, f.column())).collect();
        let lines = self.lines.iter().map(|(_, line)| line);
        let rules = lines
            .filter(|line| !line.contains("where:"))
            .filter_map(|line| {
                let inside = argument(line, "@@unique(").or_else(|| argument(line, "@@id("))?;
                let all = names(inside, "fields:").into_iter();
                all.map(|name| columns.get(name).map(|c| c.to_string()))
                    .collect::<Option<Vec<String>>>()
            });
        rules.filter(|rule| !rule.is_empty()).collect()
    }

    fn columns(
        &self,
        blocks: &[Block<'_>],
        tables: &BTreeMap<&str, Name>,
        with_keys: bool,
    ) -> Vec<ModelColumn> {
        let fields: Vec<(usize, Field<'_>)> = self
            .lines
            .iter()
            .filter_map(|(n, line)| Some((*n, Field::read(line)?)))
            .collect();
        let is_related = |field: &Field<'_>| blocks.iter().any(|b| b.name == field.base());
        // The fields that alone keep two rows apart: `@@unique([email])`.
        let alone: BTreeSet<&str> = self
            .lines
            .iter()
            .filter(|(_, line)| !line.contains("where:"))
            .filter_map(|(_, line)| argument(line, "@@unique("))
            .filter_map(|inside| match names(inside, "fields:").as_slice() {
                [only] => Some(*only),
                _ => None,
            })
            .collect();
        let mut to: BTreeMap<&str, &Name> = BTreeMap::new();
        for (_, field) in fields.iter().filter(|(_, f)| with_keys && is_related(f)) {
            let relation = argument(field.attributes, "@relation(").unwrap_or_default();
            // The first one stands for a key of several columns.
            let first = relation
                .contains("fields:")
                .then(|| names(relation, "fields:").first().copied());
            if let (Some(Some(first)), Some(table)) = (first, tables.get(field.base())) {
                to.insert(first, table);
            }
        }
        let own = fields.iter().filter(|(_, f)| !is_related(f));
        own.map(|(line, field)| ModelColumn {
            name: field.column().to_string(),
            line: *line,
            required: !field.of_type.contains(['?', '[']) || field.has("@id"),
            unique: field.has("@unique") && !field.attributes.contains("where:")
                || alone.contains(field.name),
            is_key: field.has("@id"),
            default: field.has("@default") || field.has("@updatedAt"),
            to: to.get(field.name).map(|to| (*to).clone()),
        })
        .collect()
    }
}

/// What stands in the brackets of an attribute.
fn argument<'l>(line: &'l str, start: &str) -> Option<&'l str> {
    let mut found = line.match_indices(start);
    // `@map(` is also a part of `@@map(`.
    let (at, _) = found.find(|(at, _)| start.starts_with("@@") || !line[..*at].ends_with('@'))?;
    let inside = &line[at + start.len()..];
    let mut depth = 0usize;
    let mut is_text = false;
    let end = inside.find(|c| {
        is_text ^= c == '"';
        match c {
            _ if is_text => false,
            '(' => {
                depth += 1;
                false
            }
            ')' if depth == 0 => true,
            ')' => {
                depth -= 1;
                false
            }
            _ => false,
        }
    });
    Some(&inside[..end.unwrap_or(inside.len())])
}

/// The first text in it.
fn text(inside: &str) -> Option<&str> {
    let (_, rest) = inside.split_once('"')?;
    rest.split_once('"').map(|(text, _)| text)
}

/// The names of the list behind `key`, or of the first one: `[email, name(sort: Desc)]`.
fn names<'i>(inside: &'i str, key: &str) -> Vec<&'i str> {
    let from = inside.split_once(key).map_or(inside, |(_, rest)| rest);
    let list = from.split_once('[').and_then(|(_, l)| l.split_once(']'));
    let all = list.map_or("", |(list, _)| list).split(',');
    all.map(|name| name.split('(').next().unwrap_or_default().trim())
        .filter(|name| !name.is_empty())
        .collect()
}

#[cfg(test)]
mod tests;
