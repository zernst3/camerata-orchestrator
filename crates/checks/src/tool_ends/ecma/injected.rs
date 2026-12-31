//! Objects that a framework makes and hands to the constructor of a class, by the type written
//! there: `constructor(private readonly rates: RateService) {}`.

use std::cell::OnceCell;
use std::collections::HashMap;

use super::held::property_of_constructor;
use crate::client_server::syntax::module::is_class;
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// Classes that extend one another.
const MAX_BASES: usize = 8;

#[derive(Default)]
pub(super) struct Injected {
    /// The classes that extend each class.
    extended: OnceCell<HashMap<At, Vec<At>>>,
}

impl Injected {
    /// The class of the repository that the type of the field `key` names.
    pub(super) fn class_of(&self, program: &Program<'_>, class: At, key: &str) -> Option<At> {
        let module = program.module(class.file)?;
        let tree = &module.tree;
        let body = tree.child(class.node, "body")?;
        let field = || {
            tree.children(body).find(|member| {
                let name = tree.child(*member, "name");
                tree.is(*member, "public_field_definition")
                    && tree.child(*member, "value").is_none()
                    && name.is_some_and(|name| plain_key(tree.text(name)) == key)
            })
        };
        let written = match property_of_constructor(module, class.node, key) {
            Some((constructor, index)) => {
                let list = tree.child(constructor, "parameters")?;
                tree.children(list).nth(index)
            }
            None => field(),
        };
        let told = tree.children(tree.child(written?, "type")?).next()?;
        let name = module.key_of(tree.text(told), told)?;
        match program.named(class.file, name) {
            Value::Code(found) if is_class(program.kind(found)) => Some(found),
            _ => None,
        }
    }

    /// Whether a class that extends `class` has a `method` of its own, so that either may run.
    pub(super) fn is_replaced(&self, program: &Program<'_>, class: At, method: &str) -> bool {
        let extended = self.extended.get_or_init(|| {
            let mut found: HashMap<At, Vec<At>> = HashMap::new();
            for (file, module) in program.files() {
                let tree = &module.tree;
                let classes = tree
                    .subtree(tree.root())
                    .filter(|node| is_class(tree.kind(*node)));
                for own in classes.map(|node| At { file, node }) {
                    if let Some(base) = program.base_class(own) {
                        found.entry(base).or_default().push(own);
                    }
                }
            }
            found
        });
        let has_own = |class: &At| {
            let module = program.module(class.file);
            module.is_some_and(|module| module.keys_of_class(class.node).contains(&method))
        };
        let mut level = vec![class];
        for _ in 0..MAX_BASES {
            let next = level.iter().filter_map(|class| extended.get(class));
            level = next.flatten().copied().collect();
            if level.iter().any(has_own) {
                return true;
            }
        }
        false
    }
}
