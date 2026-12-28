//! The Esc ladder: what one Esc press closes, as a pure function of what is open.
//!
//! Esc closes one thing per press: the one opened last. So a reason typed inside the code viewer
//! closes before the viewer, and the settings opened over a half-typed reason close before it. A
//! focused text field keeps the key while it has a use for it. The one exception to the order is
//! the walkthrough: it exits before the overlay it stands over, whichever came first (ruling Q8).
//!
//! With nothing open Esc leaves the place: the sub-screen (Back), the console up to the project
//! menu and the menu up to Projects, where Esc does nothing (owner's decision of 2026-12-25, which
//! ruling Q8 had left open until the menu exists).
//!
//! [`ConsoleNav::esc_step`] answers inside a console and
//! [`AppNav::esc_step`](crate::app_nav::AppNav::esc_step) on Projects and on the menu.

use super::{ConsoleNav, NavPlace, NavScreen};

/// Where keyboard focus is, as far as Esc cares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextFocus {
    /// Focus is not in a text field.
    #[default]
    Elsewhere,
    /// Focus is in a text field that keeps Esc (a search box with text in it, a name field): Esc
    /// is the field's.
    KeepsEsc,
    /// Focus is in a text field that has no use for Esc itself (the reason prompt's text, the
    /// viewer's go-to-line box, an empty search box): the ladder goes on.
    PassesEsc,
}

impl TextFocus {
    /// Focus in a search box holding `text`. Esc empties it, and once it is empty the key goes on
    /// to what is open around it.
    pub fn search_box(text: &str) -> Self {
        if text.is_empty() {
            Self::PassesEsc
        } else {
            Self::KeepsEsc
        }
    }
}

/// Something open over the screen that Esc closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layer {
    /// An overlay of the console ([`ConsoleNav::overlay`]), one entry for each that is open.
    Overlay,
    CodeViewer,
    StackedView,
    Palette,
    /// A reason prompt or a correction form that is on the screen, also while an overlay stands
    /// over it. One whose table is not drawn (another view is on, or the person left the page) is
    /// not a layer: [`Layer::prompt`].
    Prompt,
    /// Any other window: the rule detail, the review time, a help text, a question, the viewer's
    /// key list, and the forms over Projects.
    Window,
    Walkthrough,
}

impl Layer {
    /// The layer of a prompt the person has open. A prompt that is not on the screen is none: its
    /// text is kept without asking and is there when the person comes back (owner's decision of
    /// 2026-12-26). As a layer it would eat an Esc: the person would see nothing happen, and the
    /// prompt would be closed behind their back.
    pub fn prompt(on_screen: bool) -> Option<Self> {
        on_screen.then_some(Self::Prompt)
    }
}

/// What is open above the console's screen, as the adapter sees it at the moment of the press.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layers {
    /// Where keyboard focus is.
    pub text: TextFocus,
    /// Everything that is open, in the order it was opened. The last one is on top.
    pub open: Vec<Layer>,
}

/// What one Esc press does. The adapter performs it: it closes its own layer for
/// [`EscStep::Close`], calls [`ConsoleNav::back`] for [`EscStep::CloseOverlay`] and
/// [`EscStep::Back`], and [`AppNav::up`](crate::app_nav::AppNav::up) for the two that go up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EscStep {
    /// Nothing: a text field keeps the key, or there is no level above (Projects).
    Ignore,
    /// Close the layer of this kind that was opened last. Never [`Layer::Overlay`], which is
    /// [`EscStep::CloseOverlay`].
    Close(Layer),
    /// Close the overlay showing.
    CloseOverlay,
    /// Leave the sub-screen for the main screen.
    Back,
    /// Leave the console for the project menu.
    UpToMenu,
    /// Leave the project menu, or a screen of the home, for Projects.
    UpToProjects,
}

impl Layers {
    /// What one Esc press does on a place with nothing of its own to close: `place` when nothing
    /// is open over it.
    pub(crate) fn esc_step_or(&self, place: EscStep) -> EscStep {
        self.esc_step(false, place)
    }

    /// The step, when the console has an overlay showing or not. An overlay the list does not name
    /// stands under everything it does name.
    fn esc_step(&self, overlay: bool, place: EscStep) -> EscStep {
        if self.text == TextFocus::KeepsEsc {
            return EscStep::Ignore;
        }
        let mut from_the_top = self.open.iter().rev().copied();
        match from_the_top.find(|layer| *layer != Layer::Overlay || overlay) {
            // The walkthrough opens overlays itself, and Esc during it always exits it (ruling Q8).
            Some(Layer::Overlay) if self.open.contains(&Layer::Walkthrough) => {
                EscStep::Close(Layer::Walkthrough)
            }
            Some(Layer::Overlay) => EscStep::CloseOverlay,
            Some(layer) => EscStep::Close(layer),
            None if overlay => EscStep::CloseOverlay,
            None => place,
        }
    }
}

impl<S: NavScreen, O: NavPlace> ConsoleNav<S, O> {
    /// What one Esc press does now, given what is open above the screen.
    pub fn esc_step(&self, layers: &Layers) -> EscStep {
        let place = if self.on_main() {
            EscStep::UpToMenu
        } else {
            EscStep::Back
        };
        layers.esc_step(self.overlay().is_some(), place)
    }
}
