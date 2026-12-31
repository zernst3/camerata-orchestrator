//! The tools a list gives a model, as the code writes them out.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::about;
use super::asked;
use super::dicts::{code_of, dict, first_argument, function, is_dict, members, outside, Members};
use super::documented::another_name;
use super::library_calls;
use super::makers::{self, filled_by_the_model, Takes};
use super::parts;
use super::protocol::Handlers;
use super::reads::RunAs;
use super::registered::{self, Registered};
use super::roles::Roles;
use super::schema::{fields, is_schema};
use crate::client_server::syntax::{At, FileId};
use crate::client_server::Place;
use crate::extract::python_program::{PythonProgram, Star, Value};
use crate::tool_ends::form::{
    Described, DescribedFields, NotRead, RunBy, ToolEnds, ToolList, Unsure,
};
use crate::tool_ends::reasons::{NAME_IS_MADE, NAME_MAY_CHANGE};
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

/// A call that takes in a tool.
struct TakenIn {
    call: At,
    name: At,
    tool: usize,
    /// The description has another name.
    is_other: bool,
}

struct Reader<'a, 'p, 's> {
    program: &'a PythonProgram<'s>,
    ends: ToolEnds,
    own: Vec<Own>,
    /// Where the names of tools stand that are written under a name of their own.
    named_at: HashMap<At, Place>,
    /// The tool written at each place, so one in two lists is one tool. `None`: its name is not
    /// shown.
    known: HashMap<At, Option<usize>>,
    /// The names of what gets the arguments of a tool call: `tool.execute(**call.input)`.
    run_by: RunAs<'a, 'p, 's>,
    /// The functions of the repository that take in tools, each with the calls that are read.
    registered: HashMap<At, Vec<TakenIn>>,
    /// The files a server of the protocol takes its tools from.
    of_servers: HashSet<FileId>,
}

/// The tables that functions of the repository put tools into, one by one.
#[derive(Default)]
pub(super) struct Tables {
    /// Their names, when every call that adds to one is read.
    pub(super) names: BTreeSet<String>,
    /// The files of the functions that fill them.
    pub(super) files: HashSet<FileId>,
    /// All names in a table, each with its place, when the model gets a tool under another name.
    pub(super) with_others: Vec<Vec<(String, At)>>,
}

/// What is read here: both ends, the tools that hold their code, and what a model is given.
type Read = (ToolEnds, Vec<Own>, Vec<Given>, Tables);

/// The tools and the lists, and what is given to a model where. What the code beside a
/// description reads is filled in later.
pub(super) fn read<'s>(
    program: &PythonProgram<'s>,
    roles: &Roles<'_, 's>,
    handlers: &Handlers,
) -> Read {
    let mut reader = Reader {
        program,
        ends: ToolEnds::default(),
        own: Vec::new(),
        named_at: HashMap::new(),
        known: HashMap::new(),
        run_by: RunAs::new(program, roles),
        registered: HashMap::new(),
        of_servers: handlers.reach(program),
    };
    for (file, tree) in program.files() {
        for node in tree.subtree(tree.root()) {
            let at = At { file, node };
            match tree.kind(node) {
                "list" | "binary_operator" => reader.list(at),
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
    let copies = parts::read(
        program,
        (handlers, roles.held()),
        &reader.known,
        &mut reader.ends.described,
    );
    // `{ name: tool.name, .. }` of a tool that is described is no other one.
    let copies: Vec<Place> = copies.iter().map(|at| program.place(*at)).collect();
    let is_copy = |one: &NotRead| one.reason == NAME_IS_MADE && copies.contains(&one.place);
    reader.ends.unread.retain(|one| !is_copy(one));
    reader.ends.asked = asked::read(program, &reader.known, &reader.ends.described);
    let given = reader.given();
    let tables = reader.tables();
    (reader.ends, reader.own, given, tables)
}

impl Reader<'_, '_, '_> {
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
        // `ONE + OTHER`.
        if tree.is(list.node, "binary_operator") {
            for side in ["left", "right"] {
                let side = tree.child(list.node, side);
                let side = side.map(|node| program.value(At { node, ..list }));
                if let Some(Value::Code(inner)) = side {
                    if matches!(program.kind(inner), "list" | "tuple" | "binary_operator") {
                        self.items(inner, left, tools);
                    }
                }
            }
            return;
        }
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
            "call" => {
                let tool = self.of_a_model(code).or_else(|| self.of_an_object(code));
                let tool = tool.or_else(|| self.of_a_call(code));
                tool.or_else(|| self.taken_in(code, registered::called(self.program, code)?))
            }
            "function_definition" => {
                let tool = self.of_a_function(code);
                let tool = tool.or_else(|| self.of_a_library(code));
                tool.or_else(|| self.taken_in(code, registered::above(self.program, code)?))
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
                    let inner = dict(program, inner)?;
                    if let Some(tool) = self.elsewhere(code, inner, &outer) {
                        return Some(tool);
                    }
                    let inner = members(program, inner);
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
                // The protocol's own form of a description has the last one.
                let schemas = ["input_schema", "parameters", "inputSchema"];
                let is_of_server = self.of_servers.contains(&code.file);
                let schemas = &schemas[..if is_of_server { 3 } else { 2 }];
                self.tool(code, &outer, None, schemas, false)
            }
            Some(Some(kind)) => self.of_the_provider(code, kind, &outer),
            Some(None) => None,
        }
    }

    /// `{"type": "function", "function": MOOR}`: the tool that is described at `inner`, under a
    /// name.
    fn elsewhere(&mut self, code: At, inner: At, outer: &Members) -> Option<usize> {
        let is_plain = outer.whole
            && !self.is_inside_a_tool(inner)
            && !self.may_hold_code(outer, None)
            && code_of(self.program, outer).is_none();
        let tool = is_plain.then(|| self.element(inner))??;
        self.known.insert(code, Some(tool));
        Some(tool)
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
        // `to_schema()` of a class that is a tool tells the model what the class says.
        let class = makers::describes_itself(program, name, schema);
        if let Some(tool) = class.and_then(|class| self.element(class)) {
            return Some(tool);
        }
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
            None if self.may_hold_code(parts, outer) => RunBy::NotShown(None),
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
            Some(name) => self.name_or(code, name, otherwise(program, name))?,
            None => own?.to_string(),
        };
        let fields = match made.schema {
            Some(schema) => fields(program, schema),
            None if made.takes == Takes::Each => about::of_signature(program, code),
            None => DescribedFields::not_shown(),
        };
        let at = program.child(code, "name")?;
        let is_own_text = made.schema.is_none()
            && made.takes == Takes::Each
            && !program.decorators(code).into_iter().any(|by| {
                let arguments = program.arguments(by);
                arguments.iter().any(|a| a.name == Some("description"))
            });
        if let Some(text) = another_name(program, code).filter(|_| is_own_text) {
            let unsure = Unsure {
                place: program.place(at),
                reason: format!(
                    "its text lists `{}` as a parameter, which it does not take, and leaves out {}",
                    text.named,
                    text.left_out.join(", ")
                ),
            };
            self.ends.notes.push((name.clone(), unsure));
        }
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

    /// `FunctionTool(name="..", params_json_schema={..}, on_invoke_tool=run)` of a library.
    fn of_a_call(&mut self, code: At) -> Option<usize> {
        let program = self.program;
        let made = library_calls::called(program, code)?;
        let runs = function(program, made.code);
        let name = match made.name {
            Some(name) => self.name(code, name)?,
            None => program.source(program.child(runs?, "name")?).to_string(),
        };
        let fields = match (made.schema, runs) {
            (Some(schema), _) => fields(program, schema),
            (None, Some(runs)) if made.takes == Takes::Each => about::of_signature(program, runs),
            _ => DescribedFields::not_shown(),
        };
        Some(self.add_own(code, code, name, fields, made.code, made.takes))
    }

    /// `register("search", schema, search)` with a function of the repository, at `code`.
    fn taken_in(&mut self, code: At, found: Registered) -> Option<usize> {
        let program = self.program;
        let name = program.text(found.name)?;
        let (tool, is_other) = self.taken_as(code, name, &found)?;
        if let Some(by) = found.by {
            self.registered.entry(by).or_default().push(TakenIn {
                call: code,
                name: found.name,
                tool,
                is_other,
            });
        }
        Some(tool)
    }

    /// The tool that is taken in under `name`, and whether its description has another name.
    fn taken_as(&mut self, code: At, name: String, found: &Registered) -> Option<(usize, bool)> {
        let program = self.program;
        let takes = self.takes(found);
        let described =
            dict(program, found.schema).filter(|at| registered::describes(program, *at));
        let Some(at) = described else {
            let fields = fields(program, found.schema);
            let tool = self.add_own(code, found.name, name, fields, found.code, takes);
            return Some((tool, false));
        };
        // The description names the tool as well.
        let tool = self.element(at)?;
        self.known.insert(code, Some(tool));
        if self.ends.described[tool].name != name {
            if !names_anew(program) {
                return Some((tool, true));
            }
            self.ends.described[tool].name = name;
        }
        if matches!(self.ends.described[tool].by, RunBy::Code) {
            self.ends.described[tool].by = RunBy::Itself(None);
            self.own.push(Own {
                tool,
                takes,
                at: found.code,
            });
        }
        Some((tool, false))
    }

    /// How the code of a tool that a function takes in gets the arguments.
    fn takes(&self, found: &Registered) -> Takes {
        let key = found.keys.iter().find(|key| self.run_by.contains(key));
        let first = || found.keys.first().cloned().unwrap_or_default();
        let by_call = || Takes::ByCall(key.cloned().unwrap_or_else(first));
        if key.is_some() {
            return by_call();
        }
        // The calls under that key say whether it gets them as they are.
        let alone = makers::takes_alone(self.program, found.code, found.schema);
        let alone = alone.filter(|takes| *takes == Takes::Each || found.keys.is_empty());
        alone.unwrap_or_else(by_call)
    }

    /// The tables that are read in full, and the names in them that no description has.
    fn tables(&mut self) -> Tables {
        let program = self.program;
        let mut tables = Tables::default();
        let mut registered: Vec<_> = self.registered.iter().collect();
        registered.sort_by_key(|(by, _)| (by.file, by.node));
        for (by, taken) in registered {
            let calls: HashSet<At> = taken.iter().map(|one| one.call).collect();
            let is_read = |call: At| {
                program.callee(call) != Some(*by) || calls.contains(&decorated_by(program, call))
            };
            let place = program.place(*by);
            let tools = taken.iter().map(|one| one.tool).collect();
            self.ends.lists.push(ToolList { tools, place });
            if program.all("call").all(is_read) {
                tables.names.extend(registered::stores(program, *by));
                tables.files.insert(by.file);
                if taken.iter().any(|one| one.is_other) {
                    let names = taken.iter();
                    let names = names.filter_map(|one| Some((program.text(one.name)?, one.name)));
                    tables.with_others.push(names.collect());
                }
            }
            // What makes a list of these tools for the model is no tool by itself.
            let file = program.path(by.file);
            let is_made = |one: &NotRead| one.reason == NAME_IS_MADE && one.place.file == file;
            self.ends.unread.retain(|one| !is_made(one));
        }
        tables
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
        self.name_or(code, name, None)
    }

    /// `instead`: the name it has unless somebody gives another.
    fn name_or(&mut self, code: At, name: At, instead: Option<String>) -> Option<String> {
        let found = self.program.text(name);
        if let Value::Code(text) = self.program.value(name) {
            if found.is_some() && text != name {
                let at = self.program.place(text);
                self.named_at.insert(code, at);
            }
        }
        let found = found.or_else(|| makers::name_from_base(self.program, name));
        if found.is_none() && self.known.insert(code, None).is_none() {
            let reason = match instead {
                Some(_) => NAME_MAY_CHANGE,
                None => NAME_IS_MADE,
            };
            self.ends.unread.push(NotRead {
                place: self.program.place(code),
                reason: reason.to_string(),
                hides_code: false,
            });
        }
        found.or(instead)
    }

    fn add(&mut self, code: At, name: String, fields: DescribedFields, by: RunBy) -> usize {
        let tool = self.ends.described.len();
        self.ends.described.push(Described {
            name,
            fields,
            by,
            place: self.program.place(code),
            named_at: self.named_at.remove(&code),
            changed: None,
            added: Default::default(),
            changed_alone: false,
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

/// The function under the decorator at `call`, or the call itself.
fn decorated_by(program: &PythonProgram<'_>, call: At) -> At {
    let under = program.tree(call.file).and_then(|tree| {
        let decorator = tree.parent(call.node);
        let all = tree.parent(decorator);
        tree.child(all, "definition")
            .filter(|_| tree.is(decorator, "decorator"))
    });
    under.map_or(call, |node| At { node, ..call })
}

/// Whether the code gives a description another name: `{**schema, "name": entry.name}`.
fn names_anew(program: &PythonProgram<'_>) -> bool {
    let is_new = |code: At| {
        let tree = program.tree(code.file);
        let has_more = tree.is_some_and(|tree| {
            let mut parts = tree.children(code.node);
            parts.any(|part| tree.is(part, "dictionary_splat"))
        });
        has_more
            && members(program, code)
                .get("name")
                .is_some_and(|name| program.text(name).is_none())
    };
    program.all("dictionary").any(is_new)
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

/// The name it has unless somebody gives another: `tool_name or "web_fetch"`.
fn otherwise(program: &PythonProgram<'_>, name: At) -> Option<String> {
    let name = match program.value(name) {
        Value::Code(code) => code,
        _ => name,
    };
    let tree = program.tree(name.file)?;
    let is_or = tree.child(name.node, "operator").map(|o| tree.text(o)) == Some("or");
    let node = tree.child(name.node, "right").filter(|_| is_or)?;
    program.text(At { node, ..name })
}
