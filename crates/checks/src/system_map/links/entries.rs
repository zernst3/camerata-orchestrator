//! Where the code of each part begins: the page file and the frames around it, the handler of an
//! address and the function a job runs.

use std::collections::BTreeMap;

use camerata_api_types::system_map::PartId;

use super::walk::Root;
use crate::client_server::server::{Framework, Route};
use crate::client_server::syntax::module::is_class;
use crate::client_server::syntax::{At, FileId, Program, Value};

/// The code of each part that code can begin in.
#[derive(Debug, Default)]
pub(super) struct Entries(pub BTreeMap<PartId, Vec<Root>>);

impl Entries {
    pub(super) fn add(&mut self, part: &PartId, roots: impl IntoIterator<Item = Root>) {
        let all = self.0.entry(part.clone()).or_default();
        for root in roots {
            if !all.contains(&root) {
                all.push(root);
            }
        }
        // Own code first, so a file that is both counts as own.
        all.sort_by_key(|r| (!r.own, r.at));
    }
}

/// All of a file, with what it gives on from another file (`export { default } from "./View"`).
pub(super) fn whole_file(program: &Program<'_>, path: &str, own: bool) -> Vec<Root> {
    let Some(file) = program.file_at(path) else {
        return Vec::new();
    };
    let Some(module) = program.module(file) else {
        return Vec::new();
    };
    let mut roots = vec![Root {
        at: At {
            file,
            node: module.tree.root(),
        },
        own,
    }];
    let handed_on = code_of(program, program.exported(file, "default"));
    roots.extend(
        handed_on
            .filter(|at| at.file != file)
            .map(|at| Root { at, own: false }),
    );
    roots
}

/// The function, the class or the call that makes one, behind a value.
pub(super) fn code_of(program: &Program<'_>, value: Value<'_>) -> Option<At> {
    let Value::Code(at) = value else {
        return None;
    };
    let kind = program.kind(at);
    let runs = crate::client_server::syntax::module::is_function(kind)
        || is_class(kind)
        || kind == "call_expression";
    runs.then_some(at)
}

const METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

/// The code that answers `route` by `method`.
pub(super) fn handler(
    program: &Program<'_>,
    route: &Route,
    frameworks: &[Framework],
    method: Option<&str>,
) -> Vec<Root> {
    let Some(file) = program.file_at(&route.place.file) else {
        return Vec::new();
    };
    // A route file of Next.js names its handlers by what it exports. Everywhere else a call does.
    let path = format!("/{}", route.place.file);
    let stem = path.rsplit('/').next().and_then(|f| f.split('.').next());
    let by_folder = stem == Some("route") || path.contains("/pages/api/");
    if !by_folder || !frameworks.contains(&Framework::NextJs) {
        let call = registered(program, file, route, method);
        return call.map(|at| Root { at, own: true }).into_iter().collect();
    }
    // A route file exports one function for each method, an address of the pages router one for all.
    let names = METHODS
        .iter()
        .copied()
        .filter(|m| method.is_none_or(|own| own == *m))
        .chain(["default"]);
    let exported: Vec<At> = names
        .filter_map(|name| code_of(program, program.exported(file, name)))
        .collect();
    let of_method = if method.is_some() { 1 } else { exported.len() };
    if exported.is_empty() {
        // `export const { GET, POST } = handlers`
        return whole_file(program, &route.place.file, false);
    }
    exported
        .into_iter()
        .take(of_method)
        .map(|at| Root {
            at,
            own: at.file == file,
        })
        .collect()
}

/// The arguments of the call that registers `route`: `app.get("/orders", load, answer)`.
fn registered(
    program: &Program<'_>,
    file: FileId,
    route: &Route,
    method: Option<&str>,
) -> Option<At> {
    let module = program.module(file)?;
    let tree = &module.tree;
    let place = &route.place;
    // The calls come in the order of the file, so the ones of a line stand together.
    let start = module.calls.partition_point(|c| tree.line(*c) < place.line);
    let mut calls = module.calls[start..]
        .iter()
        .copied()
        .take_while(|call| tree.line(*call) == place.line)
        .filter(|call| tree.is(*call, "call_expression"))
        .filter(|call| tree.end_line(*call) == place.end_line);
    let registers = |call: &_| {
        let function = tree.child(*call, "function");
        let name = function
            .filter(|f| tree.is(*f, "member_expression"))
            .and_then(|f| tree.child(f, "property"))
            .map(|p| tree.text(p).to_ascii_uppercase());
        name.is_some_and(|name| {
            let every = matches!(name.as_str(), "ALL" | "ON" | "ROUTE" | "USE" | "ANY");
            every || method.map_or(METHODS.contains(&name.as_str()), |own| own == name)
        })
    };
    let call = calls.find(registers)?;
    let arguments = tree.child(call, "arguments")?;
    Some(At {
        file,
        node: arguments,
    })
}
