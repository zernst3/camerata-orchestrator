//! The column that an argument names, also when it is a parameter: `.order(by)` in a function that
//! the repository calls with `"created_at"`, or that says `by: "name" | "created_at"`.

use std::collections::BTreeSet;

use super::callers::Callers;
use super::changes;
use super::client::text;
use super::clients::Clients;
use super::listed;
use super::typed;
use crate::client_server::limits::MAX_USES;
use crate::client_server::syntax::module::{is_function, Module, Param};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::client_server::text::{plain, Piece, Reader};

/// How often a function that hands its own parameter on is asked for its callers.
const MAX_DEEP: usize = 3;

/// Every text that the expression at `at` may be, `None` for one that the code does not show.
/// `is_own`: whether a parameter there belongs to this query alone.
pub(super) fn texts(program: &Clients<'_, '_>, at: At, is_own: bool) -> Vec<Option<String>> {
    let mut read = Reader::new(program).read(at);
    // `const by = known ? "id" : null; if (by) query.eq(by, id)`: without a name nothing is asked.
    let is_nothing = |pieces: &Vec<Piece<'_>>| matches!(pieces.as_slice(), [Piece::Nothing]);
    if !read.iter().all(is_nothing) {
        read.retain(|pieces| !is_nothing(pieces));
    }
    let shown: Vec<Option<String>> = read.iter().flat_map(|t| filled(program, t)).collect();
    if shown.iter().all(Option::is_some) && !shown.is_empty() {
        return shown;
    }
    if let Some(texts) = listed::texts(program, at) {
        return texts.into_iter().map(Some).collect();
    }
    if let Some(text) = listed::joined(program, at) {
        return vec![Some(text)];
    }
    match of_a_parameter(program, at, MAX_DEEP).filter(|_| is_own) {
        Some(texts) if !texts.is_empty() => texts.into_iter().map(Some).collect(),
        _ => vec![None],
    }
}

/// The text with each value that its type or its callers show: `` `orders!inner(${column})` `` with
/// `column: "id" | "total"`.
fn filled(program: &Clients<'_, '_>, pieces: &[Piece<'_>]) -> Vec<Option<String>> {
    let own = with_paths(pieces);
    let mut params = pieces.iter().filter_map(|piece| match piece {
        Piece::Param(param) => Some(param),
        _ => None,
    });
    let (Some(param), None) = (params.next().filter(|_| own.is_none()), params.next()) else {
        return vec![own];
    };
    let of = Param {
        function: param.function.node,
        index: param.index,
        path: param.path.clone(),
        default: param.default.map(|at| at.node),
    };
    let Some(texts) = typed::texts_of_param(program, param.function.file, &of) else {
        return vec![None];
    };
    let put = |text: &String| {
        let pieces: Vec<Piece<'_>> = pieces
            .iter()
            .map(|piece| match piece {
                Piece::Param(_) => Piece::Text(text.clone()),
                other => other.clone(),
            })
            .collect();
        with_paths(&pieces)
    };
    texts.iter().map(put).collect()
}

/// The text, also when the code puts a key into the path of a JSON column: `` `meta->${key}` ``. The
/// column is told all the same.
pub(super) fn with_paths(pieces: &[Piece<'_>]) -> Option<String> {
    let whole = plain(pieces);
    if whole.is_some() {
        return whole;
    }
    let mut text = String::new();
    for piece in pieces {
        match piece {
            Piece::Text(more) => text.push_str(more),
            _ => {
                let last = text.rsplit([',', '(']).next().unwrap_or_default();
                if !last.contains("->") || !(text.ends_with("->") || text.ends_with("->>")) {
                    return None;
                }
                text.push_str("key");
            }
        }
    }
    Some(text)
}

/// What stands between the commas of `ids.map((id) => `note.cs.${id}`).join(",")`: each of them
/// names the same columns.
pub(super) fn each_joined(program: &Program<'_>, at: At) -> Option<At> {
    let joined = object_of(program, at, "join")?;
    let made = object_of(program, joined, "map").and(Some(joined))?;
    let module = program.module(made.file)?;
    let node = *module.arguments(module.bare(made.node)).first()?;
    let Value::Code(each) = program.value(At { node, ..made }) else {
        return None;
    };
    match program.returns(each).as_slice() {
        [only] => Some(*only),
        _ => None,
    }
}

/// `list` of `list.map(...)`.
fn object_of(program: &Program<'_>, at: At, method: &str) -> Option<At> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let call = module.bare(at.node);
    let function = tree
        .is(call, "call_expression")
        .then(|| tree.child(call, "function"))??;
    let is_it = tree
        .child(function, "property")
        .is_some_and(|p| tree.text(p) == method);
    let node = tree.child(function, "object").filter(|_| is_it)?;
    Some(At { node, ..at })
}

/// Whether a condition around the expression at `at`, or one that may leave the function before it,
/// looks at the parameter that it is: `if (table === "shops") await db.from(table)...`.
pub(super) fn is_looked_at(program: &Clients<'_, '_>, at: At) -> bool {
    let Some(module) = program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    let node = module.bare(at.node);
    if !tree.is(node, "identifier") {
        return false;
    }
    let (uses, _) = module.uses_of(tree.text(node), node, MAX_USES);
    let looks = |condition: Option<NodeId>| {
        condition.is_some_and(|condition| uses.iter().any(|one| tree.holds(condition, *one)))
    };
    let mut inside = node;
    while tree.parent(inside) != inside {
        let up = tree.parent(inside);
        if is_function(tree.kind(up)) {
            return false;
        }
        let is_one = match tree.kind(up) {
            "if_statement" | "ternary_expression" | "while_statement" => {
                tree.field(inside) != "condition" && looks(tree.child(up, "condition"))
            }
            "switch_statement" => looks(tree.child(up, "value")),
            "binary_expression" => tree.field(inside) == "right" && looks(tree.child(up, "left")),
            // `if (table === "orders") return;` before it
            "statement_block" => {
                let before = tree.children(up).take_while(|one| *one != inside);
                let mut leaves = before.filter(|one| {
                    tree.is(*one, "if_statement") && {
                        let then = tree.child(*one, "consequence").map(|c| tree.text(c));
                        then.is_some_and(|text| text.contains("return") || text.contains("throw"))
                    }
                });
                leaves.any(|one| looks(tree.child(one, "condition")))
            }
            _ => false,
        };
        if is_one {
            return true;
        }
        inside = up;
    }
    false
}

/// The texts that the conditions around `at` leave for the name there:
/// `if (table === "shops" || table === "orders")`.
pub(super) fn limited_to(program: &Clients<'_, '_>, at: At) -> Option<BTreeSet<String>> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let node = module.bare(at.node);
    if !tree.is(node, "identifier") || changes::is_given_anew(module, node) {
        return None;
    }
    let mut found: Option<BTreeSet<String>> = None;
    let mut inside = node;
    while tree.parent(inside) != inside {
        let up = tree.parent(inside);
        let kind = tree.kind(up);
        if is_function(kind) {
            break;
        }
        let condition = match (kind, tree.field(inside)) {
            ("if_statement" | "ternary_expression", "consequence") => tree.child(up, "condition"),
            ("binary_expression", "right")
                if tree.child(up, "operator").map(|o| tree.text(o)) == Some("&&") =>
            {
                tree.child(up, "left")
            }
            _ => None,
        };
        for one in condition
            .into_iter()
            .flat_map(|c| parts_of(module, c, "&&"))
        {
            let texts = parts_of(module, one, "||")
                .into_iter()
                .map(|one| allowed(program, at, one));
            let Some(texts) = texts.collect::<Option<Vec<_>>>() else {
                continue;
            };
            let texts: BTreeSet<String> = texts.into_iter().flatten().collect();
            found = Some(match found {
                Some(known) => known.intersection(&texts).cloned().collect(),
                None => texts,
            });
        }
        inside = up;
    }
    found.filter(|found| !found.is_empty())
}

/// `a` and `b` of `a && b`.
fn parts_of(module: &Module<'_>, condition: NodeId, operator: &str) -> Vec<NodeId> {
    let tree = &module.tree;
    let mut found = Vec::new();
    let mut left = vec![condition];
    while let Some(node) = left.pop() {
        let node = module.bare(node);
        let is_both = tree.is(node, "binary_expression")
            && tree.child(node, "operator").map(|o| tree.text(o)) == Some(operator);
        match is_both {
            true => left.extend(
                ["left", "right"]
                    .iter()
                    .filter_map(|side| tree.child(node, side)),
            ),
            false => found.push(node),
        }
    }
    found
}

/// The texts for which `table === "shops"` or `["shops"].includes(table)` holds.
fn allowed(program: &Clients<'_, '_>, name: At, one: NodeId) -> Option<BTreeSet<String>> {
    let module = program.module(name.file)?;
    let tree = &module.tree;
    let is_it = |node: NodeId| {
        let node = module.bare(node);
        tree.is(node, "identifier")
            && tree.text(node) == tree.text(module.bare(name.node))
            && module.key_of(tree.text(node), node) == module.key_of(tree.text(node), name.node)
    };
    let text_of = |node: NodeId| {
        let node = module.bare(node);
        tree.is(node, "string")
            .then(|| plain_key(tree.text(node)).to_string())
    };
    if tree.is(one, "binary_expression") {
        let operator = tree.text(tree.child(one, "operator")?);
        let (left, right) = (tree.child(one, "left")?, tree.child(one, "right")?);
        let text = match (is_it(left), is_it(right)) {
            (true, false) => text_of(right)?,
            (false, true) => text_of(left)?,
            _ => return None,
        };
        return matches!(operator, "===" | "==").then(|| BTreeSet::from([text]));
    }
    let function = tree.child(one, "function")?;
    let is_includes = tree.text(tree.child(function, "property")?) == "includes";
    let [given] = module.arguments(one)[..] else {
        return None;
    };
    let node = tree
        .child(function, "object")
        .filter(|_| is_includes && is_it(given))?;
    let node = module.bare(node);
    if tree.is(node, "array") {
        return tree.children(node).map(text_of).collect();
    }
    let list = listed::of_list(program, At { node, ..name })?;
    Some(list.into_iter().collect())
}

/// Whether a type or a map says which texts the expression at `at` may be. The code around it may
/// look which one it is, and what it does then may fit that one alone.
pub(super) fn is_chosen(program: &Clients<'_, '_>, at: At) -> bool {
    let Some(module) = program.module(at.file) else {
        return false;
    };
    let node = module.bare(at.node);
    if module.tree.is(node, "subscript_expression") {
        return true;
    }
    match program.value(At { node, ..at }) {
        Value::Param(file, param) => typed::texts_of_param(program, file, &param).is_some(),
        _ => false,
    }
}

fn of_a_parameter(program: &Clients<'_, '_>, at: At, deep: usize) -> Option<BTreeSet<String>> {
    let deep = deep.checked_sub(1)?;
    let Value::Param(file, param) = program.value(at) else {
        return None;
    };
    if let Some(texts) = typed::texts_of_param(program, file, &param) {
        return Some(texts);
    }
    given(program, file, &param, deep)
}

/// What all callers give for the parameter, with its default. `None` when one call is not shown.
fn given<'s>(
    program: &Clients<'_, 's>,
    file: FileId,
    param: &Param<'s>,
    deep: usize,
) -> Option<BTreeSet<String>> {
    let function = At {
        file,
        node: param.function,
    };
    let callers = Callers::of(program, function);
    if callers.known.is_empty() || !callers.not_followed.is_empty() {
        return None;
    }
    let mut found = BTreeSet::new();
    let default = param.default.map(|node| At { file, node });
    for call in &callers.known {
        let module = program.module(call.file)?;
        let argument = module.arguments(call.node).get(param.index).copied();
        let given = argument.map(|node| At {
            file: call.file,
            node,
        });
        // `useOrders({ by: "id" })` for `({ by }) => ...`
        let given = match (given, param.path.as_slice()) {
            (Some(at), [_, ..]) => {
                let keys = param.path.iter();
                match keys.fold(program.value(at), |v, key| program.member_of(v, key)) {
                    Value::Code(at) => Some(at),
                    Value::Absent => None,
                    _ => return None,
                }
            }
            (given, _) => given,
        };
        // A call without it gets the default, or nothing that names a column.
        let at = given.or(default)?;
        match text(program, at) {
            Some(text) => {
                found.insert(text);
            }
            None => found.extend(of_a_parameter(program, at, deep)?),
        }
    }
    Some(found)
}
