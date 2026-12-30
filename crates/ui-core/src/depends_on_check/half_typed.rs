//! What is typed in the form of a check, or of its answer, and not saved: it is kept for its row while
//! the reviewer looks at another one. Cancel, or a Save that worked, ends it.

use std::collections::HashMap;

use camerata_api_types::review_view::SiteRow;

use crate::edits::{DetailAction, DetailMode};

/// Said when a form opens with what was typed before.
pub const BACK_AGAIN: &str = "What you typed here before is back. Cancel throws it away.";

/// The form a text belongs to: the question of a row, or the answer to one check.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FormOf {
    Question(String),
    Answer(String),
}

impl FormOf {
    /// The form `mode` is on `row`; `None` for a form that is not a check's.
    pub fn of(mode: &DetailMode, row: &SiteRow) -> Option<Self> {
        match mode {
            DetailMode::Check(_) => Some(Self::Question(row.site_key.clone())),
            // The answers are picked by their place in the list, so they belong to one check.
            DetailMode::Answer(_) => row.check.as_ref().map(|c| Self::Answer(c.id.clone())),
            _ => None,
        }
    }
}

/// The open form of a check and the ones that were left half filled in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HalfTyped {
    /// The open one, as it was before anything was typed in it.
    open: Option<(FormOf, DetailMode)>,
    left: HashMap<FormOf, DetailMode>,
}

impl HalfTyped {
    /// The pane goes from `now` to `next` by `action`. A check's form that has to give way, to another
    /// form or to the question for a letter, is left. The answer is what the pane shows, and whether
    /// that is what was typed there before.
    pub fn turn(
        &mut self,
        now: &DetailMode,
        next: DetailMode,
        action: &DetailAction,
        row: &SiteRow,
    ) -> (DetailMode, bool) {
        if *now == next {
            return (next, false);
        }
        let of_a_check = matches!(next, DetailMode::Check(_) | DetailMode::Answer(_));
        if action.opens_a_form() || !of_a_check {
            self.leave(now);
        }
        if !action.opens_a_form() {
            return (next, false);
        }
        match self.open(&next, row) {
            Some(before) => (before, true),
            None => (next, false),
        }
    }

    /// `fresh` opens on `row`. The answer is what was typed there before, to show in its place.
    fn open(&mut self, fresh: &DetailMode, row: &SiteRow) -> Option<DetailMode> {
        let of = FormOf::of(fresh, row)?;
        let before = self.left.remove(&of);
        self.open = Some((of, fresh.clone()));
        before
    }

    /// The form of a check that is open now.
    pub fn open_one(&self) -> Option<&FormOf> {
        self.open.as_ref().map(|(of, _)| of)
    }

    /// The open form gives way to another row or another form, with `mode` in it.
    pub fn leave(&mut self, mode: &DetailMode) {
        let Some((of, fresh)) = self.open.take() else {
            return;
        };
        let typed = without_error(mode);
        if mode.is_form() && typed != fresh {
            self.left.insert(of, typed);
        }
    }

    /// Cancel: the open form and its texts end.
    pub fn cancel(&mut self) {
        self.open = None;
    }

    /// `mode` was saved from the form `of`. What was typed there since stays.
    pub fn saved(&mut self, of: &FormOf, mode: &DetailMode) {
        if self.left.get(of) == Some(&without_error(mode)) {
            self.left.remove(of);
        }
    }
}

/// The same form with the same texts, whatever error stands in it.
pub fn same_texts(a: &DetailMode, b: &DetailMode) -> bool {
    without_error(a) == without_error(b)
}

fn without_error(mode: &DetailMode) -> DetailMode {
    let mut mode = mode.clone();
    match &mut mode {
        DetailMode::Check(d) => d.error = None,
        DetailMode::Answer(d) => d.error = None,
        _ => {}
    }
    mode
}
