//! The functions of Vercel without a framework: each file in `api` is one at its own place
//! (<https://vercel.com/docs/functions>). Whatever else is built beside them may answer too.

use super::super::form::{Open, Why};
use super::nuxt::without_index;
use super::{folders, File, Found, Project, METHODS};
use crate::client_server::server::guard;
use crate::client_server::server::packages::below;
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::server::Methods;
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{is_ecma, Value};
use crate::client_server::Place;
use crate::model_calls::skipped;

fn is_function_file(inner: &str) -> bool {
    inner.starts_with("api/") && is_ecma(inner) && !inner.ends_with(".d.ts")
}

pub(super) fn are_in(files: &[(String, String)], folder: &str) -> bool {
    files
        .iter()
        .any(|(path, _)| !skipped(path) && below(path, folder).is_some_and(is_function_file))
}

pub(super) fn read(project: &Project<'_>) -> Found {
    // The older settings say themselves what is built.
    let host = project.find(|p| p == "vercel.json");
    if let Some(file) = host.filter(|f| f.text.contains("\"builds\"")) {
        return Found::not_read(file);
    }
    let mut found = Found::default();
    let package = project.find(|p| p == "package.json");
    let is_built = |f: &&File<'_>| {
        serde_json::from_str::<serde_json::Value>(f.text)
            .map_or(true, |json| json.pointer("/scripts/build").is_some())
    };
    let is_set = |f: &&File<'_>| f.text.contains("\"framework\"") || f.text.contains("Command\"");
    let builder = package.filter(is_built).or(host.filter(is_set));
    found.opens.push(Open {
        below: Pattern::default(),
        except: match builder {
            Some(_) => Vec::new(),
            None => vec!["api".to_string()],
        },
        why: Why::PartNotRead,
        place: builder.or(host).map(|f| Place::top(f.path)),
    });
    for file in project.files.iter().filter(|f| is_function_file(f.inner)) {
        let stem = file.inner.rsplit_once('.').map_or(file.inner, |(s, _)| s);
        match folders(without_index(stem), false) {
            Ok(pattern) if !pattern.0.contains(&Part::ManyOrNone) => {
                found.route(pattern, methods(project, file), file);
            }
            Ok(_) => found.open(text_start(stem), Why::PartNotRead, file),
            Err(start) => found.open(start, Why::PartNotRead, file),
        }
    }
    found
}

/// The parts in front of the first one in brackets.
fn text_start(stem: &str) -> Pattern {
    let known = stem.split('/').take_while(|s| !s.starts_with('['));
    Pattern(known.map(|s| Part::Text(s.to_string())).collect())
}

/// The methods a file exports by name, or those its one function answers.
fn methods(project: &Project<'_>, file: &File<'_>) -> Methods {
    let Some(id) = project.file(file) else {
        return Methods::NotShown;
    };
    let module = project.program.module(id);
    if module.is_some_and(|m| METHODS.iter().any(|name| m.exports.contains_key(name))) {
        return project.exported(file, "fetch");
    }
    match project.program.exported(id, "default") {
        Value::Code(at) if is_function(project.program.kind(at)) => {
            guard::methods(&project.program, at)
        }
        _ => Methods::NotShown,
    }
}
