//! The SQL that an expression gives, with [`HOLE`] for everything that is put in while it runs.
//!
//! A condition gives more than one text. A text in a constant, one that a function gives back, one
//! that grows by `+=` and a list with `join` are followed.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};

use camerata_api_types::app_database::{Name, DEFAULT_SCHEMA};

use super::statement::HOLE;
use super::{last_name, TAGS};
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// Pieces of one text that is put together.
const MOST_PIECES: usize = 400;

/// So many texts one expression may give. Where conditions make more, they are holes.
const MOST_TEXTS: usize = 8;

/// How deep a text may lead to another one.
const DEEPEST: usize = 12;

/// Functions that make a piece of SQL of a plain text.
const MAKES_SQL: &[&str] = &["raw", "unsafe", "literal"];

pub(super) struct Texts<'p, 's> {
    program: &'p Program<'s>,
    /// The tables of Drizzle: `` sql`select id from ${orders}` ``.
    tables: &'p HashMap<At, Name>,
    left: Cell<usize>,
    /// The tagged texts that stand in another one that was read.
    pub(super) used: RefCell<BTreeSet<At>>,
}

impl<'p, 's> Texts<'p, 's> {
    /// The texts that `at` may give. `None` when it shows none at all. `is_tagged`: what is put in
    /// is a value and no text, unless it is SQL of its own.
    pub(super) fn of(
        program: &'p Program<'s>,
        tables: &'p HashMap<At, Name>,
        at: At,
        is_tagged: bool,
    ) -> Option<(Vec<String>, BTreeSet<At>)> {
        let texts = Texts {
            program,
            tables,
            left: Cell::new(MOST_PIECES),
            used: RefCell::default(),
        };
        let mut found = texts.text(at, is_tagged, DEEPEST)?;
        let mut known = BTreeSet::new();
        found.retain(|text| known.insert(text.clone()));
        Some((found, texts.used.into_inner()))
    }

    fn text(&self, at: At, is_tagged: bool, deep: usize) -> Option<Vec<String>> {
        self.left.set(self.left.get().checked_sub(1)?);
        let deep = deep.checked_sub(1)?;
        let module = self.program.module(at.file)?;
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let node = module.bare(at.node);
        match tree.kind(node) {
            "string" => {
                let inside = tree.text(node);
                let inside = inside.get(1..inside.len().saturating_sub(1))?;
                Some(vec![without_marks(&unescaped(inside))])
            }
            "number" => Some(vec![tree.text(node).to_string()]),
            "template_string" => self.template(here(node), is_tagged, deep),
            "binary_expression" => self.sum(here(node), is_tagged, deep),
            "ternary_expression" => {
                let of = |name: &str| {
                    let part = tree.child(node, name)?;
                    self.text(here(part), is_tagged, deep)
                };
                match (of("consequence"), of("alternative")) {
                    (Some(mut one), Some(other)) => {
                        one.extend(other);
                        Some(one)
                    }
                    _ => None,
                }
            }
            "call_expression" => self.call(here(node), is_tagged, deep),
            "identifier" => {
                if let Some(grown) = self.grown(module, here(node), is_tagged, deep) {
                    return Some(grown);
                }
                self.stands_for(here(node), is_tagged, deep)
            }
            "member_expression" | "subscript_expression" => {
                self.stands_for(here(node), is_tagged, deep)
            }
            _ => None,
        }
    }

    fn stands_for(&self, at: At, is_tagged: bool, deep: usize) -> Option<Vec<String>> {
        match self.program.value(at) {
            Value::Code(value) if value != at => self.text(value, is_tagged, deep),
            _ => None,
        }
    }

    /// What is put into a text. A hole keeps the name of what is put in, which may say what it is.
    fn piece(&self, at: At, is_tagged: bool, deep: usize) -> Vec<String> {
        let shown = match is_tagged {
            // Only SQL of its own goes in as text. Everything else is a value.
            true => self.sql_piece(at, deep),
            false => self.text(at, false, deep),
        };
        shown.unwrap_or_else(|| vec![hole(self.program.text(at))])
    }

    /// `` ${sql`...`} ``, `${sql.raw("...")}`, `${isOpen ? sql`...` : sql``}`, and a name for one.
    fn sql_piece(&self, at: At, deep: usize) -> Option<Vec<String>> {
        let deep = deep.checked_sub(1)?;
        let module = self.program.module(at.file)?;
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let node = module.bare(at.node);
        match tree.kind(node) {
            "call_expression" => {
                let callee = tree.child(node, "function")?;
                let name = last_name(module, callee)?;
                let given = tree.child(node, "arguments")?;
                if tree.is(given, "template_string") {
                    let found = TAGS
                        .contains(&name)
                        .then(|| self.text(here(given), true, deep));
                    self.used.borrow_mut().insert(here(node));
                    return found.flatten();
                }
                let first = module.arguments(node).first().copied();
                if MAKES_SQL.contains(&name) {
                    return self.text(here(first?), false, deep);
                }
                // `sql(["id", "total"])`, a list of names.
                let is_tag = TAGS.contains(&name) && !tree.is(callee, "member_expression");
                if let Some(names) = first.filter(|_| is_tag) {
                    let names = self.list(here(names), deep)?;
                    let names = names.into_iter().map(|n| format!("\"{n}\""));
                    return Some(vec![names.collect::<Vec<_>>().join(", ")]);
                }
                let function = self.program.callee(here(node))?;
                let returned = self.program.returns(function);
                self.all(&returned, |at| self.sql_piece(at, deep))
            }
            "ternary_expression" => {
                let of = |name: &str| self.sql_piece(here(tree.child(node, name)?), deep);
                let (mut one, other) = (of("consequence")?, of("alternative")?);
                one.extend(other);
                Some(one)
            }
            "identifier" | "member_expression" => {
                // `Prisma.empty`
                if last_name(module, node) == Some("empty") {
                    return Some(vec![String::new()]);
                }
                match self.program.value(here(node)) {
                    Value::Code(value) if self.tables.contains_key(&value) => {
                        let Name { schema, name } = &self.tables[&value];
                        Some(vec![match schema.as_str() {
                            DEFAULT_SCHEMA => format!("\"{name}\""),
                            _ => format!("\"{schema}\".\"{name}\""),
                        }])
                    }
                    Value::Code(value) if value != here(node) => self.sql_piece(value, deep),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The texts of all of these, when each has some.
    fn all(&self, of: &[At], text: impl Fn(At) -> Option<Vec<String>>) -> Option<Vec<String>> {
        let mut found = Vec::new();
        for at in of {
            found.extend(text(*at)?);
        }
        (!found.is_empty() && found.len() <= MOST_TEXTS).then_some(found)
    }

    fn template(&self, at: At, is_tagged: bool, deep: usize) -> Option<Vec<String>> {
        let module = self.program.module(at.file)?;
        let tree = &module.tree;
        let whole = tree.text(at.node);
        let (start, _) = tree.span(at.node);
        let mut out: Vec<(String, Chosen)> = vec![Default::default()];
        let mut from = 1;
        for put_in in tree.children(at.node) {
            if !tree.is(put_in, "template_substitution") {
                continue;
            }
            let (open, close) = tree.span(put_in);
            let before = without_marks(&unescaped(whole.get(from..open - start)?));
            let inside = tree.children(put_in).next();
            let texts = match inside {
                Some(inside) => self.piece_by_side(At { node: inside, ..at }, is_tagged, deep),
                None => vec![(HOLE.to_string(), None)],
            };
            out = put_together(&out, &before, &texts);
            from = close - start;
        }
        let last = whole.get(from..whole.len().saturating_sub(1))?;
        let last = without_marks(&unescaped(last));
        Some(out.into_iter().map(|(text, _)| text + &last).collect())
    }

    /// What is put into a text, each with the condition that gives it: two pieces that hang on
    /// the same one go in together, `${isOpen ? join : ""} ... ${isOpen ? filter : ""}`.
    fn piece_by_side(&self, at: At, is_tagged: bool, deep: usize) -> Vec<(String, Option<Side>)> {
        let of = match self.program.value(at) {
            Value::Code(value) => value,
            _ => at,
        };
        let sides = self.program.module(of.file).and_then(|module| {
            let tree = &module.tree;
            let node = module.bare(of.node);
            let part = |name: &str| {
                tree.child(node, name)
                    .filter(|_| tree.is(node, "ternary_expression"))
            };
            let asked = tree.text(part("condition")?).to_string();
            let sides = [(part("consequence")?, true), (part("alternative")?, false)];
            let texts = sides.map(|(node, is)| {
                let texts = self.piece(At { node, ..of }, is_tagged, deep).into_iter();
                let side = (asked.clone(), is);
                texts
                    .map(|text| (text, Some(side.clone())))
                    .collect::<Vec<_>>()
            });
            Some(texts.concat())
        });
        sides.unwrap_or_else(|| {
            let texts = self.piece(at, is_tagged, deep).into_iter();
            texts.map(|text| (text, None)).collect()
        })
    }

    fn sum(&self, at: At, is_tagged: bool, deep: usize) -> Option<Vec<String>> {
        let module = self.program.module(at.file)?;
        let tree = &module.tree;
        let operator = tree.child(at.node, "operator").map(|o| tree.text(o));
        let side = |name: &str| {
            let node = tree.child(at.node, name)?;
            Some(At { node, ..at })
        };
        let (left, right) = (side("left")?, side("right")?);
        if matches!(operator, Some("||" | "??")) {
            let (mut one, other) = (
                self.text(left, is_tagged, deep)?,
                self.text(right, is_tagged, deep)?,
            );
            one.extend(other);
            return Some(one);
        }
        // `a && "text"` gives the text or nothing.
        if operator == Some("&&") {
            let mut one = self.text(right, is_tagged, deep)?;
            one.push(String::new());
            return Some(one);
        }
        let texts = |at: At| self.text(at, is_tagged, deep);
        let (one, other) = (texts(left), texts(right));
        if one.is_none() && other.is_none() {
            return None;
        }
        let or_hole = |texts: Option<Vec<String>>, at: At| {
            texts.unwrap_or_else(|| vec![hole(self.program.text(at))])
        };
        let first = or_hole(one, left);
        Some(joined(&first, "", &or_hole(other, right)))
    }

    /// `["select id", "from orders"].join(" ")`, `text.trim()`, and what a function gives back.
    fn call(&self, at: At, is_tagged: bool, deep: usize) -> Option<Vec<String>> {
        let module = self.program.module(at.file)?;
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let callee = module.bare(tree.child(at.node, "function")?);
        let given = tree.child(at.node, "arguments")?;
        if tree.is(given, "template_string") {
            // `` sql`...` `` in a constant
            let name = last_name(module, callee)?;
            let found = TAGS
                .contains(&name)
                .then(|| self.text(here(given), true, deep));
            self.used.borrow_mut().insert(at);
            return found.flatten();
        }
        if tree.is(callee, "member_expression") {
            let object = tree.child(callee, "object")?;
            match last_name(module, callee) {
                Some("join") => {
                    let between = match module.arguments(at.node).first() {
                        Some(between) => self.text(here(*between), false, deep)?.pop()?,
                        None => ",".to_string(),
                    };
                    let items = self.items(here(object), deep)?;
                    let mut out = vec![String::new()];
                    for (i, item) in items.iter().enumerate() {
                        out = joined(&out, if i > 0 { &between } else { "" }, item);
                    }
                    return Some(out);
                }
                Some("trim" | "toString" | "trimEnd" | "trimStart") => {
                    return self.text(here(object), is_tagged, deep);
                }
                _ => {}
            }
        }
        let function = self.program.callee(at)?;
        let returned = self.program.returns(function);
        self.all(&returned, |at| self.text(at, is_tagged, deep))
    }

    /// The plain texts of a list that shows all of them.
    fn list(&self, at: At, deep: usize) -> Option<Vec<String>> {
        let items = self.items(at, deep)?.into_iter();
        let one = |mut texts: Vec<String>| {
            let only = texts.pop()?;
            (texts.is_empty() && !only.contains(HOLE)).then_some(only)
        };
        items.map(one).collect()
    }

    /// The texts of each part of a list, with what `push` adds to it later.
    fn items(&self, at: At, deep: usize) -> Option<Vec<Vec<String>>> {
        let module = self.program.module(at.file)?;
        let node = module.bare(at.node);
        let at = At { node, ..at };
        let list = match module.tree.is(node, "array") {
            true => at,
            false => match self.program.value(at) {
                Value::Code(list) if self.program.kind(list) == "array" => list,
                _ => return None,
            },
        };
        let of = self.program.module(list.file)?;
        let mut found = Vec::new();
        for item in of.tree.children(list.node) {
            found.push(self.piece(At { node: item, ..list }, false, deep));
        }
        let key = of.tree.is(of.tree.parent(list.node), "variable_declarator");
        let name = of
            .tree
            .child(of.tree.parent(list.node), "name")
            .filter(|_| key);
        let name = name.filter(|name| of.tree.is(*name, "identifier"));
        let key = name.and_then(|name| of.key_of(of.tree.text(name), name));
        for place in key.into_iter().flat_map(|key| of.places_of(key)) {
            let member = of.tree.parent(*place);
            let call = of.tree.parent(member);
            let adds = of.tree.is(member, "member_expression")
                && of.tree.is(call, "call_expression")
                && matches!(last_name(of, member), Some("push" | "unshift"));
            for given in of.arguments(call).into_iter().filter(|_| adds) {
                found.push(self.piece(
                    At {
                        node: given,
                        ..list
                    },
                    false,
                    deep,
                ));
            }
        }
        Some(found)
    }

    /// `let text = "select ..."; if (day) text += " where day = $1";`, with all that is added.
    fn grown(
        &self,
        module: &Module<'s>,
        at: At,
        is_tagged: bool,
        deep: usize,
    ) -> Option<Vec<String>> {
        let tree = &module.tree;
        let key = module.key_of(tree.text(at.node), at.node)?;
        if !matches!(module.binding(key.1, at.node), Some(Binding::Other)) {
            return None;
        }
        let Some(Binding::Value(first)) = module.binding_at(key) else {
            return None;
        };
        let here = |node| At { node, ..at };
        let mut out = self.text(here(*first), is_tagged, deep)?;
        for place in module.places_of(key) {
            let up = tree.parent(*place);
            if tree.field(*place) != "left" {
                continue;
            }
            let right = tree.child(up, "right");
            match (tree.kind(up), right) {
                ("augmented_assignment_expression", Some(right)) => {
                    let added = self.piece(here(right), is_tagged, deep);
                    out = joined(&out, "", &added);
                }
                // Another value from here on.
                ("assignment_expression", _) => return None,
                _ => {}
            }
        }
        Some(out)
    }
}

/// Each text of `one`, `between` and each of `other`. Too many leave a hole for the last part.
/// A condition as it is written, and whether it holds.
type Side = (String, bool);
/// The conditions that a text stands for.
type Chosen = Vec<Side>;

/// Each text with each piece that may stand beside it.
fn put_together(
    out: &[(String, Chosen)],
    before: &str,
    pieces: &[(String, Option<Side>)],
) -> Vec<(String, Chosen)> {
    let mut found = Vec::new();
    for (text, chosen) in out {
        for (piece, side) in pieces {
            let is_other = |(asked, is): &Side| {
                chosen
                    .iter()
                    .any(|(own, holds)| own == asked && holds != is)
            };
            if side.as_ref().is_some_and(is_other) {
                continue;
            }
            let mut chosen = chosen.clone();
            chosen.extend(side.clone());
            found.push((format!("{text}{before}{piece}"), chosen));
        }
    }
    if found.len() > MOST_TEXTS {
        let add =
            |(text, chosen): &(String, Chosen)| (format!("{text}{before}{HOLE}"), chosen.clone());
        return out.iter().map(add).collect();
    }
    found
}

fn joined(one: &[String], between: &str, other: &[String]) -> Vec<String> {
    if one.len() * other.len() > MOST_TEXTS {
        let add = |text: &String| format!("{text}{between}{HOLE}");
        return one.iter().map(add).collect();
    }
    let with = |text: &String| {
        let all = other.iter().map(|more| format!("{text}{between}{more}"));
        all.collect::<Vec<_>>()
    };
    one.iter().flat_map(with).collect()
}

/// A hole that keeps the last word of what is put in: `${whereClause}` may say that it is no table.
fn hole(of: &str) -> String {
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let is_plain = of.chars().all(|c| is_part(c) || matches!(c, '.' | '$'));
    let last = of.rsplit('.').next().unwrap_or_default();
    match is_plain && last.len() < 40 {
        true => format!("{HOLE}{}", plain_key(last).replace('$', "").to_lowercase()),
        false => HOLE.to_string(),
    }
}

/// `\n` as a line, any other escaped sign as itself.
fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n' | 't' | 'r' | '\n') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            },
            c => out.push(c),
        }
    }
    out
}

/// `{{websiteId::uuid}}`, the way some helpers write a value, as a hole.
fn without_marks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{{") {
        let Some((_, after)) = after.split_once("}}") else {
            break;
        };
        out.push_str(before);
        out.push_str(HOLE);
        rest = after;
    }
    out.push_str(rest);
    out
}
