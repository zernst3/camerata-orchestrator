//! What a function gives that takes one field out by its name, where the model left the field out:
//! `text(args, "berth")` may give nothing, and `needed(args, "berth")` gives up.

/// What comes of a call for a field that is not there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LeftOut {
    /// It fails by itself: `args[key].trim()`, `args[key]` in Python.
    Breaks,
    /// The function gives up with an error of its own.
    Refuses,
    /// It gives `undefined`, `null` or `None`.
    Nothing,
    /// It gives an empty text, `0` or `false`.
    Empty,
}

impl LeftOut {
    /// `None`: something stands in.
    pub(super) fn of(is: Is) -> Option<LeftOut> {
        match is {
            Is::Breaks => Some(LeftOut::Breaks),
            Is::Refuses => Some(LeftOut::Refuses),
            Is::Undefined | Is::Null => Some(LeftOut::Nothing),
            Is::Empty => Some(LeftOut::Empty),
            Is::Object | Is::Filled => None,
        }
    }
}

/// What a value is, as far as it matters for that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Is {
    Undefined,
    /// `null` and `None`.
    Null,
    Empty,
    Object,
    /// Some other value that is not empty.
    Filled,
    /// There is none, because the code does not get that far.
    Breaks,
    Refuses,
}

impl Is {
    pub(super) fn truth(holds: bool) -> Is {
        if holds {
            Is::Filled
        } else {
            Is::Empty
        }
    }

    pub(super) fn holds(self) -> bool {
        matches!(self, Is::Object | Is::Filled)
    }

    pub(super) fn is_none(self) -> bool {
        matches!(self, Is::Undefined | Is::Null)
    }

    /// Whether the code ends there.
    pub(super) fn is_end(self) -> bool {
        matches!(self, Is::Breaks | Is::Refuses)
    }
}
