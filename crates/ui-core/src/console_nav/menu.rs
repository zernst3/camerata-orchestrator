//! The menu cursor: which item of a screen's menu has focus, and what the menu keys do to it.
//!
//! The menu is given as one `enabled` flag per item, in order, so the cursor works for any
//! console's menu. A disabled item (for example one that needs a repository on a paused
//! project) is skipped by every move and never opened. The cursor stops at the first and last
//! enabled items: it does not wrap.

/// A menu key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKey {
    /// Up arrow: the previous enabled item.
    Up,
    /// Down arrow: the next enabled item.
    Down,
    /// Home: the first enabled item.
    Home,
    /// End: the last enabled item.
    End,
    /// Enter: open the item under the cursor.
    Enter,
}

/// What a menu key press does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuPress {
    /// The cursor moves (or stays) here.
    Move(MenuCursor),
    /// Open the item at this index.
    Open(usize),
    /// Nothing: Enter with no enabled item under the cursor.
    Nothing,
}

/// The focused item of a menu, or none when no item is enabled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MenuCursor {
    pub(super) at: Option<usize>,
}

impl MenuCursor {
    /// The cursor on the first enabled item.
    pub fn first(enabled: &[bool]) -> Self {
        Self {
            at: enabled.iter().position(|on| *on),
        }
    }

    /// The cursor on item `index`, for focus returning to the item the user left from. If that
    /// item is gone or disabled, the cursor goes to the next enabled item after it, else the
    /// last enabled one before it.
    pub fn on(index: usize, enabled: &[bool]) -> Self {
        let after = (index..enabled.len()).find(|i| enabled[*i]);
        Self {
            at: after.or_else(|| last_enabled(enabled)),
        }
    }

    /// The index of the focused item, if any.
    pub fn index(self) -> Option<usize> {
        self.at
    }

    /// What `key` does to this cursor over a menu with these `enabled` flags.
    ///
    /// A cursor with no item enters the menu at the end its key points to: Down and Home at the
    /// first enabled item, Up and End at the last. A cursor left on an item that is now disabled
    /// or gone moves to the nearest enabled item in the key's direction, else the nearest one the
    /// other way.
    pub fn press(self, key: MenuKey, enabled: &[bool]) -> MenuPress {
        let first = Self::first(enabled);
        let last = Self {
            at: last_enabled(enabled),
        };
        let Some(at) = self.at else {
            return match key {
                MenuKey::Down | MenuKey::Home => MenuPress::Move(first),
                MenuKey::Up | MenuKey::End => MenuPress::Move(last),
                MenuKey::Enter => MenuPress::Nothing,
            };
        };
        let here_enabled = enabled.get(at).copied().unwrap_or(false);
        match key {
            MenuKey::Enter if here_enabled => MenuPress::Open(at),
            MenuKey::Enter => MenuPress::Nothing,
            MenuKey::Home => MenuPress::Move(first),
            MenuKey::End => MenuPress::Move(last),
            MenuKey::Down => {
                let next = (at + 1..enabled.len()).find(|i| enabled[*i]);
                // Nowhere further down: stay put, or repair a cursor on a disabled item.
                MenuPress::Move(next.map_or_else(|| Self::on(at, enabled), Self::on_index))
            }
            MenuKey::Up => {
                let prev = (0..at.min(enabled.len())).rev().find(|i| enabled[*i]);
                MenuPress::Move(prev.map_or_else(|| Self::on(at, enabled), Self::on_index))
            }
        }
    }

    fn on_index(index: usize) -> Self {
        Self { at: Some(index) }
    }
}

/// The index of the last enabled item, if any.
fn last_enabled(enabled: &[bool]) -> Option<usize> {
    enabled.iter().rposition(|on| *on)
}
