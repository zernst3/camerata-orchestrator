//! Fields that every tool gets on the way to the model: `z.object({ team, ...tool.args })` and
//! `z.object(tool.args).extend({ team })`.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::{method, At, Module, Parts};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::Place;
use crate::tool_ends::ecma::{own, schema};
use crate::tool_ends::form::{Described, DescribedFields, Unsure};
use crate::tool_ends::parts::{open, Level, Opens, Part};
use crate::tool_ends::reasons::CHANGED;

impl<'s> Parts<'_, 's> {
    /// Where the code takes the schema out of a tool: `tool.args`.
    pub(super) fn schemas_taken(&self) -> HashSet<At> {
        let mut found = HashSet::new();
        for (file, module) in self.program.files() {
            for member in own::SCHEMAS
                .iter()
                .flat_map(|key| module.members_called(key))
            {
                let on = module.tree.child(*member, "object");
                let part = on.and_then(|node| self.of(At { file, node }));
                if part.is_some_and(|part| part.level == Level::Tool) {
                    let node = *member;
                    found.insert(At { file, node });
                }
            }
        }
        found
    }

    /// Give the tools what the expression at `at` puts beside their own fields. Gives back whether
    /// it is such a place.
    pub(super) fn around(&self, module: &Module<'s>, at: At, described: &mut [Described]) -> bool {
        let Some((tool, more)) = self.put_beside(module, at) else {
            return false;
        };
        let Some(part) = self.of(tool).filter(|part| part.level == Level::Tool) else {
            return false;
        };
        for tool in &part.tools {
            if let Some(tool) = described.get_mut(*tool) {
                give(&more, tool);
            }
        }
        if !more.whole {
            self.leave_open(at, &part, described);
        }
        true
    }

    /// The calls of what a tool holds under one of these keys: `tool.confirm(args)`. All of the
    /// tools it may be are in `own`, and are given back.
    pub(super) fn called_on_a_tool(
        &self,
        keys: &BTreeSet<&str>,
        own: &HashSet<usize>,
    ) -> HashMap<At, BTreeSet<usize>> {
        let mut found = HashMap::new();
        for (file, module) in self.program.files() {
            let tree = &module.tree;
            for member in keys.iter().flat_map(|key| module.members_called(key)) {
                let mut call = tree.parent(*member);
                // `tool.confirm!(args)`.
                if tree.is(call, "non_null_expression") {
                    call = tree.parent(call);
                }
                let on = tree.child(*member, "object");
                let on = on.filter(|_| tree.is(call, "call_expression"));
                let part = on.and_then(|node| self.of(At { file, node }));
                let part = part.filter(|part| {
                    part.level == Level::Tool && part.tools.iter().all(|tool| own.contains(tool))
                });
                found.extend(part.map(|part| (At { file, node: call }, part.tools)));
            }
        }
        found
    }

    fn leave_open(&self, at: At, part: &Part, described: &mut [Described]) {
        let unsure = Unsure {
            place: Place::of(self.program, at),
            reason: CHANGED.to_string(),
        };
        open(described, part, Opens::Fields, &unsure);
    }

    /// The tool, and what stands beside its fields.
    fn put_beside(&self, module: &Module<'s>, at: At) -> Option<(At, DescribedFields)> {
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        match tree.kind(at.node) {
            "object" => {
                let mut spreads = tree.children(at.node);
                let (spread, tool) = spreads.find_map(|node| {
                    let is_spread = tree.is(node, "spread_element");
                    let inner = tree.children(node).next().filter(|_| is_spread)?;
                    Some((node, whose(module, inner)?))
                })?;
                Some((here(tool), schema::beside(self.program, at, spread)?))
            }
            "call_expression" => {
                let (on, name) = method(module, at)?;
                if !matches!(name, "extend" | "safeExtend" | "merge") {
                    return None;
                }
                let node = module.bare(on.node);
                // `z.object(tool.args)`.
                let first = module.arguments(node).first().copied();
                let tool = whose(module, node).or_else(|| whose(module, first?))?;
                let more = here(*module.arguments(at.node).first()?);
                let more = match name {
                    "merge" => schema::zod(self.program, more),
                    _ => schema::of_shape(self.program, more),
                };
                Some((here(tool), more.unwrap_or_default()))
            }
            _ => None,
        }
    }
}

/// The tool whose fields an expression is: `tool` in `tool.args`.
fn whose(module: &Module<'_>, fields: NodeId) -> Option<NodeId> {
    let tree = &module.tree;
    let member = module.bare(fields);
    let key = tree.text(tree.child(member, "property")?);
    let is_schema = own::SCHEMAS.contains(&key);
    tree.child(member, "object").filter(|_| is_schema)
}

fn give(more: &DescribedFields, tool: &mut Described) {
    for (name, needed) in &more.needed {
        if tool.fields.needed.contains_key(name) {
            // One of the two is what the model sees.
            tool.fields.about.remove(name);
            continue;
        }
        tool.fields.needed.insert(name.clone(), *needed);
        let about = more.about.get(name).cloned();
        let about = about.map(|about| (name.clone(), about));
        tool.fields.about.extend(about);
        tool.added.insert(name.clone());
    }
}
