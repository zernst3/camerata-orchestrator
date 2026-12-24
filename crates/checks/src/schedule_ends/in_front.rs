//! Code that gets a request before a route does: `middleware.ts` and `proxy.ts` of Next.js, and what
//! Vercel runs in front of every other app, `middleware.ts` at the top or the `proxy.entrypoint` of
//! `vercel.json` (<https://vercel.com/docs/routing-middleware>, 2026-12-24). This tells which
//! addresses it gets, and whether it only hands requests on. What it does with a schedule is not
//! followed: a check of the sign-in may let it through by its key, and the code rarely shows that.

use serde_json::Value as Json;

use super::form::{Front, Gate, Open, Why};
use super::vercel::source_pattern;
use crate::client_server::app::slot::{slot, Slot};
use crate::client_server::server::next::stands_in_front;
use crate::client_server::server::packages::below;
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{is_ecma, At, FileId, Program, Value};
use crate::client_server::text::{plain, Reader};
use crate::client_server::Place;

/// The code that Next.js itself runs in front of the app in `folder`.
pub(super) fn of_next(files: &[(String, String)], folder: &str) -> Vec<Front> {
    let is_wanted = |path: &str| {
        below(path, folder).is_some_and(|inner| {
            let inner = inner.strip_prefix("src/").unwrap_or(inner);
            !inner.contains('/') && stands_in_front(inner)
        })
    };
    fronts(files, is_wanted, None)
}

/// The code that the host runs in front of the app in `folder`.
pub(super) fn of_host(files: &[(String, String)], folder: &str, is_next: bool) -> Vec<Front> {
    let told = told(files, folder);
    let entry = told.as_ref().map(|told| told.entry.as_str());
    let is_top = |path: &str| {
        !is_next
            && entry != Some(path)
            && matches!(below(path, folder), Some("middleware.ts" | "middleware.js"))
    };
    let mut found = fronts(files, is_top, None);
    let Some(Told { entry, gates, at }) = &told else {
        return found;
    };
    if is_ecma(entry) && files.iter().any(|(path, _)| path == entry) {
        found.extend(fronts(files, |path| path == entry, gates.as_deref()));
    } else {
        // What it does is not shown.
        found.push(Front {
            gates: gates.clone().unwrap_or_else(|| vec![everything()]),
            place: Place::top(at),
        });
    }
    found
}

/// Such code may also answer an address that no route has.
pub(super) fn opens(fronts: &[Front]) -> Vec<Open> {
    let of_front = |front: &Front| {
        let place = front.place.clone();
        let gates = front.gates.clone().into_iter();
        gates.map(move |gate| Open {
            below: gate.from,
            except: gate.except,
            why: Why::PartNotRead,
            place: Some(place.clone()),
        })
    };
    fronts.iter().flat_map(of_front).collect()
}

/// What `proxy` in `vercel.json` says.
struct Told {
    /// The path of the file, or a text that is none.
    entry: String,
    /// `None` when it leaves them to the file.
    gates: Option<Vec<Gate>>,
    /// The `vercel.json`.
    at: String,
}

fn told(files: &[(String, String)], folder: &str) -> Option<Told> {
    let host = |(path, _): &&(String, String)| below(path, folder) == Some("vercel.json");
    let (at, text) = files.iter().find(host)?;
    let json: Json = serde_json::from_str(text).ok()?;
    let proxy = json.get("proxy").filter(|proxy| !proxy.is_null())?;
    let entry = proxy.get("entrypoint").and_then(Json::as_str);
    let entry = entry.unwrap_or_default().trim_start_matches("./");
    let gates = proxy.get("matcher").map(|matcher| {
        let texts: Option<Vec<&str>> = match matcher {
            Json::Array(all) => all.iter().map(Json::as_str).collect(),
            one => one.as_str().map(|one| vec![one]),
        };
        texts.map_or_else(
            || vec![everything()],
            |texts| texts.into_iter().map(gate_of).collect(),
        )
    });
    Some(Told {
        entry: if folder.is_empty() {
            entry.to_string()
        } else {
            format!("{folder}/{entry}")
        },
        gates,
        at: at.clone(),
    })
}

/// The files that `is_wanted` names and that do more than hand requests on. `given` is what they
/// get when another file says so.
fn fronts(
    files: &[(String, String)],
    is_wanted: impl Fn(&str) -> bool + Sync,
    given: Option<&[Gate]>,
) -> Vec<Front> {
    let (program, unread) = Program::read(files, is_wanted);
    let given = || given.map(<[Gate]>::to_vec);
    let mut found: Vec<Front> = program
        .files()
        .filter(|(file, module)| may_answer(&program, *file, module))
        .map(|(file, _)| Front {
            gates: given()
                .or_else(|| gates(&program, file))
                .unwrap_or_else(|| vec![everything()]),
            place: Place::top(program.path(file)),
        })
        .collect();
    let hidden = unread
        .keys()
        .filter(|p| !found.iter().any(|f| f.place.file == **p));
    let hidden: Vec<Front> = hidden
        .map(|path| Front {
            gates: given().unwrap_or_else(|| vec![everything()]),
            place: Place::top(path),
        })
        .collect();
    found.extend(hidden);
    found
}

/// Whether the code does more than hand requests on: it makes an answer, or it uses code that is
/// not looked at. An answer counts by where it comes from, not by the name it has here.
fn may_answer(program: &Program<'_>, file: FileId, module: &Module<'_>) -> bool {
    let tree = &module.tree;
    let is_known =
        |text: &str| matches!(text.trim_matches(['"', '\'', '`']), "next" | "next/server");
    tree.damaged()
        || tree.subtree(tree.root()).any(|node| match tree.kind(node) {
            "import_statement" | "export_statement" => {
                !tree.text(node).starts_with("import type")
                    && tree
                        .child(node, "source")
                        .is_some_and(|s| !is_known(tree.text(s)))
            }
            "call_expression" => match tree.child(node, "function").map(|f| tree.text(f)) {
                Some("require" | "import") => !module
                    .arguments(node)
                    .first()
                    .is_some_and(|a| is_known(tree.text(*a))),
                Some("fetch") => true,
                _ => false,
            },
            "identifier" | "member_expression" | "shorthand_property_identifier" => {
                is_answer_class(&program.value(At { file, node })) && !only_hands_on(module, node)
            }
            _ => false,
        })
}

fn is_answer_class(value: &Value<'_>) -> bool {
    match value {
        Value::Outside(o) => {
            o.specifier == "next/server" && matches!(o.members(), ["NextResponse"])
        }
        Value::Global(path) => matches!(
            path.as_slice(),
            ["Response"] | ["globalThis" | "global" | "self", "Response"]
        ),
        _ => false,
    }
}

/// Whether the class at `node` is only imported, given another fixed name, or asked for `next()`.
fn only_hands_on(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let up = tree.parent(node);
    let is = |field| tree.child(up, field) == Some(node);
    match tree.kind(up) {
        "import_specifier" | "import_clause" | "namespace_import" => true,
        "member_expression" => {
            is("object")
                && tree
                    .child(up, "property")
                    .is_some_and(|p| tree.text(p) == "next")
        }
        "variable_declarator" => {
            let is_fixed = tree.text(tree.parent(up)).starts_with("const");
            let name = tree.child(up, "name");
            is("name") || (is_fixed && name.is_some_and(|n| tree.is(n, "identifier")))
        }
        _ => false,
    }
}

fn everything() -> Gate {
    Gate {
        from: Pattern(vec![Part::ManyOrNone]),
        except: Vec::new(),
    }
}

/// What `export const config = { matcher }` lets through, or `None` when it does not show it.
fn gates(program: &Program<'_>, file: FileId) -> Option<Vec<Gate>> {
    let Value::Code(config) = program.exported(file, "config") else {
        return None;
    };
    let Slot::Code(matcher) = slot(program, config, "matcher") else {
        return None;
    };
    let entries: Vec<At> = match program.value(matcher) {
        Value::Code(list) if program.kind(list) == "array" => {
            let tree = &program.module(list.file)?.tree;
            tree.children(list.node)
                .map(|node| At {
                    file: list.file,
                    node,
                })
                .collect()
        }
        _ => vec![matcher],
    };
    entries.into_iter().map(|e| gate(program, e)).collect()
}

/// One entry: an address, or an object with the address under `source`.
fn gate(program: &Program<'_>, entry: At) -> Option<Gate> {
    let at = match program.value(entry) {
        Value::Code(object) if program.kind(object) == "object" => {
            match slot(program, object, "source") {
                Slot::Code(at) => at,
                _ => return None,
            }
        }
        _ => entry,
    };
    let texts = Reader::new(program).read(at);
    let [only] = texts.as_slice() else {
        return None;
    };
    plain(only).map(|source| gate_of(&source))
}

fn gate_of(source: &str) -> Gate {
    match left_out(source) {
        Some(except) => Gate {
            except,
            ..everything()
        },
        None => Gate {
            from: source_pattern(source).0,
            except: Vec::new(),
        },
    }
}

/// The starts that `/((?!api|_next/static|.*\\..*).*)` leaves out. A start with a sign in it is
/// passed over: the gate then takes more than it does.
fn left_out(source: &str) -> Option<Vec<String>> {
    let (names, _) = source.strip_prefix("/((?!")?.split_once(").*)")?;
    let is_plain = |name: &&str| {
        !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '/'))
    };
    if names.contains(['(', ')']) {
        return Some(Vec::new());
    }
    Some(
        names
            .split('|')
            .filter(is_plain)
            .map(str::to_string)
            .collect(),
    )
}
