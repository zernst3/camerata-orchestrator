//! The texts of a field at which the code around one place gives up, see
//! [`RefusedTexts`](crate::tool_ends::refused_texts).

use super::listed::{keys, names};
use super::objects::constant;
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};
use crate::tool_ends::refused_texts::{
    is_a_refusal, makes_a_refusal, tells_of_it, Met, RefusedTexts, Way,
};

/// Names and calls followed inside one condition.
const MAX_INNER: usize = 12;

/// What is refused for the value that stands at `at`, and the first statement that was walked.
/// `is_field` says whether the same field stands at another place.
pub(super) fn refusals<'s>(
    program: &Program<'s>,
    module: &Module<'s>,
    at: At,
    is_field: &dyn Fn(At) -> bool,
) -> Option<(RefusedTexts, At)> {
    let tree = &module.tree;
    let mut node = at.node;
    let block = loop {
        let up = tree.parent(node);
        if up == node || is_function(tree.kind(up)) {
            return None;
        }
        if matches!(
            tree.kind(up),
            "statement_block" | "switch_case" | "switch_default"
        ) && tree.field(node) != "value"
        {
            break up;
        }
        node = up;
    };
    let is_asked = match tree.kind(node) {
        "if_statement" | "switch_statement" => true,
        // `const isKnown = KINDS.includes(args.kind);`
        "lexical_declaration" => asks_a_list(module, at.node),
        _ => false,
    };
    if !is_asked {
        return None;
    }
    let value = tree.text(at.node);
    // Another value may stand under the name later.
    let is_set = |node: NodeId| {
        matches!(
            tree.kind(node),
            "assignment_expression" | "augmented_assignment_expression"
        ) && tree
            .child(node, "left")
            .is_some_and(|left| tree.text(left) == value)
    };
    let own_value = tree
        .child(block, "value")
        .filter(|_| tree.is(block, "switch_case"));
    let statements: Vec<NodeId> = tree
        .children(block)
        .filter(|node| Some(*node) != own_value)
        .collect();
    let first = *statements.first()?;
    let found = RefusedTexts::find(|text, met| {
        let mut walk = Walk {
            program,
            module,
            at,
            value,
            is_field,
            text,
            met,
        };
        walk.all(&statements)
    })?;
    let is_set = tree.subtree(block).any(is_set);
    (!is_set).then_some((found, At { node: first, ..at }))
}

/// `KINDS.includes(x)`, `KINDS.has(x)`, `x in KINDS`.
fn asks_a_list(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let up = tree.parent(node);
    if tree.is(up, "arguments") {
        let callee = tree.child(tree.parent(up), "function");
        let name = callee.map_or("", |callee| tree.text(callee));
        return matches!(name.rsplit('.').next(), Some("includes" | "has" | "hasOwn"));
    }
    tree.child(up, "operator").map(|o| tree.text(o)) == Some("in")
}

struct Walk<'a, 's> {
    program: &'a Program<'s>,
    module: &'a Module<'s>,
    at: At,
    /// How the value is written.
    value: &'s str,
    is_field: &'a dyn Fn(At) -> bool,
    /// The text it has this time.
    text: &'a str,
    met: &'a mut Met,
}

impl Walk<'_, '_> {
    fn here(&self, node: NodeId) -> At {
        At { node, ..self.at }
    }

    fn is_value(&self, node: NodeId) -> bool {
        // `args.kind && ..` holds the field as well, and is another value.
        let tree = &self.module.tree;
        let kinds = ["identifier", "member_expression", "subscript_expression"];
        tree.text(node) == self.value
            || (kinds.contains(&tree.kind(node)) && (self.is_field)(self.here(node)))
    }

    fn all(&mut self, statements: &[NodeId]) -> Way {
        for node in statements {
            let way = self.statement(*node);
            if way != Way::On {
                return way;
            }
        }
        Way::On
    }

    fn statement(&mut self, node: NodeId) -> Way {
        let tree = &self.module.tree;
        match tree.kind(node) {
            "statement_block" | "else_clause" => {
                let inner: Vec<NodeId> = tree.children(node).collect();
                self.all(&inner)
            }
            "if_statement" => {
                let asked = tree.child(node, "condition");
                let asked = asked.and_then(|condition| self.holds(condition, MAX_INNER));
                let mut way = |field| {
                    let branch = tree.child(node, field);
                    branch.map_or(Way::On, |branch| self.statement(branch))
                };
                let (then, other) = (way("consequence"), way("alternative"));
                match asked {
                    Some(true) => then,
                    Some(false) => other,
                    None => then.or(other),
                }
            }
            "switch_statement" => self.switch(node),
            "throw_statement" => Way::Refused,
            "return_statement" => {
                let answer = tree.children(node).next();
                match answer.is_some_and(|answer| self.says_no(answer, MAX_INNER)) {
                    true => Way::Refused,
                    false => Way::Left,
                }
            }
            "break_statement" => Way::Broke,
            "continue_statement" => Way::Left,
            _ if self.may_return(node) => Way::Left,
            _ => Way::On,
        }
    }

    fn switch(&mut self, node: NodeId) -> Way {
        let tree = &self.module.tree;
        let cases: Vec<NodeId> = tree
            .child(node, "body")
            .into_iter()
            .flat_map(|body| tree.children(body))
            .filter(|case| matches!(tree.kind(*case), "switch_case" | "switch_default"))
            .collect();
        let given = tree.child(node, "value");
        let given = given.and_then(|given| self.text_of(given, MAX_INNER));
        let mut ways = Vec::new();
        let mut taken = None;
        let mut is_known = given.is_some();
        for (index, case) in cases.iter().enumerate() {
            let value = tree.child(*case, "value");
            // One without a `break` goes on into the next.
            let inner: Vec<NodeId> = cases[index..]
                .iter()
                .flat_map(|case| {
                    let value = tree.child(*case, "value");
                    tree.children(*case).filter(move |n| Some(*n) != value)
                })
                .collect();
            ways.push(match self.all(&inner) {
                Way::Broke => Way::On,
                way => way,
            });
            let Some(value) = value else { continue };
            match constant(self.program, self.here(value)) {
                Some(text) if given.is_some() => {
                    self.met.named.insert(text.clone());
                    if given.as_ref() == Some(&text) {
                        taken = taken.or(Some(index));
                    }
                }
                Some(_) => {}
                // A text is given here.
                None if matches!(tree.text(value), "undefined" | "null") => {}
                None => is_known = false,
            }
        }
        if is_known {
            let rest = cases
                .iter()
                .position(|case| tree.is(*case, "switch_default"));
            let index = taken.or(rest);
            return index.map_or(Way::On, |index| ways[index]);
        }
        ways.into_iter().fold(Way::On, Way::or)
    }

    /// Whether the function may end inside a statement that is not walked.
    fn may_return(&self, node: NodeId) -> bool {
        let tree = &self.module.tree;
        let mut open = vec![node];
        while let Some(node) = open.pop() {
            if tree.is(node, "return_statement") {
                return true;
            }
            open.extend(tree.children(node).filter(|n| !is_function(tree.kind(*n))));
        }
        false
    }

    /// Whether the condition holds. Both sides are always looked at, for the texts they name.
    fn holds(&mut self, node: NodeId, left: usize) -> Option<bool> {
        let left = left.checked_sub(1)?;
        let tree = &self.module.tree;
        let node = self.module.bare(node);
        if self.text_of(node, left).is_some() {
            return Some(true);
        }
        match tree.kind(node) {
            "unary_expression" if tree.text(tree.child(node, "operator")?) == "!" => self
                .holds(tree.child(node, "argument")?, left)
                .map(|is| !is),
            "binary_expression" => self.compared(node, left),
            "subscript_expression" => {
                let given = self.text_of(tree.child(node, "index")?, left)?;
                let table = self.here(tree.child(node, "object")?);
                self.is_among(keys(self.program, table), &given)
            }
            "call_expression" => {
                let callee = self.module.bare(tree.child(node, "function")?);
                let arguments = self.module.arguments(node);
                if tree.text(callee) == "Object.hasOwn" {
                    let [table, key] = arguments.as_slice() else {
                        return None;
                    };
                    let given = self.text_of(*key, left)?;
                    return self.is_among(keys(self.program, self.here(*table)), &given);
                }
                let method = tree.text(tree.child(callee, "property")?);
                if !matches!(method, "includes" | "has") {
                    return None;
                }
                let given = self.text_of(*arguments.first()?, left)?;
                let list = self.here(tree.child(callee, "object")?);
                self.is_among(names(self.program, list), &given)
            }
            "identifier" => {
                let Value::Code(made) = self.program.value(self.here(node)) else {
                    return None;
                };
                let is_other = made.file == self.at.file && made.node != node;
                is_other.then(|| self.holds(made.node, left))?
            }
            _ => None,
        }
    }

    fn is_among(&mut self, names: Option<Vec<String>>, given: &str) -> Option<bool> {
        let names = names?;
        let is_in = names.iter().any(|name| name == given);
        self.met.named.extend(names);
        Some(is_in)
    }

    fn compared(&mut self, node: NodeId, left: usize) -> Option<bool> {
        let tree = &self.module.tree;
        let operator = tree.text(tree.child(node, "operator")?);
        let sides = [tree.child(node, "left")?, tree.child(node, "right")?];
        match operator {
            "&&" | "||" => {
                let ways = sides.map(|side| self.holds(side, left));
                let decides = operator == "||";
                if ways.contains(&Some(decides)) {
                    return Some(decides);
                }
                (ways == [Some(!decides); 2]).then_some(!decides)
            }
            "in" => {
                let given = self.text_of(sides[0], left)?;
                self.is_among(keys(self.program, self.here(sides[1])), &given)
            }
            "===" | "==" | "!==" | "!=" => {
                let is_same = self.is_same(sides, left)?;
                Some(is_same != operator.starts_with('!'))
            }
            _ => None,
        }
    }

    fn is_same(&mut self, sides: [NodeId; 2], left: usize) -> Option<bool> {
        let tree = &self.module.tree;
        let [one, other] = sides.map(|side| self.module.bare(side));
        if matches!(tree.text(other), "undefined" | "null") {
            return self.holds(one, left).map(|is| !is);
        }
        if let Some(of) = tree.text(one).strip_prefix("typeof ") {
            let kind = tree.text(other).trim_matches(['"', '\'']);
            return (of == self.value).then_some(kind == "string");
        }
        for (one, other) in [(one, other), (other, one)] {
            let Some(given) = self.text_of(one, left) else {
                continue;
            };
            let text = constant(self.program, self.here(other))?;
            let is_it = given == text;
            self.met.named.insert(text);
            return Some(is_it);
        }
        None
    }

    /// The text at `node`, when it is made from the value alone.
    fn text_of(&mut self, node: NodeId, left: usize) -> Option<String> {
        let left = left.checked_sub(1)?;
        let tree = &self.module.tree;
        let node = self.module.bare(node);
        if self.is_value(node) {
            return Some(self.text.to_string());
        }
        match tree.kind(node) {
            // `args.kind ?? "ship"`: here it is given.
            "binary_expression" => {
                let operator = tree.text(tree.child(node, "operator")?);
                let first = tree.child(node, "left")?;
                matches!(operator, "??" | "||").then(|| self.text_of(first, left))?
            }
            "call_expression" => {
                let callee = tree.child(node, "function")?;
                let method = tree.text(tree.child(callee, "property")?);
                let of = tree.child(callee, "object")?;
                if !matches!(method, "trim" | "toLowerCase" | "toUpperCase") {
                    return None;
                }
                let text = self.text_of(of, left)?;
                self.met.is_recast |= method != "trim";
                Some(match method {
                    "toLowerCase" => text.to_lowercase(),
                    "toUpperCase" => text.to_uppercase(),
                    _ => text.trim().to_string(),
                })
            }
            "identifier" => {
                let Value::Code(made) = self.program.value(self.here(node)) else {
                    return None;
                };
                let is_other = made.file == self.at.file && made.node != node;
                is_other.then(|| self.text_of(made.node, left))?
            }
            _ => None,
        }
    }

    /// Whether an answer says that the call was refused: `{ error: "unknown kind" }`.
    fn says_no(&self, node: NodeId, left: usize) -> bool {
        let Some(left) = left.checked_sub(1) else {
            return false;
        };
        let tree = &self.module.tree;
        let node = self.module.bare(node);
        match tree.kind(node) {
            "string" | "template_string" => is_a_refusal(tree.text(node)),
            "array" => tree.children(node).any(|item| self.says_no(item, left)),
            "object" => tree.children(node).any(|pair| {
                let Some(value) = tree.child(pair, "value") else {
                    return false;
                };
                let key = tree
                    .child(pair, "key")
                    .map_or("", |key| plain_key(tree.text(key)));
                let is_text = matches!(tree.kind(value), "string" | "template_string");
                (key == "error" && is_text)
                    || (key == "isError" && tree.text(value) == "true")
                    || (tells_of_it(key) && self.says_no(value, left))
            }),
            "call_expression" => {
                let callee = tree.child(node, "function").map_or("", |c| tree.text(c));
                let arguments = self.module.arguments(node);
                let mut arguments = arguments.iter();
                makes_a_refusal(callee) || arguments.any(|one| self.says_no(*one, left))
            }
            _ => false,
        }
    }
}
