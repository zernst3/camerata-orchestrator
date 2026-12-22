//! Export CSV of the one table (#1588): the rows the table shows, in the order it shows them.
//!
//! The old Queue's Export CSV wrote every row of the tab in its default order, whatever the
//! filters said. This one writes what is on screen: the state tab, the chips and the search
//! decide the rows ([`ordered_sites`]), and the tree decides their order. A closed group's rows
//! are in it too: closing a group hides its rows for a moment, it does not filter them out.
//!
//! Every cell goes through [`csv_field`], which quotes it and makes a cell a spreadsheet would
//! read as a formula plain text.

use super::state::{TreeIndex, TreeState};
use super::table::ordered_sites;
use super::{decision_cell, kind_tag_of, marker_chips, stage1_cell, stage2_cell};
use crate::rules::csv_field;

/// The header row, in the order of the cells.
pub const REVIEW_CSV_HEADER: &str = "repo,category,rule,group,severity,kind,path,line,headline,stage_1,stage_2,decision,held,markers,site_key";

/// The CSV of the rows the table shows, header first, one line per row, each line ended by `\n`.
pub fn review_csv(index: &TreeIndex, state: &TreeState) -> String {
    let mut out = String::from(REVIEW_CSV_HEADER);
    out.push('\n');
    for (node, row) in ordered_sites(index, state) {
        let chain = index.path_to(&node);
        let label = |at: usize| {
            chain
                .get(at)
                .and_then(|id| index.node(id))
                .map(|n| n.label.clone())
                .unwrap_or_default()
        };
        let markers: Vec<String> = marker_chips(&row)
            .into_iter()
            .map(|c| {
                c.label
                    .trim_start_matches(|ch: char| !ch.is_ascii())
                    .trim()
                    .to_string()
            })
            .collect();
        let cells = [
            row.repo.clone(),
            label(0),
            label(1),
            label(2),
            row.severity.clone(),
            kind_tag_of(&row).to_string(),
            row.path.clone(),
            row.line.to_string(),
            row.headline.clone(),
            stage1_cell(&row),
            stage2_cell(&row),
            decision_cell(&row).label,
            row.held.map(|h| h.phrase().to_string()).unwrap_or_default(),
            markers.join("; "),
            row.site_key.clone(),
        ];
        let line: Vec<String> = cells.iter().map(|c| csv_field(c)).collect();
        out.push_str(&line.join(","));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::test_support::review_fixtures::dataset_base;
    use crate::tree::state::LoadedSites;
    use crate::tree::views::{StateTab, ViewState};
    use camerata_api_types::review_view::SiteRow;

    fn loaded() -> (TreeIndex, TreeState) {
        let ds = dataset_base();
        let index = TreeIndex::new(&ds.tree);
        let mut state = TreeState::default();
        for sub in index.roots().flat_map(|r| index.subgroups_under(&r.id)) {
            let rows: Vec<SiteRow> = ds
                .node_rows
                .get(&sub)
                .map(|ix| ix.iter().map(|&i| ds.rows[i].clone()).collect())
                .unwrap_or_default();
            state.loaded.insert(
                sub,
                LoadedSites {
                    total: rows.len(),
                    rows: rows.into_iter().map(Arc::new).collect(),
                    ..LoadedSites::default()
                },
            );
        }
        (index, state)
    }

    /// The last cell of each data line: the site key.
    fn keys_of(csv: &str) -> Vec<String> {
        csv.lines()
            .skip(1)
            .map(|l| l.rsplit(',').next().unwrap_or_default().to_string())
            .collect()
    }

    #[test]
    fn the_csv_holds_exactly_the_rows_shown_in_the_order_shown() {
        let (index, mut state) = loaded();
        let csv = review_csv(&index, &state);
        assert_eq!(csv.lines().next(), Some(REVIEW_CSV_HEADER));
        let shown: Vec<String> = ordered_sites(&index, &state)
            .iter()
            .map(|(_, r)| r.site_key.clone())
            .collect();
        assert!(shown.len() > 100);
        assert_eq!(
            keys_of(&csv),
            shown,
            "every row shown, closed groups included"
        );

        state.set_view(ViewState {
            tab: StateTab::Unresolved,
            query: "a".to_string(),
            ..ViewState::default()
        });
        let narrowed: Vec<String> = ordered_sites(&index, &state)
            .iter()
            .map(|(_, r)| r.site_key.clone())
            .collect();
        assert!(!narrowed.is_empty() && narrowed.len() < shown.len());
        assert_eq!(keys_of(&review_csv(&index, &state)), narrowed);
    }

    #[test]
    fn a_line_names_its_groups_and_says_what_the_columns_say() {
        let (index, state) = loaded();
        let (node, row) = ordered_sites(&index, &state)
            .into_iter()
            .find(|(_, r)| r.held.is_some())
            .expect("a held row");
        let csv = review_csv(&index, &state);
        let line = csv
            .lines()
            .find(|l| l.ends_with(&format!(",{}", row.site_key)))
            .expect("the held row's line");
        let chain = index.path_to(&node);
        let category = &index.node(&chain[0]).unwrap().label;
        assert!(line.contains(category.as_str()), "{line}");
        assert!(line.contains(&format!("{}", row.line)), "{line}");
        assert!(line.contains(row.held.unwrap().phrase()), "{line}");
        assert!(line.contains(&decision_cell(&row).label), "{line}");
        assert_eq!(
            REVIEW_CSV_HEADER.split(',').count(),
            15,
            "the header names fifteen cells"
        );
    }

    #[test]
    fn a_cell_a_spreadsheet_would_run_is_written_as_text() {
        let (index, mut state) = loaded();
        let (node, _) = ordered_sites(&index, &state)
            .into_iter()
            .next()
            .expect("a row");
        let loaded = state.loaded.get_mut(&node).unwrap();
        let mut row = (*loaded.rows[0]).clone();
        row.headline = "=HYPERLINK(\"http://x\",\"y\")".to_string();
        loaded.rows[0] = Arc::new(row);
        let csv = review_csv(&index, &state);
        assert!(!csv.contains(",=HYPERLINK"), "{}", &csv[..300]);
        assert!(!csv.contains(",\"=HYPERLINK"));
        assert!(csv.contains("HYPERLINK"), "the text is kept");
    }
}
