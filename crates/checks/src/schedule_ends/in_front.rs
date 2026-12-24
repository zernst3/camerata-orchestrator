//! `middleware.ts` and `proxy.ts` of Next.js: which addresses they get, and whether they only hand
//! requests on. What they do with a schedule is not followed: a check of the sign-in may let it
//! through by its key, and the code rarely shows that.

use super::form::{Front, Gate};
use super::vercel::source_pattern;
use crate::client_server::app::slot::{slot, Slot};
use crate::client_server::server::next::stands_in_front;
use crate::client_server::server::packages::below;
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId, Program, Value};
use crate::client_server::text::{plain, Reader};
use crate::client_server::Place;

pub(super) fn read(files: &[(String, String)], folder: &str) -> Vec<Front> {
    let (program, unread) = Program::read(files, |path| {
        below(path, folder).is_some_and(|inner| {
            let inner = inner.strip_prefix("src/").unwrap_or(inner);
            !inner.contains('/') && stands_in_front(inner)
        })
    });
    let mut found: Vec<Front> = program
        .files()
        .filter(|(file, module)| may_answer(&program, *file, module))
        .map(|(file, _)| Front {
            gates: gates(&program, file).unwrap_or_else(|| vec![everything()]),
            place: Place::top(program.path(file)),
        })
        .collect();
    let hidden = unread
        .keys()
        .filter(|p| !found.iter().any(|f| f.place.file == **p));
    let hidden: Vec<Front> = hidden
        .map(|path| Front {
            gates: vec![everything()],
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
    let source = plain(only)?;
    if let Some(except) = left_out(&source) {
        return Some(Gate {
            except,
            ..everything()
        });
    }
    Some(Gate {
        from: source_pattern(&source).0,
        except: Vec::new(),
    })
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
