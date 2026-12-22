//! Rules that report the same place from another side, and which of them speaks for it.
//!
//! One cause is one finding. Each group lists its rules in the order in which one of them speaks:
//! where several of a group name one place, the earliest of the list reports it and the others are
//! kept as its sources. A rule whose earlier ones are not selected speaks for itself.
//!
//! The order is used twice: when one problem of the finder is cited to several rules
//! ([`order_cited`]) and when several rows stand at one place
//! ([`crate::review_tree::collapse_identical`]).

const GROUPS: [Group; 2] = [
    // The rules about a layer for the database (owner's ruling, 2026-12-22, #1221, answer 1).
    Group {
        name: "database-layer",
        rules: &[
            "ARCH-STRICT-LAYERING-1",
            "ARCH-HANDLER-NO-DB-1",
            "ARCH-REPO-PER-AGGREGATE-1",
            "ARCH-REPO-RETURNS-DOMAIN-1",
            "ARCH-SERVICE-DI-1",
        ],
    },
    // Rotation switched off in a Supabase project (#1221, 2026-12-22, change 4).
    Group {
        name: "refresh-token-rotation",
        rules: &[
            "SUPABASE-AUTH-SESSION-LIFETIME-1",
            "ARCH-TOKEN-REFRESH-ROTATION-1",
        ],
    },
];

struct Group {
    name: &'static str,
    rules: &'static [&'static str],
}

/// A rule's group and its place in that group's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Speaker {
    pub(crate) group: &'static str,
    /// 0 speaks first.
    pub(crate) position: usize,
}

/// Where `rule_id` stands, or `None` for a rule of no group.
pub(crate) fn speaker(rule_id: &str) -> Option<Speaker> {
    GROUPS.iter().find_map(|g| {
        g.rules
            .iter()
            .position(|r| r.eq_ignore_ascii_case(rule_id))
            .map(|position| Speaker {
                group: g.name,
                position,
            })
    })
}

/// Put the cited rules of one group in the group's order. They share the slots they already hold,
/// so a rule outside the group keeps its place in the list.
pub(crate) fn order_cited(rules: &mut [String]) {
    for group in &GROUPS {
        let slots: Vec<usize> = (0..rules.len())
            .filter(|&i| speaker(&rules[i]).is_some_and(|s| s.group == group.name))
            .collect();
        let mut members: Vec<String> = slots.iter().map(|&i| rules[i].clone()).collect();
        members.sort_by_key(|r| speaker(r).map(|s| s.position));
        for (slot, rule) in slots.into_iter().zip(members) {
            rules[slot] = rule;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordered(rules: &[&str]) -> Vec<String> {
        let mut list: Vec<String> = rules.iter().map(|r| r.to_string()).collect();
        order_cited(&mut list);
        list
    }

    #[test]
    fn a_groups_first_rule_comes_first_and_other_rules_keep_their_slot() {
        assert_eq!(
            ordered(&[
                "ARCH-SERVICE-DI-1",
                "ARCH-SERVER-AUTHZ-1",
                "ARCH-HANDLER-NO-DB-1",
                "ARCH-STRICT-LAYERING-1",
            ]),
            [
                "ARCH-STRICT-LAYERING-1",
                "ARCH-SERVER-AUTHZ-1",
                "ARCH-HANDLER-NO-DB-1",
                "ARCH-SERVICE-DI-1",
            ]
        );
    }

    #[test]
    fn a_rule_alone_of_its_group_stays_where_it_is() {
        let rules = ["ARCH-TOKEN-REFRESH-ROTATION-1", "ARCH-SERVICE-DI-1"];
        assert_eq!(ordered(&rules), rules);
    }

    #[tokio::test]
    async fn every_rule_of_a_group_is_in_the_library_and_in_one_group_only() {
        let corpus = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path())
            .await
            .0;
        let mut seen = std::collections::HashSet::new();
        for rule in GROUPS.iter().flat_map(|g| g.rules) {
            assert!(corpus.get_by_id(rule).is_some(), "{rule}");
            assert!(seen.insert(rule), "{rule} is in two groups");
        }
    }
}
