//! A question that comes after the code has used the value: `berth.split(" "); berth = berth ?? ""`.

use crate::client_server::syntax::module::{Module, Scoped};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;
use crate::tool_ends::order::{Before, Reached};

/// Whether the code asks at `at` whether a name holds something, and has taken something from it
/// before on every way that leads there.
pub(super) fn is_too_late(module: &Module<'_>, at: At) -> bool {
    let tree = &module.tree;
    let Some(name) = module.key_of(tree.text(at.node), at.node) else {
        return false;
    };
    let places = module.places_of(name);
    if !places.contains(&at.node) {
        return false;
    }
    let sets: Vec<NodeId> = written(module, name).collect();
    let asked = Reached::new(tree, at.node, name.0);
    // Another value may have come between.
    let is_the_same = !sets
        .iter()
        .any(|set| asked.after(*set, &[]) != Before::Never);
    let fails = |place: &NodeId| {
        let up = tree.parent(*place);
        tree.is(up, "member_expression")
            && tree.field(*place) == "object"
            && tree.child(up, "optional_chain").is_none()
            && asked.after(up, &[]) == Before::Always
            && !Reached::new(tree, *place, name.0).is_in_one_statement(at.node)
    };
    is_the_same && places.iter().any(fails)
}

/// Whether some use of the name may find the value it had first or a later one.
pub(super) fn is_one_or_other<'s>(module: &Module<'s>, name: Scoped<'s>) -> bool {
    let tree = &module.tree;
    let sets: Vec<NodeId> = written(module, name).collect();
    module.places_of(name).iter().any(|place| {
        let reached = Reached::new(tree, *place, name.0);
        let mut when = sets.iter().map(|set| reached.after(*set, &sets));
        when.any(|when| when == Before::Maybe)
    })
}

/// Where a name gets another value.
fn written<'a, 's>(module: &'a Module<'s>, name: Scoped<'s>) -> impl Iterator<Item = NodeId> + 'a {
    let tree = &module.tree;
    let places = module.places_of(name).iter();
    places.filter_map(move |place| {
        let up = tree.parent(*place);
        let is_set = matches!(
            tree.kind(up),
            "assignment_expression" | "augmented_assignment_expression"
        );
        (is_set && tree.field(*place) == "left").then_some(up)
    })
}
