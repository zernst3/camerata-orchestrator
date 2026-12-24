//! Where a rule node stands: under the area the library says, and for a name no library rule stands
//! behind, under the area of its problem category (#1789).

use camerata_api_types::areas::{node_id, Area};

use super::*;

fn row(rule_id: &str, category: Option<&str>) -> Finding {
    Finding {
        rule_id: rule_id.to_string(),
        category: category.map(str::to_string),
        ..Finding::default()
    }
}

fn tool_row(rule_id: &str) -> Finding {
    Finding {
        preview_tool: Some("eslint".to_string()),
        ..row(rule_id, None)
    }
}

fn area_shown(f: &Finding, tools: &ToolMap) -> Option<Area> {
    areas::of_node_id(&place_row(f, tools).area).expect("every place is under an area")
}

/// The words of an id and the category a model gave the row both say something else: the library
/// decides.
#[tokio::test]
async fn a_library_rule_stands_in_the_area_the_library_says() {
    // The bundled folder itself: other tests point the setting at a library of their own.
    let library = std::path::Path::new(camerata_rules::DEFAULT_CORPUS_PATH);
    let set = camerata_rules::load_corpus(library)
        .await
        .expect("the library");
    for rule in set.iter() {
        for category in [None, Some("injection"), Some("testing-style")] {
            let place = place_row(&row(rule.id_str(), category), &ToolMap::builtin());
            assert_eq!(place.area, node_id(rule.area()), "{}", rule.id_str());
            assert_eq!(place.rule, format!("rule:{}", rule.id_str()));
        }
    }
}

#[test]
fn a_made_up_name_keeps_its_own_group_under_the_area_of_its_category() {
    let tools = ToolMap::builtin();
    for (category, area) in [
        (Some("authorization"), Some(Area::SignIn)),
        (Some("injection"), Some(Area::Security)),
        (Some("performance"), Some(Area::ApiServer)),
        (Some("no-such-category"), None),
        (None, None),
    ] {
        let place = place_row(&row("AI-SQL-DATABASE-UI-7", category), &tools);
        assert_eq!(place.area, node_id(area), "{category:?}");
        let named = category
            .filter(|c| Area::of_category(c).is_some())
            .unwrap_or("uncategorised");
        assert_eq!(place.rule, format!("rule:ai/{named}"));
        assert_eq!(place.rule_label, format!("Model-named: {named}"));
    }
}

#[test]
fn the_engines_own_rules_have_an_area() {
    for (id, area) in ENGINE_RULES {
        assert_eq!(area_shown(&row(id, None), &ToolMap::builtin()), Some(*area));
        assert_eq!(area_of_rule(id, None), Some(*area));
    }
}

/// A rule that only the given library has: its file says the area, and an inspection opened later,
/// with that library not at hand, keeps it.
#[test]
fn a_rule_of_another_library_has_the_area_its_file_says_and_keeps_it() {
    let mut set = camerata_rules::RuleSet::default();
    set.push(camerata_rules::bare_rule("HOUSE-SQL-INJECTION-1", "ui"));
    let tools = ToolMap::from_corpus(Some(&set));
    let mut f = row("HOUSE-SQL-INJECTION-1", None);
    assert_eq!(area_shown(&f, &tools), Some(Area::Interface));
    assert_eq!(area_of_rule(&f.rule_id, Some(&set)), Some(Area::Interface));

    f.group_path = vec![
        node_id(Some(Area::Interface)),
        "rule:HOUSE-SQL-INJECTION-1".to_string(),
        "sub:HOUSE-SQL-INJECTION-1/0".to_string(),
    ];
    assert_eq!(area_shown(&f, &ToolMap::builtin()), Some(Area::Interface));
}

/// A rule file in a folder that has no area still says whether it is about security.
#[test]
fn a_projects_own_rule_marked_security_stands_in_security() {
    let mut set = camerata_rules::RuleSet::default();
    let mut rule = camerata_rules::bare_rule("HOUSE-1", "our-own-folder");
    rule.security = true;
    set.push(rule);
    let tools = ToolMap::from_corpus(Some(&set));
    assert_eq!(
        area_shown(&row("HOUSE-1", None), &tools),
        Some(Area::Security)
    );
}

/// What an inspection saved before the one list of areas said about a name no rule stands behind.
#[test]
fn a_category_saved_before_the_one_list_says_the_area() {
    let mut f = row("HOUSE-2", None);
    f.group_path = vec!["cat:rls-policy".to_string()];
    assert_eq!(area_shown(&f, &ToolMap::builtin()), Some(Area::SignIn));
    f.group_path = vec!["cat:uncategorised".to_string()];
    assert_eq!(area_shown(&f, &ToolMap::builtin()), None);
}

#[test]
fn a_check_of_a_tool_that_no_rule_enforces_keeps_a_group_of_its_own() {
    let tools = ToolMap::builtin();
    let place = place_row(&tool_row("no-such-lint"), &tools);
    assert_eq!(place.area, node_id(None));
    assert_eq!(place.rule, "rule:eslint/no-such-lint");
    let place = place_row(&tool_row("no-hardcoded-password-thing"), &tools);
    assert_eq!(place.area, node_id(Some(Area::Security)));
}

/// A name no rule stands behind keeps the area it is shown in, whatever its category or its words
/// say today: the package and the screen agree.
#[test]
fn a_row_of_no_rule_has_the_area_it_stands_in_on_the_screen() {
    let mut f = row("AI-SQL-INJECTION-9", Some("injection"));
    assert_eq!(area_of_row(&f, None), Some(Area::Security));
    f.group_path = vec![node_id(Some(Area::Interface))];
    assert_eq!(area_of_row(&f, None), Some(Area::Interface));
    f.group_path = vec![node_id(None)];
    assert_eq!(area_of_row(&f, None), None, "shown under Other");
}
