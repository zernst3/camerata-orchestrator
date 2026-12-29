//! SQL that a migration in JavaScript or TypeScript runs, between migrations that are SQL files.

use std::collections::{BTreeMap, BTreeSet};

use super::File;
use crate::app_database::words;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::Program;
use crate::supabase::replay_files::series;

/// One migration that is code.
pub(super) struct Script {
    /// Its path with the SQL alone, each statement in the line where it stands.
    pub(super) file: File,
    /// Whether everything it holds surely runs.
    pub(super) is_sure: bool,
    /// Names in the parts that are put together, or that no SQL says.
    pub(super) hidden: Vec<String>,
}

const ENDINGS: &[&str] = &[".ts", ".js", ".mjs", ".cjs", ".mts", ".cts"];

/// Calls that change a table without a line of SQL, of the usual tools for migrations.
const BUILDERS: &[&str] = &[
    "addColumn",
    "addConstraint",
    "addIndex",
    "addUnique",
    "alterColumn",
    "alterTable",
    "changeColumn",
    "createFunction",
    "createIndex",
    "createTable",
    "createUniqueConstraint",
    "createView",
    "dropColumn",
    "dropTable",
    "renameColumn",
    "renameTable",
];

/// The folder of the migrations that a file belongs to, as [`series`] tells it. A migration that is
/// code may have a folder of its own: `migrations/20240102_orders/migration.ts`.
pub(super) fn folder_of(path: &str) -> Option<String> {
    let stem = ENDINGS
        .iter()
        .find_map(|end| path.strip_suffix(end))
        .filter(|stem| stem.ends_with("/migration"));
    series(path).or_else(|| series(&format!("{}.sql", stem?)))
}

/// The folder of the migrations when `path` is one of them and is code. Its name or the one of its
/// own folder starts with a number, as each tool for migrations gives it.
pub(in crate::app_database) fn migration_in_code(path: &str) -> Option<String> {
    ENDINGS.iter().find(|end| path.ends_with(**end))?;
    let mut last = path.rsplit('/').take(2);
    let is_numbered = |name: &str| {
        let digits = name.chars().take_while(char::is_ascii_digit);
        digits.count() >= 3
    };
    last.any(is_numbered).then(|| folder_of(path))?
}

/// The scripts in the folders that hold SQL migrations too.
pub(super) fn scripts(files: &[File], folders: &BTreeSet<&str>) -> Vec<Script> {
    let is_script = |path: &str| {
        ENDINGS.iter().any(|end| path.ends_with(end))
            && !path.ends_with(".d.ts")
            && folder_of(path).is_some_and(|folder| folders.contains(folder.as_str()))
    };
    let own: Vec<File> = files
        .iter()
        .filter(|(path, _)| is_script(path))
        .cloned()
        .collect();
    if own.is_empty() {
        return Vec::new();
    }
    let (program, _) = Program::read(&own, |_| true);
    let texts: BTreeMap<&str, &str> = own.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    let modules = program.files();
    modules
        .filter_map(|(file, module)| {
            let path = program.path(file);
            script(path, texts.get(path)?, module)
        })
        .collect()
}

fn script(path: &str, text: &str, module: &Module<'_>) -> Option<Script> {
    let tree = &module.tree;
    let mut sql: Vec<u8> = text
        .bytes()
        .map(|b| if b == b'\n' { b } else { b' ' })
        .collect();
    let mut is_sure = true;
    let mut hidden = Vec::new();
    let mut is_found = false;
    for node in tree.subtree(tree.root()) {
        let is_text = matches!(tree.kind(node), "string" | "template_string");
        if is_text && changes_the_schema(tree.text(node)) {
            let Some(is_plain) = runs(module, node) else {
                continue;
            };
            is_found = true;
            is_sure &= is_plain;
            let (start, end) = tree.span(node);
            if tree
                .children(node)
                .any(|n| tree.is(n, "template_substitution"))
            {
                hidden.extend(words(tree.text(node)));
                continue;
            }
            let bytes = &text.as_bytes()[start + 1..end - 1];
            sql[start + 1..end - 1].copy_from_slice(bytes);
            sql[end - 1] = b';';
        }
        let is_builder = tree.is(node, "property_identifier")
            && BUILDERS.iter().any(|one| tree.text(node).starts_with(one));
        if is_builder && runs(module, node).is_some() {
            is_found = true;
            hidden.extend(words(text));
        }
    }
    hidden.sort();
    hidden.dedup();
    is_found.then(|| Script {
        file: (path.to_string(), String::from_utf8_lossy(&sql).into_owned()),
        is_sure,
        hidden,
    })
}

fn changes_the_schema(text: &str) -> bool {
    let text =
        text.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '`' | '\'' | '"'));
    let first = text.split(|c: char| !c.is_alphabetic()).next();
    let first = first.unwrap_or_default().to_ascii_lowercase();
    let is_more = text.len() > first.len() + 4;
    is_more && matches!(first.as_str(), "create" | "alter" | "drop" | "do")
}

/// Whether what stands at `node` runs in every case. `None` for the half that takes back.
fn runs(module: &Module<'_>, node: NodeId) -> Option<bool> {
    let tree = &module.tree;
    let mut is_sure = true;
    let mut up = node;
    while up != tree.root() {
        up = tree.parent(up);
        let name = match tree.kind(up) {
            "function_declaration" | "method_definition" | "variable_declarator" => "name",
            "pair" => "key",
            "assignment_expression" => "left",
            "if_statement" | "for_statement" | "for_in_statement" | "while_statement"
            | "switch_statement" | "try_statement" | "ternary_expression" => {
                is_sure = false;
                continue;
            }
            _ => continue,
        };
        let name = tree.child(up, name).map_or("", |n| tree.text(n));
        if name.rsplit('.').next() == Some("down") {
            return None;
        }
    }
    Some(is_sure)
}
