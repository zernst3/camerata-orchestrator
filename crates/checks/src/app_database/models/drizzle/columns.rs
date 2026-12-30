//! The columns of one table of Drizzle, with the rules on them.

use camerata_api_types::app_database::Name;

use super::super::ModelColumn;
use super::Read;
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Value};

const NOT_SHOWN: &str = "the code does not show all of its columns";
/// Objects and values followed from one table.
const MAX_STEPS: usize = 400;
/// Values followed from one column.
const MAX_DEEP: usize = 6;

/// A column with the key that the code uses for it.
struct Keyed {
    key: String,
    column: ModelColumn,
}

/// The columns of a table, the rules over more than one of them, and why it may have more columns.
type Columns = (Vec<ModelColumn>, Vec<Vec<String>>, Option<String>);

/// What gives a column its name that a function of the app makes.
enum NamedBy {
    /// The function itself, or the key of the column.
    Itself,
    /// The caller, with this argument.
    Argument(usize),
    Unknown,
}

impl Read<'_, '_> {
    /// The columns of the table that `call` makes. `Some` reason: it may have more.
    pub(super) fn columns(&self, call: At) -> Columns {
        let not_shown = || (Vec::new(), Vec::new(), Some(NOT_SHOWN.to_string()));
        let Some(object) = self.argument(call, 1).and_then(|at| self.object(at)) else {
            return not_shown();
        };
        let mut found = Vec::new();
        let mut whole = true;
        let mut open = vec![object];
        let mut steps = MAX_STEPS;
        while let Some(object) = open.pop() {
            let Some(module) = self.program.module(object.file) else {
                return not_shown();
            };
            let tree = &module.tree;
            for member in tree.children(object.node) {
                steps = steps.saturating_sub(1);
                if steps == 0 {
                    return not_shown();
                }
                let here = |node| At { node, ..object };
                let (key, value) = match tree.kind(member) {
                    "spread_element" => {
                        let inside = tree.children(member).next();
                        match inside.and_then(|node| self.object(here(node))) {
                            Some(object) => open.push(object),
                            None => whole = false,
                        }
                        continue;
                    }
                    "pair" => (tree.child(member, "key"), tree.child(member, "value")),
                    "shorthand_property_identifier" => (Some(member), Some(member)),
                    _ => (None, None),
                };
                let (Some(key), Some(value)) = (key, value) else {
                    whole = false;
                    continue;
                };
                if tree.is(key, "computed_property_name") {
                    whole = false;
                    continue;
                }
                let key = plain_key(tree.text(key)).to_string();
                match self.column(here(value), &key, MAX_DEEP) {
                    Some(column) if !column.name.is_empty() => found.push(Keyed { key, column }),
                    _ => whole = false,
                }
            }
        }
        let rules = self.argument(call, 2);
        let unique = rules.map(|rules| self.rules(rules, &mut found));
        let columns = found.into_iter().map(|k| k.column).collect();
        let not_whole = (!whole).then(|| NOT_SHOWN.to_string());
        (columns, unique.unwrap_or_default(), not_whole)
    }

    /// The object at `at`, also one that a function gives back: `(t) => ({ id: t.serial() })`.
    fn object(&self, at: At) -> Option<At> {
        let Value::Code(at) = self.program.value(at) else {
            return None;
        };
        let module = self.program.module(at.file)?;
        let kind = module.tree.kind(at.node);
        if kind == "object" {
            return Some(at);
        }
        let function = match kind {
            "call_expression" => self.program.callee(at)?,
            _ if is_function(kind) => at,
            _ => return None,
        };
        let returns = self.program.returns(function);
        let [only] = returns.as_slice() else {
            return None;
        };
        let module = self.program.module(only.file)?;
        let node = module.bare(only.node);
        module
            .tree
            .is(node, "object")
            .then_some(At { node, ..*only })
    }

    /// `varchar("name", { length: 20 }).notNull().default("")`
    fn column(&self, at: At, key: &str, deep: usize) -> Option<ModelColumn> {
        let deep = deep.checked_sub(1)?;
        let module = self.program.module(at.file)?;
        let tree = &module.tree;
        let mut column = ModelColumn {
            line: tree.line(at.node) as usize,
            ..ModelColumn::default()
        };
        let mut node = module.bare(at.node);
        loop {
            if !tree.is(node, "call_expression") {
                // A column that is written down somewhere else.
                let Value::Code(value) = self.program.value(At { node, ..at }) else {
                    return None;
                };
                if value.node == node && value.file == at.file {
                    return None;
                }
                return Some(self.column(value, key, deep)?.with(column));
            }
            let callee = module.bare(tree.child(node, "function")?);
            let is_chain = tree.is(callee, "member_expression");
            let inner = is_chain.then(|| tree.child(callee, "object")).flatten();
            let inner = inner.map(|n| module.bare(n));
            let on_a_call = inner.filter(|n| tree.is(*n, "call_expression"));
            // `idColumn.notNull()`, and `t.integer()` where `t` is what the table is given.
            let on_a_name = inner.filter(|n| {
                let value = self.program.value(At { node: *n, ..at });
                tree.is(*n, "identifier")
                    && matches!(value, Value::Code(v) if self
                        .program
                        .module(v.file)
                        .is_some_and(|m| m.tree.is(v.node, "call_expression")))
            });
            let Some(next) = on_a_call.or(on_a_name) else {
                return self.base(At { node, ..at }, callee, key, deep, column);
            };
            let method = tree.child(callee, "property").map(|p| tree.text(p));
            self.rule(method.unwrap_or_default(), At { node, ..at }, &mut column);
            node = next;
        }
    }

    /// The call at the start of a column, which gives the type and may give the name.
    fn base(
        &self,
        call: At,
        callee: NodeId,
        key: &str,
        deep: usize,
        mut column: ModelColumn,
    ) -> Option<ModelColumn> {
        let first = self.argument(call, 0);
        let callee = At {
            node: callee,
            ..call
        };
        // `myId()` with a function of the app that gives back a column.
        if let Value::Code(function) = self.program.value(callee) {
            let module = self.program.module(function.file)?;
            if is_function(module.tree.kind(function.node)) {
                let returns = self.program.returns(function);
                let [only] = returns.as_slice() else {
                    return None;
                };
                let mut made = self.column(*only, key, deep)?.with(column);
                match self.named_by(*only, function, deep) {
                    NamedBy::Itself => {}
                    NamedBy::Argument(index) => {
                        // Without the argument it is the usual name, or the key.
                        if let Some(given) = self.argument(call, index) {
                            made.name = match self.program.value(given) {
                                // The caller of the function around this one says it.
                                Value::Param(..) => String::new(),
                                _ => self.text(given)?,
                            };
                        }
                    }
                    NamedBy::Unknown => return None,
                }
                return Some(made);
            }
        }
        let is_text = |at: &At| matches!(self.program.kind(*at), "string" | "template_string");
        // `sealed("orders", "note")` of a file that was not read: either may be the name.
        let texts = (0..2).filter_map(|n| self.argument(call, n));
        if texts.filter(|at| is_text(at)).count() == 2 && self.imported(callee).is_none() {
            return None;
        }
        // `(name = "created_at") => integer(name)`: a caller that gives another name says it.
        let usual = first.and_then(|at| match self.program.value(at) {
            Value::Param(file, param) => param.default.map(|node| At { file, node }),
            _ => None,
        });
        let first = usual.or(first);
        column.name = match first.filter(|at| is_text(at) || self.is_a_name(*at)) {
            Some(at) => self.text(at)?,
            None if self.is_snake => snake(key),
            None => key.to_string(),
        };
        Some(column)
    }

    /// What gives the column at `at` its name, which `function` gives back:
    /// `(table, column) => sealed(table)(column)` takes the second argument.
    fn named_by(&self, at: At, function: At, deep: usize) -> NamedBy {
        let Some(deep) = deep.checked_sub(1) else {
            return NamedBy::Unknown;
        };
        let Some(module) = self.program.module(at.file) else {
            return NamedBy::Unknown;
        };
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let mut call = module.bare(at.node);
        let callee = loop {
            let callee = tree.child(call, "function").map(|n| module.bare(n));
            let Some(callee) = callee.filter(|_| tree.is(call, "call_expression")) else {
                return NamedBy::Itself;
            };
            // `integer(name).notNull()`
            let inner = tree.child(callee, "object").map(|n| module.bare(n));
            match inner.filter(|n| tree.is(*n, "call_expression")) {
                Some(inner) if tree.is(callee, "member_expression") => call = inner,
                _ => break callee,
            }
        };
        let mut index = 0;
        if let Value::Code(inner) = self.program.value(here(callee)) {
            let is_own = self.program.module(inner.file);
            if is_own.is_some_and(|m| is_function(m.tree.kind(inner.node))) {
                let returns = self.program.returns(inner);
                let [only] = returns.as_slice() else {
                    return NamedBy::Unknown;
                };
                match self.named_by(*only, inner, deep) {
                    NamedBy::Argument(of) => index = of,
                    other => return other,
                }
            }
        }
        let Some(name) = self.argument(here(call), index) else {
            return NamedBy::Itself;
        };
        match self.program.value(name) {
            Value::Param(file, param)
                if file == function.file && param.function == function.node =>
            {
                match param.path.is_empty() {
                    true => NamedBy::Argument(param.index),
                    false => NamedBy::Unknown,
                }
            }
            _ => NamedBy::Itself,
        }
    }

    /// Whether the argument is a name for a text, and not the options of the type.
    fn is_a_name(&self, at: At) -> bool {
        let Value::Code(value) = self.program.value(at) else {
            return false;
        };
        matches!(self.program.kind(value), "string" | "template_string")
    }

    fn rule(&self, method: &str, call: At, column: &mut ModelColumn) {
        match method {
            "notNull" => column.required = true,
            "primaryKey" => {
                column.required = true;
                column.is_key = true;
            }
            "unique" => column.unique = true,
            "references" => {
                let to = self.argument(call, 0).and_then(|at| {
                    let Value::Code(function) = self.program.value(at) else {
                        return None;
                    };
                    let returns = self.program.returns(function);
                    let first = *returns.first()?;
                    self.table_of(first)
                });
                column.to = to;
            }
            _ if method.contains("efault") || method.contains("nUpdate") => column.default = true,
            _ => {}
        }
    }

    /// The table that the column at `at` is one of: `users.id`.
    fn table_of(&self, at: At) -> Option<Name> {
        let module = self.program.module(at.file)?;
        let node = module.bare(at.node);
        let object = module.tree.child(node, "object")?;
        let Value::Code(table) = self.program.value(At { node: object, ..at }) else {
            return None;
        };
        self.names.get(&table).cloned()
    }

    /// The rules that stand beside the columns: `uniqueIndex("a").on(t.email)`. Gives back those
    /// over more than one column, and the key.
    fn rules(&self, rules: At, found: &mut [Keyed]) -> Vec<Vec<String>> {
        let mut unique = Vec::new();
        let Some(module) = self.program.module(rules.file) else {
            return unique;
        };
        let tree = &module.tree;
        let (start, end) = tree.span(rules.node);
        let is_inside = |call: &&NodeId| {
            let (from, to) = tree.span(**call);
            start <= from && to <= end
        };
        let key_of = |node: NodeId| {
            let property = tree.child(node, "property")?;
            Some(tree.text(property).to_string())
        };
        for call in module.calls.iter().filter(is_inside) {
            let Some(callee) = tree.child(*call, "function") else {
                continue;
            };
            let here = |node| At { node, ..rules };
            if self.imported(here(callee)) == Some("foreignKey") {
                let options = self.argument(here(*call), 0);
                let Some(options) = options.filter(|at| tree.is(at.node, "object")) else {
                    continue;
                };
                let first_of = |key: &str| {
                    let mut members = tree.children(options.node);
                    let pair = members
                        .find(|m| tree.child(*m, "key").is_some_and(|k| tree.text(k) == key))?;
                    tree.children(tree.child(pair, "value")?).next()
                };
                let from = first_of("columns").and_then(key_of);
                let to = first_of("foreignColumns").and_then(|node| self.table_of(here(node)));
                if let Some(one) = found.iter_mut().find(|k| Some(&k.key) == from.as_ref()) {
                    one.column.to = one.column.to.take().or(to);
                }
                continue;
            }
            // `primaryKey({ columns: [t.shopId, t.id] })`, or with the columns alone.
            if self.imported(here(callee)) == Some("primaryKey") {
                let given = module.arguments(*call);
                let columns = given.first().filter(|node| tree.is(**node, "object"));
                let columns = columns.and_then(|options| {
                    let mut members = tree.children(*options);
                    let pair = members.find(|m| {
                        tree.child(*m, "key")
                            .is_some_and(|k| tree.text(k) == "columns")
                    })?;
                    Some(tree.children(tree.child(pair, "value")?).collect())
                });
                unique.extend(names_of(&columns.unwrap_or(given), found, key_of));
                continue;
            }
            // `.on(...)`, after `unique(...)` or `uniqueIndex(...)`
            let is_on = tree.child(callee, "property").map(|p| tree.text(p)) == Some("on");
            let made = tree.child(callee, "object").filter(|_| is_on);
            let made = made.and_then(|n| tree.child(n, "function"));
            let made = made.and_then(|n| self.imported(here(n)));
            if !matches!(made, Some("unique" | "uniqueIndex")) {
                continue;
            }
            let given = module.arguments(*call);
            // `.on(t.email).where(...)` holds for some rows only.
            let above = tree.child(tree.parent(*call), "property");
            let is_for_some = above.is_some_and(|p| tree.text(p) == "where");
            let [only] = given[..] else {
                let all = names_of(&given, found, key_of).filter(|_| !is_for_some);
                unique.extend(all);
                continue;
            };
            let key = key_of(only);
            if let Some(one) = found.iter_mut().find(|k| Some(&k.key) == key.as_ref()) {
                one.column.unique = true;
            }
        }
        unique
    }
}

/// The names in the database of the columns at `nodes`. `None` when one of them is not shown.
fn names_of(
    nodes: &[NodeId],
    found: &[Keyed],
    key_of: impl Fn(NodeId) -> Option<String>,
) -> Option<Vec<String>> {
    let name = |node: &NodeId| {
        let key = key_of(*node)?;
        let column = found.iter().find(|one| one.key == key)?;
        Some(column.column.name.clone())
    };
    let names: Option<Vec<String>> = nodes.iter().map(name).collect();
    names.filter(|names| !names.is_empty())
}

impl ModelColumn {
    /// The column with the rules that `later` adds to it, at the line of `later`.
    fn with(mut self, later: ModelColumn) -> Self {
        self.line = later.line;
        self.required |= later.required;
        self.unique |= later.unique;
        self.is_key |= later.is_key;
        self.default |= later.default;
        self.to = later.to.or(self.to);
        self
    }
}

/// `dueDate` as `due_date`, the way Drizzle writes it.
fn snake(key: &str) -> String {
    let mut out = String::new();
    let mut last = '_';
    let mut chars = key.chars().peekable();
    while let Some(c) = chars.next() {
        let starts_a_word = c.is_uppercase()
            && last != '_'
            && (!last.is_uppercase() || chars.peek().is_some_and(|n| n.is_lowercase()));
        if starts_a_word {
            out.push('_');
        }
        out.extend(c.to_lowercase());
        last = c;
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_key_in_the_way_of_the_database() {
        for (key, name) in [
            ("dueDate", "due_date"),
            ("userID", "user_id"),
            ("id", "id"),
            ("htmlURLText", "html_url_text"),
        ] {
            assert_eq!(super::snake(key), name);
        }
    }
}
