//! The Esc ladder: what one Esc press closes, as a pure function of what is open.
//!
//! Esc closes one thing per press, innermost first. A focused text field keeps the key unless
//! the field already uses Esc itself. Then, in order: the code viewer, the stacked view, the
//! command palette, a reason prompt (or a correction form or modal), the walkthrough, the open
//! overlay, the sub-screen (Back), the console up to the project menu and last the menu up to
//! Projects, where Esc does nothing (owner's decision of 2026-12-25, which ruling Q8 had left open
//! until the menu exists). Because the ladder only answers a step that leaves a place when nothing
//! above it is open, Esc can never leave one from under a prompt, the palette, the viewer, the
//! stack or the walkthrough.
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
    /// Focus is in a text field that keeps Esc (a search box, a name field): Esc is the field's.
    KeepsEsc,
    /// Focus is in a text field that already uses Esc to cancel what holds it (the reason
    /// prompt's text, the viewer's go-to-line box): the ladder goes on to close that holder.
    PassesEsc,
}

/// What is open above the console's navigation, as the adapter sees it at the moment of the
/// press. The overlay and the sub-screen come from [`ConsoleNav`] itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Layers {
    /// Where keyboard focus is.
    pub text: TextFocus,
    /// The code viewer is open.
    pub code_viewer: bool,
    /// The stacked view is open.
    pub stacked_view: bool,
    /// The command palette is open.
    pub palette: bool,
    /// A reason prompt, a correction form or a modal is open.
    pub prompt: bool,
    /// The walkthrough is running.
    pub walkthrough: bool,
}

/// What one Esc press does. The adapter performs it: it closes its own layer for the first five
/// that close one, calls [`ConsoleNav::back`] for [`EscStep::CloseOverlay`] and [`EscStep::Back`],
/// and [`AppNav::up`](crate::app_nav::AppNav::up) for the two that go up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EscStep {
    /// Nothing: a text field keeps the key, or there is no level above (Projects).
    Ignore,
    /// Close the code viewer.
    CloseCodeViewer,
    /// Close the stacked view.
    CloseStackedView,
    /// Close the command palette.
    ClosePalette,
    /// Cancel the reason prompt, correction form or modal.
    ClosePrompt,
    /// Exit the walkthrough (ruling Q8).
    ExitWalkthrough,
    /// Close the overlay.
    CloseOverlay,
    /// Leave the sub-screen for the main screen.
    Back,
    /// Leave the console for the project menu.
    UpToMenu,
    /// Leave the project menu, or a screen of the home, for Projects.
    UpToProjects,
}

impl Layers {
    /// What one Esc press does to what is open above the place showing, or `None` when nothing is
    /// open there and the place itself answers.
    pub fn esc_step(&self) -> Option<EscStep> {
        if self.text == TextFocus::KeepsEsc {
            return Some(EscStep::Ignore);
        }
        // Innermost first. Each rung is checked only when every rung above it is closed.
        [
            (self.code_viewer, EscStep::CloseCodeViewer),
            (self.stacked_view, EscStep::CloseStackedView),
            (self.palette, EscStep::ClosePalette),
            (self.prompt, EscStep::ClosePrompt),
            (self.walkthrough, EscStep::ExitWalkthrough),
        ]
        .into_iter()
        .find_map(|(open, step)| open.then_some(step))
    }
}

impl<S: NavScreen, O: NavPlace> ConsoleNav<S, O> {
    /// What one Esc press does now, given what is open above the navigation.
    pub fn esc_step(&self, layers: &Layers) -> EscStep {
        layers.esc_step().unwrap_or(if self.overlay().is_some() {
            EscStep::CloseOverlay
        } else if self.on_main() {
            EscStep::UpToMenu
        } else {
            EscStep::Back
        })
    }
}
