//! How a prompt is made: its kind, its size class, whether input reaches it, and its note.
//!
//! The kind is read from the shape of the code (a literal, a file read, an import, a value read
//! at runtime), following local names in the call's own function, never across functions
//! (#459 scope). Whether input reaches the text, and whether part of it was not followed, comes
//! from the trace ([`super::trace`]).

use super::form::{Expr, Lines};
use super::keys::{is_template_path, size_class, NON_TEXT_MESSAGE_KEYS, TEMPLATE_EXTENSIONS};
use super::paths::{place, Placed, StaticPath};
use super::sources;
use super::trace::{Lang, Origin, Scope, Tracer, Val};
use crate::ai_app::inventory::{Fact, PromptKind, PromptNote, PromptSize, Reason};
use crate::model_calls::looks_like_secret;

/// How many names deep the kind follows local bindings.
const MAX_HOPS: usize = 16;

/// The longest template path copied into the map.
const MAX_PATH_CHARS: usize = 200;

/// What one prompt position is, once read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PieceKind {
    pub kind: Fact<PromptKind>,
    /// Where the prompt is written: the literal for fixed text, else where it joins the call.
    pub at: Lines,
    pub size: Fact<PromptSize>,
    pub includes_input: Fact<bool>,
    pub note: Option<PromptNote>,
}

/// What the shape of the code shows, gathered over an expression.
#[derive(Debug, Clone, Default)]
struct Shape {
    fixed: Vec<(usize, Lines)>,
    files: Vec<StaticPath>,
    imported: bool,
    runtime: bool,
    built: bool,
    conflict: bool,
}

impl Shape {
    /// Nothing seen: an empty literal (`""`), a value-free expression. A binding that shows
    /// nothing does not make a name's other bindings a conflict (`let p = ""; p += line`).
    fn is_empty(&self) -> bool {
        self.fixed.is_empty()
            && self.files.is_empty()
            && !self.imported
            && !self.runtime
            && !self.built
            && !self.conflict
    }

    fn merge(&mut self, other: Shape) {
        self.fixed.extend(other.fixed);
        self.files.extend(other.files);
        self.imported |= other.imported;
        self.runtime |= other.runtime;
        self.built |= other.built;
        self.conflict |= other.conflict;
    }

    /// The kind this shape settles on, by precedence: a file the text is read from, text written
    /// in the code, values assembled at runtime, a value loaded at runtime, an import.
    fn class(&self) -> Class {
        if self.conflict {
            Class::Conflict
        } else if !self.files.is_empty() {
            Class::File
        } else if !self.fixed.is_empty() {
            Class::Inline
        } else if self.built {
            Class::Built
        } else if self.runtime {
            Class::Runtime
        } else if self.imported {
            Class::Imported
        } else {
            Class::Inline
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Conflict,
    File,
    Inline,
    Built,
    Runtime,
    Imported,
}

/// Read one prompt position.
pub(crate) fn classify(
    expr: &Expr,
    vals: &[Val],
    tracer: &Tracer<'_>,
    scope: &Scope,
    file: &str,
    files: &[(String, String)],
) -> PieceKind {
    let mut visiting = Vec::new();
    let shape = gather(expr, tracer, scope, 0, &mut visiting);
    let note = vals
        .iter()
        .any(|v| v.via_helper || matches!(v.origin, Origin::Outside(_)))
        .then_some(PromptNote::NotTraced);
    let includes_input = includes_input(vals);
    let joins = expr.at();
    let (kind, at, size) = match shape.class() {
        Class::Conflict => (
            Fact::not_determined(because(
                "the prompt is given text of more than one kind in this function, so which kind \
                 it is depends on the run",
            )),
            joins,
            not_sized("its kind is not determined"),
        ),
        Class::File => file_kind(&shape.files, file, files, joins),
        Class::Inline => {
            let chars: usize = shape.fixed.iter().map(|(c, _)| c).sum();
            let at = shape.fixed.first().map(|(_, at)| *at).unwrap_or(joins);
            (
                Fact::determined(PromptKind::InlineLiteral),
                at,
                Fact::determined(size_class(chars)),
            )
        }
        Class::Built => (
            Fact::determined(PromptKind::BuiltFromVariables),
            joins,
            not_sized("it is assembled from values known only at runtime"),
        ),
        Class::Runtime => (
            Fact::determined(PromptKind::LoadedAtRuntime),
            joins,
            not_sized("it is loaded at runtime from outside the repo"),
        ),
        Class::Imported => (
            Fact::determined(PromptKind::ConstantInOtherFile),
            joins,
            not_sized("it is a constant in another file, which the prompt extractor does not open"),
        ),
    };
    PieceKind {
        kind,
        at,
        size,
        includes_input,
        note,
    }
}

/// Whether input reaches the text (#459: a request field, a user message or a database read;
/// an uploaded file is request input too).
fn includes_input(vals: &[Val]) -> Fact<bool> {
    if vals.iter().any(Val::is_input) {
        return Fact::determined(true);
    }
    if vals.iter().any(Val::is_outside) {
        return Fact::not_determined(because(
            "a part of the text comes from outside this function (a parameter, an import or a \
             call that is not followed), which is not traced",
        ));
    }
    Fact::determined(false)
}

/// The kind of a prompt read from a file.
fn file_kind(
    paths: &[StaticPath],
    file: &str,
    files: &[(String, String)],
    joins: Lines,
) -> (Fact<PromptKind>, Lines, Fact<PromptSize>) {
    let undetermined = |text: String| {
        (
            Fact::not_determined(because(text)),
            joins,
            not_sized("its kind is not determined"),
        )
    };
    let mut written: Vec<&str> = Vec::new();
    for path in paths {
        match path {
            StaticPath::Computed => {
                return undetermined(
                    "the prompt is read from a file whose path the code builds at runtime".into(),
                )
            }
            StaticPath::Written(p) => {
                if !written.contains(&p.as_str()) {
                    written.push(p);
                }
            }
        }
    }
    let [one] = written.as_slice() else {
        return undetermined("the prompt is read from more than one file".into());
    };
    let (path, read) = match place(one, file, files) {
        Placed::Found { path, read } => (path, read),
        Placed::Outside => {
            return undetermined(
                "the prompt is read from a file outside the repo, which is not opened".into(),
            )
        }
    };
    let shown = path.as_str();
    if shown.chars().count() > MAX_PATH_CHARS || shown.split('/').any(looks_like_secret) {
        return undetermined(
            "the prompt is read from a file whose path looks like a key or token, so the path is \
             not copied"
                .into(),
        );
    }
    if !is_template_path(shown) {
        return undetermined(format!(
            "the prompt is read from `{shown}`, which is not a template file type this extractor \
             recognizes ({})",
            TEMPLATE_EXTENSIONS.join(", ")
        ));
    }
    let size = if read {
        let chars = files
            .iter()
            .find(|(f, _)| f == shown)
            .map(|(_, content)| content.chars().count())
            .unwrap_or_default();
        Fact::determined(size_class(chars))
    } else {
        not_sized("the template file is not among the files the inspection read")
    };
    (
        Fact::determined(PromptKind::TemplateFile { path }),
        joins,
        size,
    )
}

/// What the shape of `expr` shows, following local names.
fn gather(
    expr: &Expr,
    tracer: &Tracer<'_>,
    scope: &Scope,
    hops: usize,
    visiting: &mut Vec<String>,
) -> Shape {
    let mut shape = Shape::default();
    if hops > MAX_HOPS {
        shape.built = true;
        return shape;
    }
    let next = |e: &Expr, visiting: &mut Vec<String>| gather(e, tracer, scope, hops + 1, visiting);
    match expr {
        // Empty text is no text: `""` and `f"{question}"` write nothing of the prompt.
        Expr::Text { value, at } if !value.is_empty() => {
            shape.fixed.push((value.chars().count(), *at))
        }
        Expr::Text { .. } => {}
        Expr::Template { chars, parts, at } => {
            if *chars > 0 {
                shape.fixed.push((*chars, *at));
            }
            for part in parts {
                shape.merge(next(part, visiting));
            }
        }
        Expr::Scalar { .. } | Expr::Lambda { .. } => {}
        Expr::Name { name, .. } => shape = name_shape(name, tracer, scope, hops, visiting),
        Expr::Member { base, .. } => {
            if expr.chain().is_some_and(|c| sources::is_env(&c)) {
                shape.runtime = true;
            } else {
                shape = next(base, visiting);
            }
        }
        Expr::Call { callee, args, .. } => {
            let chain = callee.call_chain();
            let plain = callee.chain();
            let first = args.iter().find(|a| a.key.is_none()).map(|a| &a.value);
            let open =
                tracer.lang == Lang::Python && matches!(plain.as_deref(), Some([n]) if n == "open");
            let request_root = chain
                .first()
                .is_some_and(|root| tracer.names_request_import(root, scope));
            if plain.as_ref().is_some_and(|c| sources::is_env(c))
                || sources::is_web_fetch(&chain)
                || (sources::is_db_read(&chain) && !request_root)
            {
                shape.runtime = true;
            } else if plain.as_deref() == Some(&["require".to_string()][..]) {
                shape.imported = true;
            } else if sources::is_file_read(&chain) || sources::is_template_load(&chain) || open {
                let from_receiver = matches!(
                    chain.last().map(String::as_str),
                    Some("read_text" | "read_bytes")
                );
                let path_expr = match (from_receiver, callee.as_ref()) {
                    (true, Expr::Member { base, .. }) => Some(base.as_ref()),
                    _ => first,
                };
                shape.files.push(
                    path_expr
                        .map(|e| super::paths::static_path(e, tracer, scope))
                        .unwrap_or(StaticPath::Computed),
                );
            } else if plain
                .as_ref()
                .is_some_and(|c| sources::carries_arguments(c))
            {
                for arg in args {
                    shape.merge(next(&arg.value, visiting));
                }
            } else if let Expr::Member {
                base,
                field: Some(method),
                ..
            } = callee.as_ref()
            {
                let receiver = next(base, visiting);
                if method == "join" {
                    // The separator is not the prompt: Python's is the receiver
                    // (`"\n".join(lines)`), JavaScript's the argument (`lines.join("\n")`).
                    let joined = match tracer.lang {
                        Lang::Python => first.map(|e| next(e, visiting)).unwrap_or_default(),
                        Lang::Ecma => receiver,
                    };
                    shape.merge(joined);
                    shape.built = true;
                } else if sources::builds_text(method) {
                    // A template filled in (`TEMPLATE.format(name=...)`, `text.replace("{q}", q)`)
                    // is the kind of its template; the values put in only make it built when the
                    // template itself shows nothing.
                    shape.built |= receiver.is_empty();
                    shape.merge(receiver);
                } else if receiver.imported
                    && receiver.fixed.is_empty()
                    && receiver.files.is_empty()
                {
                    shape.built = true;
                } else {
                    shape.merge(receiver);
                }
            } else {
                shape.built = true;
            }
        }
        Expr::Binary { left, right, .. } => {
            shape.merge(next(left, visiting));
            shape.merge(next(right, visiting));
        }
        Expr::Array { items, .. } => {
            for item in items {
                shape.merge(next(item, visiting));
            }
        }
        // A message object's role, type or id is not prompt text.
        Expr::Object { members, .. } => {
            for member in members {
                if member
                    .key
                    .as_deref()
                    .is_some_and(|k| NON_TEXT_MESSAGE_KEYS.contains(&k))
                {
                    continue;
                }
                shape.merge(next(&member.value, visiting));
            }
        }
        Expr::Spread { value, .. } => shape = next(value, visiting),
        Expr::Other { parts, .. } => {
            for part in parts {
                shape.merge(next(part, visiting));
            }
        }
        Expr::Deep { .. } => shape.built = true,
    }
    shape
}

/// The shape of a name: its bindings in this function (each read alone, so two of different
/// kinds are a conflict), a parameter, a module constant or an import. A parameter the function
/// also changes (`messages.push(m)`) is one more value, read like the trace reads it
/// ([`Tracer::name`](super::trace)).
fn name_shape(
    name: &str,
    tracer: &Tracer<'_>,
    scope: &Scope,
    hops: usize,
    visiting: &mut Vec<String>,
) -> Shape {
    let mut shape = Shape::default();
    if visiting.iter().any(|v| v == name) {
        return shape;
    }
    let form = tracer.form;
    let mut current = scope.function;
    while let Some(index) = current {
        let function = &form.functions[index];
        let param = function.params.iter().any(|p| p.name == name);
        if let Some(bindings) = function.bindings.get(name) {
            let owner = Scope::at(Some(index));
            visiting.push(name.to_string());
            let mut shapes: Vec<Shape> = bindings
                .iter()
                .map(|b| gather(&b.value, tracer, &owner, hops + 1, visiting))
                .collect();
            visiting.pop();
            let declared = tracer.lang == Lang::Ecma && bindings.iter().any(|b| b.declares);
            if param && !declared {
                shapes.push(Shape {
                    built: true,
                    ..Shape::default()
                });
            }
            let mut seen = shapes.iter().filter(|s| !s.is_empty()).map(Shape::class);
            let first = seen.next();
            let conflict = seen.any(|class| Some(class) != first);
            for s in shapes {
                shape.merge(s);
            }
            shape.conflict |= conflict;
            return shape;
        }
        if param {
            shape.built = true;
            return shape;
        }
        current = function.parent;
    }
    if let Some(bindings) = form.module.get(name) {
        visiting.push(name.to_string());
        for b in bindings {
            shape.merge(gather(
                &b.value,
                tracer,
                &Scope::at(None),
                hops + 1,
                visiting,
            ));
        }
        visiting.pop();
        return shape;
    }
    match form.imports.get(name) {
        Some(_) if tracer.is_request_import(name) => shape.built = true,
        Some(_) => shape.imported = true,
        None => shape.built = true,
    }
    shape
}

fn not_sized(why: &str) -> Fact<PromptSize> {
    Fact::not_determined(because(format!("the size is not determined: {why}")))
}

fn because(text: impl Into<String>) -> Reason {
    Reason::new(text).unwrap_or_else(|_| Reason::not_extracted())
}
