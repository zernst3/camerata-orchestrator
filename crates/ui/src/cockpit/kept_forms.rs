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

/// What a form says beside its **Save** while it holds something that is not in use.
pub(crate) const NOT_SAVED: &str = "Not saved yet.";
/// The mark of that line.
pub(crate) const NOT_SAVED_MARK: &str = "form-not-saved";

/// The line beside a form's **Save**. A kept value would look like the one in use without it.
#[component]
pub(crate) fn NotSavedLine(when: bool) -> Element {
    rsx! {
        if when {
            span { class: "form-not-saved", role: "status", "data-control": NOT_SAVED_MARK, {NOT_SAVED} }
        }
    }
}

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

    /// The store took `sent` from this field and keeps it as `value`, without the blanks around it
    /// for one, or as nothing for a form that is empty again. The field shows that, unless something else was typed meanwhile.
    pub(crate) fn stored_as(self, sent: &V, value: V) {
        let Self {
            mut text,
            mut saved,
        } = self;
        if *text.peek() == *sent {
            text.set(value.clone());
        }
        saved.set(value);
    }

    /// Whether it holds something that is not saved. The component that asks follows both.
    pub(crate) fn is_unsaved(self) -> bool {
        *self.text.read() != *self.saved.read()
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
