//! `query.exec(callback)`: the clients whose `exec` sends what was built before.
//!
//! A command is a text, so an argument that can only be a function is no command. The type of the
//! parameter says that, or its usual name together with a receiver that is a query.

use super::command::says_command;
use super::{File, NodeId, STEPS};
use crate::client_server::syntax::module::{is_function, Binding};

/// The names a callback usually has.
const CALLBACKS: &[&str] = &["callback", "cb", "done", "next"];

/// The methods that build a query of Mongoose or a transaction of a Redis client. Each gives an
/// object whose `exec` takes a callback and no text.
const BUILDERS: &[&str] = &[
    "aggregate",
    "batch",
    "countDocuments",
    "deleteMany",
    "deleteOne",
    "distinct",
    "estimatedDocumentCount",
    "find",
    "findById",
    "findByIdAndDelete",
    "findByIdAndUpdate",
    "findOne",
    "findOneAndDelete",
    "findOneAndReplace",
    "findOneAndUpdate",
    "multi",
    "pipeline",
    "populate",
    "replaceOne",
    "updateMany",
    "updateOne",
];

impl<'m, 's: 'm> File<'m, 's> {
    /// Whether the only argument of `call`, an `exec` of `object`, can only be a function.
    pub(super) fn gets_only_a_callback(&self, call: NodeId, object: NodeId) -> bool {
        let tree = &self.module.tree;
        let arguments = self.module.arguments(call);
        let [argument] = arguments.as_slice() else {
            return false;
        };
        let argument = self.module.bare(*argument);
        if is_function(tree.kind(argument)) {
            return true;
        }
        if !tree.is(argument, "identifier") {
            return false;
        }
        let name = self.text(argument);
        let Some(Binding::Param(param)) = self.module.binding(name, argument) else {
            return false;
        };
        if !param.path.is_empty() || self.is_set_by_a_loop(name) {
            return false;
        }
        let declared = self
            .parameter(param.function, param.index)
            .and_then(|p| tree.child(p, "type"));
        if declared.is_some_and(|t| self.is_a_function_type(t)) {
            return true;
        }
        let may_be_a_text = declared.is_some_and(|t| self.text(t).contains("string"));
        !may_be_a_text && CALLBACKS.contains(&name) && self.is_a_query(object, STEPS)
    }

    /// `: (error: Error) => void` or `: Function`, and no union with something else.
    fn is_a_function_type(&self, annotation: NodeId) -> bool {
        let tree = &self.module.tree;
        self.text(annotation).trim_start_matches(':').trim() == "Function"
            || tree
                .children(annotation)
                .all(|t| tree.is(t, "function_type"))
    }

    /// Whether `node` is built by calls one of which is in [`BUILDERS`]: `User.find({}).lean()`,
    /// or a name for that. A `find` with a function searches a list, whatever that holds.
    fn is_a_query(&self, node: NodeId, steps: usize) -> bool {
        let tree = &self.module.tree;
        if steps == 0 {
            return false;
        }
        let mut node = self.module.bare(node);
        if tree.is(node, "identifier") {
            return match self.module.binding(self.text(node), node) {
                Some(Binding::Value(value)) => {
                    !self.is_set_by_a_loop(self.text(node)) && self.is_a_query(*value, steps - 1)
                }
                _ => false,
            };
        }
        let mut is_built = false;
        while tree.is(node, "call_expression") {
            let Some(function) = tree.child(node, "function") else {
                return false;
            };
            let (Some(object), Some(method)) = (
                tree.child(function, "object"),
                tree.child(function, "property"),
            ) else {
                return false;
            };
            let method = self.text(method);
            // `find("a")` looks for a job by its name: a query takes an object there.
            let searches_a_list = self.module.arguments(node).iter().any(|a| {
                let kind = tree.kind(self.module.bare(*a));
                is_function(kind) || (method == "find" && kind == "string")
            });
            is_built |= BUILDERS.contains(&method) && !searches_a_list;
            node = self.module.bare(object);
        }
        // `shell.find(".").exec(command)` of ShellJS.
        is_built && !says_command(self.text(node))
    }
}
