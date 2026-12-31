//! Objects whose fields stand in a description of them: a document of Mongoose, and what is left of
//! a message after `z.object({ ... }).parse(message)`.

use std::collections::BTreeSet;

use super::given::Look;
use super::{Fields, Shape};
use crate::client_server::syntax::module::Binding;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Value};

/// Calls behind each other: `Note.findById(id).populate("user").lean()`.
const MAX_CHAIN: usize = 8;
const MAX_PLACES: usize = 100;

/// Methods of a model that give one document.
const GIVES_ONE: &[&str] = &[
    "create",
    "findById",
    "findByIdAndDelete",
    "findByIdAndUpdate",
    "findOne",
    "findOneAndDelete",
    "findOneAndUpdate",
];
/// Methods of a document, or of the question for one, that give the same document.
const GIVES_THE_SAME: &[&str] = &[
    "exec", "lean", "orFail", "populate", "save", "select", "session", "sort", "toJSON", "toObject",
];
/// Methods of a schema that say something of its fields.
const ADDS_TO_IT: &[&str] = &["add", "loadClass", "plugin", "remove", "virtual"];
/// Options of a schema that say nothing of its fields.
const NOT_OF_FIELDS: &[&str] = &["autoIndex", "collection", "minimize", "versionKey"];
/// The same for all schemas of the program.
const FOR_ALL: &[&str] = &[
    "mongoose.plugin(",
    "mongoose.set(\"toJSON",
    "mongoose.set('toJSON",
    "mongoose.set(\"toObject",
    "mongoose.set('toObject",
    // A document of one model may be one of another then.
    ".discriminator(",
];
/// What leaves the fields of a `z.object` as they are.
const SAME_FIELDS: &[&str] = &[
    "brand",
    "describe",
    "meta",
    "readonly",
    "refine",
    "strict",
    "strip",
    "superRefine",
];

impl Look<'_, '_, '_> {
    /// The document that `made` gives, a call or a `new`.
    pub(super) fn document(&self, made: At) -> Option<Fields> {
        self.document_of(made, MAX_CHAIN)
    }

    fn document_of(&self, made: At, left: usize) -> Option<Fields> {
        let left = left.checked_sub(1)?;
        let code = self.code;
        if code.program.kind(made) == "new_expression" {
            let module = code.program.module(made.file)?;
            let node = module.tree.child(made.node, "constructor")?;
            return self.described(At { node, ..made });
        }
        let (object, method) = code.method(made)?;
        if GIVES_THE_SAME.contains(&method) {
            let Value::Code(of) = code.program.value(object) else {
                return None;
            };
            return self.document_of(of, left);
        }
        GIVES_ONE.contains(&method).then_some(())?;
        let arguments = code.arguments(made);
        // `Note.create([one, other])`, and options that ask for more than the document.
        let is_one = match method {
            "create" => arguments.len() == 1 && self.is_one_object(arguments[0]),
            _ => !arguments.iter().any(|one| {
                let module = code.program.module(one.file);
                let text = module.map_or("", |module| module.tree.text(one.node));
                text.contains("rawResult") || text.contains("includeResultMetadata")
            }),
        };
        is_one.then(|| self.described(object)).flatten()
    }

    fn is_one_object(&self, at: At) -> bool {
        let kind = match self.code.program.value(at) {
            Value::Code(made) => self.code.program.kind(made),
            _ => "",
        };
        !matches!(kind, "array" | "spread_element")
    }

    /// The fields of the documents of a model.
    fn described(&self, model: At) -> Option<Fields> {
        let program = self.code.program;
        let Value::Code(mut made) = program.value(model) else {
            return None;
        };
        // `mongoose.models.Note || mongoose.model("Note", schema)`
        let module = program.module(made.file)?;
        if let Some(right) = module.tree.child(made.node, "right") {
            let Value::Code(right) = program.value(At {
                node: right,
                ..made
            }) else {
                return None;
            };
            made = right;
        }
        self.is_of(made, "mongoose", &["model"]).then_some(())?;
        let Value::Code(schema) = program.value(self.code.argument(made, 1)?) else {
            return None;
        };
        self.is_of(schema, "mongoose", &["Schema"]).then_some(())?;
        let known = self.code.described.borrow().get(&schema).cloned();
        if known.is_some() {
            return known;
        }
        let fields = self.of_schema(schema)?;
        let mut described = self.code.described.borrow_mut();
        described.insert(schema, fields.clone());
        Some(fields)
    }

    /// Whether a call calls one of `names` of a package.
    fn is_of(&self, call: At, package: &str, names: &[&str]) -> bool {
        let from = self.code.called_from(call);
        from.is_some_and(|(of, path)| {
            of == package && path.last().is_some_and(|last| names.contains(last))
        })
    }

    fn of_schema(&self, schema: At) -> Option<Fields> {
        let (names, is_whole) = self.keys(self.code.argument(schema, 0)?)?;
        let mut fields = Fields {
            open: !is_whole,
            ..Fields::default()
        };
        // `"address.city": String`
        let first = |name: String| name.split('.').next().unwrap_or_default().to_string();
        let names = names.into_iter().map(first);
        let own = ["_id", "__v"].map(ToString::to_string);
        fields.all = names
            .chain(own)
            .map(|name| (name, Shape::Unknown))
            .collect();
        // Code of the server sees it. The text of the document doesn't have it.
        fields.may.insert("id".to_string());
        if let Some(options) = self.code.argument(schema, 1) {
            self.options(options, &mut fields);
        }
        fields.open |= self.is_added_to(schema);
        Some(fields)
    }

    fn options(&self, options: At, fields: &mut Fields) {
        let Some((names, true)) = self.keys(options) else {
            fields.open = true;
            return;
        };
        for name in names
            .iter()
            .filter(|n| !NOT_OF_FIELDS.contains(&n.as_str()))
        {
            let object = self.code.object(options);
            let value = object.and_then(|object| self.code.member_in(object, name));
            let is = value.map_or("", |value| self.code.program.kind(value));
            match (name.as_str(), is) {
                ("timestamps", "true") => {
                    for time in ["createdAt", "updatedAt"] {
                        fields.all.insert(time.to_string(), Shape::Unknown);
                    }
                }
                ("timestamps", "false") => {}
                _ => fields.open = true,
            }
        }
    }

    fn is_changed_by_its_name(&self, at: At, object: At) -> bool {
        let Some(module) = self.code.program.module(at.file) else {
            return true;
        };
        let node = module.bare(at.node);
        let is_here = at.file == object.file;
        let is_kept = module.tree.is(node, "identifier") && !module.is_changed(node, None);
        !(is_here && (node == object.node || is_kept))
    }

    /// The keys of an object, and whether they are all.
    fn keys(&self, at: At) -> Option<(BTreeSet<String>, bool)> {
        let object = self.code.object(at)?;
        let tree = &self.code.program.module(object.file)?.tree;
        let mut found = BTreeSet::new();
        // `const shape = { ... }; shape.text = z.string()`
        let mut is_whole = !self.is_changed_by_its_name(at, object);
        for member in tree.children(object.node) {
            let key = match tree.kind(member) {
                "pair" => tree.child(member, "key"),
                "shorthand_property_identifier" => Some(member),
                "comment" => continue,
                _ => None,
            };
            match key.filter(|key| !tree.is(*key, "computed_property_name")) {
                Some(key) => {
                    found.insert(plain_key(tree.text(key)).to_string());
                }
                None => is_whole = false,
            }
        }
        Some((found, is_whole))
    }

    /// `schema.plugin(audit)`, `extend(schema)`
    fn is_added_to(&self, schema: At) -> bool {
        let program = self.code.program;
        let any = |of: &[String]| {
            program.files().any(|(_, module)| {
                let (from, to) = module.tree.span(module.tree.root());
                let text = module.tree.between(from, to);
                of.iter().any(|one| text.contains(one.as_str()))
            })
        };
        let for_all = FOR_ALL.iter().map(ToString::to_string);
        if any(&for_all.collect::<Vec<_>>()) {
            return true;
        }
        let Some(module) = program.module(schema.file) else {
            return true;
        };
        let tree = &module.tree;
        let up = tree.parent(schema.node);
        let name = tree
            .child(up, "name")
            .filter(|name| tree.is(up, "variable_declarator") && tree.is(*name, "identifier"));
        let Some(name) = name else {
            // Written where the model is made, or kept somewhere else.
            return !tree.is(up, "arguments");
        };
        let of = tree.text(name);
        let adds = ADDS_TO_IT.iter().map(|method| format!("{of}.{method}("));
        let sets = ["options", "set("].map(|what| format!("{of}.{what}"));
        if any(&adds.chain(sets).collect::<Vec<_>>()) {
            return true;
        }
        let (uses, all) = module.uses_of(of, name, MAX_PLACES);
        let is_handed = |node: NodeId| {
            let up = tree.parent(node);
            let call = At {
                node: tree.parent(up),
                ..schema
            };
            tree.is(up, "arguments") && !self.is_of(call, "mongoose", &["model", "Schema"])
        };
        !all || uses.into_iter().any(is_handed)
    }

    // ── a message that is checked ────────────────────────────────────────────

    /// `Note.parse(message)`: only the fields that the description names are left.
    pub(super) fn checked(&self, call: At) -> Option<Fields> {
        let (schema, method) = self.code.method(call)?;
        let is_it = matches!(method, "parse" | "parseAsync");
        is_it.then(|| self.of_check(schema, MAX_CHAIN)).flatten()
    }

    /// `data` of `const { success, data } = Note.safeParse(message)`, and `read.data`.
    pub(super) fn data_of_a_check(&self, at: At) -> Option<Fields> {
        let program = self.code.program;
        let module = program.module(at.file)?;
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let node = module.bare(at.node);
        let from = match tree.kind(node) {
            "member_expression" => {
                let is_data = tree.child(node, "property").map(|p| tree.text(p)) == Some("data");
                tree.child(node, "object").filter(|_| is_data)?
            }
            "identifier" | "shorthand_property_identifier" => {
                match module.binding(tree.text(node), node)? {
                    Binding::Taken { from, path } if path.as_slice() == ["data"] => *from,
                    Binding::Value(value) if tree.is(*value, "member_expression") => {
                        return self.data_of_a_check(here(*value));
                    }
                    _ => return None,
                }
            }
            _ => return None,
        };
        let Value::Code(call) = program.value(here(from)) else {
            return None;
        };
        let (schema, method) = self.code.method(call)?;
        let is_it = matches!(method, "safeParse" | "safeParseAsync");
        is_it.then(|| self.of_check(schema, MAX_CHAIN)).flatten()
    }

    fn of_check(&self, schema: At, left: usize) -> Option<Fields> {
        let left = left.checked_sub(1)?;
        let Value::Code(made) = self.code.program.value(schema) else {
            return None;
        };
        if self.is_of(made, "zod", &["object", "strictObject"]) {
            let (names, is_whole) = self.keys(self.code.argument(made, 0)?)?;
            return is_whole.then(|| Fields {
                all: names
                    .into_iter()
                    .map(|name| (name, Shape::Unknown))
                    .collect(),
                ..Fields::default()
            });
        }
        let (of, method) = self.code.method(made)?;
        let is_same = SAME_FIELDS.contains(&method);
        is_same.then(|| self.of_check(of, left)).flatten()
    }
}
