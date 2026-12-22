//! Which controllers the app registers: those of the modules that hang below the one given to
//! `NestFactory.create(...)` (read 2026-12-22 on https://docs.nestjs.com/modules and
//! https://docs.nestjs.com/fundamentals/dynamic-modules, and asked of Nest 12.7.4).

use std::collections::{HashMap, HashSet};

use super::controllers::{base_of, decorators_of};
use super::modules::{of_package, Adds};
use super::{arguments, callee_of, of_nest};
use crate::client_server::app::flow::Act;
use crate::client_server::app::kept::{only_reads, uses_of_made};
use crate::client_server::app::request::member_call;
use crate::client_server::app::slot::{setting, Slot};
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::module::{is_class, is_function};
use crate::client_server::syntax::{At, Program, Value};

/// The expressions looked at from the starts of one app.
const MAX_LOOKED_AT: usize = 100_000;

/// The modules each controller of the app is registered in.
pub(super) type Registered = HashMap<At, Vec<At>>;

/// What a list in a module holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Want {
    Modules,
    /// The controllers of this module.
    Controllers(At),
}

/// The controllers the starts of the app reach, or `None` when a module or a list on the way is
/// not shown. Then no controller is known to be left out.
pub(super) fn read(program: &Program<'_>, starts: &[At]) -> Option<Registered> {
    let mut walk = Walk {
        program,
        open: Vec::new(),
        seen: HashSet::new(),
        found: HashMap::new(),
        left: MAX_LOOKED_AT,
    };
    for start in starts {
        let root = arguments(program, *start).first().copied()?;
        walk.open.push((root, Want::Modules));
    }
    while let Some((at, want)) = walk.open.pop() {
        walk.look()?;
        if walk.seen.insert((at, want)) {
            walk.step(at, want)?;
        }
    }
    Some(walk.found)
}

/// Whether it is a package that is known. An import that is not found, `./app.module` and
/// `@app/shared`, may be code of the repository.
fn is_known(specifier: &str) -> bool {
    !matches!(of_package(specifier), Adds::NotShown)
}

/// Whether a list may hold more or less than its code shows by the time a module reads it. A module
/// that is given the list leaves it as it is, and so does a call that only reads it.
fn may_change(program: &Program<'_>, list: At) -> bool {
    uses_of_made(program, list).uses.iter().any(|one| {
        let last = one.path.last().copied().unwrap_or_default();
        match one.act {
            Act::Copied | Act::Replaced(_) => false,
            // `log(list.length)`: a number goes there.
            Act::Leaves(_) if one.path == ["length"] => false,
            Act::Called(_) => !only_reads(last) && !matches!(last, "map" | "filter" | "flat"),
            Act::Leaves(Some(call)) => !callee_of(program, call).is_some_and(
                |callee| matches!(program.value(callee), Value::Outside(o) if is_known(o.specifier)),
            ),
            Act::Leaves(None) | Act::Written(_) => true,
        }
    })
}

struct Walk<'p, 's> {
    program: &'p Program<'s>,
    open: Vec<(At, Want)>,
    seen: HashSet<(At, Want)>,
    found: Registered,
    /// The expressions that may still be looked at.
    left: usize,
}

impl Walk<'_, '_> {
    fn look(&mut self) -> Option<()> {
        self.left = self.left.checked_sub(1)?;
        Some(())
    }

    /// Look at one expression. `None` when it is not shown what it stands for.
    fn step(&mut self, at: At, want: Want) -> Option<()> {
        let program = self.program;
        let found = match program.value(at) {
            Value::Code(found) => found,
            // A module of a package holds no controller of the repository.
            Value::Outside(o) if want == Want::Modules && is_known(o.specifier) => return Some(()),
            Value::Absent => return Some(()),
            _ => return None,
        };
        let module = program.module(found.file)?;
        let tree = &module.tree;
        let here = |node| At {
            file: found.file,
            node,
        };
        match tree.kind(found.node) {
            kind if is_class(kind) => match want {
                Want::Modules => self.module(found)?,
                Want::Controllers(module) => {
                    let known = self.found.entry(found).or_default();
                    if !known.contains(&module) {
                        known.push(module);
                    }
                }
            },
            // `imports.push(OrdersModule)` after the list is made.
            "array" if at != found && may_change(program, found) => return None,
            "array" | "spread_element" => {
                self.open
                    .extend(tree.children(found.node).map(|n| (here(n), want)));
            }
            "ternary_expression" => {
                for part in ["consequence", "alternative"] {
                    self.open.push((here(tree.child(found.node, part)?), want));
                }
            }
            // `isDev && DevtoolsModule`.
            "binary_expression" => {
                let left = tree.child(found.node, "left")?;
                let right = tree.child(found.node, "right")?;
                let (_, start) = tree.span(left);
                let (end, _) = tree.span(right);
                if tree.between(start, end).trim() != "&&" {
                    return None;
                }
                self.open.push((here(right), want));
            }
            "object" if want == Want::Modules => self.dynamic(found)?,
            "false" | "null" | "undefined" => {}
            "call_expression" => self.called(found, want)?,
            _ => return None,
        }
        Some(())
    }

    /// The lists of a `@Module` class.
    fn module(&mut self, class: At) -> Option<()> {
        if let Some(imports) = self.list(class, "imports")? {
            self.open.push((imports, Want::Modules));
        }
        if let Some(controllers) = self.list(class, "controllers")? {
            self.open.push((controllers, Want::Controllers(class)));
        }
        Some(())
    }

    /// The list `name` of a module. A class without one has that of its base class.
    fn list(&self, class: At, name: &'static str) -> Option<Option<At>> {
        let program = self.program;
        let mut class = class;
        let mut is_module = false;
        for _ in 0..MAX_FOLLOW {
            for decorator in decorators_of(program, class) {
                let module = program.module(decorator.file)?;
                let written = At {
                    file: decorator.file,
                    node: module.tree.children(decorator.node).next()?,
                };
                let callee = callee_of(program, written).unwrap_or(written);
                match program.value(callee) {
                    Value::Outside(_) if of_nest(program, callee) == Some("Module") => {}
                    Value::Outside(o) if o.specifier == "@nestjs/common" => {
                        // It may hold `Module(...)`.
                        if o.path.last() == Some(&"applyDecorators") {
                            return None;
                        }
                        continue;
                    }
                    // A decorator that is not read may make it a module.
                    _ => return None,
                }
                is_module = true;
                let Some(options) = arguments(program, written).first().copied() else {
                    continue;
                };
                match setting(program, options, name) {
                    Slot::Absent => {}
                    Slot::Code(at) => return Some(Some(at)),
                    _ => return None,
                }
            }
            match base_of(program, class) {
                Ok(None) => return is_module.then_some(None),
                Ok(Some(base)) => class = base,
                Err(_) => return None,
            }
        }
        None
    }

    /// `{ module: Own, imports, controllers }`.
    fn dynamic(&mut self, object: At) -> Option<()> {
        let program = self.program;
        let Slot::Code(module) = setting(program, object, "module") else {
            return None;
        };
        let class = match program.value(module) {
            Value::Code(class) if is_class(program.kind(class)) => class,
            Value::Outside(o) if is_known(o.specifier) => object,
            _ => return None,
        };
        self.open.push((module, Want::Modules));
        for (name, want) in [
            ("imports", Want::Modules),
            ("controllers", Want::Controllers(class)),
        ] {
            match setting(program, object, name) {
                Slot::Absent => {}
                Slot::Code(at) => self.open.push((at, want)),
                _ => return None,
            }
        }
        Some(())
    }

    /// `ConfigModule.forRoot()`, `forwardRef(() => OrdersModule)` and `list.filter(Boolean)`.
    fn called(&mut self, call: At, want: Want) -> Option<()> {
        let program = self.program;
        let callee = callee_of(program, call)?;
        let given = arguments(program, call);
        match program.value(callee) {
            Value::Outside(o) if o.path.last() == Some(&"forwardRef") => {
                match program.value(*given.first()?) {
                    Value::Code(f) if is_function(program.kind(f)) => self.returned(f, want)?,
                    _ => return None,
                }
            }
            // It gives modules a path and imports none.
            Value::Outside(o) if o.path.contains(&"RouterModule") => {}
            Value::Outside(o) if want == Want::Modules && is_known(o.specifier) => {
                for one in given {
                    self.handed(one)?;
                }
            }
            Value::Code(f) if is_function(program.kind(f)) => self.returned(f, want)?,
            _ => match member_call(program, call) {
                Some((list, "filter")) => self.open.push((list, want)),
                _ => return None,
            },
        }
        Some(())
    }

    fn returned(&mut self, function: At, want: Want) -> Option<()> {
        let returns = self.program.returns(function);
        if returns.is_empty() {
            return None;
        }
        self.open.extend(returns.into_iter().map(|r| (r, want)));
        Some(())
    }

    /// The modules and controllers of the repository that a package is given: it may import them.
    fn handed(&mut self, given: At) -> Option<()> {
        let program = self.program;
        let mut open = vec![given];
        let mut seen = HashSet::new();
        while let Some(at) = open.pop() {
            let Some(module) = program.module(at.file).filter(|_| seen.len() < MAX_FOLLOW) else {
                continue;
            };
            if !seen.insert(at) {
                continue;
            }
            let tree = &module.tree;
            for node in tree.subtree(at.node) {
                self.look()?;
                if !matches!(
                    tree.kind(node),
                    "identifier" | "shorthand_property_identifier"
                ) {
                    continue;
                }
                let name = At {
                    file: at.file,
                    node,
                };
                match program.value(name) {
                    Value::Code(class) if is_class(program.kind(class)) => {
                        for decorator in decorators_of(program, class) {
                            let text = program.text(decorator);
                            if text.starts_with("@Module") {
                                self.open.push((name, Want::Modules));
                            } else if text.starts_with("@Controller") {
                                self.found.entry(class).or_default().push(class);
                            }
                        }
                    }
                    Value::Code(found) if matches!(program.kind(found), "object" | "array") => {
                        open.push(found);
                    }
                    _ => {}
                }
            }
        }
        Some(())
    }
}
