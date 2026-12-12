use super::*;

fn reference(framework: &str, reference: &str, relation: &str) -> FrameworkReference {
    let name = framework_name(framework);
    FrameworkReference {
        framework: framework.to_string(),
        framework_name: name.clone(),
        reference: reference.to_string(),
        title: format!("{reference} title"),
        url: "https://eur-lex.europa.eu/eli/reg/2024/1689/oj".to_string(),
        relation: relation.to_string(),
        label: crate::framework_refs::label(&name, reference, relation),
    }
}

/// Three places: two relate to Article 50 (one "relates to", one "evidence for"), one of them to
/// Article 9 as well, and the third to a NIST item. A fourth place relates to nothing.
fn three_items() -> Vec<FrameworkItem> {
    let art_50 = reference("eu-ai-act", "Article 50", "relates to");
    let art_50_evidence = reference("eu-ai-act", "Article 50", "evidence for");
    let art_9 = reference("eu-ai-act", "Article 9", "relates to");
    let measure = reference("nist-ai-rmf", "MEASURE 2.7", "relates to");
    items_of_places([
        ("row-c", vec![&measure, &art_50]),
        ("row-a", vec![&art_50_evidence, &art_9]),
        ("row-none", vec![]),
        ("row-b", vec![&measure]),
    ])
}

#[test]
fn three_items_have_their_counts_ids_and_relation_in_registry_then_natural_order() {
    let items = three_items();
    let rows: Vec<(&str, &str, &str, Vec<&str>)> = items
        .iter()
        .map(|i| {
            (
                i.framework.as_str(),
                i.reference.as_str(),
                i.relation.as_str(),
                i.finding_ids.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        vec![
            ("eu-ai-act", "Article 9", "relates to", vec!["row-a"]),
            (
                "eu-ai-act",
                "Article 50",
                "evidence for",
                vec!["row-c", "row-a"]
            ),
            (
                "nist-ai-rmf",
                "MEASURE 2.7",
                "relates to",
                vec!["row-c", "row-b"]
            ),
        ]
    );
    assert_eq!(items[1].title, "Article 50 title");
}

#[test]
fn evidence_for_wins_over_relates_to_in_either_order() {
    let relates = reference("eu-ai-act", "Article 50", "relates to");
    let evidence = reference("eu-ai-act", "Article 50", "evidence for");
    for places in [
        vec![("a", vec![&relates]), ("b", vec![&evidence])],
        vec![("a", vec![&evidence]), ("b", vec![&relates])],
    ] {
        let items = items_of_places(places);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].relation, "evidence for");
        assert_eq!(items[0].finding_ids, ["a", "b"]);
    }
    let only_relates = items_of_places([("a", vec![&relates])]);
    assert_eq!(only_relates[0].relation, "relates to");
}

#[test]
fn a_place_is_counted_once_however_many_of_its_rows_name_the_item() {
    let one = reference("eu-ai-act", "Article 50", "relates to");
    let two = reference("eu-ai-act", "Article 50", "relates to");
    let items = items_of_places([("a", vec![&one, &two])]);
    assert_eq!(items[0].finding_ids, ["a"]);
}

#[test]
fn no_place_no_item_and_no_item_without_a_problem() {
    assert!(items_of_places(Vec::<(&str, Vec<&FrameworkReference>)>::new()).is_empty());
    assert!(items_of_places([("a", vec![])]).is_empty());
    assert!(three_items().iter().all(|i| !i.finding_ids.is_empty()));
}

#[test]
fn the_pdf_says_how_many_items_of_each_framework_with_one_item_singular() {
    assert_eq!(
        pdf_sentences(&three_items()),
        vec![
            "Findings in this inspection relate to 2 items of the EU AI Act.".to_string(),
            "Findings in this inspection relate to 1 item of the Artificial Intelligence Risk \
             Management Framework (AI RMF 1.0)."
                .to_string(),
        ]
    );
    assert!(pdf_sentences(&[]).is_empty());
    assert_eq!(
        pdf_sentence(4, "EU AI Act"),
        "Findings in this inspection relate to 4 items of the EU AI Act."
    );
}

#[test]
fn the_ids_cell_joins_the_row_ids_in_package_order() {
    assert_eq!(ids_cell(&three_items()[1]), "row-c, row-a");
}
