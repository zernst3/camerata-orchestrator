//! The fields a Nest method needs and gives, from the classes its signature names.

use std::collections::BTreeSet;

use super::controllers::base_of;
use super::settings::{checks, Checks};
use super::{arguments, callee_of, of_nest};
use crate::client_server::app::slot::{setting, Slot};
use crate::client_server::fields::Fields;
use crate::client_server::limits::MAX_FOLLOW;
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
    for parameter in parameters(program, method) {
        for decorator in decorators(program, parameter) {
            let name = callee_of(program, decorator).and_then(|c| of_nest(program, c));
            let given = arguments(program, decorator);
            match name {
                Some("Body") => {
                    fields.extend(&of_body(program, parameter, &given, all, own_pipe));
                }
                Some(
                    "Param" | "Query" | "Headers" | "Ip" | "HostParam" | "Session" | "Res"
                    | "Response" | "Next" | "UploadedFile" | "UploadedFiles",
                ) => {}
                // The method reads the request by itself, or a decorator of its own does.
                _ => fields.complete = false,
            }
        }
    }
    fields
}

fn of_body(
    program: &Program<'_>,
    parameter: At,
    given: &[At],
    all: Checks,
    own_pipe: bool,
) -> Fields {
    let is_text = |at: &At| matches!(program.kind(*at), "string" | "template_string");
    let (key, pipes) = match given.split_first() {
        Some((first, rest)) if is_text(first) => (Some(plain_key(program.text(*first))), rest),
        _ => (None, given),
    };
    if let Some(key) = key {
        // `@Body("id", ParseIntPipe)` refuses a missing one; without a pipe nothing does.
        return match pipes {
            [] if own_pipe => Fields::not_shown(),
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
    // A class that repeats a property of its base replaces its rules or adds to them.
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut all_shown = true;
    let whole = properties(program, class, |property, name, hidden| {
        if !seen.insert(name.to_string()) {
            return;
        }
        match is_needed(program, property) {
            Some(true) if !hidden => fields.add(name),
            Some(false) => {}
            _ => all_shown = false,
        }
    });
    fields.complete &= whole && all_shown;
    fields
}

/// Whether a request without the property is refused, or `None` when that is not shown.
fn is_needed(program: &Program<'_>, property: At) -> Option<bool> {
    let module = program.module(property.file)?;
    let tree = &module.tree;
    let optional = tree.child(property.node, "value").is_some() || {
        // `note?: string`: the sign stands between the name and the type.
        let name = tree
            .child(property.node, "name")
            .or_else(|| tree.child(property.node, "property"))?;
        let (_, start) = tree.span(name);
        let (_, end) = tree.span(property.node);
        tree.between(start, end).trim_start().starts_with('?')
    };
    if optional {
        return Some(false);
    }
    let (mut is_checked, mut is_open) = (false, false);
    for decorator in decorators(program, property) {
        let named = callee_of(program, decorator).unwrap_or(decorator);
        let Value::Outside(o) = program.value(named) else {
            // A decorator of the repository may check it or let it be left out.
            return None;
        };
        let name = o.path.last().copied().unwrap_or_default();
        match (o.specifier, name) {
            ("class-validator", "IsOptional" | "ValidateIf") => return Some(false),
            ("class-validator", name) => {
                if !holds_for_all(program, decorator) {
                    return None;
                }
                is_checked |= refuses_a_missing_one(name);
                is_open |= !refuses_a_missing_one(name) && name != "Allow";
            }
            // It may put a value in the place of a missing one.
            ("class-transformer", "Transform") => return None,
            ("class-transformer" | "@nestjs/swagger", _) => {}
            _ => return None,
        }
    }
    // One rule that refuses it is enough, whatever the others say.
    (is_checked || !is_open).then_some(is_checked)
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
