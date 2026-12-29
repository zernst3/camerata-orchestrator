//! The ports a service listens on, as its code and its package's scripts name them. A local
//! address in the app (`http://localhost:3001`) is matched to a service by them.

use super::packages::Packages;
use super::routers::Routers;
use super::{Framework, ServerSide};
use crate::client_server::app::request::member_call;
use crate::client_server::app::slot::{setting, Slot};
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::{At, Program, Value};
use crate::client_server::text::{Piece, Reader};

pub(crate) fn read(
    program: &Program<'_>,
    packages: &Packages,
    routers: &Routers<'_, '_>,
    side: &mut ServerSide,
) {
    let mut found: Vec<(String, u16)> = Vec::new();
    for (file, module) in program.files() {
        let folder = packages.folder_of(program.path(file));
        for call in &module.calls {
            let at = At { file, node: *call };
            let here = |node| At { file, node };
            let arguments = module.arguments(*call);
            let Some(first) = arguments.first().map(|a| here(*a)) else {
                continue;
            };
            let name = module
                .tree
                .child(*call, "function")
                .map_or("", |f| module.tree.text(f));
            let port = match member_call(program, at) {
                Some((object, "listen")) => number(program, first, MAX_FOLLOW)
                    .or_else(|| option(program, first))
                    .filter(|_| routers.listens(object)),
                _ if matches!(name, "serve" | "Bun.serve" | "Deno.serve") => {
                    option(program, first).filter(|_| routers.serves(at, first))
                }
                _ => None,
            };
            // `0` asks for any free port.
            let port = port.filter(|port| *port != 0);
            found.extend(port.map(|p| (folder.to_string(), p)));
        }
    }
    for package in packages.all() {
        for script in &package.scripts {
            found.extend(in_script(script).map(|p| (package.folder.clone(), p)));
        }
    }
    for (folder, port) in found {
        if let Some(service) = side.services.iter_mut().find(|s| s.folder == folder) {
            service.ports.insert(port);
        }
    }
    for service in &mut side.services {
        if service.ports.is_empty() && service.frameworks.contains(&Framework::NextJs) {
            service.ports.insert(3000);
        }
    }
}

/// `3001`, `process.env.PORT || 3001`, `Number(process.env.PORT ?? 3001)`, or a name that holds
/// one of them. `left` calls may stand around it.
fn number(program: &Program<'_>, at: At, left: usize) -> Option<u16> {
    let made = match program.value(at) {
        Value::Code(made) if program.kind(made) == "call_expression" => made,
        _ => at,
    };
    let module = program.module(made.file)?;
    let node = module.bare(made.node);
    let converts = module.tree.child(node, "function").is_some_and(|f| {
        matches!(
            module.tree.text(f),
            "Number" | "parseInt" | "Number.parseInt"
        )
    });
    if converts {
        let node = module.arguments(node).first().copied()?;
        return number(program, At { node, ..made }, left.checked_sub(1)?);
    }
    Reader::new(program)
        .read(at)
        .iter()
        .find_map(|text| match text.as_slice() {
            [Piece::Text(port)] => port.parse().ok(),
            [Piece::Setting {
                default: Some(port),
                ..
            }] => port.parse().ok(),
            _ => None,
        })
}

fn option(program: &Program<'_>, options: At) -> Option<u16> {
    // The object belongs to the server it is given to, so that call changes nothing in it.
    match setting(program, options, "port") {
        Slot::Code(at) => number(program, at, MAX_FOLLOW),
        _ => None,
    }
}

/// `next dev -p 3001`, `PORT=3001 node server.js`.
fn in_script(script: &str) -> Option<u16> {
    let mut words = script.split([' ', '=']);
    while let Some(word) = words.next() {
        if matches!(word, "-p" | "--port" | "PORT") {
            return words.next()?.parse().ok();
        }
    }
    None
}
