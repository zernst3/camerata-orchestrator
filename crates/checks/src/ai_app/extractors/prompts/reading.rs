//! Reading each call site once: find its call in the file again, read the positions that carry
//! a prompt or data, and trace each one. The prompt extractor and the inputs extractor both
//! work from what this returns, so each file is parsed once for both.

use std::collections::BTreeMap;
use std::collections::HashMap;

use tree_sitter::Node;

use super::form::{Expr, Member};
use super::keys::{
    role_of_key, AI_SDK_MODULE, AI_SDK_TEXT_KEYS, DATA_KEYS, INSTRUCTION_KEYS, INSTRUCTION_ROLES,
    NESTED_OPTION_KEYS, NON_TEXT_MESSAGE_KEYS,
};
use super::kind::classify;
use super::trace::{Lang, Scope, Tracer, Val};
use super::{lower_ecma, lower_python};
use crate::ai_app::inventory::{
    AiInventory, CallSite, EntryId, Language, LineSpan, PromptRef, PromptRole, Reason, Traced,
};
use crate::arch_checker::RepoView;
use crate::extract::ecma_walk::{descendants, parse_path};
use crate::model_calls::table::{self, SdkLang};

/// What the reader found for one call site.
#[derive(Debug, Clone)]
pub(crate) struct SiteReading {
    pub id: EntryId,
    pub prompts: Traced<PromptRef>,
    pub inputs: InputReading,
}

/// What reaches one call, for the inputs extractor: each position's line and values, and why
/// the positions could not be read whole, when they could not.
#[derive(Debug, Clone, Default)]
pub(crate) struct InputReading {
    pub file: String,
    pub pieces: Vec<(u32, Vec<Val>)>,
    pub gap: Option<Reason>,
}

/// Read every call site of `map` from the files of `repo`.
pub(crate) fn read(repo: &RepoView<'_>, map: &AiInventory) -> Vec<SiteReading> {
    let mut by_file: BTreeMap<&str, Vec<&CallSite>> = BTreeMap::new();
    for site in map.call_sites() {
        by_file
            .entry(site.location().file.as_str())
            .or_default()
            .push(site);
    }
    let mut out = Vec::new();
    for (path, sites) in by_file {
        let source = repo
            .files
            .iter()
            .find(|(p, _)| p == path)
            .map(|(_, s)| s.as_str());
        match source {
            Some(source) => out.extend(read_file(path, source, &sites, repo.files)),
            None => out.extend(sites.iter().map(|s| {
                unread(
                    s,
                    "the file was not among the files the prompt reader was given, so its prompts \
                     and inputs are not traced",
                )
            })),
        }
    }
    out
}

/// A site whose call could not be read, with the reason on both lists.
fn unread(site: &CallSite, why: &str) -> SiteReading {
    let reason = because(why);
    SiteReading {
        id: site.id().clone(),
        prompts: Traced::partial(Vec::new(), reason.clone()),
        inputs: InputReading {
            file: site.location().file.as_str().to_string(),
            pieces: Vec::new(),
            gap: Some(reason),
        },
    }
}

fn read_file(
    path: &str,
    source: &str,
    sites: &[&CallSite],
    files: &[(String, String)],
) -> Vec<SiteReading> {
    let language = sites.first().map(|s| s.language);
    let lang = match language {
        Some(Language::Python) => Lang::Python,
        _ => Lang::Ecma,
    };
    let tree = match lang {
        Lang::Python => crate::extract::python::parse(source),
        Lang::Ecma => parse_path(path, source),
    };
    let Some(tree) = tree else {
        return sites
            .iter()
            .map(|s| {
                unread(
                    s,
                    "the file is nested too deeply to read again, so its prompts and inputs are \
                     not traced",
                )
            })
            .collect();
    };
    let (form, index) = match lang {
        Lang::Python => lower_python::file(&tree, source),
        Lang::Ecma => lower_ecma::file(&tree, source),
    };
    let tracer = Tracer::new(&form, lang);
    let calls: Vec<Node<'_>> = descendants(tree.root_node())
        .into_iter()
        .filter(|n| match lang {
            Lang::Python => lower_python::is_call(*n),
            Lang::Ecma => lower_ecma::is_call(*n),
        })
        .collect();
    let names = model_call_names(lang);
    sites
        .iter()
        .map(|site| {
            let Some(node) = call_at(&calls, site, source, &names) else {
                return unread(
                    site,
                    "the call could not be found again in its file, so its prompts and inputs are \
                     not traced",
                );
            };
            let call = match lang {
                Lang::Python => lower_python::expr(node, source),
                Lang::Ecma => lower_ecma::expr(node, source),
            };
            let function = match lang {
                Lang::Python => lower_python::enclosing(node, &index),
                Lang::Ecma => lower_ecma::enclosing(node, &index),
            };
            read_site(site, &call, &tracer, &Scope::at(function), path, files)
        })
        .collect()
}

/// Read one call: its positions, then each position's kind and values.
fn read_site(
    site: &CallSite,
    call: &Expr,
    tracer: &Tracer<'_>,
    scope: &Scope,
    path: &str,
    files: &[(String, String)],
) -> SiteReading {
    let positions = positions(call, tracer, scope);
    let mut prompts = Vec::new();
    let mut pieces = Vec::new();
    for piece in &positions.pieces {
        tracer.reset_budget();
        let vals = tracer.values(&piece.expr, scope);
        if let Some(role) = piece.role {
            let read = classify(&piece.expr, &vals, tracer, scope, path, files);
            prompts.push(PromptRef {
                role,
                span: LineSpan {
                    file: site.location().file.clone(),
                    start_line: read.at.start,
                    end_line: read.at.end,
                },
                kind: read.kind,
                size: read.size,
                includes_input: read.includes_input,
                note: read.note,
            });
        }
        pieces.push((piece.expr.at().start, vals));
    }
    let has_prompt = positions.pieces.iter().any(|p| p.role.is_some());
    let gap = positions.gap.clone().or_else(|| {
        (!positions.prompt_key && !has_prompt).then(|| {
            because(
                "no prompt is passed at this call: the prompt may be passed later to a model \
                 object the call makes, or in an argument this extractor does not read, which is \
                 not followed",
            )
        })
    });
    let prompts = match &gap {
        Some(reason) => Traced::partial(prompts, reason.clone()),
        None => Traced::complete(prompts),
    };
    SiteReading {
        id: site.id().clone(),
        prompts,
        inputs: InputReading {
            file: site.location().file.as_str().to_string(),
            pieces,
            gap,
        },
    }
}

/// One position of a call that carries a prompt (`role` set) or data (`role` is `None`).
#[derive(Debug, Clone)]
struct Piece {
    role: Option<PromptRole>,
    expr: Expr,
}

/// The positions of a call, whether it names a prompt key at all, and why the positions could
/// not be read whole.
#[derive(Debug, Clone, Default)]
struct Positions {
    pieces: Vec<Piece>,
    prompt_key: bool,
    gap: Option<Reason>,
    /// The called function comes from the Vercel AI SDK, so [`AI_SDK_TEXT_KEYS`] carry text.
    ai_sdk: bool,
}

impl Positions {
    fn spread(&mut self) {
        self.gap.get_or_insert_with(|| {
            because(
                "the call's options include a spread or keyword unpacking (`...` or `**`) of a \
                 value this extractor does not read, so a prompt or input passed there is not \
                 traced",
            )
        });
    }

    fn options_from_outside(&mut self) {
        self.gap.get_or_insert_with(|| {
            because(
                "the call's options come from a value outside this function, so its prompts and \
                 inputs are not traced",
            )
        });
    }
}

/// Read the positions of a call expression.
fn positions(call: &Expr, tracer: &Tracer<'_>, scope: &Scope) -> Positions {
    let mut out = Positions::default();
    let Expr::Call { callee, args, .. } = call else {
        out.options_from_outside();
        return out;
    };
    out.ai_sdk = callee
        .call_chain()
        .first()
        .and_then(|root| tracer.form.imports.get(root))
        .is_some_and(|module| module == AI_SDK_MODULE);
    let mut first_positional = true;
    for arg in args {
        match (&arg.key, &arg.value) {
            (Some(key), value) => key_value(key, value, tracer, scope, &mut out),
            (None, Expr::Spread { .. }) => out.spread(),
            (None, Expr::Object { members, .. }) => options(members, tracer, scope, &mut out),
            (None, value) if tracer.lang == Lang::Ecma && first_positional => {
                match resolve_object(value, tracer, scope) {
                    Some(members) => options(members, tracer, scope, &mut out),
                    None if matches!(value, Expr::Text { .. } | Expr::Template { .. }) => {
                        message(value, &mut out)
                    }
                    None => out.options_from_outside(),
                }
            }
            (None, value) => message(value, &mut out),
        }
        if arg.key.is_none() {
            first_positional = false;
        }
    }
    out
}

/// A plain argument that carries text.
fn message(value: &Expr, out: &mut Positions) {
    out.prompt_key = true;
    out.pieces.push(Piece {
        role: Some(PromptRole::Messages),
        expr: value.clone(),
    });
}

/// The members of an options object written in the same function as `value`, when it is one.
fn resolve_object<'e>(value: &'e Expr, tracer: &Tracer<'e>, scope: &Scope) -> Option<&'e [Member]> {
    let mut current = value;
    for _ in 0..8 {
        match current {
            Expr::Object { members, .. } => return Some(members),
            Expr::Name { name, .. } => current = tracer.single_binding(name, scope)?,
            _ => return None,
        }
    }
    None
}

/// The members of an options object.
fn options(members: &[Member], tracer: &Tracer<'_>, scope: &Scope, out: &mut Positions) {
    for member in members {
        match &member.key {
            None => out.spread(),
            Some(key) => key_value(key, &member.value, tracer, scope, out),
        }
    }
}

/// One option: a prompt key, a nested options object, a data key, or nothing to read.
fn key_value(key: &str, value: &Expr, tracer: &Tracer<'_>, scope: &Scope, out: &mut Positions) {
    let ai_sdk_text = out.ai_sdk && AI_SDK_TEXT_KEYS.contains(&key);
    let role = role_of_key(key).or(ai_sdk_text.then_some(PromptRole::Messages));
    if let Some(role) = role {
        out.prompt_key = true;
        match value {
            Expr::Array { items, .. } => {
                for item in items {
                    list_item(role, item, out);
                }
            }
            other => out.pieces.push(Piece {
                role: Some(role),
                expr: other.clone(),
            }),
        }
    } else if NESTED_OPTION_KEYS.contains(&key) {
        if let Some(members) = resolve_object(value, tracer, scope) {
            for member in members {
                match &member.key {
                    None => out.spread(),
                    Some(k) if INSTRUCTION_KEYS.contains(&k.as_str()) => {
                        key_value(k, &member.value, tracer, scope, out)
                    }
                    Some(_) => {}
                }
            }
        }
    } else if DATA_KEYS.contains(&key) {
        out.pieces.push(Piece {
            role: None,
            expr: value.clone(),
        });
    }
}

/// One item of a message list or of an instruction given as blocks.
fn list_item(role: PromptRole, item: &Expr, out: &mut Positions) {
    match item {
        Expr::Object { members, at } => {
            let spoken = members
                .iter()
                .find(|m| m.key.as_deref() == Some("role"))
                .map(|m| &m.value);
            let role = match spoken {
                Some(Expr::Text { value, .. }) if INSTRUCTION_ROLES.contains(&value.as_str()) => {
                    PromptRole::Instruction
                }
                Some(_) if role == PromptRole::Instruction => PromptRole::Instruction,
                Some(_) => PromptRole::Messages,
                None => role,
            };
            let mut texts: Vec<Expr> = Vec::new();
            for member in members {
                match member.key.as_deref() {
                    None => out.spread(),
                    Some(k) if NON_TEXT_MESSAGE_KEYS.contains(&k) => {}
                    Some(_) => texts.push(member.value.clone()),
                }
            }
            let expr = match texts.len() {
                0 => return,
                1 => texts.remove(0),
                _ => Expr::Other {
                    parts: texts,
                    at: *at,
                },
            };
            out.pieces.push(Piece {
                role: Some(role),
                expr,
            });
        }
        Expr::Spread { value, .. } => out.pieces.push(Piece {
            role: Some(role),
            expr: value.as_ref().clone(),
        }),
        other => out.pieces.push(Piece {
            role: Some(role),
            expr: other.clone(),
        }),
    }
}

/// The call node of a site: a call starting at the site's line and column. Several can start
/// there (`getClient().chat.completions.create(...)`, `create(...).then(...)`): the one whose
/// callee ends in a name the SDK table lists wins, then the smallest.
fn call_at<'t>(
    calls: &[Node<'t>],
    site: &CallSite,
    source: &str,
    names: &[&str],
) -> Option<Node<'t>> {
    let at = site.location();
    let mut candidates: Vec<Node<'t>> = calls
        .iter()
        .copied()
        .filter(|n| {
            let start = n.start_position();
            u32::try_from(start.row + 1).ok() == Some(at.line)
                && u32::try_from(start.column + 1).ok() == Some(at.column)
        })
        .collect();
    candidates.sort_by_key(|n| n.byte_range().len());
    let listed = candidates.iter().copied().find(|n| {
        n.child_by_field_name("function")
            .or_else(|| n.child_by_field_name("constructor"))
            .and_then(|c| source.get(c.byte_range()))
            .is_some_and(|callee| {
                let last = callee.rsplit('.').next().unwrap_or(callee).trim();
                names.contains(&last)
            })
    });
    listed.or_else(|| candidates.first().copied())
}

/// Every last name segment of a method, constructor or function the SDK table lists.
fn model_call_names(lang: Lang) -> Vec<&'static str> {
    let sdk_lang = match lang {
        Lang::Python => SdkLang::Python,
        Lang::Ecma => SdkLang::Ecma,
    };
    let mut out: Vec<&'static str> = Vec::new();
    for sdk in table::sdks_for(sdk_lang) {
        for shape in sdk
            .methods
            .iter()
            .chain(sdk.constructors)
            .chain(sdk.functions)
        {
            out.push(shape.name.rsplit('.').next().unwrap_or(shape.name));
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The readings in the order of `map`'s call sites.
pub(crate) fn in_map_order(
    map: &AiInventory,
    readings: Vec<SiteReading>,
) -> Vec<Option<SiteReading>> {
    let mut by_id: HashMap<EntryId, SiteReading> =
        readings.into_iter().map(|r| (r.id.clone(), r)).collect();
    map.call_sites()
        .iter()
        .map(|s| by_id.remove(s.id()))
        .collect()
}

pub(crate) fn because(text: impl Into<String>) -> Reason {
    Reason::new(text).unwrap_or_else(|_| Reason::not_extracted())
}
