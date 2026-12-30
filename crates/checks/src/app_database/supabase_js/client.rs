//! Whether an expression is a client of Supabase. It is followed to the package that makes it:
//! through names, imports, functions that give one back, hooks, fields of a class and the types of
//! parameters. A name alone (`supabase`) proves nothing.

use camerata_api_types::app_database::DEFAULT_SCHEMA;

use super::by_framework;
use super::clients::{Asked, Clients};
use super::context;
use crate::client_server::syntax::module::{is_class, is_function, Binding, Module, Origin, Param};
use crate::client_server::syntax::{plain_key, At, FileId, Outside, Program, Value};
use crate::client_server::text::{plain, Reader};

/// A client of Supabase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Client {
    /// The schema its names stand in. `None` when the code does not show it.
    pub(super) schema: Option<String>,
    /// The call that makes it. `None` when the code shows only its type, or more than one call.
    pub(super) made_at: Option<At>,
}

impl Client {
    fn of_default() -> Self {
        Client {
            schema: Some(DEFAULT_SCHEMA.to_string()),
            made_at: None,
        }
    }

    /// The client that is one of these.
    pub(super) fn one_of(all: impl IntoIterator<Item = Client>) -> Option<Client> {
        let mut all = all.into_iter();
        let mut one = all.next()?;
        for other in all {
            if one.schema != other.schema {
                one.schema = None;
            }
            if one.made_at != other.made_at {
                one.made_at = None;
            }
        }
        Some(one)
    }
}

/// Names, functions and types followed from one expression.
const MAX_STEPS: usize = 12;

/// Whether an import comes from one of the packages of Supabase, under any registry:
/// `@supabase/ssr`, `npm:@supabase/supabase-js@2`, `https://esm.sh/@supabase/supabase-js`.
pub(super) fn is_supabase(specifier: &str) -> bool {
    specifier.contains("@supabase/")
        || specifier.starts_with("#supabase/")
        || specifier == "@nuxtjs/supabase"
        // The names that an import map of Deno gives it most often.
        || matches!(specifier, "supabase" | "supabase-js")
}

fn makes_a_client(name: &str) -> bool {
    let is_named = matches!(
        name,
        "SupabaseClient"
            | "PostgrestClient"
            | "useSupabaseClient"
            | "serverSupabaseClient"
            | "serverSupabaseServiceRole"
    );
    is_named || (name.starts_with("create") && name.contains("Client"))
}

/// Whether calling this gives a client.
pub(super) fn is_maker(value: &Value<'_>) -> bool {
    match value {
        Value::Outside(outside) => is_maker_of(outside),
        // Nuxt brings it without an import, and a page may load the package from a script.
        Value::Global(path) => {
            path == &["useSupabaseClient"]
                || matches!(path.as_slice(), [.., "supabase", name] if makes_a_client(name))
        }
        _ => false,
    }
}

fn is_maker_of(outside: &Outside<'_>) -> bool {
    is_supabase(outside.specifier) && outside.path.last().is_some_and(|n| makes_a_client(n))
}

/// The client that the expression at `at` is, if it is one.
pub(super) fn client(clients: &Clients<'_, '_>, at: At) -> Option<Client> {
    trace(clients, at, MAX_STEPS).or_else(|| by_framework::handed(clients, at, MAX_STEPS))
}

pub(super) fn trace(program: &Clients<'_, '_>, at: At, left: usize) -> Option<Client> {
    let left = left.checked_sub(1)?;
    program.once(Asked::Value(at, left), || traced(program, at, left))
}

fn traced<'s>(program: &Clients<'_, 's>, at: At, left: usize) -> Option<Client> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let node = module.bare(at.node);
    let here = |node| At {
        file: at.file,
        node,
    };
    let either = |sides: &[&str]| {
        let sides = sides.iter().filter_map(|field| tree.child(node, field));
        Client::one_of(sides.filter_map(|side| trace(program, here(side), left)))
    };
    // `makeClient(token) as SupabaseClient`
    if tree.is(at.node, "as_expression") {
        let made = trace(program, here(node), left);
        return made.or_else(|| {
            let typed = tree.children(at.node).nth(1)?;
            of_type(program, here(typed), &[], left)
        });
    }
    match tree.kind(node) {
        "call_expression" => called(program, here(node), left),
        "new_expression" => {
            let maker = tree.child(node, "constructor")?;
            if tree.is(maker, "identifier") && tree.text(maker) == "Proxy" {
                // `new Proxy({} as ReturnType<typeof getClient>, ...)` is what its first value is.
                let first = *module.arguments(node).first()?;
                let typed = tree
                    .is(first, "as_expression")
                    .then(|| tree.children(first).last());
                return match typed.flatten() {
                    Some(typed) => of_type(program, here(typed), &[], left),
                    None => trace(program, here(first), left),
                };
            }
            let maker = program.value(here(maker));
            is_maker(&maker).then(|| made_with(program, module, here(node)))
        }
        "identifier" | "shorthand_property_identifier" => named(program, here(node), left),
        "member_expression" => member(program, here(node), left),
        "ternary_expression" => either(&["consequence", "alternative"]),
        "binary_expression" => either(&["left", "right"]),
        "assignment_expression" | "augmented_assignment_expression" => either(&["right"]),
        "arrow_function" | "function_expression" | "function_declaration" | "method_definition" => {
            None
        }
        _ => None,
    }
}

fn called<'s>(program: &Clients<'_, 's>, call: At, left: usize) -> Option<Client> {
    let module = program.module(call.file)?;
    let tree = &module.tree;
    let here = |node| At {
        file: call.file,
        node,
    };
    let function = module.bare(tree.child(call.node, "function")?);
    let arguments = module.arguments(call.node);
    if tree.is(function, "member_expression")
        && tree.child(function, "property").map(|p| tree.text(p)) == Some("schema")
    {
        // `supabase.schema("billing")`
        let client = trace(program, here(tree.child(function, "object")?), left)?;
        let schema = arguments.first().and_then(|a| text(program, here(*a)));
        return Some(Client { schema, ..client });
    }
    match program.value(here(function)) {
        made if is_maker(&made) => return Some(made_with(program, module, call)),
        Value::Outside(outside) if outside.specifier == "react" => {
            // `useMemo(() => createClient(), [])`, `useState(createClient)`, `cache(...)`
            let first = here(*arguments.first()?);
            return match program.value(first) {
                Value::Code(made) if is_function(program.kind(made)) => {
                    given_back(program, made, left)
                }
                made if is_maker(&made) => Some(Client::of_default()),
                _ => trace(program, first, left),
            };
        }
        Value::Code(made) if is_function(program.kind(made)) => {
            return given_back(program, made, left);
        }
        // `deps.getClient()` with `deps: { getClient: () => SupabaseClient }`
        Value::Param(file, param) => {
            let made = context::called(program, file, &param, left);
            if made.is_some() {
                return made;
            }
        }
        // `const getClient = cache(async () => createClient())`
        Value::Code(inner) if inner != call && program.kind(inner) == "call_expression" => {
            return called(program, inner, left.checked_sub(1)?);
        }
        _ => {}
    }
    // `c.get("supabase")` after `c.set("supabase", client)`
    let of = tree.child(function, "property").map(|p| tree.text(p));
    match (of, arguments.as_slice()) {
        (Some("get"), [key]) if tree.is(*key, "string") => {
            let key = tree.text(*key).trim_matches(['"', '\'', '`']);
            context::put_in(program, key, left)
        }
        _ => None,
    }
}

/// The client that a function gives back.
pub(super) fn given_back(program: &Clients<'_, '_>, function: At, left: usize) -> Option<Client> {
    let returns = program.returns(function).into_iter();
    Client::one_of(returns.filter_map(|one| trace(program, one, left)))
}

/// A client with the schema of its options: `createClient(url, key, { db: { schema: "billing" } })`.
fn made_with(program: &Clients<'_, '_>, module: &Module<'_>, call: At) -> Client {
    let mut schema = Some(DEFAULT_SCHEMA.to_string());
    for argument in module.arguments(call.node) {
        let options = program.value(At {
            file: call.file,
            node: argument,
        });
        if !matches!(&options, Value::Code(at) if program.kind(*at) == "object") {
            continue;
        }
        for keys in [&["db", "schema"][..], &["options", "db", "schema"]] {
            let mut value = options.clone();
            for key in keys {
                if !matches!(value, Value::Absent) {
                    value = program.member_of(value, key);
                }
            }
            match value {
                Value::Absent => {}
                // `{ ...options, auth }`, where no options in the whole code name a schema.
                _ if !program.names_a_schema() => {}
                Value::Code(at) => schema = text(program, at),
                _ => schema = None,
            }
        }
    }
    Client {
        schema,
        made_at: Some(call),
    }
}

pub(super) fn text(program: &Program<'_>, at: At) -> Option<String> {
    let texts = Reader::new(program).read(at);
    match texts.as_slice() {
        [only] => plain(only),
        _ => None,
    }
}

fn named<'s>(program: &Clients<'_, 's>, at: At, left: usize) -> Option<Client> {
    let module = program.module(at.file)?;
    let name = module.tree.text(at.node);
    match module.binding(name, at.node) {
        Some(Binding::Value(value)) => {
            let value = At {
                file: at.file,
                node: *value,
            };
            trace(program, value, left).or_else(|| given_in(program, at.file, name, left))
        }
        Some(Binding::Taken { from, path }) => {
            let from = At {
                file: at.file,
                node: *from,
            };
            taken(program, from, path, left)
        }
        Some(Binding::Param(param)) => parameter(program, at.file, param, left),
        Some(Binding::Import { specifier, origin }) => match program.value(at) {
            Value::Code(value) if value != at => trace(program, value, left),
            _ => {
                let file = program.import(at.file, specifier)?;
                let name = match origin {
                    Origin::Named(name) => name,
                    _ => return None,
                };
                given_in(program, file, name, left)
            }
        },
        _ => given_in(program, at.file, name, left),
    }
}

/// The client that a name of the file is given somewhere, when its declaration does not show it:
/// `let client: SupabaseClient; client = createClient()`, `const [supabase] = useState(...)`.
fn given_in<'s>(
    program: &Clients<'_, 's>,
    file: FileId,
    name: &'s str,
    left: usize,
) -> Option<Client> {
    program.once(Asked::Name(file, name, left), || {
        let names = program.names(file)?;
        let given = names.given.get(name)?.iter().filter_map(|one| {
            // What makes it says more than its type.
            let here = |node| At { file, node };
            let made = one.value.and_then(|v| trace(program, here(v), left));
            made.or_else(|| of_type(program, here(one.typed?), &[], left))
        });
        Client::one_of(given)
    })
}

/// `const { supabase } = useSession()`, `const { data: { client } } = ...`
fn taken<'s>(program: &Clients<'_, 's>, from: At, path: &[&'s str], left: usize) -> Option<Client> {
    let left = left.checked_sub(1)?;
    let mut value = program.value(from);
    let at = match &value {
        Value::Code(at) => *at,
        // `import * as lib from "./lib"; const { db } = lib;`
        Value::Module(_) => {
            for key in path {
                value = program.member_of(value, key);
            }
            let Value::Code(found) = value else {
                return None;
            };
            return trace(program, found, left);
        }
        Value::Param(file, param) => {
            let mut param = param.clone();
            param.path.extend(path);
            return parameter(program, *file, &param, left);
        }
        _ => return None,
    };
    if program.kind(at) == "call_expression" {
        if let Some(held) = context::held(program, at, path, left) {
            return Some(held);
        }
        let function = program.callee(at)?;
        let mut returns = program.returns(function).into_iter();
        let mut own = returns.find_map(|one| match program.value(one) {
            Value::Code(object) if program.kind(object) == "object" => {
                taken(program, object, path, left)
            }
            _ => None,
        });
        if own.is_none() {
            // `return useContext(Shop)`, `return useStore(store)`
            let mut returns = program.returns(function).into_iter();
            own = returns.find_map(|one| {
                let module = program.module(one.file)?;
                let node = module.bare(one.node);
                context_of(program, At { node, ..one }, path, left)
            });
        }
        if own.is_none() {
            let module = program.module(function.file)?;
            let typed = module.tree.child(function.node, "return_type");
            let typed = typed.map(|node| At {
                file: function.file,
                node,
            });
            own = typed.and_then(|t| of_type(program, t, path, left));
        }
        return own;
    }
    for key in path {
        value = program.member_of(value, key);
    }
    match value {
        Value::Code(found) if found != at => trace(program, found, left),
        _ => None,
    }
}

/// What a function gives back that keeps it in a context, also under a name of its own.
fn context_of<'s>(
    program: &Clients<'_, 's>,
    given: At,
    path: &[&'s str],
    left: usize,
) -> Option<Client> {
    match program.kind(given) {
        "call_expression" | "identifier" => taken(program, given, path, left),
        _ => None,
    }
}

fn member<'s>(program: &Clients<'_, 's>, at: At, left: usize) -> Option<Client> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let here = |node| At {
        file: at.file,
        node,
    };
    let key = tree.text(tree.child(at.node, "property")?);
    let object = module.bare(tree.child(at.node, "object")?);
    match program.value(at) {
        Value::Code(value) if value != at => return trace(program, value, left),
        Value::Param(file, param) => return parameter(program, file, &param, left),
        _ => {}
    }
    if tree.is(object, "this") {
        let written = program.field_value(at);
        return written
            .and_then(|value| trace(program, value, left))
            .or_else(|| field(program, program.class_of(at)?, key, left));
    }
    match program.value(here(object)) {
        Value::Instance(class) => field(program, class, key, left),
        Value::Param(file, param) => {
            let mut param: Param<'s> = param;
            param.path.push(key);
            parameter(program, file, &param, left)
        }
        Value::Code(value) => taken(program, value, &[key], left),
        _ => None,
    }
}

/// A field of a class by its type: `private supabase: SupabaseClient`, also as a parameter of the
/// constructor.
fn field(program: &Clients<'_, '_>, class: At, key: &str, left: usize) -> Option<Client> {
    let module = program.module(class.file)?;
    let tree = &module.tree;
    let nodes = tree.subtree_without(class.node, is_class);
    let mut typed = nodes.filter(|n| {
        let name = match tree.kind(*n) {
            "public_field_definition" | "field_definition" => tree.child(*n, "name"),
            "required_parameter" => tree.child(*n, "pattern"),
            _ => None,
        };
        name.is_some_and(|name| tree.text(name) == key)
    });
    let own = typed.find_map(|node| {
        let here = |node| At {
            file: class.file,
            node,
        };
        let by_type = tree.child(node, "type").map(here);
        by_type
            .and_then(|t| of_type(program, t, &[], left))
            .or_else(|| trace(program, here(tree.child(node, "value")?), left))
    });
    // `class Orders extends Service`, where the service keeps the client
    own.or_else(|| {
        field(
            program,
            program.base_class(class)?,
            key,
            left.checked_sub(1)?,
        )
    })
}

/// A parameter by its type: `(supabase: SupabaseClient)`, `({ supabase }: Context)`.
fn parameter<'s>(
    program: &Clients<'_, 's>,
    file: FileId,
    param: &Param<'s>,
    left: usize,
) -> Option<Client> {
    let module = program.module(file)?;
    let tree = &module.tree;
    let list = tree.child(param.function, "parameters")?;
    let one = tree.children(list).nth(param.index)?;
    match tree.child(one, "type") {
        Some(node) => {
            let by_type = of_type(program, At { file, node }, &param.path, left);
            let is_open = context::says_nothing(tree.text(node));
            by_type.or_else(|| is_open.then(|| context::by_callers(program, file, param, left))?)
        }
        None => context::parameter(program, file, param, left),
    }
}

/// Whether the type at `at`, or the member of it that `path` leads to, is a client.
pub(super) fn of_type(
    program: &Clients<'_, '_>,
    at: At,
    path: &[&str],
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
    members.any(|member| {
        let text = tree.text(member).replace('\'', "\"");
        text.contains("Database[\"public\"][\"Tables\"]")
    })
}

fn type_at(program: &Clients<'_, '_>, at: At, path: &[&str], left: usize) -> Option<Client> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let here = |node| At {
        file: at.file,
        node,
    };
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
    tree.subtree(at.node).find_map(|node| {
        let kind = tree.kind(node);
        // `typeof getClient`, also as `typeof getClient<Schema>`
        let up = tree.parent(node);
        let with_type = tree.is(up, "instantiation_expression");
        let up = if with_type { tree.parent(up) } else { up };
        let is_asked = tree.is(up, "type_query");
        if kind != "type_identifier" && !(kind == "identifier" && is_asked) {
            return None;
        }
        let name = tree.text(node);
        if is_asked {
            // `ReturnType<typeof createClient>`, `typeof supabase`
            return match program.value(here(node)) {
                Value::Code(made) if is_function(program.kind(made)) => {
                    given_back(program, made, left)
                }
                made if is_maker(&made) => Some(Client::of_default()),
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
