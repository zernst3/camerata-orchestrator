//! Which task a start means when it is no plain name there: the result of a function, an entry of a
//! dictionary, an attribute that is asked for by its name.

use super::callers::In;
use super::*;

/// Functions behind names behind functions.
const MAX_STEPS: usize = 5;

/// What a start stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Started {
    /// The task, by its number.
    Task(usize),
    /// A name that its module doesn't have, or a function that isn't a task.
    Gone(String),
}

impl<'t> Walk<'t> {
    /// The tasks of which each may be started here with these values. Empty when the code doesn't
    /// show it.
    pub(super) fn started(
        &self,
        at: usize,
        node: Node<'t>,
        by_function: &HashMap<(usize, &'t str), usize>,
    ) -> Vec<Started> {
        let mut found = Vec::new();
        let is_known = self.started_in((at, node), by_function, MAX_STEPS, &mut found);
        found.dedup();
        match is_known {
            true => found,
            false => Vec::new(),
        }
    }

    fn started_in(
        &self,
        (at, node): In<'t>,
        by_function: &HashMap<(usize, &'t str), usize>,
        left: usize,
        found: &mut Vec<Started>,
    ) -> bool {
        let Some(left) = left.checked_sub(1) else {
            return false;
        };
        let file = &self.files[at];
        let field = |name: &str| node.child_by_field_name(name);
        match node.kind() {
            "identifier" | "attribute" => {
                if let Some(known) = self.definition(at, node) {
                    if let Some(task) = by_function.get(&known) {
                        found.push(Started::Task(*task));
                        return true;
                    }
                    if let Some(gone) = self.gone(at, node, known) {
                        found.push(Started::Gone(gone));
                        return true;
                    }
                    // `job = pick(late)`
                    let value = self.files[known.0].scopes.value_in(None, known.1);
                    return value.is_some_and(|value| {
                        self.started_in((known.0, value), by_function, left, found)
                    });
                }
                if node.kind() == "attribute" {
                    return false;
                }
                let name = file.text(node);
                let scope = file.scopes.around(node, name).map(|s| s.start_byte());
                let value = file.scopes.value_in(scope, name);
                value.is_some_and(|value| self.started_in((at, value), by_function, left, found))
            }
            "parenthesized_expression" => {
                let inner = named_children(node);
                inner.len() == 1 && self.started_in((at, inner[0]), by_function, left, found)
            }
            // `(pay if now else tell).delay(1)`: each of them gets these values.
            "conditional_expression" => {
                let parts = named_children(node);
                parts.len() == 3
                    && self.started_in((at, parts[0]), by_function, left, found)
                    && self.started_in((at, parts[2]), by_function, left, found)
            }
            "subscript" => {
                let entry = field("value").zip(field("subscript"));
                let entry = entry.and_then(|(of, key)| self.entry(at, of, key));
                entry.is_some_and(|entry| self.started_in(entry, by_function, left, found))
            }
            "call" => {
                let Some(called) = field("function") else {
                    return false;
                };
                let given = Arguments::of(file, node);
                if file.text(called) == "getattr" {
                    let [of, key] = given.plain[..] else {
                        return false;
                    };
                    let target = self.module_behind(at, of).zip(file.plain_text(key));
                    let Some((target, key)) = target else {
                        return false;
                    };
                    let mut all = by_function.iter();
                    let task = all.find(|((file, name), _)| *file == target && **name == key);
                    found.extend(task.map(|(_, task)| Started::Task(*task)));
                    return task.is_some();
                }
                let mut each = Vec::new();
                let is_known = self.given_back(at, called).is_some_and(|all| {
                    let mut all = all.into_iter();
                    all.all(|one| self.started_in(one, by_function, left, &mut each))
                });
                // Which of two it gives back may hang on what it is given.
                let first = each.first().cloned();
                let is_one = each.iter().all(|one| Some(one) == first.as_ref());
                found.extend(first.filter(|_| is_known && is_one));
                is_known && is_one && !each.is_empty()
            }
            _ => false,
        }
    }

    /// What a function of the repository gives back.
    fn given_back(&self, at: usize, called: Node<'t>) -> Option<Vec<In<'t>>> {
        let (target, name) = self.definition(at, called)?;
        let file = &self.files[target];
        let mut all = file.functions_called(name);
        let function = all.next().filter(|_| all.next().is_none())?;
        let is_plain = file
            .up(function)
            .is_none_or(|up| up.kind() != "decorated_definition");
        is_plain.then_some(())?;
        let inside = descendants(function.child_by_field_name("body")?);
        let returns = inside.into_iter().filter(|node| {
            node.kind() == "return_statement" && file.scopes.upward.scope(*node) == Some(function)
        });
        returns
            .map(|node| Some((target, *named_children(node).first()?)))
            .collect()
    }

    /// `JOBS["pay"]`, where nothing changes the dictionary.
    fn entry(&self, at: usize, of: Node<'t>, key: Node<'t>) -> Option<In<'t>> {
        let key = self.files[at].plain_text(key)?;
        let (target, name) = self.definition(at, of)?;
        let file = &self.files[target];
        let made = file.scopes.value_in(None, name)?;
        (made.kind() == "dictionary").then_some(())?;
        let is_changed = self.files.iter().any(|file| {
            let mut all = file.names.get(name).into_iter().flatten();
            all.any(|node| changes(file, *node))
        });
        let pairs = named_children(made);
        let is_plain = pairs.iter().all(|pair| pair.kind() == "pair");
        (!is_changed && is_plain).then_some(())?;
        let mut same = pairs.into_iter().filter(|pair| {
            let of = pair.child_by_field_name("key");
            of.and_then(|of| file.plain_text(of)).as_ref() == Some(&key)
        });
        let pair = same.next().filter(|_| same.next().is_none())?;
        Some((target, pair.child_by_field_name("value")?))
    }

    /// The file of a module that a name stands for.
    fn module_behind(&self, at: usize, node: Node<'t>) -> Option<usize> {
        let ((module, name), is_sure) = self.files[at].import_of(node)?;
        is_sure.then_some(())?;
        match name {
            None => self.file_of(at, module),
            Some(name) => match self.imported(at, module, name)? {
                (target, true) => Some(target),
                _ => None,
            },
        }
    }

    /// The name of a task that isn't there: the module is ours, and it has nothing of this name, or
    /// a function without any decorator.
    fn gone(&self, at: usize, node: Node<'t>, (target, name): (usize, &'t str)) -> Option<String> {
        let file = &self.files[target];
        let is_shown = target != at && !file.is_broken() && !self.files[at].is_broken();
        // `try: from .tasks import pay` and `except ImportError: ...`
        let first = self.files[at].text(first_name(node));
        let all = self.files[at].names.get(first);
        let mut all = all.into_iter().flatten();
        let is_tried = all.any(|one| {
            let up = self.files[at].above(*one, &["try_statement", "if_statement"]);
            self.files[at].scopes.upward.is_in_import(*one) && up.is_some()
        });
        (is_shown && !is_tried).then_some(())?;
        let made = |sign: &str| file.source.contains(sign);
        let is_made = [
            "globals()",
            "setattr(",
            "__getattr__",
            "sys.modules",
            "locals()",
        ];
        (!is_made.iter().any(|sign| made(sign))).then_some(())?;
        let is_there = file.names.contains_key(name);
        let is_gone = match is_there {
            false => {
                let inner = format!("{}.{name}", self.module_of(file.path));
                file.stars.is_empty() && self.file_of_module(&inner).is_none()
            }
            true => {
                let mut all = file.functions_called(name);
                let only = all.next().filter(|_| all.next().is_none());
                let is_plain = only.is_some_and(|function| {
                    let up = file.up(function).map_or("", |up| up.kind());
                    up == "module"
                });
                // `pay = app.task(pay)`
                let is_own = file.names[name].iter().all(|one| {
                    let up = file.above(*one, &["assignment", "module"]);
                    up.is_none_or(|up| up.child_by_field_name("left") != Some(*one))
                });
                let sets = format!("{name}.delay =");
                let is_set = self.files.iter().any(|file| file.source.contains(&sets));
                is_plain && is_own && !is_set
            }
        };
        is_gone.then(|| format!("{}.{name}", self.module_of(file.path)))
    }
}

/// `JOBS["pay"] = ...`, `JOBS.update(...)`, `del JOBS["pay"]`, or it is handed to something.
fn changes<'t>(file: &File<'t>, node: Node<'t>) -> bool {
    let Some(up) = file.up(node) else {
        return false;
    };
    match up.kind() {
        "subscript" => file.up(up).is_some_and(|over| {
            over.kind() == "delete_statement" || over.child_by_field_name("left") == Some(up)
        }),
        "attribute" => {
            let key = up.child_by_field_name("attribute").map(|k| file.text(k));
            !matches!(key, Some("get" | "keys" | "values" | "items"))
        }
        "argument_list" => true,
        _ => false,
    }
}
