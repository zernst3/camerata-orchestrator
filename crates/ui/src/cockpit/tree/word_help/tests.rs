//! The hover texts on the drawn table: one on each cell of a word, a tab stop on the row in hand
//! only, and the heads' texts in the script that puts them there.

use std::rc::Rc;

use camerata_api_types::flag_words::flag_words;
use camerata_api_types::review_view::TreeLevel;
use camerata_api_types::triage_words::{flag_sentence, ColumnWord};
use camerata_ui_core::test_support::review_fixtures::dataset_base;
use camerata_ui_core::tree::state::TreeIndex;
use camerata_ui_core::tree::word_help::{stage1_hover, stage2_hover};

use super::super::tests::{on_the_group, screen_of};
use super::word_help_js;

/// `text` as an attribute of the drawn page has it.
fn escaped(text: &str) -> String {
    text.replace('&', "&#38;")
        .replace('"', "&#34;")
        .replace('\'', "&#39;")
        .replace('<', "&#60;")
        .replace('>', "&#62;")
}

/// The page of one open rule group, its first row in hand, with `flags` on the rule.
fn page(flags: Vec<String>) -> (String, Vec<camerata_api_types::review_view::SiteRow>) {
    let ds = dataset_base();
    let mut tree = ds.tree.clone();
    let sub = tree
        .nodes
        .iter()
        .find(|n| n.level == TreeLevel::Subgroup && !n.thrown_out && ds.node_rows[&n.id].len() > 1)
        .expect("a group with two rows")
        .id
        .clone();
    for node in tree.nodes.iter_mut().filter(|n| n.id == sub) {
        node.flags = flags.clone();
    }
    let rows: Vec<_> = ds.node_rows[&sub]
        .iter()
        .map(|&i| ds.rows[i].clone())
        .collect();
    let mut state = on_the_group(&tree, &sub);
    state.open.insert(sub.clone());
    state.focus_site(&sub, &rows[0].site_key);
    (screen_of(Rc::new(TreeIndex::new(&tree)), state), rows)
}

#[test]
fn each_cell_of_a_word_has_its_hover_and_only_the_row_in_hand_is_a_tab_stop() {
    let (html, rows) = page(Vec::new());
    for row in rows.iter().take(2) {
        for hover in [stage1_hover(row), stage2_hover(row)] {
            assert!(html.contains(&escaped(&hover)), "no {hover:?} in {html}");
        }
    }
    let cells: Vec<&str> = html
        .split('<')
        .filter(|tag| tag.starts_with("span") && tag.contains("data-word-help"))
        .collect();
    assert!(cells.len() >= 6, "three cells on each row: {}", cells.len());
    let stops = cells.iter().filter(|c| c.contains("tabindex")).count();
    assert_eq!(stops, 3, "the row in hand has three: {cells:?}");
}

/// The flag that said nothing to a first reader says its sentence on the group's row.
#[test]
fn a_groups_flag_says_its_sentence_on_hover() {
    let (html, _) = page(vec![flag_words("summary_omits_member:src/a.rs")]);
    let sentence = flag_sentence("summary_omits_member").unwrap();
    let flag = html
        .split('<')
        .find(|tag| tag.contains("class=\"tree-flag\""))
        .expect("the group's flag");
    assert!(flag.contains(&escaped(sentence)), "{flag}");
}

#[test]
fn the_script_knows_the_three_heads_and_their_sentences() {
    let js = word_help_js("the-region");
    for column in [ColumnWord::Kind, ColumnWord::Stage1, ColumnWord::Stage2] {
        assert!(js.contains(&format!("\"{}\"", column.label())), "{js}");
        assert!(js.contains(column.sentence()), "{js}");
    }
    assert!(js.contains("getElementById('the-region')"), "{js}");
    assert!(!js.contains("HEADS_JSON") && !js.contains("REGION_ID"));
}
