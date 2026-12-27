//! Which call may run a command, under whatever name the file gives it.
//!
//! A regular expression often gives a command its text: `launch(/^a/.exec(q)[0])`. The row of such
//! a line may only go when `launch` is known to run nothing. So a name is followed through every
//! value the file writes for it, and what can't be followed counts as a command.

use std::collections::HashSet;

use super::{File, NodeId};
use crate::client_server::syntax::module::{is_function, Binding, Origin};

/// How many places are looked at for one call. A name with more of them is not followed whole.
const MAX_PLACES: usize = 200;

/// What the file shows about one place on the way from a name to its value.
enum Look {
    /// It runs a command, or it can't be told.
    Command,
    /// It is as harmless as all of these.
    Follow(Vec<NodeId>),
}

const HARMLESS: Look = Look::Follow(Vec::new());

impl<'m, 's: 'm> File<'m, 's> {
    /// Whether a call that is no `x.exec(...)` may still run a command: its name says so, or it is
    /// a name for something that does (`import { exec as run }`, `tools.run = promisify(exec)`), or
    /// it is handed one (`commands.forEach(exec)`).
    pub(super) fn may_run_a_command(&self, call: NodeId) -> bool {
        let tree = &self.module.tree;
        let Some(called) = tree
            .child(call, "function")
            .or_else(|| tree.child(call, "constructor"))
        else {
            return true;
        };
        let is_handed_one = self.module.arguments(call).into_iter().any(|argument| {
            let argument = self.module.bare(argument);
            matches!(tree.kind(argument), "identifier" | "member_expression")
                && ["exec", "spawn"].iter().any(|word| {
                    self.text(argument).ends_with(word)
                        || self.text(argument).ends_with(&format!("{word}Sync"))
                })
        });
        if is_handed_one {
            return true;
        }
        let called = self.module.bare(called);
        if !matches!(
            tree.kind(called),
            "identifier" | "member_expression" | "subscript_expression"
        ) {
            return true;
        }
        let mut open = vec![called];
        let mut seen = HashSet::new();
        while let Some(node) = open.pop() {
            let node = self.module.bare(node);
            if !seen.insert(node) {
                continue;
            }
            if seen.len() > MAX_PLACES {
                return true;
            }
            match self.look_at(node) {
                Look::Command => return true,
                Look::Follow(more) => open.extend(more),
            }
        }
        false
    }

    fn look_at(&self, node: NodeId) -> Look {
        let tree = &self.module.tree;
        match tree.kind(node) {
            "identifier" | "shorthand_property_identifier" => self.look_at_name(node),
            "member_expression" => {
                let Some(key) = tree.child(node, "property") else {
                    return Look::Command;
                };
                self.look_at_member(node, self.text(key))
            }
            "subscript_expression" => match tree.child(node, "index") {
                Some(key) if tree.is(key, "string") => {
                    let key = self.text(key);
                    self.look_at_member(node, key.trim_matches(['\'', '"']))
                }
                _ => Look::Command,
            },
            "regex" | "string" | "number" | "true" | "false" | "null" | "undefined" => HARMLESS,
            // What a function does is judged where it does it.
            kind if is_function(kind) => HARMLESS,
            // `promisify(exec)`, `fast ? run : other`: as harmless as the names in it.
            _ if says_command(self.text(node)) => Look::Command,
            _ => Look::Follow(self.names_in(node)),
        }
    }

    fn look_at_name(&self, node: NodeId) -> Look {
        let name = self.text(node);
        if says_command(name) {
            return Look::Command;
        }
        match self.module.binding(name, node) {
            None => {
                let set = self
                    .module
                    .undeclared_where(name, |at| self.is_assigned(at));
                self.values_of(set.iter())
            }
            Some(Binding::Import { specifier, origin }) => {
                let is_a_command = says_command(specifier)
                    || matches!(origin, Origin::Named(n) if says_command(n));
                if is_a_command {
                    Look::Command
                } else {
                    HARMLESS
                }
            }
            Some(Binding::Taken { from, path }) => {
                let says = says_command(self.text(*from)) || path.iter().any(|k| says_command(k));
                match path.last() {
                    Some(key) if !says => self.look_at_key(key),
                    _ => Look::Command,
                }
            }
            Some(Binding::Value(value)) => Look::Follow(vec![*value]),
            Some(Binding::Param(param)) => {
                let mut look = match param.path.last() {
                    Some(key) => self.look_at_key(key),
                    None => HARMLESS,
                };
                if let Look::Follow(more) = &mut look {
                    more.extend(param.default);
                }
                look
            }
            Some(Binding::Other) => Look::Command,
            Some(Binding::Rest(_) | Binding::Declared(_)) => HARMLESS,
        }
    }

    fn look_at_member(&self, node: NodeId, key: &'s str) -> Look {
        // `cp.exec.call(cp, command)` runs what stands before it.
        if matches!(key, "call" | "apply" | "bind") {
            return match self.module.tree.child(node, "object") {
                Some(object) => Look::Follow(vec![object]),
                None => Look::Command,
            };
        }
        self.look_at_key(key)
    }

    /// Whoever holds the object: every value that the file writes under this key counts.
    fn look_at_key(&self, key: &'s str) -> Look {
        if says_command(key) {
            return Look::Command;
        }
        let set = self.module.members_called(key).iter();
        let mut look = self.values_of(set.filter(|m| self.is_assigned(**m)));
        if let Look::Follow(more) = &mut look {
            more.extend(self.module.given_as(key));
        }
        look
    }

    /// The values that the places `set` get. A pattern or a loop does not show its value.
    fn values_of<'a>(&self, set: impl Iterator<Item = &'a NodeId>) -> Look {
        let tree = &self.module.tree;
        let mut values = Vec::new();
        for at in set {
            let up = tree.parent(*at);
            match tree.child(up, "right") {
                Some(value) if tree.is(up, "assignment_expression") => values.push(value),
                _ => return Look::Command,
            }
        }
        Look::Follow(values)
    }

    /// The names and members in an expression, without what stands in its functions.
    fn names_in(&self, node: NodeId) -> Vec<NodeId> {
        let tree = &self.module.tree;
        let mut names = Vec::new();
        let mut open = vec![node];
        while let Some(at) = open.pop() {
            for part in tree.children(at) {
                let kind = tree.kind(part);
                if matches!(
                    kind,
                    "identifier" | "member_expression" | "shorthand_property_identifier"
                ) {
                    names.push(part);
                } else if !is_function(kind) {
                    open.push(part);
                }
            }
        }
        names
    }
}

/// Whether a name speaks of starting a program or of running text as code.
pub(super) fn says_command(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [
        "exec",
        "spawn",
        "shell",
        "eval",
        "child_process",
        "system",
        "command",
        "promisify",
    ]
    .iter()
    .any(|word| name.contains(word))
        || matches!(
            name.as_str(),
            "run" | "sh" | "bash" | "zx" | "$" | "function" | "fork" | "cmd"
        )
}
