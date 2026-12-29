//! Where the text of a key with one end stands besides the places that are read: a call that
//! gets it, a list it stands in. What is done with it there is not known.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program};
use crate::client_server::text::{plain, Reader};
use crate::client_server::Place;
use crate::stored_ends::form::StoredEnds;

/// The lines, by file, where a key is known to stand.
type Known = BTreeSet<(String, u32)>;

/// Fill [`StoredEnds::mentions`] from the files of the program.
pub(super) fn find(program: &Program<'_>, ends: &mut StoredEnds) {
    let keys = crate::stored_ends::with_one_end(ends);
    if keys.is_empty() {
        return;
    }
    let mut names: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    let mut found: BTreeMap<String, Place> = BTreeMap::new();
    for (file, module) in program.files() {
        crate::ends_stop::look_now();
        let tree = &module.tree;
        for node in tree.subtree(tree.root()) {
            if !matches!(tree.kind(node), "string" | "template_string") {
                continue;
            }
            let Some((key, known)) = keys.get_key_value(plain_key(tree.text(node))) else {
                continue;
            };
            let name = name_of(module, node);
            if let Some(name) = name {
                names.entry(name).or_default().insert(key);
            }
            let at = At { file, node };
            if name.is_none() || is_given(module, node) {
                add(program, at, key, known, &mut found);
            }
        }
    }
    // Constants for a key, wherever they are used.
    for (file, module) in program.files().filter(|_| !names.is_empty()) {
        crate::ends_stop::look_now();
        let tree = &module.tree;
        for node in tree.subtree(tree.root()) {
            if !matches!(tree.kind(node), "identifier" | "property_identifier") {
                continue;
            }
            let Some(of) = names.get(tree.text(node)) else {
                continue;
            };
            let up = tree.parent(node);
            let whole = match tree.kind(up) {
                "member_expression" if tree.child(up, "property") == Some(node) => up,
                "import_specifier" | "export_specifier" | "enum_assignment" => continue,
                "pair" if tree.child(up, "key") == Some(node) => continue,
                "variable_declarator" if tree.child(up, "name") == Some(node) => continue,
                _ => node,
            };
            let at = At { file, node: whole };
            let texts = Reader::new(program).read(at);
            let text = texts.iter().find_map(|text| plain(text));
            let key = text.and_then(|text| of.get(text.as_str()).copied());
            if let Some((key, known)) = key.and_then(|key| keys.get_key_value(key)) {
                add(program, at, key, known, &mut found);
            }
        }
    }
    ends.mentions.extend(found);
}

fn add(
    program: &Program<'_>,
    at: At,
    key: &str,
    known: &Known,
    found: &mut BTreeMap<String, Place>,
) {
    let Some(module) = program.module(at.file) else {
        return;
    };
    let place = Place::of(program, at);
    let is_known = (place.line..=place.end_line).any(|l| known.contains(&(place.file.clone(), l)));
    if !is_known && may_use(module, at.node) {
        found.entry(key.to_string()).or_insert(place);
    }
}

/// The name of the constant that a text is written for.
fn name_of<'s>(module: &Module<'s>, node: NodeId) -> Option<&'s str> {
    let tree = &module.tree;
    let mut up = tree.parent(node);
    while matches!(
        tree.kind(up),
        "as_expression" | "satisfies_expression" | "parenthesized_expression"
    ) {
        up = tree.parent(up);
    }
    let name = match tree.kind(up) {
        "variable_declarator" | "enum_assignment" | "public_field_definition" => {
            tree.child(up, "name")
        }
        "pair" => tree.child(up, "key"),
        _ => None,
    };
    name.map(|name| plain_key(tree.text(name)))
}

/// Whether an expression stands, at any depth, in the arguments of a call.
fn is_given(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let mut up = tree.parent(node);
    while matches!(tree.kind(up), "pair" | "object" | "array" | "as_expression") {
        up = tree.parent(up);
    }
    tree.is(up, "arguments")
}

/// Whether the place may give the text to code that keeps something: neither a type nor a
/// comparison.
fn may_use(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let up = tree.parent(node);
    !matches!(
        tree.kind(up),
        "literal_type"
            | "binary_expression"
            | "switch_case"
            | "import_statement"
            | "export_statement"
            | "expression_statement"
            | "subscript_expression"
    )
}
