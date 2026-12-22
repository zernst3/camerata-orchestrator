//! The trace: where each value a call sends comes from, within the call's own function and
//! one level of direct helper calls in the same file (#461).
//!
//! The trace reads the [`super::form`] of one file. For an expression it returns every
//! [`Val`] that can reach it: fixed text, a request value, a database row, a file, fetched web
//! content, an uploaded file, the environment, an import, or a value from outside the function
//! (a parameter, a call it does not follow). It never guesses: what it cannot follow is a
//! [`Origin::Outside`] value, which the map reports as not traced.
//!
//! # Names
//!
//! Each value carries the name the code writes for it where it reaches the call (`question`,
//! `customer.email`, `req.body.title`): the outermost plain chain between the value's source
//! and the nearest place values are combined (a template, a `+`, a call's arguments). The fields
//! read off the source are kept apart (`path`), for the request-field and name-hint decisions.

use std::cell::Cell;
use std::collections::HashMap;

use super::form::{Binding, Expr, FileForm, Lines, Param};
use super::paths::{self, StaticPath};
use super::sources::{self, REQUEST_OBJECTS, REQUEST_TYPES, UPLOAD_FIELDS, UPLOAD_TYPES};

/// How many expressions one prompt position may visit. Past it, the rest reads as not followed.
const BUDGET: usize = 4_000;

/// Where a value comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Origin {
    /// Text written in the code. `constant` when a named module-level constant holds it.
    Fixed {
        chars: usize,
        constant: bool,
    },
    /// The request: the request object itself (`object`), or a value read off it.
    Request {
        object: bool,
    },
    Upload,
    Database,
    /// A file read, with the path as far as the code settles it.
    File {
        path: StaticPath,
    },
    Web,
    Environment,
    /// A name imported from another module.
    Imported,
    /// A value from outside the function, or from a call the trace does not follow.
    Outside(Outside),
}

/// Why a value is from outside what the trace follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outside {
    /// A parameter of the function the call is in.
    Parameter,
    /// A call the trace does not follow (an imported function, a second level of helper).
    Call,
    /// A name the file does not define.
    Unknown,
    /// Too deep or too large to follow.
    Deep,
}

/// One value that reaches a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Val {
    pub origin: Origin,
    /// The name the code writes for it where it reaches the call.
    pub written: Option<String>,
    /// The fields read off the source, outermost last.
    pub path: Vec<String>,
    /// Reached through a helper function of the same file.
    pub via_helper: bool,
    /// The written name is final: a combination (a template, `+`, call arguments) sits between
    /// it and the call.
    pub sealed: bool,
    /// Where it is written (for fixed text, the literal).
    pub at: Lines,
    /// For a call not followed: the callee as written.
    pub callee: Option<String>,
}

impl Val {
    fn new(origin: Origin, at: Lines) -> Self {
        Val {
            origin,
            written: None,
            path: Vec::new(),
            via_helper: false,
            sealed: false,
            at,
            callee: None,
        }
    }

    /// Whether this value is input in the sense of #459: a request value, a user message, an
    /// uploaded file or a database read.
    pub fn is_input(&self) -> bool {
        matches!(
            self.origin,
            Origin::Request { .. } | Origin::Upload | Origin::Database
        )
    }

    /// Whether the trace could not follow this value.
    pub fn is_outside(&self) -> bool {
        matches!(self.origin, Origin::Outside(_) | Origin::Imported)
    }
}

/// Which language's conventions apply (Flask's global `request`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lang {
    Ecma,
    Python,
}

/// Where an expression is read: the function it is in, and, inside a helper, what the helper's
/// parameters were given.
#[derive(Debug, Clone, Default)]
pub(crate) struct Scope {
    pub function: Option<usize>,
    pub helper_args: Option<HashMap<String, Vec<Val>>>,
    pub depth: u8,
}

impl Scope {
    pub fn at(function: Option<usize>) -> Self {
        Scope {
            function,
            ..Scope::default()
        }
    }
}

/// Names a Python web framework's request objects are imported by, and the modules that export
/// them (see [`Tracer::is_request_import`]).
const REQUEST_IMPORTS: &[&str] = &["request", "session"];
const REQUEST_IMPORT_MODULES: &[&str] = &["flask", "quart"];

/// The trace over one file.
pub(crate) struct Tracer<'a> {
    pub form: &'a FileForm,
    pub lang: Lang,
    budget: Cell<usize>,
}

impl<'a> Tracer<'a> {
    pub fn new(form: &'a FileForm, lang: Lang) -> Self {
        Tracer {
            form,
            lang,
            budget: Cell::new(BUDGET),
        }
    }

    /// Whether `name` is the request object a Python web framework imports (`from flask import
    /// request, session`): Flask's and Quart's `request` and the cookie `session`, which is read
    /// off the request and is not a database session.
    pub fn is_request_import(&self, name: &str) -> bool {
        self.lang == Lang::Python
            && REQUEST_IMPORTS.contains(&name)
            && self.form.imports.get(name).is_some_and(|module| {
                REQUEST_IMPORT_MODULES.contains(&module.as_str()) || module.ends_with(".request")
            })
    }

    /// Whether `name` is the request import at `scope`: no binding or parameter of the
    /// enclosing functions or the module hides it.
    pub fn names_request_import(&self, name: &str, scope: &Scope) -> bool {
        if !self.is_request_import(name) || self.form.module.contains_key(name) {
            return false;
        }
        let mut current = scope.function;
        while let Some(index) = current {
            let function = &self.form.functions[index];
            if function.bindings.contains_key(name)
                || function.params.iter().any(|p| p.name == name)
            {
                return false;
            }
            current = function.parent;
        }
        true
    }

    /// Start a fresh budget for one prompt position.
    pub fn reset_budget(&self) {
        self.budget.set(BUDGET);
    }

    /// Every value that can reach `expr`.
    pub fn values(&self, expr: &Expr, scope: &Scope) -> Vec<Val> {
        let mut visiting = Vec::new();
        self.eval(expr, scope, &mut visiting)
    }

    /// Take one step of the budget, or say that none is left.
    pub(super) fn spend(&self) -> bool {
        let left = self.budget.get();
        if left == 0 {
            return false;
        }
        self.budget.set(left - 1);
        true
    }

    fn eval(
        &self,
        expr: &Expr,
        scope: &Scope,
        visiting: &mut Vec<(Option<usize>, String)>,
    ) -> Vec<Val> {
        if !self.spend() {
            return vec![Val::new(Origin::Outside(Outside::Deep), expr.at())];
        }
        match expr {
            Expr::Text { value, at } => vec![Val::new(
                Origin::Fixed {
                    chars: value.chars().count(),
                    constant: false,
                },
                *at,
            )],
            Expr::Template { chars, parts, at } => {
                let mut out = vec![Val::new(
                    Origin::Fixed {
                        chars: *chars,
                        constant: false,
                    },
                    *at,
                )];
                out.extend(self.combined(parts.iter(), scope, visiting));
                out
            }
            Expr::Scalar { .. } => Vec::new(),
            // A function given as data (`docs.map(d => d.text + q)`): what it returns is not
            // traced, so it is never read as no data (#461 round 1).
            Expr::Lambda { at } => vec![Val::new(Origin::Outside(Outside::Call), *at)],
            Expr::Name { name, .. } => {
                let vals = self.name(name, expr.at(), scope, visiting);
                written(vals, name)
            }
            Expr::Member { base, field, at } => {
                let chain = expr.chain();
                if let Some(chain) = chain.as_ref().filter(|c| sources::is_env(c)) {
                    return vec![named(Val::new(Origin::Environment, *at), &chain.join("."))];
                }
                let vals = self
                    .eval(base, scope, visiting)
                    .into_iter()
                    .map(|v| field_of(v, field.as_deref()))
                    .collect();
                match chain {
                    Some(chain) => written(vals, &chain.join(".")),
                    None => vals,
                }
            }
            Expr::Call { callee, args, at } => self.call(callee, args, *at, scope, visiting),
            Expr::Binary { left, right, .. } => {
                self.combined([left.as_ref(), right.as_ref()].into_iter(), scope, visiting)
            }
            Expr::Array { items, .. } => self.combined(items.iter(), scope, visiting),
            Expr::Object { members, .. } => {
                self.combined(members.iter().map(|m| &m.value), scope, visiting)
            }
            Expr::Spread { value, .. } => self.eval(value, scope, visiting),
            Expr::Other { parts, .. } => self.combined(parts.iter(), scope, visiting),
            Expr::Deep { at } => vec![Val::new(Origin::Outside(Outside::Deep), *at)],
        }
    }

    /// The values of several expressions combined into one: their names are final.
    fn combined<'e>(
        &self,
        exprs: impl Iterator<Item = &'e Expr>,
        scope: &Scope,
        visiting: &mut Vec<(Option<usize>, String)>,
    ) -> Vec<Val> {
        let mut out = Vec::new();
        for e in exprs {
            out.extend(self.eval(e, scope, visiting).into_iter().map(|mut v| {
                v.sealed = true;
                v
            }));
        }
        out
    }

    /// The one expression `name` is given where `scope` reads it, when it is given exactly one
    /// with no destructuring and is not a parameter.
    pub fn single_binding(&self, name: &str, scope: &Scope) -> Option<&'a Expr> {
        self.local_bindings(name, scope).and_then(only)
    }

    /// Every value `name` is given in this file where `scope` reads it, or `None` when it is a
    /// parameter, an import or a name the file does not define.
    pub fn local_bindings(&self, name: &str, scope: &Scope) -> Option<&'a [Binding]> {
        let mut current = scope.function;
        while let Some(index) = current {
            let function = &self.form.functions[index];
            if function.params.iter().any(|p| p.name == name) {
                return None;
            }
            if let Some(bindings) = function.bindings.get(name) {
                return Some(bindings);
            }
            current = function.parent;
        }
        self.form.module.get(name).map(Vec::as_slice)
    }

    /// The values a name holds where `scope` reads it.
    fn name(
        &self,
        name: &str,
        at: Lines,
        scope: &Scope,
        visiting: &mut Vec<(Option<usize>, String)>,
    ) -> Vec<Val> {
        let mut current = scope.function;
        while let Some(index) = current {
            let function = &self.form.functions[index];
            let param = function.params.iter().find(|p| p.name == name);
            let bindings = function.bindings.get(name);
            if param.is_none() && bindings.is_none() {
                current = function.parent;
                continue;
            }
            let own = Some(index) == scope.function;
            // A parameter's value, then every change the function makes to it
            // (`messages.push(m)` on a parameter keeps both). A JavaScript declaration
            // (`var x = ...`) replaces the parameter; a Python assignment may be conditional, so
            // the parameter stays. Read inside its own binding (`q = q.strip()`), the name is
            // the parameter.
            let declared =
                self.lang == Lang::Ecma && bindings.is_some_and(|b| b.iter().any(|b| b.declares));
            let inside_own_binding = visiting.contains(&(Some(index), name.to_string()));
            let mut out = Vec::new();
            if let Some(param) = param.filter(|_| !declared || inside_own_binding) {
                let given = scope
                    .helper_args
                    .as_ref()
                    .filter(|_| own)
                    .and_then(|a| a.get(name));
                match given {
                    Some(given) => {
                        out.extend(given.iter().take_while(|_| self.spend()).cloned());
                        if self.budget.get() == 0 {
                            out.push(Val::new(Origin::Outside(Outside::Deep), at));
                        }
                    }
                    None => out.push(self.param(param, function.route, at)),
                }
            }
            if let Some(bindings) = bindings.filter(|_| !(param.is_some() && inside_own_binding)) {
                let owner = if own {
                    scope.clone()
                } else {
                    Scope::at(Some(index))
                };
                out.extend(self.bindings(name, bindings, &owner, visiting));
            }
            return out;
        }
        if let Some(bindings) = self.form.module.get(name) {
            let vals = self.bindings(name, bindings, &Scope::at(None), visiting);
            let all_fixed = !vals.is_empty()
                && vals
                    .iter()
                    .all(|v| matches!(v.origin, Origin::Fixed { .. }));
            return vals
                .into_iter()
                .map(|mut v| {
                    if all_fixed {
                        if let Origin::Fixed { chars, .. } = v.origin {
                            v.origin = Origin::Fixed {
                                chars,
                                constant: true,
                            };
                        }
                    }
                    v
                })
                .collect();
        }
        if self.form.imports.contains_key(name) {
            if self.is_request_import(name) {
                return vec![Val::new(Origin::Request { object: true }, at)];
            }
            return vec![Val::new(Origin::Imported, at)];
        }
        vec![Val::new(Origin::Outside(Outside::Unknown), at)]
    }

    /// The values of a name's bindings, each with its destructuring applied.
    fn bindings(
        &self,
        name: &str,
        bindings: &[Binding],
        owner: &Scope,
        visiting: &mut Vec<(Option<usize>, String)>,
    ) -> Vec<Val> {
        let key = (owner.function, name.to_string());
        if visiting.contains(&key) {
            return Vec::new();
        }
        visiting.push(key);
        let mut out = Vec::new();
        for binding in bindings {
            let mut vals = self.eval(&binding.value, owner, visiting);
            for field in &binding.path {
                vals = vals
                    .into_iter()
                    .map(|v| field_of(v, field.as_deref()))
                    .collect();
            }
            out.extend(vals);
        }
        visiting.pop();
        out
    }

    /// The value of a parameter.
    fn param(&self, param: &Param, route: bool, at: Lines) -> Val {
        let annotation = param.annotation.as_deref().unwrap_or_default();
        let typed = |names: &[&str]| {
            names
                .iter()
                .any(|n| annotation == *n || annotation.ends_with(&format!(".{n}")))
        };
        let origin = if !param.path.is_empty() {
            Origin::Outside(Outside::Parameter)
        } else if typed(UPLOAD_TYPES) {
            Origin::Upload
        } else if typed(REQUEST_TYPES) || REQUEST_OBJECTS.contains(&param.name.as_str()) {
            Origin::Request { object: true }
        } else if route && !param.injected {
            Origin::Request { object: false }
        } else {
            Origin::Outside(Outside::Parameter)
        };
        Val::new(origin, at)
    }

    /// The values a call returns.
    fn call(
        &self,
        callee: &Expr,
        args: &[super::form::Arg],
        at: Lines,
        scope: &Scope,
        visiting: &mut Vec<(Option<usize>, String)>,
    ) -> Vec<Val> {
        let chain = callee.call_chain();
        let plain = callee.chain();
        let first = args.iter().find(|a| a.key.is_none()).map(|a| &a.value);
        if plain.as_ref().is_some_and(|c| sources::is_env(c)) {
            return vec![Val::new(Origin::Environment, at)];
        }
        if plain.as_deref() == Some(&["require".to_string()][..]) {
            return vec![Val::new(Origin::Imported, at)];
        }
        if sources::is_file_read(&chain) || sources::is_template_load(&chain) {
            let from_receiver = matches!(
                chain.last().map(String::as_str),
                Some("read_text" | "read_bytes")
            );
            let path_expr = match (from_receiver, callee) {
                (true, Expr::Member { base, .. }) => Some(base.as_ref()),
                _ => first,
            };
            let path = path_expr
                .map(|e| paths::static_path(e, self, scope))
                .unwrap_or(StaticPath::Computed);
            return vec![Val::new(Origin::File { path }, at)];
        }
        if self.lang == Lang::Python && matches!(plain.as_deref(), Some([n]) if n == "open") {
            let path = first
                .map(|e| paths::static_path(e, self, scope))
                .unwrap_or(StaticPath::Computed);
            return vec![Val::new(Origin::File { path }, at)];
        }
        if sources::is_web_fetch(&chain) {
            return vec![Val::new(Origin::Web, at)];
        }
        let request_root = chain
            .first()
            .is_some_and(|root| self.names_request_import(root, scope));
        if sources::is_db_read(&chain) && !request_root {
            return vec![Val::new(Origin::Database, at)];
        }
        if plain
            .as_ref()
            .is_some_and(|c| sources::carries_arguments(c))
        {
            return self.combined(args.iter().map(|a| &a.value), scope, visiting);
        }
        match callee {
            Expr::Member {
                base,
                field: Some(method),
                ..
            } => self.method(base, method, args, at, scope, visiting),
            Expr::Name { name, .. } => self.function_call(name, args, at, scope, visiting),
            _ => vec![outside_call(at, &chain)],
        }
    }

    /// A method call: on a value the trace knows, the value carries through; on anything else,
    /// the call is not followed.
    fn method(
        &self,
        base: &Expr,
        method: &str,
        args: &[super::form::Arg],
        at: Lines,
        scope: &Scope,
        visiting: &mut Vec<(Option<usize>, String)>,
    ) -> Vec<Val> {
        let receiver = self.eval(base, scope, visiting);
        let key = args.iter().find_map(|a| match (&a.key, &a.value) {
            (None, Expr::Text { value, .. }) => Some(value.clone()),
            _ => None,
        });
        let mut out: Vec<Val> = Vec::new();
        for v in receiver {
            match v.origin {
                Origin::Outside(_) | Origin::Imported if sources::builds_text(method) => {
                    out.push(v)
                }
                Origin::Outside(_) | Origin::Imported => {
                    let mut chain = base.call_chain();
                    chain.push(method.to_string());
                    out.push(outside_call(at, &chain));
                }
                // A body read as JSON or text holds fields, never a file. A form
                // (`formData()`) stays the request object, so its `file` field is an upload.
                Origin::Request { object: true }
                    if matches!(method, "json" | "get_json" | "text" | "body" | "data") =>
                {
                    let mut body = v;
                    body.origin = Origin::Request { object: false };
                    body.path.clear();
                    out.push(body);
                }
                Origin::Request { .. } | Origin::Upload
                    if matches!(method, "get" | "getlist" | "getAll" | "get_list") =>
                {
                    out.push(field_of(v, key.as_deref()));
                }
                _ => out.push(v),
            }
        }
        if sources::builds_text(method) {
            out.extend(self.combined(args.iter().map(|a| &a.value), scope, visiting));
        } else if !matches!(method, "get" | "getlist" | "getAll" | "get_list") {
            // Any other method may put its arguments into what it returns (`docs.map(f)`,
            // `d.get("k", fallback)`): every value they hold is kept, except their fixed text
            // (a separator, a key), which is not prompt text (#461 round 1).
            out.extend(
                self.combined(args.iter().map(|a| &a.value), scope, visiting)
                    .into_iter()
                    .filter(|v| !matches!(v.origin, Origin::Fixed { .. })),
            );
        }
        out
    }

    /// A call of a plain name: a helper of the same file is followed one level.
    fn function_call(
        &self,
        name: &str,
        args: &[super::form::Arg],
        at: Lines,
        scope: &Scope,
        visiting: &mut Vec<(Option<usize>, String)>,
    ) -> Vec<Val> {
        let helper = self.form.function_named(name);
        let Some(index) = helper.filter(|i| scope.depth == 0 && Some(*i) != scope.function) else {
            return vec![outside_call(at, &[name.to_string()])];
        };
        let function = &self.form.functions[index];
        let mut given: HashMap<String, Vec<Val>> = HashMap::new();
        let mut positional = args.iter().filter(|a| a.key.is_none());
        for param in &function.params {
            let arg = args
                .iter()
                .find(|a| a.key.as_deref() == Some(param.name.as_str()))
                .or_else(|| positional.next());
            let vals = match arg {
                Some(arg) => self.eval(&arg.value, scope, visiting),
                None => vec![Val::new(Origin::Outside(Outside::Parameter), at)],
            };
            given.insert(param.name.clone(), vals);
        }
        let inner = Scope {
            function: Some(index),
            helper_args: Some(given),
            depth: scope.depth + 1,
        };
        let mut out = Vec::new();
        for returned in &function.returns {
            out.extend(
                self.eval(returned, &inner, visiting)
                    .into_iter()
                    .map(|mut v| {
                        v.via_helper = true;
                        v.sealed = true;
                        v
                    }),
            );
        }
        if out.is_empty() && function.returns.is_empty() {
            out.push(outside_call(at, &[name.to_string()]));
        }
        out
    }
}

fn only(bindings: &[Binding]) -> Option<&Expr> {
    match bindings {
        [one] if one.path.is_empty() => Some(&one.value),
        _ => None,
    }
}

/// A call the trace does not follow.
fn outside_call(at: Lines, chain: &[String]) -> Val {
    let mut v = Val::new(Origin::Outside(Outside::Call), at);
    v.callee = Some(chain.join("."));
    v
}

/// A field read off a value.
pub(crate) fn field_of(mut v: Val, field: Option<&str>) -> Val {
    if let Origin::Request { object: true } = v.origin {
        v.origin = if v.path.is_empty() && field.is_some_and(|f| UPLOAD_FIELDS.contains(&f)) {
            Origin::Upload
        } else {
            Origin::Request { object: false }
        };
    }
    v.path.push(field.unwrap_or("[?]").to_string());
    v
}

/// Name the values that are not sealed with `name`: the outer chain wins.
fn written(vals: Vec<Val>, name: &str) -> Vec<Val> {
    vals.into_iter()
        .map(|v| if v.sealed { v } else { named(v, name) })
        .collect()
}

fn named(mut v: Val, name: &str) -> Val {
    v.written = Some(name.to_string());
    v
}

pub(crate) use super::sources::{is_user_message, words};
