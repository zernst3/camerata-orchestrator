//! What is typed into a form with a **Save** of its own and not saved yet, above the page like the
//! reasons ([`super::kept_texts`]): the list of excluded files, a rule of one's own, a ruleset to
//! import, the product brief. By project and by field, for as long as the window is open.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use camerata_ui_core::app_nav::ProjectId;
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
    fields: Rc<RefCell<HashMap<&'static str, Kept>>>,
}

/// A field of any type, and whether it holds something that is not saved.
#[derive(Clone)]
struct Kept {
    field: Rc<dyn Any>,
    is_unsaved: Rc<dyn Fn() -> bool>,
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
        if let Some(field) = kept.and_then(|k| k.field.downcast_ref::<Field<V>>().copied()) {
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
        let kept = Kept {
            field: Rc::new(field),
            is_unsaved: Rc::new(move || field.is_unsaved()),
        };
        self.fields.borrow_mut().insert(name, kept);
        field
    }
}

/// Whether one of the forms `names` of `project` holds something that is not saved. For a page that
/// does not show them. The component hears of every form that was open before it was drawn.
pub(crate) fn use_unsaved(project: &str, names: &[&'static str]) -> bool {
    let all = use_hook(try_consume_context::<FormSessions>);
    // Asked each time: a page is drawn before it knows its project.
    let project = Some(project).filter(|id| !id.is_empty());
    let (Some(all), Some(project)) = (all, project) else {
        return false;
    };
    let forms = all.of(&ProjectId::new(project));
    let fields = forms.fields.borrow();
    // Every one is asked, so that the component follows each.
    let unsaved = names.iter().filter_map(|name| fields.get(name));
    unsaved.filter(|kept| (kept.is_unsaved)()).count() > 0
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

/// Send a form of `project`. It can be left before the answer comes. Its fields lie above the page, so
/// `answered` fills them and tells the person in both cases, and `here` is for what only the form
/// itself shows. With a plain `spawn` the answer would end with the form, and a value that was saved
/// would say "Not saved yet." for good.
pub(crate) fn save_form<T: 'static>(
    project: &str,
    write: impl std::future::Future<Output = T> + 'static,
    answered: impl Fn(&T) + Clone + 'static,
    here: impl FnOnce(&T) + 'static,
) {
    let gone = answered.clone();
    super::tree::run_to_the_end_of(
        project,
        write,
        move |answer| {
            answered(&answer);
            here(&answer);
        },
        move |answer| gone(&answer),
    );
}

/// The page reads its project again, when it is still there.
pub(crate) fn read_again(mut refresh: Signal<u32>) {
    if let Ok(mut count) = refresh.try_write() {
        *count += 1;
    }
}

#[cfg(test)]
#[path = "kept_forms_tests.rs"]
mod tests;
