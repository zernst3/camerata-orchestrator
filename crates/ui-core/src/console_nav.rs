//! One console's navigation, as pure state: which screen is showing, which overlay is open over
//! it, where focus goes back to, and what Back and Esc do (#1178 S2, owner rulings Q5 to Q8).
//!
//! Every console under #1179 moves from one long page to a main screen with sub-screens. This
//! module is the one navigation model they all reuse, written once with no rendering framework
//! and no router (ruling Q7). A console names its places as two enums: a screen enum that
//! implements [`NavScreen`] and an overlay enum that implements [`NavPlace`]. It keeps a
//! [`ConsoleNav`] of them in a shared session context (ruling Q5). A screen that is not showing is
//! not mounted; the state that brings it back lives outside it.
//!
//! - A **screen** replaces the current one. A console has one main screen and its sub-screens,
//!   one level deep (the map's rule 1). Back from a sub-screen returns to the main screen.
//! - An **overlay** sits over the current screen. At most one is open at a time.
//! - Each place has a stable kebab-case slug (ruling Q6) that the adapter writes as
//!   `data-screen` or `data-overlay`; tests, the palette and the walkthrough find places by it.
//!   [`check_slugs`] proves a console's slugs are well formed.
//!
//! Every transition takes the state by value and returns a [`Moved`]: the next state and, when
//! focus has to go back to where the user was, that place (RUST-PURE-STATE-TRANSITIONS-1). The
//! adapter applies the focus; nothing here touches a page.
//!
//! The Esc ladder ([`ConsoleNav::esc_step`]) decides what one Esc press closes, from what is open
//! ([`Layers`]). The menu cursor ([`MenuCursor`]) moves through a screen's menu. Inspection is the
//! first console to use the model ([`InspectionNav`]).

use std::fmt::Debug;

mod esc;
mod inspection;
mod menu;

pub use esc::{EscStep, Layers, TextFocus};
pub use inspection::{InspectionNav, InspectionOverlay, InspectionScreen};
pub use menu::{MenuCursor, MenuKey, MenuPress};

/// A named place in a console: a screen or an overlay.
///
/// Implemented by a console's own fieldless enums. The slug is the place's identity outside the
/// code (`data-screen`, `data-overlay`, the palette, the walkthrough, crash reopening), so a slug
/// is never renamed once shipped.
pub trait NavPlace: Copy + Eq + Debug + 'static {
    /// Every place of this kind, in menu order.
    const ALL: &'static [Self];

    /// The stable kebab-case slug, for example `review-findings`.
    fn slug(self) -> &'static str;

    /// The name a person reads, in the breadcrumb and on the menu.
    fn title(self) -> &'static str;

    /// The place with this slug, or `None` for a slug this console does not have.
    fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|place| place.slug() == slug)
    }
}

/// A console's screens: its places of kind screen, one of which is the main screen.
pub trait NavScreen: NavPlace {
    /// The console's main screen. Every other screen is a sub-screen of it.
    const MAIN: Self;
}

/// Where keyboard focus goes back to: the stable id of the item, tile or control the user left
/// from. The adapter supplies it when it opens a place and focuses it again when the place
/// closes. The core treats it as opaque.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FocusTarget(String);

impl FocusTarget {
    /// A focus target for the element with this stable id.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The element's stable id.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One console's navigation state: the screen showing, the overlay open over it and where focus
/// returns when each closes.
///
/// Its fields are private so the only way to change it is a transition, which keeps the two
/// return targets in step with what is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleNav<S, O> {
    screen: S,
    overlay: Option<O>,
    /// Where focus returns on the main screen when the current sub-screen closes.
    screen_return: Option<FocusTarget>,
    /// Where focus returns on the current screen when the open overlay closes.
    overlay_return: Option<FocusTarget>,
}

/// The result of a transition: the next state and, when focus must go back to where the user
/// was, that place. `focus` is `None` when the adapter should leave focus to the new place.
#[must_use]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved<S, O> {
    /// The navigation state after the transition.
    pub nav: ConsoleNav<S, O>,
    /// Where to put focus now, if the transition returned to an earlier place.
    pub focus: Option<FocusTarget>,
}

/// How far a screen is into showing, the adapter's `data-nav-state`: a screen is drawn as
/// `entering`, is `shown` once it is in place, and is `leaving` while it animates out. A test
/// acts on a screen only once it is `shown`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NavState {
    /// Just drawn, not in place yet.
    #[default]
    Entering,
    /// In place.
    Shown,
    /// On its way out (used once screens animate).
    Leaving,
}

impl NavState {
    /// The `data-nav-state` value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Entering => "entering",
            Self::Shown => "shown",
            Self::Leaving => "leaving",
        }
    }
}

/// One line of the key legend: the keys and what they do on the place showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LegendLine {
    /// The keys, as printed, for example `Esc`.
    pub keys: &'static str,
    /// What they do, for example `Back`.
    pub action: &'static str,
}

impl<S: NavScreen, O: NavPlace> Default for ConsoleNav<S, O> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S: NavScreen, O: NavPlace> ConsoleNav<S, O> {
    /// A console opened fresh: its main screen, nothing over it.
    pub fn new() -> Self {
        Self {
            screen: S::MAIN,
            overlay: None,
            screen_return: None,
            overlay_return: None,
        }
    }

    /// The screen showing.
    pub fn screen(&self) -> S {
        self.screen
    }

    /// The overlay open over the screen, if any.
    pub fn overlay(&self) -> Option<O> {
        self.overlay
    }

    /// Whether the main screen is showing (an overlay may be open over it).
    pub fn on_main(&self) -> bool {
        self.screen == S::MAIN
    }

    /// Show `screen`, from the menu, a tile or the palette. `from` is what had focus.
    ///
    /// Any open overlay closes first. Opening the main screen from a sub-screen is the same as
    /// Back. Leaving the main screen remembers where focus was on it: the tile under the overlay
    /// if one was open (what had focus inside the overlay is gone), else `from`. Moving from one
    /// sub-screen to another keeps that place, so Back still lands where the user left the main
    /// screen.
    pub fn open_screen(mut self, screen: S, from: Option<FocusTarget>) -> Moved<S, O> {
        let under_overlay = self.overlay.take().and(self.overlay_return.take());
        if screen == self.screen {
            return Moved {
                nav: self,
                focus: under_overlay,
            };
        }
        if screen == S::MAIN {
            return self.back();
        }
        if self.on_main() {
            self.screen_return = under_overlay.or(from);
        }
        self.screen = screen;
        self.stay()
    }

    /// Open `overlay` over the screen showing. `from` is the tile or control that opened it.
    ///
    /// An overlay already open is replaced, and focus still returns to what opened the first
    /// one: the control that opened the second was inside the first, which is gone.
    pub fn open_overlay(mut self, overlay: O, from: Option<FocusTarget>) -> Moved<S, O> {
        if self.overlay.is_none() {
            self.overlay_return = from;
        }
        self.overlay = Some(overlay);
        self.stay()
    }

    /// Close the open overlay and return focus to what opened it. Nothing happens when no
    /// overlay is open.
    pub fn close_overlay(mut self) -> Moved<S, O> {
        if self.overlay.take().is_none() {
            return self.stay();
        }
        let focus = self.overlay_return.take();
        Moved { nav: self, focus }
    }

    /// Go up one level: close the overlay if one is open, else leave the sub-screen for the main
    /// screen. On the main screen with nothing open, Back does nothing (ruling Q8: there is no
    /// level above the main screen until the project menu exists).
    pub fn back(mut self) -> Moved<S, O> {
        if self.overlay.is_some() {
            return self.close_overlay();
        }
        if self.on_main() {
            return self.stay();
        }
        self.screen = S::MAIN;
        let focus = self.screen_return.take();
        Moved { nav: self, focus }
    }

    /// The breadcrumb, outermost first: the main screen, then the sub-screen if one is showing.
    /// Overlays are not levels and never appear in it.
    pub fn breadcrumb(&self) -> Vec<S> {
        if self.on_main() {
            vec![S::MAIN]
        } else {
            vec![S::MAIN, self.screen]
        }
    }

    /// The key legend for the place showing. The menu keys are listed on the main screen only
    /// when no overlay is open, and Esc only when it does something.
    pub fn key_legend(&self) -> Vec<LegendLine> {
        if self.overlay.is_some() {
            return vec![LegendLine {
                keys: "Esc",
                action: "Close",
            }];
        }
        if !self.on_main() {
            return vec![LegendLine {
                keys: "Esc",
                action: "Back",
            }];
        }
        vec![
            LegendLine {
                keys: "Up, Down",
                action: "Move",
            },
            LegendLine {
                keys: "Home, End",
                action: "First or last",
            },
            LegendLine {
                keys: "Enter",
                action: "Open",
            },
        ]
    }

    /// No change and no focus to restore.
    fn stay(self) -> Moved<S, O> {
        Moved {
            nav: self,
            focus: None,
        }
    }
}

/// Why a console's slugs are not usable as `data-screen` and `data-overlay` values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlugProblem {
    /// The slug is not kebab-case: lowercase ASCII letters and digits in words joined by single
    /// hyphens, starting with a letter.
    NotKebabCase(&'static str),
    /// Two places of the console share the slug (screens and overlays together).
    Duplicate(&'static str),
    /// `from_slug` does not give back the place that has the slug.
    NoRoundTrip(&'static str),
    /// The main screen is not listed in the screen enum's `ALL`.
    MainNotListed,
}

/// Check every slug of a console's screens `S` and overlays `O`: each is kebab-case, no two
/// collide, each round-trips through `from_slug` and the main screen is listed. Each console's
/// tests call this once.
pub fn check_slugs<S: NavScreen, O: NavPlace>() -> Result<(), SlugProblem> {
    if !S::ALL.contains(&S::MAIN) {
        return Err(SlugProblem::MainNotListed);
    }
    let screens = S::ALL
        .iter()
        .map(|s| (s.slug(), S::from_slug(s.slug()) == Some(*s)));
    let overlays = O::ALL
        .iter()
        .map(|o| (o.slug(), O::from_slug(o.slug()) == Some(*o)));
    let mut seen: Vec<&'static str> = Vec::new();
    for (slug, round_trips) in screens.chain(overlays) {
        if !is_kebab_case(slug) {
            return Err(SlugProblem::NotKebabCase(slug));
        }
        if seen.contains(&slug) {
            return Err(SlugProblem::Duplicate(slug));
        }
        if !round_trips {
            return Err(SlugProblem::NoRoundTrip(slug));
        }
        seen.push(slug);
    }
    Ok(())
}

/// Lowercase ASCII words of letters and digits joined by single hyphens, starting with a letter.
fn is_kebab_case(slug: &str) -> bool {
    slug.starts_with(|c: char| c.is_ascii_lowercase())
        && slug.split('-').all(|word| {
            !word.is_empty()
                && word
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_esc;
#[cfg(test)]
mod tests_menu;
