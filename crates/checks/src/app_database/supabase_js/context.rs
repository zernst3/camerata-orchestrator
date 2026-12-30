//! Clients that come from around a function: a parameter whose type stands where the function is
//! handed over, and what a context of React or a store holds.

use super::callers::given;
use super::client::{given_back, of_type, trace, Client};
use super::clients::Clients;
use super::typed;
use crate::client_server::syntax::module::{is_function, Binding, Origin, Param};
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};

/// Types and names that are followed to find one function type.
const MAX_TYPES: usize = 6;

/// How deep a function may stand in the object that a call gets.
const MAX_KEYS: usize = 4;

/// The parameter of a function that says no type itself.
pub(super) fn parameter<'s>(
    program: &Clients<'_, 's>,
    file: FileId,
    param: &Param<'s>,
    left: usize,
) -> Option<Client> {
    handed_over(program, file, param, left).or_else(|| by_callers(program, file, param, left))
}

/// By the type of the place where the function stands: `withAuth((user, supabase) => ...)`,
/// `define({ run(ctx) { ... } })`, `const store: Store = { load(client) { ... } }`.
fn handed_over<'s>(
    program: &Clients<'_, 's>,
    file: FileId,
    param: &Param<'s>,
    left: usize,
) -> Option<Client> {
    let module = program.module(file)?;
    let tree = &module.tree;
    let here = |node| At { file, node };
    let mut keys: Vec<&str> = Vec::new();
    let mut node = param.function;
    for _ in 0..MAX_KEYS {
        let up = tree.parent(node);
        let member = match tree.kind(up) {
            "pair" => up,
            "object" if tree.is(node, "method_definition") => node,
            "parenthesized_expression" | "satisfies_expression" | "as_expression" => {
                node = up;
                continue;
            }
            _ => break,
        };
        let key = tree.child(member, "key").or(tree.child(member, "name"))?;
        keys.insert(0, plain_key(tree.text(key)));
        node = tree.parent(member);
        if !tree.is(node, "object") {
            node = tree.parent(node);
        }
    }
    let up = tree.parent(node);
    match tree.kind(up) {
        "arguments" => {
            let index = module
                .arguments(tree.parent(up))
                .iter()
                .position(|a| *a == node)?;
            // `createClient().then(supabase => ...)`
            let called = module.bare(tree.child(tree.parent(up), "function")?);
            let is_then = tree.child(called, "property").map(|p| tree.text(p)) == Some("then");
            if is_then && keys.is_empty() && index == 0 && param.index == 0 && param.path.is_empty()
            {
                let before = here(tree.child(called, "object")?);
                return trace(program, before, left.checked_sub(1)?);
            }
            let function = program.callee(here(tree.parent(up)))?;
            let there = program.module(function.file)?;
            let list = there.tree.child(function.node, "parameters")?;
            let taken = there.tree.children(list).nth(index)?;
            let at = |node| At {
                file: function.file,
                node,
            };
            let typed = there.tree.child(taken, "type").map(at);
            let by_type = typed.and_then(|typed| {
                let of = function_type(program, typed, &keys, param.index, MAX_TYPES)?;
                of_type(program, of, &param.path, left)
            });
            by_type.or_else(|| {
                keys.is_empty()
                    .then(|| given_to(program, function, index, param, left))?
            })
        }
        "variable_declarator" => {
            let typed = here(tree.child(up, "type")?);
            let of = function_type(program, typed, &keys, param.index, MAX_TYPES)?;
            of_type(program, of, &param.path, left)
        }
        _ => None,
    }
}

/// The type of a parameter by the function that takes this one: `withSession(async (session) => ...)`
/// with `body: (session: Session) => Promise<void>`.
pub(super) fn type_handed_over(
    program: &Clients<'_, '_>,
    file: FileId,
    param: &Param<'_>,
) -> Option<At> {
    let module = program.module(file)?;
    let tree = &module.tree;
    let up = tree.parent(param.function);
    if !tree.is(up, "arguments") || !param.path.is_empty() {
        return None;
    }
    let call = tree.parent(up);
    let mut given = module.arguments(call).into_iter();
    let index = given.position(|one| one == param.function)?;
    let function = program.callee(At { file, node: call })?;
    let there = &program.module(function.file)?.tree;
    let list = there.child(function.node, "parameters")?;
    let node = there.child(there.children(list).nth(index)?, "type")?;
    function_type(
        program,
        At { node, ..function },
        &[],
        param.index,
        MAX_TYPES,
    )
}

/// What the calls of a function without types give it: `clean(supabase, "orders")`.
pub(super) fn by_callers<'s>(
    program: &Clients<'_, 's>,
    file: FileId,
    param: &Param<'s>,
    left: usize,
) -> Option<Client> {
    let left = left.checked_sub(1)?;
    let tree = &program.module(file)?.tree;
    // It has no name to call it by.
    if tree.is(tree.parent(param.function), "arguments") {
        return None;
    }
    let function = At {
        file,
        node: param.function,
    };
    let asked = (function, param.index, param.path.clone());
    program.once_given(asked, || {
        let given = given(program, file, param).into_iter();
        Client::one_of(given.filter_map(|at| trace(program, at, left)))
    })
}

/// Whether a type leaves open what the value is.
pub(super) fn says_nothing(typed: &str) -> bool {
    let mut words = typed.split(|c: char| !c.is_alphanumeric());
    words.any(|word| matches!(word, "any" | "unknown"))
}

/// What a function gives back that stands in a parameter: `options.getClient()`, by its type or by
/// what the callers put there.
pub(super) fn called<'s>(
    program: &Clients<'_, 's>,
    file: FileId,
    param: &Param<'s>,
    left: usize,
) -> Option<Client> {
    let left = left.checked_sub(1)?;
    let back = typed::type_of_param(program, file, param).and_then(|(mut at, _)| {
        for _ in 0..MAX_TYPES {
            let tree = &program.module(at.file)?.tree;
            let here = |node| At { node, ..at };
            at = match tree.kind(at.node) {
                "type_annotation" | "parenthesized_type" => here(tree.children(at.node).next()?),
                "type_identifier" => declared(program, at)?,
                "function_type" => return Some(here(tree.child(at.node, "return_type")?)),
                _ => return None,
            };
        }
        None
    });
    let by_type = back.and_then(|back| match says_nothing(program.text(back)) {
        true => by_key(program, param, left),
        false => of_type(program, back, &[], left),
    });
    by_type.or_else(|| {
        let mut given = given(program, file, param).into_iter();
        given.find_map(|at| {
            let mut value = program.value(either(program, at));
            // `const makeClient = clientFactory(settings)`
            if let Value::Code(call) = &value {
                if program.kind(*call) == "call_expression" {
                    let made = program.returns(program.callee(*call)?);
                    value = program.value(*made.first()?);
                }
            }
            match value {
                Value::Code(made) if is_function(program.kind(made)) => {
                    given_back(program, made, left)
                }
                Value::Param(file, param) => called(program, file, &param, left),
                _ => None,
            }
        })
    })
}

/// What the code gives everywhere under the name of a function that a parameter has,
/// `{ createUserClient: clientFactory(settings) }`: it counts when all that is shown is one client.
fn by_key<'s>(program: &Clients<'_, 's>, param: &Param<'s>, left: usize) -> Option<Client> {
    let key = *param.path.last()?;
    let left = left.checked_sub(1)?;
    program.once_named(key, || {
        by_signature(program, key, left).or_else(|| by_value(program, key, left))
    })
}

/// `createUserClient: (token: string) => SupabaseClient` in a type. The others may leave open what
/// it gives back, and may not say anything else.
fn by_signature<'s>(program: &Clients<'_, 's>, key: &'s str, left: usize) -> Option<Client> {
    let mut found: Option<Client> = None;
    for (file, module) in program.files() {
        let tree = &module.tree;
        let text = tree.text(tree.root());
        if !text.contains("Client") || !text.contains(key) {
            continue;
        }
        for node in tree.subtree(tree.root()) {
            let is_it = tree.is(node, "property_signature")
                && tree
                    .child(node, "name")
                    .is_some_and(|name| plain_key(tree.text(name)) == key);
            if !is_it {
                continue;
            }
            let typed = tree
                .child(node, "type")
                .and_then(|t| tree.children(t).next());
            let typed = typed.filter(|t| tree.is(*t, "function_type"));
            let Some(back) = typed.and_then(|t| tree.child(t, "return_type")) else {
                continue;
            };
            if says_nothing(tree.text(back)) {
                continue;
            }
            let one = of_type(program, At { file, node: back }, &[], left)?;
            if found.as_ref().is_some_and(|known| *known != one) {
                return None;
            }
            found = Some(one);
        }
    }
    found
}

fn by_value<'s>(program: &Clients<'_, 's>, key: &'s str, left: usize) -> Option<Client> {
    let mut found: Option<Client> = None;
    for file in program.files_with(key) {
        let Some(module) = program.module(*file) else {
            continue;
        };
        for node in module.given_as(key) {
            let node = module.tree.child(*node, "value").unwrap_or(*node);
            let mut value = program.value(At { file: *file, node });
            if let Value::Code(call) = &value {
                if program.kind(*call) == "call_expression" {
                    let made = program.callee(*call).map(|made| program.returns(made));
                    let Some(first) = made.and_then(|made| made.first().copied()) else {
                        continue;
                    };
                    value = program.value(first);
                }
            }
            let Value::Code(made) = value else {
                continue;
            };
            if !is_function(program.kind(made)) {
                continue;
            }
            // Another function of this name gives something else.
            let one = given_back(program, made, left)?;
            if found.as_ref().is_some_and(|known| *known != one) {
                return None;
            }
            found = Some(one);
        }
    }
    found
}

/// The first side of `options.getClient ?? standIn`.
fn either(program: &Program<'_>, at: At) -> At {
    let at = match program.value(at) {
        Value::Code(value) => value,
        _ => at,
    };
    let Some(module) = program.module(at.file) else {
        return at;
    };
    let node = module.bare(at.node);
    let side = match module.tree.kind(node) {
        "binary_expression" => module.tree.child(node, "left"),
        "ternary_expression" => module.tree.child(node, "consequence"),
        _ => None,
    };
    side.map_or(at, |node| At { node, ..at })
}

/// What the code puts under a name for a later handler: `c.set("supabase", client)`.
pub(super) fn put_in(program: &Clients<'_, '_>, key: &str, left: usize) -> Option<Client> {
    let left = left.checked_sub(1)?;
    let files = program.files_with("set").iter();
    let given = files.flat_map(|file| {
        let module = program.module(*file);
        let sets = module.into_iter().flat_map(|m| {
            let calls = m
                .members_called("set")
                .iter()
                .map(|member| m.tree.parent(*member));
            calls.filter_map(|call| match m.arguments(call).as_slice() {
                [name, value] if m.tree.text(*name).trim_matches(['"', '\'', '`']) == key => {
                    Some(*value)
                }
                _ => None,
            })
        });
        sets.map(|node| At { file: *file, node })
    });
    Client::one_of(given.filter_map(|at| trace(program, at, left)))
}

/// What the function that gets a handler gives it: `handler(user, supabase)`.
fn given_to<'s>(
    program: &Clients<'_, 's>,
    function: At,
    index: usize,
    param: &Param<'s>,
    left: usize,
) -> Option<Client> {
    let left = left.checked_sub(1)?;
    let module = program.module(function.file)?;
    let tree = &module.tree;
    let list = tree.child(function.node, "parameters")?;
    let handler = tree.children(list).nth(index)?;
    let handler = tree.child(handler, "pattern").unwrap_or(handler);
    let name = tree.is(handler, "identifier").then(|| tree.text(handler))?;
    if !param.path.is_empty() {
        return None;
    }
    let calls = tree.subtree(function.node).filter(|node| {
        tree.is(*node, "call_expression")
            && tree.child(*node, "function").is_some_and(|f| {
                tree.text(f) == name
                    && matches!(
                        module.binding(name, f),
                        Some(Binding::Param(p)) if p.function == function.node
                    )
            })
    });
    let given = calls.filter_map(|call| module.arguments(call).get(param.index).copied());
    let given = given.map(|node| At {
        file: function.file,
        node,
    });
    Client::one_of(given.filter_map(|at| trace(program, at, left)))
}

/// The type of the parameter `index` in the function type at `at`, or in the one that its member
/// `keys` has.
fn function_type(
    program: &Clients<'_, '_>,
    at: At,
    keys: &[&str],
    index: usize,
    left: usize,
) -> Option<At> {
    let left = left.checked_sub(1)?;
    let tree = &program.module(at.file)?.tree;
    let here = |node| At {
        file: at.file,
        node,
    };
    let parameter = |node| {
        let list = tree.child(node, "parameters")?;
        let one = tree.children(list).nth(index)?;
        Some(here(tree.child(one, "type")?))
    };
    if let [key, rest @ ..] = keys {
        let member = tree.subtree(at.node).find(|node| {
            matches!(tree.kind(*node), "property_signature" | "method_signature")
                && tree
                    .child(*node, "name")
                    .is_some_and(|name| plain_key(tree.text(name)) == *key)
        });
        if let Some(member) = member {
            if tree.is(member, "method_signature") {
                return rest.is_empty().then(|| parameter(member))?;
            }
            return function_type(
                program,
                here(tree.child(member, "type")?),
                rest,
                index,
                left,
            );
        }
    } else if let Some(own) = tree
        .subtree(at.node)
        .find(|node| tree.is(*node, "function_type"))
    {
        return parameter(own);
    }
    let names = tree.subtree(at.node);
    let mut names = names.filter(|node| tree.is(*node, "type_identifier"));
    names.find_map(|name| {
        let declared = declared(program, here(name))?;
        (declared != at).then(|| function_type(program, declared, keys, index, left))?
    })
}

/// What the type with the name at `at` is, in the file that declares it.
pub(super) fn declared(program: &Clients<'_, '_>, at: At) -> Option<At> {
    let module = program.module(at.file)?;
    let name = module.tree.text(at.node);
    let (mut file, mut name) = match module.binding_of_file(name) {
        Some(Binding::Import {
            specifier,
            origin: Origin::Named(name),
        }) => (program.import(at.file, specifier)?, *name),
        _ => (at.file, name),
    };
    for _ in 0..MAX_TYPES {
        if let Some(node) = program.names(file)?.types.get(name) {
            return Some(At { file, node: *node });
        }
        (file, name) = program.given_on(file, name)?;
    }
    None
}

/// What a context or a store gives: `useContext(ShopContext)`, `useStore(store)`, by the type that
/// it was made with, `createContext<Shop | null>(null)`, or by its first value.
pub(super) fn held<'s>(
    program: &Clients<'_, 's>,
    call: At,
    path: &[&'s str],
    left: usize,
) -> Option<Client> {
    let left = left.checked_sub(1)?;
    let module = program.module(call.file)?;
    let tree = &module.tree;
    let here = |node| At {
        file: call.file,
        node,
    };
    let function = module.bare(tree.child(call.node, "function")?);
    let name = tree.text(function).rsplit('.').next()?;
    if !matches!(
        name,
        "useContext" | "use" | "useStore" | "createContext" | "createStore" | "create"
    ) {
        return None;
    }
    if matches!(program.value(here(function)), Value::Code(f) if is_function(program.kind(f))) {
        return None;
    }
    if let Some(typed) = tree.child(call.node, "type_arguments") {
        return of_type(program, here(typed), path, left);
    }
    let first = module.arguments(call.node).first().copied()?;
    let first = here(module.bare(first));
    // Its declaration, and not its value: `let store = useContext(Shop); if (!store) store = ...`
    let made = match program.value(first) {
        Value::Code(made) if made != first => made,
        _ => {
            let Some(Binding::Value(value)) = module.binding(tree.text(first.node), first.node)
            else {
                let names = program.names(call.file)?;
                let given = names.given.get(tree.text(first.node))?;
                let made = given.iter().find_map(|one| one.value)?;
                return held(program, here(module.bare(made)), path, left);
            };
            here(module.bare(*value))
        }
    };
    match program.kind(made) {
        "call_expression" => held(program, made, path, left),
        _ => None,
    }
}
