//! The tools a list gives a model, as the code writes them out.

use std::collections::{HashMap, HashSet};

use super::another_key;
use super::class_tool::{describes_itself, of_class};
use super::halves::Halves;
use super::makers::{self, Code, Made, Schema};
use super::nested::Nested;
use super::objects::{code_of, constant, members, object, Members};
use super::own::{self, OwnTool};
use super::parts;
use super::roles::Roles;
use super::schema::{fields, is_schema, method};
use super::second;
use super::sets::Sets;
use super::spec_tool::of_call;
use crate::client_server::syntax::module::{is_class, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::client_server::Place;
use crate::tool_ends::form::{
    Answer, Described, DescribedFields, NotRead, RunBy, ToolEnds, ToolList,
};
use crate::tool_ends::reasons::{NAME_IS_MADE, NAME_MAY_CHANGE};
use crate::tool_ends::words::{of_provider, OfProvider};

/// Lists followed into one another.
const MAX_LISTS: usize = 8;

/// What one expression in a list of tools is.
enum Element {
    Tool(usize),
    /// Several tools under one name of their own.
    Several(Vec<usize>),
    /// A tool, but the code does not show its name.
    NotShown,
    /// No tool.
    Other,
}

/// The code a tool holds beside its description.
pub(super) struct Own<'s> {
    pub(super) tool: usize,
    /// The key it stands under.
    pub(super) key: &'s str,
    pub(super) at: At,
    /// The object that is the tool, when it is one.
    pub(super) object: Option<At>,
    /// A library runs it and hands it the arguments first. Otherwise a call in the code says what
    /// it gets.
    pub(super) by_library: bool,
    /// The arguments may stand under this key of what it gets.
    pub(super) within: Option<&'static str>,
}

struct Reader<'p, 's> {
    program: &'p Program<'s>,
    sets: &'p Sets<'p, 's>,
    ends: ToolEnds,
    own: Vec<Own<'s>>,
    /// Functions of tools that show no code, under keys that do not say it.
    maybe: Vec<Own<'s>>,
    /// The files a server of the protocol takes its tools from.
    of_servers: HashSet<FileId>,
    /// Where the names of tools stand that are written under a name of their own.
    named_at: HashMap<At, Place>,
    /// The tool written at each place, so one in two lists is one tool.
    known: HashMap<At, usize>,
    /// What is given to a model where.
    given: Vec<At>,
    /// Those a library runs. It gets them as they are.
    made: HashSet<At>,
    /// Those without code, each with where it is made.
    pages: Vec<(usize, At)>,
    not_shown: HashSet<At>,
    halves: Halves,
    nested: Nested,
}

/// A place that gives a model its tools, and the name of the only one it gives there.
pub(super) struct Given {
    pub(super) at: At,
    pub(super) only: Option<String>,
}

/// Both ends, the tools that hold their code and those that may, those a page answers, and what a
/// model is given.
type Read<'s> = (ToolEnds, [Vec<Own<'s>>; 2], Vec<(usize, At)>, Vec<Given>);

/// The tools and the lists. What the code beside a description reads is filled in later.
pub(super) fn read<'s>(
    program: &Program<'s>,
    sets: &Sets<'_, 's>,
    roles: &Roles<'_, 's>,
) -> Read<'s> {
    let mut reader = Reader {
        program,
        sets,
        of_servers: roles.handlers().reach(program),
        ends: ToolEnds::default(),
        own: Vec::new(),
        maybe: Vec::new(),
        named_at: HashMap::new(),
        known: HashMap::new(),
        made: HashSet::new(),
        given: Vec::new(),
        pages: Vec::new(),
        not_shown: HashSet::new(),
        halves: Halves::new(program),
        nested: Nested::new(program),
    };
    for (file, module) in program.files() {
        for node in module.tree.subtree(module.tree.root()) {
            let at = At { file, node };
            match module.tree.kind(node) {
                "array" => reader.list(at),
                "pair"
                    if module
                        .tree
                        .child(node, "key")
                        .is_some_and(|k| is_tools(module, k)) =>
                {
                    let value = module.tree.child(node, "value");
                    reader.given.extend(value.map(|node| At { node, ..at }));
                }
                "shorthand_property_identifier" if is_tools(module, node) => reader.given.push(at),
                // A tool that stands in no list the code writes out.
                "object" if !is_given_to_a_package(program, at) => {
                    if matches!(reader.element(at), Element::Other) {
                        reader.plain(at);
                    }
                }
                kind if is_class(kind) => {
                    reader.element(at);
                }
                "call_expression" if helper(program, at).is_some() => {
                    reader.element(at);
                }
                "call_expression" => {
                    reader.element(at);
                    if matches!(method(program, at), Some((_, "concat"))) {
                        reader.list(at);
                    }
                    if let Some(made) = makers::made(program, at) {
                        reader.made(at, made);
                    }
                }
                _ => {}
            }
        }
    }
    let mut written = reader.known.clone();
    let own = reader.own.iter().filter(|own| !own.by_library);
    let own: HashSet<usize> = own.map(|own| own.tool).collect();
    written.retain(|at, tool| own.contains(tool) || !reader.made.contains(at));
    let maybe: HashSet<usize> = reader.maybe.iter().map(|one| one.tool).collect();
    let mut keys = second::keys(program, &reader.own);
    keys.extend(reader.maybe.iter().map(|one| one.key));
    let (copies, taken) = parts::read(
        program,
        (roles.handlers(), roles.held()),
        (&written, [&own, &maybe], &keys),
        &mut reader.ends.described,
    );
    roles.know_of_tools(taken);
    // `{ name: tool.name, .. }` of a tool that is described is no other one.
    let copies: Vec<Place> = copies.iter().map(|at| Place::of(program, *at)).collect();
    let is_copy = |one: &NotRead| one.reason == NAME_IS_MADE && copies.contains(&one.place);
    reader.ends.unread.retain(|one| !is_copy(one));
    let given = reader.given.iter().map(|at| Given {
        at: *at,
        only: reader.only(*at),
    });
    let given = given.collect();
    (reader.ends, [reader.own, reader.maybe], reader.pages, given)
}

fn is_tools(module: &Module<'_>, key: NodeId) -> bool {
    plain_key(module.tree.text(key)) == "tools"
}

/// Whether a model can call a tool by `name`. An example in a page about an API has a title.
fn is_a_name(name: &str) -> bool {
    let is_part = |c: char| c.is_ascii_alphanumeric() || "_-.:/".contains(c);
    !name.is_empty() && name.chars().all(is_part)
}

impl<'s> Reader<'_, 's> {
    fn list(&mut self, array: At) {
        let mut tools = Vec::new();
        self.items(array, MAX_LISTS, &mut tools);
        if !tools.is_empty() {
            self.ends.lists.push(ToolList {
                tools,
                place: Place::of(self.program, array),
            });
        }
    }

    fn only(&self, tools: At) -> Option<String> {
        let Value::Code(list) = self.program.value(tools) else {
            return None;
        };
        let tree = &self.program.module(list.file)?.tree;
        let mut items = tree.children(list.node);
        let one = items.next().filter(|_| tree.is(list.node, "array"))?;
        let Value::Code(one) = self.program.value(At { node: one, ..list }) else {
            return None;
        };
        let tool = self.known.get(&one).filter(|_| items.next().is_none())?;
        Some(self.ends.described[*tool].name.clone())
    }

    fn items(&mut self, array: At, left: usize, tools: &mut Vec<usize>) {
        let (Some(module), Some(left)) = (self.program.module(array.file), left.checked_sub(1))
        else {
            return;
        };
        // `one.concat(other)`.
        if let Some((on, "concat")) = method(self.program, array) {
            let others = module.arguments(array.node).into_iter();
            let others = others.map(|node| At { node, ..array });
            for list in std::iter::once(on).chain(others) {
                if let Value::Code(inner) = self.program.value(list) {
                    let is_joined = matches!(method(self.program, inner), Some((_, "concat")));
                    if is_joined || self.program.kind(inner) == "array" {
                        self.items(inner, left, tools);
                    }
                }
            }
            return;
        }
        for node in module.tree.children(array.node) {
            let item = At {
                file: array.file,
                node,
            };
            if module.tree.is(node, "spread_element") {
                let from = module.tree.children(node).next().map(|node| At {
                    file: array.file,
                    node,
                });
                match from.map(|from| self.program.value(from)) {
                    Some(Value::Code(inner)) if self.program.kind(inner) == "array" => {
                        self.items(inner, left, tools);
                    }
                    _ => {}
                }
                continue;
            }
            let code = match self.program.value(item) {
                Value::Code(code) | Value::Instance(code) => code,
                _ => continue,
            };
            match self.element(code) {
                Element::Tool(tool) => tools.push(tool),
                Element::Several(several) => tools.extend(several),
                Element::NotShown | Element::Other => {}
            }
        }
    }

    /// The tool written at `code`.
    fn element(&mut self, code: At) -> Element {
        if let Some(tool) = self.known.get(&code) {
            return Element::Tool(*tool);
        }
        if let Some(inner) = self.nested.inside(code) {
            let element = self.element(inner);
            if let Element::Tool(tool) = element {
                self.known.insert(code, tool);
                let parts = members(self.program, code);
                let functions = another_key::functions(self.program, (tool, code), &parts, None);
                self.maybe.extend(functions);
            }
            return element;
        }
        match self.program.kind(code) {
            "object" => match self.object(code) {
                Element::Other if !self.is_inside_a_tool(code) => {
                    self.of_its_own(code, own::of_object(self.program, code))
                }
                found => found,
            },
            kind if is_class(kind) => self.of_its_own(code, of_class(self.program, code)),
            "call_expression" => match helper(self.program, code) {
                Some((options, helper)) => self.helped(code, options, helper),
                None => {
                    let Some((tool, specs)) = of_call(self.program, code) else {
                        return Element::Other;
                    };
                    let element = self.of_its_own(code, Some(tool));
                    if let Element::Tool(tool) = element {
                        for spec in specs {
                            self.known.insert(spec, tool);
                            self.made.insert(spec);
                        }
                    }
                    element
                }
            },
            _ => Element::Other,
        }
    }

    /// A tool in a style of the code's own.
    fn of_its_own(&mut self, code: At, tool: Option<OwnTool<'s>>) -> Element {
        let Some(tool) = tool else {
            return Element::Other;
        };
        let Some(name) = self.name(code, tool.name) else {
            return Element::NotShown;
        };
        let (key, at) = tool.code;
        self.own.push(Own {
            tool: self.ends.described.len(),
            key,
            at,
            object: Some(code).filter(|code| self.program.kind(*code) == "object"),
            by_library: false,
            within: None,
        });
        // Its two ends stand together.
        self.made.insert(code);
        let element = self.add(code, name, tool.fields, RunBy::Itself(None));
        // A class is long, and its name stands for it.
        if is_class(self.program.kind(code)) {
            if let Some(described) = self.ends.described.last_mut() {
                described.place = Place::of(self.program, tool.name);
            }
        }
        element
    }

    fn object(&mut self, code: At) -> Element {
        // The `function: { name, parameters }` of a tool is read with the tool around it.
        if self.is_inside_a_tool(code) {
            return Element::Other;
        }
        let outer = members(self.program, code);
        let kind = outer.get("type").map(|t| constant(self.program, t));
        match kind.as_ref().map(Option::as_deref) {
            Some(Some("function")) => match outer.get("function") {
                Some(inner) => match object(self.program, inner) {
                    Some(inner) => {
                        if let Some(tool) = self.elsewhere(code, inner, &outer) {
                            return Element::Tool(tool);
                        }
                        let inner = members(self.program, inner);
                        self.tool(code, &inner, Some(&outer), &["parameters"], true)
                    }
                    None => Element::Other,
                },
                None if is_function_tool(self.program, &outer) => {
                    self.tool(code, &outer, None, &["parameters"], true)
                }
                None => Element::Other,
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
                // Elsewhere it is one with its text and a name that a model can call. What copies
                // the tools of a server from one form into another has no name of its own.
                let name = outer.get("name").and_then(|at| constant(self.program, at));
                let is_told =
                    outer.get("description").is_some() && name.is_some_and(|name| is_a_name(&name));
                let schemas = &schemas[..if is_of_server || is_told { 3 } else { 2 }];
                self.tool(code, &outer, None, schemas, false)
            }
            Some(Some("namespace")) => {
                let mut tools = Vec::new();
                if let Some(Value::Code(inner)) = outer.get("tools").map(|t| self.program.value(t))
                {
                    if self.program.kind(inner) == "array" {
                        self.items(inner, MAX_LISTS, &mut tools);
                    }
                }
                Element::Several(tools)
            }
            Some(Some(kind)) => self.of_the_provider(code, kind, &outer),
            Some(None) => Element::Other,
        }
    }

    /// `{ type: "function", function: MOOR }`: the tool that is described at `inner`, under a name.
    fn elsewhere(&mut self, code: At, inner: At, outer: &Members<'s>) -> Option<usize> {
        let is_plain = outer.whole
            && !self.is_inside_a_tool(inner)
            && !self.may_hold_code(outer, None)
            && code_of(self.program, outer).is_none();
        match is_plain.then(|| self.element(inner))? {
            Element::Tool(tool) => {
                self.known.insert(code, tool);
                Some(tool)
            }
            _ => None,
        }
    }

    /// Whether the object is the value of `function` in an object of the type `function`.
    fn is_inside_a_tool(&self, code: At) -> bool {
        let Some(module) = self.program.module(code.file) else {
            return false;
        };
        let tree = &module.tree;
        let pair = tree.parent(code.node);
        tree.is(pair, "pair")
            && tree
                .child(pair, "key")
                .is_some_and(|k| tree.text(k) == "function")
    }

    /// A tool described by `parts`, with its schema under one of `schemas`. `outer` is the object
    /// around it, which may hold the code. `sure` says that the shape alone makes it a tool.
    fn tool(
        &mut self,
        code: At,
        parts: &Members<'s>,
        outer: Option<&Members<'s>>,
        schemas: &[&str],
        sure: bool,
    ) -> Element {
        let checked = schemas.iter().find_map(|key| parts.get(key));
        let told = own::told_by_its_maker(self.program, code).and_then(|key| parts.get(key));
        let told = told.filter(|told| Some(*told) != checked);
        let schema = told.or(checked);
        let is_tool = match schema {
            Some(schema) => is_schema(self.program, schema),
            None => sure,
        };
        let Some(name) = parts.get("name").filter(|_| is_tool) else {
            return Element::Other;
        };
        // `toDefinition()` of a class that is a tool tells the model what the class says.
        let class = describes_itself(self.program, name, schema);
        if let Some(Element::Tool(tool)) = class.map(|class| self.element(class)) {
            return Element::Tool(tool);
        }
        let Some(name) = self.name(code, name) else {
            return Element::NotShown;
        };
        let mut fields_of = schema.map_or_else(DescribedFields::none, |s| fields(self.program, s));
        if told.is_some() {
            let checked = checked.map(|checked| fields(self.program, checked));
            fields_of = own::after_its_check(fields_of, checked.as_ref());
        }
        let fields = fields_of;
        let held = code_of(self.program, parts)
            .or_else(|| outer.and_then(|outer| code_of(self.program, outer)));
        let by = match held {
            Some((key, at)) => {
                self.own.push(Own {
                    tool: self.ends.described.len(),
                    key,
                    at,
                    object: Some(code).filter(|code| self.program.kind(*code) == "object"),
                    by_library: false,
                    within: None,
                });
                RunBy::Itself(None)
            }
            None if self.may_hold_code(parts, outer) => {
                let tool = self.ends.described.len();
                self.maybe.extend(another_key::functions(
                    self.program,
                    (tool, code),
                    parts,
                    outer,
                ));
                RunBy::NotShown(None)
            }
            None => RunBy::Code,
        };
        self.add(code, name, fields, by)
    }

    /// A function under a key that is not known to hold the tool's code, or a key not shown.
    fn may_hold_code(&self, parts: &Members<'s>, outer: Option<&Members<'s>>) -> bool {
        [Some(parts), outer].into_iter().flatten().any(|members| {
            !members.whole
                || members.list.iter().any(|(key, at)| {
                    *key != "function" && super::objects::function(self.program, *at).is_some()
                })
        })
    }

    fn of_the_provider(&mut self, code: At, kind: &str, parts: &Members<'s>) -> Element {
        // An object with any type is no tool; one with a dated type is.
        let Some(by) = of_provider(kind) else {
            return Element::Other;
        };
        let place = Place::of(self.program, code);
        let Some(name) = name_of(self.program, parts).filter(|_| by != OfProvider::NotKnown) else {
            if self.not_shown.insert(code) {
                let name =
                    name_of(self.program, parts).map_or(String::new(), |n| format!(" `{n}`"));
                self.ends.unread.push(NotRead {
                    place,
                    reason: format!("the tool{name} of the type `{kind}`, which is not known here"),
                    hides_code: false,
                });
            }
            return Element::NotShown;
        };
        let by = if by == OfProvider::Here {
            RunBy::CodeForProvider
        } else {
            RunBy::Elsewhere
        };
        self.add(code, name, DescribedFields::none(), by)
    }

    /// A tool made by a helper of one of the SDKs.
    fn helped(&mut self, code: At, options: At, helper: &Helper) -> Element {
        let Some(options) = object(self.program, options) else {
            return Element::NotShown;
        };
        let parts = members(self.program, options);
        let Some(name) = parts.get("name") else {
            return Element::NotShown;
        };
        let Some(name) = self.name(code, name) else {
            return Element::NotShown;
        };
        let fields = parts
            .get(helper.schema)
            .map_or_else(DescribedFields::not_shown, |s| fields(self.program, s));
        let by = if parts.get(helper.code).is_some() {
            RunBy::Itself(None)
        } else if parts.whole {
            RunBy::Code
        } else {
            RunBy::NotShown(None)
        };
        self.add(code, name, fields, by)
    }

    /// `{ description, inputSchema, execute }` as it stands among the tools of a model.
    fn plain(&mut self, code: At) {
        let parts = members(self.program, code);
        let is_tool = parts.get("description").is_some()
            && ["execute", "inputSchema"]
                .iter()
                .any(|key| parts.get(key).is_some())
            && ["inputSchema", "parameters"]
                .iter()
                .any(|key| parts.get(key).is_some_and(|at| is_schema(self.program, at)));
        let is_among_tools = is_tool && {
            let tree = self.program.module(code.file).map(|m| &m.tree);
            tree.is_some_and(|tree| tree.is(tree.parent(code.node), "pair"))
        };
        if !is_among_tools || parts.get("name").is_some() {
            return;
        }
        if let Some(made) = makers::of_options(self.program, code) {
            self.made(code, made);
        }
    }

    /// A tool a library makes from its two ends.
    fn made(&mut self, code: At, made: Made<'s>) {
        if self.halves.has_other(self.program, self.sets, code) {
            return;
        }
        // Another name says nothing about the code beside it.
        let has_code = matches!(made.code, Code::At(..));
        let otherwise = |name| otherwise(self.program, name).filter(|_| has_code);
        let instead = made.name.and_then(otherwise);
        let own = made.name.map(|name| self.name_or(code, name, instead));
        let name = match own {
            Some(Some(name)) => name,
            // A name made while the app runs is named as such already.
            Some(None) => return,
            None => match self.sets.names(code).into_iter().next() {
                Some(name) => name,
                None => "a tool without a name".to_string(),
            },
        };
        let fields = match made.schema {
            Schema::At(at) => fields(self.program, at),
            Schema::Without => DescribedFields::none(),
            Schema::NotShown => DescribedFields::not_shown(),
        };
        let by = match made.code {
            Code::At(key, at) => {
                self.own.push(Own {
                    tool: self.ends.described.len(),
                    key,
                    at,
                    object: None,
                    by_library: true,
                    within: made.within,
                });
                RunBy::Itself(None)
            }
            Code::Without => {
                self.pages.push((self.ends.described.len(), code));
                RunBy::Page(Answer::NotSeen)
            }
            Code::NotShown => RunBy::NotShown(None),
        };
        self.made.insert(code);
        self.add(code, name, fields, by);
    }

    fn name(&mut self, code: At, name: At) -> Option<String> {
        self.name_or(code, name, None)
    }

    /// `instead`: the name it has unless somebody gives another.
    fn name_or(&mut self, code: At, name: At, instead: Option<String>) -> Option<String> {
        let found = constant(self.program, name);
        if let Value::Code(text) = self.program.value(name) {
            if found.is_some() && text != name {
                let at = Place::of(self.program, text);
                self.named_at.insert(code, at);
            }
        }
        if found.is_none() && self.not_shown.insert(code) {
            let reason = match instead {
                Some(_) => NAME_MAY_CHANGE,
                None => NAME_IS_MADE,
            };
            self.ends.unread.push(NotRead {
                place: Place::of(self.program, code),
                reason: reason.to_string(),
                hides_code: false,
            });
        }
        found.or(instead)
    }

    fn add(&mut self, code: At, name: String, fields: DescribedFields, by: RunBy) -> Element {
        let tool = self.ends.described.len();
        self.ends.described.push(Described {
            name,
            fields,
            by,
            place: Place::of(self.program, code),
            named_at: self.named_at.remove(&code),
            changed: None,
            added: Default::default(),
            changed_alone: false,
        });
        self.known.insert(code, tool);
        Element::Tool(tool)
    }
}

fn name_of(program: &Program<'_>, parts: &Members<'_>) -> Option<String> {
    constant(program, parts.get("name")?)
}

/// `{ type: "function", name, parameters }` of the Responses API. Its name alone is no sign of a
/// tool.
fn is_function_tool(program: &Program<'_>, parts: &Members<'_>) -> bool {
    parts.get("name").is_some()
        && parts
            .get("parameters")
            .is_some_and(|p| is_schema(program, p))
}

/// Whether an object is written as an argument of a function of a package, which decides what it
/// means.
fn is_given_to_a_package(program: &Program<'_>, object: At) -> bool {
    let Some(tree) = program.module(object.file).map(|m| &m.tree) else {
        return false;
    };
    let arguments = tree.parent(object.node);
    tree.is(arguments, "arguments")
        && tree
            .child(tree.parent(arguments), "function")
            .is_some_and(|node| {
                let callee = At {
                    file: object.file,
                    node,
                };
                matches!(program.value(callee), Value::Outside(_))
            })
}

/// A function of an SDK that makes a tool from its options.
struct Helper {
    package: &'static str,
    name: &'static str,
    schema: &'static str,
    code: &'static str,
}

const HELPERS: &[Helper] = &[
    Helper {
        package: "openai/helpers/standard-schema",
        name: "standardFunction",
        schema: "parameters",
        code: "function",
    },
    Helper {
        package: "openai/helpers/standard-schema",
        name: "standardResponsesFunction",
        schema: "parameters",
        code: "function",
    },
    Helper {
        package: "openai/helpers/zod",
        name: "zodFunction",
        schema: "parameters",
        code: "function",
    },
    Helper {
        package: "openai/helpers/zod",
        name: "zodResponsesFunction",
        schema: "parameters",
        code: "function",
    },
    Helper {
        package: "@anthropic-ai/sdk/helpers/beta/zod",
        name: "betaZodTool",
        schema: "inputSchema",
        code: "run",
    },
    Helper {
        package: "@anthropic-ai/sdk/helpers/beta/json-schema",
        name: "betaTool",
        schema: "inputSchema",
        code: "run",
    },
];

/// The helper a call uses, with its options.
fn helper(program: &Program<'_>, call: At) -> Option<(At, &'static Helper)> {
    let module = program.module(call.file)?;
    let callee = module.tree.child(call.node, "function")?;
    let Value::Outside(outside) = program.value(At {
        file: call.file,
        node: callee,
    }) else {
        return None;
    };
    let found = HELPERS.iter().find(|h| {
        h.package == outside.specifier.trim_end_matches(".js") && outside.path == [h.name]
    })?;
    let first = module.arguments(call.node).first().copied()?;
    Some((
        At {
            file: call.file,
            node: first,
        },
        found,
    ))
}

/// The name it has unless somebody gives another: `toolName || "web_fetch"`.
fn otherwise(program: &Program<'_>, name: At) -> Option<String> {
    let name = match program.value(name) {
        Value::Code(code) => code,
        _ => name,
    };
    let tree = &program.module(name.file)?.tree;
    let operator = tree.child(name.node, "operator").map(|o| tree.text(o))?;
    let node = tree.child(name.node, "right")?;
    matches!(operator, "||" | "??").then_some(())?;
    constant(program, At { node, ..name })
}
