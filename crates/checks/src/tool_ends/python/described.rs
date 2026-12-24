//! The tools a list gives a model, as the code writes them out.

use std::collections::HashMap;

use super::dicts::{code_of, dict, first_argument, function, is_dict, members, outside, Members};
use super::reads;
use super::roles::Roles;
use super::schema::{fields, is_schema};
use crate::client_server::syntax::At;
use crate::extract::python_program::{PythonProgram, Value};
use crate::tool_ends::form::{Described, DescribedFields, NotRead, Run, RunBy, ToolEnds, ToolList};

/// Lists put into one another.
const MAX_LISTS: usize = 8;

/// The functions of `openai` that make a tool from a model of pydantic.
const FROM_MODEL: &[&str] = &["pydantic_function_tool", "pydantic_responses_function_tool"];
/// The decorators of `anthropic` that make a tool from a function.
const FROM_FUNCTION: &[&str] = &["beta_tool", "beta_async_tool"];

struct Reader<'p, 's> {
    program: &'p PythonProgram<'s>,
    roles: &'p Roles<'p, 's>,
    ends: ToolEnds,
    /// The tool written at each place, so one in two lists is one tool. `None`: its name is not
    /// shown.
    known: HashMap<At, Option<usize>>,
}

pub(super) fn read<'p, 's>(program: &'p PythonProgram<'s>, roles: &'p Roles<'p, 's>) -> ToolEnds {
    let mut reader = Reader {
        program,
        roles,
        ends: ToolEnds::default(),
        known: HashMap::new(),
    };
    for (file, tree) in program.files() {
        for node in tree.subtree(tree.root()) {
            let at = At { file, node };
            match tree.kind(node) {
                "list" => reader.list(at),
                // A tool that stands in no list the code writes out.
                "dictionary" | "call" if !is_given_to_a_package(program, at) => {
                    reader.element(at);
                }
                "function_definition" => {
                    reader.element(at);
                }
                _ => {}
            }
        }
    }
    reader.ends
}

impl Reader<'_, '_> {
    fn list(&mut self, list: At) {
        let mut tools = Vec::new();
        self.items(list, MAX_LISTS, &mut tools);
        if !tools.is_empty() {
            self.ends.lists.push(ToolList {
                tools,
                place: self.program.place(list),
            });
        }
    }

    fn items(&mut self, list: At, left: usize, tools: &mut Vec<usize>) {
        let program = self.program;
        let (Some(tree), Some(left)) = (program.tree(list.file), left.checked_sub(1)) else {
            return;
        };
        for node in tree.children(list.node) {
            if tree.is(node, "list_splat") {
                let from = tree.children(node).next();
                let from = from.map(|node| program.value(At { node, ..list }));
                if let Some(Value::Code(inner)) = from {
                    if matches!(program.kind(inner), "list" | "tuple") {
                        self.items(inner, left, tools);
                    }
                }
                continue;
            }
            if let Value::Code(code) = program.value(At { node, ..list }) {
                tools.extend(self.element(code));
            }
        }
    }

    /// The tool written at `code`.
    fn element(&mut self, code: At) -> Option<usize> {
        if let Some(known) = self.known.get(&code) {
            return *known;
        }
        if is_dict(self.program, code) {
            return self.dict(code);
        }
        match self.program.kind(code) {
            "call" => self.of_a_model(code),
            "function_definition" => self.of_a_function(code),
            _ => None,
        }
    }

    fn dict(&mut self, code: At) -> Option<usize> {
        let program = self.program;
        // The `"function": {..}` of a tool is read with the tool around it.
        if self.is_inside_a_tool(code) {
            return None;
        }
        let outer = members(program, code);
        let kind = outer.get("type").map(|t| program.text(t));
        match kind.as_ref().map(Option::as_deref) {
            Some(Some("function")) => match outer.get("function") {
                Some(inner) => {
                    let inner = members(program, dict(program, inner)?);
                    if is_a_choice(program, code, &inner) {
                        return None;
                    }
                    self.tool(code, &inner, Some(&outer), &["parameters"], true)
                }
                None => self.tool(code, &outer, None, &["parameters"], false),
            },
            None | Some(Some("custom")) => {
                self.tool(code, &outer, None, &["input_schema", "parameters"], false)
            }
            Some(Some(kind)) => self.of_the_provider(code, kind, &outer),
            Some(None) => None,
        }
    }

    /// Whether the dict is the value of `function` in another.
    fn is_inside_a_tool(&self, code: At) -> bool {
        let Some(tree) = self.program.tree(code.file) else {
            return false;
        };
        let up = tree.parent(code.node);
        let key = match tree.kind(up) {
            "pair" => tree.child(up, "key"),
            "keyword_argument" => tree.child(up, "name"),
            _ => None,
        };
        key.is_some_and(|k| tree.text(k).trim_matches(['"', '\'']) == "function")
    }

    /// A tool described by `parts`, with its schema under one of `schemas`. `outer` is the dict
    /// around it, which may hold the code. `sure` says that the shape alone makes it a tool.
    fn tool(
        &mut self,
        code: At,
        parts: &Members,
        outer: Option<&Members>,
        schemas: &[&str],
        sure: bool,
    ) -> Option<usize> {
        let program = self.program;
        let schema = schemas.iter().find_map(|key| parts.get(key));
        let is_tool = schema.map_or(sure, |schema| is_schema(program, schema));
        let name = parts.get("name").filter(|_| is_tool)?;
        let name = self.name(code, name)?;
        let fields = schema.map_or_else(DescribedFields::none, |s| fields(program, s));
        let held =
            code_of(program, parts).or_else(|| outer.and_then(|outer| code_of(program, outer)));
        let by = match held {
            Some((key, function)) => RunBy::Itself(Some(self.by_itself(&name, &key, function))),
            None if self.may_hold_code(parts, outer) => RunBy::NotShown,
            None => RunBy::Code,
        };
        Some(self.add(code, name, fields, by))
    }

    /// What the function reads that a dict holds under `key`. Which way it gets the arguments, a
    /// call of anything under that key shows.
    fn by_itself(&self, name: &str, key: &str, function: At) -> Run {
        let program = self.program;
        let call = program.all("call").find(|call| {
            let callee = program.child(*call, "function");
            let named = callee.and_then(|callee| match program.kind(callee) {
                "attribute" => {
                    let last = program.child(callee, "attribute")?;
                    Some(program.source(last).to_string())
                }
                "subscript" => program.text(program.child(callee, "subscript")?),
                _ => None,
            });
            let gives = |a| self.roles.of(At { node: a, ..*call });
            named.as_deref() == Some(key)
                && program
                    .arguments(*call)
                    .iter()
                    .any(|a| gives(a.value).is_some_and(|role| role.is_whole()))
        });
        let reads = match call {
            Some(call) => {
                self.roles.hand(call, function);
                reads::of_call(program, self.roles, call, function)
            }
            None => reads::Reads::not_shown(),
        };
        Run {
            name: name.to_string(),
            reads: reads.fields,
            reads_all: reads.all,
            place: program.place(function),
        }
    }

    /// A function under a key that is not known to hold the tool's code, or a key not shown.
    fn may_hold_code(&self, parts: &Members, outer: Option<&Members>) -> bool {
        [Some(parts), outer].into_iter().flatten().any(|members| {
            !members.whole
                || members
                    .list
                    .iter()
                    .any(|(_, at)| function(self.program, *at).is_some())
        })
    }

    fn of_the_provider(&mut self, code: At, kind: &str, parts: &Members) -> Option<usize> {
        // A dict with any type is no tool; one with a dated type and a name is.
        let dated = kind
            .rsplit_once('_')
            .is_some_and(|(_, date)| date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()));
        let name = self.program.text(parts.get("name")?)?;
        dated.then(|| self.add(code, name, DescribedFields::none(), RunBy::Elsewhere))
    }

    /// `pydantic_function_tool(Model, name="..")`.
    fn of_a_model(&mut self, code: At) -> Option<usize> {
        let program = self.program;
        let full = outside(program, code)?;
        let (package, name) = full.rsplit_once('.')?;
        if !package.starts_with("openai") || !FROM_MODEL.contains(&name) {
            return None;
        }
        let model = first_argument(program, code)?;
        let name = match self.argument(code, "name") {
            Some(name) => self.name(code, name)?,
            None => match program.value(model) {
                Value::Code(class) => program.source(program.child(class, "name")?).to_string(),
                _ => return None,
            },
        };
        let fields = fields(program, model);
        Some(self.add(code, name, fields, RunBy::Code))
    }

    /// `@beta_tool` above a function: the SDK runs it. Its fields are made from its parameters,
    /// unless a schema is given.
    fn of_a_function(&mut self, code: At) -> Option<usize> {
        let program = self.program;
        let decorator = program.decorators(code).into_iter().find(|decorator| {
            let callee = match program.kind(*decorator) {
                "call" => program.child(*decorator, "function"),
                _ => Some(*decorator),
            };
            matches!(callee.map(|c| program.value(c)), Some(Value::Outside(full))
                if full.starts_with("anthropic.")
                    && full.rsplit('.').next().is_some_and(|n| FROM_FUNCTION.contains(&n)))
        })?;
        let name = match self.argument(decorator, "name") {
            Some(name) => self.name(code, name)?,
            None => program.source(program.child(code, "name")?).to_string(),
        };
        let (fields, by) = match self.argument(decorator, "input_schema") {
            None => (DescribedFields::not_shown(), RunBy::Itself(None)),
            Some(schema) => {
                let reads = reads::of_parameters(program, code);
                let run = Run {
                    name: name.clone(),
                    reads: reads.fields,
                    reads_all: reads.all,
                    place: program.place(code),
                };
                (fields(program, schema), RunBy::Itself(Some(run)))
            }
        };
        Some(self.add(code, name, fields, by))
    }

    /// The argument `name=..` of a call.
    fn argument(&self, call: At, name: &str) -> Option<At> {
        let arguments = self.program.arguments(call);
        let found = arguments.iter().find(|a| a.name == Some(name))?;
        Some(At {
            node: found.value,
            ..call
        })
    }

    fn name(&mut self, code: At, name: At) -> Option<String> {
        let found = self.program.text(name);
        if found.is_none() && self.known.insert(code, None).is_none() {
            self.ends.unread.push(NotRead {
                place: self.program.place(code),
                reason: "the name of a tool is made while the app runs".to_string(),
                hides_code: false,
            });
        }
        found
    }

    fn add(&mut self, code: At, name: String, fields: DescribedFields, by: RunBy) -> usize {
        let tool = self.ends.described.len();
        self.ends.described.push(Described {
            name,
            fields,
            by,
            place: self.program.place(code),
        });
        self.known.insert(code, Some(tool));
        tool
    }
}

/// Whether `{"type": "function", "function": {..}}` says which tool to use, or which the model has
/// used: `tool_choice`, and `tool_calls` in an earlier message.
fn is_a_choice(program: &PythonProgram<'_>, code: At, inner: &Members) -> bool {
    let is_in_a_list = program
        .tree(code.file)
        .is_some_and(|tree| tree.is(tree.parent(code.node), "list"));
    let only_a_name = inner.whole && inner.list.len() == 1;
    inner.get("arguments").is_some() || (only_a_name && !is_in_a_list)
}

/// Whether a dict is written as an argument of a function of a package, which decides what it
/// means.
fn is_given_to_a_package(program: &PythonProgram<'_>, code: At) -> bool {
    let Some(tree) = program.tree(code.file) else {
        return false;
    };
    let mut up = tree.parent(code.node);
    if tree.is(up, "keyword_argument") {
        up = tree.parent(up);
    }
    let call = At {
        node: tree.parent(up),
        ..code
    };
    tree.is(up, "argument_list") && outside(program, call).is_some() && !is_dict(program, call)
}
