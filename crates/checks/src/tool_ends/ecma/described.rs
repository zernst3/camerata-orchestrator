//! The tools a list gives a model, as the code writes them out.

use std::collections::{HashMap, HashSet};

use super::makers::{self, Code, Made, Schema};
use super::objects::{code_of, constant, members, object, Members};
use super::parts;
use super::schema::{fields, is_schema};
use super::sets::Sets;
use crate::client_server::syntax::{At, Program, Value};
use crate::client_server::Place;
use crate::tool_ends::form::{
    Answer, Described, DescribedFields, NotRead, RunBy, ToolEnds, ToolList,
};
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
    /// A library runs it and hands it the arguments first. Otherwise a call in the code says what
    /// it gets.
    pub(super) by_library: bool,
}

struct Reader<'p, 's> {
    program: &'p Program<'s>,
    sets: &'p Sets<'p, 's>,
    ends: ToolEnds,
    own: Vec<Own<'s>>,
    /// The tool written at each place, so one in two lists is one tool.
    known: HashMap<At, usize>,
    /// Those a library runs. It gets them as they are.
    made: HashSet<At>,
    not_shown: HashSet<At>,
}

/// The tools and the lists. What the code beside a description reads is filled in later.
pub(super) fn read<'s>(program: &Program<'s>, sets: &Sets<'_, 's>) -> (ToolEnds, Vec<Own<'s>>) {
    let mut reader = Reader {
        program,
        sets,
        ends: ToolEnds::default(),
        own: Vec::new(),
        known: HashMap::new(),
        made: HashSet::new(),
        not_shown: HashSet::new(),
    };
    for (file, module) in program.files() {
        for node in module.tree.subtree(module.tree.root()) {
            let at = At { file, node };
            match module.tree.kind(node) {
                "array" => reader.list(at),
                // A tool that stands in no list the code writes out.
                "object" if !is_given_to_a_package(program, at) => {
                    if matches!(reader.element(at), Element::Other) {
                        reader.plain(at);
                    }
                }
                "call_expression" if helper(program, at).is_some() => {
                    reader.element(at);
                }
                "call_expression" => {
                    if let Some(made) = makers::made(program, at) {
                        reader.made(at, made);
                    }
                }
                _ => {}
            }
        }
    }
    let mut written = reader.known.clone();
    written.retain(|at, _| !reader.made.contains(at));
    parts::read(program, &written, &mut reader.ends.described);
    (reader.ends, reader.own)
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

    fn items(&mut self, array: At, left: usize, tools: &mut Vec<usize>) {
        let (Some(module), Some(left)) = (self.program.module(array.file), left.checked_sub(1))
        else {
            return;
        };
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
            let Value::Code(code) = self.program.value(item) else {
                continue;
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
        match self.program.kind(code) {
            "object" => self.object(code),
            "call_expression" => match helper(self.program, code) {
                Some((options, helper)) => self.helped(code, options, helper),
                None => Element::Other,
            },
            _ => Element::Other,
        }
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
                self.tool(code, &outer, None, &["input_schema", "parameters"], false)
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
        let schema = schemas.iter().find_map(|key| parts.get(key));
        let is_tool = match schema {
            Some(schema) => is_schema(self.program, schema),
            None => sure,
        };
        let Some(name) = parts.get("name").filter(|_| is_tool) else {
            return Element::Other;
        };
        let Some(name) = self.name(code, name) else {
            return Element::NotShown;
        };
        let fields = schema.map_or_else(DescribedFields::none, |s| fields(self.program, s));
        let held = code_of(self.program, parts)
            .or_else(|| outer.and_then(|outer| code_of(self.program, outer)));
        let by = match held {
            Some((key, at)) => {
                self.own.push(Own {
                    tool: self.ends.described.len(),
                    key,
                    at,
                    by_library: false,
                });
                RunBy::Itself(None)
            }
            None if self.may_hold_code(parts, outer) => RunBy::NotShown,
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
            RunBy::NotShown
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
        let own = made.name.map(|name| self.name(code, name));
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
                    by_library: true,
                });
                RunBy::Itself(None)
            }
            Code::Without => RunBy::Page(Answer::NotSeen),
            Code::NotShown => RunBy::NotShown,
        };
        self.made.insert(code);
        self.add(code, name, fields, by);
    }

    fn name(&mut self, code: At, name: At) -> Option<String> {
        let found = constant(self.program, name);
        if found.is_none() && self.not_shown.insert(code) {
            self.ends.unread.push(NotRead {
                place: Place::of(self.program, code),
                reason: "the name of a tool is made while the app runs".to_string(),
                hides_code: false,
            });
        }
        found
    }

    fn add(&mut self, code: At, name: String, fields: DescribedFields, by: RunBy) -> Element {
        let tool = self.ends.described.len();
        self.ends.described.push(Described {
            name,
            fields,
            by,
            place: Place::of(self.program, code),
            changed: None,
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
