//! Where in a document a check is, spelled out only when it has something to say there.

use std::fmt;

/// A place in a document, and the place it is in.
#[derive(Clone, Copy)]
pub(super) enum At<'a> {
    /// The document, by the name its paths open with.
    Top(&'a str),
    /// An item of the list above.
    Item(&'a At<'a>, usize),
    /// The value under a key of the object above.
    Key(&'a At<'a>, &'a str),
}

impl fmt::Display for At<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Top(name) => f.write_str(name),
            Self::Item(above, i) => write!(f, "{above}[{i}]"),
            Self::Key(above, key) => write!(f, "{above}.{key}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::At;

    #[test]
    fn a_place_reads_as_its_path() {
        let top = At::Top("$");
        let findings = At::Key(&top, "findings");
        let row = At::Item(&findings, 3);
        assert_eq!(At::Key(&row, "detail").to_string(), "$.findings[3].detail");
    }
}
