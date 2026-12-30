//! A client by the types that the code writes down, and the class of an object by its type.

use super::client::{given_back, is_maker, is_supabase, named, taken, trace, Client};
use super::clients::{Asked, Clients};
use super::context;
use super::typed;
use crate::client_server::syntax::module::{is_class, is_function, Binding, Origin, Param};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{plain_key, At, FileId, Value};

/// How many names of types are followed one after another.
const MAX_TYPES: usize = 4;

/// Whether the type at `at`, or the member of it that `path` leads to, is a client.
pub(super) fn of_type<'s>(
    program: &Clients<'_, 's>,
    at: At,
    path: &[&'s str],
    left: usize,
) -> Option<Client> {
    let left = left.checked_sub(1)?;
    let look = || type_at(program, at, path, left);
    match path {
        [] => program.once(Asked::Type(at, left), look),
        _ => look(),
    }
}

/// `{ from: (table: keyof Database["public"]["Tables"]) => any }`: the shape of a client, written by
/// hand, with the tables of the types that the platform generates.
fn is_like_a_client(program: &Clients<'_, '_>, at: At) -> bool {
    let Some(module) = program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    let mut members = tree.subtree(at.node).filter(|n| {
        matches!(tree.kind(*n), "property_signature" | "method_signature")
            && tree.child(*n, "name").map(|n| tree.text(n)) == Some("from")
    });
    let of_tables = members.any(|member| {
        let text = tree.text(member).replace('\'', "\"");
        text.contains("Database[\"public\"][\"Tables\"]")
    });
    // `{ from(table: string): any; rpc(name: string): any }`
    of_tables || (has_member(tree, at.node, "from") && has_member(tree, at.node, "rpc"))
}

/// Whether the type is a shape that the code writes itself, and no type of a package.
pub(super) fn is_by_hand(program: &Clients<'_, '_>, typed: At) -> bool {
    let mut at = typed;
    for _ in 0..MAX_TYPES {
        let Some(module) = program.module(at.file) else {
            return false;
        };
        let tree = &module.tree;
        let next = match tree.kind(at.node) {
            "type_annotation" | "parenthesized_type" => {
                let node = tree.children(at.node).next();
                node.map(|node| At { node, ..at })
            }
            "type_identifier" => context::declared(program, at),
            _ => return has_member(tree, at.node, "from"),
        };
        match next {
            Some(next) if next != at => at = next,
            _ => return false,
        }
    }
    false
}

/// Whether an object type itself names this member.
fn has_member(tree: &Syntax<'_>, of: NodeId, key: &str) -> bool {
    let mut members = tree.children(of).filter(|member| {
        matches!(
            tree.kind(*member),
            "property_signature" | "method_signature"
        )
    });
    members.any(|member| tree.child(member, "name").map(|n| tree.text(n)) == Some(key))
}

/// `import("./admin").supabase` in a type.
fn imported<'s>(program: &Clients<'_, 's>, at: At) -> Option<Value<'s>> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let call = tree.child(at.node, "object")?;
    let function = tree.child(call, "function")?;
    let first = *module.arguments(call).first()?;
    let is_import = tree.is(function, "import") && tree.is(first, "string");
    let file = is_import.then(|| program.import(at.file, plain_key(tree.text(first))))??;
    Some(program.exported(file, tree.text(tree.child(at.node, "property")?)))
}

/// `Context["supabase"]`, `Parameters<typeof build>[0]`
fn looked_up<'s>(
    program: &Clients<'_, 's>,
    at: At,
    path: &[&'s str],
    left: usize,
) -> Option<Client> {
    let tree = &program.module(at.file)?.tree;
    let here = |node| At { node, ..at };
    let mut parts = tree.children(at.node);
    let (of, key) = (parts.next()?, parts.next()?);
    let key = tree.text(key);
    if let Ok(index) = key.parse::<usize>() {
        if !tree.text(of).starts_with("Parameters") {
            return None;
        }
        let mut names = tree.subtree(of);
        let function = names.find(|n| tree.is(tree.parent(*n), "type_query"))?;
        let Value::Code(function) = program.value(here(function)) else {
            return None;
        };
        let there = &program.module(function.file)?.tree;
        let list = there.child(function.node, "parameters")?;
        let node = there.child(there.children(list).nth(index)?, "type")?;
        return of_type(program, At { node, ..function }, path, left);
    }
    let key = key.starts_with(['"', '\'']).then(|| plain_key(key))?;
    // `ReturnType<Session["getClient"]>`
    let class = class_at(program, here(of)).filter(|_| path.is_empty());
    if let Some(Value::Code(member)) = class.map(|c| program.member_of(Value::Instance(c), key)) {
        if is_function(program.kind(member)) {
            return given_back(program, member, left);
        }
    }
    let path: Vec<&'s str> = [key].into_iter().chain(path.iter().copied()).collect();
    of_type(program, here(of), &path, left)
}

/// Whether the type of a parameter says less than what the callers give: it is `any`, or a shape
/// that somebody wrote by hand with a `from` in it.
pub(super) fn leaves_open(program: &Clients<'_, '_>, file: FileId, param: &Param<'_>) -> bool {
    let Some((mut at, _)) = typed::type_of_param(program, file, param) else {
        return false;
    };
    for _ in 0..MAX_TYPES {
        let Some(module) = program.module(at.file) else {
            return false;
        };
        let tree = &module.tree;
        let next = match tree.kind(at.node) {
            "type_annotation" | "parenthesized_type" => {
                let node = tree.children(at.node).next();
                node.map(|node| At { node, ..at })
            }
            "type_identifier" => context::declared(program, at),
            _ => {
                return context::says_nothing(tree.text(at.node))
                    || has_member(tree, at.node, "from");
            }
        };
        match next {
            Some(next) => at = next,
            None => return false,
        }
    }
    false
}

/// The class of an object: by its type, or by what the code puts under its name.
pub(super) fn class_of<'s>(program: &Clients<'_, 's>, at: At, left: usize) -> Option<At> {
    let left = left.checked_sub(1)?;
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let node = module.bare(at.node);
    let here = |node| At { node, ..at };
    match program.value(here(node)) {
        Value::Instance(class) => return Some(class),
        Value::Param(file, param) => {
            let typed = typed::type_of_param(program, file, &param).map(|(at, _)| at);
            let typed = typed.or_else(|| context::type_handed_over(program, file, &param))?;
            return class_at(program, typed);
        }
        _ => {}
    }
    if tree.is(node, "call_expression") {
        let function = program.callee(here(node))?;
        let mut returns = program.returns(function).into_iter();
        let made = returns.find_map(|one| match program.value(one) {
            Value::Instance(class) => Some(class),
            _ => None,
        });
        return made.or_else(|| {
            let there = &program.module(function.file)?.tree;
            let node = there.child(function.node, "return_type")?;
            class_at(program, At { node, ..function })
        });
    }
    if !tree.is(node, "identifier") {
        return None;
    }
    let name = tree.text(node);
    program.once_class((at.file, name), || {
        let names = program.names(at.file)?;
        let mut given = names.given.get(name)?.iter();
        given.find_map(|one| {
            let by_type = one.typed.and_then(|typed| class_at(program, here(typed)));
            by_type.or_else(|| class_of(program, here(one.value.filter(|v| *v != node)?), left))
        })
    })
}

/// The class that a type names.
fn class_at(program: &Clients<'_, '_>, at: At) -> Option<At> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let mut names = tree.subtree(at.node);
    names.find_map(|node| {
        let name = tree.is(node, "type_identifier").then(|| tree.text(node))?;
        let class = match module.binding_of_file(name)? {
            Binding::Import {
                specifier,
                origin: Origin::Named(name),
            } => match program.exported(program.import(at.file, specifier)?, name) {
                Value::Code(class) => class,
                _ => return None,
            },
            Binding::Declared(node) => At { node: *node, ..at },
            _ => return None,
        };
        is_class(program.kind(class)).then_some(class)
    })
}

fn type_at<'s>(program: &Clients<'_, 's>, at: At, path: &[&'s str], left: usize) -> Option<Client> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let here = |node| At {
        file: at.file,
        node,
    };
    let (mut inside, mut only) = (at.node, true);
    while only && matches!(tree.kind(inside), "type_annotation" | "parenthesized_type") {
        let mut parts = tree.children(inside);
        let first = parts.next()?;
        only = parts.next().is_none();
        inside = first;
    }
    if tree.is(inside, "union_type") {
        let mut sides = tree.children(inside);
        return sides.find_map(|side| of_type(program, here(side), path, left));
    }
    if tree.is(inside, "lookup_type") {
        return looked_up(program, here(inside), path, left);
    }
    if let [key, rest @ ..] = path {
        let mut members = tree
            .subtree(at.node)
            .filter(|n| tree.is(*n, "property_signature"));
        let member = members.find(|n| {
            let name = tree.child(*n, "name");
            name.is_some_and(|name| plain_key(tree.text(name)) == *key)
        });
        if let Some(typed) = member.and_then(|m| tree.child(m, "type")) {
            return of_type(program, here(typed), rest, left);
        }
    }
    if path.is_empty() && is_like_a_client(program, at) {
        return Some(Client::of_default());
    }
    let mut looked_up_in = Vec::new();
    tree.subtree(at.node).find_map(|node| {
        let kind = tree.kind(node);
        // `ReturnType<Session["getClient"]>`: its parts are no types of their own.
        if looked_up_in.iter().any(|one| tree.holds(*one, node)) {
            return None;
        }
        if kind == "lookup_type" {
            looked_up_in.push(node);
            // `Database["public"]["Tables"]["orders"]["Row"]` leads through the generated types,
            // and a row is no client.
            let of = tree.child(tree.parent(tree.parent(node)), "name");
            let of = of.map_or("", |name| tree.text(name));
            let is_kept = matches!(of, "Awaited" | "NonNullable" | "Promise" | "ReturnType");
            return is_kept.then(|| looked_up(program, here(node), path, left))?;
        }
        // `typeof getClient`, also as `typeof getClient<Schema>`
        let up = tree.parent(node);
        let with_type = tree.is(up, "instantiation_expression");
        let up = if with_type { tree.parent(up) } else { up };
        let is_asked = tree.is(up, "type_query");
        let is_value = matches!(kind, "identifier" | "member_expression") && is_asked;
        if kind != "type_identifier" && !is_value {
            return None;
        }
        let name = tree.text(node);
        if is_asked {
            // `ReturnType<typeof createClient>`, `typeof supabase`
            let asked = imported(program, here(node)).unwrap_or_else(|| program.value(here(node)));
            return match asked {
                Value::Code(made) if is_function(program.kind(made)) => {
                    match path {
                        [] => given_back(program, made, left),
                        // `Awaited<ReturnType<typeof createContext>>`, and its member `supabase`
                        _ => program.returns(made).into_iter().find_map(|one| {
                            match program.value(one) {
                                Value::Code(object) if program.kind(object) == "object" => {
                                    taken(program, object, path, left)
                                }
                                _ => None,
                            }
                        }),
                    }
                }
                made if is_maker(&made) => Some(Client::of_default()),
                Value::Code(made) if made.file != at.file => trace(program, made, left),
                _ => named(program, here(node), left),
            };
        }
        if let Some(Binding::Import { specifier, origin }) = module.binding_of_file(name) {
            if is_supabase(specifier) {
                let is_client = matches!(origin, Origin::Named(n) if n.ends_with("Client"));
                return (is_client && path.is_empty()).then(Client::of_default);
            }
        }
        let declared = context::declared(program, here(node))?;
        (declared != at).then(|| of_type(program, declared, path, left))?
    })
}
