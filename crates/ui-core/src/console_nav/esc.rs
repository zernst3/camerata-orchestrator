//! The Esc ladder: what one Esc press closes, as a pure function of what is open.
//!
//! Esc closes one thing per press, innermost first. A focused text field keeps the key unless
//! the field already uses Esc itself. Then, in order: the code viewer, the stacked view, the
//! command palette, a reason prompt (or a correction form or modal), the walkthrough, the open
//! overlay and last the sub-screen (Back). The main screen ignores Esc (ruling Q8). Because the
//! ladder only answers [`EscStep::Back`] when nothing above the screen is open, Esc can never
//! leave a screen from under a prompt, the palette, the viewer, the stack or the walkthrough.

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

/// What one Esc press does. The adapter performs it: it closes its own layer for the first six
/// steps, and calls [`ConsoleNav::back`] for [`EscStep::CloseOverlay`] and [`EscStep::Back`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EscStep {
    /// Nothing: a text field keeps the key, or the main screen has nothing open.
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
}

impl<S: NavScreen, O: NavPlace> ConsoleNav<S, O> {
    /// What one Esc press does now, given what is open above the navigation.
    pub fn esc_step(&self, layers: &Layers) -> EscStep {
        if layers.text == TextFocus::KeepsEsc {
            return EscStep::Ignore;
        }
        // Innermost first. Each rung is checked only when every rung above it is closed.
        let rungs = [
            (layers.code_viewer, EscStep::CloseCodeViewer),
            (layers.stacked_view, EscStep::CloseStackedView),
            (layers.palette, EscStep::ClosePalette),
            (layers.prompt, EscStep::ClosePrompt),
            (layers.walkthrough, EscStep::ExitWalkthrough),
            (self.overlay().is_some(), EscStep::CloseOverlay),
            (!self.on_main(), EscStep::Back),
        ];
        for (open, step) in rungs {
            if open {
                return step;
            }
        }
        EscStep::Ignore
    }
}
