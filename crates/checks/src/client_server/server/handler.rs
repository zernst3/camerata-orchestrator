//! What a handler needs from a request and what it gives back, as far as its code shows it.

use std::collections::HashSet;

use crate::client_server::app::fields::keys;
use crate::client_server::app::request::member_call;
use crate::client_server::app::slot::{slot, Slot};
use crate::client_server::fields::Fields;
use crate::client_server::limits::{MAX_FOLLOW, MAX_USES};
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};

mod answers;

use self::answers::given_back;

/// How a framework hands the body to a handler and takes the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answers {
    Express,
    Fastify,
    Hono,
    /// `await request.json()` and `Response.json(...)`: Next.js route handlers and edge functions.
    Web,
}

/// The fields a handler needs and the fields it gives back. `arguments` are the ones it was
/// registered with: validators and schemas stand there.
pub(crate) fn fields(
    program: &Program<'_>,
    handler: At,
    answers: Answers,
    arguments: &[At],
) -> (Fields, Fields) {
    let schema = declared(program, answers, arguments);
    let Some(function) = function_behind(program, handler) else {
        return (
            schema.needs.unwrap_or_else(Fields::not_shown),
            schema.gives.unwrap_or_else(Fields::not_shown),
        );
    };
    let (needs, gives) = inside(program, function, answers);
    (schema.needs.unwrap_or(needs), schema.gives.unwrap_or(gives))
}

/// The function itself, or the one a helper like `asyncHandler(function)` wraps.
fn function_behind(program: &Program<'_>, at: At) -> Option<At> {
    let Value::Code(found) = program.value(at) else {
        return None;
    };
    if is_function(program.kind(found)) {
        return Some(found);
    }
    if program.kind(found) != "call_expression" {
        return None;
    }
    let module = program.module(found.file)?;
    module.arguments(found.node).into_iter().find_map(|node| {
        let value = program.value(At {
            file: found.file,
            node,
        });
        match value {
            Value::Code(f) if is_function(program.kind(f)) => Some(f),
            _ => None,
        }
    })
}

/// What a schema beside the handler declares.
#[derive(Default)]
struct Declared {
    needs: Option<Fields>,
    gives: Option<Fields>,
}

fn declared(program: &Program<'_>, answers: Answers, arguments: &[At]) -> Declared {
    let mut found = Declared::default();
    for argument in arguments {
        match answers {
            // `zValidator("json", schema)`.
            Answers::Hono | Answers::Express => {
                let Some(module) = program.module(argument.file) else {
                    continue;
                };
                if !module.tree.is(argument.node, "call_expression") {
                    continue;
                }
                let name = module
                    .tree
                    .child(argument.node, "function")
                    .map_or("", |f| module.tree.text(f));
                let inner = module.arguments(argument.node);
                let [target, schema, ..] = inner.as_slice() else {
                    continue;
                };
                let body = matches!(plain_key(module.tree.text(*target)), "json" | "form");
                if body && name.ends_with("alidator") {
                    found.needs = Some(required_by(
                        program,
                        At {
                            file: argument.file,
                            node: *schema,
                        },
                    ));
                }
            }
            // `{ schema: { body, response } }`.
            Answers::Fastify => {
                if let Slot::Code(schema) = slot(program, *argument, "schema") {
                    if let Slot::Code(body) = slot(program, schema, "body") {
                        found.needs = Some(json_required(program, body));
                    }
                    if let Slot::Code(response) = slot(program, schema, "response") {
                        found.gives = ["200", "201", "2xx", "default"].iter().find_map(|code| {
                            match slot(program, response, code) {
                                Slot::Code(at) => Some(json_properties(program, at)),
                                _ => None,
                            }
                        });
                    }
                }
            }
            Answers::Web => {}
        }
    }
    found
}

/// `required: ["a", "b"]` of a JSON schema.
fn json_required(program: &Program<'_>, schema: At) -> Fields {
    match slot(program, schema, "required") {
        Slot::Absent if is_object(program, schema) => Fields::none(),
        Slot::Code(at) => {
            let Value::Code(list) = program.value(at) else {
                return Fields::not_shown();
            };
            let Some(module) = program.module(list.file) else {
                return Fields::not_shown();
            };
            if !module.tree.is(list.node, "array") {
                return Fields::not_shown();
            }
            let mut fields = Fields::none();
            for item in module.tree.children(list.node) {
                if module.tree.is(item, "string") {
                    fields.add(plain_key(module.tree.text(item)));
                } else {
                    fields.complete = false;
                }
            }
            fields
        }
        // `Type.Object({ ... })` and a schema from elsewhere.
        _ => Fields::not_shown(),
    }
}

fn is_object(program: &Program<'_>, at: At) -> bool {
    matches!(program.value(at), Value::Code(o) if program.kind(o) == "object")
}

fn json_properties(program: &Program<'_>, schema: At) -> Fields {
    match slot(program, schema, "properties") {
        Slot::Code(at) => {
            let (names, complete) = keys(program, at);
            Fields { names, complete }
        }
        _ => Fields::not_shown(),
    }
}

/// The keys a zod object needs: those that are not optional and have no default.
pub(crate) fn required_by(program: &Program<'_>, schema: At) -> Fields {
    let mut at = schema;
    let mut fields = Fields::none();
    for _ in 0..MAX_FOLLOW {
        let Value::Code(call) = program.value(at) else {
            return Fields::not_shown();
        };
        let Some((object, member)) = member_call(program, call) else {
            return Fields::not_shown();
        };
        let argument = program.module(call.file).and_then(|m| {
            m.arguments(call.node).first().map(|node| At {
                file: call.file,
                node: *node,
            })
        });
        match member {
            "object" | "strictObject" | "looseObject" => {
                add_required(program, argument, &mut fields);
                return fields;
            }
            "extend" => add_required(program, argument, &mut fields),
            "partial" => return Fields::none(),
            "strict" | "passthrough" | "strip" | "describe" | "refine" | "superRefine"
            | "transform" | "readonly" | "brand" | "loose" | "catchall" => {}
            _ => return Fields::not_shown(),
        }
        at = object;
    }
    Fields::not_shown()
}

fn add_required(program: &Program<'_>, shape: Option<At>, fields: &mut Fields) {
    let shape = shape.map(|at| program.value(at));
    let Some(Value::Code(shape)) = shape else {
        fields.complete = false;
        return;
    };
    let Some(module) = program.module(shape.file) else {
        fields.complete = false;
        return;
    };
    let tree = &module.tree;
    if !tree.is(shape.node, "object") {
        fields.complete = false;
        return;
    }
    for member in tree.children(shape.node) {
        let (Some(key), Some(value)) = (tree.child(member, "key"), tree.child(member, "value"))
        else {
            fields.complete = false;
            continue;
        };
        match may_be_left_out(
            program,
            At {
                file: shape.file,
                node: value,
            },
        ) {
            Some(false) => fields.add(plain_key(tree.text(key))),
            Some(true) => {}
            // A schema from elsewhere: whether it is optional is not shown.
            None => fields.complete = false,
        }
    }
}

/// Whether a zod value accepts a key that is left out, or `None` when it is not shown.
fn may_be_left_out(program: &Program<'_>, value: At) -> Option<bool> {
    let mut at = value;
    for _ in 0..MAX_FOLLOW * 2 {
        let Value::Code(call) = program.value(at) else {
            return None;
        };
        let (object, member) = member_call(program, call)?;
        if matches!(
            member,
            "optional" | "nullish" | "default" | "catch" | "prefault" | "any" | "unknown"
        ) {
            return Some(true);
        }
        // The start of the chain: `z.string()`, `z.coerce.number()`.
        match program.value(object) {
            Value::Code(inner) if program.kind(inner) == "call_expression" => at = inner,
            Value::Outside(_) => return Some(false),
            _ => return None,
        }
    }
    None
}

/// The fields as the code of the handler uses them.
fn inside(program: &Program<'_>, function: At, answers: Answers) -> (Fields, Fields) {
    let Some(module) = program.module(function.file) else {
        return (Fields::not_shown(), Fields::not_shown());
    };
    let needs = needed(program, module, function);
    let gives = given_back(program, function, answers);
    (needs, gives)
}

/// Whether `node` is the parsed body of the request: `req.body`, `await request.json()`,
/// `c.req.valid("json")`.
fn is_body(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let node = module.bare(node);
    if tree.is(node, "member_expression") {
        return matches!(
            tree.text(node),
            "req.body" | "request.body" | "ctx.request.body"
        );
    }
    if !tree.is(node, "call_expression") {
        return false;
    }
    let function = tree.child(node, "function").map_or("", |f| tree.text(f));
    let (object, member) = function.rsplit_once('.').unwrap_or(("", function));
    let from_request = matches!(object, "req" | "request" | "c.req" | "ctx.req" | "_req");
    from_request
        && (matches!(member, "json" | "parseBody") && module.arguments(node).is_empty()
            || member == "valid")
}

fn needed(program: &Program<'_>, module: &Module<'_>, function: At) -> Fields {
    let tree = &module.tree;
    let mut fields = Fields::none();
    let here = |node| At {
        file: function.file,
        node,
    };
    // The names that hold the body whole, and the names of single fields.
    let mut whole: Vec<(&str, NodeId)> = Vec::new();
    let mut single: HashSet<&str> = HashSet::new();
    let mut all_shown = true;
    for node in tree.subtree(function.node) {
        if !tree.is(node, "variable_declarator") {
            continue;
        }
        let (Some(name), Some(value)) = (tree.child(node, "name"), tree.child(node, "value"))
        else {
            continue;
        };
        if !is_body(module, value) {
            continue;
        }
        if tree.is(name, "identifier") {
            whole.push((tree.text(name), name));
        } else {
            single.extend(names_in(module, name));
        }
    }
    let holds_body = |node: NodeId| {
        let node = module.bare(node);
        is_body(module, node)
            || (tree.is(node, "identifier")
                && whole.iter().any(|(name, _)| *name == tree.text(node)))
    };
    let mut checked = None;
    for node in tree.subtree(function.node) {
        match tree.kind(node) {
            // `const { a } = body`.
            "variable_declarator" => {
                let (Some(name), Some(value)) =
                    (tree.child(node, "name"), tree.child(node, "value"))
                else {
                    continue;
                };
                if tree.is(name, "object_pattern") && holds_body(value) {
                    single.extend(names_in(module, name));
                }
            }
            "call_expression" => {
                let arguments = module.arguments(node);
                if !arguments.iter().any(|a| holds_body(*a)) {
                    continue;
                }
                let called = member_call(program, here(node));
                match called {
                    Some((schema, "parse" | "safeParse" | "parseAsync" | "safeParseAsync")) => {
                        checked = Some(required_by(program, schema));
                    }
                    // `log(body)`, `save(body)`: what it needs is not shown.
                    _ => all_shown = false,
                }
            }
            "if_statement" => {
                if !refuses(module, node) {
                    continue;
                }
                let Some(condition) = tree.child(node, "condition") else {
                    continue;
                };
                for part in tree.subtree(condition) {
                    let negated = tree.is(part, "unary_expression")
                        && tree
                            .child(part, "operator")
                            .is_some_and(|o| tree.text(o) == "!");
                    let Some(target) = tree.child(part, "argument").filter(|_| negated) else {
                        continue;
                    };
                    let target = module.bare(target);
                    if tree.is(target, "identifier") && single.contains(tree.text(target)) {
                        fields.add(tree.text(target));
                    } else if tree.is(target, "member_expression") {
                        let object = tree.child(target, "object");
                        if let (Some(object), Some(key)) = (object, tree.child(target, "property"))
                        {
                            if holds_body(object) {
                                fields.add(tree.text(key));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(checked) = checked {
        return checked;
    }
    for (name, declared) in &whole {
        let (uses, all) = module.uses_of(name, *declared, MAX_USES);
        all_shown &= all
            && uses.iter().all(|u| {
                let up = tree.parent(*u);
                matches!(
                    tree.kind(up),
                    "member_expression" | "variable_declarator" | "arguments"
                )
            });
    }
    fields.complete &= all_shown;
    fields
}

/// The names a pattern takes out of an object, under the keys of the object.
fn names_in<'s>(module: &Module<'s>, pattern: NodeId) -> Vec<&'s str> {
    module
        .tree
        .subtree(pattern)
        .filter(|n| {
            matches!(
                module.tree.kind(*n),
                "shorthand_property_identifier_pattern"
            )
        })
        .map(|n| module.tree.text(n))
        .collect()
}

/// Whether the branch of an `if` refuses the request.
fn refuses(module: &Module<'_>, statement: NodeId) -> bool {
    let tree = &module.tree;
    let Some(branch) = tree.child(statement, "consequence") else {
        return false;
    };
    tree.subtree(branch).any(|n| match tree.kind(n) {
        "throw_statement" => true,
        "number" => is_error_status(tree.text(n)),
        _ => false,
    })
}

fn is_error_status(text: &str) -> bool {
    text.len() == 3 && text.starts_with(['4', '5']) && text.parse::<u16>().is_ok()
}
