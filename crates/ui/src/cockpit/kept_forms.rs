//! What is typed into a form with a **Save** of its own and not saved yet, above the page like the
//! reasons ([`super::kept_texts`]): the list of excluded files, a rule of one's own, a ruleset to
//! import, the product brief. By project and by field, for as long as the window is open.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use dioxus::core::ScopeId;
use dioxus::prelude::*;

use super::scan::{use_kept, KeptAbove, Sessions};

/// The forms of every project of this window.
pub(crate) type FormSessions = Sessions<ProjectForms>;

/// The fields of one project's forms, by name.
#[derive(Clone)]
pub(crate) struct ProjectForms {
    scope: ScopeId,
    fields: Rc<RefCell<HashMap<&'static str, Rc<dyn Any>>>>,
}

impl KeptAbove for ProjectForms {
    fn new_in(scope: ScopeId) -> Self {
        Self {
            scope,
            fields: Rc::default(),
        }
    }
}

/// One field: what it holds, and what was saved when it was last filled from there.
#[derive(PartialEq)]
pub(crate) struct Field<V: 'static> {
    pub text: Signal<V>,
    pub saved: Signal<V>,
}

impl<V: 'static> Clone for Field<V> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<V: 'static> Copy for Field<V> {}

impl<V: Clone + PartialEq + 'static> Field<V> {
    /// The store took `value`: the field is as saved, unless something else was typed meanwhile.
    pub(crate) fn stored(self, value: V) {
        let Self {
            mut text,
            mut saved,
        } = self;
        if *text.peek() == *saved.peek() {
            text.set(value.clone());
        }
        saved.set(value);
    }
}

impl ProjectForms {
    /// The field `name`. What was typed there and not saved stays, and so does what it was typed
    /// over. A field that is as it was saved takes what is `saved` now.
    fn field<V: Clone + PartialEq + 'static>(&self, name: &'static str, saved: V) -> Field<V> {
        let kept = self.fields.borrow().get(name).cloned();
        if let Some(field) = kept.and_then(|f| f.downcast_ref::<Field<V>>().copied()) {
            let clean = *field.text.peek() == *field.saved.peek();
            if clean && *field.saved.peek() != saved {
                field.stored(saved);
            }
            return field;
        }
        let field = Field {
            text: Signal::new_in_scope(saved.clone(), self.scope),
            saved: Signal::new_in_scope(saved, self.scope),
        };
        self.fields.borrow_mut().insert(name, Rc::new(field));
        field
    }
}

/// The field `name` of a form of `project`, which has `saved` in it when nothing else was typed.
/// The component is mounted anew for another project.
pub(crate) fn use_field<V: Clone + PartialEq + 'static>(
    project: &str,
    name: &'static str,
    saved: impl FnOnce() -> V,
) -> Field<V> {
    let forms: ProjectForms = use_kept(Some(project));
    use_hook(|| forms.field(name, saved()))
}

#[cfg(test)]
#[path = "kept_forms_tests.rs"]
mod tests;
