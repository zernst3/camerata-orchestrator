//! Who made a value.

use super::*;

impl<'p, 's> Code<'p, 's> {
    /// Who made the value of an expression. What React keeps (a context, a state, a reference)
    /// is not shown. What something of a package gives (`mail.emails`, `pusher.channel(name)`)
    /// is of that package too.
    pub(in crate::message_ends) fn maker(&self, at: At) -> Maker<'s> {
        let mut at = at;
        for _ in 0..MAX_FOLLOW {
            let value = self.program.value(at);
            let maker = self.maker_of(&value, MAX_HELPERS);
            if maker != Maker::NotShown {
                return maker;
            }
            if let Value::Code(made) = value {
                at = made;
            }
            let Some(module) = self.program.module(at.file) else {
                break;
            };
            let mut node = module.bare(at.node);
            if module.tree.is(node, "call_expression") {
                node = module.tree.child(node, "function").unwrap_or(node);
            }
            let Some(object) = module.tree.child(node, "object") else {
                break;
            };
            at = At {
                file: at.file,
                node: object,
            };
            // Something else may hold what a package made: a list, a map, a context.
            if self.maker_of(&self.program.value(at), MAX_HELPERS) == Maker::Other {
                break;
            }
        }
        Maker::NotShown
    }

    pub(super) fn maker_of(&self, value: &Value<'s>, left: usize) -> Maker<'s> {
        match value {
            Value::Outside(outside) => {
                let package = normalize_specifier(outside.specifier);
                if matches!(package.as_str(), "react" | "preact" | "preact/hooks") {
                    return Maker::NotShown;
                }
                if self.is_hidden(outside.specifier) {
                    return Maker::Hidden;
                }
                Maker::Package(package, outside.path.clone())
            }
            Value::Code(at) => match self.program.kind(*at) {
                "call_expression" | "new_expression" => self.maker_of_call(*at, left),
                "identifier" | "member_expression" | "subscript_expression" => Maker::NotShown,
                _ => Maker::Other,
            },
            Value::Global(path) => match path.as_slice() {
                ["window" | "globalThis" | "global" | "self", _, ..] => Maker::NotShown,
                _ => Maker::Other,
            },
            Value::Instance(_) | Value::Module(_) => Maker::Other,
            Value::Param(..) | Value::Absent | Value::Unknown => Maker::NotShown,
        }
    }

    pub(super) fn maker_of_call(&self, call: At, left: usize) -> Maker<'s> {
        let program = self.program;
        let Some(module) = program.module(call.file) else {
            return Maker::NotShown;
        };
        let Some(called) = called_node(module, call.node) else {
            return Maker::NotShown;
        };
        let called = program.value(At {
            file: call.file,
            node: called,
        });
        let Some(left) = left.checked_sub(1) else {
            return Maker::NotShown;
        };
        match called {
            Value::Code(f) if is_function(program.kind(f)) => {
                let returns = program.returns(f);
                let mut makers = returns
                    .iter()
                    .map(|at| self.maker_of(&program.value(*at), left));
                let Some(first) = makers.next() else {
                    return Maker::NotShown;
                };
                if makers.all(|m| m == first) {
                    first
                } else {
                    Maker::NotShown
                }
            }
            value => self.maker_of(&value, left),
        }
    }
}
