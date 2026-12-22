//! Which declaration a name refers to, for both languages: the tools extractor follows a tool
//! list held in a variable, the stores extractor follows a client or an index handle held in
//! one. The language files ([`super::ecma_names`], [`super::py_names`]) fill a [`Names`]; this
//! file resolves a name at a place and lists the uses of a declaration.
//!
//! A scope is a byte range: a function's, a class body's (Python) or the whole file's. A name
//! resolves to the declarations of the innermost scope around the place that declares it. More
//! than one declaration there (a name assigned twice, a list grown with `+=`) is
//! [`Resolved::Several`]: the code does not settle which value the name holds, and every caller
//! reads that as not determined.

use std::collections::HashMap;
use std::ops::Range;

use tree_sitter::Node;

/// What a declaration binds a name to.
#[derive(Debug, Clone)]
pub(crate) enum Bound<'t> {
    /// A value the code states: `const x = value`, `x = value`, `with value as x`.
    Value(Node<'t>),
    /// A parameter of a function: its value comes from the caller.
    Param,
    /// An import: the module, and (JavaScript) the export it names, `default` for a default
    /// import and `None` for a namespace import. A Python import's module is the whole dotted
    /// path (`from pinecone import Pinecone` binds `pinecone.Pinecone`).
    Import {
        module: String,
        export: Option<String>,
    },
    /// A function definition (the `def` or `function` node).
    Function(Node<'t>),
    /// A class definition.
    Class(Node<'t>),
    /// Anything the code does not settle: a destructuring pattern, a loop variable, a caught
    /// error, an augmented assignment.
    Other,
}

/// One declaration of a name.
#[derive(Debug, Clone)]
pub(crate) struct Decl<'t> {
    pub name: String,
    /// The byte range of the scope it belongs to.
    pub scope: Range<usize>,
    /// Python: the scope is a class body, which a nested function does not see.
    pub class_scope: bool,
    pub bound: Bound<'t>,
    /// The node that names it (the identifier being declared).
    pub at: Node<'t>,
    /// JavaScript: the declaration carries `export` (a Python module-level name is importable
    /// with no keyword, which [`super::elsewhere`] answers instead).
    pub exported: bool,
}

/// How a name resolves at a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resolved {
    /// One declaration, by index.
    One(usize),
    /// More than one declaration in the innermost scope that declares it.
    Several,
    /// No declaration in the file (a global, a builtin, a typo).
    Free,
}

/// The declarations of one file and the uses of each.
#[derive(Debug, Default)]
pub(crate) struct Names<'t> {
    decls: Vec<Decl<'t>>,
    by_name: HashMap<String, Vec<usize>>,
    /// The scopes, to know the innermost one around a place (Python class bodies).
    scopes: Vec<(Range<usize>, bool)>,
    uses: Vec<Vec<Node<'t>>>,
}

impl<'t> Names<'t> {
    /// Record a scope (a function or class body, or the file).
    pub(crate) fn scope(&mut self, range: Range<usize>, class_scope: bool) {
        self.scopes.push((range, class_scope));
    }

    /// Record a declaration.
    pub(crate) fn declare(&mut self, decl: Decl<'t>) {
        let index = self.decls.len();
        self.by_name
            .entry(decl.name.clone())
            .or_default()
            .push(index);
        self.decls.push(decl);
        self.uses.push(Vec::new());
    }

    /// The declaration at `index`.
    pub(crate) fn decl(&self, index: usize) -> &Decl<'t> {
        &self.decls[index]
    }

    /// The innermost scope around `at` that declares `name`, by its range, when one does.
    pub(crate) fn declaring_scope(&self, name: &str, at: usize) -> Option<Range<usize>> {
        let innermost = self.innermost_scope(at);
        self.by_name
            .get(name)?
            .iter()
            .map(|i| &self.decls[*i])
            .filter(|d| d.scope.contains(&at) || d.scope.end == at)
            .filter(|d| !d.class_scope || innermost.as_ref() == Some(&d.scope))
            .map(|d| d.scope.clone())
            .min_by_key(|r| r.len())
    }

    /// What `name` refers to at byte `at`.
    pub(crate) fn resolve(&self, name: &str, at: usize) -> Resolved {
        let Some(scope) = self.declaring_scope(name, at) else {
            return Resolved::Free;
        };
        let in_scope: Vec<usize> = self.by_name[name]
            .iter()
            .copied()
            .filter(|i| self.decls[*i].scope == scope)
            .collect();
        match in_scope.as_slice() {
            [one] => Resolved::One(*one),
            _ => Resolved::Several,
        }
    }

    /// The innermost recorded scope around `at`.
    fn innermost_scope(&self, at: usize) -> Option<Range<usize>> {
        self.scopes
            .iter()
            .filter(|(r, _)| r.contains(&at))
            .map(|(r, _)| r.clone())
            .min_by_key(|r| r.len())
    }

    /// Record `node` as a use of the name it spells, when that name resolves to one declaration.
    pub(crate) fn add_use(&mut self, name: &str, node: Node<'t>) {
        if let Resolved::One(index) = self.resolve(name, node.start_byte()) {
            if self.decls[index].at.id() != node.id() {
                self.uses[index].push(node);
            }
        }
    }

    /// Every use of the declaration at `index`, in document order.
    pub(crate) fn uses(&self, index: usize) -> &[Node<'t>] {
        &self.uses[index]
    }

    /// Every declaration, by index.
    pub(crate) fn all(&self) -> impl Iterator<Item = (usize, &Decl<'t>)> {
        self.decls.iter().enumerate()
    }
}

/// The longest store or tool name the map copies from the code.
pub const MAX_NAME_CHARS: usize = 128;

/// Why a literal name is not copied into the map, or `None` when it may be. `what` names the
/// position in the reason ("the index name", "the tool name").
pub(crate) fn refusal(value: &str, what: &str) -> Option<String> {
    if value.trim().is_empty() {
        return Some(format!("{what} in the code is an empty string"));
    }
    if value.chars().count() > MAX_NAME_CHARS {
        return Some(format!(
            "{what} in the code is longer than {MAX_NAME_CHARS} characters, so it is not copied"
        ));
    }
    if value.contains("://") || value.contains('\n') {
        return Some(format!(
            "{what} in the code looks like an address, so it is not copied"
        ));
    }
    if looks_like_secret(value) {
        return Some(format!(
            "{what} in the code looks like a key or token, so it is not copied"
        ));
    }
    None
}

/// A key or token shape: a known key prefix, or a long run of letters and digits with no
/// separator a name would carry. The same shapes the model id guard refuses (#458).
fn looks_like_secret(value: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "sk-",
        "sk_",
        "pk-",
        "pk_",
        "rk-",
        "pcsk_",
        "AIza",
        "xai-",
        "gsk_",
        "hf_",
        "ghp_",
        "gho_",
        "github_pat_",
        "xox",
        "eyJ",
        "Bearer ",
        "AKIA",
    ];
    if PREFIXES.iter().any(|p| value.starts_with(p)) {
        return true;
    }
    let long = value.len() >= 32;
    let no_separator = !value.contains(['-', '.', '/', ':', ' ', '@', '_']);
    let has_digit = value.chars().any(|c| c.is_ascii_digit());
    let has_letter = value.chars().any(|c| c.is_ascii_alphabetic());
    long && no_separator && has_digit && has_letter
}

/// A name from the code as a reason shows it: in backticks when it is a plain name (letters,
/// digits, `_`, `$` and dots) that [`refusal`] passes, otherwise "a name the inventory does not
/// copy". A reason names the place (file and line) and never quotes other code text, so a key or
/// an address written in a call can never reach the map through a reason (#460 review, round 1).
pub(crate) fn shown(name: &str) -> String {
    if plain_name(name) && refusal(name, "the name").is_none() {
        format!("`{name}`")
    } else {
        "a name the inventory does not copy".to_string()
    }
}

/// A module specifier as a reason shows it: the specifier when [`refusal`] passes it (a URL
/// import, as Deno and esm.sh use, is refused), otherwise "another module". A specifier that
/// starts with `/` is refused too: `//host/x.js` is a scheme-relative URL a browser resolves
/// against the page, and `/srv/x.js` is a path on a machine, so either would copy a host or a
/// machine path into the map (#460 review, round 4).
pub(crate) fn shown_module(module: &str) -> String {
    let ok = !module.is_empty()
        && !module.starts_with('/')
        && module
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_$.-/@".contains(c))
        && refusal(module, "the module").is_none();
    if ok {
        module.to_string()
    } else {
        "another module".to_string()
    }
}

/// The last segment of a callee's text, when that segment is a plain name a reason may show.
/// `None` for a callee such as `make("...")()` or `table["x"]`, whose text is not a name.
pub(crate) fn callee_name(callee: &str) -> Option<&str> {
    let trimmed = callee.trim();
    let last = trimmed.rsplit('.').next().unwrap_or(trimmed).trim();
    (plain_name(last) && !last.contains('.') && refusal(last, "the name").is_none()).then_some(last)
}

/// Letters, digits, `_`, `$` and dots only, not starting with a digit.
fn plain_name(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with(|c: char| c.is_ascii_digit())
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$' || c == '.')
}
