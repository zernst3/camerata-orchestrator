//! The areas a finding can stand in: the one list that the review tree, the review table, the PDF,
//! the workbook, the data file and the coverage table read (#1789).
//!
//! An area is what a person reads. It is not the category of a finding
//! ([`crate::edits::KNOWN_CATEGORIES`]), which decides what findings are merged and is never shown
//! as an area. Which area a rule is in is said by the rule library (`camerata_rules::areas`), never
//! by the words of the rule's id.

/// One area. The order is the order in which a list of areas is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Area {
    Security,
    SignIn,
    Database,
    ApiServer,
    Architecture,
    Ai,
    Interface,
    Tests,
    Build,
}

/// The name of the group for what has no area: a row no library rule stands behind and whose
/// category says nothing either.
pub const NO_AREA_LABEL: &str = "Other";

/// The key of that group.
const NO_AREA_KEY: &str = "other";

/// What every node id of an area starts with. Node ids of an inspection saved before the one list
/// start the same way, with a category behind it (`cat:injection`).
const NODE_PREFIX: &str = "cat:";

impl Area {
    pub const ALL: [Area; 9] = [
        Self::Security,
        Self::SignIn,
        Self::Database,
        Self::ApiServer,
        Self::Architecture,
        Self::Ai,
        Self::Interface,
        Self::Tests,
        Self::Build,
    ];

    /// The name a person reads, the same on every screen and in every file.
    pub fn label(self) -> &'static str {
        match self {
            Self::Security => "Security",
            Self::SignIn => "Sign-in and permissions",
            Self::Database => "Database",
            Self::ApiServer => "API and server",
            Self::Architecture => "Architecture",
            Self::Ai => "AI",
            Self::Interface => "Interface",
            Self::Tests => "Tests",
            Self::Build => "Build and delivery",
        }
    }

    /// The name inside ids. It is stored in saved inspections, so it never changes, and it is never
    /// the name of a category: an id saved before the one list is told from a new one by it.
    pub fn key(self) -> &'static str {
        match self {
            Self::Security => "security",
            Self::SignIn => "sign-in",
            Self::Database => "database",
            Self::ApiServer => "api-server",
            Self::Architecture => "architecture",
            Self::Ai => "ai",
            Self::Interface => "interface",
            Self::Tests => "tests",
            Self::Build => "build",
        }
    }

    /// The area that a category of [`crate::edits::KNOWN_CATEGORIES`] belongs to, for a row that no
    /// library rule stands behind (a name a model made up, a check of a tool). `None` for a text
    /// that is no category.
    pub fn of_category(category: &str) -> Option<Area> {
        Some(match category {
            "authorization" | "authentication" | "rls-policy" => Self::SignIn,
            "secret-exposure" | "injection" | "transport-security" | "resource-exposure"
            | "input-validation" => Self::Security,
            "error-handling" | "performance" => Self::ApiServer,
            "arch-conformance" => Self::Architecture,
            "testing-style" => Self::Tests,
            _ => return None,
        })
    }
}

/// The name of an area, or of the group for what has none.
pub fn label_of(area: Option<Area>) -> &'static str {
    area.map_or(NO_AREA_LABEL, Area::label)
}

/// The id of the tree node of an area, or of the group for what has none.
pub fn node_id(area: Option<Area>) -> String {
    format!("{NODE_PREFIX}{}", area.map_or(NO_AREA_KEY, Area::key))
}

/// The area that a tree node id names: `Some(None)` is the group for what has no area, and `None`
/// is an id that names no area, such as one saved before the one list.
pub fn of_node_id(id: &str) -> Option<Option<Area>> {
    let key = id.strip_prefix(NODE_PREFIX)?;
    if key == NO_AREA_KEY {
        return Some(None);
    }
    Area::ALL.into_iter().find(|a| a.key() == key).map(Some)
}

/// Where the area of a node id stands in a list of areas; an id that names no area comes last.
pub fn rank_of_node_id(id: &str) -> usize {
    match of_node_id(id) {
        Some(Some(area)) => Area::ALL.iter().position(|a| *a == area).unwrap_or(0),
        Some(None) => Area::ALL.len(),
        None => Area::ALL.len() + 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edits::KNOWN_CATEGORIES;
    use std::collections::BTreeSet;

    #[test]
    fn the_nine_areas_have_the_names_a_person_reads() {
        let names: Vec<&str> = Area::ALL.into_iter().map(Area::label).collect();
        assert_eq!(
            names,
            [
                "Security",
                "Sign-in and permissions",
                "Database",
                "API and server",
                "Architecture",
                "AI",
                "Interface",
                "Tests",
                "Build and delivery"
            ]
        );
    }

    #[test]
    fn a_node_id_names_its_area_and_an_id_saved_before_the_one_list_names_none() {
        let mut ids = BTreeSet::new();
        for area in Area::ALL.into_iter().map(Some).chain([None]) {
            let id = node_id(area);
            assert_eq!(of_node_id(&id), Some(area), "{id}");
            assert!(ids.insert(id));
        }
        // The two groups of before had these ids besides one for each category.
        for old in KNOWN_CATEGORIES
            .iter()
            .chain(&["uncategorised", "other-tools"])
        {
            assert_eq!(of_node_id(&format!("cat:{old}")), None, "{old}");
        }
        assert_eq!(of_node_id("rule:security"), None);
    }

    #[test]
    fn every_category_belongs_to_an_area() {
        for category in KNOWN_CATEGORIES {
            assert!(Area::of_category(category).is_some(), "{category}");
        }
        assert_eq!(Area::of_category("no-such-category"), None);
    }

    #[test]
    fn a_list_of_areas_is_shown_in_the_order_of_the_list() {
        let ranks: Vec<usize> = Area::ALL
            .into_iter()
            .map(Some)
            .chain([None])
            .map(|a| rank_of_node_id(&node_id(a)))
            .collect();
        assert_eq!(ranks, (0..10).collect::<Vec<_>>());
        assert_eq!(rank_of_node_id("cat:injection"), 10);
    }
}
