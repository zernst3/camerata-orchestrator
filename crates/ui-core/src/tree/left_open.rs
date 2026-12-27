//! What a ruling leaves open (#1624). A finding can carry other rules' findings with it. When it is
//! ruled out they become rows of their own, held from the export until they are decided. Nobody
//! asked for them, so the table says that they have come, and leads there.

use std::collections::HashSet;

use camerata_api_types::review_view::{HoldReason, SiteRow};

use super::{state::TreeState, thousands};

/// The findings that got a row of their own when the ones they were grouped with were ruled out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOpen {
    /// The first of them, in the order of the table's groups.
    pub node: String,
    pub key: String,
    pub rule_id: String,
    pub place: String,
    pub count: usize,
}

impl LeftOpen {
    pub fn line(&self) -> String {
        let Self { rule_id, place, .. } = self;
        if self.count == 1 {
            return format!(
                "Another finding was grouped with one you ruled out and still needs a decision: \
                 {rule_id} at {place}. It holds up the export."
            );
        }
        format!(
            "{} findings were grouped with ones you ruled out and still need a decision, first \
             {rule_id} at {place}. They hold up the export.",
            thousands(self.count)
        )
    }
}

/// The rows at the last look, and the groups that had more than was read: a page of those that is
/// read later brings rows that were there before.
#[derive(Debug, Clone, Default)]
pub struct LastLook {
    rows: HashSet<String>,
    read_in_part: HashSet<String>,
}

fn waits(row: &SiteRow) -> bool {
    row.held == Some(HoldReason::SplitOutWithoutDecision) && row.decision.is_none()
}

/// Look at the rows. `None` while pages are being read. `offer`
/// is what is said now; the answer is what is to be said from here on.
pub fn look(
    state: &TreeState,
    last: &mut Option<LastLook>,
    offer: Option<&LeftOpen>,
) -> Option<Option<LeftOpen>> {
    if state.loaded.is_empty() || state.feed.pending() > 0 {
        return None;
    }
    let all = || {
        let groups = state.loaded.iter();
        groups.flat_map(|(node, l)| l.rows.iter().map(move |row| (node, row)))
    };
    let new: Vec<(&String, &SiteRow)> = match last.as_ref() {
        Some(last) => all()
            .filter(|(node, row)| {
                waits(row)
                    && !last.rows.contains(&row.site_key)
                    && !last.read_in_part.contains(*node)
            })
            .map(|(node, row)| (node, &**row))
            .collect(),
        None => Vec::new(),
    };
    let next = match new.first() {
        Some((node, row)) => Some(LeftOpen {
            node: (*node).clone(),
            key: row.site_key.clone(),
            rule_id: row.rule_id.clone(),
            place: format!("{}:{}", row.path, row.line),
            count: new.len(),
        }),
        // It is said until its row is decided or gone.
        None => offer
            .filter(|o| all().any(|(_, row)| row.site_key == o.key && waits(row)))
            .cloned(),
    };
    *last = Some(LastLook {
        rows: all().map(|(_, row)| row.site_key.clone()).collect(),
        read_in_part: state
            .loaded
            .iter()
            .filter(|(_, l)| l.rows.len() < l.total)
            .map(|(node, _)| node.clone())
            .collect(),
    });
    Some(next)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::tree::state::LoadedSites;
    use crate::tree::tests::data;

    fn put(state: &mut TreeState, node: &str, rows: Vec<SiteRow>) {
        let loaded = LoadedSites {
            total: rows.len(),
            rows: rows.into_iter().map(Arc::new).collect(),
            first_page_in: true,
            ..LoadedSites::default()
        };
        state.loaded.insert(node.to_string(), loaded);
    }

    fn row(key: &str, held: bool) -> SiteRow {
        SiteRow {
            site_key: key.to_string(),
            rule_id: "AI-1".to_string(),
            path: "src/a.ts".to_string(),
            line: 67,
            held: held.then_some(HoldReason::SplitOutWithoutDecision),
            decision: None,
            ..data().rows[0].clone()
        }
    }

    #[test]
    fn a_finding_that_a_ruling_split_out_is_named_until_it_is_decided() {
        let mut state = TreeState::default();
        let mut last = None;
        // Held before anybody decided anything: old, and no news.
        put(&mut state, "a", vec![row("old", true), row("one", false)]);
        assert_eq!(look(&state, &mut last, None), Some(None));

        put(&mut state, "b", vec![row("two", true)]);
        let said = look(&state, &mut last, None).unwrap().expect("news");
        assert_eq!((said.node.as_str(), said.key.as_str()), ("b", "two"));
        assert_eq!(
            said.line(),
            "Another finding was grouped with one you ruled out and still needs a decision: AI-1 \
             at src/a.ts:67. It holds up the export."
        );
        // The same rows read again, and another write: it is still said.
        assert_eq!(
            look(&state, &mut last, Some(&said)),
            Some(Some(said.clone()))
        );
        // Decided: the gate holds it no longer.
        put(&mut state, "b", vec![row("two", false)]);
        assert_eq!(look(&state, &mut last, Some(&said)), Some(None));
    }

    #[test]
    fn a_page_that_is_only_read_later_is_no_news() {
        let mut state = TreeState::default();
        let mut last = None;
        put(&mut state, "a", vec![row("one", false)]);
        state.loaded.get_mut("a").expect("a").total = 3;
        look(&state, &mut last, None);
        let all = vec![row("one", false), row("two", true), row("three", true)];
        put(&mut state, "a", all);
        assert_eq!(look(&state, &mut last, None), Some(None));
    }

    #[test]
    fn several_are_counted() {
        let mut state = TreeState::default();
        let mut last = None;
        put(&mut state, "a", vec![row("one", false)]);
        look(&state, &mut last, None);
        put(&mut state, "a", vec![row("two", true), row("three", true)]);
        let said = look(&state, &mut last, None).unwrap().expect("news");
        assert_eq!(said.count, 2);
        assert!(said.line().starts_with("2 findings were grouped"));
    }
}
