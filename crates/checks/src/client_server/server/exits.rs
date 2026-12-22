//! The ways out of a handler: which requests it answers and which it refuses.
//!
//! The statements are read in the order they run, together with the methods that can still get
//! there. A way out refuses only when the code shows it. Anything else counts as an answer, so
//! a handler is never said to refuse more than it does.

use super::guard::{asked, is_method, method_name, Asked};
use super::reply::{made, on_response, Said, Status, Style};
use crate::client_server::limits::{MAX_FOLLOW, MAX_SCOPES, MAX_USES};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program, Value};

/// What counts as a refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// 405 and 501, and 404, 400 or an error where nothing else happens for these methods.
    OfMethod,
    /// Any error: the request holds something wrong.
    OfRequest,
}

/// What an expression does to the request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Nothing yet: a header, a log line, a value that is made.
    GoesOn,
    Refuses,
    Answers,
}

/// Where the statements read so far lead.
#[derive(Debug, Clone)]
pub(crate) struct Ways {
    /// The methods that get an answer that is no refusal.
    pub(crate) answered: Asked,
    /// The methods that get past the last statement.
    pub(crate) left: Asked,
}

impl Ways {
    /// Whether every way out refuses, and nothing gets past.
    pub(crate) fn only_refuse(&self) -> bool {
        self.answered.is_none() && self.left.is_none()
    }
}

pub(crate) struct Exits<'p, 's> {
    program: &'p Program<'s>,
    function: At,
    style: Style,
    /// The position the response comes in at.
    response: Option<usize>,
    refusal: Refusal,
    /// `throw` ends in an error: false inside a `try` that answers it another way.
    throws: bool,
    steps: usize,
    helpers: usize,
}

impl<'p, 's> Exits<'p, 's> {
    pub(crate) fn new(
        program: &'p Program<'s>,
        function: At,
        style: Style,
        refusal: Refusal,
    ) -> Self {
        Exits {
            program,
            function,
            style,
            response: style.response(),
            refusal,
            throws: true,
            steps: MAX_USES,
            helpers: MAX_FOLLOW,
        }
    }

    /// The methods the whole function answers.
    pub(crate) fn answered(&mut self) -> Asked {
        let ways = self.of_function();
        // Who falls off the end may have been answered in a way that is not read.
        ways.answered.or(&ways.left)
    }

    fn of_function(&mut self) -> Ways {
        let program = self.program;
        let body = program
            .module(self.function.file)
            .and_then(|m| Some((m, m.tree.child(self.function.node, "body")?)));
        let Some((module, body)) = body else {
            return all_answered();
        };
        if module.tree.is(body, "statement_block") {
            return self.of_statement(body, Asked::all(), true);
        }
        match self.of_expression(body, true, true) {
            Way::Refuses => Ways {
                answered: Asked::none(),
                left: Asked::none(),
            },
            _ => all_answered(),
        }
    }

    /// Read one statement that the methods in `reach` get to. `alone` says that nothing but
    /// questions about the method stands before it.
    pub(crate) fn of_statement(&mut self, node: NodeId, reach: Asked, alone: bool) -> Ways {
        let answered = |reach: &Asked| Ways {
            answered: reach.clone(),
            left: Asked::none(),
        };
        let Some(steps) = self.steps.checked_sub(1) else {
            return all_answered();
        };
        self.steps = steps;
        let program = self.program;
        let Some(module) = program.module(self.function.file) else {
            return all_answered();
        };
        let tree = &module.tree;
        let here = |node| At {
            file: self.function.file,
            node,
        };
        match tree.kind(node) {
            "statement_block" => {
                let mut all = Ways {
                    answered: Asked::none(),
                    left: reach,
                };
                let mut alone = alone;
                for one in tree.children(node) {
                    if all.left.is_none() {
                        break;
                    }
                    let ways = self.of_statement(one, all.left.clone(), alone);
                    all.answered = all.answered.or(&ways.answered);
                    all.left = ways.left;
                    alone &= self.asks_method_only(one);
                }
                all
            }
            "if_statement" => {
                let (yes, no) = match tree.child(node, "condition") {
                    Some(c) => asked(program, self.function, here(c), MAX_SCOPES),
                    None => (Asked::all(), Asked::all()),
                };
                let (yes, no) = (reach.and(&yes), reach.and(&no));
                let then = match tree.child(node, "consequence") {
                    Some(branch) => self.of_statement(branch, yes, true),
                    None => return answered(&reach),
                };
                let other = match tree.child(node, "alternative") {
                    Some(branch) => self.of_statement(branch, no, true),
                    None => Ways {
                        answered: Asked::none(),
                        left: no,
                    },
                };
                Ways {
                    answered: then.answered.or(&other.answered),
                    left: then.left.or(&other.left),
                }
            }
            "else_clause" => match tree.children(node).next() {
                Some(inner) => self.of_statement(inner, reach, alone),
                None => answered(&reach),
            },
            "switch_statement" => self.of_switch(node, reach),
            "try_statement" => {
                let handler = tree
                    .child(node, "handler")
                    .and_then(|h| tree.child(h, "body"));
                let throws = match handler {
                    // What it catches comes back as an error, or not.
                    Some(handler) => {
                        let mut inner =
                            Exits::new(program, self.function, self.style, Refusal::OfRequest);
                        inner.throws = self.throws;
                        inner.response = self.response;
                        inner.steps = self.steps;
                        let ways = inner.of_statement(handler, Asked::all(), true);
                        self.steps = inner.steps;
                        ways.only_refuse()
                    }
                    None => self.throws,
                };
                let outer = std::mem::replace(&mut self.throws, throws);
                let mut ways = match tree.child(node, "body") {
                    Some(body) => self.of_statement(body, reach.clone(), alone),
                    None => answered(&reach),
                };
                self.throws = outer;
                if !throws && handler.is_some() {
                    // The handler may go on or answer.
                    ways.answered = ways.answered.or(&reach);
                }
                if let Some(last) = tree
                    .child(node, "finalizer")
                    .and_then(|f| tree.child(f, "body"))
                {
                    let after = self.of_statement(last, reach, false);
                    ways.answered = ways.answered.or(&after.answered);
                }
                ways
            }
            "throw_statement" => {
                let refuses = self.throws && (self.refusal == Refusal::OfRequest || alone);
                if refuses {
                    Ways {
                        answered: Asked::none(),
                        left: Asked::none(),
                    }
                } else {
                    answered(&reach)
                }
            }
            "return_statement" => match tree.children(node).next() {
                None => answered(&reach),
                Some(value) => match self.of_expression(value, alone, true) {
                    Way::Refuses => Ways {
                        answered: Asked::none(),
                        left: Asked::none(),
                    },
                    _ => answered(&reach),
                },
            },
            "expression_statement" => {
                let way = tree
                    .children(node)
                    .next()
                    .map_or(Way::GoesOn, |e| self.of_expression(e, alone, false));
                match way {
                    Way::GoesOn => Ways {
                        answered: Asked::none(),
                        left: reach,
                    },
                    Way::Refuses => Ways {
                        answered: Asked::none(),
                        left: Asked::none(),
                    },
                    Way::Answers => Ways {
                        answered: reach.clone(),
                        left: reach,
                    },
                }
            }
            "break_statement" => Ways {
                answered: Asked::none(),
                left: reach,
            },
            kind if is_function(kind) => Ways {
                answered: Asked::none(),
                left: reach,
            },
            // A declaration, a loop: it goes on, and answers when it uses the response or leaves.
            _ => {
                let leaves = tree
                    .subtree_without(node, is_function)
                    .any(|n| tree.is(n, "return_statement"));
                let uses = leaves || self.uses_response(node);
                Ways {
                    answered: if uses { reach.clone() } else { Asked::none() },
                    left: reach,
                }
            }
        }
    }

    fn of_switch(&mut self, node: NodeId, reach: Asked) -> Ways {
        let program = self.program;
        let Some(module) = program.module(self.function.file) else {
            return all_answered();
        };
        let tree = &module.tree;
        let here = |node| At {
            file: self.function.file,
            node,
        };
        let is_of_method = tree
            .child(node, "value")
            .is_some_and(|v| is_method(program, self.function, here(v)));
        let cases: Vec<NodeId> = tree
            .child(node, "body")
            .map(|b| tree.children(b).collect())
            .unwrap_or_default();
        let named: Option<Vec<Option<String>>> = cases
            .iter()
            .map(|case| match tree.child(*case, "value") {
                Some(value) => method_name(module, value).map(Some),
                None => Some(None),
            })
            .collect();
        let Some(named) = named.filter(|_| is_of_method) else {
            return Ways {
                answered: reach.clone(),
                left: reach,
            };
        };
        let known = Asked::Only(named.iter().flatten().cloned().collect());
        let mut answered = Asked::none();
        let mut after = Asked::none();
        let mut fallen = Asked::none();
        for (case, name) in cases.iter().zip(&named) {
            let own = match name {
                Some(name) => Asked::Only([name.clone()].into()),
                None => known.others(),
            };
            let mut left = reach.and(&own).or(&fallen);
            let mut alone = true;
            let value = tree.child(*case, "value");
            for one in tree.children(*case).filter(|c| Some(*c) != value) {
                if left.is_none() {
                    break;
                }
                let ways = self.of_statement(one, left, alone);
                answered = answered.or(&ways.answered);
                left = ways.left;
                alone &= self.asks_method_only(one);
                if tree.is(one, "break_statement") || ends_with_break(module, one) {
                    after = after.or(&left);
                    left = Asked::none();
                }
            }
            fallen = left;
        }
        if !named.contains(&None) {
            after = after.or(&reach.and(&known.others()));
        }
        Ways {
            answered,
            left: after.or(&fallen),
        }
    }

    /// Whether a statement only asks for the method or sets a header.
    fn asks_method_only(&mut self, node: NodeId) -> bool {
        let Some(module) = self.program.module(self.function.file) else {
            return false;
        };
        let tree = &module.tree;
        match tree.kind(node) {
            "if_statement" => tree.child(node, "condition").is_some_and(|c| {
                let at = At {
                    file: self.function.file,
                    node: c,
                };
                let (yes, no) = asked(self.program, self.function, at, MAX_SCOPES);
                yes != Asked::all() || no != Asked::all()
            }),
            "expression_statement" => tree
                .children(node)
                .next()
                .is_some_and(|e| self.of_expression(e, false, false) == Way::GoesOn),
            // `const { method } = req`.
            "lexical_declaration" | "variable_declaration" => {
                !tree.subtree(node).any(|n| tree.is(n, "call_expression"))
            }
            "comment" | "empty_statement" => true,
            _ => false,
        }
    }

    fn is_refusal(&self, status: Status, alone: bool) -> bool {
        match self.refusal {
            Refusal::OfRequest => status.is_error(),
            Refusal::OfMethod => match status {
                Status::Plain(405 | 501) => true,
                Status::Plain(400 | 404) => alone,
                _ => false,
            },
        }
    }

    fn of_said(&self, said: Said, alone: bool) -> Way {
        match said {
            Said::Nothing => Way::GoesOn,
            Said::Status(status) | Said::Answer(status, _) if self.is_refusal(status, alone) => {
                Way::Refuses
            }
            Said::Status(status) if status == Status::Plain(200) => Way::GoesOn,
            _ => Way::Answers,
        }
    }

    /// What an expression does. `given` says that the function gives it back.
    fn of_expression(&mut self, node: NodeId, alone: bool, given: bool) -> Way {
        let program = self.program;
        let Some(module) = program.module(self.function.file) else {
            return Way::Answers;
        };
        let tree = &module.tree;
        let node = module.bare(node);
        let at = At {
            file: self.function.file,
            node,
        };
        let is_answer = matches!(self.style, Style::Web | Style::Hono | Style::Fastify);
        match tree.kind(node) {
            "ternary_expression" => {
                let sides = ["consequence", "alternative"].map(|side| {
                    tree.child(node, side)
                        .map_or(Way::Answers, |s| self.of_expression(s, alone, given))
                });
                if sides[0] == sides[1] {
                    sides[0]
                } else {
                    Way::Answers
                }
            }
            "call_expression" | "new_expression" => {
                if let Some(first) = self.first_on_response(node) {
                    let first = At { node: first, ..at };
                    return self.of_said(on_response(program, first, self.style), alone);
                }
                if is_answer {
                    if let Some(said) = made(program, at) {
                        return if given {
                            self.of_said(said, alone)
                        } else {
                            Way::GoesOn
                        };
                    }
                }
                if let Some(way) = self.of_next(node) {
                    return way;
                }
                let handed = module
                    .arguments(node)
                    .iter()
                    .position(|a| self.is_response(*a));
                match program.callee(at) {
                    Some(helper) if handed.is_some() || (given && is_answer) => {
                        self.of_helper(helper, handed)
                    }
                    _ if given || handed.is_some() || self.uses_response(node) => Way::Answers,
                    _ => Way::GoesOn,
                }
            }
            _ if given || self.uses_response(node) => Way::Answers,
            _ => Way::GoesOn,
        }
    }

    /// `next(new Error("..."))` ends in an error.
    fn of_next(&self, node: NodeId) -> Option<Way> {
        let module = self.program.module(self.function.file)?;
        let called = module.tree.child(node, "function")?;
        let is_next = self.style == Style::Express && self.is_parameter(called, 2);
        let arguments = module.arguments(node);
        let has_error = arguments
            .first()
            .is_some_and(|a| !module.tree.is(*a, "string"));
        is_next.then_some(if has_error && self.refusal == Refusal::OfRequest {
            Way::Refuses
        } else {
            Way::Answers
        })
    }

    /// `return methodNotAllowed(res)`.
    fn of_helper(&mut self, helper: At, response: Option<usize>) -> Way {
        let Some(helpers) = self.helpers.checked_sub(1) else {
            return Way::Answers;
        };
        self.helpers = helpers;
        let mut inner = Exits::new(self.program, helper, self.style, self.refusal);
        inner.response = response;
        inner.helpers = helpers;
        inner.steps = self.steps;
        let ways = inner.of_function();
        self.steps = inner.steps;
        // A helper that ends without a word gave its answer before.
        if ways.answered.is_none() {
            Way::Refuses
        } else {
            Way::Answers
        }
    }

    /// The first call of a chain on the response: `res.status(400)` in
    /// `res.status(400).json(body)`.
    fn first_on_response(&self, node: NodeId) -> Option<NodeId> {
        let module = self.program.module(self.function.file)?;
        let mut call = node;
        for _ in 0..MAX_SCOPES {
            let function = module.bare(module.tree.child(call, "function")?);
            let object = module.bare(module.tree.child(function, "object")?);
            if self.is_response(object) {
                return Some(call);
            }
            call = object;
        }
        None
    }

    fn is_response(&self, node: NodeId) -> bool {
        self.response
            .is_some_and(|index| self.is_parameter(node, index))
    }

    fn is_parameter(&self, node: NodeId, index: usize) -> bool {
        let at = At {
            file: self.function.file,
            node,
        };
        matches!(self.program.value(at), Value::Param(file, p)
            if file == self.function.file && p.function == self.function.node
                && p.index == index && p.path.is_empty())
    }

    fn uses_response(&self, node: NodeId) -> bool {
        let Some(module) = self.program.module(self.function.file) else {
            return true;
        };
        self.response.is_some()
            && module
                .tree
                .subtree(node)
                .any(|n| module.tree.is(n, "identifier") && self.is_response(n))
    }
}

fn ends_with_break(
    module: &crate::client_server::syntax::module::Module<'_>,
    node: NodeId,
) -> bool {
    let tree = &module.tree;
    tree.is(node, "statement_block")
        && tree
            .children(node)
            .last()
            .is_some_and(|l| tree.is(l, "break_statement"))
}

fn all_answered() -> Ways {
    Ways {
        answered: Asked::all(),
        left: Asked::all(),
    }
}
