//! Every rule of the library has an area (#1789). A rule without one would show its findings under
//! "Other", where nobody looks for them, so this fails before it ships.

use camerata_rules::areas::{area_of, Area};
use camerata_rules::rule_names::library;
use std::collections::BTreeMap;

async fn corpus() -> camerata_rules::RuleSet {
    camerata_rules::load_corpus(&camerata_rules::corpus_path())
        .await
        .expect("the shipped library loads")
}

/// The rules without an area, each with what to do about it.
fn without_an_area<'a>(rules: impl Iterator<Item = &'a camerata_rules::Rule>) -> Vec<String> {
    rules
        .filter(|r| r.area().is_none())
        .map(|r| {
            format!(
                "{}: the folder `{}` has no area; add it to DOMAINS in crates/rules/src/areas.rs",
                r.id_str(),
                r.domain
            )
        })
        .collect()
}

#[tokio::test]
async fn every_rule_of_the_library_has_an_area() {
    let set = corpus().await;
    assert!(set.len() > 400, "{} rules", set.len());
    let missing = without_an_area(set.iter());
    assert!(missing.is_empty(), "{}", missing.join("\n"));
    let mut count: BTreeMap<Area, usize> = BTreeMap::new();
    for rule in set.iter() {
        *count
            .entry(rule.area().expect("checked above"))
            .or_default() += 1;
    }
    assert_eq!(
        count.len(),
        Area::ALL.len(),
        "an area without a rule: {count:?}"
    );
}

#[test]
fn a_rule_in_a_folder_that_nobody_listed_is_named_with_its_folder() {
    let lost = camerata_rules::bare_rule("LOST-1", "a-new-folder");
    let kept = camerata_rules::bare_rule("KEPT-1", "sql");
    let said = without_an_area([&lost, &kept].into_iter());
    assert_eq!(said.len(), 1);
    assert!(said[0].starts_with("LOST-1: the folder `a-new-folder`"));
}

/// The library built into the engine and the rule files say the same area for every rule, and a
/// rule that was merged into another one is in the area of that one.
#[tokio::test]
async fn the_built_in_library_knows_the_area_of_every_rule_and_of_every_merged_one() {
    let set = corpus().await;
    for rule in set.iter() {
        assert_eq!(
            library().area(rule.id_str()),
            rule.area(),
            "{}",
            rule.id_str()
        );
        assert_eq!(rule.area(), area_of(&rule.domain, rule.security));
    }
    for (old, new) in camerata_rules::merged_ids::MERGED {
        assert_eq!(library().area(old), library().area(new), "{old}");
        assert!(library().area(old).is_some(), "{old}");
    }
    assert_eq!(library().area("AI-MADE-UP-BY-A-MODEL"), None);
}
