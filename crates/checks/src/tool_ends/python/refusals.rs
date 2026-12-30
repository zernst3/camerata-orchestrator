//! The texts of a field at which the code around one place gives up, see
//! [`RefusedTexts`](crate::tool_ends::refused_texts).

use super::dicts::bare;
use super::flow::operator;
use super::listed::names;
use super::roles::operands;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::{is_function, PythonProgram, Value};
use crate::tool_ends::refused_texts::{
    is_a_refusal, makes_a_refusal, tells_of_it, Met, RefusedTexts, Way,
};

/// Names and calls followed inside one condition.
const MAX_INNER: usize = 12;

/// What is refused for the value that stands at `at`, and the first statement that was walked.
/// `is_field` says whether the same field stands at another place.
pub(super) fn refusals(
    program: &PythonProgram<'_>,
    at: At,
    is_field: &dyn Fn(At) -> bool,
) -> Option<(RefusedTexts, At)> {
    let tree = program.tree(at.file)?;
    let mut node = at.node;
    let block = loop {
        let up = tree.parent(node);
        if up == node || is_function(tree.kind(up)) {
            return None;
        }
        if tree.is(up, "block") {
            break up;
        }
        node = up;
    };
    let is_asked = match tree.kind(node) {
        "if_statement" | "match_statement" | "assert_statement" => true,
        // `is_known = args["kind"] in KINDS`
        "expression_statement" => {
            let up = tree.parent(at.node);
            tree.is(up, "comparison_operator")
                && matches!(operator(tree, up).as_str(), "in" | "not in")
        }
        _ => false,
    };
    if !is_asked {
        return None;
    }
    let value = tree.text(at.node);
    let statements: Vec<NodeId> = tree.children(block).collect();
    let found = RefusedTexts::find(|text, met| {
        let mut walk = Walk {
            program,
            tree,
            at,
            value,
            is_field,
            text,
            met,
        };
        walk.all(&statements)
    })?;
    // Another value may stand under the name later.
    let is_set = tree.subtree(block).any(|node| {
        tree.kind(node).ends_with("assignment")
            && tree
                .child(node, "left")
                .is_some_and(|left| tree.text(left) == value)
            && node > at.node
    });
    let first = *statements.first()?;
    (!is_set).then_some((found, At { node: first, ..at }))
}

struct Walk<'a, 's> {
    program: &'a PythonProgram<'s>,
    tree: &'a Syntax<'s>,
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
        // `args["kind"] and ..` holds the field as well, and is another value.
        let kinds = ["identifier", "subscript", "call"];
        self.tree.text(node) == self.value
            || (kinds.contains(&self.tree.kind(node)) && (self.is_field)(self.here(node)))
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

    fn block(&mut self, node: Option<NodeId>) -> Way {
        let inner: Vec<NodeId> = node
            .into_iter()
            .flat_map(|n| self.tree.children(n))
            .collect();
        self.all(&inner)
    }

    fn statement(&mut self, node: NodeId) -> Way {
        let tree = self.tree;
        match tree.kind(node) {
            "if_statement" => self.branches(node),
            "match_statement" => self.cases(node),
            "raise_statement" => Way::Refused,
            "assert_statement" => {
                let asked = tree.children(node).next();
                match asked.and_then(|asked| self.holds(asked, MAX_INNER)) {
                    Some(false) => Way::Refused,
                    _ => Way::On,
                }
            }
            "return_statement" => {
                let answer = tree.children(node).next();
                match answer.is_some_and(|answer| self.says_no(answer, MAX_INNER)) {
                    true => Way::Refused,
                    false => Way::Left,
                }
            }
            "break_statement" | "continue_statement" => Way::Left,
            _ if self.may_return(node) => Way::Left,
            _ => Way::On,
        }
    }

    fn branches(&mut self, node: NodeId) -> Way {
        let tree = self.tree;
        let mut arms = vec![(
            tree.child(node, "condition"),
            tree.child(node, "consequence"),
        )];
        let mut rest = None;
        for clause in tree.children(node) {
            match tree.kind(clause) {
                "elif_clause" => arms.push((
                    tree.child(clause, "condition"),
                    tree.child(clause, "consequence"),
                )),
                "else_clause" => rest = tree.child_of_kind(clause, "block"),
                _ => {}
            }
        }
        let mut arms_of: Vec<(Option<bool>, Way)> = Vec::new();
        for (condition, then) in arms {
            let asked = condition.and_then(|condition| self.holds(condition, MAX_INNER));
            arms_of.push((asked, self.block(then)));
        }
        let mut way = self.block(rest);
        for (asked, then) in arms_of.into_iter().rev() {
            way = match asked {
                Some(true) => then,
                Some(false) => way,
                None => then.or(way),
            };
        }
        way
    }

    fn cases(&mut self, node: NodeId) -> Way {
        let tree = self.tree;
        let subjects = tree.children(node).filter(|n| tree.field(*n) == "subject");
        let subjects: Vec<NodeId> = subjects.collect();
        let given = match subjects.as_slice() {
            [one] => self.text_of(*one, MAX_INNER),
            _ => None,
        };
        let body = tree.child(node, "body");
        let cases: Vec<NodeId> = body.into_iter().flat_map(|b| tree.children(b)).collect();
        let mut arms: Vec<(Option<bool>, Way)> = Vec::new();
        for case in cases.into_iter().filter(|n| tree.is(*n, "case_clause")) {
            let way = self.block(tree.child(case, "consequence"));
            let patterns = tree.children(case).filter(|n| tree.is(*n, "case_pattern"));
            let patterns: Vec<NodeId> = patterns.collect();
            let is_it = match (patterns.as_slice(), &given) {
                ([one], Some(given)) if tree.child(case, "guard").is_none() => {
                    self.is_of_pattern(*one, given)
                }
                _ => None,
            };
            arms.push((is_it, way));
        }
        let mut way = Way::On;
        for (is_it, then) in arms.into_iter().rev() {
            way = match is_it {
                Some(true) => then,
                Some(false) => way,
                None => then.or(way),
            };
        }
        way
    }

    /// `case "a" | "b":`, `case _:`.
    fn is_of_pattern(&mut self, pattern: NodeId, given: &str) -> Option<bool> {
        let tree = self.tree;
        let whole = tree.text(pattern).trim();
        if whole == "_" {
            return Some(true);
        }
        let strings = tree.subtree(pattern).filter(|n| tree.is(*n, "string"));
        let strings: Vec<NodeId> = strings.collect();
        let is_only_texts = whole.split('|').count() == strings.len()
            && whole
                .split('|')
                .all(|part| part.trim().starts_with(['"', '\'']));
        let texts = strings.into_iter().map(|n| self.program.text(self.here(n)));
        let texts: Option<Vec<String>> = texts.collect();
        self.is_among(texts.filter(|_| is_only_texts), given)
    }

    /// Whether the function may end inside a statement that is not walked.
    fn may_return(&self, node: NodeId) -> bool {
        let tree = self.tree;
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
        let tree = self.tree;
        let node = bare(self.program, self.here(node)).node;
        if self.text_of(node, left).is_some() {
            return Some(true);
        }
        match tree.kind(node) {
            "not_operator" => self
                .holds(tree.child(node, "argument")?, left)
                .map(|is| !is),
            "boolean_operator" => {
                let decides = tree.text(tree.child(node, "operator")?) == "or";
                let sides = [tree.child(node, "left")?, tree.child(node, "right")?];
                let ways = sides.map(|side| self.holds(side, left));
                if ways.contains(&Some(decides)) {
                    return Some(decides);
                }
                (ways == [Some(!decides); 2]).then_some(!decides)
            }
            "comparison_operator" => self.compared(node, left),
            "call" if tree.text(tree.child(node, "function")?) == "isinstance" => {
                let arguments = self.program.arguments(self.here(node));
                let [of, kind] = arguments.as_slice() else {
                    return None;
                };
                let is_it = self.is_value(of.value);
                is_it.then_some(tree.text(kind.value) == "str")
            }
            // `TABLE.get(args["kind"])`
            "call" => {
                let callee = tree.child(node, "function")?;
                let is_get = tree.text(tree.child(callee, "attribute")?) == "get";
                let arguments = self.program.arguments(self.here(node));
                let [key] = arguments.as_slice() else {
                    return None;
                };
                let given = self.text_of(key.value, left).filter(|_| is_get)?;
                let table = self.here(tree.child(callee, "object")?);
                self.is_among(names(self.program, table), &given)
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
        let tree = self.tree;
        let sides = operands(tree, node);
        let [one, other] = sides.as_slice() else {
            return None;
        };
        let operator = operator(tree, node);
        if matches!(operator.as_str(), "in" | "not in") {
            let given = self.text_of(*one, left)?;
            let is_in = self.is_among(names(self.program, self.here(*other)), &given)?;
            return Some(is_in == (operator == "in"));
        }
        let is_not = matches!(operator.as_str(), "!=" | "is not");
        if !is_not && !matches!(operator.as_str(), "==" | "is") {
            return None;
        }
        if tree.text(*other) == "None" {
            return self.holds(*one, left).map(|is| is == is_not);
        }
        for (one, other) in [(*one, *other), (*other, *one)] {
            let Some(given) = self.text_of(one, left) else {
                continue;
            };
            let text = self.program.text(self.here(other))?;
            let is_it = given == text;
            self.met.named.insert(text);
            return Some(is_it != is_not);
        }
        None
    }

    /// The text at `node`, when it is made from the value alone.
    fn text_of(&mut self, node: NodeId, left: usize) -> Option<String> {
        let left = left.checked_sub(1)?;
        let tree = self.tree;
        let node = bare(self.program, self.here(node)).node;
        if self.is_value(node) {
            return Some(self.text.to_string());
        }
        match tree.kind(node) {
            // `args.get("kind") or "ship"`: here it is given.
            "boolean_operator" => {
                let is_or = tree.text(tree.child(node, "operator")?) == "or";
                let first = tree.child(node, "left")?;
                is_or.then(|| self.text_of(first, left))?
            }
            "call" => {
                let callee = tree.child(node, "function")?;
                let method = tree.text(tree.child(callee, "attribute")?);
                let of = tree.child(callee, "object")?;
                if !matches!(method, "strip" | "lower" | "upper") {
                    return None;
                }
                let text = self.text_of(of, left)?;
                self.met.is_recast |= method != "strip";
                Some(match method {
                    "lower" => text.to_lowercase(),
                    "upper" => text.to_uppercase(),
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

    /// Whether an answer says that the call was refused: `{"error": "unknown kind"}`.
    fn says_no(&self, node: NodeId, left: usize) -> bool {
        let Some(left) = left.checked_sub(1) else {
            return false;
        };
        let tree = self.tree;
        let node = bare(self.program, self.here(node)).node;
        match tree.kind(node) {
            "string" | "concatenated_string" => {
                let text = tree.text(node);
                is_a_refusal(text.trim_start_matches(['f', 'r']))
            }
            "list" | "tuple" => tree.children(node).any(|item| self.says_no(item, left)),
            "dictionary" => tree.children(node).any(|pair| {
                let Some(value) = tree.child(pair, "value") else {
                    return false;
                };
                let key = tree.child(pair, "key").map_or("", |key| tree.text(key));
                let key = key.trim_matches(['"', '\'']);
                (key == "error" && tree.is(value, "string"))
                    || (key == "is_error" && tree.text(value) == "True")
                    || (tells_of_it(key) && self.says_no(value, left))
            }),
            "call" => {
                let callee = tree.child(node, "function").map_or("", |c| tree.text(c));
                let arguments = self.program.arguments(self.here(node));
                let mut arguments = arguments.iter();
                makes_a_refusal(callee) || arguments.any(|one| self.says_no(one.value, left))
            }
            _ => false,
        }
    }
}
