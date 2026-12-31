//! A schema that a function of the repository puts together from what it is given:
//! `object({ port: text("Which port") }, ["port"])`.

use super::objects::{either, object, Members};
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// The members of the JSON schema that `call` gives back, with what the call gives in the place of
/// the parameters. `None`: it gives back something else, or none of it comes from the call.
pub(super) fn filled<'s>(program: &Program<'s>, call: At) -> Option<Members<'s>> {
    let function = program.callee(call)?;
    let returned = program.returns(function);
    let [only] = returned.as_slice() else {
        return None;
    };
    let schema = object(program, *only).filter(|at| at.file == function.file)?;
    let given = Given {
        program,
        function,
        call,
    };
    let mut parts = Members {
        list: Vec::new(),
        whole: true,
    };
    let mut is_given = false;
    let tree = &program.module(schema.file)?.tree;
    for part in tree.children(schema.node) {
        let here = |node| At { node, ..schema };
        let found = match tree.kind(part) {
            "pair" => {
                let key = plain_key(tree.text(tree.child(part, "key")?));
                vec![(key, here(tree.child(part, "value")?))]
            }
            "shorthand_property_identifier" => vec![(tree.text(part), here(part))],
            "comment" => continue,
            // `...(required.length && { required })`: with none of them there is nothing to say.
            "spread_element" => {
                let at_times = either(program, here(tree.children(part).next()?))?;
                let is_known = at_times.iter().all(|(key, _)| *key == "required");
                is_known.then_some(at_times)?
            }
            _ => return None,
        };
        for (key, at) in found {
            let says_fields = matches!(key, "properties" | "required");
            let value = match given.at(at) {
                Some(value) => value,
                // The call leaves it out, or it says nothing about the fields.
                None if !says_fields => Some(at),
                None => return None,
            };
            is_given |= says_fields && value != Some(at);
            parts.list.extend(value.map(|value| (key, value)));
        }
    }
    (is_given && parts.get("properties").is_some()).then_some(parts)
}

struct Given<'p, 's> {
    program: &'p Program<'s>,
    function: At,
    call: At,
}

impl Given<'_, '_> {
    /// What stands at `at` in this call, if anything. `None`: a parameter whose value is not shown.
    fn at(&self, at: At) -> Option<Option<At>> {
        // `Object.keys(properties)` names the same fields.
        let at = keys_of(self.program, at).unwrap_or(at);
        // `required ?? []`
        if let Some((given, other)) = filled_in(self.program, at) {
            return Some(self.at(given)?.or(Some(other)));
        }
        let Value::Param(file, param) = self.program.value(at) else {
            return Some(Some(at));
        };
        let here = |node| At {
            node,
            ..self.function
        };
        if here(param.function) != self.function || file != self.function.file {
            return None;
        }
        let arguments = self.program.module(self.call.file)?;
        let arguments = arguments.arguments(self.call.node);
        let argument = arguments.get(param.index).map(|node| At {
            node: *node,
            ..self.call
        });
        let default = || param.default.map(here);
        match (param.path.as_slice(), argument) {
            ([], Some(argument)) => Some(Some(argument)),
            ([], None) => Some(default()),
            // `({ properties, required = [] }) => ..`
            ([key], Some(argument)) => {
                let parts = super::objects::members(self.program, object(self.program, argument)?);
                let value = parts.get(key);
                (value.is_some() || parts.whole).then(|| value.or_else(default))
            }
            _ => None,
        }
    }
}

/// The object in `Object.keys(object)`.
pub(super) fn keys_of(program: &Program<'_>, at: At) -> Option<At> {
    let module = program.module(at.file)?;
    let call = module.bare(at.node);
    let callee = module.tree.child(call, "function")?;
    let [object] = module.arguments(call)[..] else {
        return None;
    };
    (module.tree.text(callee) == "Object.keys").then_some(At { node: object, ..at })
}

/// Both sides of `required ?? []`.
fn filled_in(program: &Program<'_>, at: At) -> Option<(At, At)> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let node = module.bare(at.node);
    let operator = tree.text(tree.child(node, "operator")?);
    let side = |field| {
        Some(At {
            node: tree.child(node, field)?,
            ..at
        })
    };
    matches!(operator, "??" | "||").then_some((side("left")?, side("right")?))
}
