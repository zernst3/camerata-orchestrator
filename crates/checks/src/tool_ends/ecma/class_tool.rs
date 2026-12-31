//! A class that is a tool: `class Search extends BaseTool { name = "search"; execute(args) { .. } }`.

use super::objects::{constant, members, object, Members};
use super::own::{schema, OwnTool, SCHEMAS};
use super::schema::fields_shown;
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program, Value};
use crate::tool_ends::form::DescribedFields;

/// The methods that run the tool a class is.
const METHODS: &[&str] = &[
    "execute", "run", "_call", "call", "invoke", "handle", "handler", "forward",
];

/// Keys that say what the model must give, and hardly anything else.
const CLEAR: &[&str] = &[
    "inputSchema",
    "input_schema",
    "parameters",
    "argsSchema",
    "paramsSchema",
];

/// The tool that the class at `class` is.
pub(super) fn of_class<'s>(program: &Program<'s>, class: At) -> Option<OwnTool<'s>> {
    let module = program.module(class.file)?;
    let own = module.keys_of_class(class.node);
    let method = METHODS.iter().find_map(|key| {
        let code = value(program, module, class, key);
        Some((*key, code.filter(|at| is_function(program.kind(*at)))?))
    })?;
    let is_own = |key: &str| own.contains(&key);
    if let Some(told) = decorated(program, module, class) {
        let mut schemas = SCHEMAS
            .iter()
            .filter_map(|key| value(program, module, class, key));
        let fields = schemas.find_map(|at| fields_shown(program, at));
        let has_schema = || SCHEMAS.iter().any(|key| is_own(key));
        let fields = fields.or_else(|| has_schema().then(DescribedFields::not_shown));
        if let Some(fields) = schema(program, &told).or(fields) {
            return Some(OwnTool {
                name: told.get("name")?,
                fields,
                code: method,
            });
        }
    }
    if is_own("name") || SCHEMAS.iter().any(|key| is_own(key)) {
        let name = value(program, module, class, "name");
        let name = name.filter(|at| constant(program, *at).is_some());
        let schemas = || {
            SCHEMAS
                .iter()
                .filter_map(|key| value(program, module, class, key))
        };
        let fields = schemas().find_map(|at| fields_shown(program, at));
        // One with all that a tool has is a tool, also when its fields are not shown.
        let fields = fields.or_else(|| {
            let is_one = is_own("description") && CLEAR.iter().any(|key| is_own(key));
            is_one.then(DescribedFields::not_shown)
        });
        if let (Some(name), Some(fields)) = (name, fields) {
            return Some(OwnTool {
                name,
                fields,
                code: method,
            });
        }
    }
    // `super({ name: "search", description: "..", schema })`.
    let tree = &module.tree;
    let mut calls = tree
        .subtree(class.node)
        .filter(|node| tree.is(*node, "call_expression"));
    let call = calls.find(|call| {
        let callee = tree.child(*call, "function");
        callee.is_some_and(|callee| tree.is(callee, "super"))
    })?;
    let given = At {
        node: *module.arguments(call).first()?,
        ..class
    };
    let parts = members(program, object(program, given)?);
    Some(OwnTool {
        name: parts.get("name")?,
        fields: schema(program, &parts)?,
        code: method,
    })
}

/// What a decorator says about the tool a class is: `@Tool({ name: "search", description: ".." })`.
fn decorated<'s>(program: &Program<'s>, module: &Module<'s>, class: At) -> Option<Members<'s>> {
    let tree = &module.tree;
    // Before `export class`, a decorator stands beside the class.
    let up = tree.parent(class.node);
    let around = tree.is(up, "export_statement").then_some(up);
    let nodes = std::iter::once(class.node).chain(around);
    let mut decorators = nodes
        .flat_map(|node| tree.children(node))
        .filter(|node| tree.is(*node, "decorator"));
    decorators.find_map(|decorator| {
        let call = tree.children(decorator).next()?;
        let node = *module.arguments(call).first()?;
        let told = members(program, object(program, At { node, ..class })?);
        let is_named = told
            .get("name")
            .is_some_and(|name| constant(program, name).is_some());
        (is_named && told.get("description").is_some()).then_some(told)
    })
}

/// What an object of the class has under `key`: a field, what the constructor sets, or what
/// `get key()` gives back.
fn value<'s>(program: &Program<'s>, module: &Module<'s>, class: At, key: &'s str) -> Option<At> {
    let tree = &module.tree;
    match program.member_of(Value::Instance(class), key) {
        Value::Code(at) if is_getter(program, at) => match program.returns(at).as_slice() {
            [only] => Some(*only),
            _ => None,
        },
        Value::Code(at) => Some(at),
        _ => {
            let body = tree.child(class.node, "body")?;
            let constructor = tree.children(body).find(|member| {
                let name = tree.child(*member, "name").map(|name| tree.text(name));
                tree.is(*member, "method_definition") && name == Some("constructor")
            })?;
            let mut set = tree.subtree(class.node).filter(|node| {
                let left = tree.child(*node, "left");
                tree.is(*node, "assignment_expression")
                    && left.is_some_and(|left| is_of_this(module, left, key))
            });
            // Set once, and whenever an object is made.
            let one = set.next().filter(|_| set.next().is_none())?;
            let around = tree.parent(tree.parent(one));
            let is_always = tree.child(constructor, "body") == Some(around);
            let node = tree.child(one, "right").filter(|_| is_always)?;
            Some(At { node, ..class })
        }
    }
}

fn is_getter(program: &Program<'_>, at: At) -> bool {
    program.module(at.file).is_some_and(|module| {
        module.tree.is(at.node, "method_definition")
            && module
                .tree
                .text(at.node)
                .split_whitespace()
                .take_while(|word| !word.contains('('))
                .any(|word| word == "get")
    })
}

/// `this.name`.
fn is_of_this(module: &Module<'_>, node: NodeId, key: &str) -> bool {
    let tree = &module.tree;
    let node = module.bare(node);
    let on = tree.child(node, "object").map(|on| module.bare(on));
    on.is_some_and(|on| tree.is(on, "this"))
        && tree
            .child(node, "property")
            .is_some_and(|name| tree.text(name) == key)
}

/// The class whose own description is written once more at `name`, `this.name` in
/// `{ name: this.name, parameters: this.parameters }`.
pub(super) fn describes_itself(program: &Program<'_>, name: At, schema: Option<At>) -> Option<At> {
    let module = program.module(name.file)?;
    let says_schema = schema.is_none_or(|schema| {
        let mut keys = SCHEMAS.iter();
        keys.any(|key| schema.file == name.file && is_of_this(module, schema.node, key))
    });
    (says_schema && is_of_this(module, name.node, "name")).then(|| program.class_of(name))?
}
