//! The text above the code of a tool names its parameters once more, and the model reads both:
//! `- mesh_name: The mesh to rig`, over a function that takes `object_name`.

use super::makers::filled_by_the_model;
use crate::client_server::syntax::At;
use crate::extract::python_program::{PythonProgram, Star};

/// The lines that open a list of parameters.
const OPENS: &[&str] = &["args", "arguments", "parameters", "params"];

/// A parameter that the text names and the function does not have, with those that the function
/// has and the text does not list.
pub(super) struct Documented {
    pub(super) named: String,
    pub(super) left_out: Vec<String>,
}

/// `None` as well when the text lists all there are, or several that are not there: it may name
/// what stands inside of one.
pub(super) fn another_name(program: &PythonProgram<'_>, function: At) -> Option<Documented> {
    let parameters = program.parameters(function);
    if parameters.iter().any(|p| p.star != Star::None) {
        return None;
    }
    let text = text_of(program, function)?;
    let named = names(&text)?;
    let mut unknown = named
        .iter()
        .filter(|name| !parameters.iter().any(|p| p.name == name.as_str()));
    let filled = filled_by_the_model(program, function);
    let left_out = filled
        .iter()
        .filter(|(_, p)| !named.iter().any(|name| name == p.name));
    let left_out: Vec<String> = left_out.map(|(_, p)| format!("`{}`", p.name)).collect();
    let one = unknown.next()?;
    // Most of the names are right, so it is a list of parameters.
    let is_a_list = named.len() > 1 && unknown.next().is_none();
    (is_a_list && !left_out.is_empty()).then(|| Documented {
        named: one.clone(),
        left_out,
    })
}

/// The text at the start of a function.
fn text_of(program: &PythonProgram<'_>, function: At) -> Option<String> {
    let tree = program.tree(function.file)?;
    let first = tree.children(tree.child(function.node, "body")?).next()?;
    let text = tree.children(first).next();
    let text = text.filter(|n| tree.is(first, "expression_statement") && tree.is(*n, "string"))?;
    Some(tree.text(text).trim_matches(['"', '\'']).to_string())
}

/// The names in the list of parameters, in the usual ways to write one: `name: text`,
/// `name (str): text`, `- name: text`, `- one / other: text`.
fn names(text: &str) -> Option<Vec<String>> {
    let mut lines = text.lines();
    lines.find(|line| {
        let line = line.trim().trim_matches('*').to_lowercase();
        let line = line.strip_suffix(':');
        line.is_some_and(|line| OPENS.contains(&line))
    })?;
    let mut found = Vec::new();
    let mut deep = None;
    for line in lines {
        if line.trim().is_empty() {
            if found.is_empty() {
                continue;
            }
            break;
        }
        let depth = line.len() - line.trim_start().len();
        let first = *deep.get_or_insert(depth);
        if depth > first {
            continue;
        }
        if depth < first {
            break;
        }
        let line = line.trim_start().trim_start_matches(['-', '*', ' ']);
        let (before, _) = line.split_once(':')?;
        let before = before.split('(').next().unwrap_or_default();
        for name in before.split(['/', ',']) {
            let name = name.trim().trim_matches(['`', '*']);
            let is_name = |c: char| c.is_alphanumeric() || c == '_';
            // A line of words is no list of names.
            if name.is_empty() || !name.chars().all(is_name) {
                return None;
            }
            found.push(name.to_string());
        }
    }
    Some(found)
}
