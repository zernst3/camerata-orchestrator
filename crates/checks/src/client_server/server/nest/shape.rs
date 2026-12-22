//! The fields a Nest method needs and gives, from the classes its signature names.

use std::collections::BTreeMap;

use super::controllers::base_of;
use super::settings::{checks, Checks};
use super::{arguments, callee_of, of_nest};
use crate::client_server::app::slot::{setting, Slot};
use crate::client_server::fields::Fields;
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::server::refusals::{may_ask_for_more, Given, Listed};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// The decorators of a parameter or a property: the name and the call.
fn decorators(program: &Program<'_>, of: At) -> Vec<At> {
    let Some(module) = program.module(of.file) else {
        return Vec::new();
    };
    let tree = &module.tree;
    tree.children(of.node)
        .filter(|n| tree.is(*n, "decorator"))
        .filter_map(|d| tree.children(d).next())
        .map(|node| At {
            file: of.file,
            node,
        })
        .collect()
}

fn parameters(program: &Program<'_>, method: At) -> Vec<At> {
    let Some(module) = program.module(method.file) else {
        return Vec::new();
    };
    let list = module.tree.child(method.node, "parameters");
    list.into_iter()
        .flat_map(|list| module.tree.children(list).collect::<Vec<_>>())
        .map(|node| At {
            file: method.file,
            node,
        })
        .collect()
}

/// The fields a request is refused without.
///
/// A class refuses nothing by itself: only `ValidationPipe` compares the body with it (read
/// 2026-12-22 on https://docs.nestjs.com/techniques/validation).
pub(super) fn needs(program: &Program<'_>, method: At, all: Checks, own_pipe: bool) -> Fields {
    let mut fields = Fields::none();
    // What holds a part of the request, with the names it holds or `None` for a single one.
    let mut given: Vec<(NodeId, Option<Fields>)> = Vec::new();
    let mut answers: Option<&str> = None;
    for parameter in parameters(program, method) {
        let pattern = program
            .module(parameter.file)
            .and_then(|m| m.tree.child(parameter.node, "pattern"));
        for decorator in decorators(program, parameter) {
            let name = callee_of(program, decorator).and_then(|c| of_nest(program, c));
            let arguments = arguments(program, decorator);
            let has_key = arguments.first().is_some_and(|a| is_text(program, *a));
            match name {
                Some("Body") => {
                    let body = of_body(program, parameter, &arguments, all, own_pipe);
                    fields.extend(&body);
                    given.extend(pattern.map(|p| (p, Some(body).filter(|_| !has_key))));
                }
                Some("Query" | "UploadedFile" | "UploadedFiles") => {
                    // A pipe may refuse a request without it.
                    let has_pipe = arguments.len() > usize::from(has_key) || own_pipe;
                    let is_checked = name == Some("Query")
                        && match all {
                            Checks::Nothing => false,
                            Checks::ByClass => {
                                !has_key && class_of(program, parameter, "type").is_some()
                            }
                            Checks::NotShown => true,
                        };
                    fields.complete &= !has_pipe && !is_checked;
                    given.extend(pattern.map(|p| (p, None)));
                }
                Some("Res" | "Response") => {
                    answers = pattern.map(|node| {
                        program.text(At {
                            file: parameter.file,
                            node,
                        })
                    });
                }
                Some("Param" | "Headers" | "Ip" | "HostParam" | "Session" | "Next") => {}
                // The method reads the request by itself, or a decorator of its own does.
                _ => fields.complete = false,
            }
        }
    }
    fields.complete = fields.complete && !refuses_more(program, method, &fields, &given, answers);
    fields
}

/// Whether the method itself refuses a request without a field that is not in the list.
fn refuses_more(
    program: &Program<'_>,
    method: At,
    fields: &Fields,
    given: &[(NodeId, Option<Fields>)],
    answers: Option<&str>,
) -> bool {
    let Some(module) = program.module(method.file) else {
        return true;
    };
    let tree = &module.tree;
    let given: Vec<Given<'_>> = given
        .iter()
        .map(|(pattern, names)| Given {
            pattern: *pattern,
            listed: match names {
                Some(names) => Listed::Names(&names.names),
                None if fields.names.contains(tree.text(*pattern)) => Listed::Whole,
                None => Listed::Nothing,
            },
        })
        .collect();
    may_ask_for_more(tree, method.node, &given, |node| match tree.kind(node) {
        "throw_statement" => true,
        "call_expression" => {
            let called = tree.child(node, "function").map_or("", |f| tree.text(f));
            let member = called.rsplit('.').next().unwrap_or(called);
            let first = module.arguments(node).first().map(|a| tree.text(*a));
            match member {
                "reject" => called == "Promise.reject",
                // `next(error)`.
                "next" => called == "next" && first.is_some(),
                "status" | "sendStatus" | "code" | "writeHead" => {
                    answers.is_some_and(|name| called.starts_with(name))
                        && !first.is_some_and(|s| s.starts_with(['2', '3']))
                }
                _ => false,
            }
        }
        // `res.statusCode = 400`.
        "assignment_expression" => tree
            .child(node, "left")
            .is_some_and(|l| tree.text(l).ends_with(".statusCode")),
        _ => false,
    })
}

fn is_text(program: &Program<'_>, at: At) -> bool {
    matches!(program.kind(at), "string" | "template_string")
}

fn of_body(
    program: &Program<'_>,
    parameter: At,
    given: &[At],
    all: Checks,
    own_pipe: bool,
) -> Fields {
    let (key, pipes) = match given.split_first() {
        Some((first, rest)) if is_text(program, *first) => {
            (Some(plain_key(program.text(*first))), rest)
        }
        _ => (None, given),
    };
    if let Some(key) = key {
        // `@Body("id", ParseIntPipe)` refuses a missing one; without a pipe nothing does.
        return match pipes {
            [] if own_pipe || all == Checks::NotShown => Fields::not_shown(),
            [] => Fields::none(),
            [only] => match program.value(*only) {
                Value::Outside(o)
                    if o.specifier == "@nestjs/common"
                        && o.path.last().is_some_and(|n| n.starts_with("Parse")) =>
                {
                    [key.to_string()].into_iter().collect()
                }
                _ => Fields::not_shown(),
            },
            _ => Fields::not_shown(),
        };
    }
    let checked = match pipes {
        [] => all == Checks::ByClass && !own_pipe,
        [only] => checks(program, *only) == Checks::ByClass,
        _ => false,
    };
    let class = class_of(program, parameter, "type").filter(|_| checked);
    class.map_or_else(Fields::not_shown, |class| required(program, class))
}

/// The class a type names: `Cat`, and `Promise<Cat>` and `Observable<Cat>` for what is waited for.
fn class_of(program: &Program<'_>, of: At, field: &str) -> Option<At> {
    let module = program.module(of.file)?;
    let tree = &module.tree;
    let mut node = tree.children(tree.child(of.node, field)?).next()?;
    for _ in 0..MAX_FOLLOW {
        match tree.kind(node) {
            "type_identifier" => {
                return program.class_named(At {
                    file: of.file,
                    node,
                })
            }
            "generic_type" => {
                let name = tree.child(node, "name").map_or("", |n| tree.text(n));
                if !matches!(name, "Promise" | "Observable") {
                    return None;
                }
                let inner = tree.child(node, "type_arguments")?;
                node = tree.children(inner).next()?;
            }
            _ => return None,
        }
    }
    None
}

/// The properties of `class` and of the classes it extends, each handed to `read`. False when a
/// base class is not shown.
fn properties(program: &Program<'_>, class: At, mut read: impl FnMut(At, &str, bool)) -> bool {
    let mut at = class;
    for _ in 0..MAX_FOLLOW {
        let Some(module) = program.module(at.file) else {
            return false;
        };
        let tree = &module.tree;
        let body = tree.child(at.node, "body");
        let mut before: Vec<NodeId> = Vec::new();
        for member in body.into_iter().flat_map(|b| tree.children(b)) {
            if tree.is(member, "decorator") {
                before.push(member);
                continue;
            }
            let hidden = !std::mem::take(&mut before).is_empty();
            let is_property = matches!(
                tree.kind(member),
                "public_field_definition" | "field_definition"
            );
            let name = tree
                .child(member, "name")
                .or_else(|| tree.child(member, "property"));
            if let Some(name) = name.filter(|_| is_property) {
                let member = At {
                    file: at.file,
                    node: member,
                };
                read(member, plain_key(tree.text(name)), hidden);
            }
        }
        match base_of(program, at) {
            Ok(None) => return true,
            Ok(Some(base)) => at = base,
            Err(base) => return is_partial(program, base),
        }
    }
    false
}

/// `PartialType(CreateCat)` makes every property of the base optional.
fn is_partial(program: &Program<'_>, base: At) -> bool {
    callee_of(program, base).is_some_and(|callee| {
        matches!(program.value(callee), Value::Outside(o)
            if o.specifier.starts_with("@nestjs/") && o.path.last() == Some(&"PartialType"))
    })
}

fn required(program: &Program<'_>, class: At) -> Fields {
    let mut fields = Fields::none();
    // What each class says about a property, the nearest first.
    let mut all: BTreeMap<String, Vec<Rules>> = BTreeMap::new();
    let mut all_shown = true;
    let whole = properties(program, class, |property, name, hidden| {
        all_shown &= !hidden;
        let rules = rules(program, property);
        all.entry(name.to_string()).or_default().push(rules);
    });
    for (name, rules) in &all {
        match is_needed(rules) {
            Some(true) => fields.add(name),
            Some(false) => {}
            None => all_shown = false,
        }
    }
    fields.complete &= whole && all_shown;
    fields
}

/// What one class says about one property.
#[derive(Debug, Default, Clone, Copy)]
struct Rules {
    /// `note = "a"`: the class made of the body has it.
    has_default: bool,
    is_optional: bool,
    /// A rule refuses a request without it.
    refuses: bool,
    /// There is a rule that is not known to refuse one.
    has_others: bool,
    /// Something on it is not read.
    is_open: bool,
}

/// Whether a request without the property is refused, or `None` when that is not shown. The rules
/// of a base class hold as well (asked of class-validator 0.15.1 on 2026-12-22). `note?: string`
/// is for the compiler alone.
fn is_needed(rules: &[Rules]) -> Option<bool> {
    let (nearest, bases) = rules.split_first()?;
    if nearest.has_default || rules.iter().any(|r| r.is_optional) {
        return Some(false);
    }
    // Whether the value of the base is still there when the property is written again is a
    // setting of the compiler.
    if rules.iter().any(|r| r.is_open) || bases.iter().any(|r| r.has_default) {
        return None;
    }
    // One rule that refuses it is enough, whatever the others beside it say.
    if nearest.refuses {
        return Some(true);
    }
    if rules.iter().any(|r| r.has_others) {
        return None;
    }
    Some(bases.iter().any(|r| r.refuses))
}

fn rules(program: &Program<'_>, property: At) -> Rules {
    let mut rules = Rules::default();
    let Some(module) = program.module(property.file) else {
        rules.is_open = true;
        return rules;
    };
    rules.has_default = module
        .tree
        .child(property.node, "value")
        .is_some_and(|v| !matches!(module.tree.text(v), "undefined" | "null"));
    for decorator in decorators(program, property) {
        let named = callee_of(program, decorator).unwrap_or(decorator);
        let Value::Outside(o) = program.value(named) else {
            // A decorator of the repository may check it or let it be left out.
            rules.is_open = true;
            continue;
        };
        let name = o.path.last().copied().unwrap_or_default();
        match (o.specifier, name) {
            ("class-validator", "IsOptional") if holds_for_all(program, decorator) => {
                rules.is_optional = true;
            }
            // Needed for some requests and not for others.
            ("class-validator", "IsOptional" | "ValidateIf") => rules.is_open = true,
            ("class-validator", name) => {
                rules.is_open |= !holds_for_all(program, decorator);
                rules.refuses |= refuses_a_missing_one(name);
                rules.has_others |= !refuses_a_missing_one(name) && name != "Allow";
            }
            // It may put a value in the place of a missing one.
            ("class-transformer", "Transform") => rules.is_open = true,
            ("class-transformer" | "@nestjs/swagger", _) => {}
            _ => rules.is_open = true,
        }
    }
    rules
}

/// The rules that refuse a missing value. `ValidateNested`, `IsEmpty` and `NotEquals` do not.
fn refuses_a_missing_one(rule: &str) -> bool {
    matches!(
        rule,
        "IsDefined"
            | "IsNotEmpty"
            | "IsString"
            | "IsNumber"
            | "IsInt"
            | "IsPositive"
            | "IsBoolean"
            | "IsArray"
            | "IsObject"
            | "IsDate"
            | "IsDateString"
            | "IsEnum"
            | "IsIn"
            | "IsEmail"
            | "IsUUID"
            | "IsUrl"
            | "IsNumberString"
            | "Min"
            | "Max"
            | "MinLength"
            | "MaxLength"
            | "Length"
            | "Matches"
            | "ArrayNotEmpty"
            | "ArrayMinSize"
            | "ArrayMaxSize"
    )
}

/// Whether a rule holds for every request: it is given no `groups`, and its options are shown.
fn holds_for_all(program: &Program<'_>, rule: At) -> bool {
    arguments(program, rule)
        .into_iter()
        .all(|given| match program.value(given) {
            Value::Code(at) if program.kind(at) == "object" => {
                matches!(setting(program, given, "groups"), Slot::Absent)
            }
            Value::Code(at) => program.kind(at) != "spread_element",
            Value::Outside(_) => true,
            _ => false,
        })
}

/// The fields of the answer: those of the returned object, or of the class the signature names.
pub(super) fn gives(program: &Program<'_>, method: At) -> Fields {
    let takes_response = parameters(program, method).iter().any(|p| {
        decorators(program, *p).iter().any(|d| {
            let name = callee_of(program, *d).and_then(|c| of_nest(program, c));
            matches!(name, Some("Res" | "Response"))
        })
    });
    // The method answers by itself, with whatever its framework takes.
    if takes_response {
        return Fields::not_shown();
    }
    if let Some(class) = class_of(program, method, "return_type") {
        let mut fields = Fields::none();
        properties(program, class, |_, name, _| fields.add(name));
        // The type is no list of what is sent: `{ ...cat, more }` fits it as well.
        fields.complete = false;
        return fields;
    }
    let returns = program.returns(method);
    if returns.is_empty() {
        return Fields::not_shown();
    }
    let mut fields = Fields::none();
    for returned in returns {
        let (names, complete) = crate::client_server::app::fields::keys(program, returned);
        fields.extend(&Fields { names, complete });
    }
    fields
}
