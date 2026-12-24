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
        .filter(|(_, module)| may_answer(module))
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
/// not looked at.
fn may_answer(module: &Module<'_>) -> bool {
    let tree = &module.tree;
    let is_answer = |name: &str| matches!(name, "Response" | "NextResponse");
    let is_next = |text: &str| {
        let specifier = text.trim_matches(['"', '\'', '`']);
        specifier == "next" || specifier.starts_with("next/")
    };
    tree.damaged()
        || tree.subtree(tree.root()).any(|node| {
            let text = |field| tree.child(node, field).map_or("", |n| tree.text(n));
            match tree.kind(node) {
                "import_statement" | "export_statement" => tree
                    .child(node, "source")
                    .is_some_and(|s| !is_next(tree.text(s))),
                "new_expression" => is_answer(text("constructor")),
                "member_expression" => is_answer(text("object")) && text("property") != "next",
                "call_expression" => matches!(text("function"), "require" | "import" | "fetch"),
                _ => false,
            }
        })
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
