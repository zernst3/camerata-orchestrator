//! The tools a list gives a model, as the code writes them out.

use std::collections::{HashMap, HashSet};

use super::about;
use super::dicts::{code_of, dict, first_argument, function, is_dict, members, outside, Members};
use super::makers::{self, filled_by_the_model, Takes};
use super::parts;
use super::reads;
use super::roles::Roles;
use super::schema::{fields, is_schema};
use crate::client_server::syntax::At;
use crate::extract::python_program::{PythonProgram, Star, Value};
use crate::tool_ends::form::{Described, DescribedFields, NotRead, RunBy, ToolEnds, ToolList};
use crate::tool_ends::words::{of_provider, OfProvider};

/// Lists put into one another.
const MAX_LISTS: usize = 8;

/// The functions of `openai` that make a tool from a model of pydantic.
const FROM_MODEL: &[&str] = &["pydantic_function_tool", "pydantic_responses_function_tool"];
/// The decorators of `anthropic` that make a tool from a function.
const FROM_FUNCTION: &[&str] = &["beta_tool", "beta_async_tool"];

/// The code a tool holds beside its description.
pub(super) struct Own {
    pub(super) tool: usize,
    pub(super) takes: Takes,
    pub(super) at: At,
}

/// A place that gives a model its tools, and the name of the only one it gives there.
pub(super) struct Given {
    pub(super) at: At,
    pub(super) only: Option<String>,
}

struct Reader<'p, 's> {
    program: &'p PythonProgram<'s>,
    ends: ToolEnds,
    own: Vec<Own>,
    /// The tool written at each place, so one in two lists is one tool. `None`: its name is not
    /// shown.
    known: HashMap<At, Option<usize>>,
    /// The names of what gets the arguments of a tool call: `tool.execute(**call.input)`.
    run_by: HashSet<String>,
}

/// The tools and the lists, and what is given to a model where. What the code beside a
/// description reads is filled in later.
pub(super) fn read(
    program: &PythonProgram<'_>,
    roles: &Roles<'_, '_>,
) -> (ToolEnds, Vec<Own>, Vec<Given>) {
    let mut reader = Reader {
        program,
        ends: ToolEnds::default(),
        own: Vec::new(),
        known: HashMap::new(),
        run_by: reads::run_by(program, roles),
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
                "function_definition" | "class_definition" => {
                    reader.element(at);
                }
                _ => {}
            }
        }
    }
    parts::read(program, &reader.known, &mut reader.ends.described);
    let given = reader.given();
    (reader.ends, reader.own, given)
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

    /// Every `tools=[..]` and `{"tools": [..]}`.
    fn given(&self) -> Vec<Given> {
        let program = self.program;
        let entries = ["pair", "keyword_argument"].map(|kind| program.all(kind));
        let given = entries.into_iter().flatten().filter_map(|entry| {
            let key = program
                .child(entry, "key")
                .or_else(|| program.child(entry, "name"))?;
            let key = program.source(key).trim_matches(['"', '\'']);
            let at = program.child(entry, "value").filter(|_| key == "tools")?;
            Some(Given {
                at,
                only: self.only(at),
            })
        });
        given.collect()
    }

    fn only(&self, tools: At) -> Option<String> {
        let Value::Code(list) = self.program.value(tools) else {
            return None;
        };
        let tree = self.program.tree(list.file)?;
        let mut items = tree.children(list.node);
        let one = items.next().filter(|_| tree.is(list.node, "list"))?;
        let Value::Code(one) = self.program.value(At { node: one, ..list }) else {
            return None;
        };
        let tool = (*self.known.get(&one)?).filter(|_| items.next().is_none())?;
        Some(self.ends.described[tool].name.clone())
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
                let tool = self.element(code).or_else(|| {
                    // `Search()` of a class that is a tool.
                    let class = program.child(code, "function")?;
                    match program.value(class) {
                        Value::Code(class) if program.kind(class) == "class_definition" => {
                            self.element(class)
                        }
                        _ => None,
                    }
                });
                tools.extend(tool);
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
            "call" => self.of_a_model(code).or_else(|| self.of_an_object(code)),
            "function_definition" => {
                let tool = self.of_a_function(code);
                tool.or_else(|| self.of_a_library(code))
            }
            "class_definition" => self.of_a_class(code),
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
            // OpenAI's `custom` tools take a text and have no fields.
            Some(Some("custom")) if outer.get("input_schema").is_none() => {
                let is_tool = outer.get("description").is_some() || outer.get("format").is_some();
                self.tool(code, &outer, None, &[], is_tool)
            }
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
            Some((key, at)) => {
                self.own.push(Own {
                    tool: self.ends.described.len(),
                    takes: Takes::ByCall(key),
                    at,
                });
                RunBy::Itself(None)
            }
            None if self.may_hold_code(parts, outer) => RunBy::NotShown,
            None => {
                return Some(match self.beside(code, &fields) {
                    Some((runs, takes)) => self.add_own(code, code, name, fields, runs, takes),
                    None => self.add(code, name, fields, RunBy::Code),
                });
            }
        };
        Some(self.add(code, name, fields, by))
    }

    /// The code of a tool that stands in the class whose method describes it. A method that takes
    /// none of its fields does something else.
    fn beside(&self, code: At, fields: &DescribedFields) -> Option<(At, Takes)> {
        let (runs, takes) = makers::beside(self.program, &self.run_by, code)?;
        let parameters = filled_by_the_model(self.program, runs);
        let fits = takes != Takes::Each
            || fields.needed.is_empty()
            || parameters
                .iter()
                .any(|(_, p)| p.star == Star::Two || fields.needed.contains_key(p.name));
        fits.then_some((runs, takes))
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
        // A dict with any type is no tool; one with a dated type is.
        let by = of_provider(kind)?;
        let name = parts.get("name").and_then(|name| self.program.text(name));
        match (name, by) {
            (Some(name), OfProvider::Here) => {
                let by = match makers::beside(self.program, &self.run_by, code) {
                    Some(_) => RunBy::CodeBeside,
                    None => RunBy::CodeForProvider,
                };
                Some(self.add(code, name, DescribedFields::none(), by))
            }
            (Some(name), OfProvider::There) => {
                Some(self.add(code, name, DescribedFields::none(), RunBy::Elsewhere))
            }
            (name, _) => {
                if self.known.insert(code, None).is_none() {
                    let name = name.map_or(String::new(), |n| format!(" `{n}`"));
                    self.ends.unread.push(NotRead {
                        place: self.program.place(code),
                        reason: format!(
                            "the tool{name} of the type `{kind}`, which is not known here"
                        ),
                        hides_code: false,
                    });
                }
                None
            }
        }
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
        let fields = match self.argument(decorator, "input_schema") {
            None => about::of_signature(program, code),
            Some(schema) => fields(program, schema),
        };
        let at = program.child(code, "name")?;
        Some(self.add_own(code, at, name, fields, code, Takes::Each))
    }

    /// `@function_tool` and the like above a function.
    fn of_a_library(&mut self, code: At) -> Option<usize> {
        let program = self.program;
        let made = makers::decorated(program, code)?;
        let own = program.child(code, "name").map(|n| program.source(n));
        let name = match made.name {
            Some(name) => self.name(code, name)?,
            None => own?.to_string(),
        };
        let fields = match made.schema {
            Some(schema) => fields(program, schema),
            None if made.takes == Takes::Each => about::of_signature(program, code),
            None => DescribedFields::not_shown(),
        };
        let at = program.child(code, "name")?;
        Some(self.add_own(code, at, name, fields, code, made.takes))
    }

    /// `class Search(Tool)` with a name, a schema and a method that runs it.
    fn of_a_class(&mut self, code: At) -> Option<usize> {
        let program = self.program;
        let class = makers::class(program, &self.run_by, code)?;
        let name = program.text(class.name)?;
        let fields = fields(program, class.schema);
        let at = class.name;
        Some(self.add_own(code, at, name, fields, class.code, class.takes))
    }

    /// `Tool(name="..", input_schema={..}, handler=run)` with a class of the repository.
    fn of_an_object(&mut self, code: At) -> Option<usize> {
        let program = self.program;
        let given = makers::object(program, code)?;
        let schema = given.get(makers::schema_key(&given)?)?;
        let name = program.text(given.get("name")?)?;
        let fields = fields(program, schema);
        match makers::held(program, &given) {
            Some((key, at)) => Some(self.add_own(code, code, name, fields, at, Takes::ByCall(key))),
            None => Some(self.add(code, name, fields, RunBy::Code)),
        }
    }

    /// A tool with its own code. `at`: where its description stands.
    fn add_own(
        &mut self,
        code: At,
        at: At,
        name: String,
        fields: DescribedFields,
        runs: At,
        takes: Takes,
    ) -> usize {
        let tool = self.add(code, name, fields, RunBy::Itself(None));
        self.ends.described[tool].place = self.program.place(at);
        self.own.push(Own {
            tool,
            takes,
            at: runs,
        });
        tool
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
            changed: None,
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
