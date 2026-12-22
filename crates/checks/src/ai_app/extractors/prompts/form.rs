//! The language-neutral form the prompt and input readers work on.
//!
//! Each language's lowering ([`super::lower_ecma`], [`super::lower_python`]) turns a syntax tree
//! into this small form: the expressions a call passes, the functions of the file with their
//! parameters, what each name is assigned and what each function returns. The trace
//! ([`super::trace`]) and the kind reader ([`super::kind`]) then work the same way for every
//! language.
//!
//! The form holds string literals in full, because a template path and a field key are read
//! from them. Nothing here is written to the map: only [`super::paths`] (a template path) and
//! [`Field`] keys reach it, each bounded and refused when shaped like a key or token.

use std::collections::{BTreeMap, BTreeSet};

/// A line range, 1-based and inclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub(crate) struct Lines {
    pub start: u32,
    pub end: u32,
}

/// One expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Expr {
    /// A string with no substitution.
    Text { value: String, at: Lines },
    /// A string with substitutions (a template literal, an f-string): the number of characters
    /// written around them, and the substituted parts.
    Template {
        chars: usize,
        parts: Vec<Expr>,
        at: Lines,
    },
    /// A number, a boolean, `null` or `None`.
    Scalar { at: Lines },
    /// A name: a variable, a parameter, an import.
    Name { name: String, at: Lines },
    /// `base.field` or `base["field"]`. `field` is `None` when the code computes it.
    Member {
        base: Box<Expr>,
        field: Option<String>,
        at: Lines,
    },
    /// A call or a construction.
    Call {
        callee: Box<Expr>,
        args: Vec<Arg>,
        at: Lines,
    },
    /// An operator between two values (`+`, `/`, `??`, `%`).
    Binary {
        op: String,
        left: Box<Expr>,
        right: Box<Expr>,
        at: Lines,
    },
    /// An array, a list, a tuple or a set.
    Array { items: Vec<Expr>, at: Lines },
    /// An object literal or a dict.
    Object { members: Vec<Member>, at: Lines },
    /// `...value`, `*value` or `**value`.
    Spread { value: Box<Expr>, at: Lines },
    /// A function written inline: it is code, not data.
    Lambda { at: Lines },
    /// Anything else, by the parts that can carry a value.
    Other { parts: Vec<Expr>, at: Lines },
    /// Nested too deeply to lower: never read as anything.
    Deep { at: Lines },
}

impl Expr {
    /// Where the expression is written.
    pub fn at(&self) -> Lines {
        match self {
            Expr::Text { at, .. }
            | Expr::Template { at, .. }
            | Expr::Scalar { at }
            | Expr::Name { at, .. }
            | Expr::Member { at, .. }
            | Expr::Call { at, .. }
            | Expr::Binary { at, .. }
            | Expr::Array { at, .. }
            | Expr::Object { at, .. }
            | Expr::Spread { at, .. }
            | Expr::Lambda { at }
            | Expr::Other { at, .. }
            | Expr::Deep { at } => *at,
        }
    }

    /// The names and fields of a plain chain (`req.body.question`, `os.environ`), or `None`
    /// when the expression is not one. A computed field ends the chain.
    pub fn chain(&self) -> Option<Vec<String>> {
        match self {
            Expr::Name { name, .. } => Some(vec![name.clone()]),
            Expr::Member {
                base,
                field: Some(field),
                ..
            } => {
                let mut out = base.chain()?;
                out.push(field.clone());
                Some(out)
            }
            _ => None,
        }
    }

    /// Every name and method along a call chain (`session.query(A).filter(B).first()` gives
    /// `session`, `query`, `filter`, `first`), through calls and fields alike.
    pub fn call_chain(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut current = self;
        loop {
            match current {
                Expr::Name { name, .. } => {
                    out.push(name.clone());
                    break;
                }
                Expr::Member { base, field, .. } => {
                    if let Some(field) = field {
                        out.push(field.clone());
                    }
                    current = base;
                }
                Expr::Call { callee, .. } => current = callee,
                _ => break,
            }
        }
        out.reverse();
        out
    }
}

/// One argument of a call: positional (`key` is `None`) or a keyword argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Arg {
    pub key: Option<String>,
    pub value: Expr,
}

/// One member of an object literal or a dict. `key` is `None` for a spread or a computed key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Member {
    pub key: Option<String>,
    pub value: Expr,
}

/// One value a name is given: `name = value`, or one name of a destructuring
/// (`const { a } = value` gives `a` with `path` `["a"]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Binding {
    pub value: Expr,
    /// The fields taken out of `value`, outermost first; `None` for a position in a list.
    pub path: Vec<Option<String>>,
    /// The binding declares the name in its function (`const`, `let`, `var`, a loop variable, a
    /// Python assignment), rather than changing a name declared elsewhere (`x += y`,
    /// `list.push(y)`, `obj.field = y`). A change made inside a nested function belongs to the
    /// function that declares the name ([`super::lower::hoist_outer_writes`]).
    pub declares: bool,
}

/// A parameter of a function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Param {
    pub name: String,
    /// The type as written (`UploadFile`, `Request`), when the code gives one.
    pub annotation: Option<String>,
    /// The default is a framework injection (`Depends(...)`): not request data.
    pub injected: bool,
    /// The fields taken out of the argument when the parameter is a destructuring.
    pub path: Vec<Option<String>>,
}

/// One function of the file.
#[derive(Debug, Clone, Default)]
pub(crate) struct Function {
    /// The name it is declared with or assigned to.
    pub name: Option<String>,
    /// The enclosing function, for a nested one.
    pub parent: Option<usize>,
    pub params: Vec<Param>,
    pub bindings: BTreeMap<String, Vec<Binding>>,
    pub returns: Vec<Expr>,
    /// A Python function decorated as a web route (`@app.post(...)`): its parameters are request
    /// values.
    pub route: bool,
    /// Names a Python `global` or `nonlocal` statement says belong to an outer scope: an
    /// assignment to one changes that scope's name.
    pub outer_names: BTreeSet<String>,
}

/// A file in the form.
#[derive(Debug, Clone, Default)]
pub(crate) struct FileForm {
    /// What module-level code assigns.
    pub module: BTreeMap<String, Vec<Binding>>,
    /// The names imports bind, with the module each comes from.
    pub imports: BTreeMap<String, String>,
    pub functions: Vec<Function>,
    /// Names a function of the file is declared under more than once.
    pub ambiguous_functions: BTreeSet<String>,
}

impl FileForm {
    /// The one function of the file declared as `name`, if exactly one is.
    pub fn function_named(&self, name: &str) -> Option<usize> {
        if self.ambiguous_functions.contains(name) {
            return None;
        }
        self.functions
            .iter()
            .position(|f| f.name.as_deref() == Some(name))
    }
}
